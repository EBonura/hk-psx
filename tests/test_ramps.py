"""Alpha-ramp sheets (host/ramps.py): which sprites are ramps, how few bands
fit them, and the band quads the cooker writes.

The water_fog profile below is the shape measured from the original (a soft
rise over about half the height, an opaque band, a short fall), not its rows.
"""
import math
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))

from PIL import Image

import ramps


def sheet(profile, width=41, colour=(255, 255, 255)):
    image = Image.new('RGBA', (width, len(profile)))
    image.putdata([(*colour, a) for a in profile for _ in range(width)])
    return image


def fog_profile(h=214):
    out = []
    for y in range(h):
        t = y / (h - 1)
        if t < 0.6:
            a = 255 * (0.5 - 0.5 * math.cos(math.pi * t / 0.6))
        elif t < 0.88:
            a = 255
        else:
            a = 255 * (1 - (t - 0.88) / 0.12) ** 1.5
        out.append(round(a))
    return out


class RampTest(unittest.TestCase):
    def test_a_white_vertical_ramp_is_a_ramp_and_fits_within_the_target(self):
        rows = ramps.row_alphas(sheet(fog_profile()))
        self.assertIsNotNone(rows)
        knots, error = ramps.fit(rows)
        self.assertLessEqual(len(knots) - 1, ramps.MAX_BANDS)
        self.assertLessEqual(error, 14)
        self.assertEqual(knots[0][0], 0.0)
        self.assertEqual(knots[-1][0], 1.0)
        self.assertTrue(all(t0 < t1 for (t0, _), (t1, _) in zip(knots, knots[1:])))

    def test_other_sprites_are_not_ramps(self):
        # Coloured texels: the tint would not be the colour.
        self.assertIsNone(ramps.row_alphas(sheet(fog_profile(), colour=(200, 255, 255))))
        # Alpha that changes across x.
        image = sheet(fog_profile())
        image.putpixel((0, 100), (255, 255, 255, 0))
        self.assertIsNone(ramps.row_alphas(image))
        # Opaque or empty all the way: nothing soft to draw.
        self.assertIsNone(ramps.row_alphas(sheet([255] * 64)))
        self.assertIsNone(ramps.row_alphas(sheet([0] * 32 + [255] * 32)))

    def test_bands_cover_the_sheet_in_order_and_skip_invisible_ones(self):
        points = [[0, 10, 5], [8, 10, 5], [0, 2, 5], [8, 2, 5]]
        knots = [(0.0, 0), (0.25, 0), (0.5, 200), (1.0, 255)]
        out = ramps.bands(points, knots)
        self.assertEqual([(a0, a1) for _, a0, a1 in out], [(0, 200), (200, 255)])
        first, last = out[0][0], out[-1][0]
        self.assertEqual(first[0], [0, 8.0, 5])
        self.assertEqual(first[1], [8, 8.0, 5])
        self.assertEqual(last[2], [0, 2.0, 5])
        self.assertEqual(last[3], [8, 2.0, 5])
        self.assertTrue(ramps.axis_aligned(points))
        self.assertFalse(ramps.axis_aligned([[0, 10, 5], [8, 11, 5], [0, 2, 5], [8, 3, 5]]))


if __name__ == '__main__':
    unittest.main()
