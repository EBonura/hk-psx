"""Hornet's Greenpath sightings: the recognizer's constants against the controller's, and the generated spec.

host/hornet_encounter.py proves each placement's trigger boxes, timings and clips against a copy of what
shared/hk-sim/src/hornet_encounter.rs carries; two copies of a number are evidence only while they agree, so
the agreement is checked here. The recognizer itself reads the install and runs with the cook (and, when the
install is present, in `InstallTests`).
"""
import os
import re
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))

import hornet_encounter as he  # noqa: E402
from actors import actor_placements, generated_actor_specs  # noqa: E402

CONTROLLER = ROOT / 'shared/hk-sim/src/hornet_encounter.rs'
ONE = 65536


def rust():
    return CONTROLLER.read_text()


def rust_box(name):
    found = re.search(r'pub const ' + name + r': \[i32; 4\] = \[([^\]]*)\];', rust())
    if found is None:
        raise AssertionError(f'hornet_encounter.rs no longer declares {name}')
    return tuple(int(v) for v in found[1].split(','))


def camel(name):
    return name.replace(' ', '')


class ConstantTests(unittest.TestCase):
    def test_the_trigger_boxes_are_the_ones_the_controller_reads(self):
        for (variant, child), box in he.BOXES.items():
            name = variant.upper() + '_' + child.upper().replace(' ', '_')
            self.assertEqual(rust_box(name), box, name)
        self.assertEqual(rust_box('GP3_BODY'), he.GP3_BODY_Q16)

    def test_each_sightings_clip_order_is_the_controllers(self):
        for variant, spec in he.VARIANTS.items():
            arm = re.search(r'Self::' + variant + r' => &\[([^\]]*)\]', rust())
            self.assertIsNotNone(arm, variant)
            names = [n.strip().removeprefix('Clip::') for n in arm[1].split(',') if n.strip()]
            self.assertEqual(names, [camel(c) for c in spec['clips']], variant)
            self.assertEqual(spec['clips'][0], 'Idle', 'the default clip is the walk slot')
        extra = int(re.search(r'pub const EXTRA_CLIPS: usize = (\d+);', rust())[1])
        self.assertEqual(extra, len(he.EXTRA_SLOTS))
        self.assertEqual(max(len(s['clips']) for s in he.VARIANTS.values()), 2 + extra)

    def test_the_sighting_ids_and_gates_are_the_controllers(self):
        for variant, number in he.SIGHTING_ID.items():
            self.assertIn(f'{variant} = {number},', rust())
            # `Sighting::gate` is the id itself.
            self.assertEqual(he.VARIANTS[variant]['gate'], number)
        self.assertIn('fn gate(self) -> i32 {\n        self as i32', rust())

    def test_every_clip_is_twelve_frames_a_second(self):
        # The controller counts five ticks a frame.
        self.assertIn('pub const TICKS_PER_FRAME: u16 = 5;', rust())
        for name, (frames, fps, wrap) in he.CLIPS.items():
            self.assertEqual(fps, 12., name)


def record(variant, **extra):
    control = {'kind': 'HornetEncounter', 'sighting': variant, 'sighting_id': he.SIGHTING_ID[variant],
               'initial_direction': -he.VARIANTS[variant]['scale'], 'no_corpse': True, 'invincible': True,
               'no_body_collider': variant != 'Gp3'}
    position = {'Gp1': (6.42, 61.49, 0.), 'Gp2': (17.12, 13.46, 0.), 'Gp3': (5812388 / 65536, 1552093 / 65536, 0.)}[variant]
    colliders = [] if variant != 'Gp3' else [
        {'trigger': False, 'bounds': [88.12696254253387, 22.13618701696396, 89.20355808734894, 24.079034388065338]}]
    out = {'source': 'level157:3957', 'spec_source_id': 3957, 'movement_supported': True, 'position': position,
           'health': he.NO_HEALTH['hp'], 'health_manager': dict(he.NO_HEALTH), 'colliders': colliders,
           'walk_clip': 3, 'turn_clip': 4, 'movement_control': control}
    for index, slot in enumerate(he.EXTRA_SLOTS[:len(he.VARIANTS[variant]['clips']) - 2]):
        out[slot + '_clip'] = 10 + index
    out.update(extra)
    return out


class SpecTests(unittest.TestCase):
    def test_gp1_carries_its_three_extra_clips(self):
        text = generated_actor_specs({'actors': [record('Gp1')]})[0]
        self.assertIn('hk_sim::ActorController::HornetEncounter {sighting:0,clips:[10,11,12]}', text)
        # No body collider: the spec's box is the empty one at her origin.
        self.assertIn('bounds:[0,0,0,0]', text)
        # Nothing hurts her and she hurts nothing.
        self.assertIn('invincible:true', text)
        self.assertIn('contact_damage:0', text)
        self.assertIn('corpse:None', text)
        self.assertIn('dream_soul:0', text)

    def test_a_shorter_sighting_repeats_the_walk_clip(self):
        text = generated_actor_specs({'actors': [record('Gp2')]})[0]
        self.assertIn('HornetEncounter {sighting:1,clips:[3,3,3]}', text)
        text = generated_actor_specs({'actors': [record('Gp3')]})[0]
        self.assertIn('HornetEncounter {sighting:2,clips:[10,11,3]}', text)

    def test_gp3s_solid_box_is_its_spec_box(self):
        text = generated_actor_specs({'actors': [record('Gp3')]})[0]
        # The box at the authored scale -1: x mirrored about her origin.
        x0, y0, x1, y1 = [int(v) for v in re.search(r'bounds:\[([^\]]*)\]', text)[1].split(',')]
        # (Within a Q16 step: the fixture's position is rounded.)
        for got, want in zip((x0, y0, x1, y1), (-he.GP3_BODY_Q16[2], he.GP3_BODY_Q16[1], -he.GP3_BODY_Q16[0],
                                               he.GP3_BODY_Q16[3])):
            self.assertLessEqual(abs(got - want), 2)

    def test_a_missing_cooked_clip_is_refused_rather_than_shifted(self):
        r = record('Gp1')
        del r['hornet2_clip']
        with self.assertRaisesRegex(ValueError, 'Hornet Encounter is missing cooked clips'):
            generated_actor_specs({'actors': [r]})

    def test_the_placement_carries_her_authored_facing(self):
        self.assertEqual(actor_placements({'actors': [record('Gp1')]})[0]['initial_direction'], -1)
        self.assertEqual(actor_placements({'actors': [record('Gp2')]})[0]['initial_direction'], 1)


class CameraLockTests(unittest.TestCase):
    """GP1's `Remove Cam` reaches the scene's lock record as flag 16, and only that lock."""

    def report(self, removes):
        lock = lambda name, source: {'enabled': True, 'name': name, 'source': source,
                                     'trigger_bounds': [15.4, 55.5, 25.2, 70.9],
                                     'serialized_limits': {'cameraXMin': -1, 'cameraXMax': -1, 'cameraYMin': 59.3,
                                                           'cameraYMax': -1}}
        actor = {'movement_supported': True,
                 'movement_control': {'kind': 'HornetEncounter', 'removes_camera_lock': removes}}
        return {'regions': [{'scene_id': 48, 'actors': [actor]}],
                'scenes': [{'scene_id': 48, 'scene_name': 'Fungus1_02',
                            'camera_tilemap': {'width': 60, 'height': 80},
                            'camera_locks': [lock('CameraLockArea H', 'level130:5574'),
                                             lock('CameraLockArea', 'level130:5576')]}]}

    def test_only_the_named_lock_is_marked(self):
        from regions import postpack_camera_locks
        report = self.report('CameraLockArea H')
        postpack_camera_locks(report)
        marks = {lock['name']: lock['hornet_gp1'] for lock in report['scenes'][0]['camera_lock_objects']}
        self.assertEqual(marks, {'CameraLockArea H': True, 'CameraLockArea': False})

    def test_no_sighting_marks_nothing(self):
        from regions import postpack_camera_locks
        report = self.report(None)
        postpack_camera_locks(report)
        self.assertFalse(any(lock['hornet_gp1'] for lock in report['scenes'][0]['camera_lock_objects']))


@unittest.skipUnless(os.environ.get('HK_GP1_FX'), 'set HK_GP1_FX to cooked scene_48.hkfx.z')
class PackedGrassTests(unittest.TestCase):
    def test_grass_survives_room_art_and_emitter_limits(self):
        import struct
        raw = Path(os.environ['HK_GP1_FX']).read_bytes()
        if raw.startswith(b'HLZC'):
            import lz4.block
            raw = lz4.block.decompress(raw[4:])
        self.assertEqual(raw[:8], b'HKFX0001')
        styles, emitters, art, uploads, frames = struct.unpack_from('<5I', raw, 8)
        start = 32 + styles * 172
        rows = [raw[i:i+64] for i in range(start, start + emitters * 64, 64)]
        grass = [r for r in rows if struct.unpack_from('<BxH', r) == (48, 0xD051)]
        self.assertEqual(len(grass), 1, 'missing or duplicate GP1 grass after art packing')
        row = grass[0]
        self.assertLess(row[8], styles)
        x, y, z, xx = struct.unpack_from('<4i', row, 16)
        self.assertAlmostEqual(x / ONE, -0.03, places=4)
        self.assertAlmostEqual(y / ONE, -1.46, places=4)
        self.assertLess(xx, 0, 'Evade Antic mirrors the launch')
        offset = 32 + row[8] * 172
        self.assertEqual(struct.unpack_from('<HHii', raw, offset), (48, 78, ONE, 45 * ONE))
        self.assertEqual(struct.unpack_from('<HiB', raw, offset + 34), (60, 600 * ONE, 10))
        self.assertEqual(struct.unpack_from('<ii', raw, offset + 112), (0, round(0.09 * ONE)))
        first, cells = struct.unpack_from('<HH', raw, offset + 162)
        self.assertEqual(cells, 1)
        self.assertLess(first, frames)
        indices = struct.unpack_from('<3H', raw, start + emitters * 64 + art * 8 + uploads * 12 + first * 6)
        self.assertTrue(all(index < art for index in indices))


HKD = os.environ.get('HKD')


@unittest.skipUnless(os.environ.get('HK_CROSSING_COOK'), 'set HK_CROSSING_COOK to a cooked .hkpsx')
class CookedCrossingTests(unittest.TestCase):
    def test_trigger_and_both_banks_admit_the_crossing(self):
        import json
        root = Path(os.environ['HK_CROSSING_COOK'])
        with self.subTest(bank='triggers'):
            rows = json.loads((root / 'scene-triggers.json').read_text())['rows']
            found = [row for row in rows if row['object'] == 'Hornet_Activate' and row['scene'] == 58]
            self.assertEqual(len(found), 1)
            self.assertEqual((found[0]['kind'], found[0]['gate'], found[0]['local']), (5, [1, 41], 0))
        with self.subTest(bank='audio'):
            audio = json.loads((root / 'scene-sfx.json').read_text())['scenes']['58']
            required = {'grass_cut_2', 'hornet_land', 'hornet_needle_throw', 'hornet_yell_03', 'hornet_dash'}
            self.assertFalse(required - {entry['event'] for entry in audio['entries']})
            self.assertFalse(audio['refused'])
        with self.subTest(bank='particles'):
            room = json.loads((root / 'break-effects/report.json').read_text())['scenes']['58']
            counts = {row['owner']: room['styles'][row['style']]['count'] for row in room['emitters']}
            self.assertEqual((counts.get(0xD052), counts.get(0xD053)), (150, 12))


@unittest.skipUnless(HKD and Path(HKD, 'hollow_knight_Data').is_dir(), 'needs the install (HKD)')
class CrossingTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from scene import Scene
        from shops import Catalog
        from source import Source
        cls.source = Source(Path(HKD, 'hollow_knight_Data'))
        from hornet_crossing import FAST_SCENE
        cls.scene = Scene(cls.source, Catalog(cls.source).files[FAST_SCENE])

    def test_two_layers_have_their_own_clock_and_world_positions(self):
        from cook import Atlas
        from regions import append_room_bank
        from texture_dedup import deduplicate_room
        import struct
        atlas, frames, clips = Atlas(), [], []
        from hornet_crossing import fast_art
        first, path = fast_art(self.source, self.scene, atlas, frames, clips)
        self.assertEqual(first, 0)
        atlas.pack()
        self.assertFalse(atlas.pages)
        self.assertEqual([c['count'] for c in clips], [145, 30])
        self.assertEqual(frames[0]['sprite'], 'sharedassets147.assets:36')
        # Room frames hold local boxes (hk-format bounds them to 16 units);
        # the world position rides in the path, one entry per frame.
        self.assertEqual(len(path), len(frames))
        for frame in frames:
            self.assertLessEqual(max(abs(v) for v in frame['box']), 16)
        self.assertAlmostEqual(frames[0]['box'][0] + path[0][0], 72.84593, places=3)
        self.assertEqual(frames[30-6]['sprite'], 'sharedassets147.assets:53')
        self.assertEqual(frames[82-6]['sprite'], 'sharedassets147.assets:41')
        self.assertLess(frames[144]['box'][2] + path[144][0], 0)
        self.assertEqual(frames[145]['sprite'], 'sharedassets147.assets:55')
        self.assertEqual(frames[-1]['sprite'], 'sharedassets147.assets:63')
        # The same first clip must survive remapping in the room format.
        base = b'HKROOM02' + struct.pack('<8I', 0, 0, 0, 0, 0, 0, 0, 0)
        raw, _ = append_room_bank(base, atlas, frames, clips, 0, 'crossing')
        packed, _ = deduplicate_room(bytes(raw))
        nt = struct.unpack_from('<I', packed, 12)[0]
        offset = 40 + nt * 16 + 20 * len(frames)
        self.assertEqual(struct.unpack_from('<8I', packed, offset), (0, 145, 60*ONE, 2, 145, 30, 60*ONE, 2))

    def test_one_shot_uses_both_gates_and_refuses_stale_views(self):
        from scene_triggers import hornet_crossing, GATE_FIELD
        row = dict(hornet_crossing_clip=43, hornet_crossing_path=[(72.5, 19.25)])
        trigger = hornet_crossing(self.scene, [row, row])
        self.assertEqual(trigger['path'], [[72.5, 19.25]])
        self.assertTrue(trigger['persistent'])
        self.assertEqual(trigger['gate'], (GATE_FIELD, 41))
        self.assertEqual(trigger['a'], 43)
        self.assertEqual([round(x, 2) for x in trigger['bounds']], [64.61, 9.06, 85.92, 26.26])
        for stale in ({}, dict(hornet_crossing_clip=42), dict(hornet_crossing_clip=43),
                      dict(hornet_crossing_clip=43, hornet_crossing_path=[(72.5, 19.5)])):
            with self.assertRaisesRegex(ValueError, 'recook'):
                hornet_crossing(self.scene, [row, stale])


@unittest.skipUnless(HKD and Path(HKD, 'hollow_knight_Data').is_dir(), 'needs the install (HKD)')
class InstallTests(unittest.TestCase):
    """The recognizer against the install: all three admitted, and a changed number refused."""

    @classmethod
    def setUpClass(cls):
        from scene import Scene
        from shops import Catalog
        from source import Source
        cls.source = Source(Path(HKD, 'hollow_knight_Data'))
        files = Catalog(cls.source).files
        cls.scenes = {name: Scene(cls.source, files[name]) for name in ('Fungus1_02', 'Fungus1_10', 'Fungus1_30')}

    def test_each_scene_admits_its_one_sighting(self):
        for (name, sc), variant in zip(self.scenes.items(), he.SIGHTINGS):
            found = he.sources(sc)
            self.assertEqual(len(found), 1, name)
            self.assertTrue(found[0]['movement_supported'], found[0].get('movement_error'))
            self.assertEqual(found[0]['movement_control']['sighting'], variant)

    def test_gp1_evade_emits_the_installed_grass_for_six_ticks(self):
        from actors import _component_records
        sc = self.scenes['Fungus1_02']
        parent = next(g for g, obj in sc.gos.items() if obj['m_Name'] == he.VARIANTS['Gp1']['name'])
        children = sc.transforms[sc.go_transform[parent]]['m_Children']
        ids = [sc.transforms[c['m_PathID']]['m_GameObject']['m_PathID'] for c in children]
        grass = next(g for g in ids if sc.gos[g]['m_Name'] == 'Grass')
        parts = {k: d for _, k, d in _component_records(sc, grass)}
        ps = parts['ParticleSystem']
        self.assertFalse(ps['playOnAwake'] or ps['looping'])
        rate = ps['EmissionModule']['rateOverTime']['scalar']
        self.assertEqual(rate, 600)
        self.assertAlmostEqual(ps['lengthInSec'] * 60, 6, places=4)
        clamp = ps['ClampVelocityModule']
        self.assertTrue(clamp['enabled'] and clamp['separateAxis'])
        for name in ('x', 'y', 'z', 'drag'):
            self.assertEqual((clamp[name]['minMaxState'], clamp[name]['scalar']), (0, 0.0))
        self.assertAlmostEqual(clamp['dampen'], 0.09)
        mat = self.source.ref(sc.file, parts['ParticleSystemRenderer']['m_Materials'][0])
        textures = dict(self.source.read(mat)['m_SavedProperties']['m_TexEnvs'])
        image = self.source.ref(mat.assets_file, textures['_MainTex']['m_Texture'])
        self.assertEqual(self.source.sid(image), 'resources.assets:237')

    def test_a_retuned_number_is_refused(self):
        sc = self.scenes['Fungus1_10']
        actor = he.sources(sc)[0]
        fsm = next(tree['fsm'] for sid, (typ, tree) in sc.objects.items()
                   if typ == 'PlayMakerFSM' and tree['fsm']['name'] == he.FSM_NAME)
        original = he.VARIANTS['Gp2']['gate']
        he.VARIANTS['Gp2']['gate'] = 5
        try:
            with self.assertRaisesRegex(ValueError, 'gate'):
                he._sequence(sc.source, sc, fsm, 'Gp2')
        finally:
            he.VARIANTS['Gp2']['gate'] = original
        self.assertTrue(actor['movement_supported'])


if __name__ == '__main__':
    unittest.main()
