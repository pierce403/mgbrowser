#!/usr/bin/env python3
"""Exercise the four default-stack test bodies in the frozen Butane baseline."""
import argparse
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "crates/mg-butane/src"

# The original parents pass pre-extraction js::runtime:: names to --exact.
# libtest exits successfully with zero matches. Call each child branch directly.
PROBES = (
    ("array", "inherited_getter_reentry_is_fatal_and_unwinds_on_default_stack",
     "MGBROWSER_CONCAT_GETTER_CHILD", 5),
    ("array_callbacks", "callback_reentry_and_pending_expressions_stay_bounded_on_default_stack",
     "MGBROWSER_ARRAY_CALLBACK_DEPTH_CHILD", 15),
    ("diagnostic", "pending_member_faults_and_recursive_finally_stay_bounded_on_default_stack",
     "MGBROWSER_MEMBER_DIAGNOSTIC_CHILD", 15),
    ("runtime", "evaluation_depth_guards_cover_pending_statements_and_expressions",
     "MGBROWSER_RUNTIME_DEPTH_CHILD", 15),
)


def executable(release):
    command = ["cargo", "test", "--locked", "-p", "mg-butane", "--lib",
               "--no-run", "--message-format=json-render-diagnostics"]
    if release:
        command.append("--release")
    messages = subprocess.check_output(command, cwd=ROOT, text=True)
    binaries = [msg["executable"] for msg in map(json.loads, messages.splitlines())
                if msg["reason"] == "compiler-artifact" and msg["target"]["name"] == "mg_butane"
                and msg["profile"]["test"] and msg["executable"]]
    if len(binaries) != 1:
        raise RuntimeError(f"Expected one Butane unit test executable, got {binaries}")
    return binaries[0]


def probe(binary, module, case, flag, seconds):
    # A wrong flag would re-enter the broken parent and appear to pass.
    source = (SRC / f"{module}.rs").read_text()
    guard = (f'fn {case}() {{\n        const CHILD: &str = "{flag}";\n'
             '        if std::env::var_os(CHILD).is_some() {')
    if source.count(guard) != 1:
        raise RuntimeError(f"Review the child entry point for {case}")
    prefix = "runtime" if module == "runtime" else f"runtime::{module}"
    name = f"{prefix}::tests::{case}"
    env = os.environ.copy()
    env.pop("RUST_MIN_STACK", None)
    env[flag] = "1"
    if module in ("array_callbacks", "diagnostic"):
        env["RUST_BACKTRACE"] = "0"
    result = subprocess.run(
        [binary, "--exact", name, "--nocapture", "--color=never"],
        cwd=ROOT, env=env, timeout=seconds, check=True, stdin=subprocess.DEVNULL,
        text=True, stdout=subprocess.PIPE,
    )
    if result.stdout.splitlines().count(f"test {name} ... ok") != 1:
        raise RuntimeError(f"Missing unique passing test {name}\n{result.stdout}")
    return name


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release", action="store_true")
    binary = executable(parser.parse_args().release)
    for case in PROBES:
        print("PASS", probe(binary, *case))
