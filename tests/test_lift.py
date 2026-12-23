"""host/lift.py against the install: Room_Town_Stag_Station's `Stag Lift`, Crossroads_45's `Mines Lift`, and the
`Mines Exit Lift` that Dirtmouth keeps shut."""
import sys
import unittest
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))


@unittest.skipUnless((ROOT / '.hkpsx/doctor.json').is_file(), 'needs the install (hk-build doctor)')
class LiftTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from source import Source
        from scene import Scene
        import lift
        source = Source()
        cls.found = {f: lift.scene_lifts(Scene(source, f)) for f in ('level9', 'level73', 'level7')}

    def test_the_stag_lift_reads_as_authored(self):
        records, refused = self.found['level9']
        self.assertEqual(refused, [])
        (r,) = records
        self.assertEqual(r['name'], 'Stag Lift')
        self.assertAlmostEqual(r['bottom'], 4.68, places=4)
        self.assertAlmostEqual(r['top'], 18.686, places=3)
        # `Init` splits on a literal 12; `Up` and `Down` call on 17.33.
        self.assertEqual(r['start_split'], 12.0)
        self.assertAlmostEqual(r['call_split'], 17.33, places=4)
        self.assertEqual((r['speed'], r['bob_ticks'], r['settle_ticks']), (5.0, 30, 24))
        self.assertIsNotNone(r['head'])
        self.assertEqual(len(r['renderer_sources']), 3)  # platform, cog1, cog2
        self.assertEqual({k: v[0] for k, v in r['cogs'].items()}, {'level9:1041': 1, 'level9:931': -1})

    def test_the_crossroads_mines_lift_uses_its_serialized_mid_split(self):
        (r,), refused = self.found['level73']
        self.assertEqual(refused, [])
        # Its `Init` midpoint actions are disabled: `Hero Mid Y` keeps its serialized 31.76.
        self.assertAlmostEqual(r['start_split'], 31.76, places=4)
        self.assertEqual(r['speed'], 8.0)
        self.assertEqual(len(r['renderer_sources']), 1)
        self.assertEqual(r['cogs'], {})

    def test_dirtmouths_mines_exit_lift_waits_for_crystal_peak(self):
        records, refused = self.found['level7']
        self.assertEqual(records, [])
        self.assertIn('mineLiftOpened', refused[0]['reason'])


if __name__ == '__main__':
    unittest.main()
