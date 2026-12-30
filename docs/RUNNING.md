# Running the research browser

The current target is Linux with an X11 or XWayland display. The application uses
Rust X11 protocol code and software-rendered pixels; it does not embed another
browser, a native UI toolkit, or a native font renderer.

```sh
cargo run --locked --bin mgbrowser -- https://news.ycombinator.com/
```

A readable font file is required. The browser tries DejaVu Sans and Liberation
Sans at common Linux locations. Set `MGBROWSER_FONT=/absolute/path/font.ttf` to
choose another file; this reads font data and does not call a platform font API.
The matching DejaVu/Liberation bold file is loaded when available. Set
`MGBROWSER_FONT_BOLD` to supply a corresponding bold face for a custom font.
Desktop and headless tabs reuse the regular and bold fonts loaded at
startup. Restart the browser to pick up changes to those files.

Use Ctrl+L to edit the URL, Enter to navigate, Tab to move between document input
fields, Enter in a field to submit its form, and the mouse to activate links and
buttons. Scroll with the wheel/Page Up/Page Down. Back, Forward, Refresh
and Bookmark icons sit left of the URL; the hamburger menu sits on its right.
The duplicate title row is removed. Alt+Left/Right navigates history;
Ctrl+R or F5 refreshes the loaded page, ignoring unsubmitted address edits.
Ctrl+D toggles a bookmark; Menu > Bookmarks or Ctrl+Shift+O opens the saved list.
See [bookmarks](BOOKMARKS.md). URL selection highlights only the displayed text.
Use Left and Right to move the caret and hold Shift to extend a selection.
Ctrl+A selects all, Ctrl+C copies, Ctrl+X cuts and Ctrl+V pastes.
Middle-click pastes the X11 primary selection into an editable field.
See [clipboard timing](#clipboard-timing).

Use Menu > Settings > Search engine to cycle through DuckDuckGo,
Google and Wikipedia. The address bar and the search form on
`chrome://newtab` both use that choice. The label and destination
update on open New Tab pages too. The input shrinks to leave
room for the Search button on narrow pages up to 520 logical
pixels wide. Typing a provider's full URL in the address bar
opens that address directly.

Type part of a built-in address such as `about:h` or
`mg://se` to see matches for History or Settings. Choose
the matching row with the arrow keys and press Enter, or
click it. The address bar shows the full `chrome://` address
after navigation. Pressing Enter without choosing a row
still submits the text you typed.

An open address bar menu updates when another tab changes
history or bookmarks. A highlighted suggestion follows its
address if it moves. If it disappears, the menu drops the
highlight and Enter uses the text you typed. Clearing history
keeps matching bookmarks.

All six choices fit above the status bar at the minimum
360 × 240 logical window size. In narrow windows the list
extends to the left of the address field. Clicking the border
of the list or Find bar leaves covered links and bookmarks alone.

Changing or dismissing the choices, opening Find or tabbing
into a page field cancels a press on a suggestion. Click again
once the new choices or page are visible. Dragging from a
suggestion leaves the page text underneath unselected.

Use Ctrl+F to search the page, F3 for the next match,
Shift+F3 for the previous one and Escape to close Find.
After a page change or zoom, Find and Select All use the
new layout even if the window has yet to repaint. A click
cannot select text left over from the previous page.

An explicit Unicode keysym in the X11 layout types its character
even when the scalar shares a number with a control key. This
includes fullwidth punctuation and supplementary characters.
Glyph coverage depends on the chosen font. The browser refreshes
the core X11 keyboard map when the server reports a change.
When Shift has no separate symbol it uses the same key's
unshifted symbol. ISO level switches and dead keys do not insert
characters on their own. XKB group selection, composition and
input methods remain outside this mapping.

Right-click and choose **Inspect element** or toggle DevTools with **F12**
or **Ctrl+Shift+I**. Use **Ctrl+Shift+J** for Console, **Ctrl+Shift+E** for
Network and **Ctrl+Shift+C** for the element picker. Escape cancels the picker.
When a browser dialog opens above DevTools, Tab and Enter operate the
dialog. Escape dismisses the dialog and leaves the dock open. Wheel
input over an open dialog or context menu leaves the Inspector at
its current row. If a narrow window would put compact DevTools over the
dialog, the dialog stays visible until dismissed. Activating the picker
moves focus to Elements.
See [Inspector controls and acceptance](INSPECTOR.md).

Ctrl+T opens a blank tab, Ctrl+W closes the active tab and Ctrl+Tab /
Ctrl+Shift+Tab selects the next/previous tab in its group. The tab strip appears
once tabs are used. Drag within a strip to reorder, outside a window to detach,
or to a window's left/right page edge to form side-by-side groups. Dropping onto
another strip docks into that group; Escape cancels a drag. The same live page
and script realm move without a reload. Limits: 16 tabs, four native windows,
two equal-width groups per window, no divider resizing or saved workspace layout.
Closing a window closes its tabs; the last window closes the application.
See [workspace scope and acceptance](DESKTOP_NEXT.md).

Since v0.7.2, wheel steps ease over 150 ms and repeated steps accumulate.
Reversing responds from the visible position. Clicking, keys (including Escape),
menus, navigation, resize and size changes stop animation. Keyboard and CDP
scrolling remain immediate. This does not add high-resolution touchpad gestures
or compositor rendering; frame rate still depends on software paint cost.

Plain `http://` URLs work as well as HTTPS. Since v0.1.1, the browser displays a red
title/address strip and "HTTP: Not secure" for a loaded HTTP page; the desktop
window manager still controls the outer decoration. Typing HTTPS in the location
field does not clear the warning until that page loads. Ctrl+L selects the whole
location from either the page or a form field; type a URL and press Enter.
Re-run the website installer to bootstrap automatic updates from v0.2.1 onward.
Menu > About mgbrowser shows version, compile time (GMT/UTC) and source commit.
Menu > Check for updates or `mgbrowser --update` checks and installs manually.
Installed builds check on startup and daily; restart to run the installed update.
About shows received bytes and a progress bar while downloading: a percentage
when the server supplies a size, otherwise an activity segment without a guessed
percentage. Verification/installation is a separate stage. Once installed, About
offers **Restart now**. It reopens the tabs in one pane of a new window.
HTTP and HTTPS pages reload. Built-in pages such as History reopen
locally. Blank tabs stay blank.
Unsaved edits, cookies and each tab's Back and Forward lists are lost.
Saved visits remain in the profile's History list. Restart is optional.
`--no-auto-update` or `MGBROWSER_NO_AUTO_UPDATE=1` disables background checks.
See [update behavior and trust](UPDATES.md), including persistent opt-out.

Menu > Settings offers System, Light and Dark appearance. System follows the
Linux desktop settings portal, with Light fallback when unavailable. The choice
is saved automatically and applies without restarting; web pages keep their own
colors and plain HTTP keeps its red warning. See [appearance](APPEARANCE.md) for
desktop support, XDG configuration and window-manager limitations.

Size in the same Settings panel defaults to the desktop DPI. It scales controls
and websites together, with sharp physical text rasterization. Ctrl+plus/minus
steps through 75..300%; Ctrl+0 restores System. Manual size is saved across
restarts. System uses screen-global X11 DPI with 100% fallback, not per-monitor
Wayland scaling or independent page zoom. See [sizing details](APPEARANCE.md).

## What it renders

HTML uses our bounded tokenizer/tree builder. A leading `<!doctype html>` or
the [HTML legacy-compat form](https://html.spec.whatwg.org/multipage/syntax.html#the-doctype)
selects the browser's default styles even on a page with no author CSS. Adding
an empty style no longer changes the body margin, paragraph layout or link
positions on those pages. Styled documents use Rust Stylo for computed CSS
and our tree-based block/inline/table layout, with bounded Rust Taffy flex/grid
sizing. Plain fragments with no style or resource input retain readable flow.
That flow also remains available if style computation or layout fails. Mg
does not implement full HTML quirks-mode selection.

Rustybuzz shapes text and fontdue rasterizes regular/bold faces. Chassis downloads
same-origin linked CSS and policy-checked PNG/JPEG/GIF/restricted static SVG images.
After an image chain crosses origin, it sends/stores no cookies on later hops,
including redirects back. Unsupported resources produce
placeholders and warnings; no CSS imports. Font loading is bounded to same-origin
TTF/OTF sources. Full CSS, general
positioning/stacking, font fallback and bidi layout remain incomplete. The
[Hacker News desktop scope](HACKER_NEWS.md) and [News reading scope](GOOGLE_NEWS.md)
are intentionally narrow. Boa-backed page JavaScript is enabled by default
(`--disable-scripts` opts out); see below. None of this implies modern-web compatibility.

HTTP(S) uses our own HTTP/1.1 transport and the selected experimental RustCrypto
TLS provider, with public trust roots and certificate verification. Cookies are
memory-only. HTML zero-delay refreshes are bounded. The script worker has a
restricted process boundary, but the browser's renderer/network do not. There is
no credential store, HTTP/2 or proxy configuration.

## Choosing a profile directory

Pass `--user-data-dir DIR` or `--user-data-dir=DIR` to keep desktop
preferences, bookmarks, browsing history, the open-tab snapshot and
local storage together. The files are `settings.json`, `bookmarks.json`,
`history.json`, `session.json` and `local_storage.json` directly in DIR.
For example, run `mgbrowser --user-data-dir "reading profile" chrome://newtab`.
Relative paths resolve against the starting working directory. A desktop
restart keeps the selected directory. An empty or missing value is an error.
Use UTF-8 paths for the command line and restart.

Without the flag the desktop uses `$XDG_CONFIG_HOME/mgbrowser` or
`$HOME/.config/mgbrowser`. Headless mode also honors a selected directory
for history and local storage. It reads the same bookmarks, settings
and previous session when it creates tabs, including when the browser
starts with no windows. It does not write the desktop's open-tab snapshot.
Cookies stay in memory. Downloads keep their own destination. The separate
`--profile` performance measurement exits before desktop startup.

Automatic saves leave `session.json` and `local_storage.json` in
place if the browser cannot read their format or they exceed the
file limits. The desktop shows **Could not save open tabs** if
the session write fails. Check the terminal for details, including
local storage errors. Keep a copy of any data you want to recover
before clearing it. The next change to the open pages or local
storage can be saved once the affected file is readable or removed.

### Browsing history

Press Ctrl+H or visit `chrome://history` to review saved visits.
Revisiting an address moves it to the top and increments its
visit count. History removes control characters from a title
and keeps the first 128 characters. If only whitespace remains,
it keeps the previous title. On a first visit it uses up to 128
characters from the address. Both History and Bookmarks retain
the full destination even when the displayed title is shorter.

On the History, Bookmarks and New Tab pages, each saved page
has a title link with its address below. The visit count comes
before the address in History and Recent History. Long lines
are clipped at the card edge. Find and Select All still include
the clipped text. Find does not scroll sideways to reveal it.

### Clearing saved browsing data

The History dialog's **Clear all** button requests the same profile
clear as Ctrl+Shift+Delete. Resizing a browser dialog keeps keyboard
focus on the same action and row if still visible. If the control
disappears, focus moves to **Close**. Check the focus ring before
pressing Enter.

When rows appear, disappear or change order in an open History,
Bookmarks or Downloads list, focus moves to **Close** and the dialog
drops pending clicks on the old list. After removing a visit or
bookmark, use Tab or the arrow keys to select another entry.
Pressing Enter a second time closes the dialog.

Press Ctrl+Shift+Delete in a desktop window to clear the history,
cookies, local storage, saved tab list and download list for the current
profile. This also empties the list of recently closed tabs across
the windows of this browser process, even if a file is busy.
Bookmarks, settings and files already downloaded stay in place.
The browser processes the request before a queued Ctrl+W can close its
tab. If a saved file could not be cleared, the notice names the affected
stores. Other clears still take effect. After releasing a busy file,
repeat Ctrl+Shift+Delete to retry. An open page can create new data.

### Reopening a closed tab

Press Ctrl+Shift+T to reopen the most recently closed page. The
browser keeps up to 32 addresses in memory. At the 16-tab limit,
close an unused blank tab and try again. The failed attempt leaves
the list intact. Closing a page adds its address to the front of
the list. Reopening it starts a new navigation.

### Restoring a saved session

Use **Restore session** in the menu or follow the restore link on
`chrome://newtab`. An idle blank or New Tab page can reopen the first
saved address. Other saved pages open in new tabs. The desktop
allows 16 tabs across all its windows.

If there is no room, close an unused tab and choose **Restore
session** again. The new tab page shows the remaining count.
This also works if you started the desktop with `--restore-session`
and explicit URLs that left too little room. The browser keeps
waiting addresses in memory until you open them, clear browsing
data or exit. The saved session file continues to track the
current pages. A failed page load still uses its tab.

While a tab waits for a new page, the saved session keeps the
address and title of the page still on screen. Pressing Escape or
receiving a download leaves that entry intact. A new document
replaces it. If you clear browsing data during the wait, pressing
Escape does not recreate the saved session.

### Downloads in multiple tabs

Open `chrome://downloads` or press Ctrl+J to check saved files.
Press Ctrl+J again to close the Downloads dialog. Ctrl+H
opens and closes History. Each shortcut closes only its own
dialog.

Desktop tabs in the same session share saved paths and failures.
While a link is loading, only its original tab shows it as pending.
Opening another tab does not copy that temporary row. The result
appears in the other tabs when the request finishes.

When a server suggests a filename in `Content-Disposition`,
quoted names can include semicolons. If the server supplies
both `filename*` and `filename`, Mg prefers a valid UTF-8 or
Latin-1 name from `filename*`. It falls back to `filename` if
the extended value cannot be decoded. Directory components
are discarded before saving.

Downloads can be up to 8 MiB each. The desktop creates a new file
and adds a number before the extension if the name is taken.
It tries the original name and numbers 1 through 999. Automation
using `allowAndName` requests an exact identifier as the filename.
If that name is taken the save fails. Neither mode overwrites an
existing file.

The manager keeps up to 64 entries, newest requests first.
It drops a finished entry before a request still in progress.
If a tab already has 64 requests waiting for a response or a
save, it reports that the queue is full. Wait for a request to
finish before trying again.

**Clear list** removes completed and failed entries across
desktop tabs. Active transfers continue and saved files stay
in place. The button appears only when an entry can be removed.
If a file finishes while the dialog is open, keyboard focus
moves to **Close**.

Ctrl+S saves the complete decoded page source in UTF-8.
Stylesheets, images and later script changes stay separate.
The desktop can save retained HTML up to 8 MiB. The default
automation profile retains up to 1 MiB. The Sources panel
shows at most 256 KiB. If the browser no longer has the
complete source, it reports the problem and writes no file.

## Auto-width atomic height acceptance

The bounded correction in [AUTO_INLINE_HEIGHT.md](AUTO_INLINE_HEIGHT.md) keeps
the existing auto-width choice and makes line-height measurement use the same
allocation as painting. It does not implement general shrink-to-fit or baselines.
Private real-Stylo/Scene controls and public geometry/pixel/hit tests live in
the two `auto_inline_height` test files. Preserve every existing sizing test.

Build the separate `auto_inline_height_server` and `auto_inline_height_smoke`
examples with the normal locked toolchain. `tools/auto-inline-height-smoke.py`
accepts a supplied packaged/public executable and explicit SHA/version/commit,
client/server SHA and font SHA; run it separately with `--scale 1` and `--scale 2`.
Its six fixed authored panels expose line borders and following-link placement,
including flex row/column, grid, vertical edges and a signed-margin strut control.
It owns its display/profile/server, checks native pixels before secondary CDP
boxes, follows two distinct links, and retains four actual PNGs per scale.
Those secondary CDP boxes are descendant-inclusive flow unions, not CSS border
rectangles. The signed panel's own border/advance is24px; its descendant extends
1px below it, so the documented CDP union is25px. Independent native pixels and
CSS unit assertions retain the24px boundary. See the dated log for the original
failed secondary oracle and the diagnostic confirmation before correction.
Exact HTTP/lifecycle/resource and cleanup assertions remain required; the old
thirteen helpers and six additive proofs still run separately. Retain and inspect
the old-public-binary failure, then the candidate/package/public images. Native
events exercise application handlers, not independent physical input; this is
not live-site, Playwright, full inline formatting or upstream WPT evidence.

## Experimental scripting

Each script transaction can send up to 256 changes to each of
`localStorage` and `sessionStorage`. At the limit, `setItem` can
still replace a pending write to the same key if the key has
not been removed and the replacement fits throughout replay.
Otherwise it raises `QuotaExceededError` and keeps the previous
value. See [Web Storage replay](PAGE_SESSIONS.md#web-storage-replay).

Boa scripting is enabled by default since v0.9.4. On Linux x86_64, it can also
be selected explicitly for fixture reproduction (`--disable-scripts` opts out):

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-boa --enable-scripts
```

Start the local fixture server described below first. Two inline scripts share
modern language state, and a Promise checkpoint creates the actual form, title
and status. Boa runs modern syntax and builtins against Mg's bounded real DOM,
then retains the realm for real later click/submit handlers. The bridge supports
startup callbacks and bounded Promise checkpoints, not a general browser event
loop. Parent-preloaded classic external scripts and, in the v0.9.7 increment,
function-valued `setTimeout`/`clearTimeout` are supported. String timers,
intervals, modules, fetch/XHR and script cookie access are not implemented.
The v0.9.10 baseline bundled startup in Init. Since v0.9.11, separate
parent-pumped DCL/load tasks run after pre-parsed/preloaded classic sources;
timers still require later polling. This is not streaming parsing or a dynamic
resource barrier. Most modern sites will still fail. [BOA.md](BOA.md) records the
current integration and explicit `boa-page-process-v1` resource profile.

Every script document uses a fresh worker with an empty environment, closed
inherited descriptors, Linux seccomp/resource limits and a two-second TOTAL active
parent budget across startup and later input, not a fresh deadline per click.
Retained sessions additionally have a 300-second absolute lifetime, 64 transactions
including initialization, and a 32 MiB combined wire budget. No automatic replay or
restart renews these bounds; see [the full session contract](PAGE_SESSIONS.md).
Unsupported isolation/platforms refuse execution. A worker failure or
rejected document retains the original page, including `noscript`; a valid partial
snapshot can still be applied while showing script errors. The status bar and
stderr distinguish completed, partial, rejected and failed worker results.
Each reported partial error also appears as an escaped `SCRIPT_DIAGNOSTIC` line,
so a first parser failure does not hide other missing capabilities in that response.
`SCRIPT_BOA` contains the modern engine report: cumulative opcode, source and job
admissions plus the actual worker's requested-allocation snapshot. The explicit
profile allows 1,000,000 VM opcodes, 1 MiB per source/4 MiB cumulative sources,
256 pending/2,048 cumulative shared job/task admissions, and 32/64 MiB outstanding/cumulative requests
to Rust's System allocator including its header/alignment. The latter is not GC
live-heap or RSS; it is sampled before reply encoding, while enforcement remains
active. Native builtin/parser/regex/GC work retains final OS/parent containment;
full cooperative resource control remains open. Repeated errors can report one
latched failure. The fixed report excludes source text and URLs and adds no page
API. `SCRIPT_DIAGNOSTIC` can contain page-supplied exception text or URLs:
escaping is not redaction, so keep raw live logs in ignored `tmp/`.
`--disable-scripts` explicitly selects the no-script path.

The local containment self-test requires no display and starts only owned children:

```sh
cargo run --locked --bin mgbrowser -- --script-worker-selftest
```

This checks denied worker capabilities, memory/CPU/wall/output limits and bounded
pipe exchange. It is not an audit of the whole browser or authorization to treat
it as production-safe.

For the timer increment, build the existing `journey_server` and `cdp_journey`
examples, then run `python3 tools/task-services-smoke.py /absolute/path/to/mgbrowser`.
It owns a private Xvfb/profile/server and tests the supplied packaged or installed
binary: startup/task/microtask order, canceled timers, timer-created controls,
retained handlers, real form submissions and destination navigation through
native input and the external CDP client. Its authored fixture is not a WPT test.
Timers consume the same 64 total session transactions and cumulative execution
bounds as input. The profiler and static WPT adapter do not wait for arbitrary
delayed tasks; full lifecycle/harness readiness remains separately unfinished.

The v0.9.10 candidate's equivalent authored self-messaging path is
`python3 tools/message-services-smoke.py /absolute/path/to/mgbrowser` after the
same example build. It requires the later native clone/event checkpoints before
retained controls exist, then completes unchanged native/CDP cancellation, form
and destination checks. It owns a private display/profile/server and verifies
exact inline source/request receipts, not a hidden resource-warning field or a
WPT result. See [the partial messaging contract](WINDOW_MESSAGES.md).

The original interpreter remains a research baseline with unchanged logical
4 MiB/fuel assertions. Worker/native reproduction of that baseline requires
`--features legacy-test-engine` at build time and explicit `--legacy-page-tests`
for browser journeys. Only that lane emits `SCRIPT_ALLOCATION`. Ordinary
`--enable-scripts` still selects Boa even in a feature-enabled test build; shipped
release binaries do not include the legacy selection flags. There is no fallback.
[JAVASCRIPT.md](JAVASCRIPT.md) preserves the original engine's historical contract.

## Repeatable local interaction check

The v0.9.17 declaration-method proof is separate from the
earlier fixtures. Build `journey_server` and `cssom_methods_smoke`, then use
`python3 tools/cssom-methods-smoke.py --help` for its explicit binary/version/
commit/SHA, client/server and font pins. It owns a private 1x display/profile
and emits a new ignored evidence directory. Real `load` and later click handlers
must use `setProperty`, `removeProperty` and `getPropertyPriority` before literal
native paint and distinct native/CDP destination requests can pass. It does not
use Runtime evaluation, add upstream WPT results or prove live-site support.
Packaged and public repeats remain separate gates. See [the frozen method
contract](CSSOM_METHODS.md).

In one terminal:

```sh
cargo run --locked --example journey_server
```

In another:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/ \
  --smoke-search 'Rust & café' --exit-after-smoke --evidence-dir tmp/local-journey
```

The browser opens a real window and drives the same click, text, and Enter
handlers used by desktop input. It captures its rendered frames while opening
the fixture form, typing a query, submitting it to the local server, and clicking
the first result heading. It exits nonzero if any required stage fails. These
are scripted application-handler checks, not independent physical keyboard input
or proof about Google's server behavior. The local pages are explicitly labeled
fixtures and contain no fabricated Google results.

With the same server running, exercise the script-built form and script redirect:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-redirect \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/script-journey
```

`/script-redirect` uses `location.replace('/script-home')`. `/script-home` creates
the actual query/hidden/submit controls with DOM methods and updates visible text
in a `DOMContentLoaded` callback. `/script-loop` is an explicitly local infinite
loop fixture: it should show a readable bounded-execution error and allow normal navigation
afterward. On a headless Linux host, prefix the browser command with `xvfb-run -a`.
The native script-redirect/form/result/destination journey passed under Xvfb on
2026-09-07; rendered frames were inspected.

### Historical original-engine journey evidence

The detailed fixture measurements below, through the Browser automation section,
record the pre-v0.4 original engine. Reproduce those exact allocation/fuel
assertions with the `legacy-test-engine` build feature and `--legacy-page-tests`
browser flag. They do not establish equivalent Boa accounting or complete web
compatibility. Current Boa evidence is tracked in [BOA.md](BOA.md) and the dated
work log; fixture identity is preserved across both test lanes.

`/script-dynamic` is a separate authored fixture with no static form controls.
It uses the original Function constructor to build the form and direct `eval`
to read a local variable. Use that path in the native command above or as the
CDP journey URL below to exercise dynamic compilation inside the same restricted
worker. JavaScript's `eval` does not imply support for CDP `Runtime.evaluate`.

`/script-regexp` likewise has no static controls. Original regex captures,
`lastIndex`, replacement and splitting create its usable form. Substitute that
path in either journey command to exercise the matcher through a real worker and
native/CDP input. Both paths passed on 2026-09-07, with rendered frames inspected.
`cargo test --locked --workspace --test js_regexp` runs the independent regex semantics and
resource-limit cases without a display or external JavaScript engine.

`/script-iteration` creates every control by enumerating own and inherited fields
with `for-in` and choosing input/button types with `switch`. Run it with the same
fixture server:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-iteration \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/iteration-journey
```

Its native and external CDP form/query/hidden-field/result/destination journeys
passed on 2026-09-07; rendered frames were inspected. Use
`cargo test --locked --workspace --test js_iteration` for independently authored iteration,
switch, mutation, scope and resource-limit cases. Enumeration has a bounded
snapshot policy and does not support DOM host objects; see [JAVASCRIPT.md](JAVASCRIPT.md).

`/script-expressions` creates every control through a DOM factory wrapped in
exactly 64 grouping pairs, exercising nested function parsing while expression
state remains pending. It is an independently authored local fixture, not a
website-script adaptation:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-expressions \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/expressions-journey
```

The fixture's actual-worker form-creation check and native/CDP
form-to-destination journeys passed on 2026-09-07; rendered frames were inspected.
The expression increment passed 251 debug tests and 141 selected release tests without increasing
thread-stack sizes, including mixed evaluator/helper recursion regressions.
Parser storage/work is bounded across nested functions, while source/token/node
and structural/AST-depth caps remain unchanged. Logical evaluation-depth guards
are tested, not a claim of production stack safety.

`/script-allocation` is a local storage-regression fixture with no static controls.
It builds a compiled DOM factory containing 9,999 harmless expression statements,
then calls it to create the form. The pre-sharing worker rejected the redundant
function-body copy; the fixture must complete within the same 4 MiB realm budget:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-allocation \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/allocation-journey
```

The shared-code increment completed this fixture with 3,745,970 accepted bytes,
including 137 bytes of per-instance function-code metadata. Native and external CDP journeys
submit the query/hidden field and reach the local destination; rendered frames
were inspected. That increment passed 288 debug tests and 178 selected release tests. Consult
the daily log for the baseline, final local checks and publication evidence.

`/script-arrays` is a separate authored storage fixture: it retains six independent
10,000-slot arrays with holes, checks their contents, then creates every form
control in the restricted worker. The baseline exhausted allocation before the
form existed; the prepaid-ownership increment completes under the same cap:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-arrays \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/arrays-journey
```

At that increment, the complete worker accepted 3,891,459 bytes and created the form without errors.
Native and external CDP journeys reach the local destination; rendered frames were
inspected. That increment passed 312 debug tests and 202 selected release checks. The seventh
maximum array still fails under the unchanged cumulative limit. See the daily log
for publication evidence; this local fixture is not Google acceptance.

`/script-bindings` is another authored fixture with no static controls. It calls
a form-building function with a generated 749,925-unit string. The real input and
independent formal copy remain charged; moving the copy into its binding no longer
adds a duplicate payload charge. At that increment, the fixed fixture completed with 3,681,962
accepted bytes under the unchanged 4 MiB limit:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-bindings \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/bindings-journey
```

That increment passed 327 debug tests, 217 selected release checks and all three exact CI journey
steps locally, including native/CDP submission and destination navigation for
this form. Native query and CDP destination frames were inspected. A larger real
copy still fails fatally; generic ingress/binding/catch and read charges remain.

`/script-sources` compiles and calls a form builder using a generated 749,925-unit
whitespace parameter fragment. A sole owned fragment now moves without an
unnecessary joined-buffer copy; source creation and UTF-8 conversion still pay.
At that increment, the unchanged fixture completed with 2,935,365 accepted bytes below 4 MiB:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-sources \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/sources-journey
```

That increment passed 344 debug tests, 234 selected release checks and all three
exact CI journey steps locally. Native/CDP paths submit its real Unicode query and hidden
field, click the local result and reach the destination; frames inspected.
Multiple source fragments still require a charged joined buffer, and the worker
negative control preserves fatal UTF-8 exhaustion and readable fallback.

`/script-ast` is the frozen AST-storage fixture. Its generated Function contains
19,998 harmless statements followed by 19 real form-building statements, with
no static form. Use the same native or external CDP journey:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-ast \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/ast-journey
```

Its pre-change worker failed AST admission before creating controls. At that
increment the unchanged fixture completed at 2,481,036 accepted bytes with real controls. Native and
external CDP paths submit its Unicode query/hidden field and reach the local
destination; frames were inspected. Smaller statement storage and capacity-aware
AST charges, including holes, preserve every limit. A repeated uncalled sparse
function still exhausts AST admission without handlers or later-script effects.
That increment passed all 368 debug tests, 258 selected release checks and all
three exact CI journey steps locally with 11 native and 11 external CDP destinations.

`/script-symbols` is the frozen Symbol-dependent form. Distinct identities,
symbol-key lookup/reflection, string-key filtering and registry lookup must work
before any control is created:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-symbols \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/symbol-journey
```

At the Symbol increment its unchanged missing-API baseline completed in the actual
worker at 57,954 accepted bytes. Native and external CDP paths submitted the
query/hidden field and reached the local destination; frames inspected. That
increment passed all 438 debug tests, 340 selected release checks and the three
exact CI journey steps locally (12 native and 12 external CDP destinations).
Ordinary Symbol-to-DOM conversion errors preserve
the mutation target and allow later scripts; fatal cumulative creation still
stops catch/finally/later execution. See JAVASCRIPT.md for exact scope and limits.

`/script-prototypes` creates its form only after checking genuine user/native
prototype identity, inherited metadata and Symbol keys, and function-valued
constructor prototypes:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-prototypes \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/prototypes-journey
```

At the typed-prototype increment the unchanged fixture completed at 78,118 accepted
bytes in the actual restricted worker. All 492 debug tests, 394 selected release
checks and three exact CI journey steps passed locally (13 native/13 external CDP
destinations). Its query/hidden field
submits normally and the actual local result is clicked; native query and CDP
destination frames were inspected. Exact legacy traversal limits and all caps
remain, with separate fatal depth and ordinary error/recovery checks.

`/script-errors` is the frozen Error-family form. The six exposed family prototypes,
inherited defaults, real TypeError instances and generic string conversion must
work before any query/hidden/submit control is created:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-errors \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/errors-journey
```

The unchanged authored fixture passes the focused actual-worker check at 76,751
accepted bytes with one completed script and no errors. Focused DOM/worker tests
also cover real Error text/title/navigation conversion, callback-free uncaught
diagnostics, ordinary recovery and fatal fuel/output-allocation checks. All 547
debug tests, 449 selected release checks and three exact CI journey steps pass
locally (14 native/14 external CDP destinations). Native/CDP Error-family forms
submit the real Unicode query and hidden field, then reach the local destination;
form and destination frames were inspected. Independent semantic/resource checks
pass with no limit changes. Publication evidence is in the daily log; authored
local success is not Google compatibility.

`/script-concat` is the frozen concat-built form. Dense and sparse concatenation,
inherited numeric reads, trailing holes, nested identity, UTF-16 and unchanged
source slots must work before any control is created:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-concat \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/concat-journey
```

The unchanged authored page passes the actual-worker check at 75,704 accepted
bytes, one completed script/no errors. Focused tests cover opaque DOM node identity
and actual text/title/navigation, Symbol conversion rejection, ordinary nullish
receiver recovery, and fatal result-length/element-copy limits. The daily log
records 604 debug tests, 506 selected release checks and all three exact CI
journey steps passing locally (15 native/15 external CDP destinations). Root
inspected the real query and destination frames. This is application-handler
and public CDP verification, not physical keyboard or Google acceptance.

`/script-empty-arguments` is the authored empty-snapshot storage fixture. It
completes 8,500 zero-argument calls without reading their arguments bindings,
then checks distinct snapshot identities, the original callee, Arguments brand,
Object.prototype parent, one explicit undefined argument and direct-eval reads.
Only after those checks does it create the actual query, hidden and submit controls:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-empty-arguments \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/empty-arguments-journey
```

The unchanged page now passes its actual-worker check at 2,317,555 accepted
bytes under the same 4,194,304-byte cumulative limit. Its old-worker baseline
stopped before creating any form at 4,194,254 accepted bytes, rejecting a
137-byte Runtime charge. These runs complete different amounts of work, so this
is not a controlled performance or process-memory benchmark. Only empty snapshots
are deferred; observed snapshots and all nonempty lists retain their real storage
and existing behavior. All 659 debug tests and 561 selected release checks pass
locally with unchanged limits. All three exact CI journey steps also pass locally,
with 16 native destinations and 16 external CDP successes. The new client journey
submits the actual Unicode query, hidden and submit fields, rejects stale nodes,
clicks the local first result and verifies a 1100×683 destination PNG and flattened
session. Root inspected the native query and CDP destination frames; owned
fixture/debugger ports were released. This verifies application handlers and the
external CDP path, not physical keyboard input or Google acceptance. The separate
post-change live checkpoint below still fails.

`/script-function-prototypes` is the authored default-prototype storage fixture.
It creates 4,800 fresh functions before checking metadata, unique defaults and
constructor backlinks, inherited-owner reads, construction/instanceof and old
prototype lifetime. It has no static form; only after those checks does it create
the actual query, hidden and submit controls:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-function-prototypes \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/function-prototypes-journey
```

The unchanged page passes its actual-worker check at 3,232,783 accepted bytes,
one completed script and no errors. Its old-worker baseline rejected Runtime 137
after 4,194,256 accepted bytes before any controls existed. Different completed
work makes those totals unsuitable for an equal-work performance or RSS claim.
Only the unused default object/backlink is deferred: the real own property and
its metadata remain, actual first reads admit storage once, and observed defaults
retain identity. An observed-default worker control still fails fatally at the
same 4 MiB cap, preserving earlier effects and bypassing handlers/later work.
Object.prototype.constructor and Array.prototype.constructor remain absent;
this storage change adds neither native backlinks nor full descriptor support.

All 721 debug tests and 623 selected release checks pass locally, including
30 DOM and 43 actual-worker groups; formatting, locked builds and the dependency
guard also pass. All three exact CI journey steps pass locally under unchanged
deadlines, with 17 native and 17 external CDP destinations. The new fixture submits
its actual Unicode query, hidden and submit fields, rejects stale nodes, clicks
the first local link and verifies the flattened session and 1100×683 destination
PNG. Root inspected the native query/ready-form and CDP destination frames; owned
servers exited and ports 7878/9222 were clear. These are application-handler and
external protocol checks, not physical input or Google acceptance. The post-change
live checkpoint below still fails; exact-SHA publication is recorded in the daily log.

CI follow-up: the documentation closeout run exhausted the old shared 50-second
deadline after 16 of 17 total CDP journeys, despite all component/release tests and
native journeys passing. At that increment, the 16 scripted CDP fixtures were split
into two groups of eight, each with its own browser, log, cleanup and 50-second
deadline. The original loop/fallback recovery stayed in the first browser before
onward navigation. All fixture commands, screenshots and assertions were retained;
browser/worker resource limits and individual native journey deadlines were unchanged.
This adjusted the aggregate test-harness schedule, not the engine's execution budget.

`/script-bound-functions` is the frozen bound-callable fixture. Calls, receiver and
prefix retention, rebinding, native targets, restricted inherited properties,
ordinary name/prototype fields, construction/instance checks and Symbol identity
must succeed before a bound DOMContentLoaded callback creates the actual query,
hidden and submit controls. There is no static form:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-bound-functions \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/bound-functions-journey
```

The unchanged authored page passes the focused actual-worker check with one
completed script, no errors or allocation rejection, and 104,479 accepted bytes:
Bootstrap 25,999 + Source 2,556 + Ast 49,886 + FunctionCode 1,652 + Runtime 24,386.
The old-worker baseline stopped at the first absent-bind TypeError, accepting
84,032 bytes with no form and no allocation rejection. These executions complete
different amounts of work; their totals are not a performance or process-memory
benchmark. Focused checks pass all 32 DOM and 46 actual-worker groups, including
bound Host methods/startup callbacks, Symbol conversion rejection, ordinary error
recovery and fatal 65-wrapper latching before target/catch/finally/later effects.
The same 4,194,304-byte realm cap and all other execution limits remain in force.
Full regression passes 788 debug tests/33 summaries and 690 selected release
checks/24 summaries. All three exact CI journey steps pass locally with 18 native
and 18 external CDP destinations.
The bound fixture submits its actual Unicode/hidden/submit controls, rejects stale
nodes, clicks the first local result and verifies the flattened session and a
1100×683 destination PNG. Main inspected native query and CDP destination frames;
owned test processes exited and fixture/debugger ports were clear. These checks
exercise application input handlers and public CDP, not physical input or Google.
Exact-SHA remote CI, Pages and HTTPS publication verification remain separate and
pending.

`/script-diagnostics` is an authored two-script diagnostic/recovery fixture with
no static controls. The first script preserves an earlier DOM effect, then fails
to resolve `null.appendChild` before evaluating its call arguments. The second
checks the unchanged caught exception string, evaluates an object key once
without coercing it, skips the failed assignment's RHS, and creates the actual
query, hidden and submit controls:

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-diagnostics \
  --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke \
  --evidence-dir tmp/diagnostics-journey
```

The frozen old-worker baseline and focused candidate worker check both complete
one script, report one error, retain one form and accept exactly 57,479 bytes:
Bootstrap 25,999 + Source 1,531 + Ast 23,299 + FunctionCode 128 + Runtime 6,522;
both regex phases are zero, with no allocation rejection. Earlier effects,
caught values, control creation and the same 4,194,304-byte cap are unchanged.
The new acceptance is the escaping host-only suffix
`[member operation=resolve-call-target base=null key=appendChild]`, not a new
rendering capability or performance improvement.

Only these annotated nullish-member failures receive the fixed, redacted context:
an operation, null/undefined base kind and allowlisted standard key or category.
The complete annotated runtime message is at most 256 ASCII bytes and does not
retain arbitrary keys, URLs, Symbol descriptions or Host handles. Caught code
still receives exactly `TypeError: property access on null or undefined`.
Other `SCRIPT_DIAGNOSTIC` lines can contain page-supplied text or URLs; escaping
does not redact them. Keep raw live logs in ignored `tmp/`. See
[JAVASCRIPT.md](JAVASCRIPT.md) for the vocabulary and propagation contract.
All 848 debug tests/35 summaries and 749 selected release checks/26 summaries
pass. All three exact CI journey steps pass locally with 19 native and 19
external CDP destinations. The diagnostic form submits its Unicode query and
hidden/submit controls, rejects stale nodes, and reaches the local destination;
the client verifies the flattened session and 1100×683 PNG. Native query and CDP
destination frames were inspected, and owned test services were stopped. These
checks prove preserved local behavior, not a new Google journey stage.

CI now schedules scripted CDP fixtures in three batches of 8/8/2, each with its own
browser, log, cleanup, 10-second readiness guard and 50-second deadline. The last
batch covers bound functions and diagnostics. All previous commands/assertions
remain, including the original loop/fallback recovery before onward navigation
in the first browser.
This adds bounded harness time for another fixture without changing any engine,
worker or individual native journey limit; all three updated batches passed
locally. Remote publication is verified separately in the daily log.

For the live target, use the same command with `https://www.google.com/`,
`--enable-scripts` and `--evidence-dir tmp/google-journey`. It uses the actual
returned form controls, actual heading links, and ordinary session behavior. A JavaScript/interstitial
response without results is a failed journey, not a pass. Keep public-network
checks manual and bounded; ordinary CI uses only the local fixture. The
2026-09-07 post-AST Google attempt submitted the real form. The homepage retained
26 items/one form and no allocation rejection. Search HTTP 200 still has no
items/forms, result or destination. Its first error is now `Symbol is not defined`;
a later script rejects Ast 387,844 after 4,078,595 accepted bytes, and the next
script repeats that failure. Two scripts complete with three errors overall.
The search frame remains blank and the journey exits 2. The earlier admission
failure is no longer first, but Google's acceptance goal remains unmet. Next is
genuine Symbol/property-key support and separate measured storage diagnosis;
that Symbol increment is now implemented and tested above.

The post-Symbol Google attempt also submits the actual form. Homepage HTTP 200
has no rejected allocation; search HTTP 200 remains blank with two completed
scripts/three errors. First is now `TypeError: prototype must be an object or null`,
followed by an AST rejection requesting 387,964 after 4,107,538 accepted bytes.
Exit 2, no actual result or destination. The message does not establish which
prototype value was supplied. Next is independent object/prototype correctness
and cumulative-storage work; real DOM events and timers are also still missing.

The post-typed-prototype checkpoint still reports that same leading TypeError.
Actual form submission works, but search HTTP 200 remains blank with two completed
scripts/three errors; Ast 387,500 is rejected after 4,107,727 accepted bytes and
the later script repeats that failure. Exit 2, no result or destination. The
generic correction has no observed benefit on the leading live diagnostic;
further builtin prototype and storage work requires independent authored cases.

The post-Error checkpoint moves to unsupported Array.concat as its first search
error. Homepage/form submission still work; search HTTP 200 remains blank with two
completed scripts/three errors, followed by Ast 387,620 rejected after 4,132,042
accepted bytes. Exit 2, no result or destination; blank frame inspected. The prior
prototype error is absent in this response, not a controlled benchmark or proof
of its original argument. Next is independently authored bounded concat support
and separate cumulative-storage diagnosis, with every execution limit retained.

The post-concat checkpoint still submits the real Google form with verified TLS
and ordinary cookies. Homepage HTTP 200 has 26 items/one form and no allocation
rejection (2,511,733 accepted bytes). Search HTTP 200 remains blank with two
completed scripts/three errors, now repeating a FunctionCode allocation rejection
after 4,194,294 accepted bytes, requesting 128 against the 4,194,304 limit. Exit 2,
no result/destination; blank frame inspected. Unsupported concat is absent in this
response, not a controlled benchmark. Next is independent cumulative-storage
ownership diagnosis without raised limits or adapting live page source.

The post-empty-arguments checkpoint again submits the actual form. Homepage HTTP
200 has 26 items/one form and no rejected allocation (2,505,994 accepted bytes).
Search HTTP 200 remains blank, with two completed scripts/three errors repeating
Runtime 128 rejected after 4,194,254 accepted bytes against the same 4,194,304
limit. Exit 2, no result or destination; blank frame inspected. No new live
journey stage completed. Continue independently measured storage/ownership work;
this changing response is not a controlled benchmark or a reason to raise caps.

The post-default-prototype checkpoint again submits the actual form with verified
TLS and ordinary cookies. Homepage HTTP 200 has 26 items/one form, three completed
scripts/seven errors and no rejected allocation (2,428,284 accepted bytes). Search
HTTP 200 remains blank with zero items/forms and two completed scripts/three errors:
first a non-callable-value TypeError, then Source 26,999 rejected after 4,187,629
accepted bytes against the unchanged 4,194,304 limit, repeated by the next script.
Exit 2/JOURNEY_INCOMPLETE; blank frame inspected, no result/destination or newly
completed live stage. The generic diagnostic does not identify a missing callable.
Continue independent language/builtin coverage and measured storage ownership;
this changing response is not a controlled benchmark or permission to adapt live
source or raise limits.

The single bounded post-bind checkpoint still submitted the actual Google form.
Homepage HTTP 200/title Google retained 26 items/one form, three completed
scripts/seven errors and no allocation rejection (2,429,821 accepted bytes).
Search HTTP 200/title Google Search remained blank with zero items/forms and two
completed scripts/three errors: first `TypeError: property access on null or undefined`,
then a Source request of 26,794 rejected after 4,191,219 accepted bytes against the
unchanged 4,194,304 cap, repeated by the next script. Exit 2/JOURNEY_INCOMPLETE;
the blank 03-search.png was inspected. No result, destination or new live stage
completed, and no live-source inspection, adaptation or retry occurred. These
changing responses do not establish that bind caused the prior diagnostic or
provide a controlled performance comparison. The full Google goal remains open.

The post-diagnostic checkpoint likewise submits the actual Google form but
renders no results. Its first search error is now
`[member operation=resolve-call-target base=undefined key=<string>]`; this identifies
the immediate operation only, not the undefined value's producer or missing API.
Homepage accepted 2,428,666 bytes with 26 items/one form and no rejection. Search
accepted 4,191,219 before rejecting Source 26,789 under the unchanged 4,194,304 cap;
it completed two scripts with three errors and zero items/forms. Exit 2 and an
inspected blank search frame leave the result/first-link/destination gate open.
There was no live-source inspection, adaptation or second attempt.

The post-retained-event checkpoint completes two later activations on Google's
actual homepage and submits its real form with verified TLS. Homepage HTTP 200
has 26 items/one form, five completed scripts/five errors and 2,429,689 accepted
bytes at startup; the retained activations raise that total to 2,432,977. Search
HTTP 200 still has zero items/forms, two completed scripts/three errors: the same
undefined method-call target, then Source 27,142 rejected after 4,192,013 accepted
bytes against 4,194,304. Exit 2/JOURNEY_INCOMPLETE and an inspected blank frame:
no result or destination. There was one bounded attempt, without source inspection
or adaptation. This is an observed response, not a controlled performance comparison.

## Browser automation

Enable the experimental Chrome DevTools Protocol subset explicitly:

```sh
cargo run --locked --bin mgbrowser -- https://www.google.com/ --remote-debugging-port=9222
```

Discovery is at `http://127.0.0.1:9222/json/list`; the page WebSocket is
`ws://127.0.0.1:9222/devtools/page/page-1`. Port zero chooses an available port
and prints its address. Debugging is disabled by default and grants local clients
control of the page. See [CDP.md](CDP.md) for commands, limits, and the external
Rust fixture client. This is not yet full DevTools/Playwright compatibility.

For the scripted local fixture, start the server, then launch the browser with
both flags (on an unused debugger port):

```sh
cargo run --locked --bin mgbrowser -- http://127.0.0.1:7878/script-home \
  --enable-scripts --remote-debugging-port=9222
```

Run the independent client in another terminal:

```sh
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-home tmp/cdp-script-journey.png
```

The same client can navigate that scripting-enabled browser to the regex,
iteration or grouped-expression fixture:

```sh
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-regexp tmp/cdp-regexp-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-iteration tmp/cdp-iteration-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-expressions tmp/cdp-expressions-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-allocation tmp/cdp-allocation-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-arrays tmp/cdp-arrays-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-bindings tmp/cdp-bindings-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-sources tmp/cdp-sources-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-ast tmp/cdp-ast-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-symbols tmp/cdp-symbol-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-prototypes tmp/cdp-prototypes-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-errors tmp/cdp-errors-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-concat tmp/cdp-concat-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-empty-arguments tmp/cdp-empty-arguments-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-function-prototypes tmp/cdp-function-prototypes-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-bound-functions tmp/cdp-bound-functions-journey.png
cargo run --locked --example cdp_journey -- \
  ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-diagnostics tmp/cdp-diagnostics-journey.png
```

This checks the real DOM-created form, Unicode input, hidden field, result click,
destination response and PNG through our public CDP endpoint. The previously
implemented script-home/loop recovery, dynamic, regex, iteration, grouped-expression, shared-code, prepaid-array, parameter-copy, source-ownership, compact-AST, Symbol, typed-prototype, Error-family, concat, empty-arguments and default-function-prototype
journeys passed on 2026-09-07. It does not use
`Runtime.evaluate`: CDP Runtime/Debugger are still unimplemented despite the new
page interpreter. The bound-function native/CDP journey also passes, as recorded
above. The diagnostic fixture journey also passes. Stop only the
fixture/browser processes you started.

## Validation

For retained interaction, start `journey_server` and use the authored
`/script-events` fixture. Its valid destination cannot be reached without actual
later handlers and retained state:

```sh
target/debug/mgbrowser http://127.0.0.1:7878/script-events --enable-scripts \
  --smoke-events --exit-after-smoke --evidence-dir tmp/event-journey/native
```

The native application-handler driver enters Unicode text, activates a canceled
anchor, cancels the first submit, edits the moved input, then submits proof on the
second attempt and clicks the handler-updated result. It is not independent
physical mouse/keyboard input. The external client runs the same acceptance through
the public protocol against an owned browser with remote debugging enabled:

```sh
target/debug/examples/cdp_journey ws://127.0.0.1:9222/devtools/page/page-1 \
  http://127.0.0.1:7878/script-events tmp/event-journey/destination.png
cargo test --locked --workspace --features legacy-test-engine --test page_events --test boa_page_events --test boa_pages --test page_projection --test script_session --test boa_worker
target/debug/mgbrowser --script-session-selftest
```

CI also requires zero `/event-trap` requests and exactly two successful event
search/destination requests across native and CDP runs. Canceled updates emit
DOM.documentUpdated and invalidate old CDP node IDs without a fake page load.
Selftests cover real restricted children and manager cleanup; simulated elapsed
validation charges test cumulative accounting, not two seconds of real CPU work.
No new CDP commands or Runtime evaluation are exposed.

The Linux workspace tests require `Xvfb` on `PATH` for the two-client
X11 clipboard roundtrip. The test starts a temporary server with TCP
disabled and connects both clients to the display number it receives.
It runs even when `DISPLAY` is unset and leaves the desktop's clipboard
and primary selection alone. A missing server fails the test.
To run just this check, use
`cargo test --locked -p mg-browser --lib x11_clipboard_and_primary_roundtrip_between_two_clients`.

Only one external text paste can be pending at once. A new paste
supersedes it, including a middle click using text the browser owns.
Each conversion has its own reply window so a late reply cannot
complete a newer paste or Paste and go. The browser keeps its
selection owner window throughout. Check overlapping requests,
timeouts and text fallback with
`cargo test --locked -p mg-browser --test clipboard_requests`.

### Clipboard timing

The desktop applies text it already owns before the next keystroke.
For an external paste, keep the same tab, document, field and selection
while the other application supplies the text. Changing the destination
or editing the field can cancel the transfer. Retry at the new position
if needed. This also applies to Paste and go and to changes made with CDP.

```sh
cargo fmt --all -- --check
cargo test --locked --workspace --features legacy-test-engine --all-targets
cargo test --locked --workspace --features legacy-test-engine --release --lib --test js_expressions --test js_allocation --test js_arrays --test js_bindings --test js_sources --test js_ast_storage --test js_static_operators --test js_static_operator_limits --test js_symbols --test js_symbol_keys --test js_symbol_limits --test js_prototypes --test js_prototype_limits --test js_errors --test js_error_limits --test js_concat --test js_concat_limits --test js_empty_arguments --test js_empty_arguments_limits --test js_function_prototypes --test js_function_prototype_limits --test js_bound_functions --test js_bound_function_limits --test js_diagnostics --test js_diagnostic_limits --test js_call_receivers --test js_producer_diagnostics --test js_producer_limits --test js_array_callbacks --test js_array_callback_limits --test js_core_intrinsics --test js_core_intrinsic_limits --test js_object_create --test js_object_create_limits --test js_dom --test script_worker --test page_events --test page_projection --test script_session --test modern --test boa_worker --test boa_pages --test boa_page_events
mkdir -p tmp
rustc --edition=2024 tools/check-dependencies.rs -o tmp/check-dependencies
tmp/check-dependencies
```

For the original Butane default-stack regressions, also run

```sh
python3 -B tools/test_check_butane_stack.py
python3 -B tools/check_butane_stack.py
python3 -B tools/check_butane_stack.py --release
```

Four unit-test parents in the pinned JSPLAN source select pre-extraction
`js::runtime::` paths. A zero-match child still exits successfully. The
separate check uses Cargo's current library test executable and selects
each child directly by its present name. It verifies the child flag,
removes `RUST_MIN_STACK` and requires a unique passing result within the
original five-second getter or fifteen-second depth deadline. The
workspace test summary alone cannot confirm these bodies ran.

For retained AST storage, build and explicitly run the standalone measurement
example (ordinary example test harnesses do not run `main`):

```sh
cargo build --locked --example measure_ast_storage
timeout 15s target/debug/examples/measure_ast_storage
```

Its fixed 23 authored cases measure retained allocator requests, clone ownership
and final-drop cleanup in one thread. Twelve harmless cases also compare the
runtime's AST allowance; diagnostic/producer sources are parse-only. This is
requested storage, not RSS or a general autoresearch executor. CI runs this
example separately after building it; the original pre-change probe is preserved
with the hashes in the daily log. See [STATIC_OPERATORS.md](STATIC_OPERATORS.md).

For fresh-object descriptor storage, explicitly run the public eight-case guard:

```sh
cargo build --locked --example measure_object_create
env -u RUST_MIN_STACK timeout 5s target/debug/examples/measure_object_create
```

The fixed authored sources prepare identical realms before each measurement
window. The guard compares getter-only versus setter-pair storage, owned ASCII
keys and UTF-16 value copies, and checks complete realm-drop cleanup. It requires
successful descriptor support; the old unsupported behavior cannot pass. Actual
requested allocation sizes and logical Runtime charges are reported separately,
not as allocator usable sizes, peak memory or RSS. The measurement windows and
comparison gates preserve the frozen probe; only its public header and mandatory
support assertion differ, apart from formatting. CI runs this five-second guard
alongside the unchanged AST guard after building examples. Ordinary example test
harnesses do not run its `main`; this is not a general autoresearch executor.
See [OBJECT_CREATE.md](OBJECT_CREATE.md) for the bounded contract.

The unit/integration checks cover parser behavior, Rust font painting, verified
local TLS handshakes and rejection cases, HTTP framing, redirects, cookie scope,
UI/CDP state transitions, original JS syntax/evaluation, DOM mutation and actual
restricted worker children. Consult FEATURES.md and the daily log for dated
end-to-end evidence and remaining acceptance gates. Fixture success is not
language conformance or public-site compatibility.

For a focused expression-parser check, run `cargo test --locked -p mg-butane --lib syntax`
and `cargo test --locked --workspace --test js_expressions --test script_worker`. The release
command above also exercises the library and real worker children; these tests
do not increase the native thread-stack size. Passing language cases alone does
not replace the native/CDP fixture journey or the bounded live-site gate.

## Historical original-engine fixture records

The following measurements describe the original evaluator. Reproduction of
their allocation/fuel checkpoints uses the explicit legacy test lane described
above, not the production Boa profile. These records are retained without
weakening their assertions or claiming equivalent engine accounting.

### Call receiver and immediate producer fixture

The independently authored `/script-producers` page first encounters a missing
property, then requires correct detached native receivers before creating its
search form. On c05ba38 it remained readable but created no form: the second
script reported Call receiver contract failed. Candidate acceptance uses the
unchanged source, actual restricted worker and the existing native/CDP clients:

```sh
cargo test --locked --workspace --test js_call_receivers --test js_producer_diagnostics --test js_producer_limits --test script_worker
target/debug/mgbrowser http://127.0.0.1:7878/script-producers --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke --evidence-dir tmp/producers-native
target/debug/examples/cdp_journey ws://127.0.0.1:9222/devtools/page/page-1 http://127.0.0.1:7878/script-producers tmp/producers-cdp.png
```

Start the owned fixture service and debugging browser as documented above; 9222
is an example chosen port. CI uses a fresh port and finite process deadlines.
The first error must retain its exact member block and append
`[producer kind=missing-property key=length]`. The corrected second script creates
the real form and the clients submit it, click the first local result and reach
the fixture destination. This is not a Google result or a new CDP command.
At that increment the preexisting `/script-diagnostics` fixture's exact checkpoint
stayed 58,273 bytes; its nullish local binding appends `[producer kind=binding]`.
Array.reduceRight registration later adds exactly 156 Bootstrap bytes, making the
checkpoint 58,429. Core constructor backlinks add another measured 725 bytes,
making it 59,154; all non-Bootstrap phases remain unchanged.

## Array callback and borrowed DOM collection fixture

The independently authored `/script-array-callbacks` page requires all seven
callback methods, then borrows Array.prototype methods on existing DOM collection
snapshots to create a real form. On c858a6f its unchanged source retains readable
fallback but creates no controls because Array.map is unsupported. It now creates
one form with zero errors at 93,783 accepted bytes at the callback increment.
Core backlinks add only 725 Bootstrap bytes, bringing this fixture to 94,508
under the unchanged 4 MiB cap.
See [ARRAY_CALLBACKS.md](ARRAY_CALLBACKS.md) for ordering, sparse/inherited values,
mutation, Host presence and explicit limits; this does not add live collections.

```sh
cargo test --locked --workspace --test js_array_callbacks --test js_array_callback_limits --test js_dom --test page_events --test script_worker
target/debug/mgbrowser http://127.0.0.1:7878/script-array-callbacks --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke --evidence-dir tmp/array-callbacks-native
target/debug/examples/cdp_journey ws://127.0.0.1:9222/devtools/page/page-1 http://127.0.0.1:7878/script-array-callbacks tmp/array-callbacks-cdp.png
```

Start the owned fixture server and debugging browser as documented above; 9222 is
an example, while CI chooses a fresh port and keeps finite deadlines. Verify the
Unicode query, hidden source and submit field, actual first local result and
separate destination, not just a screenshot or created control. At the callback
increment, 1,041 debug/928 selected release tests and 22 native/22 CDP journeys passed.
Counts exclude the repeated default-stack child summary inside the resource suite.
These fixtures prove local behavior only; the actual Google result gate remains open.

## Core constructor and primitive-prototype fixture

The independently authored `/script-core-intrinsics` page requires five original
constructor backlinks, three genuine primitive-prototype payloads and direct/bound
Number/Boolean construction. It recovers constructors from ordinary values and
builds actual query, hidden-source and submit controls. Its frozen b3f8fd3 worker
baseline remains readable but has no form and reports Original constructor
backlink required. The candidate completes one script with zero errors at 84,741
accepted bytes under the unchanged 4 MiB cap. The precise language/resource
contract and acceptance status are in [CORE_INTRINSICS.md](CORE_INTRINSICS.md).

```sh
cargo test --locked --workspace --test js_core_intrinsics --test js_core_intrinsic_limits --test js_dom --test page_events --test script_worker
target/debug/mgbrowser http://127.0.0.1:7878/script-core-intrinsics --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke --evidence-dir tmp/core-intrinsics-native
target/debug/examples/cdp_journey ws://127.0.0.1:9222/devtools/page/page-1 http://127.0.0.1:7878/script-core-intrinsics tmp/core-intrinsics-cdp.png
```

Start the owned fixture service and debugging browser as documented above; 9222
is an example, while CI selects a fresh port. Require the real form fields, first
authored result and separate destination, not merely a created control. This is
local fixture verification, not a Google result or additional CDP command.

## Static operator storage fixture

The frozen `/script-static-operators` page generates 14,500 binary statements in
a Function before creating every form control. The old worker rejected its AST
before controls existed; static operator ownership completes it at 4,053,180
accepted bytes under the same 4 MiB cap. No grammar or evaluator change is involved.

```sh
target/debug/mgbrowser http://127.0.0.1:7878/script-static-operators --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke --evidence-dir tmp/static-operators-native
target/debug/examples/cdp_journey ws://127.0.0.1:9222/devtools/page/page-1 http://127.0.0.1:7878/script-static-operators tmp/static-operators-cdp.png
```

Start the owned server/debugging browser as above; CI chooses a fresh debugger
port. All four CI blocks pass locally with 24 native/24 external CDP destinations,
including Unicode query/hidden fields, actual local first result, stale-node
rejection, flattened session and 1100×683 destination PNG. The submit button is
unnamed. The larger-body control still fails fatally before any form or later
script. Root and a reviewer inspected fresh frames; owned services were reaped.

Full debug/release totals are 1,145/1,032, excluding two repeated child summaries
per profile. Earlier fixture allocations in this document are historical
checkpoints, not promises of unchanged AST charges. The diagnostic worker now
accepts 58,734 after removing exactly 420 operator-buffer bytes from AST/total;
other phases remain fixed. See [STATIC_OPERATORS.md](STATIC_OPERATORS.md) for
frozen sources, measured clone/storage controls and all unchanged limits.

One post-change Google attempt still renders no result: homepage/real form work,
but search HTTP 200 reports unsupported Object.create property descriptors first,
then Ast378,301 rejected after 4,128,478 accepted against 4,194,304. Exit2 and an
inspected blank frame; no first result/destination or new required live stage.
No live source inspection/adaptation or retry. Publication is a separate gate.

## Object.create descriptor fixture

The frozen `/script-object-create` page requires descriptor defaults, typed
Symbol accessors and inherited getter/setter receivers before it creates any
controls. Its old worker completes no script and creates no form, reporting
unsupported descriptors at 69,723 accepted bytes. The unchanged candidate fixture
completes one script with no errors or rejected allocation at 75,451 bytes:
Bootstrap 26,880 + Source 1,861 + Ast 33,702 + FunctionCode 256 + Runtime 12,752.
These are different completed workloads, not a performance comparison. The
existing 4 MiB allocation cap and all execution/worker limits remain unchanged.

Start the owned fixture server and scripting-enabled debugging browser as above;
9222 is an example unused port, while CI chooses a fresh debugger port:

```sh
cargo test --locked --workspace --test js_object_create --test js_object_create_limits --test js_dom --test script_worker
target/debug/mgbrowser http://127.0.0.1:7878/script-object-create --enable-scripts --smoke-search 'Rust & café' --exit-after-smoke --evidence-dir tmp/object-create-native
target/debug/examples/cdp_journey ws://127.0.0.1:9222/devtools/page/page-1 http://127.0.0.1:7878/script-object-create tmp/object-create-cdp.png
```

Both native application-handler and external CDP journeys submit the actual
Unicode query and hidden `source=fixture` control using the unnamed submit button,
click the first authored local result and reach the separate destination. Fresh
query/destination frames were inspected. All four CI journey blocks pass locally:
25 native and 25 external CDP journeys, including retained checks with exactly
two searches, two destinations and zero trap requests. Full debug passes 1,193
tests across 51 targets; selected release passes 1,080 across 40 targets, excluding
repeated owned-child summaries. These are local gates; exact remote publication
remains pending. See [OBJECT_CREATE.md](OBJECT_CREATE.md) for deliberate exclusions
and the public allocation guard above for independently reproducible storage checks.

One subsequent bounded Google attempt exits 2. Its HTTP 200 homepage has 26 items,
one form, five completed scripts/five errors and 2,383,102 startup bytes without
allocation rejection. Two retained activations complete and the actual form
submits. Search returns HTTP 200 but zero items/forms, three completed scripts and
two errors: first Ast 377,733 rejected after 4,135,770 accepted against the
4,194,304-byte cap, then the same latched failure. Unsupported descriptors are not
reported in this response, but changing inputs do not establish controlled
causality. The inspected search frame is blank: no result, destination or new
required live stage. There was no live-source inspection, adaptation, retry or
cap change. The ignored original log is `tmp/google-object-create-journey.log`,
SHA256 `007776cf479ee05eb13b673c61dcffacad0d560c5d2040188b454580971025e6`.
