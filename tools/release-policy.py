#!/usr/bin/env python3
"""Fail when a feature is on main, or about to be, without a release.

Compares a commit with the latest published GitHub Release, which is the same
record an installed browser's updater reads. Standard library, git and gh only.
See "Every feature ships" in docs/UPDATES.md.

  release-policy.py                  a release is prepared for unreleased features
  release-policy.py --max-hours 24   ...and none has waited longer than 24 hours
  release-policy.py --advisory       report only (draft and stacked PRs)
"""
import argparse
import json
import re
import subprocess
import sys
import time
import tomllib

LATEST = "repos/pierce403/mgbrowser/releases/latest"
ASSET = "mgbrowser-linux-x86_64.tar.gz"
FEATURES = "FEATURES.md"
# The Chassis embeds this schema and serves it at /json/protocol.
SHIPPED_DOCS = {"docs/cdp-protocol.json"}
# Paths that never reach an installed browser. Everything else counts as shipped,
# so a new source directory needs a release until someone decides otherwise here.
EXEMPT = re.compile(
    r"(\.github|cloudflare|docs|examples|experiments|memory|skills|tests|tools)/.*"
    r"|crates/[^/]+/(tests|examples)/.*"
    r"|[^/]+\.md|index\.html|CNAME|\.nojekyll|\.gitignore|\.gitattributes|wrangler\.jsonc"
    r"|assets/og-preview\.(png|svg)"
)


class PolicyError(Exception):
    pass


def git(*args):
    result = subprocess.run(["git", *args], capture_output=True, text=True)
    if result.returncode:
        raise PolicyError(f"git {' '.join(args)}: {result.stderr.strip()}")
    return result.stdout


def version(value):
    """The updater's rule: stable numeric major.minor.patch only."""
    if not re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", value):
        raise PolicyError(f"Not a stable major.minor.patch version: {value!r}")
    return tuple(map(int, value.split(".")))


def latest_tag(release):
    """Tag of a release the updater can really install, else an error."""
    if release.get("draft") is not False or release.get("prerelease") is not False:
        raise PolicyError("Latest release is a draft or prerelease; updaters reject it")
    tag = release["tag_name"]
    if not tag.startswith("v"):
        raise PolicyError(f"Latest release tag is not vMAJOR.MINOR.PATCH: {tag!r}")
    version(tag[1:])
    names = {asset["name"] for asset in release["assets"]}
    if missing := {ASSET, ASSET + ".sha256"} - names:
        raise PolicyError(f"Latest release {tag} lacks {', '.join(sorted(missing))}")
    return tag


def criteria(text):
    """F-number -> [completed, listed] acceptance criteria."""
    found, key = {}, None
    for line in text.splitlines():
        if line.startswith("## "):
            match = re.match(r"## (F-\d+)\b", line)
            key = match and match[1]
        elif key and line.startswith(("- [x] ", "- [ ] ")):
            counts = found.setdefault(key, [0, 0])
            counts[0] += line.startswith("- [x] ")
            counts[1] += 1
    return found


def is_shipped(path):
    return path in SHIPPED_DOCS or not EXEMPT.fullmatch(path)


def added_features(before, after):
    """Features with newly listed criteria that are already complete.

    Ticking a criterion the release already listed is its closeout record, such
    as "public installer verified", and must not demand yet another release. If
    that work also changed the browser, its shipped files are caught separately.
    """
    old, additions = criteria(before), {}
    for key, (done, listed) in criteria(after).items():
        old_done, old_listed = old.get(key, (0, 0))
        added = min(done - old_done, listed - old_listed)
        if added > 0:
            additions[key] = added
    return additions


def oldest_unreleased(base, commit, shipped, before, features):
    """Start the clock at the landing of a change still due a release.

    Examine first-parent snapshots against the published tree. A closeout or
    plan has no completed additions, and a change reverted to the published
    state stops accruing age. Later edits to a still-unreleased item do not
    restart its clock. Only currently unreleased paths and feature IDs matter.
    """
    started = {}
    paths = [f":(literal){path}" for path in shipped]
    for line in git("log", "--first-parent", "--ancestry-path", "--reverse",
                    "--format=%H %ct", f"{base}..{commit}").splitlines():
        revision, timestamp = line.split()
        active = set()
        if paths:
            active.update(("path", path) for path in git(
                "diff", "--no-renames", "--name-only", "-z", base, revision,
                "--", *paths).split("\0") if path)
        if features:
            added = added_features(before, git("show", f"{revision}:{FEATURES}"))
            active.update(("feature", key) for key in features if key in added)
        started = {key: started.get(key, int(timestamp)) for key in active}
    if not started:
        raise PolicyError("Cannot determine when the unreleased changes landed")
    return min(started.values())


def evaluate(tag, head="HEAD", max_hours=None, now=None):
    """Return (ok, message). Raise PolicyError if the answer cannot be known."""
    base, commit = (git("rev-parse", "--verify", f"{ref}^{{commit}}").strip()
                    for ref in (f"refs/tags/{tag}", head))
    if git("merge-base", base, commit).strip() != base:
        raise PolicyError(f"{head} does not contain {tag}; update it from main")
    changed = git("diff", "--no-renames", "--name-only", "-z", base, commit).split("\0")
    shipped = [path for path in changed if path and is_shipped(path)]
    before = git("show", f"{base}:{FEATURES}")
    features = added_features(before, git("show", f"{commit}:{FEATURES}"))
    reasons = [f"{key} adds {added} completed criteria" for key, added in features.items()]
    if shipped:
        shown = ", ".join(shipped[:5]) + (", ..." if len(shipped) > 5 else "")
        reasons.append(f"{len(shipped)} shipped file(s) changed: {shown}")
    if not reasons:
        return True, f"No unreleased features since {tag}."
    why = f"Unreleased since {tag}: " + "; ".join(reasons) + "."

    current = tomllib.loads(git("show", f"{commit}:Cargo.toml"))["workspace"]["package"]["version"]
    if version(current) <= version(tag[1:]):
        return False, (f"{why} Cargo.toml is still {current}. Bump the version and add "
                       "docs/RELEASE-vVERSION.md in the same change; see skills/publish-site/SKILL.md.")
    notes = f"docs/RELEASE-v{current}.md"
    if not git("ls-tree", "--name-only", commit, "--", notes).strip():
        return False, f"{why} v{current} has no {notes}, which its release publishes."
    if max_hours is not None:
        # First-parent dates are when work landed on main, not when it was written.
        oldest = oldest_unreleased(base, commit, shipped, before, features)
        hours = ((time.time() if now is None else now) - oldest) / 3600
        if hours > max_hours:
            return False, (f"{why} It has waited {hours:.0f} hours (limit {max_hours}). "
                           f"Tag v{current} once main is green, or fix its failed release.")
    return True, f"{why} v{current} is prepared; tag it once main is green."


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--head", default="HEAD")
    parser.add_argument("--max-hours", type=float)
    parser.add_argument("--advisory", action="store_true")
    args = parser.parse_args()
    try:
        reply = subprocess.run(["gh", "api", LATEST], capture_output=True, text=True, timeout=60)
        if reply.returncode:
            raise PolicyError(f"Cannot read the latest release: {reply.stderr.strip()}")
        ok, message = evaluate(latest_tag(json.loads(reply.stdout)), args.head, args.max_hours)
    except PolicyError as error:
        ok, message = False, str(error)
    level = "notice" if ok else "warning" if args.advisory else "error"
    # PR file names reach this workflow command, so keep it to one escaped line.
    message = message.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
    print(f"::{level} title=Release policy::{message}")
    return 0 if ok or args.advisory else 1


if __name__ == "__main__":
    sys.exit(main())
