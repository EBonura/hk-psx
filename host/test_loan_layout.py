"""Asset-free regression fixtures from the linked 2 MiB bands experiment."""
from dataclasses import replace
import unittest

from loan_layout import Room, validate

# The cooked coverage arena these fixture rows were planned against.
COVERAGE = 45240


PACKS = (30720, 6144, 6144, 24576, 12288, 22528, 12288, 8192, 14336)
# Publisher room 61 is manifest scene 40, Fungus1_29. Its nine code images
# total 87,500 B. art_fsm_state has 768 image bytes but needs a whole sector.
MOSS = Room(
    {5: 17076, 8: 4572, 12: 7392, 24: 12900, 25: 8304,
     26: 16436, 27: 7952, 29: 6632, 31: 6236},
    768, 2048, 135288, 403456, 13400, PACKS, (5, 0, 5),
)
MOSS_ROW = bytes([128, 51, 51, 64, 76, 255, 82, 47, 255, 47, 24])
HORNET = Room({31: 6236, 34: 55052, 35: 15472}, 15976, 16384,
              236004, 403456, 17076, PACKS, (3, 3, 30))
HORNET_ROW = bytes([97, 51, 51, 64, 76, 86, 128, 82, 134, 51, 48])
CROSSROADS = Room({0: 18572, 31: 6236, 33: 4976}, 26572, 26624,
                  374184, 403456, 13772, PACKS, (21, 6, 21))
CROSSROADS_ROW = bytes([36, 33, 33, 64, 128, 36, 134, 76, 47, 33, 16])


def edit(row, index, value):
    return row[:index] + bytes([value]) + row[index + 1:]


class LoanLayout(unittest.TestCase):
    def test_moss_uses_both_tails_and_shared_death_wake_slot(self):
        self.assertEqual(validate(MOSS, MOSS_ROW, COVERAGE), 1536)

    def test_optional_alias_only_when_shade_excludes_the_spell(self):
        self.assertEqual(validate(CROSSROADS, CROSSROADS_ROW, COVERAGE), 11176)
        # Shrink Shade by five sectors. The full budget now grants Spell
        # while Shade is active, so the shared pool slot is no longer safe.
        smaller = replace(CROSSROADS, reserves=(20480, *PACKS[1:]), fit=(21, 11, 21))
        with self.assertRaisesRegex(ValueError, 'overlap'):
            validate(smaller, CROSSROADS_ROW, COVERAGE)

    def test_hornet_retirement_can_grant_spell(self):
        self.assertEqual(validate(HORNET, HORNET_ROW, COVERAGE), 6952)
        with self.assertRaisesRegex(ValueError, 'missing granted'):
            validate(HORNET, edit(HORNET_ROW, 5, 255), COVERAGE)
        with self.assertRaisesRegex(ValueError, 'stale'):
            validate(replace(HORNET, fit=(3, 3, 3)), HORNET_ROW, COVERAGE)

    def test_mutually_exclusive_clips_still_need_eviction(self):
        for slot in (88, 143):
            row = edit(edit(edit(MOSS_ROW, 1, slot), 2, slot), 10, 27)
            room = replace(MOSS, coverage_used=8000)
            with self.subTest(slot=slot), self.assertRaisesRegex(ValueError, 'non-evictable'):
                validate(room, row, COVERAGE)

    def test_cold_pool_accounts_for_signed_windows(self):
        # 46 sectors hold the raw 89,548 bytes, but the signed window
        # boundary at 4,352 and the next at 69,888 force gaps.
        with self.assertRaisesRegex(ValueError, 'cold pool overflow'):
            validate(MOSS, edit(MOSS_ROW, 9, 46), COVERAGE)

    def test_no_static_modules_means_every_pack_is_granted(self):
        empty = replace(MOSS, code={}, art_image=0, art_reserve=0, fit=(255, 255, 255))
        with self.assertRaisesRegex(ValueError, 'missing granted'):
            validate(empty, MOSS_ROW, COVERAGE)
        with self.assertRaisesRegex(ValueError, 'stale'):
            validate(replace(empty, fit=(49, 34, 49)), MOSS_ROW, COVERAGE)

    def test_invalid_slots_and_bounds(self):
        for index, value, reason in [
            (0, 192, 'invalid arena'), (7, 255, 'invalid arena'),
            (9, 55, 'invalid arena prefix'), (9, 48, 'outside reserved'),
            (10, 23, 'outside reserved'), (10, 255, 'prefetch'),
            (2, 50, 'overlap'), (6, 81, 'overlap'),
        ]:
            with self.subTest(index=index, value=value):
                with self.assertRaisesRegex(ValueError, reason):
                    validate(MOSS, edit(MOSS_ROW, index, value), COVERAGE)

    def test_invalid_descriptors(self):
        for change in [
            dict(coverage_used=14524), dict(scene_used=135287),
            dict(scene_capacity=135284), dict(reserves=PACKS[:-1]),
            dict(art_reserve=768), dict(code={5: 65540}),
        ]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                validate(replace(MOSS, **change), MOSS_ROW, COVERAGE)
        with self.assertRaisesRegex(ValueError, '11 placement'):
            validate(MOSS, MOSS_ROW[:-1], COVERAGE)


if __name__ == '__main__':
    unittest.main()
