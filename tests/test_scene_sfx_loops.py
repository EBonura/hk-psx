"""The scene banks' shared loop slot: a looping source stops only its own loop, and a frame with no offer
ends it (tests/scene_sfx_loop_runtime.rs)."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from hk_externs import externs
ROOT = Path(__file__).resolve().parents[1]


class SceneSfxLoopTests(unittest.TestCase):
    def test_a_source_stops_only_its_own_loop(self):
        with tempfile.TemporaryDirectory(prefix='hk-sfx-loop-') as tmp:
            binary = Path(tmp) / 'test'
            env = dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game'))
            compiled = subprocess.run(['rustc', '--edition=2021', '-Awarnings', '--test',
                                       str(ROOT / 'tests/scene_sfx_loop_runtime.rs'), '-o', str(binary), *externs()],
                                      env=env, capture_output=True, text=True)
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            result = subprocess.run([str(binary)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


if __name__ == '__main__':
    unittest.main()
