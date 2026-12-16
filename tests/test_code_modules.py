import hashlib
import struct
import sys
import tempfile
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))
sys.dont_write_bytecode = True
import code_modules as cm  # noqa: E402
from stack_budget import prepare_linker  # noqa: E402


class LayerTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.script = cm.layer(prepare_linker(ROOT, Path(self.tmp.name)).read_text())

    def tearDown(self):
        self.tmp.cleanup()

    def test_modules_precede_text_so_their_rules_match_first(self):
        for name in cm.MODULES:
            self.assertLess(self.script.index(f'.mod_{name} '), self.script.index('    .text : {'))

    def test_each_module_has_its_own_link_address(self):
        for k, name in enumerate(cm.MODULES):
            self.assertIn(f'.mod_{name} {cm.link_address(k):#x} :', self.script)

    def test_bios_loads_text_and_data_only_and_the_pool_is_carved(self):
        self.assertIn('LONG(__image_end - __text_start);', self.script)
        self.assertIn('LENGTH = EXE_HEAD_BYTES + STACK_INIT - LOAD_ADDR - STACK_RESERVE - POOL_BYTES', self.script)
        self.assertIn('__heap_end   = POOL_BASE;', self.script)

    def test_code_rules_come_before_tables(self):
        body = self.script[self.script.index('.mod_false_knight '):]
        body = body[:body.index('}')]
        self.assertLess(body.rindex('*(.text.'), body.index('*(.rodata.'))


class LinkSpaceTest(unittest.TestCase):
    def test_link_addresses_sit_0x8000_past_a_window(self):
        for k in range(len(cm.MODULES)):
            base = cm.link_address(k)
            self.assertEqual(base & 0xffff, 0x8000)
            # One HI16 value covers the whole 64 KiB a module may use.
            self.assertEqual(cm.window(base), cm.window(base + cm.LINK_STRIDE - 1))

    def test_module_of_maps_addresses_back(self):
        self.assertEqual(cm._module_of(cm.link_address(1) + 0x40), (1, 0x40))
        self.assertEqual(cm._module_of(0x80010000), (None, None))


class DebrisInventoryTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.packed = {'scenes': [], 'world_metadata': []}
        for scene, kind in [(5, cm.FRAGMENT_KIND), (2, 0)]:
            bank = bytearray(108)
            struct.pack_into('<3I', bank, 76, 88, 1, 20)
            struct.pack_into('<H', bank, 96, kind)
            path = self.root / f'scene_{scene}.hkwm'
            path.write_bytes(bank)
            self.packed['scenes'].append(dict(scene_id=scene))
            self.packed['world_metadata'].append(dict(
                scene_id=scene, raw_path=path.name, raw_len=len(bank), raw_sha256=hashlib.sha256(bank).hexdigest()))

    def test_uses_only_declared_banks(self):
        (self.root / 'scene_99.hkwm').write_bytes((self.root / 'scene_5.hkwm').read_bytes())
        self.assertEqual(cm.debris_scenes(self.packed, self.root), {5})

    def test_missing_fragment_bank_fails(self):
        (self.root / 'scene_5.hkwm').unlink()
        with self.assertRaisesRegex(ValueError, 'missing world metadata bank .*scene_5'):
            cm.debris_scenes(self.packed, self.root)

    def test_wrong_same_length_bank_fails(self):
        (self.root / 'scene_5.hkwm').write_bytes((self.root / 'scene_2.hkwm').read_bytes())
        with self.assertRaisesRegex(ValueError, 'differs from packed scenes'):
            cm.debris_scenes(self.packed, self.root)

    def test_partial_manifest_fails(self):
        self.packed['world_metadata'].pop()
        with self.assertRaisesRegex(ValueError, 'exactly one bank'):
            cm.debris_scenes(self.packed, self.root)


class RoomModuleCoverageTest(unittest.TestCase):
    """A room module's guards skip its work wherever it is not resident, so every view its cooked
    tables name must be in a scene that carries it."""

    def views_in(self, text, *tables):
        out = set()
        for table in tables:
            body = re.search(rf'{table}\s*:[^=]*=\s*&?\[(.*?)\];', text, flags=re.S)[1]
            out |= {int(m) for m in re.findall(r'\((\d+),', body)}
        return out

    def test_saved_and_scene_state_stays_resident(self):
        """What a room left, a death or a reload must find again lives in resident code and statics: the
        room modules hold only the per-frame work that reads it."""
        from fnmatch import fnmatchcase
        resident = {'battle_gates': ('arena_entry', 'leave_scene', 'close', 'open', 'reset', 'fighting', 'tick',
                                     'set_poses', 'floor_crack', 'floor_break', 'armour_tinger', 'scene_mask'),
                    'lift': ('enter_scene', 'step', 'edges', 'apply', 'hide', 'draw'),
                    'drip': ('tick', 'prepare'),
                    'blocker_roller': ('tick', 'spawn', 'reset', 'can_spawn', 'draw'),
                    'great_door': ('apply', 'draw', 'probe')}
        prefix = {'battle_gates': '12battle_gates', 'lift': '4lift', 'drip': '4drip', 'blocker_roller': '14blocker_roller',
                  'great_door': '10great_door'}
        for module, functions in resident.items():
            for f in functions:
                name = f'_RNvNtCs0_6hk_psx{prefix[module]}{len(f)}{f}'
                self.assertFalse(any(fnmatchcase(name, p) for p in cm.MODULES[module]), (module, f))

    def region_scenes(self):
        data = Path(cm.__file__).resolve().parents[1] / 'data'
        return [int(v) for v in re.search(r'REGION_SCENES: &\[u8\] = &\[(.*?)\];',
                                          (data / 'regions.rs').read_text(), flags=re.S)[1].split(',')]

    def test_great_door_views_and_roller_rooms(self):
        data = Path(cm.__file__).resolve().parents[1] / 'data'
        door = re.search(r'REGIONS:&\[\(u16,Binding\)\]=&\[(.*?)\];', (data / 'great_door.rs').read_text(), flags=re.S)[1]
        views = {int(v) for v in re.findall(r'\((\d+),Binding', door)}
        self.assertTrue(views)
        self.assertEqual({self.region_scenes()[v] for v in views}, {cm.GREAT_DOOR_SCENE})
        rooms = cm.room_scenes()
        self.assertIn('great_door', rooms[cm.GREAT_DOOR_SCENE])
        self.assertEqual({s for s, m in rooms.items() if 'blocker_roller' in m}, {19, 44, 79})

    def test_battle_gate_views_are_in_rooms_that_carry_the_module(self):
        data = Path(cm.__file__).resolve().parents[1] / 'data'
        region_scenes = [int(v) for v in re.search(r'REGION_SCENES: &\[u8\] = &\[(.*?)\];',
                                                   (data / 'regions.rs').read_text(), flags=re.S)[1].split(',')]
        views = self.views_in((data / 'battle_gates.rs').read_text(), 'REGIONS', 'ART')
        views |= self.views_in((data / 'false_knight_floor.rs').read_text(), 'FK_FLOOR_NORMAL_DRAWS', 'FK_ARMOUR_DRAWS',
                               'FK_BREAK_FLOOR_EDGES')
        carried = {sid for sid, mods in cm.room_scenes().items() if 'battle_gates' in mods}
        self.assertTrue(views)
        self.assertEqual({region_scenes[v] for v in views} - carried, set())


class SceneTableTest(unittest.TestCase):
    def test_approach_art_only_in_dialogue_rooms_including_runtime_speakers(self):
        packed = {'scenes': [{'scene_id': sid} for sid in (65, 3, 1)]}
        table = cm.scene_table(packed, '', npc_lines=[{'scene': 1}, {'scene': 65}, {'scene': 1}])
        art = cm.all_names().index('art_approach')
        self.assertEqual([table.get(i, []).count(art) for i in range(3)], [1, 0, 1])
        self.assertNotIn('art_approach', cm.CARRIED)
        self.assertEqual([i for kind, i, ids in cm.package_chunks(table) if kind == 'art' and art in ids], [0, 2])

    REGIONS = ('static SCENE_ACTORS_7: &[hk_sim::ActorSpec] = &[hk_sim::ActorSpec {controller:hk_sim::ActorController::FalseKnight {x:1}}];\n'
               'static SCENE_ACTORS_9: &[hk_sim::ActorSpec] = &[hk_sim::ActorSpec {controller:hk_sim::ActorController::Runner {x:1}},'
               'hk_sim::ActorSpec {controller:hk_sim::ActorController::HuskGuard {x:1}},hk_sim::ActorSpec {controller:hk_sim::ActorController::ZombieShield {x:1}}];\n')

    def test_rooms_get_the_modules_their_actors_need(self):
        packed = {'scenes': [{'scene_id': 9}, {'scene_id': 3}, {'scene_id': 7}]}
        names = list(cm.MODULES)
        # The arena controller (hk_sim::boss) is inlined into its callers: no module of its own, so the boss room needs only the boss.
        # A dev build (HK_DEV_RAM=8) runs the Runner's interpreter families on their cooked trees (WALKER_TREE), so the
        # Runner's room also carries those trees' action modules; a retail build carries none.
        runner = set().union(*(cm.fsm3_modules(label) for label in cm.WALKER_TREE.get('Runner', ())))
        self.assertEqual(bool(runner), cm.dev_ram.ON)
        # Each room also carries the room logic modules the cooked tables give its scene (ROOM_MODULES: drips here).
        rooms = cm.room_scenes()
        want = {i: sorted(names.index(m) for m in actors | rooms.get(sid, set()))
                for i, (sid, actors) in enumerate(((9, runner | {'husks'}), (3, set()), (7, {'false_knight'})))}
        self.assertEqual(cm.scene_table(packed, self.REGIONS), {i: ids for i, ids in want.items() if ids})
        self.assertIn('drip', rooms[9])
        # The resident set is two words: the modules and packages together must not pass 64.
        self.assertLessEqual(len(cm.all_names()), 64)


class SplitOpsTest(unittest.TestCase):
    def test_split_modules_hold_ops_of_families_4_and_5_only_once(self):
        split = cm.split_ops()
        self.assertEqual(set(split.values()), set(cm.SPLIT_MODULES))
        self.assertTrue(all(family in (4, 5) and op < 64 for family, op in split))
        for module in cm.SPLIT_MODULES:
            self.assertIn(module, cm.MODULES)

    def test_a_tree_carries_the_split_module_of_each_op_it_uses(self):
        split = cm.split_ops()
        (family, op), module = next(iter(split.items()))
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / 'probe3_ops.txt').write_text(f'0:3 {family}:{op}\n')
            self.assertEqual(cm.fsm3_modules('probe3', tmp), {'fsm3_logic', module})


class MapFilterTest(unittest.TestCase):
    MAP = ''.join([
        '     VMA      LMA     Size Align Out     In      Symbol\n',
        '80408000 80408000     5270     4 .mod_false_knight\n',
        '80408000 80408000     1340     4         a.o:(.text.fk)\n',
        '80418000 80418000     4650     4 .mod_mawlek\n',
        '80418000 80418000     1660     4         a.o:(.text.mw)\n',
        '80010000 80010000    bff74    16 .text\n',
        '80010000 80010000        8     4         a.o:(.text._start)\n',
    ])

    def test_keeps_only_the_named_module(self):
        kept = cm.map_with_only(self.MAP, 'mawlek')
        self.assertNotIn('.mod_false_knight', kept)
        self.assertIn('.text.mw', kept)

    def test_drops_every_module_for_the_resident_exe(self):
        kept = cm.map_with_only(self.MAP)
        self.assertNotIn('.mod_', kept)
        self.assertIn('.text._start', kept)


class HashTest(unittest.TestCase):
    def test_word_hash_matches_the_guest_fold(self):
        data = bytes(range(16))
        h = 0x811c9dc5
        for i in range(0, 16, 4):
            h = ((h ^ int.from_bytes(data[i:i + 4], 'little')) * 0x01000193) & 0xffffffff
        self.assertEqual(cm.word_hash(data), h)


if __name__ == '__main__':
    unittest.main()


class PropsArtTest(unittest.TestCase):
    """Room art: the prop art splits into one contiguous package per prop kind."""
    def setUp(self):
        rs, hk = ROOT / 'data/props.rs', ROOT / 'data/props.hk'
        if not rs.is_file() or not hk.is_file():
            self.skipTest('no cooked props in this checkout')
        self.rs, self.hk = rs.read_text(), hk.read_bytes()

    def test_packages_cover_the_art_once(self):
        blobs, rust = cm.props_art(self.rs, self.hk)
        palettes = int(cm.re.search(r'PALETTE_COUNT:usize=(\d+)', self.rs)[1]) * 32
        self.assertEqual(sum(len(b) for b in blobs.values()), len(self.hk) - palettes)
        self.assertIn('pub const PART_ART:', rust)
        self.assertEqual(set(blobs), set(cm.DATA_MODULES))
        self.assertEqual(blobs['art_approach'], b'')

    def test_rooms_that_place_props_carry_their_art(self):
        scenes = cm.props_scenes(self.rs)
        self.assertTrue(any('art_grub' in v for v in scenes.values()))
        for v in scenes.values():
            self.assertLessEqual(v, set(cm.DATA_MODULES))


class CompressedArtTests(unittest.TestCase):
    def test_art_chunks_compress_only_when_they_decode_in_place(self):
        import lz4.block
        # Texel-like bytes: few distinct values, short runs (4bpp sprite art).
        state, blob = 1, bytearray()
        for _ in range(20000):
            state = (state * 1103515245 + 12345) & 0x7fffffff
            blob.append((state >> 16) & 0x33)
        blob = bytes(blob)
        z = cm.art_stored(blob)
        self.assertIsNotNone(z)
        self.assertEqual(lz4.block.decompress(z[8:], uncompressed_size=len(blob)), blob)
        reserve = cm.art_reserve(len(blob), len(z))
        start = reserve - -(-len(z) // 2048) * 2048
        self.assertTrue(cm.inplace_fits(z, len(blob), start + len(z)))
        # With the input starting at the arena front there is no room to decode in place.
        self.assertFalse(cm.inplace_fits(z, len(blob), len(z)))
        # Incompressible bytes, or a saving under one sector, ship raw.
        self.assertIsNone(cm.art_stored(bytes((i * 7919) & 255 for i in range(3000))))


class ResidentMaskTest(unittest.TestCase):
    """The guest's resident set is two words (game/src/modules.rs `Mods`); a room's own set is one."""

    def test_the_resident_set_holds_more_than_thirty_two_ids(self):
        self.assertEqual(cm.MAX_MODULES, 64)
        self.assertGreater(len(cm.all_names()), 32)

    def test_a_room_names_only_the_first_thirty_two_ids(self):
        # SCENE_MODULES, CODE_MASK, ALWAYS and FSM3_* are u32 on the guest: only code and room art sit below 32.
        names = cm.all_names()
        room = [*cm.MODULES, *cm.DATA_MODULES]
        self.assertLessEqual(len(room), cm.ROOM_MODULE_IDS)
        self.assertEqual(names[:len(room)], room)
        for carried in cm.CARRIED:
            self.assertGreaterEqual(names.index(carried), len(room))

    def test_more_than_the_resident_set_holds_is_refused(self):
        saved = dict(cm.CARRIED)
        try:
            for k in range(cm.MAX_MODULES):
                cm.CARRIED[f'art_extra_{k}'] = 'data/none.hk'
            with self.assertRaises(ValueError):
                cm.all_names()
        finally:
            cm.CARRIED.clear()
            cm.CARRIED.update(saved)

    def test_code_read_on_demand_has_a_chunk_of_its_own_after_the_carried_packages(self):
        names = cm.all_names()
        chunks = cm.package_chunks({0: [0, names.index('art_grub')]})
        data = [c for c in chunks if c[0] == 'data']
        self.assertEqual([names[c[2][0]] for c in data], [*cm.CARRIED, *cm.ON_DEMAND, *cm.AFTER_ENTRY])
        tail = len(cm.ON_DEMAND) + len(cm.AFTER_ENTRY)
        self.assertEqual(chunks[-tail:], data[-tail:])
        for name in cm.ON_DEMAND:
            self.assertLess(names.index(name), len(cm.MODULES))
            self.assertNotIn(name, cm.CARRIED)
            self.assertNotIn(name, cm.OPTIONAL)
            self.assertFalse(any(names.index(name) in c[2] for c in chunks if c[0] == 'code'))

    def test_after_entry_code_rides_its_own_chunk_not_the_rooms(self):
        # A room that names the drips keeps them in its module set (the guest pins them there) but its code
        # chunk does not carry them: the gate neither waits for them nor reads their bytes.
        names = cm.all_names()
        self.assertEqual(cm.AFTER_ENTRY, ('drip',))
        drip, shop = names.index('drip'), names.index('shop')
        chunks = cm.package_chunks({0: [shop, drip], 1: [drip]})
        code = {c[1]: c[2] for c in chunks if c[0] == 'code'}
        self.assertEqual(code, {0: [shop]}, 'a drips-only room has no code chunk')
        self.assertEqual([c for c in chunks if drip in c[2]], [('data', None, [drip])])
        self.assertIn('pub const AFTER_ENTRY:psx_math::Mask64=', cm.manifest_rust({'scenes': [0, 0]}, {0: [shop, drip], 1: [drip]}))

    def test_fsm3_masks_and_the_code_mask_fit_one_word(self):
        names = cm.all_names()
        for label in {*cm.FSM3_TREE.values(), cm.FSM3_SCRIPTS}:
            for m in cm.fsm3_modules(label):
                self.assertLess(names.index(m), 32)
        # Code ids may pass 31 (`ALWAYS` and `CODE_MASK` are 64-bit masks); a room's set names ids below 56.
        self.assertLess(len(cm.MODULES), cm.ROOM_MODULE_IDS)
