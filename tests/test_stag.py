"""Compile the stag stations' state machine and run its own tests."""
import os, subprocess, tempfile, unittest
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]


class Tests(unittest.TestCase):
    @unittest.skipUnless((ROOT / 'data/stag.rs').is_file(), 'needs host/stag.py output')
    def test_state_machine(self):
        with tempfile.TemporaryDirectory(prefix='hk-stag-test-') as temp:
            binary = Path(temp) / 'stag-tests'
            compiled = subprocess.run(['rustc', '--edition=2021', '-Awarnings', '--test',
                                       str(ROOT / 'tests/stag_runtime.rs'), '-o', str(binary)],
                                      capture_output=True, text=True,
                                      env=dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game')))
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            run = subprocess.run([str(binary)], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            self.assertIn('a_shut_station_ignores_the_bell_and_an_open_one_calls_the_stag ... ok', run.stdout)


if __name__ == '__main__':
    unittest.main()
