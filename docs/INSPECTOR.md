# Native inspection

Right-click page content and choose **Inspect element**, or toggle the panel
with **F12** or **Ctrl+Shift+I**. Native DevTools work without a remote
debugging port. Opening the panel leaves the page script setting unchanged.
The [six-panel workspace](RELEASE-v0.9.24.md) extends the original
read-only Inspector from v0.8.0.

## Focus and controls

**Ctrl+Shift+C** starts the element picker and moves focus to Elements.
**Escape** cancels the picker. With a browser dialog or context menu open,
**Escape** dismisses that surface first. The dock stays open. **Tab** and
**Enter** operate the dialog, and typing or pasting leaves the covered
Console and filter fields unchanged. Wheel input leaves the Inspector at
its current row. If resizing makes the dock switch to a compact overlay,
the browser dialog stays on top until dismissed.

While History or a context menu covers the Inspector, its toolbar
keeps the selected button. After Escape, Enter activates that same
button. The active tab stays underlined. The Console and filter
show a caret only while they take keyboard input.

Drag the right dock's divider to resize it down to 320 logical
pixels. Narrow tabs use shorter names. Console and Network show
counts when they fit. Under Application, **Clear Cookies** appears
on the Cookies tab when it fits beside the section buttons.
Widen the dock if the button is hidden.

## Panels

**Elements** shows the selected DOM node, ancestors, attributes, text
and painted bounds in viewport-relative CSS pixels. Use the style field
to edit inline declarations. Navigation or document replacement
invalidates stale selections.

**Console** (**Ctrl+Shift+J**) shows retained script and resource failures
and diagnostics from the stylesheet and rendering passes. Long entries
are bounded. CSS diagnostics include source locations where available.
Missing layout behavior can still occur without a diagnostic. Submitting
a Console command can start a restricted Boa worker even on a static page.
Breakpoint debugging and heap snapshots remain outside this interface.

**Sources** shows available source text. **Network** (**Ctrl+Shift+E**)
lists requests and retained response details. **Application** shows
session cookies, security information and resources.

The **Performance** section opens directly with **Ctrl+Shift+P**. It shows page
load phases, resource/script costs, the last completed Browser paint and actual
cache/worker accounting. `mgbrowser --profile URL` provides the headless CLI
report. See [measurement and cache bounds](PERFORMANCE.md) for interpretation.

## Acceptance

Run the dialog input tests and the native fixture on the selected build.

```sh
cargo test --locked -p mg-browser --test devtools_dialog
cargo test --locked -p mg-chassis --lib narrow_dock_keeps_application_controls_separate
cargo build --locked --example inspector_smoke
bash tools/inspector-smoke.sh /absolute/path/to/packaged/mgbrowser
```

The helper uses its own Xvfb, ephemeral local fixture server and temporary HOME/
XDG directories. It tests right-click selection, all six tabs, panel
input isolation and fresh navigation. The fixture includes a missing
stylesheet and a script that throws in the restricted worker. Check the
Console images for these diagnostics at
100% and 200% in light/dark themes. Inspect its saved PNGs as well as assertions.
Repeat with the public-installed executable before marking the feature shipped.
No-chrome embedding must remain unaffected.
