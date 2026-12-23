"""Every scene with a Toll Machine is listed in quality.TOLL_ART, so its regions are cooked with the machines' art; and
the two gates host/world_links.py reads without a Switch Control (Crossroads_03's toll switch and Toll Gates, the
Ancestral Mound's Bone Gate) come out of the source the way the original runs them."""
import json, os, subprocess, sys, tempfile, unittest
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))


class TollArtTests(unittest.TestCase):
    @unittest.skipUnless((ROOT / 'data/regions.json').is_file(), 'needs the cooked region report')
    def test_scenes_with_a_toll_machine_are_listed(self):
        from quality import TOLL_ART
        report = json.loads((ROOT / 'data/regions.json').read_text())
        scenes = {link['scene_name'] for link in report['links'] if link.get('family') == 'Toll Machine'}
        self.assertEqual(scenes - TOLL_ART, set(), 'add the scene to host/quality.py TOLL_ART so its regions recook')
        self.assertEqual(TOLL_ART - scenes, set(), 'a listed scene has no Toll Machine record')

    def test_a_listed_scene_marks_its_region_specs(self):
        from regions import region_spec
        from quality import TOLL_ART
        scene = {'scene_id': 1, 'scene_name': next(iter(TOLL_ART)), 'file': 'x', 'camera_global_bounds': [0, 0, 100, 100]}
        self.assertTrue(region_spec(scene, [0, 0, 10, 10]).get('toll_art'))
        other = dict(scene, scene_name='Tutorial_01')
        self.assertNotIn('toll_art', region_spec(other, [0, 0, 10, 10]))

    def test_world_links_is_a_region_input(self):
        # cook.py imports world_links.py for tk2d_art and scripted_gate_gids, so a change to it recooks every region
        # whose cook loaded it (regions.region_code_modules), Crossroads_03 and the Mound among them, unless it sat
        # below the postpass divider of host/cook_inputs.txt.
        from regions import postpass_only_inputs
        self.assertNotIn('host/world_links.py', postpass_only_inputs())


class GateRecordTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from source import Source
        from scene import Scene
        cls.source = source = Source()
        cls.c03 = Scene(source, 'level39')
        cls.mound = Scene(source, 'level76')

    def test_the_toll_switch_opens_both_toll_gates(self):
        import world_links as W
        sc = self.c03
        found = [(i, t['fsm']) for i, (k, t) in sorted(sc.objects.items())
                 if k == 'PlayMakerFSM' and t['fsm']['name'] == 'toll switch']
        self.assertEqual(len(found), 1)
        index, fsm = found[0]
        refusals = []
        record = W.switch_record(sc, index, fsm, refusals)
        self.assertEqual(refusals, [])
        self.assertEqual(record['name'], 'Toll Gate Switch')
        # `Hit` waits 1 s before `Open` sends OPEN; the gates open on it with no wait of their own.
        self.assertEqual(record['hit_delay_ticks'], 60)
        self.assertEqual(sorted(g['name'] for g in record['gates']), ['Toll Gate', 'Toll Gate 1'])
        self.assertEqual(sorted(c for g in record['gates'] for c in g['collider_sources']),
                         ['level39:3134', 'level39:3148'])
        self.assertEqual([g['delay_ticks'] for g in record['gates']], [0, 0])
        self.assertEqual(record['persistence'], [{'dont_save': False, 'semi_persistent': False}])
        # Its `Activate` destroys the gates on a reload: that is the reload proof, there is no event.
        targets = W.open_targets(fsm, sc)
        self.assertEqual(len(targets), 2)
        for live, reload in targets.values():
            self.assertEqual(live, {'OPEN'})
            self.assertEqual(reload, {W.DESTROYED_ON_RELOAD})
        art = W.tk2d_art(sc)
        self.assertEqual(art, ['level39:4583', 'level39:4587', 'level39:4594'])
        import cook
        for sprite in art:
            draws = cook.switch_draws(self.source, sc, sprite, cook.Atlas(), {}, {}, cook.SCENERY_TEXEL_CAP, None)
            idle = cook.tk2d_wall_draw(self.source, sc, {'renderer_source': sprite}, cook.Atlas(), {}, {},
                                       cook.SCENERY_TEXEL_CAP)
            self.assertEqual(draws, [idle])

    def test_the_bone_gate_is_opened_by_the_killed_blocker_shaman(self):
        import world_links as W
        import shaman
        self.assertEqual(shaman._check_killed(self.mound, shaman._gid(self.mound, shaman.KILLED)), 1.0)
        records = W.scripted_gate_records(self.mound)
        self.assertEqual(len(records), 1)
        record = records[0]
        self.assertEqual(record['opener']['name'], 'Shaman Killed Blocker')
        self.assertEqual((record['opener']['fsm'], record['opener']['state']), ('Conversation Control', 'Open gate'))
        gate = record['gates'][0]
        self.assertEqual(gate['collider_sources'], ['level76:9288'])
        # `Open Audio` waits 0.7 s and `Open Anim` waits out `Bone Gate Open` (4 frames at 12 fps).
        self.assertEqual(gate['delay_ticks'], 62)
        self.assertEqual(record['hit_delay_ticks'], 0)
        self.assertFalse(W.SCRIPTED_GATES_ADMITTED)
        self.assertEqual(W.scripted_gate_gids(self.mound), {2144})
        self.assertIn('level76:13919', W.tk2d_art(self.mound))
        # A bit the nail leaves alone, waiting the gate's own opening.
        report = {'links': [dict(record, scene_id=44, state_index=119)], 'link_observers': []}
        record['gates'][0]['scene_id'] = 44
        region = {'scene_id': 44, 'activation_bounds': [22, -5, 46, 11]}
        levers, bindings = W.bindings_for(report, region, ['level76:13919'], ['level76:9288'])
        self.assertEqual([(lever['toll'], lever['open_ticks']) for lever in levers], [(True, 62)])
        self.assertEqual([(b['off_draws'], b['edge_indices']) for b in bindings], [([0], [0])])

    def test_only_the_checked_mound_sender_can_open_the_slab(self):
        from unittest.mock import patch
        import world_links as W, shaman
        record, = W.scripted_gate_records(self.mound)
        record['opener']['game_object'] = 'level76:2144'
        with patch.object(W, 'scripted_gate_records', return_value=[record]):
            self.assertEqual(W.scripted_gate_gids(self.c03), set())
            with self.assertRaises(ValueError):
                W.scripted_gate_gids(self.mound)
            with self.assertRaises(ValueError):
                W.tk2d_art(self.mound)
        with self.assertRaises(ValueError):
            shaman.bone_gate({'links': []}, 44)

    def projected_mound(self):
        import world_links as W, shaman, world, cook
        report = json.loads((ROOT / 'data/regions.json').read_text())
        scene, = [s for s in report['scenes'] if s['scene_name'] == shaman.SCENE]
        sid = scene['scene_id']
        report['scenes'] = [scene]
        rows = report['regions'] = [r for r in report['regions'] if r['scene_id'] == sid]
        W.postpack_links(report, self.source, {sid: self.mound})
        link, = [l for l in report['links'] if l['family'] == W.BONE_GATE_FSM]
        polygon, = link['hit_polygons']
        draws = {}
        # Project just the original slab into an in-memory copy of the current layout.
        # No region files or gameplay state edits.
        for row in rows:
            row['edge_sources'] = ['level76:9288' for a, b in zip(polygon, polygon[1:] + polygon[:1])
                                   if cook.cooked_edge(a, b, row)[0] is not None]
            art = cook.switch_draws(self.source, self.mound, 'level76:13919', cook.Atlas(), {}, {},
                                    cook.SCENERY_TEXEL_CAP, (row['camera_x'], row['camera_y']))
            if art:
                self.assertEqual([d['sprite'] for d in art],
                                 [f'sharedassets9.assets:180:{i}' for i in (64, 60, 62, 61, 63)])
                self.assertEqual([round(d['points'][2][1], 2) for d in art], [6.53, 6.39, 7.51, 9.5, 10.42])
            draws[row['chunk_id']] = [d['source'] for d in art]
        world.postpack_remote_art(report, draws)
        self.assertEqual(shaman.check_gate_views(report, sid, self.source, self.mound),
                         (sid * 128 + link['state_index'], 62))
        return report, scene, link, [r for r in rows if draws[r['chunk_id']]]

    @unittest.skipUnless((ROOT / 'data/regions.json').is_file(), 'needs the cooked region layout')
    def test_every_projected_mound_view_has_the_same_gate_bit(self):
        import shaman
        report, scene, _, views = self.projected_mound()
        self.assertEqual(sorted(len(r['edge_sources']) for r in views), [0, 0, 4, 4])
        for key, bad in (('edge_indices', []), ('off_draws', []), ('off_draws', [0]), ('state_index', 128)):
            binding, = next(r['remote_art_bindings'] for r in views if r['edge_sources'])
            with self.subTest(key=key, value=bad), self.assertRaises(ValueError):
                old = binding[key]
                binding[key] = bad
                try:
                    shaman.check_gate_views(report, scene['scene_id'], self.source, self.mound)
                finally:
                    binding[key] = old

    @unittest.skipUnless(os.environ.get('HK_WORLD_TEST_BINARY'), 'provide the native world_runtime test executable')
    def test_bone_gate_receiver_after_the_earned_shaman_event(self):
        """Test-only metadata for the source slab. Never change admission or write a cooked output."""
        sys.path.insert(0, str(ROOT / 'tools'))
        from world_metadata import encode_scene
        _, scene, record, views = self.projected_mound()
        x, y, right, top = record['box']
        self.assertEqual(record['hit_polygons'], [[(x,y), (right,y), (right,top), (x,top)]])
        row, = [r for r in views if r['activation_bounds'][0] < x < r['activation_bounds'][2]
                and r['activation_bounds'][1] < y < r['activation_bounds'][3]]
        levers, bindings = row['levers'], row['remote_art_bindings']
        self.assertEqual([(b['off_draws'], b['edge_indices']) for b in bindings],
                         [([0, 1, 2, 3, 4], [0, 1, 2, 3])])
        fixture = {key: row[key] for key in ('chunk_id', 'scene_id', 'activation_bounds', 'camera_bounds')}
        fixture["statics"] = dict(packet_budget=0, particle_bank=-1, grass_impact=-1)
        fixture.update(draws=5, edges=4, levers=levers, breakables=[], remote_art_bindings=bindings)
        payload, _ = encode_scene(scene, [fixture])
        with tempfile.TemporaryDirectory(prefix='mound-gate-test-') as folder:
            bank = Path(folder) / 'receiver.hkwm'
            bank.write_bytes(payload)
            result = subprocess.run([os.environ['HK_WORLD_TEST_BINARY'], '--ignored', '--exact',
                                     'mound_combat::mound_elder_combat', '--nocapture'],
                                    env=dict(os.environ, HK_TEST_MOUND_GATE=str(bank)),
                                    capture_output=True, text=True, timeout=30)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn('Bone Gate receiver: opened at 62, persisted on reload', result.stderr)


if __name__ == '__main__':
    unittest.main()
