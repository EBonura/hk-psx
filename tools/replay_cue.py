#!/usr/bin/env python3
"""Replay the single current CUE, with hash-bound input and gameplay diagnostics.

No build, disc copy, GUI or RAM patch. Captures both software and hardware views.
"""
import argparse,csv,hashlib,json,re,shutil,struct,subprocess
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
WATCHES='''HK_PLAYER_X HK_PLAYER_Y HK_REGION_ID HK_GAME_MODE HK_HEALTH HK_SOUL
HK_ROOM_LOAD_ERROR HK_CD_STREAM_ERROR __psx_rt_fault_count HK_SCENERY_REPAIR_FAILURES
HK_BOUNDARY_WAIT_TICKS HK_BOUNDARY_WAIT_MAX HK_INPUT_FAULT HK_INPUT_MISSED_VBLANKS HK_INPUT_QUEUE_PEAK HK_INPUT_DROPPED_SAMPLES HK_INPUT_SKIPPED_TICKS
HK_SCENE_LOADS HK_SCENE_GATE_LOADS HK_SCENE_GATE_TICKS HK_INPUT_LOADING_SAMPLES HK_INPUT_LOADING_TICKS HK_CD_SECTORS_READ HK_SCENE_SECTORS_READ HK_VRAM_UPLOAD_BYTES HK_REGION_ACTIVATIONS
HK_BREAK_COUNT HK_ENEMY_KILLS HK_CRAWLER_X HK_CRAWLER_Y HK_CRAWLER_HP HK_DEBRIS_ACTIVE HK_DEBRIS_DRAWN HK_PARTICLES_SPAWNED
HK_PARTICLES_DROPPED HK_READ_SOURCE HK_READ_PAGE HK_READ_OPENED HK_READ_CLOSED
HK_INPUT_PENDING HK_BENCH_RESTS HK_ROOM_LOAD_STATE HK_ROOM_DECODE_PHASE HK_ROOM_READ_REGION HK_ROOM_DECODE_REGION HK_REGION_LOADS HK_CD_STREAM_PHASE HK_ANIM_CACHE_MISSES HK_ANIM_UPLOAD_MAX_FRAME
HK_PAUSED HK_PAUSE_CONTROLS HK_SFX_LEVEL HK_AMBIENCE_LEVEL HK_DEATHS
HK_MENU_PAGE HK_MENU_ROW HK_MENU_SFX HK_MENU_AMBIENCE
HK_GEO_WALLET HK_GEO_HITS HK_GEO_ROCKS_DEPLETED HK_GEO_SPAWNED_VALUE HK_GEO_COLLECTED_VALUE
HK_GEO_ACTIVE HK_GEO_PENDING_VALUE HK_GEO_LOST HK_GEO_DRAWN'''.split()
WATCHES+='HK_LIFEBLOOD_OPENED HK_LIFEBLOOD_ACTIVE HK_LIFEBLOOD_STRUCK HK_LIFEBLOOD_GRANTED HK_BLUE_HEALTH HK_GEO_AUDIO_READY HK_GEO_PICKUP_SFX HK_GEO_ROCK_HIT_SFX HK_GEO_ROCK_BREAK_SFX'.split()
WATCHES+='HK_AMBIENCE_READY HK_AMBIENCE_LOADED_MASK HK_AMBIENCE_PLAYING_MASK HK_AMBIENCE_START_COUNT HK_AMBIENCE_TRANSITIONS HK_AMBIENCE_SCENE HK_AMBIENCE_FADE_TICKS'.split()
WATCHES+='HK_HORNET_PHASE HK_HORNET_HP HK_HORNET_TICKS HK_HORNET_HURT HK_HORNET_ENCOUNTERS HK_HORNET_X HK_HORNET_Y HK_BOSS_PARTS_DRAWN HK_BOSS_UPLOADS HK_BOSS_DROPS HK_BOSS_CLIP_MISSES HK_BOSS_BANK_FOUND'.split()
WATCHES+='HK_GREAT_DOOR_HITS HK_GREAT_DOOR_STAGE HK_GREAT_DOOR_OPENED HK_GREAT_DOOR_WAIT HK_GREAT_DOOR_ENTRY_WAIT HK_GREAT_DOOR_TRANSITIONS'.split()
WATCHES+='HK_AUDIO_STREAM_STARTS HK_AUDIO_STREAM_REFILLS HK_AUDIO_STREAM_SOURCE_WRAPS HK_AUDIO_STREAM_MAX_SERVICE_GAP HK_AUDIO_STREAM_UNDERRUNS HK_GREAT_DOOR_HIT_SFX HK_FOOTSTEP_STARTS HK_HARD_LAND_SFX'.split()
WATCHES+='HK_MUSIC_PLAYING HK_MUSIC_POSITION_SECTORS HK_MUSIC_WRAPS HK_MUSIC_ERROR HK_MUSIC_LEVEL HK_MENU_MUSIC'.split()
WATCHES+='HK_FOCUS_AUDIO_READY HK_FOCUS_CHARGE_STARTS HK_FOCUS_HEAL_SOUNDS HK_FOCUS_CHARGE_GAIN HK_FOCUS_STARTED HK_FOCUS_COMPLETED HK_FOCUS_HEALED'.split()
WATCHES+='HK_COVERAGE_LOADS HK_COVERAGE_BYTES HK_COVERAGE_SCENE'.split()
WATCHES+='HK_CHEATS HK_CHEAT_NAIL_DAMAGE HK_CHEAT_MASK_CAP HK_SAVE_WRITES HK_SAVE_ERRORS HK_SAVE_LOADED HK_SAVE_SLOT HK_SAVE_PROFILE HK_SAVE_FAULT HK_INPUT_BLOCKED_VBLANKS'.split()
WATCHES+='HK_SHADE_PRESENT HK_SHADE_GEO_POOL HK_SHADE_HP HK_SHADE_KILLS HK_SHADE_X HK_SHADE_Y HK_SHADE_DRAWN'.split()
WATCHES+='HK_RUNNER_AUDIO_READY HK_RUNNER_LOOP_STARTS HK_RUNNER_CALLS HK_RUNNER_LOOP_DROPPED HK_RUNNER_DUST_EVENTS HK_ENEMY_HITS HK_CLIMBER_X HK_CLIMBER_Y HK_CLIMBER_HP'.split()
WATCHES+='HK_NPC_SOURCE HK_NPC_PAGE HK_NPC_OPENED HK_NPC_MET HK_MET_ELDERBUG'.split()
WATCHES+='HK_SCRIPT_ACTIVE HK_SCRIPT_TRANSITIONS HK_SCRIPT_WRITES HK_SCRIPT_FLAGS HK_SCRIPT_HALTS HK_SCRIPT_NATIVE'.split()
# The only counter that says an ability clip owned the Knight's body this
# frame rather than that the Knight moved. Exported since the ability art
# landed and never watched, which left every ability route asserting a
# position instead.
# The bench save's notice (save_ui.rs) and the card layer's last transaction (save.rs), the Great
# Door's per-hit reaction and the camera shake an ordinary break asks for.
WATCHES+='HK_SAVE_UI HK_CARD_FAULT HK_CARD_FAULT_EXCHANGE HK_CARD_RETRIES HK_CARD_FRAMES HK_CARD_LAST HK_CARD_WRITE_VBLANKS HK_GREAT_DOOR_FX HK_BREAK_SHAKES'.split()
WATCHES+=['HK_ABILITY_DRAWN']
# The Knight's ability effects (game/src/ability_fx.rs): raised, and raised while their art was not in the pool.
WATCHES+=['HK_FX_RAISED','HK_FX_LATE']
# The Knight's look clips and the gate arrivals' fall from the end of the walk-in to the ground.
WATCHES+='HK_LOOK_UP_TICKS HK_LOOK_DOWN_TICKS HK_LOOK_ENDS HK_GATE_ENTRIES HK_GATE_ENTRY_DROP_MAX'.split()
WATCHES+='HK_HARD_LANDINGS HK_HARD_LOCK_TICKS HK_OPENING_CRASHES'.split()
# A queued display flip the GPU never released (no GP0(1Fh) reached it) and
# the present loop wrote by hand after its timeout: a frame missing its close.
WATCHES+=['HK_FLIP_TIMEOUTS']
WATCHES+='HK_HIT_FX_BURSTS HK_BENCH_WAKES HK_GROUND_WAKES HK_DEATH_HOLD_TICKS'.split()
# Crossroads_22's waves arena (enemies.rs) and the semi-persistent reset (persist.rs).
WATCHES+='HK_ARENA_WAVES HK_ARENA_LANDED HK_ARENA_WAVE_DEATHS HK_SEMI_RESETS'.split()
# Hidden walls and cracked floors (secret_breaks.rs): hits the counters took,
# breaks, and swings a floor refused for the Knight standing outside its range.
WATCHES+='HK_SECRET_HITS HK_SECRET_BREAKS HK_SECRET_REFUSED HK_REVEAL_MASKS_HIDDEN HK_REVEAL_MASKS_PARTIAL HK_REVEAL_MASKS_VISIBLE'.split()
# The follow camera and the hit-flash overlays (camera.rs, render.rs).
WATCHES+='HK_CAMERA_X HK_CAMERA_Y HK_FLASH_QUADS HK_FLASH_SKIPPED HK_UI_SFX'.split()
# The drawn view (chosen from the camera) beside the Knight's HK_REGION_ID.
WATCHES+='HK_VIEW_ID HK_VIEW_BINDS HK_VIEW_ELSEWHERE_FRAMES HK_VIEW_NPC_DRAWS'.split()
# Sly's counter. The Knight stands still while the shelf is up and a purchase
# moves only the wallet, which a Geo rock also moves, so without these the
# shop has nothing a replay can assert.
WATCHES+='HK_SHOP_OPENED HK_SHOP_CLOSED HK_SHOP_PURCHASES HK_SHOP_GEO_SPENT HK_SHOP_OPEN HK_SHOP_PROMPT'.split()
# What a purchase left behind, which is the half that has to survive a quit.
WATCHES+='HK_SHOP_MASKS HK_SHOP_SHARDS HK_SHOP_SOUL_RESERVE HK_SHOP_FRAGMENTS'.split()
# The False Knight. Deaths and conversions are separate on purpose: the last
# exposure empties the Head too, and only the tail after it is a death.
WATCHES+='HK_FK_TRIGGERED HK_FK_DROPPED HK_FK_STAGGERS HK_FK_CONVERSIONS HK_FK_DEATHS HK_FK_HP HK_FK_HEAD_HP HK_FK_ACTIVE HK_FK_EXPOSED HK_FK_STUNNED HK_FK_ARENA HK_FK_ACTIVATED'.split()
WATCHES+='HK_ARENA_GATES HK_ARENA_GATE_CLOSES HK_ARENA_GATE_OPENS'.split()
# Two counters rather than one: a barrel the pool recycled under pressure
# never breaks, so spawns alone cannot tell a fight the player dodged from
# one where the rage's eight evicted each other.
WATCHES+='HK_FK_BARRELS HK_FK_BARRELS_BROKEN'.split()
# The floor `Floor Control` swaps (0 whole, 1 cracked, 2 broken) and the nail
# hits the exposed Head answered with `Head Hit`, the death exposure's included.
WATCHES+='HK_FK_FLOOR HK_FK_HEAD_HITS'.split()
# The slam's Shockwave Wave: spawns, the spurts that reached the hero, and the
# fight's CD-DA (HK_MUSIC_BOSS is 1 while it plays).
WATCHES+='HK_FK_WAVES HK_FK_WAVE_HITS HK_MUSIC_BOSS HK_MUSIC_BOSS_STARTS'.split()
WATCHES+='HK_HG_SWIPE_HITS HK_HG_SWIPE_TICK HK_HG_SOUNDS'.split()
# Scene one-shot banks: plays asked for that the resident bank did not hold.
WATCHES+=['HK_SCENE_SFX_MISSED']
# Grub jars broken and grubs freed (the grub-jar route pins both).
WATCHES+='HK_GRUBS HK_GRUBS_FREED'.split()
# Cornifer's sale and the quick map (mapper.rs, game_map.rs), and the Snail
# Shaman's Vengeful Spirit (shaman.rs).
WATCHES+='HK_CORNIFER_TALKS HK_CORNIFER_SOLD HK_MAP_OPENS HK_MAP_ROOMS_DRAWN HK_MAP_RELOADS'.split()
WATCHES+='HK_CORNIFER_HERE HK_MAP_AREAS HK_MAP_PINS_DRAWN HK_MAP_VISITED HK_MAP_MAPPED HK_SHOP_COUNTER HK_SHOP_FIRST_MAP'.split()
WATCHES+='HK_SHAMAN_STATE HK_SHAMAN_TALKS HK_SPELL_EARNED'.split()
# Salubra's conversation (salubra.rs) and the stag stations (stag.rs).
WATCHES+='HK_SALUBRA_TALKS HK_SALUBRA_TALK HK_SALUBRA_PAGE HK_CHARM_NOTCHES'.split()
WATCHES+='HK_STAG_RINGS HK_STAG_ARRIVALS HK_STAG_RIDES HK_STAG_PHASE HK_STAG_PANEL'.split()
# The Elder Baldur's spat rollers (blocker_roller.rs).
WATCHES+='HK_ROLLERS_SPAWNED HK_ROLLERS_KILLED HK_ROLLER_HITS HK_BLOCKERS_DEAD'.split()
# The world the save record carries (game/src/persist.rs), what a load put
# back, and the cheat bits the False Knight died under.
WATCHES+='HK_WORLD_ITEMS HK_WORLD_PLAYER HK_WORLD_RESTORED HK_WORLD_OVERFLOW HK_SAVE_BYTES HK_FK_KILL_CHEATS'.split()
# Brooding Mawlek (enemies.rs) and the CD-DA track its fight started.
WATCHES+='HK_MW_WOKEN HK_MW_DEATHS HK_MW_KILL_CHEATS HK_MW_BLOWN HK_MW_HP HK_MW_PHASE HK_MW_ACTIVE HK_MW_ARENA HK_MW_ACTIVATED'.split()
WATCHES+='HK_GZ_WOKEN HK_GZ_CHARGES HK_GZ_SLAMS HK_GZ_HITS HK_GZ_DEATHS HK_GZ_KILL_CHEATS HK_GZ_BLOWN HK_GZ_RELEASED HK_GZ_FLY_DEATHS HK_GZ_PHASE HK_GZ_ARENA HK_GZ_ACTIVATED'.split()
WATCHES+='HK_MW_X HK_MW_Y HK_MW_SPRAYS HK_MW_LEAPS HK_MW_SWIPES HK_MW_PARRIES HK_MW_HEAD_SHOTS HK_MW_HITS HK_MW_SHOT_HITS HK_MUSIC_BOSS_TRACK'.split()

# A tape is indexed from the first port-1 poll after reset, so a build whose startup (the pad
# handshake and the loader ahead of the sampler) takes fewer or more polls than the build the
# tape was recorded on meets every recorded event that many sampler ticks later or earlier. A
# route whose pin file says `startup_polls = N` (the polls the recording build took before the
# sampler's first poll) is anchored: the replay measures its own disc's startup with the route's
# own tape (its first polls hold the presses that get the game that far) and cuts or repeats the
# tape at that point, so the sampler's first poll reads the sample the recording build's did.

def startup_polls(frontend,cue,symbols,tape,memcard,work):
    """Port-1 polls the disc takes under this tape before the sampler's first poll (HK_INPUT_POLLS reaching 1)."""
    work.mkdir(parents=True,exist_ok=True)
    command=[str(frontend),'launch','--path',str(cue),'--embedded-playtest','--config-dir',str(work/'emulator'),
        '--steps','6000000000','--input-tape',str(tape),'--stop-at-poll','600','--route-log',str(work/'route.csv'),
        '--route-watch-u32',symbols['HK_INPUT_POLLS']]
    if memcard:
        if memcard.exists():shutil.copy2(memcard,work/'card.mcd')
        command+=['--memcard',str(work/'card.mcd')]
    with (work/'replay.log').open('w')as log:subprocess.run(command,stdout=log,stderr=subprocess.STDOUT,check=True)
    for row in csv.DictReader((work/'route.csv').open()):
        # Route tick 0 is sampled before `_start` clears .bss (see `main`): not the program's counter yet.
        if int(row['route_tick'])>0 and int(row['ram_'+symbols['HK_INPUT_POLLS'][2:]])>=1:return int(row['port1_polls'])-1
    raise ValueError('the sampler never polled in the startup probe')

def anchor(data,startup,recorded):
    """The tape with its polls [startup, recorded) cut out (or repeated, when the startup was longer)."""
    count,start=struct.unpack_from('<II',data,8)
    body=data[16:]
    body=body[:startup*6]+body[recorded*6:]
    return b'PXITAPE2'+struct.pack('<II',len(body)//6,start)+body

def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def pin_value(tape,name):
    """`NAME = N` in the route's pin file, or None."""
    pins=tape.with_suffix('.pins')
    if not pins.exists():return None
    for line in pins.read_text().splitlines():
        key,sep,value=line.partition('=')
        if sep and key.strip()==name:return int(value.strip())
    return None
def missed_vblanks_allowed(tape):
    """`missed_vblanks = N` in the route's pin file: pad polls the route may still miss (a ceiling like `pacing`)."""
    return pin_value(tape,'missed_vblanks') or 0
def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--tape',type=Path,required=True);p.add_argument('--output',type=Path,required=True)
    p.add_argument('--screenshot-interval',type=int,default=60)
    p.add_argument('--frontend',type=Path,default=ROOT.parent/'PSoXide-emulator/target/release/frontend')
    p.add_argument('--cue',type=Path,help='disc pair selected by the build report')
    p.add_argument('--steps',default='6000000000',help='instruction budget (long gate tours need more)')
    p.add_argument('--memcard',type=Path,help='port 1 card image; a missing file boots freshly formatted and is written back')
    a=p.parse_args();r=json.loads((ROOT/'.hkpsx/build.json').read_text())
    cue=Path(r['artifacts']['cue']);exe=Path(r['artifacts']['exe']);mp=Path(r['link_map']['path'])
    if a.cue and a.cue.resolve()!=cue.resolve():raise ValueError('Selected CUE differs from the build report')
    for path,info in r['outputs'].items():
        if digest(Path(path))!=info['sha256']:raise ValueError('Build artifact changed: '+path)
    if digest(mp)!=r['link_map']['sha256']:raise ValueError('Build map changed')
    tape=a.tape.resolve();data=tape.read_bytes()
    if data[:8]!=b'PXITAPE2':raise ValueError('Not a poll-bound tape')
    count,start=struct.unpack_from('<II',data,8)
    if len(data)!=16+count*6 or a.screenshot_interval<=0:raise ValueError('Invalid tape/capture interval')
    out=a.output.resolve();out.mkdir(parents=True,exist_ok=False)
    symbols={s[-1]:'0x'+s[0] for line in mp.read_text().splitlines()if len(s:=line.split())==5}
    recorded=pin_value(tape,'startup_polls');played=tape;delay=0
    if recorded is not None:
        startup=startup_polls(a.frontend,cue,symbols,tape,a.memcard,out/'startup-probe')
        played=out/'anchored.pxtape';played.write_bytes(anchor(data,startup,recorded));delay=startup-recorded;count+=delay
    help_text=subprocess.check_output([str(a.frontend),'launch','--help'],text=True)
    for flag in ('--embedded-playtest','--stop-at-poll','--dump-hw','--dump-spu-ram','--route-watch-u32'):
        if flag not in help_text:raise ValueError('Unsupported frontend flag '+flag)
    (out/'frontend-help.txt').write_text(help_text)
    command=[str(a.frontend),'launch','--path',str(cue),'--embedded-playtest',
        '--config-dir',str(out/'emulator'),'--steps',str(a.steps),'--input-tape',str(played),
        '--stop-at-poll',str(start+count),'--route-screenshot-interval',str(a.screenshot_interval)]
    for flag,name in {'route-log':'route.csv','route-screenshot-dir':'screenshots','dump-display':'display.ppm',
        'dump-hw':'hw.ppm','dump-vram':'vram.ppm','dump-spu-ram':'spu.bin','dump-ram':'ram.bin','dump-audio':'audio.wav','cd-command-log':'cd.csv'}.items():
        command+=['--'+flag,str(out/name)]
    watches={n:symbols[n] for n in WATCHES if n in symbols}
    for addr in watches.values():command+=['--route-watch-u32',addr]
    if a.memcard:command+=['--memcard',str(a.memcard.resolve())]
    paths=[cue,Path(r['artifacts']['bin']),exe,mp,tape,a.frontend]
    def inputs():return {str(path):{'bytes':path.stat().st_size,'sha256':digest(path)}for path in paths}
    before=inputs();report={'command':command,'inputs':before,'watches':watches,'samples':count,'start_poll':start,'startup_trim_polls':delay}
    (out/'command.json').write_text(json.dumps(report,indent=2)+'\n');(out/'build-report.json').write_text(json.dumps(r,indent=2)+'\n')
    (out/'game.map').write_bytes(mp.read_bytes())
    with (out/'replay.log').open('w')as log:result=subprocess.run(command,stdout=log,stderr=subprocess.STDOUT)
    report['inputs_unchanged']=inputs()==before;report['exit_code']=result.returncode
    ram=(out/'ram.bin').read_bytes()
    report['final_ram']={n:struct.unpack_from('<I',ram,int(addr,16)&0x1fffff)[0]for n,addr in watches.items()}
    # The first sample (route tick 0) is taken before psx-rt's `_start` clears .bss: on the scene core the boot-only
    # code's stored copy lies where .bss will be (psoxide-boot.ld), so the watched counters there read its bytes, not
    # the program's. Every later sample is the program's own.
    rows=[row for row in csv.DictReader((out/'route.csv').open()) if int(row['route_tick'])>0]
    report['maximum_observed']={n:max([int(row['ram_'+addr[2:]])for row in rows]+[report['final_ram'][n]])for n,addr in watches.items()}
    report['stop']=re.findall(r'route-ticks=(\d+)\s+port1-polls=(\d+)',(out/'replay.log').read_text())
    report['completed']=bool(report['stop'])and int(report['stop'][-1][1])==start+count
    allowed=missed_vblanks_allowed(tape)
    faults=[n for n in ('HK_ROOM_LOAD_ERROR','HK_CD_STREAM_ERROR','__psx_rt_fault_count','HK_SCENERY_REPAIR_FAILURES','HK_INPUT_FAULT','HK_INPUT_MISSED_VBLANKS','HK_INPUT_DROPPED_SAMPLES','HK_INPUT_SKIPPED_TICKS','HK_AUDIO_STREAM_UNDERRUNS','HK_MUSIC_ERROR','HK_FLIP_TIMEOUTS')if report['maximum_observed'].get(n,0)>(allowed if n=='HK_INPUT_MISSED_VBLANKS' else 0)]
    report['faults']=faults
    report['missed_vblanks_allowed']=allowed
    (out/'command.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps({k:report[k]for k in ('completed','exit_code','faults','final_ram')},indent=2))
    if result.returncode or not report['completed']or not report['inputs_unchanged']or faults:raise SystemExit(1)
if __name__=='__main__':main()
