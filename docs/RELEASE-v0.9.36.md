# mgbrowser v0.9.36 Experimental Preview

Pages lay out much closer to the CSS specifications, and the desktop keeps your
tabs, history, downloads and pasted text more reliably. This release publishes the
whole feature stack that had been waiting in pull requests. The pinned static Web
Platform Tests selection rises from 558 to 706 passes out of 1,011, with every
earlier pass kept.

Linux x86_64 / X11 or XWayland, glibc 2.35 or newer. Rust 1.91.1, locked
dependencies, Apache-2.0 license, and pure-Rust implementation backends (zero
C/C++ bindings).

## Page layout and rendering

- **Flex containers** use definite sizes, height limits, flex basis, aspect ratios
  and percentage gaps correctly, and reversed lines start at the right edge
  (#8, #12, #23, #28, #34, #47, #48, #51, #124, #127, #130, #137).
- **Inline content** aligns by its text baselines, tall lines keep links clickable
  only where they are painted, and lines break and measure consistently (#18, #19,
  #20, #21, #22, #24, #42, #43, #44, #53, #122, #129, #135, #136).
- **Margins** between ordinary blocks and their wrappers collapse, including around
  floats (#11, #125, #139).
- **Tables, controls and anonymous items** lay out inside flex and grid containers
  without lost captions, cut-off cells or a panic (#10, #13, #38, #39, #65).
- **Box edges** match between paint, clipping and link targets (#17, #49).
- **Plain HTML** keeps browser default styles after edits, content before a late
  `<body>` tag stays inside it, and links below a short body stay reachable
  (#9, #14, #16).
- **Images**: WebP `<picture>` sources load, document images load before
  decorations, and photos clip to rounded corners (#27, #32, #33, #35). Inline
  SVGs size to their row and skip empty images (#40, #45).
- **CSS**: standard `mask` properties paint, explicit `writing-mode: horizontal-tb`
  is accepted, and Unicode `text-overflow` values and invalid shadow opacity no
  longer cause faults (#7, #99, #100, #128).

## Page scripts and automation

- Event propagation stops and passive listeners follow the DOM rules, and Web
  Storage stays consistent at the 256-operation limit (#25, #26, #110).
- CDP clients survive interrupted reads, can clear a viewport override, activate the
  right tab, replace selected text at the input limit, and hear about downloads that
  cannot be saved (#30, #59, #64, #80, #97).

## Desktop

- **Your data**: `--user-data-dir` now holds settings, bookmarks, history, tabs and
  local storage together. Clearing browsing data finishes before a tab closes and
  reports failures. Unreadable session and storage files are kept instead of being
  overwritten (#58, #63, #106).
- **Tabs and restart**: closed and saved tabs stay available until they really
  reopen, the visible page stays in the saved session while a tab loads, and blank
  and built-in tabs stay local on restart (#101, #103, #104, #105, #107).
- **History** stays readable after a restart and keeps useful titles. When it reaches
  its existing 2 MiB file limit, the oldest visits are dropped (#55, #113, #115).
- **Downloads** keep their own rows across tabs, report failures everywhere, survive
  clearing the list, and keep quoted and international file names. Ctrl+S saves the
  complete page source (#82, #85, #87, #92, #132).
- **Typing and paste**: paste goes to the field that asked for it, a paste that does
  not fit leaves the field alone, backward selections keep their active end, and
  keyboard layout changes and dead keys are handled (#67, #68, #69, #70, #83, #84).
- **Dialogs, Settings and Inspector**: keys and clicks go to the visible dialog, and
  resizing or refreshing a list no longer redirects Enter or a click to another
  command (#74, #76, #77, #78, #81, #88, #94).
- **Search and suggestions**: New Tab uses the selected search engine, suggestions
  fit small windows and stay current across tabs, and Find refreshes after navigation
  (#91, #112, #117, #118, #119, #121, #133).
- **Memory**: tabs share parsed fonts, and Find, highlights and word movement no
  longer copy whole pages of text (#86, #89, #90, #109).
- **About** shows the right commit for branch and worktree builds (#73).

## Security updates

- rustls 0.23.46 in the browser (#5).
- The website build tool moves to wrangler 4.155.0 for undici 7.30.1 (#6). This does
  not affect the browser.

## Tests and internal changes

Shared code, test fixtures, CI checks, development build settings and documentation:
#15, #29, #36, #37, #41, #46, #50, #52, #54, #56, #57, #60, #61, #62, #66, #71, #72,
#75, #79, #93, #95, #96, #98, #102, #108, #111, #114, #116, #120, #123, #126, #131,
#134, #138. CI now also runs the packaged browser with pinned Playwright.

## Unchanged since v0.9.35

- Updater, installer, worker isolation and every resource limit.
- The separate Window declared-value tests pass 16/16 files and 79/79 final subtests.

## Known limits

- The static selection still has 243 failures and 62 unsupported cases. Vertical
  writing, general table layout and full intrinsic sizing remain incomplete.
- The v0.9.34 limitations still apply. `<video>`/audio streaming, account sign-in,
  full ECMA-402 locale tables, and F-016 / F-025 / F-026 / F-027 / formal MVP
  completion remain open.

Exact-source CI, release publication, and public installer/updater receipts are
recorded in `memory/logs/2026-12-30.md`.
