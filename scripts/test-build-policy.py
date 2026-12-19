"""Exercise cleanup without building FS Whats or touching its active target."""
from pathlib import Path
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent


class BuildPolicy(unittest.TestCase):
    def setUp(self):
        sandbox = tempfile.TemporaryDirectory(dir=Path(os.getenv("FS_WHATS_WORK", HERE.parent)), prefix=".fs-build-test-")
        self.addCleanup(sandbox.cleanup)
        self.root = Path(sandbox.name)
        (self.root / "scripts").mkdir()
        self.runner = shutil.copy(HERE / "with-build", self.root / "scripts")
        self.existing = self.root / "user-files"
        self.existing.mkdir()

    def tearDown(self):
        self.assertTrue(self.existing.is_dir())
        self.assertEqual(list(self.root.glob(".fs-build-*")), [])

    @unittest.skipUnless(sys.platform == "darwin", "local macOS Cargo policy")
    def test_direct_cargo_is_refused_and_wrapped_build_is_clean(self):
        shutil.copy(HERE / "cargo-guard", self.root / "scripts")
        (self.root / ".cargo").mkdir()
        shutil.copy(HERE.parent / ".cargo/config.toml", self.root / ".cargo")
        (self.root / "Cargo.toml").write_text(
            '[package]\nname="probe"\nversion="0.1.0"\nedition="2021"\n[workspace]\n'
        )
        (self.root / "src").mkdir()
        (self.root / "src/main.rs").write_text("fn main() {}")
        env = os.environ.copy()
        for key in ("GITHUB_ACTIONS", "FS_WHATS_WORK", "FS_WHATS_CACHE", "CARGO_TARGET_DIR",
                    "CARGO_BUILD_BUILD_DIR", "RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER"):
            env.pop(key, None)
        cmd = ["cargo", "test", "--offline", "--quiet"]
        direct = subprocess.run(cmd, env=env, cwd=self.root, capture_output=True, text=True)
        self.assertNotEqual(direct.returncode, 0)
        self.assertIn("scripts/with-build", direct.stderr)
        subprocess.run([self.runner, *cmd], cwd=self.root, env=env, check=True)
        self.assertFalse((self.root / "target").exists())

    def test_success_and_failure(self):
        for code in (0, 17):
            result = subprocess.run([self.runner, "sh", "-ec", """
                test "$CARGO_INCREMENTAL" = 0
                test "$CARGO_TARGET_DIR" = "$PWD/.fs-cache/target"
                touch "$CARGO_TARGET_DIR/binary" "$TMPDIR/log"
                exit "$1"
            """, "sh", str(code)], cwd=self.root)
            self.assertEqual(result.returncode, code)

    def test_one_cache_survives_between_jobs(self):
        for _ in range(2):
            subprocess.run([self.runner, "sh", "-ec",
                            'touch "$CARGO_TARGET_DIR/artifact"'], cwd=self.root, check=True)
        self.assertTrue((self.root / ".fs-cache/target/artifact").exists())
        self.assertEqual([p.name for p in self.root.glob(".fs-*")], [".fs-cache"])

    def test_a_cache_over_its_limit_is_removed_whole(self):
        subprocess.run([self.runner, "sh", "-ec",
                        'head -c 2000000 /dev/zero > "$CARGO_TARGET_DIR/big"'],
                       cwd=self.root, check=True)
        env = dict(os.environ, FS_WHATS_CACHE_LIMIT_GIB="0")
        result = subprocess.run([self.runner, "true"], cwd=self.root, env=env,
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("removing it", result.stderr)
        self.assertFalse((self.root / ".fs-cache/target/big").exists())

    def test_signals_and_concurrent_build(self):
        for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            with subprocess.Popen([self.runner, "sh", "-c", 'echo ready; exec sleep 15'],
                                  stdout=subprocess.PIPE, text=True) as proc:
                try:
                    self.assertEqual(proc.stdout.readline().strip(), "ready")
                    other = subprocess.run([self.runner, "true"])
                    self.assertNotEqual(other.returncode, 0)
                finally:
                    proc.send_signal(sig)
                    proc.wait(timeout=10)
                self.assertEqual(proc.returncode, 128 + sig)

    def test_child_cannot_outlive_task(self):
        result = subprocess.run(
            [self.runner, "sh", "-c", "sleep 60 & echo $!; exit 19"],
            capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode, 19, result.stderr)
        state = subprocess.run(["/bin/ps", "-p", result.stdout.strip(), "-o", "stat="],
                               capture_output=True, text=True).stdout.strip()
        self.assertTrue(not state or state.startswith("Z"))

    def test_low_free_space_does_not_stop_a_build(self):
        # There is no disk reserve: cleanup is what keeps the disk clear.
        program = f"""
import runpy
main = runpy.run_path({self.runner!r})['main']
main.__globals__['free'] = lambda: 0
raise SystemExit(main(['true']))
"""
        result = subprocess.run([sys.executable, "-c", program],
                                timeout=20, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0)
        self.assertNotIn("Traceback", result.stderr)
        self.assertEqual(list(self.root.glob(".fs-build-*")), [])


if __name__ == "__main__":
    unittest.main()
