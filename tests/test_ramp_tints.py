"""Ramp tint slots (host/scene_grading.py ramp_table, ramp_slot_bytes): each
ramp band keeps its own sheet's tint, and a scene with at most one tint per
shader keeps the bytes the region cook wrote."""
import struct
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))

import scene_grading

LIT, UNLIT = (0.26, 0.49, 0.39), (0.49, 0.84, 0.62)
# Fungus1_26's two unlit tints (the 12-01 build19 failure).
DEEP, PALE = (0.157169, 0.375, 0.275849), (0.31277, 0.654412, 0.498906)


def room(sheets):
    """A cooked room (HKROOM02) of draw records only: a ramp band per
    (kind, rgb), a textured draw per None."""
    raw = bytearray(b'HKROOM02' + struct.pack('<6I', 0, 0, len(sheets), 0, 0, 0) + bytes(8))
    for i, t in enumerate(sheets):
        rec = bytearray(44)
        rec[40:44] = bytes([10 + i, 200, t[0], scene_grading.RAMP_MATERIAL]) if t else bytes([128, 128, 128, 0])
        raw += rec
    return bytes(raw)


class RampTintTest(unittest.TestCase):
    def test_one_tint_per_shader_keeps_the_kind_slots(self):
        rooms = [[(1, LIT), None, (2, UNLIT), (0, (0.0, 0.0, 0.0))]]
        self.assertEqual(scene_grading.ramp_table(rooms), [(1, LIT), (2, UNLIT)])
        self.assertEqual(scene_grading.ramp_table([[(2, UNLIT)]]), [None, (2, UNLIT)])
        self.assertIsNone(scene_grading.ramp_table([[None, None]]))
        inputs = [(5, room(rooms[0]))]
        self.assertEqual(scene_grading.ramp_slot_bytes(inputs, rooms), inputs)

    def test_a_second_tint_of_one_shader_gets_its_own_slot(self):
        rooms = [[(2, PALE), None], [(2, DEEP), (2, DEEP), (0, (0.0, 0.0, 0.0))]]
        table = scene_grading.ramp_table(rooms)
        self.assertEqual(table, [None, (2, DEEP), (2, PALE)])
        inputs = [(7, room(rooms[0])), (8, room(rooms[1]))]
        out = scene_grading.ramp_slot_bytes(inputs, rooms)
        colour = lambda raw, i: raw[40 + i * 44 + scene_grading.RAMP_COLOUR_BYTE]
        self.assertEqual(colour(out[0][1], 0), 3)
        self.assertEqual([colour(out[1][1], i) for i in range(3)], [2, 2, 0])
        # Only the colour byte moves; the room that needs no change is the same object.
        self.assertEqual(out[0][1][:40 + 42] + out[0][1][40 + 43:], inputs[0][1][:40 + 42] + inputs[0][1][40 + 43:])
        self.assertIs(out[1][1], inputs[1][1])

    def test_a_band_scene_json_does_not_match_is_refused(self):
        # scene.json names a ramp band where the room has a textured draw.
        with self.assertRaises(ValueError):
            scene_grading.ramp_slot_bytes([(7, room([None])), (8, room([(2, DEEP)]))], [[(2, PALE)], [(2, DEEP)]])
        # A draw count that differs.
        with self.assertRaises(ValueError):
            scene_grading.ramp_slot_bytes([(7, room([(2, PALE)])), (8, room([(2, DEEP)]))], [[(2, PALE), None], [(2, DEEP)]])

if __name__ == '__main__':
    unittest.main()
