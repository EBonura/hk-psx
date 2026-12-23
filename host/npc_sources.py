"""Talkable NPC placements: the talk trigger, the standing art and the prompt.

`npc_control` is one template FSM every talkable NPC carries. It owns the range
trigger, which is the NPC object's own enabled trigger collider, raises the
prompt marker while the hero body is inside it and starts the conversation on
UP. `Conversation Control` then picks the line and plays the talk clip.

Admission is an explicit table rather than the recognizer in npcs.py. The
recognizer finds 27 NPCs across the 45 admitted scenes and almost none of them
has a shape this cooker can hold: see `.hkpsx/npc-catalog.json` for the survey
and `.hkpsx/npc-lines.json` for what each cook actually did.

The table carries the clip binding too, because the libraries disagree on what
the talk clips are called. Elderbug's names `Talk Left` and `Talk Right`, and
his `Hero Is Left`/`Hero Is Right` compare his own localScale.x, which is +1.25,
so the hero's side is the clip's own direction. Everyone else has a single
`Talk`, or a seated pair, and turns by mirroring instead. Reading the names and
guessing would bind the wrong clip in silence, so the binding is written down.

Not cooked: every other clip in the library, the prompt marker art, the hero
alignment walk and the NPC name plate.
"""
from functools import lru_cache

from PIL import Image

from cook import FOCAL, CAM_Z, guest_wrap, tk_sprite
from focus import fsm_variables
# The parent walk, the deactivator component names and the new-save PlayerData
# are the NPC extractor's, so this cooker reads a gate exactly as it does.
from npcs import DEACTIVATORS, playerdata_defaults, _ancestors

# The three guest animation slots one cooked clip base indexes, in this order,
# so one payload word binds all of them.
NPC_SLOTS = ('idle', 'talk left', 'talk right')
# Two more for an NPC whose `Turn Range` turns him (host/scene_triggers.py `elderbug_ranges`): the clips its `In` and
# `Out` play, after the three above. game/src/scene_triggers.rs plays them.
TURN_SLOTS = ('turn left', 'turn right')
# The clips an NPC's own FSMs play besides those, each at most once per NPC, in the order game/src/npc_pose.rs numbers
# them (`Role`). EXTRA binds them; their slots follow the ones above and data/npc_poses.rs tells the guest where each is.
#   talk left end, talk right end: `Anim End` / `Check Direction 2`, by the Knight's side (one clip for both elsewhere)
#   shop start, shop end: the keeper's `Shop Anim` / `Extra Anim` while the shelf is up
#   reach, reach end: Elderbug's `Call Range`
#   enter, leave: an NPC who comes and goes (Jiji's `Approach` and `Retreat`, the Hunter's `Eyes Open`)
#   cast start, cast, cast end, form: Jiji's summoning and the `Shade Form` that plays beside it
ROLES = ('talk left end', 'talk right end', 'shop start', 'shop end', 'reach', 'reach end', 'enter', 'leave',
         'cast start', 'cast', 'cast end', 'form')
# (scene, object) -> the source clip each slot plays. Present on a fresh save
# with the gates activation.py evaluates, standing in its own default clip, and
# with a conversation chain npcs.py can decide end to end.
#
# Elderbug's `Hero Is Left`/`Hero Is Right` compare his own localScale.x, which
# is +1.25, so the hero's side is the clip's own direction. Myla has a single
# `Talk` and turns by mirroring instead, which the port does not reproduce, so
# both talk slots hold it and she keeps facing the way the scene placed her.
#
# Cornifer's `Check Direction` plays `Talk L` or `Talk R` by the Knight's side and `Check Direction 2` the same side's
# end clip (EXTRA).
#
# Elderbug's `Turn Range` plays `Turn Left` as the Knight comes in and `Turn Right` as he leaves (TURN_SLOTS). Both are
# LoopSection clips from frame 4, which loop his `Idle Left` and `Idle` frames, so they cost the four turning frames
# each and the six `Idle Left` ones; `Idle Left` itself is not needed.
ADMITTED = {
    ('Town', 'Elderbug'): ('Idle', 'Talk Left', 'Talk Right', 'Turn Left', 'Turn Right'),
    ('Crossroads_45', 'Miner'): ('Idle', 'Talk', 'Talk'),
    ('Crossroads_33', 'Cornifer'): ('Idle', 'Talk L', 'Talk R'),
    # Cornifer in Greenpath: the same object, art library, scale and FSM template as the Crossroads one (host/cornifer.py
    # checks the two conversations against one table), so the same binding.
    ('Fungus1_06', 'Cornifer'): ('Idle', 'Talk L', 'Talk R'),
    # Sly's Conversation Control starts Wake in Meet 2 and leaves its loop running.
    # The scripted pose uses slot 1 regardless of which side the Knight stands on.
    ('Room_ruinhouse', 'Sly Dazed'): ('Dazed', 'Wake', 'Wake'),
    # Sly behind his counter in Room_shop. His conversation is npc_dialogue.py's: `Meet` (SLY_SHOP_INTRO, metSlyShop,
    # then `To Shop`), the key, `Mapper` (slyConvoMapper) and `Generic` as choice rows. The shelf is the `Shop Region`
    # trigger's (game/src/shop.rs). His `Hero Look` `Talk` clip is not cooked: all three slots hold `Idle`.
    ('Room_shop', 'Sly Shop'): ('Idle', 'Idle', 'Idle'),
    # Salubra behind her counter in Room_Charm_Shop. Her conversation is game/src/salubra.rs: `Slug Anim` plays `Talk
    # Start`, `Anim End` `Talk End`, and her `Extra Anim` `Shop Start` and `Shop End` about the shelf (EXTRA).
    ('Room_Charm_Shop', 'Charm Slug'): ('Idle', 'Talk Start', 'Talk Start'),
    # The Hunter in Fungus1_08: only his eyes show in the dark, on the `Eyes` child (ART_CHILD). `Hunter Control`
    # plays `Eyes Open` once the Knight is in its `Appear Region` and `Eyes Idle` after; the port shows `Eyes Idle`
    # from the start. His conversation is game/src/hunter.rs (host/journal.py), so he is SCRIPTED.
    ('Fungus1_08', 'Hunter Eyes'): ('Eyes Idle', 'Eyes Idle', 'Eyes Idle'),
    # Iselda behind her counter in Room_mapper. Her conversation is a chain (`Meet`, which writes metIselda and ends in
    # `To Shop`, then `Convo 1`, then `Repeat`): npc_dialogue.py cooks it, with the shelf `To Shop` opens. `NPC Anim`
    # plays `Talk Convo Start`, `Anim End` its end and `Shop Anim` the shelf's pair (EXTRA). Her `Look Region` is a turn
    # range like Elderbug's: `In` plays `Look Right`, `Out` `Look Left` (host/scene_triggers.py).
    ('Room_mapper', 'Iselda'): ('Idle', 'Talk Convo Start', 'Talk Convo Start', 'Look Right', 'Look Left'),
    # Quirrel on the Lake of Unn's shore in Room_Slug_Shrine. His art is two sprites (ART_PARTS): the head on the
    # object itself (`Shine Head Idle`, one frame) and the `Quirrel Bod` child (`Shine Bod`). `NPC Anim` plays `Shine
    # Head Talk Start` on the head and `Anim End` `Shine Head Talk End`; neither is cooked, so every slot holds the
    # idle. His chain (QUIRREL_GREENPATH_1/2/3, then REPEAT, counted on quirrelSlugShrine) is npc_dialogue.py's.
    ('Room_Slug_Shrine', 'Quirrel Slug Shrine'): ('Shine Head Idle', 'Shine Head Idle', 'Shine Head Idle'),
    # Quirrel at the Black Egg (Room_temple): `Meet` then `Egg Temple 1` to `4`, counted on quirrelEggTemple.
    ('Room_temple', 'Quirrel'): ('Idle', 'Talk', 'Talk'),
    # Zote beside Dirtmouth's bench once the Vengefly King is dead (`Check Active` on zoteRescuedBuzzer, game/src/
    # dialogue.rs `npc_gone`). His clips are named for the side he leans to: `Talk L` with the Knight on his right.
    ('Town', 'Zote Town'): ('Idle', 'Talk R', 'Talk L'),
    # Jiji in Room_Ouiji (game/src/jiji.rs) has no talk clip: his `Anim` FSM plays `TurnL` or `TurnR` by the Knight's
    # side once the Knight has passed him.
    ('Room_Ouiji', 'Jiji NPC'): ('Idle', 'Idle', 'Idle', 'TurnL', 'TurnR'),
}
# (scene, object) -> {role: source clip}, see ROLES. A `LoopSection` clip whose loop only plays `Idle`'s frames again
# (an end clip that settles) is cooked as its opening frames alone: the guest goes back to `Idle` where the loop starts.
_CORNIFER = {'talk left end': 'Talk L End', 'talk right end': 'Talk R End'}
EXTRA = {
    ('Town', 'Elderbug'): {'reach': 'Reach', 'reach end': 'Reach To Idle'},
    ('Town', 'Zote Town'): {'talk left end': 'Look Left', 'talk right end': 'Look Right'},
    ('Crossroads_45', 'Miner'): {'talk left end': 'Talk End', 'talk right end': 'Talk End'},
    ('Crossroads_33', 'Cornifer'): _CORNIFER,
    ('Fungus1_06', 'Cornifer'): _CORNIFER,
    ('Room_shop', 'Sly Shop'): {'shop start': 'Turn L'},
    ('Room_Charm_Shop', 'Charm Slug'): {'talk left end': 'Talk End', 'talk right end': 'Talk End',
                                        'shop start': 'Shop Start', 'shop end': 'Shop End'},
    ('Room_mapper', 'Iselda'): {'talk left end': 'Talk Convo End', 'talk right end': 'Talk Convo End',
                                'shop start': 'Talk Shop Start', 'shop end': 'Talk Shop End'},
    ('Room_temple', 'Quirrel'): {'talk left end': 'Talk End', 'talk right end': 'Talk End'},
    ('Fungus1_08', 'Hunter Eyes'): {'enter': 'Eyes Open'},
    ('Room_Ouiji', 'Jiji NPC'): {'enter': 'Approach', 'leave': 'Retreat', 'cast start': 'Summon Start',
                                 'cast': 'Summon', 'cast end': 'Summon End', 'form': 'Shade Form'},
}
# NPCs whose animator does not start itself on the standing clip: their own FSM shows them and plays it.
FSM_STARTED = {('Room_Ouiji', 'Jiji NPC')}
# NPCs whose view has another NPC or no room for their art: (scene, object) -> a point in the neighbouring view whose
# bank holds them. The guest draws an NPC from whichever view's room has his clips and answers UP for every NPC of the
# scene, so only the bank he rides in changes. Zote shares Dirtmouth's middle view with Elderbug.
HOME = {('Town', 'Zote Town'): (172.0, 11.0)}
# NPCs whose art is a child's: (scene, object) -> the child that carries the tk2dSprite and its animator. The talk
# trigger and the conversation stay the object's own. The child's animator does not start itself (the NPC's own
# FSM plays its clips), so its default clip is not checked.
ART_CHILD = {('Fungus1_08', 'Hunter Eyes'): 'Eyes'}
# NPCs drawn as more than one sprite: (scene, object) -> the children whose own tk2dSprite draws with the art object's,
# each playing its own default clip (its animator starts itself). The cook composes them into one image per frame
# (`_compose`), back to front by z as tk2d sorts sprites that share a sorting layer and order, so the guest draws one
# sprite as for any NPC. Quirrel: the head is the object's own sprite, the body its `Quirrel Bod` child.
ART_PARTS = {('Room_Slug_Shrine', 'Quirrel Slug Shrine'): ('Quirrel Bod',)}
# NPCs whose conversation is not a chain npc_dialogue.py can cook. Their art and trigger cook here as usual.
# Cornifer's ends in a yes/no purchase: host/cornifer.py and game/src/mapper.rs.
# Sly's rescue is not a chain either: his conversation is one choice on slyRescued that writes the field the
# Dirtmouth door reads at run time, and he leaves the room once it is set. host/sly.py and game/src/sly.rs.
# Salubra's first conversation ends by opening her shelf (`To Shop`) and her later ones choose on `charmsOwned`, which
# is not a chain either: host/salubra.py and game/src/salubra.rs.
SCRIPTED = {('Crossroads_33', 'Cornifer'), ('Fungus1_06', 'Cornifer'), ('Room_ruinhouse', 'Sly Dazed'),
            ('Room_Charm_Shop', 'Charm Slug'), ('Fungus1_08', 'Hunter Eyes'), ('Room_Ouiji', 'Jiji NPC')}
# NPCs that talk to no one: no npc_control, no talk trigger, no prompt. They stand in the view that holds them
# playing the clips their own FSM chooses, so the binding is those clips in the order the guest's owner names
# them as slots. The Grubfather (Crossroads_38 `Grub King`, FSM `King Control`): `Cry` by default and in `Alone`,
# `Idle` in `All Given`, `Cheer Pause` and `Recover Pause`, `Beckon`, `Cheer` in `Cheer?`, `Gift` in `Gift Anim`
# (`Recover` only watches `Gift` end). host/grubfather.py asserts the FSM still plays exactly these;
# game/src/grubfather.rs `pose` picks the slot. His `Cry To Idle`, `Idle To Look`, `Gift Recover` and the `Fat`
# clips are never played by that FSM on a save the port can make.
# The Stag at each admitted station (FSM `Stag Control`): `Idle`, his default clip, while he stands there
# (game/src/stag.rs `gone` hides him while he is away or arriving). His `Arrive` clip plays on the `Arrival Anim`
# child and his talk is the `Travel Range` box, both game/src/stag.rs; neither is this table's.
DRAWN = {
    ('Crossroads_38', 'Grub King'): ('Cry', 'Idle', 'Beckon', 'Cheer', 'Gift'),
    ('Crossroads_47', 'Stag'): ('Idle',),
    ('Fungus1_16_alt', 'Stag'): ('Idle',),
    # Dirtmouth's Stag faces the other way (localScale.x negative): a drawn NPC has no talk clip to choose by side, so
    # his frames are cooked mirrored (`append_npc_art`).
    ('Room_Town_Stag_Station', 'Stag'): ('Idle',),
    # The Mender Bug on Crossroads_01's sign, one visit in fifty once the sign is broken (game/src/mender_bug.rs).
    ('Crossroads_01', 'Mender Bug'): ('Idle', 'Startle', 'Fly', 'Death Air', 'Death Land'),
}
CONTROL_FSM = 'npc_control'
CONVO_FSM = 'Conversation Control'
# tk2d frames reach VRAM through the shared 64x64 animation slots. A frame
# larger than one slot binds a rectangle of them, up to the budget the four
# keys main.rs always holds leave free; Atlas.add_tiled enforces that.


def _components(sc, gid, kind):
    """Every component of this kind on an object, in file order."""
    return [tree for _cid, (typ, tree) in sc.objects.items()
            if typ == kind and tree.get('m_GameObject', {}).get('m_PathID') == gid]


def _component(sc, gid, kind):
    """The one component of this kind on an object, or None."""
    found = _components(sc, gid, kind)
    if len(found) > 1:
        raise ValueError(f'{sc.gos[gid]["m_Name"]} carries {len(found)} {kind} components')
    return found[0] if found else None


def _fsm(sc, gid, name):
    for _cid, (typ, tree) in sc.objects.items():
        if typ == 'PlayMakerFSM' and tree['m_GameObject']['m_PathID'] == gid and tree['fsm']['name'] == name:
            return tree['fsm']
    return None


def _trigger(sc, gid, shut=False):
    """The npc_control range box, in world units. `shut`: his own FSM turns the collider on as he shows himself."""
    boxes = [tree for _cid, (typ, tree) in sc.objects.items()
             if typ == 'BoxCollider2D' and tree['m_GameObject']['m_PathID'] == gid
             and bool(tree['m_Enabled']) != shut and tree['m_IsTrigger']]
    if len(boxes) != 1:
        raise ValueError(f'{sc.gos[gid]["m_Name"]} has {len(boxes)} talk triggers')
    off = boxes[0]['m_Offset']
    size = boxes[0]['m_Size']
    corners = [sc.point(gid, x + off['x'], y + off['y'])[:2] for x, y in
               [(-size['x'] / 2, -size['y'] / 2), (size['x'] / 2, size['y'] / 2)]]
    return [min(corners[0][0], corners[1][0]), min(corners[0][1], corners[1][1]),
            max(corners[0][0], corners[1][0]), max(corners[0][1], corners[1][1])]


def _child(sc, gid, name):
    transform = sc.transforms[sc.go_transform[gid]]
    for ref in transform['m_Children']:
        kid = sc.transforms[ref['m_PathID']]['m_GameObject']['m_PathID']
        if kid in sc.gos and sc.gos[kid]['m_Name'] == name:
            return kid
    raise ValueError(f'{sc.gos[gid]["m_Name"]} has no {name} child')


@lru_cache(maxsize=1)
def _new_save(assembly):
    """SetupNewPlayerData, decompiled once rather than once per region."""
    return playerdata_defaults(assembly)


def _gates(sc, gid):
    """The Deactivate components on the NPC or above it, and what they read.

    `Scene.active` has already applied the ones that fire on a fresh save, which
    is the answer the whole cooked world is built from: the port has no producer
    for any of these fields, so a gate that does not fire today cannot start
    firing later. Those survivors are recorded rather than refused, because the
    divergence from a save that does set them belongs in the report. A gate whose
    field is not a new-save default is refused instead: nothing here knows
    whether that NPC exists.
    """
    defaults = _new_save(sc.source.directory / 'Managed/Assembly-CSharp.dll')
    out = []
    for owner in [gid] + _ancestors(sc, gid):
        for kind in DEACTIVATORS:
            for component in _components(sc, owner, kind):
                field = component['boolName']
                if field not in defaults:
                    raise ValueError(f'{sc.gos[gid]["m_Name"]} sits under {kind}({field}) on '
                                     f'{sc.gos[owner]["m_Name"]}, and {field} is not a new-save '
                                     'default; whether it exists is unanswered')
                out.append(f'{kind}({field}) on {sc.gos[owner]["m_Name"]}')
    return out


@lru_cache(maxsize=1)
def _knight_body():
    """The Knight's body about his origin, (half width, bottom, top) in world units, from data/params.rs (cook.py
    writes it from the hero's BoxCollider2D before the regions cook): the box the guest tests a talk trigger against
    (frame.rs `interact`)."""
    import re
    from pathlib import Path
    params = (Path(__file__).resolve().parents[1] / 'data/params.rs').read_text().split('};', 1)[0]
    value = lambda name: int(re.search(r'\b' + name + r':\s*(-?\d+)', params)[1]) / 65536
    return value('half_width'), value('bottom'), value('top')


def knight_reach(activation):
    """Every box the Knight's body can touch while the guest locates him in this view.

    The guest's view of the Knight is the region whose activation bounds hold his origin (disc.rs `locate`), and only
    that view's NPC answers UP (frame.rs `interact`), so a talk trigger belongs to each view from which his body can
    reach it: the activation bounds grown by the body. The wider interaction envelope (two units each side) would also
    seat an NPC in a neighbour from which no Knight can talk to it.
    """
    half, bottom, top = _knight_body()
    return [activation[0] - half, activation[1] + bottom, activation[2] + half, activation[3] + top]


def npc_sources(scene_name, sc, activation):
    """Every admitted NPC this view holds: a talker whose trigger the Knight can reach from it (`knight_reach`), a
    drawn-only NPC standing inside its activation bounds."""
    bounds = activation
    reach = knight_reach(activation)
    scene_file = sc.file.name.split('/')[-1]
    result = []
    for gid, go in sorted(sc.gos.items()):
        drawn = DRAWN.get((scene_name, go['m_Name']))
        if drawn is not None:
            if not sc.active(gid):
                continue
            position = sc.point(gid)
            # No talk trigger: a box with no area where he stands, so the view that holds him is the one he stands in.
            box = [position[0], position[1], position[0], position[1]]
            if not (box[0] <= bounds[2] and box[2] >= bounds[0] and box[1] <= bounds[3] and box[3] >= bounds[1]):
                continue
            gates = _gates(sc, gid)
            result.append({
                'source': f'{scene_file}:{gid}', 'game_object': gid, 'name': go['m_Name'],
                'scripted': True, 'drawn_only': True,
                'position': [position[0], position[1]], 'bounds': box,
                'marker': [position[0], position[1]], 'prompt': '',
                'default_clip': drawn[0],
                'plays_automatically': bool(_component(sc, gid, 'tk2dSpriteAnimator')['playAutomatically']),
                'clips': list(drawn), 'slots': list(drawn), 'gates': gates,
                'limitations': ['drawn only: his own FSM picks the clip (game/src/grubfather.rs), no prompt or '
                                'conversation'] + (['present because none of these fires on a fresh save: '
                                                    + ', '.join(gates)] if gates else []),
            })
            continue
        binding = ADMITTED.get((scene_name, go['m_Name']))
        if binding is None or not sc.active(gid):
            continue
        if len(binding) not in (len(NPC_SLOTS), len(NPC_SLOTS) + len(TURN_SLOTS)):
            raise ValueError(f'{go["m_Name"]} binds {len(binding)} clips, not the talk slots with or without the turn ones')
        control = _fsm(sc, gid, CONTROL_FSM)
        if control is None or _fsm(sc, gid, CONVO_FSM) is None:
            continue
        variables = fsm_variables(control)
        if not variables.get('Can Talk'):
            raise ValueError(f'{go["m_Name"]} carries Can Talk clear; it answers no prompt')
        prompt = variables.get('Prompt Name')
        if not isinstance(prompt, str) or not prompt:
            raise ValueError(f'{go["m_Name"]} carries no npc_control Prompt Name')
        trigger = _trigger(sc, gid, (scene_name, go['m_Name']) in FSM_STARTED)
        home = HOME.get((scene_name, go['m_Name']))
        if home is not None:
            held = bounds[0] <= home[0] < bounds[2] and bounds[1] <= home[1] < bounds[3]
        else:
            held = (trigger[0] <= reach[2] and trigger[2] >= reach[0]
                    and trigger[1] <= reach[3] and trigger[3] >= reach[1])
        if not held:
            continue
        art = _child(sc, gid, ART_CHILD[(scene_name, go['m_Name'])]) if (scene_name, go['m_Name']) in ART_CHILD else gid
        parts = [_child(sc, art, part) for part in ART_PARTS.get((scene_name, go['m_Name']), ())]
        position = sc.point(art)
        marker = sc.point(_child(sc, gid, 'Prompt Marker'))
        animator = _component(sc, art, 'tk2dSpriteAnimator')
        gates = _gates(sc, gid)
        bound = [*binding, *EXTRA.get((scene_name, go['m_Name']), {}).values()]
        limitations = [f'{" / ".join(dict.fromkeys(bound))} only: the other clips, the '
                       'prompt marker art and the name plate '
                       'are not cooked']
        extra = EXTRA.get((scene_name, go['m_Name']), {})
        if set(extra) - set(ROLES):
            raise ValueError(f'{go["m_Name"]} binds unknown roles {sorted(set(extra) - set(ROLES))}')
        extra = {role: extra[role] for role in ROLES if role in extra}
        if binding[1] == binding[2] and (scene_name, go['m_Name']) != ('Room_ruinhouse', 'Sly Dazed'):
            limitations.append('one talk clip for both sides: the source mirrors the NPC '
                               'to face the hero and the port does not')
        if gates:
            limitations.append('present because none of these fires on a fresh save: '
                               + ', '.join(gates))
        result.append({
            'source': f'{scene_file}:{gid}', 'game_object': gid, 'name': go['m_Name'],
            'art_object': art, 'art_parts': parts,
            'scripted': (scene_name, go['m_Name']) in SCRIPTED,
            'position': [position[0], position[1]], 'bounds': trigger,
            'marker': [marker[0], marker[1]],
            'prompt': prompt,
            'default_clip': binding[0],
            'plays_automatically': bool(animator['playAutomatically']),
            'fsm_started': (scene_name, go['m_Name']) in FSM_STARTED,
            'clips': [*binding, *extra.values()],
            'slots': [*(NPC_SLOTS + TURN_SLOTS)[:len(binding)], *extra], 'gates': gates,
            'limitations': limitations,
        })
    return result


def _layer(source, sc, gid, drawn_only):
    """One sprite of an NPC's art: its animator, library and the scale, tint and mirroring its frames cook with."""
    animator = _component(sc, gid, 'tk2dSpriteAnimator')
    sprite = _component(sc, gid, 'tk2dSprite')
    library_o = source.ref(sc.file, animator['library'])
    matrix = sc.world(sc.go_transform[gid])
    if matrix[0][1] or matrix[1][0]:
        raise ValueError(f'{sc.gos[gid]["m_Name"]} is rotated; an NPC frame is an upright rectangle')
    # Hero Is Left / Hero Is Right read this scale to choose the talk clip,
    # so a mirrored NPC would invert the guest's own side test. A drawn-only
    # NPC chooses no talk clip, so its frames are cooked mirrored instead.
    mirrored = matrix[0][0] < 0
    if matrix[0][0] == 0 or (mirrored and not drawn_only):
        raise ValueError(f'{sc.gos[gid]["m_Name"]} is mirrored; the talk clip choice is unmodelled')
    return {'gid': gid, 'animator': animator, 'library_o': library_o, 'library': source.read(library_o),
            'sx': abs(matrix[0][0] * sprite['_scale']['x']), 'sy': abs(matrix[1][1] * sprite['_scale']['y']),
            'alpha': sprite['_color']['a'], 'mirrored': mirrored, 'origin': sc.point(gid)}


def _compose(images):
    """Sprites `(image, box)` (world units about one origin, y up), back to front, as one image over their union.

    The first sprite sets the texel density; the others are resampled to it when theirs differs."""
    ppu_x = images[0][0].width / (images[0][1][2] - images[0][1][0])
    ppu_y = images[0][0].height / (images[0][1][3] - images[0][1][1])
    union = (min(b[0] for _i, b in images), min(b[1] for _i, b in images),
             max(b[2] for _i, b in images), max(b[3] for _i, b in images))
    canvas = Image.new('RGBA', (round((union[2] - union[0]) * ppu_x), round((union[3] - union[1]) * ppu_y)))
    for image, box in images:
        size = (round((box[2] - box[0]) * ppu_x), round((box[3] - box[1]) * ppu_y))
        if size != image.size:
            image = image.resize(size, Image.Resampling.BILINEAR)
        layer = Image.new('RGBA', canvas.size)
        layer.paste(image, (round((box[0] - union[0]) * ppu_x), round((union[3] - box[3]) * ppu_y)))
        canvas = Image.alpha_composite(canvas, layer)
    return canvas, union


# tk2dSpriteAnimationClip.WrapMode
WRAP_LOOP, WRAP_LOOP_SECTION, WRAP_ONCE = 0, 1, 2


def _settles(clip, standing):
    """Whether a `LoopSection` clip's loop is the standing clip's own frames over again, at its rate."""
    if clip['wrapMode'] != WRAP_LOOP_SECTION or not clip['loopStart'] or clip['fps'] != standing['fps']:
        return False
    def ids(frames):
        return [(f['spriteCollection']['m_FileID'], f['spriteCollection']['m_PathID'], f['spriteId']) for f in frames]
    return ids(clip['frames'][clip['loopStart']:]) == ids(standing['frames'])


def append_npc_art(source, sc, npcs, atlas, frames, clips):
    """Append each NPC's clips to one room bank, in NPC_SLOTS order (then TURN_SLOTS when it binds them).

    Two slots naming the same clip of this NPC share its frame records.
    Each slot retains its own clip descriptor and index.
    """
    textures, collections, images = {}, {}, {}
    scale = FOCAL / -CAM_Z

    def sprite_image(layer, frame):
        """One frame of one sprite, scaled, tinted and mirrored, with its box about the sprite's own origin."""
        collection_o = source.ref(layer['library_o'].assets_file, frame['spriteCollection'])
        sid = source.sid(collection_o)
        if sid not in collections:
            collections[sid] = source.read(collection_o)
        index = frame['spriteId']
        key = (sid, index, layer['sx'], layer['sy'], layer['alpha'], layer['mirrored'])
        if key not in images:
            image, box = tk_sprite(source, collection_o.assets_file, collections[sid], index, textures)
            image.putalpha(image.getchannel('A').point(lambda a: round(a * layer['alpha'])))
            box = (box[0] * layer['sx'], box[1] * layer['sy'], box[2] * layer['sx'], box[3] * layer['sy'])
            if layer['mirrored']:
                # The object's negative x scale: the frame and its box turn about the NPC's origin.
                image = image.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
                box = (-box[2], box[1], -box[0], box[3])
            images[key] = (image, box)
        return key, images[key]

    def library_clip(layer, name):
        clip = next((c for c in layer['library']['clips'] if c['name'] == name), None)
        if clip is None:
            raise ValueError(f'{sc.gos[layer["gid"]]["m_Name"]}\'s library has no {name!r} clip')
        return clip

    cache = {}
    for npc in npcs:
        gid = npc.get('art_object', npc['game_object'])
        main = _layer(source, sc, gid, npc.get('drawn_only'))
        animator, library = main['animator'], main['library']
        # The guest stands the NPC in its default clip with no FSM behind it,
        # which is only what the scene shows if the animator starts it itself.
        default = library['clips'][animator['defaultClipId']]['name']
        own_art = gid == npc['game_object']
        if own_art and not npc.get('fsm_started') and (default != npc['default_clip']
                                                       or not animator['playAutomatically']):
            raise ValueError(f'{npc["name"]} no longer idles on {npc["default_clip"]!r}')
        # The other sprites (ART_PARTS) each play their own default clip, which their animator starts itself.
        parts = []
        for part_gid in npc.get('art_parts', []):
            part = _layer(source, sc, part_gid, npc.get('drawn_only'))
            if not part['animator']['playAutomatically'] or part['mirrored'] != main['mirrored']:
                raise ValueError(f'{npc["name"]}\'s {sc.gos[part_gid]["m_Name"]} does not start its own clip '
                                 'or faces the other way')
            part['clip'] = part['library']['clips'][part['animator']['defaultClipId']]
            parts.append(part)
        npc['mirrored'] = main['mirrored']
        npc['clip_base'] = len(clips)
        npc['visual_scale'] = [main['sx'], main['sy']]
        npc['library'] = source.sid(main['library_o'])
        cooked = {}
        standing = library_clip(main, npc['clips'][0])
        npc['settles'] = []
        for position, name in enumerate(npc['clips']):
            clip = library_clip(main, name)
            if npc['slots'][position] in ROLES and _settles(clip, standing):
                npc['settles'].append(npc['slots'][position])
            if name in cooked:
                clips.append(dict(cooked[name]))
                continue
            if npc['slots'][position] in npc['settles']:
                clip = dict(clip, frames=clip['frames'][:clip['loopStart']], wrapMode=WRAP_ONCE, loopStart=0)
            # Every sprite steps together: the composite has the longest clip's frames, at its rate, and a sprite with
            # one frame holds it. Any other mix would need the clips' common period, which no admitted NPC has.
            # Corpse Mender (sharedassets37.assets:68) has unit transform
            # and sprite scales. EnemyDeathEffects copies only the facing.
            body = main
            if npc['source'] == 'level37:852' and name in ('Death Air', 'Death Land'):
                body = dict(main, sx=1.0, sy=1.0)
            layers = [(body, clip)] + [(part, part['clip']) for part in parts]
            count = max(len(c['frames']) for _l, c in layers)
            driver = next(c for _l, c in layers if len(c['frames']) == count)
            for layer, c in layers:
                if len(c['frames']) not in (1, count) or (len(c['frames']) > 1 and c['fps'] != driver['fps']):
                    raise ValueError(f'{npc["name"]}: {c["name"]} ({len(c["frames"])} at {c["fps"]}) does not step with '
                                     f'{driver["name"]} ({count} at {driver["fps"]})')
            start = len(frames)
            for f in range(count):
                picked = [(layer, c['frames'][f if len(c['frames']) > 1 else 0]) for layer, c in layers]
                keys, sprites = [], []
                for layer, frame in picked:
                    key, (image, box) = sprite_image(layer, frame)
                    dx, dy = layer['origin'][0] - main['origin'][0], layer['origin'][1] - main['origin'][1]
                    keys.append(key)
                    sprites.append((layer['origin'][2], image, (box[0] + dx, box[1] + dy, box[2] + dx, box[3] + dy)))
                key = tuple(keys)
                if key not in cache:
                    if len(sprites) == 1:
                        image, box = sprites[0][1], sprites[0][2]
                    else:
                        # Back to front: the camera looks along +z, so the larger z is further away.
                        image, box = _compose([(i, b) for _z, i, b in sorted(sprites, key=lambda t: -t[0])])
                    width, height = (box[2] - box[0]) * scale, (box[3] - box[1]) * scale
                    try:
                        cache[key] = (atlas.add_tiled(image, width, height), box)
                    except ValueError as error:
                        raise ValueError(f'{npc["name"]} frame '
                                         f'{width:.0f}x{height:.0f}: {error}') from error
                texture, box = cache[key]
                # The frame's own events are the driving clip's.
                frame = next(fr for (_l, c), (_p, fr) in zip(layers, picked) if c is driver)
                frames.append({'texture': texture, 'box': box,
                               'sprite': '+'.join(f'{k[0]}:{k[1]}' for k in keys), 'event': frame})
            clips.append({'name': f'{source.sid(main["library_o"])}/{name}', 'start': start,
                          'count': count, 'fps': driver['fps'],
                          'wrap': guest_wrap(driver), 'loopStart': driver.get('loopStart', 0)})
            cooked[name] = clips[-1]
    return npcs
