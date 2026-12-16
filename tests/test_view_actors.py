"""Actors draw in whatever view the camera shows; NPCs need the drawn view.

The renderer draws the view whose cooked camera range holds the camera, which
can be a neighbour of the Knight's (game/src/disc.rs camera_view). Enemies need
nothing for that: the guest seats a scene's actors from the Knight's view into
one scene-wide pool and draws every seated actor the screen shows, which is
only right if every view of a scene lists all of its supported actors. An NPC
is cooked into each view the Knight can talk to it from, with its clips in that
view's room, so the frame draws the drawn view's NPC from the drawn view's room
(frame.rs) and skips a second copy of the same source from another view.
"""
import json, re, unittest
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REGIONS = ROOT / 'data/regions.json'


@unittest.skipUnless(REGIONS.is_file(), 'run a cook first')
class ViewActorTests(unittest.TestCase):
    def setUp(self):
        self.regions = json.loads(REGIONS.read_text())['regions']

    def test_every_view_of_a_scene_lists_all_its_supported_actors(self):
        # Except the actors of a compact art bank (host/actor_banks.json), which are listed in the views that carry it.
        import sys
        sys.path.insert(0, str(ROOT / 'host'))
        import actor_bank
        banked = {name: set(e['actors']) for name, e in actor_bank.scenes().items()}
        by_scene = defaultdict(list)
        for g in self.regions:
            mine = banked.get(g['scene_name'], set())
            by_scene[g['scene_name']].append(
                (g['chunk_id'], frozenset(a['source'] for a in g['actors']
                                          if a['movement_supported'] and a['name'] not in mine and a['source'] not in mine)))
        for scene, views in by_scene.items():
            everyone = frozenset().union(*(s for _, s in views))
            for chunk, sources in views:
                with self.subTest(scene=scene, view=chunk):
                    self.assertEqual(sources, everyone)

    def test_a_bank_actor_is_listed_in_exactly_the_views_that_carry_its_bank(self):
        import sys
        sys.path.insert(0, str(ROOT / 'host'))
        import actor_bank
        for scene, entry in actor_bank.scenes().items():
            mine = set(entry['actors'])
            for g in (g for g in self.regions if g['scene_name'] == scene):
                with self.subTest(scene=scene, view=g['chunk_id']):
                    listed = {a['source'] for a in g['actors'] if a['movement_supported'] and (a['name'] in mine or a['source'] in mine)}
                    carries = bool(g.get('actor_art_bank_carriers'))
                    self.assertEqual(bool(listed), carries)
                    if carries:
                        self.assertEqual(len(listed), len(mine))

    def test_each_npc_lives_in_exactly_the_views_the_knight_can_talk_to_it_from(self):
        # The guest locates the Knight in the view whose activation bounds hold his origin (disc.rs `locate`) and
        # answers UP only for that view's NPC (frame.rs `interact`, the body box against the cooked trigger). So a talk
        # trigger must be in every view from which his body reaches it, and in no other: a missing view loses the
        # prompt over part of the trigger, an extra one costs that view's room the clips for nothing. A drawn-only NPC
        # (no trigger) is in the one view it stands in.
        params = (ROOT / 'data/params.rs').read_text().split('};', 1)[0]
        half, bottom, top = (int(re.search(r'\b' + k + r':\s*(-?\d+)', params)[1]) / 65536
                             for k in ('half_width', 'bottom', 'top'))
        # An NPC whose view is taken (host/npc_sources.py HOME) rides in the one view holding his home point instead;
        # the guest answers UP for every NPC of the scene (main.rs `scene_npcs`).
        import sys
        sys.path.insert(0, str(ROOT / 'host'))
        from npc_sources import HOME
        seen = defaultdict(list)
        names = {}
        for g in self.regions:
            for n in g.get('npcs', []):
                seen[n['source']].append((g['chunk_id'], n))
                names[n['source']] = (g['scene_name'], n['name'])
        self.assertTrue(seen)
        for source, copies in seen.items():
            with self.subTest(npc=source):
                n = copies[0][1]
                self.assertEqual(len({c['scene_id'] for _, c in copies}), 1)
                # One record however many views carry it: the guest's source_id dedup draws one of them.
                for _, c in copies:
                    self.assertEqual((c['game_object'], c['position'], c['bounds']),
                                     (n['game_object'], n['position'], n['bounds']))
                b = n['bounds']
                reach = []
                for g in self.regions:
                    if g['scene_id'] != n['scene_id']:
                        continue
                    a = g['activation_bounds']
                    home = HOME.get(names[source])
                    if home is not None:
                        ok = a[0] <= home[0] < a[2] and a[1] <= home[1] < a[3]
                    elif n.get('drawn_only'):
                        ok = a[0] <= b[0] <= a[2] and a[1] <= b[1] <= a[3]
                    else:
                        ok = (b[0] <= a[2] + half and b[2] >= a[0] - half
                              and b[1] <= a[3] + top and b[3] >= a[1] + bottom)
                    if ok:
                        reach.append(g['chunk_id'])
                self.assertEqual(sorted(chunk for chunk, _ in copies), reach)
                if n.get('drawn_only') or names[source] in HOME:
                    self.assertEqual(len(copies), 1)

    def test_a_view_holds_at_most_one_npc(self):
        # main.rs reads one NPC record per view and the guest keeps one animation-cache slot for it.
        for g in self.regions:
            with self.subTest(view=g['chunk_id']):
                self.assertLessEqual(len(g.get('npcs', [])), 1)


if __name__ == '__main__':
    unittest.main()
