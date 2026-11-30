"""Salubra's conversation in Room_Charm_Shop, for game/src/salubra.rs (data/salubra.rs).

Salubra (`Charm Slug` in Room_Charm_Shop, behind Crossroads_04's door_charmshop) is placed, drawn and given her
talk trigger by host/npc_sources.py and marked scripted there, because her `Conversation Control` is not a chain
the NPC cooker can hold: her first conversation opens her shelf, and her later ones choose on `charmsOwned`. This
file cooks her pages and asserts the FSM the guest follows:

* `Met?` (at load) reads `metCharmSlug`; unset, it widens her talk trigger (`SetBoxCollider2DSize`) and switches
  her `Shop Region` off. The wide box is cooked here; the shelf's own gate is host/shops.py `charm_shop`.
* `Choice`: `metCharmSlug` unset goes to `Meet`. Otherwise `charmsOwned` below the first bound is `Generic`, then
  `salubraConvoCombo` unset is `Combo`, below the second bound `Generic`, `salubraConvoOvercharm` unset
  `Overcharm`, below the third `Generic`, `salubraConvoTruth` unset `Truth`, else `Generic`. Each of the three
  one-time lines sets its own bool as it is entered.
* `Meet` sets `metCharmSlug` and speaks CHARMSLUG_MEET_1, `Meet2` CHARMSLUG_MEET_2, `Got Charm?` reads `hasCharm`
  for `Meet 3A` or `Meet 3B`, and both end in `To Shop`, which opens the shelf (`DO SHOP OPEN`).
* The voices: `Meet` plays `Salubra_Talk`, `Generic` `Salubra_Talk_04`, the three one-time lines one of
  `Salubra_Talk`, `Salubra_Talk_02`, `Salubra_Talk_03` (host/hk-cook/src/scene_sfx.rs rows).

The text is one byte string with a line table and a page table and a conversation table, so the guest's `shop`
room module (which Room_Charm_Shop carries for her counter) holds all of it (host/code_modules.py).

    .venv/bin/python host/salubra.py
"""
import hashlib, json
from source import Source, ROOT, dump
from scene import Scene
from shops import Catalog, _reader, _word
from npcs import _lines
from npc_dialogue import font_advances, _pages, MAX_PAGES, MAX_PAGE_GLYPHS, FOOTER, _quote
import language

SCENE = 'Room_Charm_Shop'
OBJECT = 'Charm Slug'
FSM = 'Conversation Control'
SHEET = 'Charm Slug'
OUTPUT = ROOT / 'data/salubra.rs'
REPORT = ROOT / '.hkpsx/salubra.json'
MET = 'metCharmSlug'
# The conversations, in the order data/salubra.rs numbers them (game/src/salubra.rs `Talk`).
STATES = ('Meet', 'Meet2', 'Meet 3A', 'Meet 3B', 'Generic', 'Combo', 'Overcharm', 'Truth')
KEYS = ('CHARMSLUG_MEET_1', 'CHARMSLUG_MEET_2', 'CHARMSLUG_MEET_3A', 'CHARMSLUG_MEET_3B', 'CHARMSLUG_REPEAT',
        'CHARMSLUG_COMBO', 'CHARMSLUG_OVERCHARM', 'CHARMSLUG_TRUTH')
ONCE = ('salubraConvoCombo', 'salubraConvoOvercharm', 'salubraConvoTruth')


def q16(value):
    return round(value * 65536)


def _transition(states, state, event):
    return next((t['toState'] for t in states[state]['transitions'] if t['fsmEvent']['name'] == event), None)


def choice(fsm):
    """`Choice` as the guest runs it: the three `charmsOwned` bounds, checked against the FSM's own order."""
    states, _, scalar, actions, _ = _reader(fsm)
    data = states['Choice']['actionData']
    order = [n.rsplit('.', 1)[-1] for i, n in enumerate(data['actionNames']) if data['actionEnabled'][i]]
    expected = (['PlayerDataBoolTest', 'SendMessage', 'GetPlayerDataInt']
                + ['IntCompare', 'PlayerDataBoolTest'] * 3)
    if order != expected:
        raise ValueError(f'{OBJECT} Choice changed: {order}')
    tests = actions('Choice', 'PlayerDataBoolTest')
    compares = actions('Choice', 'IntCompare')
    reads = actions('Choice', 'GetPlayerDataInt')
    if _word(tests[0]['boolName']) != MET or _transition(states, 'Choice', tests[0]['isFalse']) != 'Meet':
        raise ValueError(f'{OBJECT} no longer meets on {MET}')
    if _word(reads[0]['intName']) != 'charmsOwned':
        raise ValueError(f'{OBJECT} no longer counts charmsOwned')
    bounds = []
    for compare, test, field, state in zip(compares, tests[1:], ONCE, ('Combo', 'Overcharm', 'Truth')):
        if compare['lessThan'] != 'FINISHED' or _transition(states, 'Choice', 'FINISHED') != 'Generic':
            raise ValueError(f'{OBJECT} Choice no longer falls to Generic below a bound')
        if _word(test['boolName']) != field or _transition(states, 'Choice', test['isFalse']) != state:
            raise ValueError(f'{OBJECT} Choice no longer says {state} once on {field}')
        writes = [_word(a['boolName']) for a in actions(state, 'SetPlayerDataBool')]
        if writes != [field]:
            raise ValueError(f'{OBJECT} {state} writes {writes}, not {field}')
        bounds.append(scalar(compare['integer2']))
    if bounds != sorted(bounds) or len(bounds) != 3:
        raise ValueError(f'{OBJECT} Choice bounds {bounds}')
    return bounds


def meeting(fsm):
    """`Meet` sets metCharmSlug; `Meet2`; `Got Charm?` on hasCharm; both thirds end in `To Shop`."""
    states, _, _, actions, _ = _reader(fsm)
    if [_word(a['boolName']) for a in actions('Meet', 'SetPlayerDataBool')] != [MET]:
        raise ValueError(f'{OBJECT} Meet no longer sets {MET}')
    if _transition(states, 'Meet', 'CONVO_FINISH') != 'Meet2' or _transition(states, 'Meet2', 'CONVO_FINISH') != 'Got Charm?':
        raise ValueError(f'{OBJECT} Meet no longer runs on into Meet2 and Got Charm?')
    test = actions('Got Charm?', 'PlayerDataBoolTest')
    if (len(test) != 1 or _word(test[0]['boolName']) != 'hasCharm'
            or _transition(states, 'Got Charm?', test[0]['isTrue']) != 'Meet 3A'
            or _transition(states, 'Got Charm?', test[0]['isFalse']) != 'Meet 3B'):
        raise ValueError(f'{OBJECT} Got Charm? changed')
    for third in ('Meet 3A', 'Meet 3B'):
        if _transition(states, third, 'CONVO_FINISH') != 'To Shop':
            raise ValueError(f'{OBJECT} {third} no longer ends at her shelf')


def wide_trigger(sc, gid, fsm):
    """The talk box `Met?` sets while she is unmet (SetBoxCollider2DSize on herself), in world units."""
    states, _, scalar, actions, _ = _reader(fsm)
    sizes = actions('Met?', 'SetBoxCollider2DSize')
    if len(sizes) != 1:
        raise ValueError(f'{OBJECT} Met? no longer resizes her talk box once')
    a = sizes[0]
    width, height = scalar(a['width']), scalar(a['height'])
    ox = scalar(a['offsetX']) if 'offsetX' in a else 0.0
    oy = scalar(a['offsetY']) if 'offsetY' in a else 0.0
    corners = [sc.point(gid, ox + dx, oy + dy)[:2] for dx, dy in ((-width / 2, -height / 2), (width / 2, height / 2))]
    return [min(corners[0][0], corners[1][0]), min(corners[0][1], corners[1][1]),
            max(corners[0][0], corners[1][0]), max(corners[0][1], corners[1][1])]


def cook(regions=None):
    """`regions` is the region report (data/regions.json when None)."""
    source = Source()
    catalog = Catalog(source)
    if regions is None:
        regions = json.loads((ROOT / 'data/regions.json').read_text())
    scene = next(s for s in regions['scenes'] if s['scene_name'] == SCENE)
    npc = next(n for r in regions['regions'] if r['scene_id'] == scene['scene_id']
               for n in r.get('npcs', []) if n['name'] == OBJECT)
    sc = Scene(source, catalog.files[SCENE])
    gid = npc['game_object']
    if sc.gos[gid]['m_Name'] != OBJECT:
        raise ValueError(f'the cooked {OBJECT} placement is not the conversation owner')
    fsm = next(tree['fsm'] for _cid, (typ, tree) in sc.objects.items()
               if typ == 'PlayMakerFSM' and tree['m_GameObject']['m_PathID'] == gid and tree['fsm']['name'] == FSM)
    states = {s['name']: s for s in fsm['states']}
    bounds = choice(fsm)
    meeting(fsm)
    wide = wide_trigger(sc, gid, fsm)
    keys = []
    for state in STATES:
        lines = [e for e in _lines(states[state], {}) if e['action'] == 'CallMethodProper']
        if len(lines) != 1 or lines[0]['sheet'] != SHEET:
            raise ValueError(f'{OBJECT} {state} speaks {lines}')
        keys.append(lines[0]['key'])
    if tuple(keys) != KEYS:
        raise ValueError(f'{OBJECT} speaks {keys}, not {KEYS}')
    words = language.sheet(source, SHEET)
    advances = font_advances(source)
    text, line_starts, page_starts, convo_starts = '', [], [], []
    for key in KEYS:
        convo_starts.append(len(page_starts))
        pages = _pages(words[key], advances)
        if not 1 <= len(pages) <= MAX_PAGES:
            raise ValueError(f'{key} needs {len(pages)} pages')
        for page in pages:
            if sum(len(line.replace(' ', '')) for line in page) + len(FOOTER) > MAX_PAGE_GLYPHS:
                raise ValueError(f'{key} exceeds the panel glyph budget')
            page_starts.append(len(line_starts))
            for line in page:
                _quote(line)  # printable ASCII only: the guest reads the bytes as a str
                line_starts.append(len(text))
                text += line
    convo_starts.append(len(page_starts))
    line_starts.append(len(text))
    page_starts.append(len(line_starts) - 1)
    if len(text) >= 1 << 16 or len(line_starts) >= 256 or len(page_starts) >= 255:
        raise ValueError('Salubra text tables outgrew their index types')
    max_lines = max(page_starts[i + 1] - page_starts[i] for i in range(len(page_starts) - 1))
    blob = text.replace('\\', '\\\\').replace('"', '\\"')
    box = ','.join(str(q16(v)) for v in wide)
    lines = ['// Generated by host/salubra.py from the local Windows source; no retail payload is embedded.',
             f'pub const SALUBRA_SCENE:usize={scene["scene_id"]};',
             f'pub const SALUBRA_SOURCE:u32={gid};',
             f'pub const SALUBRA_LABEL:&str={_quote(npc["prompt"])};',
             'pub const SALUBRA_MARKER:[i32;2]=[%d,%d];' % (q16(npc['marker'][0]), q16(npc['marker'][1])),
             '/// `Met?`\'s talk box while she is unmet (Q16 world units).',
             f'pub const SALUBRA_WIDE:[i32;4]=[{box}];',
             '/// `Choice`\'s `charmsOwned` bounds: below each one she says `Generic`.',
             f'pub const CHOICE_BOUNDS:[u32;3]=[{",".join(map(str, bounds))}];',
             f'pub const MAX_LINES:usize={max_lines};',
             '/// Each conversation\'s first page, in `Talk` order, then the end.',
             f'pub static TALKS:[u8;{len(convo_starts)}]=[{",".join(map(str, convo_starts))}];',
             f'pub static SALUBRA_TEXT:[u8;{len(text)}]=*b"{blob}";',
             f'pub static SALUBRA_LINES:[u16;{len(line_starts)}]=[{",".join(map(str, line_starts))}];',
             f'pub static SALUBRA_PAGES:[u8;{len(page_starts)}]=[{",".join(map(str, page_starts))}];']
    OUTPUT.write_text('\n'.join(lines) + '\n')
    dump(REPORT, {
        'scene': SCENE, 'scene_id': scene['scene_id'], 'object': OBJECT, 'source_id': gid,
        'keys': list(KEYS), 'choice_bounds': bounds, 'wide_trigger': wide,
        'pages': len(page_starts) - 1, 'text_bytes': len(text),
        'output_sha256': hashlib.sha256(OUTPUT.read_bytes()).hexdigest(),
        'limitations': ['She stays on Idle: Talk Start/Talk End/Shop Start/Shop End are not cooked',
                        'Meet, Meet2 and the third run as one page list; the source runs them with Use Stop',
                        'Her NPC title card (CHARM_SLUG) and the Knight\'s LookUp clip are not shown',
                        'Give Blessing (the Blessing row) is not ported: it needs 25 charms'],
    })
    print(f'Salubra: {len(page_starts) - 1} pages, {len(text)} text bytes, bounds {bounds}', flush=True)


if __name__ == '__main__':
    cook()
