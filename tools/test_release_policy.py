#!/usr/bin/env python3
"""Release policy checks against throwaway repositories. No network or gh."""
import importlib.util
import io
import json
import os
from contextlib import redirect_stdout
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("release_policy", ROOT / "tools/release-policy.py")
policy = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(policy)

HOUR = 3600
FEATURES = """# Features

## F-001 : Website

Stability: stable

- [x] Site deploys.
- [ ] Public installer verified.

## F-002 : Rendering

Stability: in-progress

- [ ] Draws
  text.
"""


def cargo(version):
    return f'[workspace.package]\nversion = "{version}"\n'


def release(tag="v0.9.34", **changes):
    names = (policy.ASSET, policy.ASSET + ".sha256")
    return {"tag_name": tag, "draft": False, "prerelease": False,
            "assets": [{"name": name} for name in names]} | changes


class Repository(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(scratch.name)
        isolated = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
        isolated |= {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
        for role in ("AUTHOR", "COMMITTER"):
            isolated |= {f"GIT_{role}_NAME": "Test", f"GIT_{role}_EMAIL": "test@example.invalid"}
        environment = mock.patch.dict(os.environ, isolated, clear=True)
        environment.start()
        self.addCleanup(environment.stop)
        self.clock = 1_800_000_000
        policy.git("init", "-q", "-b", "main")
        self.commit({"Cargo.toml": cargo("0.9.34"), "FEATURES.md": FEATURES,
                     "src/main.rs": "one", "docs/RELEASE-v0.9.34.md": "notes"})
        policy.git("tag", "-a", "-m", "release", "v0.9.34")

    def commit(self, files, hours=0):
        self.clock += hours * HOUR
        for name, text in files.items():
            path = Path(name)
            if text is None:
                path.unlink()
            else:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
        policy.git("add", "-A")
        with mock.patch.dict(os.environ, {"GIT_COMMITTER_DATE": f"{self.clock} +0000",
                                          "GIT_AUTHOR_DATE": "1700000000 +0000"}):
            policy.git("commit", "-q", "--allow-empty", "-m", "change")

    def check(self, **options):
        return policy.evaluate("v0.9.34", **options)

    def assertBlocked(self, text, **options):
        ok, message = self.check(**options)
        self.assertFalse(ok, message)
        self.assertIn(text, message)

    def assertClear(self, text, **options):
        ok, message = self.check(**options)
        self.assertTrue(ok, message)
        self.assertIn(text, message)


class NeedsRelease(Repository):
    def test_released_commit_and_documentation_need_nothing(self):
        self.assertClear("No unreleased features")
        self.commit({"docs/x.md": "a", "memory/logs/2026-12-30.md": "b", "README.md": "c",
                     "tests/a.rs": "d", "crates/mg-x/tests/a.rs": "e", "tools/a.py": "f",
                     ".github/workflows/a.yml": "g", "index.html": "h"})
        self.assertClear("No unreleased features", max_hours=0, now=self.clock + 999 * HOUR)

    def test_browser_change_without_a_version_is_blocked(self):
        self.commit({"src/main.rs": "two"})
        self.assertBlocked("src/main.rs")
        self.assertBlocked("Cargo.toml is still 0.9.34")

    def test_every_other_shipped_path_counts(self):
        for name in ("crates/mg-x/src/lib.rs", "crates/mg-x/Cargo.toml", "Cargo.lock", "build.rs",
                     "vendor/x/lib.rs", "install.sh", "assets/mgbrowser-32.png", "LICENSE",
                     "brand-new-directory/engine.rs"):
            with self.subTest(name):
                self.commit({name: "changed"})
                self.assertBlocked(name)
                self.commit({name: None})
                self.assertClear("No unreleased features")

    def test_embedded_cdp_schema_is_shipped(self):
        self.commit({"docs/cdp-protocol.json": "{}"})
        self.assertBlocked("docs/cdp-protocol.json")
        self.assertBlocked("Cargo.toml is still 0.9.34")

    def test_moving_source_out_of_a_shipped_path_counts(self):
        self.commit({"src/main.rs": None, "docs/main.rs": "one"})
        self.assertBlocked("src/main.rs")

    def test_website_only_feature_is_a_feature(self):
        # 4f17d65: a completed social-preview criterion, no browser bytes, no release.
        self.commit({"index.html": "card", "FEATURES.md": FEATURES.replace(
            "- [x] Site deploys.", "- [x] Site deploys.\n- [x] Sharing card.")})
        self.assertBlocked("F-001 adds 1 completed criteria")

    def test_new_feature_section_counts_but_a_plan_does_not(self):
        plan = FEATURES + "\n## F-003 : Tabs\n\nStability: planned\n\n- [ ] Tabs open.\n"
        self.commit({"FEATURES.md": plan})
        self.assertClear("No unreleased features")
        self.commit({"FEATURES.md": plan.replace("[ ] Tabs", "[x] Tabs")})
        self.assertBlocked("F-003 adds 1 completed criteria")

    def test_closeout_receipt_does_not_demand_another_release(self):
        self.commit({"FEATURES.md": FEATURES.replace("- [ ] Public", "- [x] Public")
                     .replace("in-progress", "stable").replace("Site deploys.", "Site is deployed.")})
        self.assertClear("No unreleased features")

    def test_reverted_change_needs_nothing(self):
        self.commit({"src/main.rs": "two"})
        self.commit({"src/main.rs": "one"})
        self.assertClear("No unreleased features")


class PreparedRelease(Repository):
    def prepare(self, version="0.9.35", notes=True):
        files = {"src/main.rs": "two", "Cargo.toml": cargo(version)}
        if notes:
            files[f"docs/RELEASE-v{version}.md"] = "notes"
        self.commit(files, hours=1)

    def test_version_and_notes_are_enough_before_publication(self):
        self.prepare()
        self.assertClear("v0.9.35 is prepared")

    def test_missing_notes_are_blocked(self):
        self.prepare(notes=False)
        self.assertBlocked("docs/RELEASE-v0.9.35.md")

    def test_versions_compare_as_numbers_and_never_go_down(self):
        self.prepare("0.9.100")
        self.assertClear("v0.9.100 is prepared")
        self.prepare("0.9.4")
        self.assertBlocked("Cargo.toml is still 0.9.4")

    def test_prepared_release_cannot_wait_forever(self):
        self.prepare()
        self.assertClear("prepared", max_hours=24, now=self.clock + 23 * HOUR)
        self.assertBlocked("waited 25 hours", max_hours=24, now=self.clock + 25 * HOUR)

    def test_later_commits_do_not_restart_the_clock(self):
        self.prepare()
        started = self.clock
        self.commit({"src/main.rs": "three"}, hours=20)
        self.assertBlocked("waited 25 hours", max_hours=24, now=started + 25 * HOUR)

    def test_closeout_does_not_start_clock(self):
        self.commit({"FEATURES.md": FEATURES.replace("- [ ] Public", "- [x] Public")})
        self.clock += 73 * HOUR
        self.prepare()
        self.assertClear("prepared", max_hours=24, now=self.clock + HOUR)
        self.assertBlocked("waited 25 hours", max_hours=24, now=self.clock + 25 * HOUR)

    def test_plan_does_not_start_clock(self):
        plan = FEATURES + "\n## F-003 : Tabs\n\n- [ ] Tabs open.\n"
        self.commit({"FEATURES.md": plan})
        self.commit({"FEATURES.md": plan.replace("[ ] Tabs", "[x] Tabs"),
                     "Cargo.toml": cargo("0.9.35"),
                     "docs/RELEASE-v0.9.35.md": "notes"}, hours=73)
        self.assertClear("prepared", max_hours=24, now=self.clock + HOUR)
        self.assertBlocked("waited 25 hours", max_hours=24, now=self.clock + 25 * HOUR)

    def test_completed_website_feature_starts_clock_before_preparation(self):
        self.commit({"FEATURES.md": FEATURES + "\n## F-003 : Website feature\n\n- [x] Shipped.\n"})
        self.commit({"Cargo.toml": cargo("0.9.35"),
                     "docs/RELEASE-v0.9.35.md": "notes"}, hours=20)
        self.assertBlocked("waited 25 hours", max_hours=24, now=self.clock + 5 * HOUR)

    def test_reverted_source_change_does_not_start_clock(self):
        self.commit({"src/main.rs": "abandoned"})
        self.commit({"src/main.rs": "one"}, hours=2)
        self.clock += 73 * HOUR
        self.prepare()
        self.assertClear("prepared", max_hours=24, now=self.clock + HOUR)

    def test_reverted_feature_does_not_start_clock_for_another_feature(self):
        self.commit({"FEATURES.md": FEATURES + "\n## F-003 : Old\n\n- [x] Old.\n"})
        self.commit({"FEATURES.md": FEATURES}, hours=2)
        self.commit({"FEATURES.md": FEATURES + "\n## F-004 : New\n\n- [x] New.\n",
                     "Cargo.toml": cargo("0.9.35"),
                     "docs/RELEASE-v0.9.35.md": "notes"}, hours=73)
        self.assertClear("prepared", max_hours=24, now=self.clock + HOUR)

    def test_embedded_schema_starts_clock(self):
        self.commit({"docs/cdp-protocol.json": "{}"})
        self.prepare()
        self.assertBlocked("waited 25 hours", max_hours=24, now=self.clock + 24 * HOUR)

    def test_clock_starts_when_a_branch_lands_not_when_it_was_written(self):
        policy.git("switch", "-q", "-c", "feature")
        self.prepare()
        policy.git("switch", "-q", "main")
        self.clock += 100 * HOUR
        with mock.patch.dict(os.environ, {"GIT_COMMITTER_DATE": f"{self.clock} +0000"}):
            policy.git("merge", "-q", "--no-ff", "-m", "merge", "feature")
        self.assertClear("prepared", max_hours=24, now=self.clock + HOUR)
        self.assertBlocked("waited 25 hours", max_hours=24, now=self.clock + 25 * HOUR)


class LatestRelease(Repository):
    def test_only_a_release_the_updater_accepts(self):
        self.assertEqual(policy.latest_tag(release()), "v0.9.34")
        for bad in (release(draft=True), release(prerelease=True), release(assets=[]),
                    release("0.9.34"), release("v0.9"), release("v0.9.034"), release("v0.9.34-rc1"),
                    release("v0.9.34\n")):
            with self.subTest(bad), self.assertRaises(policy.PolicyError):
                policy.latest_tag(bad)

    def test_unknown_or_divergent_tag_is_an_error_not_a_pass(self):
        with self.assertRaises(policy.PolicyError):
            policy.evaluate("v9.9.9")
        policy.git("switch", "-q", "--orphan", "other")
        self.commit({"Cargo.toml": cargo("1.0.0"), "FEATURES.md": FEATURES})
        with self.assertRaises(policy.PolicyError):
            self.check()

    def run_main(self, *arguments, reply=None, code=0):
        real, output = subprocess.run, io.StringIO()

        def run(command, **options):
            if command[0] != "gh":
                return real(command, **options)
            return subprocess.CompletedProcess(command, code, json.dumps(reply or release()), "HTTP 403")
        with mock.patch.object(subprocess, "run", run), redirect_stdout(output), \
                mock.patch("sys.argv", ["release-policy.py", *arguments]):
            return policy.main(), output.getvalue()

    def test_exit_status_and_annotations(self):
        self.assertEqual(self.run_main()[0], 0)
        code, text = self.run_main(code=1)
        self.assertEqual((code, text[:7]), (1, "::error"))
        self.assertIn("HTTP 403", text)
        self.commit({"src/a%\n::error::b.rs": "x"})
        code, text = self.run_main()
        self.assertEqual((code, text[:7], text.count("\n")), (1, "::error", 1))
        code, text = self.run_main("--advisory")
        self.assertEqual((code, text[:9]), (0, "::warning"))


class ThisRepository(unittest.TestCase):
    def test_real_files_are_classified(self):
        names = subprocess.check_output(["git", "-C", ROOT, "ls-files"], text=True).splitlines()
        shipped = {name.split("/")[0] for name in names if policy.is_shipped(name)}
        self.assertEqual(shipped, {"Cargo.lock", "Cargo.toml", "LICENSE", "NOTICE", "assets",
                                   "build.rs", "crates", "docs", "install.sh", "src", "vendor"})
        self.assertGreater(len(policy.criteria((ROOT / "FEATURES.md").read_text())), 30)


if __name__ == "__main__":
    unittest.main()
