"""Cornifer's Crossroads conversation and the map he sells, for game/src/mapper.rs.

Cornifer (Crossroads_33, `Cornifer`) is an NPC the generic chain cook cannot
hold: his `Conversation Control` ends in a yes/no box with a Geo price, and
what he says next depends on the answer and the wallet. So his placement,
art and talk trigger come through host/npc_sources.py like any NPC, and the
conversation itself is this file's table plus the small state machine in
mapper.rs. Every key, the price and the order below are read out of the FSM
and asserted, so an install whose conversation moved fails the cook instead
of shipping a guest that says the wrong thing.

What the FSM does, in the order mapper.rs runs it (`Conversation Control`):

* Talking at all sets `openedMapperShop` (`Open map Shop`), which is what
  opens Iselda's shop in Dirtmouth.
* `Convo Choice`: unmet, `Meet` (sets `metCornifer`, says CORNIFER_MEET);
  already holding this area's map, `Bought Choice` (first time
  CORNIFER_INTRO_1 then CORNIFER_INTRO_2 and sets `corniferIntroduced`, after
  that <AREA>_BOUGHT); spoken this visit, CORNIFER_AGAIN; otherwise
  <AREA>_GREET. The first three that are not `Bought Choice` go on to the box.
* The box (`Send Text`): CORNIFER_PROMPT with `Toll Cost` = the `Prices`
  sheet's MAP_<AREA> times 0.75 (`Set Map Price`). `Yes` is unselectable while
  the wallet is short (`Enough Geo` on the box's `Yes`).
* Yes: the box takes the Geo (`Take Geo`), `Got Map Bool` is set, and on the
  first map ever `hasMap` too with the first-map prompt (GET_MAP_1, HOLD,
  GET_MAP_2 from `Prompts`) until jump, attack, cast or the map button, then
  CORNIFER_ISELDA. A later map skips straight to the end.
* No: `Enough Geo?` says CORNIFER_REFUSE with the Geo in hand and
  CORNIFER_NOT_ENOUGH without it.

Cornifer is in two of the port's areas, Crossroads_33 and Fungus1_06 (SITES). The
two `Conversation Control`s are one template: their states, actions and object
parameters are identical and only the FSM variables differ (`Area`, `Got Map
Bool`, `Left Bool`, `Encountered Bool`). So both are checked against the same
tables and the guest runs one state machine over a row per site.

* `Encounter` on his `Encounter Range` child sets `Encountered Bool` the first
  time the hero enters that trigger (`Detect`, `Set`).
* `Init` runs `Not At <area>` for every area: in any Cornifer scene but that
  area's own, an encountered mapper becomes a left one (`corn_<area>Left`).
  `Check Active` then destroys this scene's Cornifer when his own `Left Bool`
  is set. So meeting him in Greenpath after the Crossroads removes him from the
  Crossroads, and Iselda sells that map instead (her `requiredPlayerDataBool`).
  The False Knight's `Open Map Shop and Journal` sets `corn_crossroadsLeft` too.
"""

import hashlib, json, re
from source import Source, ROOT, dump
from scene import Scene
from shops import Catalog
from focus import action_parameters, fsm_variables
from npc_dialogue import font_advances, _pages, MAX_PAGES, _quote
from npc_sources import _child, _trigger
import language

# The Cornifer scenes the port admits, in the order the guest's SITES rows go.
SITES = ('Crossroads_33', 'Fungus1_06')
OBJECT = 'Cornifer'
FSM = 'Conversation Control'
ENCOUNTER = 'Encounter Range'
OUTPUT = ROOT / 'data/cornifer.rs'
REPORT = ROOT / '.hkpsx/cornifer.json'
PLAYER_DATA = ROOT / 'game/src/player_data.rs'
# (state, key) pairs this cook depends on. A key built from `$Area` is written
# with AREA in its place.
STATE_KEYS = {
    'Meet': 'CORNIFER_MEET', 'Again': 'CORNIFER_AGAIN', 'Send Text': 'CORNIFER_PROMPT',
    'Refuse': 'CORNIFER_REFUSE', 'Not Enough': 'CORNIFER_NOT_ENOUGH',
    'Introduce 3': 'CORNIFER_INTRO_1', 'Introduce 2': 'CORNIFER_INTRO_2',
    'Iselda Mention': 'CORNIFER_ISELDA',
}
TRANSITIONS = {
    ('Send Text', 'YES'): 'Geo Pause and GetMap', ('Send Text', 'NO'): 'YN Down',
    ('Enough Geo?', 'ENOUGH'): 'Refuse', ('Enough Geo?', 'NOT ENOUGH'): 'Not Enough',
    ('First Map?', 'YES'): 'Get F Map', ('First Map?', 'NO'): 'Get Map',
    ('Get F Map', 'FINISHED'): 'Map Input', ('Map Input', 'CONVO END'): 'Prompt Down',
    ('Box Up 3', 'FINISHED'): 'Iselda Mention', ('Bought Choice', 'INTRODUCE'): 'Introduce 3',
    ('Bought Choice', 'FINISHED'): 'Area Bought', ('Introduce 3', 'CONVO_FINISH'): 'Introduce 2',
    ('Init', 'FINISHED'): 'Not At Crossroads', ('Check Active', 'DESTROY'): 'Destroy',
    ('Check Active', 'FINISHED'): 'Set Map Price',
}


def _conversation(sc):
    gid = next(g for g, go in sc.gos.items() if go['m_Name'] == OBJECT)
    fsm = next(tree['fsm'] for _cid, (typ, tree) in sc.objects.items()
               if typ == 'PlayMakerFSM' and tree['m_GameObject']['m_PathID'] == gid and tree['fsm']['name'] == FSM)
    return gid, fsm


def _fsm_on(sc, gid, name):
    return next(tree['fsm'] for _cid, (typ, tree) in sc.objects.items()
                if typ == 'PlayMakerFSM' and tree['m_GameObject']['m_PathID'] == gid and tree['fsm']['name'] == name)


def _spoken_keys(state):
    """The literal StartConversation (key, sheet) pairs one state speaks."""
    data = state['actionData']
    out = []
    for i, name in enumerate(data['actionNames']):
        if not name.endswith('CallMethodProper') or not data['actionEnabled'][i]:
            continue
        params = action_parameters(data, i, objects=True)
        method = next(v for k, v in params if k == 'methodName')
        if (method.get('value') if isinstance(method, dict) else method) != 'StartConversation':
            continue
        strings = [v for _k, v in params if isinstance(v, dict) and 'stringValue' in v]
        out.append(tuple(None if s.get('useVariable') else s['stringValue'] for s in strings[:2]))
    return out


def _actions(state, kind):
    data = state['actionData']
    return [action_parameters(data, i) for i, name in enumerate(data['actionNames'])
            if name.endswith(kind) and data['actionEnabled'][i]]


def _value(params, key):
    value = next(v for k, v in params if k == key)
    if isinstance(value, dict):
        return ('$' + value['name']) if value.get('useVariable') else value.get('value')
    return value


def _writes(state):
    return [_value(p, 'boolName') for p in _actions(state, 'SetPlayerDataBool')]


def player_fields():
    """`player_data::NAMES`, name -> field id: the ids the guest's PlayerData store keeps."""
    text = PLAYER_DATA.read_text()
    body = text.split('pub const NAMES: [&str; COUNT] = [', 1)[1].split('];', 1)[0]
    return {name: i for i, name in enumerate(re.findall(r'"([^"]+)"', body))}


def _not_at(states, area):
    """`Not At <area>`: skipped in that area's own scene, otherwise sets its Left Bool when it was encountered."""
    for state in states.values():
        compares = _actions(state, 'StringCompare')
        if len(compares) == 1 and _value(compares[0], 'compareTo') == f'corn_{area}Encountered':
            if (_value(compares[0], 'stringVariable') != '$Encountered Bool'
                    or _value(compares[0], 'equalEvent') != 'FINISHED'
                    or [_value(p, 'boolName') for p in _actions(state, 'PlayerDataBoolTest')] != [f'corn_{area}Encountered']
                    or _writes(state) != [f'corn_{area}Left']):
                raise ValueError(f'Cornifer {state["name"]} no longer turns an encountered {area} mapper into a left one')
            return state['name']
    raise ValueError(f'Cornifer has no Not At state for {area}')


def _site(source, catalog, regions, scene_name, fields):
    scene = next(s for s in regions['scenes'] if s['scene_name'] == scene_name)
    sc = Scene(source, catalog.files[scene_name])
    gid, fsm = _conversation(sc)
    file = catalog.files[scene_name]
    npc = next((n for r in regions['regions'] for n in r.get('npcs', [])
                if n['name'] == OBJECT and n['source'] == f'{file}:{gid}'), None)
    if npc is None:
        raise ValueError(f'{scene_name}\'s Cornifer has no cooked placement (host/npc_sources.py ADMITTED)')
    states = {s['name']: s for s in fsm['states']}
    for (state, event), target in TRANSITIONS.items():
        found = next((t['toState'] for t in states[state]['transitions'] if t['fsmEvent']['name'] == event), None)
        if found != target:
            raise ValueError(f'{scene_name} Cornifer {state} {event} goes to {found}, not {target}')
    for state, key in STATE_KEYS.items():
        spoken = _spoken_keys(states[state])
        if [k for k, _ in spoken] != [key] or spoken[0][1] != 'Cornifer':
            raise ValueError(f'{scene_name} Cornifer {state} no longer speaks Cornifer/{key}: {spoken}')
    variables = fsm_variables(fsm)
    area = variables['Area']
    names = {'map': f'map{area.title()}', 'left': f'corn_{area.lower()}Left',
             'encountered': f'corn_{area.lower()}Encountered'}
    if (variables['Got Map Bool'], variables['Left Bool'], variables['Encountered Bool']) != tuple(names.values()):
        raise ValueError(f'{scene_name} Cornifer sells {variables["Got Map Bool"]} in area {area}')
    for state, field in [('Meet', 'metCornifer'), ('Open map Shop', 'openedMapperShop'),
                         ('Get F Map', 'hasMap'), ('Introduce 3', 'corniferIntroduced'),
                         ('Geo Pause and GetMap', '$Got Map Bool')]:
        if field not in _writes(states[state]):
            raise ValueError(f'{scene_name} Cornifer {state} no longer sets {field}')
    if [_value(p, 'boolName') for p in _actions(states['Check Active'], 'PlayerDataBoolTest')] != ['$Left Bool']:
        raise ValueError(f'{scene_name} Cornifer Check Active no longer reads his Left Bool')
    # Encounter Range: Detect (Trigger2dEvent ENTER), then Set writes $Encountered Bool, which Init copied in.
    range_gid = _child(sc, gid, ENCOUNTER)
    encounter = {s['name']: s for s in _fsm_on(sc, range_gid, 'Encounter')['states']}
    copied = [p for p in _actions(states['Init'], 'SetFsmString') if _value(p, 'fsmName') == 'Encounter']
    if (len(copied) != 1 or _value(copied[0], 'setValue') != '$Encountered Bool'
            or _writes(encounter['Set']) != ['$Encountered Bool']
            or [t['toState'] for t in encounter['Detect']['transitions']] != ['Set']):
        raise ValueError(f'{scene_name} Encounter no longer sets the mapper\'s Encountered Bool on entry')
    box = _trigger(sc, range_gid)
    prices = language.sheet(source, 'Prices')
    sheet_price = int(prices[f'MAP_{area}'])
    # Set Map Price: ConvertIntToFloat, FloatMultiply 0.75, ConvertFloatToInt.
    multiply = _actions(states['Set Map Price'], 'FloatMultiply')
    factor = _value(multiply[0], 'multiplyBy')
    if len(multiply) != 1 or abs(factor - 0.75) > 1e-6:
        raise ValueError(f'{scene_name} Cornifer discounts by {factor}, not 0.75')
    ids = {k: fields.get(v) for k, v in names.items()}
    missing = [names[k] for k, v in ids.items() if v is None]
    if missing:
        raise ValueError(f'game/src/player_data.rs has no field for {missing}')
    return {'scene': scene_name, 'scene_id': scene['scene_id'], 'gid': gid, 'npc': npc, 'area': area,
            'sheet_price': sheet_price, 'multiplier': factor, 'price': int(sheet_price * factor),
            'fields': names, 'ids': ids, 'encounter': box, 'states': states}


def cook():
    from journal import _ascii
    source = Source()
    catalog = Catalog(source)
    regions = json.loads((ROOT / 'data/regions.json').read_text())
    fields = player_fields()
    sites = [_site(source, catalog, regions, name, fields) for name in SITES]
    areas = [site['area'].lower() for site in sites]
    for site in sites:
        site['not_at'] = {area: _not_at(site['states'], area) for area in areas}
    words = language.sheet(source, 'Cornifer')
    prompts = language.sheet(source, 'Prompts')
    ui = language.sheet(source, 'UI')
    advances = font_advances(source)
    pages = {}
    keys = dict(STATE_KEYS)
    for site in sites:
        keys[f'{site["scene"]} Greet'] = f'{site["area"]}_GREET'
        keys[f'{site["scene"]} Bought'] = f'{site["area"]}_BOUGHT'
    for key in keys.values():
        pages[key] = _pages(words[key], advances)
        if not 1 <= len(pages[key]) <= MAX_PAGES:
            raise ValueError(f'Cornifer {key} needs {len(pages[key])} pages')

    def rs_pages(key):
        return '&[' + ','.join('&[' + ','.join(_quote(line) for line in page) + ']' for page in pages[key]) + ']'

    q = lambda v: round(v * 65536)
    rows = []
    for site in sites:
        npc, ids, box = site['npc'], site['ids'], site['encounter']
        rows.append('Site{scene:%d,source:%d,label:%s,marker:[%d,%d],price:%d,map:%d,left:%d,encountered:%d,'
                    'encounter:[%d,%d,%d,%d],greet:%s,bought:%s,map_name:%s}' % (
                        site['scene_id'], site['gid'], _quote(npc['prompt']), q(npc['marker'][0]), q(npc['marker'][1]),
                        site['price'], ids['map'], ids['left'], ids['encountered'], *(q(v) for v in box),
                        rs_pages(f'{site["area"]}_GREET'), rs_pages(f'{site["area"]}_BOUGHT'),
                        # `Get Map`: BuildString MAP_NAME_ + Area, the Map Get Msg's `Convo` (UI sheet).
                        _quote(_ascii(ui[f'MAP_NAME_{site["area"]}']))))
    lines = ['// Generated by host/cornifer.py from the local Windows source; no retail payload is embedded.',
             f'pub static SITES:[Site;{len(sites)}]=[' + ','.join(rows) + '];',
             f'pub static MEET:&[&[&str]]={rs_pages("CORNIFER_MEET")};',
             f'pub static AGAIN:&[&[&str]]={rs_pages("CORNIFER_AGAIN")};',
             f'pub static PROMPT:&[&[&str]]={rs_pages("CORNIFER_PROMPT")};',
             f'pub static REFUSE:&[&[&str]]={rs_pages("CORNIFER_REFUSE")};',
             f'pub static NOT_ENOUGH:&[&[&str]]={rs_pages("CORNIFER_NOT_ENOUGH")};',
             f'pub static INTRO_1:&[&[&str]]={rs_pages("CORNIFER_INTRO_1")};',
             f'pub static INTRO_2:&[&[&str]]={rs_pages("CORNIFER_INTRO_2")};',
             f'pub static ISELDA:&[&[&str]]={rs_pages("CORNIFER_ISELDA")};',
             # Map Update Msg's `Set` (sharedassets7 FSM 663): the bench's map update banner (bench.rs).
             f'pub const MAP_UPDATED:&str={_quote(_ascii(ui["MAP_UPDATED"]))};',
             f'pub const GET_MAP_1:&str={_quote(prompts["GET_MAP_1"])};',
             f'pub const GET_MAP_2:&str={_quote(prompts["GET_MAP_2"])};',
             f'pub const HOLD:&str={_quote(prompts["BUTTON_DESC_HOLD"])};']
    OUTPUT.write_text('\n'.join(lines) + '\n')
    dump(REPORT, {'format': 'HKCORN02',
                  'sites': [{'scene': site['scene'], 'scene_id': site['scene_id'], 'source': site['npc']['source'],
                             'area': site['area'], 'sheet_price': site['sheet_price'], 'multiplier': site['multiplier'],
                             'price': site['price'], 'fields': site['fields'], 'field_ids': site['ids'],
                             'encounter_range': site['encounter'], 'not_at_states': site['not_at']} for site in sites],
                  'keys': keys, 'pages': {k: len(v) for k, v in pages.items()},
                  'sha256': hashlib.sha256(OUTPUT.read_bytes()).hexdigest(),
                  'not_reproduced': ['Talk R/L End clips and the hero look',
                                     'the Hum child\'s Cornifer_Hum loop (the scene has one loop voice; his own '
                                     'AudioSource\'s cornifer_scribbling_loop is the louder of the two and plays)',
                                     'the Map Get Msg banner\'s map icon and its Item Get Effect burst (its text and '
                                     'backboard are drawn, game/src/hud_msg.rs)',
                                     'Not At for the areas the port has no Cornifer in (their Encountered Bools are '
                                     'never set)',
                                     'the Cornifer Card a left mapper leaves behind']})
    print('Cornifer: ' + ', '.join(f'{site["area"]} map for {site["price"]} Geo' for site in sites)
          + f', {sum(len(v) for v in pages.values())} pages', flush=True)


if __name__ == '__main__':
    cook()
