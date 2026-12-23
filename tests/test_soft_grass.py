"""Dirtmouth's grass and Greenpath's vines join a region's grass records."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'host'))
import soft_grass


class StubScene:
    def __init__(self):
        self.objects, self.places = {5: ('GrassCut', {}), 6: ('GrassCut', {})}, {}

    def add(self, sid, kind, x, z=0.0, colliders=1):
        gid = sid * 10
        self.places[gid] = (x, 5.0, z)
        owner = {'m_GameObject': {'m_PathID': gid}, 'm_Enabled': 1}
        self.objects[sid] = (kind, dict(owner))
        self.objects[gid + 1] = ('SpriteRenderer', dict(owner))
        for k in range(colliders):
            self.objects[gid + 2 + k] = ('BoxCollider2D', dict(owner, m_IsTrigger=1, m_Size={'x': 2, 'y': 4},
                                                               m_Offset={'x': 0, 'y': 1}))

    def point(self, gid, x=0, y=0, z=0):
        px, py, pz = self.places[gid]
        return (px + x, py + y, pz + z)

    def active(self, gid):
        return True

    def sid(self, i):
        return f'level9:{i}'


class SoftGrassTests(unittest.TestCase):
    def report(self):
        return {'scenes': [{'scene_id': 0}],
                'regions': [{'scene_id': 0, 'chunk_id': 1, 'grass_bounds': [0, 0, 40, 20], 'grass': []},
                            {'scene_id': 0, 'chunk_id': 2, 'grass_bounds': [60, 0, 90, 20], 'grass': []}]}

    def test_tufts_and_near_vines_bind_their_own_draw_twice(self):
        sc = StubScene()
        sc.add(100, 'TownGrass', 10.0, z=9.0)
        sc.add(200, 'GrassSpriteBehaviour', 20.0, z=1.7)
        sc.add(400, 'TownGrass', 12.0, colliders=0)
        sc.add(300, 'GrassSpriteBehaviour', 30.0, z=2.0)
        report = self.report()
        bound = soft_grass.append(report, {0: sc}, {1: ['level9:7', 'level9:2001', 'level9:1001'], 2: []})
        self.assertEqual(bound, 2)
        near, far = report['regions']
        self.assertEqual([(g['source'], g['state_index'], g['off_draw'], g['on_draw'], g['bounds']) for g in near['grass']],
                         [('level9:100', 2, 2, 2, [9.0, 4.0, 11.0, 8.0]), ('level9:200', 3, 1, 1, [19.0, 4.0, 21.0, 8.0])])
        self.assertEqual(far['grass'], [])
        self.assertEqual(report['scenes'][0]['grass_state_count'], 4)

    def test_an_unknown_shape_fails_the_cook(self):
        sc = StubScene()
        sc.add(100, 'TownGrass', 10.0, colliders=2)
        with self.assertRaisesRegex(ValueError, 'unsupported TownGrass'):
            soft_grass.sources(sc)


if __name__ == '__main__':
    unittest.main()
