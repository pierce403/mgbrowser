# Rust dependency policy

## Reusable Rust implementations: clarified 2026-09-16

Existing Rust crates are acceptable for browser functionality, not just utility
code. "From the ground up in Rust" does not require reimplementing an available
Rust CSS parser, style engine, layout algorithm or decoder. Servo-origin crates
such as Stylo are candidates, not automatically approved dependencies.

The selected implementation and its active transitive dependencies must not bind
to or compile C/C++ browser, JavaScript, font, image or crypto backends, whether
dynamically or statically linked. Review the pinned target/features, source,
build scripts, licenses and relevant tests before adoption; project reputation
or a Rust API is not evidence that this boundary or our acceptance tests pass.
Record build-time code generators separately from runtime implementations.
The existing OS/std interface exception below remains unchanged.

This permits scoped crate reuse, not an incidental whole-engine replacement.
The policy clarification itself did not install Stylo; the separately authorized
HN implementation adopted the configuration below. A subsequent explicit user
request authorizes the Boa-backed page lane in [BOA.md](BOA.md), with its reviewed
profile and separate release gates. The original evaluator remains a test
baseline. Upstream tests complement, not replace, Mg integration/resource tests.

## Adopted 2026-09-07

This browser is a testing and research project, not a production browser. The user explicitly accepts building on experimental rustls-rustcrypto, including the opportunity to discover and help resolve upstream bugs. This does not authorize weakening certificate/hostname validation or silently substituting native cryptography.

| Component | Current configuration | Boundary |
| --- | --- | --- |
| TLS | rustls 0.23 with explicit rustls-rustcrypto provider; provider revision 70f76c039e587192688af18a80d5d6435dedaf22 | Defaults disabled; std, TLS 1.2 and provider zeroization selected. No ring, aws-lc-rs, OpenSSL or native-tls fallback. |
| Font parsing/rasterization | fontdue 0.9, defaults disabled; Rust ttf-parser transitively; pure-Rust WOFF1 (`flate2` `rust_backend`) and WOFF2 (`brotli-decompressor` 5.0.3, defaults disabled, `#![forbid(unsafe_code)]`) SFNT reconstruction | No FreeType, CoreText, DirectWrite, `woff2` C++ or other native font backend. |
| Text shaping | rustybuzz 0.20 with std and defaults disabled | Rust shaping implementation, no HarfBuzz C bindings. |
| CSS computation | stylo 0.21.0, defaults disabled, servo feature only; imported as style | Rust selector/cascade/computed-value engine, with Mg DOM adapter. No Gecko, SpiderMonkey or Servo browser embedding. Python 3 is build-time code generation only. |
| Flex/grid geometry | taffy 0.14.0, defaults disabled, std/flexbox/grid only | v0.9.0 Mg adapter borrows computed styles and document identities. No Taffy tree/parser, native layout backend or replacement browser engine. |
| Images | image 0.25.10, defaults disabled, png/gif/jpeg/webp only; resvg 0.45.1 defaults disabled; roxmltree 0.20.0 | Rust PNG/GIF/JPEG/WebP and bounded SVG paths; JPEG added in v0.9.0, pure-Rust WebP (`image-webp` 0.2.4) in v0.9.34. No default codec bundle, `libwebp` or native fallback, SVG text/system fonts, embedded raster images or file resolver. |
| HTTP and URLs | Own HTTP/1.1 transport, std sockets, url 2; webpki-roots 1 for public trust anchors | No external fetch process or native TLS client. Certificate and hostname verification remain enabled. |
| HTTP compression | flate2 1, defaults disabled, rust_backend only | Rust gzip/deflate decoding with a separate decoded-body limit. |
| Session cookies | Own memory-only jar; psl 2 and httpdate 1 | Public-suffix and expiry parsing use Rust crates. No persistent or imported browser cookies. |
| Linux window | x11rb 0.13, defaults disabled, RustConnection | Rust X11 wire protocol over OS sockets, usable through X11/XWayland. No Xlib/XCB FFI or native toolkit rendering. |
| Desktop appearance | zbus 5.19.0, defaults disabled, async-io and blocking-api; host only | Rust D-Bus protocol to the standard settings portal over the local session socket. No libdbus, GTK/Qt or native theme renderer. OS sockets/polling remain platform interfaces. |
| Browser automation | tungstenite 0.28 with only handshake, serde/serde_json, base64 | Loopback-only plain WebSocket CDP. No native TLS, compression or renderer fallback. Rust SHA-1 is used for the standard WebSocket handshake, not TLS certificate trust. |
| JavaScript | Boa engine/GC 0.22.0, defaults disabled; engine fuzz feature for instruction accounting; Mg facade and DOM bridge | Rust parser/VM/GC, no C/C++ backend, JIT or production fallback. Partial scripting is enabled by default since v0.9.4; `--disable-scripts` opts out. Original interpreter tests remain separate. |
| Script worker controls | libc 0.2 Rust OS declarations; std process/pipes; existing serde_json | Linux x86_64 resource limits, descriptor closure and seccomp. Not a C font/image/crypto backend or replacement JavaScript engine. |

The manifest sets allowed features; Cargo.lock pins the resolved versions. The Git revision intentionally uses maintained upstream source rather than the old crates.io alpha. This is not a claim that the provider is audited, production-ready, or bug-free. Primary references: [provider manifest](https://github.com/RustCrypto/rustls-rustcrypto/blob/70f76c039e587192688af18a80d5d6435dedaf22/Cargo.toml), [release discussion](https://github.com/RustCrypto/rustls-rustcrypto/issues/107), [fontdue](https://github.com/mooman219/fontdue), [rustybuzz](https://github.com/harfbuzz/rustybuzz), [image](https://github.com/image-rs/image).

## Integration status

### Font loading in development builds

Desktop and headless sessions parse the default font and its optional
bold companion at startup. New tabs reuse those immutable faces with
their own text caches. Downloaded fonts remain local to each page.
Development and test builds use optimization level 2 for `fontdue`
and `ttf-parser` to reduce the time to the first frame. Both retain
debug assertions, overflow checks and debug symbols. Source stepping
inside these two libraries may skip lines. For an unoptimized comparison,
pass `--config profile.dev.package.fontdue.opt-level=0` and
`--config profile.dev.package.ttf-parser.opt-level=0` to Cargo.
The release profile and the selected font files are unchanged.

### Pure-Rust WebP image decoding: v0.9.34

`mg-sparkle` enables the `webp` feature on `image = 0.25.10` (`default-features =
false`), resolving pure-Rust `image-webp = 0.2.4` (`MIT OR Apache-2.0`),
`byteorder-lite = 0.1.0` (`Unlicense OR MIT`), and `quick-error = 2.0.1`
(`MIT/Apache-2.0`). None of these crates introduces a build script, C/C++
`libwebp` binding, FFI codec, or `libc` edge. `mg-sparkle::images` recognizes
`image/webp` plus `RIFF....WEBP` magic bytes on generic `application/binary` and
`application/octet-stream` CDN responses (such as Google News thumbnails), and in
interactive desktop mode proportionally downscales decoded images exceeding
`2048` px per side or `1,048,576` pixels while preserving non-interactive
rejection and existing PNG/GIF/JPEG/SVG limits unchanged.

### Pure-Rust WOFF1/WOFF2 web font decoding: v0.9.23

`mg-sparkle` pins `brotli-decompressor = 5.0.3` with `default-features = false`
(resolving only `alloc-no-stdlib = 2.0.4`, BSD-3-Clause, alongside
`brotli-decompressor`'s BSD-3-Clause/MIT) and reuses workspace `flate2`
(`default-features = false`, `rust_backend` only) to reconstruct uncompressed
SFNT tables from WOFF 1.0 (`wOFF`) and WOFF 2.0 (`wOF2`) `@font-face`
resources in `#![forbid(unsafe_code)]` Rust before `fontdue` and `rustybuzz`
parse them. Neither crate introduces a build script, C/C++ binding, `libc` edge,
or `unsafe` feature; `BrotliState::new_strict` runs with an 8 MiB `AllocU8`
ringbuffer/context-map budget and a 4 MiB reconstructed SFNT cap, while font
downloads continue to share the existing same-origin 512 KiB per-font and 2 MiB
aggregate page resource ledger.

### Script admission and retained caches: v0.9.6

No third-party dependency, feature or source pin changes. Classic external
sources use typed parent metadata, never HTML comments as a transport. They
share the existing 2 MiB / 32-request / 10-second resource ledger with CSS,
fonts and images; certificate verification and worker syscall restrictions
are unchanged. See [BOA.md](BOA.md) for source/wire admission and unsupported
script attributes. This does not implement modules or a general event loop.

The explicit retained-cache resource review is in [PERFORMANCE.md](PERFORMANCE.md):
16 MiB Frame and 8 MiB style payload per Browser, with oversized snapshots
bypassing retention. These are not whole-browser allocator/RSS limits. No
existing network, worker, layout-work or image ceiling is increased.

### News formatting and JPEG: v0.9.0, reviewed 2026-09-17/18

The production manifests and lockfile now adopt the following reviewed inputs
for T-022 / F-025. This records source/features/licenses and admission policy,
not full Google News compatibility. These changes are absent from v0.8.0.
See [GOOGLE_NEWS.md](GOOGLE_NEWS.md)
for the separate rendering, regression, real-page and publication gates.

- `taffy = 0.14.0` uses `default-features = false` and only `std`, `flexbox`,
  `grid`; `grid` also activates `alloc`. The selected graph resolves
  `arrayvec = 0.7.8` and the already-shared `smallvec = 1.16.0`, not the
  isolated prototype's 1.16.1. Taffy's tree, CSS parser, block/float layout,
  calc, detailed-layout and content-size features are not enabled. Mg keeps
  its DOM, style computation, block/table/text measurement and software painter;
  borrowed trait views and pass-local geometry/cache state integrate the new
  algorithms. Taffy itself does not supply painting, clipping, hit testing,
  scrolling, a browser event loop or resource containment.
- Taffy's declared MSRV is Rust 1.71 and its license is MIT. The published
  0.14.0 archive omits the license text: packaging uses the reviewed upstream
  `tools/licenses/taffy-0.14.0-MIT.txt` only when name, version, license and
  archive VCS revision `77f385683c1d698c91a23a259f87fdddf26925fb` match.
  Other unreviewed missing texts still fail. arrayvec/smallvec retain their
  MIT OR Apache-2.0 declarations; all applicable notices remain in the package.
- The additional direct `stylo_static_prefs = 0.21.0` dependency was already
  in the lock graph and remains MPL-2.0. Mg sets `layout.grid.enabled` and
  `layout.writing-mode.enabled` once per process before parsing styles,
  accessing declarations or evaluating CSS feature queries. The pinned Servo
  build exposes the inherited writing-mode longhand through the latter flag.
  Vertical flow still produces a renderer diagnostic. No crate, Cargo feature,
  or worker permission changes with these preferences.
  Typed snapshots preserve flex/grid inputs, checked
  numeric placement and at most 128 expanded template tracks per axis. Owned track
  storage is charged to the existing 8 MiB snapshot-heap admission bound;
  text inheritance does not clone these non-inherited grid vectors.
- `image = 0.25.10` adds only its `jpeg` feature beside PNG/GIF. It resolves
  `zune-jpeg = 0.5.15` and `zune-core = 0.5.3`. image's zune-jpeg edge enables
  that crate's defaults: `std`, `x86` and `neon`; architecture-specific paths
  are target-gated. On Linux x86_64 the decoder can use runtime-checked Rust
  SIMD intrinsics, including `unsafe` Rust, with scalar Rust paths. This is
  not a claim of entirely safe Rust. The reviewed manifests/sources introduce
  no C/C++ codec, FFI codec library, native compiler helper or decoder build
  script. image declares Rust 1.88 and MIT OR Apache-2.0; both zune crates
  declare Rust 1.75 and MIT OR Apache-2.0 OR Zlib. Rust 1.91.1 remains the
  project toolchain. Existing PNG/GIF/SVG restrictions and native-fallback
  prohibitions remain unchanged.

The source review covers these pinned archives and their active Linux x86_64
normal/build features, not every upstream line or every target. The production
[license inventory](DEPENDENCY_LICENSES.md) is generated from the actual lock
graph, separately from `docs/jsplan/`'s historical research inventory. Reproduce
it with `python3 tools/license-inventory.py tmp/THIRD_PARTY_LICENSES.txt docs/DEPENDENCY_LICENSES.md`.
The full generated text includes the Taffy fallback and all zune license texts;
dependency/component guards and product acceptance remain distinct checks.

The resource changes repartition the existing shared 2 MiB CSS/image loading
budget: a single stylesheet can now use up to 2 MiB instead of 256 KiB, without
raising the aggregate. Source order and retained duplicate charging remain;
the 16-sheet, 32-request and 10-second scheduling limits are unchanged. Style
computation independently retains its 2 MiB combined CSS/media-text admission.
There is no CSS-import, external-script, downloaded-font or data-URL expansion.

Stylesheets remain same-origin, including redirects. Images may cross origins
only over verified HTTPS; policy is checked before each request/redirect opens
a socket. The first origin crossing permanently suppresses Cookie sending and
Set-Cookie storage for the rest of that image chain, even if it returns to the
page origin. URL userinfo is rejected. Same-origin HTTP images remain allowed
for HTTP pages, but an image chain cannot downgrade after visiting HTTPS.
Certificate/hostname checks, redirect limits and bounded transport remain intact.

JPEG uses the existing 512 KiB image-source cap, 2048-pixel maximum side,
1,048,576-pixel maximum decoded/target area and 8 MiB decoder allocation
allowance. The decoded paint cache remains capped at 128 entries and 16 MiB.
Malformed or oversized images retain the readable placeholder; no native or
external-process fallback is introduced. These are bounded admission/cache
policies, not whole-browser memory isolation or a security/conformance guarantee.

### Desktop appearance: 2026-09-16, v0.5.0

The desktop host pins MIT-licensed `zbus = 5.19.0` with default features disabled
and only `async-io` / `blocking-api`. The selected Rust protocol/serialization
implementation does not link libdbus, GTK or Qt. Its async I/O, polling, rustix
and libc dependencies are OS interfaces, not browser/codec/crypto backends.
The existing browser components do not acquire zbus or desktop-settings access.
The worker dispatch still precedes desktop initialization, with unchanged script
syscall permissions and execution paths. The host accepts only Unix session-bus
addresses, excluding executable-launch and TCP transports for this service.

The Linux normal/build graph, added manifests, build scripts and license texts
are reviewed and inventoried in DEPENDENCY_LICENSES.md. async-io's build script
probes Rust compiler support through autocfg; no C/C++ compiler or native library
builder is introduced. Required regression, package-size and public-install
checks accompany this addition. This is an integration/dependency review, not an
audit of every upstream source line or a claim about other platforms.

Primary references: [zbus](https://github.com/z-galaxy/zbus),
[Settings portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html),
[non-GTK X11 theme hint](https://docs.gtk.org/gdk3-x11/method.X11Window.set_theme_variant.html).

### Boa page adoption: 2026-09-16, v0.4.0 increment (updated 2026-11-03, v0.9.32)

`mg-butane::modern` uses `boa_engine = 0.22.0` and `boa_gc = 0.22.0`, default
features disabled. The engine's `fuzz` feature exposes cumulative opcode
accounting; it does not select a fuzz runner or native backend. Sparkle names the
same types directly because upstream GC/native-data derive macros require those
crate names. Starting in `v0.9.32`, `[patch.crates-io]` points `boa_engine` at
`vendor/boa_engine-0.22.0/`, carrying only a narrow pure-Rust fix for sloppy
direct-`eval` dynamic `var` binding slot indexing across repeated function
invocations (`FunctionEnvironment` static binding reservation, outer-scope
deleted-binding lookup, and `GetNameOrUndefined` post-lookup global check) with
zero dependency-graph, feature, unsafe-code, or MIT-license changes.

Development and test builds compile the `boa_engine` dependency at
optimization level 1. The unoptimized engine can exhaust the one-second
CPU limit on slower cores before an endless Promise chain reports its
2,048-job failure. Debug assertions, overflow checks and debug symbols
remain enabled. Stepping through the optimized dependency may skip source
lines. Page and interactive worker limits and the release profile are
unchanged.

The isolated [source/feature/license review](jsplan/DEPENDENCY_AUDIT.md) records
the pinned engine. The combined production lock graph is independently guarded
by `tools/check-dependencies.rs` and `tools/check-components.py`; dependency
features are not inferred from the upstream project name. Reviewed `getrandom`,
`time` and synchronization paths use OS primitives, not native JavaScript or
crypto implementations. Direct `libc` use stays in the platform host; transitive
versioned OS-only edges are enumerated by the component guard.

Boa's MIT license option is preserved in the package's third-party license texts
and source links; project code remains Apache-2.0. The new process-v1 allocation
profile is requested-System-byte accounting, not GC live heap or RSS. Native
parser/builtin/regex/GC work retains final CPU/address-space/parent containment;
full cooperative resource-control acceptance remains open. See BOA.md for exact
caps, retained lifecycle behavior and honest unsupported browser capabilities.
Public release/installer verification remains a separate gate.

### Stylo adoption review: 2026-09-16

`mg-sparkle` pins `stylo`, `stylo_dom` and `stylo_traits` to 0.21.0,
`selectors` to 0.40.0 and `cssparser` to 0.37.0. Stylo and its traits use
`default-features = false, features = ["servo"]`. The locked Linux x86_64
normal/build graph and the published manifests/build scripts were reviewed;
the adapter builds with Rust 1.91.1. The existing prohibited-native-backend
guard passes for the combined workspace. This is a target/feature review,
not a security audit of all upstream code or a claim about every platform.

The selected graph does not activate Gecko's `bindgen`/`mozbuild` path or include
the Servo browser, SpiderMonkey, native fonts/codecs, or C/C++ compiler helpers.
Stylo's `links = "servo_style_crate"` is build metadata: its selected build script
generates Rust and does not compile or link a native style library. Its Python 3
property generator uses the published crate's vendored Mako, TOML and MarkupSafe
code; Python is needed to build, not to run the browser. Atom/preference build
scripts also generate Rust. `stylo_malloc_size_of` exposes allocator-measurement
callback types, but does not select a native allocator implementation, and Mg
does not supply or call such callbacks. Transitive `libc` remains the existing
OS-primitive exception, not an approved native browser backend. Stylo's reviewed
incoming edges in Sparkle are `num_cpus 1.17.0 -> libc 0.2.189` (CPU affinity/count)
and `parking_lot 0.12.5 -> parking_lot_core 0.9.12 -> libc 0.2.189`
(Linux futex synchronization/errno). Stylo's CPU/locking dependencies are
unconditional, and its atom crates also use `parking_lot` through `string_cache`.
Direct Sparkle `libc` use remains prohibited. Component checks allow these
versioned primitive paths and the separately reviewed Boa paths above; changes
require a new review.

Primary versioned source: [Stylo manifest](https://github.com/servo/stylo/blob/ff4af3d2878696da31818d09bec9e4290f1dbcfb/style/Cargo.toml),
[build script](https://github.com/servo/stylo/blob/ff4af3d2878696da31818d09bec9e4290f1dbcfb/style/build.rs),
[property generator](https://github.com/servo/stylo/blob/ff4af3d2878696da31818d09bec9e4290f1dbcfb/style/properties/build.py).
Stylo is MPL-2.0; it is an unmodified third-party dependency, not relicensed
under the project's Apache-2.0. Preserve its source/license notices and those of
its dependencies when packaging; dependency upgrades require renewed review.

The accompanying image change enables only `image`'s Rust GIF decoder in addition
to PNG. `resvg = 0.45.1` has all default features disabled, so its `usvg` path
does not activate text/system fonts, memory-mapped fonts or embedded raster
decoders. `roxmltree = 0.20.0` validates a bounded SVG element/attribute allowlist
before rendering; DTDs and both image resolvers are disabled. Unsupported SVG
features are rejected, not delegated to a native library or external process.
This configuration and its active graph passed the same dependency guard.

The adapter performs a fresh static cascade over Mg's arena, including ordered
author sheets, inline declarations, media queries, inheritance and generic HTML
presentation hints below author rules. Typed computed values feed Mg's own
bounded block/inline/table layout and Rust painter. The small Mg user-agent sheet
is not a full browser UA sheet or a quirks/standards-mode implementation. Imports,
animations, pseudo-element boxes, visited history, hover/focus state and shadow
DOM are absent. Two-stop linear backgrounds are supported; other gradients,
mixed length/percentage calculations and background cover/contain remain
unrepresented. The News adapter adds measured intrinsic minimum-width and
width:fit-content constraints, plus min/max-width:fit-content for ordinary/positioned/
replaced boxes and flex items, not general intrinsic sizing support. Unresolved
grid-item max-fit area sizing and functional fit-content(...) remain rejected.
Font-relative metric queries use fallback metrics; glyph shaping/rasterization
still uses the existing Rust font path.

Style admission permits at most 50,000 arena nodes, depth 256, 64 sheets and
2 MiB combined stylesheet/media text, with finite positive viewport dimensions.
The renderer snapshot rejects more than eight background layers, 16 font families,
4 KiB per resolved background URL, 256 bytes per family name, or 8 MiB of charged
owned strings/vectors, including inherited text-node copies. It rejects overflow
to readable fallback instead of truncating the cascade. These are input/output
admission limits, not process isolation or a hard Stylo CPU/memory quota. Focused
tests cover cascade/importance, selectors/inheritance, media parsing and ordering,
presentation hints, background URL bases, malformed/oversized input, inactive
`noscript` and snapshot amplification.

The workspace assigns language work to mg-butane, document/layout/painting to
mg-sparkle, and HTTP/TLS/cookies/CDP to mg-chassis. The mg-browser host supplies
X11 integration, platform font discovery and Linux process controls. See
`ARCHITECTURE.md` for the API and dependency contract. Sparkle accepts font bytes;
the Linux host selects explicit paths or `MGBROWSER_FONT`. Neither uses native
font-processing APIs. The public root store comes from webpki-roots and the
explicit RustCrypto provider handles every TLS connection. The original transport
still implements HTTP(S) GET/POST, redirects, chunked responses, gzip/deflate and
shared in-memory cookies.

On 2026-09-07, transport tests passed, including local trusted, unknown-issuer, and hostname-mismatch TLS handshakes, redirect/form behavior, response limits, and cookie scoping. Both sides of the local TLS tests use RustCrypto. The public DER fixtures were generated using OpenSSL's command-line tooling; neither the browser nor its tests call or link OpenSSL. Painter tests cover clipping, coverage blending, and text measurement/painting; the dependency smoke test separately covers PNG round-trip. These component checks are distinct from the dated native/CDP journey evidence.

Ordinary Google homepage delivery and real form submission succeeded through the native window with verified TLS and session cookies. The initial script-disabled journey reached a JavaScript-required page. The later opt-in scripting attempt still failed: the search response returned HTTP 200 but unsupported script behavior left no rendered result links. The actual first-result/destination goal remains unmet. Separately, the authored local script-built form and destination journey passed through both native handlers and external CDP. See `JAVASCRIPT.md` and the dated log; fixture success is not Google compatibility. The HN slice adds bounded author stylesheet and image loading, not full CSS/image-format coverage; unsupported images retain a readable placeholder.

Boa runs eligible inline scripts, startup callbacks, Promise checkpoints and bounded later click/submit handlers in one retained realm per document. Browser use requires `--enable-scripts` and a fresh restricted Linux x86_64 worker. The worker has an empty environment, closes inherited descriptors, installs seccomp/resource limits before reading page input, and returns bounded DOM/navigation data to the parent. Its direct libc dependency supplies Rust declarations for those operating-system calls; no native parser, interpreter, font, image or crypto implementation was added. External script loading and a general event loop are absent. Unsupported isolation fails closed; the renderer and network parent remain outside this boundary. Retention and cumulative lifetime/transaction/wire admission follow `PAGE_SESSIONS.md`; modern engine/allocator accounting follows `BOA.md`.

Requests have a 30-second deadline across HTTP redirects, an 8-second socket/DNS-wait budget per operation, eight HTTP redirects, 64 KiB request/header bounds, and separate 8 MiB encoded/decoded body bounds. The window currently permits two outstanding navigation workers and ignores stale completions. Superseded network operations continue until completion or timeout; cancellation does not interrupt sockets or the platform resolver. A resolver thread can outlive the caller's bounded wait. These transport limits do not constitute network-process isolation or a fully cancellable resource budget. Script workers separately have two cumulative active wall seconds, one CPU second and a 256 MiB address-space cap. Retained sessions also have a 300-second absolute lifetime, 64 transactions and 32 MiB aggregate wire admission; evaluator/DOM/protocol bounds are documented in `JAVASCRIPT.md` and `PAGE_SESSIONS.md`.

Sessions retain at most 128 cookies, 32 per registrable site, 4 KiB per cookie, and 16 KiB per request cookie header. Tests cover host-only/domain/path/Secure matching, public-suffix rejection, secure-name prefixes, replacement, and expiry/deletion. Cookies disappear when the session is dropped. SameSite context enforcement and partitioned cookies are not implemented; Partitioned cookies are rejected.

## Audit upgrades before accepting them

Review the actual target-specific normal/build dependency graph and enabled features, not just crate descriptions. Check build.rs and Cargo `links` declarations, native source files and compiler/FFI dependencies. Absence of a `-sys` name alone proves nothing. Maintain Cargo.lock and use `cargo test --locked --workspace`; review its diff on each upgrade. Ensure HTTP clients do not re-enable default rustls crypto features through Cargo feature unification.

The Rust CI workflow runs `tools/check-dependencies.rs`, a regression guard rejecting known native backends and native build helpers in the active normal/build graph. It is a denylist, not proof about arbitrary new dependencies; source review remains necessary. Compile it with `rustc --edition=2024 tools/check-dependencies.rs -o tmp/check-dependencies` and run `tmp/check-dependencies`.

Initial Linux check: the active build uses Rust PNG/deflate, fontdue/rustybuzz/ttf-parser and RustCrypto. No ring, cc or other prohibited backend was built. Cargo metadata/lock resolution also includes inactive packages such as ring; `cargo tree --locked -e normal,build -i ring` has no path, including with `--target all`. Do not confuse resolver inventory with enabled build dependencies. Rust `libc` declarations are present for OS primitives. This is a dependency-feature/build review, not a cryptographic audit or whole-program proof of source language.

OS primitives such as entropy and sockets may use Rust declarations of platform APIs; they do not constitute a bundled C codec or crypto implementation. The initial window uses x11rb's RustConnection and uploads our software-painted pixels to an existing X11/XWayland server. The current surface requires 32-bit little-endian pixels. This policy does not claim the Rust standard library, operating system, window server, compiler or drivers are themselves entirely Rust. Native font processing remains prohibited; additional platform backends need their own interface/dependency review.

## Unsupported or broken images

The browser must eventually show a broken-image placeholder and available alt text when a format is unsupported or decoding fails, while continuing to render the document. There is no decoder fallback through a native library, external process, or remote service. Add a format only after a pure Rust implementation and its transitive features pass review. If no suitable implementation exists, leave it unsupported or implement a bounded Rust decoder with format fixtures and malformed-input tests. Writing a new decoder is a separate feature task, not required now.

## Upstream research evidence

The isolated JSPLAN experiment has a separate locked Boa graph and
[source/feature/license audit](jsplan/DEPENDENCY_AUDIT.md). It is excluded from
the production workspace and release assets. The subsequent explicitly scoped
v0.4.0 page integration has its own production dependency graph and resource
contract above. The initial experiment's outcome counts are not a general
browser-conformance or security claim.

Record provider revision, Rust version, OS/architecture and a minimal local reproducer for failures. Distinguish provider failures from our integration mistakes; preserve failing fixtures when lawful and free of secrets. Report normal interoperability and correctness bugs through a separately authorized upstream contribution. Handle potential security findings responsibly; do not automatically publish exploit details or run offensive testing against third parties. No external issue submission or autonomous testing is configured by this policy.

`python3 tools/check-components.py` checks the production package direction and rejects platform/window dependencies in the reusable engines. Independent no-default-feature builds verify Chassis without its toolbar. The historical component split did not change external dependencies; the later Stylo and Boa integrations have separate reviewed graphs.
