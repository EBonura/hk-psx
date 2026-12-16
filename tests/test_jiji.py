"""Compile the Jiji Door and Jiji state machine and run its own tests."""
import os, subprocess, tempfile, unittest
from pathlib import Path
from hk_externs import externs
ROOT = Path(__file__).resolve().parents[1]


class Tests(unittest.TestCase):
    @unittest.skipUnless((ROOT / 'data/jiji.rs').is_file(), 'needs host/npc_dialogue.py cook_jiji output')
    def test_state_machine(self):
        with tempfile.TemporaryDirectory(prefix='hk-jiji-test-') as temp:
            binary = Path(temp) / 'jiji-tests'
            compiled = subprocess.run(['rustc', '--edition=2021', '-Awarnings', '--test',
                                       str(ROOT / 'tests/jiji_runtime.rs'), '-o', str(binary), *externs()],
                                      capture_output=True, text=True,
                                      env=dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game')))
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            run = subprocess.run([str(binary)], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            self.assertIn('an_egg_brings_the_shade_and_jiji_comes_back_when_it_dies ... ok', run.stdout)


if __name__ == '__main__':
    unittest.main()
