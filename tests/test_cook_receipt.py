"""The cook memo's receipts (host/cook_receipt.py): which programs a worker may start, what an open
counts as, and damaged entries being misses. No cook runs here."""
import os
import pathlib
import pickle
import stat
import sys
import tempfile
import unittest
from unittest.mock import patch
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / 'host'))
import cook_receipt


def popen(argv, cwd=None, env=None):
    return cook_receipt._spawn('subprocess.Popen', (None, argv, cwd, env))


class Spawn(unittest.TestCase):
    def setUp(self):
        cook_receipt._reset()
        self.root = pathlib.Path(tempfile.mkdtemp())
        (self.root / 'host').mkdir()
        self.source = self.root / 'host' / 'world.py'
        self.source.write_text('x')
        patcher = patch.object(cook_receipt, 'ROOT', self.root)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_pure_tools_on_path_are_fine(self):
        self.assertIsNone(popen(['openssl', 'version']))
        self.assertIsNone(popen(['file', '-b', sys.executable]))

    def test_other_programs_and_shells_are_not(self):
        self.assertEqual(popen(['ls', '/tmp']), 'ls')
        self.assertEqual(popen('openssl version'), 'shell')
        self.assertEqual(cook_receipt._spawn('os.posix_spawn', ('/bin/ls', ['ls'], {})), 'ls')

    def test_checkout_paths_in_any_argument_form(self):
        path = str(self.source)
        for argument in (path, '-m' + path, '--magic-file=' + path, 'magic:' + path):
            self.assertEqual(popen(['file', argument, '/bin/ls']), 'file', argument)
        self.assertEqual(popen(['file', 'host/world.py'], cwd=str(self.root)), 'file')
        self.assertIsNone(popen(['file', 'host/absent.py'], cwd=str(self.root)))

    def test_a_tool_that_resolves_into_the_checkout_is_not_pure(self):
        bin_dir = self.root / 'bin'
        bin_dir.mkdir()
        fake = bin_dir / 'openssl'
        fake.write_text('#!/bin/sh\n')
        fake.chmod(fake.stat().st_mode | stat.S_IXUSR)
        self.assertEqual(popen(['openssl', 'version'], env={'PATH': str(bin_dir)}), 'openssl')
        self.assertEqual(popen(['openssl', 'version'], env={'PATH': '/nonexistent'}), 'openssl')

    def test_hk_cook_actor_bank_counts_its_binary_and_doctor_as_read(self):
        argv = [str(self.root / cook_receipt.COOK), 'actor-bank', '--ents', '/tmp/ents.json']
        self.assertIsNone(popen(argv))
        self.assertEqual(sorted(cook_receipt._STATE['reads']),
                         sorted(str(self.root / rel) for rel in cook_receipt.COOK_READS))
        self.assertEqual(popen([str(self.root / cook_receipt.COOK), 'scene-sfx']), 'hk-cook')


class OpenKind(unittest.TestCase):
    def test_modes(self):
        # (content before the open is an input, the open writes)
        for mode, expected in (('r', (True, False)), ('rb', (True, False)), ('r+', (True, True)),
                               ('a', (True, True)), ('ab', (True, True)), ('a+', (True, True)),
                               ('w', (False, True)), ('wb', (False, True)), ('x', (False, True))):
            self.assertEqual(cook_receipt.open_kind(mode, 0), expected, mode)

    def test_flags(self):
        for flags, expected in ((os.O_RDONLY, (True, False)),
                                (os.O_WRONLY | os.O_APPEND, (True, True)),
                                (os.O_WRONLY | os.O_CREAT, (True, True)),
                                (os.O_WRONLY | os.O_CREAT | os.O_TRUNC, (False, True)),
                                (os.O_RDWR, (True, True))):
            self.assertEqual(cook_receipt.open_kind(None, flags), expected, flags)


class Entries(unittest.TestCase):
    def test_seal_round_trip_and_damage(self):
        blob = cook_receipt.seal(b'payload')
        self.assertEqual(cook_receipt.unseal(blob), b'payload')
        damaged = bytearray(blob)
        damaged[0] ^= 1
        with self.assertRaises(ValueError):
            cook_receipt.unseal(bytes(damaged))
        with self.assertRaises(Exception):
            cook_receipt.unseal(blob[:40])

    def test_damaged_entry_terrain_entry_is_a_miss(self):
        import world
        key = 'ab' * 32
        edges = [((0.0, 0.0), (1.0, 0.0))]
        with tempfile.TemporaryDirectory() as memo:
            path = pathlib.Path(memo) / 'entry-terrain' / key[:2] / key
            path.parent.mkdir(parents=True)
            good = cook_receipt.seal(pickle.dumps({'format': world.ENTRY_TERRAIN_MEMO_FORMAT, 'edges': edges, 'deps': {}}))
            path.write_bytes(good[:-1] + bytes([good[-1] ^ 1]))
            calls = []

            def run(tasks, workers=None):
                calls.append(sorted(tasks))
                return {f: {'result': edges, 'unclean': None, 'written': {}, 'deps': {}} for f in tasks}
            env = {k: v for k, v in os.environ.items() if k != 'HK_COOK_MEMO_VERIFY'}
            with patch.dict(os.environ, env, clear=True), \
                    patch('quantize.memo_root', return_value=pathlib.Path(memo)), \
                    patch('source.Source'), \
                    patch.object(world, '_entry_terrain_key', return_value=key), \
                    patch.object(cook_receipt, 'run', run):
                world._ENTRY_TERRAIN.pop('scene.assets', None)
                try:
                    world.entry_terrain_prefetch(['scene.assets'])
                    self.assertEqual(calls, [['scene.assets']])
                    self.assertEqual(world._ENTRY_TERRAIN['scene.assets'], edges)
                    self.assertEqual(pickle.loads(cook_receipt.unseal(path.read_bytes()))['edges'], edges)
                finally:
                    world._ENTRY_TERRAIN.pop('scene.assets', None)


if __name__ == '__main__':
    unittest.main()
