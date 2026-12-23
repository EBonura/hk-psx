"""The last mask's HUD effects and the hit's muffle: their clocks, and the vignette's rays (docs/DEATH.md)."""
import os, subprocess, sys, tempfile, unittest
from pathlib import Path
from hk_externs import externs
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))


class Tests(unittest.TestCase):
    @unittest.skipUnless((ROOT / 'data/low_health_rays.rs').is_file(), 'needs host/cook_hud.py')
    def test_clocks(self):
        with tempfile.TemporaryDirectory(prefix='hk-low-health-') as temp:
            binary = Path(temp) / 'tests'
            compiled = subprocess.run(['rustc', '--edition=2021', '-Awarnings', '--test',
                                       str(ROOT / 'game/src/low_health.rs'), *externs(), '-o', str(binary)],
                                      capture_output=True, text=True,
                                      env=dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game')))
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            run = subprocess.run([str(binary), '--test-threads=1'], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            self.assertIn('3 passed', run.stdout)

    def test_rays_find_the_dark_of_the_art(self):
        import numpy as np
        import low_health
        y, x = np.mgrid[0:575, 0:1022]
        away = np.hypot(x - 510.5, y - 287)
        alpha = np.zeros((575, 1022))
        for degrees in (20, 200):
            turn = abs((np.degrees(np.arctan2(y - 287, x - 510.5)) - degrees + 180) % 360 - 180)
            alpha += np.clip(1 - turn / 2.2, 0, 1) * np.clip((away - 95) / (low_health.REACH - 95), 0, 1)
        rays, missed = low_health.fit(alpha)
        self.assertLess(missed, 0.01)
        strongest = sorted(rays, key=lambda r: -r[3])[:2]
        self.assertEqual(sorted(r[0] for r in strongest), [20, 200])


if __name__ == '__main__':
    unittest.main()
