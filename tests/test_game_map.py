"""The quick map's generated tables against the VRAM layout and the scene list."""
import json, re, unittest
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
import sys
sys.path.insert(0, str(ROOT / 'host'))
import rustsrc


def residency():
    text = rustsrc.source(ROOT / 'shared/hk-cache/src/residency.rs')
    return re.search(r'pub const MAP_PAGE:\(usize,usize,usize,usize\)=\(384\+\(18%10\)\*64,\(18/10\)\*256,64,256\);', text)


class GameMapLayout(unittest.TestCase):
    def test_cook_constants_match_the_vram_reservation(self):
        import game_map
        self.assertIsNotNone(residency(), 'residency.rs MAP_PAGE is no longer page 18')
        self.assertEqual(game_map.PAGE_XY, (384 + (18 % 10) * 64, (18 // 10) * 256))
        # The palettes sit in the page's own last row, inside its reservation.
        self.assertEqual(game_map.CLUT_XY[:4], [(896 + 16 * i, 511) for i in range(4)])
        # The second page is static page 17, its palette in its own last row (residency.rs MAP_PAGE_2).
        self.assertIsNotNone(re.search(r'pub const MAP_PAGE_2:\(usize,usize,usize,usize\)=\(384\+\(17%10\)\*64,\(17/10\)\*256,64,256\);',
                                       rustsrc.source(ROOT / 'shared/hk-cache/src/residency.rs')))
        self.assertEqual(game_map.PAGE_XY_2, (384 + 7 * 64, 256))
        self.assertEqual(game_map.CLUT_XY[4], (832, 511))

    @unittest.skipUnless((ROOT / '.hkpsx/packed-scenes.json').is_file(), 'needs the packed scene report')
    def test_only_the_arena_shares_the_map_page(self):
        """Page 18 is the map's except in a scene that needs all nineteen
        pages; the guest reads the map back after one. That is one scene today,
        the False Knight's arena, and a second would be worth knowing about."""
        packed = json.loads((ROOT / '.hkpsx/packed-scenes.json').read_text())
        full = [s['scene_id'] for s in packed['scenes'] if s['pages'] >= 19]
        self.assertLessEqual(len(full), 1, f'scenes {full} all overwrite the map page')

    @unittest.skipUnless((ROOT / 'data/game_map.rs').is_file(), 'needs host/game_map.py output')
    def test_cocoon_pin_uses_source_scene_even_inside_the_mound(self):
        text = (ROOT / 'data/game_map.rs').read_text()
        names = {s['scene_id']: s['scene_name']
                 for s in json.loads((ROOT / 'data/regions.json').read_text())['scenes']}
        rooms = [names.get(int(sid)) for sid in re.findall(r'MapRoom\{scene:(\d+),', text)]
        # Source scene, map anchor. The Mound has no SpriteRenderer of its own.
        expected = {'Tutorial_01': 'Tutorial_01', 'Crossroads_ShamanTemple': 'Crossroads_06',
                    'Fungus1_32': 'Fungus1_32'}
        pins = re.findall(r'MapPin\{room:(\d+),x:-?\d+,y:-?\d+,sprite:(\d+),field:91,specific:(\d+),completed:255\}', text)
        self.assertCountEqual([(names[int(scene)], rooms[int(room)]) for room, _, scene in pins],
                              [(scene, anchor) for scene, anchor in expected.items() if scene in names.values()])
        if not pins:
            return
        # All three share one icon, with actual visible texels in the 4bpp page.
        icons = next(line for line in text.splitlines() if line.startswith('pub static MAP_PIN_SPRITES:'))
        self.assertEqual(len({sprite for _, sprite, _ in pins}), 1)
        rects = re.findall(r'MapTex\{u:(\d+),v:(\d+),w:(\d+),h:(\d+)\}', icons)
        u, v, w, h = map(int, rects[int(pins[0][1])])
        data = (ROOT / 'data/game-map.bin').read_bytes()
        indices = {(data[y * 128 + x // 2] >> (4 * (x % 2))) & 15
                   for y in range(v, v + h) for x in range(u, u + w)}
        self.assertIn(0, indices)
        self.assertGreater(len(indices - {0}), 1)

    @unittest.skipUnless((ROOT / 'data/game_map.rs').is_file(), 'needs host/game_map.py output')
    def test_generated_tables_are_consistent(self):
        text = (ROOT / 'data/game_map.rs').read_text()
        rows = int(re.search(r'pub const MAP_ROWS:u16=(\d+);', text).group(1))
        self.assertLess(rows, 256)
        blob = (ROOT / 'data/game-map.bin').read_bytes()
        self.assertEqual(len(blob), 128 * (rows + 1))
        for u, v, w, h in re.findall(r'MapTex\{u:(\d+),v:(\d+),w:(\d+),h:(\d+)\}', text):
            self.assertLessEqual(int(u) + int(w), 256)
            self.assertLessEqual(int(v) + int(h), rows)
        regions = json.loads((ROOT / 'data/regions.json').read_text())
        count = max(s['scene_id'] for s in regions['scenes']) + 1
        self.assertIn(f'pub static SCENE_MAP:[SceneMap;{count}]', text)
        # Cornifer's room and the Town are charted; the False Knight's arena is too.
        names = {s['scene_id']: s['scene_name'] for s in regions['scenes']}
        charted = {names[int(sid)] for sid, flag in re.findall(r'MapRoom\{scene:(\d+),area:\d+,charted:(true)', text)}
        self.assertTrue({'Town', 'Tutorial_01', 'Crossroads_33', 'Crossroads_10'} <= charted)
        # Each area names the PlayerData field that owns it (Dirtmouth's is a new-save default).
        self.assertEqual(re.findall(r'MapArea\{name:"[^"]*",owner:(\d+),page:(\d),', text),
                         [('255', '0'), ('17', '0'), ('79', '1')])
        self.assertTrue({'Fungus1_01', 'Fungus1_06', 'Fungus1_31', 'Fungus1_21'} <= charted)
        rows_2 = int(re.search(r'pub const MAP_ROWS_2:u16=(\d+);', text).group(1))
        self.assertEqual(len((ROOT / 'data/game-map-2.bin').read_bytes()), 128 * rows_2 + 32)
        # Every admitted scene so far joins scenesVisited as it loads (no manualMapTrigger, no zone 21 or 50).
        words = [int(w) for w in re.search(r'MAP_AUTO_VISIT:\[u32;\d+\]=\[([0-9,]*)\]', text).group(1).split(',')]
        self.assertEqual(sum(bin(w).count('1') for w in words), len(regions['scenes']))


if __name__ == '__main__':
    unittest.main()
