# Contributing

Start with `FEATURES.md` and `TASKS.md`. This is pre-MVP: useful contributions include fixtures, browser behavior, and the next JavaScript/DOM integration work. A browser executable and local interaction check are available; see `docs/RUNNING.md`. The general automated experiment runner is still planned.

Open an issue to coordinate larger work, then submit a focused PR linked to a feature. Include the problem, observable behavior, reproducible validation and limitations. Update feature acceptance, the daily log and generated website status with your contribution. Humans and agents use the same review bar; no paid model is required.

Every feature ships. Raise the version, add `docs/RELEASE-vVERSION.md` and run
`python3 tools/release-policy.py` with any feature. See
[docs/UPDATES.md](docs/UPDATES.md). PRs are for outside contributors only;
maintainers and their agents push tested changes straight to `main`.

Use `AGENTS.md` for the workflow and `docs/AUTORESEARCH.md` for experiment design. Keep evaluator/corpus changes separate from engine changes scored against them. Never include credentials or captured private browsing data.

For every commit, refresh the pinned WPT measurement and website score using
[docs/WPT.md](docs/WPT.md). Pages rebuilds and reruns the cohort and refuses stale
scores. Preserve known passes and runnable tests; update the expectation ratchet
only after review, never automatically to hide a regression. A corpus expansion
is a separate change with a new baseline, not a way to disguise a failed fix.

Project-authored code, documentation and original artwork use Apache-2.0;
see LICENSE and NOTICE. Contributions follow that project license. Preserve the
licenses and notices of any third-party material. The original published
v0.1.0/v0.1.1 archives retain their MIT license.
