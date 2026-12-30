//! CDP application semantics. Transport never mutates window state directly.
use super::{App, Focus};
#[cfg(all(test, feature = "chrome"))]
use super::{TOP, test_app};
use crate::cdp::{Command, MAX_TARGETS, PageInfo, Server, target_number};
use base64::Engine;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{Cursor, Read, Write},
    sync::Arc,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

mod runtime;

/// Host-observed download policy configured via `Browser.setDownloadBehavior`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadBehaviorConfig {
    pub behavior: String,
    pub download_path: Option<String>,
    pub events_enabled: bool,
}

/// A validated mutation for the native owner of the live pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetAction {
    Create { url: String },
    Close { target: String },
    Activate { target: String },
}
/// An opaque, single-use handoff. It cannot be cloned or constructed by a host.
pub struct TargetRequest {
    action: TargetAction,
    ticket: Arc<()>,
}
impl TargetRequest {
    pub fn action(&self) -> &TargetAction {
        &self.action
    }
}
#[derive(Debug)]
pub enum TargetOutcome {
    Created(String),
    Closed,
    Activated,
}
struct PendingTarget {
    action: TargetAction,
    ticket: Arc<()>,
    handed: bool,
    route: Route,
    id: Value,
    before: Vec<String>,
    browser_context_id: Option<String>,
}

const FRAME: &str = "frame-1";
const TARGET: &str = "page-1";
const NODE_STRIDE: u64 = 100_000;

pub enum Event {
    DocumentUpdated,
    Started,
    Committed {
        frame: Value,
    },
    DomContentLoaded {
        at: Instant,
    },
    LoadComplete {
        at: Instant,
    },
    Finished {
        generation: u64,
        error: Option<String>,
    },
}

pub(crate) enum NetworkEvent {
    DocumentRequest {
        request_id: String,
        url: String,
        method: String,
    },
    DocumentResponse {
        request_id: String,
        url: String,
        status: u16,
        mime_type: String,
        bytes: usize,
    },
    DocumentFailed {
        request_id: String,
        error: String,
    },
    Subresources(Vec<crate::resources::ResourceTiming>),
}

#[derive(Clone, Hash, Eq, PartialEq)]
struct Route {
    client: u64,
    session: Option<String>,
}
#[derive(Default)]
struct Scope {
    target: String,
    page: bool,
    dom: bool,
    network: bool,
    lifecycle_events: bool,
    auto_attached: bool,
    parent_session: Option<String>,
    pressed: Option<(i32, i32, u64)>,
}
struct Pending {
    target: String,
    route: Route,
    id: Value,
    generation: u64,
}
pub struct BrowserCdp {
    server: Server,
    scopes: HashMap<Route, Scope>,
    browser_sessions: HashMap<String, u64>,
    auto_attach_clients: HashMap<u64, bool>,
    discover_clients: HashSet<u64>,
    browser_contexts: HashSet<String>,
    target_contexts: HashMap<String, String>,
    pending: Vec<Pending>,
    deferred: VecDeque<Command>,
    next_session: u64,
    next_context_id: u64,
    next_subresource_id: u64,
    started: Instant,
    live_targets: Vec<String>,
    last_target_number: u64,
    runtime: runtime::Broker,
    target_request: Option<PendingTarget>,
    close_requested: bool,
    allow_zero_targets: bool,
    download_behavior: Option<DownloadBehaviorConfig>,
}

type Reply = Result<Value, (i32, String)>;
fn invalid(message: impl Into<String>) -> (i32, String) {
    (-32602, message.into())
}
fn failed(message: impl Into<String>) -> (i32, String) {
    (-32000, message.into())
}
fn string<'a>(p: &'a Value, key: &str) -> Result<&'a str, (i32, String)> {
    p.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(format!("{key} must be a string")))
}
fn keys(p: &Value, supported: &[&str]) -> Result<(), (i32, String)> {
    let object = p
        .as_object()
        .ok_or_else(|| invalid("params must be an object"))?;
    for key in object.keys() {
        if !supported.contains(&key.as_str()) {
            return Err(invalid(format!("Unsupported parameter: {key}")));
        }
    }
    Ok(())
}
fn boolean(p: &Value, key: &str, default: bool) -> Result<bool, (i32, String)> {
    match p.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| invalid(format!("{key} must be a boolean"))),
    }
}

pub fn frame(app: &App) -> Value {
    let origin = url::Url::parse(&app.page_url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or("null".into());
    let (url, fragment) = app
        .page_url
        .split_once('#')
        .map(|(url, fragment)| (url, Some(format!("#{fragment}"))))
        .unwrap_or((&app.page_url, None));
    let mut frame = json!({"id":FRAME,"loaderId":app.page_loader.to_string(),"url":url,
        "securityOrigin":origin,"mimeType":app.page_mime});
    if let Some(fragment) = fragment {
        frame["urlFragment"] = json!(fragment);
    }
    frame
}

fn frame_id(target: &str) -> String {
    format!("frame-{}", target.strip_prefix("page-").unwrap_or(target))
}

fn scope_frame_id(target: &str, auto_attached: bool) -> String {
    if auto_attached {
        target.to_owned()
    } else {
        frame_id(target)
    }
}

fn frame_for(app: &App, target: &str, auto_attached: bool) -> Value {
    let mut value = frame(app);
    value["id"] = json!(scope_frame_id(target, auto_attached));
    value
}

fn status_text(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "",
    }
}

fn version(p: &Value) -> Reply {
    keys(p, &[])?;
    Ok(
        json!({"protocolVersion":"1.3","product":concat!("mgbrowser/",env!("CARGO_PKG_VERSION")),
        "revision":"experimental-cdp-subset","userAgent":crate::net::USER_AGENT,"jsVersion":"mgbrowser-js/0.1-experimental"}),
    )
}

impl BrowserCdp {
    fn from_server(server: Server) -> Self {
        Self {
            server,
            scopes: HashMap::new(),
            browser_sessions: HashMap::new(),
            auto_attach_clients: HashMap::new(),
            discover_clients: HashSet::new(),
            browser_contexts: HashSet::new(),
            target_contexts: HashMap::new(),
            pending: Vec::new(),
            deferred: VecDeque::new(),
            next_session: 1,
            next_context_id: 1,
            next_subresource_id: 0,
            started: Instant::now(),
            live_targets: Vec::new(),
            last_target_number: 0,
            runtime: runtime::Broker::default(),
            target_request: None,
            close_requested: false,
            allow_zero_targets: false,
            download_behavior: None,
        }
    }

    pub fn bind(port: u16) -> Result<Self, String> {
        let server = Server::bind(port)?;
        eprintln!(
            "CDP listening on ws://127.0.0.1:{}/devtools/browser/browser-1 (experimental subset; local clients control this page)",
            server.port()
        );
        Ok(Self::from_server(server))
    }

    pub fn bind_pipe(reader: Box<dyn Read + Send>, writer: Box<dyn Write + Send>) -> Self {
        Self::from_server(Server::bind_pipe(reader, writer))
    }

    pub fn port(&self) -> u16 {
        self.server.port()
    }

    pub fn pipe_eof(&self) -> bool {
        self.server.pipe_eof()
    }

    pub fn take_close_request(&mut self) -> bool {
        std::mem::take(&mut self.close_requested)
    }

    pub fn set_allow_zero_targets(&mut self, allow: bool) {
        self.allow_zero_targets = allow;
    }

    pub fn download_behavior(&self) -> Option<&DownloadBehaviorConfig> {
        self.download_behavior.as_ref()
    }

    pub fn emit_download_events(
        &self,
        frame_id: &str,
        guid: &str,
        url: &str,
        suggested_filename: &str,
        state: &str,
        total_bytes: usize,
    ) {
        let Some(cfg) = &self.download_behavior else {
            return;
        };
        if !cfg.events_enabled {
            return;
        }
        for &client in self.auto_attach_clients.keys() {
            let root = Route {
                client,
                session: None,
            };
            self.event(
                &root,
                "Browser.downloadWillBegin",
                json!({
                    "frameId": frame_id,
                    "guid": guid,
                    "url": url,
                    "suggestedFilename": suggested_filename,
                }),
            );
            self.event(
                &root,
                "Browser.downloadProgress",
                json!({
                    "guid": guid,
                    "totalBytes": total_bytes,
                    "receivedBytes": if state == "completed" { total_bytes } else { 0 },
                    "state": state,
                }),
            );
        }
    }

    pub fn tick(&mut self, app: &mut App) {
        if let Err(error) = self.tick_pages(&mut [(TARGET, app)]) {
            eprintln!("CDP page registration failed: {error}");
        }
    }

    /// Tick every live page, including inactive tabs. IDs must be permanent,
    /// monotonically allocated `page-N` values. Moving a Browser between panes
    /// must retain its ID; a closed ID can never identify a new Browser.
    /// Validation completes before any command or event is processed.
    pub fn tick_pages(&mut self, pages: &mut [(&str, &mut App)]) -> Result<(), String> {
        self.tick_pages_mode(pages, false)
    }

    /// Enable the explicit native-owner handoff. A mutation stops this tick's
    /// command drain until the owner completes it with a fresh full page roster.
    pub fn tick_pages_with_target_host(
        &mut self,
        pages: &mut [(&str, &mut App)],
    ) -> Result<(), String> {
        self.tick_pages_mode(pages, true)
    }

    fn reconcile_pages(&mut self, pages: &mut [(&str, &mut App)]) -> Result<(), String> {
        if pages.len() > MAX_TARGETS {
            return Err("CDP target limit is 16".into());
        }
        let mut highest = self.last_target_number;
        for (index, (target, _)) in pages.iter().enumerate() {
            let number = target_number(target).ok_or("CDP target ID must be canonical page-N")?;
            if pages[..index]
                .iter()
                .any(|(previous, _)| previous == target)
            {
                return Err("Duplicate CDP target ID".into());
            }
            if !self.live_targets.iter().any(|live| live == target)
                && number <= self.last_target_number
            {
                return Err("CDP target IDs cannot be reused or allocated out of order".into());
            }
            highest = highest.max(number);
        }
        let previous_targets = std::mem::take(&mut self.live_targets);
        self.last_target_number = highest;
        self.live_targets = pages
            .iter()
            .map(|(target, _)| (*target).to_owned())
            .collect();
        self.target_contexts
            .retain(|t, _| self.live_targets.contains(t));
        let deliveries = self.runtime.retain_targets(&self.live_targets);
        self.deliver_runtime(deliveries);
        let stale: Vec<_> = self
            .scopes
            .iter()
            .filter_map(|(route, scope)| {
                (!self.live_targets.contains(&scope.target)).then_some(route.clone())
            })
            .collect();
        for route in stale {
            self.runtime.revoke(&route);
            self.cancel_pending(&route, "Target closed");
            let removed = self.scopes.remove(&route);
            if let (Some(session), Some(removed_scope)) = (&route.session, removed) {
                let include_target = removed_scope.auto_attached
                    || removed_scope.parent_session.is_some()
                    || self.auto_attach_clients.contains_key(&route.client);
                let payload = if include_target {
                    json!({"sessionId":session,"targetId":removed_scope.target})
                } else {
                    json!({"sessionId":session})
                };
                self.event(
                    &Route {
                        client: route.client,
                        session: removed_scope.parent_session,
                    },
                    "Target.detachedFromTarget",
                    payload,
                );
            }
        }
        for old_t in &previous_targets {
            if !self.live_targets.contains(old_t) {
                for &client in &self.discover_clients {
                    self.event(
                        &Route {
                            client,
                            session: None,
                        },
                        "Target.targetDestroyed",
                        json!({"targetId":old_t}),
                    );
                }
            }
        }
        self.publish_pages(pages)?;
        let clients = self.reconcile_clients();
        for (target, app) in pages.iter() {
            if !previous_targets.iter().any(|p| p == target) {
                for &client in &self.discover_clients {
                    if clients.contains(&client) {
                        self.event(
                            &Route {
                                client,
                                session: None,
                            },
                            "Target.targetCreated",
                            json!({"targetInfo":self.target_info(target, app)}),
                        );
                    }
                }
            }
        }
        let auto_clients: Vec<(u64, bool)> = self
            .auto_attach_clients
            .iter()
            .filter(|(c, _)| clients.contains(c))
            .map(|(&c, &w)| (c, w))
            .collect();
        for (client, wait) in auto_clients {
            for (target, app) in pages.iter() {
                let already = self
                    .scopes
                    .iter()
                    .any(|(r, s)| r.client == client && s.auto_attached && s.target == *target);
                if !already {
                    let session = format!("session-{}", self.next_session);
                    self.next_session += 1;
                    let sroute = Route {
                        client,
                        session: Some(session.clone()),
                    };
                    self.scopes.insert(
                        sroute.clone(),
                        Scope {
                            target: (*target).to_owned(),
                            auto_attached: true,
                            ..Scope::default()
                        },
                    );
                    self.runtime.set_auto_attached(&sroute, true);
                    self.event(
                        &Route {
                            client,
                            session: None,
                        },
                        "Target.attachedToTarget",
                        json!({
                            "sessionId": session,
                            "targetInfo": self.target_info(target, app),
                            "waitingForDebugger": wait,
                        }),
                    );
                }
            }
        }
        Ok(())
    }

    fn any_worker_busy(&self, pages: &[(&str, &mut App)]) -> bool {
        pages.iter().any(|(tid, app)| {
            app.pending_transaction.is_some()
                || app.automation_waiting.is_some()
                || app.automation_completion.is_some()
                || self.runtime.has_pending_or_queued(tid)
        })
    }

    fn tick_pages_mode(
        &mut self,
        pages: &mut [(&str, &mut App)],
        target_host: bool,
    ) -> Result<(), String> {
        self.reconcile_pages(pages)?;
        for (target, app) in pages.iter_mut() {
            self.flush_page_events(target, app);
        }
        if self.target_request.as_ref().is_some_and(|pending| {
            !pending.handed && !self.server.client_ids().contains(&pending.route.client)
        }) {
            self.target_request = None;
        }
        if self.target_request.is_some() {
            return Ok(());
        }
        // Bound work per window frame so a busy client cannot monopolize input.
        for _ in 0..32 {
            if !self.deferred.is_empty() && self.any_worker_busy(pages) {
                break;
            }
            let command = if let Some(cmd) = self.deferred.pop_front() {
                cmd
            } else if let Some(cmd) = self.server.try_recv() {
                if self.auto_attach_clients.contains_key(&cmd.client) && self.any_worker_busy(pages)
                {
                    if self.deferred.len() < 256 {
                        self.deferred.push_back(cmd);
                    }
                    break;
                }
                cmd
            } else {
                break;
            };
            self.command_pages_mode(pages, command, target_host);
            for (target, app) in pages.iter_mut() {
                self.flush_page_events(target, app);
            }
            if self.target_request.is_some() {
                break;
            }
        }
        self.publish_pages(pages)
    }

    /// Hand a validated action to the host once, and only while its originating
    /// client is still present. A disconnected queued action is never replayed.
    /// After handoff the trusted host must complete the request, or drop this
    /// entire broker; discarding a ticket deliberately blocks further draining.
    pub fn take_target_request(&mut self) -> Option<TargetRequest> {
        let pending = self.target_request.as_mut()?;
        if pending.handed {
            return None;
        }
        if !self.server.client_ids().contains(&pending.route.client) {
            self.target_request = None;
            return None;
        }
        pending.handed = true;
        Some(TargetRequest {
            action: pending.action.clone(),
            ticket: pending.ticket.clone(),
        })
    }

    /// Reconcile ordinary teardown and discovery before acknowledging the real
    /// native outcome. This method never drains later protocol commands.
    pub fn complete_target_request(
        &mut self,
        request: TargetRequest,
        result: Result<TargetOutcome, String>,
        pages: &mut [(&str, &mut App)],
    ) -> Result<(), String> {
        let pending = self
            .target_request
            .as_ref()
            .ok_or("No native target request is pending")?;
        if !pending.handed || !Arc::ptr_eq(&pending.ticket, &request.ticket) {
            return Err("Native target request does not belong to this pending handoff".into());
        }
        let pending = self.target_request.take().unwrap();
        if let Some(ref ctx_id) = pending.browser_context_id {
            for (tid, _) in pages.iter() {
                if !pending.before.iter().any(|b| b == tid) {
                    self.target_contexts
                        .insert((*tid).to_owned(), ctx_id.clone());
                }
            }
        }
        if let Err(error) = self.reconcile_pages(pages) {
            self.reply(
                &pending.route,
                pending.id,
                Err(failed(format!("Invalid native target roster: {error}"))),
            );
            return Err(error);
        }
        for (target, app) in pages.iter_mut() {
            self.flush_page_events(target, app);
        }
        let same_roster = |expected: &[String]| {
            expected.len() == self.live_targets.len()
                && expected
                    .iter()
                    .all(|target| self.live_targets.contains(target))
        };
        let outcome = match (&pending.action, result) {
            (_, Err(error)) if same_roster(&pending.before) => {
                self.reply(
                    &pending.route,
                    pending.id,
                    Err(failed(crate::cdp::bounded_text(&error, 512))),
                );
                return Ok(());
            }
            (TargetAction::Create { .. }, Ok(TargetOutcome::Created(target)))
                if !pending.before.contains(&target)
                    && self.live_targets.contains(&target)
                    && self.live_targets.len() == pending.before.len() + 1
                    && pending
                        .before
                        .iter()
                        .all(|id| self.live_targets.contains(id)) =>
            {
                json!({"targetId":target})
            }
            (TargetAction::Close { target }, Ok(TargetOutcome::Closed)) => {
                let expected: Vec<_> = pending
                    .before
                    .iter()
                    .filter(|id| *id != target)
                    .cloned()
                    .collect();
                if !same_roster(&expected) {
                    let error = "Native close outcome does not match the live target roster";
                    self.reply(&pending.route, pending.id, Err(failed(error)));
                    return Err(error.into());
                }
                json!({"success":true})
            }
            (TargetAction::Activate { target }, Ok(TargetOutcome::Activated))
                if self.live_targets.contains(target) && same_roster(&pending.before) =>
            {
                json!({})
            }
            _ => {
                let error =
                    "Native target outcome does not match the requested action and live roster";
                self.reply(&pending.route, pending.id, Err(failed(error)));
                return Err(error.into());
            }
        };
        self.reply(&pending.route, pending.id, Ok(outcome));
        Ok(())
    }

    fn reconcile_clients(&mut self) -> Vec<u64> {
        let clients = self.server.client_ids();
        let dead_routes: Vec<_> = self
            .scopes
            .keys()
            .filter(|route| !clients.contains(&route.client))
            .cloned()
            .collect();
        for route in &dead_routes {
            self.runtime.revoke(route);
        }
        self.scopes
            .retain(|route, _| clients.contains(&route.client));
        self.browser_sessions.retain(|_, c| clients.contains(c));
        self.auto_attach_clients.retain(|c, _| clients.contains(c));
        self.discover_clients.retain(|c| clients.contains(c));
        self.pending.retain(|p| clients.contains(&p.route.client));
        self.deferred.retain(|c| clients.contains(&c.client));
        clients
    }

    fn publish_pages(&self, pages: &[(&str, &mut App)]) -> Result<(), String> {
        self.server.update_pages(
            &pages
                .iter()
                .map(|(id, app)| PageInfo {
                    id: (*id).to_owned(),
                    title: crate::cdp::bounded_text(&app.document.title, 4096),
                    url: crate::cdp::bounded_text(&app.page_url, 16 * 1024),
                })
                .collect::<Vec<_>>(),
        )
    }

    fn cancel_pending(&mut self, route: &Route, reason: &str) {
        for pending in std::mem::take(&mut self.pending) {
            if &pending.route == route {
                self.reply(route, pending.id, Err(failed(reason)));
            } else {
                self.pending.push(pending);
            }
        }
    }
    fn reply(&self, route: &Route, id: Value, result: Reply) {
        let mut message = match result {
            Ok(result) => json!({"id":id,"result":result}),
            Err((code, message)) => json!({"id":id,"error":{"code":code,"message":message}}),
        };
        if let Some(session) = &route.session {
            message["sessionId"] = json!(session);
        }
        self.server.send(route.client, message);
    }
    fn deliver_runtime(&self, deliveries: Vec<runtime::Delivery>) {
        for delivery in deliveries {
            match delivery {
                runtime::Delivery::Reply { route, id, result } => self.reply(&route, id, result),
                runtime::Delivery::Event {
                    route,
                    method,
                    params,
                } => self.event(&route, method, params),
            }
        }
    }
    fn event(&self, route: &Route, method: &str, params: Value) {
        let mut message = json!({"method":method,"params":params});
        if let Some(session) = &route.session {
            message["sessionId"] = json!(session);
        }
        self.server.send(route.client, message);
    }
    #[cfg(test)]
    fn flush_events(&mut self, app: &mut App) {
        self.flush_page_events(TARGET, app);
    }
    fn flush_page_events(&mut self, target: &str, app: &mut App) {
        let deliveries = self.runtime.poll(target, app);
        self.deliver_runtime(deliveries);
        let mut saw_load_complete = false;
        let mut net_events =
            std::collections::VecDeque::from(std::mem::take(&mut app.cdp_network_events));
        for event in std::mem::take(&mut app.cdp_events) {
            match event {
                Event::DocumentUpdated => {
                    for scope in self
                        .scopes
                        .values_mut()
                        .filter(|scope| scope.target == target)
                    {
                        scope.pressed = None;
                    }
                    for (route, scope) in &self.scopes {
                        if scope.target == target && scope.dom {
                            self.event(route, "DOM.documentUpdated", json!({}));
                        }
                    }
                }
                Event::Started => {
                    for (route, scope) in &self.scopes {
                        if scope.target == target && scope.page {
                            let fid = scope_frame_id(target, scope.auto_attached);
                            if scope.auto_attached {
                                self.event(
                                    route,
                                    "Page.frameRequestedNavigation",
                                    json!({
                                        "frameId": fid,
                                        "reason": "other",
                                        "url": app.address,
                                        "disposition": "currentTab",
                                    }),
                                );
                            }
                            self.event(route, "Page.frameStartedLoading", json!({"frameId":fid}));
                        }
                    }
                    while matches!(
                        net_events.front(),
                        Some(NetworkEvent::DocumentRequest { .. })
                    ) {
                        if let Some(ne) = net_events.pop_front() {
                            self.emit_network_event(target, app.page_loader, &app.page_url, ne);
                        }
                    }
                }
                Event::Finished { generation, error } => {
                    while matches!(
                        net_events.front(),
                        Some(
                            NetworkEvent::DocumentRequest { .. }
                                | NetworkEvent::DocumentResponse { .. }
                                | NetworkEvent::DocumentFailed { .. }
                                | NetworkEvent::Subresources(_)
                        )
                    ) {
                        if let Some(ne) = net_events.pop_front() {
                            self.emit_network_event(target, app.page_loader, &app.page_url, ne);
                        }
                    }
                    let pending = std::mem::take(&mut self.pending);
                    for p in pending {
                        if p.target == target && p.generation == generation {
                            let auto = self.scopes.get(&p.route).is_some_and(|s| s.auto_attached);
                            let fid = scope_frame_id(target, auto);
                            let mut result =
                                json!({"frameId":fid,"loaderId":generation.to_string()});
                            if let Some(error) = &error {
                                result["errorText"] = json!(error);
                            }
                            self.reply(&p.route, p.id, Ok(result));
                        } else {
                            self.pending.push(p);
                        }
                    }
                    for (route, scope) in &self.scopes {
                        if scope.target == target && scope.page {
                            let fid = scope_frame_id(target, scope.auto_attached);
                            self.event(route, "Page.frameStoppedLoading", json!({"frameId":fid}));
                        }
                    }
                }
                Event::Committed { frame } => {
                    while matches!(
                        net_events.front(),
                        Some(
                            NetworkEvent::DocumentRequest { .. }
                                | NetworkEvent::DocumentResponse { .. }
                                | NetworkEvent::DocumentFailed { .. }
                        )
                    ) {
                        if let Some(ne) = net_events.pop_front() {
                            self.emit_network_event(target, app.page_loader, &app.page_url, ne);
                        }
                    }
                    let timestamp = Instant::now()
                        .saturating_duration_since(self.started)
                        .as_secs_f64();
                    let loader_id = frame
                        .get("loaderId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    for scope in self
                        .scopes
                        .values_mut()
                        .filter(|scope| scope.target == target)
                    {
                        scope.pressed = None;
                    }
                    for (route, scope) in &self.scopes {
                        if scope.target != target {
                            continue;
                        }
                        let fid = scope_frame_id(target, scope.auto_attached);
                        let mut f = frame.clone();
                        f["id"] = json!(fid);
                        if scope.dom {
                            self.event(route, "DOM.documentUpdated", json!({}));
                        }
                        if scope.page {
                            self.event(
                                route,
                                "Page.frameNavigated",
                                json!({"frame":f,"type":"Navigation"}),
                            );
                            if scope.lifecycle_events {
                                for name in ["init", "commit"] {
                                    self.event(
                                        route,
                                        "Page.lifecycleEvent",
                                        json!({
                                            "frameId": fid,
                                            "loaderId": loader_id,
                                            "name": name,
                                            "timestamp": timestamp,
                                        }),
                                    );
                                }
                            }
                        }
                    }
                    while matches!(net_events.front(), Some(NetworkEvent::Subresources(_))) {
                        if let Some(ne) = net_events.pop_front() {
                            self.emit_network_event(target, app.page_loader, &app.page_url, ne);
                        }
                    }
                }
                Event::DomContentLoaded { at } | Event::LoadComplete { at } => {
                    while matches!(net_events.front(), Some(NetworkEvent::Subresources(_))) {
                        if let Some(ne) = net_events.pop_front() {
                            self.emit_network_event(target, app.page_loader, &app.page_url, ne);
                        }
                    }
                    let is_dcl = matches!(event, Event::DomContentLoaded { .. });
                    if !is_dcl {
                        saw_load_complete = true;
                    }
                    let method = if is_dcl {
                        "Page.domContentEventFired"
                    } else {
                        "Page.loadEventFired"
                    };
                    let lifecycle_name = if is_dcl { "DOMContentLoaded" } else { "load" };
                    let timestamp = at.saturating_duration_since(self.started).as_secs_f64();
                    let loader_id = app.page_loader.to_string();
                    for (route, scope) in &self.scopes {
                        if scope.target == target && scope.page {
                            self.event(route, method, json!({"timestamp":timestamp}));
                            if scope.lifecycle_events {
                                let fid = scope_frame_id(target, scope.auto_attached);
                                self.event(
                                    route,
                                    "Page.lifecycleEvent",
                                    json!({
                                        "frameId": fid,
                                        "loaderId": loader_id,
                                        "name": lifecycle_name,
                                        "timestamp": timestamp,
                                    }),
                                );
                            }
                        }
                    }
                }
            }
        }
        while let Some(net_event) = net_events.pop_front() {
            self.emit_network_event(target, app.page_loader, &app.page_url, net_event);
        }
        let pending = std::mem::take(&mut self.pending);
        for p in pending {
            if p.target == target && p.generation != app.generation {
                let auto = self.scopes.get(&p.route).is_some_and(|s| s.auto_attached);
                let fid = scope_frame_id(target, auto);
                self.reply(
                    &p.route,
                    p.id,
                    Ok(json!({"frameId":fid,"errorText":"net::ERR_ABORTED: superseded navigation"})),
                );
            } else {
                self.pending.push(p);
            }
        }
        if saw_load_complete {
            let deliveries = self.runtime.poll(target, app);
            self.deliver_runtime(deliveries);
        }
    }

    fn emit_network_event(
        &mut self,
        target: &str,
        page_loader: u64,
        page_url: &str,
        net_event: NetworkEvent,
    ) {
        match net_event {
            NetworkEvent::DocumentRequest {
                request_id,
                url,
                method,
            } => {
                let ts = Instant::now()
                    .saturating_duration_since(self.started)
                    .as_secs_f64();
                let wall = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                for (route, scope) in &self.scopes {
                    if scope.target == target && scope.network {
                        let fid = scope_frame_id(target, scope.auto_attached);
                        self.event(
                            route,
                            "Network.requestWillBeSent",
                            json!({
                                "requestId": request_id,
                                "loaderId": request_id,
                                "documentURL": url,
                                "request": {
                                    "url": url,
                                    "method": method,
                                    "headers": {},
                                },
                                "timestamp": ts,
                                "wallTime": wall,
                                "initiator": {"type": "other"},
                                "type": "Document",
                                "frameId": fid,
                            }),
                        );
                    }
                }
            }
            NetworkEvent::DocumentResponse {
                request_id,
                url,
                status,
                mime_type,
                bytes,
            } => {
                let ts = Instant::now()
                    .saturating_duration_since(self.started)
                    .as_secs_f64();
                for (route, scope) in &self.scopes {
                    if scope.target == target && scope.network {
                        let fid = scope_frame_id(target, scope.auto_attached);
                        self.event(
                            route,
                            "Network.responseReceived",
                            json!({
                                "requestId": request_id,
                                "loaderId": request_id,
                                "timestamp": ts,
                                "type": "Document",
                                "response": {
                                    "url": url,
                                    "status": status,
                                    "statusText": status_text(status),
                                    "headers": {"content-type": mime_type},
                                    "mimeType": mime_type,
                                    "protocol": "http/1.1",
                                },
                                "frameId": fid,
                            }),
                        );
                        self.event(
                            route,
                            "Network.loadingFinished",
                            json!({
                                "requestId": request_id,
                                "timestamp": ts,
                                "encodedDataLength": bytes,
                            }),
                        );
                    }
                }
            }
            NetworkEvent::DocumentFailed { request_id, error } => {
                let ts = Instant::now()
                    .saturating_duration_since(self.started)
                    .as_secs_f64();
                for (route, scope) in &self.scopes {
                    if scope.target == target && scope.network {
                        self.event(
                            route,
                            "Network.loadingFailed",
                            json!({
                                "requestId": request_id,
                                "timestamp": ts,
                                "type": "Document",
                                "errorText": error,
                            }),
                        );
                    }
                }
            }
            NetworkEvent::Subresources(timings) => {
                let ts = Instant::now()
                    .saturating_duration_since(self.started)
                    .as_secs_f64();
                let wall = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                let loader_id = page_loader.to_string();
                for timing in timings {
                    self.next_subresource_id += 1;
                    let req_id = format!("sub-{}", self.next_subresource_id);
                    let res_type = match timing.kind {
                        "stylesheet" => "Stylesheet",
                        "image" => "Image",
                        "script" => "Script",
                        "font" => "Font",
                        _ => "Other",
                    };
                    let mime = if timing.content_type.is_empty() {
                        match timing.kind {
                            "stylesheet" => "text/css",
                            "image" => "image/png",
                            "script" => "text/javascript",
                            "font" => "font/woff",
                            _ => "application/octet-stream",
                        }
                    } else {
                        timing.content_type.as_str()
                    };
                    for (route, scope) in &self.scopes {
                        if scope.target != target || !scope.network {
                            continue;
                        }
                        let fid = scope_frame_id(target, scope.auto_attached);
                        self.event(
                            route,
                            "Network.requestWillBeSent",
                            json!({
                                "requestId": req_id,
                                "loaderId": loader_id,
                                "documentURL": page_url,
                                "request": {
                                    "url": timing.url,
                                    "method": "GET",
                                    "headers": {},
                                },
                                "timestamp": ts,
                                "wallTime": wall,
                                "initiator": {"type": "parser"},
                                "type": res_type,
                                "frameId": fid,
                            }),
                        );
                        if let Some(status) = timing.status {
                            self.event(
                                route,
                                "Network.responseReceived",
                                json!({
                                    "requestId": req_id,
                                    "loaderId": loader_id,
                                    "timestamp": ts,
                                    "type": res_type,
                                    "response": {
                                        "url": timing.url,
                                        "status": status,
                                        "statusText": status_text(status),
                                        "headers": {"content-type": mime},
                                        "mimeType": mime,
                                        "protocol": "http/1.1",
                                    },
                                    "frameId": fid,
                                }),
                            );
                            self.event(
                                route,
                                "Network.loadingFinished",
                                json!({
                                    "requestId": req_id,
                                    "timestamp": ts,
                                    "encodedDataLength": timing.bytes,
                                }),
                            );
                        } else {
                            self.event(
                                route,
                                "Network.loadingFailed",
                                json!({
                                    "requestId": req_id,
                                    "timestamp": ts,
                                    "type": res_type,
                                    "errorText": timing.error.as_deref().unwrap_or("Failed to load resource"),
                                }),
                            );
                        }
                    }
                }
            }
        }
    }

    fn target_info(&self, target: &str, app: &App) -> Value {
        let ctx_id = self
            .target_contexts
            .get(target)
            .map(String::as_str)
            .unwrap_or("default-context");
        json!({
            "targetId": target,
            "type": "page",
            "title": crate::cdp::bounded_text(&app.document.title, 4096),
            "url": crate::cdp::bounded_text(&app.page_url, 16 * 1024),
            "attached": self.scopes.values().any(|scope| scope.target == target)
                || self.server.page_clients().iter().any(|(_, id)| id == target),
            "canAccessOpener": false,
            "browserContextId": ctx_id,
        })
    }

    fn is_browser_root_route(&self, route: &Route, browser: bool) -> bool {
        if !browser {
            return false;
        }
        match &route.session {
            None => true,
            Some(s) => self.browser_sessions.get(s) == Some(&route.client),
        }
    }

    #[cfg(test)]
    fn command(&mut self, app: &mut App, command: Command) {
        self.command_pages(&mut [(TARGET, app)], command);
    }
    #[cfg(test)]
    fn command_pages(&mut self, pages: &mut [(&str, &mut App)], command: Command) {
        self.command_pages_mode(pages, command, false);
    }
    fn command_pages_mode(
        &mut self,
        pages: &mut [(&str, &mut App)],
        command: Command,
        target_host: bool,
    ) {
        // A frame may have been queued before its transport disconnected. Do
        // not let that stale frame recreate a revoked scope or worker owner.
        // Reconcile every command, not just the beginning of a native frame.
        if !self.reconcile_clients().contains(&command.client) {
            return;
        }
        let message = &command.message;
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let route = Route {
            client: command.client,
            session: message
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_string),
        };
        if (id.as_i64().is_none() && id.as_u64().is_none())
            || message.get("method").and_then(Value::as_str).is_none()
            || message.get("sessionId").is_some_and(|s| !s.is_string())
        {
            self.reply(
                &route,
                id,
                Err((
                    -32600,
                    "Expected integer id, method string, and optional sessionId string".into(),
                )),
            );
            return;
        }
        let known_browser_session = route
            .session
            .as_ref()
            .is_some_and(|s| self.browser_sessions.get(s) == Some(&route.client));
        if route.session.is_some()
            && (!command.browser || (!self.scopes.contains_key(&route) && !known_browser_session))
        {
            self.reply(&route, id, Err(failed("Unknown or detached sessionId")));
            return;
        }
        let method = message["method"].as_str().unwrap();
        let params = message.get("params").cloned().unwrap_or(json!({}));
        if target_mutation(method) {
            let action =
                self.validate_target_action(pages, &route, command.browser, method, &params);
            self.queue_target_request(pages, route, id, target_host, action);
            return;
        }
        if method == "Browser.getVersion" {
            self.reply(&route, id, version(&params));
            return;
        }
        if self.is_browser_root_route(&route, command.browser) {
            match method {
                "Browser.close" => {
                    let res = keys(&params, &[]).map(|()| {
                        self.close_requested = true;
                        json!({})
                    });
                    self.reply(&route, id, res);
                    return;
                }
                "Browser.setDownloadBehavior" => {
                    let res = (|| -> Reply {
                        keys(
                            &params,
                            &[
                                "behavior",
                                "browserContextId",
                                "downloadPath",
                                "eventsEnabled",
                            ],
                        )?;
                        let behavior = string(&params, "behavior")?.to_owned();
                        if !matches!(
                            behavior.as_str(),
                            "deny" | "allow" | "allowAndName" | "default"
                        ) {
                            return Err(invalid("Unsupported download behavior"));
                        }
                        let download_path = params
                            .get("downloadPath")
                            .map(|v| {
                                v.as_str()
                                    .map(str::to_owned)
                                    .ok_or_else(|| invalid("downloadPath must be a string"))
                            })
                            .transpose()?;
                        let events_enabled = boolean(&params, "eventsEnabled", false)?;
                        self.download_behavior = Some(DownloadBehaviorConfig {
                            behavior,
                            download_path,
                            events_enabled,
                        });
                        Ok(json!({}))
                    })();
                    self.reply(&route, id, res);
                    return;
                }
                "Browser.grantPermissions" | "Browser.resetPermissions" => {
                    self.reply(
                        &route,
                        id,
                        params
                            .as_object()
                            .ok_or_else(|| invalid("params must be an object"))
                            .map(|_| json!({})),
                    );
                    return;
                }
                "Browser.getWindowForTarget" => {
                    let (w, h) = pages
                        .first()
                        .map(|(_, a)| (a.width, a.height))
                        .unwrap_or((1280, 720));
                    let res = keys(&params, &["targetId"]).map(|()| {
                        json!({
                            "windowId": 1,
                            "bounds": {
                                "left": 0,
                                "top": 0,
                                "width": w,
                                "height": h,
                                "windowState": "normal",
                            }
                        })
                    });
                    self.reply(&route, id, res);
                    return;
                }
                "Browser.getWindowBounds" => {
                    let (w, h) = pages
                        .first()
                        .map(|(_, a)| (a.width, a.height))
                        .unwrap_or((1280, 720));
                    let res = keys(&params, &["windowId"]).map(|()| {
                        json!({
                            "bounds": {
                                "left": 0,
                                "top": 0,
                                "width": w,
                                "height": h,
                                "windowState": "normal",
                            }
                        })
                    });
                    self.reply(&route, id, res);
                    return;
                }
                "Browser.setWindowBounds" => {
                    let res = keys(&params, &["windowId", "bounds"]).map(|()| json!({}));
                    self.reply(&route, id, res);
                    return;
                }
                "Target.attachToBrowserTarget" => {
                    let res = keys(&params, &[]).map(|()| {
                        let s = format!("browser-session-{}", self.next_session);
                        self.next_session += 1;
                        self.browser_sessions.insert(s.clone(), route.client);
                        json!({"sessionId": s})
                    });
                    self.reply(&route, id, res);
                    return;
                }
                "Target.setAutoAttach" => {
                    let res = (|| -> Reply {
                        keys(
                            &params,
                            &["autoAttach", "waitForDebuggerOnStart", "flatten", "filter"],
                        )?;
                        let auto_attach = boolean(&params, "autoAttach", false)?;
                        let wait = boolean(&params, "waitForDebuggerOnStart", false)?;
                        let _ = boolean(&params, "flatten", true)?;
                        if auto_attach {
                            self.auto_attach_clients.insert(route.client, wait);
                            let mut attached = Vec::new();
                            for (target, app) in pages.iter() {
                                let already = self.scopes.iter().any(|(r, s)| {
                                    r.client == route.client
                                        && s.auto_attached
                                        && s.target == *target
                                });
                                if !already {
                                    let session = format!("session-{}", self.next_session);
                                    self.next_session += 1;
                                    let sroute = Route {
                                        client: route.client,
                                        session: Some(session.clone()),
                                    };
                                    self.scopes.insert(
                                        sroute.clone(),
                                        Scope {
                                            target: (*target).to_owned(),
                                            auto_attached: true,
                                            ..Scope::default()
                                        },
                                    );
                                    self.runtime.set_auto_attached(&sroute, true);
                                    attached.push((session, self.target_info(target, app)));
                                }
                            }
                            for (session, info) in attached {
                                self.event(
                                    &Route {
                                        client: route.client,
                                        session: None,
                                    },
                                    "Target.attachedToTarget",
                                    json!({
                                        "sessionId": session,
                                        "targetInfo": info,
                                        "waitingForDebugger": wait,
                                    }),
                                );
                            }
                        } else {
                            self.auto_attach_clients.remove(&route.client);
                        }
                        Ok(json!({}))
                    })();
                    self.reply(&route, id, res);
                    return;
                }
                "Target.setDiscoverTargets" => {
                    let res = (|| -> Reply {
                        keys(&params, &["discover", "filter"])?;
                        let discover = boolean(&params, "discover", false)?;
                        if discover {
                            let newly = self.discover_clients.insert(route.client);
                            if newly {
                                for (target, app) in pages.iter() {
                                    self.event(
                                        &Route {
                                            client: route.client,
                                            session: None,
                                        },
                                        "Target.targetCreated",
                                        json!({"targetInfo": self.target_info(target, app)}),
                                    );
                                }
                            }
                        } else {
                            self.discover_clients.remove(&route.client);
                        }
                        Ok(json!({}))
                    })();
                    self.reply(&route, id, res);
                    return;
                }
                "Target.createBrowserContext" => {
                    let res = keys(
                        &params,
                        &[
                            "disposeOnDetach",
                            "proxyServer",
                            "proxyBypassList",
                            "originsWithUniversalNetworkAccess",
                        ],
                    )
                    .map(|()| {
                        let cid = format!("context-{}", self.next_context_id);
                        self.next_context_id += 1;
                        self.browser_contexts.insert(cid.clone());
                        json!({"browserContextId": cid})
                    });
                    self.reply(&route, id, res);
                    return;
                }
                "Target.disposeBrowserContext" => {
                    let res = (|| -> Reply {
                        keys(&params, &["browserContextId"])?;
                        let cid = string(&params, "browserContextId")?;
                        self.browser_contexts.remove(cid);
                        Ok(json!({}))
                    })();
                    self.reply(&route, id, res);
                    return;
                }
                "Target.getBrowserContexts" => {
                    let res = keys(&params, &[]).map(|()| {
                        let list: Vec<String> = self.browser_contexts.iter().cloned().collect();
                        json!({"browserContextIds": list})
                    });
                    self.reply(&route, id, res);
                    return;
                }
                "Storage.getCookies" => {
                    let cookies = pages
                        .first()
                        .map(|(_, a)| a.session.cdp_cookies())
                        .unwrap_or_default();
                    let res =
                        keys(&params, &["browserContextId"]).map(|()| json!({"cookies": cookies}));
                    self.reply(&route, id, res);
                    return;
                }
                "Storage.setCookies" => {
                    let res = keys(&params, &["cookies", "browserContextId"]).map(|()| json!({}));
                    self.reply(&route, id, res);
                    return;
                }
                "Storage.clearCookies" => {
                    let res = keys(&params, &["browserContextId"]).map(|()| {
                        for (_, a) in pages.iter_mut() {
                            a.session.clear_cookies();
                        }
                        json!({})
                    });
                    self.reply(&route, id, res);
                    return;
                }
                _ => {}
            }
        }
        if method == "Target.getTargets" {
            let result = keys(&params, &["filter"]).map(|()| {
                json!({
                    "targetInfos": pages
                        .iter()
                        .map(|(target, app)| self.target_info(target, app))
                        .collect::<Vec<_>>()
                })
            });
            self.reply(&route, id, result);
            return;
        }
        if method == "Target.getTargetInfo"
            && params.get("targetId").is_none()
            && self.is_browser_root_route(&route, command.browser)
            && self.auto_attach_clients.contains_key(&route.client)
        {
            let res = keys(&params, &[]).map(|()| {
                json!({
                    "targetInfo": {
                        "targetId": "browser-1",
                        "type": "browser",
                        "title": "",
                        "url": "",
                        "attached": true,
                        "canAccessOpener": false,
                    }
                })
            });
            self.reply(&route, id, res);
            return;
        }
        let routed = self
            .scopes
            .get(&route)
            .map(|scope| scope.target.clone())
            .or(command.target);
        let target: Result<String, (i32, String)> = match method {
            "Target.attachToTarget" => string(&params, "targetId").map(str::to_owned),
            "Target.getTargetInfo" if params.get("targetId").is_some() => {
                string(&params, "targetId").map(str::to_owned)
            }
            "Target.getTargetInfo" => routed
                .or_else(|| (pages.len() == 1).then(|| pages[0].0.to_owned()))
                .ok_or_else(|| {
                    invalid(
                        "targetId is required on a browser endpoint with zero or multiple pages",
                    )
                }),
            "Target.detachFromTarget" => string(&params, "sessionId").and_then(|session| {
                if self.browser_sessions.get(session) == Some(&route.client) {
                    return Ok("__browser__".to_owned());
                }
                self.scopes
                    .get(&Route {
                        client: route.client,
                        session: Some(session.into()),
                    })
                    .map(|scope| scope.target.clone())
                    .ok_or_else(|| failed("Unknown sessionId"))
            }),
            _ if page_method(method) => routed.ok_or_else(|| {
                failed("Page commands require an attached sessionId on the browser endpoint")
            }),
            _ => Err((-32601, format!("{method} is not implemented by mgbrowser"))),
        };
        let target = match target {
            Ok(target) => target,
            Err(error) => {
                self.reply(&route, id, Err(error));
                return;
            }
        };
        if target == "__browser__" && method == "Target.detachFromTarget" {
            let res = (|| -> Reply {
                keys(&params, &["sessionId", "targetId"])?;
                let s = string(&params, "sessionId")?;
                self.browser_sessions.remove(s);
                self.event(
                    &Route {
                        client: route.client,
                        session: None,
                    },
                    "Target.detachedFromTarget",
                    json!({"sessionId": s, "targetId": "browser-1"}),
                );
                Ok(json!({}))
            })();
            self.reply(&route, id, res);
            return;
        }
        let Some((_, app)) = pages.iter_mut().find(|(id, _)| *id == target) else {
            self.reply(&route, id, Err(failed("Unknown or closed target")));
            return;
        };
        if method == "Page.bringToFront" {
            // The page route, never a caller-supplied targetId, selects the tab.
            let action = keys(&params, &[]).map(|()| (TargetAction::Activate { target }, None));
            self.queue_target_request(pages, route, id, target_host, action);
            return;
        }
        if runtime::recognizes(method)
            || method == "Page.createIsolatedWorld"
            || method == "DOM.resolveNode"
        {
            if command.browser && route.session.is_none() {
                self.reply(
                    &route,
                    id,
                    Err(failed(
                        "Page commands require an attached sessionId on the browser endpoint",
                    )),
                );
                return;
            }
            let scope = self.scopes.entry(route.clone()).or_insert_with(|| Scope {
                target: target.clone(),
                ..Scope::default()
            });
            if scope.target != target {
                self.reply(&route, id, Err(failed("Session target mismatch")));
                return;
            }
            let auto_attached = scope.auto_attached;
            let deliveries = if method == "Page.createIsolatedWorld" {
                let valid = (|| -> Result<String, (i32, String)> {
                    keys(
                        &params,
                        &[
                            "frameId",
                            "worldName",
                            "grantUniveralAccess",
                            "grantUniversalAccess",
                        ],
                    )?;
                    let fid = scope_frame_id(&target, auto_attached);
                    if params.get("frameId").is_some() && string(&params, "frameId")? != fid {
                        return Err(failed("Unknown frameId"));
                    }
                    let world_name = params
                        .get("worldName")
                        .and_then(Value::as_str)
                        .unwrap_or("isolated")
                        .to_owned();
                    Ok(world_name)
                })();
                match valid {
                    Ok(world_name) => self
                        .runtime
                        .create_isolated_world(&target, *app, &route, id, world_name),
                    Err(err) => vec![runtime::Delivery::Reply {
                        route: route.clone(),
                        id,
                        result: Err(err),
                    }],
                }
            } else if method == "DOM.resolveNode" {
                let valid = (|| -> Result<(usize, Option<u32>, Option<String>), (i32, String)> {
                    keys(
                        &params,
                        &[
                            "nodeId",
                            "backendNodeId",
                            "objectGroup",
                            "executionContextId",
                        ],
                    )?;
                    let node = if params.get("nodeId").is_some() {
                        app.node_index(&params)?
                    } else if let Some(bid) = params.get("backendNodeId").and_then(Value::as_u64) {
                        app.backend_node_index(bid)?
                    } else {
                        return Err(invalid("nodeId or backendNodeId is required"));
                    };
                    let ctx_id = match params.get("executionContextId") {
                        None => None,
                        Some(v) => Some(
                            v.as_u64()
                                .and_then(|n| u32::try_from(n).ok())
                                .ok_or_else(|| invalid("executionContextId must be a u32"))?,
                        ),
                    };
                    let group = match params.get("objectGroup") {
                        None => None,
                        Some(v) => Some(
                            v.as_str()
                                .ok_or_else(|| invalid("objectGroup must be a string"))?
                                .to_owned(),
                        ),
                    };
                    Ok((node, ctx_id, group))
                })();
                match valid {
                    Ok((node, ctx_id, group)) => self
                        .runtime
                        .resolve_node(&target, *app, &route, id, node, ctx_id, group),
                    Err(err) => vec![runtime::Delivery::Reply {
                        route: route.clone(),
                        id,
                        result: Err(err),
                    }],
                }
            } else {
                // Coalesce host resize events until the worker is needed.
                if matches!(method, "Runtime.evaluate" | "Runtime.callFunctionOn") {
                    app.sync_device_metrics();
                }
                self.runtime
                    .command(&target, *app, &route, id, method, &params)
            };
            self.deliver_runtime(deliveries);
            return;
        }
        let post_lifecycle = if method == "Page.setLifecycleEventsEnabled"
            && boolean(&params, "enabled", false).unwrap_or(false)
            && !app.loading
            && !app.page_url.is_empty()
        {
            let auto = self.scopes.get(&route).is_some_and(|s| s.auto_attached);
            Some((
                scope_frame_id(&target, auto),
                app.page_loader.to_string(),
                Instant::now()
                    .saturating_duration_since(self.started)
                    .as_secs_f64(),
            ))
        } else {
            None
        };
        let before = app.paste_destination();
        let result = self.dispatch_page(app, &target, &route, command.browser, method, &params);
        app.after_protocol_input(before);
        match result {
            Ok(result) if method == "Page.navigate" => {
                if result.get("errorText").is_some() || !app.loading {
                    self.reply(&route, id, Ok(result));
                } else {
                    self.pending.push(Pending {
                        target,
                        route,
                        id,
                        generation: app.generation,
                    });
                }
            }
            result => {
                let is_ok = result.is_ok();
                self.reply(&route, id, result);
                if is_ok && let Some((fid, loader_id, ts)) = post_lifecycle {
                    for name in ["init", "DOMContentLoaded", "load"] {
                        self.event(
                            &route,
                            "Page.lifecycleEvent",
                            json!({
                                "frameId": fid,
                                "loaderId": loader_id,
                                "name": name,
                                "timestamp": ts,
                            }),
                        );
                    }
                }
            }
        }
    }

    fn queue_target_request(
        &mut self,
        pages: &[(&str, &mut App)],
        route: Route,
        id: Value,
        target_host: bool,
        action: Result<(TargetAction, Option<String>), (i32, String)>,
    ) {
        match action {
            Err(error) => self.reply(&route, id, Err(error)),
            Ok(_) if !target_host => self.reply(
                &route,
                id,
                Err(failed(
                    "Native target mutation host is unavailable in this embedding",
                )),
            ),
            Ok(_) if self.target_request.is_some() => self.reply(
                &route,
                id,
                Err(failed("Native target mutation is already pending")),
            ),
            Ok((action, browser_context_id)) => {
                self.target_request = Some(PendingTarget {
                    action,
                    ticket: Arc::new(()),
                    handed: false,
                    route,
                    id,
                    before: pages.iter().map(|(id, _)| (*id).to_owned()).collect(),
                    browser_context_id,
                })
            }
        }
    }

    fn validate_target_action(
        &self,
        pages: &[(&str, &mut App)],
        route: &Route,
        browser: bool,
        method: &str,
        params: &Value,
    ) -> Result<(TargetAction, Option<String>), (i32, String)> {
        if !self.is_browser_root_route(route, browser) {
            return Err(invalid(
                "Target mutation requires the browser endpoint without page sessionId",
            ));
        }
        let is_auto = self.auto_attach_clients.contains_key(&route.client);
        if method == "Target.createTarget" {
            if is_auto {
                keys(
                    params,
                    &[
                        "url",
                        "width",
                        "height",
                        "browserContextId",
                        "enableBeginFrameControl",
                        "newWindow",
                        "background",
                        "forTab",
                    ],
                )?;
            } else {
                keys(params, &["url"])?;
            }
            let ctx_id = match params.get("browserContextId") {
                None => None,
                Some(v) => {
                    let s = v
                        .as_str()
                        .ok_or_else(|| invalid("browserContextId must be a string"))?;
                    if s != "default-context" && !self.browser_contexts.contains(s) {
                        return Err(invalid("Unknown browserContextId"));
                    }
                    Some(s.to_owned())
                }
            };
            let value = string(params, "url")?;
            if value.len() > 16_384 {
                return Err(invalid("URL too long"));
            }
            let url = if value.is_empty() || value == "about:blank" {
                value.to_owned()
            } else {
                let url = url::Url::parse(value).map_err(|error| invalid(error.to_string()))?;
                if !matches!(url.scheme(), "http" | "https") {
                    return Err(invalid(
                        "Only empty, about:blank, HTTP and HTTPS targets are supported",
                    ));
                }
                url.to_string()
            };
            if pages.len() >= MAX_TARGETS {
                return Err(failed("CDP target limit is 16"));
            }
            return Ok((TargetAction::Create { url }, ctx_id));
        }
        keys(params, &["targetId"])?;
        let target = string(params, "targetId")?;
        if !pages.iter().any(|(id, _)| *id == target) {
            return Err(failed("Unknown or closed target"));
        }
        if method == "Target.closeTarget" {
            if pages.len() <= 1 && !self.allow_zero_targets {
                return Err(failed("Closing the final native tab is unsupported"));
            }
            Ok((
                TargetAction::Close {
                    target: target.to_owned(),
                },
                None,
            ))
        } else {
            Ok((
                TargetAction::Activate {
                    target: target.to_owned(),
                },
                None,
            ))
        }
    }
    #[cfg(test)]
    fn dispatch(
        &mut self,
        app: &mut App,
        route: &Route,
        browser: bool,
        method: &str,
        p: &Value,
    ) -> Reply {
        self.dispatch_page(app, TARGET, route, browser, method, p)
    }
    fn resolve_dom_node_index(
        &self,
        app: &App,
        target: &str,
        route: &Route,
        p: &Value,
    ) -> Result<usize, (i32, String)> {
        if p.get("nodeId").is_some() {
            app.node_index(p)
        } else if let Some(bid) = p.get("backendNodeId").and_then(Value::as_u64) {
            app.backend_node_index(bid)
        } else if let Some(oid) = p.get("objectId").and_then(Value::as_str) {
            let (t, g, node) = self
                .runtime
                .node_for_object(route, oid)
                .ok_or_else(|| failed("Could not find node with given objectId"))?;
            if t != target || g != app.generation || node >= app.document.nodes.len() {
                return Err(failed("Node with given objectId is stale"));
            }
            Ok(node)
        } else {
            Err(invalid("nodeId, backendNodeId, or objectId is required"))
        }
    }

    fn dispatch_page(
        &mut self,
        app: &mut App,
        target: &str,
        route: &Route,
        browser: bool,
        method: &str,
        p: &Value,
    ) -> Reply {
        // This synchronous page-only seam cannot hand native ownership back to
        // a host. Recognition still rejects explicitly, never as a fake success.
        if target_mutation(method) {
            self.validate_target_action(&[(target, app)], route, browser, method, p)?;
            return Err(failed(
                "Native target mutation host is unavailable in this embedding",
            ));
        }
        match method {
            "Browser.getVersion" => return version(p),
            "Target.getTargets" => {
                keys(p, &["filter"])?;
                return Ok(json!({"targetInfos":[self.target_info(target, app)]}));
            }
            "Target.getTargetInfo" => {
                keys(p, &["targetId"])?;
                if p.get("targetId").is_some() && string(p, "targetId")? != target {
                    return Err(failed("Unknown target"));
                }
                return Ok(json!({"targetInfo":self.target_info(target, app)}));
            }
            "Target.attachToTarget" => {
                keys(p, &["targetId", "flatten"])?;
                if !self.is_browser_root_route(route, browser) {
                    return Err(invalid("Attach on the browser endpoint without sessionId"));
                }
                if string(p, "targetId")? != target {
                    return Err(failed("Unknown target"));
                }
                if !boolean(p, "flatten", false)? {
                    return Err(invalid("Only flatten:true sessions are supported"));
                }
                if self
                    .scopes
                    .keys()
                    .filter(|r| r.client == route.client)
                    .count()
                    >= 8
                {
                    return Err(failed("Session limit reached"));
                }
                let session = format!("session-{}", self.next_session);
                self.next_session += 1;
                self.scopes.insert(
                    Route {
                        client: route.client,
                        session: Some(session.clone()),
                    },
                    Scope {
                        target: target.to_owned(),
                        parent_session: route.session.clone(),
                        ..Scope::default()
                    },
                );
                self.event(
                    route,
                    "Target.attachedToTarget",
                    json!({
                        "sessionId": session,
                        "targetInfo": self.target_info(target, app),
                        "waitingForDebugger": false,
                    }),
                );
                return Ok(json!({"sessionId":session}));
            }
            "Target.detachFromTarget" => {
                if self.auto_attach_clients.contains_key(&route.client) || route.session.is_some() {
                    keys(p, &["sessionId", "targetId"])?;
                } else {
                    keys(p, &["sessionId"])?;
                }
                if !self.is_browser_root_route(route, browser) {
                    return Err(invalid(
                        "Detach on the browser endpoint without outer sessionId",
                    ));
                }
                let session = string(p, "sessionId")?;
                let detached = Route {
                    client: route.client,
                    session: Some(session.into()),
                };
                let Some(removed) = self.scopes.remove(&detached) else {
                    return Err(failed("Unknown sessionId"));
                };
                self.runtime.revoke(&detached);
                self.cancel_pending(&detached, "Session detached");
                let include_target = removed.auto_attached
                    || removed.parent_session.is_some()
                    || self.auto_attach_clients.contains_key(&route.client);
                let payload = if include_target {
                    json!({"sessionId":session,"targetId":removed.target})
                } else {
                    json!({"sessionId":session})
                };
                let emit_route = Route {
                    client: route.client,
                    session: removed.parent_session.or_else(|| route.session.clone()),
                };
                self.event(&emit_route, "Target.detachedFromTarget", payload);
                return Ok(json!({}));
            }
            _ => {}
        }
        let recognized = page_method(method);
        if !recognized {
            return Err((-32601, format!("{method} is not implemented by mgbrowser")));
        }
        if browser && route.session.is_none() {
            return Err(failed(
                "Page commands require an attached sessionId on the browser endpoint",
            ));
        }
        let auto_attached = {
            let scope = self.scopes.entry(route.clone()).or_insert_with(|| Scope {
                target: target.to_owned(),
                ..Scope::default()
            });
            if scope.target != target {
                return Err(failed("Session target mismatch"));
            }
            scope.auto_attached
        };
        if runtime::recognizes(method)
            || method == "Page.createIsolatedWorld"
            || method == "DOM.resolveNode"
        {
            return Err(failed(
                "Runtime commands require the asynchronous worker broker",
            ));
        }
        let fid = scope_frame_id(target, auto_attached);
        match method {
            "Page.enable" | "Page.disable" => {
                keys(p, &["enableFileChooserOpenedEvent"])?;
                self.scopes.get_mut(route).unwrap().page = method.ends_with("enable");
                Ok(json!({}))
            }
            "Page.setLifecycleEventsEnabled" => {
                keys(p, &["enabled"])?;
                let enabled = boolean(p, "enabled", false)?;
                self.scopes.get_mut(route).unwrap().lifecycle_events = enabled;
                Ok(json!({}))
            }
            "Page.addScriptToEvaluateOnNewDocument" => {
                keys(
                    p,
                    &[
                        "source",
                        "worldName",
                        "includeCommandLineAPI",
                        "runImmediately",
                    ],
                )?;
                let source = string(p, "source")?.to_owned();
                let world_name = match p.get("worldName") {
                    None => None,
                    Some(v) => Some(
                        v.as_str()
                            .ok_or_else(|| invalid("worldName must be a string"))?
                            .to_owned(),
                    ),
                };
                let run_immediately = boolean(p, "runImmediately", false)?;
                let settled_gen =
                    (!app.loading && !app.page_url.is_empty()).then_some(app.generation);
                let identifier = self.runtime.add_preload_script(
                    route,
                    target,
                    source,
                    world_name,
                    settled_gen,
                    run_immediately,
                );
                Ok(json!({"identifier": identifier}))
            }
            "Page.removeScriptToEvaluateOnNewDocument" => {
                keys(p, &["identifier"])?;
                let identifier = string(p, "identifier")?;
                self.runtime.remove_preload_script(route, identifier);
                Ok(json!({}))
            }
            "Page.bringToFront" => {
                keys(p, &[])?;
                Err(failed(
                    "Native target activation host is unavailable in this embedding",
                ))
            }
            "Page.setBypassCSP" => {
                keys(p, &["enabled"])?;
                let _ = boolean(p, "enabled", false)?;
                Ok(json!({}))
            }
            "Page.setFontFamilies" => {
                p.as_object()
                    .ok_or_else(|| invalid("params must be an object"))?;
                Ok(json!({}))
            }
            "Page.setInterceptFileChooserDialog" => {
                keys(p, &["enabled", "cancel"])?;
                let _ = boolean(p, "enabled", false)?;
                Ok(json!({}))
            }
            "Page.getNavigationHistory" => {
                keys(p, &[])?;
                Ok(json!({
                    "currentIndex": 0,
                    "entries": [{
                        "id": 1,
                        "url": app.page_url,
                        "userTypedURL": app.page_url,
                        "title": app.document.title,
                        "transitionType": "typed",
                    }],
                }))
            }
            "Page.stopScreencast" | "Page.screencastFrameAck" => {
                p.as_object()
                    .ok_or_else(|| invalid("params must be an object"))?;
                Ok(json!({}))
            }
            "Target.setAutoAttach" => {
                keys(
                    p,
                    &["autoAttach", "waitForDebuggerOnStart", "flatten", "filter"],
                )?;
                Ok(json!({}))
            }
            "Browser.getWindowForTarget" => {
                keys(p, &["targetId"])?;
                Ok(json!({
                    "windowId": 1,
                    "bounds": {
                        "left": 0,
                        "top": 0,
                        "width": app.width,
                        "height": app.height,
                        "windowState": "normal",
                    }
                }))
            }
            "Browser.getWindowBounds" => {
                keys(p, &["windowId"])?;
                Ok(json!({
                    "bounds": {
                        "left": 0,
                        "top": 0,
                        "width": app.width,
                        "height": app.height,
                        "windowState": "normal",
                    }
                }))
            }
            "Browser.setWindowBounds" => {
                keys(p, &["windowId", "bounds"])?;
                Ok(json!({}))
            }
            "Network.enable" | "Network.disable" => {
                p.as_object()
                    .ok_or_else(|| invalid("params must be an object"))?;
                self.scopes.get_mut(route).unwrap().network = method.ends_with("enable");
                Ok(json!({}))
            }
            "Network.setExtraHTTPHeaders"
            | "Network.setUserAgentOverride"
            | "Network.setCacheDisabled"
            | "Network.emulateNetworkConditions"
            | "Network.emulateNetworkConditionsByRule"
            | "Network.setBypassServiceWorker"
            | "Network.setAttachDebugStack"
            | "Network.setCookie"
            | "Network.setCookies"
            | "Network.deleteCookies"
            | "Network.clearBrowserCookies"
            | "Network.clearBrowserCache" => {
                p.as_object()
                    .ok_or_else(|| invalid("params must be an object"))?;
                if method == "Network.clearBrowserCookies" {
                    app.session.clear_cookies();
                }
                Ok(json!({}))
            }
            "Network.getCookies" | "Network.getAllCookies" => {
                p.as_object()
                    .ok_or_else(|| invalid("params must be an object"))?;
                Ok(json!({"cookies": app.session.cdp_cookies()}))
            }
            "Network.getResponseBody" => {
                keys(p, &["requestId"])?;
                let _ = string(p, "requestId")?;
                Ok(json!({
                    "body": app.raw_page_html,
                    "base64Encoded": false,
                }))
            }
            "Storage.getCookies" => {
                keys(p, &["browserContextId"])?;
                Ok(json!({"cookies": app.session.cdp_cookies()}))
            }
            "Storage.setCookies" => {
                keys(p, &["cookies", "browserContextId"])?;
                Ok(json!({}))
            }
            "Storage.clearCookies" => {
                keys(p, &["browserContextId"])?;
                app.session.clear_cookies();
                Ok(json!({}))
            }
            "Log.enable"
            | "Log.disable"
            | "Log.clear"
            | "Log.startViolationsReport"
            | "Log.stopViolationsReport" => {
                p.as_object()
                    .ok_or_else(|| invalid("params must be an object"))?;
                Ok(json!({}))
            }
            "Security.enable" | "Security.disable" | "Security.setIgnoreCertificateErrors" => {
                p.as_object()
                    .ok_or_else(|| invalid("params must be an object"))?;
                Ok(json!({}))
            }
            "Emulation.setDeviceMetricsOverride" | "Emulation.clearDeviceMetricsOverride" => {
                if method == "Emulation.clearDeviceMetricsOverride" {
                    keys(p, &[])?;
                    app.clear_device_metrics();
                } else {
                    app.set_device_metrics(p)?;
                }
                app.sync_device_metrics();
                Ok(json!({}))
            }
            "Emulation.setFocusEmulationEnabled"
            | "Emulation.setEmulatedMedia"
            | "Emulation.setTouchEmulationEnabled"
            | "Emulation.setEmitTouchEventsForMouse"
            | "Emulation.setScriptExecutionDisabled"
            | "Emulation.setUserAgentOverride"
            | "Emulation.setLocaleOverride"
            | "Emulation.setTimezoneOverride"
            | "Emulation.setGeolocationOverride"
            | "Emulation.clearGeolocationOverride"
            | "Emulation.setDefaultBackgroundColorOverride"
            | "Emulation.setPageScaleFactor" => {
                p.as_object()
                    .ok_or_else(|| invalid("params must be an object"))?;
                Ok(json!({}))
            }
            "DOM.enable" | "DOM.disable" => {
                keys(p, &["includeWhitespace"])?;
                self.scopes.get_mut(route).unwrap().dom = method.ends_with("enable");
                Ok(json!({}))
            }
            "Page.navigate" => {
                if auto_attached {
                    keys(
                        p,
                        &[
                            "url",
                            "frameId",
                            "referrer",
                            "transitionType",
                            "referrerPolicy",
                        ],
                    )?;
                } else {
                    keys(p, &["url", "frameId"])?;
                }
                if p.get("frameId").is_some() && string(p, "frameId")? != fid {
                    return Err(failed("Unknown frameId"));
                }
                let url_str = string(p, "url")?;
                if url_str.len() > 16_384 {
                    return Err(invalid("URL too long"));
                }
                let nav_url = if auto_attached && url_str == "about:blank" {
                    "about:blank".to_owned()
                } else {
                    let parsed = url::Url::parse(url_str).map_err(|e| invalid(e.to_string()))?;
                    if !matches!(parsed.scheme(), "http" | "https") {
                        return Err(invalid("Only HTTP and HTTPS navigation is supported"));
                    }
                    parsed.to_string()
                };
                if app.inflight >= 2 {
                    return Err(failed("Navigation busy; two requests are still finishing"));
                }
                app.navigate(nav_url, None, true);
                if auto_attached {
                    Ok(json!({"frameId": fid, "loaderId": app.page_loader.to_string()}))
                } else {
                    Ok(json!({"frameId": fid}))
                }
            }
            "Page.reload" => {
                if auto_attached {
                    keys(p, &["ignoreCache", "scriptToEvaluateOnLoad", "loaderId"])?;
                } else {
                    keys(p, &["ignoreCache"])?;
                }
                boolean(p, "ignoreCache", false)?; // No persistent resource cache exists yet.
                if app.inflight >= 2 {
                    return Err(failed("Navigation busy"));
                }
                let reload_target = if app.loading {
                    &app.address
                } else {
                    &app.page_url
                };
                let url = url::Url::parse(reload_target).map_err(|e| failed(e.to_string()))?;
                if !matches!(url.scheme(), "http" | "https") {
                    return Err(failed("No HTTP(S) page to reload yet"));
                }
                app.navigate(url.to_string(), None, false);
                Ok(json!({}))
            }
            "Page.getFrameTree" => {
                keys(p, &[])?;
                Ok(json!({"frameTree":{"frame":frame_for(app, target, auto_attached)}}))
            }
            "Page.getLayoutMetrics" => {
                keys(p, &[])?;
                app.refresh_layout();
                Ok(app.metrics())
            }
            "Page.captureScreenshot" => {
                if auto_attached {
                    keys(
                        p,
                        &[
                            "format",
                            "quality",
                            "clip",
                            "fromSurface",
                            "captureBeyondViewport",
                            "optimizeForSpeed",
                        ],
                    )?;
                    let fmt = p.get("format").and_then(Value::as_str).unwrap_or("png");
                    if !matches!(fmt, "png" | "jpeg") {
                        return Err(invalid("Unsupported screenshot format"));
                    }
                    let _ = boolean(p, "fromSurface", true)?;
                    let _ = boolean(p, "captureBeyondViewport", false)?;
                    app.screenshot_clipped(p.get("clip"), fmt)
                        .map(|data| json!({"data": data}))
                } else {
                    keys(
                        p,
                        &["format", "fromSurface", "captureBeyondViewport", "clip"],
                    )?;
                    if p.get("format").is_some() && string(p, "format")? != "png" {
                        return Err(invalid("Only PNG screenshots are supported"));
                    }
                    boolean(p, "fromSurface", true)?;
                    if p.get("clip").is_some() || boolean(p, "captureBeyondViewport", false)? {
                        return Err(invalid(
                            "Only the current viewport is supported; no clip or captureBeyondViewport:true",
                        ));
                    }
                    app.screenshot().map(|data| json!({"data":data}))
                }
            }
            "DOM.getDocument" => {
                keys(p, &["depth", "pierce"])?;
                if !auto_attached && boolean(p, "pierce", false)? {
                    return Err(invalid("Shadow DOM/frame piercing is not implemented"));
                }
                let depth = match p.get("depth") {
                    None => 1,
                    Some(v) => v
                        .as_i64()
                        .ok_or_else(|| invalid("depth must be an integer"))?,
                };
                if !(-1..=256).contains(&depth) {
                    return Err(invalid("depth must be -1 or 0..256"));
                }
                self.scopes.get_mut(route).unwrap().dom = true;
                let root = app.dom_node(0, if depth == -1 { 256 } else { depth as usize });
                if root.to_string().len() > 4 * 1024 * 1024 {
                    return Err(failed(
                        "DOM response exceeds 4 MiB; request a smaller depth",
                    ));
                }
                Ok(json!({"root":root}))
            }
            "DOM.describeNode" => {
                keys(
                    p,
                    &["nodeId", "backendNodeId", "objectId", "depth", "pierce"],
                )?;
                let node = self.resolve_dom_node_index(app, target, route, p)?;
                let depth = match p.get("depth") {
                    None => 0,
                    Some(v) => v
                        .as_i64()
                        .ok_or_else(|| invalid("depth must be an integer"))?,
                };
                let max_depth = if depth < 0 {
                    256
                } else {
                    (depth as usize).min(256)
                };
                let described = app.dom_node_described(node, max_depth, &fid);
                Ok(json!({"node": described}))
            }
            "DOM.requestNode" => {
                keys(p, &["objectId"])?;
                let oid = string(p, "objectId")?;
                let (t, g, node) = self
                    .runtime
                    .node_for_object(route, oid)
                    .ok_or_else(|| failed("Could not find node with given objectId"))?;
                if t != target || g != app.generation || node >= app.document.nodes.len() {
                    return Ok(json!({"nodeId": 0}));
                }
                Ok(json!({"nodeId": app.node_id(node)}))
            }
            "DOM.getOuterHTML" => {
                keys(p, &["nodeId", "backendNodeId", "objectId"])?;
                let node = self.resolve_dom_node_index(app, target, route, p)?;
                Ok(json!({"outerHTML": app.cdp_serialize_outer_html(node)}))
            }
            "DOM.getContentQuads" => {
                keys(p, &["nodeId", "backendNodeId", "objectId"])?;
                let node = self.resolve_dom_node_index(app, target, route, p)?;
                if !App::connected(&app.document, node) {
                    return Err(failed("Node is detached from document"));
                }
                app.refresh_layout();
                let Some((x, y, right, bottom)) = app.node_layout_bounds(node) else {
                    return Ok(json!({"quads": []}));
                };
                let quad = json!([
                    x as f64,
                    y as f64,
                    right as f64,
                    y as f64,
                    right as f64,
                    bottom as f64,
                    x as f64,
                    bottom as f64,
                ]);
                Ok(json!({"quads": [quad]}))
            }
            "DOM.scrollIntoViewIfNeeded" => {
                keys(p, &["nodeId", "backendNodeId", "objectId", "rect"])?;
                let node = self.resolve_dom_node_index(app, target, route, p)?;
                if !App::connected(&app.document, node) {
                    return Err(failed("Node is detached from document"));
                }
                app.refresh_layout();
                let Some((_x, y, _right, bottom)) = app.node_layout_bounds(node) else {
                    return Err(failed("Node does not have a layout object"));
                };
                let vh = app.viewport_height() as i32;
                if y < 0 || bottom > vh {
                    let target_scroll = (app.scroll + y - (vh - (bottom - y).min(vh)) / 2).max(0);
                    let delta = target_scroll - app.scroll;
                    if delta != 0 {
                        app.scroll_by(delta);
                        app.refresh_layout();
                        app.sync_viewport_to_session();
                    }
                }
                Ok(json!({}))
            }
            "DOM.querySelector" | "DOM.querySelectorAll" => {
                keys(p, &["nodeId", "selector"])?;
                let node = app.node_index(p)?;
                let selector = string(p, "selector")?;
                if method.ends_with("All") {
                    let nodes = app
                        .document
                        .query_selector_all(node, selector)
                        .map_err(invalid)?;
                    Ok(
                        json!({"nodeIds":nodes.into_iter().map(|i|app.node_id(i)).collect::<Vec<_>>()}),
                    )
                } else {
                    let node = app
                        .document
                        .query_selector(node, selector)
                        .map_err(invalid)?;
                    Ok(json!({"nodeId":node.map(|i|app.node_id(i)).unwrap_or(0)}))
                }
            }
            "DOM.getAttributes" => {
                keys(p, &["nodeId"])?;
                let node = app.node_index(p)?;
                if app.document.nodes[node].tag.starts_with('#') {
                    return Err(failed("Node is not an element"));
                }
                Ok(json!({"attributes":app.attributes(node)}))
            }
            "DOM.getBoxModel" => {
                if auto_attached {
                    keys(p, &["nodeId", "backendNodeId", "objectId"])?;
                    let node = self.resolve_dom_node_index(app, target, route, p)?;
                    app.refresh_layout();
                    app.box_model_any(node, true)
                } else {
                    keys(p, &["nodeId"])?;
                    let node = app.node_index(p)?;
                    app.refresh_layout();
                    app.box_model(node)
                }
            }
            "DOM.focus" => {
                if auto_attached {
                    keys(p, &["nodeId", "backendNodeId", "objectId"])?;
                } else {
                    keys(p, &["nodeId"])?;
                }
                let node = self.resolve_dom_node_index(app, target, route, p)?;
                if app.input_item(node).is_some() {
                    app.focus = Focus::Input(node);
                    app.select_all = false;
                    app.ensure_input_range_synced(node);
                    app.dirty = true;
                    Ok(json!({}))
                } else if auto_attached {
                    app.focus = Focus::Page;
                    app.dirty = true;
                    Ok(json!({}))
                } else {
                    Err(failed("Node is not a supported editable input"))
                }
            }
            "Input.insertText" => {
                keys(p, &["text"])?;
                let text = string(p, "text")?;
                app.insert_cdp_text(text)?;
                Ok(json!({}))
            }
            "Input.dispatchKeyEvent" => {
                dispatch_key(app, p, auto_attached)?;
                Ok(json!({}))
            }
            "Input.dispatchMouseEvent" => {
                if auto_attached {
                    keys(
                        p,
                        &[
                            "type",
                            "x",
                            "y",
                            "button",
                            "buttons",
                            "clickCount",
                            "modifiers",
                            "deltaX",
                            "deltaY",
                            "force",
                            "tangentialPressure",
                            "tiltX",
                            "tiltY",
                            "twist",
                            "pointerType",
                            "timestamp",
                        ],
                    )?;
                } else {
                    keys(
                        p,
                        &[
                            "type",
                            "x",
                            "y",
                            "button",
                            "buttons",
                            "clickCount",
                            "modifiers",
                            "deltaX",
                            "deltaY",
                        ],
                    )?;
                }
                let kind = string(p, "type")?;
                if !matches!(
                    kind,
                    "mousePressed" | "mouseReleased" | "mouseMoved" | "mouseWheel"
                ) {
                    return Err(invalid("Unsupported mouse event type"));
                }
                if auto_attached && kind == "mouseMoved" {
                    let vx = p.get("x").and_then(Value::as_f64).unwrap_or(-1.0);
                    let vy = p.get("y").and_then(Value::as_f64).unwrap_or(-1.0);
                    if !vx.is_finite()
                        || !vy.is_finite()
                        || vx < 0.0
                        || vy < 0.0
                        || vx >= app.width as f64
                        || vy >= app.viewport_height() as f64
                    {
                        return Ok(json!({}));
                    }
                }
                let x = coordinate(p, "x", app.width as f64)?;
                let y = coordinate(p, "y", app.viewport_height() as f64)?;
                let button = p
                    .get("button")
                    .map(|_| string(p, "button"))
                    .transpose()?
                    .unwrap_or("none");
                if !auto_attached {
                    if !matches!(button, "left" | "none") {
                        return Err(invalid("Only the left mouse button is implemented"));
                    }
                    if matches!(kind, "mousePressed" | "mouseReleased") && button != "left" {
                        return Err(invalid("Press/release requires button:left"));
                    }
                    if p.get("clickCount")
                        .is_some_and(|v| !matches!(v.as_u64(), Some(0 | 1)))
                    {
                        return Err(invalid("Only single clicks are implemented"));
                    }
                    if p.get("buttons")
                        .is_some_and(|v| !matches!(v.as_u64(), Some(0 | 1)))
                    {
                        return Err(invalid("Only left/none buttons bitmasks are implemented"));
                    }
                    if p.get("modifiers").is_some_and(|v| v.as_u64() != Some(0)) {
                        return Err(invalid("Modified mouse events are not implemented"));
                    }
                }
                let delta_x = p
                    .get("deltaX")
                    .map(|v| v.as_f64().ok_or_else(|| invalid("deltaX must be a number")))
                    .transpose()?
                    .unwrap_or(0.);
                let delta_y = p
                    .get("deltaY")
                    .map(|v| v.as_f64().ok_or_else(|| invalid("deltaY must be a number")))
                    .transpose()?
                    .unwrap_or(0.);
                if (!auto_attached && delta_x != 0.)
                    || !delta_x.is_finite()
                    || !delta_y.is_finite()
                    || delta_y.abs() > 100_000.
                {
                    return Err(invalid("Only bounded vertical scrolling is implemented"));
                }
                app.refresh_layout();
                match kind {
                    "mousePressed" => {
                        if button == "left" {
                            self.scopes.get_mut(route).unwrap().pressed =
                                Some((x, y, app.geometry_revision));
                        }
                    }
                    "mouseReleased" => {
                        if let Some((px, py, geometry)) =
                            self.scopes.get_mut(route).unwrap().pressed.take()
                        {
                            if geometry == app.geometry_revision
                                && (px - x).abs() <= 5
                                && (py - y).abs() <= 5
                            {
                                app.click_checked(x, y + app.page_top()).map_err(failed)?;
                            }
                        }
                    }
                    "mouseWheel" => {
                        app.scroll_by(delta_y.round() as i32);
                        if auto_attached {
                            app.sync_viewport_to_session();
                        }
                    }
                    _ => {}
                }
                Ok(json!({}))
            }
            _ => unreachable!(),
        }
    }
}

fn target_mutation(method: &str) -> bool {
    matches!(
        method,
        "Target.createTarget" | "Target.closeTarget" | "Target.activateTarget"
    )
}

fn page_method(method: &str) -> bool {
    runtime::recognizes(method)
        || matches!(
            method,
            "Page.enable"
                | "Page.disable"
                | "Page.setLifecycleEventsEnabled"
                | "Page.createIsolatedWorld"
                | "Page.addScriptToEvaluateOnNewDocument"
                | "Page.removeScriptToEvaluateOnNewDocument"
                | "Page.bringToFront"
                | "Page.setBypassCSP"
                | "Page.setFontFamilies"
                | "Page.setInterceptFileChooserDialog"
                | "Page.getNavigationHistory"
                | "Page.stopScreencast"
                | "Page.screencastFrameAck"
                | "Page.navigate"
                | "Page.reload"
                | "Page.getFrameTree"
                | "Page.getLayoutMetrics"
                | "Page.captureScreenshot"
                | "Target.setAutoAttach"
                | "Browser.getWindowForTarget"
                | "Browser.getWindowBounds"
                | "Browser.setWindowBounds"
                | "Network.enable"
                | "Network.disable"
                | "Network.setExtraHTTPHeaders"
                | "Network.setUserAgentOverride"
                | "Network.setCacheDisabled"
                | "Network.emulateNetworkConditions"
                | "Network.emulateNetworkConditionsByRule"
                | "Network.setBypassServiceWorker"
                | "Network.setAttachDebugStack"
                | "Network.setCookie"
                | "Network.setCookies"
                | "Network.deleteCookies"
                | "Network.clearBrowserCookies"
                | "Network.clearBrowserCache"
                | "Network.getCookies"
                | "Network.getAllCookies"
                | "Network.getResponseBody"
                | "Storage.getCookies"
                | "Storage.setCookies"
                | "Storage.clearCookies"
                | "Log.enable"
                | "Log.disable"
                | "Log.clear"
                | "Log.startViolationsReport"
                | "Log.stopViolationsReport"
                | "Security.enable"
                | "Security.disable"
                | "Security.setIgnoreCertificateErrors"
                | "Emulation.setDeviceMetricsOverride"
                | "Emulation.clearDeviceMetricsOverride"
                | "Emulation.setFocusEmulationEnabled"
                | "Emulation.setEmulatedMedia"
                | "Emulation.setTouchEmulationEnabled"
                | "Emulation.setEmitTouchEventsForMouse"
                | "Emulation.setScriptExecutionDisabled"
                | "Emulation.setUserAgentOverride"
                | "Emulation.setLocaleOverride"
                | "Emulation.setTimezoneOverride"
                | "Emulation.setGeolocationOverride"
                | "Emulation.clearGeolocationOverride"
                | "Emulation.setDefaultBackgroundColorOverride"
                | "Emulation.setPageScaleFactor"
                | "DOM.enable"
                | "DOM.disable"
                | "DOM.getDocument"
                | "DOM.describeNode"
                | "DOM.resolveNode"
                | "DOM.requestNode"
                | "DOM.getOuterHTML"
                | "DOM.getContentQuads"
                | "DOM.scrollIntoViewIfNeeded"
                | "DOM.querySelector"
                | "DOM.querySelectorAll"
                | "DOM.getAttributes"
                | "DOM.getBoxModel"
                | "DOM.focus"
                | "Input.dispatchMouseEvent"
                | "Input.dispatchKeyEvent"
                | "Input.insertText"
        )
}

fn coordinate(p: &Value, key: &str, bound: f64) -> Result<i32, (i32, String)> {
    let value = p
        .get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| invalid(format!("{key} must be a number")))?;
    if !value.is_finite() || value < 0. || value >= bound {
        return Err(invalid(format!("{key} is outside the page viewport")));
    }
    Ok(value.floor() as i32)
}

fn dispatch_key(app: &mut App, p: &Value, auto_attached: bool) -> Result<(), (i32, String)> {
    if auto_attached {
        keys(
            p,
            &[
                "type",
                "key",
                "code",
                "text",
                "unmodifiedText",
                "windowsVirtualKeyCode",
                "nativeVirtualKeyCode",
                "modifiers",
                "autoRepeat",
                "isKeypad",
                "isSystemKey",
                "location",
                "commands",
                "keyIdentifier",
                "timestamp",
            ],
        )?;
    } else {
        keys(
            p,
            &[
                "type",
                "key",
                "code",
                "text",
                "unmodifiedText",
                "windowsVirtualKeyCode",
                "nativeVirtualKeyCode",
                "modifiers",
                "autoRepeat",
            ],
        )?;
    }
    let kind = string(p, "type")?;
    if !matches!(kind, "keyDown" | "rawKeyDown" | "keyUp" | "char") {
        return Err(invalid("Unsupported key event type"));
    }
    let modifiers = match p.get("modifiers") {
        None => 0,
        Some(v) => v
            .as_u64()
            .ok_or_else(|| invalid("modifiers must be an integer"))?,
    };
    if !auto_attached && modifiers & !10 != 0 {
        return Err(invalid(
            "Only Control and Shift key modifiers are implemented",
        ));
    }
    let _ = boolean(p, "autoRepeat", false)?;
    for name in ["key", "code", "text", "unmodifiedText"] {
        if p.get(name).is_some() {
            string(p, name)?;
        }
    }
    for name in ["windowsVirtualKeyCode", "nativeVirtualKeyCode"] {
        if p.get(name).is_some_and(|v| v.as_u64().is_none()) {
            return Err(invalid(format!("{name} must be a nonnegative integer")));
        }
    }
    if app.focus == Focus::Address {
        app.focus = Focus::Page;
    }
    if kind == "keyUp" {
        return Ok(());
    }
    if kind == "char" {
        let text = string(p, "text")?;
        app.insert_cdp_text(text)?;
        return Ok(());
    }
    let key = p.get("key").and_then(Value::as_str).unwrap_or("");
    let ctrl = modifiers & 2 != 0;
    let sym = match key {
        "Enter" => 0xff0d,
        "Backspace" => 0xff08,
        "Tab" => 0xff09,
        "PageUp" => 0xff55,
        "PageDown" => 0xff56,
        "ArrowUp" => 0xff52,
        "ArrowDown" => 0xff54,
        "ArrowLeft" if auto_attached => 0xff51,
        "ArrowRight" if auto_attached => 0xff53,
        "Home" if auto_attached => 0xff50,
        "End" if auto_attached => 0xff57,
        "Delete" if auto_attached => 0xffff,
        "Escape" if auto_attached => 0xff1b,
        "Shift" | "Control" => return Ok(()),
        "Alt" | "Meta" if auto_attached => return Ok(()),
        "" => match p.get("windowsVirtualKeyCode").and_then(Value::as_u64) {
            Some(13) => 0xff0d,
            Some(8) => 0xff08,
            Some(9) => 0xff09,
            _ if auto_attached => return Ok(()),
            _ => return Err(invalid("Provide a supported key or virtual key code")),
        },
        value if value.chars().count() == 1 => {
            // A printable scalar can share a number with a named key.
            if !ctrl {
                let text = p.get("text").and_then(Value::as_str).unwrap_or(value);
                return if kind == "rawKeyDown" || text.is_empty() {
                    Ok(())
                } else {
                    app.insert_cdp_text(text)
                };
            }
            value.chars().next().unwrap() as u32
        }
        _ if auto_attached => return Ok(()),
        _ => return Err(invalid("Unsupported key")),
    };
    if ctrl && !matches!(sym, 65 | 97) {
        if auto_attached {
            return Ok(());
        }
        return Err(invalid("Only Control+A is implemented for page input"));
    }
    if sym == 0xff0d {
        app.enter_checked().map_err(failed)?;
    } else {
        app.key(sym, ctrl, modifiers & 8 != 0, false);
    }
    Ok(())
}

impl App {
    fn insert_cdp_text(&mut self, text: &str) -> Result<(), (i32, String)> {
        let Focus::Input(node) = self.focus else {
            return Err(failed("No editable page input has focus"));
        };
        let Some(retained) = self.retained_input_bytes(node) else {
            return Err(failed("Focused input is stale"));
        };
        if text.chars().any(char::is_control)
            || retained.saturating_add(text.len()) > super::MAX_EDIT_BYTES
        {
            return Err(invalid(
                "Input must be printable and its resulting value at most 8191 UTF-8 bytes",
            ));
        }
        self.type_text(text);
        Ok(())
    }
    pub(crate) fn refresh_layout(&mut self) {
        if self.dirty {
            let _ = self.paint();
            self.dirty = true;
        }
    }
    pub(crate) fn viewport_height(&self) -> u32 {
        self.height.saturating_sub(
            self.page_top() as u32
                + self.page_footer()
                + self.devtools_bottom_height().unwrap_or(0),
        )
    }
    fn node_id(&self, index: usize) -> u64 {
        self.dom_epoch * NODE_STRIDE + index as u64 + 1
    }
    fn node_index(&self, p: &Value) -> Result<usize, (i32, String)> {
        let id = p
            .get("nodeId")
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid("nodeId must be a nonnegative integer"))?;
        let first = self.dom_epoch * NODE_STRIDE + 1;
        if id < first || id - first >= self.document.nodes.len() as u64 {
            return Err(failed(
                "Stale or unknown nodeId; call DOM.getDocument after navigation",
            ));
        }
        Ok((id - first) as usize)
    }
    fn backend_node_index(&self, bid: u64) -> Result<usize, (i32, String)> {
        if bid == 0 {
            return Err(failed("Unknown backendNodeId"));
        }
        let idx = ((bid - 1) % NODE_STRIDE) as usize;
        if idx >= self.document.nodes.len() {
            return Err(failed("Unknown backendNodeId"));
        }
        Ok(idx)
    }
    fn attributes(&self, index: usize) -> Vec<String> {
        self.document.nodes[index]
            .attributes
            .iter()
            .flat_map(|(k, v)| [k.clone(), v.clone()])
            .collect()
    }
    fn dom_node(&self, index: usize, depth: usize) -> Value {
        let node = &self.document.nodes[index];
        let (kind, name, local) = match node.tag.as_str() {
            "#document" => (9, "#document".into(), String::new()),
            "#text" => (3, "#text".into(), String::new()),
            tag => (1, tag.to_ascii_uppercase(), tag.to_string()),
        };
        let mut result = json!({"nodeId":self.node_id(index),"backendNodeId":self.node_id(index),"nodeType":kind,"nodeName":name,"localName":local,"nodeValue":node.text,"childNodeCount":node.children.len()});
        if kind == 1 {
            result["attributes"] = json!(self.attributes(index));
        }
        if index == 0 {
            result["documentURL"] = json!(self.page_url);
            result["baseURL"] = json!(self.document.base_url);
        }
        if depth > 0 {
            result["children"] = json!(
                node.children
                    .iter()
                    .map(|&i| self.dom_node(i, depth - 1))
                    .collect::<Vec<_>>()
            );
        }
        result
    }
    fn dom_node_described(&self, index: usize, depth: usize, fid: &str) -> Value {
        let mut result = self.dom_node(index, depth);
        if index == 0
            || (self.document.nodes[index].tag == "html" && self.document.nodes[index].parent == 0)
        {
            result["frameId"] = json!(fid);
        }
        result
    }
    fn cdp_serialize_outer_html(&self, index: usize) -> String {
        let mut out = String::new();
        self.cdp_append_outer_html(index, 0, &mut out);
        out
    }
    fn cdp_append_outer_html(&self, index: usize, depth: usize, out: &mut String) {
        if depth > 256 || out.len() > 2 * 1024 * 1024 || index >= self.document.nodes.len() {
            return;
        }
        let node = &self.document.nodes[index];
        match node.tag.as_str() {
            "#document" => {
                for &c in &node.children {
                    self.cdp_append_outer_html(c, depth + 1, out);
                }
            }
            "#text" => {
                for ch in node.text.chars() {
                    match ch {
                        '&' => out.push_str("&amp;"),
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        _ => out.push(ch),
                    }
                }
            }
            tag => {
                out.push('<');
                out.push_str(tag);
                for (k, v) in &node.attributes {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    for ch in v.chars() {
                        match ch {
                            '&' => out.push_str("&amp;"),
                            '"' => out.push_str("&quot;"),
                            _ => out.push(ch),
                        }
                    }
                    out.push('"');
                }
                out.push('>');
                if matches!(
                    tag,
                    "area"
                        | "base"
                        | "br"
                        | "col"
                        | "embed"
                        | "hr"
                        | "img"
                        | "input"
                        | "link"
                        | "meta"
                        | "param"
                        | "source"
                        | "track"
                        | "wbr"
                ) {
                    return;
                }
                for &c in &node.children {
                    self.cdp_append_outer_html(c, depth + 1, out);
                }
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
    }
    fn sync_device_metrics(&mut self) {
        if self.cdp_viewport_dirty && self.runtime_automation_idle() {
            // Clamp scroll before reporting the new dimensions to the worker.
            self.refresh_layout();
            self.sync_viewport_to_session();
            self.cdp_viewport_dirty =
                self.last_synced_viewport != Some(self.current_viewport_state());
        }
    }

    fn set_device_metrics(&mut self, p: &Value) -> Result<(), (i32, String)> {
        keys(
            p,
            &[
                "width",
                "height",
                "mobile",
                "deviceScaleFactor",
                "screenWidth",
                "screenHeight",
                "screenOrientation",
                "dontSetVisibleSize",
            ],
        )?;
        // The desktop client sends matching screen dimensions and a
        // default orientation. Neither an independent screen nor a new
        // pixel ratio can be simulated by resizing the software surface.
        if boolean(p, "mobile", false)?
            || boolean(p, "dontSetVisibleSize", false)?
            || p.get("screenOrientation")
                .is_some_and(|v| v != &json!({"angle":0,"type":"landscapePrimary"}))
            || p.get("deviceScaleFactor").is_some_and(|v| {
                !v.as_f64().is_some_and(|n| {
                    n == 0. || (n - f64::from(self.effective_scale())).abs() < 1e-6
                })
            })
        {
            return Err(invalid(
                "Only the current desktop scale and orientation are supported",
            ));
        }
        let dimension = |key: &str, screen: &str, limit: u64| {
            let n = p
                .get(key)
                .and_then(Value::as_u64)
                .filter(|&v| v <= limit)
                .ok_or_else(|| invalid(format!("{key} must be an integer in 0..={limit}")))?;
            if let Some(value) = p.get(screen)
                && value.as_u64() != Some(n)
            {
                return Err(invalid(format!("{screen} must match {key}")));
            }
            Ok(n as u32)
        };
        let w = dimension("width", "screenWidth", 2400)?;
        let h = dimension("height", "screenHeight", 1800)?;
        if w == 0 && h == 0 {
            self.clear_device_metrics();
            return Ok(());
        }
        if self.chrome && self.devtools.open {
            return Err(failed("Close the inspector before overriding the viewport"));
        }
        // Zero restores one axis. Use the original size even after
        // another client has updated this target's override.
        let original = self.cdp_original_size.unwrap_or((self.width, self.height));
        let width = if w == 0 {
            original.0
        } else if w >= 360 {
            w
        } else {
            return Err(invalid("A nonzero width must be at least 360"));
        };
        let height = if h == 0 {
            original.1
        } else {
            // A shorter surface may hide the bookmarks bar. Resolve
            // the toolbar for the requested height before mutating.
            let base = h + self.page_footer();
            let with_bar = base + self.page_top_at(1800) as u32;
            let height = base + self.page_top_at(with_bar) as u32;
            if !(240..=1800).contains(&height) {
                return Err(invalid(
                    "Height including browser chrome must be in 240..=1800",
                ));
            }
            height
        };
        self.cdp_original_size = Some(original);
        self.apply_size(width, height);
        Ok(())
    }

    fn metrics(&self) -> Value {
        let page_width = self.page_viewport_width();
        let layout = json!({"pageX":0,"pageY":self.scroll,"clientWidth":page_width,"clientHeight":self.viewport_height()});
        let visual = json!({"offsetX":0,"offsetY":0,"pageX":0,"pageY":self.scroll,"clientWidth":page_width,"clientHeight":self.viewport_height(),"scale":1,"zoom":1});
        let content = json!({"x":0,"y":0,"width":page_width,"height":(self.content_height-self.page_top()).max(self.viewport_height() as i32)});
        let physical =
            |value: i64| (value as f64 * f64::from(self.effective_scale())).round() as i64;
        let height = physical(i64::from(self.page_top()) + i64::from(self.viewport_height()))
            - physical(i64::from(self.page_top()));
        let device_layout = json!({"pageX":0,"pageY":physical(i64::from(self.scroll)),"clientWidth":physical(i64::from(page_width)),"clientHeight":height});
        let device_visual = json!({"offsetX":0,"offsetY":0,"pageX":0,"pageY":physical(i64::from(self.scroll)),"clientWidth":physical(i64::from(page_width)),"clientHeight":height,"scale":1,"zoom":1});
        let device_content = json!({"x":0,"y":0,"width":physical(i64::from(page_width)),"height":physical(i64::from((self.content_height-self.page_top()).max(self.viewport_height() as i32)))});
        json!({"layoutViewport":device_layout,"visualViewport":device_visual,"contentSize":device_content,"cssLayoutViewport":layout,"cssVisualViewport":visual,"cssContentSize":content})
    }
    fn node_layout_bounds(&self, node: usize) -> Option<(i32, i32, i32, i32)> {
        if self.boxes.len() >= 100_000 {
            return None;
        }
        let mut bounds: Option<(i32, i32, i32, i32)> = None;
        let mut budget = 4_000_000usize;
        for rect in &self.boxes {
            let mut source = rect.node;
            for _ in 0..=256 {
                let Some(next) = budget.checked_sub(1) else {
                    return None;
                };
                budget = next;
                if source == node {
                    let (x, y, right, bottom) = (
                        rect.x,
                        rect.y - self.page_top(),
                        rect.x + rect.width as i32,
                        rect.y - self.page_top() + rect.height as i32,
                    );
                    bounds = Some(match bounds {
                        None => (x, y, right, bottom),
                        Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(right), d.max(bottom)),
                    });
                    break;
                }
                if source == 0 {
                    break;
                }
                source = self.document.nodes[source].parent;
            }
        }
        bounds
    }
    fn box_model(&self, node: usize) -> Reply {
        self.box_model_any(node, false)
    }
    fn box_model_any(&self, node: usize, allow_offscreen: bool) -> Reply {
        if self.boxes.len() >= 100_000 {
            return Err(failed(
                "Layout geometry limit reached; no partial box model is returned",
            ));
        }
        let mut bounds: Option<(i32, i32, i32, i32)> = None;
        let mut budget = 4_000_000usize;
        for rect in &self.boxes {
            let mut source = rect.node;
            for _ in 0..=256 {
                budget = budget
                    .checked_sub(1)
                    .ok_or_else(|| failed("Layout query traversal limit reached"))?;
                if source == node {
                    let (x, y, right, bottom) = (
                        rect.x,
                        rect.y - self.page_top(),
                        rect.x + rect.width as i32,
                        rect.y - self.page_top() + rect.height as i32,
                    );
                    bounds = Some(match bounds {
                        None => (x, y, right, bottom),
                        Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(right), d.max(bottom)),
                    });
                    break;
                }
                if source == 0 {
                    break;
                }
                source = self.document.nodes[source].parent;
            }
        }
        let (x, y, right, bottom) = bounds
            .ok_or_else(|| failed("Node has no rendered layout box in this browser subset"))?;
        if !allow_offscreen
            && (right <= 0
                || x >= self.page_viewport_width() as i32
                || bottom <= 0
                || y >= self.viewport_height() as i32)
        {
            return Err(failed("Node is outside the current viewport; scroll first"));
        }
        let quad = json!([x, y, right, y, right, bottom, x, bottom]);
        Ok(
            json!({"model":{"content":quad,"padding":quad,"border":quad,"margin":quad,"width":right-x,"height":bottom-y}}),
        )
    }
    fn screenshot(&mut self) -> Result<String, (i32, String)> {
        self.screenshot_clipped(None, "png")
    }
    fn screenshot_clipped(
        &mut self,
        clip: Option<&Value>,
        fmt: &str,
    ) -> Result<String, (i32, String)> {
        let canvas = self.paint();
        self.dirty = true; // Inspection must not consume a pending native-window redraw.
        let top = canvas.physical_edge(i64::from(self.page_top())) as u32;
        let bottom = canvas
            .physical_edge(i64::from(self.page_top()) + i64::from(self.viewport_height()))
            as u32;
        let full_h = bottom.min(canvas.height).saturating_sub(top);
        let full_w = canvas.width;
        let (cx, cy, cw, ch) = if let Some(c) = clip {
            let obj = c
                .as_object()
                .ok_or_else(|| invalid("clip must be an object"))?;
            let x_css = obj.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let y_css =
                obj.get("y").and_then(Value::as_f64).unwrap_or(0.0) - f64::from(self.scroll);
            let w_css = obj
                .get("width")
                .and_then(Value::as_f64)
                .unwrap_or(full_w as f64);
            let h_css = obj
                .get("height")
                .and_then(Value::as_f64)
                .unwrap_or(full_h as f64);
            let scale = f64::from(self.effective_scale());
            let px = (x_css.max(0.0) * scale).round() as u32;
            let py = (y_css.max(0.0) * scale).round() as u32;
            let pw = ((w_css.max(1.0) * scale).round() as u32).max(1);
            let ph = ((h_css.max(1.0) * scale).round() as u32).max(1);
            let clamped_x = px.min(full_w.saturating_sub(1));
            let clamped_y = py.min(full_h.saturating_sub(1));
            let clamped_w = pw.min(full_w.saturating_sub(clamped_x)).max(1);
            let clamped_h = ph.min(full_h.saturating_sub(clamped_y)).max(1);
            (clamped_x, clamped_y, clamped_w, clamped_h)
        } else {
            (0, 0, full_w, full_h)
        };
        let mut pixels = Vec::with_capacity(cw as usize * ch as usize * 3);
        for row in 0..ch {
            let src_y = top + cy + row;
            let row_start = src_y as usize * canvas.width as usize + cx as usize;
            let row_end = row_start + cw as usize;
            if row_end <= canvas.pixels.len() {
                for &p in &canvas.pixels[row_start..row_end] {
                    pixels.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
                }
            }
        }
        let image = image::RgbImage::from_raw(cw, ch, pixels)
            .ok_or_else(|| failed("Invalid screenshot surface"))?;
        let mut output = Cursor::new(Vec::new());
        let format = if fmt == "jpeg" {
            image::ImageFormat::Jpeg
        } else {
            image::ImageFormat::Png
        };
        image
            .write_to(&mut output, format)
            .map_err(|e| failed(e.to_string()))?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(output.into_inner());
        if encoded.len() > 7 * 1024 * 1024 {
            return Err(failed("Encoded screenshot exceeds response limit"));
        }
        Ok(encoded)
    }
}

#[cfg(all(test, feature = "chrome"))]
mod tests {
    use super::*;
    use mg_sparkle::document;
    use std::{net::TcpStream, time::Duration};

    fn fixture() -> App {
        let mut app = test_app();
        app.document = document::parse(
            "<html><head><title>CDP fixture</title></head><body><form><input name=q value=old><button>Go</button></form><a id=first href='/next'>First link</a><script>retained()</script></body></html>",
            "http://localhost/",
        );
        app.page_url = "http://localhost/".into();
        app
    }
    fn route() -> Route {
        Route {
            client: 1,
            session: None,
        }
    }
    fn input(app: &App) -> (usize, u64) {
        let node = app
            .document
            .query_selector(0, "input[name=q]")
            .unwrap()
            .unwrap();
        (node, app.node_id(node))
    }

    fn wire(cdp: &BrowserCdp, endpoint: &str) -> tungstenite::WebSocket<TcpStream> {
        test_socket(cdp.server.port(), endpoint, 40)
    }

    fn test_socket(port: u16, endpoint: &str, poll_ms: u64) -> tungstenite::WebSocket<TcpStream> {
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        // The upgrade must finish before the short message polling interval applies.
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let socket = tungstenite::client(format!("ws://127.0.0.1:{port}{endpoint}"), stream)
            .unwrap()
            .0;
        socket
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(poll_ms)))
            .unwrap();
        socket
    }

    fn read_wire(
        socket: &mut tungstenite::WebSocket<TcpStream>,
    ) -> Result<tungstenite::Message, tungstenite::Error> {
        // Server::send queues output for the transport thread. The short socket
        // timeout is a polling interval, not a delivery or closure deadline.
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(
                Instant::now() < deadline,
                "CDP message or closure timed out"
            );
            match socket.read() {
                Err(tungstenite::Error::Io(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                result => return result,
            }
        }
    }

    #[test]
    fn wire_receive_waits_beyond_a_single_poll_without_dropping_messages() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let sender = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            // Delay the upgrade only after the client has sent its request.
            assert_eq!(stream.peek(&mut [0]).unwrap(), 1);
            std::thread::sleep(Duration::from_millis(120));
            let mut socket = tungstenite::accept(stream).unwrap();
            std::thread::sleep(Duration::from_millis(120));
            for text in ["first", "second"] {
                socket
                    .send(tungstenite::Message::Text(text.into()))
                    .unwrap();
            }
        });
        let mut socket = test_socket(address.port(), "/", 40);
        assert_eq!(
            read_wire(&mut socket).unwrap().into_text().unwrap(),
            "first"
        );
        assert_eq!(
            read_wire(&mut socket).unwrap().into_text().unwrap(),
            "second"
        );
        assert!(read_wire(&mut socket).is_err());
        sender.join().unwrap();
    }

    fn rpc_pages(
        cdp: &mut BrowserCdp,
        pages: &mut [(&str, &mut App)],
        socket: &mut tungstenite::WebSocket<TcpStream>,
        id: u64,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Value {
        let mut request = json!({"id":id,"method":method,"params":params});
        if let Some(session) = session {
            request["sessionId"] = json!(session);
        }
        socket
            .send(tungstenite::Message::Text(request.to_string().into()))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(Instant::now() < deadline, "CDP reply timed out: {method}");
            cdp.tick_pages(pages).unwrap();
            match socket.read() {
                Ok(tungstenite::Message::Text(text)) => {
                    let reply: Value = serde_json::from_str(&text).unwrap();
                    if reply["id"] == id {
                        return reply;
                    }
                }
                Err(tungstenite::Error::Io(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                message => panic!("Unexpected CDP message: {message:?}"),
            }
        }
    }

    fn target_command(
        cdp: &mut BrowserCdp,
        pages: &mut [(&str, &mut App)],
        client: u64,
        id: u64,
        method: &str,
        params: Value,
        browser: bool,
        session: Option<&str>,
    ) {
        let mut message = json!({"id":id,"method":method,"params":params});
        if let Some(session) = session {
            message["sessionId"] = json!(session);
        }
        cdp.command_pages_mode(
            pages,
            Command {
                client,
                browser,
                target: (!browser).then(|| "page-1".into()),
                message,
            },
            true,
        );
    }

    fn target_reply(socket: &mut tungstenite::WebSocket<TcpStream>) -> Value {
        serde_json::from_str(&read_wire(socket).unwrap().into_text().unwrap()).unwrap()
    }

    #[test]
    fn target_host_handoff_create_replies_only_with_new_live_identity() {
        let (mut first, mut second) = (fixture(), fixture());
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut first)]).unwrap();
        let mut socket = wire(&cdp, "/devtools/browser/browser-1");
        let client = cdp.server.client_ids()[0];
        target_command(
            &mut cdp,
            &mut [("page-1", &mut first)],
            client,
            1,
            "Target.createTarget",
            json!({"url":"https://example.org/"}),
            true,
            None,
        );
        let request = cdp.take_target_request().expect(
            "Target.createTarget must hand off to the native host, not report method absent",
        );
        assert_eq!(
            request.action(),
            &TargetAction::Create {
                url: "https://example.org/".into()
            }
        );
        assert!(
            cdp.take_target_request().is_none(),
            "handoff must be single use"
        );
        assert!(
            matches!(socket.read(), Err(tungstenite::Error::Io(_))),
            "no reply before native admission"
        );
        cdp.complete_target_request(
            request,
            Ok(TargetOutcome::Created("page-7".into())),
            &mut [("page-1", &mut first), ("page-7", &mut second)],
        )
        .unwrap();
        assert_eq!(
            target_reply(&mut socket),
            json!({"id":1,"result":{"targetId":"page-7"}})
        );
        assert_eq!(cdp.live_targets, ["page-1", "page-7"]);
    }

    #[test]
    fn target_host_bring_to_front_activates_only_the_routed_page() {
        let (mut a, mut b) = (fixture(), fixture());
        let mut pages = [("page-1", &mut a), ("page-7", &mut b)];
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut pages).unwrap();
        let mut root = wire(&cdp, "/devtools/browser/browser-1");
        let client = cdp.server.client_ids()[0];
        let method = "Page.bringToFront";
        target_command(
            &mut cdp,
            &mut pages,
            client,
            1,
            method,
            json!({}),
            true,
            None,
        );
        assert_eq!(target_reply(&mut root)["error"]["code"], -32000);
        let response = rpc_pages(
            &mut cdp,
            &mut pages,
            &mut root,
            2,
            "Target.attachToTarget",
            json!({"targetId":"page-7","flatten":true}),
            None,
        );
        let sid = response["result"]["sessionId"].as_str().unwrap();
        let mut direct = wire(&cdp, "/devtools/page/page-1");
        let page = cdp.server.page_clients()[0].0;
        for (socket, id, session, expected) in [
            (&mut root, client, Some(sid), "page-7"),
            (&mut direct, page, None, "page-1"),
        ] {
            let browser = session.is_some();
            let reply = rpc_pages(&mut cdp, &mut pages, socket, 3, method, json!({}), session);
            assert_eq!(reply["error"]["code"], -32000, "{reply}");
            assert!(reply["error"]["message"].as_str().unwrap().contains("host"));
            target_command(
                &mut cdp,
                &mut pages,
                id,
                4,
                method,
                json!({"targetId":"page-1"}),
                browser,
                session,
            );
            assert_eq!(target_reply(socket)["error"]["code"], -32602);
            assert!(cdp.take_target_request().is_none());
            target_command(
                &mut cdp,
                &mut pages,
                id,
                5,
                method,
                json!({}),
                browser,
                session,
            );
            let request = cdp.take_target_request().unwrap();
            assert_eq!(
                request.action(),
                &TargetAction::Activate {
                    target: expected.into()
                }
            );
            assert!(matches!(socket.read(), Err(tungstenite::Error::Io(_))));
            let outcome = if browser {
                Ok(TargetOutcome::Activated)
            } else {
                Err("refused".into())
            };
            cdp.complete_target_request(request, outcome, &mut pages)
                .unwrap();
            let reply = target_reply(socket);
            assert_eq!(reply["id"], 5);
            assert_eq!(reply["sessionId"].as_str(), session);
            if browser {
                assert_eq!(reply["result"], json!({}));
            } else {
                assert_eq!(reply["error"]["code"], -32000);
            }
        }
    }

    #[test]
    fn target_host_root_route_and_strict_parameter_admission() {
        let (mut first, mut second) = (fixture(), fixture());
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut first), ("page-7", &mut second)])
            .unwrap();
        let mut socket = wire(&cdp, "/devtools/browser/browser-1");
        let client = cdp.server.client_ids()[0];
        for (index, (method, params, code)) in [
            ("Target.createTarget", json!({}), -32602),
            ("Target.createTarget", json!({"url":false}), -32602),
            (
                "Target.createTarget",
                json!({"url":"file:///tmp/a"}),
                -32602,
            ),
            ("Target.createTarget", json!({"url":"about:config"}), -32602),
            (
                "Target.createTarget",
                json!({"url":"https://example.org/","background":false}),
                -32602,
            ),
            (
                "Target.createTarget",
                json!({"url":"x".repeat(16_385)}),
                -32602,
            ),
            ("Target.closeTarget", json!({}), -32602),
            ("Target.closeTarget", json!({"targetId":7}), -32602),
            ("Target.closeTarget", json!([]), -32602),
            ("Target.activateTarget", json!({}), -32602),
            (
                "Target.closeTarget",
                json!({"targetId":"page-7","browserContextId":"x"}),
                -32602,
            ),
            ("Target.closeTarget", json!({"targetId":"page-99"}), -32000),
            (
                "Target.activateTarget",
                json!({"targetId":"page-99"}),
                -32000,
            ),
            (
                "Target.activateTarget",
                json!({"targetId":"page-7","extra":true}),
                -32602,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            target_command(
                &mut cdp,
                &mut [("page-1", &mut first), ("page-7", &mut second)],
                client,
                index as u64,
                method,
                params,
                true,
                None,
            );
            let reply = target_reply(&mut socket);
            assert_eq!(reply["error"]["code"], code, "{method}: {reply}");
            assert!(cdp.take_target_request().is_none());
        }
        let attached = rpc_pages(
            &mut cdp,
            &mut [("page-1", &mut first), ("page-7", &mut second)],
            &mut socket,
            50,
            "Target.attachToTarget",
            json!({"targetId":"page-7","flatten":true}),
            None,
        );
        let session = attached["result"]["sessionId"].as_str().unwrap().to_owned();
        for (index, method) in [
            "Target.createTarget",
            "Target.closeTarget",
            "Target.activateTarget",
        ]
        .into_iter()
        .enumerate()
        {
            let params = if method.ends_with("createTarget") {
                json!({"url":""})
            } else {
                json!({"targetId":"page-7"})
            };
            target_command(
                &mut cdp,
                &mut [("page-1", &mut first), ("page-7", &mut second)],
                client,
                60 + index as u64,
                method,
                params,
                true,
                Some(&session),
            );
            assert_eq!(target_reply(&mut socket)["error"]["code"], -32602);
            assert!(cdp.take_target_request().is_none());
        }
        let mut direct = wire(&cdp, "/devtools/page/page-1");
        let direct_client = cdp.server.page_clients()[0].0;
        for (index, method) in [
            "Target.createTarget",
            "Target.closeTarget",
            "Target.activateTarget",
        ]
        .into_iter()
        .enumerate()
        {
            let params = if method.ends_with("createTarget") {
                json!({"url":""})
            } else {
                json!({"targetId":"page-7"})
            };
            target_command(
                &mut cdp,
                &mut [("page-1", &mut first), ("page-7", &mut second)],
                direct_client,
                70 + index as u64,
                method,
                params,
                false,
                None,
            );
            assert_eq!(target_reply(&mut direct)["error"]["code"], -32602);
            assert!(cdp.take_target_request().is_none());
        }
    }

    #[test]
    fn target_host_blank_and_http_urls_are_validated_before_native_admission() {
        let mut first = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut first)]).unwrap();
        let mut socket = wire(&cdp, "/devtools/browser/browser-1");
        let client = cdp.server.client_ids()[0];
        for (index, (source, normalized)) in [
            ("", ""),
            ("about:blank", "about:blank"),
            ("http://EXAMPLE.org:80/path", "http://example.org/path"),
            ("https://EXAMPLE.org:443/", "https://example.org/"),
        ]
        .into_iter()
        .enumerate()
        {
            target_command(
                &mut cdp,
                &mut [("page-1", &mut first)],
                client,
                index as u64,
                "Target.createTarget",
                json!({"url":source}),
                true,
                None,
            );
            let request = cdp.take_target_request().unwrap();
            assert_eq!(
                request.action(),
                &TargetAction::Create {
                    url: normalized.into()
                }
            );
            cdp.complete_target_request(
                request,
                Err("Native admission deliberately refused".into()),
                &mut [("page-1", &mut first)],
            )
            .unwrap();
            assert_eq!(target_reply(&mut socket)["error"]["code"], -32000);
        }
    }

    #[test]
    fn target_host_request_cannot_complete_another_browser_broker() {
        let (mut first, mut second) = (fixture(), fixture());
        let (mut one, mut two) = (BrowserCdp::bind(0).unwrap(), BrowserCdp::bind(0).unwrap());
        one.tick_pages(&mut [("page-1", &mut first)]).unwrap();
        two.tick_pages(&mut [("page-1", &mut second)]).unwrap();
        let _first_socket = wire(&one, "/devtools/browser/browser-1");
        let mut second_socket = wire(&two, "/devtools/browser/browser-1");
        let (first_client, second_client) =
            (one.server.client_ids()[0], two.server.client_ids()[0]);
        target_command(
            &mut one,
            &mut [("page-1", &mut first)],
            first_client,
            1,
            "Target.createTarget",
            json!({"url":""}),
            true,
            None,
        );
        target_command(
            &mut two,
            &mut [("page-1", &mut second)],
            second_client,
            2,
            "Target.createTarget",
            json!({"url":""}),
            true,
            None,
        );
        let wrong = one.take_target_request().unwrap();
        let right = two.take_target_request().unwrap();
        assert!(
            two.complete_target_request(
                wrong,
                Err("Not admitted".into()),
                &mut [("page-1", &mut second)]
            )
            .is_err()
        );
        assert!(one.target_request.is_some());
        assert!(two.target_request.is_some());
        two.complete_target_request(
            right,
            Err("Not admitted".into()),
            &mut [("page-1", &mut second)],
        )
        .unwrap();
        assert_eq!(target_reply(&mut second_socket)["id"], 2);
        // Losing the first host's ticket is a trusted embedding programming
        // error: only dropping that broker, not a replay, resolves ownership.
        assert!(one.take_target_request().is_none());
    }

    #[test]
    fn target_host_unavailable_final_tab_and_capacity_are_explicit() {
        let mut first = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut first)]).unwrap();
        let mut socket = wire(&cdp, "/devtools/browser/browser-1");
        for (index, (method, params)) in [
            ("Target.createTarget", json!({"url":""})),
            ("Target.activateTarget", json!({"targetId":"page-1"})),
        ]
        .into_iter()
        .enumerate()
        {
            let reply = rpc_pages(
                &mut cdp,
                &mut [("page-1", &mut first)],
                &mut socket,
                index as u64,
                method,
                params,
                None,
            );
            assert_eq!(reply["error"]["code"], -32000, "{reply}");
            assert!(reply["error"]["message"].as_str().unwrap().contains("host"));
        }
        let client = cdp.server.client_ids()[0];
        target_command(
            &mut cdp,
            &mut [("page-1", &mut first)],
            client,
            3,
            "Target.closeTarget",
            json!({"targetId":"page-1"}),
            true,
            None,
        );
        assert_eq!(target_reply(&mut socket)["error"]["code"], -32000);
        assert!(cdp.take_target_request().is_none());
        let mut apps: Vec<_> = (0..16).map(|_| fixture()).collect();
        let ids: Vec<_> = (1..=16).map(|i| format!("page-{i}")).collect();
        let mut pages: Vec<_> = ids
            .iter()
            .zip(apps.iter_mut())
            .map(|(id, app)| (id.as_str(), app))
            .collect();
        cdp.tick_pages(&mut pages).unwrap();
        target_command(
            &mut cdp,
            &mut pages,
            client,
            4,
            "Target.createTarget",
            json!({"url":"about:blank"}),
            true,
            None,
        );
        assert_eq!(target_reply(&mut socket)["error"]["code"], -32000);
        assert!(cdp.take_target_request().is_none());
    }

    #[test]
    fn target_host_failed_creation_and_invalid_outcomes_never_claim_success() {
        for case in 0..5 {
            let (mut first, mut second) = (fixture(), fixture());
            let mut cdp = BrowserCdp::bind(0).unwrap();
            cdp.tick_pages(&mut [("page-1", &mut first)]).unwrap();
            let mut socket = wire(&cdp, "/devtools/browser/browser-1");
            let client = cdp.server.client_ids()[0];
            target_command(
                &mut cdp,
                &mut [("page-1", &mut first)],
                client,
                1,
                "Target.createTarget",
                json!({"url":""}),
                true,
                None,
            );
            let request = cdp
                .take_target_request()
                .expect("create host handoff required");
            let result = match case {
                0 => cdp.complete_target_request(
                    request,
                    Err("Native tab admission failed".into()),
                    &mut [("page-1", &mut first)],
                ),
                1 => cdp.complete_target_request(
                    request,
                    Ok(TargetOutcome::Created("page-1".into())),
                    &mut [("page-1", &mut first)],
                ),
                2 => cdp.complete_target_request(
                    request,
                    Ok(TargetOutcome::Created("page-99".into())),
                    &mut [("page-1", &mut first)],
                ),
                3 => cdp.complete_target_request(
                    request,
                    Ok(TargetOutcome::Closed),
                    &mut [("page-1", &mut first)],
                ),
                _ => cdp.complete_target_request(
                    request,
                    Ok(TargetOutcome::Created("page-7".into())),
                    &mut [("page-7", &mut second)],
                ),
            };
            assert_eq!(
                result.is_ok(),
                case == 0,
                "invalid host outcomes must fail closed"
            );
            assert_eq!(target_reply(&mut socket)["error"]["code"], -32000);
            assert!(cdp.take_target_request().is_none());
        }
    }

    #[test]
    fn target_host_disconnect_before_handoff_cancels_without_replay() {
        let mut first = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut first)]).unwrap();
        let socket = wire(&cdp, "/devtools/browser/browser-1");
        let client = cdp.server.client_ids()[0];
        target_command(
            &mut cdp,
            &mut [("page-1", &mut first)],
            client,
            1,
            "Target.createTarget",
            json!({"url":""}),
            true,
            None,
        );
        assert!(
            cdp.target_request.is_some(),
            "a real action must be queued before disconnect"
        );
        drop(socket);
        let deadline = Instant::now() + Duration::from_secs(3);
        while cdp.server.client_ids().contains(&client) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cdp.take_target_request().is_none());
        let _replacement = wire(&cdp, "/devtools/browser/browser-1");
        assert!(cdp.take_target_request().is_none());
        assert_eq!(cdp.live_targets, ["page-1"]);
    }

    #[test]
    fn target_host_disconnect_after_handoff_completes_once_without_retargeting() {
        let (mut first, mut second) = (fixture(), fixture());
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut first)]).unwrap();
        let socket = wire(&cdp, "/devtools/browser/browser-1");
        let client = cdp.server.client_ids()[0];
        target_command(
            &mut cdp,
            &mut [("page-1", &mut first)],
            client,
            1,
            "Target.createTarget",
            json!({"url":""}),
            true,
            None,
        );
        let request = cdp.take_target_request().unwrap();
        drop(socket);
        let deadline = Instant::now() + Duration::from_secs(3);
        while cdp.server.client_ids().contains(&client) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut replacement = wire(&cdp, "/devtools/browser/browser-1");
        cdp.complete_target_request(
            request,
            Ok(TargetOutcome::Created("page-7".into())),
            &mut [("page-1", &mut first), ("page-7", &mut second)],
        )
        .unwrap();
        assert!(matches!(replacement.read(), Err(tungstenite::Error::Io(_))));
        assert!(cdp.take_target_request().is_none());
        assert_eq!(cdp.live_targets, ["page-1", "page-7"]);
    }

    #[test]
    fn target_host_ticket_and_close_activate_outcomes_are_checked() {
        for close in [false, true] {
            let (mut first, mut second) = (fixture(), fixture());
            let mut cdp = BrowserCdp::bind(0).unwrap();
            cdp.tick_pages(&mut [("page-1", &mut first), ("page-7", &mut second)])
                .unwrap();
            let mut socket = wire(&cdp, "/devtools/browser/browser-1");
            let client = cdp.server.client_ids()[0];
            let method = if close {
                "Target.closeTarget"
            } else {
                "Target.activateTarget"
            };
            target_command(
                &mut cdp,
                &mut [("page-1", &mut first), ("page-7", &mut second)],
                client,
                1,
                method,
                json!({"targetId":"page-7"}),
                true,
                None,
            );
            let request = cdp.take_target_request().unwrap();
            // The ticket cannot be manufactured by an embedding. This internal
            // forged-ticket control proves broker identity as well as ownership.
            let forged = TargetRequest {
                action: request.action.clone(),
                ticket: Arc::new(()),
            };
            assert!(
                cdp.complete_target_request(
                    forged,
                    Ok(TargetOutcome::Activated),
                    &mut [("page-1", &mut first), ("page-7", &mut second)]
                )
                .is_err()
            );
            assert!(cdp.target_request.is_some());
            let result = if close {
                cdp.complete_target_request(
                    request,
                    Ok(TargetOutcome::Closed),
                    &mut [("page-1", &mut first), ("page-7", &mut second)],
                )
            } else {
                cdp.complete_target_request(
                    request,
                    Ok(TargetOutcome::Activated),
                    &mut [("page-1", &mut first)],
                )
            };
            assert!(result.is_err());
            assert_eq!(target_reply(&mut socket)["error"]["code"], -32000);
            assert!(cdp.target_request.is_none());
        }
    }

    #[test]
    fn target_host_single_flight_completion_requires_a_fresh_tick_to_drain() {
        let (mut first, mut second) = (fixture(), fixture());
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut first)]).unwrap();
        let mut socket = wire(&cdp, "/devtools/browser/browser-1");
        for request in [
            json!({"id":1,"method":"Target.createTarget","params":{"url":"about:blank"}}),
            json!({"id":2,"method":"Target.getTargets"}),
        ] {
            socket
                .send(tungstenite::Message::Text(request.to_string().into()))
                .unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        let request = loop {
            assert!(Instant::now() < deadline, "real create handoff missing");
            cdp.tick_pages_with_target_host(&mut [("page-1", &mut first)])
                .unwrap();
            if let Some(request) = cdp.take_target_request() {
                break request;
            }
            if let Ok(tungstenite::Message::Text(text)) = socket.read() {
                panic!("mutation replied before native host: {text}");
            }
        };
        cdp.tick_pages_with_target_host(&mut [("page-1", &mut first)])
            .unwrap();
        assert!(matches!(socket.read(), Err(tungstenite::Error::Io(_))));
        cdp.complete_target_request(
            request,
            Ok(TargetOutcome::Created("page-7".into())),
            &mut [("page-1", &mut first), ("page-7", &mut second)],
        )
        .unwrap();
        assert_eq!(target_reply(&mut socket)["id"], 1);
        assert!(
            matches!(socket.read(), Err(tungstenite::Error::Io(_))),
            "completion must not recursively drain queued commands"
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(Instant::now() < deadline);
            cdp.tick_pages_with_target_host(&mut [("page-1", &mut first), ("page-7", &mut second)])
                .unwrap();
            if let Ok(tungstenite::Message::Text(text)) = socket.read() {
                let reply: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(reply["id"], 2);
                assert_eq!(reply["result"]["targetInfos"].as_array().unwrap().len(), 2);
                break;
            }
        }
    }

    #[test]
    fn target_host_activate_and_close_reconcile_before_reply() {
        let (mut first, mut second) = (fixture(), fixture());
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut first), ("page-7", &mut second)])
            .unwrap();
        let mut socket = wire(&cdp, "/devtools/browser/browser-1");
        let mut direct = wire(&cdp, "/devtools/page/page-7");
        let client = cdp
            .server
            .client_ids()
            .into_iter()
            .find(|client| !cdp.server.page_client_ids().contains(client))
            .unwrap();
        let attached = rpc_pages(
            &mut cdp,
            &mut [("page-1", &mut first), ("page-7", &mut second)],
            &mut socket,
            1,
            "Target.attachToTarget",
            json!({"targetId":"page-7","flatten":true}),
            None,
        );
        let session = attached["result"]["sessionId"].as_str().unwrap().to_owned();
        let pending_route = Route {
            client,
            session: Some(session.clone()),
        };
        cdp.pending.push(Pending {
            target: "page-7".into(),
            route: pending_route,
            id: json!(99),
            generation: second.generation,
        });
        target_command(
            &mut cdp,
            &mut [("page-1", &mut first), ("page-7", &mut second)],
            client,
            2,
            "Target.activateTarget",
            json!({"targetId":"page-7"}),
            true,
            None,
        );
        let request = cdp
            .take_target_request()
            .expect("activation needs actual native host");
        assert_eq!(
            request.action(),
            &TargetAction::Activate {
                target: "page-7".into()
            }
        );
        cdp.complete_target_request(
            request,
            Ok(TargetOutcome::Activated),
            &mut [("page-1", &mut first), ("page-7", &mut second)],
        )
        .unwrap();
        assert_eq!(target_reply(&mut socket), json!({"id":2,"result":{}}));
        target_command(
            &mut cdp,
            &mut [("page-1", &mut first), ("page-7", &mut second)],
            client,
            3,
            "Target.closeTarget",
            json!({"targetId":"page-7"}),
            true,
            None,
        );
        let request = cdp
            .take_target_request()
            .expect("closure needs actual native host");
        assert_eq!(
            request.action(),
            &TargetAction::Close {
                target: "page-7".into()
            }
        );
        cdp.complete_target_request(
            request,
            Ok(TargetOutcome::Closed),
            &mut [("page-1", &mut first)],
        )
        .unwrap();
        assert_eq!(
            target_reply(&mut socket)["id"],
            99,
            "pending navigation teardown precedes close success"
        );
        assert_eq!(
            target_reply(&mut socket)["method"],
            "Target.detachedFromTarget"
        );
        assert_eq!(
            target_reply(&mut socket),
            json!({"id":3,"result":{"success":true}})
        );
        assert!(read_wire(&mut direct).is_err());
        assert_eq!(cdp.live_targets, ["page-1"]);
    }

    #[test]
    fn multiple_targets_keep_dom_input_sessions_and_identity_separate() {
        let (mut first, mut second) = (fixture(), fixture());
        first.document.title = "First tab".into();
        second.document.title = "Second tab".into();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut first), ("page-7", &mut second)])
            .unwrap();
        let mut browser = wire(&cdp, "/devtools/browser/browser-1");
        let mut direct = wire(&cdp, "/devtools/page/page-7");
        let result = rpc_pages(
            &mut cdp,
            &mut [("page-1", &mut first), ("page-7", &mut second)],
            &mut browser,
            1,
            "Target.getTargets",
            json!({}),
            None,
        );
        assert_eq!(result["result"]["targetInfos"].as_array().unwrap().len(), 2);
        let attached = rpc_pages(
            &mut cdp,
            &mut [("page-1", &mut first), ("page-7", &mut second)],
            &mut browser,
            2,
            "Target.attachToTarget",
            json!({"targetId":"page-7","flatten":true}),
            None,
        );
        let session = attached["result"]["sessionId"].as_str().unwrap().to_owned();
        let tree = rpc_pages(
            &mut cdp,
            &mut [("page-7", &mut second), ("page-1", &mut first)],
            &mut browser,
            3,
            "Page.getFrameTree",
            json!({}),
            Some(&session),
        );
        assert_eq!(tree["result"]["frameTree"]["frame"]["id"], "frame-7");
        let (second_input, input_id) = input(&second);
        let focused = rpc_pages(
            &mut cdp,
            &mut [("page-7", &mut second), ("page-1", &mut first)],
            &mut browser,
            4,
            "DOM.focus",
            json!({"nodeId":input_id}),
            Some(&session),
        );
        assert!(focused.get("error").is_none());
        let edited = rpc_pages(
            &mut cdp,
            &mut [("page-1", &mut first), ("page-7", &mut second)],
            &mut direct,
            5,
            "Input.insertText",
            json!({"text":" SECOND"}),
            None,
        );
        assert!(edited.get("error").is_none());
        assert_eq!(
            second.values.get(&second_input).map(String::as_str),
            Some("old SECOND")
        );
        assert!(first.values.is_empty());
        let ambiguous = rpc_pages(
            &mut cdp,
            &mut [("page-1", &mut first), ("page-7", &mut second)],
            &mut browser,
            6,
            "Target.getTargetInfo",
            json!({}),
            None,
        );
        assert_eq!(ambiguous["error"]["code"], -32602);
        let pending_route = cdp
            .scopes
            .keys()
            .find(|route| route.session.as_deref() == Some(&session))
            .unwrap()
            .clone();
        cdp.pending.push(Pending {
            target: "page-7".into(),
            route: pending_route,
            id: json!(99),
            generation: second.generation,
        });
        cdp.tick_pages(&mut [("page-1", &mut first)]).unwrap();
        let cancelled: Value =
            serde_json::from_str(&read_wire(&mut browser).unwrap().into_text().unwrap()).unwrap();
        assert_eq!(cancelled["id"], 99);
        assert_eq!(cancelled["sessionId"], session);
        assert_eq!(cancelled["error"]["message"], "Target closed");
        let detached: Value =
            serde_json::from_str(&read_wire(&mut browser).unwrap().into_text().unwrap()).unwrap();
        assert_eq!(detached["method"], "Target.detachedFromTarget");
        assert_eq!(detached["params"]["sessionId"], session);
        assert!(read_wire(&mut direct).is_err());
        let stale = rpc_pages(
            &mut cdp,
            &mut [("page-1", &mut first)],
            &mut browser,
            7,
            "Input.insertText",
            json!({"text":"must not enter first"}),
            Some(&session),
        );
        assert_eq!(stale["error"]["code"], -32000);
        assert!(first.values.is_empty());
        assert!(
            cdp.tick_pages(&mut [("page-1", &mut first), ("page-7", &mut second)])
                .is_err()
        );
        cdp.tick_pages(&mut [("page-1", &mut first), ("page-9", &mut second)])
            .unwrap();
        let targets = rpc_pages(
            &mut cdp,
            &mut [("page-9", &mut second), ("page-1", &mut first)],
            &mut browser,
            8,
            "Target.getTargets",
            json!({}),
            None,
        );
        assert_eq!(targets["result"]["targetInfos"][0]["targetId"], "page-9");
        assert!(
            cdp.tick_pages(&mut [("page-1", &mut first), ("page-1", &mut second)])
                .is_err()
        );
        assert_eq!(cdp.live_targets, ["page-9", "page-1"]);
    }

    #[test]
    fn equal_navigation_generations_and_events_remain_target_scoped() {
        let (mut first, mut second) = (fixture(), fixture());
        first.generation = 3;
        second.generation = 3;
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut first), ("page-7", &mut second)])
            .unwrap();
        let mut one = wire(&cdp, "/devtools/page/page-1");
        let mut seven = wire(&cdp, "/devtools/page/page-7");
        let clients = cdp.server.page_clients();
        let route_for = |target: &str| Route {
            client: clients.iter().find(|(_, id)| id == target).unwrap().0,
            session: None,
        };
        let r1 = route_for("page-1");
        let r7 = route_for("page-7");
        for (target, route, app) in [("page-1", &r1, &mut first), ("page-7", &r7, &mut second)] {
            cdp.dispatch_page(app, target, route, false, "Page.enable", &json!({}))
                .unwrap();
            cdp.dispatch_page(app, target, route, false, "DOM.enable", &json!({}))
                .unwrap();
            cdp.scopes.get_mut(route).unwrap().pressed = Some((1, 2, app.geometry_revision));
            cdp.pending.push(Pending {
                target: target.into(),
                route: route.clone(),
                id: json!(target),
                generation: 3,
            });
        }
        second.cdp_events.push(Event::Started);
        second.cdp_events.push(Event::Committed {
            frame: frame(&second),
        });
        second.cdp_events.push(Event::Finished {
            generation: 3,
            error: Some("second-only failure".into()),
        });
        cdp.flush_page_events("page-7", &mut second);
        assert_eq!(cdp.pending.len(), 1);
        assert_eq!(cdp.pending[0].target, "page-1");
        assert!(cdp.scopes[&r1].pressed.is_some());
        assert!(cdp.scopes[&r7].pressed.is_none());
        let mut received = Vec::new();
        for _ in 0..5 {
            received.push(
                serde_json::from_str::<Value>(&read_wire(&mut seven).unwrap().into_text().unwrap())
                    .unwrap(),
            );
        }
        assert_eq!(received[0]["params"]["frameId"], "frame-7");
        assert!(received.iter().any(|reply| reply["id"] == "page-7"
            && reply["result"]["errorText"] == "second-only failure"));
        assert!(
            received
                .iter()
                .any(|event| event["method"] == "Page.frameNavigated"
                    && event["params"]["frame"]["id"] == "frame-7")
        );
        assert!(
            matches!(one.read(), Err(tungstenite::Error::Io(error)) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
        );
        cdp.flush_page_events("page-7", &mut second);
        assert_eq!(cdp.pending.len(), 1);
        first.generation = 4;
        cdp.flush_page_events("page-1", &mut first);
        let aborted: Value =
            serde_json::from_str(&read_wire(&mut one).unwrap().into_text().unwrap()).unwrap();
        assert_eq!(aborted["id"], "page-1");
        assert_eq!(aborted["result"]["frameId"], "frame-1");
        assert!(
            aborted["result"]["errorText"]
                .as_str()
                .unwrap()
                .contains("ERR_ABORTED")
        );
    }

    #[test]
    fn queued_milestones_are_separate_on_wire_and_navigation_waits_for_load() {
        let mut app = fixture();
        app.generation = 3;
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick(&mut app);
        let mut socket = wire(&cdp, "/devtools/page/page-1");
        let route = Route {
            client: cdp.server.page_client_ids()[0],
            session: None,
        };
        cdp.dispatch(&mut app, &route, false, "Page.enable", &json!({}))
            .unwrap();
        cdp.dispatch(&mut app, &route, false, "DOM.enable", &json!({}))
            .unwrap();
        cdp.pending.push(Pending {
            target: TARGET.into(),
            route: route.clone(),
            id: json!(91),
            generation: 3,
        });
        app.cdp_events.push(Event::Started);
        app.cdp_events.push(Event::Committed { frame: frame(&app) });
        cdp.flush_events(&mut app);
        let mut next = || {
            serde_json::from_str::<Value>(&read_wire(&mut socket).unwrap().into_text().unwrap())
                .unwrap()
        };
        let committed: Vec<_> = (0..3).map(|_| next()).collect();
        assert_eq!(
            committed
                .iter()
                .map(|event| event["method"].as_str().unwrap())
                .collect::<Vec<_>>(),
            [
                "Page.frameStartedLoading",
                "DOM.documentUpdated",
                "Page.frameNavigated"
            ]
        );
        assert_eq!(
            cdp.pending.len(),
            1,
            "Document commit is not navigation completion"
        );
        let dcl_at = Instant::now();
        app.cdp_events.push(Event::DocumentUpdated);
        app.cdp_events.push(Event::DomContentLoaded { at: dcl_at });
        cdp.flush_events(&mut app);
        assert_eq!(next()["method"], "DOM.documentUpdated");
        let dcl = next();
        assert_eq!(dcl["method"], "Page.domContentEventFired");
        assert_eq!(
            dcl["params"]["timestamp"],
            dcl_at.duration_since(cdp.started).as_secs_f64()
        );
        assert_eq!(cdp.pending.len(), 1, "DCL is not load completion");
        let load_at = Instant::now();
        app.cdp_events.push(Event::LoadComplete { at: load_at });
        app.cdp_events.push(Event::Finished {
            generation: 3,
            error: None,
        });
        cdp.flush_events(&mut app);
        let load = next();
        assert_eq!(load["method"], "Page.loadEventFired");
        assert!(
            load["params"]["timestamp"].as_f64().unwrap()
                >= dcl["params"]["timestamp"].as_f64().unwrap()
        );
        assert_eq!(next()["id"], 91);
        assert_eq!(next()["method"], "Page.frameStoppedLoading");
        assert!(cdp.pending.is_empty());
        app.cdp_events.push(Event::DocumentUpdated);
        cdp.flush_events(&mut app);
        assert_eq!(next()["method"], "DOM.documentUpdated");
        drop(next);
        assert!(
            matches!(socket.read(), Err(tungstenite::Error::Io(error))
            if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut)),
            "A later projection must not repeat lifecycle events"
        );
    }
    #[test]
    fn device_metrics_clear_preserves_scale_and_later_host_resizes() {
        let mut app = fixture();
        app.set_chrome(false);
        let mut cdp = BrowserCdp::bind(0).unwrap();
        let r = route();
        let set = "Emulation.setDeviceMetricsOverride";
        let clear = "Emulation.clearDeviceMetricsOverride";
        let size = json!({"width":640,"height":480});
        app.resize_surface(3840, 2160);
        cdp.dispatch(&mut app, &r, false, set, &size).unwrap();
        app.resize_surface(3840, 2160); // Unchanged pane after opening a sibling.
        assert_eq!((app.width, app.height), (640, 480));
        cdp.dispatch(&mut app, &r, false, clear, &json!({}))
            .unwrap();
        assert_eq!((app.width, app.height), (3840, 2160));
        app.set_system_scale(200);
        app.resize_surface(1601, 1201);
        cdp.dispatch(&mut app, &r, false, set, &size).unwrap();
        app.resize_surface(1602, 1202); // Both round to 801 by 601.
        assert_eq!((app.width, app.height), (801, 601));
        app.resize_surface(1600, 1200);
        cdp.dispatch(&mut app, &r, false, set, &size).unwrap();
        app.resize_surface(1280, 960); // Even an equal logical size supersedes the override.
        cdp.dispatch(&mut app, &r, false, clear, &json!({}))
            .unwrap();
        assert_eq!((app.width, app.height), (640, 480));
        assert_eq!(app.metrics()["visualViewport"]["clientWidth"], 1280);
        cdp.dispatch(&mut app, &r, false, set, &size).unwrap();
        app.resize(720, 540);
        cdp.dispatch(&mut app, &r, false, clear, &json!({}))
            .unwrap();
        assert_eq!((app.width, app.height), (720, 540));
    }

    #[test]
    fn device_metrics_fit_the_actual_toolbar_before_mutating() {
        let mut app = fixture();
        app.bookmarks_bar = true;
        app.resize(600, 260);
        let mut cdp = BrowserCdp::bind(0).unwrap();
        let r = route();
        let set = "Emulation.setDeviceMetricsOverride";
        for height in [480, 160, 200] {
            cdp.dispatch(
                &mut app,
                &r,
                false,
                set,
                &json!({"width":840,"height":height}),
            )
            .unwrap();
            assert_eq!(app.viewport_height(), height);
        }
        let revision = app.geometry_revision;
        let err = cdp
            .dispatch(
                &mut app,
                &r,
                false,
                set,
                &json!({"width":900,"height":1800}),
            )
            .unwrap_err();
        assert_eq!(err.0, -32602);
        assert_eq!(revision, app.geometry_revision);
        app.set_debugging(false);
        assert_eq!((app.width, app.height), (600, 260));
    }

    #[test]
    fn toolbar_free_cdp_uses_the_full_page_surface_and_coordinates() {
        let mut app = fixture();
        app.set_chrome(false);
        app.resize(640, 480);
        app.refresh_layout();
        let (node, _) = input(&app);
        let rect = app.boxes.iter().find(|rect| rect.node == node).unwrap();
        let model = app.box_model(node).unwrap();
        assert_eq!(model["model"]["content"][1], rect.y);
        assert_eq!(app.metrics()["cssLayoutViewport"]["clientHeight"], 480);
        let surface = app.paint();
        let png = base64::engine::general_purpose::STANDARD
            .decode(app.screenshot().unwrap())
            .unwrap();
        let decoded = image::load_from_memory(&png).unwrap().into_rgb8();
        assert_eq!(decoded.dimensions(), (640, 480));
        let expected: Vec<_> = surface
            .pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        assert_eq!(decoded.into_raw(), expected);
    }

    #[test]
    fn scaled_cdp_keeps_css_input_and_captures_physical_page_pixels() {
        let mut app = fixture();
        app.resize(640, 480);
        let mut cdp = BrowserCdp::bind(0).unwrap();
        let r = route();
        let (node, _) = input(&app);
        app.refresh_layout();
        let baseline = app.box_model(node).unwrap();
        for percent in [75, 100, 125, 127, 167, 200, 300] {
            app.set_system_scale(percent);
            let surface = app.paint();
            let model = app.box_model(node).unwrap();
            assert_eq!(model, baseline, "CSS geometry at {percent}%");
            let metrics = app.metrics();
            assert_eq!(metrics["cssLayoutViewport"]["clientWidth"], 640);
            assert_eq!(metrics["cssLayoutViewport"]["clientHeight"], 480 - TOP - 29);
            assert_eq!(metrics["layoutViewport"]["clientWidth"], surface.width);
            let top = surface.physical_edge(i64::from(TOP)) as usize;
            let bottom = surface.physical_edge(451) as usize;
            assert_eq!(metrics["layoutViewport"]["clientHeight"], bottom - top);
            let png = base64::engine::general_purpose::STANDARD
                .decode(app.screenshot().unwrap())
                .unwrap();
            let decoded = image::load_from_memory(&png).unwrap().into_rgb8();
            assert_eq!(decoded.dimensions(), (surface.width, (bottom - top) as u32));
            let expected: Vec<_> = surface.pixels
                [top * surface.width as usize..bottom * surface.width as usize]
                .iter()
                .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
                .collect();
            assert_eq!(decoded.into_raw(), expected, "physical crop at {percent}%");
            let quad = model["model"]["content"].as_array().unwrap();
            let x = quad[0].as_i64().unwrap() + 3;
            let y = quad[1].as_i64().unwrap() + 3;
            for kind in ["mousePressed", "mouseReleased"] {
                cdp.dispatch(
                    &mut app,
                    &r,
                    false,
                    "Input.dispatchMouseEvent",
                    &json!({"type":kind,"button":"left","x":x,"y":y}),
                )
                .unwrap();
            }
            assert!(app.focus == Focus::Input(node));
        }
    }

    #[test]
    fn cdp_press_cannot_survive_scale_or_resize_reflow() {
        let mut app = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        let r = route();
        let (node, _) = input(&app);
        for resize in [false, true] {
            app.focus = Focus::Page;
            app.refresh_layout();
            let model = app.box_model(node).unwrap();
            let x = model["model"]["content"][0].as_i64().unwrap() + 3;
            let y = model["model"]["content"][1].as_i64().unwrap() + 3;
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Input.dispatchMouseEvent",
                &json!({"type":"mousePressed","button":"left","x":x,"y":y}),
            )
            .unwrap();
            if resize {
                app.resize(640, 480);
            } else {
                app.set_system_scale(200);
            }
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Input.dispatchMouseEvent",
                &json!({"type":"mouseReleased","button":"left","x":x,"y":y}),
            )
            .unwrap();
            assert!(app.focus == Focus::Page);
            assert!(cdp.scopes[&r].pressed.is_none());
        }
    }
    #[test]
    fn actual_dom_attributes_selectors_and_stale_nodes() {
        let mut app = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        let r = route();
        let root = cdp
            .dispatch(&mut app, &r, false, "DOM.getDocument", &json!({"depth":-1}))
            .unwrap();
        assert_eq!(root["root"]["nodeType"], 9);
        assert!(root.to_string().contains("retained()"));
        assert!(cdp.scopes[&r].dom);
        let (_, id) = input(&app);
        let query = cdp
            .dispatch(
                &mut app,
                &r,
                false,
                "DOM.querySelector",
                &json!({"nodeId":root["root"]["nodeId"],"selector":"input[name=q]"}),
            )
            .unwrap();
        assert_eq!(query["nodeId"], id);
        let attrs = cdp
            .dispatch(
                &mut app,
                &r,
                false,
                "DOM.getAttributes",
                &json!({"nodeId":id}),
            )
            .unwrap();
        assert_eq!(attrs["attributes"], json!(["name", "q", "value", "old"]));
        app.dom_epoch += 1;
        assert_eq!(
            cdp.dispatch(&mut app, &r, false, "DOM.focus", &json!({"nodeId":id}))
                .unwrap_err()
                .0,
            -32000
        );
        assert_eq!(
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Runtime.notImplemented",
                &json!({"expression":"1"})
            )
            .unwrap_err()
            .0,
            -32601
        );
    }
    #[test]
    fn runtime_commands_use_the_real_router_but_never_grant_scripting() {
        let mut app = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick(&mut app);
        let mut direct = wire(&cdp, "/devtools/page/page-1");
        let reply = rpc_pages(
            &mut cdp,
            &mut [(TARGET, &mut app)],
            &mut direct,
            1,
            "Runtime.enable",
            json!({}),
            None,
        );
        assert_eq!(reply["result"], json!({}));
        let reply = rpc_pages(
            &mut cdp,
            &mut [(TARGET, &mut app)],
            &mut direct,
            2,
            "Runtime.evaluate",
            json!({"expression":"globalThis.mustNeverExecute=1"}),
            None,
        );
        assert_eq!(reply["error"]["code"], -32000);
        assert!(
            reply["error"]["message"]
                .as_str()
                .unwrap()
                .contains("usable page script realm")
        );
        assert!(cdp.runtime.is_empty());
        let mut browser = wire(&cdp, "/devtools/browser/browser-1");
        let reply = rpc_pages(
            &mut cdp,
            &mut [(TARGET, &mut app)],
            &mut browser,
            3,
            "Runtime.evaluate",
            json!({"expression":"1"}),
            None,
        );
        assert_eq!(reply["error"]["code"], -32000);
        assert!(
            reply["error"]["message"]
                .as_str()
                .unwrap()
                .contains("attached sessionId")
        );
        let reply = rpc_pages(
            &mut cdp,
            &mut [(TARGET, &mut app)],
            &mut direct,
            4,
            "Runtime.notImplemented",
            json!({}),
            None,
        );
        assert_eq!(reply["error"]["code"], -32601);
    }
    #[test]
    fn actual_runtime_queued_commands_cannot_recreate_authority_after_known_disconnect() {
        use crate::scripts::{ScriptSession, SessionUpdate};
        use mg_sparkle::page_session::{
            SessionInput,
            automation::AutomationRequest,
            observer::{ObserverExpectation, ObserverLedger},
        };
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        // A counting admission service is not JavaScript execution proof. It
        // makes any forbidden post-disconnect worker admission observable while
        // retaining the actual Browser gate and transport command provenance.
        struct AdmissionCounter(Arc<AtomicUsize>);
        impl ScriptSession for AdmissionCounter {
            fn id(&self) -> u64 {
                17
            }
            fn try_dispatch(&mut self, _: SessionInput, _: u64) -> Result<u64, String> {
                Err("No fixture page activation".into())
            }
            fn try_automation(&mut self, _: AutomationRequest, _: u64) -> Result<u64, String> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err("Unexpected revoked worker admission".into())
            }
            fn try_recv(&mut self) -> Option<SessionUpdate> {
                None
            }
            fn cancel(&self) {}
            fn charge_active(&mut self, _: Duration) -> Result<(), String> {
                Ok(())
            }
        }
        let mut app = fixture();
        app.cdp_enabled = true;
        app.scripts_enabled = true;
        app.generation = 7;
        app.lifecycle = Some(crate::LifecycleProgress {
            phase: crate::LifecyclePhase::LoadComplete,
            initial_failure: false,
        });
        app.observer_ledger = Some(ObserverLedger::new(ObserverExpectation::Disabled).unwrap());
        let admissions = Arc::new(AtomicUsize::new(0));
        app.page_session = Some(Box::new(AdmissionCounter(admissions.clone())));
        assert!(
            app.runtime_automation_idle(),
            "Actual parent admission gate is usable"
        );
        let (node, _) = input(&app);
        app.focus = Focus::Input(node);
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick(&mut app);
        let mut connection = wire(&cdp, "/devtools/page/page-1");
        let client = cdp.server.client_ids()[0];
        assert_eq!(
            rpc_pages(
                &mut cdp,
                &mut [(TARGET, &mut app)],
                &mut connection,
                1,
                "Runtime.enable",
                json!({}),
                None
            )["result"],
            json!({})
        );
        assert_eq!(cdp.scopes.len(), 1);
        for message in [
            json!({"id":2,"method":"Runtime.evaluate","params":{"expression":"globalThis.revokedMustNotRun=1"}}),
            json!({"id":3,"method":"Input.insertText","params":{"text":"must-not-insert"}}),
        ] {
            connection
                .send(tungstenite::Message::Text(message.to_string().into()))
                .unwrap();
        }
        // Retain the actual queued frames across the known transport-close
        // boundary, exactly where a native-frame queue drain could be delayed.
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut queued = Vec::new();
        while queued.len() < 2 {
            assert!(Instant::now() < deadline, "Actual commands were not queued");
            if let Some(command) = cdp.server.try_recv() {
                queued.push(command);
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(queued[0].message["method"], "Runtime.evaluate");
        assert_eq!(queued[1].message["method"], "Input.insertText");
        assert!(queued.iter().all(|command| command.client == client
            && !command.browser
            && command.target.as_deref() == Some(TARGET)));
        connection.close(None).unwrap();
        drop(connection);
        let deadline = Instant::now() + Duration::from_secs(3);
        while cdp.server.client_ids().contains(&client) {
            assert!(
                Instant::now() < deadline,
                "Transport did not report its owned client closed"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        for command in queued {
            cdp.command_pages(&mut [(TARGET, &mut app)], command);
        }
        assert_eq!(admissions.load(Ordering::SeqCst), 0);
        assert!(app.runtime_automation_idle());
        assert!(app.pending_transaction.is_none());
        assert!(app.values.get(&node).is_none());
        assert!(cdp.scopes.is_empty());
    }
    #[test]
    fn queued_paste_does_not_survive_a_protocol_focus_round_trip() {
        let mut app = fixture();
        app.document = document::parse("<input name=q><input id=b>", "http://localhost/");
        app.set_host_clipboard_enabled(true);
        let first = input(&app).1;
        let other = app.node_id(app.document.query_selector(0, "#b").unwrap().unwrap());
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [(TARGET, &mut app)]).unwrap();
        let mut socket = wire(&cdp, "/devtools/page/page-1");
        for (id, target) in [(1, first), (2, other), (3, first)] {
            let reply = rpc_pages(
                &mut cdp,
                &mut [(TARGET, &mut app)],
                &mut socket,
                id,
                "DOM.focus",
                json!({"nodeId":target}),
                None,
            );
            assert_eq!(reply["result"], json!({}), "{reply}");
            if id == 1 {
                app.paste_from_source(crate::PasteSource::Clipboard, false);
            }
        }
        assert!(app.take_paste_request().is_none());
        app.paste_from_source(crate::PasteSource::Clipboard, false);
        assert!(app.take_paste_request().is_some());
    }

    #[test]
    fn input_is_atomic_bounded_and_raw_key_does_not_duplicate_char() {
        let mut app = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        let r = route();
        let (_, id) = input(&app);
        cdp.dispatch(&mut app, &r, false, "DOM.focus", &json!({"nodeId":id}))
            .unwrap();
        let Focus::Input(node) = app.focus else {
            panic!("input focus")
        };
        let i = app.input_item(node).unwrap();
        app.select_all = true;
        let oversized = "x".repeat(8192);
        for (method, params) in [
            ("Input.insertText", json!({"text":oversized})),
            (
                "Input.dispatchKeyEvent",
                json!({"type":"char","text":oversized}),
            ),
            (
                "Input.dispatchKeyEvent",
                json!({"type":"keyDown","key":"x","text":oversized}),
            ),
        ] {
            assert_eq!(
                cdp.dispatch(&mut app, &r, false, method, &params)
                    .unwrap_err()
                    .0,
                -32602
            );
            assert!(app.select_all);
            assert_eq!(app.field_value(i, "old"), "old");
        }
        cdp.dispatch(
            &mut app,
            &r,
            false,
            "Input.dispatchKeyEvent",
            &json!({"type":"rawKeyDown","key":"x"}),
        )
        .unwrap();
        assert!(app.select_all);
        cdp.dispatch(
            &mut app,
            &r,
            false,
            "Input.dispatchKeyEvent",
            &json!({"type":"char","text":"é"}),
        )
        .unwrap();
        cdp.dispatch(
            &mut app,
            &r,
            false,
            "Input.dispatchKeyEvent",
            &json!({"type":"keyUp","key":"x"}),
        )
        .unwrap();
        assert_eq!(app.field_value(i, "old"), "é");
        app.insert_cdp_text(&"x".repeat(8189)).unwrap();
        assert_eq!(app.field_value(i, "old").len(), 8191);
        assert!(app.insert_cdp_text("y").is_err());
        assert_eq!(app.field_value(i, "old").len(), 8191);
    }
    #[test]
    fn immediate_activation_rejection_is_a_protocol_error_not_dropped_success() {
        use mg_sparkle::page_session::{InputKind, SessionInput};
        for condition in ["pending", "closed", "loading"] {
            let mut app = fixture();
            let mut cdp = BrowserCdp::bind(0).unwrap();
            let r = route();
            let (node, id) = input(&app);
            // Exercise the parent admission state without starting a worker in
            // the unit-test executable. Actual session ownership is tested by
            // the independent restricted-process tests.
            match condition {
                "pending" => {
                    app.pending_transaction = Some(crate::PendingTransaction::Activation {
                        identity: crate::TransactionIdentity {
                            generation: app.generation,
                            session_id: 7,
                            sequence: 1,
                            revision: app.page_revision,
                        },
                        input: SessionInput {
                            kind: InputKind::Click { target: node },
                            edits: vec![],
                        },
                    })
                }
                "closed" => app.script_blocked = true,
                "loading" => app.loading = true,
                _ => unreachable!(),
            }
            cdp.dispatch(&mut app, &r, false, "DOM.focus", &json!({"nodeId":id}))
                .unwrap();
            app.select_all = true;
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Input.insertText",
                &json!({"text":"newer café"}),
            )
            .unwrap();
            let version = app.edit_versions[&node];
            let epoch = app.dom_epoch;
            app.refresh_layout();
            let link = app
                .hits
                .iter()
                .find(|hit| matches!(hit.action, crate::Action::Link { .. }))
                .unwrap();
            let x = link.x + 1;
            let y = link.y + 1 - TOP;
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Input.dispatchMouseEvent",
                &json!({"type":"mousePressed","button":"left","x":x,"y":y}),
            )
            .unwrap();
            let rejected = cdp
                .dispatch(
                    &mut app,
                    &r,
                    false,
                    "Input.dispatchMouseEvent",
                    &json!({"type":"mouseReleased","button":"left","x":x,"y":y}),
                )
                .unwrap_err();
            assert_eq!(rejected.0, -32000, "{condition}: {rejected:?}");
            assert!(cdp.scopes[&r].pressed.is_none());
            assert_eq!(
                cdp.dispatch(
                    &mut app,
                    &r,
                    false,
                    "Input.dispatchKeyEvent",
                    &json!({"type":"keyDown","key":"Enter"})
                )
                .unwrap_err()
                .0,
                -32000,
                "{condition}"
            );
            assert_eq!(app.generation, 0);
            assert_eq!(app.inflight, 0);
            assert_eq!(app.dom_epoch, epoch);
            assert_eq!(app.edit_versions[&node], version);
            assert_eq!(app.values[&node], "newer café");
            assert_eq!(app.pending_transaction.is_some(), condition == "pending");

            // Backpressure applies to activation, not subsequent typing or
            // nonactivation mouse events. A release without a press is a no-op.
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Input.insertText",
                &json!({"text":" again"}),
            )
            .unwrap();
            assert!(app.edit_versions[&node] > version);
            assert_eq!(app.values[&node], "newer café again");
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Input.dispatchMouseEvent",
                &json!({"type":"mouseReleased","button":"left","x":x,"y":y}),
            )
            .unwrap();
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Input.dispatchMouseEvent",
                &json!({"type":"mouseMoved","x":0,"y":0}),
            )
            .unwrap();
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Input.dispatchMouseEvent",
                &json!({"type":"mouseWheel","x":0,"y":0,"deltaY":1}),
            )
            .unwrap();
            for kind in ["mousePressed", "mouseReleased"] {
                cdp.dispatch(
                    &mut app,
                    &r,
                    false,
                    "Input.dispatchMouseEvent",
                    &json!({"type":kind,"button":"left","x":1000,"y":600}),
                )
                .unwrap();
            }
        }
    }
    #[test]
    fn viewport_geometry_scroll_click_and_png_exclude_browser_chrome() {
        let mut app = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        let r = route();
        let (node, id) = input(&app);
        app.refresh_layout();
        let first = app.box_model(node).unwrap()["model"]["content"].clone();
        app.scroll = 12;
        app.dirty = true;
        let model = cdp
            .dispatch(
                &mut app,
                &r,
                false,
                "DOM.getBoxModel",
                &json!({"nodeId":id}),
            )
            .unwrap();
        let quad = &model["model"]["content"];
        assert_eq!(quad[1].as_i64().unwrap(), first[1].as_i64().unwrap() - 12);
        let x = quad[0].as_i64().unwrap() + 3;
        let y = quad[1].as_i64().unwrap() + 3;
        for kind in ["mousePressed", "mouseReleased"] {
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Input.dispatchMouseEvent",
                &json!({"type":kind,"x":x,"y":y,"button":"left"}),
            )
            .unwrap();
        }
        assert!(matches!(app.focus, Focus::Input(_)));
        assert!(
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Input.dispatchMouseEvent",
                &json!({"type":"mousePressed","x":3,"y":-1,"button":"left"})
            )
            .is_err()
        );
        let metrics = app.metrics();
        assert_eq!(metrics["cssLayoutViewport"]["pageY"], 12);
        let png = app.screenshot().unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(png)
            .unwrap();
        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap();
        assert_eq!(
            (decoded.width(), decoded.height()),
            (app.width, app.height - TOP as u32 - 29)
        );
        assert!(app.dirty);
        assert!(
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Page.captureScreenshot",
                &json!({"format":"jpeg"})
            )
            .is_err()
        );
        assert!(
            cdp.dispatch(
                &mut app,
                &r,
                false,
                "Page.captureScreenshot",
                &json!({"captureBeyondViewport":true})
            )
            .is_err()
        );
    }
    #[test]
    fn attached_sessions_scope_enablement_and_reject_detached_commands() {
        let mut app = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        let _connection = wire(&cdp, "/devtools/browser/browser-1");
        let r = Route {
            client: cdp.server.client_ids()[0],
            session: None,
        };
        assert!(
            cdp.dispatch(&mut app, &r, true, "Page.getFrameTree", &json!({}))
                .is_err()
        );
        assert!(
            cdp.dispatch(
                &mut app,
                &r,
                true,
                "Target.attachToTarget",
                &json!({"targetId":TARGET,"flatten":false})
            )
            .is_err()
        );
        let one = cdp
            .dispatch(
                &mut app,
                &r,
                true,
                "Target.attachToTarget",
                &json!({"targetId":TARGET,"flatten":true}),
            )
            .unwrap();
        let two = cdp
            .dispatch(
                &mut app,
                &r,
                true,
                "Target.attachToTarget",
                &json!({"targetId":TARGET,"flatten":true}),
            )
            .unwrap();
        let first = Route {
            client: r.client,
            session: Some(one["sessionId"].as_str().unwrap().into()),
        };
        let second = Route {
            client: r.client,
            session: Some(two["sessionId"].as_str().unwrap().into()),
        };
        cdp.dispatch(&mut app, &first, true, "Page.enable", &json!({}))
            .unwrap();
        assert!(cdp.scopes[&first].page);
        assert!(!cdp.scopes[&second].page);
        cdp.dispatch(&mut app, &r, true, "Target.detachFromTarget", &one)
            .unwrap();
        cdp.command(
            &mut app,
            Command {
                client: r.client,
                browser: true,
                target: None,
                message: json!({"id":7,"method":"Page.enable","sessionId":one["sessionId"]}),
            },
        );
        assert!(!cdp.scopes.contains_key(&first));
        assert!(cdp.scopes.contains_key(&second));
    }
    #[test]
    fn metadata_uses_committed_page_and_every_advertised_method_is_recognized() {
        let mut app = fixture();
        app.page_url = "https://example.org/path#part".into();
        app.address = "https://example.org/loading".into();
        let current = frame(&app);
        assert_eq!(current["url"], "https://example.org/path");
        assert_eq!(current["urlFragment"], "#part");
        let mut cdp = BrowserCdp::bind(0).unwrap();
        let version = cdp
            .dispatch(&mut app, &route(), false, "Browser.getVersion", &json!({}))
            .unwrap();
        assert_eq!(version["userAgent"], crate::net::USER_AGENT);
        let schema: Value =
            serde_json::from_str(include_str!("../../../docs/cdp-protocol.json")).unwrap();
        for domain in schema["domains"].as_array().unwrap() {
            for command in domain["commands"].as_array().unwrap() {
                let method = format!(
                    "{}.{}",
                    domain["domain"].as_str().unwrap(),
                    command["name"].as_str().unwrap()
                );
                // Intentionally unsupported param prevents mutations; unknown methods
                // must not masquerade as implemented members of our published schema.
                let error = cdp
                    .dispatch(
                        &mut app,
                        &route(),
                        false,
                        &method,
                        &json!({"__invalid":true}),
                    )
                    .unwrap_err();
                assert_ne!(error.0, -32601, "advertised but unimplemented: {method}");
            }
        }
    }
    #[test]
    fn legacy_script_fatal_navigation_failure_boundary_preserves_delivered_document() {
        check_navigation_failure_boundary("legacy-script");
    }

    #[test]
    fn modern_script_fatal_navigation_failure_boundary_remains_terminal() {
        check_navigation_failure_boundary("modern-script");
    }

    #[test]
    fn legacy_worker_error_navigation_failure_boundary_remains_infrastructure() {
        check_navigation_failure_boundary("legacy-worker");
    }

    #[test]
    fn legacy_network_error_navigation_failure_boundary_remains_transport() {
        check_navigation_failure_boundary("legacy-network");
    }

    fn check_navigation_failure_boundary(case: &str) {
        use crate::{
            InitialScriptFailure, InitialScriptStatus, Loaded, ScriptLoad,
            scripts::{ScriptRuntime, ScriptSession, SessionUpdate, SourceWireMode},
        };
        use mg_sparkle::page_session::{
            ArenaSnapshot, LifecyclePhase, LifecycleProgress, RealmState, SessionInput,
            SessionReply,
        };
        use std::sync::{Arc, Mutex};

        struct Runtime(SourceWireMode);
        impl ScriptRuntime for Runtime {
            fn source_wire_mode(&self) -> SourceWireMode {
                self.0
            }
            fn set_generation(&self, _: u64) -> Result<(), String> {
                Ok(())
            }
            fn start(
                &self,
                _: mg_sparkle::js_browser::Request,
                _: u64,
            ) -> Result<(Box<dyn ScriptSession>, SessionReply), String> {
                Err("This control injects the frozen delivered reply, never starts code".into())
            }
            fn close(&self) {}
            fn wait_idle(&self) -> Result<(), String> {
                Ok(())
            }
        }
        struct Session(Arc<Mutex<(usize, bool)>>);
        impl ScriptSession for Session {
            fn id(&self) -> u64 {
                71
            }
            fn try_dispatch(&mut self, _: SessionInput, _: u64) -> Result<u64, String> {
                Err("A terminal initial realm cannot accept events".into())
            }
            fn try_recv(&mut self) -> Option<SessionUpdate> {
                None
            }
            fn cancel(&self) {
                self.0.lock().unwrap().1 = true;
            }
            fn charge_active(&mut self, _: Duration) -> Result<(), String> {
                let mut state = self.0.lock().unwrap();
                state.0 += 1;
                if state.0 == 1 {
                    Ok(())
                } else {
                    Err("Initial projection charged twice".into())
                }
            }
        }

        let legacy = case != "modern-script";
        let script_fatal = matches!(case, "legacy-script" | "modern-script");
        let mut app = fixture();
        app.child_pool = Arc::new(Runtime(if legacy {
            SourceWireMode::Legacy
        } else {
            SourceWireMode::Modern
        }));
        app.generation = 3;
        app.loading = true;
        app.fetching = true;
        app.inflight = 1;
        app.scripts_enabled = true;
        app.set_debugging(true);
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick(&mut app);
        let mut socket = wire(&cdp, "/devtools/page/page-1");
        let route = Route {
            client: cdp.server.page_client_ids()[0],
            session: None,
        };
        cdp.dispatch(&mut app, &route, false, "Page.enable", &json!({}))
            .unwrap();
        cdp.dispatch(&mut app, &route, false, "DOM.enable", &json!({}))
            .unwrap();
        cdp.pending.push(Pending {
            target: TARGET.into(),
            route,
            id: json!(91),
            generation: 3,
        });
        app.cdp_events.push(Event::Started);
        let url = "http://localhost/script-loop";
        app.address = url.into();
        let html = "<title>Owned script limit</title><p>Fallback content remains readable</p><script>while(true){}</script>";
        let state = Arc::new(Mutex::new((0, false)));
        let script = if script_fatal {
            let allocations = legacy.then_some(mg_butane::runtime::AllocationReport {
                limit_bytes: 4 * 1024 * 1024,
                accepted_bytes: 0,
                phases: Default::default(),
                first_rejected: None,
            });
            let boa = (!legacy).then(|| {
                let mut report = mg_butane::modern::Engine::new().unwrap().report();
                report.fatal_reason = Some("Owned fuel exhaustion".into());
                report
            });
            Some(Ok(ScriptLoad {
                session: Some(Box::new(Session(state.clone()))),
                reply: SessionReply {
                    snapshot: Some(ArenaSnapshot {
                        nodes: document::parse(html, url).nodes,
                    }),
                    errors: vec!["Owned fuel exhaustion".into()],
                    allocations,
                    boa,
                    lifecycle: (!legacy).then_some(LifecycleProgress {
                        phase: LifecyclePhase::Initializing,
                        initial_failure: true,
                    }),
                    observer: (!legacy)
                        .then_some(mg_sparkle::page_session::observer::ObserverReply::Disabled),
                    ..crate::test_session_reply(RealmState::Fatal)
                },
            }))
        } else if case == "legacy-worker" {
            Some(Err("Owned opaque worker failure".into()))
        } else {
            None
        };
        app.tx
            .send(Loaded {
                generation: 3,
                document: None,
                result: if case == "legacy-network" {
                    Err("Owned transport failure".into())
                } else {
                    Ok(crate::net::Response {
                        resource_same_origin_chain: false,
                        url: url::Url::parse(url).unwrap(),
                        status: 200,
                        content_type: "text/html".into(),
                        content_disposition: None,
                        body: html.as_bytes().to_vec(),
                    })
                },
                script,
                fetch_html_ms: 0.0,
                parse_html_ms: 0.0,
                resource_profile: Default::default(),
                script_fetch_profile: Default::default(),
                script_worker_ms: 0.0,
            })
            .unwrap();
        app.poll();
        cdp.flush_events(&mut app);
        let mut messages = Vec::new();
        for _ in 0..8 {
            let message: Value =
                serde_json::from_str(&read_wire(&mut socket).unwrap().into_text().unwrap())
                    .unwrap();
            let stopped = message["method"] == "Page.frameStoppedLoading";
            messages.push(message);
            if stopped {
                break;
            }
        }
        let response = messages.iter().find(|message| message["id"] == 91).unwrap();
        let expected_success = case == "legacy-script";
        assert_eq!(
            response["result"].get("errorText").is_none(),
            expected_success,
            "{case}: {response}"
        );
        assert!(response.get("error").is_none());
        assert_eq!(response["result"]["loaderId"], "3");
        assert!(!app.is_loading() && cdp.pending.is_empty());
        let milestones: Vec<_> = messages
            .iter()
            .filter_map(|message| message["method"].as_str())
            .filter(|method| matches!(*method, "Page.domContentEventFired" | "Page.loadEventFired"))
            .collect();
        assert_eq!(
            milestones,
            if expected_success {
                vec!["Page.domContentEventFired", "Page.loadEventFired"]
            } else {
                vec![]
            },
            "{case}"
        );
        if script_fatal {
            assert_eq!(*state.lock().unwrap(), (1, true));
            assert!(app.last_load_ok && app.script_blocked && app.page_session.is_none());
            assert_eq!(
                app.initial_script_outcome().status,
                InitialScriptStatus::Failed
            );
            assert_eq!(
                app.initial_script_outcome().failure,
                Some(InitialScriptFailure::Script)
            );
            assert!(
                app.initial_script_outcome()
                    .diagnostics
                    .iter()
                    .any(|value| value == "Owned fuel exhaustion")
            );
            let tree = rpc_pages(
                &mut cdp,
                &mut [(TARGET, &mut app)],
                &mut socket,
                92,
                "DOM.getDocument",
                json!({"depth":-1}),
                None,
            );
            assert!(
                tree.get("error").is_none()
                    && tree
                        .to_string()
                        .contains("Fallback content remains readable")
            );
            assert_eq!(
                app.document_lifecycle().is_none(),
                legacy,
                "No modern progress may be invented for legacy"
            );
        } else if case == "legacy-worker" {
            assert_eq!(
                app.initial_script_outcome().failure,
                Some(InitialScriptFailure::Infrastructure)
            );
            assert_eq!(*state.lock().unwrap(), (0, false));
        }
    }

    #[test]
    fn lifecycle_events_are_gated_and_navigation_failure_has_no_load_success() {
        let mut app = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        let mut socket = test_socket(cdp.server.port(), "/devtools/page/page-1", 150);
        let client = cdp.server.page_client_ids()[0];
        let r = Route {
            client,
            session: None,
        };
        assert_eq!(cdp.target_info(TARGET, &app)["attached"], true);
        cdp.dispatch(&mut app, &r, false, "Page.disable", &json!({}))
            .unwrap();
        app.cdp_events.push(Event::Started);
        cdp.flush_events(&mut app);
        assert!(
            matches!(socket.read(),Err(tungstenite::Error::Io(e)) if matches!(e.kind(),std::io::ErrorKind::WouldBlock|std::io::ErrorKind::TimedOut))
        );
        cdp.dispatch(&mut app, &r, false, "Page.enable", &json!({}))
            .unwrap();
        cdp.dispatch(&mut app, &r, false, "DOM.enable", &json!({}))
            .unwrap();
        app.generation = 3;
        cdp.pending.push(Pending {
            target: TARGET.into(),
            route: r.clone(),
            id: json!(9),
            generation: 3,
        });
        app.cdp_events.push(Event::Started);
        app.cdp_events.push(Event::Committed { frame: frame(&app) });
        app.cdp_events.push(Event::Finished {
            generation: 3,
            error: Some("fixture transport failure".into()),
        });
        cdp.flush_events(&mut app);
        let mut messages = Vec::new();
        for _ in 0..5 {
            let message = socket.read().unwrap().into_text().unwrap();
            messages.push(serde_json::from_str::<Value>(&message).unwrap());
        }
        assert!(
            messages
                .iter()
                .any(|m| m["id"] == 9 && m["result"]["errorText"] == "fixture transport failure")
        );
        let events: Vec<_> = messages
            .iter()
            .filter_map(|m| m["method"].as_str())
            .collect();
        assert_eq!(
            events,
            vec![
                "Page.frameStartedLoading",
                "DOM.documentUpdated",
                "Page.frameNavigated",
                "Page.frameStoppedLoading"
            ]
        );
        cdp.pending.push(Pending {
            target: TARGET.into(),
            route: r,
            id: json!(10),
            generation: 2,
        });
        cdp.flush_events(&mut app);
        let aborted: Value =
            serde_json::from_str(&socket.read().unwrap().into_text().unwrap()).unwrap();
        assert!(
            aborted["result"]["errorText"]
                .as_str()
                .unwrap()
                .contains("ERR_ABORTED")
        );
    }

    #[test]
    fn playwright_auto_attach_downloads_dom_geometry_and_network_event_order() {
        let mut app = fixture();
        let mut cdp = BrowserCdp::bind(0).unwrap();
        cdp.tick_pages(&mut [("page-1", &mut app)]).unwrap();
        let mut socket = wire(&cdp, "/devtools/browser/browser-1");
        let client = cdp.server.client_ids()[0];

        target_command(
            &mut cdp,
            &mut [("page-1", &mut app)],
            client,
            1,
            "Target.createBrowserContext",
            json!({}),
            true,
            None,
        );
        let ctx = target_reply(&mut socket);
        let context_id = ctx["result"]["browserContextId"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(!context_id.is_empty());

        target_command(
            &mut cdp,
            &mut [("page-1", &mut app)],
            client,
            2,
            "Browser.setDownloadBehavior",
            json!({"behavior":"allowAndName","downloadPath":"/tmp/m4-dl","eventsEnabled":true}),
            true,
            None,
        );
        let dl_reply = target_reply(&mut socket);
        assert!(dl_reply.get("error").is_none(), "{dl_reply}");
        assert_eq!(
            cdp.download_behavior()
                .and_then(|d| d.download_path.as_deref()),
            Some("/tmp/m4-dl")
        );

        target_command(
            &mut cdp,
            &mut [("page-1", &mut app)],
            client,
            3,
            "Target.setAutoAttach",
            json!({"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true}),
            true,
            None,
        );
        let m1 = target_reply(&mut socket);
        let m2 = target_reply(&mut socket);
        let attached = if m1["method"] == "Target.attachedToTarget" {
            assert_eq!(m2["id"], 3);
            m1
        } else {
            assert_eq!(m1["id"], 3);
            assert_eq!(m2["method"], "Target.attachedToTarget");
            m2
        };
        let session_id = attached["params"]["sessionId"].as_str().unwrap().to_owned();
        let page_route = Route {
            client,
            session: Some(session_id.clone()),
        };

        cdp.dispatch(&mut app, &page_route, true, "Page.enable", &json!({}))
            .unwrap();
        cdp.dispatch(
            &mut app,
            &page_route,
            true,
            "Page.setLifecycleEventsEnabled",
            &json!({"enabled":true}),
        )
        .unwrap();
        cdp.dispatch(&mut app, &page_route, true, "Network.enable", &json!({}))
            .unwrap();
        let init = cdp
            .dispatch(
                &mut app,
                &page_route,
                true,
                "Page.addScriptToEvaluateOnNewDocument",
                &json!({"source":"window.__m4 = 1;","worldName":"__playwright_utility_world__"}),
            )
            .unwrap();
        assert!(init["identifier"].as_str().is_some());

        let doc = cdp
            .dispatch(
                &mut app,
                &page_route,
                true,
                "DOM.getDocument",
                &json!({"depth":-1}),
            )
            .unwrap();
        let q = cdp
            .dispatch(
                &mut app,
                &page_route,
                true,
                "DOM.querySelector",
                &json!({"nodeId": doc["root"]["nodeId"], "selector": "button"}),
            )
            .unwrap();
        let btn_id = q["nodeId"].as_u64().unwrap();
        assert!(btn_id > 0);
        let desc = cdp
            .dispatch(
                &mut app,
                &page_route,
                true,
                "DOM.describeNode",
                &json!({"nodeId": btn_id}),
            )
            .unwrap();
        assert_eq!(desc["node"]["nodeName"], "BUTTON");
        let quads = cdp
            .dispatch(
                &mut app,
                &page_route,
                true,
                "DOM.getContentQuads",
                &json!({"nodeId": btn_id}),
            )
            .unwrap();
        assert_eq!(quads["quads"][0].as_array().unwrap().len(), 8);
        cdp.dispatch(
            &mut app,
            &page_route,
            true,
            "DOM.scrollIntoViewIfNeeded",
            &json!({"nodeId": btn_id}),
        )
        .unwrap();

        // Drain initial lifecycle events emitted when setLifecycleEventsEnabled(true) ran.
        std::thread::sleep(Duration::from_millis(50));
        while let Ok(msg) = socket.read() {
            let _ = msg;
        }

        // Verify Chromium-ordered Network + Page lifecycle sequencing.
        app.cdp_events.push(Event::Started);
        app.cdp_network_events.push(NetworkEvent::DocumentRequest {
            request_id: "nav-1".into(),
            url: "http://127.0.0.1/test".into(),
            method: "GET".into(),
        });
        app.cdp_network_events.push(NetworkEvent::DocumentResponse {
            request_id: "nav-1".into(),
            url: "http://127.0.0.1/test".into(),
            status: 200,
            mime_type: "text/html".into(),
            bytes: 64,
        });
        app.cdp_events.push(Event::Committed { frame: frame(&app) });
        app.cdp_network_events.push(NetworkEvent::Subresources(vec![
            crate::resources::ResourceTiming {
                kind: "stylesheet",
                url: "http://127.0.0.1/missing.css".into(),
                status: Some(404),
                content_type: "text/plain".into(),
                bytes: 9,
                start_ms: 0.0,
                duration_ms: 1.0,
                error: Some("HTTP 404".into()),
            },
        ]));
        let now = Instant::now();
        app.cdp_events.push(Event::DomContentLoaded { at: now });
        app.cdp_events.push(Event::LoadComplete { at: now });
        app.cdp_events.push(Event::Finished {
            generation: app.generation,
            error: None,
        });
        cdp.flush_events(&mut app);

        let mut methods = Vec::new();
        while methods.iter().all(|m| m != "Page.frameStoppedLoading") {
            let msg = read_wire(&mut socket).unwrap();
            let v: Value = serde_json::from_str(&msg.into_text().unwrap()).unwrap();
            if let Some(m) = v["method"].as_str() {
                methods.push(m.to_owned());
            }
        }
        let doc_resp_pos = methods
            .iter()
            .position(|m| m == "Network.responseReceived")
            .expect("document responseReceived");
        let nav_pos = methods
            .iter()
            .position(|m| m == "Page.frameNavigated")
            .expect("frameNavigated");
        let sub_resp_pos = methods
            .iter()
            .rposition(|m| m == "Network.responseReceived")
            .expect("subresource responseReceived");
        let load_pos = methods
            .iter()
            .position(|m| m == "Page.loadEventFired")
            .expect("loadEventFired");
        assert!(
            doc_resp_pos < nav_pos && nav_pos < sub_resp_pos && sub_resp_pos < load_pos,
            "unexpected network/lifecycle order: {methods:?}"
        );
    }
}
