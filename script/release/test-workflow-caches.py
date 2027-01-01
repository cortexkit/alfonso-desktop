#!/usr/bin/env python3
"""Check where the workflow caches can be written and what they can hold."""

import json
from pathlib import Path
import re
import runpy
import tempfile
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github/workflows"
WARM = WORKFLOWS / "warm-caches.yml"
CACHE = runpy.run_path(str(ROOT / "script/github-build-cache.py"))


class WorkflowTest(unittest.TestCase):
    def test_release_branches_never_write_a_cache(self):
        paths = sorted(WORKFLOWS.glob("*.y*ml"))
        paths += sorted((ROOT / ".github/actions").rglob("action.y*ml"))
        writers = []
        for path in paths:
            for action in re.findall(r"\buses:\s*['\"]?([^@\s]+)@", path.read_text()):
                action = action.lower()
                if (action.startswith("actions/cache") and action != "actions/cache/restore") or action == "swatinem/rust-cache":
                    writers.append((path, action))
        # A combined restore/save action also writes on success, in its post step.
        self.assertEqual(writers, [(WARM, "actions/cache/save")])
        warm = WARM.read_text()
        self.assertRegex(warm, r"(?m)^on:\n  push:\n    branches: \[master\]\n  workflow_dispatch:\n")
        self.assertIn("\n    if: github.ref == 'refs/heads/master' && (github.event_name == 'push' || github.event_name == 'workflow_dispatch')\n", warm)
        self.assertRegex(warm, r"(?m)^      - uses: actions/cache/save@[^\n]+\n        if: github.ref == 'refs/heads/master' && steps.cache.outputs.cache-hit != 'true'$")

    def test_budget_and_targets(self):
        warm = WARM.read_text()
        release = (WORKFLOWS / "release.yml").read_text()
        package = (WORKFLOWS / "package-release.yml").read_text()
        caps = [int(size) for size in re.findall(r"(?m)^            bytes: (\d+)$", warm)]
        self.assertEqual(len(caps), len(re.findall(r"(?m)^          - kind:", warm)))
        self.assertLess(sum(caps), 10_000_000_000)
        self.assertCountEqual(re.findall(r"(?m)^            target: (\S+)$", warm),
                               re.findall(r"(?m)^ {6}(?: {6})?target: (\S+)$", release))
        commands = r"cargo build --locked --release .+ --target \$\{\{ matrix\.target \}\}"
        self.assertCountEqual(re.findall(commands, warm), re.findall(commands, package.replace("inputs.target", "matrix.target")))

    def test_everything_that_publishing_reads_goes_up_with_the_archives(self):
        package = (WORKFLOWS / "package-release.yml").read_text()
        before, upload = package.split("        id: upload-archives\n", 1)
        self.assertIn("          path: dist/\n", upload)
        into_dist = [line for line in before.splitlines() if "dist/" in line]
        for record in ("setup-ck-", "setup-availability-", "glibc-"):
            self.assertTrue(any(record + "$" in line or record + "darwin-x64.txt" in line for line in into_dist), record)

    def test_ci_restores_the_cache_for_each_warmed_test_build(self):
        ci = (WORKFLOWS / "ci.yml").read_text()
        crate_job = ci.split("  crates:\n", 1)[1].split("\n  window:\n", 1)[0]
        clippy_job = ci.split("  clippy:\n", 1)[1].split("\n  crates:\n", 1)[0]
        for job in (crate_job, clippy_job):
            self.assertIn("uses: ./.github/actions/dependency-cache\n        with:\n          kind: window", job)
        warm = WARM.read_text()
        commands = r"cargo fetch --locked\n +cargo test --locked --no-run --workspace[^\n]+"
        self.assertEqual(re.findall(commands, warm), re.findall(commands, crate_job))
        self.assertIn('run: script/window-tests --list 1 "$RUNNER_TEMP/window-cache-lists"', warm)
        self.assertRegex(warm, r"(?m)^      - name: Compile crate-test dependencies\n        if: .*matrix.kind == 'window'$")
        lint = r"(?m)^        run: (cargo clippy --all-targets(?: --no-default-features)?)(?: -- -D warnings)?$"
        self.assertCountEqual(re.findall(lint, warm), re.findall(lint, clippy_job))


class ArchiveTest(unittest.TestCase):
    def test_only_external_build_outputs_survive(self):
        unit = "0123456789abcdef"
        allowed = [f"debug/build/locked-crate/{unit}/fingerprint/lib-locked",
                   f"debug/build/locked-crate/{unit}/out/native.a",
                   f"debug/build/locked-crate/{unit}/artifact/deps/liblocked_crate.rlib"]
        discarded = [f"debug/build/my-crate/{unit}/fingerprint/lib-local",
                     f"debug/build/my-crate/{unit}/out/generated.rs",
                     f"debug/build/my-crate/{unit}/artifact/deps/liblocal_lib.rlib",
                     f"debug/build/shared-name/{unit}/artifact/deps/libshared_name.rlib",
                     f"debug/build/unknown/{unit}/artifact/deps/libunknown.rlib",
                     f"debug/incremental/locked-crate/{unit}/work.o",
                     "debug/examples/checker", "debug/my-program", "setup-ck/ck",
                     f"release/build/locked-crate/{unit}/artifact/deps/liblocked_crate.rlib"]
        packages = [{"source": "registry+fixture", "name": "locked-crate"},
                    {"source": "registry+fixture", "name": "shared-name"},
                    {"source": None, "name": "my-crate"},
                    {"source": None, "name": "shared-name"}]
        with tempfile.TemporaryDirectory() as work:
            built = Path(work) / "output"
            restored = Path(work) / "target"
            for file in allowed + discarded:
                path = built / file
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(file.encode())
            archive = Path(work) / "deps.tar.zst"
            with patch("subprocess.check_output", return_value=json.dumps({
                "target_directory": str(Path(work) / "final-artifacts"),
                "build_directory": str(built), "packages": packages,
            })):
                CACHE["pack"](archive, "window", "", 100_000)
                CACHE["restore"](archive, restored)
                with self.assertRaisesRegex(SystemExit, "exceed their cache budget"):
                    CACHE["pack"](archive, "window", "", 10)
                self.assertFalse(archive.exists())
            self.assertCountEqual([file.relative_to(restored).as_posix() for file in restored.rglob("*") if file.is_file()], allowed)
            for file in allowed:
                self.assertEqual((restored / file).read_bytes(), (built / file).read_bytes())


if __name__ == "__main__":
    unittest.main()
