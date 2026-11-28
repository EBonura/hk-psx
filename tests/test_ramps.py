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
        knots = [(0.0, 0), (0.25, 0), (0.5, 250), (1.0, 255)]
        # 400 px tall: the rise from 0 to 250 over 100 px is split at every rule change.
        out = ramps.bands(points, knots, 400)
        self.assertEqual([(a0, a1) for _, a0, a1 in out], [(0, 64), (64, 128), (128, 160), (160, 240), (240, 250), (250, 255)])
        first, last = out[0][0], out[-1][0]
        self.assertEqual(first[0], [0, 8.0, 5])
        self.assertEqual(first[1], [8, 8.0, 5])
        self.assertEqual(last[2], [0, 2.0, 5])
        self.assertEqual(last[3], [8, 2.0, 5])
        # Consecutive bands share their edges.
        for (a, _, _), (b, _, _) in zip(out, out[1:]):
            self.assertEqual(a[2:], b[:2])
        self.assertTrue(ramps.axis_aligned(points))
        self.assertFalse(ramps.axis_aligned([[0, 10, 5], [8, 11, 5], [0, 2, 5], [8, 3, 5]]))

    def test_pieces_under_the_minimum_height_stay_merged(self):
        points = [[0, 10, 5], [8, 10, 5], [0, 2, 5], [8, 2, 5]]
        knots = [(0.0, 0), (0.9, 250), (1.0, 0)]
        # 20 px tall: the fall from 250 to 0 is 2 px, under MIN_BAND_PX, so it is one band.
        # On the 18 px rise 128 to 160 is 2.3 px, so it joins the next piece, and 240 to 250
        # (0.7 px) joins the one before it.
        out = ramps.bands(points, knots, 20)
        self.assertEqual([(a0, a1) for _, a0, a1 in out], [(0, 64), (64, 128), (128, 250), (250, 0)])

    def test_every_band_is_drawn_by_one_rule_within_its_packet_bound(self):
        cases = {(0, 64): ((0, 'net'), 2), (64, 128): ((0, 'average'), 1), (128, 160): ((1, 'net'), 3),
                 (160, 240): ((1, 'average'), 2), (240, 255): ('flat', 1), (255, 240): ('flat', 1), (3, 27): ((0, 'net'), 2)}
        for (a0, a1), (rule, packets) in cases.items():
            self.assertEqual(ramps.band_rule(a0, a1), rule, (a0, a1))
            self.assertEqual(ramps.band_packets(a0, a1), packets, (a0, a1))
        self.assertEqual(max(ramps.band_packets(a, b) for a in range(256) for b in range(256)), 3)
        # The rule is the same for a band and its sheet's mirror image.
        self.assertEqual(ramps.band_rule(160, 240), ramps.band_rule(240, 160))

    def test_the_water_fog_profile_costs_few_bands(self):
        rows = ramps.row_alphas(sheet(fog_profile()))
        knots, _ = ramps.fit(rows)
        points = [[0, 10, 5], [8, 10, 5], [0, 2, 5], [8, 2, 5]]
        out = ramps.bands(points, knots, 60)
        self.assertLessEqual(len(out), 14)
        self.assertLessEqual(sum(ramps.band_packets(a0, a1) for _, a0, a1 in out), 26)


if __name__ == '__main__':
    unittest.main()
