"""The Plant Turret's (Gulka's) shot: the `Spike Ball` its `Plant Turret` tree makes in `Fire` (CreateObject at `Shot Spawn`,
then FireAtTarget at the hero, speed 12, spread 0).

The tree itself runs on the compact tier from host/enemy_families.json (row `plant_turret`); this file reads and checks the
prefab the guest's shot pool stands in for, and cooks its sprite as a one-frame clip. Imported lazily by host/effects.py for a
family row that names it (`"shot": "plant_turret"`).

`Spike Ball` (sharedassets140.assets): a SpriteRenderer sprite, a 0.4 CircleCollider2D trigger, a Rigidbody2D with gravity
scale 0.05, DamageHero 1, and its `spike ball control` tree, which breaks it (Break: a sound, the Death Spore particles, three
Bit fragments, DestroySelf) on terrain (layer 8), on the hero's box or spell, or on layer 11, and sends it back along the
nail's direction at 22 when a nail strikes it (Nail Hit). The pool keeps the body, the damage and the break on terrain and on
the hero; the rest is in `LIMITATIONS`.
"""

PREFAB = 'Spike Ball'
RADIUS = 0.4
GRAVITY_SCALE = 0.05
DAMAGE = 1
LIMITATIONS = [
    'Spike Ball: the break (sound, Death Spore particles, three Bit fragments) is not presented; the ball is gone at once.',
    'Spike Ball: a nail strike does not send it back (spike ball control `Nail Hit`), and it never strikes an enemy.',
    'Spike Ball: the 0.1 s grow from half size (Init: SetScale 0.5, iTweenScaleTo) and its spin (AddTorque2d) are not drawn.',
]


def _components(source, obj):
    go = source.read(obj)
    parts = {}
    for ref in go['m_Component']:
        component = source.ref(obj.assets_file, ref['component'])
        parts.setdefault(source.typename(component), []).append((component, source.read(component)))
    return go, parts


def shot(source, sc, gid):
    """The checked `Spike Ball` of the turret placement `gid`: its sprite object and scale. A ValueError names what differs."""
    from actors import _component_records
    fsm = next((d['fsm'] for _, k, d in _component_records(sc, gid) if k == 'PlayMakerFSM' and d['fsm']['name'] == 'Plant Turret'),
               None)
    if fsm is None:
        raise ValueError('Plant Turret tree missing')
    fire = next((st for st in fsm['states'] if st['name'] == 'Fire'), None)
    if fire is None:
        raise ValueError('Plant Turret Fire state missing')
    refs = [p['value'] for p in fire['actionData']['fsmGameObjectParams'] if not p['useVariable'] and p['value']['m_PathID']]
    if len(refs) != 1:
        raise ValueError('Plant Turret Fire names no single shot prefab')
    obj = source.ref(sc.file, refs[0])
    go, parts = _components(source, obj)
    if go['m_Name'] != PREFAB:
        raise ValueError(f'unsupported Plant Turret shot prefab {go["m_Name"]}')
    (_, circle), = parts['CircleCollider2D']
    (_, body), = parts['Rigidbody2D']
    (_, damage), = parts['DamageHero']
    (_, renderer), = parts['SpriteRenderer']
    (_, transform), = parts['Transform']
    if not circle['m_IsTrigger'] or abs(circle['m_Radius'] - RADIUS) > 1e-6 or circle['m_Offset'] != {'x': 0., 'y': 0.}:
        raise ValueError('Spike Ball collider differs from the pool body')
    if abs(body['m_GravityScale'] - GRAVITY_SCALE) > 1e-6 or damage['damageDealt'] != DAMAGE:
        raise ValueError('Spike Ball gravity or damage differs from the pool body')
    if transform['m_LocalScale'] != {'x': 1., 'y': 1., 'z': 1.}:
        raise ValueError('Spike Ball prefab scale is not one')
    return {'source': source.sid(obj), 'sprite': source.ref(obj.assets_file, renderer['m_Sprite']), 'scale': 1.}


def append_shot_art(source, sc, actor, cooker):
    """Cook the placement's `Spike Ball` sprite as the clip after the family's bound clips (`shot_clip`)."""
    record = shot(source, sc, actor['game_object'])
    actor['shot_clip'] = cooker.sprite_clip(record['sprite'], record['scale'])
    actor.setdefault('limitations', []).extend(LIMITATIONS)
