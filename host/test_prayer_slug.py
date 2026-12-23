"""Check post-victory placements without a room cook. HK_WORLD_IMPORT points to an existing Windows census."""
import gzip
import json
import os
from pathlib import Path
from types import SimpleNamespace
import unittest

import actors
import enemy_family
from scene import Scene

IMPORT = Path(os.environ.get('HK_WORLD_IMPORT', '.hkpsx/world-import')) / 'level49/components.json.gz'


class PrayerSlugs(unittest.TestCase):
    def test_both_names_share_a_post_victory_bank(self):
        row = enemy_family.row_for('Prayer Slug')
        self.assertIsNotNone(row)
        self.assertIs(enemy_family.row_for('Prayer Slug (1)'), row)
        self.assertEqual(row['after_flag'], 'falseKnightDefeated')
        self.assertEqual(row['body'], 'placement_box')
        self.assertEqual(row['expected_placements'], 2)

    @unittest.skipUnless(IMPORT.is_file(), 'requires level49 of the local Windows census')
    def test_exported_placements(self):
        with gzip.open(IMPORT) as stream:
            export = json.load(stream)
        self.assertEqual(export['scene']['scene_name'], 'Crossroads_10_boss_defeated')
        sc = Scene.__new__(Scene)
        sc.file = SimpleNamespace(name='level49')
        sc.objects = {int(o['source'].split(':')[1]): (o['type'], o['data']) for o in export['objects']}
        sc._index()
        sc.after = ((0, 'falseKnightDefeated'),)
        # The component census omits the external clip library. Stand in for its
        # names and cooked clip handles only. Both FSM digests come from the export.
        family = enemy_family.row_for('Prayer Slug')
        clips = family['clips'][1:] + [family['rest']]
        sc.source = SimpleNamespace(ref=lambda file, ref: ref,
                                    read=lambda _: {'clips': [{'name': name} for name in clips]})
        rows = []
        for gid in (19, 85):
            records = actors._component_records(sc, gid)
            by_type = {k: d for _, k, d in records}
            health = by_type['HealthManager']
            source = next(sc.sid(i) for i, k, _ in records if k == 'HealthManager')
            actor = dict(game_object=gid, source=source, position=sc.point(gid),
                         colliders=actors._colliders(sc, gid, records), health_manager=health, health=health['hp'],
                         tk2dSprite=by_type['tk2dSprite'], tk2dSpriteAnimator=by_type['tk2dSpriteAnimator'])
            control = enemy_family.recognize(sc, actor)
            self.assertTrue(control['admit_from_additive_scene'])
            self.assertEqual(control['rotation_q16'], 0)
            actor.update(movement_control=control, movement_supported=True,
                         **{k + '_clip': i for i, k in enumerate(control['art_bindings'])})
            rows.append(actor)
        specs, placed = actors.scene_actor_bank([dict(chunk_id=0, actors=rows)])
        self.assertEqual(len(specs), 2)
        self.assertIn('bounds:[-28601,-131807,51033,48975]', specs[0])
        self.assertIn('bounds:[-59860,-131807,56243,48975]', specs[1])
        self.assertEqual([p['initial_direction'] for _, p in placed.values()], [-1, 1])
        self.assertEqual([p['state_offset'] for _, p in placed.values()], [0, family['runtime']])
        # A moving mirrored actor cannot use an asymmetric trigger unless the guest
        # also flips it when the tree changes facing. Refuse such source drift.
        wake = sc.objects[216][1]['m_Offset']
        original = wake['x']
        wake['x'] = 1.0
        with self.assertRaisesRegex(ValueError, 'basis or trigger'):
            enemy_family.recognize(sc, rows[1])
        wake['x'] = original
        sc.after = ()
        with self.assertRaisesRegex(ValueError, 'alternative scene'):
            enemy_family.recognize(sc, rows[1])


if __name__ == '__main__':
    unittest.main()
