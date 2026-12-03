"""Unit tests for .github/ci-changes.py (works with both unittest and pytest)."""

from __future__ import annotations

import importlib.util
import unittest
from pathlib import Path

MODULE_PATH = Path(__file__).with_name("ci-changes.py")
SPEC = importlib.util.spec_from_file_location("ci_changes", MODULE_PATH)
assert SPEC is not None and SPEC.loader is not None
ci_changes = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ci_changes)


class CiChangesTest(unittest.TestCase):
    def test_prose_only_skips_heavy_jobs(self) -> None:
        self.assertEqual(
            ci_changes.classify_paths(
                [
                    "BUILD.md",
                    "AGENTS.md",
                    "CHANGELOG.md",
                    "CONTRIBUTING.md",
                    "README.md",
                    "docs/benchmarks.md",
                    "docs/design.md",
                    "licenses/rust-crates.md",
                    "reference/README.md",
                ]
            ),
            {"rust": False, "web": False, "e2e": False},
        )

    def test_rust_only_runs_rust_without_web(self) -> None:
        self.assertEqual(
            ci_changes.classify_paths(["engine/src/cfr.rs", "cli/src/bench.rs"]),
            {"rust": True, "web": False, "e2e": False},
        )

    def test_cargo_lock_and_toolchain_trigger_rust(self) -> None:
        self.assertEqual(
            ci_changes.classify_paths(["Cargo.lock", "rust-toolchain.toml"]),
            {"rust": True, "web": False, "e2e": False},
        )

    def test_server_changes_trigger_rust_and_e2e(self) -> None:
        self.assertEqual(
            ci_changes.classify_paths(["server/src/main.rs"]),
            {"rust": True, "web": False, "e2e": True},
        )

    def test_web_changes_trigger_web_and_e2e(self) -> None:
        self.assertEqual(
            ci_changes.classify_paths(["web/src/routes/style/+page.svelte"]),
            {"rust": False, "web": True, "e2e": True},
        )

    def test_ci_workflow_changes_trigger_all(self) -> None:
        self.assertEqual(
            ci_changes.classify_paths([".github/workflows/test.yml"]),
            {"rust": True, "web": True, "e2e": True},
        )

    def test_unknown_root_file_defaults_safe_all(self) -> None:
        self.assertEqual(
            ci_changes.classify_paths(["deploy/update.sh"]),
            {"rust": True, "web": True, "e2e": True},
        )

    def test_zero_sha_returns_none_fallback(self) -> None:
        self.assertIsNone(ci_changes.changed_files_from_git("0" * 40, "HEAD"))


if __name__ == "__main__":
    unittest.main()
