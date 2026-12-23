"""Page 18 has two owners. Both must carry the same mask cells and palette."""
import hashlib
import json
import struct
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))
import mask_art as masks


class MaskTests(unittest.TestCase):
    def test_transparent_texels_are_still_owned(self):
        entry = {'sections': {'textures': {'offset': 0}}, 'textures': 1}
        empty = bytes(32768)
        # The final row of a transparent scene sprite intersects the mask strip.
        raw = struct.pack('<5H', 18, 159, 222, 1, 2)
        with self.assertRaisesRegex(ValueError, 'samples'):
            masks.scene_copy(empty, raw, entry, 18, empty)
        raw = struct.pack('<5H', 18, 160, 222, 1, 2)
        self.assertEqual(masks.scene_copy(empty, raw, entry, 18, empty), empty)

    @unittest.skipUnless((ROOT / 'data/white_masks.rs').is_file(), 'needs host/game_map.py')
    def test_all_poses_and_palette_survive_scene_replacement(self):
        report = json.loads((ROOT / '.hkpsx/game-map.json').read_text())['white_masks']
        self.assertEqual(report['fps'], 20)
        self.assertEqual([ids for _,ids in report['clips']], [[14,15,17,16,18,13],[3,6,2,4,1,5]])
        page = (ROOT / 'data/game-map.bin').read_bytes()
        mirror = masks.scene_copy(bytes(32768), b'', {'textures': 0}, 18, page)
        def strip(b):
            return b''.join(b[y*128:y*128+80] for y in range(223,255))
        self.assertEqual(strip(page), strip(mirror))
        self.assertEqual(hashlib.sha256(strip(mirror)).hexdigest(), report['sha256'])
        clut = struct.unpack_from('<16H', mirror, 254*128)
        self.assertEqual(clut[0], 0)
        seen = set()
        for u,v,w,h,dx,dy in report['cells']:
            self.assertTrue(0 <= u < u+w <= 160 and 223 <= v < v+h <= 255)
            colors = tuple(clut[(mirror[y*128+x//2] >> ((x%2)*4)) & 15]
                           for y in range(v,v+h) for x in range(u,u+w))
            self.assertIn(0, colors)
            self.assertTrue(any(colors))
            seen.add(colors)
        self.assertEqual(len(seen), 12)


if __name__ == '__main__':
    unittest.main()
