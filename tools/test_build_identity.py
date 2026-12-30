"""Check About metadata using the real build script in a small disposable crate."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class BuildIdentity(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="mg build identity ")
        self.addCleanup(scratch.cleanup)
        self.base = Path(scratch.name)
        self.root = self.base / "original"
        self.root.mkdir()
        self.env = {
            k: v for k, v in os.environ.items()
            if not k.startswith(("GIT_", "CARGO_TARGET_", "RUSTC_WRAPPER"))
        }
        self.env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                        GIT_CEILING_DIRECTORIES=str(self.base),
                        SOURCE_DATE_EPOCH="1700000000",
                        CARGO_TARGET_DIR=str(self.base / "target"))
        self.git("init", "--quiet", "--initial-branch=main")
        self.git("config", "user.name", "Build fixture")
        self.git("config", "user.email", "build@example.invalid")
        shutil.copyfile(ROOT / "build.rs", self.root / "build.rs")
        (self.root / "Cargo.toml").write_text(
            '[package]\nname="mg-identity-probe"\nversion="0.0.0"\nedition="2024"\n'
            '[build-dependencies]\nhttpdate="1"\n'
        )
        (self.root / "src").mkdir()
        (self.root / "crates").mkdir()
        (self.root / "crates" / "marker").write_text("base")
        (self.root / "src" / "main.rs").write_text(
            'fn main() { println!("{} {}", env!("MGBROWSER_REVISION"), '
            'env!("MGBROWSER_COMPILED")); }\n'
        )
        self.command("cargo", "generate-lockfile", "--offline")
        self.git("add", ".")
        self.commit()

    def command(self, *args):
        return subprocess.check_output(args, cwd=self.root, env=self.env, text=True).strip()

    def git(self, *args):
        return self.command("git", *args)

    def commit(self):
        self.git("commit", "--quiet", "--allow-empty", "-m", "fixture")

    def build(self):
        rows = self.command("cargo", "build", "--locked", "--offline",
                            "--quiet", "--message-format=json")
        binary, = (r for r in map(json.loads, rows.splitlines())
                   if r["reason"] == "compiler-artifact" and r["executable"])
        return binary["fresh"], self.command(binary["executable"])

    def verify(self, fresh, *, dirty=False):
        revision = self.git("rev-parse", "--short=12", "HEAD")
        mark = "-dirty" if dirty else ""
        self.assertEqual(self.build(), (fresh, revision + mark + " Tue, 14 Nov 2023 22:13:20 GMT"))

    def test_branch_commit_without_source_edits(self):
        self.git("switch", "-qc", "topic/nested")
        self.verify(False)
        self.verify(True)
        self.commit()
        self.verify(False)
        self.verify(True)

    def test_linked_checkout(self):
        linked = self.base / "linked checkout"
        self.git("worktree", "add", "--quiet", "-b", "topic/linked", str(linked))
        self.root = linked
        self.verify(False)
        self.verify(True)
        self.commit()
        self.verify(False)
        self.verify(True)
        (linked / "crates" / "marker").write_text("changed")
        self.verify(False, dirty=True)
        self.verify(True, dirty=True)
        self.git("add", "crates/marker")
        self.commit()
        self.verify(False)

    def test_source_folder_inside_another_checkout(self):
        self.root = self.root / "unpacked"
        self.root.mkdir()
        for name in ("Cargo.toml", "Cargo.lock", "build.rs"):
            shutil.copyfile(self.root.parent / name, self.root / name)
        for name in ("src", "crates"):
            shutil.copytree(self.root.parent / name, self.root / name)
        expected = "unknown Tue, 14 Nov 2023 22:13:20 GMT"
        self.assertEqual(self.build(), (False, expected))
        self.assertEqual(self.build(), (True, expected))

    def test_new_loose_ref_after_packing(self):
        self.git("switch", "-qc", "topic/packed")
        self.git("pack-refs", "--all")
        self.verify(False)
        self.commit()
        self.verify(False)
        self.verify(True)

    def test_commit_with_reflogs_disabled(self):
        self.git("config", "core.logAllRefUpdates", "false")
        self.git("switch", "-qc", "no-reflog")
        self.verify(False)
        self.verify(True)
        self.commit()
        self.verify(False)

    def test_detached_and_reproducible(self):
        prior = self.git("rev-parse", "HEAD")
        self.commit()
        self.git("switch", "-q", "--detach")
        self.verify(False)
        self.verify(True)
        self.git("switch", "-q", "--detach", prior)
        self.verify(False)
        self.env["SOURCE_DATE_EPOCH"] = "0"
        revision = self.git("rev-parse", "--short=12", "HEAD")
        self.assertEqual(self.build(), (False, revision + " Thu, 01 Jan 1970 00:00:00 GMT"))


if __name__ == "__main__":
    unittest.main()
