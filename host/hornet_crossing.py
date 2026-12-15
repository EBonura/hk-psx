"""The Mecanim crossing before GP2. Both clips ride the scene actor bank."""
from hornet_encounter import _expect

FAST_SCENE = 'Fungus1_19'


def fast_art(source, sc, atlas, frames, clips):
    """Bake each layer's 60 Hz pose into ordinary room frames, with the box local
    to the sprite and the sprite's world position in a path beside it, one entry
    per frame of both clips in order. Room frames hold local boxes only (the
    room format bounds them), so the position cannot ride in the box. Only the
    changing sprite pictures cost texels. Returns the first clip and the path.
    """
    from cook import native_sprite, FOCAL, CAM_Z
    from scene_triggers import _clip_alpha, _sample
    from actors import _component_records
    import zlib

    def child(parent, name):
        ids = [sc.transforms[c['m_PathID']]['m_GameObject']['m_PathID']
               for c in sc.transforms[sc.go_transform[parent]]['m_Children']]
        g, = [g for g in ids if sc.gos[g]['m_Name'] == name]
        return g

    def component(gid, name):
        item, = [d for _, k, d in _component_records(sc, gid) if k == name]
        return item

    gate, = [g for g, obj in sc.gos.items() if obj['m_Name'] == 'Hornet_Activate']
    root = child(gate, 'Hornet_Fast_Encounter')
    animator = component(root, 'Animator')
    control = source.ref(sc.file, animator['m_Controller'])
    clip_ref, = source.read(control)['m_AnimationClips']
    obj = source.ref(control.assets_file, clip_ref)
    clip = source.read(obj)
    _expect(clip['m_Name'] == 'Hornet_Greenpath_Cutscene' and clip['m_SampleRate'] == 30,
            'changed Hornet crossing clip')
    binding = clip['m_ClipBindingConstant']
    paths = ['Grass Explode 1', 'Audio/Grass Rustle', 'Hornet', 'Dust Land Large', 'Thread',
             'Audio/Hornet Ground Land', 'Audio/Hornet Thread Throw', 'Audio/Hornet Thread Dash', 'Audio/Hornet Voice']
    expected = [('Hornet', 4, 1)] + [(p, 1, 2086281974) for p in paths] + [('Hornet', 212, 0), ('Thread', 212, 0)]
    _expect([(b['path'], b['typeID'], b['attribute']) for b in binding['genericBindings']] ==
            [(zlib.crc32(p.encode()), k, a) for p, k, a in expected], 'changed crossing bindings')
    segments = _clip_alpha(clip)
    # The last key at 30.2 seconds only disables a non-looping AudioSource.
    for index, ticks in enumerate(([2], [2, 1812], [6], [30], [62, 92], [30], [60], [86], [60]), 3):
        edges = [(round(k[0] * 60), int(k[4])) for k in segments[index] if k[0] > 0]
        _expect(edges == [(t, 1 - j) for j, t in enumerate(ticks)], f'crossing cue {paths[index-3]}')
    audio = child(root, 'Audio')
    for index, sid in [(4, 'sharedassets6.assets:139'), (8, 'sharedassets28.assets:9'),
                       (9, 'sharedassets133.assets:5'), (10, 'sharedassets34.assets:105'),
                       (11, 'sharedassets105.assets:12')]:
        src = component(child(audio, paths[index-3].split('/')[1]), 'AudioSource')
        _expect(src['m_PlayOnAwake'] and not src['Loop'] and source.sid(source.ref(sc.file, src['m_Resource'])) == sid,
                f'crossing sound {paths[index-3]}')
    _expect(round(segments[0][-1][0] * 60) == 150, 'crossing motion length')
    first = len(clips)
    path = []
    for name, curve, start, stop in [('Hornet', 12, 6, 151), ('Thread', 13, 62, 92)]:
        gid = child(root, name)
        renderer = component(gid, 'SpriteRenderer')
        _expect(not renderer['m_FlipX'] and not renderer['m_FlipY']
                and all(c == 1.0 for c in renderer['m_Color'].values()), 'crossing sprite tint or flip')
        matrix = sc.world(sc.go_transform[gid])
        sx, sy = matrix[0][0], matrix[1][1]
        _expect(sx > 0 and sy > 0 and abs(matrix[0][1]) + abs(matrix[1][0]) < 1e-5, 'crossing sprite rotation')
        images, boxes, poses = {}, {}, []
        for tick in range(start, stop):
            # Unity stores the key times as f32. Snap exact 60 Hz boundaries.
            t = tick / 60 + 1e-6
            index = round(_sample(segments[curve], t))
            sprite = source.ref(obj.assets_file, binding['pptrCurveMapping'][index])
            key = source.sid(sprite)
            if key not in images:
                image, (l, b, r, top) = native_sprite(sprite)
                boxes[key] = (sx*l, sy*b, sx*r, sy*top)
                images[key] = (image, (r-l)*sx*FOCAL/-CAM_Z, (top-b)*sy*FOCAL/-CAM_Z)
            if name == 'Hornet':
                x, y, _ = sc.point(root, *[_sample(segments[j], t) for j in range(3)])
            else:
                x, y = matrix[0][3], matrix[1][3]
            poses.append((key, list(boxes[key])))
            path.append((x, y))
        textures = dict(zip(images, atlas.add_frames_shared(list(images.values()))))
        clips.append(dict(name='Hornet_Fast_Encounter/' + name, start=len(frames), count=len(poses),
                          fps=60, wrap=2, loopStart=0))
        frames.extend(dict(texture=textures[key], box=box, sprite=key, event={}) for key, box in poses)
    return first, path
