#!/usr/bin/env python3
"""Path-based CI job selector for FeltPrep.

Determines which CI jobs (`rust`, `web`, `e2e`) should run for a given set of
changed repository paths. Prose-only changes (`BUILD.md`, `AGENTS.md`, `README.md`,
`docs/`, `licenses/`, `reference/`) skip heavy compute/browser jobs while keeping
CI fast and deterministic.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path

ZERO_SHA = "0" * 40

PROSE_ONLY_FILES = frozenset(
    {
        "AGENTS.md",
        "BUILD.md",
        "CHANGELOG.md",
        "CONTRIBUTING.md",
        "LICENSE",
        "README.md",
        ".gitignore",
    }
)

PROSE_ONLY_PREFIXES = (
    "docs/",
    "licenses/",
    "reference/",
)

RUST_ROOT_FILES = frozenset(
    {
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "rustfmt.toml",
    }
)

RUST_PREFIXES = (
    "engine/",
    "cli/",
    "server/",
    "wasm/",
    "benchmarks/",
    "solutions/",
)

WEB_PREFIXES = ("web/",)

CI_PREFIXES = (".github/",)


def classify_paths(paths: list[str]) -> dict[str, bool]:
    """Return {'rust': bool, 'web': bool, 'e2e': bool} for a list of repo-relative paths."""
    result = {"rust": False, "web": False, "e2e": False}
    for raw in paths:
        p = raw.strip().replace("\\", "/")
        if not p:
            continue
        if p.startswith(CI_PREFIXES):
            return {"rust": True, "web": True, "e2e": True}
        if p in PROSE_ONLY_FILES or p.startswith(PROSE_ONLY_PREFIXES):
            continue
        if p in RUST_ROOT_FILES or p.startswith(RUST_PREFIXES):
            result["rust"] = True
            if p.startswith("server/") or p.startswith("solutions/"):
                result["e2e"] = True
            continue
        if p.startswith(WEB_PREFIXES):
            result["web"] = True
            result["e2e"] = True
            continue
        # Unknown root or infra file: err on the side of safety and run all suites.
        return {"rust": True, "web": True, "e2e": True}
    return result


def changed_files_from_git(base: str, head: str) -> list[str] | None:
    """Return repo-relative paths changed between base and head, or None on fallback."""
    if not base or base == ZERO_SHA or not head:
        return None
    proc = subprocess.run(
        ["git", "diff", "--name-only", f"{base}..{head}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        return None
    return [line for line in proc.stdout.splitlines() if line.strip()]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Compute FeltPrep CI job matrix flags.")
    parser.add_argument("--base", default="", help="Base commit SHA")
    parser.add_argument("--head", default="HEAD", help="Head commit SHA")
    parser.add_argument("--force-all", action="store_true", help="Force all jobs to run")
    parser.add_argument(
        "--github-output",
        default=os.environ.get("GITHUB_OUTPUT", ""),
        help="Path to GITHUB_OUTPUT file (prints to stdout when empty)",
    )
    args = parser.parse_args(argv)

    if args.force_all:
        flags = {"rust": True, "web": True, "e2e": True}
    else:
        files = changed_files_from_git(args.base, args.head)
        if files is None:
            flags = {"rust": True, "web": True, "e2e": True}
        else:
            flags = classify_paths(files)

    lines = [f"{k}={'true' if v else 'false'}" for k, v in flags.items()]
    if args.github_output:
        with Path(args.github_output).open("a", encoding="utf-8") as fh:
            for line in lines:
                fh.write(f"{line}\n")
    for line in lines:
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
