# Candidate learnings

- 2026-12-26: A fresh page worker can call CSS.supports or mutate element.style
  before its first style computation. Test preference-gated CSS features through
  each cold entry point in a separate process. Other tests in a shared process
  may already have initialized Stylo preferences.

- 2026-10-23: The fixed Window host sampled a raw asynchronous Init after a
  Browser poll but before main-thread charge/ledger publication. A fresh
  check-score run retained a Correlation error and unknown initial quiescence;
  it was not adopted. The test-host correction defers only that unacknowledged
  loading/initial state without consuming a cursor, preserving strict checks
  after acknowledgement and all cleanup/deadline limits. Two deterministic
  pure families cover both interleavings and acknowledged negatives. This is a
  host sampling lesson, not permission to trust raw callbacks or waive failures.

- 2026-10-22: Authored Window-error and Promise-rejection native/CDP fixtures
  intentionally retain execution diagnostics after cancellation. Dedicated
  checkers require the exact expected diagnostic and partial transaction while
  preserving the older diagnostic-free checkers. Their negative controls reject
  missing/extra/erased errors, phantom tasks and invalid/renewed counters. Both
  native paths now also pass in the public v0.9.12 helper acceptance, recorded
  in the dated log. Curator extends browser-check for this recurring
  acceptance pattern, not to count these authored controls as WPT passes.

- 2026-10-21: Expanded WPT validation took over 20 minutes to publish its
  canonical artifact, exposing a race against the native publisher's 18-minute
  wait and documented 20-minute build maximum. The old native failure's exact
  cause remains unconfirmed because log access was denied. A separately reviewed
  two-lane runner reproduces all case/pixel/request evidence locally in 471.514
  seconds versus 1,029.827 sequentially, without changing engine or shared limits.
  Actual cold CI and public delivery, not that local speedup alone, establish
  publication success. Do not treat a denied log as permission to change authority.

- 2026-10-21: Expanded-source WPT review found exact pixel matches where both
  sides ignored writing modes, element scrolling or static-position behavior.
  Empty-image controls alone did not catch these nonuniform shared failures.
  The reviewed generic diagnostic-free pass prerequisite keeps these failures
  visible without modifying upstream bytes or selecting cases by outcome.
  Reference equality still does not independently prove every feature works.
- 2026-10-21: A test-host ScriptRuntime wrapper initially acknowledged validation
  before Chassis, consuming the session's exactly-one acknowledgement slot.
  Review caught the bug; strict pending-state mocks now enforce the contract
  that permissive mocks missed:
  defer wrapper duration into Chassis's combined charge; rejected replies charge
  once before cancellation. Real Boa scripts and the original 24 cases pass
  after correction. This did not change worker accounting limits.

- 2026-09-23: Release version bumps must synchronize the excluded JSPLAN
  workspace's local mg-butane lock entry and exact dependency-audit records.
  Previous v0.7.1/v0.7.2/v0.8.0/v0.9.0 changes did this; the initial v0.9.1
  candidate omitted it and failed --locked before research execution. Curator
  added the recurring check to publish-site, without changing third-party pins
  or weakening the research gate. See the dated log for correction evidence.

- 2026-09-17: Inspector context-menu, compact resize and three-tab About tests
  independently accepted an unchanged previous framebuffer while a requested
  new paint was still computing. Requiring actual requested control/text pixels
  plus stability fixed the native waits without relaxing page equality, query,
  worker or resource assertions. Curator promoted this repeated observation to
  browser-check. Exact artifacts/failures are in the dated log.
- 2026-09-17: Sequential tab-smoke cases lost their owned Xvfb connection when
  the final client disconnected between cases. Its private display now uses
  `-noreset`; the full three-scale/script/restore journey passes. This is a
  test-display lifetime observation, not a browser or global display workaround.

- 2026-09-07: One manually invoked script-worker baseline redirected the restricted child's stdout to a regular file and correctly hit its zero file-size limit. The normal pipe-based protocol returned a valid bounded reply with the same source and unchanged restrictions. Preserve the failed harness output separately; this is a local harness observation, not permission to weaken worker limits.

- 2026-09-07: Feature status and work-log date drive a generated region of the project page. Initial local and GitHub CI validation passed; Pages served matching bytes. The rule is recorded in AGENTS.md and publish-site.
- 2026-09-07: Certificate approval and HTTPS enforcement settings propagated before an already cached HTTP response changed. Check live HTTPS independently and avoid treating a successful settings mutation as proof of redirect behavior.
- 2026-09-07: One documentation-only CI run hit the shared 50-second scripted-CDP deadline on its final fixture after all tests/native journeys and 16 total CDP journeys passed. The same implementation previously passed. Two eight-fixture browser batches pass the exact local replay with17 native/17 CDP destinations; remote verification follows. Every check is retained and harness scheduling remains distinct from browser/worker resource limits. This is a single observed timeout, not general guidance to relax limits.
- 2026-09-07: One core-intrinsic local CI replay exited when a CDP readiness loop read the child launch log before background redirection created it. Missing log is a pending readiness state, not browser failure. Guarded the five identical reads while preserving process checks, deadlines, HTTP readiness, read errors and final assertions. Independent shell cases and corrected replay are recorded in the daily log. Curator leaves this single observation here; no broader skill or limit change.
- 2026-10-21: Timer eligibility belongs to the currently running HTML task, not
  every callback's ancestry. A Promise checkpoint is not a timer task; its newly
  created timer must not inherit direct timer nesting. The v0.9.7 controls pair
  direct nesting with Promise-created timers. Shared pending/lifetime admission
  and traced callback/argument roots are independent of that eligibility rule.
- 2026-10-21: The new hidden-tab timer fixture initially navigated between two
  documents with identical title/input markup before caching CDP node IDs.
  Review required one full snapshot proving the exact destination URL and
  disappearance of the old document's unique marker, followed by fresh IDs.
  A matching title alone was not proof that asynchronous navigation completed.
- 2026-10-21: Sequential packaged page/task acceptance found no live fixture
  listener but two server-side TIME_WAIT sockets. Its non-reusable Python bind
  incorrectly called the port occupied. A reusable-address probe plus unchanged
  exact child/listener ownership fixes this particular harness failure; real
  ephemeral controls distinguish TIME_WAIT reuse from a still-active listener.
  This is not permission to reuse an unrelated service or enable SO_REUSEPORT.

- 2026-10-22: A five-case probe against the exact public v0.9.10 retained worker
  confirms bundled lifecycle, zero empty-start work and Ready at exactly 256
  pending / 2,048 canceled lifetime admissions. A queued-lifecycle increment must
  explicitly migrate these premises while retaining the same inclusive limits;
  adding two to every expected counter is not valid when source execution was
  already fatal. The probe also reproduces a document capture-stop phase bug.
  These are recorded baseline observations, not completed queued lifecycle or
  full-harness readiness. docs/DOCUMENT_LIFECYCLE.md fixes the next contract.
- 2026-10-22: A new queued-DCL fault control exposes one specific Closed cleanup
  edge: at 255 retained events, the DCL callback queues a Promise then throws;
  its Window error reporter exhausts record 257 and closes the host before the
  normal checkpoint. Dropping only host tasks leaves one VM job pending. The
  existing engine cancellation latch clears that residual queue, conditionally
  after host drops and without replacing an earlier fatal reason; outward Closed
  and the uncompleted lifecycle prefix remain. This does not prove all VM roots
  release without Context teardown or justify a general test-only GC repair.
- 2026-10-22: Native navigation readiness has two separate proofs. For the
  owned script-free scale fixture, new LOADED plus a matching old WM_NAME can
  precede mandatory lifecycle completion. The helper now requires that new
  navigation's real Init/DCL/load accounting and acknowledgements before its
  unchanged single click and PAGE_EVENT_APPLIED check. Three pure controls and
  a fresh full thirteen-helper run on public v0.9.11 pass. The first public
  timeout's exact click-admission timing was not logged: do not generalize that
  inference into a proven browser defect or call title equality a paint barrier.
  Together with the prior same-title/old-frame observations, curator records
  this readiness-versus-input-proof distinction in browser-check.
- 2026-10-22: The typed observer's sixteen frozen authored controls pass through
  both actual normal release-mode workers and a separate real Browser/resource
  broker host. A captured harness Ok can precede queued unhandled/Handled errors:
  cases 13/15 actually publish Settling before Finished with sticky native failure.
  MissingCompletion and the genuine unchanged 10-second file Timeout remain
  different outcomes. Curator records the two acceptance paths and same-deadline
  cleanup reservation in browser-check; none of these authored controls adds
  upstream passes or proves public/native delivery by itself.
- 2026-10-22: Package A's installer fixture correctly rejected an inherited
  MGBROWSER_NO_AUTO_UPDATE=1: that intentional product opt-out omits the marker
  the default-install test requires. The corrected owner removes only that
  variable for default installer checks; native/worker opt-outs stay intact.
  Fresh package/public installation passes without changing installer/assertions.
  Curator records the environment distinction in publish-site; keep the failure.
- 2026-10-22: For the pinned complete Window harness, genuine setup({output:false})
  cancels and rearms its normal file timer: actual new-profile Init has four
  lifetime admissions and three pending, versus original V1's three/three in the
  frozen sibling. Cancellation is not lifetime credit. Optional assert-record
  tracking is disabled, but the deliberate assertion still produces typed Fail.
  Derive source nodes from actual documents (10/12/18 in the frozen controls),
  not the original authored fixtures' node 1. These local controls do not add
  upstream passes or prove public delivery. Curator preserves the separate
  original/new suites, exact source/MIME proof and native-before-parent failure
  requirement in browser-check.
- 2026-10-23: Parser-backed modern style controls distinguish specified CSSOM
  values from raw DOM attribute text. A valid named write must replace existing
  importance even when the value is equal; cssText replacement must create an
  explicit empty style attribute on an absent owner. Structural membership must
  not call the getter or spend its result quota. Fresh restricted children and
  retained lifecycle/click checks exercise actual first parse, native atoms and
  cumulative requested-System storage; they do not prove complete cooperative
  parser budgeting. Curator records these verified distinctions in browser-check.
- 2026-10-23: In the complete static cohort, failed script pages can lack render
  metadata while still retaining actual worker logs. A data reviewer derived
  from metadata alone missed fifteen longstanding typed failures and three
  newly typed balance failures. Source-derived membership plus actual log
  inventory covers52 scripted pages/156 phase reports per run, retaining the
  older37-page subgroup. The corrected pure-data review passes with unchanged
  producer/assertions/score. Do not infer an empty runtime from absent render
  metadata or substitute old pixels for a current typed failure.
- 2026-10-23: The definite atomic-inline proof now passes in normal local
  packaging, tagged-release CI and actual public-installed lanes at 1x and 2x,
  alongside the unchanged physical proof and thirteen existing helpers. Literal
  native pixels precede secondary BoxModel checks; real input, lifecycle,
  requests and System receipts remain separate acceptance. CDP input remains
  logical at 2x. Curator adds this verified procedure to browser-check; full
  inline/baseline/intrinsic support and hidden diagnostics are not inferred.
  See docs/ATOMIC_INLINE.md and the 2026-10-23 public closeout.
- 2026-10-23: The Playwright probe's scriptsEnabled:false label outlived the
  production default-off policy. Explicit --disable-scripts and a shared pure
  launch configuration now bind actual argv to the recorded policy. The fresh
  public19 probe still genuinely fails attachment on both transports; correcting
  setup does not add client acceptance. Its internal file logs need separate
  byte admission, and direct-child shutdown alone is not group cleanup. Curator
  records these verified boundaries in browser-check without changing the
  pinned client, compatibility assertions or existing worker/transport limits.
- 2026-10-23: The native move proof exposed two test-premise errors, not browser
  defects. Workspace IDs share one allocator and the initial CDP page has a
  special alias; bind the next actual discovery target to its native TAB record
  rather than assuming page-2. In sync_geometry, TABS count is workspace-wide
  and groups is per window. The corrected complete local proof preserves three
  real roots through detach/redock and checks actual closed-target rejection,
  eight native/CDP images and normal final browser exit. Curator records those
  source-specific diagnostic meanings in browser-check. Earlier failed owners
  stay ERROR; a repaired data-only audit is not a fresh native execution.
- 2026-10-28: Explicit user instruction: always commit and push finished changes
  immediately without waiting to be asked, and for every user-facing browser fix
  tag and push the `v*` release so `.github/workflows/release.yml` updates
  GitHub `releases/latest` (which `mgbrowser --update` queries) and verify live
  delivery with `tools/public-release-smoke.py`. Pushing `main` alone does not
  advance `releases/latest` or deliver updates to installed binaries.
- 2026-10-29: When running local smoke scripts that wrap `xvfb-run` inside
  `timeout` from a PTY-backed harness, redirect stdin from `/dev/null`
  (`< /dev/null`) or pass `--foreground` to `timeout`; otherwise `timeout`
  places `/usr/bin/xvfb-run` (`stty size`) into a non-foreground process group
  and the kernel stops it with `SIGTTIN` (`do_signal_stop`). Keep
  `[profile.release]` `lto = "thin"` enabled so `mgbrowser-linux-x86_64.tar.gz`
  stays well below the 8 MiB (`8,388,608`-byte) self-updater download ceiling.

- 2026-11-04: Rounded shape scrolling must translate both rectangle edges before
  physical-pixel conversion. Zero-scroll screenshots missed height inflation;
  pixel-equivalence controls at nonzero scroll and fractional scale catch both
  fixed backgrounds and rounded clipping masks.
- 2026-11-04: Downloaded CSS may list italic font faces before normal ones. A
  one-base-per-family renderer must choose a normal base explicitly instead of
  letting stylesheet order silently make normal text italic.
- 2026-12-26: Exercise both sides of the preferred height when testing a
  column flex basis. A large height can leak into intrinsic sizing while a
  small height can be lost as the cap on an automatic minimum. Compare
  `flex-minimum-height-flex-items-029` with `030`. Check a non-square ratio
  with padding to distinguish content-box and border-box stretch transfers.
- 2026-12-26: Compare a plain HTML document with the same source plus an
  empty style attribute. Check painted geometry, script measurements and a
  second click. A worker's node arena omits the original doctype, and a
  native edit must project in the page's original scripting mode to keep
  visible `noscript` content.
- 2026-12-26: A flattened range from a flex or grid participant list can
  span several sources under one `display: contents` child. Test baseline
  alignment as well as normal paint. Index the same flattened list in both.
- 2026-12-26: Test adjoining margins against the first text baseline, the
  next block's top and the parent's measured height. A zero height alone
  does not mean the box has no line. Check whitespace, hidden children
  and text in a clipped empty-height box separately.
- 2026-12-27: For a native scale probe on plain HTML, sample text away
  from collapsible margins. Locate both painted form controls before
  injecting input. Check the result against the actual rendering at
  fractional scale. A high DPI frame can contain a completely uniform
  2× sample because the measured rectangle is blank.
- 2026-12-27: When a replaced child has a percentage height, intrinsic
  width can depend on its parent's definite content height. Exercise
  two live containing heights and return to the first to check caching.
- 2026-12-27: A table's CSS height sizes the grid. A flex allocation
  includes captions. Compare border-box and percentage heights, then
  check click targets against the final row and its clips. Recursively
  measuring a bottom caption twice in a measurement pass can exhaust
  the work budget on a short chain of nested tables.
- 2026-12-27: After reparents in the HTML parser, validate the whole
  arena with `project_nodes` as well as comparing rendered pixels. A
  text child can already be at the maximum depth. Cover duplicate end
  tokens inside a hidden element even when the start token is ignored.
- 2026-12-27: In the loopback CDP tests, set the short socket polling
  interval after the WebSocket upgrade. Delay acceptance after peeking
  the first client byte to exercise a slow upgrade independently of
  delayed message delivery.
- 2026-12-27: Pair explicit html/body fixtures with versions omitting
  one or both start tags. An unclipped DOM bounding rectangle can be
  correct while paint, viewport extent and input still lose a link.
- 2026-12-27: For adjacent proportional allocations, inspect every
  boundary pixel and count hits on both sides. Painting from rounded
  origins and hitting from floored origins can disagree even when
  widths match. Test tiny scaled links with and without a transformed
  ancestor and check rebuilt clips after sticky or positioned layout.
- 2026-12-27: Check float shrink-to-fit with both text and a fixed-width
  child. An outer intrinsic measurement can duplicate fixed text edges
  and omit percentage padding when measured against a zero basis.
  Compare the next float's position with the first float's margin box.
- 2026-12-27: Check both automatic inline widths and actual cursor
  advances. A 50 px outer allocation can fit the admission check and
  still move the next element by 60 px if reused as a border width.
  Include signed negative advances, both sides of a wrap boundary and
  a vertical-only percentage edge as separate controls.
- 2026-12-27: Compare a fixed-width inline child with and without a
  short text node inside it. A copied parent style on the text can
  inflate the parent's contribution again. Check the same edge case
  with a collapsible whitespace node between inline siblings.
- 2026-12-27: When a flex alignment comparison fails, inspect the
  reference's inline boxes. Matching outer heights can conceal two
  different baselines. Vary text wrapping and overflow independently
  and check the following block's position as well as the label.
- 2026-12-27: Test inline edge alignment with a taller word beside
  a smaller baseline group, then reverse their sizes. Check the
  previous and following lines. A correct outer height can hide a
  shifted group. The outer vertical alignment of an atomic box should
  not reposition its own anonymous text a second time.
- 2026-12-27: For an intrinsic flex width, compare a floating row in
  a wide block and a zero-width block. Measure the container as well
  as its child. A correct final child width can mask a bad contribution
  to the parent, especially when min-width or max-width wins over a
  fixed basis. Include the automatic minimum and an explicit zero.
- 2026-12-27: For baseline alignment, vary the height of a fieldset's
  legend separately from its font. A taller caption should advance
  the content and its aligned peer together. Include a second legend,
  an ordinary heading and an empty fieldset to identify which box
  supplies the baseline.
- 2026-12-27: Test stopPropagation at the target in capture as well
  as in non-capture. The reported phase is the same, but these are
  separate listener groups. Put a canceling handler in the second
  group and check whether the link or form keeps its default action.
- 2026-12-27: For passive listeners, test both nesting directions.
  An active listener inside a passive one should still be able to
  cancel its own event. A passive nested listener can also refer
  to a different, active outer event. Check both flags after return
  and after a throwing handleEvent getter.
- 2026-12-27: Inspect image layout in the reference as well as the
  test. A vertical stack of flex items can already have the correct
  dimensions while its block-image reference sits on a single line.
  Check the containing direction through inline links. For floats,
  distinguish the percentage basis from the room left for placement.
- 2026-12-27: Test image minima with and without room for the
  preferred size. Set an explicit basis above and below the natural
  size and switch between the two sizing boxes. Check a non-square
  image with unequal horizontal and vertical padding so transferring
  a border-box ratio cannot accidentally match the content ratio.
- 2026-12-27: Creating a tab can cause the X11 host to report every
  pane's dimensions again. Test sibling creation with a visible tab
  strip as well as a new headless page. Compare CSS metrics, actual
  PNG dimensions and the worker's inner dimensions after a native
  resize, both before and after an explicit protocol clear.
- When a host geometry change can schedule worker work, replay the
  native Runtime move proof as well as plain viewport checks. Adding
  the first tab strip can resize a live target during a host-only move.
- 2026-12-27: When enabling an image codec, check the responsive
  MIME and URL filters, the standard and interactive response
  loaders, and actual paint. A direct decode test misses cases
  where the browser never requests the supported resource.
- 2026-12-27: A fetch order change cannot recover a document
  image omitted during discovery. Exercise candidate slots
  separately from requests and bytes. Compare both orders on
  identical saved inputs, including the rejected resources
  available for the other order.
- For boxes with visible overflowing links, test the box itself via
  layout or live geometry. CDP currently includes the descendants
  in its union, so compare painted backgrounds independently.
- 2026-12-27: To test a rounded image, sample the curved content
  edge separately from the border and background. Include a shifted
  sticky ancestor and a transformed image. Both paths rebuild clips.
- The JSPLAN original-source fingerprint includes private test
  modules inside Butane runtime source files. Check it before
  refactoring those fixtures. Integration suites can share their
  expected diagnostic spellings independently of the runtime.
- When sharing a rendering fixture, compare the original test-name
  set for every integration binary and preserve any stricter probes
  separately. A pixel probe with bounds assertions is different
  from one that only indexes a buffer.
- When a stretched table should exceed its row height, test both
  the unwrapped and flex-narrowed case. Check the next block and
  a click below the row edge independently of visible overflow.
- For captioned tables, compare the CSS grid rectangle and the
  complete DOM wrapper independently. Check both axes with a
  caption that wraps only after max-width clamps the item.
- Use separate Cargo target directories for scratch workspaces whose
  local crates have matching names and versions. Verify reproducibility
  on a fresh build if a result changes with build order.
- When sharing resource checks, compare each original helper with
  the expanded replacement. Keep separate variants if a subset
  of the suites independently asserts an extra bound.
- Check link ink and inactive whitespace separately on tall lines.
  Also measure the next block and the baseline exported to another
  inline box. Correct text placement alone can hide a changed advance.
- For half-pixel baseline offsets, sample both endpoint pixels and
  both adjacent misses. Include a label whose supplying font and
  line height differ from its parent and from the aligned box.
- In preferred-width tests, pair an empty padded span with a
  zero-width inline block. Their advances alone cannot tell whether
  two spaces belong to one collapsed run.
- For SVG sizing, compare equal ratios with different viewBox units,
  then repeat with a fixed sibling. Keep a separate image-element
  control, even when it uses the same SVG markup as a data resource.
- When consolidating recursive tests, keep each child branch and its
  assertions intact. Check individual stream caps and stdin inheritance.
  Exercise unsuccessful exit, timeout, overflow and cleanup separately.
- For auto-height flexboxes, distinguish the final line height, a
  definite percentage basis and the unclamped flex base. Include
  matching min/max bounds with a percentage-height item, a child
  of a stretched item and a nested grid area in regression tests.
- For a flex column, check line breaks separately from the final
  distribution. Include at least one percentage item with matching
  or conflicting bounds and one oversized inflexible item.
- A normalized percentage can equal the closest whole-pixel ratio
  in f32 even when its true product is fractional. Check a positive
  residual in a subtractive calc and distinguish enclosing geometry
  from the actual visual pixel edge.
- A libtest filter can succeed with zero tests. Confirm a named
  passing child and its entry flag after module moves. Check the
  JSPLAN source pin even for private test code.
- When a descendant overflows, compare its rectangle and the parent
  background separately. The CDP flow model encloses both, while
  the CSS layout box and the visible pixels have different roles.
- For shared session fixtures, reconstruct every field from the
  defaults and overrides. An absent observer differs from a present
  observer with the explicit disabled value.
- Before using an inline flex item to set the line font metrics,
  check replaced controls, collapsed items and empty groups beside
  other boxes. Verify the following block even if the flex box fits.
- To distinguish a JSON size error from a parse error, pad an
  otherwise valid versioned file with spaces to the exact limit.
  Repeat with one more space and compare the saved bytes.
- A history entry count alone cannot guarantee reload. Check the
  serialized byte limit with escaped strings, commas and the final
  newline, then visit a page and reopen the saved profile.
- Test store cleanup after both a partial write and a failed
  rename. Check the old destination, the temporary file, and a
  fresh edit after releasing the lock.
- Two suites may use the same realm checks with different authored
  pages. Keep page and URL local, then compare every script and
  test body as well as the set of names Cargo actually ran.
- For explicit profile selection, seed two separate directories
  with different markers and check both reads and writes. Include
  the first target of a headless launch with no startup window.
- Check download completion when neither an explicit path nor a
  fallback exists. Use a real attachment, count both events and
  verify that the client finishes waiting even if no file opens.
- Use a dedicated virtual display for clipboard roundtrips. Verify that
  the caller's two selection owners survive and test the no-display path.
- Test explicit executable selection with another working build present.
  A missing path can otherwise produce a passing result on the wrong build.
- Check automation test refactors by expanding request builders
  and comparing owner, operation, arguments, group, world and
  edits. Match whole JavaScript literals including callbacks.
- Queue a second native command immediately after a profile action.
  Check the surviving tab, the notice and persisted bytes with a busy
  store and after retry. A blank in-memory view cannot prove deletion.
- For timed socket reads, test a process pause during a partial message.
  Verify both the original connection and the original timeout.
- When changing a control’s sizing box, compare checked pixels at
  and below twice the indicator inset. Test the last clickable pixel
  and the adjacent miss independently of the layout rectangle.
- Compare movement through every editor, including selection
  collapse, fields with inline completion and invalid byte offsets.
  Keep a separate test for moving twice in succession.
- Test a full backwards selection by shrinking it and then
  editing. A select-all flag alone loses the active endpoint.
- A no-op input test should include a fresh page projection.
  A local copy of the default with no edit version can hide it.
- Test replies held across a second paste and across expiry. Check
  both the receiving field and the lifetime of the reply window.
- Check delayed transfers across both actual edits and keys that leave
  the field alone. For X11 INCR wait for a property deletion before
  writing another chunk, including when splitting a UTF-8 character.
- On a private X11 fixture, a flushed click can still be queued ahead
  of the next menu paint. Check the target button before sending the
  next input. Verify the saved setting separately from the native hint.
- Compare elapsed and child CPU time for the actual worker request
  across core types. Equal resource limits can produce different
  outcomes on one machine. Check debug assertions and overflow
  settings in Cargo artifact messages for every tested profile.
- Build metadata has two independent checks. With no source edits,
  a repeated build should be fresh and a new commit on the same
  branch should change About. Test linked worktrees separately
  because their HEAD file lives in the per-worktree Git directory.
- Resize across the docking threshold with a browser dialog open.
  Compare its painted controls with Tab and Enter targets, then check
  the underlying editor after Escape or an Inspector shortcut.
- When sharing navigation fixtures keep generation, URL and response
  bytes at the call site, especially for a stale reply. Check enclosing
  test names independently of any local mock methods.
- When a dialog can gain or lose actions, test keyboard focus
  before and after resizing across a one-pixel threshold. Press
  Enter both with and without an intervening paint. In a disposable
  profile, verify the actual store as well as the focus indicator.
- At the first width that shows optional controls, check both the
  longest label and the panel margin. For fractional scaling,
  verify which logical side of a breakpoint the physical size
  actually reaches after rounding.
- Exercise list updates during a pointer press and between
  consecutive Enter events. Check which entry was removed and
  which URL was loaded. Include inactive lists reopened with
  keyboard input queued before the next frame.
- For tab startup measurements, check Cargo artifact profiles
  and compare launch to visible content separately from opening
  another blank tab. Include the default face, its bold sibling
  and a page with a downloaded font. Alternate trial order on
  each CPU and compare requests, native pixels and CDP views.
- Verify a selection change with and without a paint between
  focus commands. A range retained until paint can make the
  same edit depend on whether the host requested a screenshot.
- Test focus after dismissing a dialog by moving its selection,
  pressing Escape, then activating the prior panel choice. A stable
  text value alone does not check where the next Enter goes.
- For cross-tab saves, verify the file contents, permissions
  and status row independently. Delay one response until the
  other finishes. A valid file in the destination directory
  does not prove the history entry has its own path, and fixing
  ID reuse alone can expose a missing pending entry.
- Exercise text keys with fullwidth punctuation and supplementary
  scalars. U+FF08, U+FF09 and U+FF0D share numbers with X11
  Backspace, Tab and Return. Check submitted values as well as
  displayed glyphs and distinguish an explicit empty text field.
- Check an X11 layout change with the browser still open. Use a
  fresh private Xvfb, send the same keycode before and after,
  and wait for the first key's effect before updating the map.
- Keep a download response pending while opening another tab.
  Exercise both HTTP failure and success. A file save callback
  cannot deliver the error for a response that had no file.
  Fill the queue with a mix of pending fetches and ready bodies.
- When counting text work, include a long offscreen run with many
  hits. Measure copies before viewport clipping as well as visible
  pixels. Test the copy result with the same UTF-8 ranges.
- Check the downloads dialog while a real request is pending.
  Clear the list from one tab, finish the request, then verify
  both tabs and the saved file. A new button must not take the
  next Enter from Close.
- For a dialog advertised as a keyboard toggle, verify that the
  second press returns input to the page. Keep a different
  dialog's shortcut from closing or replacing the active one.
- When indexing lowercased characters, keep each original
  character boundary. A search for just the combining dot in
  the lowercase expansion of İ must not select half a scalar.
  Include repeated prefixes and the match cap in comparisons.
- Compare keyboard word movement and double-click separately.
  Hyphens join a clicked word but separate keyboard stops. Exercise
  whitespace, the end of a line, and invalid UTF-8 byte positions.
- Run the same page selection and Find commands with and
  without a paint after navigation. Compare the submitted
  clipboard text as well as the highlight and scroll position.
  A keyboard event can arrive before the next desktop paint.
- Compare Ctrl+S output bytes with complete decoded source at
  the preview and retention limits. Include a multibyte scalar
  across the preview boundary. Verify a refused save while a
  previous success message would still be visible.
- When sharing successful DOM checks, compare the exact output
  selector and navigation target alongside the raw source. The
  bound callback writes to a separate element.
- Test Inspector target rectangles at the minimum dragged width.
  At 320 logical pixels a tab can overlap the dock button even
  when its text fits. Check labels with the same font and size
  used to paint each row. Keep live frame timings out of static
  pixel comparisons.
- Preserve the first global property admission as well as the final
  padding in budget checks. Verify which phase each caller rejects.
- Keep the executable path and Cargo profile with Playwright results.
  An installed package, a local release and a debug build can have
  different outcomes on the same fixture under the same CPU limit.
- A CDP screenshot can come from an inactive tab. To test tab
  activation, also compare native pixels and title against the
  requested page and check which window received input focus.
- An HTTP fixture can loop at EOF with a read timeout set.
  Bound accept separately. Require the full terminator and
  fail immediately on a zero-byte read before it arrives.
- Test both the standard and prefixed property spellings against
  pixel expectations. A property can have an alias mapping while
  an earlier name check still skips it. Use a source with a
  different natural size to expose ignored sizing and position.
- Test keyword checks with a non-ASCII variable name as well as
  the keyword itself. An unrelated priority or function check
  can place its byte offset inside a valid UTF-8 character.
- A fresh tab has no previous Back or Forward entries even when
  the saved History list persists. Check the browser's actual
  per-URL visit counts after a restart to tell the two apart.
- A timeout can end a process before its interpreter starts.
  Check the actual leader handle and require a real child PID
  when testing descendant cleanup. Keep production timers intact.
- Opening a tab can be declined without a native error. Keep
  the saved URL until workspace admission succeeds. Test both
  a full workspace and the next retry after closing a blank tab.
- Check session restore at capacity, after a partial restore
  and again after freeing slots. Verify both the URLs opened
  and the previous-session list shown in each window.
- A loading tab may still display its last document. Test the
  saved session both before and after cancellation. Clearing
  data in between can reveal a spurious write on Escape.
- A profile writer can encounter a different file than the one
  seen at startup. Test a replacement after launch and recheck
  the current contents under the writer lock before publishing.
- Check the actual arguments from the running browser when
  testing an update. It chooses the tabs even when the new
  executable already understands local pages.
- A file collision is retryable only when creating a numbered
  download. Test a short write separately and require the partial
  file to disappear without changing the existing download.
- When sharing immutable faces, also test the next tab after
  removing temporary font copies and after closing every page.
  Compare local and downloaded text with a cold cache in each tab.
- Check a coalesced storage write at each affected point in
  replay. An update that fits the current map may cross an
  earlier removal or depend on space released later. Verify the
  original page, host replay and the next page.
- For a keyboard reopen test, wait for the native title as well
  as the tab count. A new blank tab and a restored page both
  increase the count by one.
- Check a selected search engine against the parsed form
  action and field name as well as the label. An already
  open page and an open address suggestion can lag behind
  the saved preference even when a fresh page looks right.
- A title can become blank after filtering controls or taking the
  display prefix. Check the final title before falling back and
  cover a real title whose text happens to equal the URL.
- Runtime-only cost comparisons can apply to a rejected call.
  Retain separate clean-report checks where admission must
  succeed. Count a child test repeat apart from its parent.
- Round-trip titles with an empty name and a URL longer than
  the display limit. Check both the label and the full saved
  destination before and after reload.
- Grouped worker timeouts need both parent polling gaps and
  child progress. Keep diagnostic failure separate from the
  deadline and verify reaping with a stalled local fixture.
- Check Find and Select All when changing the way a long
  address is displayed. Sparkle's ellipsis shortens the text
  runs that both commands use. Clipping alone preserves the
  full text of a partially visible run.
- At a narrow viewport, check both the original input box
  and its visible hit region. A field can extend past the
  right edge while its clipped hit region still fits.
- To check a cross-tab history clear, leave the suggestion
  list visible in the first tab and compare its rows with the
  same input typed afresh. A cleared profile file or updated
  document alone cannot verify the native menu.
- For native input at fractional scale, click the first and
  last painted pixels of the control as well as its center.
  At 125%, logical row 129 starts at device pixel 161.
  Dividing that pixel by 1.25 and rounding down selects
  the preceding row.
- For a column baseline test, vary direction independently
  of column order and wrapping. In horizontal writing modes
  the synthesized baseline stays on the left border when
  cross-start moves to the right. Measure offsets from the
  containing block and probe link hits after relative
  positioning.
- For clearance checks, compare the collapsed border edge
  with the float bottom on the requested side. Probe both
  the clearing block and the next sibling at exact contact
  and one pixel beyond. Give negative offsets room inside
  the clipping edge when comparing painted boxes with DOM
  geometry.
- For sharp box shadows, count the subsamples inside both
  the shape and its mask at the same coordinates. Multiplying
  separately averaged coverages can leave a fringe along
  coincident edges. Check pixels where the outer shadow
  extends beyond a link and verify a click there stays put.
- When a forced break ends an inline, compare the following
  sibling as well as the text. A hidden descendant, an empty
  inline, a static-position placeholder and collapsed spaces
  can all leave a similar token sequence. Include those
  cases inside a second span and check both directions.

- Compare CSSOM geometry with the unclipped borders from
  `styled_layout::compute_boxes`. Use `Frame::boxes` for
  Inspector coverage, which clips to ancestor overflow.
  Negative margins make these disagree even when the
  layout is correct. Include a display fallback such as
  flow-root in both paths. The DOM measurement can retain
  geometry even when the painted frame has a diagnostic.

- 2026-12-30: `git diff -- 'crates/*/src'` matches nothing and prints no error, so a
  review built on it can look clean while skipping the engines. Use
  `':(glob)crates/*/src/**'` and check the file count first.
- 2026-12-30: GitHub started no workflows for a push made moments after 131 PRs were
  retargeted (cause likely, not proven). After every push, confirm the runs exist for
  that exact commit before waiting on them; never tag a commit with no CI evidence.
