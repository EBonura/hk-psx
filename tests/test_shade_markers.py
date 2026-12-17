"""Check exceptional Shade marker records against the installed Windows game."""
import os
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'host'), str(ROOT / 'tools')]
HKD = os.environ.get('HKD')


@unittest.skipUnless(HKD and Path(HKD, 'hollow_knight_Data').is_dir(), 'needs the install (HKD)')
class MarkerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from shops import Catalog
        from source import Source
        cls.source = Source(Path(HKD, 'hollow_knight_Data'))
        cls.files = Catalog(cls.source).files

    def markers(self, name):
        from regions import shade_markers
        from scene import Scene
        return shade_markers(Scene(self.source, self.files[name]))

    def test_cloak_gate(self):
        rows = self.markers('Fungus1_04')
        self.assertEqual([(m['source'], m['requires_dash']) for m in rows],
                         [('level132:1222', True), ('level132:1328', False)])

    def test_shaman_offset_in_tail(self):
        from world_metadata import shade_records
        rows = self.markers('Crossroads_ShamanTemple')
        header, tail = shade_records(rows)
        self.assertEqual(rows[header[2] - 1]['source'], 'level76:788')
        self.assertEqual(len(tail), 10)
        self.assertEqual(tail[-1], (4 << 16, 10 << 16))

    def test_init_faces_hero_once_and_lake_overrides_it(self):
        import shade
        from focus import action_fields
        resources = self.source.file('resources.assets')
        fsm = self.source.read(resources.objects[shade.SHADE_FSM])['fsm']
        for name in ('Init', 'Fly', 'Position', 'Fireball Pos'):
            data = shade._state_actions(fsm, name)['actionData']
            i, = (i for i, action in enumerate(data['actionNames'])
                  if action.endswith('.FaceObject') and data['actionEnabled'][i])
            values = action_fields(data, i, objects=True)
            fields = ['objectA', 'objectB', 'spriteFacesRight', 'everyFrame', 'playNewAnimation']
            self.assertEqual([shade._scalar(values[k]) for k in fields],
                             ['Self', 'Hero', False, name != 'Init', name != 'Init'])
        lake, = shade._fields(fsm, 'Lake', 'SetScale')
        self.assertEqual(shade._scalar(lake['x']), 1.)

    def test_lake_trigger_matches_the_installed_prefab(self):
        import re
        import shade
        resources = self.source.file('resources.assets')
        fsm = self.source.read(resources.objects[shade.SHADE_FSM])['fsm']
        bounds = shade.lake_alert(self.source, resources, fsm)
        guest = (ROOT / 'game/src/shade.rs').read_text()
        match = re.search(r'const LAKE_BOX: .*? = \[([^\]]+)\]', guest)
        self.assertEqual(bounds, [int(v) for v in match[1].split(',')])

    def test_slash_polygon_matches_the_installed_prefab(self):
        import ast
        import re
        import shade
        resources = self.source.file('resources.assets')
        gid, transform = shade._child(self.source, resources, shade.SHADE, 'Slash')
        obj, components = shade._components(self.source, resources, gid)
        self.assertFalse(obj['m_IsActive'])
        shape = self.source.read(shade._one(components, 'PolygonCollider2D'))
        self.assertTrue(shape['m_IsTrigger'])
        self.assertEqual(shape['m_Offset'], {'x': 0., 'y': 0.})
        self.assertEqual(transform['m_LocalRotation'], {'x': 0., 'y': 0., 'z': 0., 'w': 1.})
        shade._check_parry(self.source, components)
        path, = shape['m_Points']['m_Paths']
        expected = [[shade.q16(transform['m_LocalPosition'][axis] +
                               p[axis] * transform['m_LocalScale'][axis])
                     for axis in 'xy'] for p in path]
        guest = (ROOT / 'game/src/shade.rs').read_text()
        match = re.search(r'const SLASH_POINTS: .*? = (\[.*?\]);', guest, re.S)
        self.assertEqual(ast.literal_eval(match[1]), expected)
        cooked = (ROOT / 'data/shade.rs').read_text()
        bounds = re.search(r'const SLASH_BOUNDS:.*?=(\[.*?\]);', cooked)
        self.assertEqual(ast.literal_eval(bounds[1]),
                         [f(coords) for f in (min, max) for coords in zip(*expected)])

    def test_slash_effect_follows_the_body_until_cooldown(self):
        import shade
        resources = self.source.file('resources.assets')
        fsm = self.source.read(resources.objects[shade.SHADE_FSM])['fsm']
        gid, transform = shade._child(self.source, resources, shade.SHADE, 'Slash')
        self.assertAlmostEqual(transform['m_LocalPosition']['z'], .001)
        self.assertEqual(shade.q16(transform['m_LocalScale']['x']), 83233)
        self.assertEqual([shade.q16(transform['m_LocalPosition'][axis]) for axis in 'xy'], [-3187, -767])

        def child_action(state, action, field):
            row, = shade._fields(fsm, state, action)
            self.assertEqual(row['gameObject']['gameObject']['value']['m_PathID'], gid)
            return shade._scalar(row[field])

        self.assertTrue(child_action('Slash', 'ActivateGameObject', 'activate'))
        self.assertEqual(child_action('Slash', 'Tk2dPlayAnimation', 'clipName'), 'Slash Effect')
        self.assertEqual(child_action('Slash', 'Tk2dPlayFrame', 'frame'), 0)
        self.assertFalse(child_action('Slash Box', 'SetPolygonCollider', 'active'))
        self.assertFalse(shade._fields(fsm, 'Slash Box', 'ActivateGameObject'))
        self.assertFalse(child_action('Slash CD', 'ActivateGameObject', 'activate'))
        clips = shade.audit(self.source)[0]
        for name, ids in [('Slash', [33, 30]), ('Slash Effect', [72, 73])]:
            self.assertEqual((clips[name]['fps'], clips[name]['wrapMode']), (24., 2))
            self.assertEqual([f['spriteId'] for f in clips[name]['frames']], ids)

    def test_lake(self):
        rows = self.markers('Fungus1_26')
        self.assertEqual([(m['source'], m['special']) for m in rows], [('level154:771', 1)])

    def test_kings_pass(self):
        rows = self.markers('Tutorial_01')
        self.assertEqual(len(rows), 10)
        self.assertAlmostEqual(rows[0]['position'][0], 143.55, places=4)
        self.assertAlmostEqual(rows[0]['position'][1], 14.01, places=4)
