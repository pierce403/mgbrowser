# Work queue

The [pinned Playwright journey](docs/PLAYWRIGHT.md) shipped in v0.9.29.
Keep both connection paths and the headless launch tests running against
the packaged browser. The initialization failures and proposed next steps
in the v0.9.21 and earlier entries below are historical. Full CDP and
real-site reading still have separate acceptance criteria.

2026-10-26: **v0.9.21 is published** at
`321e1e87e47e76102d5cc3a4d010acc24d3eff72`: the real native target mutation
foundation in [docs/TARGET_LIFECYCLE.md](docs/TARGET_LIFECYCLE.md) creates,
activates and closes actual tabs through the existing workspace owner. Full
local gates, both reviewed score lanes, all eight required exact-source CI/
hosting checks and normal tagged publication pass. Public install/reinstall,
actual v0.9.20 update/no-op, thirteen native helpers, two Runtime proofs, the new
Target proof, eight layout proofs and both frozen worker suites pass; all58
additive public images were inspected. See the dated public closeout. The
documentation closeout at `77c7da020af4713d0fcc462057a94331b50b65a3` passes all
eight required exact-source checks and twelve-path public source/report parity.
Browser text/layout inspection passes; unavailable screenshot capture remains
an explicit site raster-QA limit. The next pre-implementation review is below.
Automatic attachment and the full pinned Playwright
journey remain open; real Reddit/Google News acceptance below is not replaced.

2026-10-25 resumed: the user explicitly approved running the remaining release
checks and added **reddit.com and news.google.com load and look as expected** to
the broader goal. The bounded Runtime foundation shipped as v0.9.20; complete
its separate documentation-closeout gates before the next browser increment
(completed at the separately verified commit above).
Then pursue the real-site reading/visual acceptance in [docs/SITE_COMPATIBILITY.md](docs/SITE_COMPATIBILITY.md)
under F-027/F-025. Neither site is complete today; preserve the prior failures,
resource limits and the Google News reading-first/interactions-later decision.

2026-10-21 resumed: the user explicitly chose **Resume feature work** after the
v0.9.6 closeout. Continue the broader goal without weakening its acceptance gates.

The broader recorded goal is **implement all features in FEATURES.md**. Keep each
feature's recorded acceptance criteria and release policy. Work through the
following dependency order, updating evidence as each increment ships:

1. **Shipped: v0.9.6 script and performance correctness.**
   Implemented typed parent-supplied classic sources, shared CSS/font/image/script
   resource admission, bounded source/wire admission, document/deferred ordering
   and explicit unsupported-attribute/MIME/credential handling. Complete Browser
   paint timing, actual cache-path labels, truthful CLI failure/no-op-scroll
   reporting and reviewed Frame/style retention bounds are implemented.
   Source/resource/worker regressions, unchanged 24-test WPT cohort, packaged
   native and external-CDP retained-event journeys, headless short/tall/malformed
   profiling and native Performance acceptance pass. Exact-commit Rust/JSPLAN/
   website gates are green at e5c3e32, tagged v0.9.6; the normal release and
   checksum-verified public installer pass. Actual v0.9.5 self-upgrade and the
   subsequent no-op check pass. See the 2026-10-21 log for public receipts.
   Release and public verification are complete; the later explicit resume
   authorizes the remaining queue below.
2. **Expanded baseline published:** the complete pinned
   recursive flexbox reftest cohort reports **317 PASS, 632 FAIL and
   62 UNSUPPORTED / 1,011**, with no errors, timeouts or crashes. All original
   24 cases still pass. This separate tooling contribution leaves the v0.9.6
   engine unchanged and strengthens the ratchet to 317 passes / 949 runnable
   cases. Selection, input/resource review and sequencing are fixed in
   [docs/WPT_EXPANSION.md](docs/WPT_EXPANSION.md). Verify exact-commit CI and
   public delivery before the next engine increment: all six checks pass at
   `86ab66dfbad1798eb304eca2ae99d7a707554ed6`, including Rust, JSPLAN, website,
   canonical publication and native hosting. The public source receipt, page,
   exact-commit report and installer/icons match the canonical/source bytes;
   browser inspection shows the full 317/1,011 score and scope warning.
   The separately reviewed two-lane runner preserves complete case/pixel/request
   evidence and cleanup: 1,029.827 seconds sequential versus 471.514 locally,
   with cold CI validation completed in 7m42s. Production engine, corpus and
   expectations remain unchanged. The earlier denied native-log API stays
   stopped; normal publication succeeded without alternate credentials/settings.
   **Active:** the separately frozen first upstream Window runner and reviewed
   local baseline are published/verified at `32da1ab929f24cdb2a2081af44358878046dfd06`
   (six exact-source checks, public bytes/report and visual acceptance pass).
   The separate genuinely cold-Cargo pilot passes at `fec3803991ae623cac4721f8dc012fe16887db84`,
   including all seven exact-source CI/hosting checks and public byte/report
   verification. See docs/WPT_WINDOW_CI.md for measured build/job/critical-path
   evidence. The separate deterministic Window score/manual ratchet and parallel
   CI/public-report gate are accepted at `cab9375`: eight exact-source checks,
   twelve public HTTPS paths, full retained Window CI evidence and visual
   verification pass. Actual cold Window209.822s build/214.191s owner and the
   coupled publication path fit unchanged limits; no browser behavior changed.
   **Shipped v0.9.14** at `dfddb067b92bc56a06e721a99b183f56225f6177`: the
   separately frozen modern element-style declaration bridge in
   [docs/CSSOM.md](docs/CSSOM.md). Full local debug/release, fresh/retained-worker,
   frozen JSPLAN and all eight exact-source CI/hosting checks pass. Normal tagged
   release, public install/reinstall/CSSOM/worker/session/desktop/icon checks,
   actual v0.9.13 update/no-op, both frozen public-worker suites and all thirteen
   public native helpers pass. No v0.9.14 release gate remains. Independently
   reviewed scores at that release were static 317/632/62 of 1,011 and
   Window 15/16 passing files, 77/79 actual final subtests; preserve the two genuine
   flex-valid failures and the manually protected fifteen files. **Shipped
   v0.9.15** at `7e13cca45c525921a5072a00eab658cf2782d4e9`: the
   frozen [physical justify-content contract](docs/PHYSICAL_JUSTIFY.md)
   implements context-aware left/right alignment using the existing Rust layout
   adapter. Actual pre-feature assertion failures are retained; the minimal
   implementation and fourteen private/nineteen public controls pass focused
   debug/release checks. Full final-version regressions, embedding/dependency/
   tooling and all364 frozen JSPLAN outcomes pass. Independently reviewed full
   static scoring is319PASS/630FAIL/62UNSUPPORTED of1011; only two column cases
   gain real reference equality and are manually protected. Separate Window
   scoring remains15/16 files and77/79 final rows. Normal package/install/updater,
   all thirteen existing native helpers, the separate physical native/CDP proof
   and both frozen worker-control suites pass locally. Exact-source CI/site,
   normal tagged release, public install/reinstall, actual v0.9.14 update/no-op,
   both public-worker suites, thirteen public native helpers and the separate
   public physical proof pass. No v0.9.15 release gate remains; see
   [the public closeout](memory/logs/2026-10-23.md#v0915-public-release-closeout).
   **Shipped v0.9.16** at `8ce13a3786501b376dbd594b07cacfddf3d604f6`. The adopted
   [definite-width atomic inline sizing](docs/ATOMIC_INLINE.md) correction shares
   containing-width percentages, border/outer sizing and signed advance between
   measurement and painting for ordinary inline-blocks and definite normal-flow
   inline-flex/grid containers, with zero horizontal inline auto margins.
   Inner formatting, intrinsic sizing and baseline algorithms are unchanged.
   Frozen authored pre-change failures remain; all 59 groups (original 40 plus
   addendum 19) pass focused debug/release.
   Local verification: all 14 full Rust B gates and all 8 JSPLAN B gates pass, retaining all 364 frozen research outcomes (not 364 passes).
   Normal local package/install/updater, thirteen existing native helpers,
   physical/atomic 1x/2x and frozen direct/Browser worker suites pass.
   Separate reviewed full scores: 338 PASS / 611 FAIL / 62 UNSUPPORTED of 1,011 (19 new matches, no prior pass or runnable-case loss); Window: 15/16 passing files and 77/79 passing final subtests, unchanged.
   All eight exact-source CI/hosting checks and the normal tagged release pass.
   Public checksum install/reinstall, worker/session/CSSOM/desktop/icon checks,
   actual v0.9.15 update/no-op, both frozen public-worker suites, thirteen
   existing public native helpers, unchanged physical proof and atomic native/
   CDP proof at 1x/2x pass. All twelve actual layout screenshots were inspected.
   See [the public closeout](memory/logs/2026-10-23.md#v0916-public-release-closeout).
   The documentation closeout at `e0341d81bf67767c4013b64a1f467a9994598b07`
   passes its exact-source CI/site/public verification. **Shipped v0.9.17** at
   `6b3c36f37aaa33bc2941d7a5bfa1eed2d48cc73b`: modern style `setProperty`, `removeProperty` and
   `getPropertyPriority` under the frozen [method contract](docs/CSSOM_METHODS.md).
   Focused local checks pass 28 public, 23 private, three fresh restricted-child
   and one retained lifecycle/click control; independent production source
   review is complete. Full final-version Rust/JSPLAN and both complete reviewed
   score lanes pass: static338/611/62 of1,011; separate Window15/16 files,
   77/79 final subtests, with no infrastructure errors or weaker protections.
   Normal local package/install/updater and all thirteen existing native helpers
   pass, alongside physical/atomic1x/2x and the separate method-native/CDP proof;
   all16 actual screenshots were inspected. Both frozen direct-worker suites
   retain all21 expected outcomes with owned cleanup. All eight exact-source
   CI/hosting checks and normal tagged publication pass. Public checksum install/
   reinstall, worker/session/Boa/CSSOM/desktop/icons, actual v0.9.16 update/no-op,
   all thirteen existing native helpers, all four geometry/method native/CDP
   proofs and both frozen public-worker suites pass. All sixteen additive
   public images were inspected. See
   [the public closeout](memory/logs/2026-10-23.md#v0917-public-release-closeout).
   Final documentation at `7fb7d2e33d9670777966cf4fe5bb4d6a30d28a80`
   passes its separate fresh two-lane score review, all eight exact-source
   CI/hosting checks, twelve-path HTTPS/report parity and visual verification.
   No v0.9.17 closeout gate remains. Authored controls add no WPT passes.
   Do not equate this release with completion of broader feature criteria.
   Container-unit grammar needs a
   separate dependency/renderer review and remains deferred. Preserve the
   smallest remaining feature increment's acceptance gates;
   full CSSOM/F-016/F-026/MVP remain open. Preserve the fixed score lanes.
   The layout proof exposed the old text-item default-validation restriction;
   ordinary text-link acceptance was not evidence of an empty-link fix.
   **Shipped v0.9.18** at `0d79fa66ae3e91de7aaf2c868f09589a3f898312`: the pre-implementation
   [scripted link-default contract](docs/LINK_DEFAULTS.md) freezes exact stable
   anchor identity, post-handler href/base resolution and precommit selected-URL
   staging, preserving cancellation, script-navigation precedence and all
   resource/protocol guards. Additive current-API assertions and the actual
   public v0.9.17 native failure were retained before the minimal implementation.
   The implementation passes focused debug/release controls and separate
   native/CDP journeys at 1x/2x, including cancellation and final selected URLs.
   All twelve candidate images were inspected. Final-version0.9.18 full Rust and
   JSPLAN gates and both complete, reviewed WPT lanes now pass, retaining
   static338/611/62 and Window15/16 files,77/79 final subtests. See the dated log.
   Normal package/install/updater, thirteen existing native helpers, six
   additive native/CDP proofs and both frozen worker suites now pass; all 28
   additive screenshots were inspected. All eight exact-source CI/hosting
   checks and the normal tagged release pass. Public install/reinstall,
   worker/session/Boa/CSSOM/desktop/icons, actual v0.9.17 update/no-op,
   thirteen existing native helpers, six additive native/CDP proofs and both
   frozen public-worker suites pass; all 28 additive public images were inspected.
   See the [public closeout](memory/logs/2026-10-23.md#v0918-public-release-closeout).
   Its documentation closeout at `be71e0c735e64ac5f430fd77a0d1e3f60828ac4e`
   passes all eight exact-source checks, twelve-path public byte/report parity
   and visual verification. **Shipped v0.9.19** at
   `9179426360904f01ab3b4394f7699c7ba4c70da9`: the frozen
   [auto-width atomic inline height contract](docs/AUTO_INLINE_HEIGHT.md).
   The minimal shared height allocation follows retained unchanged-engine
   assertions and an inspected old-public18 native failure. All153 focused
   private/public groups pass debug/release, including27 new groups, preserving
   current width, percentage-height, baseline and resource boundaries. Version
   0.9.19 passes all15 full Rust and8 frozen JSPLAN gates. Both complete reviewed
   score lanes retain339/610/62 of1,011 and Window15/16 files,77/79 subtests.
   The new negative-margins match is manually protected; previous338 passes,
   949 runnable cases and original24 remain. Four still-failing comparisons
   worsen and another failing reference exceeds the unchanged viewport; keep
   those limitations visible. Package/install/updater, thirteen native helpers,
   eight additive proofs (all36 images inspected) and both frozen worker suites
   pass. All eight required exact-source checks and normal publication pass.
   Public install/reinstall, actual18 update/no-op, thirteen existing native
   helpers, eight additive proofs and both public-worker suites pass; all36
   public images were inspected. See the dated public closeout. A separate
   Dependabot build-tool update fails security_update_not_possible for undici;
   review that unresolved constraint separately, without changing the browser
   dependency graph or claiming all observed checks green. Resume the broader
   feature queue after this release closeout under a separately frozen increment.
   Authored
   controls add no upstream cases or broader completion.
   Follow [docs/WPT_WINDOW_RUNNER.md](docs/WPT_WINDOW_RUNNER.md) and the unchanged
   [contract](docs/WPT_WINDOW_PARSING.md), under the existing restricted-worker
   envelope. The historical first local measurement was 0/16 passing files and
   0/79 passing actual final subtests, with zero infrastructure/PENDING outcomes. All failed at
   the missing style.getPropertyValue call; no CSS grammar outcome is inferred.
   Historical readiness increments below
   remain distinct from scored upstream coverage (F-026/F-008/F-016).
   **Shipped v0.9.7** at `3afaabdfacb6305d7c8637072fef60bd77d692ee`: bounded
   function timers pass exact-commit CI, release/public installation, actual
   v0.9.6 self-upgrade and public native/CDP acceptance including hidden tabs.
   Fresh static WPT remains 317 PASS / 632 FAIL / 62 UNSUPPORTED of 1,011.
   At v0.9.7, bundled Init did not finish full queued lifecycle, error/rejection
   delivery
   or typed harness reporting. **Shipped v0.9.8** at
   `3e2955800de32e6442412734398d5cbdf6f884cd`: [trusted source provenance and
   bounded uncaught Window errors](docs/WINDOW_ERRORS.md). Exact-commit
   Rust/JSPLAN/website and tagged-package gates pass; checksum-verified public
   install/reinstall, actual v0.9.7 self-upgrade/no-op and public native/CDP error
   acceptance pass. The static WPT counts remain unchanged. **Shipped v0.9.9** at
   `af5d8fc3a8f14555520c07946c0c56c355921a01`:
   [queued Promise rejection notification](docs/PROMISE_REJECTIONS.md), under the
   reviewed admission/roots/privacy contract. Full debug/release regressions,
   fresh static WPT, exact-commit CI/site/tagged package, public install/reinstall,
   eleven packaged/public native helpers and actual v0.9.8 self-upgrade/no-op pass.
   Binding terminal roots clear; pinned Boa VM roots require actual Context
   teardown, which the browser worker already performs.
   **Shipped v0.9.10** at `6ee10072217d6ccc91a67b31486b1e10cbeb5de6`:
   [genuine bounded Window self-messaging](docs/WINDOW_MESSAGES.md).
   Full local regressions, package/updater, fresh static WPT and authored
   native/CDP messaging, exact-commit CI/site, tagged publication, public
   install/reinstall, actual v0.9.9 update/no-op and all twelve public native
   helpers pass. No v0.9.10 binary-release acceptance gate remains.
   The complete unchanged harness now initializes without the old registration
   error, but two jobs remain pending in the navigation-only probe. This is not
   typed completion, a new upstream pass or proof that full execution fits.
   **Shipped v0.9.11** at `ba28b9c5471382bd8b1c254c1add6f4bd8734193`:
   [the separately reviewed queued snapshot lifecycle](docs/DOCUMENT_LIFECYCLE.md),
   strict modern v5 progress and typed sticky initial outcomes, before trusted
   harness observation. Five actual
   public-v0.9.10 worker controls freeze the old synchronous ordering, exact
   zero/256/2,048 work premises and a capture-stop phase bug. The contract fixes
   two shared mandatory permits, strict modern v5 monotonic progress, parent
   fetch-versus-lifecycle admission, sticky typed initial outcome and real
   CDP/headless completion. Full debug/release regressions, package/install/updater
   fixture, frozen JSPLAN and fresh complete WPT review pass. Exact-source CI/site,
   tagged packaging, public install/reinstall, actual v0.9.10 self-upgrade/no-op
   and all 13 packaged/public native helpers pass; receipts are in the dated log.
   This completes the bounded increment, not full Window readiness, a typed
   observer or a new scored cohort. Keep every existing limit; no free
   queue, blanket counter adjustment or arbitrary-timer drain. Renderer readiness
   integration must preserve failure/diagnostic/pixel guards; corpus and typed
   observer/scoring expansions still require separate frozen contributions.
   First exact-commit Rust CI exposed a legacy-only fallback/navigation
   classification regression; no tag was created from that failing commit.
   The narrow correction retains validated Failed/Script evidence and old
   parent-owned legacy completion, while modern/infrastructure failures remain
   unchanged. Focused debug/release controls, refreshed full regressions/package
   all 25 native plus 25 external original-engine journeys and fresh full WPT
   comparison pass locally. The corrected exact-source/public release gates
   subsequently pass at the immutable v0.9.11 tag source; the failed first-CI
   receipt remains preserved.
   **Shipped v0.9.12 bounded typed observer** at
   `1d14f8b57e9a6743c32be4fc2aafa3811d121837`. The
   [frozen contract](docs/WPT_OBSERVER.md) now has strict modern v6/default-off
   trusted observation, lossless typed records and finite causal error/rejection
   settlement. All sixteen immutable authored controls pass locally through the
   normal release-mode worker and a separate real Browser/resource-broker host.
   The v1/one-shot lanes and every resource bound remain unchanged. Exact-source
   CI/site, release/public install, actual old update/no-op, all sixteen public-
   worker controls and all thirteen existing native helpers pass.
   [Scope and evidence](docs/WPT_OBSERVER_STATUS.md).
   Final-version local regressions/JSPLAN, fresh complete static scoring,
   packaged installer/updater, all thirteen native helpers and both sixteen-
   control observer paths pass separately from the final public receipts.
   **Shipped v0.9.13 bounded configuration increment** at
   `948e86206c23c0310d17dc286ac5107a15f1f434`: the trusted harness configuration/
   output protocol and five authored controls remain frozen in
   [docs/WPT_HARNESS_OUTPUT.md](docs/WPT_HARNESS_OUTPUT.md). Guarded genuine
   setup({output:false}), strict modern v7 and additive fixed-suite hosts pass
   both original-sixteen/new-five suites in local worker/Browser and public-worker
   paths. Full local Rust/JSPLAN and fresh complete static scoring retain
   317/632/62 of 1,011. Packaged installer/updater, exact-source CI/site, normal
   release/public install, actual v0.9.12 update/no-op and all thirteen existing
   public-native helpers pass; dated log: [dated log](memory/logs/2026-10-22.md#v0913-public-release-closeout).
   This closes only that bounded release increment. No source injection,
   hidden allowance or new resource profile is authorized. A separate source/
   runner-policy contribution freezes every direct-child pinned flexbox parsing
   *-valid.html / *-invalid.html: sixteen files, twenty original execution/license
   inputs and 79 prospective declarations, including valid shorthand/container-
   unit cases. The fixed source-only checker validates this manifest, not browser
   compatibility. The real-Browser adapter/owner and pure controls now produce
   the reviewed complete local baseline above, with all original inputs and
   limits unchanged. Cold provisioning/build now passes within existing
   deadlines. Continuous exact-source CI/report/public verification now passes
   at `cab9375`; the separately reviewed parser-backed CSSOM increment has since
   shipped as v0.9.14 above. Further browser work requires its own feature review,
   frozen evidence and public release acceptance, not an inferred implementation.
   The historical baseline is not a
   substitute for a current public Window report. Never invent passes from authored
   controls or change the current 1,011 cases/expectations. F-016/F-026/MVP stay open.
3. **Shipped in v0.9.29** for the [pinned Playwright client](docs/PLAYWRIGHT.md)
   (F-024). Preserve cumulative worker admission and stale-target rejection
   as broader CDP support evolves (F-011). The following notes describe the
   v0.9.20 and v0.9.21 prerequisites and the original plan.
   The [synchronous main-world Runtime foundation](docs/RUNTIME_AUTOMATION.md)
   shipped as v0.9.20 at `28413873dc1c19cae537af9158899760c40dc7f7`.
   Full local Rust/JSPLAN, both reviewed score lanes, all eight required
   exact-source CI/hosting checks and normal publication pass. Public
   install/reinstall, actual v0.9.19 update/no-op, thirteen existing native
   helpers, Runtime core/tab-move proofs, eight layout proofs and both frozen
   public-worker suites pass; all14 Runtime and36 layout images were inspected.
   See the [public closeout](memory/logs/2026-10-25.md#v0920-public-release-closeout),
   including the separate unresolved Dependabot build-tool update failure.
   Static339/610/62 and Window15/16 files,77/79 final subtests are unchanged;
   authored proofs add no WPT passes. The fresh ordinary Playwright
   baseline is public v0.9.21 with explicit `--disable-scripts`: attachment
   and download-policy initialization fail before title/locators. Respect
   effective script permission, restricted-worker execution and parent
   publication/charge boundaries. Promise awaiting, utility worlds and the stock
   locator's conflicts with16KiB source/32KiB operation/64KiB worker/256KiB CDP
   limits require separate review;
   no stubs or unreviewed limit changes. The prior tooling correction968c654
   added no browser capability. The released foundation does not complete this
   item, full CDP or ordinary client compatibility.
   Native create/activate/close now ships in v0.9.21 under
   [TARGET_LIFECYCLE.md](docs/TARGET_LIFECYCLE.md), with public acceptance above.
   Do not reimplement that completed subset; autoattachment/downloads remain open.
   Next meaningful boundary: both ordinary connection paths, actual utility-world
   title, initialized blank-page creation/closure and preserved page A, under
   [PLAYWRIGHT.md](docs/PLAYWRIGHT.md#next-meaningful-increment). Its native
   pre-navigation/session acceptance is frozen in
   [AUTOMATION_STARTUP.md](docs/AUTOMATION_STARTUP.md); do not call autoattachment
   alone completion or acknowledge unavailable download/world behavior.
4. Make real signed-out **reddit.com and news.google.com load and look as
   expected** (F-027/F-025), following the shared visual/reading acceptance above.
   Diagnose fresh actual failures and implement bounded renderer/resource/script
   prerequisites as needed; finish each increment through its release gates.
   Retain the versioned renderer/navigation/image corpus and missing transport
   cancellation (F-003/F-004/F-005), and the separate actual Google
   result/destination journey (F-010). Site success does not complete these
   broader features or authorize widening resource/security profiles.
5. Build the reproducible evaluator and contributor reproduction gates (F-006),
   complete the formal Linux MVP criteria (F-007), and advance the remaining
   language/framework/embedding contracts in F-016 with their specified tests.
   Conditional JIT/architecture research follows its existing measured gates.

The broader goal remains open while any feature acceptance requirement is
unfinished. Current-source WPT scores continue to update on every commit.

The following records the preceding WPT and preview increments.

2026-09-23 active: **T-023 / F-026: measurable WPT coverage** supersedes the
remaining site-specific compatibility work below. See [docs/WPT.md](docs/WPT.md).

1. **Complete:** integrate the fixed upstream static-reftest pilot and publish its current
   score on every commit: observed baseline 6 PASS, 1 FAIL, 17 UNSUPPORTED / 24.
   First milestone: immutable inputs/licenses, real Browser rendering, negative
   harness tests, frozen pass/support ratchet and fresh exact-commit Pages gate.
   Shipped on main at a4e3692; Pages/WPT35940400295 and public score/JSON checks
   pass. That tooling-only commit did not change the v0.9.0 browser binary.
2. **Complete:** v0.9.1 fixes preferred `width: max-content` and
   admitted single-line column baseline grouping. The unchanged pilot improves
   to 7 PASS, 0 FAIL, 17 UNSUPPORTED / 24. Released at a89747f with exact-commit
   Rust/JSPLAN/Pages/release gates, public checksum/install, native WPT equality,
   Boa native/CDP journeys and actual v0.9.0 self-update/no-op checks verified.
3. **Complete:** v0.9.2 implements general XML/XHTML parsing,
   signed margin-box block advancement, column flex fit-content cross sizing,
   block static positioning for `inset: auto` overlays, aspect-ratio-only SVG
   flex sizing, implicit `<body>` synthesis, row flex first-baseline alignment,
   bounded same-origin `@font-face` TTF/OTF loading and DOM `element.style`
   camelCase normalization. All 24 selected tests pass (24 PASS, 0 FAIL,
   0 UNSUPPORTED / 24), released at `36119044b7c6` with exact-commit CI, Pages,
   release and public installer checks verified.
4. **Complete:** v0.9.4 enables pure-Rust Boa ECMAScript execution
   by default (`--disable-scripts` opts out), adds bottom-left link hover URL
   previews, right-click **Open link in new tab** and **Ctrl+click** on links,
   and expands DOM `classList`, `dataset`, collection iteration and boolean
   attribute bindings while preserving 24/24 WPT passes. Released at
   `b3a92d656565` with exact-commit CI, Pages, release and public installer
   checks verified.
5. **Published:** v0.9.5 implements bounded classic external script
   loading (`<script src="...">`), a native **Performance Dashboard**
   (`F12` / `Ctrl+Shift+I` → **Performance**, or **Ctrl+Shift+P**) and headless
   **CLI profiler** (`mgbrowser --profile <URL>`), configurable `Window`
   `onclick`/`onsubmit` accessors per WebIDL, and multi-tier rendering caches
   (Frame cache, Stylo computed-style cache and RustyBuzz shaping/width cache)
   while preserving the recorded 24/24 WPT score. GitHub confirms publication on
   2026-10-14 at `efdb7e1b1aa8928ff9e119741fd3ee468901b86b` with the
   8,340,284-byte archive and checksum asset:
   [v0.9.5](https://github.com/pierce403/mgbrowser/releases/tag/v0.9.5).
   This publication check does not assert a fresh old-binary native/installer
   rerun or completion of the broader feature contracts. The v0.9.6 corrections
   and their release acceptance are recorded above.
6. Expand pinned cohorts and implement full testharness/WebDriver integration in
   separate milestones. Keep worker/resource limits and old regressions; each
   browser behavior improvement finishes with a verified public feature release.

Goal: increase the absolute number of genuine upstream passes while preserving
the existing passing and runnable sets. A selected-subset percentage is not a
full WPT compatibility score. The general autoresearch executor remains planned.

2026-09-18 deferred: remaining automation/Google News work, separately gated
in [docs/DESKTOP_NEXT.md](docs/DESKTOP_NEXT.md). The native desktop increment
has shipped; do not conflate its release with these unfinished gates:

1. **T-022 / F-025:** faithful signed-out Google News reading first, interactions
   later, as the user confirmed. See docs/GOOGLE_NEWS.md for the bounded migration.
   Flex/grid, positioning, clipping, inline SVG, fit-content, gradients and
   JPEG/credential-free HTTPS images pass focused tests. Saved News renders at
   1024/1280 without fallback; HN pixels/geometry remain byte-identical.
   Packaged fresh home/scroll/link/Back passes; the topic remains readable-flow
   fallback. This bounded increment shipped in v0.9.0; all release/public-install
   gates pass. Full News fidelity remains open: fonts, corner/icon
   differences, dynamic content and destination fallbacks are explicit limits.
2. **T-021 / F-024:** real pinned Playwright control, not handshake-only CDP claims.
   Public v0.9.0 still fails client initialization. See docs/PLAYWRIGHT.md.

Do not conflate these with the unfinished Google search or full JSPLAN/MVP gates.

2026-09-18 release complete: **v0.9.0 reading increment**, tag commit
`7b5fecac59c167442a330e2a4822b153073fc69b`. Rust35326867514,
JSPLAN35326867508, Pages35326867490 and release35328880780 pass. Public checksum,
exact curl install/reinstall, worker/session/Boa, desktop/icons/NOTICE, all seven
native suites, fresh live News home/link/Back and actual v0.8 GUI update/Restart
with a no-op recheck pass. The topic still uses readable fallback. F-025 stays
in-progress, as does F-024: the pinned public Playwright client fails before
locators. See the dated log. Stop this release increment here; further reading
fidelity precedes interactive News, following the user's chosen order.

2026-09-17 complete: **T-019 / F-022 and T-020 / F-023 shipped as v0.8.0**,
release commit `8b84604c83541beade431cfbedaa2dc449878011`. Read-only native
Inspector/diagnostics and bounded live tabs, detach/redock and left/right groups
pass actual public-binary input checks. Stable named CDP targets survive moves;
closing rejects their routes. Exact Rust 35309250052, JSPLAN 35309249870,
Pages 35309250006 and release 35310681040 succeed. Public checksum, exact curl
install/reinstall, worker/session/Boa, desktop/icons and all native helpers pass.
An actual v0.7.2 GUI update/Restart opens v0.8.0, then passes a no-op recheck.
Multi-tab Restart restores URLs, not unsaved state or window/pane arrangement.
No v0.8.0 release gates remain. See the dated log for receipts.

2026-09-17 complete: **T-018 / F-021 shipped as v0.7.2**, release commit
`16043b103a6565d8761daf860405a0661d09a9db`. Wheel easing, reversal and input/
navigation cancellation pass deterministic and native 100/200% checks; keyboard/
CDP scrolling remains immediate. Exact Rust/JSPLAN/Pages/release gates and public
checksum/install/reinstall/worker/session/Boa/desktop/icons pass. Actual v0.7.1
GUI upgrade and Restart now reopen the page in v0.7.2. Public native theme,
scale, toolbar/bookmarks and smooth traces pass. No scrolling release gates
remain. See the dated log; continue only the newly requested work above.

2026-09-16 complete: **T-017 / F-020 shipped as v0.7.1**, release commit
`8d8ad5654950d7f720c427aa4a396ec93927af5f`. About shows download progress and
offers Restart now after installation, with session-loss warning and failed-
spawn retry. One toolbar row places the hamburger menu right of the URL.
Rust CI 35164990594, JSPLAN 35164990612, Pages 35164990646 and release
35166215804 pass on that commit. Public checksum/install/reinstall,
worker/session/Boa, desktop/icons, v0.7.0 upgrade/no-op and public native
restart/theme/scale/bookmark acceptance pass. See today's log for receipts.
Scrolling was diagnosed as immediate 100-logical-pixel wheel jumps; short
target-position animation was recommended, not implemented. No release gates
remain; further feature work needs a new request.

2026-09-16 complete: **T-016 / F-019 shipped as v0.7.0**, release commit
`79488712b2228ba8080c53757e3e8f70a173b3fa`. Menu, Back, Forward, Refresh and
Bookmark sit left of the URL; selection highlights only visible URL text.
Local bounded bookmarks support save/open/remove, restart and shortcuts.
Rust CI 35160797175, JSPLAN 35160797233, Pages 35160797223 and release
35161878680 pass. Public archive/checksum, exact curl install/reinstall,
worker/session/Boa, desktop/icons and actual v0.6.0 update/no-op recheck pass.
The public binary repeats native history/refresh/bookmark/restart acceptance
and existing scale/theme/native/CDP checks. No engine feature was added.
See today's log for receipts. No release gates remain; stop this request here.

2026-09-16 complete: **T-015 / F-018 shipped as v0.6.0**, release commit
`363065dc17b51d8159d3434b74e393686bdc9d99`. System follows desktop DPI (192 DPI
selects 200%); saved manual 75..300% sizes and Ctrl+plus/minus/0 scale controls
and pages with crisp text and consistent logical input/CDP geometry. Rust CI
35156845128, JSPLAN 35156845107, Pages 35156845115 and release 35158103311 pass.
Public checksum/install/reinstall, worker/session/Boa, desktop/icons and actual
v0.5.0 upgrade pass. The public binary repeats System/manual/native/CDP,
persistence, scroll/compact/4K acceptance. The extra no-op updater recheck hit
GitHub's anonymous API quota and is not claimed successful; the installed
version is verified. See the dated log and docs/UPDATES.md. This is whole-browser
size, not per-site zoom, monitor-specific Wayland support or new CSS.
No feature/release gates remain. Stop: further engineering requires a new request.

2026-09-16 complete: **T-014 / F-017 shipped as v0.5.0**, release commit
`8c457e04a8ce00dd8cf81802da35a054d3bad8ec`. Menu > Settings offers persistent
System/Light/Dark controls with live Linux desktop preference following.
Rust CI 35150643020, JSPLAN CI 35150642873, Pages 35150642969 and release
workflow 35152075966 pass on that exact commit. Public checksum, exact curl
install/reinstall, worker/session tests, desktop/icons and actual v0.4.1
self-update pass. Native public-binary tests cover System changes, explicit
overrides, restart persistence, both portal APIs and unavailable-portal fallback.
Light/Dark screenshots are visually inspected. Page colors, HTTP red warnings,
optional chrome and engine behavior are preserved. Public archive: 7,879,494
bytes, within the unchanged 8 MiB updater cap. See the dated log for receipts.
No release gates remain. Stop here: further engineering requires a new request;
Google and the remaining JSPLAN roadmap stay deferred.

2026-09-16 complete: **T-013 / F-016 bounded Boa integration shipped as v0.4.1**,
release commit `02b413f27e8ddce9b6408887317f08cd9b9b86b7`. The opt-in production
path uses Boa for inline scripts, bounded Promise checkpoints and retained DOM
events. See [the explicit process profile](docs/BOA.md). Rust CI 35139133042,
JSPLAN CI 35139133037, Pages 35139133092 and release workflow 35140430106 are
green on that exact commit. Public archive/checksum, exact curl install/reinstall,
version/About identity, worker/session selftests, real Boa fixture execution and
desktop/icons pass. Two installed-binary native and two external CDP journeys
pass, with retained-event requests, zero traps and readable fatal-loop recovery.
Actual v0.3.0 and v0.4.0 binaries update to v0.4.1, then pass a no-op update check.
The public archive is 7,240,140 bytes compressed and 23,746,560 unpacked, within
the unchanged 8 MiB updater cap. The size-optimized, symbol-stripped release
preserves engine source, dependencies, resource limits and panic behavior.
v0.4.0's tag/assets remain immutable; its oversize-package failure and the full
receipts remain in the dated log. No release gates remain. Stop here: further
engineering requires a new request. Google optimization remains deferred.
No dual production engine or fallback.
User clarified publication goes directly to main; PRs are not the default for
user-directed work. See the standing instruction in AGENTS.md.

Deferred JSPLAN roadmap; all later engineering requires a new request:

1. **Remaining P1/P2:** comprehensive cooperative work/heap control, expanded
   language/lifecycle acceptance and a broader application profile. Process-v1
   supplies enforceable final containment, not complete native/parser/regex/GC
   work accounting or full adoption-gate completion.
2. **Remaining P3/P4:** external script/module loading, general tasks/timers and
   broader DOM integration, then pinned
   React/Vue applications with real input and long-session acceptance.
3. **P5/P6:** Measured interpreter optimizations, then optional baseline JIT with
   an explicit executable-memory/isolation design and evidence it pays off.
4. **P7/P8:** Named V8 API consumer, then selective optimizing JIT, wider apps,
   architectures, tooling and Wasm as separately scoped work.

F-016, the full P1 gate and P2-P8 exit criteria remain incomplete. The selected Boa
backend does not establish React/Vue browser applications or V8 compatibility.
The initial research comparison remains reproducible in `experiments/jsplan`;
its [historical results](docs/jsplan/RESULTS.md) are not rewritten as full conformance.

2026-09-16 complete: **T-011 / F-014 shipped as v0.3.0**, release commit
e3ac7a7b873eb080baf0fa9be61b343b06cbbcb9. Rust Stylo, bounded same-origin CSS/images
and generic table/inline layout are accepted at 1024/1280 desktop widths. All
normal CI gates, including the language/resource assertions and 26 native/26 CDP
journeys, passed locally and remotely. Exact-commit Pages/release, public checksum,
fresh install/reinstall, worker, desktop/icons, real v0.2.1 self-update and fresh
public-binary HN navigation passed. Stop this request here. No further feature
work or Google/JavaScript optimization is authorized by this completed task.

2026-09-16 completed: **T-012 / F-015**, diagnosed HN styling, added verified
automatic self-updates and About compile identity, published v0.2.1. Diagnosis:
linked CSS loading/cascade/table layout remain absent. The HN implementation goal
below stays planned; this request does not silently expand into that engine work.
v0.2.1 includes the unpublished v0.2.0 extraction, closing T-010 / F-013 too.
Release commit 830c6ca4ede1ccd5c23d3b73ebfd89aca06729ef: exact-SHA Rust CI,
Pages, tagged release, public install and native public updater upgrade all passed.
See the 2026-09-16 log. Stop this request here; HN engine work remains planned.

Completed user-directed goal: **T-011 / F-014: Hacker News desktop rendering**.
See docs/HACKER_NEWS.md for the bounded scope and completed acceptance evidence.
Google/JS optimization remains deferred. This does not complete the formal MVP.
The conversation tracker still needs the user to cancel its unfinished Google
goal before the new goal can be activated there.

Historical task: **T-010 / F-013, now shipped in v0.2.1**. User approved
Butane (JS), Sparkle (HTML/rendering), Chassis (services/optional UX) and mg-browser
(platform host), including push to main. Verify independent embedding, preserve
worker isolation and native/CDP journeys, then finish the versioned release and
public-installer gates. Drop-in compatibility and ThermiteOS implementation are
future tasks, not part of this extraction.

Historical 2026-09-09 checkpoint, superseded by the release above:
source was published at a444cada85ec80e8ac0df6858b63f4f980e4c3b8. Local component,
package/installer and all 26 native/26 CDP journeys passed. Release tagging needs
an authenticated git/tag-capable path: shell Git has no credentials, and the
current connector exposes branch/file operations but no tag/release operation.
Do not claim v0.2.0 is publicly installed until its release workflow and public
smoke check pass. The site explicitly identifies the binary as pending.

This queue is ordered; planning entries do not imply implementation has begun.

Completed release follow-up: v0.1.1 is published for the HTTP warning and
punctuation changes; installer/site, clean install and v0.1.0 upgrade are verified.
Release commit: 0c72c8b898f66a8e3e0ad20c8e73eaa4dc165676. Standing
user policy: future user-facing features include a new binary release and public
installer verification before handoff; docs-only changes do not need a release.
No new browser compatibility iteration is included.

2026-09-08 follow-up: user authorizes project-text em-dash replacement with colons,
plain HTTP with a red title/address strip, and Ctrl+L location access. Keep this
small UI/navigation change separate from deferred compatibility work and the
immutable v0.1.0 release.

## Release mode : supersedes the historical queue below

**Completed 2026-09-08:** v0.1.0 Experimental Preview is publicly released at
https://github.com/pierce403/mgbrowser/releases/tag/v0.1.0 from
392867f5f059cc34162360b5a63c4f16b62d6fcc. Exact-commit Rust CI and Pages, tagged
release workflow, public checksum installer, installed version/worker selftest
and desktop/icons all passed. Stop here; deferred engineering is not automatically
reactivated. This closeout changes documentation only, not the release tag/binary.

1. **T-009 / F-012: Complete : shipped v0.1.0 Experimental Preview.** Freeze engine and
   compatibility at 4b9a5f74b09f4e3092f26d5c61d6b8a04e22a4da. Package Linux x86_64
   X11/XWayland binary, MIT/license inventory, installer, Mg identity and launcher.
   Get exact-commit Rust CI and Pages green, tag v0.1.0, publish the GitHub release,
   verify public assets/checksum and the exact curl install command, then stop.
2. **After v0.1 only:** Google/JavaScript/storage work, external scripts, broader
   CDP, CSS/images, autoresearch evaluator and expanded corpus remain deferred.
   Do not resume them as part of release work. Formal F-007 MVP gates are unchanged.

The following is historical engineering context, not the active task ordering.

Latest completed local increment: bounded Object.create descriptors under
docs/OBJECT_CREATE.md. Fresh data/accessor properties, typed keys, flags and
original receivers pass independent language/resource tests and a real-worker
form. Compact storage preserves ordinary Property64 and Bootstrap26,880. Eight
public allocator cases and seven private groups verify actual allocation,
admission-before-callback and moved payloads; the public example is a CI guard,
not the general research executor. The existing 23-case AST probe is unchanged.
One subsequent Google attempt submits its real form but still renders no results.
This response has no unsupported descriptor error; its first failure is a later
AST admission request. Next: independently measure remaining retained AST/source
ownership before adopting another bounded storage change. Do not raise the cap.
Function.prototype callability remains separate, unadopted work.
Exact publication evidence is recorded separately in the daily log.

Retained restricted page realms and real later click/submit events now pass the
independent local contract in docs/PAGE_SESSIONS.md. The current aggregate passes
1,193 debug tests, 1,080 selected release checks and 25 native/25 external CDP journeys
(excluding repeated child test summaries).
State, cancellation,
versioned edits, validated defaults and cumulative limits work without replay.
The latest live Google attempt submits through that session but still yields no
results. The full Google goal and remote Runtime/CDP compatibility remain open;
exact publication evidence is recorded in the daily log.

Latest steering : **T-008 / F-011:** Initial CDP automation subset implemented, published and verified locally and in GitHub CI. Use the external CDP client for browser checks. Full protocol support remains the long-term contract, expanding with actual Network, Runtime/Debugger, frames, CSS and other browser capabilities; no stub-success compatibility.

1. **T-001 / F-001, F-002:** Publish foundation and verify GitHub Pages, exact deployed content, custom TLS, and HTTPS enforcement. Complete; evidence in the 2026-09-07 log.
2. **T-007 / F-010, F-008:** Active user goal: open our browser, browse to Google, search, click the first result and attempt the destination. Bounded descriptors, static operator storage, core intrinsics and retained events are locally verified. Latest homepage HTTP 200 exposes its actual form and two later activations complete; search HTTP 200 still renders zero items/forms. Three scripts complete with two errors: Ast 377,733 is rejected after 4,135,770 accepted against 4,194,304, then the next script repeats the latched failure. No first result/destination or new required live stage completed. Changing responses are not a controlled comparison. Next: independently measure remaining AST/source ownership and specify any candidate before changing storage. Function.prototype callability, parent-brokered external scripts, broader events/timers and remote Runtime contexts need separate designs. Do not blindly raise limits, port challenge logic, substitute an existing engine or fabricate results.
3. **T-003 / F-003, F-004:** Initial native HTML-flow browser and local form→result→destination path verified. Expand keyboard editing, cancellation, document layout and navigation acceptance; full feature gates remain open.
4. **T-002 / F-003:** Choose project license and expand the initial local fixtures into the planned 20-case corpus. Linux X11/XWayland selected as current runnable target using Rust protocol code, without native font/codec/crypto backends.
5. **T-004 / F-006:** Use the deterministic local journey as an initial baseline; implement the general Rust evaluator and report schema. Do not start unattended research before limits and failure classification work.
6. **T-005 / F-005:** Add CSS flow and actual Rust-decoded page images in individually tested contributions.
7. **T-006 / F-006, F-007:** Candidate comparison, outside-contributor reproduction, release packaging and MVP acceptance.

For each task record scope, relevant feature IDs, hypothesis where applicable, acceptance evidence and unresolved blockers in the dated log. Split tasks before implementation if they cannot be reviewed as a bounded change.
