//! Small, bounded author stylesheet, `@import`, image, font, and classic
//! external script loading. Cross-origin HTTPS stylesheets, fonts, images, and
//! scripts are credential-free, including later redirects. All fetches use the
//! browser session's verified Rust TLS transport.

use crate::net::{ResourceKind, Response, Session};
use mg_sparkle::document::{Document, Node, ResourceData, StylesheetRequest, StylesheetSource};
use mg_sparkle::js_browser::{
    ClassicErrorVisibility, ClassicSourceProvenance, ExternalScriptSource,
    MAX_CLASSIC_SOURCE_URL_BYTES, MAX_EXTERNAL_SCRIPTS, MAX_EXTERNAL_SCRIPTS_INTERACTIVE,
    MAX_EXTERNAL_SOURCE, MAX_EXTERNAL_SOURCE_INTERACTIVE, MAX_HTML_INTERACTIVE, MAX_SCRIPTS,
    MAX_SCRIPTS_INTERACTIVE, MAX_SOURCE, MAX_SOURCE_INTERACTIVE, MAX_TYPED_REQUEST_BYTES,
    MAX_TYPED_REQUEST_BYTES_INTERACTIVE, SourceWireMode, classic_script_type,
    external_request_json_bytes, external_source_json_bytes_with_provenance,
    extract_static_module_specifiers, unsupported_external_attribute_for,
    unsupported_module_external_attribute_for,
};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use url::Url;

const MAX_SHEETS: usize = 16;
const MAX_REQUESTS: usize = 32;
const MAX_IMAGE: usize = 512 * 1024;
const MAX_TOTAL: usize = 2 * 1024 * 1024;
// A single stylesheet may consume the existing shared 2 MiB resource budget.
// This changes its partition, not the aggregate, request, sheet or time bounds.
const MAX_CSS: usize = MAX_TOTAL;
const MAX_WARNINGS: usize = 32;
const MAX_WARNING_BYTES: usize = 1024;
const RESOURCE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
struct Policy {
    max_sheets: usize,
    max_requests: usize,
    max_image: usize,
    max_font: usize,
    max_css: usize,
    max_total: usize,
    timeout: Duration,
    interactive: bool,
}

impl Policy {
    fn for_mode(interactive: bool) -> Self {
        if interactive {
            Self {
                max_sheets: 64,
                max_requests: 192,
                max_image: 4 * 1024 * 1024,
                max_font: 4 * 1024 * 1024,
                max_css: 8 * 1024 * 1024,
                max_total: 48 * 1024 * 1024,
                timeout: Duration::from_secs(20),
                interactive: true,
            }
        } else {
            Self {
                max_sheets: MAX_SHEETS,
                max_requests: MAX_REQUESTS,
                max_image: MAX_IMAGE,
                max_font: MAX_IMAGE,
                max_css: MAX_CSS,
                max_total: MAX_TOTAL,
                timeout: RESOURCE_TIMEOUT,
                interactive: false,
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResourceTiming {
    pub kind: &'static str,
    pub url: String,
    pub status: Option<u16>,
    pub content_type: String,
    pub bytes: usize,
    pub start_ms: f64,
    pub duration_ms: f64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResourceLoadProfile {
    pub total_ms: f64,
    pub requests: usize,
    pub bytes: usize,
    pub timings: Vec<ResourceTiming>,
    deadline: Option<Instant>,
    omitted_warnings: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptFetchProfile {
    pub total_ms: f64,
    /// Admitted external source elements, including repeated URL executions.
    pub loaded: usize,
    /// Resource-ledger charge, including downloaded bodies rejected after fetch
    /// and the separate retained copies required by duplicate source elements.
    pub bytes: usize,
    /// Eligible classic external elements not admitted by the parent broker.
    /// Typed failure evidence; resource warning wording is not an API.
    pub rejected_sources: usize,
    pub timings: Vec<ResourceTiming>,
}

/// Populate source-ordered author CSS and small image resources while keeping
/// failures nonfatal. Cancellation stops scheduling; an already running bounded
/// socket/resolver operation may finish before cancellation is observed.
pub fn load(
    session: &Session,
    document: &mut Document,
    page_url: &str,
    cancelled: impl Fn() -> bool,
) {
    let _ = load_with_profile(session, document, page_url, cancelled);
}

pub fn load_with_profile(
    session: &Session,
    document: &mut Document,
    page_url: &str,
    cancelled: impl Fn() -> bool,
) -> ResourceLoadProfile {
    load_with_profile_mode(session, document, page_url, cancelled, false)
}

pub fn load_with_profile_mode(
    session: &Session,
    document: &mut Document,
    page_url: &str,
    cancelled: impl Fn() -> bool,
    interactive: bool,
) -> ResourceLoadProfile {
    let policy = Policy::for_mode(interactive);
    let started = Instant::now();
    document.set_interactive_style_budget(interactive);
    let requests = document.stylesheet_requests_with_limit(policy.max_sheets + 1);
    document.stylesheets.clear();
    document.resources.clear();
    document.resource_warnings.clear();
    let mut loader = Loader {
        session,
        page_url,
        cancelled: &cancelled,
        policy,
        started,
        deadline: started + policy.timeout,
        requests: 0,
        bytes: 0,
        warnings: Vec::new(),
        omitted_warnings: 0,
        timings: Vec::new(),
        prefetched: HashMap::new(),
    };
    if interactive {
        let linked: Vec<String> = requests
            .iter()
            .filter_map(|r| match r {
                StylesheetRequest::Linked { url, .. } => Some(url.clone()),
                StylesheetRequest::Inline(_) => None,
            })
            .take(policy.max_sheets)
            .collect();
        loader.prefetch_urls(&linked, policy.max_css, ResourceKind::Stylesheet);
    }
    let max_candidates = policy.max_requests * 2;
    let nodes = document.resource_nodes();
    // Give the first document images a turn before decorations can fill
    // the list. Stop at half the request limit so a long gallery need
    // not crowd out every font and background. Keep interactive order.
    let mut image_urls = Vec::new();
    let mut scanned = 0;
    if !interactive {
        for &id in &nodes {
            scanned += 1;
            if let Some(src) = document.effective_image_reference(id, 1280.0, 1.0) {
                image_urls.push((document.base_url.clone(), src));
                if image_urls.len() == policy.max_requests / 2 {
                    break;
                }
            }
        }
    }
    let content_count = image_urls.len();
    let mut font_urls = Vec::new();
    let mut css_cache = HashMap::<String, StylesheetSource>::new();
    let mut sheet_limit_warned = false;
    let mut out_sheets = std::mem::take(&mut document.stylesheets);
    for (index, request) in requests.into_iter().enumerate() {
        if out_sheets.len() >= policy.max_sheets {
            if !sheet_limit_warned {
                loader.warn(format!(
                    "Stylesheet count exceeds {}; remaining styles are skipped",
                    policy.max_sheets
                ));
            }
            break;
        }
        if loader.stopped() {
            break;
        }
        let sheet = match request {
            StylesheetRequest::Inline(sheet) => {
                if sheet.css.len() > policy.max_css {
                    loader.warn(format!(
                        "Inline stylesheet exceeds resource size budget: sheet {} at {} has {} bytes, limit {}",
                        index + 1, label(&sheet.base_url), sheet.css.len(), policy.max_css
                    ));
                    continue;
                }
                if !loader.admit(sheet.css.len()) {
                    loader.warn(format!(
                        "Inline stylesheet {} at {} skipped after total budget rejection",
                        index + 1,
                        label(&sheet.base_url)
                    ));
                    continue;
                }
                sheet
            }
            StylesheetRequest::Linked { url, media } => {
                let Some(sheet) =
                    fetch_or_clone_linked_sheet(&mut loader, &mut css_cache, &url, media)
                else {
                    continue;
                };
                sheet
            }
        };
        let mut import_stack = vec![sheet.base_url.clone()];
        push_sheet_with_imports(
            document,
            sheet,
            0,
            &mut import_stack,
            &mut loader,
            &mut css_cache,
            &mut out_sheets,
            &mut image_urls,
            &mut font_urls,
            &mut sheet_limit_warned,
        );
    }
    document.stylesheets = out_sheets;
    for (index, id) in nodes.into_iter().enumerate() {
        if image_urls.len() == max_candidates {
            loader.warn(format!("Image candidate limit reached ({max_candidates})"));
            break;
        }
        let node = &document.nodes[id];
        if index >= scanned
            && let Some(src) = document.effective_image_reference(id, 1280.0, 1.0)
        {
            image_urls.push((document.base_url.clone(), src));
        }
        if let Some(style) = node.attr("style") {
            for value in css_image_urls_for(style, max_candidates, interactive).0 {
                if image_urls.len() < max_candidates {
                    image_urls.push((document.base_url.clone(), value));
                }
            }
        }
    }
    let resolved_fonts: Vec<String> = font_urls
        .into_iter()
        .filter_map(|(base, reference)| {
            let Ok(mut url) = Url::parse(&base).and_then(|base| base.join(reference.trim())) else {
                loader.warn(format!(
                    "Invalid font resource URL; skipped: {} at {}",
                    label(&reference),
                    label(&base)
                ));
                return None;
            };
            url.set_fragment(None);
            Some(url.into())
        })
        .collect();
    if interactive {
        loader.prefetch_urls(&resolved_fonts, policy.max_font, ResourceKind::Stylesheet);
        let resolved_imgs: Vec<String> = image_urls
            .iter()
            .filter_map(|(b, r)| {
                let t = r.trim();
                if t.len() >= 5 && t.as_bytes()[..5].eq_ignore_ascii_case(b"data:") {
                    return None;
                }
                let mut u = Url::parse(b).and_then(|b| b.join(t)).ok()?;
                u.set_fragment(None);
                Some(u.into())
            })
            .collect();
        loader.prefetch_urls(&resolved_imgs, policy.max_image, ResourceKind::Image);
    }
    let mut seen = HashSet::new();
    if content_count > 0 {
        // A URL also used by a font keeps its existing fetch policy and
        // MIME checks. Only the font pass may claim it, even on failure.
        seen.extend(resolved_fonts.iter().cloned());
        load_images(
            &mut loader,
            document,
            &mut seen,
            image_urls.drain(..content_count),
        );
        for url in &resolved_fonts {
            seen.remove(url);
        }
    }
    for url in resolved_fonts {
        if loader.stopped() {
            break;
        }
        if !seen.insert(url.clone()) {
            continue;
        }
        let Some(response) = loader.fetch(&url, policy.max_font, ResourceKind::Stylesheet, "font")
        else {
            continue;
        };
        if !matches!(
            mime(&response.content_type).as_str(),
            "font/woff2"
                | "font/woff"
                | "font/ttf"
                | "font/otf"
                | "font/sfnt"
                | "application/font-woff2"
                | "application/font-woff"
                | "application/font-sfnt"
                | "application/x-font-woff"
                | "application/x-font-ttf"
                | "application/x-font-opentype"
                | "application/octet-stream"
        ) {
            loader.warn(format!(
                "Unsupported page font type: {} at {}",
                label(&response.content_type),
                label(&url)
            ));
            continue;
        }
        document.resources.insert(
            url,
            ResourceData {
                bytes: response.body,
                content_type: response.content_type,
            },
        );
    }
    load_images(&mut loader, document, &mut seen, image_urls);
    loader.compact_warnings();
    document.resource_warnings = loader.warnings;
    ResourceLoadProfile {
        total_ms: started.elapsed().as_secs_f64() * 1000.0,
        requests: loader.requests,
        bytes: loader.bytes,
        timings: loader.timings,
        deadline: Some(loader.deadline),
        omitted_warnings: loader.omitted_warnings,
    }
}

fn load_images(
    loader: &mut Loader<'_, impl Fn() -> bool>,
    document: &mut Document,
    seen: &mut HashSet<String>,
    image_urls: impl IntoIterator<Item = (String, String)>,
) {
    let policy = loader.policy;
    let interactive = policy.interactive;
    for (base, reference) in image_urls {
        if loader.stopped() {
            break;
        }
        let trimmed = reference.trim();
        if trimmed.len() >= 5 && trimmed.as_bytes()[..5].eq_ignore_ascii_case(b"data:") {
            if !seen.insert(trimmed.to_owned()) {
                continue;
            }
            let (content_type, bytes) = match mg_sparkle::images::decode_data_url(trimmed) {
                Ok(decoded) => decoded,
                Err(err) => {
                    loader.warn(format!(
                        "Unsupported data image resource: {err}: {}",
                        label(trimmed)
                    ));
                    continue;
                }
            };
            let (content_type, bytes) = if interactive {
                match mg_sparkle::images::normalize_interactive_image(&bytes, &content_type) {
                    Ok(pair) => pair,
                    Err(err) => {
                        loader.warn(format!(
                            "Invalid data image resource: {err}: {}",
                            label(trimmed)
                        ));
                        continue;
                    }
                }
            } else {
                if let Err(err) = mg_sparkle::images::decode(&bytes, &content_type, None, None) {
                    loader.warn(format!(
                        "Invalid data image resource: {err}: {}",
                        label(trimmed)
                    ));
                    continue;
                }
                (content_type, bytes)
            };
            if !loader.admit(bytes.len()) {
                loader.warn(format!(
                    "Data image resource skipped after total budget rejection: {}",
                    label(trimmed)
                ));
                continue;
            }
            document.resources.insert(
                trimmed.to_owned(),
                ResourceData {
                    bytes,
                    content_type,
                },
            );
            continue;
        }
        let Ok(mut url) = Url::parse(&base).and_then(|base| base.join(trimmed)) else {
            loader.warn(format!(
                "Invalid image resource URL; skipped: {} at {}",
                label(&reference),
                label(&base)
            ));
            continue;
        };
        url.set_fragment(None);
        let url = url.to_string();
        if !seen.insert(url.clone()) {
            continue;
        }
        let Some(response) = loader.fetch(&url, policy.max_image, ResourceKind::Image, "image")
        else {
            continue;
        };
        let raw_mime = mime(&response.content_type);
        if interactive {
            let eff_mime = match raw_mime.as_str() {
                "image/png" | "image/gif" | "image/jpeg" | "image/svg+xml" | "image/webp" => {
                    Some(raw_mime.as_str())
                }
                "image/jpg" => Some("image/jpeg"),
                "application/binary" | "application/octet-stream" | "" => {
                    mg_sparkle::images::sniff_image_mime(&response.body)
                }
                _ => None,
            };
            let Some(eff_mime) = eff_mime else {
                loader.warn(format!(
                    "Unsupported page image type: {} at {}",
                    label(&response.content_type),
                    label(&url)
                ));
                continue;
            };
            let Ok((content_type, bytes)) =
                mg_sparkle::images::normalize_interactive_image(&response.body, eff_mime)
            else {
                continue;
            };
            document.resources.insert(
                url,
                ResourceData {
                    bytes,
                    content_type,
                },
            );
            continue;
        }
        // Keep the standard profile's original byte and raster limits.
        // Generic CDN responses qualify only with a WebP signature.
        let content_type = match raw_mime.as_str() {
            "image/png" | "image/gif" | "image/jpeg" | "image/svg+xml" => response.content_type,
            "image/webp" | "application/binary" | "application/octet-stream"
                if mg_sparkle::images::sniff_image_mime(&response.body) == Some("image/webp") =>
            {
                "image/webp".into()
            }
            _ => {
                loader.warn(format!(
                    "Unsupported page image type: {} at {}",
                    label(&response.content_type),
                    label(&url)
                ));
                continue;
            }
        };
        document.resources.insert(
            url,
            ResourceData {
                bytes: response.body,
                content_type,
            },
        );
    }
}

pub fn materialize_and_collect_interactive_images(
    document: &mut Document,
    seen_net: &mut HashSet<String>,
) -> Vec<String> {
    let mut raw_refs = Vec::new();
    for id in document.resource_nodes() {
        if raw_refs.len() >= 192 {
            break;
        }
        let node = &document.nodes[id];
        if matches!(node.tag.as_str(), "img" | "canvas")
            && let Some(src) = document.effective_image_reference(id, 1280.0, 1.0)
        {
            raw_refs.push(src);
        }
        if let Some(style) = node.attr("style") {
            for v in css_image_urls_for(style, 32, true).0 {
                raw_refs.push(v);
            }
        }
        if node.tag == "style" {
            let txt: String = node
                .children
                .iter()
                .filter(|&&c| document.nodes[c].tag == "#text")
                .map(|&c| document.nodes[c].text.as_str())
                .collect();
            for v in css_image_urls_for(&txt, 64, true).0 {
                raw_refs.push(v);
            }
        }
    }
    let base = Url::parse(&document.base_url).ok();
    let mut net_urls = Vec::new();
    for r in raw_refs {
        let t = r.trim();
        if t.len() >= 5 && t.as_bytes()[..5].eq_ignore_ascii_case(b"data:") {
            if document.resources.len() < 256
                && !document.resources.contains_key(t)
                && let Ok((ct, raw)) = mg_sparkle::images::decode_data_url(t)
                && let Ok((content_type, bytes)) =
                    mg_sparkle::images::normalize_interactive_image(&raw, &ct)
            {
                document.resources.insert(
                    t.to_owned(),
                    ResourceData {
                        bytes,
                        content_type,
                    },
                );
            }
        } else if seen_net.len() < 128
            && net_urls.len() < 32
            && let Some(b) = &base
            && let Ok(mut u) = b.join(t)
        {
            u.set_fragment(None);
            let s: String = u.into();
            if !document.resources.contains_key(&s) && seen_net.insert(s.clone()) {
                net_urls.push(s);
            }
        }
    }
    net_urls
}

pub fn fetch_interactive_images(
    session: &Session,
    page_url: &str,
    urls: &[String],
) -> Vec<(String, ResourceData)> {
    if urls.is_empty() {
        return Vec::new();
    }
    let deadline = Instant::now() + Duration::from_secs(6);
    let idx = AtomicUsize::new(0);
    let workers = urls.len().min(6);
    let out: std::sync::Mutex<Vec<(String, ResourceData)>> = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = idx.fetch_add(1, Ordering::Relaxed);
                    if i >= urls.len() || Instant::now() >= deadline {
                        break;
                    }
                    let url = &urls[i];
                    let Ok(resp) = session.fetch_resource(
                        url,
                        page_url,
                        4 * 1024 * 1024,
                        deadline,
                        ResourceKind::Image,
                    ) else {
                        continue;
                    };
                    if !(200..300).contains(&resp.status) {
                        continue;
                    }
                    let m = mime(&resp.content_type);
                    let eff = match m.as_str() {
                        "image/png" | "image/gif" | "image/jpeg" | "image/svg+xml"
                        | "image/webp" => Some(m.as_str()),
                        "image/jpg" => Some("image/jpeg"),
                        "application/binary" | "application/octet-stream" | "" => {
                            mg_sparkle::images::sniff_image_mime(&resp.body)
                        }
                        _ => None,
                    };
                    if let Some(eff) = eff
                        && let Ok((content_type, bytes)) =
                            mg_sparkle::images::normalize_interactive_image(&resp.body, eff)
                        && let Ok(mut g) = out.lock()
                    {
                        g.push((
                            url.clone(),
                            ResourceData {
                                bytes,
                                content_type,
                            },
                        ));
                    }
                }
            });
        }
    });
    out.into_inner().unwrap_or_default()
}

fn inert_script(nodes: &[Node], mut id: usize) -> bool {
    for _ in 0..=256 {
        if matches!(nodes[id].tag.as_str(), "template" | "noscript") {
            return true;
        }
        if id == 0 {
            return false;
        }
        id = nodes[id].parent;
    }
    true
}

/// Check whether the document HTML and URL fit the isolated script worker's
/// fixed 1 MiB source, 16 KiB URL and 2 MiB JSON frame admission bounds before
/// spawning a worker session.
pub fn script_document_admissible(page_url: &str, raw_html: &str) -> bool {
    script_document_admissible_for(page_url, raw_html, false)
}

pub fn script_document_admissible_for(page_url: &str, raw_html: &str, interactive: bool) -> bool {
    let (max_html, max_wire) = if interactive {
        (MAX_HTML_INTERACTIVE, MAX_TYPED_REQUEST_BYTES_INTERACTIVE)
    } else {
        (MAX_SOURCE, MAX_TYPED_REQUEST_BYTES)
    };
    raw_html.len() <= max_html
        && page_url.len() <= MAX_CLASSIC_SOURCE_URL_BYTES
        && external_request_json_bytes(page_url, raw_html).is_ok_and(|bytes| bytes <= max_wire)
}

fn verify_sri(body: &[u8], integrity: &str) -> bool {
    let mut g256 = Vec::new();
    let mut g384 = Vec::new();
    let mut g512 = Vec::new();
    for tok in integrity.split_ascii_whitespace() {
        let core = tok.split('?').next().unwrap_or(tok);
        let Some((alg, b64)) = core.split_once('-') else {
            continue;
        };
        let norm: String = b64
            .chars()
            .map(|c| match c {
                '-' => '+',
                '_' => '/',
                _ => c,
            })
            .collect();
        if alg.eq_ignore_ascii_case("sha512") {
            g512.push(norm);
        } else if alg.eq_ignore_ascii_case("sha384") {
            g384.push(norm);
        } else if alg.eq_ignore_ascii_case("sha256") {
            g256.push(norm);
        }
    }
    let (group, digest): (&[String], Vec<u8>) = if !g512.is_empty() {
        (&g512, Sha512::digest(body).to_vec())
    } else if !g384.is_empty() {
        (&g384, Sha384::digest(body).to_vec())
    } else if !g256.is_empty() {
        (&g256, Sha256::digest(body).to_vec())
    } else {
        return true;
    };
    group.iter().any(|b64| {
        mg_sparkle::page_session::platform::base64_decode_forgiving(b64)
            .is_ok_and(|raw| raw == digest)
    })
}

/// Fetch only parser-discovered classic sources under the same resource ledger
/// and deadline as CSS, fonts and images. Sources cross the worker protocol as
/// typed parent metadata; comments in the untrusted HTML remain inert HTML.
pub fn prepare_script_sources(
    session: &Session,
    document: &mut Document,
    raw_html: &str,
    page_url: &str,
    cancelled: impl Fn() -> bool,
    resources: &ResourceLoadProfile,
    mode: SourceWireMode,
) -> (Vec<ExternalScriptSource>, ScriptFetchProfile) {
    prepare_script_sources_for(
        session, document, raw_html, page_url, cancelled, resources, mode, false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn prepare_script_sources_for(
    session: &Session,
    document: &mut Document,
    raw_html: &str,
    page_url: &str,
    cancelled: impl Fn() -> bool,
    resources: &ResourceLoadProfile,
    mode: SourceWireMode,
    interactive: bool,
) -> (Vec<ExternalScriptSource>, ScriptFetchProfile) {
    let policy = Policy::for_mode(interactive);
    let (max_scripts, max_external, max_source, max_ext_source, max_wire) = if interactive {
        (
            MAX_SCRIPTS_INTERACTIVE,
            MAX_EXTERNAL_SCRIPTS_INTERACTIVE,
            MAX_SOURCE_INTERACTIVE,
            MAX_EXTERNAL_SOURCE_INTERACTIVE,
            MAX_TYPED_REQUEST_BYTES_INTERACTIVE,
        )
    } else {
        (
            MAX_SCRIPTS,
            MAX_EXTERNAL_SCRIPTS,
            MAX_SOURCE,
            MAX_EXTERNAL_SOURCE,
            MAX_TYPED_REQUEST_BYTES,
        )
    };
    let started = Instant::now();
    let mut profile = ScriptFetchProfile::default();
    let mut entries: Vec<ExternalScriptSource> = Vec::new();
    let mut source_bytes = raw_html.len();
    let mut wire_bytes = external_request_json_bytes(page_url, raw_html).unwrap_or(usize::MAX);
    let mut warnings = std::mem::take(&mut document.resource_warnings);
    // The earlier phase already counted the diagnostic displaced by its
    // summary. Restore only actual messages before continuing that same ledger.
    if resources.omitted_warnings > 0
        && warnings.last() == Some(&warning_summary(resources.omitted_warnings))
    {
        warnings.pop();
    }
    let mut loader = Loader {
        session,
        page_url,
        cancelled: &cancelled,
        policy,
        started,
        deadline: resources.deadline.unwrap_or(started + policy.timeout),
        requests: resources.requests,
        bytes: resources.bytes,
        warnings,
        omitted_warnings: resources.omitted_warnings,
        timings: Vec::new(),
        prefetched: HashMap::new(),
    };
    if interactive {
        let base_parsed = Url::parse(&document.base_url).ok();
        let candidates: Vec<String> = document
            .nodes
            .iter()
            .enumerate()
            .filter(|(idx, n)| n.tag == "script" && !inert_script(&document.nodes, *idx))
            .filter_map(|(_, n)| {
                let kind = n.attr("type").unwrap_or("").trim().to_ascii_lowercase();
                if kind != "module" && !classic_script_type(&kind) {
                    return None;
                }
                if kind != "module"
                    && mode == SourceWireMode::Modern
                    && n.attr("nomodule").is_some()
                {
                    return None;
                }
                let src = n.attr("src")?.trim();
                let mut u = base_parsed.as_ref()?.join(src).ok()?;
                u.set_fragment(None);
                Some(u.into())
            })
            .take(max_external)
            .collect();
        loader.prefetch_urls(&candidates, max_ext_source, ResourceKind::Script);
    }
    // Cache only indexes into admitted sources; no second retained source copy.
    let mut cache = HashMap::<String, usize>::new();
    let mut eligible_count = 0usize;
    let mut external_count = 0usize;
    let mut submodule_requested = 0usize;
    let page_origin = Url::parse(page_url).ok().map(|u| u.origin());
    let mut module_scan_queue: std::collections::VecDeque<(String, String)> =
        std::collections::VecDeque::new();
    for (index, node) in document.nodes.iter().enumerate() {
        if node.tag != "script" || inert_script(&document.nodes, index) {
            continue;
        }
        let kind = node.attr("type").unwrap_or("").trim().to_ascii_lowercase();
        if kind != "module" && !classic_script_type(&kind) {
            continue;
        }
        eligible_count += 1;
        if eligible_count > max_scripts {
            break;
        }
        let is_module = kind == "module";
        if is_module && mode == SourceWireMode::Legacy {
            continue;
        }
        if !is_module && mode == SourceWireMode::Modern && node.attr("nomodule").is_some() {
            continue;
        }
        let Some(src) = node.attr("src") else {
            if is_module && mode == SourceWireMode::Modern {
                let inline_text: String = node
                    .children
                    .iter()
                    .filter(|&&c| document.nodes[c].tag == "#text")
                    .map(|&c| document.nodes[c].text.as_str())
                    .collect();
                if !inline_text.is_empty() {
                    module_scan_queue.push_back((document.base_url.clone(), inline_text));
                }
            }
            continue;
        };
        external_count += 1;
        if external_count > max_external {
            loader.warn(format!(
                "External script count limit reached ({max_external}); remaining sources skipped"
            ));
            break;
        }
        let unsupported_attr = if is_module {
            unsupported_module_external_attribute_for(node, interactive)
        } else {
            unsupported_external_attribute_for(node, interactive)
        };
        if let Some(attribute) = unsupported_attr {
            loader.warn(format!(
                "External script attribute {attribute} is not implemented; source skipped: {}",
                label(src)
            ));
            continue;
        }
        if loader.stopped() {
            break;
        }
        if source_bytes >= max_source || wire_bytes >= max_wire {
            loader.warn("External scripts exceed the 1 MiB combined document/source or 2 MiB wire budget; remaining sources skipped".into());
            break;
        }
        let Ok(mut resolved) =
            Url::parse(&document.base_url).and_then(|base| base.join(src.trim()))
        else {
            loader.warn(format!(
                "Invalid external script URL; skipped: {}",
                label(src)
            ));
            continue;
        };
        resolved.set_fragment(None);
        if is_module
            && page_origin.as_ref() != Some(&resolved.origin())
            && !(interactive && resolved.scheme() == "https")
        {
            loader.warn(format!(
                "Cross-origin module script blocked by same-origin policy; skipped: {}",
                label(resolved.as_str())
            ));
            continue;
        }
        let url = resolved.to_string();
        if let Some(&previous) = cache.get(&url) {
            let previous = &entries[previous];
            let source = &previous.source;
            if interactive
                && let Some(integrity) = node.attr("integrity")
                && !verify_sri(source.as_bytes(), integrity)
            {
                loader.warn(format!(
                    "External script failed SRI integrity check; skipped: {}",
                    label(&url)
                ));
                continue;
            }
            let additional_wire = external_source_json_bytes_with_provenance(
                index,
                source,
                previous.provenance.as_ref(),
            )
            .unwrap_or(usize::MAX)
            .saturating_add(usize::from(!entries.is_empty()));
            if source.len() > max_source.saturating_sub(source_bytes)
                || additional_wire > max_wire.saturating_sub(wire_bytes)
            {
                loader.warn(format!(
                    "External script exceeds the combined source/wire budget; skipped: {}",
                    label(&url)
                ));
                continue;
            }
            // A repeated execution retains a separate request source, just as
            // repeated CSS retains separate source-ordered sheets.
            if !loader.admit(source.len()) {
                continue;
            }
            let source = source.clone();
            let provenance = previous.provenance.clone();
            source_bytes += source.len();
            wire_bytes += additional_wire;
            entries.push(ExternalScriptSource {
                node: index,
                source,
                provenance,
            });
            continue;
        }
        let limit = max_ext_source.min(max_source.saturating_sub(source_bytes));
        let Some(response) = loader.fetch(&url, limit, ResourceKind::Script, "script") else {
            continue;
        };
        if is_module
            && !response.resource_same_origin_chain
            && !(interactive && response.url.scheme() == "https")
        {
            loader.warn(format!(
                "Module script redirected across origins; skipped: {}",
                label(&url)
            ));
            continue;
        }
        // A conservative MIME policy also refuses text/plain + nosniff without
        // needing to discard the server's no-sniff instruction.
        let content_type = mime(&response.content_type);
        if !classic_script_type(&content_type) || content_type.is_empty() {
            loader.warn(format!(
                "External script has unsupported content type: {} at {}",
                label(&response.content_type),
                label(&url)
            ));
            continue;
        }
        if interactive
            && let Some(integrity) = node.attr("integrity")
            && !verify_sri(&response.body, integrity)
        {
            loader.warn(format!(
                "External script failed SRI integrity check; skipped: {}",
                label(&url)
            ));
            continue;
        }
        let Ok(source) = String::from_utf8(response.body) else {
            loader.warn(format!(
                "External script is not UTF-8; skipped: {}",
                label(&url)
            ));
            continue;
        };
        let provenance = if mode == SourceWireMode::Modern {
            if response.url.as_str().len() > MAX_CLASSIC_SOURCE_URL_BYTES {
                loader.warn(format!("External script response URL exceeds the 16384 byte metadata limit; skipped: {}", label(&url)));
                continue;
            }
            Some(ClassicSourceProvenance {
                // Move the transport's final serialization, rather than retain
                // a second URL copy before encoded-wire admission.
                response_url: response.url.into(),
                error_visibility: if response.resource_same_origin_chain {
                    ClassicErrorVisibility::SameOrigin
                } else {
                    ClassicErrorVisibility::Muted
                },
            })
        } else {
            None
        };
        let additional_wire =
            external_source_json_bytes_with_provenance(index, &source, provenance.as_ref())
                .unwrap_or(usize::MAX)
                .saturating_add(usize::from(!entries.is_empty()));
        if additional_wire > max_wire.saturating_sub(wire_bytes) {
            loader.warn(format!(
                "External script exceeds the existing 2 MiB wire budget; skipped: {}",
                label(&url)
            ));
            continue;
        }
        if is_module {
            let ref_url = provenance
                .as_ref()
                .map(|p| p.response_url.clone())
                .unwrap_or_else(|| url.clone());
            module_scan_queue.push_back((ref_url, source.clone()));
        }
        source_bytes += source.len();
        wire_bytes += additional_wire;
        cache.insert(url, entries.len());
        entries.push(ExternalScriptSource {
            node: index,
            source,
            provenance,
        });
    }

    if mode == SourceWireMode::Modern && !module_scan_queue.is_empty() {
        let mut importmap = HashMap::<String, String>::new();
        for (idx, n) in document.nodes.iter().enumerate() {
            if n.tag == "script"
                && !inert_script(&document.nodes, idx)
                && n.attr("type")
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case("importmap"))
            {
                let txt: String = n
                    .children
                    .iter()
                    .filter(|&&c| document.nodes[c].tag == "#text")
                    .map(|&c| document.nodes[c].text.as_str())
                    .collect();
                if let Ok(serde_json::Value::Object(root)) =
                    serde_json::from_str::<serde_json::Value>(&txt)
                    && let Some(serde_json::Value::Object(imps)) = root.get("imports")
                {
                    let base = Url::parse(&document.base_url).ok();
                    for (k, v) in imps {
                        if let Some(target) = v.as_str()
                            && let Some(b) = &base
                            && let Ok(mut joined) = b.join(target.trim())
                        {
                            joined.set_fragment(None);
                            importmap.insert(k.clone(), joined.into());
                        }
                    }
                }
                break;
            }
        }
        let mut seen_sub_urls: HashSet<String> = cache.keys().cloned().collect();
        for entry in &entries {
            if let Some(prov) = &entry.provenance {
                seen_sub_urls.insert(prov.response_url.clone());
            }
        }
        while let Some((referrer_url, mod_src)) = module_scan_queue.pop_front() {
            let specs = extract_static_module_specifiers(&mod_src);
            if interactive && specs.len() > 1 {
                let batch: Vec<String> = specs
                    .iter()
                    .filter_map(|spec| {
                        let u = if let Some(mapped) = importmap.get(spec) {
                            Url::parse(mapped).ok()
                        } else {
                            let t = spec.trim();
                            if t.starts_with('/') || t.starts_with("./") || t.starts_with("../") {
                                Url::parse(&referrer_url).and_then(|b| b.join(t)).ok()
                            } else {
                                Url::parse(t)
                                    .ok()
                                    .filter(|u| matches!(u.scheme(), "http" | "https"))
                            }
                        };
                        let mut u = u?;
                        u.set_fragment(None);
                        (!seen_sub_urls.contains(u.as_str())).then(|| u.into())
                    })
                    .take(max_external.saturating_sub(external_count))
                    .collect();
                loader.prefetch_urls(&batch, max_ext_source, ResourceKind::Script);
            }
            for spec in specs {
                let candidate_url = if let Some(mapped) = importmap.get(&spec) {
                    Url::parse(mapped).ok()
                } else {
                    let trimmed = spec.trim();
                    if trimmed.starts_with('/')
                        || trimmed.starts_with("./")
                        || trimmed.starts_with("../")
                    {
                        Url::parse(&referrer_url).and_then(|b| b.join(trimmed)).ok()
                    } else {
                        Url::parse(trimmed)
                            .ok()
                            .filter(|u| matches!(u.scheme(), "http" | "https"))
                    }
                };
                let Some(mut resolved) = candidate_url else {
                    continue;
                };
                resolved.set_fragment(None);
                let url = resolved.to_string();
                if !seen_sub_urls.insert(url.clone()) {
                    continue;
                }
                if page_origin.as_ref() != Some(&resolved.origin())
                    && !(interactive && resolved.scheme() == "https")
                {
                    loader.warn(format!(
                        "Cross-origin module dependency blocked by same-origin policy; skipped: {}",
                        label(&url)
                    ));
                    continue;
                }
                if entries.len() >= max_external
                    || external_count >= max_external
                    || loader.stopped()
                    || source_bytes >= max_source
                    || wire_bytes >= max_wire
                {
                    break;
                }
                external_count += 1;
                submodule_requested += 1;
                let limit = max_ext_source.min(max_source.saturating_sub(source_bytes));
                let Some(response) = loader.fetch(&url, limit, ResourceKind::Script, "script")
                else {
                    continue;
                };
                if !response.resource_same_origin_chain
                    && !(interactive && response.url.scheme() == "https")
                {
                    loader.warn(format!(
                        "Module dependency redirected across origins; skipped: {}",
                        label(&url)
                    ));
                    continue;
                }
                let content_type = mime(&response.content_type);
                if !classic_script_type(&content_type) || content_type.is_empty() {
                    loader.warn(format!(
                        "Module dependency has unsupported content type: {} at {}",
                        label(&response.content_type),
                        label(&url)
                    ));
                    continue;
                }
                let Ok(source) = String::from_utf8(response.body) else {
                    continue;
                };
                if response.url.as_str().len() > MAX_CLASSIC_SOURCE_URL_BYTES {
                    continue;
                }
                let resp_url: String = response.url.into();
                seen_sub_urls.insert(resp_url.clone());
                let provenance = Some(ClassicSourceProvenance {
                    response_url: resp_url.clone(),
                    error_visibility: if response.resource_same_origin_chain {
                        ClassicErrorVisibility::SameOrigin
                    } else {
                        ClassicErrorVisibility::Muted
                    },
                });
                let additional_wire = external_source_json_bytes_with_provenance(
                    usize::MAX,
                    &source,
                    provenance.as_ref(),
                )
                .unwrap_or(usize::MAX)
                .saturating_add(usize::from(!entries.is_empty()));
                if additional_wire > max_wire.saturating_sub(wire_bytes) {
                    continue;
                }
                module_scan_queue.push_back((resp_url, source.clone()));
                source_bytes += source.len();
                wire_bytes += additional_wire;
                entries.push(ExternalScriptSource {
                    node: usize::MAX,
                    source,
                    provenance,
                });
            }
        }
    }

    profile.total_ms = started.elapsed().as_secs_f64() * 1000.0;
    profile.loaded = entries.len();
    let requested = document
        .nodes
        .iter()
        .enumerate()
        .filter(|(index, node)| {
            node.tag == "script" && !inert_script(&document.nodes, *index) && {
                let kind = node.attr("type").unwrap_or("").trim().to_ascii_lowercase();
                kind == "module" || classic_script_type(&kind)
            }
        })
        .take(max_scripts)
        .filter(|(_, node)| {
            let is_mod = node
                .attr("type")
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("module");
            match mode {
                SourceWireMode::Legacy => !is_mod && node.attr("src").is_some(),
                SourceWireMode::Modern => {
                    node.attr("src").is_some() && (is_mod || node.attr("nomodule").is_none())
                }
            }
        })
        .count()
        .saturating_add(submodule_requested);
    profile.rejected_sources = requested.saturating_sub(profile.loaded);
    profile.bytes = loader.bytes.saturating_sub(resources.bytes);
    loader.compact_warnings();
    profile.timings = loader.timings;
    document.resource_warnings = loader.warnings;
    (entries, profile)
}

fn warning_summary(omitted: usize) -> String {
    format!("{omitted} additional resource diagnostics omitted (limit {MAX_WARNINGS})")
}

fn bounded_text(value: &str, limit: usize) -> String {
    const MARKER: &str = "[truncated]";
    if value.len() <= limit {
        return value.to_owned();
    }
    let mut end = limit.saturating_sub(MARKER.len());
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{MARKER}", &value[..end])
}

fn label(value: &str) -> String {
    bounded_text(value, 384)
}

fn mime(value: &str) -> String {
    value
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

struct Loader<'a, F: Fn() -> bool> {
    session: &'a Session,
    page_url: &'a str,
    cancelled: &'a F,
    policy: Policy,
    started: Instant,
    deadline: Instant,
    requests: usize,
    bytes: usize,
    warnings: Vec<String>,
    omitted_warnings: usize,
    timings: Vec<ResourceTiming>,
    prefetched: HashMap<String, (f64, f64, Result<Response, String>)>,
}

impl<F: Fn() -> bool> Loader<'_, F> {
    fn prefetch_urls(&mut self, urls: &[String], limit: usize, kind: ResourceKind) {
        if !self.policy.interactive || urls.len() <= 1 || (self.cancelled)() {
            return;
        }
        let now = Instant::now();
        if now >= self.deadline {
            return;
        }
        let budget_reqs = self.policy.max_requests.saturating_sub(self.requests);
        let mut unique = Vec::new();
        let mut seen = HashSet::new();
        for u in urls {
            if unique.len() >= budget_reqs {
                break;
            }
            if !self.prefetched.contains_key(u) && seen.insert(u.clone()) {
                unique.push(u.clone());
            }
        }
        if unique.len() <= 1 {
            return;
        }
        let session = self.session;
        let page_url = self.page_url;
        let deadline = self.deadline;
        let started = self.started;
        let idx = AtomicUsize::new(0);
        let workers = unique.len().min(6);
        let results: std::sync::Mutex<Vec<(String, f64, f64, Result<Response, String>)>> =
            std::sync::Mutex::new(Vec::with_capacity(unique.len()));
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| {
                    loop {
                        let i = idx.fetch_add(1, Ordering::Relaxed);
                        if i >= unique.len() || Instant::now() >= deadline {
                            break;
                        }
                        let url = &unique[i];
                        let start_ms = started.elapsed().as_secs_f64() * 1000.0;
                        let req_start = Instant::now();
                        let res = session.fetch_resource(url, page_url, limit, deadline, kind);
                        let dur_ms = req_start.elapsed().as_secs_f64() * 1000.0;
                        if let Ok(mut guard) = results.lock() {
                            guard.push((url.clone(), start_ms, dur_ms, res));
                        }
                    }
                });
            }
        });
        if let Ok(items) = results.into_inner() {
            for (u, s_ms, d_ms, r) in items {
                self.prefetched.insert(u, (s_ms, d_ms, r));
            }
        }
    }

    fn compact_warnings(&mut self) {
        if self.omitted_warnings == 0 {
            return;
        }
        // The summary occupies one of the existing 32 slots. A displaced real
        // diagnostic joins the cumulative omitted count, never the next phase's
        // message stream.
        while self.warnings.len() >= MAX_WARNINGS {
            self.warnings.pop();
            self.omitted_warnings = self.omitted_warnings.saturating_add(1);
        }
        self.warnings.push(warning_summary(self.omitted_warnings));
    }

    fn warn(&mut self, text: String) {
        let text = bounded_text(&text, MAX_WARNING_BYTES);
        if self.warnings.contains(&text) {
            return;
        }
        if self.warnings.len() < MAX_WARNINGS {
            self.warnings.push(text);
        } else {
            self.omitted_warnings = self.omitted_warnings.saturating_add(1);
        }
    }

    fn stopped(&mut self) -> bool {
        if (self.cancelled)() {
            return true;
        }
        if Instant::now() >= self.deadline {
            self.warn("Page resource deadline exceeded; remaining resources are skipped".into());
            return true;
        }
        false
    }

    fn admit(&mut self, bytes: usize) -> bool {
        if bytes > self.policy.max_total.saturating_sub(self.bytes) {
            let mib = self.policy.max_total / (1024 * 1024);
            self.warn(format!(
                "Page resources exceed the {mib} MiB total byte budget"
            ));
            false
        } else {
            self.bytes += bytes;
            true
        }
    }

    fn fetch(
        &mut self,
        url: &str,
        limit: usize,
        kind: ResourceKind,
        kind_label: &'static str,
    ) -> Option<Response> {
        if self.stopped() {
            return None;
        }
        if self.requests == self.policy.max_requests {
            self.warn(format!(
                "Page resource request limit reached ({})",
                self.policy.max_requests
            ));
            return None;
        }
        if self.bytes >= self.policy.max_total {
            let mib = self.policy.max_total / (1024 * 1024);
            self.warn(format!(
                "Page resources exceed the {mib} MiB total byte budget"
            ));
            return None;
        }
        self.requests += 1;
        let eff_limit = limit.min(self.policy.max_total - self.bytes);
        let (start_ms, duration_ms, result) =
            if let Some((s_ms, d_ms, cached)) = self.prefetched.remove(url) {
                let checked = match cached {
                    Ok(resp) if resp.body.len() > eff_limit => {
                        Err(format!("Response exceeds {eff_limit} byte limit"))
                    }
                    other => other,
                };
                (s_ms, d_ms, checked)
            } else {
                let s_ms = self.started.elapsed().as_secs_f64() * 1000.0;
                let req_start = Instant::now();
                let res =
                    self.session
                        .fetch_resource(url, self.page_url, eff_limit, self.deadline, kind);
                (s_ms, req_start.elapsed().as_secs_f64() * 1000.0, res)
            };
        match result {
            Ok(response) if (200..300).contains(&response.status) => {
                self.timings.push(ResourceTiming {
                    kind: kind_label,
                    url: label(url),
                    status: Some(response.status),
                    content_type: label(&response.content_type),
                    bytes: response.body.len(),
                    start_ms,
                    duration_ms,
                    error: None,
                });
                if self.stopped() || !self.admit(response.body.len()) {
                    None
                } else {
                    Some(response)
                }
            }
            Ok(response) => {
                self.timings.push(ResourceTiming {
                    kind: kind_label,
                    url: label(url),
                    status: Some(response.status),
                    content_type: label(&response.content_type),
                    bytes: response.body.len(),
                    start_ms,
                    duration_ms,
                    error: Some(format!("HTTP {}", response.status)),
                });
                self.admit(response.body.len());
                self.warn(format!(
                    "Resource returned HTTP {}; skipped: {}",
                    response.status,
                    label(url)
                ));
                None
            }
            Err(error) => {
                self.timings.push(ResourceTiming {
                    kind: kind_label,
                    url: label(url),
                    status: None,
                    content_type: String::new(),
                    bytes: 0,
                    start_ms,
                    duration_ms,
                    error: Some(label(&error)),
                });
                self.warn(format!(
                    "Resource unavailable: {} at {} (byte limit {})",
                    label(&error),
                    label(url),
                    eff_limit
                ));
                None
            }
        }
    }
}

/// Bounded CSS URL discovery, not a cascade parser. It skips comments, ordinary
/// strings and @import statements. Quoted/unquoted url() tokens support CSS
/// escapes; malformed tokens are ignored. Computed-style matching still decides
/// whether a fetched image is painted.
#[cfg(test)]
fn css_image_urls(css: &str) -> (Vec<String>, bool) {
    css_image_urls_for(css, MAX_REQUESTS * 2, false)
}

fn css_image_urls_for(css: &str, max_urls: usize, interactive: bool) -> (Vec<String>, bool) {
    let mut urls = Vec::new();
    let mut imports = false;
    let mut at = 0;
    let mut declaration = String::new();
    while at < css.len() && urls.len() < max_urls {
        let rest = &css[at..];
        if rest.starts_with("/*") {
            at = rest.find("*/").map_or(css.len(), |end| at + end + 2);
            continue;
        }
        let ch = rest.chars().next().unwrap();
        if matches!(ch, '\'' | '"') {
            skip_string(css, &mut at, ch);
            continue;
        }
        if rest
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("@import"))
            && rest
                .get(7..)
                .and_then(|s| s.chars().next())
                .is_none_or(|c| !identifier(c))
        {
            imports = true;
            at += 7;
            while at < css.len() {
                if css[at..].starts_with("/*") {
                    at = css[at..].find("*/").map_or(css.len(), |end| at + end + 2);
                    continue;
                }
                let ch = css[at..].chars().next().unwrap();
                if matches!(ch, '\'' | '"') {
                    skip_string(css, &mut at, ch);
                } else {
                    at += ch.len_utf8();
                    if ch == ';' || ch == '}' {
                        break;
                    }
                }
            }
            continue;
        }
        if identifier(ch) {
            let start = at;
            while at < css.len() && css[at..].chars().next().is_some_and(identifier) {
                at += css[at..].chars().next().unwrap().len_utf8();
            }
            let name = &css[start..at];
            let mut after = at;
            css_space(css, &mut after);
            if css[after..].starts_with(':') {
                declaration = name.to_ascii_lowercase();
            }
            if css[start..at].eq_ignore_ascii_case("url") && css[at..].starts_with('(') {
                at += 1;
                if let Some(value) = url_token(css, &mut at)
                    && (matches!(
                        declaration.as_str(),
                        "background"
                            | "background-image"
                            | "mask"
                            | "mask-image"
                            | "-webkit-mask"
                            | "-webkit-mask-image"
                    ) || (interactive && declaration.starts_with("--")))
                {
                    urls.push(value);
                }
            }
            continue;
        }
        if matches!(ch, ';' | '{' | '}') {
            declaration.clear();
        }
        at += ch.len_utf8();
    }
    (urls, imports)
}

fn fetch_or_clone_linked_sheet<F: Fn() -> bool>(
    loader: &mut Loader<'_, F>,
    css_cache: &mut HashMap<String, StylesheetSource>,
    url: &str,
    media: String,
) -> Option<StylesheetSource> {
    if let Some(previous) = css_cache.get(url) {
        // Repeated author sheets still participate in source order;
        // charge the retained duplicate as well as the first source.
        if !loader.admit(previous.css.len()) {
            return None;
        }
        return Some(StylesheetSource {
            css: previous.css.clone(),
            base_url: previous.base_url.clone(),
            media,
        });
    }
    let response = loader.fetch(
        url,
        loader.policy.max_css,
        ResourceKind::Stylesheet,
        "stylesheet",
    )?;
    if mime(&response.content_type) != "text/css" {
        loader.warn(format!(
            "Stylesheet has unsupported content type: {} at {}",
            label(&response.content_type),
            label(url)
        ));
        return None;
    }
    let css = match String::from_utf8(response.body) {
        Ok(css) => css,
        Err(_) => {
            loader.warn(format!("Stylesheet is not UTF-8; skipped: {}", label(url)));
            return None;
        }
    };
    let base_url = response.url.to_string();
    let stored = StylesheetSource {
        css: css.clone(),
        base_url: base_url.clone(),
        media: String::new(),
    };
    css_cache.insert(url.to_owned(), stored.clone());
    css_cache.insert(base_url.clone(), stored);
    Some(StylesheetSource {
        css,
        base_url,
        media,
    })
}

fn combine_import_media(parent: &str, child: &str) -> String {
    let p = parent.trim();
    let c = child.trim();
    if p.is_empty() {
        c.to_owned()
    } else if c.is_empty() {
        p.to_owned()
    } else if !p.contains(',') && !c.contains(',') {
        format!("{p} and {c}")
    } else {
        c.to_owned()
    }
}

#[allow(clippy::too_many_arguments)]
fn push_sheet_with_imports<F: Fn() -> bool>(
    document: &Document,
    mut sheet: StylesheetSource,
    depth: usize,
    import_stack: &mut Vec<String>,
    loader: &mut Loader<'_, F>,
    css_cache: &mut HashMap<String, StylesheetSource>,
    out_sheets: &mut Vec<StylesheetSource>,
    image_urls: &mut Vec<(String, String)>,
    font_urls: &mut Vec<(String, String)>,
    sheet_limit_warned: &mut bool,
) {
    const MAX_IMPORT_DEPTH: usize = 4;
    let max_sheets = loader.policy.max_sheets;
    let max_candidates = loader.policy.max_requests * 2;
    let (imports, cleaned_css) = css_leading_imports(&sheet.css, max_sheets);
    sheet.css = cleaned_css;
    if !imports.is_empty() && depth < MAX_IMPORT_DEPTH {
        for (href, import_media) in imports {
            if loader.stopped() {
                break;
            }
            // Reserve 1 slot for the enclosing stylesheet itself so out_sheets never exceeds max_sheets.
            if out_sheets.len() + 1 >= max_sheets {
                if !*sheet_limit_warned {
                    loader.warn(format!(
                        "Stylesheet count exceeds {max_sheets}; remaining styles are skipped"
                    ));
                    *sheet_limit_warned = true;
                }
                break;
            }
            let Ok(mut resolved) =
                Url::parse(&sheet.base_url).and_then(|base| base.join(href.trim()))
            else {
                loader.warn(format!(
                    "Invalid @import URL; skipped: {} at {}",
                    label(&href),
                    label(&sheet.base_url)
                ));
                continue;
            };
            resolved.set_fragment(None);
            let url = resolved.to_string();
            if import_stack.contains(&url) {
                continue;
            }
            let combined_media = combine_import_media(&sheet.media, &import_media);
            let Some(child) = fetch_or_clone_linked_sheet(loader, css_cache, &url, combined_media)
            else {
                continue;
            };
            import_stack.push(url);
            push_sheet_with_imports(
                document,
                child,
                depth + 1,
                import_stack,
                loader,
                css_cache,
                out_sheets,
                image_urls,
                font_urls,
                sheet_limit_warned,
            );
            import_stack.pop();
        }
    }
    if out_sheets.len() >= max_sheets {
        if !*sheet_limit_warned {
            loader.warn(format!(
                "Stylesheet count exceeds {max_sheets}; remaining styles are skipped"
            ));
            *sheet_limit_warned = true;
        }
        return;
    }
    let (urls, _) = css_image_urls_for(&sheet.css, max_candidates, loader.policy.interactive);
    for value in urls {
        if image_urls.len() < max_candidates {
            image_urls.push((sheet.base_url.clone(), value));
        }
    }
    for (_, value) in mg_sparkle::document::font_face_base_rules_for_document(&sheet.css, document)
    {
        if font_urls.len() < max_candidates {
            font_urls.push((sheet.base_url.clone(), value));
        }
    }
    out_sheets.push(sheet);
}

/// Extract valid leading `@import` rules (preceded only by whitespace, comments,
/// `@charset`, or statement `@layer` rules) and blank them out with spaces while
/// preserving line/column offsets for the remainder of the stylesheet.
fn css_leading_imports(css: &str, max_sheets: usize) -> (Vec<(String, String)>, String) {
    let mut imports = Vec::new();
    let mut spans = Vec::new();
    let mut at = 0usize;
    while at < css.len() && imports.len() < max_sheets {
        css_space(css, &mut at);
        if at >= css.len() {
            break;
        }
        if css[at..].starts_with("/*") {
            at = css[at..].find("*/").map_or(css.len(), |end| at + end + 2);
            continue;
        }
        let rest = &css[at..];
        if rest
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("@charset"))
            && rest
                .get(8..)
                .and_then(|s| s.chars().next())
                .is_none_or(|c| !identifier(c))
        {
            while at < css.len() {
                let ch = css[at..].chars().next().unwrap();
                if matches!(ch, '\'' | '"') {
                    skip_string(css, &mut at, ch);
                } else {
                    at += ch.len_utf8();
                    if ch == ';' {
                        break;
                    }
                }
            }
            continue;
        }
        if rest
            .get(..6)
            .is_some_and(|s| s.eq_ignore_ascii_case("@layer"))
            && rest
                .get(6..)
                .and_then(|s| s.chars().next())
                .is_none_or(|c| !identifier(c))
        {
            let mut probe = at + 6;
            let mut is_statement = false;
            while probe < css.len() {
                if css[probe..].starts_with("/*") {
                    probe = css[probe..].find("*/").map_or(css.len(), |e| probe + e + 2);
                    continue;
                }
                let ch = css[probe..].chars().next().unwrap();
                probe += ch.len_utf8();
                if ch == ';' {
                    is_statement = true;
                    break;
                }
                if ch == '{' {
                    break;
                }
            }
            if is_statement {
                at = probe;
                continue;
            }
            break;
        }
        if rest
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("@import"))
            && rest
                .get(7..)
                .and_then(|s| s.chars().next())
                .is_none_or(|c| !identifier(c))
        {
            let rule_start = at;
            at += 7;
            while at < css.len() {
                css_space(css, &mut at);
                if css[at..].starts_with("/*") {
                    at = css[at..].find("*/").map_or(css.len(), |end| at + end + 2);
                } else {
                    break;
                }
            }
            let href = if css[at..]
                .get(..4)
                .is_some_and(|s| s.eq_ignore_ascii_case("url("))
            {
                at += 4;
                url_token(css, &mut at)
            } else if let Some(q) = css[at..].chars().next().filter(|c| matches!(c, '\'' | '"')) {
                let str_start = at;
                skip_string(css, &mut at, q);
                let inner = &css[str_start + 1..at.saturating_sub(1)];
                (!inner.is_empty()).then(|| inner.to_owned())
            } else {
                None
            };
            let media_start = at;
            let mut media_end = at;
            let mut valid_terminator = false;
            let mut paren_depth = 0usize;
            while at < css.len() {
                if css[at..].starts_with("/*") {
                    at = css[at..].find("*/").map_or(css.len(), |end| at + end + 2);
                    media_end = at;
                    continue;
                }
                let ch = css[at..].chars().next().unwrap();
                if matches!(ch, '\'' | '"') {
                    skip_string(css, &mut at, ch);
                    media_end = at;
                    continue;
                }
                if ch == '(' {
                    paren_depth += 1;
                } else if ch == ')' {
                    paren_depth = paren_depth.saturating_sub(1);
                } else if paren_depth == 0 && ch == ';' {
                    media_end = at;
                    at += 1;
                    valid_terminator = true;
                    break;
                } else if paren_depth == 0 && ch == '{' {
                    // Unsupported/block @import syntax (`layer(...)` with block or malformed)
                    while at < css.len() {
                        let c2 = css[at..].chars().next().unwrap();
                        at += c2.len_utf8();
                        if c2 == '}' {
                            break;
                        }
                    }
                    break;
                }
                at += ch.len_utf8();
                media_end = at;
            }
            if at >= css.len() && paren_depth == 0 {
                valid_terminator = true;
            }
            if valid_terminator {
                spans.push((rule_start, at));
                if let Some(href) = href {
                    let raw_media = css[media_start..media_end].trim();
                    // Skip conditional @import supports(...) / layer(...) prefixes we don't model yet;
                    // plain media queries (like `(prefers-color-scheme: dark)` or `screen`) pass to Stylo.
                    let lower_media = raw_media.to_ascii_lowercase();
                    if !lower_media.starts_with("supports(") && !lower_media.starts_with("layer") {
                        imports.push((href, raw_media.to_owned()));
                    }
                }
            }
            continue;
        }
        break;
    }
    if spans.is_empty() {
        return (imports, css.to_owned());
    }
    let mut cleaned = css.as_bytes().to_vec();
    for (start, end) in spans {
        for b in &mut cleaned[start..end] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    }
    let cleaned_str = String::from_utf8(cleaned).unwrap_or_else(|_| css.to_owned());
    (imports, cleaned_str)
}

fn identifier(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '-' | '_') || !ch.is_ascii()
}

fn skip_string(css: &str, at: &mut usize, quote: char) {
    *at += 1;
    while *at < css.len() {
        let ch = css[*at..].chars().next().unwrap();
        *at += ch.len_utf8();
        if ch == quote {
            return;
        }
        if ch == '\\' && *at < css.len() {
            *at += css[*at..].chars().next().unwrap().len_utf8();
        }
    }
}

fn css_space(css: &str, at: &mut usize) {
    while *at < css.len() && css[*at..].chars().next().unwrap().is_ascii_whitespace() {
        *at += 1;
    }
}

fn url_token(css: &str, at: &mut usize) -> Option<String> {
    css_space(css, at);
    let quote = css[*at..]
        .chars()
        .next()
        .filter(|ch| matches!(ch, '\'' | '"'));
    if quote.is_some() {
        *at += 1;
    }
    let mut value = String::new();
    while *at < css.len() && value.len() <= 16_384 {
        let ch = css[*at..].chars().next()?;
        *at += ch.len_utf8();
        if Some(ch) == quote || quote.is_none() && (ch == ')' || ch.is_ascii_whitespace()) {
            if ch == ')' {
                return (!value.is_empty()).then_some(value);
            }
            css_space(css, at);
            if css[*at..].starts_with(')') {
                *at += 1;
                return (!value.is_empty()).then_some(value);
            }
            return None;
        }
        if ch == '\\' {
            let start = *at;
            let mut digits = 0;
            while *at < css.len() && digits < 6 && css.as_bytes()[*at].is_ascii_hexdigit() {
                *at += 1;
                digits += 1;
            }
            if digits > 0 {
                let code = u32::from_str_radix(&css[start..*at], 16).ok()?;
                value.push(
                    char::from_u32(code)
                        .filter(|c| *c != '\0')
                        .unwrap_or('\u{fffd}'),
                );
                if *at < css.len() && css.as_bytes()[*at].is_ascii_whitespace() {
                    *at += 1;
                }
            } else {
                let escaped = css[*at..].chars().next()?;
                if matches!(escaped, '\n' | '\r' | '\x0c') {
                    return None;
                }
                *at += escaped.len_utf8();
                value.push(escaped);
            }
        } else if ch.is_control() || quote.is_none() && matches!(ch, '(' | '\'' | '"') {
            return None;
        } else {
            value.push(ch);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use mg_sparkle::document::parse;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn server<S: AsRef<str> + AsRef<[u8]> + Send + 'static>(
        replies: Vec<(S, S, S)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        server_with_lengths(
            replies
                .into_iter()
                .map(|(status, mime, body)| (status, mime, body, None))
                .collect(),
        )
    }

    fn server_with_lengths<S: AsRef<str> + Send + 'static, B: AsRef<[u8]> + Send + 'static>(
        replies: Vec<(S, S, B, Option<usize>)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut paths = Vec::new();
            for (status, content_type, body, declared_length) in replies {
                let (status, content_type, body) =
                    (status.as_ref(), content_type.as_ref(), body.as_ref());
                let mut socket = loop {
                    assert!(Instant::now() < deadline, "Missing resource request");
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(1))
                        }
                        Err(error) => panic!("{error}"),
                    }
                };
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = String::new();
                let mut reader = BufReader::new(socket.try_clone().unwrap());
                reader.read_line(&mut request).unwrap();
                paths.push(request.split_whitespace().nth(1).unwrap().to_owned());
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                }
                write!(socket, "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", declared_length.unwrap_or(body.len())).unwrap();
                socket.write_all(body).unwrap();
            }
            paths
        });
        (base, worker)
    }

    #[test]
    fn css_url_discovery_skips_comments_strings_imports_and_handles_escapes() {
        let (urls, imports) = css_image_urls(
            r#"
            /* url(fake.svg) */ @import url(import.css) screen;
            @font-face { src: url(font.woff); }
            a { content: "url(string.svg)"; background: linear-gradient(transparent, transparent), URL('arrow\2e svg'); }
            b { background-image: url(logo.svg); other: xurl(not-url.svg); }
            c { background: url("broken.svg" invalid); }
        "#,
        );
        assert!(imports);
        assert_eq!(urls, ["arrow.svg", "logo.svg"]);
    }

    #[test]
    fn source_order_final_base_urls_and_image_deduplication() {
        let (base, server) = server(vec![
            ("302 Found\r\nLocation: /assets/theme.css", "text/css", ""),
            (
                "200 OK",
                "text/css; charset=utf-8",
                "a{background:url(arrow.svg)}",
            ),
            ("200 OK", "image/gif", "GIF89a"),
            ("200 OK", "image/svg+xml", "<svg/>"),
        ]);
        let html = "<style>a{color:red}</style><link rel=stylesheet href=/theme><style media=screen>a{color:blue}</style><link rel=stylesheet href=/assets/theme.css media=print><img src=/space.gif><img src=/space.gif><script src=/must-not-fetch.js></script>";
        let mut doc = parse(html, &base);
        load(&Session::new(), &mut doc, &base, || false);
        assert!(
            doc.resource_warnings.is_empty(),
            "{:?}",
            doc.resource_warnings
        );
        assert_eq!(doc.stylesheets.len(), 4);
        assert_eq!(doc.stylesheets[0].css, "a{color:red}");
        assert_eq!(
            doc.stylesheets[1].base_url,
            format!("{base}/assets/theme.css")
        );
        assert_eq!(doc.stylesheets[2].media, "screen");
        assert_eq!(doc.stylesheets[3].css, doc.stylesheets[1].css);
        assert_eq!(doc.stylesheets[3].media, "print");
        assert!(
            doc.resources
                .contains_key(&format!("{base}/assets/arrow.svg"))
        );
        assert_eq!(doc.resources[&format!("{base}/space.gif")].bytes, b"GIF89a");
        assert_eq!(
            server.join().unwrap(),
            [
                "/theme",
                "/assets/theme.css",
                "/space.gif",
                "/assets/arrow.svg"
            ]
        );
    }

    #[test]
    fn failures_keep_readable_document_and_reject_new_origins_and_schemes() {
        let (base, server) = server(vec![("404 Not Found", "text/css", "missing")]);
        let mut doc = parse(
            "<p>Still readable</p><link rel=stylesheet href=/missing><img src=http://127.0.0.1:1/private><img src=file:///etc/passwd><img src=data:image/png,private>",
            &base,
        );
        load(&Session::new(), &mut doc, &base, || false);
        assert!(doc.stylesheets.is_empty());
        assert!(doc.resources.is_empty());
        assert_eq!(doc.resource_warnings.len(), 4);
        assert!(doc.items.iter().any(|item| matches!(item, mg_sparkle::document::Item::Text {text,..} if text == "Still readable")));
        assert_eq!(server.join().unwrap(), ["/missing"]);
    }

    #[test]
    fn cross_origin_redirect_is_rejected_before_following_it() {
        let (base, server) = server(vec![(
            "302 Found\r\nLocation: http://127.0.0.1:1/private",
            "text/css",
            "",
        )]);
        let mut doc = parse("<link rel=stylesheet href=/redirect>", &base);
        load(&Session::new(), &mut doc, &base, || false);
        assert!(
            doc.resource_warnings
                .iter()
                .any(|warning| warning.contains("Stylesheets require HTTPS"))
        );
        assert_eq!(server.join().unwrap(), ["/redirect"]);
    }

    #[test]
    fn cancellation_stops_new_requests_and_sheet_count_is_bounded() {
        let mut doc = parse(
            "<link rel=stylesheet href=/never><p>Still here</p>",
            "http://127.0.0.1:1/",
        );
        load(&Session::new(), &mut doc, "http://127.0.0.1:1/", || true);
        assert!(doc.resource_warnings.is_empty());
        let mut doc = parse(
            &"<style>a{color:red}</style>".repeat(30),
            "https://example.org/",
        );
        load(&Session::new(), &mut doc, "https://example.org/", || false);
        assert_eq!(doc.stylesheets.len(), MAX_SHEETS);
        assert!(
            doc.resource_warnings
                .iter()
                .any(|warning| warning.contains("count exceeds"))
        );
    }

    #[test]
    fn superseded_navigation_discards_completed_resource_and_stops_scheduling() {
        let (base, server) = server(vec![("200 OK", "text/css", "a{color:red}")]);
        let mut doc = parse(
            "<link rel=stylesheet href=/first><link rel=stylesheet href=/must-not-load><img src=/also-must-not-load.svg>",
            &base,
        );
        let checks = std::cell::Cell::new(0);
        load(&Session::new(), &mut doc, &base, || {
            let count = checks.get();
            checks.set(count + 1);
            count >= 2
        });
        assert!(doc.stylesheets.is_empty());
        assert!(doc.resources.is_empty());
        assert_eq!(server.join().unwrap(), ["/first"]);
    }

    #[test]
    fn aggregate_budget_and_expired_deadline_fail_before_fetch() {
        let session = Session::new();
        let mut loader = Loader {
            session: &session,
            page_url: "http://127.0.0.1:1/",
            cancelled: &|| false,
            policy: Policy::for_mode(false),
            started: Instant::now(),
            deadline: Instant::now() - Duration::from_secs(1),
            requests: 0,
            bytes: 0,
            warnings: Vec::new(),
            omitted_warnings: 0,
            timings: Vec::new(),
            prefetched: HashMap::new(),
        };
        assert!(
            loader
                .fetch(
                    "http://127.0.0.1:1/never",
                    MAX_CSS,
                    ResourceKind::Stylesheet,
                    "stylesheet",
                )
                .is_none()
        );
        assert_eq!(loader.requests, 0);
        assert!(loader.admit(MAX_TOTAL));
        assert!(!loader.admit(1));
        assert_eq!(loader.bytes, MAX_TOTAL);
        loader.deadline = Instant::now() + Duration::from_secs(1);
        loader.bytes = 0;
        loader.requests = MAX_REQUESTS;
        assert!(
            loader
                .fetch(
                    "http://127.0.0.1:1/never",
                    MAX_CSS,
                    ResourceKind::Stylesheet,
                    "stylesheet",
                )
                .is_none()
        );
        assert_eq!(loader.requests, MAX_REQUESTS);
    }

    #[test]
    fn stylesheet_partition_uses_existing_total_not_old_256_kib_slice() {
        let css = format!("/*{}*/a{{color:red}}", " ".repeat(300 * 1024));
        let (base, worker) = server(vec![("200 OK".into(), "text/css".into(), css.clone())]);
        let mut doc = parse("<link rel=stylesheet href=/large.css>", &base);
        load(&Session::new(), &mut doc, &base, || false);
        assert_eq!(doc.stylesheets.len(), 1);
        assert_eq!(doc.stylesheets[0].css, css);
        assert!(doc.resource_warnings.is_empty());
        assert_eq!(worker.join().unwrap(), ["/large.css"]);

        // Inline sheets use the same partition, while a retained duplicate
        // still consumes its own share of the unchanged aggregate allowance.
        let mut doc = parse(&format!("<style>{css}</style>"), "https://example.test/");
        load(&Session::new(), &mut doc, "https://example.test/", || false);
        assert_eq!(doc.stylesheets.len(), 1);
        assert_eq!(doc.stylesheets[0].css, css);
        assert!(doc.resource_warnings.is_empty());
    }

    #[test]
    fn document_images_keep_slots_when_css_supplies_the_candidate_limit() {
        let css = (0..MAX_REQUESTS * 2)
            .map(|i| format!(".x{i}{{background:url(/tile{i})}}"))
            .collect::<String>();
        let (base, worker) = server(vec![("200 OK", "image/gif", "GIF89a"); MAX_REQUESTS]);
        let data = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";
        let mut doc = parse(
            &format!(
                "<style>{css}</style><img src='{data}'><img src='{data}'><template><img src=/inert></template>\
             <img src=/first><img src=/first#part><img src=/second>"
            ),
            &base,
        );
        let p = load_with_profile(&Session::new(), &mut doc, &base, || false);
        let paths = worker.join().unwrap();
        assert_eq!(&paths[..3], ["/first", "/second", "/tile0"]);
        assert_eq!(paths.last().unwrap(), "/tile29");
        assert_eq!(p.requests, 32);
        assert_eq!(doc.resources[data].bytes.len(), 34);
        assert_eq!(p.bytes, css.len() + 32 * 6 + 34);
        assert_eq!(doc.resources.len(), 33);
        assert!(
            doc.resource_warnings
                .iter()
                .any(|w| w.contains("request limit"))
        );
    }

    #[test]
    fn document_images_share_the_last_bytes_with_fonts_and_backgrounds() {
        let mut css =
            String::from("@font-face{font-family:f;src:url(/face.ttf)}body{background:url(/tile)}");
        css.push_str(&" ".repeat(MAX_TOTAL - css.len() - 6));
        let (base, worker) = server(vec![
            ("200 OK".to_owned(), "text/css".to_owned(), css),
            (
                "200 OK".to_owned(),
                "image/gif".to_owned(),
                "GIF89a".to_owned(),
            ),
        ]);
        let mut doc = parse(
            "<link rel=stylesheet href=/theme><img src=/photo><img src=/last>",
            &base,
        );
        let p = load_with_profile(&Session::new(), &mut doc, &base, || false);
        assert_eq!(worker.join().unwrap(), ["/theme", "/photo"]);
        assert_eq!((p.requests, p.bytes), (2, MAX_TOTAL));
        assert_eq!(doc.resources.len(), 1);
        assert_eq!(doc.resources[&format!("{base}/photo")].bytes, b"GIF89a");
        assert!(
            doc.resource_warnings
                .iter()
                .any(|w| w.contains("2 MiB total"))
        );
    }

    #[test]
    fn document_images_on_long_pages_leave_a_turn_for_fonts_and_backgrounds() {
        let mut responses = vec![("200 OK", "image/gif", "GIF89a"); MAX_REQUESTS];
        responses[16] = ("200 OK", "font/ttf", "font");
        let (base, worker) = server(responses);
        let images = (0..70)
            .map(|i| format!("<img src=/img{i}>"))
            .collect::<String>();
        let mut doc = parse(
            &format!(
                "<style>@font-face{{font-family:f;src:url(/font.ttf)}}\
             body{{background:url(/tile)}}</style>{images}"
            ),
            &base,
        );
        let p = load_with_profile(&Session::new(), &mut doc, &base, || false);
        let paths = worker.join().unwrap();
        assert_eq!(&paths[15..19], ["/img15", "/font.ttf", "/tile", "/img16"]);
        assert_eq!(paths[31], "/img29");
        assert_eq!(p.requests, MAX_REQUESTS);
        assert_eq!(doc.resources.len(), MAX_REQUESTS);
    }

    #[test]
    fn document_images_leave_shared_font_urls_to_the_font_loader() {
        let (base, worker) = server(vec![("200 OK", "font/ttf", "font bytes")]);
        let html = "<style>@font-face{font-family:f;src:url(/asset.ttf)}\
                  body{background:url(/asset.ttf)}</style><img src=/asset.ttf#fragment>";
        let mut doc = parse(html, &base);
        let p = load_with_profile(&Session::new(), &mut doc, &base, || false);
        assert_eq!(worker.join().unwrap(), ["/asset.ttf"]);
        assert_eq!(p.timings[0].kind, "font");
        assert_eq!(
            doc.resources[&format!("{base}/asset.ttf")].content_type,
            "font/ttf"
        );
        assert!(doc.resource_warnings.is_empty());
    }

    #[test]
    fn document_images_keep_the_interactive_order_and_honor_cancellation() {
        let (base, worker) = server(vec![
            ("200 OK", "font/ttf", "font"),
            (
                "200 OK",
                "image/svg+xml",
                "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/>",
            ),
        ]);
        let html = "<style>@font-face{font-family:f;src:url(/face.ttf)}</style><img src=/photo>";
        let mut doc = parse(html, &base);
        let aborted = load_with_profile(&Session::new(), &mut doc, &base, || true);
        assert_eq!((aborted.requests, aborted.bytes), (0, 0));
        let p = load_with_profile_mode(&Session::new(), &mut doc, &base, || false, true);
        assert_eq!(worker.join().unwrap(), ["/face.ttf", "/photo"]);
        assert_eq!(p.requests, 2);
        assert_eq!(p.timings[0].kind, "font");
        assert_eq!(p.timings[1].kind, "image");
        assert_eq!(doc.resources.len(), 2);
    }

    #[test]
    fn one_full_css_budget_stops_further_sheets_and_images_without_io() {
        let css = " ".repeat(MAX_TOTAL);
        let (base, worker) = server(vec![("200 OK".into(), "text/css".into(), css.clone())]);
        let mut doc = parse(
            "<link rel=stylesheet href=/all.css><link rel=stylesheet href=/all.css><link rel=stylesheet href=/never.css><img src=/never.jpg>",
            &base,
        );
        load(&Session::new(), &mut doc, &base, || false);
        assert_eq!(doc.stylesheets.len(), 1);
        assert_eq!(doc.stylesheets[0].css.len(), MAX_TOTAL);
        assert!(doc.resources.is_empty());
        assert!(
            doc.resource_warnings
                .iter()
                .any(|w| w.contains("2 MiB total"))
        );
        assert_eq!(worker.join().unwrap(), ["/all.css"]);
    }

    #[test]
    fn retained_css_duplicates_and_inline_sources_share_aggregate_budget() {
        let css = " ".repeat(MAX_TOTAL / 2 + 1);
        let (base, worker) = server(vec![("200 OK".into(), "text/css".into(), css.clone())]);
        let mut doc = parse(
            &format!(
                "<link rel=stylesheet href=/half.css><link rel=stylesheet href=/half.css><style>{css}</style>"
            ),
            &base,
        );
        load(&Session::new(), &mut doc, &base, || false);
        assert_eq!(doc.stylesheets.len(), 1);
        assert_eq!(doc.stylesheets[0].css.len(), MAX_TOTAL / 2 + 1);
        assert!(
            doc.resource_warnings
                .iter()
                .any(|w| w.contains("2 MiB total"))
        );
        assert_eq!(worker.join().unwrap(), ["/half.css"]);
    }

    #[test]
    fn jpeg_mime_is_admitted_but_image_byte_cap_is_unchanged() {
        // Resource loading retains encoded bytes; Sparkle independently validates
        // and decodes them. Deliberately malformed bytes prove no decoder runs here.
        let (base, worker) = server(vec![("200 OK", "image/jpeg; charset=binary", "not a jpeg")]);
        let mut doc = parse("<img src=/thumb.jpg>", &base);
        load(&Session::new(), &mut doc, &base, || false);
        assert_eq!(
            doc.resources[&format!("{base}/thumb.jpg")].bytes,
            b"not a jpeg"
        );
        assert!(doc.resource_warnings.is_empty());
        assert_eq!(worker.join().unwrap(), ["/thumb.jpg"]);

        // An oversized declared length must reject before waiting for or
        // allocating its body. Do not race a large fixture write against the
        // browser correctly closing the connection after reading these headers.
        let (base, worker) =
            server_with_lengths(vec![("200 OK", "image/jpeg", "", Some(MAX_IMAGE + 1))]);
        let mut doc = parse("<img src=/too-large.jpg>", &base);
        load(&Session::new(), &mut doc, &base, || false);
        assert!(doc.resources.is_empty());
        assert!(
            doc.resource_warnings
                .iter()
                .any(|w| w.contains("Response body exceeds 524288 byte limit")
                    && w.contains("byte limit 524288"))
        );
        assert_eq!(worker.join().unwrap(), ["/too-large.jpg"]);
    }

    #[test]
    fn resource_diagnostics_keep_limits_sources_and_omission_visible() {
        let mut doc = mg_sparkle::document::parse(
            &format!("<style>{}</style>", " ".repeat(MAX_CSS + 1)),
            "https://example.test/page",
        );
        load(
            &Session::new(),
            &mut doc,
            "https://example.test/page",
            || false,
        );
        assert!(doc.stylesheets.is_empty());
        let warning = &doc.resource_warnings[0];
        assert!(warning.contains("sheet 1"));
        assert!(warning.contains("https://example.test/page"));
        assert!(warning.contains("2097153 bytes, limit 2097152"));

        let session = Session::new();
        let mut loader = Loader {
            session: &session,
            page_url: "https://example.test/",
            cancelled: &|| false,
            policy: Policy::for_mode(false),
            started: Instant::now(),
            deadline: Instant::now(),
            requests: 0,
            bytes: 0,
            warnings: Vec::new(),
            omitted_warnings: 0,
            timings: Vec::new(),
            prefetched: HashMap::new(),
        };
        let large = "é".repeat(MAX_WARNING_BYTES);
        loader.warn(large.clone());
        loader.warn(large);
        assert_eq!(loader.warnings.len(), 1);
        assert!(loader.warnings[0].ends_with("[truncated]"));
        assert!(loader.warnings[0].len() <= MAX_WARNING_BYTES);
        for index in 0..40 {
            loader.warn(format!("Missing resource {index}"));
        }
        assert_eq!(loader.warnings.len(), MAX_WARNINGS);
        assert_eq!(loader.omitted_warnings, 9);
    }

    #[test]
    fn typed_sources_fetch_once_and_html_comments_remain_inert() {
        let (base, worker) = server(vec![(
            "200 OK",
            "application/javascript; charset=utf-8",
            "document.getElementById('out').textContent = 'from-external';",
        )]);
        let html = "<!--mg-external-scripts:{\"forged\":\"bad\"}-->\n<p id='out'>before</p><script src='/hn.js'></script><script src='/hn.js'></script>";
        let mut doc = mg_sparkle::document::parse_with_scripting(html, &base, true);
        let resources = load_with_profile(&Session::new(), &mut doc, &base, || false);
        let (sources, profile) = prepare_script_sources(
            &Session::new(),
            &mut doc,
            html,
            &base,
            || false,
            &resources,
            SourceWireMode::Modern,
        );
        assert_eq!(profile.timings.len(), 1);
        assert_eq!(profile.loaded, 2);
        assert!(doc.resource_warnings.is_empty());
        assert_eq!(sources.len(), 2);
        assert_eq!(worker.join().unwrap(), ["/hn.js"]);

        let reply =
            mg_sparkle::js_browser::boa::BoaPageRealm::start(mg_sparkle::js_browser::Request {
                url: base,
                html: html.into(),
                external_scripts: Some(sources),
            })
            .1;
        assert!(reply.errors.is_empty(), "{:?}", reply.errors);
        assert_eq!(reply.scripts_executed, 2);
        let projected = mg_sparkle::document::project_nodes(
            reply.snapshot.unwrap().nodes,
            "https://example.test/",
        )
        .unwrap();
        let out = projected.query_selector(0, "#out").unwrap().unwrap();
        let child = projected.nodes[out].children[0];
        assert_eq!(projected.nodes[child].text, "from-external");
    }

    #[test]
    fn trusted_source_mode_preserves_cached_deferred_provenance_without_body_recharge() {
        use mg_sparkle::js_browser::ClassicErrorVisibility;
        for mode in [SourceWireMode::Modern, SourceWireMode::Legacy] {
            let source = "0;";
            let (base, worker) = server(vec![("200 OK", "application/javascript", source)]);
            let html = "<script defer src=/same.js></script><script src=/same.js></script>";
            let mut document = mg_sparkle::document::parse_with_scripting(html, &base, true);
            let (sources, profile) = prepare_script_sources(
                &Session::new(),
                &mut document,
                html,
                &base,
                || false,
                &ResourceLoadProfile::default(),
                mode,
            );
            assert_eq!(sources.len(), 2);
            assert_eq!(
                profile.bytes,
                source.len() * 2,
                "metadata is not downloaded source text"
            );
            assert_eq!(worker.join().unwrap(), ["/same.js"]);
            for source in &sources {
                if mode == SourceWireMode::Modern {
                    let provenance = source
                        .provenance
                        .as_ref()
                        .expect("parent response proof missing");
                    assert_eq!(provenance.response_url, format!("{base}/same.js"));
                    assert_eq!(
                        provenance.error_visibility,
                        ClassicErrorVisibility::SameOrigin
                    );
                } else {
                    assert!(source.provenance.is_none());
                }
            }
        }
    }

    #[test]
    fn provenance_wire_cost_is_admitted_before_duplicate_retention_but_not_in_legacy_mode() {
        use mg_sparkle::js_browser::{Request, external_source_json_bytes, json_bytes};
        let html = "<script src=/same.js></script><script defer src=/same.js></script>";
        let sample_base = "http://127.0.0.1:65535";
        let document = mg_sparkle::document::parse_with_scripting(html, sample_base, true);
        let nodes: Vec<_> = document
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.tag == "script")
            .map(|(index, _)| index)
            .collect();
        let fixed = external_request_json_bytes(sample_base, html).unwrap()
            + nodes
                .iter()
                .map(|node| external_source_json_bytes(*node, "/**/").unwrap())
                .sum::<usize>()
            + 1;
        // Each raw control character occupies six JSON bytes. Leave less room
        // than either provenance record, but enough for port-length variation.
        let controls = (MAX_TYPED_REQUEST_BYTES - fixed - 48) / 12;
        let source = format!("/*{}*/", "\u{1}".repeat(controls));
        assert!(source.len() < MAX_EXTERNAL_SOURCE);
        for mode in [SourceWireMode::Modern, SourceWireMode::Legacy] {
            let (base, worker) = server(vec![(
                "200 OK".to_owned(),
                "application/javascript".into(),
                source.clone(),
            )]);
            let mut document = mg_sparkle::document::parse_with_scripting(html, &base, true);
            let (sources, profile) = prepare_script_sources(
                &Session::new(),
                &mut document,
                html,
                &base,
                || false,
                &ResourceLoadProfile::default(),
                mode,
            );
            let expected = if mode == SourceWireMode::Legacy { 2 } else { 1 };
            assert_eq!(sources.len(), expected, "{mode:?}");
            assert_eq!(profile.loaded, expected);
            assert_eq!(
                profile.bytes,
                source.len() * expected,
                "wire metadata must not be charged as a response body"
            );
            assert_eq!(profile.timings.len(), 1);
            assert_eq!(worker.join().unwrap(), ["/same.js"]);
            let request = Request {
                url: base,
                html: html.into(),
                external_scripts: Some(sources),
            };
            assert!(json_bytes(&request).unwrap() <= MAX_TYPED_REQUEST_BYTES);
            if mode == SourceWireMode::Legacy {
                assert_eq!(
                    json_bytes(&request).unwrap(),
                    json_bytes(&request.legacy_wire_view()).unwrap()
                );
                assert!(document.resource_warnings.is_empty());
            } else {
                assert!(
                    document
                        .resource_warnings
                        .iter()
                        .any(|warning| warning.contains("combined source/wire budget"))
                );
            }
        }
    }

    #[test]
    fn response_url_metadata_bound_does_not_change_legacy_source_or_body_admission() {
        let long_path = format!("/{}", "x".repeat(MAX_CLASSIC_SOURCE_URL_BYTES));
        for mode in [SourceWireMode::Modern, SourceWireMode::Legacy] {
            let (base, worker) = server(vec![
                (
                    "302 Found".to_owned(),
                    format!("application/javascript\r\nLocation: {long_path}"),
                    String::new(),
                ),
                (
                    "200 OK".into(),
                    "application/javascript".into(),
                    "0;".into(),
                ),
            ]);
            let html = "<script src=/start.js></script>";
            let mut document = mg_sparkle::document::parse_with_scripting(html, &base, true);
            let (sources, profile) = prepare_script_sources(
                &Session::new(),
                &mut document,
                html,
                &base,
                || false,
                &ResourceLoadProfile::default(),
                mode,
            );
            assert_eq!(
                profile.bytes, 2,
                "downloaded source-body charge is unchanged in either mode"
            );
            assert_eq!(profile.timings.len(), 1);
            assert_eq!(worker.join().unwrap(), ["/start.js", long_path.as_str()]);
            if mode == SourceWireMode::Modern {
                assert!(sources.is_empty());
                assert!(
                    document
                        .resource_warnings
                        .iter()
                        .any(|warning| warning.contains("16384 byte metadata limit"))
                );
            } else {
                assert_eq!(sources.len(), 1);
                assert!(sources[0].provenance.is_none());
                assert!(document.resource_warnings.is_empty());
            }
        }
    }

    #[test]
    fn external_count_and_total_eligible_count_are_independent_caps() {
        let (base, worker) = server(vec![("200 OK", "application/javascript", "0;"); 16]);
        let html = (0..17)
            .map(|index| format!("<script src='/s{index}.js'></script>"))
            .collect::<String>();
        let mut doc = mg_sparkle::document::parse_with_scripting(&html, &base, true);
        let resources = load_with_profile(&Session::new(), &mut doc, &base, || false);
        let (sources, profile) = prepare_script_sources(
            &Session::new(),
            &mut doc,
            &html,
            &base,
            || false,
            &resources,
            SourceWireMode::Modern,
        );
        assert_eq!(sources.len(), 16);
        assert_eq!(profile.rejected_sources, 1);
        assert_eq!(profile.timings.len(), 16);
        assert_eq!(worker.join().unwrap().len(), 16);
        assert!(
            doc.resource_warnings
                .iter()
                .any(|warning| warning.contains("count limit reached (16)"))
        );

        let html = format!(
            "{}<script src='/must-not-fetch.js'></script>",
            "<script>0;</script>".repeat(32)
        );
        let mut doc =
            mg_sparkle::document::parse_with_scripting(&html, "https://example.test/", true);
        let (sources, profile) = prepare_script_sources(
            &Session::new(),
            &mut doc,
            &html,
            "https://example.test/",
            || false,
            &ResourceLoadProfile::default(),
            SourceWireMode::Modern,
        );
        assert!(sources.is_empty());
        assert!(profile.timings.is_empty());
        assert_eq!(
            profile.rejected_sources, 0,
            "The 33rd source is the worker's source-count error, not an admitted broker request"
        );
    }

    #[test]
    fn scripts_share_request_count_bytes_and_absolute_resource_deadline() {
        let html = "<script src='/first.js'></script><script src='/second.js'></script>";
        let (base, worker) = server(vec![("200 OK", "application/javascript", "0;")]);
        let mut doc = mg_sparkle::document::parse_with_scripting(html, &base, true);
        let resources = ResourceLoadProfile {
            requests: MAX_REQUESTS - 1,
            deadline: Some(Instant::now() + RESOURCE_TIMEOUT),
            ..Default::default()
        };
        let (sources, profile) = prepare_script_sources(
            &Session::new(),
            &mut doc,
            html,
            &base,
            || false,
            &resources,
            SourceWireMode::Modern,
        );
        assert_eq!(sources.len(), 1);
        assert_eq!(profile.rejected_sources, 1);
        assert_eq!(profile.timings.len(), 1);
        assert_eq!(worker.join().unwrap(), ["/first.js"]);
        assert!(
            doc.resource_warnings
                .iter()
                .any(|warning| warning.contains("request limit reached (32)"))
        );

        for resources in [
            ResourceLoadProfile {
                bytes: MAX_TOTAL,
                deadline: Some(Instant::now() + RESOURCE_TIMEOUT),
                ..Default::default()
            },
            ResourceLoadProfile {
                deadline: Some(Instant::now() - Duration::from_millis(1)),
                ..Default::default()
            },
        ] {
            let mut doc =
                mg_sparkle::document::parse_with_scripting(html, "https://example.test/", true);
            let (sources, profile) = prepare_script_sources(
                &Session::new(),
                &mut doc,
                html,
                "https://example.test/",
                || false,
                &resources,
                SourceWireMode::Modern,
            );
            assert!(sources.is_empty());
            assert!(profile.timings.is_empty());
            assert_eq!(profile.rejected_sources, 2);
            assert!(!doc.resource_warnings.is_empty());
        }
    }

    #[test]
    fn css_and_scripts_use_one_actual_aggregate_ledger() {
        let css = " ".repeat(MAX_TOTAL);
        let (base, worker) = server(vec![("200 OK".into(), "text/css".into(), css)]);
        let html = "<link rel=stylesheet href=/full.css><script src=/must-not-fetch.js></script>";
        let mut doc = mg_sparkle::document::parse_with_scripting(html, &base, true);
        let resources = load_with_profile(&Session::new(), &mut doc, &base, || false);
        assert_eq!(resources.bytes, MAX_TOTAL);
        let (sources, profile) = prepare_script_sources(
            &Session::new(),
            &mut doc,
            html,
            &base,
            || false,
            &resources,
            SourceWireMode::Modern,
        );
        assert!(sources.is_empty());
        assert!(profile.timings.is_empty());
        assert_eq!(worker.join().unwrap(), ["/full.css"]);
        assert_eq!(profile.rejected_sources, 1);
    }

    #[test]
    fn duplicate_sources_are_admitted_before_retention_and_cache_holds_indexes() {
        let code = format!("/*{}*/", " ".repeat(MAX_EXTERNAL_SOURCE - 4));
        let (base, worker) = server(vec![(
            "200 OK".into(),
            "application/javascript".into(),
            code,
        )]);
        let html = "<script src=/same.js></script>".repeat(8);
        let mut doc = mg_sparkle::document::parse_with_scripting(&html, &base, true);
        let resources = load_with_profile(&Session::new(), &mut doc, &base, || false);
        let (sources, profile) = prepare_script_sources(
            &Session::new(),
            &mut doc,
            &html,
            &base,
            || false,
            &resources,
            SourceWireMode::Modern,
        );
        assert_eq!(sources.len(), 3);
        assert!(
            html.len()
                + sources
                    .iter()
                    .map(|source| source.source.len())
                    .sum::<usize>()
                <= MAX_SOURCE
        );
        assert_eq!(profile.bytes, 3 * MAX_EXTERNAL_SOURCE);
        assert_eq!(profile.rejected_sources, 5);
        assert_eq!(profile.timings.len(), 1);
        assert_eq!(worker.join().unwrap(), ["/same.js"]);
    }

    #[test]
    fn unsupported_attributes_and_non_javascript_mime_never_supply_code() {
        let html = "<script async src=/async.js></script><script integrity='sha256-bad' src=/integrity.js></script><script crossorigin=anonymous src=/cors.js></script><script src=/text.js></script><script src=/binary.js></script>";
        let (base, worker) = server(vec![
            (
                "200 OK",
                "text/plain\r\nX-Content-Type-Options: nosniff",
                "throw 'plain must not run'",
            ),
            (
                "200 OK",
                "application/octet-stream",
                "throw 'binary must not run'",
            ),
        ]);
        let mut doc = mg_sparkle::document::parse_with_scripting(html, &base, true);
        let resources = load_with_profile(&Session::new(), &mut doc, &base, || false);
        let (sources, profile) = prepare_script_sources(
            &Session::new(),
            &mut doc,
            html,
            &base,
            || false,
            &resources,
            SourceWireMode::Modern,
        );
        assert!(sources.is_empty());
        assert_eq!(profile.timings.len(), 2);
        assert_eq!(profile.rejected_sources, 5);
        assert_eq!(worker.join().unwrap(), ["/text.js", "/binary.js"]);
        assert_eq!(doc.resource_warnings.len(), 5);
    }

    #[test]
    fn script_warning_overflow_preserves_one_shared_cap_and_omission_count() {
        let html = "<script async src=/a.js></script><script async src=/b.js></script><script async src=/c.js></script>";
        // First exercise exactly 32 ordinary messages. Then exercise a prior
        // compacted phase with 31 messages and five already omitted diagnostics.
        for prior_omitted in [0, 5] {
            let retained = if prior_omitted == 0 {
                MAX_WARNINGS
            } else {
                MAX_WARNINGS - 1
            };
            let mut doc =
                mg_sparkle::document::parse_with_scripting(html, "https://example.test/", true);
            doc.resource_warnings = (0..retained)
                .map(|index| format!("Earlier resource diagnostic {index}"))
                .collect();
            if prior_omitted != 0 {
                doc.resource_warnings.push(warning_summary(prior_omitted));
            }
            let resources = ResourceLoadProfile {
                omitted_warnings: prior_omitted,
                deadline: Some(Instant::now() + RESOURCE_TIMEOUT),
                ..Default::default()
            };
            let (sources, profile) = prepare_script_sources(
                &Session::new(),
                &mut doc,
                html,
                "https://example.test/",
                || false,
                &resources,
                SourceWireMode::Modern,
            );
            assert!(sources.is_empty());
            assert!(profile.timings.is_empty());
            assert_eq!(doc.resource_warnings.len(), MAX_WARNINGS);
            assert_eq!(
                profile.rejected_sources, 3,
                "Warning truncation cannot erase typed broker failures"
            );
            let expected_omitted = retained + prior_omitted + 3 - (MAX_WARNINGS - 1);
            assert_eq!(
                doc.resource_warnings.last(),
                Some(&warning_summary(expected_omitted))
            );
            assert_eq!(
                doc.resource_warnings
                    .iter()
                    .filter(|warning| warning.contains("diagnostics omitted"))
                    .count(),
                1
            );
            assert!(
                doc.resource_warnings[..MAX_WARNINGS - 1]
                    .iter()
                    .all(|warning| warning.starts_with("Earlier resource diagnostic "))
            );
        }
    }

    #[test]
    fn script_document_admissible_enforces_source_url_and_wire_caps() {
        let ok_url = "https://news.example/home";
        assert!(script_document_admissible(ok_url, "<p>ok</p>"));
        assert!(script_document_admissible(ok_url, &"a".repeat(MAX_SOURCE)));
        assert!(!script_document_admissible(
            ok_url,
            &"a".repeat(MAX_SOURCE + 1)
        ));
        let oversize_url = format!(
            "https://news.example/{}",
            "u".repeat(MAX_CLASSIC_SOURCE_URL_BYTES)
        );
        assert!(!script_document_admissible(&oversize_url, "<p>ok</p>"));
        // Control characters JSON-escape 6x (`\u0001`), exceeding the 2 MiB
        // typed wire cap even while raw UTF-8 source stays within 1 MiB.
        assert!(!script_document_admissible(
            ok_url,
            &"\x01".repeat(MAX_SOURCE)
        ));
    }

    #[test]
    fn responsive_webp_standard_loader_charges_and_checks_image_bodies() {
        // The same two-pixel-square lossless image as real_site_compat.
        let webp: &[u8] = &[
            82, 73, 70, 70, 28, 0, 0, 0, 87, 69, 66, 80, 86, 80, 56, 76, 16, 0, 0, 0, 47, 1, 64, 0,
            0, 7, 80, 213, 40, 81, 255, 3, 17, 209, 255, 0,
        ];
        let (base, worker) = server_with_lengths(vec![
            ("200 OK", "image/webp", webp, None),
            ("200 OK", "application/binary", webp, None),
            ("200 OK", "application/octet-stream", webp, None),
            ("200 OK", "application/binary", b"plain", None),
            ("200 OK", "text/plain", webp, None),
        ]);
        let mut doc = parse(
            r#"<picture><source type="image/webp" srcset="/card.webp 1x"><img src="/fallback.jpg"></picture>
               <img src="/binary"><img src="/stream"><img src="/invalid"><img src="/text">"#,
            &base,
        );
        let profile = load_with_profile(&Session::new(), &mut doc, &base, || false);
        assert_eq!(
            worker.join().unwrap(),
            ["/card.webp", "/binary", "/stream", "/invalid", "/text"]
        );
        assert_eq!(profile.requests, 5);
        assert_eq!(profile.bytes, webp.len() * 4 + 5);
        assert_eq!(doc.resources.len(), 3);
        assert_eq!(doc.resource_warnings.len(), 2);
        for name in ["card.webp", "binary", "stream"] {
            let data = &doc.resources[&format!("{base}/{name}")];
            assert_eq!(data.content_type, "image/webp");
            assert_eq!(data.bytes, webp);
            let image =
                mg_sparkle::images::decode(&data.bytes, &data.content_type, None, None).unwrap();
            assert_eq!((image.width, image.height), (2, 2));
        }
    }

    #[test]
    fn responsive_picture_and_data_images_load_supported_candidates_without_data_network_io() {
        let (base, server) = server(vec![(
            "200 OK",
            "image/svg+xml",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><defs><linearGradient id="g"><stop offset="0%" stop-color="#f60"/><stop offset="100%" stop-color="#06f"/></linearGradient></defs><rect width="12" height="12" fill="url(#g)"/></svg>"##,
        )]);
        let inline_svg = r##"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='6' height='6'%3E%3Crect width='6' height='6' fill='#00aa55'/%3E%3C/svg%3E"##;
        let mut doc = parse(
            &format!(
                r#"<picture><source type="image/avif" srcset="/skip.avif 800w"><source srcset="/logo.svg 1x"><img src="/fallback.png"></picture><img src="{inline_svg}">"#
            ),
            &base,
        );
        load(&Session::new(), &mut doc, &base, || false);
        assert!(
            doc.resource_warnings.is_empty(),
            "{:?}",
            doc.resource_warnings
        );
        assert_eq!(doc.resources.len(), 2);
        assert!(doc.resources.contains_key(&format!("{base}/logo.svg")));
        assert!(doc.resources.contains_key(inline_svg));
        assert_eq!(server.join().unwrap(), ["/logo.svg"]);
    }

    #[test]
    fn css_import_rules_load_in_cascade_order_preserve_media_and_prevent_cycles() {
        let (base, server) = server(vec![
            (
                "200 OK",
                "text/css",
                "@import url('/theme.css');\n@import '/cycle.css' screen;\nbody { background: var(--bg); }\n",
            ),
            (
                "200 OK",
                "text/css",
                ":root { --bg: #112233; --fg: #eef; }\n",
            ),
            (
                "200 OK",
                "text/css",
                "@import url('/main.css');\np { color: var(--fg); }\n",
            ),
        ]);
        let mut doc = parse(
            r#"<link rel="stylesheet" href="/main.css"><p>Lobsters theme test</p>"#,
            &base,
        );
        load(&Session::new(), &mut doc, &base, || false);
        assert!(
            doc.resource_warnings.is_empty(),
            "{:?}",
            doc.resource_warnings
        );
        assert_eq!(doc.stylesheets.len(), 3);
        assert!(doc.stylesheets[0].css.contains("--bg: #112233"));
        assert_eq!(doc.stylesheets[1].media.as_str(), "screen");
        assert!(doc.stylesheets[1].css.contains("color: var(--fg)"));
        assert!(!doc.stylesheets[2].css.contains("@import"));
        assert!(doc.stylesheets[2].css.contains("background: var(--bg)"));
        assert_eq!(
            server.join().unwrap(),
            ["/main.css", "/theme.css", "/cycle.css"]
        );
        let mut diagnostics = mg_sparkle::style::StyleDiagnostics::default();
        mg_sparkle::style::compute_styles_with_diagnostics(
            &doc,
            &doc.stylesheets,
            (800.0, 600.0),
            &mut diagnostics,
        )
        .unwrap();
        assert!(
            diagnostics.entries.is_empty(),
            "blanked @import rules must not emit css-parse diagnostics: {:?}",
            diagnostics.entries
        );
    }

    #[test]
    fn es_module_scripts_prefetch_static_graph_skip_nomodule_and_warn_cross_origin() {
        let (base, server) = server(vec![
            (
                "200 OK",
                "text/javascript",
                "import { value } from './dep.js';\nimport 'pkg/mapped';\nwindow.total = value;\n",
            ),
            (
                "200 OK",
                "application/javascript",
                "export const value = 42;\n",
            ),
            ("200 OK", "text/javascript", "export const mapped = true;\n"),
        ]);
        let html = format!(
            r#"<script type="importmap">{{"imports":{{"pkg/mapped":"{base}/mapped.js"}}}}</script>
            <script nomodule src="/legacy-skip.js"></script>
            <script type="module" crossorigin="anonymous" src="/entry.js"></script>
            <script type="module" src="https://other.example/cross.js"></script>"#
        );
        let mut doc = mg_sparkle::document::parse_with_scripting(&html, &base, true);
        let resources = load_with_profile(&Session::new(), &mut doc, &base, || false);
        let (sources, profile) = prepare_script_sources(
            &Session::new(),
            &mut doc,
            &html,
            &base,
            || false,
            &resources,
            SourceWireMode::Modern,
        );
        assert_eq!(
            server.join().unwrap(),
            ["/entry.js", "/dep.js", "/mapped.js"]
        );
        let entry_node = doc
            .nodes
            .iter()
            .position(|n| n.tag == "script" && n.attr("src") == Some("/entry.js"))
            .expect("entry.js script node");
        assert_eq!(sources.len(), 3);
        assert_eq!(sources[0].node, entry_node);
        assert_eq!(
            sources[0]
                .provenance
                .as_ref()
                .map(|p| p.response_url.as_str()),
            Some(format!("{base}/entry.js").as_str())
        );
        assert_eq!(sources[1].node, usize::MAX);
        assert_eq!(
            sources[1]
                .provenance
                .as_ref()
                .map(|p| p.response_url.as_str()),
            Some(format!("{base}/dep.js").as_str())
        );
        assert_eq!(sources[2].node, usize::MAX);
        assert_eq!(
            sources[2]
                .provenance
                .as_ref()
                .map(|p| p.response_url.as_str()),
            Some(format!("{base}/mapped.js").as_str())
        );
        assert_eq!(profile.rejected_sources, 1);
        assert!(
            doc.resource_warnings.iter().any(|w| {
                w.contains("https://other.example/cross.js")
                    && w.to_ascii_lowercase().contains("cross-origin")
            }),
            "expected cross-origin module warning, got {:?}",
            doc.resource_warnings
        );
    }
}
