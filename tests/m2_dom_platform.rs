//! Milestone 2 DOM, CSS3 Selectors, Events, Interactive Forms, Geometry, and Web Platform APIs.
use mg_sparkle::{
    document::{self, Document, Item},
    js_browser::{Request, boa::BoaPageRealm},
    page_session::{
        InputKind, RealmState, SessionInput, SessionReply, TaskPump,
        platform::{PlatformCommand, PlatformInit, ViewportState},
    },
};

const PAGE_URL: &str = "http://127.0.0.1:7878/app/index.html";

fn start_with_seed(
    html: &str,
    platform: PlatformInit,
    seed: [u8; 32],
) -> (BoaPageRealm, SessionReply) {
    let (realm, reply) = BoaPageRealm::start_with_platform(
        Request {
            external_scripts: None,
            url: PAGE_URL.into(),
            html: html.into(),
        },
        mg_sparkle::page_session::observer::ObserverInit::Disabled,
        platform,
        seed,
    );
    assert_eq!(
        reply.state,
        RealmState::Ready,
        "init errors: {:?}",
        reply.errors
    );
    assert!(reply.errors.is_empty(), "init errors: {:?}", reply.errors);
    (realm.expect("live BoaPageRealm"), reply)
}

fn start(html: &str) -> (BoaPageRealm, SessionReply) {
    start_with_seed(html, PlatformInit::default(), [0x42; 32])
}

fn drain_zero_delay_tasks(realm: &mut BoaPageRealm, mut reply: SessionReply) -> SessionReply {
    for _ in 0..16 {
        let Some(wake) = reply.task_wake.as_ref().filter(|w| w.delay_ms == 0) else {
            break;
        };
        reply = realm.pump_tasks(TaskPump {
            wake_token: wake.token,
        });
        assert_eq!(
            reply.state,
            RealmState::Ready,
            "task errors: {:?}",
            reply.errors
        );
        assert!(reply.errors.is_empty(), "task errors: {:?}", reply.errors);
    }
    reply
}

fn project(reply: &SessionReply) -> Document {
    document::project_nodes(
        reply.snapshot.as_ref().expect("snapshot").nodes.clone(),
        PAGE_URL,
    )
    .expect("valid projected document")
}

fn node(reply: &SessionReply, selector: &str) -> usize {
    project(reply)
        .query_selector(0, selector)
        .unwrap()
        .unwrap_or_else(|| panic!("missing selector {selector}"))
}

fn text_of(reply: &SessionReply, selector: &str) -> String {
    let doc = project(reply);
    let root = doc
        .query_selector(0, selector)
        .unwrap()
        .unwrap_or_else(|| panic!("missing selector {selector}"));
    let mut stack = vec![root];
    let mut out = String::new();
    while let Some(id) = stack.pop() {
        if doc.nodes[id].tag == "#text" {
            out.push_str(&doc.nodes[id].text);
        }
        stack.extend(doc.nodes[id].children.iter().rev().copied());
    }
    out
}

fn click(realm: &mut BoaPageRealm, target: usize) -> SessionReply {
    let r = realm.dispatch(SessionInput {
        kind: InputKind::Click { target },
        edits: vec![],
    });
    assert_eq!(r.state, RealmState::Ready, "click errors: {:?}", r.errors);
    assert!(r.errors.is_empty(), "click errors: {:?}", r.errors);
    r
}

#[test]
fn standalone_and_form_rich_controls_projection_and_activation() {
    let html = r#"<!doctype html>
    <html><body>
      <input id="solo-text" value="standalone">
      <input id="solo-chk" type="checkbox">
      <select id="solo-sel">
        <optgroup label="Group A">
          <option value="a1">One</option>
          <option value="a2" selected>Two</option>
        </optgroup>
        <option value="b1" disabled>Disabled</option>
      </select>
      <textarea id="solo-ta">line1</textarea>
      <button id="solo-btn" type="button">Action</button>

      <form id="f" action="/submit">
        <label id="lbl-c1" for="c1">Accept</label>
        <input id="c1" type="checkbox" name="accept" value="yes">
        <input id="c-block" type="checkbox" name="blocked" checked>
        <input id="r1" type="radio" name="plan" value="free" checked>
        <input id="r2" type="radio" name="plan" value="pro">
        <input id="txt" name="note" value="initial">
        <button id="rst" type="reset">Reset</button>
      </form>
      <p id="out"></p>
      <script>
        const log = [];
        const f = document.getElementById('f');
        const c1 = document.getElementById('c1');
        const cBlock = document.getElementById('c-block');
        const r1 = document.getElementById('r1');
        const r2 = document.getElementById('r2');
        const sel = document.getElementById('solo-sel');
        const txt = document.getElementById('txt');

        c1.addEventListener('click', () => log.push('c1-click:' + c1.checked));
        c1.addEventListener('input', () => log.push('c1-input:' + c1.checked));
        c1.addEventListener('change', () => log.push('c1-change:' + c1.checked));

        cBlock.addEventListener('click', (e) => {
          log.push('cb-during:' + cBlock.checked);
          e.preventDefault();
        });
        cBlock.addEventListener('change', () => log.push('cb-change-MUST-NOT-FIRE'));

        r2.addEventListener('change', () => log.push('r2-change:' + r1.checked + ',' + r2.checked));
        sel.addEventListener('input', () => log.push('sel-input:' + sel.value + ':' + sel.selectedIndex));
        sel.addEventListener('change', () => log.push('sel-change:' + sel.value));

        document.getElementById('solo-btn').addEventListener('click', () => {
          txt.value = 'dirty';
          const els = f.elements.length;
          f.reset();
          log.push('after-reset:' + txt.value + ':c1=' + c1.checked + ':r1=' + r1.checked + ':r2=' + r2.checked + ':els=' + els);
        });

        function render() {
          document.getElementById('out').textContent = log.join('|');
        }
        window.addEventListener('click', render);
        window.addEventListener('change', render);
      </script>
    </body></html>"#;

    let (mut realm, init) = start(html);
    let init = drain_zero_delay_tasks(&mut realm, init);
    let doc = project(&init);
    // Verify standalone controls outside <form> are projected into Document.items!
    assert!(
        doc.items
            .iter()
            .any(|it| matches!(it, Item::Input { form: None, value, .. } if value == "standalone"))
    );
    assert!(
        doc.items
            .iter()
            .any(|it| matches!(it, Item::Toggle { form: None, .. }))
    );
    assert!(doc.items.iter().any(|it| matches!(
        it,
        Item::Select {
            form: None,
            selected: Some(1),
            ..
        }
    )));
    assert!(
        doc.items
            .iter()
            .any(|it| matches!(it, Item::Button { form: None, .. }))
    );

    // 1. Click <label for="c1"> -> forwards activation to #c1!
    let lbl = node(&init, "#lbl-c1");
    let r = click(&mut realm, lbl);
    assert_eq!(
        text_of(&r, "#out"),
        "c1-click:true|c1-input:true|c1-change:true"
    );

    // 2. Click #c-block -> pre-activation flips to false during click, preventDefault reverts to true!
    let c_block = node(&r, "#c-block");
    let r = click(&mut realm, c_block);
    let doc = project(&r);
    assert!(
        doc.nodes[c_block].has("checked"),
        "preventDefault must revert checkbox state"
    );
    assert!(text_of(&r, "#out").ends_with("cb-during:false"));

    // 3. Click radio #r2 -> unchecks #r1 and checks #r2!
    let r2 = node(&r, "#r2");
    let r = click(&mut realm, r2);
    assert!(text_of(&r, "#out").contains("r2-change:false,true"));

    // 4. PlatformCommand::SelectOption on #solo-sel -> selects index 0 ("a1") and fires input + change!
    let sel = node(&r, "#solo-sel");
    let r = realm.platform_command(PlatformCommand::SelectOption {
        select_node: sel,
        selected_index: 0,
    });
    assert_eq!(r.state, RealmState::Ready, "{:?}", r.errors);
    assert!(text_of(&r, "#out").contains("sel-input:a1:0|sel-change:a1"));

    // 5. Click #solo-btn -> modifies txt.value, checks f.elements.length, calls f.reset()!
    let btn = node(&r, "#solo-btn");
    let r = click(&mut realm, btn);
    assert!(
        text_of(&r, "#out").contains("after-reset:initial:c1=false:r1=true:r2=false:els=6"),
        "got: {}",
        text_of(&r, "#out")
    );
}

#[test]
fn details_summary_dialog_and_arbitrary_div_onclick() {
    let html = r#"<!doctype html>
    <html><body>
      <details id="det"><summary id="sum">More</summary><p>Secret</p></details>
      <dialog id="dlg"><p>Modal</p></dialog>
      <div id="card" onclick="window.__cardClicked = (window.__cardClicked || 0) + 1">Card</div>
      <button id="run" type="button">Run</button>
      <p id="out"></p>
      <script>
        const det = document.getElementById('det');
        const dlg = document.getElementById('dlg');
        const events = [];
        det.addEventListener('toggle', () => events.push('toggle:' + det.open));
        dlg.addEventListener('close', () => events.push('dlg-close:' + dlg.returnValue + ':' + dlg.open));
        document.getElementById('card').addEventListener('click', () => {
          document.getElementById('out').textContent = 'card:' + window.__cardClicked;
        });
        document.getElementById('run').addEventListener('click', () => {
          dlg.showModal();
          const wasOpen = dlg.open;
          let dupErr = '';
          try { dlg.showModal(); } catch (e) { dupErr = e.name; }
          dlg.close('confirmed');
          document.getElementById('out').textContent =
            [wasOpen, dupErr, dlg.returnValue, events.join(',')].join('|');
        });
      </script>
    </body></html>"#;

    let (mut realm, init) = start(html);
    let init = drain_zero_delay_tasks(&mut realm, init);

    // Click arbitrary <div id="card">
    let card = node(&init, "#card");
    let r = click(&mut realm, card);
    assert_eq!(text_of(&r, "#out"), "card:1");

    // Click <summary> -> opens <details> and queues async toggle task!
    let sum = node(&r, "#sum");
    let r = click(&mut realm, sum);
    let det = node(&r, "#det");
    assert!(project(&r).nodes[det].has("open"));
    let r = drain_zero_delay_tasks(&mut realm, r);

    // Click #run -> exercises dialog.showModal(), InvalidStateError on duplicate showModal, dialog.close('confirmed')!
    let run = node(&r, "#run");
    let r = click(&mut realm, run);
    let r = drain_zero_delay_tasks(&mut realm, r);
    assert_eq!(
        text_of(&r, "#out"),
        "true|InvalidStateError|confirmed|toggle:true,dlg-close:confirmed:false"
    );
}

#[test]
fn stylo_selectors_dom_manipulation_template_domparser_and_css() {
    let html = r#"<!doctype html>
    <html><body>
      <div id="heroBanner" class="box primary" data-role="nav-main">
        <ul id="list"><li class="item">A</li><li class="item active">B</li><li class="item">C</li></ul>
      </div>
      <template id="tpl"><span class="badge">NEW</span></template>
      <div id="mount"></div>
      <p id="out"></p>
      <script>
        const checks = [];
        // 1. Complex CSS3 selectors via Stylo
        const second = document.querySelector('#list > li.item:nth-child(2):not(.disabled)');
        const afterActive = document.querySelector('li.active + li');
        const allNotActive = document.querySelectorAll('#list li:not(.active)');
        checks.push('sel:' + second.textContent + ',' + afterActive.textContent + ',' + allNotActive.length);
        checks.push('match:' + second.matches('[data-role="nav-main"] .active') + ',' + second.closest('[data-role^="nav"]').id);

        // 2. WindowProperties named access
        checks.push('winprop:' + (window.heroBanner === document.getElementById('heroBanner')));

        // 3. DocumentFragment, cloneNode, prepend/append/before/after/replaceWith/replaceChildren
        const mount = document.getElementById('mount');
        const frag = document.createDocumentFragment();
        const p1 = document.createElement('b'); p1.textContent = '1';
        const p2 = document.createElement('i'); p2.textContent = '2';
        frag.append(p1, p2);
        mount.appendChild(frag);
        p1.before('0');
        p2.after('3');
        const clone = mount.cloneNode(true);
        checks.push('tree:' + mount.textContent + ':clone=' + clone.textContent + ':contains=' + mount.contains(p2));

        // 4. outerHTML & insertAdjacentHTML
        p2.outerHTML = '<u>TWO</u>';
        mount.insertAdjacentHTML('beforeend', '<em>!</em>');
        checks.push('html:' + mount.innerHTML);

        // 5. <template>.content & DOMParser & CSS.supports / CSS.escape
        const tpl = document.getElementById('tpl');
        const tplClone = tpl.content.cloneNode(true);
        mount.prepend(tplClone);
        const parsed = new DOMParser().parseFromString('<section><h2 id="p-h">Title</h2></section>', 'text/html');
        checks.push('parsed:' + parsed.querySelector('#p-h').textContent + ':badge=' + mount.querySelector('.badge').textContent);
        checks.push('css:' + CSS.supports('display', 'flex') + ',' + CSS.supports('display: not-a-display-value') + ',' + CSS.escape('a.b'));

        document.getElementById('out').textContent = checks.join(' | ');
      </script>
    </body></html>"#;

    let (mut realm, init) = start(html);
    let r = drain_zero_delay_tasks(&mut realm, init);
    assert_eq!(
        text_of(&r, "#out"),
        "sel:B,C,2 | match:true,heroBanner | winprop:true | tree:0123:clone:0123:contains=true | html:0<b>1</b><u>TWO</u>3<em>!</em> | parsed:Title:badge=NEW | css:true,false,a\\.b"
            .replace("clone:0123", "clone=0123")
    );
}

#[test]
fn modern_events_capture_once_passive_abort_signal_and_constructors() {
    let html = r#"<!doctype html>
    <html><body>
      <div id="outer"><button id="inner" type="button">Hit</button></div>
      <input id="inp">
      <p id="out"></p>
      <script>
        const seq = [];
        const outer = document.getElementById('outer');
        const inner = document.getElementById('inner');
        const ac = new AbortController();

        outer.addEventListener('ping', (e) => seq.push('cap:' + e.eventPhase + ':' + e.detail.v), { capture: true });
        inner.addEventListener('ping', (e) => seq.push('once:' + e.detail.v), { once: true });
        inner.addEventListener('ping', (e) => { e.preventDefault(); seq.push('passive:' + e.defaultPrevented); }, { passive: true });
        outer.addEventListener('ping', () => seq.push('aborted-MUST-NOT-RUN'), { signal: ac.signal });
        let abortFired = false;
        ac.signal.addEventListener('abort', () => { abortFired = true; });
        ac.abort('stop');

        const ev1 = new CustomEvent('ping', { bubbles: true, cancelable: true, detail: { v: 7 } });
        const r1 = inner.dispatchEvent(ev1);
        const ev2 = new CustomEvent('ping', { bubbles: true, cancelable: true, detail: { v: 8 } });
        const r2 = inner.dispatchEvent(ev2);

        const mev = new MouseEvent('mousedown', { clientX: 42, clientY: 99, button: 1, ctrlKey: true });
        const kev = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', shiftKey: true });
        const inp = document.getElementById('inp');
        let focused = false;
        inp.addEventListener('focus', () => { focused = (document.activeElement === inp); });
        inp.focus();
        const wasActive = document.activeElement === inp;
        inp.blur();
        const afterBlur = document.activeElement === document.body;

        document.getElementById('out').textContent = [
          abortFired, r1, r2, seq.join(','),
          mev.clientX + ':' + mev.button + ':' + mev.ctrlKey,
          kev.key + ':' + kev.shiftKey,
          focused + ':' + wasActive + ':' + afterBlur
        ].join(' | ');
      </script>
    </body></html>"#;

    let (mut realm, init) = start(html);
    let r = drain_zero_delay_tasks(&mut realm, init);
    assert_eq!(
        text_of(&r, "#out"),
        "true | true | true | cap:1:7,once:7,passive:false,cap:1:8,passive:false | 42:1:true | Enter:true | true:true:true"
    );
}

#[test]
fn writing_mode_computed_style_tracks_inheritance_and_cascade() {
    let (_, reply) = start(
        r#"<!doctype html><style>#parent { writing-mode: vertical-lr }</style>
        <div id="parent"><div id="child"></div></div><p id="out"></p>
        <script>
        const child = document.getElementById('child');
        const style = getComputedStyle(child);
        const modes = [style.writingMode, style.getPropertyValue('writing-mode')];
        child.style.writingMode = 'horizontal-tb';
        modes.push(style.writingMode);
        child.style.removeProperty('writing-mode');
        document.getElementById('parent').style.writingMode = 'vertical-rl';
        modes.push(style.writingMode);
        document.getElementById('out').textContent = modes.join(' ');
        </script>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "vertical-lr vertical-lr horizontal-tb vertical-rl"
    );
}

#[test]
fn web_platform_apis_geometry_computed_style_and_timers() {
    let html = r#"<!doctype html>
    <html><head><style>
      body { margin: 0; }
      #box { width: 240px; height: 60px; padding: 10px; border: 2px solid rgb(255, 0, 0); }
    </style></head><body>
      <div id="box">Geometry</div>
      <p id="out"></p>
      <script>
        const u = new URL('../search?a=1&b=two#top', 'https://example.org/dir/page.html');
        u.searchParams.append('c', '3');
        const bytes = new TextEncoder().encode('café');
        const decoded = new TextDecoder().decode(bytes);
        const b64 = btoa('hello!');
        const unb64 = atob(b64);

        const rand = new Uint8Array(16);
        crypto.getRandomValues(rand);
        const nonZero = rand.some((x) => x !== 0);
        const uuid = crypto.randomUUID();
        const uuidOk = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(uuid);

        const orig = { a: [1, 2], m: new Map([['k', 9]]), s: new Set(['x']) };
        orig.self = orig;
        const cloned = structuredClone(orig);
        const cloneOk = cloned !== orig && cloned.self === cloned && cloned.m.get('k') === 9 && cloned.s.has('x');

        const mqMatch = window.matchMedia('(min-width: 800px)').matches;
        const mqMiss = window.matchMedia('(max-width: 400px)').matches;

        const box = document.getElementById('box');
        const cs = getComputedStyle(box);
        const rect = box.getBoundingClientRect();
        const geomOk = rect.width === 264 && rect.height === 84 && box.offsetWidth === 264 && box.clientWidth === 260;

        performance.mark('m1');
        const order = [];
        queueMicrotask(() => order.push('micro'));
        let ticks = 0;
        const iv = setInterval(() => {
          ticks++;
          order.push('iv' + ticks);
          if (ticks === 2) {
            clearInterval(iv);
            requestAnimationFrame((ts) => {
              order.push('raf:' + (typeof ts === 'number'));
              document.getElementById('out').textContent = [
                u.href, bytes.length + ':' + decoded, b64 + ':' + unb64,
                nonZero + ':' + uuidOk, cloneOk, mqMatch + ':' + mqMiss,
                cs.getPropertyValue('border-top-width') + ':' + geomOk,
                order.join(',')
              ].join(' | ');
            });
          }
        }, 0);
      </script>
    </body></html>"#;

    let mut init_platform = PlatformInit::default();
    init_platform.viewport = ViewportState {
        inner_width: 1024,
        inner_height: 768,
        scroll_x: 0.0,
        scroll_y: 0.0,
        device_pixel_ratio: 2.0,
    };
    let (mut realm, init) = start_with_seed(html, init_platform, [0x99; 32]);
    let mut r = init;
    // Pump tasks (even 16ms rAF or clamped 4ms nested interval) by sleeping briefly when delay_ms > 0.
    for _ in 0..16 {
        let Some(wake) = r.task_wake.as_ref() else {
            break;
        };
        if wake.delay_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(
                u64::from(wake.delay_ms) + 2,
            ));
        }
        r = realm.pump_tasks(TaskPump {
            wake_token: wake.token,
        });
        assert_eq!(r.state, RealmState::Ready, "{:?}", r.errors);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
    }
    assert_eq!(
        text_of(&r, "#out"),
        "https://example.org/search?a=1&b=two&c=3#top | 5:café | aGVsbG8h:hello! | true:true | true | true:false | 2px:true | micro,iv1,iv2,raf:true"
    );
}

#[test]
fn plain_html_computed_defaults_and_geometry_survive_style_changes() {
    let (_, reply) = start(
        r#"<!doctype html><html><body>
        <div id="box">content</div><p hidden id="hidden">concealed</p><p id="out"></p>
        <script>
        const row = document.getElementById('box');
        function defaults() {
            const rect = row.getBoundingClientRect();
            return [getComputedStyle(row).display, rect.x, rect.width === innerWidth - 16,
                    getComputedStyle(document.getElementById('hidden')).display].join(':');
        }
        const before = defaults();
        row.style.display = 'none';
        const hiddenDisplay = getComputedStyle(row).display;
        row.removeAttribute('style');
        document.getElementById('out').textContent = [before, hiddenDisplay, defaults()].join('|');
        </script></body></html>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "block:8:true:none|none|block:8:true:none"
    );
}

#[test]
fn row_cross_size_updates_nested_min_content_width_after_height_changes() {
    let (_, reply) = start(
        r#"<!doctype html><body>
          <div id="shell" style="height:30px;width:min-content">
            <div style="display:flex;height:100%"><div style="aspect-ratio:2/1"></div></div>
          </div>
          <p id="out"></p>
          <script>
            const shell = document.getElementById('shell');
            function measure() { return shell.getBoundingClientRect().width; }
            const before = measure();
            shell.style.height = '70px';
            const after = measure();
            shell.style.height = '30px';
            document.getElementById('out').textContent = [before, after, measure()].join(':');
          </script></body>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "60:140:60");
}

#[test]
fn late_body_keeps_document_identity_and_style_updates() {
    let (_, reply) = start(
        r#"<!doctype html><html><div id="lead">Lead</div>
        <body id="page" style="margin:17px"><p id="out"></p>
        <body id="other" lang="en"><script>
            const lead = document.getElementById('lead');
            const page = document.getElementById('page');
            const left = lead.getBoundingClientRect().x;
            page.style.margin = '33px';
            document.getElementById('out').textContent = [
                document.body === page, lead.parentNode === page, page.getAttribute('lang'),
                document.querySelectorAll('body').length, left, lead.getBoundingClientRect().x
            ].join(':');
        </script></body></html>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "true:true:en:1:17:33");
}

#[test]
fn viewport_overflow_without_html_keeps_live_links_below_a_short_body() {
    let (_, reply) = start(
        r#"<!doctype html><body style="height:15px;overflow:auto;margin:0">
        <div style="height:45px"></div>
        <a id="link" href="/next" style="display:block;height:18px;width:100px"></a>
        <p id="out"></p>
        <script>
            const link = document.getElementById('link');
            function bounds() {
                const r = link.getBoundingClientRect();
                return [r.y, r.width, r.height].join(':');
            }
            const first = bounds();
            document.body.style.overflow = 'visible';
            const visible = bounds();
            document.body.style.overflow = 'hidden';
            document.getElementById('out').textContent = [first, visible, bounds()].join('|');
        </script></body>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "45:100:18|45:100:18|45:100:18");
}

#[test]
fn item_edge_rounding_leaves_live_dom_layout_fractional() {
    let (_, reply) = start(
        r#"<!doctype html><body style="margin:0">
        <div id="row" style="display:flex;width:100px">
          <a style="flex:1;height:20px"></a><a id="link" style="flex:1;height:20px"></a>
          <a style="flex:1;height:20px"></a>
        </div>
        <p id="out"></p>
        <script>
            const row = document.getElementById('row');
            const link = document.getElementById('link');
            function measure() {
                const r = link.getBoundingClientRect();
                return [Math.round(r.x * 100), Math.round(r.width * 100)].join(':');
            }
            const before = measure();
            row.style.width = '101px';
            const after = measure();
            row.style.width = '100px';
            document.getElementById('out').textContent = [before, after, measure()].join('|');
        </script></body>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "3333:3333|3367:3367|3333:3333");
}

#[test]
fn auto_float_live_edge_edits_keep_the_child_width() {
    let (_, reply) = start(
        r#"<!doctype html><body style="margin:0">
        <div id="block" style="width:200px">
          <div id="label" style="float:left;margin:0 10%;padding:0 5%"><div style="width:60px;height:20px"></div></div>
          <div id="next" style="float:left;width:20px;height:20px"></div>
        </div>
        <p id="out"></p>
        <script>
            const block = document.getElementById('block');
            function measure() {
                const r = document.getElementById('label').getBoundingClientRect();
                const next = document.getElementById('next').getBoundingClientRect();
                return [r.x, r.width, next.x].join(':');
            }
            const before = measure();
            block.style.width = '300px';
            const after = measure();
            block.style.width = '200px';
            document.getElementById('out').textContent = [before, after, measure()].join('|');
        </script></body>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "20:80:120|30:90:150|20:80:120");
}

#[test]
fn auto_inline_horizontal_edges_follow_live_line_width() {
    let (_, reply) = start(
        r#"<!doctype html><body style="margin:0">
        <div id="line" style="width:200px;line-height:0"><span id="atom" style="display:inline-block;margin:0 -5% 0 10%;padding:0 5%;border:2px solid"><span id="child" style="display:block;width:30px;height:12px"></span></span><span id="next" style="display:inline-block;width:10px;height:16px"></span></div>
        <p id="out"></p>
        <script>
            const line = document.getElementById('line');
            function measure() {
                const r = document.getElementById('atom').getBoundingClientRect();
                const child = document.getElementById('child').getBoundingClientRect();
                const next = document.getElementById('next').getBoundingClientRect();
                return [r.x, r.width, child.x, next.x].map(Math.round).join(':');
            }
            const before = measure();
            line.style.width = '300px';
            const after = measure();
            line.style.width = '200px';
            document.getElementById('out').textContent = [before, after, measure()].join('|');
        </script></body>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "20:54:32:64|30:64:47:79|20:54:32:64"
    );
}

#[test]
fn nested_text_live_edits_keep_fixed_box_contributions_stable() {
    let (_, reply) = start(
        r#"<!doctype html><style>
        .group { display:inline-block; margin:0 8px; border:1px solid; line-height:0 }
        .entry { display:inline-block; margin:0 6px; width:48px; height:16px; font-size:12px }
        </style><body style="margin:0"><div class="group" id="group"><span class="entry" id="entry"></span><span class="entry"></span></div>
        <p id="out"></p>
        <script>
            const group = document.getElementById('group');
            const entry = document.getElementById('entry');
            function width() { return group.getBoundingClientRect().width; }
            const empty = width();
            entry.textContent = 'hi';
            const filled = width();
            entry.style.marginRight = '16px';
            const wider = width();
            entry.textContent = '';
            document.getElementById('out').textContent = [empty, filled, wider, width()].join(':');
        </script></body>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "122:122:132:132");
}
#[test]
fn inline_block_baseline_updates_after_wrapping_and_overflow_changes() {
    let (_, reply) = start(
        r#"<!doctype html><style>body{margin:0;line-height:0}
        span{display:inline-block}
        #label{font:12px/12px sans-serif}
        #amount{font:16px/16px sans-serif;width:48px;height:56px;margin-bottom:6px}
        </style><body><span id="label">price</span><span id="amount">M M</span><p id="out"></p>
        <script>
            const label = document.getElementById('label');
            const amount = document.getElementById('amount');
            function topOfLabel() { return label.getBoundingClientRect().top; }
            const wide = topOfLabel();
            amount.style.width = '16px';
            const narrow = topOfLabel();
            amount.style.overflow = 'hidden';
            const clipped = topOfLabel();
            amount.style.overflow = 'visible';
            document.getElementById('out').textContent = [wide, narrow, clipped, topOfLabel()].join(':');
        </script></body>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "4:20:50:20");
}
#[test]
fn inline_block_baseline_live_order_selects_the_first_flex_item() {
    let (_, reply) = start(
        r#"<!doctype html><style>body{margin:0;line-height:0}
        #label{display:inline-block;font:10px/10px sans-serif}
        #row{display:inline-flex;height:48px}
        #small{font:14px/14px sans-serif}
        #large{font:22px/22px sans-serif}
        </style><body><span id="label">price</span><div id="row"><div id="small">A</div><div id="large">B</div></div>
        <p id="out"></p><script>
            const label = document.getElementById('label');
            const large = document.getElementById('large');
            function topOfLabel() { return label.getBoundingClientRect().top; }
            const first = topOfLabel();
            large.style.order = '-1';
            const ordered = topOfLabel();
            large.style.order = '0';
            document.getElementById('out').textContent = [first, ordered, topOfLabel()].join(':');
        </script></body>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "4:12:4");
}
#[test]
fn inline_edge_alignment_live_changes_move_the_same_box() {
    let (_, reply) = start(
        r#"<!doctype html><style>body{margin:0;line-height:0}
        span{display:inline-block}
        #label{font:12px/12px sans-serif}
        #item{font:20px/20px sans-serif;height:48px}
        </style><body><span id="label">label</span><span id="item">item</span><p id="out"></p>
        <script>
            const label = document.getElementById('label');
            function move(align) {
                label.style.verticalAlign = align;
                return label.getBoundingClientRect().top;
            }
            document.getElementById('out').textContent =
                ['baseline', 'top', 'bottom', 'baseline'].map(move).join(':');
        </script></body>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "8:0:36:8");
}

#[test]
fn row_basis_live_style_edits_remeasure_the_same_flex_row() {
    let (_, reply) = start(
        r#"<!doctype html><body>
        <div id="row" style="display:flex;width:max-content">
          <div id="item" style="flex:1 0 72px;min-width:0"><div style="width:38px"></div></div>
        </div><p id="out"></p>
        <script>
            const row = document.getElementById('row');
            const item = document.getElementById('item');
            function measure(flex) {
                item.style.setProperty('flex', flex);
                return row.getBoundingClientRect().width;
            }
            document.getElementById('out').textContent =
                ['1 0 72px', '1 1 72px', '0 1 28px', '1 0 104px', '1 0 72px'].map(measure).join(':');
        </script></body>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "72:38:28:104:72");
}

#[test]
fn fieldset_baseline_live_legend_changes_realign_the_peer() {
    let (_, reply) = start(
        r#"<!doctype html><style>
           *{font:16px/16px sans-serif;margin:0;padding:0;border:0}
           #row{display:flex;align-items:baseline}
           legend{font:20px/20px sans-serif}
           </style><body>
           <div id="row"><div id="peer">Peer</div>
           <fieldset><legend id="title">Name</legend>Content</fieldset></div>
           <p id="out"></p>
           <script>
             const title = document.getElementById('title');
             const peer = document.getElementById('peer');
             function measure() { return peer.getBoundingClientRect().top; }
             const before = measure();
             title.style.display = 'none';
             const hidden = measure();
             title.style.display = 'block';
             title.style.height = '34px';
             const tall = measure();
             title.style.position = 'absolute';
             const overlay = measure();
             title.style.position = 'static';
             title.style.height = 'auto';
             document.getElementById('out').textContent = [before, hidden, tall, overlay, measure()].join(':');
           </script></body>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "20:0:34:0:20");
}

#[test]
fn target_capture_stop_distinguishes_bubbling_and_nonbubbling_dispatch() {
    for bubbles in [false, true] {
        let html = r#"<!doctype html><body><div id="parent"><button id="target"></button></div>
    <p id="out"></p><script>
    const p = document.getElementById('parent'), t = document.getElementById('target');
    const results = [];
    const bubbles = BUBBLES;
    for (const mode of ['stopPropagation', 'stopImmediatePropagation', 'cancelBubble', 'none']) {
        const kind = mode + bubbles, log = [];
        const event=new Event(kind,{bubbles, cancelable:true});
        p.addEventListener(kind,e=>log.push('C'+e.eventPhase),true);
        t.addEventListener(kind,e=>{
          log.push('A'+e.eventPhase);
          if (mode==='cancelBubble') e.cancelBubble=true;
          else if(mode!=='none') e[mode]();
        },{capture:true,once:true});
        t.addEventListener(kind,e=>log.push('B'+e.eventPhase),true);
        t.addEventListener(kind,e=>{log.push('D'+e.eventPhase);e.preventDefault();});
        p.addEventListener(kind,e=>log.push('P'+e.eventPhase));
        for(let i=0;i<2;++i) {
          const ok=t.dispatchEvent(event);
          if (event.cancelBubble || event.currentTarget !== null || event.eventPhase !== 0 ||
              event.defaultPrevented === ok) throw 'dispatch cleanup';
          results.push(log.splice(0).join('')+'/'+ok);
        }
    }
    document.getElementById('out').textContent=results.join(' ');
    </script>"#
            .replace("BUBBLES", &bubbles.to_string());
        let (_, reply) = start(&html);
        let outer = if bubbles { "P3" } else { "" };
        let second = format!("C1B2D2{outer}/false");
        assert_eq!(
            text_of(&reply, "#out"),
            format!(
                "C1A2B2/true {second} C1A2/true {second} C1A2B2/true {second} C1A2B2D2{outer}/false {second}"
            )
        );
    }
}

#[test]
fn target_capture_stop_before_dispatch_clears_only_after_dispatch() {
    let (_, reply) = start(
        r#"<!doctype html><body><p id="out"></p><script>
    const out=document.getElementById('out'),results=[];
    for(const method of ['stopPropagation','stopImmediatePropagation']) {
        const event=new Event(method);
        const calls=[];
        out.addEventListener(method,e=>calls.push('C'),true);
        out.addEventListener(method,e=>calls.push('T'));
        event[method]();
        for(let i=0;i<2;++i) {
            out.dispatchEvent(event);
            results.push(calls.join('')+'/'+event.cancelBubble+'/'+(event.target===out));
        }
    }
    out.textContent=results.join(' ');
    </script>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "/false/true CT/false/true /false/true CT/false/true"
    );
}

#[test]
fn passive_listener_scope_is_per_event_even_in_nested_dispatch() {
    let (_, reply) = start(
        r#"<!doctype html><body>
        <div id="target"></div><p id="out"></p><script>
        const t = document.getElementById('target');
        const log = [];
        const extra = new Event('extra', { cancelable: true });
        const outer = new Event('outer', { cancelable: true });
        t.addEventListener('inner', e => {
            outer.preventDefault();
            log.push('outer=' + outer.defaultPrevented);
            e.preventDefault();
        });
        t.addEventListener('outer', {
            handleEvent(e) {
                e.returnValue = false;
                log.push('ignored=' + e.defaultPrevented);
                extra.preventDefault();
                log.push('extra=' + extra.defaultPrevented);
                const inner = new Event('inner', { cancelable: true });
                log.push('inner=' + t.dispatchEvent(inner) + '/' + inner.defaultPrevented);
                e.preventDefault();
            }
        }, { passive:true });
        log.push('first=' + t.dispatchEvent(outer));
        outer.preventDefault();
        log.push('after=' + outer.defaultPrevented);
        const active = new Event('active', { cancelable:true });
        t.addEventListener('nested', e => {
            active.returnValue = false;
            e.preventDefault();
            log.push('nested=' + e.defaultPrevented);
        }, { passive: true });
        t.addEventListener('active', e => {
            t.dispatchEvent(new Event('nested', { cancelable:true }));
        });
        log.push('active=' + t.dispatchEvent(active));
        document.getElementById('out').textContent=log.join(',');
        </script>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        concat!(
            "ignored=false,extra=true,outer=false,inner=false/true,",
            "first=true,after=true,nested=false,active=false"
        )
    );
}

#[test]
fn passive_listener_scope_does_not_leak_between_real_clicks_and_synthetic_events() {
    use mg_sparkle::page_session::DefaultAction;
    let (mut realm, initial) = start(
        r#"<!doctype html><body>
        <a id="target" href="/destination">Go</a><p id="out"></p><script>
        const t = document.getElementById('target');
        const log = [];
        let current;
        t.addEventListener('inner', e => {
            current.preventDefault();
            log.push('host=' + current.defaultPrevented);
            e.preventDefault();
        });
        t.addEventListener('click', e => {
            current = e;
            const inner = new Event('inner', { cancelable:true });
            log.push('inner=' + t.dispatchEvent(inner));
            e.preventDefault();
            log.push('click=' + e.defaultPrevented);
        }, { passive:true, once:true });
        t.addEventListener('cancel', e => {
            current.preventDefault();
            e.preventDefault();
            log.push('nested=' + e.defaultPrevented);
        }, { passive:true });
        t.addEventListener('click', e => {
            if (current !== e) {
                current = e;
                t.dispatchEvent(new Event('cancel', { cancelable:true }));
                log.push('second=' + e.defaultPrevented);
            }
            document.getElementById('out').textContent = log.join(',');
        });
        </script>"#,
    );
    let target = node(&initial, "#target");
    let first = click(&mut realm, target);
    assert_eq!(
        text_of(&first, "#out"),
        "host=false,inner=false,click=false"
    );
    assert_eq!(first.outcome.click_canceled, Some(false));
    assert_eq!(
        first.default_action,
        DefaultAction::FollowLink { node: target }
    );

    let second = click(&mut realm, target);
    assert_eq!(
        text_of(&second, "#out"),
        "host=false,inner=false,click=false,nested=false,second=true"
    );
    assert_eq!(second.outcome.click_canceled, Some(true));
    assert_eq!(second.default_action, DefaultAction::None);
}

#[test]
fn passive_listener_scope_is_shared_by_event_targets_without_io() {
    let (_, reply) = start(
        r#"<!doctype html><body><p id="out"></p><script>
        const out = document.getElementById('out');
        const results = [];
        for (const target of [new AbortController().signal, new XMLHttpRequest()]) {
            target.addEventListener('outer', e => {
                e.preventDefault();
                const inner = new Event('inner', { cancelable:true });
                results.push(e.defaultPrevented, out.dispatchEvent(inner), inner.defaultPrevented);
            }, { passive:true });
            out.addEventListener('inner', e => e.preventDefault(), { once:true });
            const event = new Event('outer', { cancelable:true });
            results.push(target.dispatchEvent(event));
        }
        out.textContent = results.join(',');
        </script>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "false,false,true,true,false,false,true,true"
    );
}

#[test]
fn passive_listener_scope_ends_even_when_handle_event_throws() {
    let (_, reply) = BoaPageRealm::start(Request {
        external_scripts: None,
        url: PAGE_URL.into(),
        html: r#"<!doctype html><body><p id="out"></p><script>
          const out = document.getElementById('out');
          const errors = { get handleEvent() { throw new Error('listener getter'); } };
          const event = new Event('candidate', { cancelable: true });
          out.addEventListener('candidate', errors, { passive: true });
          const ok = out.dispatchEvent(event);
          event.preventDefault();
          out.textContent = [ok, event.defaultPrevented].join(',');
        </script>"#
            .into(),
    });
    assert_eq!(reply.state, RealmState::Ready, "{:?}", reply.errors);
    assert_eq!(reply.errors.len(), 1, "{:?}", reply.errors);
    assert!(
        reply.errors[0].contains("listener getter"),
        "{:?}",
        reply.errors
    );
    assert_eq!(text_of(&reply, "#out"), "true,true");
}

#[test]
fn block_image_live_display_and_margin_updates_move_the_following_box() {
    let (_, reply) = start(
        r#"<!doctype html><style>
        *{margin:0;padding:0;border:0;font:0/0 sans-serif}
        #row{width:160px}img{width:60px;height:30px;margin:0 auto}
        </style><body><div id="row"><img id="a"><img id="b"><div id="after"></div></div>
        <p id="out"></p><script>
          const a=document.getElementById('a'), b=document.getElementById('b');
          const row=document.getElementById('row'), after=document.getElementById('after');
          function geometry() {
            return [a.getBoundingClientRect().left, b.getBoundingClientRect().left,
              b.getBoundingClientRect().top, after.getBoundingClientRect().top].join(',');
          }
          const log=[geometry()];
          a.style.display='block';
          log.push(geometry());
          b.style.display='block';
          log.push(geometry());
          row.style.width='100px';
          log.push(geometry());
          a.style.marginRight='10px';
          log.push(geometry());
          a.style.display='inline';
          b.style.display='inline';
          row.style.width='160px';
          log.push(geometry());
          document.getElementById('out').textContent=log.join('|');
        </script>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "0,60,0,30|50,0,30,60|50,50,30,60|20,20,30,60|30,20,30,60|0,70,0,30"
    );
}

#[test]
fn flex_image_minimum_updates_when_size_and_overflow_change() {
    let (_, reply) = start(
        r#"<!doctype html><style>
        *{margin:0;padding:0;border:0}#row{display:flex;width:1px;align-items:flex-start}
        canvas{width:100px;min-height:30px}</style><body>
        <div id="row"><canvas width="32" height="16" id="art"></canvas></div>
        <p id="out"></p><script>
          const art=document.getElementById('art');
          function size(){
            const r=art.getBoundingClientRect();
            return r.width + 'x' + r.height;
          }
          const sizes = [size()];
          art.style.minHeight='20px';
          sizes.push(size());
          art.style.flexBasis='10px';
          sizes.push(size());
          art.style.overflow='hidden';
          sizes.push(size());
          art.style.overflow='visible';
          art.style.width='18px';
          sizes.push(size());
          art.style.minWidth='4px';
          sizes.push(size());
          document.getElementById('out').textContent=sizes.join(',');
        </script>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "60x30,40x20,40x20,1x20,18x20,4x20");
}

#[test]
fn flex_contribution_tracks_edits_to_the_row_inside_a_table() {
    let (_, reply) = start(
        r#"<!doctype html><style>
        *{margin:0;padding:0;border:0;border-spacing:0}
        #t{display:table}#f{display:flex;width:0}
        i{width:24px;height:12px;flex:none}</style><body>
        <div id=t><div id=f><i></i><i></i></div></div>
        <p id=out></p><script>
          const t=document.getElementById('t'), f=document.getElementById('f');
          function size(){
            const r=t.getBoundingClientRect();
            return r.width + 'x' + r.height;
          }
          const sizes=[size()];
          f.style.width='40px';
          sizes.push(size());
          f.style.flexWrap='wrap';
          sizes.push(size());
          f.style.width='auto';
          sizes.push(size());
          f.style.maxWidth='22px';
          sizes.push(size());
          document.getElementById('out').textContent=sizes.join(',');
        </script>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "0x12,40x12,40x24,48x12,22x24");
}

#[test]
fn table_flex_caption_preserves_live_wrapper_geometry() {
    let (_, reply) = start(
        r#"<!doctype html><style>
        *{margin:0;padding:0;border:0;border-spacing:0}
        #f{display:flex;width:180px}
        #t{display:table;flex:0 0 80px;height:50px;box-sizing:content-box;border:10px solid}
        #cap{display:table-caption;height:30px}
        #c{display:table-cell}
        </style><body><div id=f><div id=t><div id=cap></div><div id=c></div></div></div>
        <p id=out></p><script>
          const t=document.getElementById('t'), cap=document.getElementById('cap');
          function sizes(){
            const table=t.getBoundingClientRect(), cell=document.getElementById('c').getBoundingClientRect();
            return [table.y,table.width,table.height,cap.getBoundingClientRect().y,cell.y,cell.height].join(',');
          }
          const cases=[sizes()];
          t.style.transform='translateY(4px)';
          cases.push(sizes());
          cap.setAttribute('style','caption-side:bottom;height:20px');
          cases.push(sizes());
          cap.style.display='none';
          cases.push(sizes());
          document.getElementById('out').textContent=cases.join('|');
        </script>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "0,100,100,0,40,50|4,100,100,4,44,50|4,100,90,74,14,50|4,100,70,0,14,50"
    );
}

#[test]
fn positive_leading_tracks_live_line_height_and_keeps_the_following_box_in_flow() {
    let (_, reply) = start(
        r#"<!doctype html><style>*{margin:0;padding:0;border:0}
    #line{font:20px/48px sans-serif}#tail{height:3px}</style>
    <body><div id=line><a href="/go" id=link>Read</a></div><div id=tail></div><p id=out></p>
    <script>const line=document.getElementById("line"), link=document.getElementById("link");
    function sample(){
      const b=link.getBoundingClientRect();
      return [b.y,b.height,document.getElementById("tail").getBoundingClientRect().y].join(",");
    }
    const a=[sample()];
    line.style.lineHeight="72px";
    a.push(sample());
    line.style.lineHeight="20px";
    a.push(sample());
    line.style.removeProperty("line-height");
    a.push(sample());
    document.getElementById("out").textContent=a.join("|");</script>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "12,24,48|24,24,72|0,20,20|12,24,48"
    );
}

#[test]
fn middle_atomic_live_parent_changes_use_worker_fallback_font_metrics() {
    let (_, reply) = start(
        r#"<!doctype html><style>*{margin:0;padding:0;border:0}
      #line{font:16px/40px sans-serif}#icon{vertical-align:middle;display:inline-block;width:18px;height:10px}</style>
      <body><div id=line><span id=icon></span></div><div id=tail style='height:2px'></div><p id=out></p>
      <script>const line=document.getElementById("line"),icon=document.getElementById("icon");
      function sample(){return icon.getBoundingClientRect().y+","+document.getElementById("tail").getBoundingClientRect().y;}
      const a=[sample()];
      line.style.fontSize="20px";a.push(sample());
      for(const align of ["top","bottom","middle"]){icon.style.verticalAlign=align;a.push(sample());}
      document.getElementById("out").textContent=a.join("|");</script>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "17,40|18,40|0,40|30,40|18,40");
}

#[test]
fn collapsible_intrinsic_changes_recenter_live_flex_content_without_edge_padding() {
    let (_, reply) = start(
        r#"<!doctype html><style>*{margin:0;padding:0;border:0}
        #row{display:flex;justify-content:center;width:240px;font:16px/20px sans-serif}</style>
        <body><div id=row><span id=label>Ink</span></div><p id=out></p>
        <script>const label=document.getElementById("label");
        function rect(){const r=label.getBoundingClientRect();return r.x+","+r.width;}
        const original=rect();
        label.textContent="  Ink  ";const padded=rect();
        label.style.whiteSpace="nowrap";const nowrap=rect();
        label.textContent="Ink Pen";const two=rect();
        label.textContent="   Ink   Pen ";const spaced=rect();
        label.textContent="Ink";
        document.getElementById("out").textContent=[original===padded,padded===nowrap,
          two===spaced,two!==original,original===rect()].join(",");</script>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "true,true,true,true,true");
}

#[test]
fn flex_inline_svg_remeasures_after_row_width_and_margin_edits() {
    let (_, reply) = start(
        r#"<!doctype html><style>*{margin:0;padding:0;border:0}
        #row{display:flex;width:132px;align-items:flex-start}b{width:32px;flex:none}</style>
        <div id=row><b></b><svg id=graphic viewBox="0 0 16 8"><rect width="16" height="8"/></svg></div>
        <p id=out></p><script>
        const row=document.getElementById('row'), graphic=document.getElementById('graphic');
        function size(){ const r=graphic.getBoundingClientRect(); return r.width+'x'+r.height; }
        const seen=[size()];
        row.style.width='90px';seen.push(size());
        graphic.style.marginRight='10px';seen.push(size());
        graphic.style.width='44px';seen.push(size());
        graphic.style.width='auto';graphic.style.flexShrink='0';seen.push(size());
        document.getElementById('out').textContent=seen.join(',');
        </script>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "100x50,58x29,48x24,44x22,80x40");
}

#[test]
fn flex_line_limits_realign_on_live_parent_and_item_edits() {
    let (_, reply) = start(
        r#"<!doctype html><style>*{margin:0;padding:0;border:0}
        section{height:160px}#line{display:flex;width:150px;align-content:flex-start;min-height:45%}
        #item{width:100px}#child{height:10px}</style>
        <section><div id=line><div id=item><div id=child></div></div></div></section>
        <p id=out></p><script>
        const line=document.getElementById('line'),item=document.getElementById('item');
        function box(){const r=item.getBoundingClientRect();return r.y+','+r.height;}
        const seen=[box()];
        line.style.alignItems='center';seen.push(box());
        line.style.alignItems='stretch';line.style.flexWrap='wrap';seen.push(box());
        line.style.flexWrap='nowrap';line.style.minHeight='0px';
        line.style.maxHeight='36px';document.getElementById('child').style.height='100px';seen.push(box());
        line.style.minHeight='50px';seen.push(box());
        document.getElementById('out').textContent=seen.join('|');
        </script>"#,
    );
    assert_eq!(text_of(&reply, "#out"), "0,72|31,10|0,10|0,36|0,50");
}

#[test]
fn column_height_limits_reflow_after_growth_shrink_and_direction_changes() {
    let (_, reply) = start(
        r#"<!doctype html><style>*{margin:0;padding:0;border:0}
        section{height:240px}#column{display:flex;flex-direction:column;width:192px;min-height:50%}
        a{display:block;flex:1 1 10px;min-height:0;width:120px}</style>
        <section><div id=column><a id=first></a><a id=last></a></div></section>
        <p id=out></p><script>
        const root=document.getElementById('column'),a=document.getElementById('first'),b=document.getElementById('last');
        function box(){const x=a.getBoundingClientRect(),y=b.getBoundingClientRect();return [x.y,x.height,y.y,y.height].join(',');}
        const seen=[box()];
        root.style.minHeight='0px';seen.push(box());
        root.style.maxHeight='80px';a.style.flexBasis='120px';b.style.flexBasis='80px';seen.push(box());
        root.style.flexDirection='column-reverse';seen.push(box());
        root.style.minHeight='100px';seen.push(box());
        document.getElementById('out').textContent=seen.join('|');
        </script>"#,
    );
    let out = text_of(&reply, "#out");
    let seen: Vec<_> = out.split('|').collect();
    let expected = [
        [0, 60, 60, 60],
        [0, 10, 10, 10],
        [0, 48, 48, 32],
        [32, 48, 0, 32],
        [40, 60, 0, 40],
    ];
    assert_eq!(seen.len(), expected.len(), "{out}");
    for (step, rect) in seen.iter().zip(expected) {
        let values: Vec<_> = step.split(',').map(|x| x.parse::<f64>().unwrap()).collect();
        assert_eq!(values.len(), rect.len(), "{out}");
        for (value, px) in values.iter().zip(rect) {
            // Proportional shrink can land one f32 step below 60px.
            assert!((value - f64::from(px)).abs() < 0.00001, "{out}");
        }
    }
}

#[test]
fn percentage_pixels_preserve_fractional_geometry_after_live_size_edits() {
    let (_, reply) = start(
        r#"<!doctype html><style>*{margin:0;padding:0;border:0}
        section{height:200px;width:200px}div{width:60%;height:60%}</style>
        <section id=parent><div id=child></div></section><p id=out></p><script>
        const parentBox=document.getElementById('parent'),item=document.getElementById('child');
        function rect(){ const b=item.getBoundingClientRect();return [b.width,b.height].join(','); }
        const seen=[rect()];
        item.style.height='60.001%';item.style.width='59.999%';seen.push(rect());
        item.style.width='calc(60% + 1px)';item.style.height='calc(60% - 120px)';seen.push(rect());
        parentBox.style.width='201px';parentBox.style.height='201px';seen.push(rect());
        document.getElementById('out').textContent=seen.join('|');
        </script>"#,
    );
    let out = text_of(&reply, "#out");
    let values: Vec<_> = out
        .split(['|', ','])
        .map(|s| s.parse::<f64>().unwrap())
        .collect();
    assert_eq!(values.len(), 8, "{out}");
    assert_eq!(values[..2], [120., 120.], "{out}");
    assert!(values[2] < 120. && values[3] > 120., "{out}");
    assert_eq!(values[4..6], [121., 0.], "{out}");
    assert!(
        (values[6] - 121.6).abs() < 0.00001 && (values[7] - 0.6).abs() < 0.00001,
        "{out}"
    );
}

#[test]
fn flex_gap_limits_update_after_percentage_basis_and_wrap_edits() {
    let (_, reply) = start(
        r#"<!doctype html><style>*{margin:0;padding:0;border:0}
      #box{display:flex;flex-flow:column wrap;width:100px;align-content:flex-start;gap:10%}
      a{display:block;width:60px;height:50px}</style>
      <div id=box><a id=first></a><a id=peer></a></div>
      <p id=out></p><script>
      const box=document.getElementById('box'),a=document.getElementById('first'),b=document.getElementById('peer');
      function read(){return [box.getBoundingClientRect().height,a.getBoundingClientRect().height,b.getBoundingClientRect().y].join(',');}
      const seen=[read()];
      box.style.height='150px';seen.push(read());
      box.style.height='auto';box.style.gap='calc(10% + 5px)';seen.push(read());
      box.style.flexDirection='row';box.style.flexWrap='wrap-reverse';box.style.maxHeight='95px';seen.push(read());
      box.style.minHeight='150px';seen.push(read());
      document.getElementById('out').textContent=seen.join('|');
      </script>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "100,50,50|150,50,65|105,50,55|95,50,-10|150,50,45"
    );
}

#[test]
fn inline_flex_item_baseline_updates_across_reordered_and_reversed_lines() {
    // getBoundingClientRect uses fallback metrics in the worker. Its
    // 16px strut ascent is one pixel larger than the DejaVu render.
    let (_, reply) = start(
        r#"<!doctype html><style>*{margin:0;padding:0;border:0}
    body{font:16px/20px 'DejaVu Sans'}main{padding-top:20px}
    #box{display:inline-flex;width:100px;height:55px;gap:5px;flex-wrap:wrap;align-content:flex-start}
    a{display:block;flex:none;width:60px}#first{height:10px}#peer{height:20px}
    </style><main><div id=box><a id=first></a><a id=peer></a></div><span id=spacer style='display:inline-block;width:1px;height:0'></span></main><p id=out></p>
    <script>
    const box=document.getElementById('box'),a=document.getElementById('first'),b=document.getElementById('peer');
    function read(){return [a.getBoundingClientRect().y,b.getBoundingClientRect().y].join(',');}
    const seen=[read()];
    b.style.order='-1'; seen.push(read());
    box.style.height='28px';box.style.flexWrap='wrap-reverse';seen.push(read());
    b.style.order='0';seen.push(read());
    b.style.position='relative';b.style.top='3px';seen.push(read());
    document.getElementById('spacer').style.height='20px';seen.push(read());
    document.getElementById('out').textContent=seen.join('|');
    </script>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "26,41|45,20|26,41|41,16|41,19|45,23"
    );
}

#[test]
fn block_control_tracks_clicks_and_live_display_and_sizing_changes() {
    let (mut realm, r) = start(
        r#"<!doctype html>
    <style>*{margin:0}main{width:120px}input{display:block;width:40px;height:20px;border:2px solid;vertical-align:top}</style>
    <main><input id=a type=checkbox><input id=b type=radio></main><p id=out></p>
    <script>
    const a=document.getElementById('a'), b=document.getElementById('b');
    function read(){
        const r=b.getBoundingClientRect();
        return [a.checked,r.x,r.y,r.width].join(',');
    }
    const log=[read()];
    a.addEventListener('click',()=>{
        a.style.display=b.style.display='inline-block';
        log.push(read());
        b.style.display='block'; b.style.boxSizing='content-box';
        log.push(read());
        document.getElementById('out').textContent=log.join('|');
    });
    </script>"#,
    );
    let r = click(&mut realm, node(&r, "#a"));
    assert_eq!(
        text_of(&r, "#out"),
        "false,0,20,40|true,40,0,40|true,0,20,44"
    );
}

#[test]
fn native_method_names_and_lengths_follow_public_interfaces() {
    let (_, reply) = start(
        r#"<div id="out"></div><script>
        const d = document, el = d.getElementById('out');
        const methods = [
            d.createDocumentFragment, d.open, d.close, d.createElement('img').decode,
            el.scrollBy, el.setAttributeNS, d.querySelectorAll, el.matches, el.closest,
            d.dispatchEvent, window.dispatchEvent, d.createElement('form').requestSubmit,
            new Event('click').stopImmediatePropagation, el.getBoundingClientRect,
            window.scrollBy, getComputedStyle(el).getPropertyValue, window.setInterval,
            window.queueMicrotask, localStorage.setItem, history.pushState, window.fetch,
            new XMLHttpRequest().open, d.createElement('canvas').getContext,
            d.createElement('canvas').toDataURL, el.getAnimations, d.getAnimations
        ];
        el.textContent = methods.map(f => f.name + '/' + f.length).join(' ');
        </script>"#,
    );
    assert_eq!(
        text_of(&reply, "#out"),
        "createDocumentFragment/0 open/0 close/0 decode/0 scrollBy/0 setAttributeNS/3 \
         querySelectorAll/1 matches/1 closest/1 dispatchEvent/1 dispatchEvent/1 \
         requestSubmit/0 stopImmediatePropagation/0 getBoundingClientRect/0 scrollBy/0 \
         getPropertyValue/1 setInterval/1 queueMicrotask/1 setItem/2 pushState/2 fetch/1 \
         open/2 getContext/1 toDataURL/0 getAnimations/0 getAnimations/0"
    );
}
