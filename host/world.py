"""Generate bounded guest metadata from cooked region indices, never raw Unity."""
import json
import math
from pathlib import Path
from source import ROOT
import world_links
from actors import scene_actor_bank
import sys
sys.path.insert(0, str(ROOT / 'tools'))
from world_metadata import damagehero_respawns, persistent_object
from flat_support import generate as flat_floor_catalog, rust_catalog

from quality import SCENE_COUNT as SCENES
BREAKABLES_PER_SCENE = 128
GRASS_PER_SCENE = 1024

# Catalogue slots the disc format can address, and the reason it is this many.
# A scene's gates carry their destination inside one u32 of that scene's world
# metadata bank: tools/world_metadata.py packs `region | target_scene << 16 |
# side << 24`, and game/src/world.rs reads the slot back out as `destination &
# 0xFFFF`. Sixteen bits is all a slot gets there, so 65536 is the catalogue's
# real ceiling. The two linked tables that name slots directly agree at that
# width: data/great_door.rs and data/battle_gates.rs are both `(u16, ...)` and
# both refuse above 65535 in their own generators.
#
# This replaces a 1024 that was called a sanity bound and was never measured.
# It bit at 943 regions with 99,716 bytes of linked headroom still free. A slot
# costs one linked byte now (2026-11-02): the manifest scene that owns it
# (disc::REGION_OWNER, from data/scene_manifest.rs). It used to cost seven
# (REGION_SCENES 1, REGION_SCENE_LOCAL 2 and SCENERY_PACKET_BUDGETS 2 as built,
# 1,062 views = 5.3 KB): the room index inside the scene is the slot minus the
# scene's first slot (host/pack_scenes.py refuses a pack whose views are not
# contiguous and in order), and the scenery packet budget rides in the slot's
# statics object of its scene's metadata bank. That owner byte is the whole
# per-slot cost; nothing else in the guest is sized per slot, and the scene
# arena and the metadata bank are per scene, so neither
# moves when the catalogue grows. RAM needs no bound of its own here either:
# the linker's RAM region is LOAD_ADDR..STACK_INIT less STACK_RESERVE (see
# host/stack_budget.py), so a catalogue that does not fit fails the link.
#
# What this does not raise: a scene may still hold only 256 regions, because
# REGION_SCENE_LOCAL stores the scene-local index in a u8. host/pack_scenes.py
# refuses that one. The busiest scene at build 161 is Tutorial_01 with 86.
MAX_REGIONS = 65536


def q(value):
    if not math.isfinite(value) or abs(value) > 512:
        raise ValueError('world coordinate outside Q16 bounds')
    return round(value * 65536)


def arr(values):
    return '[' + ','.join(map(str, values)) + ']'


def ids(values):
    return '&' + arr(values)


def integer(value, bound, name):
    if type(value) is not int or not 0 <= value < bound:
        raise ValueError(f'{name} outside bounded range 0..{bound-1}')
    return value


def rect(values):
    if len(values) != 4 or values[0] > values[2] or values[1] > values[3]:
        raise ValueError('invalid world rectangle')
    return arr(map(q, values))


def checkpoint_sources(sc, unsupported=None):
    """Compile direct HazardRespawnTrigger -> Marker links and source ground rays.

    HazardRespawnTrigger.OnTriggerEnter2D accepts the hero layer9 and calls
    PlayerData.SetHazardRespawn(marker). HeroController's hazard coroutine then
    FindGroundPoint(marker,true): downward50, terrainLayer8, body extents minus
    body offset plus0.01. The reported projection is the initial static terrain;
    scripted/dynamic terrain changes are not silently treated as resolved.
    """
    from breakables import _components, _local_id, collider_polygons
    from pathlib import Path
    source = sc.source; file = Path(sc.file.name).name
    terrain = []
    for index, (kind, tree) in sc.objects.items():
        if kind not in ('BoxCollider2D','PolygonCollider2D','EdgeCollider2D'):
            continue
        gid = tree['m_GameObject']['m_PathID']
        if not tree['m_Enabled'] or tree['m_IsTrigger'] or not sc.active(gid) or sc.gos[gid]['m_Layer']!=8:
            continue
        if kind=='EdgeCollider2D':
            offset=tree['m_Offset']
            paths=[[sc.point(gid,p['x']+offset['x'],p['y']+offset['y'])[:2] for p in tree['m_Points']]]
        else:
            # Terrain may legitimately have more than16 vertices; retain the
            # original boundary segments for the offline ground-ray calculation.
            offset=tree['m_Offset']
            if kind=='BoxCollider2D':
                x,y=tree['m_Size']['x']/2,tree['m_Size']['y']/2
                raw=[[{'x':a,'y':b}for a,b in [(-x,-y),(x,-y),(x,y),(-x,y)]]]
            else:raw=tree['m_Points']['m_Paths']
            paths=[[sc.point(gid,p['x']+offset['x'],p['y']+offset['y'])[:2] for p in path]for path in raw]
            paths=[path+path[:1]for path in paths]
        for path in paths:
            for a,b in zip(path,path[1:]):terrain.append((a,b,f'{file}:{index}'))
    resource=source.file('resources.assets')
    hero=next(o for o in resource.objects.values()if o.type.name=='MonoBehaviour'and source.typename(o)=='HeroController')
    fields=source.read(hero);game_object=source.ref(resource,fields['m_GameObject'])
    body=next(source.read(o) for o in (source.ref(resource,c['component']) for c in source.read(game_object)['m_Component'])if o.type.name=='BoxCollider2D')
    elevation=body['m_Size']['y']/2-body['m_Offset']['y']+0.01
    result=[]
    for index,(kind,tree)in sc.objects.items():
        if kind!='HazardRespawnTrigger' or not tree['m_Enabled']:continue
        gid=_local_id(tree['m_GameObject'])
        if not sc.active(gid):continue
        try:_checkpoint(sc,file,index,tree,gid,terrain,elevation,result)
        except (ValueError,KeyError) as error:
            # Whole-world cooks record a trigger the runtime cannot honour yet
            # instead of failing the scene; canonical callers still raise.
            if unsupported is None:raise
            unsupported.append({'source':f'{file}:{index}','error':str(error)})
    if len(result)>128:raise ValueError('checkpoint scene exceeds128 bounded trigger shapes')
    return result


def _checkpoint(sc,file,index,tree,gid,terrain,elevation,result):
    from breakables import _components, _local_id, collider_polygons
    if tree['fireOnce']:raise ValueError('one-shot HazardRespawnTrigger state not yet implemented')
    marker_id=_local_id(tree['respawnMarker'])
    if marker_id not in sc.objects:raise ValueError('hazard checkpoint references no marker')
    marker_type,marker=sc.objects[marker_id]
    if marker_type!='HazardRespawnMarker':raise ValueError('hazard checkpoint does not reference a marker')
    marker_gid=_local_id(marker['m_GameObject']);position=sc.point(marker_gid);hits=[]
    for a,b,collider_id in terrain:
        if a[0]==b[0] or not min(a[0],b[0])<=position[0]<=max(a[0],b[0]):continue
        y=a[1]+(position[0]-a[0])*(b[1]-a[1])/(b[0]-a[0])
        if 0<=position[1]-y<=50:hits.append((y,collider_id))
    if not hits:raise ValueError(f'checkpoint {file}:{index} has no source terrain within downward50 ray')
    ground,ground_source=max(hits)
    for collider_id,collider_type,collider in _components(sc,gid):
        if not collider_type.endswith('Collider2D') or not collider['m_Enabled']:continue
        if not collider['m_IsTrigger']:raise ValueError('HazardRespawnTrigger body is not a trigger')
        polygons=collider_polygons(sc,gid,collider_type,collider)
        points=[p for poly in polygons for p in poly]
        result.append({'source':f'{file}:{index}','marker_source':f'{file}:{marker_id}',
            'collider_source':f'{file}:{collider_id}','world_polygons':polygons,
            'bounds':[min(p[0]for p in points),min(p[1]for p in points),max(p[0]for p in points),max(p[1]for p in points)],
            'marker_position':position,'spawn':[position[0],ground+elevation],
            'ground_source':ground_source,'ground_y':ground,'ground_ray_distance':50,
            'respawn_facing_right':bool(marker['respawnFacingRight']),'fire_once':False,
            'projection':'initial source terrain; dynamic scripted terrain not evaluated'})


def postpack_checkpoints(report, source, scenes=None):
    """Attach authored trigger shapes without modifying cooked texture packs."""
    from scene import Scene
    scenes = {} if scenes is None else scenes
    by_scene = {}
    for info in report['scenes']:
        scene_id = info['scene_id']
        if scene_id not in scenes:
            scenes[scene_id] = Scene(source, info.get('file', info.get('scene_file')))
        unsupported = []
        by_scene[scene_id] = checkpoint_sources(scenes[scene_id], unsupported=unsupported)
        info['hazard_checkpoints'] = by_scene[scene_id]
        if unsupported:
            info['hazard_checkpoints_unsupported'] = unsupported
    for region in report['regions']:
        bounds = region.get('interaction_bounds', region['activation_bounds'])
        region['checkpoints'] = [record for record in by_scene[region['scene_id']]
            if bounds[0] <= record['bounds'][2] and record['bounds'][0] <= bounds[2]
            and bounds[1] <= record['bounds'][3] and record['bounds'][1] <= bounds[3]]
    report['checkpoint_policy'] = {
        'scope': 'Direct authored HazardRespawnTrigger links; hazard recovery only, not bench saves',
        'ground_projection': 'Initial source layer8 terrain, downward50, original HeroController body offset',
        'unsupported': ['FSM-assigned checkpoints', 'scripted terrain changes', 'one-shot triggers'],
        'unique_triggers': sum(len(records) for records in by_scene.values()),
    }


def postpack_masks(report, draw_sources=None):
    """Bind source masks wherever rendered, independently of owner collider bounds.

    Existing per-region Breakable metadata retains local bindings. Remote bindings
    reference the same scene-wide state bit and fade clock, with no hit/collision
    records copied into regions that do not contain the owner.
    """
    owners = {}
    for region in report['regions']:
        for record in region['breakables']:
            if not record.get('mask_fades'):continue
            key = (region['scene_id'], record['source'])
            canonical = {k:v for k,v in record.items() if k not in ('off_draws','on_draws','edge_indices','mask_fades')}
            fades = [{k:v for k,v in f.items() if k != 'draw_indices'} for f in record['mask_fades']]
            value = (canonical, fades)
            if key in owners and owners[key] != value:
                raise ValueError('inconsistent source mask owner metadata')
            owners[key] = value
    for region in report['regions']:
        chunk = region['chunk_id']
        if draw_sources is None:
            path = ROOT / f'data/regions/region-{chunk:03}/scene.json'
            draws = json.loads(path.read_text())['draws']
            sources = [d['source'] for d in draws]
        else:sources = draw_sources[chunk]
        if len(sources) != region['draws']:
            raise ValueError('mask provenance draw count differs from cooked region')
        local = {b['source'] for b in region['breakables']}
        bindings = []
        for (scene, source), (owner, fades) in sorted(owners.items()):
            if scene != region['scene_id'] or source in local:continue
            total_ticks = max(f['ticks_60hz'] for f in fades)
            for fade in fades:
                indices = [i for i,sid in enumerate(sources) if sid in fade['renderer_sources']]
                if indices:
                    bindings.append({'owner_source':source,'state_index':owner['state_index'],
                        'owner_fade_ticks':total_ticks,'fade':dict(fade,draw_indices=indices)})
        region['remote_mask_bindings'] = bindings
    postpack_remote_art(report, draw_sources)
    report['mask_binding_policy'] = {
        'source_owners':len(owners),
        'remote_bindings':sum(len(r['remote_mask_bindings']) for r in report['regions']),
        'scope':'Authored Breakable HIT fades follow renderer residency; source hit shapes and collider ownership remain local',
    }


def postpack_remote_art(report, draw_sources=None):
    """Bind grass and breakable art and collision wherever a view draws or holds it.

    A region lists the grass and breakables inside its activation window (plus a
    margin), but draws every sprite inside the camera's reach and keeps every
    collider inside its collision window. State is one scene-wide bit per object, so
    an object listed only by the neighbouring region was bound to the draws of
    that region alone: in this one its authored art (an uncut patch, an intact
    pole) showed through and its collider stayed solid after the break. A remote
    binding carries the draw and edge indices of one such object for this
    region and nothing else (no hit shape), the way `remote_mask_bindings` does
    for a breakable's mask fades. The bank cooks it as KIND_REMOTE_ART.
    """
    owners = {}
    for region in report['regions']:
        scene = region['scene_id']
        for record in region.get('grass', []):
            prefix = record['source'].rsplit(':', 1)[0]
            value = {'kind': 'grass', 'owner_source': record['source'], 'state_index': record['state_index'],
                     'off_sources': [f"{prefix}:{record['off']}"], 'on_sources': [f"{prefix}:{record['on']}"] if record['on'] != record['off'] else [],
                     'collider_sources': []}
            key = (scene, 'grass', record['source'])
            if owners.setdefault(key, value) != value:
                raise ValueError('inconsistent grass owner metadata')
        for record in region.get('breakables', []):
            value = {'kind': 'breakable', 'owner_source': record['source'], 'state_index': record['state_index'],
                     'off_sources': list(record.get('off_renderer_sources', [])),
                     'on_sources': list(record.get('on_renderer_sources', [])),
                     'collider_sources': list(record.get('disabled_collider_sources', []))}
            key = (scene, 'breakable', record['source'])
            if owners.setdefault(key, value) != value:
                raise ValueError('inconsistent breakable owner metadata')
    for region in report['regions']:
        chunk = region['chunk_id']
        if draw_sources is None:
            path = ROOT / f'data/regions/region-{chunk:03}/scene.json'
            sources = [d['source'] for d in json.loads(path.read_text())['draws']]
        else:
            sources = draw_sources[chunk]
        edge_sources = [e if isinstance(e, str) else e.get('source') for e in region.get('edge_sources', [])]
        local = ({b['source'] for b in region.get('breakables', [])}
                 | {g['source'] for g in region.get('grass', [])}
                 | {b['source'] for b in region.get('secrets', [])})
        bindings = []
        for (scene, kind, source), owner in sorted(owners.items()):
            if scene != region['scene_id'] or source in local:continue
            off = [i for i, sid in enumerate(sources) if sid in owner['off_sources']]
            on = [i for i, sid in enumerate(sources) if sid in owner['on_sources']]
            edges = [i for i, sid in enumerate(edge_sources) if sid in owner['collider_sources']]
            if off or on or edges:
                bindings.append({'kind': kind, 'owner_source': source, 'state_index': owner['state_index'],
                                 'off_draws': off, 'on_draws': on, 'edge_indices': edges})
        # Switches and the gates they open (host/world_links.py): the lever objects
        # this view lists and the bindings of every gate or observer it draws or holds.
        levers, link_bindings = world_links.bindings_for(report, region, sources, edge_sources)
        region['levers'] = levers
        region['remote_art_bindings'] = bindings + link_bindings
    report['remote_art_policy'] = {
        'bindings': sum(len(r['remote_art_bindings']) for r in report['regions']),
        'scope': 'Grass and Breakable art and colliders follow the scene-wide state bit into every view that draws or holds them',
    }


def locate_region(regions, scene_id, xy):
    """Catalogue slot (chunk_id - 1) of the region of `scene_id` containing `xy`, in cooked order."""
    for region in regions:
        b = region.get('activation_bounds')
        if b and region.get('scene_id') == scene_id and b[0] <= xy[0] <= b[2] and b[1] <= xy[1] <= b[3]:
            return region['chunk_id'] - 1
    return None


_ENTRY_TERRAIN = {}
_HERO_ELEVATION = []


def hero_ground_elevation():
    """`FindGroundPoint`'s lift: the Knight collider's half height less its offset, plus 0.01.

    HeroController.FindGroundPointY returns `hit.point.y + col2d.bounds.extents.y -
    col2d.offset.y + 0.01`, the Knight's origin height when his feet stand on the hit.
    """
    if not _HERO_ELEVATION:
        from source import Source
        source = Source()
        resource = source.file('resources.assets')
        hero = next(o for o in resource.objects.values()
                    if o.type.name == 'MonoBehaviour' and source.typename(o) == 'HeroController')
        game_object = source.ref(resource, source.read(hero)['m_GameObject'])
        body = next(source.read(o) for o in (source.ref(resource, c['component']) for c in source.read(game_object)['m_Component'])
                    if o.type.name == 'BoxCollider2D')
        _HERO_ELEVATION.append(body['m_Size']['y'] / 2 - body['m_Offset']['y'] + 0.01)
    return _HERO_ELEVATION[0]


ENTRY_TERRAIN_MEMO_FORMAT = b'HKET2'


def _entry_terrain_key(source, scene_file):
    """What one scene's terrain is computed from besides checkout code and files (the entry's
    receipt): the scene file, the retail install's stamp, the locked packages, the Python version
    and the HK_/PSOXIDE_ environment. Not in it: PATH, PYTHONHASHSEED and the venv's contents
    beyond host/requirements.lock."""
    import hashlib
    from cook_receipt import ROOT as checkout, memo_environment
    from scene import _retail_stamp
    digest = hashlib.sha256(ENTRY_TERRAIN_MEMO_FORMAT)
    digest.update(json.dumps([scene_file, sys.version]).encode())
    digest.update(_retail_stamp(source.directory).encode())
    digest.update((checkout / 'host/requirements.lock').read_bytes())
    digest.update(json.dumps(memo_environment()).encode())
    return digest.hexdigest()


def _entry_terrain_alone(scene_file):
    """entry_terrain_cooked in a receipt worker."""
    from source import Source
    return entry_terrain_cooked(Source(), scene_file)


def entry_terrain_prefetch(scene_files):
    """Load the terrain of `scene_files` for entry_terrain: from the cook memo (entry-terrain/
    under host/quantize.py memo_root) when the scene's key (_entry_terrain_key) and every module
    and file its computation read are unchanged (a receipt, host/cook_receipt.py), the others
    computed in fresh worker processes, which record that receipt. Reading the 59 scenes was about
    20 s of both the region cook's world.generate and the prepass. An entry that does not load
    or check is a miss; a worker that fails leaves its scene to entry_terrain, unrecorded.
    HK_COOK_MEMO=off does nothing here; HK_COOK_MEMO_VERIFY=1 recomputes every hit and fails on a
    difference."""
    import os, pickle, time
    from quantize import memo_root
    root = memo_root()
    if root is None:
        return
    import cook_receipt
    from source import Source
    started = time.monotonic()
    root = root / 'entry-terrain'
    verify = os.environ.get('HK_COOK_MEMO_VERIFY') == '1'
    source = Source()
    deps = cook_receipt.Deps()
    files = sorted(set(scene_files) - set(_ENTRY_TERRAIN))
    keys, hits = {}, {}
    for scene_file in files:
        keys[scene_file] = key = _entry_terrain_key(source, scene_file)
        try:
            entry = pickle.loads(cook_receipt.unseal((root / key[:2] / key).read_bytes()))
            if entry['format'] == ENTRY_TERRAIN_MEMO_FORMAT and deps.hold(entry['deps']):
                hits[scene_file] = entry
        except Exception:
            pass
    run = [f for f in files if verify or f not in hits]
    receipts = cook_receipt.run({f: ('world:_entry_terrain_alone', (f,)) for f in run})
    unrecorded = []
    for scene_file in files:
        receipt = receipts.get(scene_file)
        if scene_file in hits:
            if isinstance(receipt, BaseException):
                raise receipt
            if receipt is not None and receipt['result'] != hits[scene_file]['edges']:
                raise ValueError(f'entry terrain memo entry {keys[scene_file]} ({scene_file}) differs from a fresh read')
            _ENTRY_TERRAIN[scene_file] = hits[scene_file]['edges']
            continue
        if isinstance(receipt, BaseException):
            unrecorded.append(f'{scene_file} ({type(receipt).__name__})')
            continue
        _ENTRY_TERRAIN[scene_file] = receipt['result']
        if receipt['unclean'] or receipt['written']:
            unrecorded.append(f'{scene_file} ({receipt["unclean"] or "wrote files"})')
            continue
        payload = pickle.dumps({'format': ENTRY_TERRAIN_MEMO_FORMAT, 'edges': receipt['result'], 'deps': receipt['deps']}, protocol=5)
        path = root / keys[scene_file][:2] / keys[scene_file]
        path.parent.mkdir(parents=True, exist_ok=True)
        temp = path.with_name(f'{path.name}.{os.getpid()}.tmp')
        temp.write_bytes(cook_receipt.seal(payload)); temp.replace(path)
    misses = sum(f not in hits for f in files)
    print(f'Entry terrain: {len(hits)} from the memo, {misses} computed'
          f'{f" ({len(hits)} hits recomputed and verified)" if verify and hits else ""} in {time.monotonic() - started:.1f}s'
          f'{"; not recorded: " + ", ".join(unrecorded) if unrecorded else ""}', flush=True)


def entry_terrain_targets(report):
    """The scene files resolve_gates will ask entry_terrain for: the targets of enabled gates with
    trigger bounds whose entry point is one left, right or door gate with a position. Only what
    is loaded ahead depends on this; a file it misses is read when asked."""
    by_name = {scene['scene_name']: scene for scene in report['scenes']}
    files = set()
    for scene in report['scenes']:
        for gate in scene['gates']:
            target = by_name.get(gate['target_scene'])
            if not gate['enabled'] or 'trigger_bounds' not in gate or target is None:
                continue
            matches = [g for g in target['gates'] if g['name'] == gate['entry_point']]
            if len(matches) == 1 and matches[0]['name'].startswith(('left', 'right', 'door')) and 'position' in matches[0]:
                files.add(target['file'])
    return files


def entry_terrain(scene_file):
    """The solid terrain edges (layer 8, enabled, not a trigger) of one source scene, as world
    segments: as entry_terrain_prefetch loaded them, else read here."""
    if scene_file not in _ENTRY_TERRAIN:
        from source import Source
        _ENTRY_TERRAIN[scene_file] = entry_terrain_cooked(Source(), scene_file)
    return _ENTRY_TERRAIN[scene_file]


def entry_terrain_cooked(source, scene_file):
    """entry_terrain without the memo."""
    from scene import Scene
    sc = Scene(source, scene_file)
    edges = []
    for kind, tree in sc.objects.values():
        if kind not in ('BoxCollider2D', 'PolygonCollider2D', 'EdgeCollider2D'):
            continue
        gid = tree['m_GameObject']['m_PathID']
        if not tree['m_Enabled'] or tree['m_IsTrigger'] or not sc.active(gid) or sc.gos[gid]['m_Layer'] != 8:
            continue
        offset = tree['m_Offset']
        if kind == 'BoxCollider2D':
            x, y = tree['m_Size']['x'] / 2, tree['m_Size']['y'] / 2
            paths = [[{'x': u, 'y': v} for u, v in [(-x, -y), (x, -y), (x, y), (-x, y), (-x, -y)]]]
        elif kind == 'EdgeCollider2D':
            paths = [tree['m_Points']]
        else:
            paths = [path + path[:1] for path in tree['m_Points']['m_Paths']]
        for path in paths:
            points = [sc.point(gid, p['x'] + offset['x'], p['y'] + offset['y']) for p in path]
            edges.extend(zip(points, points[1:]))
    return edges


FIND_GROUND_POINT_DISTANCE = 10
# HeroController.FIND_GROUND_POINT_DISTANCE_EXT, the ray HazardRespawn stands him on the ground with.
FIND_GROUND_POINT_DISTANCE_EXT = 50


def entry_ground_y(scene_file, x, y, distance=None):
    """The Knight's origin height after `HeroController.EnterScene` places him at a left or right gate.

    The source calls `FindGroundPointY(rayX, gate.y, false)`: a raycast straight down
    `FIND_GROUND_POINT_DISTANCE` (10) units from the gate's own height onto layer 8, and
    discards `entryOffset.y`. The ray's x is the spawn x this module already computes.
    None when the ray hits nothing, where the source logs an error.
    """
    hits = []
    for a, b in entry_terrain(scene_file):
        if a[0] == b[0] or not min(a[0], b[0]) <= x <= max(a[0], b[0]):
            continue
        ground = a[1] + (x - a[0]) * (b[1] - a[1]) / (b[0] - a[0])
        if 0 <= y - ground <= (distance or FIND_GROUND_POINT_DISTANCE):
            hits.append(ground)
    return max(hits) + hero_ground_elevation() if hits else None


# The PlayerData fields a gate may need (host/regions.py RUNTIME_GATES), in the order the guest numbers them: a gate's
# need is its index here plus one, 0 for none, in the top four bits of its bank object's state word, and
# game/src/world.rs binds each name to its player_data field (`GATE_NEEDS` in data/regions.rs).
GATE_NEEDS = ('slyRescued', 'openedMapperShop', 'openedTownBuilding', 'jijiDoorUnlocked', 'menderState')
# Set in a resolved gate's side when its destination is a door (game/src/world.rs `Gate::enters_door`).
DOOR_ENTRY = 8
# The PlayerData bools a `Switch Control` sets as it is hit (`Player Data?`, with its `SetPlayerData` on) that the port
# keeps and reads elsewhere: Room_Town_Stag_Station's Gate Switch sets openedTownBuilding, which Dirtmouth's
# door_station needs (GATE_NEEDS). host/world_links.py records each switch's bool; game/src/world.rs `hit_object` sets
# it when the switch takes the hit.
SWITCH_FIELDS = ('openedTownBuilding',)


def gate_need(gate):
    """A gate's need number: 0, or one plus the index of the field it needs in GATE_NEEDS."""
    field = gate.get('needs')
    if field is None:
        return 0
    if field not in GATE_NEEDS:
        raise ValueError(f'gate {gate["source"]} needs {field}, which GATE_NEEDS does not number')
    return GATE_NEEDS.index(field) + 1


def resolve_gates(report, regions, scene):
    """Admitted TransitionPoints of one scene, resolved against the whole world.

    A gate names its destination by scene name and entry point, and its spawn
    lands in some region of that other scene, so this cannot be done inside the
    per-scene bank encoder. `generate` runs it once per scene and hangs the
    result on the scene, the way it already hands the encoder `statics`. The
    actor spec index went the other way: the encoder derives it from the same
    `scene_actor_bank` pass this module links, rather than reading back a
    number the report happened to be carrying.

    A gate that does not resolve is not silently gone: it is listed with its reason in
    `scene['dropped_gates']` (`census_line` prints the totals), because a door to a room the
    disc does not hold looks exactly like a door that was never there, and the way to Hornet
    went missing behind two of them.
    """
    by_name = {other['scene_name']: other for other in report['scenes']}
    integer(scene['scene_id'], SCENES, 'gate scene')
    resolved = []
    dropped = scene['dropped_gates'] = []

    def drop(gate, reason):
        dropped.append({'source': gate['source'], 'name': gate['name'], 'target_scene': gate['target_scene'],
                        'entry_point': gate['entry_point'], 'reason': reason})
    for gate in scene['gates']:
        # A door's `Door Control` FSM departs by its own BeginSceneTransition and never reads the
        # TransitionPoint's enabled flag: Dirtmouth's door_mapper ships with the component disabled
        # and its FSM still sends the Knight to Room_mapper left1 (level7 Door Control, `Change Scene`).
        if not gate['enabled'] and not gate.get('door_control'):
            drop(gate, 'disabled')
            continue
        if 'trigger_bounds' not in gate:
            drop(gate, 'no trigger bounds')
            continue
        if gate['target_scene'] not in by_name:
            drop(gate, 'target scene not admitted')
            continue
        target = by_name[gate['target_scene']]
        matches = [g for g in target['gates'] if g['name'] == gate['entry_point']]
        if len(matches) != 1:
            drop(gate, f'entry point {gate["entry_point"]!r} matches {len(matches)} gates of the target')
            continue
        destination = matches[0]
        xy = list(destination['position'][:2]); offset = destination.get('entry_offset', {})
        xy[0] += offset.get('x', 0); xy[1] += offset.get('y', 0)
        # HeroController.<EnterScene>d__487 (GatePosition left 2, right 1): the Knight is set down one
        # unit OUTSIDE the gate (`gate.x + entryOffset.x - 1` for a left gate, `+ 1` for a right one), on
        # the ground found by a ray two units further in (`FindGroundPointY(x + 2, gate.y)`, mirrored),
        # then walks in at RUN_SPEED for 0.33 s + 1 / RUN_SPEED (great_door ENTRY, 28 ticks, 3.87 units),
        # so he stops 2.87 units inside the gate. The cook used to set him one unit inside, so every side
        # entry ended 2 units too far in (Fungus1_03 right1 and Fungus1_13 right1 walked him off the
        # entry ledge, Fungus1_12 left1 into the hazard past its entry floor).
        ray_x = xy[0]
        if destination['name'].startswith('left'):
            xy[0] -= 1
            ray_x = xy[0] + 2
        elif destination['name'].startswith('right'):
            xy[0] += 1
            ray_x = xy[0] - 2
        elif destination['name'].startswith('door'):
            # GatePosition.door: `SetPosition2D(FindGroundPoint(enterGate.transform.position))`, the
            # gate's own x, no entryOffset (the IL of HeroController.<EnterScene>d__487, state after the
            # 'Idle' clip, then 'Exit Door To Idle').
            xy = list(destination['position'][:2])
            ray_x = xy[0]
        # HeroController.EnterScene stands a Knight entering by a left or right gate on
        # the ground below the gate (FindGroundPointY from the gate's height, entryOffset.y
        # unused), not at the gate's own height: the walk-in keeps him at this height, so
        # a gate set above the floor floated him in over it. The views are searched at the
        # ray's x, inside the room, where the walk-in brings him.
        target_region = locate_region(regions, target['scene_id'], [ray_x, xy[1]])
        if destination['name'].startswith(('left', 'right', 'door')) and 'position' in destination:
            ground = entry_ground_y(target['file'], ray_x, destination['position'][1])
            if ground is None:
                # The source logs 'Could not find ground point' and leaves the Knight where he was: a
                # spawn the Knight is not standing on is a place he can be sealed into (the Ancestral
                # Mound's exit put him 0.73 inside Crossroads_06's top platform and he fell into a pocket).
                raise ValueError(f'gate {gate["source"]} -> {destination["name"]} of {gate["target_scene"]}: '
                                 f'no ground within {FIND_GROUND_POINT_DISTANCE} units under {ray_x:.2f}, {destination["position"][1]:.2f}')
            if ground is not None:
                grounded = [xy[0], ground]
                # The region search follows the grounded spawn; the authored point still
                # finds one where a view's bounds stop between the two heights.
                target_region = locate_region(regions, target['scene_id'], [ray_x, ground])
                if target_region is None:
                    target_region = locate_region(regions, target['scene_id'], [ray_x, xy[1]])
                xy = grounded
        if target_region is None:
            drop(gate, 'no view of the target holds the spawn')
            continue
        # Source HeroController top entries (the Dirtmouth well is the verified
        # case) start the drop at -12 units per second; other sides keep rest.
        entry_vy = -12 * 65536 if destination['name'].startswith('top') else 0
        if destination['name'].startswith('bot'):
            # A bottom entry has no starting speed to carry, so the word holds
            # what the guest needs for it instead (world::Gate::bottom_entry):
            # the destination gate's hazard respawn marker as an offset from the
            # spawn in 1/64 units (14 bits each, y low), and its alwaysEnter
            # facing in bits 28-29 (1 left, 2 right).
            entry_vy = bottom_entry_word(gate, destination, xy)
        elif destination['name'].startswith(('left', 'right')):
            # HeroController.FinishedEnteringScene sets the hazard respawn to the entry gate's
            # respawnMarker, and HazardRespawn stands him on the ground under it (FindGroundPoint).
            # The spawn itself is outside the room now, so the guest's first hazard respawn point
            # must come from here: the same packed offset as a bottom entry's, without facing.
            marker = destination.get('respawn_marker')
            if marker is None:
                marker = [ray_x, xy[1]]
            # HazardRespawn's FindGroundPoint(location, true) casts FIND_GROUND_POINT_DISTANCE_EXT (50 units).
            ground = entry_ground_y(target['file'], marker[0], marker[1], FIND_GROUND_POINT_DISTANCE_EXT)
            # The source finds no ground under Crossroads_01 right1's marker (past the floor's end) and
            # logs an error; there the respawn is where the ground ray stood him, beside the gate.
            point = [marker[0], ground] if ground is not None else [ray_x, xy[1]]
            entry_vy = bottom_entry_word(gate, {'respawn_marker': point}, xy)
        # TransitionPoint.TryDoTransition: side gates need the Knight facing
        # into them, a recoiling Knight is pushed back out instead, and the
        # collider of a delayed top gate turns on `collider_delay` seconds
        # after the scene starts. Source GatePosition: right 1, left 2.
        side = {'left': 1, 'right': 2, 'top': 3, 'bot': 4}.get(''.join(c for c in gate['name'].split(' ')[0] if c.isalpha()), 0)
        # A door is 5, and the guest enters it on UP with the hero body
        # rather than by walking a point through it, because that is what
        # its `Door Control` FSM does. Its collider is a strip of floor
        # about a quarter of a unit tall, so a point test taken at the
        # Knight's own origin passes over it and never enters.
        if gate.get('door_control') and side == 0:
            side = 5
        # Entering at a door is GatePosition.door: the Knight appears at the door and plays 'Exit Door To Idle', with
        # no walk-in (the IL of HeroController.<EnterScene>d__487, as the spawn rule above). A left or right exit can
        # lead to one (Room_Charm_Shop left1 into Crossroads_04's door_charmshop), so the guest is told apart from the
        # source side: bit 3 of the side nibble (game/src/world.rs `Gate::enters_door`).
        if destination['name'].startswith('door'):
            side |= DOOR_ENTRY
        elif side == 5 and gate['door_control'].get('ascent'):
            # Door Control "Ascend" at the well takes a door input but
            # arrives with the marker and forced facing of a bottom entry.
            if (gate['source'], target['scene_name'], destination['name']) != ('level37:5309', 'Town', 'bot1'):
                raise ValueError(f'gate {gate["source"]}: unrecognized well ascent')
            side = 6
        elif side == 5 and not destination['name'].startswith('left'):
            # Door Control exits use UP, not a lateral source trigger. The guest
            # infers a rightward walk for their non-door arrivals. Do not admit
            # another destination kind until the arrival direction is encoded.
            raise ValueError(f'gate {gate["source"]}: Door Control into {destination["name"]}, expected left or door entry')
        elif side in (1, 2) and not destination['name'].startswith(('left', 'right')):
            # The guest reads a side gate's entry word as the respawn marker (frame.rs take_gate).
            raise ValueError(f'gate {gate["source"]}: a side gate into {destination["name"]}, not a side or door entry')
        delay = gate.get('collider_delay', 0.)
        if not gate.get('collider_initially_enabled', True) and delay <= 0:
            raise ValueError('gate collider starts disabled without a Delay Collider FSM: ' + gate['source'])
        delay_ticks = integer(round(delay * 60), 65536, 'gate collider delay')
        resolved.append({'source': gate['source'], 'target_scene': target['scene_id'],
                         'target_region': target_region, 'bounds': gate['trigger_bounds'],
                         'spawn': xy, 'entry_vy': entry_vy, 'side': side, 'delay_ticks': delay_ticks,
                         'need': gate_need(gate)})
    return resolved


def bottom_entry_word(gate, destination, spawn):
    """The packed bottom-entry word of a gate whose destination is a bottom gate."""
    marker = destination.get('respawn_marker')
    if marker is None:
        raise ValueError(f'gate {gate["source"]} -> {destination["name"]}: a bottom gate without a respawn marker')
    word = 0
    for shift, delta in ((0, marker[0] - spawn[0]), (14, marker[1] - spawn[1])):
        q = round(delta * 64)
        if not -8192 <= q < 8192:
            raise ValueError(f'gate {gate["source"]}: respawn marker offset {delta:.2f} out of range')
        word |= (q & 0x3FFF) << shift
    word |= {'left': 1, 'right': 2, None: 0}[destination.get('always_enter')] << 28
    return word


def census_line(scenes):
    """One line on every door the cook dropped, by reason, with the unadmitted rooms behind them."""
    from collections import Counter
    reasons = Counter(d['reason'].split(' (')[0] for scene in scenes for d in scene['dropped_gates'])
    behind = sorted({d['target_scene'] for scene in scenes for d in scene['dropped_gates']
                     if d['reason'] == 'target scene not admitted'})
    kept = sum(len(scene['resolved_gates']) for scene in scenes)
    return (f'Gates: {kept} resolved, {sum(reasons.values())} dropped ({dict(reasons)}); '
            f'unadmitted targets: {", ".join(behind) or "none"}')


def door_clip_views(regions, scenes):
    """The guest plays a door's Knight clips (host/benches.py DOOR_CLIPS) at DOOR_CLIP_BASE in the view he leaves
    a door gate from and in the view a door entry puts him in; refuse a catalogue where either view was cooked
    without them, since that index would then be another clip."""
    for scene in scenes:
        for gate in scene.get('resolved_gates', []):
            if gate['side'] & 7 in (5, 6):
                b = gate['bounds']
                for region in regions:
                    a = region.get('activation_bounds')
                    if region.get('scene_id') == scene['scene_id'] and a and a[0] <= b[2] and b[0] <= a[2] and a[1] <= b[3] and b[1] <= a[3] and not region.get('doors'):
                        raise ValueError(f'door gate {gate["source"]}: view {region["chunk_id"]} meets it without the door clips')
            if gate['side'] & DOOR_ENTRY and not regions[gate['target_region']].get('doors'):
                raise ValueError(f'gate {gate["source"]}: enters a door in view {gate["target_region"] + 1}, cooked without the door clips')


def generate(report, out_path=None):
    """Write the guest region metadata. `out_path` diverts it for a dry run,
    so a catalogue change can be checked without touching the shared table."""
    regions = report['regions']
    if [r['chunk_id'] for r in regions] != list(range(1, len(regions) + 1)):
        raise ValueError('region chunks must be contiguous and start at one')
    if len(regions) > MAX_REGIONS:
        raise ValueError(f'region count exceeds the {MAX_REGIONS}-slot gate destination field')
    floors = flat_floor_catalog(report, root=ROOT)
    # The guest sizes its per-scene persistent state tables from the catalog.
    out = [f'pub const SCENES: usize = {SCENES};\n', rust_catalog(floors),
           'pub const GATE_NEEDS: [&str; %d] = [%s];' % (len(GATE_NEEDS), ', '.join(f'"{f}"' for f in GATE_NEEDS))]
    # (scene * 128 + the switch's state index, the bool it sets), sorted: a switch's bit and its PlayerData.
    switch_fields = sorted((link['scene_id'] * 128 + link['state_index'], link['sets_playerdata'])
                           for link in report.get('links', []) if link.get('sets_playerdata') in SWITCH_FIELDS)
    out.append('pub static SWITCH_FIELDS: &[(u32, &str)] = &[%s];'
               % ', '.join(f'({state}, "{field}")' for state, field in switch_fields))
    # Reveal-mask controllers are not linked: each scene's ride in its own
    # metadata bank, where the trigger polygon the guest tests against is one
    # of the bank's own polygons. Only the per-scene pool bound is checked
    # here; tools/world_metadata.py owns the rest of the contract now.
    reveal_scenes=report.get('reveal_mask_scenes',{})
    for scene in range(SCENES):
        records=reveal_scenes.get(str(scene),{}).get('controllers',[])
        if len(records)>16:raise ValueError('reveal scene pool exceeds16')
        for record in records:
            # A driven controller has no trigger of its own; the rest may have several.
            for polygon in record.get('triggers') or []:
                if not 3<=len(polygon)<=16 or any(len(point)!=2 for point in polygon):raise ValueError('reveal polygon bound')
    from particles import generated_style,generated_emitter
    particle_scenes={};particle_banks={}
    for region in regions:
        data=region.get('particle_effects')
        if not data:continue
        scene=region['scene_id']
        identity=(repr(data['styles']),repr(data['emitters']),repr(data['death_offset']))
        if scene not in particle_scenes:
            particle_scenes[scene]=identity
            out.append(f'static PARTICLE_STYLES_{scene}: &[particles::Style] = &['+','.join(generated_style(v)for v in data['styles'])+'];')
            out.append(f'static PARTICLE_EMITTERS_{scene}: &[particles::EmitterSpec] = &['+','.join(generated_emitter(v)for v in data['emitters'])+'];')
        elif particle_scenes[scene]!=identity:raise ValueError('particle scene identity changes across residency')
        frames=data['frames']
        if len(frames)!=2 or list(map(len,frames))!=[3,9]or any(len(v)!=4 or any(not 0<=f<2048 for f in v)for group in frames for v in group):raise ValueError('particle frame bank shape')
        key=(scene,repr(frames))
        if key not in particle_banks:
            name=f'PARTICLE_BANK_{len(particle_banks)}';particle_banks[key]=name
            arrays=['&['+','.join('['+','.join(map(str,v))+']'for v in group)+']'for group in frames]
            out.append(f'static {name}: particles::Bank = particles::Bank '+'{frames:['+','.join(arrays)+f'],styles:PARTICLE_STYLES_{scene},death_offset:'+str(data['death_offset'])+'};')
    if len(particle_banks)>8:raise ValueError('particle metadata variant budget')
    # One static per distinct actor *type* per scene. Where a placement stands
    # and how it was authored is not in here: that rides in the scene's own
    # metadata bank, which already carries an object per placement, and
    # tools/world_metadata.py stamps the index into this list from the same
    # `scene_actor_bank` pass rather than from anything recorded here.
    state_bytes = 0
    for scene in range(SCENES):
        specs, placed = scene_actor_bank([r for r in regions if r['scene_id'] == scene])
        out.append(f'static SCENE_ACTORS_{scene}: &[hk_sim::ActorSpec] = &[' + ','.join(specs) + '];')
        state_bytes = max(state_bytes, sum((p.get('state_bytes', 0) + 3) // 4 * 4 for _, p in placed.values()))
    # (After the SCENE_ACTORS table: the spec cut takes everything from SCENE_ACTORS_0 through that table.)
    # The widest room's tree memory: the size of the `art_fsm_state` package (host/code_modules.py).
    out.append('pub static SCENE_ACTORS: &[&[hk_sim::ActorSpec]] = &[' + ','.join(f'SCENE_ACTORS_{scene}' for scene in range(SCENES)) + '];')
    out.append(f'pub const FSM_STATE_BYTES: usize = {state_bytes};')
    # Per-scene statics the runtime Region value borrows, and small variant
    # catalogues the bank's KIND_REGION_STATICS object indexes per region.
    scene_emitters = {}
    for region in regions:
        if region.get('particle_effects'):
            scene_emitters[region['scene_id']] = f'PARTICLE_EMITTERS_{region["scene_id"]}'
    out.append('pub static SCENE_EMITTERS: &[&[particles::EmitterSpec]] = &[' + ','.join(scene_emitters.get(scene, '&[]') for scene in range(SCENES)) + '];')
    out.append('pub static PARTICLE_BANKS: &[particles::Bank] = &[' + ','.join(particle_banks.values()) + '];')
    bank_index = {name: i for i, name in enumerate(particle_banks.values())}
    impact_catalog = []
    for region in regions:
        scene = integer(region['scene_id'], SCENES, 'scene index')
        impact = region.get('grass_impact')
        impact_spec = None if not impact else 'crate::impact::Spec {clips:[' + ','.join(str(integer(i, 128, 'impact clip')) for i in impact['clips']) + '],ticks:' + str(integer(impact['ticks'], 65536, 'impact duration')) + '}'
        if impact_spec is not None and impact_spec not in impact_catalog:
            impact_catalog.append(impact_spec)
        particle_data = region.get('particle_effects')
        region['statics'] = {
            'particle_bank': -1 if not particle_data else bank_index[particle_banks[(scene, repr(particle_data['frames']))]],
            'grass_impact': -1 if impact_spec is None else impact_catalog.index(impact_spec)}
    if len(impact_catalog) > 32:
        raise ValueError('grass impact metadata variant budget')
    out.append('pub static IMPACT_CATALOG: &[crate::impact::Spec] = &[' + ','.join(impact_catalog) + '];')
    # Each scene's camera tilemap size in tiles, which are units (GameManager.RefreshTilemapInfo):
    # the guest's camera clamps its centre to 14.6 .. width - 14.6 and 8.3 ..
    # height - 8.3, as CameraController does (host/regions.py postpack_camera).
    by_id={scene['scene_id']:scene for scene in report['scenes']}
    sizes=[]
    for scene in range(SCENES):
        tilemap=by_id[scene].get('camera_tilemap')
        if not tilemap:raise ValueError('scene without a cooked camera tilemap: '+str(scene))
        sizes.append(f"[{integer(tilemap['width'],512,'tilemap width')},{integer(tilemap['height'],512,'tilemap height')}]")
    out.append('pub static SCENE_CAMERA: &[[u16; 2]] = &[' + ','.join(sizes) + '];')
    # Scene owner per catalogue slot: the only per-view table left in the guest.
    out.append('pub static REGION_SCENES: &[u8] = &[' + ','.join(str(integer(r['scene_id'], min(SCENES, 256), 'scene index')) for r in regions) + '];')
    # Gates ride in each scene's metadata bank rather than a linked table; the
    # resolution is attached to the scene here because it needs every scene and
    # every region at once, which the per-scene encoder never sees.
    entry_terrain_prefetch(entry_terrain_targets(report))
    for scene in report['scenes']:
        scene['resolved_gates'] = resolve_gates(report, regions, scene)
    door_clip_views(regions, report['scenes'])
    print(census_line(report['scenes']))
    result = '\n'.join(out) + '\n'
    Path(out_path or ROOT/'data/regions.rs').write_text(result)
    return result


if __name__ == '__main__':
    report = json.loads((ROOT/'data/regions.json').read_text())
    text = generate(report)
    print(f'Generated {len(report["regions"])} regions, {len(text)} bytes of guest source metadata')
