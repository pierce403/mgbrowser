# Desktop inspection, workspaces and Google News

Requested 2026-09-17. Native inspection and the bounded tab workspace shipped in
v0.8.0. Pinned Playwright control shipped in v0.9.29. Faithful Google News
reading remains open. Retain Rust-only implementation backends, verified
HTTPS, restricted page execution and existing regression assertions.

## Native inspection and diagnostics: T-019 / F-022

First increment: right-click a painted page element, choose Inspect element,
and open a Rust-native read-only inspector. F12 / Ctrl+Shift+I also open it.
Show the actual selected DOM identity, ancestors, attributes, text and painted
bounds. A separate Diagnostics section retains bounded stylesheet parse errors,
unsupported computed layout, resource failures and script execution failures.
Attribute source/line/column/node where available; report when entries are omitted.
Do not label a rendering fallback as supported CSS or discard all error detail
behind a count. Navigation invalidates stale selection and clears prior-page errors.

The first UI is an overlay, not the Chrome DevTools frontend. It has no debugger,
console evaluator, DOM/CSS editing, network waterfall or complete CSS audit.
No remote code is evaluated in the parent to supply an inspector feature.
Acceptance includes right-click selection, panel input isolation, scrolling,
navigation invalidation, light/dark and compact/scaled rendering, real CSS parse
locations and unchanged page pixels when closed. Preserve no-chrome embedding.

## Live tab workspace: T-020 / F-023

v0.8.0 implements ordinary tab groups that detach into native windows and
dock into left/right groups within a window. At most two visible groups per window,
16 tabs and four windows initially. The user was asked whether side-by-side pages
or desktop-managed window tiling was intended; this is the provisional former
interpretation, not vertical tab strips or arbitrary nested tiling.

One registry owns each Browser exactly once. Moving a tab moves that same live
object, retaining its form edits, history, scroll, document and isolated realm.
Each tab has its own LinuxScripts service. The host owns shared preferences,
bookmarks and one updater. Existing navigation and script limits remain per tab/
worker: the workspace's 16-tab cap is not a whole-browser memory or CPU quota.
Window creation failure and canceled drags cannot lose
a tab. Closing a tab invalidates stale loading results and cancels/reaps its
script child; existing HTTP threads finish under bounded transport timeouts,
not immediate socket cancellation. Other tabs survive.
Restart reopens committed web URLs in one pane of a new window. Unsaved
forms, cookies and each tab's navigation history are lost. Visits saved
in the profile remain available in History.

Acceptance: new/switch/close/reorder, Ctrl+T/W/Tab, detach/redock and left/right
drop previews through native input; state preservation; correct focused-pane
input at 100/125/200%; transactional failures and caps; final-window exit only.
CDP stays bound to stable tab identities, never silently following the active tab.
v0.8.0 exposes all live tabs through discovery and explicit attachment;
moving a tab retains its target and closing it invalidates that target's routes.
The [native workspace owner](TARGET_LIFECYCLE.md) gained protocol-driven
creation, activation and closure in v0.9.21. Automatic attachment followed
in v0.9.29.

## Pinned Playwright acceptance: T-021 / F-024

Run the [pinned client checks](PLAYWRIGHT.md) with unmodified
`playwright-core` 1.58.2 against the packaged browser. Both HTTP and
WebSocket connections must enumerate and create pages, navigate, read the
title, fill and submit a real form, capture its result, observe a missing
stylesheet's 404 and reject an unknown method. Closing the new page must
preserve the original. These checks disable page scripts, so they do not
establish JavaScript console or exception reporting. The separate headless
pipe suite uses the browser defaults and also tests downloads.

Do not execute injected/page JavaScript outside the restricted worker or rewrite
Playwright assertions to treat an unsupported method as success.

## Google News desktop reading: T-022 / F-025

See [GOOGLE_NEWS.md](GOOGLE_NEWS.md) for the refreshed live baseline, bounded
prototype evidence and production/resource review. v0.9.0 ships a bounded
reading increment using reviewed Taffy/JPEG dependencies, with public installer,
native home/link/Back and actual update/Restart verification. F-025 remains
in-progress because visual gaps and destination/interactive limits remain.

User confirmed this first milestone on 2026-09-17: a faithful signed-out reading
page first, interactions later. Target scripts-disabled desktop reading at 1280x800 and
1024x768. Use identical actual HTML/assets in Mg and a reference browser, then
fresh live navigation. Require recognizable header/briefing/story groups,
readable metadata and thumbnails, no overlapping critical content, aligned
scroll/link input, one served topic/story navigation and Back. News changes;
do not hardcode headlines, invent content or impersonate another browser.
Consent/challenge responses, if encountered, are a reported boundary.

Earlier baseline 2026-09-17: ordinary HTTPS returns HTTP 200 and server-rendered stories.
Actual Mg load: about 1.85 MB HTML, 987 nodes, 32 links, nine small admitted
stylesheets, zero images. The main inline sheet is 1,227,493 bytes, rejected by
the then-existing 256 KiB per-sheet cap. The first screen had overlapping menus and
expanded weather that pushes stories down. Main HTML's 8 MiB limit is sufficient.
One same-origin thumbnail redirected to gstatic and was JPEG: the old resource
origin policy and PNG/GIF/SVG-only decoders both rejected it.

The migration now includes bounded large-sheet admission, flex/grid/position/
overflow layout, reviewed foreign HTTPS image/cookie policy, Rust-only JPEG,
simple inline SVG, fit-content and two-stop backgrounds. Pure-Rust source/
feature/license checks and malformed-input/resource tests remain mandatory.
Aggregate/request/deadline caps were preserved, not removed to fit the site.

Search, account actions, personalization and full interactive Google News are
later gates. Current script-document admission is 1 MiB and external scripts,
fetch/XHR, timers and broad browser APIs remain absent. Static first-screen
acceptance does not complete JSPLAN, Google search or the formal Linux MVP.
