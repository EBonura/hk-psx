"""The menus' own lines: the inventory's Inventory pane, the panes' names, the purchase and quit questions, the
mask shard and vessel fragment screen, the first charm's tutorial, the NPC title cards, the shops' sold-out
conversations and Salubra's not-enough-charms descriptions, and the pause options' labels.

Every line is the original's, read from its language sheets (host/language.py), and wrapped against the panel font's
advances the way the journal's page is (host/journal.py), so the guest draws exactly these strings and nothing of
its own. The sources, by finding of hk-fix/review-1204/menus-shops.md:

* MS-1: `UI Inventory` and `Build Equipment List` show an item while its PlayerData says so: `INV_NAME_<item>` and
  `INV_DESC_<item>`. The gates below are those fields (the port's `player_data::NAMES`), the nail fixed at its first
  level because the port has no nail upgrade. `PANE_INVENTORY` .. `PANE_MAP` name the panes.
* MS-4: `Item List Control` `Activate confirm` shows `SHOP_PURCHASE_CONFIRM` over `CTRL_CONFIRM` / `CTRL_CANCEL`.
* MS-6: `Heart Container UI` and the vessel UI name the piece count: `INV_NAME_HEARTPIECE_<n>` /
  `INV_DESC_HEARTPIECE_<n>` (0 to 3, then `_ALL` for a fused mask), `INV_NAME_SOULORBS_<n>` (0 to 2, `_ALL`).
* MS-7: `Charm Tutorial Msg`: `CHARM_TUTE_TITLE`, `CHARM_TUTE_SUB` and `CHARM_REMINDER` (Prompts).
* MS-8: `Shop Region`'s `Intro Msg` (Room_shop 510, Room_mapper 491): `SLY_SHOP_INTRO`, `ISELDA_MEET`.
* MS-9: `shop_control` `Choose Convo`: `SLY_NOSTOCK_1`, `SLY_NOSTOCK_2` (after `gaveSlykey`), `ISELDA_NOSTOCK`,
  `CHARMSLUG_NOSTOCK`.
* MS-10: `Charms Required?` swaps a notch's description for `SHOP_DESC_NOTCH_<n>_NE`, then the count and
  `CHARMS_REMAINING`.
* MS-12: `MODAL_QUIT_TO_MENU` (MainMenu); the modal's buttons are drawn with the panel's own Yes and No.
* MS-13: `AUDIO_MASTER_VOL`, `AUDIO_SOUND_VOL`, `AUDIO_MUSIC_VOL`, `GAME_CAMERA_SHAKE`, `GAME_HUD_VISIBILITY`,
  `VIDEO_BRIGHTNESS`, `PAUSE_OPTIONS` (MainMenu).
* MS-14: every first-part NPC's `Convo Choice` (or `Box Up`, `Title`) sets `Area Title`'s `Area Event` with
  `NPC Title` true; the keys below were read out of each scene's FSM strings (review-1204/menus-shops, 12-04) and
  each one is checked here against the `Titles` sheet.

Writes data/menus_text.rs (game/src/menu_text.rs includes it) and .hkpsx/menus-text.json.
"""
import hashlib, json
from source import ROOT, dump

OUTPUT = ROOT / 'data/menus_text.rs'
REPORT = ROOT / '.hkpsx/menus-text.json'
# The inventory pane's right-hand column, as the journal's (game/src/inventory.rs TEXT_W).
TEXT_WIDTH = 188
# The card's lines (dialogue::card_prepare draws them centred on a 320 wide screen with a margin each side).
CARD_WIDTH = 272
# The shop window's text column (host/shops.py DESC_WIDTH).
SHOP_WIDTH = 160
LIST_ROWS = 9
NONE = 255
GEO = 254
# (name key, desc key, field, min, max, also, unless, count). An item shows while `min <= field <= max`, `also` is set
# and `unless` is unset (NONE: no test). `count` draws the field's value after the name.
ITEMS = [
    ('NAIL1', 'NAIL1', None, 0, 0, None, None, False),
    ('SPELL_FOCUS', 'SPELL_FOCUS', None, 0, 0, None, None, False),
    ('SPELL_FIREBALL1', 'SPELL_FIREBALL1', 'fireballLevel', 1, 1, None, None, False),
    ('SPELL_FIREBALL2', 'SPELL_FIREBALL2', 'fireballLevel', 2, 99, None, None, False),
    ('SPELL_QUAKE1', 'SPELL_QUAKE1', 'quakeLevel', 1, 1, None, None, False),
    ('SPELL_QUAKE2', 'SPELL_QUAKE2', 'quakeLevel', 2, 99, None, None, False),
    ('SPELL_SCREAM1', 'SPELL_SCREAM1', 'screamLevel', 1, 1, None, None, False),
    ('SPELL_SCREAM2', 'SPELL_SCREAM2', 'screamLevel', 2, 99, None, None, False),
    ('DASH', 'DASH', 'hasDash', 1, 1, None, 'hasShadowDash', False),
    ('SHADOWDASH', 'SHADOWDASH', 'hasShadowDash', 1, 1, None, None, False),
    ('WALLJUMP', 'WALLJUMP', 'hasWalljump', 1, 1, None, None, False),
    ('DOUBLEJUMP', 'DOUBLEJUMP', 'hasDoubleJump', 1, 1, None, None, False),
    ('SUPERDASH', 'SUPERDASH', 'hasSuperDash', 1, 1, None, None, False),
    ('DREAMNAIL_A', 'DREAMNAIL_A', 'hasDreamNail', 1, 1, None, None, False),
    ('LANTERN', 'LANTERN', 'hasLantern', 1, 1, None, None, False),
    ('MAP', 'MAP', 'hasMap', 1, 1, None, 'hasQuill', False),
    ('QUILL', 'QUILL', 'hasQuill', 1, 1, None, 'hasMap', False),
    ('MAPQUILL', 'MAPQUILL', 'hasMap', 1, 1, 'hasQuill', None, False),
    ('JOURNAL', 'JOURNAL', 'hasJournal', 1, 1, None, None, False),
    ('CITYKEY', 'CITYKEY', 'hasCityKey', 1, 1, None, None, False),
    ('STOREKEY', 'STOREKEY', 'hasSlykey', 1, 1, None, 'gaveSlykey', False),
    ('WHITEKEY', 'WHITEKEY', 'hasWhiteKey', 1, 1, None, None, False),
    ('SIMPLEKEY', 'SIMPLEKEY', 'simpleKeys', 1, 99, None, None, True),
    ('RANCIDEGG', 'RANCIDEGG', 'rancidEggs', 1, 99, None, None, True),
    ('TRINKET1', 'TRINKET1', 'trinket1', 1, 99, None, None, True),
    ('TRINKET2', 'TRINKET2', 'trinket2', 1, 99, None, None, True),
    ('TRINKET3', 'TRINKET3', 'trinket3', 1, 99, None, None, True),
    ('ORE', 'ORE', 'ore', 1, 99, None, None, True),
    ('HEARTPIECE_1', 'HEARTPIECE_1', 'heartPieces', 1, 1, None, None, False),
    ('HEARTPIECE_2', 'HEARTPIECE_2', 'heartPieces', 2, 2, None, None, False),
    ('HEARTPIECE_3', 'HEARTPIECE_3', 'heartPieces', 3, 3, None, None, False),
    ('SOULORBS_1', 'SOULORBS_1', 'vesselFragments', 1, 1, None, None, False),
    ('SOULORBS_2', 'SOULORBS_2', 'vesselFragments', 2, 2, None, None, False),
    ('GEO', 'GEO', 'geo', 0, 0, None, None, True),
]
PANES = ('PANE_INVENTORY', 'PANE_CHARMS', 'PANE_JOURNAL', 'PANE_MAP')
# Scene name, or (scene name, NPC object) for one of two NPCs in a scene -> the `Area Event` its conversation raises
# (MS-14).
NPC_TITLES = {
    'Fungus1_20_v02': 'ZOTE',  # sharedassets148.assets:195 Buzzer 1 B and Buzzer 2
    'Town': 'ELDERBUG', 'Room_shop': 'SLY', 'Room_ruinhouse': 'SLY', 'Room_mapper': 'ISELDA',
    'Room_Charm_Shop': 'CHARM_SLUG', 'Crossroads_ShamanTemple': 'SHAMAN', 'Fungus1_08': 'HUNTER',
    'Crossroads_47': 'STAG', 'Fungus1_16_alt': 'STAG', 'Room_Town_Stag_Station': 'STAG',
    'Crossroads_33': 'CORNIFER', 'Fungus1_06': 'CORNIFER', 'Crossroads_45': 'MINER', 'Room_Slug_Shrine': 'QUIRREL',
    'Room_temple': 'QUIRREL', 'Room_Ouiji': 'JIJI', ('Town', 301): 'ZOTE',  # level7:301 Zote Town
}
# The shops' sold-out conversations, in shop::COUNTERS order (Sly, Iselda, Salubra); Sly's second follows gaveSlykey.
NOSTOCK = [('Sly', 'SLY_NOSTOCK_1'), ('Iselda', 'ISELDA_NOSTOCK'), ('Charm Slug', 'CHARMSLUG_NOSTOCK'),
           ('Sly', 'SLY_NOSTOCK_2')]
# MS-8: the counters' `Shop Region` `Intro Msg` before the first shelf, while `metSlyShop` / `metIselda` is unset.
INTROS = [('Sly', 'SLY_SHOP_INTRO'), ('Iselda', 'ISELDA_MEET')]
OPTIONS = ('AUDIO_MASTER_VOL', 'AUDIO_SOUND_VOL', 'AUDIO_MUSIC_VOL', 'GAME_CAMERA_SHAKE', 'GAME_HUD_VISIBILITY',
           'VIDEO_BRIGHTNESS', 'PAUSE_OPTIONS', 'MODAL_QUIT_TO_MENU')


def _ascii(text):
    from journal import _ascii as ascii_
    return ascii_(text)


def pad_token(action):
    """The one character that draws `action`'s controller icon in a line: `TOKEN`
    plus the action's number in game/src/pad_actions.rs, the table the guest binds by."""
    import re
    source = (ROOT / 'game/src/pad_actions.rs').read_text()
    number = re.search(rf'^pub const {action}: u8 = (\d+);', source, re.M)
    base = re.search(r'^pub const TOKEN: u8 = (\d+);', source, re.M)
    if not number or not base or not 13 < int(base[1]) + int(number[1]) < 32:
        raise ValueError(f'game/src/pad_actions.rs has no token for the action {action}')
    return chr(int(base[1]) + int(number[1]))


def pad_advance():
    """Pixels an icon adds to a line (pad_actions.rs `ADVANCE`)."""
    import re
    return int(re.search(r'^pub const ADVANCE: i16 = (\d+);', (ROOT / 'game/src/pad_actions.rs').read_text(), re.M)[1])


def item_message(ui, prompts, key, advances):
    """Msg Control (sharedassets6:1180) raises the name and prefix in Top Up,
    then Press + action, Msg 1 and Msg 2 from top to bottom in Bot Up.
    The button sprite is the action's controller icon: its token (pad_token),
    which the guest resolves to the button input::bind holds and draws as the
    SDK's tile (game/src/pad_icon.rs).
    """
    from read_points import wrap_page
    button = pad_token({'JOURNAL': 'INVENTORY', 'DASH': 'DASH'}[key])
    title = _ascii(f"{prompts['GET_ITEM_INTRO1']} {ui['INV_NAME_' + key]}")
    action = f"{_ascii(prompts['BUTTON_DESC_PRESS'])} {button} {_ascii(prompts['GET_' + key + '_1'])}"
    detail = _ascii(prompts['GET_' + key + '_2'])
    # card_prepare starts rows at y=106 with a pitch of 16. The lower
    # flourish is 24 high and must stay within the 240-line display.
    pages = wrap_page(action + '\n' + detail, advances, CARD_WIDTH, (240 - 106 - 24) // 16,
                      icon_advance=pad_advance())
    if len(pages) != 1:
        raise ValueError(f'{key} get-item text exceeds the card')
    return [title, *pages[0]]


def cook():
    from source import Source
    from npc_dialogue import font_advances, _pages, MAX_PAGE_GLYPHS, FOOTER, _quote
    from read_points import wrap_page
    from cornifer import player_fields
    import language
    source = Source()
    sheets = {}

    def sheet(name):
        if name not in sheets:
            sheets[name] = language.sheet(source, name)
        return sheets[name]
    advances = font_advances(source)
    fields = player_fields()
    ui, prompts, titles, main_menu = sheet('UI'), sheet('Prompts'), sheet('Titles'), sheet('MainMenu')

    def wrap(text, width):
        return wrap_page(text, advances, width, 99)[0]

    def field(name):
        if name is None:
            return NONE
        if name == 'geo':
            return GEO
        if name not in fields:
            raise ValueError(f'the inventory reads {name}, which game/src/player_data.rs does not keep')
        return fields[name]
    items = []
    for name_key, desc_key, f, low, high, also, unless, count in ITEMS:
        name = _ascii(ui[f'INV_NAME_{name_key}'])
        desc = wrap(ui.get(f'INV_DESC_{desc_key}', ''), TEXT_WIDTH)
        items.append({'name': name, 'desc': desc, 'field': field(f), 'min': low, 'max': high, 'also': field(also),
                      'unless': field(unless), 'count': count, 'key': name_key})
    panes = [_ascii(ui[p]) for p in PANES]

    def q(text):
        return _quote(text)

    def lines_rs(lines_):
        return '&[' + ','.join(q(line) for line in lines_) + ']'

    def pages_rs(pages):
        return '&[' + ','.join(lines_rs(p) for p in pages) + ']'

    def convo(sheet_name, key):
        pages = _pages(sheet(sheet_name)[key], advances)
        for page in pages:
            if sum(len(line.replace(' ', '')) for line in page) + len(FOOTER) > MAX_PAGE_GLYPHS:
                raise ValueError(f'{key} exceeds the panel glyph budget')
        return pages
    shard = [(_ascii(ui[f'INV_NAME_HEARTPIECE_{n}']), wrap(ui[f'INV_DESC_HEARTPIECE_{n}'], CARD_WIDTH))
             for n in ('0', '1', '2', '3', 'ALL')]
    vessel = [(_ascii(ui[f'INV_NAME_SOULORBS_{n}']), wrap(ui[f'INV_DESC_SOULORBS_{n}'], CARD_WIDTH))
              for n in ('0', '1', '2', 'ALL')]
    tute = [_ascii(prompts['CHARM_TUTE_TITLE'])] + wrap(prompts['CHARM_TUTE_SUB'], CARD_WIDTH) + [''] + \
        wrap(prompts['CHARM_REMINDER'], CARD_WIDTH)
    journal = item_message(ui, prompts, 'JOURNAL', advances)
    regions = json.loads((ROOT / 'data/regions.json').read_text())
    scene_ids = {s['scene_name']: s['scene_id'] for s in regions['scenes']}
    npc_titles = []
    named = [((name, 0) if isinstance(name, str) else name, key) for name, key in NPC_TITLES.items()]
    for (scene, gid), key in sorted(named, key=lambda row: (scene_ids.get(row[0][0], 9999), row[0][1])):
        if scene not in scene_ids:
            continue
        lines_ = [titles.get(f'{key}{part}') for part in ('_SUPER', '_MAIN', '_SUB')]
        if lines_[1] is None:
            raise ValueError(f'the Titles sheet has no {key}_MAIN for {scene}\'s NPC title')
        npc_titles.append((scene_ids[scene], gid, [_ascii(t or '') for t in lines_], key))
    nostock = [convo(s, k) for s, k in NOSTOCK]
    intros = [convo(s, k) for s, k in INTROS]
    notch_ne = [wrap(ui[f'SHOP_DESC_NOTCH_{n}_NE'], SHOP_WIDTH) for n in (1, 2, 3, 4)]
    options = [_ascii(main_menu[k]) for k in OPTIONS]
    confirm = [_ascii(ui['SHOP_PURCHASE_CONFIRM']), _ascii(ui['CTRL_CONFIRM']), _ascii(ui['CTRL_CANCEL'])]
    glyphs = lambda lines_: sum(len(line.replace(' ', '')) for line in lines_)
    # The pane's busiest frame (game/src/dialogue.rs CAP bounds it): the longest names the list window shows with a
    # count each, the heading and the arrows, and the busiest chosen item.
    names = sorted((glyphs([i['name']]) + (5 if i['count'] else 0) for i in items), reverse=True)
    page_glyphs = (sum(names[:LIST_ROWS]) + glyphs([panes[0], '<', '>'])
                   + max(glyphs([i['name']]) + glyphs(i['desc']) for i in items))
    out = ['// Generated by host/menus_text.py from the local Windows source; no retail payload is embedded.',
           f'pub const INV_NONE:u8={NONE};', f'pub const INV_GEO:u8={GEO};',
           f'pub const INV_LIST_ROWS:usize={LIST_ROWS};',
           f'pub const INV_PAGE_GLYPHS:usize={page_glyphs};',
           'pub static INV_ITEMS:&[InvItem]=&[' + ','.join(
               'InvItem{name:%s,desc:%s,field:%d,min:%d,max:%d,also:%d,unless:%d,count:%s}'
               % (q(i['name']), lines_rs(i['desc']), i['field'], i['min'], i['max'], i['also'], i['unless'],
                  'true' if i['count'] else 'false') for i in items) + '];',
           'pub const PANE_NAMES:[&str;4]=[' + ','.join(q(p) for p in panes) + '];',
           'pub const PURCHASE_CONFIRM:[&str;3]=[' + ','.join(q(t) for t in confirm) + '];',
           '/// `Heart Container UI`: the name and lines for 0 to 3 shards, then a fused mask.',
           'pub static SHARD_SCREEN:[(&str,&[&str]);5]=[' + ','.join(
               f'({q(n)},{lines_rs(d)})' for n, d in shard) + '];',
           '/// The vessel UI: 0 to 2 fragments, then a fused vessel.',
           'pub static VESSEL_SCREEN:[(&str,&[&str]);4]=[' + ','.join(
               f'({q(n)},{lines_rs(d)})' for n, d in vessel) + '];',
           '/// `Charm Tutorial Msg`: the title, the subtitle\'s lines, a gap, the reminder\'s lines.',
           f'pub static CHARM_TUTE:[&str;{len(tute)}]=[' + ','.join(q(t) for t in tute) + '];',
           'pub static JOURNAL_ITEM:&[&str]=&[' + ','.join(_quote(line, icons=True) for line in journal) + '];',
           '/// (scene id, NPC object or 0 for any, [super, main, sub]): the NPC title its conversation raises.',
           'pub static NPC_TITLES:&[(u16,u32,[&str;3])]=&[' + ','.join(
               f'({s},{gid},[{",".join(q(t) for t in lines_)}])' for s, gid, lines_, _k in npc_titles) + '];',
           '/// Sold out: Sly, Iselda, Salubra, then Sly once the key is given.',
           'pub static NOSTOCK:[&[&[&str]];4]=[' + ','.join(pages_rs(p) for p in nostock) + '];',
           '/// The counters\' introductions: Sly in Room_shop, Iselda in Room_mapper.',
           'pub static INTROS:[&[&[&str]];2]=[' + ','.join(pages_rs(p) for p in intros) + '];',
           '/// Salubra\'s notches 1 to 4 below their charm count: the description, then the count and CHARMS_REMAINING.',
           'pub static NOTCH_NE:[&[&str];4]=[' + ','.join(lines_rs(n) for n in notch_ne) + '];',
           f'pub const CHARMS_REMAINING:&str={q(_ascii(ui["CHARMS_REMAINING"]))};',
           '/// Master, Sound, Music, Camera Shake, HUD, Brightness, Options, the quit question.',
           f'pub const OPTION_LABELS:[&str;{len(options)}]=[' + ','.join(q(o) for o in options) + '];']
    OUTPUT.write_text('\n'.join(out) + '\n')
    dump(REPORT, {'items': [{k: v for k, v in i.items() if k != 'desc'} | {'desc_lines': len(i['desc'])} for i in items],
                  'npc_titles': [{'scene': s, 'source': gid, 'key': k, 'lines': lines_} for s, gid, lines_, k in npc_titles],
                  'page_glyphs': page_glyphs, 'output_sha256': hashlib.sha256(OUTPUT.read_bytes()).hexdigest(),
                  'limitations': [
                      'The inventory pane is text: the item icons and the source\'s grid are not drawn',
                      'The nail is always its first level: the port has no nail upgrade',
                      'The NPC title is drawn in the menus\' capitals, not the area title\'s card strip']})
    print(f'Menus text: {len(items)} inventory items, {len(npc_titles)} NPC titles', flush=True)


if __name__ == '__main__':
    cook()
