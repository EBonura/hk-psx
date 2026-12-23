"""Play the real rescue and repeat conversation with the cooked page boundaries."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class SlyTests(unittest.TestCase):
    @unittest.skipUnless((ROOT / 'data/sly.rs').is_file(), 'needs host/sly.py output')
    def test_rescue(self):
        with tempfile.TemporaryDirectory(prefix='hk-sly-') as temp:
            binary = Path(temp) / 'rescue'
            subprocess.run(['rustc', '--edition=2021', '--test', ROOT / 'game/src/sly.rs', '-o', binary],
                           env=dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game')), check=True)
            run = subprocess.run([binary], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            self.assertIn('rescue_reaches_wake_before_the_repeat ... ok', run.stdout)


if __name__ == '__main__':
    unittest.main()
