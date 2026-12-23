"""Compile the Grubfather's state machine and run its own tests."""
import os, subprocess, tempfile, unittest
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]

# Grub homes for a table cooked before host/grubfather.py wrote them (grubs 1 and 2 of Crossroads_38, the second
# with its wave region switched off), so the home logic is tested either way.
HOMES_FIXTURE = '''pub const HOME_COUNT:usize=2;
pub static HOMES:[Home;HOME_COUNT]=[Home{number:1,position:[3158000,464000],scale:56000,size:[76500,76500],wave:Some([2765000,-1958000,3551000,2887000])},Home{number:2,position:[1700000,739000],scale:42000,size:[-55400,55400],wave:None}];
pub const HOME_CLIPS:[u16;2]=[30,31];
pub const WAVE_TICKS:u16=115;
'''


class GrubfatherTests(unittest.TestCase):
    @unittest.skipUnless((ROOT / 'data/grubfather.rs').is_file() and (ROOT / 'data/pickups.rs').is_file(),
                         'needs host/grubfather.py and host/pickups.py output')
    def test_king_control(self):
        with tempfile.TemporaryDirectory(prefix='hk-grubfather-test-') as temp:
            text = (ROOT / 'data/grubfather.rs').read_text()
            if 'HOME_COUNT' not in text:
                text += HOMES_FIXTURE
            (Path(temp) / 'game').mkdir()
            (Path(temp) / 'data').mkdir()
            (Path(temp) / 'data/grubfather.rs').write_text(text)
            binary = Path(temp) / 'grubfather-tests'
            compiled = subprocess.run(['rustc', '--edition=2021', '-Awarnings', '--test',
                                       str(ROOT / 'tests/grubfather_runtime.rs'), '-o', str(binary)],
                                      capture_output=True, text=True,
                                      env=dict(os.environ, CARGO_MANIFEST_DIR=str(Path(temp) / 'game')))
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            run = subprocess.run([str(binary)], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            for name in ('he_beckons_until_the_knight_comes_then_pays_each_grub_in_turn',
                         'the_last_reward_sets_the_final_flag_and_stops', 'the_rewards_are_the_originals',
                         'the_homes_shown_are_the_grubs_saved_at_the_load',
                         'a_home_waves_on_entry_then_bounces_from_the_start',
                         'a_home_without_its_wave_region_never_waves'):
                self.assertIn(f'{name} ... ok', run.stdout)


if __name__ == '__main__':
    unittest.main()
