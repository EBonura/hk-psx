"""Streaming code modules: enemy families and bosses that travel with their rooms.

A module is the code one or more rooms need and the rest of the game does not:
a boss, or an enemy family. It is not linked to run anywhere in particular.
Module k is linked at its own address in a link-only space, LINK_BASE +
k * LINK_STRIDE (an alias of low RAM nothing ever executes), and the guest
copies it to wherever the code pool has room, then relocates it
(game/src/modules.rs). Every room's disc group starts with one code chunk: the
packages of the modules its actors need, so the scene streamer's predictive
prefetch brings a room's code in with the rest of the room, and the guest
installs it in the background before the Knight reaches the gate.

Relocation is kept to four cases, all checked here:
- J26 (`j`/`jal`) into the module: found by scanning the module's code and
  its trampoline area, so the hazard patcher's own jumps are covered;
- HI16/LO16 pairs for the module's own tables: a module is under 64 KiB and
  linked at an address whose low half is 0x8000, so every HI16 holds the same
  value, and the guest never places one across a 64 KiB `lui` window
  boundary, so it can rewrite every HI16 to the window it landed in and
  shift every LO16 by one constant;
- W32 words (switch tables) into the module.
A module may not refer to another module.

Resident code reaches a module only through import sites: every resident
`j`/`jal` (in .text or in the hazard trampolines) and every resident data word
that targets a module's link space. The build writes the site list into the
EXE and points every site at `__hk_module_trap`; installing a module binds its
sites to where it landed, evicting it points them back at the trap. The
guest's Actor accessors also refuse a boss or family whose module is not
resident, and a room's modules are installed before its actors spawn and stay
pinned while it is resident, so no path reaches an unbound site.

Membership is by mangled section-name fragment, like the SDK script's I-cache
placement list. The module sections come before .text in the script because
LLD gives an input section to the first rule that matches it.
"""

# MODULE RULES (code that lives in a room module; harden() refuses a link that breaks one):
# 1. No two functions in different modules, or in a module and resident code, may be
#    identical: LLVM's merge-functions pass folds them into one body in one place (a
#    shared empty closure or a copied arena hook is enough). Call one resident function
#    instead. Building with -Zmerge-functions=disabled would prevent the fold for every
#    function at about 4 KB of resident code, so the guard is the check, not the flag.
# 2. No `match` that becomes a jump table inside a module: the hazard scanner cannot bound
#    its `jr`. Use a lookup table or range checks.
# 3. A module is only entered through `modules::require`/`loaded` checks in resident code.

import hashlib
import os
import re
import struct
from bisect import bisect_right
from pathlib import Path

# Greenpath's Hornet is in the build when the Hornet postpass has written her art table (host/hk-cook hornet_scene.rs; her art is a
# boss bank carried by Fungus1_04, docs/BOSS-ART.md). HK_HORNET_ART=off leaves her out: then no code, data module or guest feature
# exists for her.
HORNET = os.environ.get('HK_HORNET_ART') != 'off' and (Path(__file__).resolve().parents[1] / 'data' / 'hornet_art.rs').exists()
LINK_BASE = 0x80408000
LINK_STRIDE = 0x10000
TRAMP_WORDS = 96
MAX_IMPORTS = 256
# Module ids the guest's resident set holds (two words). A room's own set is two words too: SCENE_MODULES holds the first 32
# ids, SCENE_MODULES_HI the rest (24 more, sparse), so room modules and room art take any id below 56 and the carried packages
# (a few, last in the id order) the top of the second word.
MAX_MODULES = 64
ROOM_MODULE_IDS = 56
# The pool: a fixed region below the stack reserve. A module never straddles
# a 64 KiB `lui` window boundary inside it (the guest's allocator skips them).
# 100 KiB since the FSM v2 kernel (2026-10-17, was 92 KiB since the 2026-10-02 merge): at 96 KiB the merged resident image
# overflowed RAM by 2,944 bytes. The worst room plus the carried Shade art
# needs 80,972 bytes, under this less the 4 KiB window fence.
# 111.75 KiB (0x1BF00) since Greenpath's Hornet (2026-10-18): her `hornet` module is 65,312 bytes, which only one window can hold,
# the window [0x801D8000, 0x801E8000), so the pool starts exactly there (the pool's end is the stack reserve's). Her room is then
# the module, 4,096 bytes of state and the carried Shade (99,796 bytes) in 114,432. At 100 KiB (base 0x801DAF00) the pool holds no
# window of more than 53,504 bytes, and the build did not say so: the gate searched forever (host/hk-build module_publish.rs
# now refuses a module wider than the widest window the pool holds).
from stack_budget import STACK_INIT, STACK_RESERVE
# The stack reserve's floor: the pool ends there. It moves down with the scene core's window (host/stack_budget.py).
STACK_FLOOR = STACK_INIT - STACK_RESERVE
# 0x1B000 (+2 KiB) at the repin to SDK main c75f63928 (2026-11-06): the same module sources compile larger (debris +740 B,
# aspid +424, climber +224, fsm3_body +180: `debris::unit` is no longer inlined, same toolchain), and the worst room (10, nine carried
# modules) then needed 105,768 of the 104,448 B the old pool leaves after the fence.
RETAIL_POOL_BYTES = 0x1B000
# A dev 8 MiB build (host/dev_ram.py) grows the pool by DEV_POOL_EXTRA, taken from the dev link's headroom: features run
# before they fit, and the fit phase brings every room back under the retail pool (fit-ledger.tsv). 2026-12-04: the FSM
# round 5 types and the new adapters put Fungus1_01's own modules (room 57) at 106,636 B against a gate limit of 106,496 B
# (the pool less its 4 KiB fence), and room 61 at 108,032 B; the gate admission failed and the load trapped. 16 KiB holds
# the worst room with about 14 KiB for the next FSM rounds. Retail is unchanged. 2026-12-04: 20 KiB once the Acid Flyer and
# the Mosquito run their trees: the `mosquito` module carries both adapters and banks, and Fungus1_09 (room 53) needs
# 126,348 B; the dev link had room after the tree tables left it (enemies.rs walker_trees, HK_DEV_TREES). 12-05: 132,664 B
# after the light tier's child identity (fsm3_body) and the features merge. 12-05: 0x9600 (37.5 KiB) when the Moss Walker and
# the Moss Charger run their trees: room 54 carries both modules and needs 144,752 B, 9,584 over the 0x7000
# pool's 135,168 B limit (fit-ledger.tsv); the low image's room came from the alpha covers (host/dev_ram.py).
# 15 KiB since 2026-12-05: Hornet's world hit stop, effect curves, title cards and Heavy Blow put `.bss` 872 B past the
# 16 KiB pool's base; the worst room is then room 18 at 119,064 B of the 121,856 B the gate allows.
# 14 KiB since the same day: the buried walkers' walk table (`HK_ACT_BURIED`) and Hornet's terrain lookup put it 744 B
# past again; room 18 then has 120,832 B.
# 0x9600 again once both lines meet: room 54 still needs 144,752 B, and the render tables moved above 2 MiB
# (host/dev_ram.py) give the low image the room Hornet's additions took.
DEV_POOL_EXTRA = 0x9600
import dev_ram as _dev_ram
POOL_BYTES = RETAIL_POOL_BYTES + (DEV_POOL_EXTRA if _dev_ram.ON else 0)
# Where `main` starts in every build (game/src/main.rs `.psx_hot.00_main`, aligned to 64 after psx-rt's 1,040-byte
# `_start` at 0x80010000, SDK 80d432926e69); `layer` makes the link fail anywhere else.
MAIN_ADDRESS = 0x80010440
MEASURE_OVERLAP = int(os.environ.get('HK_MEASURE_OVERLAP', '0'), 0)

def _sim(*mods):
    return tuple(f'*6hk_sim{len(m)}{m}*' for m in mods)


def _actor(*fns):
    return tuple(f'*Actor{len(f)}{f}*' for f in fns)


def _menu(*fns):
    """Functions of game/src/menu.rs (the title), not of its `state` submodule (the settings the pause menu shares)."""
    return tuple(f'*6hk_psx4menu{len(f)}{f}*' for f in fns)


MODULES = {
    # Each boss's own landing, slam and roar effects (game/src/enemies/impacts.rs) ride its module: only its apply calls them.
    'false_knight': _sim('false_knight') + _actor('apply_false_knight', 'advance_false_knight', 'strike_false_knight')
                    + ('*7enemies7impacts12false_knight*',),
    # Keep the synchronous FnMut adapter closure resident; only the actual
    # advance method belongs to cold code, so its callback pointer cannot escape.
    'mawlek': _sim('mawlek') + _actor('apply_mawlek', 'strike_mawlek') +
              ('_RNv*Actor14advance_mawlek*', '_RINv*Actor14advance_mawlek*', '*7enemies7impacts6mawlek*'),
    'husks': _sim('husk_guard', 'zombie_shield') + _actor('advance_husk_guard', 'advance_zombie_shield', 'shield_senses'),
    'vengefly': _sim('vengefly') + _actor('advance_vengefly', 'vengefly_senses'),
    'gruzzer': _sim('gruzzer') + _actor('advance_gruzzer'),
    # The enemy-family pipeline's adapter (host/enemy_families.json): one module for every family that runs its original
    # PlayMaker trees on the compact tier. The families' banks are data inside it; their action code is the fsm3 modules.
    'actor_fsm': _sim('fsm_actor') + _actor('spawn_fsm_actor', 'advance_fsm_actor', 'advance_fsm_dead', 'fsm_bounds', 'fsm_draw'),
    # Gruz Mother: its controller, its arena handling and its corpse and
    # burster; the seven reserve flies it releases are the Gruzzer module's.
    # The module also holds the Vengefly King (game/src/enemies/vengefly_king.rs, its controller and its
    # bank's tables): Fungus1_20_v02 carries it for the King alone, and the resident set has no code id to
    # spare for a module of its own (31 of 31). Its summons are Vengeflies, the `vengefly` module's.
    'gruz_mother': _sim('gruz_mother', 'vengefly_king') + _actor('apply_gruz', 'advance_gruz', 'advance_gruz_dead',
                                                'strike_gruz') + ('*7enemies13vengefly_king*', '*7enemies7impacts4gruz*'),
    # The Mosquito's module also holds the Acid Flyer (one room, 1.6 KB): the resident mask has 32 bits.
    'mosquito': _sim('mosquito', 'acid_flyer', 'acid_flyer_fsm', 'mosquito_fsm') + _actor('advance_mosquito', 'advance_acid_flyer')
                + ('*7enemies20acid_flyer_tree_tick*', '*7enemies19acid_flyer_tree_new*', '*7enemies18mosquito_tree_tick*',
                   '*7enemies17mosquito_tree_new*'),
    'moss_walker': _sim('moss_walker', 'moss_walker_fsm') + _actor('advance_moss_walker')
                   + ('*7enemies21moss_walker_tree_tick*', '*7enemies20moss_walker_tree_new*'),
    # The Moss Knight (game/src/enemies/moss_knight.rs, its controller and its bank's tables): Fungus1_21 and Fungus1_32
    # carry it for their knights. Its own module since the mask grew to 64 bits: inside `moss_walker` it rode every Moss
    # Walker room (Fungus1_10's pool, the worst, carried its 11 KB for nothing).
    'moss_knight': _sim('moss_knight') + ('*7enemies11moss_knight*',),
    'fat_fly': _sim('fat_fly', 'fat_fly_fsm') + _actor('advance_fat_fly') + ('*7enemies17fat_fly_tree_tick*',),
    'moss_charger': _sim('moss_charger', 'moss_charger_fsm')
                    + _actor('advance_moss_charger', 'step_moss_charger', 'finish_moss_charger')
                    + ('*7enemies22moss_charger_tree_tick*', '*7enemies21moss_charger_tree_new*',
                       '*7enemies25moss_charger_tree_blocked*'),
    # The Massive Moss Charger (game/src/enemies/mega_moss_charger.rs, its controller and its bank's tables): Fungus1_29
    # carries it for the boss. Its own module for the same reason as the Moss Knight's: the Moss Charger rooms no longer
    # carry the boss.
    'mega_moss_charger': _sim('mega_moss_charger') + ('*7enemies17mega_moss_charger*',),
    # Its corpse and the Nibblers, apart: at under 4,352 bytes they take the head of the pool, which the room's largest module
    # cannot start in without crossing a window, and together with the boss they fit nowhere.
    'mega_moss_corpse': _sim('mega_moss_corpse') + ('*7enemies16mega_moss_corpse*',),
    # The Baldur's module also holds the Elder Baldur's Blocker (its rooms carry both modules, so the merge costs no pool
    # bytes anywhere): a resident mask bit for the Knight's second optional effects pack.
    'baldur': _sim('baldur', 'blocker', 'baldur_fsm') + _actor('advance_baldur', 'advance_blocker')
              + ('*7enemies16baldur_tree_tick*', '*7enemies15baldur_tree_new*', '*7enemies18baldur_tree_recoil*',
                 '*7enemies18baldur_tree_senses*'),
    'aspid': _sim('aspid', 'aspid_fsm') + _actor('advance_aspid') + ('*7enemies15aspid_tree_tick*',),
    'hatcher': _sim('hatcher', 'hatcher_fsm') + _actor('advance_hatcher', 'advance_baby')
               + ('*7enemies17hatcher_tree_tick*', '*7enemies14baby_tree_tick*'),
    # The Pigeon's module also holds Hornet's three Greenpath sightings (game/src/enemies/hornet_encounter.rs and
    # hk_sim::hornet_encounter): Fungus1_02, Fungus1_10 and Fungus1_30 carry it for her alone, and the resident set has
    # no code id to spare for a module of its own.
    'pigeon': _sim('pigeon', 'hornet_encounter', 'pigeon_fsm') + _actor('advance_pigeon', 'pigeon_senses', 'pigeon_tree_tick')
              + ('*7enemies16hornet_encounter*', '*9scene_sfx14pigeon_takeoff*'),
    # climber_ray_hit stays resident: the SDK scan cannot resolve its
    # modulo-indexed switch table once the table is in a module.
    # Formatting vtables stay resident; only actual controller methods are cold.
    'climber': ('_RNvM*6hk_sim7climber*',) + _actor('advance_climber'),
    # Room logic behind entry-point guards (modules::loaded): Sly's shelf
    # screen, the Snail Shaman's drawing, Cornifer's conversation.
    # The shelf's `tick` rides it too (7 KB): frame::interact calls `shop::idle` while the module is not resident.
    # The shop's module also holds Sly's rescue in Room_ruinhouse (game/src/sly.rs: the conversation, its drawing and its
    # text, which is one byte string with its line and page tables so the whole of it travels here): both are Sly's,
    # each room carries the pair, and the resident set has no bit to spare for a module of its own (32). Sly's entry
    # points are guarded by `modules::loaded(SHOP)`.
    # Salubra's conversation (game/src/salubra.rs, the same shape as Sly's rescue) rides it too: Room_Charm_Shop carries
    # the module for its counter. Her entry points are guarded by `modules::loaded(SHOP)` the same way.
    # The window's art (game/src/shop_art.rs: hk-cook shop-art's tiles, icon cells and palettes) is drawn by it alone.
    # Sly's and Iselda's conversations (data/npc_lines.rs `npc_shop`, host/npc_dialogue.py TEXT_MODULES) ride it too:
    # their rooms carry it already, and the shared npc_rooms beside the window would overrun their pools.
    'shop': ('*6hk_psx8dialogue8npc_shop*', '*6hk_psx8dialogue13npc_shop_here*', '*6hk_psx4shop12presentation*', '*6hk_psx8shop_art*', '*6hk_psx10linked_art10SHOP_CODED*',
             '*6hk_psx10linked_art13SHOP_CODED_AT*', '*6hk_psx4shop4tick*', '*6hk_psx3sly4live4tick*',
             '*6hk_psx3sly4live7prepare*',
             '*6hk_psx3sly8SLY_TEXT*', '*6hk_psx3sly9SLY_LINES*', '*6hk_psx3sly9SLY_PAGES*',
             '*6hk_psx7salubra4live4tick*', '*6hk_psx7salubra4live7prepare*', '*6hk_psx7salubra12SALUBRA_TEXT*',
             '*6hk_psx7salubra13SALUBRA_LINES*', '*6hk_psx7salubra13SALUBRA_PAGES*', '*6hk_psx7salubra5TALKS*'),
    # The Snail Shaman's conversation and Vengeful Spirit's pickup (`live::tick`, `Shaman::step`) and his drawing; `idle`
    # stays resident for the other rooms.
    'shaman': ('*6hk_psx6shaman4live4draw*', '*6hk_psx6shaman4live4tick*', '*6Shaman4step*', '*6hk_psx6shaman4live7prepare*'),
    'cornifer': ('*6hk_psx6mapper4live4tick*',),
    # The Grubfather's King Control and his reward table (game/src/grubfather.rs); `idle` stays resident.
    # The freed grubs' homes ride it too: their table, their prepare and their draw (`homes_prepare`, `HomeDraws`).
    'grubfather': ('*6hk_psx10grubfather4live4tick*', '*6hk_psx10grubfather5coins*', '*6hk_psx10grubfather7REWARDS*',
                   '*6hk_psx10grubfather5HOMES*', '*6hk_psx10grubfather4live13homes_prepare*',
                   '*6hk_psx10grubfather4liveNtB4_9HomeDraws4draw*'),
    # The Toll Machines' box (game/src/toll.rs): the range test, the Yes/No state and its drawing. Entry points are
    # guarded by `modules::loaded(TOLL)`; the rooms that place a machine carry it (data/toll.rs).
    # The stag stations ride it too (game/src/stag.rs: the bell, the Stag, his menu): every station room places a bell
    # box, which is a toll machine row, so it carries the module. Guarded by `modules::loaded(TOLL)` the same way.
    'toll': ('*6hk_psx4toll4live4tick*', '*6hk_psx4toll4live7prepare*', '*6hk_psx4stag4live4tick*',
             '*6hk_psx4stag4live7prepare*', '*6hk_psx4stag9STAG_TEXT*', '*6hk_psx4stag10STAG_LINES*',
             '*6hk_psx4stag10STAG_PAGES*', '*6hk_psx4stag4live4draw*'),
    # The Jiji Door and Jiji (game/src/jiji.rs): the conversation, its drawing and its text. Dirtmouth and his room carry it;
    # its entry points are guarded by `modules::loaded(JIJI)`.
    'jiji': ('*6hk_psx4jiji4live4tick*', '*6hk_psx4jiji4live7entered*', '*6hk_psx4jiji4live7prepare*',
             '*6hk_psx4jiji4live10page_lines*', '*6hk_psx4jiji4live9hide_slab*', '*6hk_psx4jiji4live9draw_slab*',
             '*6hk_psx4jijiNt*5Convo6choose*', '*6hk_psx4jiji9JIJI_TEXT*', '*6hk_psx4jiji10JIJI_LINES*',
             '*6hk_psx4jiji10JIJI_PAGES*'),
    'crawler': _sim('crawler_fsm') + _actor('advance_crawler_fsm'),
    # The shared HKFSM03 runtime's action code (hk_sim::fsm3_*, one source file per PlayMaker action family). The
    # kernel itself is resident: the simulation runs on the 1 KiB scratchpad stack, where the stack guard refuses
    # calls through pointers, so the kernel reaches each family by a direct call (an import site) and these
    # modules hold the families. A room carries the modules its banks' families map to (FAMILY_MODULE):
    # `logic` is flow, variables, events, timers and PlayerData; `world` is objects, audio and animation;
    # `body` is movement and the senses.
    'fsm3_logic': _sim('fsm3_flow', 'fsm3_math', 'fsm3_events', 'fsm3_timers', 'fsm3_playerdata'),
    'fsm3_world': _sim('fsm3_object', 'fsm3_audio', 'fsm3_animation', 'fsm3_fx'),
    # The shared Walker (hk_sim::walker, which the WalkerActions drive) and the Walker families' adapter (walker_fsm.rs, which a
    # dev build's Runner rooms run when host/walker_families.json switches a row on) ride `body` with movement.
    'fsm3_body': _sim('fsm3_transform', 'fsm3_ai'),
    # Two slices of families 4 and 5 a room carries only where a tree uses one of their ops (SPLIT_MODULES): `aim` is
    # iTween's tweens and their easing, the smooth and fixed-speed turns to a target and aiming and firing at one (the Plant Turret's, of a
    # shipping build's trees); `steer` is forces, acceleration and constraints, the target's side
    # and the WalkerActions, with the shared Walker and its families' adapter (no shipping tree's). The Vengefly's and the
    # Crawler's rooms leave both out of the pool.
    # Both Gulka families require aim. EnemyWorld::tick requires the module
    # before invoking spike_triggers, the sole source of the contact mask.
    'fsm3_aim': _sim('fsm3_aim') + ('*4Shot14spike_triggers*', '*4Shot13spike_contact*', '*4Shot9spike_hit*'),
    'fsm3_steer': _sim('fsm3_steer', 'walker', 'walker_fsm'),
    # The senses and hits (raycasts, colliders, damage): no tree of a shipping build's rooms uses them (crawler3, gruzzer3,
    # vengefly3, scripts3), so those rooms leave their 6 KB out of the pool; the critter and walker trees carry them.
    'fsm3_senses': _sim('fsm3_raycast', 'fsm3_combat', 'fsm3_collider'),
    # The title and its front-end pages (game/src/menu.rs): run once at boot, then dead. The boot reads this
    # package right before the title art (BOOT_MODULES), installs it into the pool for the title, and evicts
    # it when the first scene is loading (game/src/title.rs). `skip_drop` and the statics stay resident.
    'title': _menu('run', 'draw', 'draw_menu', 'text_width', 'text', 'centered', 'caps_index', 'caps_width', 'caps',
                   'centered_caps', 'ornament', 'logo', 'pointer', 'pointers', 'leaf', 'pointer_u', 'mix', 'rd',
                   'lerp9', 'piece', 'emitter', 'layer', 'extras', 'flourishes', 'unfurl', 'ramp', 'levels',
                   'hide_frames', 'input_at', 'present_samples', 'present', 'status', 'probe_screen', 'loading',
                   'retry', 'restore', 'upload_style', 'upload_ornaments', 'upload_font')
             # The boot's one read of the chosen save and its migration (game/src/save.rs `load`, `migrate`):
             # run once, between the title and its eviction (title.rs `load_player`).
             + ('*6hk_psx4save4load*', '*6hk_psx4save7migrate*', '*6hk_psx4save15fold_map_scenes*')
             # The Cheats page's style unlock (save.rs `unlock_styles`): its one caller is the title's settings page
             # (menu.rs `run`), so it runs only while this module is installed. A caller outside the title (an
             # ending, the Zote fight) would need it resident again, or a forwarder that checks `loaded(TITLE)`.
             + ('*6hk_psx4save13unlock_styles*',),
    # Each Lifeblood cocoon and its two Health Scuttlers (game/src/lifeblood.rs): the world's strike
    # and tick, their resident-side wrappers, and the cocoon's presentation. The blue masks in the HUD (every
    # scene) and the persistence hooks stay resident. Entry points are guarded by `modules::loaded(LIFEBLOOD)`.
    # Rigid debris (game/src/debris.rs): the bodies and their solver, the pool's spawn, tick and draw, and the
    # lookups into the scene bank's pieces (game/src/world.rs). The rotation helpers, the pool's counters and
    # its scene clear stay resident: enemies, particles and every scene's reset use them. Resident only in the
    # scenes whose bank carries pieces (`debris_scenes`); `world::State` guards its three entry points.
    'debris': ('*6debrisNt*4Body*', '*6debrisNt*4Pool5spawn*', '*6debrisNt*4Pool4tick*', '*6debrisNt*4Pool4draw*',
               '*6debrisNt*4Pool14longest_stopped*', '*6debrisNt*4Pool5piece*',
               *(f'*5world6debris{len(f)}{f}*' for f in ('decode', 'random', 'same_edge', 'launch_range', 'mulq', 'divq',
                                                         'dot', 'crossq', 'supports', 'kinetic', 'length', 'unit',
                                                         'crossing', 'scaled', 'keep')),
               '*5world13fragment_spec*', '*5world13fragment_look*', '*5world15owner_fragments*',
               '*5world14fragment_frame*'),
    'lifeblood': ('*9lifebloodNt*5World11strike_with*', '*9lifebloodNt*5World9tick_with*',
                  '*9lifebloodNt*5World6strike*', '*9lifebloodNt*5World4tick*',
                  '*9lifeblood12presentation5apply*', '*9lifeblood12presentation4draw*',
                  '*9lifeblood12presentation10draw_frame*'),
}
# The actor bank reader (game/src/actor_bank.rs): binding a scene's bank, handing the bytes to the reader, and the part decode
# (the shared hk_format::boss decoder, one instance per reader, so this module carries its own). The scenes that have a bank
# carry it beside the bank's data package (`scene_modules`); the resident side keeps the statics, the table reads and the
# draw (`boss_hooks::bind_bank` and `upload` guard their calls with `modules::loaded`).
MODULES['bank_reader'] = ('*10actor_bank3set*', '*10actor_bank6attach*', '*10actor_bank6upload*', '*10actor_bank6Pieces*')
if HORNET:
    # The fight (hornet_fight.rs), her two trees (hornet.rs), the boss tier's action code (fsm3b, which the resident kernel
    # reaches through one import site) and the scene objects it acts on (fsm3_world), and the guest side that ticks and draws
    # her (enemies/hornet.rs).
    MODULES['hornet'] = (_sim('hornet', 'hornet_fight', 'fsm3b', 'fsm3_world') + ('*7enemies6hornet4tick*', '*7enemies6hornet5saved*', '*7enemies6hornet11place_trees*') +
                         # What the boss tier added to the resident kernel's types, which only its handlers and the adapter call.
                         # `Ctx::comp` and `Ctx::set_comp` are resident: the light tier's families (fsm3_logic, fsm3_world,
                         # fsm3_body modules) call them too since the interpreter batches of 11-30.
                         tuple(f'*{len(t)}{t}{len(f)}{f}*' for t, f in (
                             ('Ctx', 'pd_read_at'), ('Ctx', 'set_of'),
                             ('Block', 'set_active'), ('Block', 'inactive'), ('Block', 'set_bit'), ('Block', 'obj'),
                             ('Block', 'set_obj'), ('Tree', 'set_active'), ('Tree', 'set_bit'), ('Tree', 'obj'),
                             ('Tree', 'set_obj'))))
if HORNET:
    # Her drawing: the boss bank reader and the queue of parts (game/src/boss_bank.rs) and the draw pass over her objects.
    # `render::resident_quad_flash` is NOT in the module any more: the actor bank (game/src/actor_bank.rs) draws the hit flash of
    # an enemy part through it in rooms that never load this module, and a resident call into a module that is not resident
    # traps (the first nail hit on a husk froze the game). Apart
    # from `hornet` because the fight's code only just fits the pool's first 64 KiB window, and this part of her needs no more
    # than the room's pool.
    MODULES['hornet_art'] = ('*7enemies6hornet4draw*', '*9boss_bank*', '*7enemies6hornet10convo_tick*', '*7enemies6hornet13convo_prepare*', '*7enemies6hornet12HORNET_CONVO*',
                           '*7enemies6hornet15HORNET_ART_*', '*7enemies6hornet16HORNET_ART_*')
# The development reset (game/src/frame.rs `debug_reset`): only a test disc's Cheats page has its row (game/src/pause.rs
# `reset_row`), but both builds link it, so the shipping build and its route-input twin run the same code. Read from the disc
# when the row is confirmed (ON_DEMAND), run once, then evicted: no room carries it, and it costs no resident bytes. It also
# holds the one reset only it calls (game/src/persist.rs `reset`).
MODULES['dev_reset'] = ('*6hk_psx5frame11debug_reset*', '*6hk_psx7persist5reset*')
# Water drips (game/src/drip.rs): the clock's tick, the visible drops' pick and their draw. The clock itself, the
# cooked tables and the guards stay resident; the scenes that place a drip carry it (ROOM_MODULES).
# The arena gates' room work (game/src/battle_gates.rs, battle_gate_art.rs): the exclusions of open gates and of the False
# Knight's floor, the pick of the gate sprites and their draw. The gate state (CLOSED, the poses, the floor), `arena_entry`,
# `close`, `open`, `reset` and `fighting` stay resident: enemies, the camera and a death change it from any room.
MODULES['battle_gates'] = ('*6hk_psx12battle_gates10apply_here*', '*6hk_psx12battle_gates7sprites*',
                           '*6hk_psx15battle_gate_art12prepare_here*', '*6hk_psx15battle_gate_artNt*5Draws9draw_here*',
                           '*6hk_psx15battle_gate_art4base*', '*6hk_psx12battle_gates9slot_rows*',
                           '*6hk_psx15battle_gate_artNt*5Draws4push*', '*6hk_psx12battle_gates9hide_rows*',
                           '*6hk_psx12battle_gates12append_edges*')
# The Elder Baldur's Rollers' draw (game/src/blocker_roller.rs); their state, tick and spawn stay resident. The Blockers'
# rooms carry it (ROOM_MODULES).
MODULES['blocker_roller'] = ('*6hk_psx14blocker_roller9draw_here*',)
# King's Pass's Great Door (game/src/great_door.rs): its opened exclusions and its draw, Tutorial_01's alone (every view in
# data/great_door.rs `REGIONS` is that scene's). The door's state and the entry walks it starts stay resident.
GREAT_DOOR_SCENE = 0
MODULES['great_door'] = ('*6hk_psx10great_door10apply_here*', '*6hk_psx10great_door9draw_here*')
# The lifts (game/src/lift.rs): each guarded entry's body, and what only they call. `hk_sim::lift::Lift::step` stays
# resident: its phase match compiles to a jump table, which a module may not hold. The scenes that place a lift carry it.
MODULES['lift'] = tuple(f'*6hk_psx4lift{len(f)}{f}*' for f in ('enter_scene_here', 'step_here', 'edges_here', 'apply_here',
                                                                 'hide_here', 'draw_here', 'publish', 'rows', 'y_of', 'overlap'))
MODULES['drip'] = ('*6hk_psx4drip9tick_here*', '*6hk_psx4drip12prepare_here*', '*6hk_psx4dripNt*5Draws9draw_here*',
                   '*6hk_psx4drip9fall_drop*', '*6hk_psx4drip10clip_ticks*',
                   # The hot spring's tick (game/src/hot_spring.rs): its one room has drips.
                   '*6hk_psx10hot_spring9tick_here*')
# The NPCs' conversations (data/npc_lines.rs, host/npc_dialogue.py TEXT_MODULES): text and tables as named statics in
# a Rust module per room module, and the one function that hands the table out. Dirtmouth carries `npc_town`, every
# other room with a cooked NPC `npc_rooms`; dialogue.rs reads them behind the loaded() guard.
MODULES['npc_town'] = ('*6hk_psx8dialogue8npc_town*', '*6hk_psx8dialogue13npc_town_here*')
MODULES['npc_rooms'] = ('*6hk_psx8dialogue9npc_rooms*', '*6hk_psx8dialogue14npc_rooms_here*',
                        # The Hunter's tick and panel (game/src/hunter.rs), in his room, which carries the module too.
                        '*6hk_psx6hunter4live9tick_here*', '*6hk_psx6hunter4live12prepare_here*', '*6hk_psx6hunter4live6appear*',
                        '*6hk_psx6hunter*Convo4step*', '*6hk_psx6hunter6choice*')
# Sign, collider and flight code for the Mender Bug. The pose is resident
# so the neighbouring camera bank can ask for its clip and position.
MODULES['mender_bug'] = ('*6hk_psx10mender_bug9tick_here*', '*6hk_psx10mender_bug10apply_here*')
# Room logic modules by the room that runs them: (data file, constant) holding
# the room's scene id, or a list of them for a module more than one room runs.
ROOM_MODULES = {'shop': [('shop.rs', r'Counter\{scene:(\d+),'), ('sly.rs', 'SLY_SCENE')], 'shaman': ('shaman.rs', 'SHAMAN_SCENE'),
                # Every Cornifer scene: one `Site{scene:N,` row each (host/cornifer.py SITES).
                'cornifer': ('cornifer.rs', r'Site\{scene:(\d+),'),
                'grubfather': ('grubfather.rs', 'GRUBFATHER_SCENE'),
                'mender_bug': ('npc_poses.rs', 'MENDER_SCENE'),
                # Every scene that places a Toll Machine: one `Machine { scene: N,` row each.
                'toll': ('toll.rs', r'Machine \{ scene: (\d+),'),
                'jiji': ('jiji.rs', r'pub const (?:DOOR|JIJI)_SCENE:usize=(\d+);'),
                # The cocoon's scene is the `scene` field of its cooked `LIFE_SPEC`.
                'lifeblood': ('lifeblood.rs', r'Spec\{\s*scene:(\d+)'),
                # Every scene with a drip: the first field of each `DRIPS` row (host/props.py).
                'drip': ('drips.rs', r'\((\d+),-?\d+,-?\d+,\d+,-?\d+\)'),
                # Every scene with a lift: one `Spec { scene: N,` row each (host/lift.py).
                'lift': ('lift.rs', r'Spec \{ scene: (\d+),'),
                # Every scene with a gate: one `(scene,mask)` row of `SCENE_GATES` each (host/battle_gates.py). The False
                # Knight's floor is in one of them (tests/test_code_modules.py checks every view the gate tables name).
                'battle_gates': ('battle_gates.rs', r'\((\d+),0b[01]+\)'),
                # Every Elder Baldur's scene: one `(scene,source)` row of `SOURCES` each (host/blocker_terrain.py).
                'blocker_roller': ('blocker_terrain.rs', r'\((\d+),\d+\),'),
                # Every scene with a cooked NPC conversation, by the module its table is in (host/npc_dialogue.py).
                'npc_town': ('npc_lines.rs', r'// npc_town scene (\d+)'),
                'npc_rooms': [('npc_lines.rs', r'// npc_rooms scene (\d+)'), ('journal.rs', 'HUNTER_SCENE')]}
if HORNET:
    ROOM_MODULES['hornet'] = ('hornet_art.rs', 'HORNET_ART_SCENE')
    ROOM_MODULES['hornet_art'] = ('hornet_art.rs', 'HORNET_ART_SCENE')
    ROOM_MODULES['art_hornet'] = ('hornet_art.rs', 'HORNET_ART_SCENE')
# Families kept resident for a measurement (HK_RESIDENT_MODULES=climber,vengefly):
# their code links into .text as before and their rooms carry nothing for them.
ALWAYS_RESIDENT = {m for m in os.environ.get('HK_RESIDENT_MODULES', '').split(',') if m}
# Room art: the prop art (host/props.py) split by prop kind, carried by the
# rooms that place that kind. Data packages: no fixups, no import sites.
# Compact actor art banks (host/actor_banks.json, game/src/actor_bank.rs): the head of a scene's bank is a package of its
# own, carried by that scene, so a scene that opts in adds one data module and one that does not changes nothing here.
import actor_bank
import dev_ram
import enemy_family
import json
# `art_fsm_state` is the room's state block for family actors (zeroed bytes, `FSM_STATE_BYTES` of data/regions.rs): each placement's
# tree memory sits at the offset the cook gave it, and only the rooms that place a family actor carry it.
DATA_MODULES = ('art_grub', 'art_stalactite', 'art_goam') + (('art_hornet',) if HORNET else ()) + ('art_fsm_state',) + tuple(actor_bank.packages()) + ('art_approach',)
# Carried data: packages no room's static table needs, which gameplay asks for
# at run time with `modules::carry` (the Shade's art follows the scene the
# Knight died in). Each ships in its own chunk, in the disc's last group, and
# is read into the pool by the gate into the scene that carries it.
# name -> the cooked file, read whole (repo-relative).
# The Knight's death and respawn clips are carried too (host/ability_art.py STREAM_PACKS, the same names
# and files, in that order): game/src/frame.rs `carry_streamed_art` asks for them when a hit could kill
# and when he has died; `art_fx` (the Knight's ability effects, game/src/ability_fx.rs) follows him through every scene
# once he owns an ability that draws one, as do `art_fx_spell` (Vengeful Spirit's) and `art_spell` (Desolate Dive's and
# Howling Wraiths' poses and effects), `art_thorns` (Thorns of Agony's counter) while the charm is worn, and `art_womb`
# (Glowing Womb's hatchlings, game/src/womb.rs) while that charm is worn. All of them can be asked for at once (modules.rs
# CARRY_SLOTS).
CARRIED = {'art_shade': 'data/shade-coded.hk', 'art_death': 'data/art-death.hk', 'art_wake': 'data/art-wake.hk',
           'art_fx': 'data/art-fx.hk', 'art_fx_spell': 'data/art-fx-spell.hk', 'art_spell': 'data/art-spell.hk',
           'art_thorns': 'data/art-thorns.hk', 'art_womb': 'data/art-womb.hk', 'art_late': 'data/art-late.hk'}
# Carried packages the pool-fit guarantee leaves out: the guest asks for one only where it fits beside the room's own
# modules and whatever else is wanted (game/src/modules.rs `fx_fit`), and does without it where it does not. Granted in
# this order (frame.rs `carry_ability_art`). `art_fx` leads with the Knight's movement poses (the Cloak's dash, the Claw's
# wall slide and jump, the Wings' double jump) and `art_late` holds the Dream Nail's and the Crystal Heart's: a Knight who
# owns none of those abilities (the new game to Hornet's Cloak) never asks for them.
# The packs the disc's own pickups can grant lead (OWNED), so a pack only a cheat grants never takes their room.
OPTIONAL = ('art_fx', 'art_fx_spell', 'art_thorns', 'art_womb', 'art_spell', 'art_late')
# Of those, the packs whose abilities the disc's scenes grant without a cheat: the Mothwing Cloak's dash (Hornet's pickup,
# `art_fx`), Vengeful Spirit (the Ancestral Mound's shaman, `art_fx_spell`), Thorns of Agony and Glowing Womb (charm
# pickups). They are the owned-ability guarantee: host/hk-build/module_publish.rs checks that every room fits its own
# modules, the Shade's art, the Death and respawn clips and all of these at once (a shipping build refuses a room that
# does not), and `fx_fit` grants them first. Desolate Dive, Howling Wraiths, the Dream Nail, the Crystal Heart, the Claw
# and the Wings are granted on this disc only by the Cheats page, so `art_spell` and `art_late` stay where they fit.
OWNED = ('art_fx', 'art_fx_spell', 'art_thorns', 'art_womb')
assert OPTIONAL[:len(OWNED)] == OWNED
# Modules the room's boss no longer needs once she has nothing left to do (game/src/modules.rs `retire_boss`): Hornet's fight code,
# which is half of her room's pool, is dead weight from the moment the Cloak is picked up, so the optional packs are asked for
# against the room less these (the third row of `HK_FX_FIT`) and the pool takes the Knight's ability art in her place.
RETIRE_AFTER_BOSS = ('hornet',) if HORNET else ()
# Code modules read on demand (game/src/modules.rs `install_on_demand`), each in a chunk of its own after the carried data
# packages, in the disc's last group: no room carries one and the pool-fit guarantee leaves them out (they take the place of
# whatever is not the current room's code). The guest finds the chunk through MODULE_CHUNK, like the title's.
ON_DEMAND = tuple(m for m in ('dev_reset',) if m not in ALWAYS_RESIDENT)
# Code modules the boot reads and installs itself, each in a chunk of its own at the head of the disc's
# boot group (just before the title art, so the read costs no seek): not carried by any room.
BOOT_MODULES = tuple(m for m in ('title',) if m not in ALWAYS_RESIDENT)
# hk_sim::ActorController kinds -> the module whose code they run. Runner and
# Walker are the shared actor framework (the Runner is in 10 of the port's 28
# enemy rooms) and stay resident.
KIND_MODULE = {'Crawler': 'crawler', 'FalseKnight': 'false_knight', 'Mawlek': 'mawlek', 'HuskGuard': 'husks', 'ZombieShield': 'husks',
               'Vengefly': 'vengefly', 'Gruzzer': 'gruzzer', 'Baldur': 'baldur', 'Aspid': 'aspid',
               'Hatcher': 'hatcher', 'HatcherBaby': 'hatcher', 'Pigeon': 'pigeon', 'HornetEncounter': 'pigeon', 'Climber': 'climber',
               'GruzMother': ('gruz_mother', 'gruzzer'), 'GruzzerReserve': 'gruzzer', 'AcidFlyer': 'mosquito', 'Mosquito': 'mosquito', 'MossWalker': 'moss_walker', 'MossKnight': 'moss_knight', 'VengeflyKing': 'gruz_mother', 'MossCharger': 'moss_charger', 'MegaMossCharger': ('mega_moss_charger', 'mega_moss_corpse'), 'FatFly': 'fat_fly',
               # The Elder Baldur spits Rollers, which run the Baldur's FSM
               # (blocker_roller.rs); both live in the `baldur` module.
               'Blocker': 'baldur', 'FsmActor': 'actor_fsm'}
# Controller kinds that run an HKFSM03 bank -> the cooked tree label (data/<label>_ops.txt, written by
# host/hk-fsm cook3 with the action families the bank uses), and the module each family's code lives in
# (hk_format::fsm3 family numbers: 0 flow, 1 math, 2 events, 3 timers, 4 transform, 5 ai, 6 raycast,
# 7 animation, 8 object, 9 audio, 10 particles, 11 collider, 12 combat, 13 playerdata).
FSM3_TREE = {'Crawler': 'crawler3', 'Gruzzer': 'gruzzer3', 'GruzMother': 'gruzzer3', 'GruzzerReserve': 'gruzzer3',
             'Vengefly': 'vengefly3'}
FSM3_SCRIPTS = 'scripts3'
FAMILY_MODULE = {0: 'fsm3_logic', 1: 'fsm3_logic', 2: 'fsm3_logic', 3: 'fsm3_logic', 13: 'fsm3_logic',
                 4: 'fsm3_body', 5: 'fsm3_body', 6: 'fsm3_senses', 11: 'fsm3_senses', 12: 'fsm3_senses', 7: 'fsm3_world', 8: 'fsm3_world', 9: 'fsm3_world', 10: 'fsm3_world'}
# The cooked tree of each enemy family (host/enemy_families.json), by family id: data/<name>3_families.txt.
# A row with `after_flag` is cooked only under HK_POST_BOSS_SCENES=1 (host/scene.py post_boss_scenes), so only then has a tree.
FAMILY_TREE = {row['id']: row['name'] + '3' for row in enemy_family.MANIFEST
               if not row.get('after_flag') or os.environ.get('HK_POST_BOSS_SCENES') == '1'}
# Walker families (host/walker_families.json) whose original FSM a dev build runs instead of the controller (the row's
# `interpreter` switch, shared/hk-sim walker_fsm.rs): controller kind -> the cooked tree, whose action modules the kind's
# rooms then carry. A retail build never runs them, so it carries nothing for them.
WALKER_FAMILIES = json.loads((Path(__file__).resolve().parent / 'walker_families.json').read_text())['families']
# Critter families (host/critter_families.json, shared/hk-sim pigeon_fsm.rs) the same way: controller kind -> the cooked trees
# whose action modules the kind's rooms carry in a dev build with the row switched on.
CRITTER_FAMILIES = json.loads((Path(__file__).resolve().parent / 'critter_families.json').read_text())['families']
CRITTER_TREE = {}
for _row in CRITTER_FAMILIES:
    if dev_ram.ON and _row['interpreter']:
        CRITTER_TREE.setdefault(_row['kind'], []).append(_row['name'] + '3')
WALKER_TREE = {'Runner': [row['name'] + '3' for row in WALKER_FAMILIES
                          if row['interpreter'] and row['kind'] == 'ZombieSwipeWalker']} if dev_ram.ON else {}
# Resident functions allowed to hold import sites (mangled fragments): the
# per-actor dispatch in enemies.rs, and the Elder Baldur's Rollers
# (blocker_roller.rs, inlined into frame::simulate), which exist only while a
# Blocker's room is resident.
# State::fling_pieces tests DEBRIS residency before iterating or decoding the pieces.
CALLERS = ('4fsm3', '7enemies', '14blocker_roller', '5frame8simulate', '5frame6render', '8dialogue', '5frame', '5title', '10boss_hooks',
           '16strike_lifeblood', '5State12fling_pieces', '5State12draw_impacts', '5State11tick_debris')
J26, HI16, LO16, W32 = 1, 2, 3, 4


def link_address(k):
    return LINK_BASE + k * LINK_STRIDE


def window(address):
    """Centre of the 64 KiB `lui` window holding `address`."""
    return (address + 0x8000) & ~0xffff


def pool_base():
    return STACK_FLOOR - POOL_BYTES


def room_scenes():
    """{scene id: room logic modules} from the cooked room constants."""
    out = {}
    root = Path(__file__).resolve().parents[1] / 'data'
    for name, specs in ROOM_MODULES.items():
        for file, const in specs if isinstance(specs, list) else [specs]:
            pattern = const if '(' in const else rf'pub const {const}:usize=(\d+);'
            found = list(re.finditer(pattern, (root / file).read_text()))
            if not found:
                raise ValueError(f'{file} has no scene for the {name} module')
            for m in found:
                out.setdefault(int(m[1]), set()).add(name)
    # The Great Door stands in Tutorial_01 (scene 0, as game/src/great_door.rs has it); its cooked data names only the
    # scene it leads to (tests/test_code_modules.py checks every door view is scene 0's).
    out.setdefault(GREAT_DOOR_SCENE, set()).add('great_door')
    return out


def script_scenes():
    """Scenes whose scripts run on the shared FSM runtime (data/script_fsm3.rs)."""
    text = (Path(__file__).resolve().parents[1] / 'data' / 'script_fsm3.rs').read_text()
    return {int(m[1]) for m in re.finditer(r'^\s*\((\d+),\d+,\d+,\d+\),', text, flags=re.M)}


# Families 4 and 5 split by action: these modules hold some of their ops (shared/hk-sim <module>.rs `TRANSFORM`, `AI`), the
# kernel sends those ops to them (fsm3.rs `dispatch`) and FAMILY_MODULE's module keeps the rest.
SPLIT_MODULES = ('fsm3_aim', 'fsm3_steer')


def split_ops():
    """{(family, op): module} for the ops SPLIT_MODULES hold, their names resolved through hk-format's op numbers, so the
    kernel's split and the rooms' carry read one list."""
    root = Path(__file__).resolve().parents[1] / 'shared'
    ops = (root / 'hk-format' / 'src' / 'fsm3' / 'ops.rs').read_text()
    out = {}
    for module in SPLIT_MODULES:
        src = (root / 'hk-sim' / 'src' / f'{module}.rs').read_text()
        for family, group, const in ((4, 'transform', 'TRANSFORM'), (5, 'ai', 'AI')):
            body = re.search(rf'pub mod {group} \{{(.*?)\n\s*\}}', ops, flags=re.S)[1]
            numbers = {m[1]: int(m[2]) for m in re.finditer(r'pub const (\w+): u8 = (\d+);', body)}
            listed = re.search(rf'pub const {const}: &\[u8\] = &\[(.*?)\];', src, flags=re.S)[1]
            for name in re.findall(rf'{group}::(\w+)', listed):
                if (family, numbers[name]) in out:
                    raise ValueError(f'{group}::{name} is in two split modules')
                out[(family, numbers[name])] = module
    return out


def fsm3_modules(label, data=None):
    """The action modules a cooked HKFSM03 tree needs: its actions (data/<label>_ops.txt, `family:op`) through
    FAMILY_MODULE, less the ops a split module holds (`split_ops`), which take that module. A family without a module
    refuses the build, so a bank can never reach code that is not there."""
    root = Path(data) if data else Path(__file__).resolve().parents[1] / 'data'
    split = split_ops()
    mods = set()
    for pair in (root / f'{label}_ops.txt').read_text().split():
        f, op = (int(v) for v in pair.split(':'))
        if f not in FAMILY_MODULE:
            raise ValueError(f'{label} uses action family {f}, which no module carries (host/code_modules.py FAMILY_MODULE)')
        mods.add(split.get((f, op), FAMILY_MODULE[f]))
    return mods


FRAGMENT_KIND = 20  # tools/world_metadata.py KINDS['fragment'], hk_format::world_meta KIND_FRAGMENT


def debris_scenes(packed, root):
    """Use the same metadata inventory as the guest, including partial rebuilds."""
    rows = packed.get('world_metadata', [])
    expected = [scene['scene_id'] for scene in packed['scenes']]
    if not expected or [row['scene_id'] for row in rows] != expected or len(set(expected)) != len(expected):
        raise ValueError('world metadata must contain exactly one bank per packed scene in manifest order')
    out = set()
    for row in rows:
        path = root / row['raw_path']
        try:
            bank = path.read_bytes()
        except FileNotFoundError as error:
            raise ValueError(f'missing world metadata bank {path}; rebuild packed scenes') from error
        if len(bank) != row['raw_len'] or hashlib.sha256(bank).hexdigest() != row['raw_sha256']:
            raise ValueError(f'world metadata bank differs from packed scenes: {path}')
        offset, count, stride = struct.unpack_from('<3I', bank, 64 + 12)
        if any(struct.unpack_from('<H', bank, offset + n * stride + 8)[0] == FRAGMENT_KIND for n in range(count)):
            out.add(row['scene_id'])
    return out


def scene_modules(regions_rs, debris=()):
    """{scene id: set of module names} from the cooked actor tables and the
    rooms' own logic."""
    out = {}
    for sid, mods in room_scenes().items():
        out.setdefault(sid, set()).update(mods)
    for sid in debris:
        out.setdefault(sid, set()).add('debris')
    if actor_bank.packages():
        from quality import SCENE_TABLE
        for package, scene in actor_bank.packages().items():
            out.setdefault(next(s['scene_id'] for s in SCENE_TABLE if s['scene_name'] == scene), set()).update((package, 'bank_reader'))
    scripts = fsm3_modules(FSM3_SCRIPTS)
    for sid in script_scenes():
        out.setdefault(sid, set()).update(scripts)
    for m in re.finditer(r'SCENE_ACTORS_(\d+)\s*:\s*&\[hk_sim::ActorSpec\]\s*=\s*&\[', regions_rs):
        body = regions_rs[m.end():regions_rs.find('];', m.end())]
        kinds = set(re.findall(r'ActorController::(\w+)', body))
        mods = set()
        # A family actor needs its own family's action modules, not every family's.
        for family in set(re.findall(r'ActorController::FsmActor\s*\{\s*family:(\d+)', body)):
            mods |= fsm3_modules(FAMILY_TREE[int(family)])
            mods.add('art_fsm_state')
        for k in kinds & WALKER_TREE.keys():
            for label in WALKER_TREE[k]:
                mods |= fsm3_modules(label)
        for k in kinds & CRITTER_TREE.keys():
            for label in CRITTER_TREE[k]:
                mods |= fsm3_modules(label)
        for k in kinds & KIND_MODULE.keys():
            need = KIND_MODULE[k]
            mods |= {need} if isinstance(need, str) else set(need)
            if k in FSM3_TREE:
                mods |= fsm3_modules(FSM3_TREE[k])
        mods -= ALWAYS_RESIDENT
        if mods:
            out.setdefault(int(m[1]), set()).update(mods)
    return out


def all_names():
    names = list(MODULES) + list(DATA_MODULES) + list(CARRIED)
    # The guest keeps which modules are resident in two words (game/src/modules.rs `Mods`, psx_math::Mask64): id 64 would
    # shift onto id 0 without a word. The rooms' own modules (code, then room art: `ROOM_MODULE_IDS`) are the first ROOM_MODULE_IDS
    # ids (`SCENE_MODULES` holds 0 to 31, `SCENE_MODULES_HI` the rest, `CODE_MASK` and `FSM3_*` are two-word masks); the
    # carried packages come last and may use the second word.
    if len(names) > MAX_MODULES:
        raise ValueError(f'{len(names)} modules and packages, one more than the resident mask holds: {names[MAX_MODULES:]}')
    if len(MODULES) + len(DATA_MODULES) > ROOM_MODULE_IDS:
        raise ValueError(f'{len(MODULES) + len(DATA_MODULES)} room modules, one more than a room\'s set holds: '
                         f'{(*MODULES, *DATA_MODULES)[ROOM_MODULE_IDS:]}')
    return names


def shade_coded(root):
    """The Shade's carried package (`art_shade`): the cook's palettes (data/shade.hk), then every frame coded on its own
    with host/ability_art.py `packbits` (the guest decodes one straight into the GPU, game/src/linked_art.rs `upload`),
    and where each frame's code starts after the palettes, one more entry ending the last. Raw, the frames were 49,996
    bytes of the pool in any scene the Shade is in; coded, about 29 KB."""
    from ability_art import packbits
    root = Path(root)
    text = (root / 'data/shade.rs').read_text()
    raw = (root / 'data/shade.hk').read_bytes()
    palette = int(re.search(r'pub const PALETTE_BYTES:usize=(\d+);', text)[1])
    frames = [tuple(map(int, m)) for m in re.findall(r'Frame\{offset:(\d+),width:(\d+),height:(\d+),', text)]
    blob, at = bytearray(raw[:palette]), []
    for offset, width, height in frames:
        at.append(len(blob) - palette)
        blob += packbits(raw[palette + offset:palette + offset + (width + 3) // 4 * 2 * height])
    at.append(len(blob) - palette)
    if at[-1] >= 1 << 16:
        raise ValueError('the coded Shade frames pass 64 KB: SHADE_CODED_AT is u16')
    return bytes(blob), at


def carried_blobs(root):
    """The carried data packages' bytes (harden's data_blobs)."""
    return {name: (Path(root) / path).read_bytes() for name, path in CARRIED.items()}


def scene_table(packed, regions_rs, props_rs=None, debris=(), npc_lines=None):
    """Manifest index -> sorted module ids its rooms need (code and art)."""
    index = {r['scene_id']: i for i, r in enumerate(packed['scenes'])}
    names = all_names()
    need = scene_modules(regions_rs, debris)
    # Include runtime speakers such as Zote. Their scene is in the dialogue
    # table even though they have no placement in the room's NPC bank.
    if npc_lines is not None:
        for row in npc_lines:
            need.setdefault(row['scene'], set()).add('art_approach')
    if props_rs is not None:
        for sid, arts in props_scenes(props_rs).items():
            need.setdefault(sid, set()).update(arts)
    return {index[sid]: sorted(names.index(m) for m in mods) for sid, mods in need.items() if sid in index}


def _props_tables(props_rs):
    t = props_rs
    parts = [tuple(map(int, m)) for m in re.findall(r'Part\{offset:(\d+),width:(\d+),height:(\d+)', t)]
    frames = [tuple(map(int, m)) for m in re.findall(r'\((\d+),(\d+)\)', t[t.index('pub const FRAMES'):t.index('pub const CLIP_FRAMES')])]
    clip_frames = list(map(int, re.findall(r'\d+', t[t.index('pub const CLIP_FRAMES'):t.index('pub const CLIPS')].split('=', 1)[1])))
    clips = [tuple(map(int, m)) for m in re.findall(r'Clip\{first:(\d+),count:(\d+)', t)]
    goam = list(map(int, re.search(r'GOAM_CLIPS:\[u16;4\]=\[([^\]]*)', t)[1].split(',')))
    grub = list(map(int, re.search(r'GRUB_CLIPS:\[u16;3\]=\[([^\]]*)', t)[1].split(',')))
    body = lambda k: t[t.index(f'pub const {k}'):][:t[t.index(f'pub const {k}'):].index('];')]
    stal = {int(x) for x in re.findall(r'(?:frame|embedded):(\d+)', body('STALACTITES'))}
    palettes = int(re.search(r'PALETTE_COUNT:usize=(\d+)', t)[1])
    return parts, frames, clip_frames, clips, goam, grub, stal, palettes, body


def props_scenes(props_rs):
    """Scene id -> art packages its props need."""
    *_, body = _props_tables(props_rs)
    out = {}
    for art, table in (('art_goam', 'GOAMS'), ('art_stalactite', 'STALACTITES'), ('art_grub', 'GRUBS')):
        for sid in re.findall(r'scene:(\d+)', body(table)):
            out.setdefault(int(sid), set()).add(art)
    return out


def props_art(props_rs, props_hk):
    """Split the prop art by kind: ({package: bytes}, Rust for data/props_art.rs).
    Each kind's parts are one contiguous run of data/props.hk."""
    parts, frames, clip_frames, clips, goam, grub, stal, palettes, _ = _props_tables(props_rs)
    of_clips = lambda cs: {clip_frames[i] for c in cs for i in range(clips[c][0], clips[c][0] + clips[c][1])}
    of_frames = lambda fs: {p for f in fs for p in range(frames[f][0], frames[f][0] + frames[f][1])}
    kind = {}
    for name, ps in (('art_grub', of_frames(of_clips(grub))), ('art_stalactite', of_frames(stal)),
                     ('art_goam', of_frames(of_clips(goam)))):
        for p in ps:
            kind[p] = name
    for p in range(len(parts)):  # a part no frame names rides with its predecessor
        kind.setdefault(p, kind.get(p - 1, DATA_MODULES[0]))
    size = lambda p: (parts[p][1] + 3) // 4 * 2 * parts[p][2]
    base = palettes * 32
    blobs, table = {}, []
    for name in DATA_MODULES:
        mine = [p for p in range(len(parts)) if kind[p] == name]
        if not mine:
            blobs[name] = b''
            continue
        lo, hi = parts[mine[0]][0], parts[mine[-1]][0] + size(mine[-1])
        if any(not lo <= parts[p][0] < hi for p in mine) or sorted(mine) != list(range(mine[0], mine[-1] + 1)):
            raise ValueError(f'{name} parts are not one contiguous run')
        blobs[name] = props_hk[base + lo:base + hi]
    for p in range(len(parts)):
        mine = [q for q in range(len(parts)) if kind[q] == kind[p]]
        table.append((DATA_MODULES.index(kind[p]), parts[p][0] - parts[mine[0]][0]))
    rust = ('// Generated by host/code_modules.py from data/props.rs and data/props.hk; do not edit.\n'
            f'pub static PALETTES:[u8;{base}]=[{",".join(map(str, props_hk[:base]))}];\n'
            '/// Per part: its art package (0 grub, 1 stalactite, 2 goam) and its offset in it.\n'
            f'pub const PART_ART:[(u8,u32);{len(table)}]=[{",".join(f"({k},{o})" for k, o in table)}];\n')
    return blobs, rust


def package_chunks(table):
    """The rooms' package chunks in id order: every code chunk (heading its
    room's group), then every art chunk (ending it, after the scene data, so
    it never displaces data; read into the pool on its own, never by a gate),
    then the boot's own code (BOOT_MODULES), then the carried data packages,
    then the code read on demand (ON_DEMAND), filed with the carried packages
    as 'data' chunks (the disc's last group; the pool fetch reads either).
    Each is (kind, manifest scene, sorted module ids)."""
    code = [('code', s, [k for k in m if k < len(MODULES)]) for s, m in sorted(table.items())]
    art = [('art', s, [k for k in m if k >= len(MODULES)]) for s, m in sorted(table.items())]
    boot = [('boot', None, [all_names().index(n)]) for n in BOOT_MODULES]
    carried = [('data', None, [all_names().index(n)]) for n in (*CARRIED, *ON_DEMAND)]
    return [c for c in code if c[2]] + [c for c in art if c[2]] + boot + carried


def art_reserve(raw, stored):
    """Pool bytes a compressed art chunk reserves (modules.rs `reserve_bytes`):
    the raw packages plus LZ4's in-place margin, and at least the sectors the
    stored bytes are read into, which end exactly at the reservation's end."""
    sectors = -(-stored // 2048) * 2048
    return max(-(-(raw + (stored >> 8) + 64) // 2048) * 2048, sectors)


def inplace_fits(z, raw, arena):
    """Replay the guest decoder's in-place guards (room_decode.rs) on the
    HLZC bytes `z` ending at `arena`, output from 0: True if no copy would
    overtake input that is still to be read."""
    src, out, end = arena - len(z) + 8, 0, arena
    while src < end:
        token = z[src - (arena - len(z))]; src += 1
        n = token >> 4
        if n == 15:
            while True:
                b = z[src - (arena - len(z))]; src += 1; n += b
                if b != 255: break
        if out > src or out + n > raw: return False
        out += n; src += n
        if src >= end: break
        src += 2
        m = (token & 15) + 4
        if m == 19:
            while True:
                b = z[src - (arena - len(z))]; src += 1; m += b
                if b != 255: break
        if out + m > raw or out + m > src: return False
        out += m
    return out == raw


def art_stored(blob):
    """The HLZC form an art chunk ships in when it saves a sector and decodes
    in place in its reservation; None to ship it raw."""
    import lz4.block
    z = b'HLZC' + struct.pack('<I', len(blob)) + lz4.block.compress(blob, mode='high_compression', store_size=False)
    if -(-len(z) // 2048) >= -(-len(blob) // 2048):
        return None
    reserve = art_reserve(len(blob), len(z))
    start = reserve - -(-len(z) // 2048) * 2048
    return z if inplace_fits(z, len(blob), start + len(z)) else None


def _mask_bits(bits):
    return f'psx_math::Mask64::from_words({bits & 0xffffffff:#x},{bits >> 32:#x})'


def _mask(names):
    ids = all_names()
    return _mask_bits(sum(1 << ids.index(m) for m in names))


def manifest_rust(packed, table):
    """data/modules.rs: module ids, the per-scene module sets and package
    chunks, and the pool constants."""
    n = len(packed['scenes'])
    chunks = package_chunks(table)
    codes = [c[1] for c in chunks if c[0] == 'code']
    arts = [c[1] for c in chunks if c[0] == 'art']
    carried = {c[2][0]: k for k, c in enumerate(chunks) if c[0] in ('boot', 'data')}
    masks = [sum(1 << k for k in table.get(i, ())) for i in range(n)]
    his = [i << 24 | (m >> 32) for i, m in enumerate(masks) if m >> 32]
    if any(m >> 56 for m in masks):
        raise ValueError('a room names a module id of 56 or more')
    code = [str(codes.index(i)) if i in codes else 'u8::MAX' for i in range(n)]
    art = [str(len(codes) + arts.index(i)) if i in arts else 'u8::MAX' for i in range(n)]
    lines = ['// Generated by host/code_modules.py; do not edit.',
             f'pub const MODULE_COUNT:usize={len(all_names())};',
             f'pub const CODE_MODULES:usize={len(MODULES)};']
    lines += [f'pub const {name.upper()}:usize={k};' for k, name in enumerate(all_names())]
    # The family modules each HKFSM03 tree needs, as module bitmasks: an actor runs only when all are resident.
    lines += [f'pub const FSM3_{label.upper()}:psx_math::Mask64={_mask(fsm3_modules(label))};'
              for label in (*sorted(set(FSM3_TREE.values())), FSM3_SCRIPTS)]
    # Every Walker family's action modules (they share the adapter, so one mask guards them all).
    # The adapter rides `fsm3_steer` with the Walker, so the mask names it whatever the trees' ops.
    lines.append('pub const FSM3_WALKERS:psx_math::Mask64='
                 + _mask({'fsm3_steer'}.union(*(fsm3_modules(row['name'] + '3') for row in WALKER_FAMILIES))) + ';')
    # Every critter family's action modules, one mask per generated table (host/critter_families.json `table`): the Pigeon's
    # (FSM3_CRITTERS), the Hatcher's with its baby (FSM3_HATCHERS), the Spitter's (FSM3_ASPIDS), the Fat Fly's (FSM3_FAT_FLYS),
    # the Acid Flyer's (FSM3_ACID_FLYERS), the Mosquito's (FSM3_MOSQUITOS).
    for table in sorted({row.get('table', 'critter') for row in CRITTER_FAMILIES}):
        rows = [row for row in CRITTER_FAMILIES if row.get('table', 'critter') == table]
        lines.append(f'pub const FSM3_{table.upper()}S:psx_math::Mask64='
                     + _mask(set().union(*(fsm3_modules(row['name'] + '3') for row in rows))) + ';')
    # The action modules each enemy family's bank needs, by family id (hk_sim::ActorController::FsmActor `family`).
    lines += [f'pub const FSM_FAMILY_TREES:[psx_math::Mask64;{len(FAMILY_TREE)}]=['
              + ','.join(_mask(fsm3_modules(FAMILY_TREE[i])) for i in sorted(FAMILY_TREE)) + '];']
    lines += [f'pub const LINK_BASE:u32={LINK_BASE:#x};', f'pub const LINK_STRIDE:u32={LINK_STRIDE:#x};',
              f'pub const POOL_BYTES:usize={POOL_BYTES:#x};',
              f'pub const RETIRE_AFTER_BOSS:psx_math::Mask64={_mask(RETIRE_AFTER_BOSS)};',
              f'pub const MAX_IMPORTS:usize={MAX_IMPORTS};',
              '/// Modules each manifest scene needs, one bit per module.',
              f'pub const SCENE_MODULES:[u32;{n}]=[{",".join(str(m & 0xffffffff) for m in masks)}];',
              '/// The ids from 32 up, for the rooms that name any: scene << 24 | the bits of ids 32 to 55.',
              f'pub const SCENE_MODULES_HI:[u32;{len(his)}]=[{",".join(map(str, his))}];',
              f'pub const CODE_MASK:psx_math::Mask64={_mask_bits((1 << len(MODULES)) - 1)};',
              '/// Modules linked resident for this build (HK_RESIDENT_MODULES).',
              f'pub const ALWAYS:psx_math::Mask64={_mask_bits(sum(1 << k for k, n in enumerate(MODULES) if n in ALWAYS_RESIDENT))};',
              '/// The code chunk heading each manifest scene\'s disc group, or u8::MAX.',
              f'pub const SCENE_CODE:[u8;{n}]=[{",".join(code)}];',
              '/// The art chunk ending each manifest scene\'s disc group (a package chunk id), or u8::MAX.',
              f'pub const SCENE_ART:[u8;{n}]=[{",".join(art)}];',
              f'pub const CODE_CHUNKS:usize={len(codes)};',
              f'pub const ART_CHUNKS:usize={len(arts)};',
              f'pub const BOOT_CODE_CHUNKS:usize={sum(1 for c in chunks if c[0] == "boot")};',
              f'pub const DATA_CHUNKS:usize={sum(1 for c in chunks if c[0] == "data")};',
              f'pub const PACKAGE_CHUNKS:usize={len(chunks)};',
              f'pub const CHUNK_SCENE:[usize;{len(chunks)}]=[{",".join("usize::MAX" if c[1] is None else str(c[1]) for c in chunks)}];',
              '/// The chunk of each carried data module (modules::carry), or u8::MAX.',
              f'pub const MODULE_CHUNK:[u8;{len(all_names())}]=[{",".join(str(carried.get(k, "u8::MAX")) for k in range(len(all_names())))}];', '']
    return '\n'.join(lines)


def layer(script):
    """The SDK-derived linker script with the pool carved out and the modules
    linked in their link-only space."""

    def sub(pattern, replacement, text):
        out, count = re.subn(pattern, replacement, text, flags=re.M)
        if count != 1:
            raise ValueError('linker script changed; review the module layer: ' + pattern)
        return out
    script = sub(r'^(STACK_RESERVE = [^\n]*)$',
                 r'\1\nPOOL_BYTES = %#x; /* hk-psx: streaming code pool, host/code_modules.py */\n'
                 r'POOL_BASE = STACK_INIT - STACK_RESERVE - POOL_BYTES;' % POOL_BYTES, script)
    # The SDK's RAM region ends at the top of RAM less the reserve; the game's ends 256 bytes lower, at STACK_INIT, so
    # the link bound agrees with `__heap_end` and the reported stack floor.
    # HK_MEASURE_OVERLAP (bytes, measurement only, refused outside `build_guest.py --work`): lets the static image run that far
    # into the pool so a build that does not fit yet still links and publishes, and the pool-fit gate and the map can be read.
    script = sub(r'LENGTH = EXE_HEAD_BYTES \+ RAM_BASE \+ RAM_SIZE - LOAD_ADDR - STACK_RESERVE$',
                 'LENGTH = EXE_HEAD_BYTES + STACK_INIT - LOAD_ADDR - STACK_RESERVE - POOL_BYTES'
                 + (f' + {MEASURE_OVERLAP:#x} /* hk-psx: HK_MEASURE_OVERLAP, measurement only */' if MEASURE_OVERLAP else '') + '\n'
                 f'    MODLINK (rwx) : ORIGIN = {LINK_BASE:#x}, LENGTH = {LINK_STRIDE * len(MODULES):#x}', script)
    # The BIOS loads text and data only: the SDK header's size is `__image_end`, the
    # data end rounded up to a whole sector, and `split` zero-pads the file to it.
    script = sub(r'__heap_end   = STACK_INIT - STACK_RESERVE;', '__heap_end   = POOL_BASE;', script)
    block = ['    /* hk-psx streaming code modules (host/code_modules.py), linked in a',
             '       link-only space and relocated into the pool at run time. Listed',
             '       before .text so these rules see their sections first; code first',
             '       in each, so the hazard passes treat a prefix as instructions. */']
    for k, (name, patterns) in enumerate(MODULES.items()):
        if name in ALWAYS_RESIDENT:
            continue
        code = [f'        *(.text.{p})' for p in patterns]
        data = [f'        *(.rodata.{p})' for p in patterns]
        if os.environ.get('HK_SHARED_PUBLISHER'):
            block += [f'    .mod_{name} {link_address(k):#x} : {{', *code, '    } > MODLINK',
                      f'    .mod_{name}_rodata ALIGN(4) : {{', *data, '    } > MODLINK',
                      f'    ASSERT(SIZEOF(.mod_{name}) + SIZEOF(.mod_{name}_rodata) + {4 * (TRAMP_WORDS + 2)} <= {LINK_STRIDE:#x}, "module {name} outgrew 64 KiB")',
                      f'    ASSERT(SIZEOF(.mod_{name}) + SIZEOF(.mod_{name}_rodata) + {4 * (TRAMP_WORDS + 2)} <= POOL_BYTES, "module {name} outgrew the pool")']
        else:
            block += [f'    .mod_{name} {link_address(k):#x} : {{', *code, *data, '    } > MODLINK',
                      f'    ASSERT(SIZEOF(.mod_{name}) + {4 * (TRAMP_WORDS + 2)} <= {LINK_STRIDE:#x}, "module {name} outgrew 64 KiB")',
                      f'    ASSERT(SIZEOF(.mod_{name}) + {4 * (TRAMP_WORDS + 2)} <= POOL_BYTES, "module {name} outgrew the pool")']
    # `main` (game/src/main.rs, `.psx_hot.00_main`) must start at one address in the shipping build and the route-input
    # twin, or the twin's searched layout does not describe the disc. Two links cannot compare, so each pins it.
    block += [f'    ASSERT(main == {MAIN_ADDRESS:#x}, "hk-psx: main is not at {MAIN_ADDRESS:#x} (psx-rt _start changed '
              'size?): the ship build and the route-input twin must place it alike; check both maps, then update '
              'MAIN_ADDRESS in host/code_modules.py")']
    return sub(r'^(    \.text : \{)$', '\n'.join(block) + r'\n\n\1', script)


# The boot-only output sections of the SDK's psoxide-boot.ld: `.boot` (entry points and the boot crates' statics) and
# `.boot_inner` (code only boot code calls). HK's own boot-only code and data are named into them by `link_section`
# (game/src/presentation.rs).
BOOT_OUTPUT_SECTIONS = ('.boot', '.boot_inner')


def check_boot_reach(elf_path):
    """Fail when a code module refers into the boot overlay: modules install into the pool after the title, over it,
    so such a reference would run or read other bytes. Resident code is the SDK's to judge: psoxide-boot.ld refuses
    resident references into `.boot_inner` (NOCROSSREFS_TO) and lets resident code name `.boot`'s entry points and the
    boot crates' statics (LTO folds a static's address into shared code only boot code calls), but it does not know
    HK's `.mod_*` sections. Reads the link's relocations (--emit-relocs). Returns the overlay's (run address, stored
    address, size)."""
    elf = Elf(elf_path)
    indices = {elf.index(name) for name in BOOT_OUTPUT_SECTIONS if name in elf.by_name}
    if not indices:
        return None
    bad = []
    for section in [s['name'] for s in elf.sections if s['name'].startswith('.mod_')]:
        base = elf.by_name[section]['addr']
        for offset, kind, shndx in elf.relocations(section):
            if shndx in indices:
                bad.append(f'{section}+{offset - base:#x}')
    if bad:
        raise ValueError('module code refers into the boot overlay (it is gone after the title): ' + ', '.join(bad[:8]))
    boot = elf.by_name['.boot']
    stored = next(v for n, v, *_ in elf.symbols if n == '__boot_lma')
    size = sum(elf.by_name[n]['size'] for n in BOOT_OUTPUT_SECTIONS if n in elf.by_name)
    return boot['addr'], stored, size


def boot_overrides():
    """The `-T` file that goes before psoxide-boot.ld: where HK's boot-only memory runs.

    The SDK default runs `.boot` from the heap's start (`__bss_end`); HK has no heap worth the name (the few KB between
    `.bss` and the pool, and HK sets `__heap_end = POOL_BASE`, `layer`), so it runs from the module pool instead, which
    nothing writes before the title module installs (game/src/main.rs: the splash runs before the first CD read). The pool
    is outside `.bss`, so psx-rt's `_start` does not clear it after the mover has run. The run range is the whole pool,
    which lies above `__heap_end` and ends at the stack reserve's floor, where psoxide-boot.ld's default BOOT_STACK (the
    whole reserve) bounds a run range whatever `__heap_end` is. HK's own boot-only code goes in by section name only
    (`.text.boot_only.hk_psx.*`, game/src/presentation.rs). Numbers, not POOL_BASE: this file is read before the layered
    psoxide.ld defines it."""
    base = pool_base()
    return ('/* hk-psx: host/code_modules.py boot_overrides: boot-only memory runs from the module pool */\n'
            f'BOOT_VMA_OVERRIDE = {base:#x};\n'
            f'BOOT_RUN_END_OVERRIDE = {base + POOL_BYTES:#x};\n')


class Elf:
    """Just enough ELF32 little-endian reading for the linked guest."""
    def __init__(self, path):
        self.data = data = open(path, 'rb').read()
        if data[:4] != b'\x7fELF' or data[4] != 1 or data[5] != 1:
            raise ValueError('not a 32-bit little-endian ELF: ' + str(path))
        shoff, = struct.unpack_from('<I', data, 0x20)
        shentsize, shnum, shstrndx = struct.unpack_from('<HHH', data, 0x2e)
        raw = [struct.unpack_from('<10I', data, shoff + i * shentsize) for i in range(shnum)]
        names = raw[shstrndx]

        def string(offset, at):
            start = offset + at
            return data[start:data.index(b'\0', start)].decode()
        self.sections = [dict(name=string(names[4], s[0]), type=s[1], flags=s[2], addr=s[3], offset=s[4],
                              size=s[5], link=s[6], info=s[7], entsize=s[9]) for s in raw]
        self.by_name = {s['name']: s for s in self.sections}
        symtab = next(s for s in self.sections if s['type'] == 2)
        strtab = self.sections[symtab['link']]
        self.symbols = []
        for i in range(symtab['size'] // 16):
            name, value, size, info, _, shndx = struct.unpack_from('<IIIBBH', data, symtab['offset'] + i * 16)
            self.symbols.append((string(strtab['offset'], name) if name else '', value, size, info & 15, shndx))
        functions = sorted((v, s, n) for n, v, s, t, x in self.symbols if t == 2 and s)
        self._starts = [f[0] for f in functions]
        self._functions = functions

    def index(self, name):
        return self.sections.index(self.by_name[name])

    def code_end(self, name):
        """End of the last function in section `name`."""
        index = self.index(name)
        return max(v + size for n, v, size, t, x in self.symbols if t == 2 and x == index and size)

    def bytes_of(self, name):
        s = self.by_name[name]
        return self.data[s['offset']:s['offset'] + s['size']]

    def symbol(self, name):
        return next(v for n, v, *_ in self.symbols if n == name)

    def function_at(self, address):
        i = bisect_right(self._starts, address) - 1
        if i >= 0:
            start, size, name = self._functions[i]
            if start <= address < start + size:
                return name
        return None

    def relocations(self, target_section):
        """(offset, type, symbol's section index) of every relocation applied to `target_section`."""
        index = self.index(target_section)
        symtab = next(s for s in self.sections if s['type'] == 2)
        for s in self.sections:
            if s['type'] == 9 and s['info'] == index:  # SHT_REL
                for i in range(s['size'] // 8):
                    offset, info = struct.unpack_from('<II', self.data, s['offset'] + i * 8)
                    shndx = struct.unpack_from('<H', self.data, symtab['offset'] + (info >> 8) * 16 + 14)[0]
                    yield offset, info & 0xff, shndx


LOAD_ADDR = 0x80010000
HEADER = 2048
MAGIC = 0x48415A54          # the SDK patcher's trampoline array
PACKAGE_MAGIC = 0x444D4B48  # 'HKMD'


def fnv1a(data):
    h = 0x811c9dc5
    for b in data:
        h = ((h ^ b) * 0x01000193) & 0xffffffff
    return h


def word_hash(data):
    """FNV-1a over little-endian words: what the guest checks a chunk with."""
    h = 0x811c9dc5
    for (w,) in struct.iter_unpack('<I', data):
        h = ((h ^ w) * 0x01000193) & 0xffffffff
    return h


def split(elf, exe_path):
    """Write the PS-X EXE: header, .text and .data, what the BIOS loads."""
    header, text, data = (elf.by_name[n] for n in ('.ps_exe_head', '.text', '.data'))
    if header['addr'] + header['size'] != text['addr'] or text['addr'] + text['size'] > data['addr']:
        raise ValueError('unexpected section layout')
    exe = bytearray(elf.bytes_of('.ps_exe_head'))
    exe += elf.bytes_of('.text') + bytes(data['addr'] - text['addr'] - text['size']) + elf.bytes_of('.data')
    claimed = struct.unpack_from('<I', exe, 0x1c)[0]
    short = claimed - (len(exe) - HEADER)
    if not 0 <= short < 0x800:
        raise ValueError('EXE header payload size disagrees with .text + .data')
    exe += bytes(short)
    Path(exe_path).write_bytes(exe)


def map_with_only(map_text, keep=None):
    """The link map without the other modules' blocks (all of them when `keep`
    is None): a compact appended image holds one module, and the SDK tools
    check the map against the image."""
    out, skipping = [], False
    for line in map_text.splitlines(keepends=True):
        if len(line) > 33 and line[33:34] not in (' ', '') and line[:8].strip():
            name = line[33:].strip()
            skipping = name.startswith('.mod_') and name != f'.mod_{keep}'
        if not skipping:
            out.append(line)
    return ''.join(out)


def _j_target(word, pc):
    return (pc & 0xf0000000) | ((word & 0x3ffffff) << 2)


def _module_of(address):
    k, off = divmod(address - LINK_BASE, LINK_STRIDE)
    return (k, off) if 0 <= k < len(MODULES) else (None, None)


def harden(elf_path, exe, link_map, work, report_dir, scene_table, data_blobs=None):
    """From the linked ELF to the final EXE and one code chunk per scene that
    needs code: split, patch load-delay hazards (resident code, then each
    module appended to a compact analysis image with explicit linked placement
    and its own trampoline area), derive each module's fixups and the resident import
    sites, pre-bind every site to the trap, write the chunk tables into the
    EXE, then scan every image. Returns the report."""
    import hazards
    work = Path(work)
    work.mkdir(parents=True, exist_ok=True)
    exe = Path(exe)
    elf = Elf(elf_path)
    split(elf, exe)
    text_map = Path(link_map).read_text()
    names = list(MODULES)
    # A module the compiler inlined away entirely has no section: it ships as
    # an empty package, so its rooms still find it "installed".
    empty = {n for n in names if n not in ALWAYS_RESIDENT and ('.mod_' + n) not in elf.by_name}
    mod_index = {elf.index('.mod_' + n): k for k, n in enumerate(names) if n not in ALWAYS_RESIDENT | empty}
    # The EXE holds no module, so the patcher reads the map without their blocks.
    resident_map = work / 'map-resident.map'
    resident_map.write_text(map_with_only(text_map))
    resident_patch = hazards.patch(exe, resident_map)
    report = {'resident_patch': {k: v for k, v in resident_patch.items() if k != 'log'}, 'modules': {}}

    # Resident references into module space, from the relocations: only
    # jumps and data words may cross, and only from the allowed callers.
    resident_relocs = {}
    for section in ('.text', '.data'):
        for offset, kind, shndx in elf.relocations(section):
            if shndx in mod_index:
                if kind not in (2, 4, 5, 6):
                    raise ValueError(f'resident relocation type {kind} into a module at {offset:#x}')
                where = elf.function_at(offset) or f'{section}+{offset:#x}'
                if section == '.text' and where != 'main' and not any(c in where for c in CALLERS):
                    raise ValueError(f'{where} calls into module {names[mod_index[shndx]]}')
                resident_relocs[offset] = (kind, mod_index[shndx], where)

    packages = {}
    for k, name in enumerate(names):
        if name in empty:
            packages[k] = struct.pack('<5I', PACKAGE_MAGIC, k, 0, 0, 0)
            report['modules'][name] = {'link_address': link_address(k), 'image_bytes': 0, 'code_bytes': 0,
                                       'fixups': 0, 'hazard_sites': 0, 'trampoline_words': 0, 'empty': True}
            continue
        if name in ALWAYS_RESIDENT:
            continue
        sec = elf.by_name['.mod_' + name]
        base = link_address(k)
        assert sec['addr'] == base
        image = bytearray(elf.bytes_of('.mod_' + name))
        code_end = elf.code_end('.mod_' + name) - base
        image += bytes(-len(image) % 4)
        tramp_at = len(image)
        image += struct.pack('<II', MAGIC, TRAMP_WORDS) + bytes(4 * TRAMP_WORDS)
        relocs = list(elf.relocations('.mod_' + name))
        before = {off: struct.unpack_from('<I', image, off - base)[0] for off, kind, _ in relocs if kind in (2, 5, 6)}
        # The Rust host tool appends the module without changing resident bytes.
        # --module tells the SDK its distinct link address and placement.
        composite = work / f'composite-{name}.exe'
        at = hazards.compose_module(exe, image, composite)
        mod_map = work / f'map-{name}.map'
        mod_map.write_text(map_with_only(text_map, name))
        code = [(base, base + code_end), (base + tramp_at, base + len(image))]
        patched = hazards.patch(composite, mod_map, extra=code,
                                module=(base, base + len(image), at))
        image = bytearray(hazards.extract_module(exe, composite, len(image)))
        for off, word in before.items():
            if struct.unpack_from('<I', image, off - base)[0] != word:
                raise ValueError(f'the hazard patch moved a relocated word in {name} at {off:#x}: '
                                 'usually a `match` compiled to a jump table the scanner cannot bound; '
                                 'write it as a table or range checks (see MODULE RULES in this file)')
        # Fixups.
        fixups = []
        for off in list(range(0, code_end, 4)) + list(range(tramp_at + 8, len(image), 4)):
            word = struct.unpack_from('<I', image, off)[0]
            if word >> 26 in (2, 3):
                tk, toff = _module_of(_j_target(word, base + off))
                if tk is None:
                    continue
                if tk != k:
                    raise ValueError(f'module {name} jumps into module {names[tk]}: LLVM folded identical '
                                     'functions (or closures) across modules; make them one resident function '
                                     'both call, or differ (see MODULE RULES in this file)')
                fixups.append((J26, off))
        for off, kind, shndx in relocs:
            if shndx in mod_index and mod_index[shndx] != k:
                raise ValueError(f'module {name} refers to module {names[mod_index[shndx]]}')
            if shndx != elf.index('.mod_' + name):
                continue
            word = struct.unpack_from('<I', image, off - base)[0]
            if kind == 5:
                if word & 0xffff != window(base) >> 16:
                    raise ValueError(f'{name}: HI16 at {off:#x} is not in the module window')
                fixups.append((HI16, off - base))
            elif kind == 6:
                fixups.append((LO16, off - base))
            elif kind == 2:
                if _module_of(word)[0] != k:
                    raise ValueError(f'{name}: word at {off:#x} does not point into the module')
                fixups.append((W32, off - base))
            elif kind not in (4, 10):  # R_MIPS_26 is rescanned above; PC16 needs nothing
                raise ValueError(f'{name}: relocation type {kind} at {off:#x}')
        fixups.sort(key=lambda f: f[1])
        header = struct.pack('<5I', PACKAGE_MAGIC, k, len(image) // 4, len(fixups), code_end)
        packages[k] = header + bytes(image) + b''.join(struct.pack('<I', t << 28 | o) for t, o in fixups)
        report['modules'][name] = {'link_address': base, 'image_bytes': len(image), 'code_bytes': code_end,
                                   'fixups': len(fixups), 'hazard_sites': patched['sites'],
                                   'trampoline_words': patched['trampoline_words']}

    # Data packages (room art): the bytes as they are, no fixups.
    for name, blob in (data_blobs or {}).items():
        k = all_names().index(name)
        blob = bytes(blob) + bytes(-len(blob) % 4)
        packages[k] = struct.pack('<5I', PACKAGE_MAGIC, k, len(blob) // 4, 0, 0) + blob
        report['modules'][name] = {'image_bytes': len(blob), 'code_bytes': 0, 'fixups': 0, 'hazard_sites': 0,
                                   'trampoline_words': 0}

    # Import sites in the final resident image: every jump (code or resident
    # trampoline) into module space, and every relocated data word into it.
    image = bytearray(exe.read_bytes())
    tramps = elf.symbol('HAZARD_TRAMPOLINES')
    text = elf.by_name['.text']
    sites = []
    scan = list(range(text['addr'], text['addr'] + text['size'], 4)) + \
        list(range(tramps + 8, tramps + 8 + 4 * struct.unpack_from('<I', image, tramps + 4 - LOAD_ADDR + HEADER)[0], 4))
    for addr in scan:
        word = struct.unpack_from('<I', image, addr - LOAD_ADDR + HEADER)[0]
        if word >> 26 in (2, 3):
            tk, toff = _module_of(_j_target(word, addr))
            if tk is not None:
                if addr < text['addr'] + text['size'] and addr not in resident_relocs:
                    raise ValueError(f'unrelocated jump into module space at {addr:#x}')
                sites.append((tk, addr, J26, toff))
    linked = {s['name']: s for s in elf.sections}
    for addr, (kind, tk, where) in resident_relocs.items():
        word = struct.unpack_from('<I', image, addr - LOAD_ADDR + HEADER)[0]
        if kind in (5, 6):
            sec = elf.by_name['.text']
            if struct.unpack_from('<I', elf.data, sec['offset'] + addr - sec['addr'])[0] != word:
                raise ValueError(f'the hazard patch moved a resident HI16/LO16 at {addr:#x}')
        if kind == 2:
            sites.append((tk, addr, W32, word - link_address(tk)))
        elif kind == 5:
            if word & 0xffff != window(link_address(tk)) >> 16:
                raise ValueError(f'resident HI16 at {addr:#x} is not in the module window')
            sites.append((tk, addr, HI16, 0))
        elif kind == 6:
            # Module k is linked at 0x8000 past a window, so the target is
            # the sign-extended low half plus 0x8000.
            sites.append((tk, addr, LO16, ((word & 0xffff) ^ 0x8000) - 0x8000 + 0x8000))
    sites.sort()
    if len(sites) > MAX_IMPORTS:
        raise ValueError(f'{len(sites)} import sites, more than MAX_IMPORTS {MAX_IMPORTS}')
    trap = elf.symbol('__hk_module_trap')
    table = elf.symbol('HK_MODULE_IMPORTS')
    ranges = elf.symbol('HK_MODULE_IMPORT_RANGE')
    data = elf.by_name['.data']
    for sym in (table, ranges, elf.symbol('HK_CODE_LEN'), elf.symbol('HK_CODE_FNV'), elf.symbol('HK_CODE_HASH'),
                elf.symbol('HK_CODE_STORED_LEN'), elf.symbol('HK_CODE_STORED_FNV')):
        if not data['addr'] <= sym < data['addr'] + data['size']:
            raise ValueError('a post-link table is not in .data')
    put = lambda addr, value: struct.pack_into('<I', image, addr - LOAD_ADDR + HEADER, value)
    get = lambda addr: struct.unpack_from('<I', image, addr - LOAD_ADDR + HEADER)[0]
    for i, (tk, addr, kind, toff) in enumerate(sites):
        put(table + 8 * i, addr)
        put(table + 8 * i + 4, kind << 28 | tk << 20 | toff)
        # Ship every site pointing at the trap.
        hi = (trap + 0x8000) >> 16
        put(addr, {J26: (get(addr) & 0xfc000000) | ((trap >> 2) & 0x3ffffff), W32: trap,
                   HI16: (get(addr) & 0xffff0000) | hi, LO16: (get(addr) & 0xffff0000) | ((trap - (hi << 16)) & 0xffff)}[kind])
    for k in range(len(all_names())):
        mine = [i for i, s in enumerate(sites) if s[0] == k]
        put(ranges + 4 * k, (min(mine) if mine else 0) | (len(mine) << 16))
        report['modules'].setdefault(all_names()[k], {'resident': True})['import_sites'] = [hex(s[1]) for s in sites if s[0] == k]
    # The rooms' package chunks: code chunks, then art chunks.
    chunk_dir = work / 'chunks'
    chunk_dir.mkdir(exist_ok=True)
    chunks = []
    for c, (kind, scene, mods) in enumerate(package_chunks(scene_table)):
        blob = b''.join(packages[k] for k in mods)
        path = chunk_dir / (f'{kind}_{scene}.hkmd' if scene is not None else f'{kind}_{all_names()[mods[0]]}.hkmd')
        stored = art_stored(blob) if kind in ('art', 'data') else None
        path.write_bytes(stored or blob)
        put(elf.symbol('HK_CODE_LEN') + 4 * c, len(blob))
        put(elf.symbol('HK_CODE_FNV') + 4 * c, fnv1a(blob))
        put(elf.symbol('HK_CODE_HASH') + 4 * c, word_hash(blob))
        put(elf.symbol('HK_CODE_STORED_LEN') + 4 * c, len(stored) if stored else 0)
        put(elf.symbol('HK_CODE_STORED_FNV') + 4 * c, fnv1a(stored) if stored else 0)
        chunks.append({'kind': kind, 'scene_index': scene, 'modules': [all_names()[k] for k in mods],
                       'bytes': len(blob), 'stored_bytes': len(stored or blob), 'path': str(path)})
    exe.write_bytes(bytes(image))
    # Every room's own code and art must fit the pool (less one window fence).
    for scene, mods in scene_table.items():
        need = sum(report['modules'][all_names()[k]]['image_bytes'] for k in mods)
        if need > POOL_BYTES - 0x1000:
            raise ValueError(f"scene {scene} needs {need} pool bytes, more than the pool allows")
    # Carried packages ride on top of any room's own (the Shade's scene can be any, and the death art follows
    # whatever scene he is in), and the Shade's art with the larger of the Death clip and the respawn clips is the most
    # in the pool at once (the two clips are never wanted together): a package nobody asks for any
    # more is evicted for the next one that needs the room. Each is read in whole sectors. Greenpath's Hornet's
    # room carries no Shade (game/src/shade.rs `SHADELESS`: a Shade born there waits in the room before), because her
    # module, her trees and her state already fill most of the pool.
    shadeless = {scene for scene, mods in room_scenes().items() if 'hornet' in mods}
    sector = lambda n: -(-(report['modules'][n]['image_bytes'] + 20) // 2048) * 2048
    for scene, mods in scene_table.items():
        names = [n for n in CARRIED if n in report['modules'] and n not in OPTIONAL and not (n == 'art_shade' and scene in shadeless)]
        # The Shade's art and the larger of the Death clip and the respawn clips (never wanted at once, frame.rs).
        carried = [sector(n) for n in names if n == 'art_shade'] + [max((sector(n) for n in names if n != 'art_shade'), default=0)]
        own = sum(report['modules'][all_names()[k]]['image_bytes'] for k in mods)
        if carried and own + sum(carried) > POOL_BYTES - 0x1000:
            raise ValueError(f'scene {scene}: a room ({own} pool bytes) plus its carried packages ({sum(carried)}) exceeds the pool')
    report['chunks'] = chunks
    report['pool'] = {'base': pool_base(), 'bytes': POOL_BYTES}
    # Scans: each module appended to the final resident EXE, with an explicit
    # link range. The resident image is checked with a map without modules.
    for k, name in enumerate(names):
        if name in ALWAYS_RESIDENT or name in empty:
            continue
        base = link_address(k)
        img = packages[k][20:20 + 4 * struct.unpack_from('<I', packages[k], 8)[0]]
        composite = work / f'composite-{name}.exe'
        at = hazards.compose_module(exe, img, composite)
        code_end = report['modules'][name]['code_bytes']
        tramp_at = len(img) - 4 * (TRAMP_WORDS + 2)
        hazards.scan(composite, work / f'map-{name}.map', report_path=Path(report_dir) / f'hazards-{name}.json',
                     extra=[(base, base + code_end), (base + tramp_at + 8, base + len(img))],
                     module=(base, base + len(img), at))
        hazards.stack_guard(composite, work / f'map-{name}.map', module=(base, base + len(img), at))
    report['resident_map'] = str(resident_map)
    report['import_sites'] = len(sites)
    return report
