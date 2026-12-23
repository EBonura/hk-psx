"""RestBench placements: trigger box, seat position and the Knight's sit clips.

Source `Bench Control` FSM (Town RestBench, level7): the hero body inside the
bench trigger and UP pressed start the rest; Rest Burst heals, sets the
respawn marker (respawnType 1) and saves; jump/attack/left/right/up/down get
the Knight off through `Get Off`. Map, charm prompt, sleep and the tilting
benches are not cooked.
"""
BENCH_CLIPS = ('Sit', 'Sit Idle', 'Get Off', 'Sit Map Open', 'Sit Map Close', 'Map Update')


def bench_sources(sc, bounds):
    result = []
    for sid, (typ, tree) in sc.objects.items():
        if typ != 'RestBench':
            continue
        gid = tree['m_GameObject']['m_PathID']
        if not sc.active(gid):
            continue
        position = sc.point(gid)
        trigger = None
        for _, (kind, col) in sc.objects.items():
            if kind != 'BoxCollider2D' or col['m_GameObject']['m_PathID'] != gid or not col['m_IsTrigger']:
                continue
            off = col['m_Offset']; size = col['m_Size']
            points = [sc.point(gid, x + off['x'], y + off['y'])[:2] for x, y in
                      [(-size['x'] / 2, -size['y'] / 2), (size['x'] / 2, size['y'] / 2)]]
            trigger = [min(points[0][0], points[1][0]), min(points[0][1], points[1][1]),
                       max(points[0][0], points[1][0]), max(points[0][1], points[1][1])]
        if trigger is None:
            continue
        if not (trigger[0] <= bounds[2] and trigger[2] >= bounds[0] and trigger[1] <= bounds[3] and trigger[3] >= bounds[1]):
            continue
        fsms = [d['fsm']['name'] for _, (kind, d) in sc.objects.items() if kind == 'PlayMakerFSM' and d['m_GameObject']['m_PathID'] == gid]
        if 'Bench Control' not in fsms:
            continue
        result.append({'source': f'{sc.file.name.split("/")[-1]}:{sid}', 'name': sc.gos[gid]['m_Name'],
                       'position': [position[0], position[1]], 'bounds': trigger,
                       'limitations': ['Sit/Sit Idle/Get Off only: no map, charm prompt, sleep or bench tilt; respawn stands at the seat instead of waking on it']})
    return result


# A door's two Knight clips. Leaving: `Door Control` `Enter Anim?` plays `Exit`, then `Enter` unless the door's
# `Over Hero` is set (no admitted door sets it), and `Enter` fades out over 0.5 s. Arriving at a door gate:
# HeroController `<EnterScene>d__487` plays `Exit Door To Idle` and gives control back when it ends. The guest finds
# them at `DOOR_CLIP_BASE` (data/params.rs), straight after the Focus clips, in every view that holds a door.
DOOR_CLIPS = ('Enter', 'Exit Door To Idle')


def door_sources(sc, bounds):
    """The scene's door gates whose trigger box or position meets `bounds`: every TransitionPoint with a `Door
    Control` FSM (the Knight leaves by it) or named `door...` (he arrives at it, GatePosition.door). Inactive ones
    count too, because a door the scene opens later is still a gate (host/regions.py runtime_gate)."""
    controlled = {tree['m_GameObject']['m_PathID'] for typ, tree in sc.objects.values()
                  if typ == 'PlayMakerFSM' and tree['fsm']['name'] == 'Door Control'}
    result = []
    for sid, (typ, tree) in sc.objects.items():
        if typ != 'TransitionPoint':
            continue
        gid = tree['m_GameObject']['m_PathID']
        name = sc.gos.get(gid, {}).get('m_Name', '')
        if not name.startswith('door') and gid not in controlled:
            continue
        x, y = sc.point(gid)[:2]
        box = [x, y, x, y]
        for _, (kind, col) in sc.objects.items():
            if kind != 'BoxCollider2D' or col['m_GameObject']['m_PathID'] != gid:
                continue
            off = col['m_Offset']; size = col['m_Size']
            points = [sc.point(gid, px + off['x'], py + off['y'])[:2] for px, py in
                      [(-size['x'] / 2, -size['y'] / 2), (size['x'] / 2, size['y'] / 2)]]
            box = [min(box[0], points[0][0], points[1][0]), min(box[1], points[0][1], points[1][1]),
                   max(box[2], points[0][0], points[1][0]), max(box[3], points[0][1], points[1][1])]
        if box[0] <= bounds[2] and box[2] >= bounds[0] and box[1] <= bounds[3] and box[3] >= bounds[1]:
            result.append(f'{sc.file.name.split("/")[-1]}:{sid}')
    return result
