# mgbrowser

<img src="assets/mgbrowser.svg" width="112" alt="Burning magnesium Mg tile">

## Current source preview: v0.9.35

v0.9.35 publishes the project's social sharing preview: links to mgbrowser.org
now carry a burning-magnesium Mg card and static Open Graph/Twitter metadata.
That is a website feature. The browser engine, desktop interface, dependencies
and resource limits are the same as in v0.9.34, and both WPT lanes are
unchanged. [Release notes](docs/RELEASE-v0.9.35.md).

## Previous release: v0.9.34

v0.9.34 delivers Top-10 desktop website visual and JavaScript UI parity across
modern large-bundle sites (`google.com`, `youtube.com`, `wikipedia.org`,
`yahoo.com`, `bing.com`, `github.com`, `duckduckgo.com`, `news.google.com`, plus
Shreddit and Amazon storefront fixtures where live automation hits anti-bot
challenges): pure-Rust WebP image decoding (`image-webp` 0.2.4) with
`RIFF....WEBP` CDN sniffing and interactive oversize downscaling, CSS
`mask-image` / `-webkit-mask` alpha-tinted icons, nested `<li>` dropdown
containment, `<input placeholder>` and author-styled `<button>` rendering,
credential-free CORS `fetch()`/`XMLHttpRequest`, cross-origin HTTPS ES
`<script type="module">` loading with regex-aware `import` discovery, Subresource
Integrity (`sha256`/`sha384`/`sha512`), synthetic `Enter` key/form submission,
WebIDL `DocumentType` and `Intl` globals, `4,096`-slot CDP event buffering, and
expanded `boa-interactive-page-v1` script/DOM/resource budgets while keeping
`boa-page-process-v1`, `558 PASS / 391 FAIL / 62 UNSUPPORTED of 1,011` on WPT
static reftests, and `16/16` files (`79/79` subtests) on the Window lane
unchanged. [Release notes](docs/RELEASE-v0.9.34.md).

## Previous release: v0.9.33

v0.9.33 fixes rounded backgrounds, borders and clipping masks growing taller
while scrolling, including Google News search/sign-in controls and metadata
separator dots, and keeps inline nowrap navigation labels on one line.
Downloaded font families now use a normal base nearest weight
400, so italic-first stylesheets no longer turn ordinary text italic. Existing
bold/italic synthesis remains; full downloaded face matching is not implemented.
[Release notes](docs/RELEASE-v0.9.33.md).

## Previous release: v0.9.32

v0.9.32 delivers end-to-end live Google Search compatibility (`https://www.google.com/`
-> search query -> SearchGuard `knitsail` challenge & `SG_SS` cookie -> `HTTP 200`
SERP with inline `data:image/` maps/thumbnails -> click first organic result ->
destination with `0` console diagnostics), strict `<noscript>` suppression
whenever `scripts_enabled == true` (preventing false "Turn on JavaScript to keep
searching" redirects), sloppy direct-`eval` dynamic-binding slot isolation in
`boa_engine 0.22.0`, complete branded `Window`/`Navigator`/`HTMLIFrameElement`/
`HTMLMediaElement`/`HTMLImageElement`/`MouseEvent` WebIDL prototypes and methods,
`256 KiB` inline `data:image/` materialization, styled `Display::Inline`
descendant geometry & `2,000,000`-step worker `compute_boxes` layout parity, and
the `boa-interactive-page-v1` interactive desktop script profile while
preserving `boa-page-process-v1`, `558 PASS / 391 FAIL / 62 UNSUPPORTED of 1,011`
on WPT static reftests, and `16/16` files (`79/79` subtests) on the Window lane.
[Release notes](docs/RELEASE-v0.9.32.md).

## Previous release: v0.9.31

v0.9.31 delivers W3C Beacon (`navigator.sendBeacon`), WebIDL host method-override
and expando assignment semantics across `navigator`/`console`/`history`/DOM
wrappers, Navigation Timing (`performance.timing` & `performance.navigation`),
ECMA-262 Annex B string/date compatibility (`String.prototype.substr`,
`trimLeft`/`trimRight`, `Date.prototype.toGMTString`), and same-origin
`iframe.contentWindow` intrinsic constructors while preserving `558 PASS /
391 FAIL / 62 UNSUPPORTED of 1,011` on WPT static reftests and `16/16` files
(`79/79` subtests) on the Window lane. [Release notes](docs/RELEASE-v0.9.31.md).

## Previous release: v0.9.30

v0.9.30 delivers responsive CSS Grid (`[named-lines]`, `fit-content()`,
`repeat(auto-fill | auto-fit, ...)` — rendering MDN Web Docs in full styled
layout), generalized intrinsic box sizing (`min-content`, `max-content`,
`fit-content`), CSS `box-shadow` and `text-shadow` Gaussian blur rendering,
multi-stop (`2..=16`) linear, repeating-linear, radial, and repeating-radial
gradients, CSS 2D `transform` (`translate`, `scale`, `matrix`), `clip: rect(...)`
/ `clip-path: inset(... round ...)`, `color: transparent` text alpha, CSS
background-position/size sprite clipping, SVG `<style>` + internal `<use
href="#id">`, and `text-overflow: ellipsis` (advancing honest WPT static
reftests to **558 PASS / 391 FAIL / 62 UNSUPPORTED of 1,011**, `+17` new passes,
`0` losses, with **16/16 files and 79/79 subtests** on the Window lane),
alongside a pure-Rust HTML5 `<canvas>` 2D immediate-mode engine (`Path2D`,
transforms, gradients, shadows, compositing, bitmap text, `ImageData`,
LZ77+Huffman PNG `toDataURL`/`toBlob`, and live DOM pixel projection),
browser-hosted ES `<script type="module">` execution, `window.Image`, `2,048`
browser-session event listeners, DOM Observers (`MutationObserver`,
`ResizeObserver`, `IntersectionObserver`), `CustomElementRegistry`
(`window.customElements`), `@font-face` `unicode-range` subset filtering,
large-page (`> 1 MiB`) CDP utility-world automation (`news.google.com`,
`en.wikipedia.org`), honest Linux desktop `User-Agent` compatibility
(`www.npr.org`), clean zero-diagnostic Wikipedia portal rendering
(`www.wikipedia.org`), independent per-tab page zoom (`25%..=500%`, `Alt+=`/`Alt+-`/
`Alt+0`, `Ctrl+MouseWheel`), persistent `0o600` `localStorage`, and tab session
snapshot & restore. [Release notes](docs/RELEASE-v0.9.30.md).

## Previous release: v0.9.29

v0.9.29 delivers pinned unmodified Playwright `1.58.2` browser automation parity
(`chromium.connectOverCDP` over HTTP and WebSocket plus `chromium.launch` over
`--remote-debugging-pipe` and `--headless`, with real `Target.setAutoAttach`,
isolated utility worlds even under `--disable-scripts`, locator `fill`/`click`,
screenshots, HTTP 404 response events, and download streaming) alongside
real-site transport, CSS, SVG, layout, and Boa DOM compatibility: pure-Rust HTTP
`gzip`/`deflate`/`br` decompression, responsive `<picture>`/`srcset` and
`data:image/*` decoding, credential-free cross-origin HTTPS `<link
rel="stylesheet">` and bounded `@import` loading, byte-length-preserving legacy
`-moz-border-radius` aliasing and Chromium-aligned DevTools Console `css-parse`
filtering, Stylo `style="..."` and `xmlns:xlink` on inline `<svg>` with
large-`viewBox` and `viewBox`-only container-width sizing, CSS Grid
`grid-template-areas` / `grid-area` 2-column desktop layout (rendering
Wikipedia's Vector 2022 desktop layout), inline `position: relative`
containing-block fallback, isolated float state across `Taffy` flex/grid item
measurement (`lobste.rs`), and ECMAScript Annex B `<!--`/`-->` script comments,
DOM wrapper expandos, reflected HTML attributes, `document.currentScript`,
`document.write`, and blank/srcdoc `<iframe>` subdocuments.
[Release notes](docs/RELEASE-v0.9.29.md).

## Previous release: v0.9.28

v0.9.28 adds interactive HTML forms and standalone controls (`checkbox`, `radio`,
`<select>` dropdown popup, `<button>`, `<textarea>`, `<label>`, `<details>`/
`<summary>`, `<dialog>`, `<div onclick>`), Stylo CSS3 DOM selectors
(`querySelector`, `querySelectorAll`, `matches`, `closest`, `CSS.supports`),
modern DOM mutation and Event APIs (`DocumentFragment`, `DOMParser`,
`outerHTML`, `insertAdjacentHTML`, `{ capture, once, passive, signal }`,
`AbortController`, `CustomEvent`), Web Platform globals (`URL`,
`URLSearchParams`, `TextEncoder`/`TextDecoder`, `atob`/`btoa`, ChaCha20 CSPRNG
`crypto.getRandomValues`/`randomUUID`, `performance.now`, `setInterval`,
`requestAnimationFrame`, `queueMicrotask`, `structuredClone`, `matchMedia`),
live `getComputedStyle` and `getBoundingClientRect`/`scrollTo`, per-origin
`localStorage` & per-tab `sessionStorage`, `HttpOnly`-isolated
`document.cookie`, same-document `history.pushState`/`replaceState`/`popstate`,
and parent-brokered same-origin `fetch()` and `XMLHttpRequest` over the
seccomp-confined `VERSION = 9` worker session. [Release notes](docs/RELEASE-v0.9.28.md).

## Previous release: v0.9.27

v0.9.27 upgrades CSS and layout fidelity across `mg-sparkle` — anti-aliased
`border-radius` backgrounds, borders, and rounded overflow clipping; full CSS
2.1 Appendix E stacking contexts and `z-index` paint order; `position: absolute`
hypothetical static positions in block/inline/flex/grid and `position: sticky`
clamping; `direction: rtl`, CSS Sizing 4 `aspect-ratio`, flex/grid `calc(% + px)`,
CSS 2.1 `float`/`clear` and BFC float avoidance, `overflow: auto | scroll` and
`table-cell` clipping, general `::before`/`::after` pseudo-elements,
`visibility: collapse`, and CSSOM container-query length units — advancing honest
upstream WPT coverage from `339` to **528 PASS / 421 FAIL / 62 UNSUPPORTED of
1,011** (`+189` new passes, `0` losses) on the static reftest lane and to
**16/16 files and 79/79 final subtests** (`100%`) on the Window parsing lane.
[Release notes](docs/RELEASE-v0.9.27.md).

## Previous release: v0.9.26

v0.9.26 delivers Chromium-style desktop browser UX parity: Omnibox search & URL
classification (`DuckDuckGo`, `Google`, `Wikipedia`) with live autocomplete
dropdown across bookmarks, history, and internal pages; built-in
`chrome://newtab`, `chrome://history`, `chrome://bookmarks`,
`chrome://downloads`, `chrome://settings`, and `chrome://version` pages; Find in
Page (`Ctrl+F` / `F3` / `Shift+F3`) with active/inactive match highlights and
scroll-into-view; persistent user-local Browsing History (`Ctrl+H`,
`history.json`) and Clear Browsing Data (`Ctrl+Shift+Delete`); pure-Rust File
Downloads (`Content-Disposition: attachment`, `<a download>`, `Save link as...`,
`Ctrl+S` Save Page, `Ctrl+J`, collision-numbered `~/Downloads`); toggleable
Bookmarks Bar (`Ctrl+Shift+B`); Hard Reload (`Ctrl+Shift+R`), Stop Loading
(`Escape` / toolbar `×`), and `Ctrl+U` View Page Source; plus `Ctrl+Shift+T`
Reopen Closed Tab, `Ctrl+N` New Window, `Ctrl+Shift+W` Close Window,
`Ctrl+1..9` tab jump, middle-click background link open & tab close, tab-strip
context menu, mouse buttons 8/9 Back/Forward, and `F11` fullscreen.
[Release notes](docs/RELEASE-v0.9.26.md).

## Previous release: v0.9.25

v0.9.25 adds pure-Rust native X11 `CLIPBOARD` and `PRIMARY` selection support
(`x11rb`, zero new dependencies or external helpers) and full mouse selection +
Cut / Copy / Paste / Select All across the entire browser: click/drag or `Ctrl+C`
/ `Copy` / right-click on DevTools `Console` rows to copy full untruncated JS
errors, stack traces, and expanded objects (plus `copy()` sync to the system
clipboard); full selection and Cut/Copy/Paste + middle-click `PRIMARY` paste in
the `>` Console REPL, all DevTools filter/style inputs, the Address bar (including
`Paste and go`), and page `<input>` fields (with strict `<input type="password">`
plaintext protection); click-and-drag, double-click word, `Ctrl+A`, `Ctrl+C`, and
right-click `Copy` / `Copy link address` on read-only web page prose; and `Ctrl+C`
/ context-menu copy across `Elements`, `Sources`, `Network`, `Performance`,
`Application`, and `About`. [Release notes](docs/RELEASE-v0.9.25.md).

## Previous release: v0.9.24

v0.9.24 expands the built-in DevTools workspace (`F12` / `Ctrl+Shift+I` /
toolbar `</>` / right-click `Inspect`) into six Chromium-style panels —
`Elements` (`Styles`, `Computed`, `Box Model`, live `element.style` DOM/CSS
editing, `H` hide, `Delete` node), `Console` (`Ctrl+Shift+J`, 19-method WHATWG
`console.*` API in the isolated Boa worker, interactive `>` JS REPL, Command
Line API `$_`, `$0..$4`, `$()`, `$$()`, `keys()`, `values()`, `dir()`,
`dirxml()`, `table()`, `clear()`, `copy()`, `inspect()`, inline `▶`/`▼` object
trees, and on-demand worker startup on static/oversize pages), `Sources`
(`[HTML]`/`[CSS]`/`[JS]` viewer + `Ctrl+F`), `Network` (`Ctrl+Shift+E`, 4-tab
`Headers`/`Response`/`Preview`/`Timing` drawer with secret-header redaction,
`Disable cache`, `Preserve log`, and DCL/Load waterfall markers), `Performance`
(`Ctrl+Shift+P`, 64-frame 60 FPS sparkline), and `Application` (session
`Cookies` with redacted byte sizes, `Security`, and `Resources`) — plus
Right/Bottom docking, draggable splitter resize, and interactive Element Picker
(`↖` / `Ctrl+Shift+C`) with 4-layer Stylo box-model overlays. Published as
[v0.9.24](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.24) at
`48d8e1e9e1d92bd099ea5e0a4c59d348a27f339f`, passing all eight exact-source
CI/hosting checks, tagged release (`8,203,721`-byte archive), public installer
smoke verification, native X11 DevTools smoke across light/dark 100%/200%, and
live self-update (`v0.9.23` to `v0.9.24` + no-op recheck).
[Release notes](docs/RELEASE-v0.9.24.md).

## Previous release: v0.9.23

v0.9.23 skips isolated script-worker startup cleanly (`JavaScript skipped`) when
an ordinary browsing document exceeds the 1 MiB source, 16 KiB URL, or 2 MiB
JSON wire admission caps, eliminating script-rejection errors and `"Page
activation unavailable while loading or after script failure"` on
`news.google.com` with default flags (`--enable-scripts`) while keeping `< 1 MiB`
closed-realm protection and `WindowHarness` observation intact. It also adds
bounded `min`/`max` outer-calc comparisons and linear CSS grid preflight work
charging for `Full coverage` (`/stories/...`) pages, plus pure-Rust WOFF1/WOFF2
(`wOFF`/`wOF2`) `@font-face` SFNT reconstruction (`brotli-decompressor = 5.0.3`,
`default-features = false`, `#![forbid(unsafe_code)]`) and synthetic
bold/oblique styling for downloaded web fonts (`badge.nyx.ms`, `sl.ush.fund`).
Published as [v0.9.23](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.23)
at `db7c2116f49ed7c8e30f8a545e6b68f591eb0bff`, passing CI, tagged release,
public installer smoke verification, and live self-update (`v0.9.22` to
`v0.9.23`). [Contract](docs/GOOGLE_NEWS.md), [dependencies](docs/DEPENDENCIES.md),
and [release notes](docs/RELEASE-v0.9.23.md).

## Previous release: v0.9.22

v0.9.22 adds outer-box linear `calc(percent + px)` (`Length::Calc` with
`outer_calc_only` gating), empty-element `:before` `background-image` and
`background-size: contain | cover` resolution, multiplied subtree `opacity` with
borderless `<input>` control painting, Material icon ligature mapping
(`chevron_right` to `›`), and positioned/stacking/grid-measurement optimizations
so both the Google News homepage and the 9,997-node `Headlines` Topic
destination page render in full styled layout without fallback across
`1280x800`, default `1100x727`, and `1024x768` viewports. Published as
[v0.9.22](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.22) at
`06ac47464f951bbf5ba7a1d1a35e27889ba70d4f`, passing CI, tagged release, and
public installer smoke verification (`v0.9.21` upgrade + no-op).
[Contract](docs/GOOGLE_NEWS.md) and [release notes](docs/RELEASE-v0.9.22.md).

## Previous release: v0.9.21

The release adds real `Target.createTarget`, `activateTarget` and
`closeTarget` through the native workspace owner. Blank targets are empty
documents; HTTP(S) navigation starts only after tab admission. Activation
selects the actual tab/pane/window and requests X11 focus; closure retires only
that tab's payload/routes. The last native tab cannot be closed through CDP in
this subset. Unsupported options and routes reject explicitly.

Focused checks, all20 final-version Rust/harness gates and all8 frozen JSPLAN
gates pass. The first packaged native target proof passes, with all eight images
inspected. Both complete reviewed WPT lanes remain static339/610/62 of1,011
and Window15/16 files,77/79 final subtests, with no new upstream passes.
Normal package/installer/updater, all13 native helpers, both Runtime proofs,
all8 layout proofs, original26/26 journeys and frozen worker controls pass;
all14 Runtime and36 layout images were inspected.

Published as [v0.9.21](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.21)
at `321e1e87e47e76102d5cc3a4d010acc24d3eff72`. All eight required exact-source
CI/hosting checks and normal tagged publication pass. The exact public curl
install/reinstall, worker/session/Boa/CSSOM/desktop/icon checks and actual
v0.9.20 update/no-op pass. The downloaded executable passes all13 existing native
helpers, both Runtime proofs, the new Target proof, eight layout proofs and
both frozen direct-worker suites. All58 additive public images were inspected.
The website installer delivers v0.9.21. Autoattachment, downloads, promise
awaiting, utility worlds and the unchanged full Playwright journey remain open.
The high-severity undici build-tool dependency alert remains unresolved; it is
not part of the Rust browser payload, and passing release checks do not resolve it.
[Contract](docs/TARGET_LIFECYCLE.md), [release notes](docs/RELEASE-v0.9.21.md) and
[public closeout](memory/logs/2026-10-26.md#v0921-public-release-closeout).

## Previous release: v0.9.20

v0.9.20 adds a bounded worker-backed main-world Runtime foundation:
generic evaluation/function calls, actual retained object handles, own-property
inspection and release. It uses the existing restricted page worker and its
unchanged cumulative limits. Remote debugging and effective scripting are both
required. This does not implement promise awaiting, utility worlds or ordinary
Playwright compatibility.
[Contract](docs/RUNTIME_AUTOMATION.md) and [release notes](docs/RELEASE-v0.9.20.md).

Focused realm/broker and actual restricted-child checks pass. Both authored
native/CDP proofs pass, including inspected newer-input/navigation images and
object/context identity across native detach/redock/closure. Frozen JSPLAN
retains all 364 outcomes. All nineteen local Rust/harness gates pass, retaining
existing assertions and limits. Both complete, reviewed WPT lanes retain
static 339/610/62 of 1,011 and Window 15/16 files, 77/79 final subtests.
Normal candidate packaging, installer/checksum, updater, worker selftests and
all thirteen existing native helpers pass. Both Runtime proofs also pass on the
packaged executable; all fourteen actual images were inspected. The eight
additional layout proofs and both frozen worker-control suites also pass.
Published as [v0.9.20](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.20)
at `28413873dc1c19cae537af9158899760c40dc7f7`. All eight required exact-source
CI/hosting checks and tagged publication pass. The public curl install/reinstall,
worker/session/Boa/CSSOM/desktop/icon checks and actual v0.9.19 update/no-op pass.
The public binary passes all thirteen existing native helpers, both Runtime
proofs, eight layout proofs and both frozen worker-control suites. All fourteen
Runtime and36 layout images were inspected. That installer verification delivered v0.9.20.
A separate same-source Dependabot build-tool update failed
`security_update_not_possible`; its undici dependency constraint remains unresolved.
This is not an all-observed-checks-green claim. See the
[public closeout](memory/logs/2026-10-25.md#v0920-public-release-closeout).

The active all-features goal explicitly includes real **reddit.com and
news.google.com loading and expected desktop appearance**. Faithful signed-out
reading comes first, with same-input reference comparisons and fresh packaged/
public live navigation. Neither site is complete.
[Acceptance targets](docs/SITE_COMPATIBILITY.md).

## Previous release: v0.9.19

Auto-width inline-block, inline-flex and inline-grid boxes reserve their actual
allocated height in the surrounding line. Enclosing borders and following blocks
no longer ignore painted children. Width selection, percentage definiteness,
baseline behavior and existing limits are unchanged.
[Frozen scope](docs/AUTO_INLINE_HEIGHT.md) and [release notes](docs/RELEASE-v0.9.19.md).

Retained pre-change assertions and an inspected public v0.9.18 native failure
precede the fix. Focused checks pass35 private and118 public groups in both
profiles, including27 new authored groups. Full final-version Rust/JSPLAN pass,
preserving all364 research outcomes. Complete, reviewed WPT measurements retain
339 pass /610 fail /62 unsupported of1,011, one new negative-margins match with
all338 prior passes and949 runnable cases preserved. Window remains15/16 files
and77/79 final subtests. This is not uniform improvement: four already-failing
comparisons worsen, and another failing case's reference now exceeds the fixed
viewport. No assertions, selections or limits are relaxed.
Normal package/install/updater, thirteen existing native helpers, eight additive
native/CDP proofs and both frozen worker suites pass; all36 additive screenshots
were inspected.

Published as [v0.9.19](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.19)
at `9179426360904f01ab3b4394f7699c7ba4c70da9`. All eight required exact-source
CI/hosting checks and the tagged release pass. Checksum-verified public install/
reinstall, worker/session/Boa/CSSOM/desktop/icons, actual v0.9.18 update/no-op,
thirteen existing public native helpers, eight additive native/CDP proofs and
both frozen public-worker suites pass; all36 additive public images were
inspected. That public installer verification delivered v0.9.19. A separate Dependabot build-tool
update failed with an unresolved undici dependency constraint; this is not an
all-observed-checks-green claim. See the
[public closeout](memory/logs/2026-10-23.md#v0919-public-release-closeout).
Full CSS/DOM/CSSOM/WPT and the formal MVP remain open.

### Previous v0.9.18 increment

v0.9.18 corrects scripted activation of painted empty, whitespace-only and
non-text anchors. Navigation uses the same clicked anchor's own post-handler
`href` and reconstructed document base, not a rendered text item. A selected
destination is checked before DOM edits, acknowledgements and observer results
commit. Cancellation, explicit script-navigation precedence, forms and existing
worker/resource limits are preserved.
[Scoped contract](docs/LINK_DEFAULTS.md) and [release notes](docs/RELEASE-v0.9.18.md).

Final-version full Rust and separate JSPLAN regressions pass, preserving all364
frozen research outcomes. Both complete, independently reviewed WPT selections
remain unchanged: static338 pass /611 fail /62 unsupported of1,011; Window15/16
files and77/79 final subtests passing, with no infrastructure failures or weaker
protections. Normal package/install/update checks, all thirteen existing native
helpers, six additive native/CDP proofs and both frozen worker suites pass.
All 28 additive screenshots were inspected.
Authored link controls do not add upstream WPT passes or denominators.

Published as [v0.9.18](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.18)
at `0d79fa66ae3e91de7aaf2c868f09589a3f898312`. All eight exact-source CI/hosting
checks and the normal tagged release pass. Checksum-verified public install/
reinstall, worker/session/Boa/CSSOM/desktop/icon checks and an actual v0.9.17
update followed by a no-op check pass. All thirteen existing public native
helpers, six additive native/CDP proofs and both frozen public-worker suites
pass; all 28 additive public screenshots were inspected. That installer verification
delivered v0.9.18. See the [public closeout](memory/logs/2026-10-23.md#v0918-public-release-closeout).
Full DOM/CSSOM/WPT and the formal MVP remain open.

### Previous v0.9.17 increment

v0.9.17 adds modern `element.style.setProperty`,
`removeProperty` and `getPropertyPriority` using the existing locked Rust Stylo
grammar and real DOM style attribute. Value/importance replacement, atomic
shorthand removal, receiver-first conversion and pre-commit resource admission
retain the existing worker and declaration limits.
[Frozen contract](docs/CSSOM_METHODS.md) and [release notes](docs/RELEASE-v0.9.17.md).

Focused local checks pass 28 public binding controls, 23 private declaration/
resource controls, three fresh restricted-child cases and one real retained
Init/lifecycle/click case. Independent production source review is complete.
These authored controls add no upstream WPT passes or denominator. Full
final-version Rust/JSPLAN regressions pass. Both complete, reviewed WPT lanes
retain static 338 pass / 611 fail / 62 unsupported of1,011 and separate Window
15/16 files with77/79 final subtests passing, with no infrastructure failures
or weakened protections. Normal local package/install/updater and all thirteen
existing native helpers pass. Physical/atomic1x/2x and the separate method-native/
CDP proofs pass; all sixteen actual screenshots were inspected. Both frozen
direct-worker suites retain all21 expected outcomes, including genuine failures
and timeouts, with confirmed owned cleanup.

Published as [v0.9.17](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.17)
at `6b3c36f37aaa33bc2941d7a5bfa1eed2d48cc73b`. All eight exact-source CI/hosting
checks and the normal tagged release pass. Checksum-verified public install/
reinstall, worker/session/Boa/CSSOM and desktop/icon checks, actual v0.9.16
update/no-op, all thirteen existing public native helpers, four separate public
geometry/method native/CDP proofs and both frozen public-worker suites pass.
All sixteen additive public screenshots were inspected. See the
[public closeout](memory/logs/2026-10-23.md#v0917-public-release-closeout).
That public installer verification delivered v0.9.17. Full CSSOM, empty-anchor
activation and F-003/F-005/F-016/F-026/MVP remained unfinished in that release.

### Previous v0.9.16 increment

v0.9.16 corrects definite-width outer allocation for ordinary inline-blocks
and normal-flow inline-flex/inline-grid containers in the Rust layout engine.
Measurement and painting share the same allocation: padding/borders
and signed margins count once, percentages use the containing content width,
and definite boxes keep their width when they overflow. Horizontal auto margins
resolve to zero in this normal-flow inline context.
[Scoped contract](docs/ATOMIC_INLINE.md) and [release notes](docs/RELEASE-v0.9.16.md).

Local verification: all 14 full Rust B gates and all 8 JSPLAN B gates pass, retaining all 364 frozen research outcomes (not 364 passes).
All 59 frozen authored control groups pass focused debug and release checks:
the original 40 plus 19 separately frozen addendum groups. Actual pre-change
assertion failures and original expectations are retained.
Local package/install/updater checks, all thirteen existing native helpers,
physical and atomic 1x/2x proofs, and both frozen direct/Browser worker suites pass.
Separately reviewed current-source WPT: 338 PASS / 611 FAIL / 62 UNSUPPORTED of 1,011 (19 new matches, no prior pass or runnable-case loss);
Window: 15/16 passing files and 77/79 passing final subtests, unchanged. Authored controls are not upstream passes.
The manually reviewed ratchet now protects 338 static passes and the same 949
runnable cases. Improvement is not uniform: `flexbox_order-box.html` remains
FAIL, with differing pixels increasing from 40,551 to 41,758; its auto-width
parent mismatch remains outside this definite-only change.

Published as [v0.9.16](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.16)
at `8ce13a3786501b376dbd594b07cacfddf3d604f6`. All eight exact-source CI/hosting
checks and the normal tagged release pass. Checksum-verified public install/
reinstall, worker/session/CSSOM and desktop/icon checks, actual v0.9.15 update/
no-op, both frozen public-worker suites, thirteen existing public native helpers
and the separate public physical/atomic 1x/2x native/CDP proofs pass. All twelve
layout screenshots were inspected. See [the public closeout](memory/logs/2026-10-23.md#v0916-public-release-closeout).
The installer follows the
[latest actually published release](https://github.com/pierce403/mgbrowser/releases/latest).
Auto/intrinsic sizing, tables, replaced elements and buttons retain their
existing scope. Flex/grid inner formatting and baseline algorithms are unchanged.
Full inline formatting, vertical alignment, bidi, floats,
CSSOM, empty-anchor activation and F-003/F-005/F-016/F-026/MVP remained unfinished
in that release.

### Previous v0.9.15 increment

v0.9.15 adds physical `justify-content:left/right` placement to the
existing bounded Rust flex/grid adapter. Reversing flex children does not reverse
the physical edge; columns pack at the top and grid ignores irrelevant flex
direction. Safe physical alignment in reversed flex containers is explicitly
unsupported until its overflow fallback can be represented correctly. RTL,
vertical writing and full CSS Box Alignment remain unfinished.
[Scoped contract](docs/PHYSICAL_JUSTIFY.md) and [release notes](docs/RELEASE-v0.9.15.md).

Full local debug/release workspace regressions, optional-chrome embedding,
dependency/tool checks and all 364 frozen JSPLAN outcomes pass. Fourteen private
and nineteen public geometry/pixel/hit controls retain their authored pre-feature
failure evidence. The independently reviewed complete static selection improves
from 317 to **319 PASS / 630 FAIL / 62 UNSUPPORTED of 1,011**, preserving every
old pass and runnable case. Only two original column reftests gain a zero-pixel
match; five other initially targeted cases still fail. The manual ratchet now
protects those two additional passes. Corpus, scorer and resource limits are
unchanged. The separate Window lane remains 15/16 passing files and 77/79 final
subtests, with its two genuine failures retained.

The normal package, fixture installer/updater, all thirteen existing native
helpers and the separate physical-layout native/CDP proof pass. Both frozen
worker-control suites pass through direct workers and the real Browser/HTTP host.
Published as [v0.9.15](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.15)
at `7e13cca45c525921a5072a00eab658cf2782d4e9`. Exact-source CI/site and the
normal tagged release pass. Public install/reinstall, worker/session and
desktop/icon checks, actual v0.9.14 update/no-op, both frozen public-worker
suites, all thirteen existing native helpers and the separate public-binary
physical-layout native/CDP proof pass. See [the public closeout](memory/logs/2026-10-23.md#v0915-public-release-closeout)
for the separate delivery receipts. The installer selects the
[latest actually published release](https://github.com/pierce403/mgbrowser/releases/latest).
This bounded release does not complete F-005/F-016/F-026 or the formal MVP.

### Previous v0.9.14 increment

v0.9.14 adds parser-backed modern `element.style` named reads/writes,
`cssText` and callable `getPropertyValue`, using the existing locked Rust Stylo
grammar and serializer. The DOM style attribute remains authoritative; this is
declared-value support, not computed style or the full style interface.
[Scoped contract](docs/CSSOM.md) and [release notes](docs/RELEASE-v0.9.14.md).

Focused local debug checks pass nine declaration, twenty public binding, nine
private quota/fatal and three fresh restricted-worker controls, plus a real
retained-worker Init/lifecycle/click control. The separate frozen JSPLAN suite
retains all 364 outcomes. Full local debug/release all-target regressions,
optional-UX embedding and existing tooling checks pass. The independently
reviewed complete local Window measurement reports
15/16 passing files and 77/79 passing actual final subtests, with two assertion
failures retained in `flex-valid.html`. The manually strengthened Window ratchet
protects the fifteen passing files; no assertion, input or resource limit is
relaxed. Authored controls add no upstream denominator or passes.

Published as [v0.9.14](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.14)
at `dfddb067b92bc56a06e721a99b183f56225f6177`. Exact-source Rust, JSPLAN,
both website score lanes and publication checks pass. The normal release,
checksum-verified public install/reinstall, delivered CSSOM/worker/session and
desktop/icon checks, actual v0.9.13 update/no-op, both frozen public-worker
suites and all thirteen existing native/CDP helpers pass. See the
[public closeout](memory/logs/2026-10-23.md#v0914-public-release-closeout)
for separate delivery evidence. The installer selects the
[latest actually published release](https://github.com/pierce403/mgbrowser/releases/latest).
Public style methods beyond `getPropertyValue`, indexed/enumerated interfaces,
constructors/prototypes, generic expandos, computed/rule styles and
`Element.style` forwarding remain deferred. F-016/F-026 and MVP remain open.

### Previous v0.9.13 increment

This release ships the fixed trusted `setup({output:false})` contributor mode
without injected JavaScript, changed harness/vendor bytes or larger resource
allowances. Five new authored controls and all sixteen original controls meet
their frozen expectations in both normal release-mode worker and separate real
Browser paths, preserving assertion failures, genuine timeout and native errors.
They add **zero upstream WPT passes**. Full local Rust and frozen JSPLAN gates
pass; the fresh complete static score remains 317/632/62 of 1,011. The packaged
installer/updater, all thirteen native helpers and both frozen worker suites
also pass. Published as [v0.9.13](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.13)
at `948e86206c23c0310d17dc286ac5107a15f1f434`. Exact-source CI/site, tagged
release, public install/reinstall, actual v0.9.12 upgrade/no-op, both five-new
and sixteen-original public-worker suites and all thirteen existing public-native
helpers pass. Public closeout log: [dated log](memory/logs/2026-10-22.md#v0913-public-release-closeout). See
[implementation and evidence](docs/WPT_HARNESS_OUTPUT_STATUS.md).
The website installer delivers the latest published release. See the
[v0.9.13 release notes and limitations](docs/RELEASE-v0.9.13.md).

### Previous v0.9.12 increment

This increment adds bounded, default-off typed Window testharness observation
for contributor test hosts. Results retain raw statuses, weak identities and
lossless UTF-16; completion waits for actual queued error/rejection settlement.
Only validated, charged parent records are accepted. Ordinary browsing cannot
enable the observer through a URL, markup or CDP.
[Contract](docs/WPT_OBSERVER.md) and [implementation scope](docs/WPT_OBSERVER_STATUS.md).

All sixteen frozen authored controls pass locally through both the normal
release-mode restricted worker and a separate real Browser/resource-broker host.
They add **zero upstream WPT passes**. Final-version regressions, fresh full
scoring, the packaged installer and all thirteen native helpers pass locally.
Published as [v0.9.12](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.12)
at `1d14f8b57e9a6743c32be4fc2aafa3811d121837`. Exact-commit CI/site and tagged
publication pass. Public install/reinstall, actual v0.9.11 upgrade/no-op, all
sixteen public-executable observer controls and all thirteen existing native
helpers also pass. Fresh WPT scoring reproduces 317 PASS, 632 FAIL and
62 UNSUPPORTED / 1,011. See the [dated log](memory/logs/2026-10-22.md).
The installer selects the [latest actually published release](https://github.com/pierce403/mgbrowser/releases/latest).
See the [v0.9.12 release notes and limitations](docs/RELEASE-v0.9.12.md).

### Previous v0.9.11 increment

This increment queues DOMContentLoaded and Window load as two genuine later
tasks after pre-parsed/preloaded classic sources. Readiness, event propagation,
checkpoints and mandatory admissions follow the shared existing work ledger.
Browser loading waits for actual load completion, not arbitrary queue idle;
typed bounded startup outcomes preserve initial errors across later clean work.
Strict modern v5 progress separates CDP commit, DCL, load and loading stopped.
[Lifecycle contract and limitations](docs/DOCUMENT_LIFECYCLE.md).

Published as [v0.9.11](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.11)
at `ba28b9c5471382bd8b1c254c1add6f4bd8734193`. Full local regressions,
exact-source CI/site and tagged packaging, public install/reinstall, actual
v0.9.10 self-upgrade/no-op and all thirteen packaged/public native helpers pass.
Receipts are in the [dated work log](memory/logs/2026-10-22.md).
The v0.9.11 checksum-verified public installer passed. This increment is not a
streaming parser, general event loop, new upstream pass or full WPT harness.
See the [release notes and limitations](docs/RELEASE-v0.9.11.md).

### Previous v0.9.10 increment

This release adds genuine later Window self-messaging: `postMessage`,
`message`/`messageerror` listeners and handler slots, cloned data, trusted origins
and noncancelable native events. Primitives, ordinary objects, arrays, sparse
holes, cycles and aliases are supported. Other builtins and nonempty transfer
lists fail explicitly; this is not full structured clone or cross-context
messaging. Native DOMException preserves Error identity and private branding.
[Messaging contract and acceptance](docs/WINDOW_MESSAGES.md).

Published as [v0.9.10](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.10)
at `6ee10072217d6ccc91a67b31486b1e10cbeb5de6`. Local full debug/release
regressions, restricted workers, fresh complete static WPT, exact-commit CI/site
and tagged packaging pass. The v0.9.10 public installer delivered that release;
fresh install,
reinstall, actual v0.9.9 self-upgrade/no-op and all twelve packaged/public native
acceptance helpers pass. Receipts are recorded in the
[dated work log](memory/logs/2026-10-22.md).
See the [release notes and limitations](docs/RELEASE-v0.9.10.md).

### Previous v0.9.9 increment

The v0.9.9 increment adds queued Window `unhandledrejection` and
`rejectionhandled` events with real Promise/reason identity, traced pending
payloads and weak post-notification membership. Frozen batches run in later
parent-issued tasks under the existing shared limits. Cancellation and later
handling never retract a notification's host diagnostic. Muted sources retain
no rejected payload; a persistent notice explicitly reports incomplete
observation. [Rejection policy and acceptance](docs/PROMISE_REJECTIONS.md).

Function timers remain real later parent-issued worker tasks, sharing the
existing cumulative limits. Startup was still **bundled** in v0.9.9, not a complete HTML
lifecycle. Cross-context messaging, string timers/intervals and the
typed testharness observer remain unfinished. Authored controls are not WPT passes.

[v0.9.9](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.9)
released at `af5d8fc3a8f14555520c07946c0c56c355921a01`. Its exact-commit
Rust/JSPLAN/site checks, tagged packaging, checksum-verified public install and
reinstall, all eleven packaged/public native helpers, and actual v0.9.8
self-upgrade/no-op verification pass. See the
[dated work log](memory/logs/2026-10-22.md) and
[release notes and limitations](docs/RELEASE-v0.9.9.md).

The v0.9.8 Window-error/five-argument `onerror` service remains. Proven local
errors preserve thrown-value identity; foreign/unknown sources and dynamic
compilation conservatively mute the whole realm. Fatal resource failures never
call page reporters, and no throw location is fabricated.
[Window error policy](docs/WINDOW_ERRORS.md).

v0.9.6 corrects classic external script loading (`<script src="...">`) with
typed parent-supplied sources, shared resource admission and explicit handling
of unsupported script attributes. The native **Performance Dashboard** (`F12` /
`Ctrl+Shift+I` → **Performance**, or `Ctrl+Shift+P`) and headless **CLI profiler**
(`mgbrowser --profile <URL>`) report completed browser paints, actual cache paths
and resource timings. Frame and computed-style caches share immutable data,
retain at most 16 MiB and 8 MiB of payload per Browser, and render uncached above
those bounds. RustyBuzz shaping has separate bounded caches and measured hit
counters. These are payload limits, not RSS ceilings or a scrolling-speed
guarantee. [Performance measurements and limits](docs/PERFORMANCE.md).

Pure-Rust Boa ECMAScript execution runs inline and classic external scripts by default
(`--disable-scripts` opts out), alongside bottom-left link hover URL previews,
**Open link in new tab** from the right-click context menu and **Ctrl+click** on
links. The freshly measured WPT selection retains all 24 original passing
flexbox reftests and covers the complete pinned **1,011-case flexbox markup
reftest selection**, with failures and unsupported cases retained. That separate
selection reports **319 PASS, 630 FAIL and 62 UNSUPPORTED / 1,011**, with
no errors, timeouts or crashes. Physical column justification adds two genuine
reference matches; all prior passes and runnable cases remain protected.
Timer and installed-layout fixtures are authored controls, not additional
upstream or JavaScript testharness passes. The separate Window selection reports
15/16 passing files and 77/79 passing final subtests.
[Scope and remaining gaps](docs/WPT.md).

Google News reading is substantially improved: bounded flex/grid layout,
positioned headers, clipping, inline SVG and JPEG thumbnails now render the
signed-out briefing and story columns. Rust Taffy supplies flex/grid sizing;
Mg still owns the DOM, measurement, painting and input. This is a reading-first
increment, not full News compatibility: author fonts, rounded corners and some
icons are missing; topic destinations can still fall back to readable flow.
Search, menus, account actions and personalization remain later work.
[Reading scope and evidence](docs/GOOGLE_NEWS.md).

Right-click a page and choose **Inspect element** (or **Open link in new tab**
on a hyperlink), press **F12** / **Ctrl+Shift+I**, or press **Ctrl+Shift+P** for
the **Performance** tab. The native read-only inspector shows DOM attributes, text and
painted bounds, bounded CSS, resource and script diagnostics, and live page-load,
render-cache and subresource profiling. This is not
the Chrome DevTools frontend or a JavaScript debugger. [Inspector guide](docs/INSPECTOR.md).

**Ctrl+T** opens a blank tab; **Ctrl+W** closes the current tab, and
**Ctrl+Tab / Ctrl+Shift+Tab** switches tabs. Drag tabs to reorder, detach into
native windows or form left/right page groups. Moves preserve the live page,
including form edits and its script realm. Initial limits: 16 tabs, four windows
and two groups per window. [Desktop scope](docs/DESKTOP_NEXT.md).

**Ordinary Playwright compatibility remains unfinished.**
Stable CDP targets and a failing pinned-client acceptance test are foundations,
not a claim that ordinary Playwright locators work.
The fresh ordinary-client probe, on public v0.9.21, fails target
auto-attachment/download initialization before title or locators. That probe
explicitly disables page scripts rather than assuming a default. The
[worker-backed Runtime foundation](docs/RUNTIME_AUTOMATION.md) ships in v0.9.20,
with packaged/public native execution and tab-move proofs. It is a synchronous
main-world subset, not ordinary Playwright or locator compatibility. Promise
awaiting, utility worlds and broader target/download behavior remain unfinished.
v0.9.21 adds real native create/activate/close under the
[Target lifecycle contract](docs/TARGET_LIFECYCLE.md), not autoattachment or
download initialization.
The next scoped increment requires both ordinary connection paths, actual
utility-world title and initialized blank-page creation/closure. The
[startup contract](docs/AUTOMATION_STARTUP.md) freezes genuine pre-navigation
waiting; permission/world/download design and the full unchanged client journey
remain open. This plan adds no browser capability or resource allowance.
[Playwright acceptance](docs/PLAYWRIGHT.md) and the
[signed-out News reading scope](docs/GOOGLE_NEWS.md) keep their remaining gates explicit.

Wheel scrolling now eases over 150 ms. Repeated input accumulates and reversing
responds immediately; clicks, keys and navigation stop motion at the visible
position. Keyboard/CDP scrolling stays immediate. This is not high-resolution
touchpad support or a guarantee of 60 fps on the software renderer.

About shows download progress with received bytes and percentage when the server
provides a total size. After an update installs, **Menu > About > Restart now** immediately launches the
updated binary and reopens committed tab URLs in one window. Saved settings/bookmarks and the
scripting preference carry over; unsaved edits, cookies and browsing history do
not; pane/window placement is not restored. Restart is always your choice,
never forced. [Update details](docs/UPDATES.md).

The single-row navigation bar groups **Back, Forward, Refresh and Bookmark** to
the left of the URL, with a **hamburger menu** on the right. The redundant browser/
page title row is removed; the window title remains. The star or **Ctrl+D** saves/removes the loaded page.
**Menu > Bookmarks** or **Ctrl+Shift+O** opens the local list, with open/remove
controls. Bookmarks survive restart; no account or sync is involved.
URL selection highlights just the visible URL text, not the whole address field.
[Bookmark details](docs/BOOKMARKS.md).

The browser now follows your desktop's display size, so controls and websites
are readable on high-DPI screens. **Menu > Settings > Size** offers System or
saved manual sizes from 75% to 300%. **Ctrl+plus/minus** changes size;
**Ctrl+0** restores System. Text is rasterized at the correct physical size,
not enlarged from a finished screenshot. [Sizing details](docs/APPEARANCE.md).

Browser controls now follow your desktop's light/dark preference. Open
**Menu > Settings** to choose **System**, **Light** or **Dark**; changes apply
immediately and are saved for the next launch. Page colors and the red plain-HTTP
warning stay unchanged. [Appearance details](docs/APPEARANCE.md).

Boa now runs page JavaScript by default (`--disable-scripts` opts out): modern
inline and classic external `<script src>` scripts, Promise checkpoints and retained click/submit handlers operate
on Mg's real Rust DOM. Mg keeps its own HTML parser, layout and renderer, with
Rust Stylo for CSS. No native JS backend or full Servo browser embedding.
[Scope and resource profile](docs/BOA.md).

Release packages must fit older builds' unchanged 8 MiB updater limit. Layout
and resource limits remain explicit; this does not
establish general CSS or arbitrary-site compatibility.

The installer selects the latest published release. Exact release and public-
installation receipts are recorded separately in the [dated work log](memory/logs/2026-10-22.md).

**Linux x86_64 / X11 or XWayland**, glibc 2.35 or newer. Install the
checksum-verified binary without sudo or Rust:

```sh
curl -fsSL https://mgbrowser.org/install.sh | bash
mgbrowser https://example.com/
```

[Download / release notes](https://github.com/pierce403/mgbrowser/releases/latest)
· [Website](https://mgbrowser.org) · [Inspect installer](install.sh)

### Web Platform Tests

Current-source results are recorded in [score.json](tools/wpt/score.json) and
the website's [freshly measured score](https://mgbrowser.org/#wpt).
The fixed selection contains **1,011 upstream flexbox reftests**. It is not the full WPT suite
or a JavaScript conformance score. The tests use the real Rust navigation,
resource-loading, painting and restricted script-worker code. [Method and commands](docs/WPT.md).
The website reruns the selection before every commit's Pages deployment and
publishes the [score and exact tested commit](https://mgbrowser.org/wpt-results.json).
The goal is more genuine passes, without hiding failures or losing old passes.
v0.9.2 completed all 24 tests in the initial cohort; their exact source files and
passing/runnable requirements remain separately immutable. The expanded lane
requires diagnostic-free real Browser painting and exact pixel relations.
Conservative prerequisite failures are not proof that every such image is
incorrect; both failures and unsupported protocols stay visible. Current-source website scores may
advance beyond an installed release; the report identifies the exact tested commit.
[Selection and review](docs/WPT_EXPANSION.md). General JavaScript testharness
integration remains a [separate milestone](docs/WPT_TESTHARNESS.md); the fixed
Window score lane below does not complete it.
The [bounded observer](docs/WPT_OBSERVER.md) now has a locally verified
implementation and sixteen frozen non-scoring controls; see
[scope and release evidence](docs/WPT_OBSERVER_STATUS.md). It is not a scored
JavaScript cohort, general WPT product integration or complete Window readiness.
The historical v0.9.11 public-prefix measurement remains prefix evidence only.

The [first genuine Window cohort](docs/WPT_WINDOW_PARSING.md) is separately
source-frozen: sixteen original declared-value parsing files with 79 prospective
subtests. Its source-only checker verifies selection/bytes/names, not execution.
Its [real-Browser runner](docs/WPT_WINDOW_RUNNER.md) now has a reviewed first
local baseline: **0/16 files passing; 0/79 actual final subtests passing**,
without infrastructure errors, timeouts, crashes or pending files. All fail on
the missing `style.getPropertyValue()` method, before CSS comparisons. The
[historical snapshot](tools/wpt/window/first-baseline.json) retains the exact
measured source and its pre-commit dirty status. The separate
[current Window score](tools/wpt/window/current-score.json) and
[exact-commit report](https://mgbrowser.org/wpt-window-results.json) retain the
16-file outcomes, actual final inventories and unknown partial totals separately
from 79 source-declared calls. They are not the static or installed-binary score.
Both full lanes rerun before every commit; CI checks scores and a manual Window
ratchet before staging either public report. The
[cold-Cargo measurement and continuous graph](docs/WPT_WINDOW_CI.md) preserve
all existing deadlines. Coupled CI/public verification is recorded in the log.
The historical runner contribution claimed no new upstream passes; browser-
feature gains are recorded separately above.

The installer uses `~/.local/bin` (override with `MGBROWSER_INSTALL_DIR`) and adds
a user-level application launcher and Mg icon. Follow its PATH instruction if
needed. Requires a DejaVu/Liberation font, or set `MGBROWSER_FONT` to a readable
TrueType/OpenType font file. `mgbrowser --help` lists controls and options.
Current project source and original artwork use the [Apache License 2.0](LICENSE).
Dependencies retain their own licenses. Published v0.1.0/v0.1.1 archives retain
their original MIT license. New releases include Apache-2.0, NOTICE and third-party
license texts/source links, including Boa's MIT option and MPL-2.0 for Stylo-related dependencies.

Installed builds check for newer versions on startup and daily while open, verify
checksums and test the new binary before replacement. Restart to use an update.
Menu > About shows the running build's version, compile time and source commit.
Use Menu > Check for updates or `mgbrowser --update` manually; disable background
checks with `--no-auto-update` or `MGBROWSER_NO_AUTO_UPDATE=1`.
See [updater behavior and trust](docs/UPDATES.md).

### Known limitations

- System size reads screen-global X11 desktop DPI, with 100% fallback. This is
  whole-browser sizing, not per-site page zoom or per-monitor Wayland scaling.
  Images retain their existing decoded resolution and limits.
- Hacker News and signed-out Google News desktop reading are narrow targets.
  News still has font/icon/corner differences and destination fallbacks. Mobile
  layouts, interactive News and account actions are not acceptance claims.
- Modern-web compatibility is poor. Google search → first result is not working.
- The auto-width inline height correction preserves the existing width choice
  and strut/bottom alignment; full shrink-to-fit, baselines, vertical alignment,
  bidi and float formatting remain incomplete.
- The v0.9.18 link-default correction requires the same connected anchor
  with a present resolvable href; full download, target, referrer and detached-
  anchor behavior remain outside this increment. It does not complete DOM or WPT.
- Boa-backed JavaScript integration runs inline and bounded classic external
  `<script src>` scripts by default (use `--disable-scripts` to opt out). Up to
  16 external sources participate within 32 eligible script elements, with a
  256 KiB per-source cap and a 1 MiB combined HTML/source cap. CSS, fonts, images
  and scripts share the existing 2 MiB, 32-request, ten-second loading allowance.
  Deferred sources run after ordinary sources; `nomodule` provides the classic
  fallback while modules remain unsupported. Async scripts, nonempty integrity
  metadata and `crossorigin` are skipped with diagnostics. External sources
  require UTF-8 and a supported JavaScript MIME type. The v0.9.7 release adds
  function-valued `setTimeout`/`clearTimeout`, not string timers or intervals.
  v0.9.8 adds conservatively muted Window errors; v0.9.9 adds bounded rejection
  notification. The v0.9.11 release separates DCL/load after pre-parsed/preloaded
  classic sources, not a streaming parser or dynamic-resource load barrier.
  Cross-context messaging and general JavaScript testharness execution remain
  unfinished; v0.9.12's trusted bounded observer is a separate contributor facility.
  ES modules (`type="module"`), dynamic script injection, fetch/XHR and a general
  browser event loop remain unsupported. No React/Vue browser-app compatibility
  is claimed.
- Script budgets remain cumulative: 1,000,000 opcodes, 1 MiB per source / 4 MiB
  lifetime source admission, 256 pending / 2,048 lifetime jobs and host tasks,
  and 32/64 MiB outstanding/cumulative requested worker allocation. Cancellation
  does not refund lifetime work. Sessions retain two seconds total active time,
  300 seconds absolute lifetime, 64 transactions and 32 MiB aggregate wire bytes;
  DOM and OS CPU/address-space limits also remain unchanged. These are per-worker
  limits, not GC/RSS measurement, complete cooperative budgeting or a global
  browser quota. Native work retains final OS/parent containment. Active detached
  listeners persist until removal/teardown.
- Pinned Boa may retain fatal callback arguments in its private VM until Context
  teardown. The browser discards terminal workers; library embedders must drop
  Fatal/Closed realms. Binding cleanup is not immediate whole-VM reclamation.
- Full CSS is not implemented. Flex/grid, positioning and stacking are bounded
  subsets; rounded corners, transforms and independently scrolling elements are
  not implemented. Stylesheets remain same-origin with no imports; `@font-face`
  is limited to bounded same-origin `.ttf`/`.otf` fonts. PNG, JPEG, first-frame GIF and restricted static SVG images are supported;
  foreign HTTPS images are fetched without cookies. Unsupported or blocked images
  remain placeholders. Dynamic resources are not fetched.
- Linux X11/XWayland is the supported GUI target. Cookies are memory-only.
- Navigation and script budgets apply per tab/worker, not as a whole-workspace
  memory or CPU quota. Ordinary Playwright remains unsupported.
- The restricted JavaScript worker is **not a sandbox for the browser as a whole**.
- Do not use this release for banking, sensitive authenticated browsing, or
  arbitrary hostile websites.

The preview is separate from the formal MVP, whose stronger gates remain open.
The component extraction separates the engines into reusable packages; this release
preserves the styled-document path described in [Hacker News scope](docs/HACKER_NEWS.md).
HTTP pages have a red title/address strip and an "HTTP: Not secure" label.
Ctrl+L selects the location; type a URL and press Enter. Re-running the installer
updates to the latest release. Restart any open browser windows after updating.
See [preview details](docs/RELEASE-v0.9.8.md) for manual install and uninstall.

## Components

| Package | Role |
| --- | --- |
| `mg-browser` | Desktop executable and platform integration |
| `mg-chassis` | Browser services and optional toolbar/UX |
| `mg-butane` | Boa embedding/policy and original interpreter test baseline |
| `mg-sparkle` | HTML, DOM, layout and software rendering |

Butane runs independently of the browser. Sparkle renders documents to pixels
without a window, and Chassis supports embedding with browser chrome disabled.
See the [architecture, examples and compatibility roadmap](docs/ARCHITECTURE.md).
V8/JavaScriptCore and Blink/WebKit replacement APIs, Tauri integration and the
ThermiteOS port remain future work.

See [JSPLAN.md](JSPLAN.md) for the proposed Butane roadmap: a Boa-first Rust
engine evaluation, modern React/Vue acceptance tests, V8-inspired optimizations,
academic references and separately gated embedding compatibility. The first
[isolated P0/P1 experiment](experiments/jsplan/README.md) compares original Butane
with Boa 0.22 using pinned tests and honest failure counts. The subsequent
[page integration](docs/BOA.md) uses an explicit process-contained profile, not
the original logical allocation report. Full P1 resource control, general task
and module loading, framework support and V8 compatibility remain open.

## Engineering background (pre-MVP)

A web browser written from the ground up in Rust, developed through reproducible experiments and open contribution.

**Status: pre-MVP research.** A native Linux browser loads HTML over verified HTTPS, draws text with Rust fonts, submits forms and follows links. Its initial CDP subset supports real automation. Boa page execution runs by default, creates usable controls and retains state for later click/submit handlers inside a restricted worker. The live Google goal remains incomplete and deferred. There is no general autoresearch executor yet.

```sh
cargo run --locked --bin mgbrowser -- https://example.com/
```

Requires an X11/XWayland display and a DejaVu/Liberation font file, or `MGBROWSER_FONT`. See [running and testing](docs/RUNNING.md) for controls, limitations, and repeatable local interaction checks.

For automation, add `--remote-debugging-port=9222` (or `0` for an available port).
The loopback CDP subset provides discovery, navigation, DOM inspection, input and
PNG screenshots; see [the protocol contract and example client](docs/CDP.md).
Full CDP support is the long-term target, not current compatibility.

### Historical original-engine work

The following records the preserved pre-v0.4 evaluator baseline, not the current
page backend or Boa's resource model. Original assertions still run through the
explicit `legacy-test-engine` test feature; they are not a production fallback.

The original interpreter includes bounded Function/eval and UTF-16 regular
expressions with RegExp and String matching/replacement/splitting, plus
for-in enumeration and switch control flow. Bounded explicit-state expression
parsing supports deeper grouping while mixed evaluator recursion has independent
default-stack regressions. Fixed-size allocation diagnostics and shared immutable
function code keep an authored large compiled factory within the unchanged
4 MiB budget. Prepaid array construction and moved argument snapshots now also
let six maximum-sized arrays and a real form fit below that cap. Formal parameters
keep their charged independent copies without paying again for the move into a
local binding; a separate large-parameter form also fits. A sole Function parameter
fragment now moves without redundant joining while real UTF-8 conversion stays
charged. Compact AST statements and capacity-aware storage accounting now let a
20,000-statement function fit while correctly charging holes and spare capacity.
Genuine Symbol primitives now support distinct property keys, registry lookup,
boxing, reflection and implemented coercion hooks, including fallible DOM string
conversion. Functions and native builtins now retain genuine prototype identity,
including inherited metadata and Symbol keys, construction and instanceof.
Six existing Error families now have genuine prototypes and instances, ordered
string conversion and bounded callback-free host diagnostics.
Generic Array.concat now preserves one-level spreading, inherited reads, holes
and identity, with distinct Array/Arguments branding and prepaid result storage.
Empty-only arguments snapshots now materialize on first read, preserving identity
and scope while avoiding unused objects. An authored 8,500-call page now creates
its real form under the same cap; observed snapshots still pay their full cost.
Fresh user-function defaults now also materialize only on an actual prototype
read; paid property metadata, unique identity and constructor backlinks remain
intact. An authored 4,800-function page now creates its form under the same cap.
Bound functions now preserve receiver/prefix ordering, target construction and
instance checks, with restricted metadata and prepaid bounded forwarding. An
authored bound callback creates a real form inside the restricted worker.
Nullish member failures now include bounded, redacted host-only context without
changing caught exceptions, evaluation order or frozen allocation/fuel checkpoints.
Retained page realms now dispatch real later click/submit handlers, preserving
closures, cancellation, stable node identities and versioned edits without
replaying startup. The parent validates post-handler projections and constructs
actual form/link requests; busy or failed activation is not silently accepted.
The existing cumulative fuel, 4 MiB allocation and process limits remain; retained
interaction adds explicit lifetime, transaction and wire bounds. See the
[page-session contract](docs/PAGE_SESSIONS.md).
Non-member native calls now receive undefined correctly, while shared EventTarget
listener methods apply their own nullish-to-Window rule. Host-only diagnostics
also identify the immediate producer category without tracing private source or
changing the observed expression's evaluation or resource costs.
Seven bounded Array callback methods now preserve sparse/inherited entries,
mutation, callback identity and reductions; borrowed methods work on existing
DOM collection snapshots. See the [callback contract](docs/ARRAY_CALLBACKS.md).
Five core constructor links and genuine primitive prototype payloads now work,
including direct/bound Number and Boolean construction. See the
[core intrinsic contract](docs/CORE_INTRINSICS.md).
Fixed parser operators now use static Rust strings, removing their real heap
buffers without changing grammar or limits. The [storage contract](docs/STATIC_OPERATORS.md)
and runnable `measure_ast_storage` example record controlled ownership evidence.
Bounded `Object.create` descriptors now support fresh data properties and genuine
getters/setters with original receivers, typed keys and property flags. The
[descriptor contract](docs/OBJECT_CREATE.md) and runnable `measure_object_create`
example record independent semantic and actual-allocation evidence.
The pre-extraction engine baseline passed 1,228 debug tests and 1,115 selected release checks,
along with 26 native and 26 external CDP journeys, including a handler-required interaction
sequence that cancels a link and first submit before reaching its real destination.
Authored forms
are tested through real worker, native and CDP paths;
this remains a small, opt-in language subset, not general web compatibility.

The last historical bounded Google attempt loaded the homepage and submitted its actual form
through the retained session. Search still has no actionable results: its first
failure is Ast 377,733 rejected after 4,135,770 accepted bytes against the unchanged
4 MiB cap. This response reports no unsupported descriptor error. The changed
response is not a controlled benchmark or proof of an earlier error's cause. No first
result or destination has been reached; further independently tested language,
browser API and storage-ownership work is needed.

- Website: https://mgbrowser.org
- [MVP and architecture plan](docs/MVP.md)
- [Feature specification and acceptance](FEATURES.md)
- [Next tasks](TASKS.md)
- [Autoresearch design](docs/AUTORESEARCH.md)
- [CDP automation and roadmap](docs/CDP.md)
- [Boa page execution and limits](docs/BOA.md)
- [Original JavaScript baseline and historical evidence](docs/JAVASCRIPT.md)
- [Retained page interaction](docs/PAGE_SESSIONS.md)
- [Contributing](CONTRIBUTING.md)
- [Agent instructions](AGENTS.md), [memory](MEMORY.md), and [skills](SKILLS.md)

## Direction

Own the browser's integration and original components, reusing reviewed Rust crates where useful. Build a useful document browser on Linux, expanding compatibility behind explicit acceptance gates. See the plan for the Rust dependency boundary and deferred decisions.

TLS uses the experimental rustls-rustcrypto provider. Stylo computes CSS, Taffy sizes bounded flex/grid contexts and Boa supplies page JavaScript. Fonts, PNG/JPEG/GIF and restricted SVG use Rust implementations with native backends disabled. Chassis fetches bounded same-origin CSS and policy-checked images; Sparkle has no network access. See [dependency policy](docs/DEPENDENCIES.md); run `cargo test --locked --workspace --features legacy-test-engine --all-targets` for modern and preserved-baseline tests. Full CSS and broad browser compatibility remain unimplemented. Boa scripting is enabled by default (`--disable-scripts` opts out) and requires supported Linux x86_64 isolation; it does not sandbox the whole browser.

## Website development

Open `index.html` directly, or serve the repository locally. After changing feature status or adding a daily log:

```sh
mkdir -p tmp
rustc --edition=2024 tools/site.rs -o tmp/site
tmp/site
tmp/site --check
```

Edit descriptive content in `index.html`; the marked status section is generated from `FEATURES.md` and log filenames. GitHub Actions checks it and deploys on every push to `main`. This keeps updates tied to recorded work rather than automatically inventing progress.

## Native Cloudflare website publishing

The canonical public build keeps its existing validation and Pages recovery.
Only after that artifact is validated (and releases published where required),
a repository-only CI token mirrors its public bytes into codex/cloudflare-static.
Cloudflare native Git builds publish main from /cloudflare after waiting for the exact canonical source artifact; credentials
stay in Cloudflare and previews are off. Source main and generated publication
commits are separate identities. A stale-main check and non-forced branch update
prevent older CI output from replacing newer source. No runtime, benchmark,
firmware, APK, or signing behavior is changed by this hosting-only migration.
Usage uses zone request metrics with no browser analytics.

Native production remains on main. The bounded build-time artifact wait requires
a matching source revision (or the canonical FrogAlert metadata-child receipt),
then verifies all public hashes. Missing/failed canonical output stops deployment
and retains the working version. The generated branch distributes public build
input only. No GitHub lookup is added to the deployed website.
