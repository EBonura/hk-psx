"""Compile the Snail Shaman state machine and run its own tests."""
import os, subprocess, tempfile, unittest
from pathlib import Path
from hk_externs import externs
ROOT = Path(__file__).resolve().parents[1]


class ShamanTests(unittest.TestCase):
    @unittest.skipUnless(Path(os.environ.get('HKD', ''), 'hollow_knight_Data').is_dir(), 'needs HKD')
    def test_spell_checkpoints(self):
        import sys
        sys.path.insert(0, str(ROOT / 'host'))
        import shaman
        source = shaman.Source(Path(os.environ['HKD'], 'hollow_knight_Data'))
        level = shaman.Catalog(source).files[shaman.SCENE]
        sc = shaman.Scene(source, level)
        owner = shaman._child(sc, shaman._gid(sc, 'Knight Get Fireball'), 'Knight Cutscene Animator')
        fall = shaman._fsm(sc, owner, 'Check Fall')
        death, hazard = shaman._spell_checkpoints(sc, level, fall)
        self.assertEqual(death, (47.37788009643555, 8.400625, -1))
        self.assertEqual(hazard, (47.439998626708984, 8.579999923706055, 1))

    @unittest.skipUnless((ROOT / 'data/shaman.rs').is_file(), 'needs host/shaman.py output')
    def test_shaman_sequence(self):
        with tempfile.TemporaryDirectory(prefix='hk-shaman-test-') as temp:
            binary = Path(temp) / 'shaman-tests'
            compiled = subprocess.run(['rustc', '--edition=2021', '-Awarnings', '--test',
                                       str(ROOT / 'tests/shaman_runtime.rs'), '-o', str(binary), *externs()],
                                      capture_output=True, text=True,
                                      env=dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game')))
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            run = subprocess.run([str(binary)], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            self.assertIn('the_spell_is_met_summoned_taken_and_woken_from ... ok', run.stdout)


if __name__ == '__main__':
    unittest.main()
