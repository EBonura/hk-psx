"""The cooked charm catalogue, and the guest rules it feeds, against the source.

Two halves. The first checks the generated table the guest links: every charm
has a drawable name, a positive notch cost, wrapped description lines and either
an effect or a recorded reason it has none. The second compiles the real
`game/src/charms.rs` natively and runs its own notch-board and overcharm tests,
the way `tests/test_shade.py` compiles the Shade runtime.

Neither half touches the installed game: `host/charms.py` is what reads it, and
this runs against what that cooked.
"""
from hk_externs import externs
import json, os, re, subprocess, tempfile, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
import sys
sys.path.insert(0, str(ROOT / 'host'))
import rustsrc
TABLE = ROOT / 'data/charms.rs'
ICONS = ROOT / 'data/charm-icons.hk'
REPORT = ROOT / '.hkpsx/charm-catalog.json'
BUILD = ROOT / '.hkpsx/build.json'


def cooked():
    return TABLE.read_text()


@unittest.skipUnless(TABLE.is_file(), 'run host/charms.py first')
class CookedCatalogueTests(unittest.TestCase):
    def test_every_charm_is_drawable_and_priced(self):
        text = cooked()
        self.assertEqual(int(re.search(r'CHARM_COUNT:usize=(\d+);', text).group(1)), 40)
        self.assertEqual(int(re.search(r'STARTING_NOTCHES:u8=(\d+);', text).group(1)), 3)
        self.assertEqual(int(re.search(r'OVERCHARM_BREAK_ATTEMPT:u8=(\d+);', text).group(1)), 5)
        rows = re.findall(r'Charm\{name:"([^"]*)",cost:(\d+),text:"([^"]*)"', text)
        self.assertEqual(len(rows), 40)
        for name, cost, joined in rows:
            self.assertTrue(name.isascii() and name.isprintable(), name)
            self.assertGreaterEqual(int(cost), 1, name)
            # The wrapped lines of a description, joined by newlines.
            drawn = joined.split('\\n')
            self.assertTrue(drawn, f'{name} has no description')
            for line in drawn:
                # The guest font strip is ASCII 32..126 and nothing else.
                self.assertTrue(all(32 <= ord(c) <= 126 for c in line), f'{name}: {line!r}')
            self.assertLessEqual(len(drawn), 11, f'{name} needs {len(drawn)} description lines')

    @unittest.skipUnless(REPORT.is_file(), 'run host/charms.py first')
    def test_every_effectless_charm_names_the_missing_system(self):
        report = json.loads(REPORT.read_text())
        implemented = set(report['implemented'])
        unimplemented = {int(k): v for k, v in report['unimplemented'].items()}
        partial = {int(k): v for k, v in report.get('partial', {}).items()}
        self.assertEqual(implemented | set(unimplemented) | set(partial), set(range(1, 41)))
        self.assertEqual(len(implemented) + len(unimplemented) + len(partial), 40)
        if 'partial' in report:
            self.assertIn(5, partial)
            self.assertEqual(report['effects']['parameter_charms']['baldur_shell'],
                             {'blocker_hits': 4, 'hazard_type': 1})
        for charm, reason in unimplemented.items():
            self.assertTrue(reason and len(reason) >= 15, f'charm {charm}: {reason!r}')
        # The effects the guest tests assert on, straight from the source.
        effects = report['effects']
        self.assertEqual(effects['soul_per_hit_base'], 11)
        self.assertEqual(effects['soul_per_hit_charms'], {'20': 3, '21': 8})
        self.assertEqual(effects['fragile_heart_masks'], 2)
        self.assertEqual(effects['nail_multipliers']['fragile_strength'], 1.5)
        self.assertEqual(effects['stalwart_shell_ticks']['invulnerable_ticks'], 106)
        self.assertEqual(effects['stalwart_shell_ticks']['recoil_ticks'], 5)
        self.assertEqual(effects['grubsong']['alone'], 15)
        numeric = effects['parameter_charms']
        self.assertEqual(numeric['focus']['quick_focus_drain_us'], 18000)
        self.assertEqual(numeric['focus']['deep_focus'], {'numerator': 33, 'denominator': 20, 'heal': 2,
                                                          'multiplier': numeric['focus']['deep_focus']['multiplier']})
        self.assertEqual(numeric['steady_body_recoil_ticks'], 0)
        self.assertEqual(numeric['reserve_soul_per_hit'], 6)
        self.assertEqual(numeric['reserve_soul_per_hit_charms'], {'20': 2, '21': 6})
        self.assertEqual((numeric['fragile_greed']['numerator'], numeric['fragile_greed']['denominator']), (1, 5))
        self.assertEqual(numeric['spell_twister_cost'], 24)
        self.assertEqual((numeric['shaman_stone']['damage'], numeric['shaman_stone']['x'],
                          numeric['shaman_stone']['y']), (20, [13, 10], [8, 5]))
        self.assertEqual(numeric['movement']['dashmaster_cooldown_ticks'], 24)
        self.assertEqual(numeric['movement']['quick_slash'], {'duration': 17, 'cooldown': 15})
        self.assertEqual((numeric['movement']['sprintmaster']['alone'],
                          numeric['movement']['sprintmaster']['combo']), (10 * 65536, 23 * 32768))

    @unittest.skipUnless(REPORT.is_file(), 'run host/charms.py first')
    def test_icons_were_measured_before_being_refused(self):
        icons = json.loads(REPORT.read_text())['icons']
        # The pause screen is reachable from every view, so the number that
        # applies is the tightest view in the world, not any one scene's.
        self.assertEqual(icons['texture_budget'], 416)
        self.assertEqual(len(icons['source_sprite_pixels']), 40)
        self.assertGreater(icons['animation_slots'], 0)
        # The slot half of the refusal is derived, not asserted, because it
        # stopped being true: reclaiming an unused scenery page took the cache
        # from 8 slots to 24, and the recorded verdict went on interpolating the
        # new number into the old argument. The atlas route above is refused on
        # a reason that cannot move; this one is a live comparison.
        self.assertEqual(icons['shade_route_slots_needed'], icons['sheets_on_screen'] + 4)
        self.assertEqual(icons['shade_route_fits'],
                         icons['shade_route_slots_needed'] <= icons['animation_slots'])
        # The atlas route needs somewhere resident to put the texels as well as
        # a CLUT slot, and that half does not turn on a CLUT count at all.
        self.assertGreater(min(icons['resident_vram_halfwords'].values()),
                           icons['spare_halfwords'])

    @unittest.skipUnless(REPORT.is_file(), 'run host/charms.py first')
    def test_the_icon_size_is_the_largest_the_screen_can_seat(self):
        icons = json.loads(REPORT.read_text())['icons']
        layouts = icons['panel_layouts']
        seatable = [int(side) for side, layout in layouts.items() if layout['fits']]
        self.assertTrue(seatable, icons['verdict'])
        self.assertEqual(icons['icon_px'], max(seatable))
        for side, layout in layouts.items():
            # A size fits when the board's parts fit the 240 scanlines and the grid fits beside
            # the description column.
            if layout['fits']:
                self.assertLessEqual(layout['scanlines_needed'], icons['panel_scanlines'])
        # What must not change is the reason: the screen refuses the larger
        # sizes, and a trimmed row count or a shorter description is not allowed
        # to buy a bigger icon.
        # The board shows the whole collection, so it asks the cache for the icon sheets (sixteen
        # icons to a slot), not for a slot a row.
        self.assertEqual(icons['sheets_on_screen'], 3)
        # The size was chosen when every offered size fit linked RAM, so the
        # screen was the only thing refusing them. That is no longer true:
        # headroom fell from 51,348 to 11,556 over one day of boss work, and
        # 32x32's 20,480 bytes stopped fitting. The chosen size still does fit,
        # which is the part that has to hold, and the two constraints now agree
        # rather than one doing all the work.
        if BUILD.is_file():
            headroom = json.loads(BUILD.read_text())['memory']['unallocated_before_stack_bytes']
            chosen = icons['shade_route_linked_bytes'][f"{icons['icon_px']}x{icons['icon_px']}"]
            self.assertLess(chosen, headroom,
                            'the cooked icon set no longer fits linked RAM; it is not a screen '
                            'decision any more and the catalogue should say so')

    @unittest.skipUnless(ICONS.is_file(), 'run host/charms.py first')
    def test_the_cooked_icons_are_one_square_frame_each(self):
        text = cooked()
        def const(name, pattern=r'(\d+)'):
            return int(re.search(rf'{name}:\w+={pattern};', text).group(1))
        side = const('ICON_PX')
        palettes = const('ICON_PALETTE_COUNT')
        # A 4bpp row rounds the width up to four pixels, and the whole frame has
        # to reach VRAM in one 64x64 animation slot upload.
        self.assertEqual(const('ICON_BYTES'), (side + 3) // 4 * 2 * side)
        self.assertLessEqual(const('ICON_BYTES'), 2048)
        self.assertEqual(const('ICON_PALETTE_BYTES'), palettes * 32)
        self.assertEqual(ICONS.stat().st_size, palettes * 32 + 40 * const('ICON_BYTES'))
        table = re.search(r'ICON_PALETTE:\[u8;CHARM_COUNT\]=\[([0-9,]+)\];', text).group(1)
        rows = [int(v) for v in table.split(',')]
        self.assertEqual(len(rows), 40)
        self.assertTrue(all(0 <= r < palettes for r in rows))
        # Every palette is used, or a resident CLUT row is being held for
        # nothing; the rows come out of the block the Shade reserved.
        self.assertEqual(sorted(set(rows)), list(range(palettes)))


class StalwartShellCookTests(unittest.TestCase):
    def test_hazard_respawn_is_twice_invul_time_with_the_charm_too(self):
        # HeroController.HazardRespawn calls StartInvulnerable(INVUL_TIME * 2) and never reads
        # equippedCharm_4; only StartRecoil swaps in INVUL_TIME_STAL, for a hit that is not a hazard.
        import charms
        shell = charms.stalwart_shell({'INVUL_TIME': 1.3, 'INVUL_TIME_STAL': 1.75, 'RECOIL_DURATION': .2,
                                       'RECOIL_DURATION_STAL': .08, 'DAMAGE_FREEZE_DOWN': .001})
        self.assertEqual(shell['hazard_invulnerable_ticks'], 157)
        self.assertEqual(shell['invulnerable_ticks'], 106)
        self.assertEqual(shell['base_invulnerable_ticks'], 79)


class CharmColumnTests(unittest.TestCase):
    @unittest.skipUnless(TABLE.is_file(), 'run host/charms.py first')
    def test_every_name_line_and_refusal_fits_the_description_column(self):
        # The guest centres these in the board's right-hand column (`COL_W`), and the refusals
        # stand in the Equip line four texels in; the widths are the cooked font's own advances.
        advances = json.loads((ROOT / 'data/font-metrics.json').read_text())['advances']
        width = lambda text: sum(advances[ord(c) - 32] for c in text)
        text = cooked()
        col = int(re.search(r'COL_W:i16=(\d+);', text).group(1))
        for name, joined in re.findall(r'Charm\{name:"([^"]*)",cost:\d+,text:"([^"]*)"', text):
            self.assertLessEqual(width(name), col, name)
            for line in joined.split('\\n'):
                self.assertLessEqual(width(line), col, line)
        # `Charm Equip Msg` stands in the description's place, so it is wrapped to the same column.
        reminder = re.search(r'BENCH_REMINDER:&str="([^"]*)";', text).group(1).split('\\n')
        self.assertTrue(reminder and len(reminder) <= 11)
        for line in reminder:
            self.assertLessEqual(width(line), col, line)
        source = (ROOT / 'game/src/charms.rs').read_text()
        messages = re.findall(r'Refusal::\w+(?:\(_\))? => "([^"]*)"', source)
        self.assertEqual(len(messages), 5)
        for message in messages:
            self.assertLessEqual(width(message), col - 4, message)


class CharmRuntimeTests(unittest.TestCase):
    def test_glyph_budget_constant_matches_the_dialogue_module(self):
        real = rustsrc.const_int(ROOT / 'game/src/dialogue.rs', 'CAP')
        stub = rustsrc.const_int(ROOT / 'tests/charms_runtime.rs', 'CAP')
        self.assertEqual(real, stub)

    @unittest.skipUnless(TABLE.is_file(), 'run host/charms.py first')
    def test_notch_board_overcharm_and_effects(self):
        build = subprocess.run(['cargo', 'build', '--locked', '--manifest-path',
                                str(ROOT / 'shared/hk-sim/Cargo.toml'), '--message-format=json'],
                               check=True, capture_output=True, text=True)
        artifacts = [json.loads(line) for line in build.stdout.splitlines()]
        libraries = [Path(f) for a in artifacts if a.get('reason') == 'compiler-artifact'
                     and a['target']['name'] == 'hk_sim' for f in a['filenames'] if f.endswith('.rlib')]
        self.assertEqual(len(libraries), 1)
        library = libraries[0]
        with tempfile.TemporaryDirectory(prefix='hk-charms-test-') as temp:
            binary = Path(temp) / 'charm-tests'
            env = dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game'))
            compiled = subprocess.run(
                ['rustc', '--edition=2021', '-Awarnings', '--test', str(ROOT / 'tests/charms_runtime.rs'),
                 *externs(), '-o', str(binary)], env=env, capture_output=True, text=True)
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            # Serialised, because the charm tests share one process-wide
            # `static mut STATE`: the module owns the live board the way the
            # guest does. Ordering is no longer a hazard (each case that
            # touches it resets first) but parallel access to a `static mut`
            # is a race whatever the order. tests/test_shop.py does the same.
            run = subprocess.run([str(binary), '--test-threads=1'], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)


if __name__ == '__main__':
    unittest.main()
