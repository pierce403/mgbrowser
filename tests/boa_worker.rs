//! Actual owned worker tests. The test harness itself remains unconfined.
//! These cases prove the named experimental profile, not hostile-web safety or
//! comprehensive cooperative parser/builtin/RegExp/GC resource accounting.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use mg_butane::modern::{CUMULATIVE_JOB_LIMIT, Report};
use mg_sparkle::js_browser::{Reply, Request};
use std::{
    io::{self, Read, Write},
    os::{fd::AsRawFd, unix::process::ExitStatusExt},
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

const PIPE_CAP: usize = 64 * 1024;
const FAILURE: &str = "Boa worker requested-allocation limit reached\n";

struct OwnedChild {
    child: Child,
    reaped: bool,
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if !self.reaped {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn nonblocking(fd: i32) {
    // SAFETY: the child pipe descriptor remains owned/open throughout this call.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    assert!(flags >= 0);
    assert_eq!(
        unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) },
        0
    );
}

fn drain(reader: &mut impl Read, bytes: &mut Vec<u8>) {
    let mut chunk = [0; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                assert!(
                    n <= PIPE_CAP.saturating_sub(bytes.len()),
                    "worker test output exceeded 64 KiB"
                );
                bytes.extend_from_slice(&chunk[..n]);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => panic!("read owned child pipe: {error}"),
        }
    }
}

// Called only on timeout while the parent still owns the unreaped child.
// Keep only counters. The comm field may itself contain spaces and ')'.
fn child_work(stat: &str) -> Option<String> {
    let (_, tail) = stat.rsplit_once(") ")?;
    // proc_pid_stat(5) fields 3 through 15. Ignore waited-for children.
    let fields: Vec<_> = tail.split_ascii_whitespace().take(13).collect();
    let [state, _, _, _, _, _, _, minor, _, major, _, user, system] = fields.as_slice() else {
        return None;
    };
    if state.len() != 1 || !state.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    let minor = minor.parse::<u64>().ok()?;
    let major = major.parse::<u64>().ok()?;
    let user = user.parse::<u64>().ok()?;
    let system = system.parse::<u64>().ok()?;
    Some(format!(
        "child {state}, CPU ticks {user} user {system} system, page faults {minor} minor {major} major"
    ))
}

fn timeout_progress(child: &Child) -> String {
    std::fs::read_to_string(format!("/proc/{}/stat", child.id()))
        .ok()
        .and_then(|stat| child_work(&stat))
        .unwrap_or_else(|| "child counters unavailable".into())
}

#[test]
fn timeout_counters_skip_child_name_and_descendant_totals() {
    let stat = "42 (a ) name) S 2 3 4 5 6 7 8 9 10 11 12 13 14 15\n";
    assert_eq!(
        child_work(stat).as_deref(),
        Some("child S, CPU ticks 12 user 13 system, page faults 8 minor 10 major")
    );
    for bad in [
        "",
        "42 (test) R 1",
        &stat.replace(" S ", " data "),
        &stat.replace(" 12 ", " ? "),
    ] {
        assert_eq!(child_work(bad), None);
    }
}

fn run(args: &[&str], input: &[u8]) -> (ExitStatus, String, String) {
    // Admission happens before spawn. The request fits below PIPE_BUF; output
    // is drained while waiting so a full pipe cannot masquerade as a CPU hang.
    assert!(input.len() < 4096);
    let mut owned = OwnedChild {
        child: Command::new(env!("CARGO_BIN_EXE_mgbrowser"))
            .args(args)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start owned Boa test worker"),
        reaped: false,
    };
    let mut stdin = owned.child.stdin.take().unwrap();
    let mut stdout = owned.child.stdout.take().unwrap();
    let mut stderr = owned.child.stderr.take().unwrap();
    nonblocking(stdout.as_raw_fd());
    nonblocking(stderr.as_raw_fd());
    stdin.write_all(input).expect("write tiny test request");
    drop(stdin);
    let start = Instant::now();
    let deadline = start + Duration::from_secs(3);
    let mut last_check = start;
    let mut longest_gap = Duration::ZERO;
    let mut checks = 0;
    let mut output = Vec::new();
    let mut errors = Vec::new();
    let status = loop {
        drain(&mut stdout, &mut output);
        drain(&mut stderr, &mut errors);
        if let Some(status) = owned.child.try_wait().unwrap() {
            owned.reaped = true;
            drain(&mut stdout, &mut output);
            drain(&mut stderr, &mut errors);
            break status;
        }
        let now = Instant::now();
        checks += 1;
        longest_gap = longest_gap.max(now.duration_since(last_check));
        last_check = now;
        assert!(
            now < deadline,
            "owned Boa worker exceeded test deadline after {:?}, {checks} checks, \
             longest gap {longest_gap:?}, {}, stdout {} bytes, stderr {} bytes",
            now.duration_since(start),
            timeout_progress(&owned.child),
            output.len(),
            errors.len(),
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    (
        status,
        String::from_utf8(output).unwrap(),
        String::from_utf8(errors).unwrap(),
    )
}

fn page(source: &str) -> (ExitStatus, String, String) {
    let request = Request {
        external_scripts: None,
        url: "https://example.test/boa-owned-fixture".into(),
        html: format!(
            "<!doctype html><title>Owned Boa fixture</title><p id=status>readable fallback</p><script>{source}</script>"
        ),
    };
    run(&["--script-worker"], &serde_json::to_vec(&request).unwrap())
}

fn reply(outcome: (ExitStatus, String, String)) -> Reply {
    let (status, stdout, stderr) = outcome;
    assert!(status.success(), "worker {status}: {stdout}\n{stderr}");
    assert!(stderr.is_empty(), "unexpected worker stderr: {stderr}");
    let reply: Reply = serde_json::from_str(&stdout).expect("actual worker reply");
    let report = reply.boa.as_ref().expect("Boa, not the original backend");
    report.validate().unwrap();
    assert!(
        reply.allocations.is_none(),
        "never relabel original logical-allocation accounting as Boa memory"
    );
    let memory = report
        .worker_memory
        .expect("actual worker requested-allocation report");
    assert!(memory.is_valid());
    assert!(memory.allocations > 0 && memory.outstanding_bytes > 0);
    reply
}

fn fatal(reply: &Reply) -> &Report {
    assert!(
        !reply.errors.is_empty(),
        "fatal rejection needs readable diagnostics"
    );
    assert!(
        reply.navigation.is_none(),
        "fatal execution must not navigate"
    );
    let report = reply.boa.as_ref().unwrap();
    assert!(
        report.fatal_reason.is_some(),
        "not a cooperative failure: {report:?}"
    );
    assert_eq!(report.pending_jobs, 0);
    assert!(reply.html.contains("readable fallback"));
    report
}

#[test]
fn modern_page_and_promise_dom_effects_have_real_worker_memory_evidence() {
    let reply = reply(page(
        "class Box { constructor(n) { this.n = n; } } const values = new Map([['answer', new Box(42)]]); Promise.resolve().then(() => { document.getElementById('status').textContent = 'Boa page answer ' + values.get('answer').n; });",
    ));
    assert!(reply.applied);
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    assert_eq!(reply.scripts_executed, 1);
    assert!(reply.html.contains("Boa page answer 42"));
    let report = reply.boa.unwrap();
    assert!(report.fatal_reason.is_none());
    // One-shot execution publishes Init, not unsolicited lifecycle pumps.
    assert_eq!(report.pending_jobs, 2);
    assert_eq!(report.jobs_admitted, 3);
    assert_eq!(report.jobs_executed, 1);
    println!(
        "BOA_WORKER_CALIBRATION {}",
        serde_json::to_string(&report).unwrap()
    );
}

// Frozen before parser-backed CSSOM: each call starts a fresh restricted child,
// with no parent Stylo initialization or new worker permission/profile.
fn cssom_worker_success(reply: &Reply, proof: &str) {
    assert!(reply.applied);
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    assert!(reply.navigation.is_none());
    assert_eq!(reply.scripts_executed, 1);
    assert!(reply.html.contains(proof));
    let report = reply.boa.as_ref().unwrap();
    assert!(report.fatal_reason.is_none());
    assert_eq!(report.source_admissions, 1);
    assert_eq!(
        (
            report.jobs_admitted,
            report.jobs_executed,
            report.pending_jobs
        ),
        (2, 0, 2)
    );
    let memory = report.worker_memory.unwrap();
    assert_eq!(memory.outstanding_limit_bytes, 32 * 1024 * 1024);
    assert_eq!(memory.cumulative_limit_bytes, 64 * 1024 * 1024);
    println!("BOA_CSSOM_FRESH {}", serde_json::to_string(report).unwrap());
}

#[test]
fn writing_mode_is_available_before_first_layout_in_fresh_workers() {
    // Each entry point can be the first Stylo user in the page process.
    for first in [
        "if (!CSS.supports('writing-mode','horizontal-tb')) throw 'declaration';",
        "if (!CSS.supports('(writing-mode: horizontal-tb)')) throw 'condition';",
        "s.writingMode='horizontal-tb'; if (s.writingMode!=='horizontal-tb') throw 'property';",
        "s.cssText='writing-mode:horizontal-tb'; if (s.cssText!=='writing-mode: horizontal-tb;') throw 'cssText';",
        "node.setAttribute('style','writing-mode:horizontal-tb'); if (s.cssText!=='writing-mode: horizontal-tb;') throw 'read cssText';",
    ] {
        let script = format!(
            r#"
            const node=document.getElementById('status'), s=node.style;
            {first}
            s.setProperty('writing-mode', 'horizontal-tb', 'important');
            s.writingMode='diagonal';
            if (s.getPropertyValue('writing-mode')!=='horizontal-tb' ||
                s.getPropertyPriority('writing-mode')!=='important' ||
                CSS.supports('writing-mode', 'diagonal')) throw 'invalid mutation';
            if (!CSS.supports('display', 'grid')) throw 'grid preference';
            node.textContent='fresh writing mode passed';
        "#
        );
        cssom_worker_success(&reply(page(&script)), "fresh writing mode passed");
    }
}

#[test]
fn writing_mode_feature_queries_keep_vertical_fallbacks() {
    let reply = reply(page(
        r#"
        if (CSS.supports('writing-mode', 'vertical-lr') ||
            CSS.supports('writing-mode: vertical-lr') ||
            CSS.supports('bad name', 'horizontal-tb') ||
            CSS.supports('WRITING-MODE', 'VERTICAL-RL') ||
            CSS.supports('(writing-mode:tb-rl)') ||
            CSS.supports('(display:flex) and (writing-mode: vertical-lr)')) throw 'vertical layout';
        if (!CSS.supports('writing-mode: horizontal-tb') ||
            !CSS.supports('not (writing-mode: vertical-rl)') ||
            !CSS.supports('(writing-mode:vertical-rl) or (writing-mode:horizontal-tb)') ||
            !CSS.supports('(--label: vertical-rl)')) throw 'fallback';
        document.getElementById('status').textContent='queries preserve fallback';
    "#,
    ));
    cssom_worker_success(&reply, "queries preserve fallback");
}

#[test]
fn cssom_first_declaration_parse_and_invalid_value_run_in_a_fresh_restricted_worker() {
    let reply = reply(page(
        r#"
        const node=document.getElementById('status'), style=node.style;
        style.width='12px'; style.width='not-a-width';
        if(style.getPropertyValue('width')!=='12px') throw 'invalid write replaced state';
        style.margin='2px 4px';
        if(style.marginLeft!=='4px') throw 'missing shorthand state';
        node.textContent='fresh CSSOM declarations passed';
    "#,
    ));
    cssom_worker_success(&reply, "fresh CSSOM declarations passed");
}

#[test]
fn cssom_nonstatic_custom_atoms_and_strings_run_in_a_fresh_restricted_worker() {
    let reply = reply(page(
        r#"
        const node=document.getElementById('status'), style=node.style;
        const name='--OwnedCase'+ 'x'.repeat(128);
        style.cssText=name+':"a;b:c";width:9px';
        if(style.getPropertyValue(name)!=='"a;b:c"') throw 'lost custom string';
        if(style.getPropertyValue(name.toLowerCase())!=='') throw 'custom name folded';
        style.cssText='';
        if(style.getPropertyValue(name)!=='') throw 'replacement retained old custom value';
        node.textContent='fresh CSSOM native atoms passed';
    "#,
    ));
    cssom_worker_success(&reply, "fresh CSSOM native atoms passed");
}

#[test]
fn cssom_url_values_need_no_new_service_in_a_fresh_restricted_worker() {
    let request = Request {
        external_scripts: None,
        url: "https://example.test/owned/page".into(),
        html: r#"<!doctype html><base id=base href="https://example.test/assets/sub/">
            <p id=status>readable fallback</p><script>
            const node=document.getElementById('status'), style=node.style;
            style.backgroundImage='url(../image.png)';
            if(!style.getPropertyValue('background-image').includes('../image.png')) throw 'missing specified URL';
            document.getElementById('base').href='https://example.test/other/sub/';
            style.backgroundImage='url(../../other.png)';
            if(!style.backgroundImage.includes('../../other.png')) throw 'later URL parse failed';
            node.textContent='fresh CSSOM URL parsing passed';
            </script>"#.into(),
    };
    let reply = reply(run(
        &["--script-worker"],
        &serde_json::to_vec(&request).unwrap(),
    ));
    cssom_worker_success(&reply, "fresh CSSOM URL parsing passed");
    // Specified spelling is checked here. The pure declaration controls inspect
    // Stylo's resolved URL separately; no new JS inspection or fetch API is added.
}

// Additive controls frozen before the declaration-method implementation. Each
// call uses the existing empty-environment child and actual allocation reports.
// These cases are not upstream WPT tests or parent-prewarmed parser evidence.
#[test]
fn cssom_methods_first_parse_priority_and_partial_removal_use_a_fresh_worker() {
    let reply = reply(page(
        r#"
        const node=document.getElementById('status'), style=node.style;
        if(typeof style.setProperty!=='function' ||
           typeof style.removeProperty!=='function' ||
           typeof style.getPropertyPriority!=='function') throw 'missing CSSOM editing methods';
        if(style.setProperty('width','12px','IMPORTANT')!==undefined) throw 'wrong set return';
        if(style.getPropertyValue('width')!=='12px' ||
           style.getPropertyPriority('width')!=='important') throw 'first important parse failed';
        const before=node.getAttribute('style');
        style.setProperty('width','blue','important');
        style.setProperty('width','99px',' invalid');
        if(node.getAttribute('style')!==before) throw 'invalid write mutated owner';
        style.setProperty('width','12px');
        if(style.getPropertyPriority('width')!=='') throw 'same-value importance replacement failed';
        style.setProperty('margin-top','2px','important');
        if(style.getPropertyValue('margin')!=='' ||
           style.getPropertyPriority('margin')!=='') throw 'partial shorthand was fabricated';
        if(style.removeProperty('margin')!=='' ||
           style.getPropertyValue('margin-top')!=='') throw 'partial shorthand removal failed';
        style.setProperty('width','','invalid priority');
        if(style.getPropertyValue('width')!=='') throw 'empty value did not remove first';
        node.textContent='fresh CSSOM editing methods passed';
    "#,
    ));
    cssom_worker_success(&reply, "fresh CSSOM editing methods passed");
}

#[test]
fn cssom_methods_nonstatic_custom_atoms_and_scalar_inputs_use_a_fresh_worker() {
    let reply = reply(page(
        r#"
        const node=document.getElementById('status'), style=node.style;
        const name='--OwnedCase'+'x'.repeat(64);
        style.setProperty(name,'"a;b:c"','IMPORTANT');
        if(style.getPropertyValue(name)!=='"a;b:c"' ||
           style.getPropertyPriority(name)!=='important') throw 'custom declaration lost';
        if(style.getPropertyValue(name.toLowerCase())!=='' ||
           style.getPropertyPriority(name.toLowerCase())!=='') throw 'custom name was folded';
        if(style.removeProperty(name)!=='"a;b:c"' ||
           style.getPropertyValue(name)!=='') throw 'custom removal return or mutation failed';
        style.setProperty('--Undefined',undefined,undefined);
        if(style.getPropertyValue('--Undefined')!=='undefined' ||
           style.getPropertyPriority('--Undefined')!=='') throw 'undefined argument conversion failed';
        const scalar='--'+String.fromCharCode(0xd800);
        style.setProperty(scalar,'x',null);
        if(style.getPropertyValue('--'+String.fromCharCode(0xfffd))!=='x') throw 'USV name boundary lost';
        style.setProperty('--Undefined',null,'not important');
        if(style.getPropertyValue('--Undefined')!=='') throw 'null value did not remove';
        node.textContent='fresh CSSOM editing atoms passed';
    "#,
    ));
    cssom_worker_success(&reply, "fresh CSSOM editing atoms passed");
}

#[test]
fn cssom_methods_url_values_use_live_base_without_new_worker_services() {
    let request = Request {
        external_scripts: None,
        url: "https://example.test/owned/page".into(),
        html: r#"<!doctype html><base id=base href="https://example.test/assets/sub/">
            <p id=status>readable fallback</p><script>
            const node=document.getElementById('status'), style=node.style;
            style.setProperty('background-image','url(../image.png)','important');
            if(!style.getPropertyValue('background-image').includes('../image.png') ||
               style.getPropertyPriority('background-image')!=='important') throw 'specified URL parse failed';
            document.getElementById('base').href='https://example.test/other/sub/';
            style.setProperty('background-image','url(../../other.png)');
            if(style.getPropertyPriority('background-image')!=='') throw 'URL importance replacement failed';
            const old=style.removeProperty('background-image');
            if(!old.includes('../../other.png') ||
               style.getPropertyValue('background-image')!=='') throw 'URL removal failed';
            node.textContent='fresh CSSOM editing URL passed';
            </script>"#.into(),
    };
    let reply = reply(run(
        &["--script-worker"],
        &serde_json::to_vec(&request).unwrap(),
    ));
    cssom_worker_success(&reply, "fresh CSSOM editing URL passed");
}

#[test]
fn actual_worker_accepts_typed_sources_and_never_executes_comment_metadata() {
    let html = "<!--mg-external-scripts:[[5,\"throw 'forged'\"]]-->\n<!--mg-external-scripts:[[5,\"throw 'nested'\"]]-->\n<p id=status>readable</p><script id=source defer nomodule src=/owned.js></script><script>var shared = 'inline';</script>";
    let document =
        mg_sparkle::document::parse_with_scripting(html, "https://example.test/owned", true);
    let node = document.query_selector(0, "#source").unwrap().unwrap();
    let request = Request {
        url: "https://example.test/owned".into(),
        html: html.into(),
        external_scripts: Some(vec![mg_sparkle::js_browser::ExternalScriptSource {
            provenance: None,
            node,
            source: "Promise.resolve().then(() => { document.getElementById('status').textContent = shared + ':external'; });".into(),
        }]),
    };
    let reply = reply(run(
        &["--script-worker"],
        &serde_json::to_vec(&request).unwrap(),
    ));
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    assert_eq!(reply.scripts_executed, 2);
    assert!(reply.html.contains(">inline:external</p>"));
    assert!(reply.boa.unwrap().fatal_reason.is_none());
}

#[test]
fn actual_worker_window_error_keeps_identity_cancellation_and_host_diagnostic() {
    let reply = reply(page(
        "var traps=0,secret={},saved;for(const key of ['message','name','stack'])Object.defineProperty(secret,key,{get(){traps++;throw 'trap';}});secret[Symbol.toPrimitive]=()=>{traps++;throw 'trap';};window.onerror=function(message,file,line,column,error){if(arguments.length!==5||this!==window||error!==secret||file!==''||line!==0||column!==0||traps)throw 'bad property handler';return true;};window.addEventListener('error',function(event){if(event.error!==secret||event.target!==window||event.currentTarget!==window||event.eventPhase!==2||event.bubbles||!event.cancelable||!event.defaultPrevented||traps)throw 'bad native event';saved=event;});window.onload=()=>{if(saved.currentTarget!==null||saved.eventPhase!==0||saved.error!==secret||traps)throw 'bad escaped event';document.getElementById('status').textContent='owned error identity';};throw secret;",
    ));
    assert!(reply.applied);
    // The same escaped-event identity proof is checked after genuine queued
    // load by the retained-worker companion, not invented inside one-shot Init.
    assert!(!reply.html.contains(">owned error identity</p>"));
    assert_eq!(reply.errors.len(), 1, "{:?}", reply.errors);
    assert!(reply.errors[0].contains("JavaScript threw a value (not coerced by the host)"));
    let report = reply.boa.unwrap();
    assert!(report.fatal_reason.is_none());
    assert_eq!(report.pending_jobs, 2);
    assert_eq!(report.jobs_admitted, 2);
    assert_eq!(report.jobs_executed, 0);
}

#[test]
fn actual_worker_precomputes_external_error_floor_before_earlier_inline_throw() {
    use mg_sparkle::js_browser::{
        ClassicErrorVisibility, ClassicSourceProvenance, ExternalScriptSource,
    };
    for visibility in [
        None,
        Some(ClassicErrorVisibility::Muted),
        Some(ClassicErrorVisibility::SameOrigin),
    ] {
        let local = visibility == Some(ClassicErrorVisibility::SameOrigin);
        let html = "<p id=status>readable fallback</p><script>var secret={};window.onerror=function(message,file,line,column,error){document.getElementById('status').textContent=(error===secret?'local':(error===null&&message==='Script error.'?'muted':'bad'))+':'+file+':'+line+':'+column;return true;};throw secret;</script><script id=external defer src=/owned.js></script>";
        let document =
            mg_sparkle::document::parse_with_scripting(html, "https://example.test/owned", true);
        let request = Request {
            url: "https://example.test/owned".into(),
            html: html.into(),
            external_scripts: Some(vec![ExternalScriptSource {
                node: document.query_selector(0, "#external").unwrap().unwrap(),
                source: "var later=true;".into(),
                provenance: visibility.map(|error_visibility| ClassicSourceProvenance {
                    response_url: if local {
                        "https://example.test/owned.js"
                    } else {
                        "https://foreign.test/owned.js"
                    }
                    .into(),
                    error_visibility,
                }),
            }]),
        };
        let reply = reply(run(
            &["--script-worker"],
            &serde_json::to_vec(&request).unwrap(),
        ));
        assert!(
            reply.html.contains(if local {
                ">local::0:0</p>"
            } else {
                ">muted::0:0</p>"
            }),
            "{:?}",
            reply.errors
        );
        assert_eq!(reply.errors.len(), 1);
        // A throwing inline source is diagnosed, not counted as completed.
        assert_eq!(reply.scripts_executed, 1);
        assert!(reply.boa.unwrap().fatal_reason.is_none());
    }
}

#[test]
fn actual_worker_dynamic_floor_is_sticky_but_fatal_limits_never_call_error_handlers() {
    for dynamic in [
        "eval('1')",
        "eval('var =')",
        "Function('return 1')",
        "Function('var =')",
    ] {
        let reply = reply(page(&format!(
            "var secret={{}};window.onerror=(message,file,line,column,error)=>{{if(message!=='Script error.'||error!==null)throw 'exposed';document.getElementById('status').textContent='dynamic muted';return true;}};try{{{dynamic};}}catch(ignored){{}}throw secret;"
        )));
        assert!(
            reply.html.contains(">dynamic muted</p>"),
            "{dynamic}: {:?}",
            reply.errors
        );
        assert_eq!(reply.errors.len(), 1);
        assert!(reply.boa.unwrap().fatal_reason.is_none());
    }
    let reply = reply(page(
        "window.onerror=()=>{document.getElementById('status').textContent='reporter ran';return true;};while(true){}",
    ));
    fatal(&reply);
    assert!(!reply.html.contains(">reporter ran</p>"));
}

#[test]
fn actual_worker_rejects_contradictory_provenance_before_any_javascript() {
    let html = "<p id=status>readable fallback</p><script>document.getElementById('status').textContent='MUST_NOT_RUN';</script><script id=external src=/owned.js></script>";
    let parsed =
        mg_sparkle::document::parse_with_scripting(html, "https://example.test/owned", true);
    let request = serde_json::json!({
        "url":"https://example.test/owned", "html":html, "external_scripts":[{
            "node":parsed.query_selector(0, "#external").unwrap().unwrap(),
            "source":"throw 'MUST_NOT_RUN'", "provenance":{
                "response_url":"https://foreign.test/script.js", "error_visibility":"same-origin"
            }
        }]
    });
    let (status, stdout, stderr) =
        run(&["--script-worker"], &serde_json::to_vec(&request).unwrap());
    assert!(status.success(), "{status}: {stdout}\n{stderr}");
    assert!(stderr.is_empty());
    let rejected: Reply = serde_json::from_str(&stdout).unwrap();
    assert!(!rejected.applied);
    assert!(rejected.boa.is_none(), "rejected before engine creation");
    assert_eq!(rejected.scripts_executed, 0);
    assert!(rejected.navigation.is_none());
    assert_eq!(rejected.html, html);
    assert_eq!(rejected.errors.len(), 1);
    assert!(rejected.errors[0].contains("contradictory classic source provenance"));
}

#[test]
fn frozen_modern_and_retained_event_startups_fit_the_worker_profile() {
    for (name, html, scripts) in [
        ("script-boa", include_str!("fixtures/script/boa.html"), 2),
        (
            "script-events",
            include_str!("fixtures/script/events.html"),
            1,
        ),
    ] {
        let request = Request {
            external_scripts: None,
            url: format!("https://example.test/{name}"),
            html: html.into(),
        };
        let reply = reply(run(
            &["--script-worker"],
            &serde_json::to_vec(&request).unwrap(),
        ));
        assert!(reply.applied, "{name}: {:?}", reply.errors);
        assert!(reply.errors.is_empty(), "{name}: {:?}", reply.errors);
        assert_eq!(reply.scripts_executed, scripts);
        let report = reply.boa.unwrap();
        assert!(report.fatal_reason.is_none());
        // This endpoint returns Init only; the retained-session gate proves
        // the separately parent-pumped DCL/load completion.
        assert_eq!(report.pending_jobs, 2);
        if name == "script-boa" {
            assert!(reply.html.contains("Boa JavaScript page ready"));
            assert!(reply.html.contains("Boa Promise checkpoint: 42"));
        }
        println!(
            "BOA_WORKER_CALIBRATION {name} {}",
            serde_json::to_string(&report).unwrap()
        );
    }
}

#[test]
fn actual_worker_opcode_failure_is_uncatchable_and_preserves_readable_page() {
    let reply = reply(page(
        "try { for (;;) {} } catch (e) { document.getElementById('status').textContent = 'caught unexpectedly'; } location.href = '/must-not-navigate';",
    ));
    let report = fatal(&reply);
    assert_eq!(report.opcodes_remaining, 0);
    assert!(!reply.html.contains(">caught unexpectedly<"));
}

#[test]
fn actual_worker_endless_promise_chain_is_cooperatively_terminated() {
    let reply = reply(page(
        "function again() { Promise.resolve().then(again); } again();",
    ));
    let report = fatal(&reply);
    assert_eq!(report.jobs_admitted, CUMULATIVE_JOB_LIMIT);
    assert!(report.opcodes_remaining > 0);
    assert!(report.fatal_reason.as_ref().unwrap().contains("job"));
}

#[test]
fn actual_worker_dynamic_source_admission_is_fatal() {
    let reply = reply(page(
        "try { new Function(' '.repeat(524289))(); } catch (e) { document.getElementById('status').textContent = 'caught unexpectedly'; }",
    ));
    assert!(
        fatal(&reply)
            .fatal_reason
            .as_ref()
            .unwrap()
            .contains("source")
    );
}

#[test]
fn native_string_allocation_is_stopped_by_worker_admission_not_gc_threshold() {
    let (status, stdout, stderr) = page(
        "const oversized = 'x'.repeat(40 * 1024 * 1024); document.getElementById('status').textContent = 'must not publish';",
    );
    assert_eq!(
        status.code(),
        Some(75),
        "worker {status}: {stdout}\n{stderr}"
    );
    assert!(stdout.is_empty());
    assert_eq!(stderr, FAILURE);
}

#[test]
fn adversarial_regex_is_contained_without_claiming_cooperative_regex_metering() {
    let (status, stdout, stderr) = page(
        "const value = 'a'.repeat(48) + '!'; /^(a+)+\\1$/.test(value); document.getElementById('status').textContent = 'must not finish';",
    );
    // RegExp native work has no cooperative counter in the pinned engine. The
    // unchanged one-CPU-second kernel limit is the explicit final boundary.
    assert!(
        matches!(status.signal(), Some(libc::SIGKILL | libc::SIGXCPU)),
        "worker {status}: {stdout}\n{stderr}"
    );
    assert!(stdout.is_empty(), "no partially accepted DOM response");
}

#[test]
fn allocator_owned_process_live_and_cumulative_limits_are_fatal() {
    for probe in ["allocation-live", "allocation-cumulative"] {
        let (status, stdout, stderr) = run(&["--script-worker", &format!("--probe={probe}")], b"");
        assert_eq!(
            status.code(),
            Some(75),
            "{probe}: {status}: {stdout}\n{stderr}"
        );
        assert!(stdout.is_empty());
        assert_eq!(stderr, FAILURE);
    }
}

#[test]
fn allocator_owned_process_alignment_realloc_and_peak_accounting() {
    let (status, stdout, stderr) = run(&["--script-worker", "--probe=allocation-alignment"], b"");
    assert!(status.success(), "{status}: {stdout}\n{stderr}");
    assert!(stderr.is_empty());
    // The probe asserts exact byte preservation, live balance and cumulative
    // monotonicity in the restricted process before emitting this sentinel.
    assert_eq!(stdout.trim(), "allocation-alignment:passed");
}
