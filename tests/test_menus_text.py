"""The menus' cooked lines (host/menus_text.py) against what the guest needs of them.

Every inventory row names a PlayerData field the guest keeps (or the wallet, or none), every NPC title names a
scene the cook admitted, the shard and vessel screens cover every count, and the busiest Inventory pane frame fits
the panel's glyph packets (game/src/dialogue.rs `CAP`).
"""
import json, re, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
import sys
sys.path.insert(0, str(ROOT / 'host'))
import rustsrc
import menus_text
TABLE = ROOT / 'data/menus_text.rs'
REPORT = ROOT / '.hkpsx/menus-text.json'


class ItemMessageTests(unittest.TestCase):
    def test_top_then_button_instruction_then_description(self):
        for key, action, button in [('DASH', 'DASH', 'R2'), ('JOURNAL', 'INVENTORY', 'Select')]:
            self.assertRegex((ROOT / 'game/src/input.rs').read_text(),
                             rf'pub const {action}:\s*u16\s*=\s*button::{button.upper()};')
            ui = {'INV_NAME_' + key: 'Knight’s item'}
            prompts = {'GET_ITEM_INTRO1': 'Found', 'BUTTON_DESC_PRESS': 'Use',
                       'GET_' + key + '_1': 'for the first instruction.',
                       'GET_' + key + '_2': 'Then the description.'}
            rows = menus_text.item_message(ui, prompts, key, [8] * 95)
            self.assertEqual(rows[0], "Found Knight's item")
            # The button is the action's controller icon token, never its name (game/src/pad_actions.rs).
            token = menus_text.pad_token(action)
            self.assertRegex((ROOT / 'game/src/pad_actions.rs').read_text(),
                             rf'pub const {action}: u8 = {ord(token) - 13};')
            self.assertEqual(' '.join(rows[1:]), f'Use {token} for the first instruction. Then the description.')
            self.assertNotIn(button, ' '.join(rows))
            width = lambda line: sum(menus_text.pad_advance() if ord(c) < 32 else 8 for c in line)
            self.assertTrue(all(width(line) <= menus_text.CARD_WIDTH for line in rows[1:]))

    def test_a_message_that_overflows_the_ornaments_is_rejected(self):
        prompts = {'GET_ITEM_INTRO1': 'Found', 'BUTTON_DESC_PRESS': 'Use',
                   'GET_JOURNAL_1': 'that.', 'GET_JOURNAL_2': 'too long ' * 40}
        with self.assertRaisesRegex(ValueError, 'JOURNAL'):
            menus_text.item_message({'INV_NAME_JOURNAL': 'Book'}, prompts, 'JOURNAL', [8] * 95)


@unittest.skipUnless(TABLE.is_file() and REPORT.is_file(), 'run host/menus_text.py first')
class MenusTextTests(unittest.TestCase):
    def test_inventory_rows_gate_on_kept_fields(self):
        from cornifer import player_fields
        ids = set(player_fields().values())
        report = json.loads(REPORT.read_text())
        self.assertTrue(report['items'])
        for item in report['items']:
            for key in ('field', 'also', 'unless'):
                self.assertTrue(item[key] in ids or item[key] in (254, 255), item)
            self.assertTrue(item['name'].isascii() and item['name'].isprintable(), item)
        self.assertEqual([i['key'] for i in report['items']][-1], 'GEO')

    def test_the_pane_fits_the_panel_packets(self):
        cap = rustsrc.const_int(ROOT / 'game/src/dialogue.rs', 'CAP')
        self.assertLessEqual(json.loads(REPORT.read_text())['page_glyphs'], cap)

    def test_npc_titles_are_first_part_scenes_with_a_main_line(self):
        titles = json.loads(REPORT.read_text())['npc_titles']
        self.assertGreaterEqual(len(titles), 10)
        for t in titles:
            self.assertTrue(t['lines'][1], t)
        self.assertIn('ELDERBUG', {t['key'] for t in titles})

    def test_every_count_has_its_screen(self):
        text = TABLE.read_text()
        self.assertIn('SHARD_SCREEN:[(&str,&[&str]);5]', text)
        self.assertIn('VESSEL_SCREEN:[(&str,&[&str]);4]', text)
        self.assertIn('NOSTOCK:[&[&[&str]];4]', text)
        self.assertIn('INTROS:[&[&[&str]];2]', text)
        self.assertTrue(re.search(r'PURCHASE_CONFIRM:\[&str;3\]=\["[^"]+","[^"]+","[^"]+"\]', text))


if __name__ == '__main__':
    unittest.main()
