"""The cooked shop table, and the purchase rules it feeds, against the source.

Three halves, in the shape `tests/test_charms.py` uses. The first checks the
generated table the guest links: fourteen rows, drawable names, wrapped text and
the price from the language sheet rather than the stale serialized field. The
second compiles the real `game/src/shop.rs` natively against the real
`game/src/charms.rs` and runs its transaction tests. The third compiles the same
module under `no_std`, because the guest has no standard library and the native
harness would not notice.

Nothing here touches the installed game: `host/shops.py` is what reads it, and
this runs against what that cooked.
"""
from hk_externs import externs
import json, os, re, subprocess, tempfile, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
import sys
sys.path.insert(0, str(ROOT / 'host'))
from shops import DESC_LINES
import rustsrc
TABLE = ROOT / 'data/shop.rs'
CATALOG = ROOT / '.hkpsx/shop-catalog.json'
COOKED = ROOT / '.hkpsx/shop-table.json'
# The charm module keeps its inventory in a process-wide `static mut`, and its
# own tests reset it between cases, so they only hold in declaration order.
# Running this binary in parallel reorders them; see the note in the report.
TEST_ARGS = ['--test-threads=1']


def shared_library():
    """The hk_sim rlib the guest modules compile against."""
    build = subprocess.run(['cargo', 'build', '--locked', '--manifest-path',
                            str(ROOT / 'shared/hk-sim/Cargo.toml'), '--message-format=json'],
                           check=True, capture_output=True, text=True)
    artifacts = [json.loads(line) for line in build.stdout.splitlines()]
    libraries = [Path(f) for a in artifacts if a.get('reason') == 'compiler-artifact'
                 and a['target']['name'] == 'hk_sim' for f in a['filenames'] if f.endswith('.rlib')]
    assert len(libraries) == 1, f'expected one hk_sim rlib, got {libraries}'
    return libraries[0]


@unittest.skipUnless(TABLE.is_file(), 'run host/shops.py first')
class CookedStockTests(unittest.TestCase):
    def setUp(self):
        self.text = TABLE.read_text()
        self.rows = re.findall(
            r'Item\{name:"([^"]*)",text:"((?:[^"\\]|\\.)*)",cost:(\d+),', self.text)

    def test_every_row_is_drawable_and_priced(self):
        # Sly's fourteen, then Iselda's (Room_mapper).
        count = int(re.search(r'ITEM_COUNT:usize=(\d+);', self.text).group(1))
        self.assertEqual(len(self.rows), count)
        self.assertGreater(count, 14)
        for name, lines, cost in self.rows:
            self.assertTrue(name.isascii() and name.isprintable(), name)
            self.assertGreater(int(cost), 0, name)
            drawn = lines.split('\\n')
            self.assertTrue(lines, f'{name} has no description')
            # The window's description column holds shops.DESC_LINES lines (game/src/shop.rs asserts they fit).
            self.assertLessEqual(len(drawn), DESC_LINES, f'{name} needs {len(drawn)} description lines')
            for line in drawn:
                # The guest font strip is ASCII 32..126 and nothing else.
                self.assertTrue(all(32 <= ord(c) <= 126 for c in line), f'{name}: {line!r}')

    def test_the_fuse_and_discount_constants_come_from_the_source(self):
        constants = dict(re.findall(r'pub const (\w+):\w+=(\d+);', self.text))
        self.assertEqual(constants['SHARDS_PER_MASK'], '4')
        self.assertEqual(constants['FRAGMENTS_PER_VESSEL'], '3')
        self.assertEqual(constants['SOUL_PER_VESSEL'], '33')
        self.assertEqual(constants['MASK_CAP'], '9')
        self.assertEqual(constants['STARTING_MASKS'], '5')
        # `ShopItemStats::OnEnable` discounts on Defender's Crest, charm 10.
        self.assertEqual(constants['DISCOUNT_CHARM'], '10')

    def test_the_two_stock_lists_are_the_sources_own(self):
        base = [int(v) for v in re.search(r'BASE_STOCK:&\[u8\]=&\[([0-9,]*)\];', self.text).group(1).split(',')]
        alt = [int(v) for v in re.search(r'ALTERNATE_STOCK:&\[u8\]=&\[([0-9,]*)\];', self.text).group(1).split(',')]
        self.assertEqual(len(base), 8)
        self.assertEqual(len(alt), 14)
        self.assertEqual(len(set(alt)), 14, 'a row cannot appear twice in one list')
        self.assertTrue(set(base) < set(alt), 'the key only ever adds rows')
        self.assertEqual(len(re.findall(r'Flag::Slot\(\d+\)',
                         re.search(r'ALTERNATE_WHEN:&\[Flag\]=&\[([^\]]*)\]', self.text).group(1))), 2)

    @unittest.skipUnless(CATALOG.is_file(), 'run host/shops.py first')
    def test_the_cooked_price_is_the_sheet_price_not_the_serialized_one(self):
        catalog = json.loads(CATALOG.read_text())
        items = {i['object']: i for lst in catalog['sly_shop']['stock']['lists'].values() for i in lst}
        self.assertEqual(len(items), 14)
        stale = [i for i in items.values() if not i['cost_is_serialized']]
        # Eleven of the fourteen. The earlier catalog note said nine, which is
        # the count without the two later mask shards that serialize the first
        # shard's 150 and sell for 800 and 1500.
        self.assertEqual(len(stale), 11, 'the serialized costs are stale editor data')
        # Sly's rows come first (host/shops.py COUNTER_SHOPS), so his fourteen keep their indices.
        costs = sorted(int(cost) for _, _, cost in self.rows[:14])
        self.assertEqual(costs, sorted(i['cost'] for i in items.values()))
        # The serialized values would have shipped a different shop.
        self.assertNotEqual(costs, sorted(i['serialized_cost'] for i in items.values()))
        self.assertEqual(sum(costs), 9260)

    def test_iseldas_counter_sells_the_quill_the_bench_pin_and_the_left_mappers_maps(self):
        counters = re.search(r'COUNTERS:\[Counter;(\d+)\]', self.text)
        self.assertEqual(int(counters.group(1)), 3)
        self.assertIn('Counter{scene:67,', self.text)
        names = [name for name, _, _ in self.rows]
        for name in ('Quill', 'Bench Pin', 'Forgotten Crossroads', 'Greenpath', 'Wayward Compass'):
            self.assertIn(name, names[14:], f'Iselda does not sell {name}')
        prices = {name: int(cost) for name, _, cost in self.rows[14:]}
        self.assertEqual((prices['Quill'], prices['Bench Pin'], prices['Greenpath']), (120, 100, 80))
        # Her markers are left out until the map has a marker menu to place them with (host/shops.py LEFT_OUT_TYPES).
        for name in ('Scarab Marker', 'Shell Marker', 'Token Marker', 'Gleaming Marker'):
            self.assertNotIn(name, names)

    def test_salubras_counter_sells_her_charms_and_notches_once_she_is_met(self):
        # Room_Charm_Shop, scene 70: her `Shop Region` is off until metCharmSlug (player_data id 100), the
        # Blessing row is left out (host/shops.py LEFT_OUT_TYPES), and the notches gate on charmsRequired.
        self.assertIn('Counter{scene:70,', self.text)
        self.assertIn('needs:Some(Flag::Field(100))', self.text)
        names = [name for name, _, _ in self.rows]
        first = int(re.search(r'Counter\{scene:70,[^}]*?base:&\[(\d+)', self.text).group(1))
        salubra = {name: int(cost) for name, _, cost in self.rows[first:]}
        self.assertEqual({k: salubra[k] for k in ('Lifeblood Heart', 'Longnail', 'Steady Body', 'Shaman Stone',
                                                   'Quick Focus')},
                         {'Lifeblood Heart': 250, 'Longnail': 300, 'Steady Body': 120, 'Shaman Stone': 220,
                          'Quick Focus': 800})
        notches = [(int(cost)) for name, _, cost in self.rows[first:] if name == 'Charm Notch']
        self.assertEqual(notches, [120, 500, 900, 1400])
        self.assertEqual(re.findall(r'delivery:Delivery::Notch,charms_required:(\d+)', self.text), ['5', '10', '18', '25'])
        self.assertNotIn("Salubra's Blessing", names)

    @unittest.skipUnless(COOKED.is_file(), 'run host/shops.py first')
    def test_the_purchase_rules_were_read_from_the_shipped_assembly(self):
        rules = json.loads(COOKED.read_text())['rules']
        self.assertAlmostEqual(rules['discount_factor'], 0.8, places=6)
        self.assertEqual(rules['discount_charm'], 10)
        for key in ('listing', 'affording', 'discount_rule', 'price_source'):
            self.assertGreater(len(rules[key]), 30, key)


class ShopRuntimeTests(unittest.TestCase):
    def test_glyph_budget_constant_matches_the_dialogue_module(self):
        real = rustsrc.const_int(ROOT / 'game/src/dialogue.rs', 'CAP')
        stub = rustsrc.const_int(ROOT / 'tests/shop_runtime.rs', 'CAP')
        self.assertEqual(real, stub)

    @unittest.skipUnless(TABLE.is_file(), 'run host/shops.py first')
    def test_the_purchase_transaction(self):
        library = shared_library()
        with tempfile.TemporaryDirectory(prefix='hk-shop-test-') as temp:
            binary = Path(temp) / 'shop-tests'
            env = dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game'))
            compiled = subprocess.run(
                ['rustc', '--edition=2021', '-Awarnings', '--test', str(ROOT / 'tests/shop_runtime.rs'),
                 *externs(), '-o', str(binary)], env=env, capture_output=True, text=True)
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            run = subprocess.run([str(binary), *TEST_ARGS], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)

    @unittest.skipUnless(TABLE.is_file(), 'run host/shops.py first')
    def test_the_modules_still_compile_for_the_guest_target(self):
        """The guest is `no_std`, and the native harness would not notice.

        This used to compile shop.rs and charms.rs against a hand-written stand-in
        for the console crates. That stub had to grow every time the renderer
        surface moved, and when the charm board gained icons it went stale the
        same day, failing on a mismatch in a mock rather than on anything real.
        Checking the guest crate against its own target is the thing the stub was
        approximating, it needs no maintenance, and it takes about a second.
        """
        from generated_data import stale_generated_data
        stale = stale_generated_data()
        if stale:
            self.skipTest(stale)
        # modules.rs links the room loan table the way the first loan pass does.
        env = dict(os.environ, HK_ROOM_LOANS_RS=str(ROOT / 'host/hk-build/loan_placeholder.rs'))
        check = subprocess.run(
            ['cargo', 'check', '--quiet', '--target', 'mipsel-sony-psx'],
            cwd=ROOT / 'game', capture_output=True, text=True, env=env)
        self.assertEqual(check.returncode, 0, check.stdout + check.stderr)


if __name__ == '__main__':
    unittest.main()
