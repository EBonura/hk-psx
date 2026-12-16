"""Compile the bench's state machine against a stub bench and run its tests (tests/bench_runtime.rs)."""
import os, subprocess, tempfile, unittest
from pathlib import Path
from hk_externs import externs
ROOT = Path(__file__).resolve().parents[1]


class Tests(unittest.TestCase):
    def test_get_off_timing_and_facing(self):
        with tempfile.TemporaryDirectory(prefix='hk-bench-test-') as temp:
            binary = Path(temp) / 'bench-tests'
            compiled = subprocess.run(['rustc', '--edition=2021', '-Awarnings', '--test',
                                       str(ROOT / 'tests/bench_runtime.rs'), *externs(), '-o', str(binary)],
                                      capture_output=True, text=True,
                                      env=dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game')))
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            run = subprocess.run([str(binary)], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            self.assertIn('4 passed', run.stdout)


if __name__ == '__main__':
    unittest.main()
