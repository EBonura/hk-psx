"""Compile the bench's state machine against a stub bench and run its tests (tests/bench_runtime.rs)."""
import os, subprocess, sys, tempfile, unittest
from pathlib import Path
from hk_externs import externs
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "host"))


class Tests(unittest.TestCase):
    def test_get_off_timing_and_facing(self):
        with tempfile.TemporaryDirectory(prefix='hk-bench-test-') as temp:
            binary = Path(temp) / 'bench-tests'
            compiled = subprocess.run(['rustc', '--edition=2021', '-Awarnings', '--test',
                                       str(ROOT / 'tests/bench_runtime.rs'), *externs(), '-o', str(binary)],
                                      capture_output=True, text=True,
                                      env=dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game')))
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            run = subprocess.run([str(binary), '--test-threads=1'], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            # A substring count also matched "17 passed" after including Quick Map.
            passed = {line.split()[1] for line in run.stdout.splitlines()
                      if line.startswith('test ') and line.endswith(' ... ok')}
            self.assertGreaterEqual(sum('::' not in name for name in passed), 8)
            self.assertIn('seated_map_owns_the_buttons_through_sit_map_close', passed)
            self.assertIn('second_bench_press_requests_the_map_pane_during_open_only', passed)

    def test_bench_waits_for_map_idle_and_close_animation_can_finish_first(self):
        from npc_dialogue import _enabled, action_parameters
        from source import Source

        source = Source()
        control = source.read(source.file('level7').objects[3934])['fsm']
        self.assertEqual(control['name'], 'Bench Control')
        states = {s['name']: s for s in control['states']}

        def action(state, name):
            s = states[state]
            i, = [i for i, op in _enabled(s) if op == name]
            return dict(action_parameters(s['actionData'], i))

        self.assertEqual(action('Open Map', 'Wait')['time']['value'], 0.25)
        self.assertEqual(action('Open Map', 'ListenForQuickMap')['wasPressed'], 'INV MAP')
        self.assertEqual(action('Map Idle', 'ListenForQuickMap')['isNotPressed'], 'CLOSE MAP')
        self.assertEqual(action('Close Map', 'NextFrameEvent')['sendEvent'], 'FINISHED')
        wait = action('Close Anim', 'Wait')
        clip = action('Close Anim', 'Tk2dPlayAnimationWithEvents')
        self.assertEqual(clip['animationCompleteEvent'], 'FINISHED')
        self.assertEqual(wait['finishEvent'], 'FINISHED')
        self.assertEqual(wait['time']['value'], 1.0)
        clips = source.read(source.file('resources.assets').objects[20600])['clips']
        close, = [c for c in clips if c['name'] == clip['clipName']['value']]
        self.assertEqual((close['name'], len(close['frames']), close['fps']), ('Sit Map Close', 5, 12))


if __name__ == '__main__':
    unittest.main()
