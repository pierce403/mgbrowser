# mgbrowser v0.9.35 Experimental Preview

Publishes the project's social sharing preview. This is a website feature:
**nothing about browsing changes from v0.9.34**. The release exists because every
feature added to `main` is published as a versioned release, so the build that
the updater offers matches the current source.

Linux x86_64 / X11 or XWayland, glibc 2.35 or newer. Rust 1.91.1, locked
dependencies, Apache-2.0 license, and pure-Rust implementation backends (zero
C/C++ bindings).

## Changes

- **Social sharing preview (`index.html`, `assets/og-preview.*`)**: links to
  [mgbrowser.org](https://mgbrowser.org/) carry static Open Graph and Twitter
  large-image metadata and a 1200 x 630 burning-magnesium Mg card, with alt text
  and an explicit Experimental Preview label. No JavaScript, tracking or
  rendering dependency is added. Website CI checks the metadata and the image.

## Unchanged since v0.9.34

- Browser engine, desktop interface, updater, installer, third-party dependency
  versions and features, worker isolation, and every resource limit. The
  executable differs only in its version and build identity (compile time and
  source commit in Menu > About).
- Pinned WPT static reftests (`558 PASS / 391 FAIL / 62 UNSUPPORTED` of `1,011`)
  and Window declared-value tests (`16/16` files, `79/79` final subtests).
- The v0.9.34 limitations still apply. `<video>`/audio streaming, account
  sign-in, full ECMA-402 locale tables, and F-016 / F-025 / F-026 / F-027 /
  formal MVP completion remain open.

Exact-source CI, release publication, and public installer/updater receipts are
recorded in `memory/logs/2026-12-30.md`.
