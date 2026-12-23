"""The Knight's ability clips, cooked the way the Hollow Shade's art is.

An ability is usable in any view, so its frames cannot ride in a per-region
atlas: the tightest admitted region has about 19 free texture slots against the
416-slot CLUT budget, and the ten clips need far more than that. They take the
Shade's route instead. Frames stay in linked RAM and reach VRAM through the
eight existing 64x64 animation slots, so nothing new is reserved but the CLUT
rows, which come out of the block the Shade reserved and does not use.

No retail payload is embedded here; the generated blob and table are build
outputs under data/.
"""
import hashlib, json, math, struct
from pathlib import Path
from PIL import Image, ImageChops
from source import Source, ROOT, dump
from cook import tk_sprite, FOCAL, CAM_Z
from materials import quantize_alpha_coverage

# x320..335 y484..487, out of the 14 rows shade.py reserved at y482 and the two
# it uses. docs/BUDGET.md carries the split.
CLUT = (320, 484, 16, 1)
CLUT_ROWS = 4
# The animation slot caps a single upload, as it does for the Shade.
SLOT_BYTES = 2048
# Order is the guest's ABILITY_CLIP index; it is not free to move.
ORDER = ('Dash', 'Wall Slide', 'Walljump', 'Double Jump',
         'DN Start', 'DN Charge', 'DN Slash Antic', 'DN Slash',
         'Fireball Antic', 'Fireball1 Cast',
         # The Crystal Heart's body poses. Its Fx, Trail and Crys clips are
         # effects rather than the Knight, and are not cooked.
         'SD Charge Ground', 'SD Wall Charge', 'SD Dash', 'SD Hit Wall')
# Vengeful Spirit's projectile, from its own sprite collection rather than the
# Knight's, appended after the Knight clips.
BALL_CLIPS = ('Ball', 'Ball End')
# The Focus effects, after the ball clips: the Knight's child `Focus Effects`
# carries `Lines Anim` (Focus Effect: seven frames of it appearing, then the
# loop section; Focus Effect End once) and `Heal Anim` (Burst Effect once, on
# a heal). Each child's own local position and scale are baked into the frame
# bounds, so a frame draws at the Knight like any other ability frame. Both
# animators share one tk2d library; the path ids are asserted by name.
# The Burst is drawn at three times its sprite size over a screen-wide area, so a texel
# covers three screen pixels: it is cooked at the sprite's own unit scale (no shrink).
BURST_SHRINK = 1
# The first two Burst frames (the flash and the ring) are the bright, large ones and band
# on a palette fitted to the thin lines too: they get a palette of their own, fitted down
# to the faint edge of their halo (`BURST_BRIGHT_THRESHOLD`, the lines use 24).
BURST_BRIGHT_FRAMES = 2
BURST_BRIGHT_THRESHOLD = 8
# The last palette is emitted into the one row left in the Shade reservation.
FLASH_CLUT_Y = 495
EFFECT_CLIPS = (('Focus Effect', 'Lines Anim', 6629), ('Focus Effect End', 'Lines Anim', 6629),
                ('Burst Effect', 'Heal Anim', 6375))
# The Knight looking up and down while he stands (HeroAnimationController.UpdateAnimation: `LookUp`
# while `lookingUpAnim`, `LookDown` while `lookingDownAnim`; PlayIdle answers a released look with
# `LookUpEnd` / `LookDownEnd` before Idle). Appended last so no earlier clip index moves. The two
# look clips loop from frame 1 (tk2d loopStart), the two ends play once.
LOOK_CLIPS = ('LookUp', 'LookDown', 'LookUpEnd', 'LookDownEnd')
APPROACH_CLIPS = ('Walk', 'Turn')
# Splat2 (resources.assets 21298). Pose 76 is in lifeblood.hk. 120 is blank.
LIFE_SPLASH = (('Splat 1', 73), ('Splat 2', 74), ('Splat 3', 75), ('Splat 4', 72), ('Splat 5', 77))
# Blocker Shield / Shell Anim, library 21758. Five distinct poses across four clips.
SHELL_POSES = ('Shell 0', 'Shell 1', 'Shell 2', 'Shell 4', 'Shell 8')
# The crouch of a hard landing (HeroAnimationController.UpdateAnimation: `HardLand` while the actor
# state is hard_landing). Ten frames of five sprites at 12.5 fps, played once: 0.8 s, which is
# HeroController.HARD_LANDING_TIME to the frame. Appended after the look clips so no index moves.
HARD_LAND_CLIP = 'HardLand'
# King's Pass's opening crash (the `Initial Fall Impact` FSM `Control`, Tutorial_01): `Super Hard Land`
# (four frames at 12 fps, held on its last) when he lands, `Collect Normal 3` (five frames) to get up.
CRASH_CLIPS = ('Super Hard Land', 'Collect Normal 3')
# The Knight's death, the bench respawn and the hit effects, appended after the crash clips so no
# index moves. `Death` is the Hero Death object's own clip (the body breaking up, 18 frames at
# 10 fps, played once); `Sit Fall Asleep` is what Bench Control's Init Resting plays for the 1.2 s
# after a death respawn and `Wake To Sit` (9 frames at 12 fps) is its Startle.
DEATH_CLIPS = ('Death', 'Sit Fall Asleep', 'Wake To Sit')
# The Knight's ability effects (packs `art_fx` and `art_fx_spell`, carried while an ability that draws one is owned): a
# child of the Knight prefab (the Dash Burst, Double J Wings and Wall Puff objects of its `Effects` child) or a prefab
# the HeroController spawns, drawn at the Knight like the Focus effects. Each is (name, source, clip, local x, local y,
# local scale x, local scale y, density). The transforms are the prefab's own (`pfx` of the Knight,
# resources.assets:3916), except the Dash Burst's position, which `HeroController.HeroDash` sets on every ordinary
# dash (4.11, -0.55), and its x scale is the prefab's (-1.509: the streaks trail behind). `source` is 'knight' (the
# Knight's own tk2d library) or a library path id of resources.assets. `density` is screen pixels per texel at the
# frame's drawn size (1.0 is the Knight's own density, one texel a pixel), so a child's scale does not coarsen it.
# The effects are light on black in the original (Dash Effect is `Sprites/Default-ColorFlash`, the wings
# `UI/BlendModes/LinearDodge`, the puff a pale dust): each frame keeps its colour premultiplied by its alpha, is cut
# to 64x64 parts (one animation slot each) and drawn adding.
FX_CLIPS = (('Dash Effect', 'knight', 'Dash Effect', 4.11, -0.55, -1.509, 1.509, 1.0),
            ('Double Jump Wings', 'knight', 'Double Jump Wings 2', 0.22, -0.064, 1.0, 1.0, 1.0),
            ('Wall Puff', 23373, 'Wall Puff', 0.91, -0.32, 1.421, 1.421, 1.0),
            # `White Flash DJ` (resources.assets:4989): the original lays `white_light` (a flat, half-clear
            # rectangle of white) 2.3 times its size at (0, -0.54); what the eye takes from it is a small blue
            # aura, which is cooked as one round glow (AURA_*) of that reach and place.
            ('Double Jump Flash', 'aura', None, 0.0, -0.54, 1.0, 1.0, 1.5),
            # Vengeful Spirit (tk2d library 23262, drawn facing right): `Fireball Top`'s `Fireball Blast`
            # (a child at (1.13, 0), scale 2) as the ball leaves, and the ball's own `Wall Impact`
            # child (1.709, 0), scale 2.5, when a wall stops it.
            ('Fireball Blast', 23262, 'Blast', 1.13, 0.0, 2.0, 2.0, 1.7),
            ('Fireball Wall Impact', 23262, 'Fireball Wall Impact', 1.709, 0.0, 2.5, 2.5, 1.35),
            # Desolate Dive's `Q Slam` (`Quake Blast`, Screen) and Howling Wraiths' `Scr Heads` (`Scream1`, LinearDodge):
            # children of the Knight's `Spells` that `Spell Control` switches on at the landing (`Quake1 Land`) and at the
            # burst (`Scream Burst 1`). A path names the child: its own transform and its animator's library are read.
            # `Hit Box Control` keeps both facing the way they were authored whichever way the Knight faces.
            ('Quake Slam', ('Spells', 'Q Slam'), 'Quake Blast', None, None, None, None, 1.7),
            ('Scream Heads', ('Spells', 'Scr Heads'), 'Scream1', None, None, None, None, 1.7))
# Desolate Dive's and Howling Wraiths' poses, the clips `Spell Control` plays (`Quake Antic`, `Quake1 Down`, `Quake1
# Land`; `Scream Antic1`, `Scream Burst 1`, `Scream End`). They are cooked after the effects, in the `art_spell` pack
# with the slam and the heads, and take the palette of the body sheet that holds SPELL_PALETTE_CLIP (each texel the
# nearest entry of its coverage class), so they need no CLUT row of their own and leave every other frame as it was.
SPELL_CLIPS = ('Quake Antic', 'Quake Fall', 'Quake Land', 'Scream Start', 'Scream', 'Scream End')
SPELL_PALETTE_CLIP = 'Fireball1 Cast'
# Thorns of Agony's counter (`Thorn Counter`'s `Counter Start` plays it on the Knight): six frames at 20 fps of the Knight
# and the vines around him, cooked after the spell poses into the `art_thorns` pack (carried while the charm is worn) with
# the same body palette. Its frames are up to 143x149 texels at the Knight's density. Squeezed into one 64x64 animation slot
# (a shrink of 2.3) the vines read as coarse blocks, so the clip is cooked at the least shrink that fits its largest frame
# in THORN_SLOTS_A_SIDE slots a side (about 1.17) and each frame is cut into parts of at most one slot (`body_parts`),
# drawn side by side as one pose (game/src/frame.rs `thorns_parts`). Full density would take nine slots a frame.
THORN_CLIPS = ('Thorn Attack',)
THORN_SLOTS_A_SIDE = 2
# Glowing Womb's hatchlings (game/src/womb.rs): the `Knight Hatchling` prefab (resources.assets 4832), whose tk2d library
# (WOMB_LIBRARY) carries its normal clips and the Defender's Crest `D ...` set (charm 10, which the port has no system for:
# not cooked). WOMB_CLIPS are the clips `KnightHatchling` plays, in hk_sim::hatchling::Clip's order; every distinct sprite of
# them is cooked once, at the Knight's density (the largest, a `Burst` frame, is 53 texels wide), as the one clip WOMB_CLIP
# in the `art_womb` pack (carried while the charm is worn), with the body palette the spell poses take, and the guest plays
# each clip through `WOMB_SEQUENCE` (data/ability-art.rs `WOMB_CLIPS`: offset into it, frames, fps, wrap, loop start).
WOMB_LIBRARY = 21691
WOMB_CLIPS = ('Hatch', 'Fly', 'TurnToFly', 'Attack', 'TurnToAttack', 'Burst', 'Tele Start', 'Tele End', 'Rest Start',
              'Rest End')
WOMB_CLIP = 'Knight Hatchling'
# Effects mapped to the bright palette without being fitted into it, so adding them leaves every earlier frame's
# texels as they were: the slam and the heads are the same white and blue light as the fireball's.
FX_PALETTE_FROZEN = ('Quake Slam', 'Scream Heads')
# A frame is cut to parts of at most this many texels a side: the animation slot.
FX_PART = 64
# Tone of an effect's light, (gamma, gain): each premultiplied value v (0..255) becomes 255 * gain * (v / 255) ** gamma.
# The effects add to a scene that is itself bright blue in places, so soft glows that were faint in the original's own
# blend saturate to a white disc here: gamma over 1 pulls the haze down and keeps the feathers and sparks' peaks (the
# wings), a gain under 1 keeps a core from clipping (the wall impact), and gamma under 1 with a gain over 1 lifts a pale
# dust that the add leaves invisible on a lit wall (the puff). Effects not listed are cooked as drawn.
FX_TONE = {'Double Jump Wings': (1.9, 0.8), 'Wall Puff': (0.7, 1.8), 'Fireball Wall Impact': (1.4, 0.72)}
# The double jump's aura: its radius in world units, the colour at its centre (0..255) and how fast it falls off.
AURA_RADIUS = 1.6
AURA_RGB = (24, 40, 96)
# A frame's outer edge fades to black over this many texels, so no quad shows a rectangle's edge.
FX_EDGE_FADE = 2.5
# Brightness (0..255, premultiplied) a texel needs to be anything but transparent.
FX_THRESHOLD = 14
# Weight of the Burst's and the Soul Burst's own pixels against the effects' when the shared bright palette is fitted.
FX_PALETTE_BURST_WEIGHT = 6

# Frames the guest keeps on the disc, not in linked RAM (game/src/ability_art.rs `STREAMS`). The guest numbers
# the linked frames first and the packs' after them, pack after pack (`cook`'s `order`), so the resident table
# ends where the first pack starts whatever the cook order. Each pack is a carried data module
# (host/code_modules.py CARRIED, read into the room pool by the scene gate or the pool's background fetch):
# the clips that make it and the file it is written to. To stream another group of clips, add a row here and a
# module of its name to CARRIED.
# The Knight's own poses for abilities ride with their effects, carried only while he owns one (frame.rs
# `carry_ability_art`): `art_fx` leads with the Mothwing Cloak's dash, the Mantis Claw's wall slide and jump and the
# Monarch Wings' double jump (one read with the effects they raise, the Cloak's item panel covers it), and `art_late`
# holds the Dream Nail's four clips and the Crystal Heart's four. Where a pose's pack is not resident the Knight
# keeps his ordinary pose (main.rs `ability_pose`).
STREAM_PACKS = (('art_death', 'data/art-death.hk', ('Death',)),
                ('art_wake', 'data/art-wake.hk', ('Sit Fall Asleep', 'Wake To Sit', 'Wake Up Ground Lie', 'Wake Up Ground Rise')),
                ('art_fx', 'data/art-fx.hk', ('Dash', 'Wall Slide', 'Walljump', 'Double Jump',
                                              'Dash Effect', 'Double Jump Wings', 'Wall Puff', 'Double Jump Flash')),
                ('art_fx_spell', 'data/art-fx-spell.hk', ('Fireball Blast', 'Fireball Wall Impact')),
                ('art_spell', 'data/art-spell.hk', ('Quake Slam', 'Scream Heads') + SPELL_CLIPS),
                ('art_thorns', 'data/art-thorns.hk', THORN_CLIPS + ('Shell 0', 'Shell 2')),
                ('art_womb', 'data/art-womb.hk', (WOMB_CLIP, 'Shell 1', 'Shell 8')),
                ('art_late', 'data/art-late.hk', ('DN Start', 'DN Charge', 'DN Slash Antic', 'DN Slash',
                                                  'SD Charge Ground', 'SD Wall Charge', 'SD Dash', 'SD Hit Wall')),
                # A room package, loaded only in scenes with conversation rows.
                ('art_approach', 'data/art-approach.hk', APPROACH_CLIPS))
# One streamed frame's record at the head of its pack: offset into the pack's coded texels (u32), width and
# height (u16), palette (u32) and the four bounds (i32, Q16): the guest's `Frame` field for field.
STREAM_RECORD = '<IHHIiiii'
# Effects from other tk2d libraries of resources.assets, as (name, library path id, clip, scale):
# the `Slash Effect GhostDark1/2` the Knight Damage FSM flings on every hit and the Hero Death
# FSM bursts on a death (`Slash Ghost 1/2`, prefab scale 2). The `Hit Crack` and `Death Crack`
# tk2d clips are one-pixel placeholders: the visible cracks are Unity Animator sprites (HIT_CRACK below; the
# death's is hurt_fx.rs's flare).
# A trailing blank frame (sprite 77) only hides the effect and is not cooked: the clip's end does.
EFFECT_LIBRARY_CLIPS = (('Slash Ghost 1', 21298, 'Slash Ghost 1', 2.0),
                        ('Slash Ghost 2', 21298, 'Slash Ghost 2', 2.0))
BLANK_SPRITE = 77
# The parts `Hero Death Anim` throws (game/src/hurt_fx.rs), one still frame each, linked after the slashes:
# `Blow` creates `Corpse Nail Hero` (resources.assets 6648), a SpriteRenderer of Unity sprite `sword` (2420);
# the head states create `Corpse Head` (6436), a tk2d sprite (collection 20598, sprite 111). Both are drawn
# with the palette of the body sheet the spell poses use (`coverage_texels`), so no palette is added.
# Blocker Shield/Bits in level4:136, each rigid prefab is thrown twice.
SHELL_BITS = (('Blocker Bit 1', 5155, 2197), ('Blocker Bit 2', 6617, 2415),
              ('Blocker Bit 3', 5614, 3101), ('Blocker Bit 4', 5054, 2738),
              ('Blocker Bit 5', 4141, 1966))
CORPSE_CLIPS = (('Corpse Nail', 6648, 2420), ('Corpse Head', 6436, (20598, 111)))
# `Knight Damage`'s `Gen` turns on the Knight's `Damage Effect/Hit Crack` (resources.assets 8400, local (0, -0.5)) on every
# hit: a SpriteRenderer whose Animator clip `hit_crack_simple` (1131) shows these three Unity sprites, white streaks and
# sparks at the Knight, while it grows and fades (game/src/hit_fx.rs `CRACK_KEYS`). They are linked after the corpse parts,
# cut to parts of one animation slot like the ability effects (`fx_parts`) at HIT_CRACK_DENSITY screen pixels a texel of
# their unit size, and each texel takes the nearest entry of the bright palette, as the effect parts do, without fitting it.
# The clip draws them at 2.1 to 2.75 times that size, so half a pixel a texel keeps a texel near a pixel where it shows,
# and HIT_CRACK_THRESHOLD, below the effects' own, keeps the soft halo's faint texels: at a coarser cut or a higher
# threshold the halo goes and the streaks show as hard blocks.
HIT_CRACK = 'Hit Crack'
HIT_CRACK_SPRITES = (3504, 2812, 3031)
HIT_CRACK_DENSITY = 0.5
HIT_CRACK_THRESHOLD = 6
# Two lights for the hit bursts (game/src/hit_fx.rs), linked after the crack, white light cut from the original's alpha:
# `particle_01` (resources.assets 420, the black dot `Hit Pt 1/2` throw on a hit, `Particle_Shade`), one unit across as
# the systems' start size, and `hit_orange` (sprite 3613, the `Hit Flash Orange` an infected enemy shows when it is
# hit), at its own 128 pixels at 12.15 a unit. The guest tints them: the dot subtracted for the Knight's black dots
# and added orange for an enemy's puffs and spatter, the glow added orange.
HIT_GLOW = 'Hit Glow'
HIT_GLOW_TEXELS = (16, 64)
# The respawn at the new-game spawn (`HeroController.Respawn`, respawn type 0) plays `Wake Up Ground`:
# 25 frames of one lying pose, 20 more getting up, and a one-pixel closing sprite. The lying pose is
# cooked once and held (`Wake Up Ground Lie`), the rest as `Wake Up Ground Rise`.
WAKE_GROUND = 'Wake Up Ground'
WAKE_GROUND_LIE_FRAMES = 25
# Its frames are large, so they are cooked at half texel density to fit the shared palette sheets.
GROUND_SHRINK = 2
# The slashes are soft white wisps, which the prefabs tint black: cooked as light and subtracted. Cut to a third of their
# length they read as blocky smears, so each is cooked at full texel density and narrowed only as far
# as one 64-texel slot needs (the quad keeps the frame's full size).
SLASH_SHRINK = 'fit'
SLOT_TEXELS = 64

def knight_animation(source):
    """The Knight's own tk2d animation table, found by the clips it carries."""
    resources = source.file('resources.assets')
    for obj in resources.objects.values():
        if obj.type.name != 'MonoBehaviour' or source.typename(obj) != 'tk2dSpriteAnimation':
            continue
        table = source.read(obj)
        names = {c['name'] for c in table['clips']}
        if {'Idle', 'Run', 'Slash', 'Airborne', 'Focus'}.issubset(names):
            return obj, table
    raise LookupError('no Knight animation table')

def fireball_animation(source):
    """The Vengeful Spirit projectile's own tk2d clips, reached through the
    Hero's Fireball Cast FSM rather than by prefab name."""
    from spells import _named_child, _fsm_on
    from superdash import _fsm
    file = source.file('resources.assets')
    control = _fsm(source, 'Spell Control')
    states = {s['name']: s for s in control['states']}
    caster = _named_child(source, file, states['Fireball 1'], 'Fireball Top')
    cast = _fsm_on(source, file, caster, 'Fireball Cast')
    cast_states = {s['name']: s for s in cast['states']}
    ball = _named_child(source, file, cast_states['Cast Right'], 'Fireball')
    animator = next(source.ref(file, c['component']) for c in ball['m_Component']
                    if source.typename(source.ref(file, c['component'])) == 'tk2dSpriteAnimator')
    library = source.read(source.ref(file, source.read(animator)['library']))
    return {c['name']: c for c in library['clips']}

def effect_animation(source):
    """(clip, local x, local y, scale) per EFFECT_CLIPS name."""
    file = source.file('resources.assets')
    out = {}
    for name, child, pid in EFFECT_CLIPS:
        go = file.objects[pid]
        data = source.read(go)
        assert data['m_Name'] == child, f'{child} moved'
        comps = {source.typename(source.ref(file, c['component'])): source.ref(file, c['component']) for c in data['m_Component']}
        transform = source.read(comps['Transform'])
        parent = source.read(source.ref(file, source.read(source.ref(file, transform['m_Father']))['m_GameObject']))
        assert parent['m_Name'] == 'Focus Effects', 'the Focus effects left their parent'
        local, k = transform['m_LocalPosition'], transform['m_LocalScale']
        assert abs(k['x'] - k['y']) < 1e-4 and abs(local['x']) < 1 and abs(local['y']) < 1.5
        library = source.read(source.ref(file, source.read(comps['tk2dSpriteAnimator'])['library']))
        clip = next(c for c in library['clips'] if c['name'] == name)
        out[name] = (clip, local['x'], local['y'], k['x'])
    return out

def knight_child_effect(source, path):
    """An effect that is a child of the Knight (`path` of names under him): its local position and scale, and the
    clips of its animator's library."""
    from spells import _knight_child, _component
    file = source.file('resources.assets')
    hero = next(o for o in file.objects.values()
                if o.type.name == 'MonoBehaviour' and source.typename(o) == 'HeroController')
    knight = source.read(file.objects[hero.parse_monobehaviour_head().m_GameObject.m_PathID])
    go, transform = _knight_child(source, file, knight, path)
    local, k = transform['m_LocalPosition'], transform['m_LocalScale']
    assert abs(k['x'] - k['y']) < 1e-4 and k['x'] > 0, f'{path[-1]} is no longer scaled evenly'
    animator = source.read(_component(source, file, go, 'tk2dSpriteAnimator'))
    library = source.read(source.ref(file, animator['library']))
    return local['x'], local['y'], k['x'], k['y'], library['clips']

def coverage_texels(image, palette, origin=(0, 0)):
    """`image` as 4bpp texels (rows padded to whole halfwords) of an existing `quantize_alpha_coverage` palette:
    each texel's coverage class as that quantizer decides it at full opacity, then the nearest colour of the class
    (half-covered entries carry the semi-transparency bit, opaque ones do not). `origin` is the image's place in a
    larger frame it was cut from, so the coverage dither runs on across the cut."""
    from materials import alpha_coverage
    words = struct.unpack('<16H', palette)
    rgb = lambda w: tuple((w >> shift & 31) * 255 // 31 for shift in (0, 5, 10))
    classes = {1: [k for k in range(1, 16) if words[k] & 0x8000],
               2: [k for k in range(1, 16) if words[k] and not words[k] & 0x8000]}
    assert classes[1] and classes[2], 'the palette lost a coverage class'
    w, h = image.size
    stride = (w + 3) // 4 * 2
    texels = bytearray(stride * h)
    cache = {}
    rgba = image.convert('RGBA')
    for i, (r, g, b, a) in enumerate(rgba.get_flattened_data() if hasattr(rgba, 'get_flattened_data') else rgba.getdata()):
        level = alpha_coverage(a, 128, i % w + origin[0], i // w + origin[1])
        if level == 0:
            continue
        key = (level, r, g, b)
        if key not in cache:
            cache[key] = min(classes[level], key=lambda k: sum((x - y) ** 2 for x, y in zip((r, g, b), rgb(words[k]))))
        x, y = i % w, i // w
        texels[y * stride + x // 2] |= cache[key] << ((x & 1) * 4)
    return bytes(texels)

def packbits(data):
    """Run-length coding for a frame's texels, which are mostly a few long runs of
    index 0 and of the halo's flat steps. A token below 0x80 is a literal of token+1
    bytes; a token from 0x80 is a run of (token & 0x7f) + 2 copies of the next byte.
    The guest streams it straight into the GPU (game/src/ability_art.rs `upload`).
    The tokens are chosen for the fewest coded bytes (a shortest path over the frame's
    positions): the same format and decoder as a greedy coder, a few per cent smaller."""
    n = len(data)
    run = [1] * n
    for i in range(n - 2, -1, -1):
        if data[i] == data[i + 1]:
            run[i] = run[i + 1] + 1
    # cost[i]: the fewest bytes that code data[i:]; reach[i] = i + cost[i], whose window minimum prices a literal.
    cost, reach, step = [0] * (n + 1), [n] * (n + 1), [0] * n
    for i in range(n - 1, -1, -1):
        far = min(n, i + 128)
        j = min(range(i + 1, far + 1), key=reach.__getitem__)
        best, how = 1 + reach[j] - i, j - i
        if run[i] >= 2:
            last = i + min(129, run[i])
            j = min(range(i + 2, last + 1), key=cost.__getitem__)
            if 2 + cost[j] < best:
                best, how = 2 + cost[j], i - j
        cost[i], reach[i], step[i] = best, i + best, how
    out, i = bytearray(), 0
    while i < n:
        if step[i] > 0:
            out += bytes([step[i] - 1]) + data[i:i + step[i]]
            i += step[i]
        else:
            out += bytes([0x80 | (-step[i] - 2), data[i]])
            i -= step[i]
    assert len(out) == cost[0]
    return bytes(out)

def unpackbits(data):
    out, i = bytearray(), 0
    while i < len(data):
        token = data[i]
        if token < 0x80:
            out += data[i + 1:i + 2 + token]
            i += 2 + token
        else:
            out += bytes([data[i + 1]]) * ((token & 0x7f) + 2)
            i += 2
    return bytes(out)

def quantize_additive(image, threshold=24):
    """4bpp for an additive draw: the colour is premultiplied by the alpha, a
    texel that adds (almost) nothing is the transparent index 0 and every other
    entry has its semi-transparency bit, so the GPU's Add reads all of them."""
    w, h = image.size
    px = list(image.convert('RGBA').getdata())
    lit = []
    for r, g, b, a in px:
        r, g, b = (c * a // 255 for c in (r, g, b))
        lit.append((r, g, b) if max(r, g, b) >= threshold else None)
    colours = [c for c in lit if c is not None]
    palette, indices = [0], [0] * (w * h)
    if colours:
        rgb = Image.new('RGB', (len(colours), 1))
        rgb.putdata(colours)
        q = rgb.quantize(colors=15, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
        table = q.getpalette()
        mapping = {}
        for original in sorted(set(q.tobytes())):
            r, g, b = table[original * 3:original * 3 + 3]
            mapping[original] = len(palette)
            palette.append((r >> 3) | ((g >> 3) << 5) | ((b >> 3) << 10) | 0x8000)
        it = iter(q.tobytes())
        for i, c in enumerate(lit):
            if c is not None:
                indices[i] = mapping[next(it)]
    packed = bytearray(((w + 1) // 2) * h)
    for i, index in enumerate(indices):
        packed[(i // w) * ((w + 1) // 2) + (i % w) // 2] |= index << ((i % w & 1) * 4)
    return w, h, struct.pack('<16H', *(palette + [0] * (16 - len(palette)))), bytes(packed)

def fit_palette(colours, count=15):
    """`count` colours for premultiplied light, by median cut: (r, g, b) in 5-bit steps."""
    rgb = Image.new('RGB', (len(colours), 1))
    rgb.putdata(colours)
    q = rgb.quantize(colors=count, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
    table = q.getpalette()
    return [tuple(c >> 3 << 3 for c in table[i * 3:i * 3 + 3]) for i in sorted(set(q.tobytes()))]

def palette_words(entries):
    """A 16-entry additive palette: index 0 clear, every other entry semi-transparent."""
    words = [0] + [(r >> 3) | ((g >> 3) << 5) | ((b >> 3) << 10) | 0x8000 for r, g, b in entries]
    return struct.pack('<16H', *(words + [0] * (16 - len(words))))

def nearest_entry(colour, entries, cache):
    """The 1-based palette index nearest `colour` in RGB."""
    if colour not in cache:
        cache[colour] = 1 + min(range(len(entries)), key=lambda k: sum((a - b) ** 2 for a, b in zip(colour, entries[k])))
    return cache[colour]

def pack_indices(indices, w, h):
    packed = bytearray(((w + 1) // 2) * h)
    for i, index in enumerate(indices):
        packed[(i // w) * ((w + 1) // 2) + (i % w) // 2] |= index << ((i % w & 1) * 4)
    return bytes(packed)

def light(colour):
    """A premultiplied colour's brightness (0..255)."""
    return (colour[0] * 77 + colour[1] * 150 + colour[2] * 29) / 256

def quantize_additive_shared(image, threshold, extra, weight):
    """`quantize_additive` for a palette the effects share: it is fitted to the sheet's own light
    (counted `weight` times) and to `extra`, the effects' samples, and each texel takes the
    nearest entry."""
    w, h = image.size
    lit = []
    for r, g, b, a in image.convert('RGBA').getdata():
        r, g, b = (c * a // 255 for c in (r, g, b))
        lit.append((r, g, b) if max(r, g, b) >= threshold else None)
    own = [c for c in lit if c is not None]
    entries = fit_palette(own * weight + list(extra))
    cache = {}
    indices = [0 if c is None else nearest_entry(c, entries, cache) for c in lit]
    return w, h, palette_words(entries), pack_indices(indices, w, h)

def fx_parts(image, box, scale, density, premultiplied=False, tone=None, threshold=FX_THRESHOLD):
    """One effect frame as light on black: its colour premultiplied by its alpha, cut to `density`
    screen pixels a texel at the size `box` (world units, corners as the draw takes them) shows it
    at, faded to nothing over `FX_EDGE_FADE` texels at the frame's edge, then split into parts of
    at most FX_PART texels a side (one animation slot each; a part with no light is dropped).
    Returns [(part image, its box)]: parts abut exactly, sharing the float their edge is computed from."""
    w = max(1, round(abs(box[2] - box[0]) * scale / density))
    h = max(1, round(abs(box[3] - box[1]) * scale / density))
    if premultiplied:
        lit = image.convert('RGB').resize((w, h), Image.Resampling.LANCZOS)
    else:
        r, g, b, a = image.convert('RGBA').split()
        lit = Image.merge('RGB', [ImageChops.multiply(c, a) for c in (r, g, b)]).resize((w, h), Image.Resampling.LANCZOS)
    if tone is not None:
        gamma, gain = tone
        lit = lit.point([min(255, round(255 * gain * (v / 255) ** gamma)) for v in range(256)] * 3)
    ramp = lambda n: [min(1.0, min(i + 0.5, n - i - 0.5) / FX_EDGE_FADE) for i in range(n)]
    fx, fy = ramp(w), ramp(h)
    mask = Image.new('L', (w, h))
    mask.putdata([round(255 * fy[y] * fx[x]) for y in range(h) for x in range(w)])
    lit = Image.merge('RGB', [ImageChops.multiply(c, mask) for c in lit.split()])
    nx, ny = -(-w // FX_PART), -(-h // FX_PART)
    tw, th = -(-w // nx), -(-h // ny)
    parts = []
    for ty in range(0, h, th):
        for tx in range(0, w, tw):
            x1, y1 = min(w, tx + tw), min(h, ty + th)
            part = lit.crop((tx, ty, x1, y1))
            # Only the texels that carry light are kept: the part is cut to their box, so the upload and the
            # GPU's texel fetches skip the clear margins.
            lit_box = part.convert('L').point(lambda v: 255 if v >= threshold else 0).getbbox()
            if lit_box is None:
                continue
            # The part's own corners: `tx` and `ty` stay the loop's, so the next part of the row starts where it should.
            left, top, right, bottom = tx + lit_box[0], ty + lit_box[1], tx + lit_box[2], ty + lit_box[3]
            part = lit.crop((left, top, right, bottom))
            across = lambda t: box[0] + (box[2] - box[0]) * t / w
            down = lambda t: box[3] + (box[1] - box[3]) * t / h
            parts.append((part, [across(left), down(bottom), across(right), down(top)]))
    return parts

def body_parts(image, box, scale, shrink):
    """One body frame (straight alpha, drawn blended like the Knight) at `shrink` texels of the Knight's density a texel,
    split into parts of at most FX_PART texels a side, each cut to the box of its covered texels (a part with none is
    dropped). Returns [(part image, its box, its origin in the frame)]: parts abut exactly, as `fx_parts`' do."""
    w = max(1, math.ceil((box[2] - box[0]) * scale / shrink))
    h = max(1, math.ceil((box[3] - box[1]) * scale / shrink))
    frame = image.convert('RGBA').resize((w, h), Image.Resampling.LANCZOS)
    nx, ny = -(-w // FX_PART), -(-h // FX_PART)
    tw, th = -(-w // nx), -(-h // ny)
    parts = []
    for ty in range(0, h, th):
        for tx in range(0, w, tw):
            cell = frame.crop((tx, ty, min(w, tx + tw), min(h, ty + th)))
            covered = cell.getchannel('A').point(lambda a: 255 if a else 0).getbbox()
            if covered is None:
                continue
            left, top, right, bottom = tx + covered[0], ty + covered[1], tx + covered[2], ty + covered[3]
            across = lambda t: box[0] + (box[2] - box[0]) * t / w
            down = lambda t: box[3] + (box[1] - box[3]) * t / h
            parts.append((frame.crop((left, top, right, bottom)), [across(left), down(bottom), across(right), down(top)], (left, top)))
    return parts

def shelf(sizes, limit=256):
    """Shelf packing into one quantizer sheet; None when the set does not fit."""
    order = sorted(range(len(sizes)), key=lambda i: -sizes[i][1])
    positions = [None] * len(sizes)
    x = y = row = 0
    for i in order:
        w, h = sizes[i]
        if w > limit or h > limit:
            return None
        if x + w > limit:
            x, y, row = 0, y + row, 0
        if y + h > limit:
            return None
        positions[i] = (x, y)
        x += w
        row = max(row, h)
    return positions

def cook():
    source = Source()
    anim_obj, table = knight_animation(source)
    by_name = {c['name']: c for c in table['clips']}
    missing = [n for n in ORDER + LOOK_CLIPS + (HARD_LAND_CLIP,) + CRASH_CLIPS + DEATH_CLIPS + (WAKE_GROUND,) + SPELL_CLIPS + THORN_CLIPS
               + tuple(c for _, source_, c, *_ in FX_CLIPS if source_ == 'knight') if n not in by_name]
    assert not missing, f'the Knight animation lost {missing}'
    resources = source.file('resources.assets')
    scale = FOCAL / -CAM_Z
    textures, images, boxes, art_sources = {}, [], [], []

    def sprite(collection_ref, index, place=None, shrink=1):
        obj = source.ref(resources, collection_ref)
        image, box = tk_sprite(source, obj.assets_file, source.read(obj), index, textures)
        if shrink == 'fit':
            shrink = (max(1.0, (box[2] - box[0]) * scale / (SLOT_TEXELS - 0.5)), 1)
        kx, ky = shrink if isinstance(shrink, tuple) else (shrink, shrink)
        dims = tuple(max(1, math.ceil((box[i + 2] - box[i]) * scale / k)) for i, k in ((0, kx), (1, ky)))
        images.append(image.resize(dims, Image.Resampling.LANCZOS))
        if place:
            # A child's local transform: the texture stays at the unit scale
            # and the quad grows with the child's scale. A negative scale turns the corners
            # round, which draws the frame mirrored.
            lx, ly, kx, ky = place if len(place) == 4 else (*place[:2], place[2], place[2])
            box = (lx + kx * box[0], ly + ky * box[1], lx + kx * box[2], ly + ky * box[3])
        boxes.append(list(box))
        art_sources.append(f'{source.sid(obj)}:{index}')

    ball_by_name = fireball_animation(source)
    missing = [n for n in BALL_CLIPS if n not in ball_by_name]
    assert not missing, f'the Fireball animation lost {missing}'
    clips = []
    for name in ORDER + BALL_CLIPS:
        clip = by_name[name] if name in ORDER else ball_by_name[name]
        start = len(images)
        for frame in clip['frames']:
            sprite(frame['spriteCollection'], frame['spriteId'])
        clips.append(dict(name=name, start=start, count=len(clip['frames']),
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=int(clip.get('loopStart', 0))))

    effects = effect_animation(source)
    effect_loop = None
    for name, _, _ in EFFECT_CLIPS:
        clip, lx, ly, k = effects[name]
        start = len(images)
        for frame in clip['frames']:
            sprite(frame['spriteCollection'], frame['spriteId'], (lx, ly, k), BURST_SHRINK if name == 'Burst Effect' else 1)
        clips.append(dict(name=name, start=start, count=len(clip['frames']),
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=int(clip.get('loopStart', 0))))
        if name == 'Focus Effect':
            assert clip['wrapMode'] == 1
            effect_loop = clip['loopStart']

    focus_art = ROOT / '.hkpsx/ability-focus-rust'
    focus_frames = json.loads((focus_art / 'frames.json').read_text())
    assert len(focus_frames) == 6
    soul_start = len(images)
    for frame in focus_frames[:5]:
        with Image.open(focus_art / frame['name']) as image:
            images.append(image.copy())
        boxes.append(frame['box'])
        art_sources.append(frame['source'])
    clips.append(dict(name='Soul Burst', start=soul_start, count=5, fps=20, wrap=2, loop=0))

    flash_start = len(images)
    frame = focus_frames[5]
    with Image.open(focus_art / frame['name']) as image:
        images.append(image.copy())
    boxes.append(frame['box'])
    art_sources.append(frame['source'])
    clips.append(dict(name='Heal Flash', start=flash_start, count=1, fps=1, wrap=2, loop=0))

    for name in LOOK_CLIPS:
        clip = by_name[name]
        start = len(images)
        for frame in clip['frames']:
            sprite(frame['spriteCollection'], frame['spriteId'])
        clips.append(dict(name=name, start=start, count=len(clip['frames']),
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=int(clip.get('loopStart', 0))))
        if name in ('LookUp', 'LookDown'):
            assert clip['wrapMode'] == 1 and clip['loopStart'] == 1, f'{name} no longer loops from frame 1'
        else:
            assert clip['wrapMode'] == 2, f'{name} no longer plays once'

    hard_land = by_name[HARD_LAND_CLIP]
    start = len(images)
    for frame in hard_land['frames']:
        sprite(frame['spriteCollection'], frame['spriteId'])
    assert hard_land['wrapMode'] == 2, 'HardLand no longer plays once'
    assert len(hard_land['frames']) * 60 / hard_land['fps'] == 48, 'HardLand no longer lasts HARD_LANDING_TIME'
    clips.append(dict(name=HARD_LAND_CLIP, start=start, count=len(hard_land['frames']),
                      fps=int(hard_land['fps']), wrap=hard_land['wrapMode'], loop=int(hard_land.get('loopStart', 0))))

    for name in CRASH_CLIPS:
        clip = by_name[name]
        start = len(images)
        for frame in clip['frames']:
            sprite(frame['spriteCollection'], frame['spriteId'])
        assert clip['wrapMode'] == 2 and clip['fps'] == 12, f'{name} no longer plays once at 12 fps'
        clips.append(dict(name=name, start=start, count=len(clip['frames']),
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=int(clip.get('loopStart', 0))))

    for name, library_id, clip_name, k in EFFECT_LIBRARY_CLIPS:
        library = source.read(resources.objects[library_id])
        clip = next(c for c in library['clips'] if c['name'] == clip_name)
        frames = [f for f in clip['frames'] if f['spriteId'] != BLANK_SPRITE]
        assert clip['wrapMode'] == 2 and len(frames) == len(clip['frames']) - 1, f'{clip_name} changed'
        start = len(images)
        for frame in frames:
            sprite(frame['spriteCollection'], frame['spriteId'], (0.0, 0.0, k), SLASH_SHRINK)
        clips.append(dict(name=name, start=start, count=len(frames),
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=0))

    def rigid_part(name, owner, art):
        start = len(images)
        if isinstance(art, tuple):
            collection, index = art
            sprite({'m_FileID': 0, 'm_PathID': collection}, index)
        else:
            obj = resources.objects[art]
            data = obj.read()
            rect, ppu = data.m_Rect, data.m_PixelsToUnits
            w, h = rect.width / ppu, rect.height / ppu
            box = [-w / 2, -h / 2, w / 2, h / 2]
            dims = (max(1, math.ceil(w * scale)), max(1, math.ceil(h * scale)))
            images.append(data.image.convert('RGBA').resize(dims, Image.Resampling.LANCZOS))
            boxes.append(box)
            art_sources.append(source.sid(obj))
        assert len(images) == start + 1, f'{name}: one frame'
        clips.append(dict(name=name, start=start, count=1, fps=1, wrap=2, loop=0))

    for part in CORPSE_CLIPS:
        rigid_part(*part)

    # The hit's crack (HIT_CRACK), linked after the corpse parts. Each sprite is the trimmed texture of a 699x140 rect
    # pivoted at its centre: its box comes from where the trim sits in the rect.
    crack_frame_first = []
    start = len(images)
    for art in HIT_CRACK_SPRITES:
        obj = resources.objects[art]
        data, tree = obj.read(), obj.read_typetree()
        ppu, rect, pivot = tree['m_PixelsToUnits'], tree['m_Rect'], tree['m_Pivot']
        trim, at = tree['m_RD']['textureRect'], tree['m_RD']['textureRectOffset']
        x0 = (at['x'] - pivot['x'] * rect['width']) / ppu
        y0 = (at['y'] - pivot['y'] * rect['height']) / ppu
        box = [x0, y0, x0 + trim['width'] / ppu, y0 + trim['height'] / ppu]
        crack_frame_first.append(len(images))
        for part, part_box in fx_parts(data.image, box, scale, HIT_CRACK_DENSITY, threshold=HIT_CRACK_THRESHOLD):
            images.append(part)
            boxes.append(part_box)
            art_sources.append(source.sid(obj))
    crack_frame_first.append(len(images))
    clips.append(dict(name=HIT_CRACK, start=start, count=len(HIT_CRACK_SPRITES), parts=len(images) - start, fps=20, wrap=2, loop=0))

    # The hit bursts' two lights (HIT_GLOW), one part each, right after the crack.
    start = len(images)
    dot = resources.objects[420].read().image.convert('RGBA')
    glow_obj = resources.objects[3613]
    glow_tree = glow_obj.read_typetree()
    glow_side = glow_tree['m_Rect']['width'] / glow_tree['m_PixelsToUnits']
    for image, side, texels, art in ((dot, 1.0, HIT_GLOW_TEXELS[0], resources.objects[420]),
                                     (glow_obj.read().image.convert('RGBA'), glow_side, HIT_GLOW_TEXELS[1], glow_obj)):
        alpha = image.getchannel('A')
        white = Image.merge('RGBA', (alpha, alpha, alpha, Image.new('L', image.size, 255)))
        box = [-side / 2, -side / 2, side / 2, side / 2]
        parts = fx_parts(white, box, scale, side * scale / texels, premultiplied=True)
        assert len(parts) == 1, f'{HIT_GLOW}: one part a light'
        images.append(parts[0][0])
        boxes.append(parts[0][1])
        art_sources.append(source.sid(art))
    clips.append(dict(name=HIT_GLOW, start=start, count=2, fps=1, wrap=2, loop=0))

    for name in DEATH_CLIPS:
        clip = by_name[name]
        start = len(images)
        for frame in clip['frames']:
            sprite(frame['spriteCollection'], frame['spriteId'])
        assert clip['wrapMode'] == 2, f'{name} no longer plays once'
        clips.append(dict(name=name, start=start, count=len(clip['frames']),
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=int(clip.get('loopStart', 0))))
    ground = by_name[WAKE_GROUND]
    assert ground['wrapMode'] == 2 and int(ground['fps']) == 18, f'{WAKE_GROUND} changed'
    lie, rise = ground['frames'][:WAKE_GROUND_LIE_FRAMES], ground['frames'][WAKE_GROUND_LIE_FRAMES:-1]
    assert {f['spriteId'] for f in lie} == {343} and ground['frames'][-1]['spriteId'] == 7, f'{WAKE_GROUND} changed'
    # Wake Up Ground repeats sprite 349 in slots 8..12. The guest holds
    # slot 8 for that duration and uses slots 9..12 only for Prostrate Rise.
    prostrate = by_name['Prostrate Rise']['frames']
    assert [f['spriteId'] for f in rise[8:13]] == [349] * 5
    rise[9:13] = [prostrate[i] for i in (7, 8, 12, 20)]
    assert [f['spriteId'] for f in rise[9:13]] == [342, 340, 333, 339]
    for name, frames in (('Wake Up Ground Lie', lie[:1]), ('Wake Up Ground Rise', rise)):
        start = len(images)
        for frame in frames:
            sprite(frame['spriteCollection'], frame['spriteId'], None, GROUND_SHRINK)
        clips.append(dict(name=name, start=start, count=len(frames), fps=18, wrap=2, loop=0))

    # The ability effects (FX_CLIPS), last so no earlier index moves. A clip's `count` is its frames and its
    # `parts` the images they were cut into; `fx_frame_first` says where each frame's parts start.
    fx_names = {name for name, *_ in FX_CLIPS}
    fx_frame_first, fx_clip_frames, fx_samples = [], [], []
    for name, library, clip_name, lx, ly, kx, ky, density in FX_CLIPS:
        if library == 'aura':
            start = len(images)
            fx_clip_frames.append(len(fx_frame_first))
            fx_frame_first.append(len(images))
            n = max(1, round(2 * AURA_RADIUS * scale / density))
            glow = Image.new('RGB', (n, n))
            glow.putdata([tuple(round(c * max(0.0, 1 - ((x + 0.5) / n * 2 - 1) ** 2 - ((y + 0.5) / n * 2 - 1) ** 2) ** 2)
                                for c in AURA_RGB) for y in range(n) for x in range(n)])
            box = [lx - AURA_RADIUS, ly - AURA_RADIUS, lx + AURA_RADIUS, ly + AURA_RADIUS]
            for part, part_box in fx_parts(glow, box, scale, density, premultiplied=True):
                images.append(part)
                boxes.append(part_box)
                art_sources.append('resources.assets:1987')
                fx_samples += [c for c in part.getdata() if light(c) >= FX_THRESHOLD]
            clips.append(dict(name=name, start=start, count=1, parts=len(images) - start, fps=1, wrap=2, loop=0))
            continue
        if isinstance(library, tuple):
            lx, ly, kx, ky, clips_of = knight_child_effect(source, library)
            clip = next(c for c in clips_of if c['name'] == clip_name)
        else:
            clip = by_name[clip_name] if library == 'knight' else next(
                c for c in source.read(resources.objects[library])['clips'] if c['name'] == clip_name)
        assert clip['wrapMode'] == 2, f'{clip_name} no longer plays once'
        start = len(images)
        fx_clip_frames.append(len(fx_frame_first))
        for frame in clip['frames']:
            obj = source.ref(resources, frame['spriteCollection'])
            image, box = tk_sprite(source, obj.assets_file, source.read(obj), frame['spriteId'], textures)
            fx_frame_first.append(len(images))
            # A child's local transform; a negative scale turns the corners round, which draws the frame mirrored.
            placed = (lx + kx * box[0], ly + ky * box[1], lx + kx * box[2], ly + ky * box[3])
            for part, part_box in fx_parts(image, placed, scale, density, tone=FX_TONE.get(name)):
                images.append(part)
                boxes.append(part_box)
                art_sources.append(f'{source.sid(obj)}:{frame["spriteId"]}')
                # The spells' slam and heads take the palette as the earlier effects fitted it (FX_PALETTE_FROZEN).
                if name not in FX_PALETTE_FROZEN:
                    fx_samples += [c for c in part.getdata() if light(c) >= FX_THRESHOLD]
        clips.append(dict(name=name, start=start, count=len(clip['frames']), parts=len(images) - start,
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=0))
    fx_frame_first.append(len(images))

    # Desolate Dive's and Howling Wraiths' poses (SPELL_CLIPS), after the effects: the last streamed pack.
    for name in SPELL_CLIPS:
        clip = by_name[name]
        start = len(images)
        for frame in clip['frames']:
            sprite(frame['spriteCollection'], frame['spriteId'])
        clips.append(dict(name=name, start=start, count=len(clip['frames']),
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=int(clip.get('loopStart', 0))))

    # Thorns of Agony's counter (THORN_CLIPS), after the spell poses: one density for the clip, each frame cut to parts of one
    # animation slot. `thorn_frame_first` says where each frame's parts start, as `fx_frame_first` does for the effects.
    thorn_frame_first, thorn_origins = [], {}
    for name in THORN_CLIPS:
        clip = by_name[name]
        assert clip['wrapMode'] == 2, f'{name} no longer plays once'
        sprites = []
        for frame in clip['frames']:
            obj = source.ref(resources, frame['spriteCollection'])
            sprites.append((obj, frame['spriteId'], *tk_sprite(source, obj.assets_file, source.read(obj), frame['spriteId'], textures)))
        side = max(max(box[2] - box[0], box[3] - box[1]) * scale for _, _, _, box in sprites)
        shrink = max(1.0, side / (THORN_SLOTS_A_SIDE * FX_PART - 0.5))  # ceil() of the largest side stays inside the slots
        start = len(images)
        for obj, sprite_id, image, box in sprites:
            thorn_frame_first.append(len(images))
            for part, part_box, origin in body_parts(image, box, scale, shrink):
                thorn_origins[len(images)] = origin
                images.append(part)
                boxes.append(part_box)
                art_sources.append(f'{source.sid(obj)}:{sprite_id}')
        clips.append(dict(name=name, start=start, count=len(clip['frames']), parts=len(images) - start,
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=int(clip.get('loopStart', 0))))
    thorn_frame_first.append(len(images))

    # Glowing Womb's hatchling (WOMB_CLIPS), after Thorns' counter: the last streamed pack. Each distinct sprite once, at the
    # hatchling's own origin and unit scale.
    library = source.read(resources.objects[WOMB_LIBRARY])
    womb_by_name = {c['name']: c for c in library['clips']}
    missing = [n for n in WOMB_CLIPS if n not in womb_by_name]
    assert not missing, f'the Knight Hatchling library lost {missing}'
    womb_sprites, womb_sequence, womb_table = [], [], []
    for name in WOMB_CLIPS:
        clip = womb_by_name[name]
        womb_table.append((len(womb_sequence), len(clip['frames']), int(clip['fps']), clip['wrapMode'],
                           int(clip.get('loopStart', 0))))
        for frame in clip['frames']:
            key = (frame['spriteCollection']['m_FileID'], frame['spriteCollection']['m_PathID'], frame['spriteId'])
            if key not in womb_sprites:
                womb_sprites.append(key)
            womb_sequence.append(womb_sprites.index(key))
    assert len(womb_sprites) < 256, 'WOMB_SEQUENCE holds bytes'
    start = len(images)
    for file_id, path_id, sprite_id in womb_sprites:
        sprite({'m_FileID': file_id, 'm_PathID': path_id}, sprite_id)
    clips.append(dict(name=WOMB_CLIP, start=start, count=len(womb_sprites), fps=12, wrap=0, loop=0))

    # Append after every carried pack so existing clip and frame ids remain stable.
    for name, timing in zip(APPROACH_CLIPS, ((7, 10, 0), (2, 20, 2))):
        clip = by_name[name]
        if (len(clip['frames']), clip['fps'], clip['wrapMode']) != timing:
            raise ValueError(f'{name} changed, check the npc_control movement and turn timing')
        start = len(images)
        for frame in clip['frames']:
            sprite(frame['spriteCollection'], frame['spriteId'])
        clips.append(dict(name=name, start=start, count=len(clip['frames']),
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=int(clip.get('loopStart', 0))))

    # The clip clock lives in hud_state::Shell. Reuse the body palette without
    # changing the quantization of any previously linked frame.
    for name, index in zip(SHELL_POSES, (0, 1, 2, 4, 8), strict=True):
        start = len(images)
        sprite({'m_FileID': 0, 'm_PathID': 23643}, index, (0.15, 0.0, 1), 1.5)
        clips.append(dict(name=name, start=start, count=1, fps=20, wrap=2, loop=0))

    for part in SHELL_BITS:
        rigid_part(*part)

    for name, index in LIFE_SPLASH:
        start = len(images)
        sprite({'m_FileID': 0, 'm_PathID': 21014}, index, (0, 0, 2, 3), 'fit')
        clips.append(dict(name=name, start=start, count=1, fps=24, wrap=2, loop=0))

    # One CLUT per group of clips that fits a single 256x256 quantizer sheet, so
    # every frame of one animation keeps one palette.
    effect_names = {name for name, _, _ in EFFECT_CLIPS} | {'Soul Burst', 'Heal Flash'} | {name for name, _, _, _ in EFFECT_LIBRARY_CLIPS}
    groups, current = [], []
    corpse_names = {name for name, _, _ in CORPSE_CLIPS + SHELL_BITS} | {c[0] for c in LIFE_SPLASH}
    for clip in clips:
        if clip['name'] in SHELL_POSES or clip['name'] in effect_names or clip['name'] in fx_names or clip['name'] in SPELL_CLIPS + THORN_CLIPS + APPROACH_CLIPS + (WOMB_CLIP, HIT_CRACK, HIT_GLOW) or clip['name'] in corpse_names:
            continue
        indices = list(range(clip['start'], clip['start'] + clip['count']))
        if shelf([images[i].size for i in current + indices]) is None:
            assert current, f"the {clip['name']} clip alone does not fit one sheet"
            groups.append(current)
            current = indices
        else:
            current = current + indices
    if current:
        groups.append(current)
    # The effects are Screen blends in the original: premultiplied by their
    # alpha, black adding nothing, so they get palettes of their own that the
    # GPU's Add reads (`quantize_additive`).
    additive_from = len(groups)
    # The Burst's two bright frames get their own palette, last, fitted to their halo.
    burst = next(c for c in clips if c['name'] == 'Burst Effect')
    bright = list(range(burst['start'], burst['start'] + BURST_BRIGHT_FRAMES)) + list(range(soul_start, soul_start + 5))
    current = []
    for clip in clips:
        if clip['name'] not in effect_names or clip['name'] == 'Heal Flash' or clip['name'] in fx_names:
            continue
        indices = [i for i in range(clip['start'], clip['start'] + clip['count']) if i not in bright]
        if shelf([images[i].size for i in current + indices]) is None:
            assert current, f"the {clip['name']} clip alone does not fit one sheet"
            groups.append(current)
            current = indices
        else:
            current = current + indices
    if current:
        groups.append(current)
    bright_clut = len(groups)
    groups.append(bright)
    assert len(groups) <= CLUT_ROWS, f'{len(groups)} palettes exceed the {CLUT_ROWS} reserved rows'
    flash_clut = len(groups)
    groups.append([flash_start])

    # The frames of a streamed clip are written to their pack's file, not to the linked blob. The guest numbers the
    # frames in `order`: every linked frame in cook order, then each pack's frames in STREAM_PACKS order, so the linked
    # table is a prefix and each pack a run of numbers. Only the numbering moves a frame: the palettes and texels above
    # are fitted and coded in cook order whatever pack a frame lands in.
    by_clip = {c['name']: c for c in clips}
    span = lambda clip: range(clip['start'], clip['start'] + clip.get('parts', clip['count']))
    pack_of = {}
    for k, (pack, _, names) in enumerate(STREAM_PACKS):
        for name in names:
            for i in span(by_clip[name]):
                assert i not in pack_of, f'{pack}: frame {i} is in two packs'
                pack_of[i] = k
    order = [i for i in range(len(images)) if i not in pack_of]
    resident_frames = len(order)
    pack_ranges = []
    for _, _, names in STREAM_PACKS:
        start = len(order)
        for name in names:
            order.extend(span(by_clip[name]))
        pack_ranges.append((start, len(order)))
    assert sorted(order) == list(range(len(images)))
    number = {i: n for n, i in enumerate(order)}
    pack_blobs = [bytearray() for _ in STREAM_PACKS]
    palettes, blob, frames = [], bytearray(), [None] * len(images)
    raw_bytes = 0
    for clut_index, group in enumerate(groups):
        positions = shelf([images[i].size for i in group])
        sheet = Image.new('RGBA', (256, 256))
        for i, origin in zip(group, positions):
            sheet.paste(images[i], origin)
        if clut_index == flash_clut:
            assert group == [flash_start] and positions == [(0, 0)]
            sw = 256
            palette = (focus_art / 'flash-pal.bin').read_bytes()
            packed = (focus_art / 'flash-sheet.4bpp').read_bytes()
            assert len(palette) == 32 and len(packed) == 256 * 256 // 2
        else:
            sw, _, palette, packed = (lambda s: quantize_additive_shared(s, BURST_BRIGHT_THRESHOLD, fx_samples, FX_PALETTE_BURST_WEIGHT) if clut_index == bright_clut else quantize_additive(s) if clut_index >= additive_from else quantize_alpha_coverage(s, 128))(sheet)
        palettes.append(palette)
        for i, (x0, y0) in zip(group, positions):
            image = images[i]
            stride = (image.width + 3) // 4 * 2
            texels = bytearray(stride * image.height)
            for y in range(image.height):
                for x in range(image.width):
                    byte = packed[(y + y0) * ((sw + 1) // 2) + (x + x0) // 2]
                    nibble = (byte >> (((x + x0) & 1) * 4)) & 15
                    texels[y * stride + x // 2] |= nibble << ((x & 1) * 4)
            assert len(texels) <= SLOT_BYTES and image.width <= 64 and image.height <= 64, f'ability frame {i} ({image.width}x{image.height}) exceeds one 64x64 animation slot'
            coded = packbits(bytes(texels))
            assert unpackbits(coded) == bytes(texels)
            target = pack_blobs[pack_of[i]] if i in pack_of else blob
            frames[i] = dict(offset=len(target), width=image.width, height=image.height,
                             bounds=boxes[i], clut=clut_index)
            target.extend(coded)
            raw_bytes += len(texels)

    # The effect parts carry no palette of their own: each texel takes the nearest entry of the bright
    # palette, which was fitted to them (and to the Burst), in colour.
    entries = [tuple((word >> shift & 31) * 255 // 31 for shift in (0, 5, 10))
               for word in struct.unpack('<16H', palettes[bright_clut])[1:] if word]
    nearest_cache = {}
    for clip in clips:
        if clip['name'] not in fx_names:
            continue
        for i in range(clip['start'], clip['start'] + clip['parts']):
            image = images[i]
            w, h = image.size
            data = list(image.getdata())
            stride = (w + 3) // 4 * 2
            texels = bytearray(stride * h)
            for y in range(h):
                for x in range(w):
                    colour = data[y * w + x]
                    if light(colour) >= FX_THRESHOLD:
                        texels[y * stride + x // 2] |= nearest_entry(colour, entries, nearest_cache) << ((x & 1) * 4)
            coded = packbits(bytes(texels))
            assert unpackbits(coded) == bytes(texels)
            assert len(texels) <= SLOT_BYTES and w <= FX_PART and h <= FX_PART, f'effect part {i} ({w}x{h}) exceeds one 64x64 animation slot'
            target = pack_blobs[pack_of[i]]
            frames[i] = dict(offset=len(target), width=w, height=h, bounds=boxes[i], clut=bright_clut)
            target.extend(coded)
            raw_bytes += len(texels)

    # The crack's parts the same way, into the linked blob.
    crack, glow = by_clip[HIT_CRACK], by_clip[HIT_GLOW]
    assert crack['start'] + crack['parts'] == glow['start'], 'the hit lights follow the crack'
    for i in range(crack['start'], glow['start'] + glow['count']):
        assert i not in pack_of, 'the crack is not linked'
        image = images[i]
        threshold = HIT_CRACK_THRESHOLD if i < glow['start'] else FX_THRESHOLD
        w, h = image.size
        data = list(image.getdata())
        stride = (w + 3) // 4 * 2
        texels = bytearray(stride * h)
        for y in range(h):
            for x in range(w):
                colour = data[y * w + x]
                if light(colour) >= threshold:
                    texels[y * stride + x // 2] |= nearest_entry(colour, entries, nearest_cache) << ((x & 1) * 4)
        coded = packbits(bytes(texels))
        assert unpackbits(coded) == bytes(texels)
        assert len(texels) <= SLOT_BYTES and w <= FX_PART and h <= FX_PART, f'crack part {i} ({w}x{h}) exceeds one 64x64 animation slot'
        frames[i] = dict(offset=len(blob), width=w, height=h, bounds=boxes[i], clut=bright_clut)
        blob.extend(coded)
        raw_bytes += len(texels)

    # The spell poses take the palette of the body sheet holding SPELL_PALETTE_CLIP: each texel's coverage class as
    # `quantize_alpha_coverage` decides it, then the nearest colour of that class in the palette.
    anchor = by_clip[SPELL_PALETTE_CLIP]['start']
    spell_clut = next(k for k, group in enumerate(groups) if anchor in group)
    for name in SPELL_CLIPS + THORN_CLIPS + (WOMB_CLIP,) + APPROACH_CLIPS + ('Shell 0', 'Shell 1', 'Shell 2', 'Shell 8'):
        clip = by_clip[name]
        for i in range(clip['start'], clip['start'] + clip.get('parts', clip['count'])):
            image = images[i]
            texels = coverage_texels(image, palettes[spell_clut], thorn_origins.get(i, (0, 0)))
            coded = packbits(texels)
            assert unpackbits(coded) == texels
            assert len(texels) <= SLOT_BYTES and image.width <= 64 and image.height <= 64, f'spell frame {i} exceeds one animation slot'
            target = pack_blobs[pack_of[i]]
            frames[i] = dict(offset=len(target), width=image.width, height=image.height, bounds=boxes[i], clut=spell_clut)
            target.extend(coded)
            raw_bytes += len(texels)

    # The corpse parts take the same body palette, into the linked blob.
    for name in tuple(c[0] for c in CORPSE_CLIPS) + ('Shell 4',) + tuple(c[0] for c in SHELL_BITS + LIFE_SPLASH):
        i = by_clip[name]['start']
        assert i not in pack_of, f'{name} is not linked'
        image = images[i]
        texels = coverage_texels(image, palettes[spell_clut])
        coded = packbits(texels)
        assert unpackbits(coded) == texels
        assert len(texels) <= SLOT_BYTES and image.width <= 64 and image.height <= 64, f'{name} exceeds one animation slot'
        frames[i] = dict(offset=len(blob), width=image.width, height=image.height, bounds=boxes[i], clut=spell_clut)
        blob.extend(coded)
        raw_bytes += len(texels)

    palette_bytes = b''.join(palettes)
    payload = bytes(palette_bytes) + bytes(blob)
    (ROOT / 'data/ability-art.hk').write_bytes(payload)
    # From here on frames, clips and the part tables are in the guest's numbering (`order`).
    frames = [frames[i] for i in order]
    art_sources = [art_sources[i] for i in order]
    for clip in clips:
        assert [number[i] for i in span(clip)] == list(range(number[clip['start']], number[clip['start']] + len(span(clip)))), f"{clip['name']} is split"
        clip['start'] = number[clip['start']]

    def renumber(firsts):
        # A table of where each frame's parts start, ending with the end of the last: one run of numbers in both orders.
        base = number[firsts[0]]
        assert all(number[i] == base + i - firsts[0] for i in range(firsts[0], firsts[-1])), 'a part table is split'
        return [base + i - firsts[0] for i in firsts]
    fx_frame_first, thorn_frame_first, crack_frame_first = map(renumber, (fx_frame_first, thorn_frame_first, crack_frame_first))
    pack_payloads = []
    for (_, path, _), (start, end), coded in zip(STREAM_PACKS, pack_ranges, pack_blobs):
        table = b''.join(struct.pack(STREAM_RECORD, f['offset'], f['width'], f['height'], f['clut'],
                                     *(round(v * 65536) for v in f['bounds'])) for f in frames[start:end])
        pack_payloads.append(table + bytes(coded))
        (ROOT / path).write_bytes(pack_payloads[-1])
    lines = [
        '// Generated Knight ability art; no embedded retail source dump.',
        f'pub const CLUT_RECT:(u16,u16,u16,u16)=({CLUT[0]},{CLUT[1]},{CLUT[2]},{CLUT[3]});',
        f'pub const PALETTE_BYTES:usize={len(palette_bytes)};',
        f'pub const PALETTE_COUNT:usize={len(palettes)};',
        'pub const CLUT_Y:&[u16]=&[' + ','.join(str(FLASH_CLUT_Y if i == flash_clut else CLUT[1] + i) for i in range(len(palettes))) + '];',
        'pub const ABILITY_CLIPS:&[Clip]=&[' + ','.join(
            'Clip{' + ','.join(f'{k}:{c[k]}' for k in ('start', 'count', 'fps', 'wrap')) + '}'
            for c in clips) + '];',
        # tk2d loopStart of every clip, which only a wrap-1 (loop section) clip reads.
        'pub const ABILITY_LOOP:&[u8]=&[' + ','.join(str(c['loop']) for c in clips) + '];',
        'pub const ABILITY_FRAMES:&[Frame]=&[' + ','.join(
            'Frame{offset:%d,width:%d,height:%d,clut:%d,bounds:[%s]}' % (
                f['offset'], f['width'], f['height'], f['clut'],
                ','.join(str(round(v * 65536)) for v in f['bounds']))
            for f in frames[:resident_frames]) + '];',
        f'pub const FRAME_COUNT:usize={len(frames)};',
        '/// Each streamed pack\'s (first frame, frame count), in `STREAM_PACKS` order.',
        'pub const STREAM_PACKS:&[(usize,usize)]=&[' + ','.join(f'({start},{end - start})' for start, end in pack_ranges) + '];',
    ]
    lines.append(f'pub const FOCUS_EFFECT_LOOP_START:usize={effect_loop};')
    # Glowing Womb's clips over the distinct sprites of WOMB_CLIP: (offset into WOMB_SEQUENCE, frames, fps, wrap, loop start).
    lines.append('pub const WOMB_CLIPS:&[(u16,u8,u8,u8,u8)]=&[' + ','.join(f'({o},{n},{f},{w},{l})' for o, n, f, w, l in womb_table) + '];')
    lines.append('pub const WOMB_SEQUENCE:&[u8]=&[' + ','.join(map(str, womb_sequence)) + '];')
    # The effect clips' frames: a frame is `FX_FRAMES[n]..FX_FRAMES[n + 1]` of the parts it was cut into, and clip
    # `FX_FIRST_CLIP + k` starts at frame `FX_CLIP_FRAMES[k]`.
    lines.append(f'pub const FX_FIRST_CLIP:usize={clips.index(by_clip[FX_CLIPS[0][0]])};')
    lines.append('pub const FX_CLIP_FRAMES:&[u16]=&[' + ','.join(map(str, fx_clip_frames)) + '];')
    lines.append('pub const FX_FRAMES:&[u16]=&[' + ','.join(map(str, fx_frame_first)) + '];')
    # Thorns of Agony's frames the same way: frame `n` of the clip is `THORN_FRAMES[n]..THORN_FRAMES[n + 1]` of its parts.
    lines.append('pub const THORN_FRAMES:&[u16]=&[' + ','.join(map(str, thorn_frame_first)) + '];')
    lines.append('pub const HIT_CRACK_FRAMES:&[u16]=&[' + ','.join(map(str, crack_frame_first)) + '];')
    code = '\n'.join(lines) + '\n'
    (ROOT / 'data/ability-art.rs').write_text(code)
    report = {'clips': clips, 'frames': len(frames), 'palettes': len(palettes),
              'payload_bytes': len(payload), 'stream_packs': {pack: len(data) for (pack, _, _), data in zip(STREAM_PACKS, pack_payloads)}, 'texel_bytes_uncoded': raw_bytes, 'clut_rect': list(CLUT), 'clut_rows': CLUT_ROWS,
              'animation': source.sid(anim_obj), 'art_sources': art_sources,
              'payload_sha256': hashlib.sha256(payload).hexdigest(),
              'storage': 'run-length coded per frame, in linked RAM or (STREAM_PACKS) in carried pool modules read from the disc; frames are decoded into VRAM through the shared 64x64 animation slots',
              'limitations': ['The Crystal Heart has no clip here: its SD set is a separate '
                              'charge, dash and wall-hit sequence that P15 has not modelled.']}
    dump(ROOT / '.hkpsx/ability-art.json', report)
    print(f'Ability art: {len(frames)} original frames across {len(clips)} clips, '
          f'{len(palettes)} palettes, {len(payload)} linked bytes, streamed packs '
          + ', '.join(f'{pack} {len(data)}' for (pack, _, _), data in zip(STREAM_PACKS, pack_payloads)))

if __name__ == '__main__':
    cook()
