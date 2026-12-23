"""Cuttable scenery that is no `GrassCut`: Dirtmouth's grass and Greenpath's hanging vines.

`TownGrass.OnTriggerEnter2D` (Town only: 27 tufts with a collider, 32 without) runs `GrassCut.ShouldCut` and deactivates the
tuft. `GrassSpriteBehaviour.OnTriggerEnter2D` (the `fung_vine_cut` vines) runs the same test and
plays `Dead`, and `Start` drops the interaction of a vine further than 1.8 units from the gameplay
plane. Both are one-shot and local to the visit, as a `GrassCut` patch is, so they join a region's
grass records: the record's `on` renderer is its `off` renderer, which the guest reads as "nothing
appears". The six frames of `Dead` (0.3 s) and the sway of `Push` are not cooked.

A postpass over finished region packs: every one of these sprites is already a draw of its own.
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
KINDS = ('TownGrass', 'GrassSpriteBehaviour')
PLANE_Z, REACH_Z = .004, 1.8


def sources(sc):
    """The scene's cuttable sprites: component, renderer and world box, in object order."""
    result = []
    parts_of = {}
    for i, (kind, tree) in sc.objects.items():
        if kind in ('BoxCollider2D', 'SpriteRenderer') and tree['m_Enabled']:
            parts_of.setdefault((tree['m_GameObject']['m_PathID'], kind), []).append((i, tree))
    for sid, (kind, tree) in sc.objects.items():
        if kind not in KINDS or not tree['m_Enabled']:
            continue
        gid = tree['m_GameObject']['m_PathID']
        if not sc.active(gid):
            continue
        if kind == 'GrassSpriteBehaviour' and abs(sc.point(gid)[2] - PLANE_Z) > REACH_Z:
            continue
        boxes, sprites = (parts_of.get((gid, name), []) for name in ('BoxCollider2D', 'SpriteRenderer'))
        if not boxes:
            continue  # Dirtmouth's background tufts carry the component and nothing to touch.
        if len(boxes) != 1 or len(sprites) != 1 or not boxes[0][1]['m_IsTrigger']:
            raise ValueError(f'unsupported {kind} {sc.sid(sid)}')
        box = boxes[0][1]
        sx, sy, o = box['m_Size']['x'] / 2, box['m_Size']['y'] / 2, box['m_Offset']
        corners = [sc.point(gid, x + o['x'], y + o['y']) for x in (-sx, sx) for y in (-sy, sy)]
        xs, ys = [p[0] for p in corners], [p[1] for p in corners]
        result.append(dict(source=sc.sid(sid), renderer=sc.sid(sprites[0][0]),
                           box=[min(xs), min(ys), max(xs), max(ys)]))
    return result


def append(report, scenes, draw_sources=None):
    """Add them to every region whose grass window holds them; state ids follow the scene's own
    `GrassCut` ids. Returns how many objects were bound."""
    bound = 0
    for info in report['scenes']:
        sc = scenes[info['scene_id']]
        first = sum(kind == 'GrassCut' for kind, _ in sc.objects.values())
        found = sources(sc)
        info['grass_state_count'] = first + len(found)
        for region in (r for r in report['regions'] if r['scene_id'] == info['scene_id'] and found):
            chunk = region['chunk_id']
            if draw_sources is None:
                path = ROOT / f'data/regions/region-{chunk:03}/scene.json'
                draws = [d['source'] for d in json.loads(path.read_text())['draws']]
            else:
                draws = draw_sources[chunk]
            x0, y0, x1, y1 = region['grass_bounds']
            mine = {g['source'] for g in region['grass']}
            for state, item in enumerate(found, first):
                b = item['box']
                if item['source'] in mine or b[2] <= x0 or b[0] >= x1 or b[3] <= y0 or b[1] >= y1 or item['renderer'] not in draws:
                    continue
                draw = draws.index(item['renderer'])
                off = int(item['renderer'].rsplit(':', 1)[1])
                region['grass'].append(dict(source=item['source'], off=off, on=off,
                                            box=b, bounds=b, state_index=state, off_draw=draw, on_draw=draw))
        bound += len(found)
    return bound
