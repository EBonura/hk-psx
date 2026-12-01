"""Ramp tint slots (host/scene_grading.py ramp_table, ramp_slot_bank): each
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
BLACK = (0, (0.0, 0.0, 0.0))


def bank(rooms, gids=None):
    """(raw, entry) of a bank holding only rooms, references and draws: a
    ramp band record per (kind, rgb) of `rooms` (ramp_sheets rows), a
    textured record per None. `gids` per room maps draws to records (default:
    one record each)."""
    records, refs = [], []
    for r, sheets in enumerate(rooms):
        ids = gids[r] if gids else list(range(len(records), len(records) + len(sheets)))
        for i, t in zip(ids, sheets):
            while len(records) <= i:
                records.append(None)
            records[i] = bytes(40) + (bytes([10 + i, 200, t[0], scene_grading.RAMP_MATERIAL]) if t else bytes([128] * 3 + [0]))
        refs.append(ids)
    rooms_at, refs_at = 0, 40 * len(rooms)
    draws_at = refs_at + 2 * sum(len(r) for r in refs)
    raw = bytearray()
    at = refs_at
    for chunk, ids in enumerate(refs):
        raw += struct.pack('<10I', chunk + 1, len(ids), 0, 0, 0, at, 0, 0, 0, 0)
        at += 2 * len(ids)
    for ids in refs:
        raw += struct.pack(f'<{len(ids)}H', *ids)
    for rec in records:
        raw += rec
    entry = {'sections': {'rooms': {'offset': rooms_at}, 'draws': {'offset': draws_at}},
             'source_rooms': [{'chunk_id': c + 1} for c in range(len(rooms))]}
    return bytes(raw), entry


def colours(raw, entry):
    d = entry['sections']['draws']['offset']
    return [raw[d + 44 * g + scene_grading.RAMP_COLOUR_BYTE] for g in range((len(raw) - d) // 44)]


class RampTintTest(unittest.TestCase):
    def test_one_tint_per_shader_keeps_the_kind_slots(self):
        rooms = [[(1, LIT), None, (2, UNLIT), BLACK]]
        self.assertEqual(scene_grading.ramp_table(rooms), [(1, LIT), (2, UNLIT)])
        self.assertEqual(scene_grading.ramp_table([[(2, UNLIT)]]), [None, (2, UNLIT)])
        self.assertIsNone(scene_grading.ramp_table([[None, None]]))
        raw, entry = bank(rooms)
        self.assertEqual(scene_grading.ramp_slot_bank(raw, entry, rooms), raw)

    def test_a_second_tint_of_one_shader_gets_its_own_slot(self):
        rooms = [[(2, PALE), None], [(2, DEEP), (2, DEEP), BLACK]]
        self.assertEqual(scene_grading.ramp_table(rooms), [None, (2, DEEP), (2, PALE)])
        raw, entry = bank(rooms)
        out = scene_grading.ramp_slot_bank(raw, entry, rooms)
        self.assertEqual(colours(out, entry), [3, 128, 2, 2, 0])
        # Only that colour byte moves.
        at = entry['sections']['draws']['offset'] + scene_grading.RAMP_COLOUR_BYTE
        self.assertEqual(out[:at] + out[at + 1:], raw[:at] + raw[at + 1:])

    def test_a_shared_record_of_two_slots_or_a_wrong_band_is_refused(self):
        rooms = [[(2, PALE)], [(2, DEEP)]]
        raw, entry = bank(rooms, gids=[[0], [0]])
        with self.assertRaises(ValueError):
            scene_grading.ramp_slot_bank(raw, entry, rooms)
        raw, entry = bank([[None], [(2, DEEP)]])
        with self.assertRaises(ValueError):
            scene_grading.ramp_slot_bank(raw, entry, rooms)
        raw, entry = bank([[(2, PALE), None], [(2, DEEP)]])
        with self.assertRaises(ValueError):
            scene_grading.ramp_slot_bank(raw, entry, rooms)


if __name__ == '__main__':
    unittest.main()
