"""The charm catalogue, its equip rules and the effects the port can express.

`host/items.py` already recovers the forty charms' identity: id, sprite name,
notch cost and the four PlayerData fields each one owns. This module is what
P16 steps 2 and 4 to 6 need on top of that, and it cooks a guest table.

Three separate authorities are read rather than assumed.

`UI Charms`, the inventory's own PlayMaker FSM, is the equip contract. `Slot
Open?` refuses to start an equip unless `charmSlotsFilled < charmSlots`, so a
full notch board is never overcharmable. `Check Points` then adds `charmCost_N`
to `charmSlotsFilled` and branches on `filled > slots`. `Overcharm Check` takes
that branch: with `canOvercharm` the equip goes through and `overcharmed` is
set, and without it the attempt is counted, refused, and `Fail Back` gives the
notches back, until the fifth attempt sets `canOvercharm` and breaks through.
Unequipping runs `Return Points` (cost back) and `End Overcharm?`, which clears
`overcharmed` only once `filled <= slots`. `Broken?` refuses the three fragile
charms while their `brokenCharm_N` is set, and `Royal?` refuses 36 in its bound
quest states. Before any of that, `Deactivate UI` and `Set Current Item Num` test
`atBench`: the board can be browsed anywhere, but a charm goes on or comes off only
while resting at a bench, and off a bench `Charm Equip Msg` says so.

The effects come from the assembly and from the two FSMs that own a number:
`HeroController::SoulGain` (11 SOUL a hit, +3 with 20, +8 with 21),
`HeroController::CharmUpdate` (23 raises maxHealth by 2), the serialized
HeroController constants (`INVUL_TIME_STAL`, `RECOIL_DURATION_STAL`,
`GRUB_SOUL_MP`), `Set Slash Damage` (25 multiplies nail damage by 1.5) and
`Fury` (6 multiplies by 1.75 at one mask). The parameter charms (7, 14, 19,
31 to 34, 37) are read from the readers that swap in a charmed value:
HeroController's `Move`, `HeroDash`, `Attack`, `DoAttack` and `RecoilLeft`/
`RecoilRight`, `Spell Control`'s focus states, `Set Spell Cost` and Vengeful
Spirit's `Fireball Control`. A charm whose effect none of these
express is cooked as `Effect::None`; the guest still equips it and spends its
notches, as `UI Charms` refuses only on notches, bench, broken or bound, and
`unimplemented` in the report says which system is missing for each one.
`partial` separates incomplete effects from both groups.

Nothing here embeds retail payload: the generated table carries the localized
strings the same way `data/read_points.rs` and `data/npc_lines.rs` already do,
and the report goes to .hkpsx.
"""
import hashlib, json, math, re, sys
from pathlib import Path

import dnfile
from dncil.cil.body.reader import read_method_body_from_bytes
from dncil.clr.token import Token
from PIL import Image

import items
import rustsrc
import language
from combat import ticks
from cook import native_sprite
from focus import action_fields
from materials import quantize_alpha_coverage
from read_points import wrap_page
from source import ROOT, dump

CHARMS = items.CHARMS
# The board's right-hand column, as the source's `Charms` pane has it: the chosen charm's cost,
# its picture, its name and its description centred in a column beside the grid. The column is
# `COL_W` texels wide and the description is wrapped to it; the longest of the forty needs ten
# lines at this width (measured over all forty, not chosen), and the guest draws a blank line
# between paragraphs at `BLANK_PITCH` rather than a full line.
DESC_WIDTH = 130
DESC_LINES = 11
# The board is a grid like the source's `Collected Charms`: ten charms to a row, the rows staggered
# (BB 1..40 of the source's Charms/Backboards sit 1.5 units apart, every second row 0.9 further in).
GRID_COLS = 10
SHEET_PX = 64
# Charm ids the source treats specially, asserted against the FSM below rather
# than trusted from here.
FRAGILE = (23, 24, 25)
BOUND = 36

# The panel geometry, in the units the guest draws in. The description's line
# pitch and the cooked font strip's glyph box are what everything else is
# measured against; `panel_layout` derives the rest, because the icon size is
# whatever the leftover scanlines allow rather than a number chosen here.
DESC_PITCH = 13
BLANK_PITCH = 6
GLYPH_PX = 14
SCREEN_LINES = 240
# What the board keeps clear of the screen edge.
PANEL_MARGIN = 4
# The column beside the grid: x of its left edge and width, the cost circles, the picture
# (a charm's 16 texel icon drawn at twice the size) and the rows under them.
COL_X = 186
COL_W = 130
BIG_PX = 32
# Icon sizes the measurement below costs out. The panel takes the largest one
# it can seat; nothing here picks a number to make a budget work.
ICON_SIZES = (16, 24, 32)
# x320..335 y488..491, out of the fourteen rows host/shade.py reserved at y482.
# The Shade uses two and the Knight's ability clips reserve four, so these are
# the next four free; y492 went to the hit flash and y493..494 to host/props.py
# since (tests/test_clut_rows.py keeps the count). That block sits
# outside the per-view CLUT banks, which is why these four cost no texture slot
# in any view. docs/BUDGET.md carries the split.
ICON_CLUT = (320, 488, 16, 1)
# Icons sharing one resident palette. Fewer per row is better colour and more
# CLUT rows; forty over four rows is what the free block affords.
ICONS_PER_PALETTE = 10
# The animation slot caps a single upload, as it does for the Shade.
SLOT_BYTES = 2048


def advances():
    """The guest's glyph advances, from the strip `host/read_points.py` cooked.

    The charm panel draws with the same Perpetua strip as the tablet reader, so
    wrapping has to use the same table. Re-deriving it here would mean loading
    the font a second time and risking a different answer than the one the
    guest actually draws with, so the cooked table is the authority.
    """
    try:
        table = rustsrc.const_ints(ROOT / 'data/read_points.rs', 'ADVANCES')
    except KeyError:
        raise AssertionError('data/read_points.rs no longer carries the glyph advances') from None
    assert len(table) == 95 and all(1 <= v <= 13 for v in table), 'unexpected advance table'
    return table


def _short(name):
    return name.rsplit('.', 1)[-1]


def _fsm_named(source, name):
    """One PlayMakerFSM by name in resources.assets, refusing an ambiguous match."""
    file = source.file('resources.assets')
    needle = name.encode('utf8')
    found = []
    for o in file.objects.values():
        if o.type.name != 'MonoBehaviour' or needle not in o.get_raw_data():
            continue
        if source.typename(o) != 'PlayMakerFSM':
            continue
        fsm = source.read(o)['fsm']
        if fsm['name'] == name:
            found.append((o, fsm))
    assert len(found) == 1, f'{len(found)} FSMs named {name!r}'
    return found[0]


def _states(fsm):
    return {s['name']: s for s in fsm['states']}


def _actions(state, kind):
    d = state['actionData']
    return [action_fields(d, i) for i, n in enumerate(d['actionNames'])
            if _short(n) == kind and d['actionEnabled'][i]]


def _plain(value):
    """A PlayMaker scalar that must be a literal, not a variable reference."""
    assert isinstance(value, dict) and not value.get('useVariable'), f'{value} is not a literal'
    return value['value']


def _named(value):
    """The variable a PlayMaker field names, or its literal when it names none."""
    if isinstance(value, dict) and 'useVariable' in value:
        return value['name'] if value['useVariable'] else value['value']
    return value


def equip_rules(source):
    """The equip, overcharm and refusal contract, read out of `UI Charms`."""
    _, fsm = _fsm_named(source, 'UI Charms')
    states = _states(fsm)

    def compare(state, first, second):
        a = _actions(states[state], 'IntCompare')
        assert len(a) == 1, f'{state} no longer holds one IntCompare'
        assert _named(a[0]['integer1']) == first and _named(a[0]['integer2']) == second, \
            f'{state} no longer compares {first} against {second}'
        return a[0]

    # Gate: an equip may only start while at least one notch is open, and the
    # test cancels on equal as well as greater, so a full board never overcharms.
    gate = compare('Slot Open?', 'Notches Filled', 'Notches')
    assert gate['equal'] == 'CANCEL' and gate['greaterThan'] == 'CANCEL' and not gate['lessThan'], \
        'Slot Open? no longer refuses a full notch board'

    # Spend: the charm's own cost is added before the overcharm branch is taken.
    spend = _actions(states['Check Points'], 'PlayerDataIntAdd')
    assert len(spend) == 1 and _named(spend[0]['intName']) == 'charmSlotsFilled' \
        and _named(spend[0]['amount']) == 'Notch Cost', 'Check Points no longer spends the notch cost'
    over = compare('Check Points', 'Notches Filled', 'Notches')
    assert over['greaterThan'] == 'OVER' and not over['equal'] and not over['lessThan'], \
        'Check Points no longer takes the overcharm branch only above the notch count'

    # Overcharm: allowed outright once canOvercharm is set; otherwise counted,
    # refused twice, cracked twice and broken through on the fifth attempt.
    check = states['Overcharm Check']
    allowed = _actions(check, 'PlayerDataBoolTest')
    assert len(allowed) == 1 and _named(allowed[0]['boolName']) == 'canOvercharm' \
        and allowed[0]['isTrue'] == 'OVERCHARM' and not allowed[0]['isFalse'], \
        'Overcharm Check no longer gates on canOvercharm'
    step = _actions(check, 'IntAdd')
    assert len(step) == 1 and _named(step[0]['intVariable']) == 'Overcharm Attempts' \
        and _plain(step[0]['add']) == 1, 'Overcharm Check no longer counts one attempt'
    refuse = _actions(check, 'IntCompare')
    assert len(refuse) == 1 and _named(refuse[0]['integer1']) == 'Overcharm Attempts' \
        and refuse[0]['equal'] == 'CANCEL' and refuse[0]['lessThan'] == 'CANCEL', \
        'Overcharm Check no longer cancels the early attempts'
    quiet_attempts = _plain(refuse[0]['integer2'])
    switches = _actions(check, 'IntSwitch')
    thresholds = {}
    for switch in switches:
        assert _named(switch['intVariable']) == 'Overcharm Attempts'
        fields = [v for k, v in switch.items() if k != 'intVariable']
        values = [_plain(v) for v in fields if isinstance(v, dict)]
        events = [v for v in fields if isinstance(v, str)]
        assert len(values) == 1 and len(events) == 1, 'Overcharm Check switch shape changed'
        thresholds[values[0]] = events[0]
    assert set(thresholds.values()) == {'OVERCHARM CRACK 1', 'OVERCHARM CRACK 2', 'OVERCHARM BREAK'}, \
        f'Overcharm Check no longer cracks then breaks: {thresholds}'
    break_attempt = next(k for k, v in thresholds.items() if v == 'OVERCHARM BREAK')
    unlock = _actions(states['Break'], 'SetPlayerDataBool')
    assert len(unlock) == 1 and _named(unlock[0]['boolName']) == 'canOvercharm' \
        and _plain(unlock[0]['value']) is True, 'Break no longer unlocks overcharming'
    mark = _actions(states['Set Overcharm'], 'SetPlayerDataBool')
    assert any(_named(a['boolName']) == 'overcharmed' and _plain(a['value']) is True for a in mark), \
        'Set Overcharm no longer marks the save overcharmed'

    # Refusal refund: Fail Back negates the cost it just spent and gives it back.
    refund = _actions(states['Fail Back'], 'PlayerDataIntAdd')
    assert len(refund) == 1 and _named(refund[0]['intName']) == 'charmSlotsFilled' \
        and _named(refund[0]['amount']) == 'Notch Cost', 'Fail Back no longer refunds the notch cost'

    # Unequip: the same cost comes back, then overcharm ends once it fits again.
    ret = _actions(states['Return Points'], 'PlayerDataIntAdd')
    assert len(ret) == 1 and _named(ret[0]['intName']) == 'charmSlotsFilled' \
        and _named(ret[0]['amount']) == 'Notch Cost', 'Return Points no longer refunds the notch cost'
    end = compare('End Overcharm?', 'Notches Filled', 'Notches')
    assert end['equal'] == 'END' and end['lessThan'] == 'END' and end['greaterThan'] == 'OVERCHARM', \
        'End Overcharm? no longer clears overcharm only once the notches fit'
    clear = _actions(states['End Overcharm'], 'SetPlayerDataBool')
    assert len(clear) == 1 and _named(clear[0]['boolName']) == 'overcharmed' \
        and _plain(clear[0]['value']) is False, 'End Overcharm no longer clears the flag'

    # Refusals that are about the charm rather than the notches.
    fragile = sorted(_plain(a['int2']) for a in _actions(states['Broken?'], 'IntTestToBool'))
    assert tuple(fragile) == FRAGILE, f'the fragile charms are now {fragile}'
    broken = {_named(a['boolName']) for a in _actions(states['Broken?'], 'GetPlayerDataBool')}
    assert broken == {f'brokenCharm_{n}' for n in FRAGILE}, 'Broken? no longer reads the fragile flags'
    # The bench: `Deactivate UI` (UI CONFIRM on a collected charm) and `Set Current Item Num`
    # (UI CONFIRM on a worn one) both test `atBench` before anything else moves, so equipping and
    # unequipping need a bench and browsing does not. Off the bench the first sends `NOT BENCH`
    # to `Bench Reminder`, which raises `Charm Equip Msg`; the second cancels without a word.
    # `Equip Prompt` puts the Equip/Unequip prompt off screen (y -50) away from a bench.
    def bench_test(state):
        test = [a for a in _actions(states[state], 'PlayerDataBoolTest') if _named(a['boolName']) == 'atBench']
        assert len(test) == 1, f'{state} no longer tests atBench once'
        return test[0]
    collected = bench_test('Deactivate UI')
    assert collected['isFalse'] == 'NOT BENCH' and not collected['isTrue'], \
        'Deactivate UI no longer refuses an equip away from a bench'
    assert ('NOT BENCH', 'Bench Reminder') in {(t['fsmEvent']['name'], t['toState'])
                                               for t in states['Deactivate UI']['transitions']}
    assert _actions(states['Bench Reminder'], 'CreateObject'), 'Bench Reminder no longer raises its message'
    worn = bench_test('Set Current Item Num')
    assert worn['isFalse'] == 'CANCEL' and not worn['isTrue'], \
        'Set Current Item Num no longer refuses an unequip away from a bench'
    prompt = bench_test('Equip Prompt')
    assert prompt['isFalse'] == 'FINISHED' and not prompt['isTrue'], 'Equip Prompt no longer hides the prompt'
    royal = _actions(states['Royal?'], 'IntCompare')
    assert len(royal) == 1 and _named(royal[0]['integer1']) == 'Current Item Number' \
        and _plain(royal[0]['integer2']) == BOUND, f'Royal? no longer guards charm {BOUND}'
    return {
        'fsm': 'UI Charms',
        'equip_requires_open_notch': 'charmSlotsFilled < charmSlots',
        'spend': 'charmSlotsFilled += charmCost_N',
        'overcharm_when': 'charmSlotsFilled > charmSlots',
        'overcharm_allowed_by': 'canOvercharm',
        'refused_attempts_before_first_crack': quiet_attempts,
        'attempt_events': {str(k): v for k, v in sorted(thresholds.items())},
        'overcharm_break_attempt': break_attempt,
        'refund_on_refusal': 'charmSlotsFilled -= charmCost_N',
        'unequip': 'charmSlotsFilled -= charmCost_N, then overcharmed = charmSlotsFilled > charmSlots',
        'fragile_charms': list(FRAGILE),
        'bound_charm': BOUND,
        'equip_requires': 'atBench',
        'not_at_bench': 'Bench Reminder raises Charm Equip Msg; the Equip prompt is off screen',
    }


def bench_reminder(source, table):
    """`Charm Equip Msg`'s line, wrapped to the description column it stands in.

    `Bench Reminder` raises that prefab, whose FSM reads its text with GetLanguageString;
    the sheet and key are read from there rather than named here.
    """
    file = source.file('resources.assets')
    found = set()
    for o in file.objects.values():
        if o.type.name != 'MonoBehaviour' or b'Charm Equip Msg' not in o.get_raw_data():
            continue
        if source.typename(o) != 'PlayMakerFSM':
            continue
        tree = source.read(o)
        owner = file.objects[tree['m_GameObject']['m_PathID']].read_typetree()['m_Name']
        # `Bound Charm Msg` carries a copy of the same FSM under the same name.
        if tree['fsm']['name'] != 'Charm Equip Msg' or owner != 'Charm Equip Msg':
            continue
        fsm = tree['fsm']
        reads = [a for s in fsm['states'] for a in _actions(s, 'GetLanguageString')]
        assert len(reads) == 1, f'Charm Equip Msg reads {len(reads)} strings'
        found.add((_named(reads[0]['sheetName']), _named(reads[0]['convName'])))
    assert len(found) == 1, f'the Charm Equip Msg prefab reads {sorted(found)}'
    sheet, key = found.pop()
    pages = wrap_page(language.sheet(source, sheet)[key], table, DESC_WIDTH, DESC_LINES)
    assert len(pages) == 1, f'{sheet}/{key} needs {len(pages)} panels'
    return {'sheet': sheet, 'key': key, 'lines': pages[0]}


def _method_bodies(assembly, wanted):
    """CIL for named `Type::Method` pairs, with each operand already resolved."""
    pe = dnfile.dnPE(str(assembly))
    tables = pe.net.mdtables
    def operand(value):
        if not isinstance(value, Token):
            return value
        if value.table == 0x70:
            return pe.net.user_strings.get(value.rid).value
        table = tables.tables.get(value.table)
        if not table:
            return value
        row = table.rows[value.rid - 1]
        return str(getattr(row, 'Name', getattr(row, 'TypeName', value)))
    out = {}
    for typ in tables.TypeDef.rows:
        for ref in typ.MethodList:
            method = ref.row
            key = (str(typ.TypeName), str(method.Name))
            if key not in wanted or not method.Rva:
                continue
            body = read_method_body_from_bytes(pe.get_data(method.Rva, 100000))
            out[key] = [(i.opcode.name, operand(i.operand)) for i in body.instructions]
    missing = wanted - set(out)
    assert not missing, f'the assembly lost {missing}'
    return out


_LOAD = {f'ldc.i4.{n}': n for n in range(9)}


def _literal(instruction):
    op, operand = instruction
    if op in _LOAD:
        return _LOAD[op]
    if op in ('ldc.i4', 'ldc.i4.s'):
        return int(operand)
    return None


def soul_per_hit_charms(bodies):
    """The SOUL a nail hit grants, and what 20 and 21 add, from `SoulGain`, for both arms.

    Below `maxMP` it charges 11 and with the vessel full it charges 6, which
    `AddMPCharge` then puts in the reserve vessels; each arm adds its own pair
    of charm bonuses. A literal straight after `ldloc` is a bonus for the charm
    last tested; any other literal starts an arm.
    """
    body = bodies[('HeroController', 'SoulGain')]
    arms, charm = [], None
    for i, instruction in enumerate(body):
        op, operand = instruction
        if op == 'ldfld' and isinstance(operand, str):
            match = re.fullmatch(r'equippedCharm_(\d+)', operand)
            charm = int(match.group(1)) if match else charm
            continue
        value = _literal(instruction)
        if value is None:
            continue
        if body[i - 1][0].startswith('ldloc'):
            assert arms and charm not in arms[-1][1], f'SoulGain bonus {value} has no arm'
            arms[-1][1][charm] = value
        else:
            arms.append((value, {}))
            charm = None
    assert [a[0] for a in arms] == [11, 6], f'SoulGain arms now charge {[a[0] for a in arms]}'
    assert arms[0][1] == {20: 3, 21: 8} and arms[1][1] == {20: 2, 21: 6}, f'SoulGain charm bonuses are now {arms}'
    (base, bonuses), (reserve_base, reserve_bonuses) = arms
    return base, bonuses, reserve_base, reserve_bonuses


def fragile_heart_bonus(bodies):
    """The masks charm 23 adds, from `CharmUpdate`'s maxHealthBase arithmetic."""
    body = bodies[('HeroController', 'CharmUpdate')]
    start = next(i for i, (op, operand) in enumerate(body)
                 if op == 'ldfld' and operand == 'equippedCharm_23')
    window = body[start:start + 20]
    assert any(op == 'ldfld' and operand == 'brokenCharm_23' for op, operand in window), \
        'CharmUpdate no longer skips a broken charm 23'
    base = next(i for i, (op, operand) in enumerate(window)
                if op == 'ldfld' and operand == 'maxHealthBase')
    bonus = _literal(window[base + 1])
    assert window[base + 2][0] == 'add' and window[base + 3][1] == 'maxHealth' and bonus == 2, \
        f'charm 23 no longer adds a literal 2 to maxHealthBase ({bonus})'
    return bonus


def blue_health(bodies):
    """Lifeblood Heart's and Lifeblood Core's masks: `PlayerData.UpdateBlueHealth` zeroes `healthBlue`, then adds a
    literal for each worn (`equippedCharm_8`, `equippedCharm_9`). The hero calls it from `CharmUpdate` and
    `MaxHealth` (a bench rest, a respawn)."""
    body = bodies[('PlayerData', 'UpdateBlueHealth')]
    adds = {}
    for i, (op, operand) in enumerate(body):
        if op == 'ldfld' and operand in ('equippedCharm_8', 'equippedCharm_9'):
            window = body[i:i + 8]
            value = next(_literal(w) for w in window if _literal(w) is not None)
            assert any(op == 'stfld' and operand == 'healthBlue' for op, operand in window), \
                f'UpdateBlueHealth no longer adds to healthBlue for {operand}'
            adds[int(operand.rsplit('_', 1)[1])] = value
    assert sorted(adds) == [8, 9], f'UpdateBlueHealth no longer reads charms 8 and 9 ({adds})'
    return adds


def _multiplier(state, name):
    """The one distinct damage multiplier a state applies, however it writes it."""
    values = [_plain(a['multiplyBy']) for a in _actions(state, 'FloatMultiply')] \
        + [_plain(a['setValue']) for a in _actions(state, 'SetFsmFloat')
           if _named(a['variableName']) == 'Multiplier' and _plain(a['setValue']) != 1.0]
    assert values and len(set(values)) == 1, f'{name} multipliers are {values}'
    return values[0]


def nail_multipliers(source):
    """Charm 25's nail multiplier and charm 6's low-health multiplier."""
    _, slash = _fsm_named(source, 'Set Slash Damage')
    modifier = _states(slash)['Glass Attack Modifier']
    guards = _actions(modifier, 'PlayerDataBoolTrueAndFalse')
    assert len(guards) == 1 and _named(guards[0]['trueBool']) == 'equippedCharm_25' \
        and _named(guards[0]['falseBool']) == 'brokenCharm_25', \
        'Set Slash Damage no longer gates the nail multiplier on an unbroken charm 25'
    strength = _multiplier(modifier, 'Set Slash Damage/Glass Attack Modifier')
    # Fury writes its multiplier into every slash's damages_enemy FSM from
    # `Activate`, and keeps its own gate in `Check HP`.
    _, fsm = _fsm_named(source, 'Fury')
    fury = _multiplier(_states(fsm)['Activate'], 'Fury/Activate')
    check = _states(fsm)['Check HP']
    gate = _actions(check, 'PlayerDataBoolTest')
    assert any(_named(a['boolName']) == 'equippedCharm_6' and a['isFalse'] == 'CANCEL' for a in gate), \
        'Fury no longer gates on charm 6'
    health = _actions(check, 'IntCompare')
    assert len(health) == 1 and _named(health[0]['integer1']) == 'HP' \
        and _plain(health[0]['integer2']) == 1 and health[0]['equal'] == 'FURY', \
        'Fury no longer triggers at exactly one mask'
    return {'fragile_strength': strength, 'fury_of_the_fallen': fury, 'fury_at_health': 1}


def hero_constants(source):
    """HeroController's serialized scalars, ahead of its runtime state block."""
    from UnityPy.helpers import TypeTreeHelper
    file = source.file('resources.assets')
    hero = next(o for o in file.objects.values()
                if o.type.name == 'MonoBehaviour' and source.typename(o) == 'HeroController')
    node = hero._get_typetree_node()
    children = node.m_Children
    node.m_Children = children[:next(i for i, n in enumerate(children) if n.m_Name == 'hero_state')]
    boost = TypeTreeHelper.read_typetree_boost
    try:
        TypeTreeHelper.read_typetree_boost = None
        values = hero.read_typetree(nodes=node, check_read=False)
    finally:
        TypeTreeHelper.read_typetree_boost = boost
        node.m_Children = children
    return hero, values


def stalwart_shell(constants):
    """Charm 4's damage timings, in the same form `host/actors.py` cooks the base.

    `HeroController::Update` swaps RECOIL_DURATION for RECOIL_DURATION_STAL and
    StartRecoil swaps INVUL_TIME for INVUL_TIME_STAL, so the charm's ticks are
    the base formulas with the charmed constant substituted. Keeping the same
    formula means the charm and the base can never disagree about the freeze
    frame `DAMAGE_FREEZE_DOWN` contributes.
    """
    for field in ('INVUL_TIME', 'INVUL_TIME_STAL', 'RECOIL_DURATION', 'RECOIL_DURATION_STAL',
                  'DAMAGE_FREEZE_DOWN'):
        value = constants[field]
        assert math.isfinite(value) and value > 0, f'invalid HeroController scalar {field}'
    assert constants['INVUL_TIME_STAL'] > constants['INVUL_TIME'], 'charm 4 no longer lengthens invulnerability'
    assert constants['RECOIL_DURATION_STAL'] < constants['RECOIL_DURATION'], 'charm 4 no longer shortens recoil'
    down = constants['DAMAGE_FREEZE_DOWN']
    return {
        'invulnerable_ticks': ticks(constants['INVUL_TIME_STAL'] + down),
        # HazardRespawn passes INVUL_TIME * 2 whatever is equipped; the charm is read by StartRecoil only.
        'hazard_invulnerable_ticks': ticks(constants['INVUL_TIME'] * 2 + down),
        'recoil_ticks': ticks(constants['RECOIL_DURATION_STAL']),
        'base_invulnerable_ticks': ticks(constants['INVUL_TIME'] + down),
        'base_recoil_ticks': ticks(constants['RECOIL_DURATION']),
    }


def grubsong(bodies, constants):
    """Charm 3's SOUL on damage, and the amount charm 35 raises it to."""
    body = bodies[('HeroController', 'TakeDamageCharmEffects')]
    charms = [int(m.group(1)) for op, operand in body if op == 'ldfld' and isinstance(operand, str)
              for m in [re.fullmatch(r'equippedCharm_(\d+)', operand)] if m]
    assert charms == [3, 35], f'TakeDamageCharmEffects now reads {charms}'
    fields = [operand for op, operand in body if op == 'ldfld' and operand in
              ('GRUB_SOUL_MP', 'GRUB_SOUL_MP_COMBO')]
    assert fields == ['GRUB_SOUL_MP', 'GRUB_SOUL_MP_COMBO'], 'the Grubsong constants moved'
    alone, combo = constants['GRUB_SOUL_MP'], constants['GRUB_SOUL_MP_COMBO']
    assert isinstance(alone, int) and isinstance(combo, int) and 0 < alone < combo, \
        f'unexpected Grubsong constants {alone}/{combo}'
    return {'alone': alone, 'combo': combo, 'combo_charm': 35}


def _charm_reads(body):
    """The `equippedCharm_N` ids a method body reads, in order."""
    return [int(m.group(1)) for op, operand in body if op == 'ldfld' and isinstance(operand, str)
            for m in [re.fullmatch(r'equippedCharm_(\d+)', operand)] if m]


def _field_after_charm(body, charm, fields):
    """The first of `fields` a body loads after it tests `equippedCharm_<charm>`."""
    start = next(i for i, (op, operand) in enumerate(body)
                 if op == 'ldfld' and operand == f'equippedCharm_{charm}')
    return next(operand for op, operand in body[start:] if op == 'ldfld' and operand in fields)


def baldur_shell(defaults, bodies):
    """Reject a source whose shield capacity or TakeDamage gate changed."""
    reset = bodies[('PlayerData', 'MaxHealth')]
    hits = [_literal(reset[i - 1]) for i, op in enumerate(reset) if op == ('stfld', 'blockerHits')]
    assert hits == [defaults['blockerHits']] == [4], 'Baldur Shell capacity changed'
    take = bodies[('HeroController', 'TakeDamage')]
    begin = take.index(('ldfld', 'equippedCharm_5'))
    end = take.index(('ldstr', 'HeroCtrl-TookBlockerHit'), begin)
    gate = take[begin:end]
    branches = [op.removesuffix('.s') for op, _ in gate if op.startswith('b')]
    assert branches == ['brfalse', 'ble', 'bne.un', 'brfalse', 'brtrue'], 'Baldur Shell branch changed'
    assert [v for op, v in gate if op == 'ldfld'] == [
        'equippedCharm_5', 'playerData', 'blockerHits', 'cState', 'focusing'
    ] and [_literal(i) for i in gate if _literal(i) is not None] == [0, 1], 'Baldur Shell gate changed'
    return {'blocker_hits': hits[0], 'hazard_type': 1}


def movement_charms(bodies, constants):
    """Sprintmaster, Dashmaster and Quick Slash: HeroController constants each
    reader swaps in when it finds the charm worn.

    `Move` tests 37, then onGround, then 31 for `RUN_SPEED_CH_COMBO`, and
    falls back to 37 alone for `RUN_SPEED_CH`; in the air it always runs at
    `RUN_SPEED`. `HeroDash` arms `DASH_COOLDOWN_CH` with 31 (its other read of
    31 is the down dash, which the port has no state for). `Attack` and
    `DoAttack` take `ATTACK_DURATION_CH` and `ATTACK_COOLDOWN_TIME_CH` with 32.
    Ticks follow the base cook: `round` for the dash cooldown (host/cook.py)
    and `ticks` for the attack (host/combat.py), so a charm and its base can
    never disagree by a rounding rule.
    """
    move = bodies[('HeroController', 'Move')]
    assert _charm_reads(move) == [37, 31, 37], f'Move now reads {_charm_reads(move)}'
    speeds = [operand for op, operand in move if op == 'ldfld' and operand in
              ('RUN_SPEED', 'RUN_SPEED_CH', 'RUN_SPEED_CH_COMBO')]
    assert speeds == ['RUN_SPEED_CH_COMBO', 'RUN_SPEED_CH', 'RUN_SPEED'], f'Move speeds {speeds}'
    on_ground = [i for i, (op, operand) in enumerate(move) if operand == 'onGround']
    first_37 = next(i for i, (op, operand) in enumerate(move) if operand == 'equippedCharm_37')
    assert any(i > first_37 for i in on_ground), 'Sprintmaster no longer needs the ground'
    dash = bodies[('HeroController', 'HeroDash')]
    assert 31 in _charm_reads(dash)
    cooldowns = [operand for op, operand in dash if op == 'ldfld' and operand in ('DASH_COOLDOWN', 'DASH_COOLDOWN_CH')]
    assert cooldowns == ['DASH_COOLDOWN_CH', 'DASH_COOLDOWN'], f'HeroDash cooldowns {cooldowns}'
    assert _field_after_charm(bodies[('HeroController', 'Attack')], 32,
                              ('ATTACK_DURATION', 'ATTACK_DURATION_CH')) == 'ATTACK_DURATION_CH'
    assert _field_after_charm(bodies[('HeroController', 'DoAttack')], 32,
                              ('ATTACK_COOLDOWN_TIME', 'ATTACK_COOLDOWN_TIME_CH')) == 'ATTACK_COOLDOWN_TIME_CH'
    for name in ('RUN_SPEED_CH', 'RUN_SPEED_CH_COMBO', 'DASH_COOLDOWN_CH', 'ATTACK_DURATION_CH',
                 'ATTACK_COOLDOWN_TIME_CH'):
        assert math.isfinite(constants[name]) and constants[name] > 0, f'invalid {name}'
    assert constants['RUN_SPEED'] < constants['RUN_SPEED_CH'] < constants['RUN_SPEED_CH_COMBO']
    assert constants['DASH_COOLDOWN_CH'] < constants['DASH_COOLDOWN']
    return {
        'sprintmaster': {'alone': round(constants['RUN_SPEED_CH'] * 65536),
                         'combo': round(constants['RUN_SPEED_CH_COMBO'] * 65536), 'combo_charm': 31,
                         'units_per_second': [constants['RUN_SPEED_CH'], constants['RUN_SPEED_CH_COMBO']]},
        'dashmaster_cooldown_ticks': round(constants['DASH_COOLDOWN_CH'] * 60),
        'quick_slash': {'duration': ticks(constants['ATTACK_DURATION_CH']),
                        'cooldown': ticks(constants['ATTACK_COOLDOWN_TIME_CH'])},
    }


def fragile_greed(bodies):
    """Charm 24's Geo, from `HealthManager::Die`.

    While `equippedCharm_24` is set and `brokenCharm_24` is not, each of the three
    drop counts (small, medium, large) gains `Mathf.CeilToInt(n * 0.2f)` before
    the coins are flung, so the extra coins are more coins of the same size. The
    guest has no floats: the multiplier is the small rational it stands for, and
    the ceiling is integer arithmetic, checked here against float32 for every
    count a u16 can hold.
    """
    import struct
    body = bodies[('HealthManager', 'Die')]
    start = next(i for i, (op, operand) in enumerate(body)
                 if op == 'ldfld' and operand == 'equippedCharm_24')
    assert body[start + 1][0].startswith('brfalse') and body[start + 4] == ('ldfld', 'brokenCharm_24') \
        and body[start + 5][0].startswith('brtrue'), 'Die no longer gates charm 24 on it being unbroken'
    # Three times `n = n + CeilToInt((float)n * m)`: ldloc, ldloc, conv.r4, ldc.r4, mul, call, add, stloc.
    window = body[start + 6:start + 6 + 3 * 8]
    multipliers = []
    for k in range(3):
        step = window[8 * k:8 * k + 8]
        ops = [op for op, _ in step]
        local = {str(step[i][1]) for i in (0, 1, 7)}
        assert ops[2:7] == ['conv.r4', 'ldc.r4', 'mul', 'call', 'add'] and step[5][1] == 'CeilToInt' \
            and ops[0].startswith('ldloc') and ops[1].startswith('ldloc') and ops[7].startswith('stloc') \
            and len(local) == 1, f'Die no longer adds CeilToInt(n * m) to drop count {k}'
        multipliers.append(step[3][1])
    assert len(set(multipliers)) == 1, f'the three drop sizes now differ: {multipliers}'
    numerator, denominator = _ratio(multipliers[0])
    f32 = lambda v: struct.unpack('<f', struct.pack('<f', v))[0]
    m = f32(multipliers[0])
    for n in range(1 << 16):
        assert math.ceil(f32(f32(n) * m)) == (n * numerator + denominator - 1) // denominator, \
            f'ceil({n} * {m}) is not integer arithmetic'
    return {'multiplier': multipliers[0], 'numerator': numerator, 'denominator': denominator}


def steady_body(bodies):
    """Charm 14: `RecoilLeft` and `RecoilRight` return before arming a recoil.

    Their only charm read is 14, on the early-return chain ahead of
    `recoilingLeft`/`recoilingRight` being set, so the nail recoil is zero ticks.
    """
    for side in ('RecoilLeft', 'RecoilRight'):
        body = bodies[('HeroController', side)]
        assert _charm_reads(body) == [14], f'{side} now reads {_charm_reads(body)}'
        test = next(i for i, (op, operand) in enumerate(body) if operand == 'equippedCharm_14')
        assert body[test + 1][0].startswith('brtrue'), f'{side} no longer skips on charm 14'
    return 0


def focus_charms(source):
    """Quick Focus and Deep Focus from `Spell Control`, the FSM host/focus.py
    already cooks the base drain from.

    `Set Focus Speed` sets `Time Per MP Drain` to the UnCH value and, with 7,
    to the CH value; `Deep Focus Speed` then multiplies it with 34; `Set HP
    Amount` heals 1, or 2 with 34.
    """
    from superdash import _fsm
    from focus import fsm_variables
    fsm = _fsm(source, 'Spell Control')
    states = _states(fsm)
    variables = fsm_variables(fsm)
    quick = _actions(states['Set Focus Speed'], 'SetFloatValue')
    assert [_named(a['floatValue']) for a in quick] == ['Time Per MP Drain UnCH', 'Time Per MP Drain CH']
    gate = _actions(states['Set Focus Speed'], 'PlayerDataBoolTest')
    assert len(gate) == 1 and _named(gate[0]['boolName']) == 'equippedCharm_7' and gate[0]['isFalse'] == 'FINISHED'
    deep = states['Deep Focus Speed']
    gate = _actions(deep, 'PlayerDataBoolTest')
    assert len(gate) == 1 and _named(gate[0]['boolName']) == 'equippedCharm_34' and gate[0]['isFalse'] == 'FINISHED'
    multiply = _actions(deep, 'FloatMultiply')
    assert len(multiply) == 1 and _named(multiply[0]['floatVariable']) == 'Time Per MP Drain'
    heal = states['Set HP Amount']
    gate = _actions(heal, 'PlayerDataBoolTest')
    assert len(gate) == 1 and _named(gate[0]['boolName']) == 'equippedCharm_34' and gate[0]['isFalse'] == 'FINISHED'
    heals = [_plain(a['intValue']) for a in _actions(heal, 'SetIntValue')]
    assert len(heals) == 2 and heals[0] == 1, f'Set HP Amount writes {heals}'
    numerator, denominator = _ratio(_plain(multiply[0]['multiplyBy']))
    drain = variables['Time Per MP Drain CH']
    return {
        'quick_focus_drain_us': round(drain * 1_000_000), 'quick_focus_seconds': drain,
        'deep_focus': {'numerator': numerator, 'denominator': denominator, 'heal': heals[1],
                       'multiplier': _plain(multiply[0]['multiplyBy'])},
    }


SLASH_OBJECTS = ('Slash', 'Alt Slash', 'Up Slash', 'Down Slash', 'WallSlash')


def slash_size(source, bodies):
    """Charms 13 and 18: `Slash Size Modifiers` and `NailSlash::StartSlash`.

    The Knight's FSM sends `SetMantis` for 13 and `SetLongnail` for 18 to every
    NailSlash, each with the charm's equipped bool, and StartSlash multiplies
    the serialized `scale` into `Transform.localScale` by 1.4 with both, else
    by the one that is set. The collider and the slash art both scale about
    the slash transform's own position, so the guest needs each slash's pivot
    beside the cooked polygon: `nail_pivots` returns those.
    """
    _, fsm = _fsm_named(source, 'Slash Size Modifiers')
    states = _states(fsm)
    for check, charm, method, on, off in (('Check Mantis', 13, 'SetMantis', 'Equipped', 'Unequipped'),
                                          ('Check Longnail', 18, 'SetLongnail', 'Equipped 2', 'Unequipped 2')):
        gate = _actions(states[check], 'PlayerDataBoolTest')
        assert len(gate) == 1 and _named(gate[0]['boolName']) == f'equippedCharm_{charm}' \
            and gate[0]['isTrue'] == 'EQUIPPED' and gate[0]['isFalse'] == 'UNEQUIPPED', \
            f'Slash Size Modifiers no longer gates {method} on charm {charm}'
        for state, value in ((on, 1), (off, 0)):
            sends = _actions(states[state], 'SendMessage')
            calls = {(_named(a['gameObject']['gameObject']), a['functionCall']['FunctionName'],
                      _named(a['functionCall']['BoolParameter'])) for a in sends}
            assert calls == {(name, method, value) for name in SLASH_OBJECTS}, f'{state} sends {calls}'
    body = bodies[('NailSlash', 'StartSlash')]
    flow = [operand if op == 'ldfld' else round(operand, 6) for op, operand in body
            if (op == 'ldfld' and operand in ('mantis', 'longnail')) or op == 'ldc.r4']
    both, mantis, longnail = flow[2], flow[5], flow[8]
    assert flow == ['mantis', 'longnail', both, both, 'mantis', mantis, mantis, 'longnail', longnail, longnail], \
        f'StartSlash no longer scales x and y by one factor per charm set: {flow}'
    q16 = lambda v: round(v * 65536)
    return {'pride': mantis, 'longnail': longnail, 'both': both,
            'pride_q16': q16(mantis), 'longnail_q16': q16(longnail), 'both_q16': q16(both)}


def nail_pivots(source, hero):
    """Each NailSlash transform's local position (Slash, AltSlash, UpSlash,
    DownSlash), the point its polygon and art scale about.

    `NAIL_POLYGONS` is cooked by the full cook into data/params.rs from these
    same objects; that table is checked here so a pivot can never sit beside a
    polygon cooked from a different source.
    """
    from combat import nail_sources
    file = source.file('resources.assets')
    nails = nail_sources(source, file, source.read(hero)['m_GameObject']['m_PathID'])
    polygons = 'pub const NAIL_POLYGONS: [&[[i32;2]];4] = [' + ','.join(
        '&[' + ','.join(f'[{round(x * 65536)},{round(y * 65536)}]' for x, y in n['polygon']) + ']'
        for n in nails) + '];'
    assert polygons in (ROOT / 'data/params.rs').read_text(), \
        'data/params.rs NAIL_POLYGONS was not cooked from these NailSlash objects'
    return [[round(n['position']['x'] * 65536), round(n['position']['y'] * 65536)] for n in nails]


def spell_twister(source):
    """Charm 33: `Set Spell Cost` writes `Spell Control`'s `MP Cost`."""
    _, fsm = _fsm_named(source, 'Set Spell Cost')
    states = _states(fsm)
    gate = _actions(states['Check'], 'PlayerDataBoolTest')
    assert len(gate) == 1 and _named(gate[0]['boolName']) == 'equippedCharm_33' \
        and gate[0]['isTrue'] == 'MAGE', 'Set Spell Cost no longer branches on charm 33'
    costs = {}
    for state in ('Normal', 'Mage'):
        write = _actions(states[state], 'SetFsmInt')
        assert len(write) == 1 and _named(write[0]['fsmName']) == 'Spell Control' \
            and _named(write[0]['variableName']) == 'MP Cost', f'{state} no longer writes MP Cost'
        costs[state] = _plain(write[0]['setValue'])
    assert costs['Mage'] < costs['Normal'], f'Spell Twister costs {costs}'
    return costs['Mage']


def heavy_blow(source):
    """Charm 15: `Charm Effects`' `Enemy Recoil Up` writes the slashes' `damages_enemy` `magnitudeMult`.

    `Check` branches on `equippedCharm_15`; `Equipped` and `Unequipped` set the same float on every slash. The port has
    the four basic slashes only (no nail arts, charm 26), so it takes their shared value as Q16, and requires the
    unequipped one to be 1 so the bare `HeroParams::nail_magnitude` stays `ONE`.
    """
    _, fsm = _fsm_named(source, 'Enemy Recoil Up')
    states = _states(fsm)
    gate = _actions(states['Check'], 'PlayerDataBoolTest')
    assert len(gate) == 1 and _named(gate[0]['boolName']) == 'equippedCharm_15', \
        'Enemy Recoil Up no longer branches on charm 15'
    basic = ('Slash', 'Alt Slash', 'Up Slash', 'Down Slash')
    found = {}
    for state in ('Equipped', 'Unequipped'):
        values = {}
        for a in _actions(states[state], 'SetFsmFloat'):
            if _named(a['fsmName']) == 'damages_enemy' and _named(a['variableName']) == 'magnitudeMult':
                values[_named(a['gameObject']['gameObject'])] = _plain(a['setValue'])
        assert set(basic) <= set(values), f'{state} misses a slash: {sorted(values)}'
        assert len({values[b] for b in basic}) == 1, f'{state} slashes disagree: {values}'
        found[state] = values[basic[0]]
    assert found['Unequipped'] == 1.0 and found['Equipped'] > 1.0, f'Heavy Blow magnitudes {found}'
    return round(found['Equipped'] * 65536)


def shaman_stone(source):
    """Charm 19 on Vengeful Spirit: the ball's `Fireball Control` `Set Damage`.

    Found the way host/spells.py finds the base: `Spell Control`'s `Fireball 1`
    spawns `Fireball Top`, whose `Fireball Cast` spawns `Fireball`. With 19 the
    state writes the second `damageDealt` and sets the scale, which scales the
    BoxCollider2D's offset and size alike, so the guest scales the cooked box.
    """
    from spells import _fsm_on, _named_child
    from superdash import _fsm
    file = source.file('resources.assets')
    control = _states(_fsm(source, 'Spell Control'))
    caster = _named_child(source, file, control['Fireball 1'], 'Fireball Top')
    cast = _states(_fsm_on(source, file, caster, 'Fireball Cast'))
    ball = _named_child(source, file, cast['Cast Right'], 'Fireball')
    state = _states(_fsm_on(source, file, ball, 'Fireball Control'))['Set Damage']
    gate = _actions(state, 'PlayerDataBoolTest')
    assert len(gate) == 1 and _named(gate[0]['boolName']) == 'equippedCharm_19' and gate[0]['isFalse'] == 'FINISHED'
    damages = [_plain(a['setValue']) for a in _actions(state, 'SetFsmInt')
               if _named(a['variableName']) == 'damageDealt']
    assert len(damages) == 2 and damages[1] > damages[0], f'Set Damage writes {damages}'
    scales = [(_plain(a['x']), _plain(a['y'])) for a in _actions(state, 'SetScale')]
    assert len(scales) == 2 and scales[0] == (1.0, 1.0), f'Set Damage scales {scales}'
    x, y = scales[1]
    return {'damage': damages[1], 'base_damage': damages[0], 'scale': [x, y],
            'x': _ratio(x), 'y': _ratio(y)}


def glowing_womb(source):
    """Charm 22: the Knight's `Hatchling Spawn` (on `Charm Effects`) and the `Knight Hatchling` it spawns.

    `Check Equipped` tests `equippedCharm_22`; `Equipped` waits `Hatch Time`; `Can Hatch?` compares `MPCharge` with
    `Soul Cost`; `Check Count` compares the live count with `Hatchling Max`; `Hatch` sends `TakeMP(Soul Cost)` and spawns
    the prefab, whose `KnightHatchling.normalDetails.damage` is what its `DamageEnemies` deals while it attacks. The
    guest's hatchling machine (shared/hk-sim hatchling.rs) carries the script's own constants.
    """
    file = source.file('resources.assets')
    _, fsm = _fsm_named(source, 'Hatchling Spawn')
    states = _states(fsm)
    gate = _actions(states['Check Equipped'], 'PlayerDataBoolTest')
    assert len(gate) == 1 and _named(gate[0]['boolName']) == 'equippedCharm_22' and gate[0]['isTrue'] == 'EQUIPPED', \
        'Hatchling Spawn no longer tests charm 22'
    variables = {v['name']: v['value'] for kind in ('floatVariables', 'intVariables') for v in fsm['variables'][kind]}
    wait = _actions(states['Equipped'], 'Wait')
    assert len(wait) == 1 and _named(wait[0]['time']) == 'Hatch Time', 'Equipped no longer waits Hatch Time'
    soul = _actions(states['Can Hatch?'], 'IntCompare')
    assert len(soul) == 1 and _named(soul[0]['integer1']) == 'MP' and _named(soul[0]['integer2']) == 'Soul Cost' \
        and soul[0]['lessThan'] == 'CANCEL', 'Can Hatch? no longer compares MPCharge with Soul Cost'
    count = _actions(states['Check Count'], 'IntCompare')
    assert len(count) == 1 and _named(count[0]['integer2']) == 'Hatchling Max' and count[0]['lessThan'] == 'FINISHED', \
        'Check Count no longer compares with Hatchling Max'
    hatch = states['Hatch']['actionData']
    names = [_short(n) for n in hatch['actionNames']]
    assert names[:1] == ['SendMessage'] and 'SpawnObjectFromGlobalPool' in names, f'Hatch is now {names}'
    spawned = action_fields(hatch, names.index('SpawnObjectFromGlobalPool'), objects=True)['gameObject']['value']
    prefab = source.read(source.ref(file, spawned))
    assert prefab['m_Name'] == 'Knight Hatchling', prefab['m_Name']
    script = next(source.read(c) for c in (source.ref(file, x['component']) for x in prefab['m_Component'])
                  if c.type.name == 'MonoBehaviour' and source.typename(c) == 'KnightHatchling')
    hatch_time = variables['Hatch Time']
    return {'hatch_ticks': round(hatch_time * 60), 'hatch_time': hatch_time, 'soul_cost': variables['Soul Cost'],
            'max': variables['Hatchling Max'], 'damage': script['normalDetails']['damage'],
            'prefab': source.sid(source.ref(file, spawned))}


# Player-side behavior can be present before all the charm's effects are verified.
PARTIAL = {
    5: "Baldur Shell blocks contact during Focus and pushes enemies. Verify the shield poses, "
       "break fragments and sounds against the original on a retail console.",
}


# Why each charm the cook cannot express has no effect yet (it still equips). Every
# entry names the port system that is missing, not the charm's flavour.
UNIMPLEMENTED = {
    10: 'no spore cloud actor and no Defender’s Crest trail',
    11: 'no Fluke spell variant; Vengeful Spirit is the only cast the port has',
    16: 'no dash shadow damage volume',
    17: 'no spore cloud actor',
    26: 'no nail art charge in the port',
    27: 'Joni’s Blessing converts every mask to Lifeblood, which the mask HUD '
        'and Focus healing rules do not model',
    28: 'no Focus movement state',
    29: 'no mask regeneration timer',
    30: 'Dream Nail has no charge time or essence economy here',
    35: 'no Grubberfly beam projectile',
    36: 'quest states, Void Heart binding and the dream world are outside the slice',
    38: 'no Dreamshield minion actor',
    39: 'no Weaverling minion actor',
    40: 'no Grimmchild minion actor',
}


def _effect(charm_id, shell, bonuses, heart, nails, grub, numeric):
    """The generated `Effect` literal for one charm, or None when unexpressed."""
    if charm_id == 5:
        # Like Compass, read from the equipped board at the point of use.
        return 'Effect::BaldurShell'
    if charm_id == 7:
        return 'Effect::FocusDrain(%d)' % numeric['focus']['quick_focus_drain_us']
    if charm_id == 14:
        return 'Effect::NailRecoil(%d)' % numeric['steady_body_recoil_ticks']
    if charm_id == 19:
        f = numeric['shaman_stone']
        return 'Effect::Fireball{damage:%d,x:(%d,%d),y:(%d,%d)}' % (f['damage'], *f['x'], *f['y'])
    if charm_id == 31:
        return 'Effect::DashCooldown(%d)' % numeric['movement']['dashmaster_cooldown_ticks']
    if charm_id == 32:
        q = numeric['movement']['quick_slash']
        return 'Effect::AttackTiming{duration:%d,cooldown:%d}' % (q['duration'], q['cooldown'])
    if charm_id == 15:
        return 'Effect::NailMagnitude(%d)' % numeric['heavy_blow_q16']
    if charm_id == 33:
        return 'Effect::SpellCost(%d)' % numeric['spell_twister_cost']
    if charm_id == 34:
        d = numeric['focus']['deep_focus']
        return 'Effect::DeepFocus{numerator:%d,denominator:%d,heal:%d}' % (d['numerator'], d['denominator'], d['heal'])
    if charm_id == 37:
        r = numeric['movement']['sprintmaster']
        return 'Effect::RunSpeed{alone:%d,combo:%d,combo_charm:%d}' % (r['alone'], r['combo'], r['combo_charm'])
    if charm_id in (13, 18):
        s = numeric['slash_size']
        alone = s['pride_q16'] if charm_id == 13 else s['longnail_q16']
        return 'Effect::SlashScale{alone:%d,combo:%d,combo_charm:%d}' % (alone, s['both_q16'], 31 - charm_id)
    if charm_id == 3:
        return ('Effect::SoulOnDamage{alone:%d,combo:%d,combo_charm:%d}'
                % (grub['alone'], grub['combo'], grub['combo_charm']))
    if charm_id == 4:
        return ('Effect::Shell{invulnerable_ticks:%d,hazard_invulnerable_ticks:%d,recoil_ticks:%d}'
                % (shell['invulnerable_ticks'], shell['hazard_invulnerable_ticks'], shell['recoil_ticks']))
    if charm_id in bonuses:
        return 'Effect::SoulPerHit(%d,%d)' % (bonuses[charm_id], numeric['reserve_soul_per_hit_charms'][charm_id])
    if charm_id == 23:
        return 'Effect::MaxHealth(%d)' % heart
    if charm_id == 24:
        return 'Effect::GeoDrops'
    if charm_id == 25:
        numerator, denominator = _ratio(nails['fragile_strength'])
        return 'Effect::NailScale{numerator:%d,denominator:%d}' % (numerator, denominator)
    if charm_id == 6:
        # `Fury`'s `Activate` sets the slashes' `damages_enemy` Multiplier while `health` is exactly `fury_at_health`;
        # `HealthManager.TakeDamage` rounds damage times it. The guest applies it per swing (main.rs `hero_attacks`).
        numerator, denominator = _ratio(nails['fury_of_the_fallen'])
        return 'Effect::Fury{numerator:%d,denominator:%d,health:%d}' % (numerator, denominator, nails['fury_at_health'])
    if charm_id == 12:
        # `Thorn Counter`: as a hit's recoil ends, `Thorn Hit` strikes around the Knight for PlayerData `nailDamage`
        # (`set_thorn_damage`), the nail before Fragile Strength. No freeze, art or sound here (frame.rs `thorns_due`).
        return 'Effect::Thorns'
    if charm_id == 1:
        # Gathering Swarm: `GeoControl.OnEnable` starts `Getter` on every coin while `equippedCharm_1` is set
        # (game/src/geo.rs `Coin::attract`); no stat changes.
        return 'Effect::Swarm'
    if charm_id == 2:
        # Wayward Compass: no stat; the map draws the Knight's marker while it is worn (game_map.rs).
        return 'Effect::Compass'
    if charm_id in (8, 9):
        # Lifeblood Heart and Core: `UpdateBlueHealth`'s masks, at a bench rest and a respawn.
        return 'Effect::BlueHealth(%d)' % numeric['blue_health'][charm_id]
    if charm_id == 22:
        w = numeric['glowing_womb']
        return 'Effect::Womb{hatch_ticks:%d,soul_cost:%d,max:%d,damage:%d}' % (
            w['hatch_ticks'], w['soul_cost'], w['max'], w['damage'])
    return None


def _ratio(multiplier, limit=64):
    """The exact small rational a serialized float32 multiplier stands for.

    The source does `(int)((float)damage * m)`, which truncates, so the guest
    needs the same truncation from integers rather than a fixed-point round.
    """
    for denominator in range(1, limit + 1):
        numerator = multiplier * denominator
        if abs(numerator - round(numerator)) < 1e-6:
            return round(numerator), denominator
    raise ValueError(f'{multiplier} is not a small rational')


def charm_table(catalogue, shell, bonuses, heart, nails, grub, table, numeric):
    """Every charm as a cooked guest row: name, cost, wrapped text and effect."""
    rows = []
    for charm in catalogue:
        name_key = min(charm['names'])
        desc_key = min(charm['descriptions'])
        name = charm['names'][name_key].replace('’', "'").replace('‘', "'")
        assert all(32 <= ord(c) <= 126 for c in name), f'charm {charm["id"]} name is not drawable'
        pages = wrap_page(charm['descriptions'][desc_key], table, DESC_WIDTH, DESC_LINES)
        assert len(pages) == 1, f'charm {charm["id"]} description needs {len(pages)} panels'
        effect = _effect(charm['id'], shell, bonuses, heart, nails, grub, numeric)
        rows.append({
            'id': charm['id'], 'name': name, 'name_key': name_key, 'description_key': desc_key,
            'cost': charm['notch_cost'], 'lines': pages[0], 'effect': effect,
            'fragile': charm['id'] in FRAGILE, 'bound': charm['id'] == BOUND,
            'playerdata': charm['playerdata'], 'sprite': charm['internal_name'],
            'unimplemented': None if effect else UNIMPLEMENTED[charm['id']],
        })
    unexplained = [r['id'] for r in rows if not r['effect'] and not r['unimplemented']]
    assert not unexplained, f'charms {unexplained} have no effect and no reason'
    return rows


def generated_charms_rs(rows, rules, defaults, layout, art, reminder, alerts, greed, reserve_soul, pivots):
    """The guest table. `Charm` and `Effect` are declared in game/src/charms.rs.

    The panel geometry is cooked with the table because the icon size sets the
    row pitch and the row pitch sets everything under it, so a guest that
    hard-coded the layout could disagree with the size that was measured.
    """
    def quoted(value):
        assert '"' not in value and '\\' not in value, f'unquotable cooked text {value!r}'
        return '"' + value + '"'
    entries = []
    for row in rows:
        # One string a charm, its wrapped lines joined by newlines (an empty line is a paragraph
        # break): a `&str` per line cost eight bytes of linked data each.
        for line in row['lines']:
            quoted(line)
        text = '"' + '\\n'.join(row['lines']) + '"'
        entries.append('Charm{name:%s,cost:%d,text:%s,effect:%s,fragile:%s,bound:%s}' % (
            quoted(row['name']), row['cost'], text, row['effect'] or 'Effect::None',
            'true' if row['fragile'] else 'false', 'true' if row['bound'] else 'false'))
    return '\n'.join([
        '// Generated charm catalogue; localized text from the installed language sheets.',
        f'pub const CHARM_COUNT:usize={len(rows)};',
        f"pub const STARTING_NOTCHES:u8={defaults['charmSlots']};",
        '/// `Overcharm Check` counts a refused attempt and breaks through on this one.',
        f"pub const OVERCHARM_BREAK_ATTEMPT:u8={rules['overcharm_break_attempt']};",
        f'pub const CHARMS:[Charm;CHARM_COUNT]=[' + ','.join(entries) + '];',
        '/// `SoulGain`\'s charge with the vessel full, which `AddMPCharge` puts in the reserve.',
        'pub const RESERVE_SOUL_PER_HIT:u16=%d;' % reserve_soul,
        '/// Fragile Greed\'s share of each drop count, `HealthManager::Die`\'s 0.2f as a ratio.',
        'pub const GREED_SHARE:(u16,u16)=(%d,%d);' % (greed['numerator'], greed['denominator']),
        '/// Each NailSlash transform\'s local position (Slash, AltSlash, UpSlash, DownSlash, as',
        '/// `NAIL_POLYGONS`), Q16: Longnail and Mark of Pride scale the polygon and the art about it.',
        'pub const NAIL_PIVOTS:[[i32;2];4]=[' + ','.join('[%d,%d]' % tuple(p) for p in pivots) + '];',
        f"/// `Charm Equip Msg` ({reminder['sheet']} {reminder['key']}), wrapped as a description is.",
        'pub const BENCH_REMINDER:&str="' + '\\n'.join(quoted(l)[1:-1] for l in reminder['lines']) + '";',
        "/// `Notch?` with nothing worn: UI CHARM_ALERT_NONE away from a bench, CHARM_ALERT_NONE_BENCH at one.",
        'pub const NONE_ALERT:[&str;2]=[' + ','.join('"' + '\\n'.join(quoted(l)[1:-1] for l in lines) + '"'
                                              for lines in alerts) + '];',
        '/// The board, derived by `host/charms.py::panel_layout` against the 320x240',
        '/// screen: the icon size picked the slot, the slot picked the grid.',
        f"pub const GRID_COLS:usize={GRID_COLS};",
        f"pub const EQUIPPED_Y:i16={layout['equipped_y']};",
        f"pub const NOTCH_Y:i16={layout['notch_y']};",
        f"pub const GRID_X:i16={layout['grid_x']};",
        f"pub const GRID_Y:i16={layout['grid_y']};",
        f"pub const COL_PITCH:i16={layout['col_pitch']};",
        f"pub const ROW_PITCH:i16={layout['row_pitch']};",
        '/// Every second row sits this far in, as the source\'s backboards do.',
        f"pub const ODD_SHIFT:i16={layout['odd_shift']};",
        f"pub const SLOT_PX:i16={layout['slot_px']};",
        f"pub const NAME_Y:i16={layout['name_y']};",
        f"pub const DESC_TOP:i16={layout['description_y']};",
        f"pub const DESC_PITCH:i16={layout['description_pitch']};",
        '/// A blank line between paragraphs of a description is this tall rather than a full line.',
        f"pub const BLANK_PITCH:i16={BLANK_PITCH};",
        '/// The right-hand column: left edge and width, the cost circles, the chosen charm\'s picture.',
        f"pub const COL_X:i16={layout['col_x']};",
        f"pub const COL_W:i16={layout['col_w']};",
        f"pub const COST_Y:i16={layout['cost_y']};",
        f"pub const BIG_Y:i16={layout['big_y']};",
        f"pub const BIG_PX:i16={layout['big_px']};",
        '/// The "Collection" label and the rule under it, above the grid.',
        f"pub const COLLECTION_Y:i16={layout['collection_y']};",
        f"pub const RULE_Y:i16={layout['rule_y']};",
        f"pub const FOOTER_Y:i16={layout['footer_y']};",
        f"pub const LABEL_X:i16={layout['label_x']};",
        f"pub const ROW_X:i16={layout['row_x']};",
        f"pub const ICON_PITCH:i16={layout['icon_pitch']};",
        f"pub const NOTCH_PITCH:i16={layout['notch_pitch']};",
        '/// Icons are the same square, sixteen to a 64x64 sheet, four to a sheet row.',
        f"pub const ICON_PX:u16={layout['icon_px']};",
        f"pub const ICON_BYTES:usize={art['icon_bytes']};",
        f"pub const ICON_SHEETS:usize={art['sheets']};",
        f"pub const ICONS_PER_SHEET_ROW:usize={art['per_row']};",
        f"pub const SHEET_BYTES:usize={SLOT_BYTES};",
        f"pub const ICON_PALETTE_BYTES:usize={art['palette_bytes']};",
        f"pub const ICON_PALETTE_COUNT:usize={art['palettes']};",
        'pub const ICON_CLUT_RECT:(u16,u16,u16,u16)=(%d,%d,%d,%d);' % tuple(art['clut_rect']),
        'pub const ICON_PALETTE:[u8;CHARM_COUNT]=[' + ','.join(str(c) for c in art['clut_of']) + '];',
    ]) + '\n'


# What the frozen view behind the pause panel keeps hold of: the Knight's pose,
# the nail effect, the Hollow Shade and the Vengeful Spirit ball. Same four
# main.rs reserves every frame.
RESERVED_ANIMATION_SLOTS = 4


def panel_layout(icon_px, charms=40):
    """Where the charm board's parts sit for an icon this many pixels square.

    The board is the source `Charms` pane's arrangement fitted to 320x240: on the left the worn
    charms and the notch circles, the "Collection" rule and the grid of `GRID_COLS` slots to a
    row, every second row shifted in; on the right the chosen charm's cost, picture, name and
    description, centred, and its Equip line under them. The grid has to fit beside the column
    and the column's parts inside the 240 scanlines; `fits` is false when they do not, which is
    how the icon size gets derived instead of chosen.
    """
    slot = icon_px + 2
    col_pitch = icon_px
    row_pitch = icon_px + 5
    shift = col_pitch // 2
    rows = -(-charms // GRID_COLS)
    grid_x = 12
    grid_w = (GRID_COLS - 1) * col_pitch + slot + shift
    big = min(BIG_PX, 2 * icon_px)
    cost_y, big_y = 30, 44
    name_y = big_y + big + 3
    description_y = name_y + GLYPH_PX + 3
    # The footer sits under the longest description: DESC_LINES lines, one a blank paragraph break.
    footer_y = description_y + (DESC_LINES - 2) * DESC_PITCH + BLANK_PITCH + 3
    right = grid_x + grid_w + 4
    needed = footer_y + GLYPH_PX + PANEL_MARGIN
    fits = needed <= SCREEN_LINES and right <= COL_X and COL_X + COL_W <= 320 - 4
    layout = {'icon_px': icon_px, 'scanlines_needed': needed, 'grid_width': grid_w, 'fits': fits}
    if not fits:
        return layout
    layout.update({
        'panel': [0, 0, 320, needed],
        'equipped_y': 8, 'notch_y': 32, 'collection_y': 90, 'rule_y': 106, 'grid_y': 114,
        'cost_y': cost_y, 'big_y': big_y, 'big_px': big, 'name_y': name_y,
        'description_y': description_y, 'description_pitch': DESC_PITCH, 'footer_y': footer_y,
        'grid_x': grid_x, 'col_pitch': col_pitch, 'row_pitch': row_pitch,
        'odd_shift': shift, 'slot_px': slot,
        'col_x': COL_X, 'col_w': COL_W,
        # Labels at the left, the rows of icons and circles from one common column.
        'label_x': 14, 'row_x': 92, 'icon_pitch': icon_px + 1, 'notch_pitch': 12,
    })
    return layout


def _charm_icon_sprites(source, catalogue):
    """Every charm's icon Sprite, in charm order, from `CharmIconList`."""
    file = source.file('resources.assets')
    icons = next(source.read(o) for o in file.objects.values()
                 if o.type.name == 'MonoBehaviour' and source.typename(o) == 'CharmIconList')
    return file, [source.ref(file, icons['spriteList'][charm['id']]) for charm in catalogue]


# Below this mean saturation an icon is one of the bone-and-shell discs, whose
# hue is noise; above it the charm has a colour worth keeping.
GREY_SATURATION = .12


def _hue(image):
    """Where one icon sorts, for grouping it with the icons it shares with.

    The near-grey discs go first, darkest to lightest, and the coloured ones
    follow around the wheel. Sorting the greys by hue instead would scatter
    them through the coloured groups on the hue of a handful of pixels.
    """
    import colorsys
    image = image.convert('RGBA')
    # Pillow 14 drops getdata; host/materials.py reads its sheets the same way.
    data = image.get_flattened_data() if hasattr(image, 'get_flattened_data') else image.getdata()
    pixels = [p for p in data if p[3]]
    if not pixels:
        return (0, 0.0)
    mean = [sum(c) / len(pixels) / 255 for c in zip(*((r, g, b) for r, g, b, _ in pixels))]
    hue, saturation, value = colorsys.rgb_to_hsv(*mean)
    return (1, hue) if saturation >= GREY_SATURATION else (0, value)


def _preview(width, height, palette, packed):
    """The quantized sheet as the guest will sample it, for .hkpsx inspection.

    Fifteen colours over ten icons is the one judgement call in the icon cook,
    so it gets looked at rather than assumed, the way host/shade.py's sheets do.
    """
    import struct
    words = struct.unpack('<16H', palette)
    out = Image.new('RGBA', (width, height))
    pixels = out.load()
    for y in range(height):
        for x in range(width):
            index = (packed[y * ((width + 1) // 2) + x // 2] >> ((x & 1) * 4)) & 15
            word = words[index]
            pixels[x, y] = (0, 0, 0, 0) if index == 0 else (
                (word & 31) << 3, ((word >> 5) & 31) << 3, ((word >> 10) & 31) << 3, 255)
    return out


def icon_art(source, catalogue, side):
    """The forty icons as 4bpp texels and resident palettes, the Shade's way.

    Frames live in linked RAM and reach VRAM through the shared 64x64 animation
    slots on demand, so nothing here costs a per-view texture slot. Every icon
    is the same size, which is why the guest table is one palette index each
    rather than the `Frame` array the Shade and the ability clips need.
    """
    _, objects = _charm_icon_sprites(source, catalogue)
    images, art_sources = [], []
    for obj in objects:
        image, _ = native_sprite(obj)
        # Square rather than letterboxed: every source icon is within a sixth of
        # square already, and at this size a border costs more than the squash.
        image = image.resize((side, side), Image.Resampling.LANCZOS)
        # A hard edge. The resample leaves a wide ring of part-transparent
        # pixels around each disc, and `quantize_alpha_coverage` splits its
        # fifteen colours between the coverage classes by pixel count, so that
        # ring was taking half the palette to draw an antialiased outline that
        # sixteen pixels cannot show anyway.
        image.putalpha(image.getchannel('A').point(lambda a: 255 if a >= 128 else 0))
        images.append(image)
        art_sources.append(source.sid(obj))
    stride = (side + 3) // 4 * 2
    assert stride * side <= SLOT_BYTES, 'a charm icon exceeds one animation slot'
    # Grouped by colour, not by id. Ten icons share fifteen colours, so which
    # ten decides whether Grubsong stays green: neighbours in this order want
    # the same colours, neighbours in charm order do not.
    order = sorted(range(len(images)), key=lambda i: _hue(images[i]))
    palettes, clut_of, previews = [], [0] * len(images), []
    texels_of = [None] * len(images)
    for start in range(0, len(order), ICONS_PER_PALETTE):
        group = order[start:start + ICONS_PER_PALETTE]
        sheet = Image.new('RGBA', (side * len(group), side))
        for column, index in enumerate(group):
            sheet.paste(images[index], (column * side, 0))
        sw, sh, palette, packed = quantize_alpha_coverage(sheet, 128)
        palettes.append(palette)
        previews.append(_preview(sw, sh, palette, packed))
        for column, index in enumerate(group):
            x0 = column * side
            texels = bytearray(stride * side)
            for y in range(side):
                for x in range(side):
                    byte = packed[y * ((sw + 1) // 2) + (x + x0) // 2]
                    nibble = (byte >> (((x + x0) & 1) * 4)) & 15
                    texels[y * stride + x // 2] |= nibble << ((x & 1) * 4)
            texels_of[index] = bytes(texels)
            clut_of[index] = len(palettes) - 1
    # Charm order on disc, whatever order they were quantized in, packed into
    # sheets: a board that shows every slot at once cannot ask the cache for forty
    # slots, so sixteen icons share one 64x64 slot (four to a row, charm order)
    # and the guest finds an icon by its index alone.
    per_row = SHEET_PX // side
    assert stride * per_row <= SHEET_PX // 2, 'icons do not tile a sheet row'
    sheets = []
    for first in range(0, len(texels_of), per_row * per_row):
        group = texels_of[first:first + per_row * per_row]
        rows = -(-len(group) // per_row)
        sheet = bytearray(SHEET_PX // 2 * rows * side)
        for k, texels in enumerate(group):
            column, row = k % per_row, k // per_row
            for y in range(side):
                at = (row * side + y) * (SHEET_PX // 2) + column * stride
                sheet[at:at + stride] = texels[y * stride:(y + 1) * stride]
        assert len(sheet) <= SLOT_BYTES
        sheets.append(bytes(sheet))
    palette_bytes = b''.join(palettes)
    return {
        'payload': bytes(palette_bytes) + b''.join(sheets),
        'palette_bytes': len(palette_bytes), 'palettes': len(palettes),
        'icon_bytes': stride * side, 'clut_of': clut_of, 'art_sources': art_sources,
        'clut_rect': list(ICON_CLUT), 'previews': previews,
        'sheets': len(sheets), 'sheet_bytes': [len(x) for x in sheets], 'per_row': per_row,
    }


def _spare_halfwords():
    """VRAM `hk_cache::residency` leaves unclaimed, for the atlas route's cost.

    The CLUT budget is only half of what art resident in every view has to pay.
    The other half is somewhere to put the texels, and this is what the
    disjointness map says is left.
    """
    return rustsrc.const_int(ROOT / 'shared/hk-cache/src/residency.rs', 'SPARE_HALFWORDS')


def icon_measurement(source, catalogue, sheets_on_screen):
    """What the forty charm icons would cost, measured rather than guessed.

    Two numbers decide this and neither is a judgement call. `TEXTURE_BUDGET` is
    416 CLUT slots a view, and the pause screen is reachable from every view, so
    the number that applies is the tightest view in the whole world rather than
    any one scene's. `tools/texture_headroom.py` measures it off data/regions.json.
    The way past a small answer is the Hollow Shade route, which pays linked RAM
    and shared 64x64 animation slots instead of atlas slots, so the second
    number is `hk_cache::SLOTS`.

    A third number decides the size once the route is open, and it is not a
    budget at all: `panel_layout` says how many of the screen's 240 scanlines a
    board with icons of each size would need. Linked RAM allows any of the
    three; the screen allows exactly one.
    """
    sys.path.insert(0, str(ROOT / 'tools'))
    from texture_headroom import headroom, view_cluts
    regions = json.loads((ROOT / 'data/regions.json').read_text())
    budget = headroom(regions, view_cluts(regions))
    tightest = min(budget['scenes'].items(), key=lambda kv: kv[1]['headroom'])
    slots = rustsrc.const_int(ROOT / 'shared/hk-cache/src/lib.rs', 'SLOTS')
    _, objects = _charm_icon_sprites(source, catalogue)
    sizes = []
    for charm, obj in zip(catalogue, objects):
        rect = source.read(obj)['m_Rect']
        sizes.append((charm['id'], round(rect['width']), round(rect['height'])))
    # A 4bpp frame is stride*height bytes; one animation slot holds 64x64.
    def linked(side):
        return sum((side + 3) // 4 * 2 * side for _ in sizes)
    layouts = {side: panel_layout(side) for side in ICON_SIZES}
    seatable = [side for side in ICON_SIZES if layouts[side]['fits']]
    chosen = max(seatable) if seatable else None
    needed_slots = sheets_on_screen + RESERVED_ANIMATION_SLOTS
    verdict = [f"The atlas route is out and always will be: a pause screen is reachable from "
               f"every view, so the figure that applies is the tightest view in the world, "
               f"{budget['global_headroom']} free CLUT slots in {tightest[0]} chunk "
               f"{tightest[1]['tightest_chunk']}, and resident texels would need "
               f"{linked(16) // 2} halfwords against the {_spare_halfwords()} VRAM leaves "
               'unclaimed.']
    if needed_slots > slots:
        verdict.append(
            f'The Hollow Shade route has the RAM, {linked(32)} bytes at 32x32, but not the slots: '
            f'{sheets_on_screen} icon sheets beside the {RESERVED_ANIMATION_SLOTS} the frozen view '
            f'reserves is more than the {slots} that exist.')
    else:
        verdict.append(
            f'The Hollow Shade route fits and did not before: {sheets_on_screen} slots for the '
            f'icon sheets beside the {RESERVED_ANIMATION_SLOTS} the frozen view behind the panel '
            f'reserves is {needed_slots} of {slots}, and the RAM was never the problem at '
            f'{linked(32)} bytes even for 32x32.')
    if chosen:
        bigger = [s for s in ICON_SIZES if s > chosen]
        verdict.append(
            f'The screen is what set the size, not the RAM: {chosen}-pixel icons need '
            f"{layouts[chosen]['scanlines_needed']} of {SCREEN_LINES} scanlines and a {layouts[chosen]['grid_width']} pixel grid beside "
            f'the {COL_W} pixel description column'
            + (f", and {bigger[0]}-pixel ones need {layouts[bigger[0]]['scanlines_needed']}."
               if bigger else '.')
            + f' Icons ship at {chosen}x{chosen}: {linked(chosen)} bytes of texels, plus a'
              ' 32-byte palette for each resident CLUT row they share.')
    elif needed_slots <= slots:
        verdict.append(
            'No offered icon size can be seated beside the grid and the description column inside '
            f'{SCREEN_LINES} scanlines, so the board stays text only.')
    if not chosen:
        verdict.append('Shipping the screen without icons costs nothing to revisit; trimming an '
                       'icon set to squeeze under a cap does.')
    return {
        'source_sprite_pixels': [{'charm': i, 'width': w, 'height': h} for i, w, h in sizes],
        'largest_source_sprite': [max(s[1] for s in sizes), max(s[2] for s in sizes)],
        'texture_budget': budget['texture_budget'],
        'global_clut_headroom': budget['global_headroom'],
        'tightest_view': {'scene': tightest[0], 'chunk': tightest[1]['tightest_chunk'],
                          'cluts': tightest[1]['tightest_cluts'],
                          'textures': tightest[1]['tightest_textures']},
        'atlas_route': 'refused: a pause screen is reachable from every view, and the '
                       f"tightest view leaves {budget['global_headroom']} of "
                       f"{budget['texture_budget']} CLUT slots. The refusal does not turn on "
                       'that figure, which moved when a slot became a distinct palette rather '
                       'than a texture: art resident in every view also needs resident VRAM, and '
                       f"hk_cache::residency::SPARE_HALFWORDS measures {_spare_halfwords()} "
                       'halfwords unclaimed in fragments no bigger than sixteen wide',
        'shade_route_linked_bytes': {f'{side}x{side}': linked(side) for side in ICON_SIZES},
        # What the atlas route would have to find in VRAM, beside its CLUTs.
        'resident_vram_halfwords': {f'{side}x{side}': linked(side) // 2 for side in ICON_SIZES},
        'spare_halfwords': _spare_halfwords(),
        'animation_slots': slots,
        'sheets_on_screen': sheets_on_screen,
        # Derived rather than written down, because the slot count moved under
        # this once already: the cache went from 8 to 24 when an unused scenery
        # page was reclaimed, and the sentence explaining the refusal kept
        # interpolating the new number into the old argument.
        'shade_route_slots_needed': sheets_on_screen + RESERVED_ANIMATION_SLOTS,
        'shade_route_fits': sheets_on_screen + RESERVED_ANIMATION_SLOTS <= slots,
        # The size is the largest the screen can seat, not the largest the RAM
        # can hold. Both numbers are here so a later reader can see which one
        # was binding, the way the CLUT and slot halves above already do.
        'panel_scanlines': SCREEN_LINES,
        'panel_layouts': layouts,
        'icon_px': chosen,
        'layout': layouts[chosen] if chosen else None,
        'verdict': ' '.join(verdict),
    }


def source_charm_values(source, assembly, scenes):
    defaults = items.playerdata_defaults(assembly)
    ui = language.sheet(source, 'UI')
    catalogue = items.charms(source, defaults, ui)
    rules = equip_rules(source)
    reminder = bench_reminder(source, advances())
    # `Notch?` with no charm worn: CHARM_ALERT_NONE away from a bench (`Not Bench`), CHARM_ALERT_NONE_BENCH at one
    # (`Bench`), in the description column.
    alerts = []
    for key in ('CHARM_ALERT_NONE', 'CHARM_ALERT_NONE_BENCH'):
        pages = wrap_page(ui[key], advances(), DESC_WIDTH, DESC_LINES)
        assert len(pages) == 1, f'UI/{key} needs {len(pages)} panels'
        alerts.append(pages[0])
    bodies = _method_bodies(Path(assembly), {
        ('HeroController', 'SoulGain'), ('HeroController', 'CharmUpdate'),
        ('HeroController', 'TakeDamageCharmEffects'), ('PlayerData', 'CalculateNotchesUsed'),
        ('HeroController', 'TakeDamage'), ('PlayerData', 'MaxHealth'),
        ('GameManager', 'RefreshOvercharm'), ('HeroController', 'Move'),
        ('HeroController', 'HeroDash'), ('HeroController', 'Attack'), ('HeroController', 'DoAttack'),
        ('HeroController', 'RecoilLeft'), ('HeroController', 'RecoilRight'), ('HealthManager', 'Die'),
        ('NailSlash', 'StartSlash'), ('PlayerData', 'UpdateBlueHealth')})
    hero, constants = hero_constants(source)
    base_soul, bonuses, reserve_soul, reserve_bonuses = soul_per_hit_charms(bodies)
    heart = fragile_heart_bonus(bodies)
    nails = nail_multipliers(source)
    shell = stalwart_shell(constants)
    grub = grubsong(bodies, constants)
    numeric = {
        'movement': movement_charms(bodies, constants),
        'baldur_shell': baldur_shell(defaults, bodies),
        'steady_body_recoil_ticks': steady_body(bodies),
        'fragile_greed': fragile_greed(bodies),
        'reserve_soul_per_hit': reserve_soul,
        'reserve_soul_per_hit_charms': reserve_bonuses,
        'focus': focus_charms(source),
        'spell_twister_cost': spell_twister(source),
        'heavy_blow_q16': heavy_blow(source),
        'shaman_stone': shaman_stone(source),
        'slash_size': slash_size(source, bodies),
        'nail_pivots': nail_pivots(source, hero),
        'glowing_womb': glowing_womb(source),
        'blue_health': blue_health(bodies),
    }
    # CalculateNotchesUsed is the source's own notch sum, and RefreshOvercharm
    # its own overcharm predicate; both must agree with the FSM contract above.
    notch_fields = {operand for op, operand in bodies[('PlayerData', 'CalculateNotchesUsed')]
                    if op == 'ldfld' and isinstance(operand, str) and operand.startswith('charmCost_')}
    assert notch_fields == {f'charmCost_{n}' for n in range(1, CHARMS + 1)}, \
        'CalculateNotchesUsed no longer sums every charm cost'
    refresh = [operand for op, operand in bodies[('GameManager', 'RefreshOvercharm')] if op == 'ldfld']
    assert refresh[:3] == ['playerData', 'charmSlotsFilled', 'playerData'] and 'charmSlots' in refresh, \
        'RefreshOvercharm no longer compares filled against slots'
    rows = charm_table(catalogue, shell, bonuses, heart, nails, grub, advances(), numeric)
    icons = icon_measurement(source, catalogue, -(-len(catalogue) // ((SHEET_PX // 16) ** 2)))
    # No size the screen can seat means no icons, and the board stays text only
    # rather than losing rows or description lines to make one fit.
    art = icon_art(source, catalogue, icons['icon_px']) if icons['icon_px'] else None
    if art:
        assert art['palettes'] * 32 == art['palette_bytes']
        icons['linked_bytes'] = len(art['payload'])
        icons['palettes'] = art['palettes']
        icons['art_sources'] = art['art_sources']
        icons['payload_sha256'] = hashlib.sha256(art['payload']).hexdigest()
    return art, {
        'charm_count': len(rows),
        'starting_notches': defaults['charmSlots'],
        'equip_rules': rules,
        'bench_reminder': reminder,
        'none_alerts': alerts,
        'effects': {
            'soul_per_hit_base': base_soul, 'soul_per_hit_charms': bonuses,
            'fragile_heart_masks': heart, 'nail_multipliers': nails,
            'stalwart_shell_ticks': shell, 'grubsong': grub, 'parameter_charms': numeric,
        },
        'charms': rows,
        'implemented': [r['id'] for r in rows if r['effect'] and r['id'] not in PARTIAL],
        'partial': PARTIAL,
        'unimplemented': {r['id']: r['unimplemented'] for r in rows if not r['effect']},
        'icons': icons,
        'hero': source.sid(hero),
        'assembly_sha256': hashlib.sha256(Path(assembly).read_bytes()).hexdigest(),
        'admitted_scene_count': len(scenes),
        'limitations': [
            'This effect table does not establish which charms a player can collect. '
            'Check shop deliveries and scene pickups separately for each route.',
            'Fragile charms never break here. The source breaks them in Hero Death Anim and '
            'Divine repairs them, and no admitted scene contains Divine, so breaking would be '
            'an unrecoverable loss rather than a reproduced rule.',
            'Charm 36 changes name, description and binding with quest progress. The cooked '
            'row carries its first state only, and the charm is unequippable regardless.',
            'Salubra sells additional notches subject to charm ownership requirements. '
            'The shop inventory alone does not establish which thresholds are reachable.',
            'Dashmaster applies DASH_COOLDOWN_CH only: HeroDash also lets it dash downwards, '
            'and the port has no down-dash state.',
            'Shaman Stone scales Vengeful Spirit\'s collider and damage; the ball\'s sprite '
            'is drawn at its cooked size.',
            'Quick Slash shortens the attack state and its cooldown; the slash clips play at '
            'their cooked rate.',
            'Mark of Pride plays the " M" slash effect clips, whose later frames are different '
            'sprites; those are not in the room atlases, so the base effect is drawn at the '
            'scaled size instead.',
            'Longnail and Mark of Pride scale the wall slash about the Slash pivot, as the '
            'port draws the wall slash as the mirrored Slash.',
            'Fragile Greed adds its coins to enemy deaths only, as HealthManager.Die does; '
            'SetGeoFlashing, which makes the extra coins glint, is not drawn.',
        ],
    }


def cook():
    from source import Source
    source = Source()
    data = Path(json.load(open(ROOT / '.hkpsx/doctor.json'))['installs'][0]['data_directory'])
    scenes = json.load(open(ROOT / '.hkpsx/selected-regions.json'))['scenes']
    art, values = source_charm_values(source, data / 'Managed' / 'Assembly-CSharp.dll', scenes)
    icons = values['icons']
    # The guest board draws icons, so a cook that cannot seat any of them is a
    # failure here rather than a silently text-only screen: the verdict says
    # which of the three measurements moved.
    assert art, icons['verdict']
    (ROOT / 'data/charm-icons.hk').write_bytes(art['payload'])
    (ROOT / '.hkpsx/charm-icons').mkdir(parents=True, exist_ok=True)
    for i, preview in enumerate(art['previews']):
        preview.save(ROOT / f'.hkpsx/charm-icons/palette{i}.png')
    (ROOT / 'data/charms.rs').write_text(generated_charms_rs(
        values['charms'], values['equip_rules'], {'charmSlots': values['starting_notches']},
        icons['layout'], art, values['bench_reminder'], values['none_alerts'],
        values['effects']['parameter_charms']['fragile_greed'],
        values['effects']['parameter_charms']['reserve_soul_per_hit'],
        values['effects']['parameter_charms']['nail_pivots']))
    dump(ROOT / '.hkpsx/charm-catalog.json', values)
    print(f"{values['charm_count']} charms, {values['starting_notches']} starting notches, "
          f"overcharm breaks through on attempt {values['equip_rules']['overcharm_break_attempt']}")
    print(f"effects implemented: {values['implemented']}")
    print(f"partial effects: {values['partial']}")
    print(f"icons: {icons['largest_source_sprite']} px largest source sprite, "
          f"{icons['global_clut_headroom']} of {icons['texture_budget']} CLUT slots free in "
          f"{icons['tightest_view']['scene']} chunk {icons['tightest_view']['chunk']}: atlas out. "
          f"{icons['shade_route_slots_needed']} of {icons['animation_slots']} animation slots, "
          f"{icons['icon_px']}x{icons['icon_px']} at {len(art['payload'])} linked bytes across "
          f"{art['palettes']} resident CLUT rows, board {icons['layout']['panel'][3]} of "
          f"{icons['panel_scanlines']} scanlines")


if __name__ == '__main__':
    cook()
