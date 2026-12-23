"""Strict original Crawler/Runner corpse art, separate from particle emulation."""
from pathlib import Path
from breakables import _components

def corpse_source(source, scene, actor):
    """Admit only the verified Crawler, Zombie Runner, Climber or Buzzer corpse.

    Runner source evidence: .hkpsx/runner71/corpse-source.json. Its zero spawn
    offset, 0.2 bounce and Single/Once clips differ from the original Crawler
    contract; never broaden the Crawler validator to accept arbitrary variants.
    Crawler admission remains structural: source IDs may differ between bundles.
    The Buzzer corpse (.hkpsx/vengefly/CONTRACT.md) is a breaker without
    ObjectBounce: it leaves on landing.
    """
    kind=actor.get('movement_control',{}).get('kind')
    # A Gruz Mother reserve fly is the Gruzzer itself, `Corpse Fly` and all.
    if kind=='GruzzerReserve':kind='Gruzzer'
    if kind in ('Vengefly','Gruzzer','Mosquito'):return _breaker_corpse_source(source,scene,actor,kind)
    if kind=='Baldur':return _roller_corpse_source(source,scene,actor)
    if kind=='FatFly':return _fat_fly_corpse_source(source,scene,actor)
    if kind=='Aspid':return _aspid_corpse_source(source,scene,actor)
    if kind=='AcidFlyer':return _acid_flyer_corpse_source(source,scene,actor)
    if kind=='EggSac':return _egg_sac_corpse_source(source,scene,actor)
    if kind=='HuskGuard':return _guard_corpse_source(source,scene,actor)
    if kind=='MossKnight':return _moss_knight_corpse_source(source,scene,actor)
    if kind=='Blocker':return _guard_corpse_source(source,scene,actor)
    family=actor.get('movement_control',{}).get('family') if kind=='FsmActor' else kind
    if family in PREFAB_CORPSES:return _prefab_corpse_source(source,scene,actor,PREFAB_CORPSES[family])
    # A controller whose recognizer states it leaves no corpse is answered, not
    # refused. The False Knight is admitted invincible because Check Health
    # restores its body rather than letting it die, so nothing of it ever falls.
    if actor.get('movement_control',{}).get('no_corpse'):
        return None
    if kind not in ('WalkLeftRight','ZombieSwipeWalker','Climber','ZombieShield','MossWalker','MossCharger'):
        raise ValueError('unvalidated corpse controller family')
    # The Shield's EnemyDeathEffects is the conventional Zombie corpse, so it is
    # read against the Runner's expectations rather than its own. If its bounce
    # or spawn offset turn out to differ, the checks below name the field and
    # the value, which is the point of validating rather than trusting the name.
    runner=kind in ('ZombieSwipeWalker','ZombieShield');climber=kind=='Climber'
    # `Corpse Moss Crawler`: the Crawler's launch and offset, bounce 0.2, a
    # four-frame looping Death Air. resetRotation is moot: only unrotated
    # floor placements are admitted.
    moss=kind=='MossWalker'
    # `Corpse MossCharger v2`: the Crawler's launch, bounce 0.3, a two-frame Death Air and Death Land, both once.
    charger=kind=='MossCharger'
    expected_offset={'x':0.,'y':0. if (runner or climber) else .5,'z':0.}
    expected_bounce=.2 if runner or moss else .45 if climber else .3
    # Climber corpse (.hkpsx/climber70/references.json): Death Air loops eight
    # frames at 30 fps, Death Land holds three frames at 15 fps.
    # The Mossman_Shaker's `Corpse_Mossman_Shaker` is the Runner's launch with its own three-frame Death Air and a four-frame Death Land
    # that loops from its second frame.
    shaker=runner and actor.get('name','').startswith('Mossman_Shaker')
    expected_timing=[(12,2,3),(12,1,4)] if shaker else [(12,2,2),(12,2,2)] if charger else [(30,6,1),(12,2,8)] if runner else [(30,0,8),(15,2,3)] if climber else [(12,0,4),(12,2,2)] if moss else [(12,2,3),(12,2,2)]
    components=list(_components(scene,actor['game_object']))
    deaths=[d for _,typ,d in components if typ=='EnemyDeathEffects']
    if len(deaths)!=1:raise ValueError('actor needs exactly one EnemyDeathEffects')
    death=deaths[0]
    if any(death[k] for k in ('isCorpseRecyclable','corpseFacesRight','lowCorpseArc','rotateCorpse')) or death['corpseFlingSpeed']!=(20 if climber else 15):
        raise ValueError('unsupported corpse launch')
    offset=death['corpseSpawnPoint']
    if offset!=expected_offset:raise ValueError('unsupported corpse spawn offset')
    obj=source.ref(scene.file,death['corpsePrefab']);go=source.read(obj)
    # Runner, Barger and Hornhead corpses (Corpse Zombie Basic One/Three/Five)
    # share one structure; identity is checked below by name and player data.
    # The Shield's own corpse is the same structure under its own name, which is
    # why it reads against the Runner's expectations at all.
    if runner and not (go['m_Name'].startswith('Corpse Zombie Basic ')
                       or go['m_Name'] in ('Corpse Zombie Leaper','Corpse Zombie Shield') or shaker and go['m_Name']=='Corpse_Mossman_Shaker'):
        raise ValueError(f'unvalidated corpse prefab for controller: {kind} spawns {go["m_Name"]!r}')
    parts={}
    for ref in go['m_Component']:
        component=source.ref(obj.assets_file,ref['component']);typ=source.typename(component)
        if typ in parts:raise ValueError('duplicate corpse component')
        parts[typ]=(component,source.read(component))
    # The Shaker's corpse is a `CorpseFungusExplode`: the Corpse fields, with fungusExplode set (its spore burst on landing is not presented).
    if shaker and 'Corpse' not in parts and 'CorpseFungusExplode' in parts:parts['Corpse']=parts['CorpseFungusExplode']
    required=('Corpse','tk2dSprite','tk2dSpriteAnimator','Rigidbody2D','BoxCollider2D','ObjectBounce','Transform')
    if any(k not in parts for k in required):raise ValueError('incomplete corpse prefab')
    corpse=parts['Corpse'][1];body=parts['Rigidbody2D'][1];bounce=parts['ObjectBounce'][1]
    # resetRotation only matters for a rotated owner; the guest corpse is drawn
    # upright, which is what the reset produces for the Climber.
    special=('breaker','bigBreaker','chunker','deathStun')+(() if shaker else ('fungusExplode',))+('goopExplode','hatcher','instantChunker','massless','spineBurst','zomHive')+(() if climber or moss else ('resetRotation',))
    if any(corpse[k]for k in special):
        raise ValueError('unsupported special corpse')
    if corpse['landEffects']['m_PathID']:raise ValueError('unsupported additional corpse land effects')
    if body['m_BodyType']!=0 or body['m_LinearDamping']!=0 or abs(body['m_GravityScale']-.8)>1e-6 or body['m_Constraints']!=4:
        raise ValueError('unsupported corpse body')
    if abs(bounce['bounceFactor']-expected_bounce)>1e-6 or bounce['speedThreshold']!=1 or any(bounce[k]for k in ('playSound','playAnimationOnBounce','sendFSMEvent')):
        raise ValueError('unsupported corpse bounce')
    sprite=parts['tk2dSprite'][1];anim=parts['tk2dSpriteAnimator'][1];transform=parts['Transform'][1]
    if sprite['_color']!={'r':1.0,'g':1.0,'b':1.0,'a':1.0} or sprite['_scale']!={'x':1.0,'y':1.0,'z':1.0} or transform['m_LocalScale']!={'x':1.0,'y':1.0,'z':1.0}:
        raise ValueError('unsupported corpse scale/color')
    library_o=source.ref(obj.assets_file,anim['library']);library=source.read(library_o)
    selected=[next(c for c in library['clips']if c['name']==name)for name in ('Death Air','Death Land')]
    if runner and source.sid(library_o)!=actor['movement_control'].get('library_source'):raise ValueError('corpse animation library differs from the actor library')
    if [(c['fps'],c['wrapMode'],len(c['frames']))for c in selected]!=expected_timing:raise ValueError('unvalidated corpse clip timing')
    if any(c.get('loopStart',0)!=(1 if shaker and c['name']=='Death Land' else 0) or any(f.get('triggerEvent',False)for f in c['frames'])for c in selected):
        raise ValueError('unsupported corpse animation events/loop start')
    matrix=scene.world(scene.go_transform[actor['game_object']]);sx=abs(matrix[0][0]);sy=abs(matrix[1][1])
    box=parts['BoxCollider2D'][1];off=box['m_Offset'];size=box['m_Size']
    if runner:
        if not death['m_Enabled'] or death['playerDataName'] not in ('ZombieRunner','ZombieBarger','ZombieHornhead','ZombieLeaper','ZombieShield','MossmanShaker'):
            raise ValueError('unvalidated Runner corpse identity')
        # A mirrored placement is admitted (Crossroads_37's Leaper), so accept a
        # plain x mirror here too. sx/sy above already take the magnitude, and
        # the corpse's own facing comes from the actor at spawn, so only the
        # basis shape needs checking: unit magnitude, no rotation, no y flip.
        if (abs(sx-1)>1e-6 or abs(matrix[1][1]-1)>1e-6
                or abs(matrix[0][1])>1e-6 or abs(matrix[1][0])>1e-6):
            raise ValueError('unsupported Runner corpse actor transform')
        if not box['m_Enabled'] or box['m_IsTrigger'] or box['m_EdgeRadius']!=0 or not (0<size['x']<4 and 0<size['y']<4):
            raise ValueError('unsupported Runner corpse collider')
        if not body['m_Simulated'] or body['m_CollisionDetection']!=0 or not corpse['m_Enabled'] or not bounce['m_Enabled']:
            raise ValueError('unsupported Runner corpse component activation')
        if not anim['m_Enabled'] or not anim['playAutomatically'] or anim['isRealtime'] or library['clips'][anim['defaultClipId']]['name']!='Death Air':
            raise ValueError('unsupported Runner corpse animator startup')
        material_o=source.ref(obj.assets_file,box['m_Material']);material=source.read(material_o)
        if source.sid(material_o)!='resources.assets:1073' or abs(material['friction']-.2)>1e-6 or material['bounciness']!=0:
            raise ValueError('unsupported Runner corpse physics material')
    bounds=[(off['x']-size['x']/2)*sx,(off['y']-size['y']/2)*sy,(off['x']+size['x']/2)*sx,(off['y']+size['y']/2)*sy]
    return {'source':source.sid(obj),'library':source.sid(library_o),'library_object':library_o,'clips':selected,'scale':[sx,sy],'bounds':[round(v*65536)for v in bounds],
            'spawn_offset':[round(offset['x']*65536),round(offset['y']*65536)], 'gravity':48*65536,'breaker':False,'fling_speed':round(death['corpseFlingSpeed']*65536),'bounce_factor':round(expected_bounce*65536),'land_delay_ticks':60,
            'limitations':['Corpse Steam/Flame and infected wave/spatter remain separate particle/effect work',
                            'Fixed-point terrain solver is not complete Box2D; bounce RNG is deterministic per source, not Unity global RNG']}

def _moss_knight_corpse_source(source,scene,actor):
    """`Corpse Moss Knight`: fling 16 from (0, 1), gravity 0.8, ObjectBounce 0.3, Death Air (3 at 12) and
    Death Land (4 at 12) both once, drawn at the knight's tk2d scale 1.18. Its sprites define no collider,
    so the serialized box is the corpse's body as authored."""
    components=list(_components(scene,actor['game_object']))
    deaths=[d for _,typ,d in components if typ=='EnemyDeathEffects']
    if len(deaths)!=1:raise ValueError('actor needs exactly one EnemyDeathEffects')
    death=deaths[0]
    if any(death[k] for k in ('isCorpseRecyclable','corpseFacesRight','lowCorpseArc','rotateCorpse')) or death['corpseFlingSpeed']!=16 \
            or death['corpseSpawnPoint']!={'x':0.,'y':1.,'z':0.} or death['playerDataName']!='MossKnight':
        raise ValueError('unsupported Moss Knight corpse launch')
    obj=source.ref(scene.file,death['corpsePrefab']);go=source.read(obj)
    if go['m_Name']!='Corpse Moss Knight':raise ValueError('unvalidated Moss Knight corpse prefab '+go['m_Name'])
    parts={}
    for ref in go['m_Component']:
        component=source.ref(obj.assets_file,ref['component']);typ=source.typename(component)
        if typ in parts:raise ValueError('duplicate corpse component')
        parts[typ]=(component,source.read(component))
    required=('Corpse','tk2dSprite','tk2dSpriteAnimator','Rigidbody2D','BoxCollider2D','ObjectBounce','Transform')
    if any(k not in parts for k in required):raise ValueError('incomplete corpse prefab')
    corpse=parts['Corpse'][1];body=parts['Rigidbody2D'][1];bounce=parts['ObjectBounce'][1]
    # `deathStun` is set: the source corpse shows its single `Death Stun` frame for a moment on landing (Corpse.cs);
    # the guest corpse plays Death Land straight away (a limitation, below).
    special=('breaker','bigBreaker','chunker','fungusExplode','goopExplode','hatcher','instantChunker','massless','spineBurst','zomHive','resetRotation')
    if any(corpse[k] for k in special) or not corpse['deathStun'] or corpse['landEffects']['m_PathID']:raise ValueError('unsupported special corpse')
    if body['m_BodyType']!=0 or body['m_LinearDamping']!=0 or abs(body['m_GravityScale']-.8)>1e-6 or body['m_Constraints']!=4:
        raise ValueError('unsupported corpse body')
    if abs(bounce['bounceFactor']-.3)>1e-6 or bounce['speedThreshold']!=1 or any(bounce[k] for k in ('playSound','playAnimationOnBounce','sendFSMEvent')):
        raise ValueError('unsupported corpse bounce')
    sprite=parts['tk2dSprite'][1];anim=parts['tk2dSpriteAnimator'][1];transform=parts['Transform'][1]
    if sprite['_color']!={'r':1.0,'g':1.0,'b':1.0,'a':1.0} or any(abs(sprite['_scale'][k]-1.18)>1e-6 for k in 'xy') \
            or transform['m_LocalScale']!={'x':1.0,'y':1.0,'z':1.0}:
        raise ValueError('unsupported Moss Knight corpse scale/color')
    library_o=source.ref(obj.assets_file,anim['library']);library=source.read(library_o)
    selected=[next(c for c in library['clips'] if c['name']==name) for name in ('Death Air','Death Land')]
    if [(c['fps'],c['wrapMode'],len(c['frames'])) for c in selected]!=[(12,2,3),(12,2,4)]:raise ValueError('unvalidated corpse clip timing')
    if any(f.get('triggerEvent',False) for c in selected for f in c['frames']):raise ValueError('unsupported corpse animation events')
    matrix=scene.world(scene.go_transform[actor['game_object']])
    if abs(abs(matrix[0][0])-1)>1e-6 or abs(matrix[1][1]-1)>1e-6:raise ValueError('unsupported Moss Knight corpse actor transform')
    box=parts['BoxCollider2D'][1];off=box['m_Offset'];size=box['m_Size']
    if not box['m_Enabled'] or box['m_IsTrigger'] or box['m_EdgeRadius']!=0:raise ValueError('unsupported corpse collider')
    bounds=[off['x']-size['x']/2,off['y']-size['y']/2,off['x']+size['x']/2,off['y']+size['y']/2]
    return {'source':source.sid(obj),'library':source.sid(library_o),'library_object':library_o,'clips':selected,'scale':[1.18,1.18],
            'bounds':[round(v*65536) for v in bounds],'spawn_offset':[0,65536],'gravity':48*65536,'breaker':False,
            'fling_speed':16*65536,'bounce_factor':round(.3*65536),'land_delay_ticks':60,'tiled':True,
            'limitations':['Corpse Steam and the infected wave/spatter are not presented','deathStun: the Death Stun pose on landing is not shown']}

def _breaker_corpse_source(source,scene,actor,kind):
    # Buzzer: smashes on the first landing, no bounce. Gruzzer (Corpse Fly):
    # fling 20, ObjectBounce 0.7, smashes on its third landing, free rotation.
    # Mosquito (`Corpse Mosquito v2`): the Buzzer's shape with its own clips;
    # a breaker never shows Death Land, whose timing differs.
    gruzzer=kind=='Gruzzer';mosquito=kind=='Mosquito'
    components=list(_components(scene,actor['game_object']))
    deaths=[d for _,typ,d in components if typ=='EnemyDeathEffects']
    if len(deaths)!=1:raise ValueError('actor needs exactly one EnemyDeathEffects')
    death=deaths[0]
    if any(death[k] for k in ('isCorpseRecyclable','corpseFacesRight','lowCorpseArc','rotateCorpse')) or death['corpseFlingSpeed']!=(20 if gruzzer else 15) \
            or death['corpseSpawnPoint']!={'x':0.,'y':0.,'z':0.}:
        raise ValueError('unsupported corpse launch')
    obj=source.ref(scene.file,death['corpsePrefab']);go=source.read(obj)
    parts={}
    for ref in go['m_Component']:
        component=source.ref(obj.assets_file,ref['component']);typ=source.typename(component)
        if typ in parts:raise ValueError('duplicate corpse component')
        parts[typ]=(component,source.read(component))
    if any(k not in parts for k in ('Corpse','tk2dSprite','tk2dSpriteAnimator','Rigidbody2D','BoxCollider2D','Transform')) or ('ObjectBounce' in parts)!=gruzzer:
        raise ValueError('unsupported breaker corpse prefab')
    corpse=parts['Corpse'][1];body=parts['Rigidbody2D'][1]
    if not corpse['breaker'] or corpse['smashBounces']!=(3 if gruzzer else 0) or any(corpse[k] for k in ('bigBreaker','chunker','deathStun','fungusExplode','goopExplode','hatcher','instantChunker','massless','spineBurst','zomHive','resetRotation')):
        raise ValueError('unsupported special corpse')
    if corpse['landEffects']['m_PathID']:raise ValueError('unsupported additional corpse land effects')
    if body['m_BodyType']!=0 or body['m_LinearDamping']!=0 or abs(body['m_GravityScale']-.7)>1e-6 or body['m_Constraints']!=(0 if gruzzer else 4):
        raise ValueError('unsupported corpse body')
    bounce=0.
    if gruzzer:
        ob=parts['ObjectBounce'][1]
        if abs(ob['bounceFactor']-.7)>1e-6 or ob['speedThreshold']!=1 or any(ob[k] for k in ('playSound','playAnimationOnBounce','sendFSMEvent')):
            raise ValueError('unsupported corpse bounce')
        bounce=.7
    sprite=parts['tk2dSprite'][1];transform=parts['Transform'][1]
    if sprite['_color']!={'r':1.0,'g':1.0,'b':1.0,'a':1.0} or sprite['_scale']!={'x':1.0,'y':1.0,'z':1.0} or transform['m_LocalScale']!={'x':1.0,'y':1.0,'z':1.0}:
        raise ValueError('unsupported corpse scale/color')
    matrix=scene.world(scene.go_transform[actor['game_object']]);sx=abs(matrix[0][0]);sy=abs(matrix[1][1])
    box=parts['BoxCollider2D'][1];off=box['m_Offset'];size=box['m_Size']
    if not box['m_Enabled'] or box['m_IsTrigger'] or box['m_EdgeRadius']!=0:raise ValueError('unsupported breaker corpse collider')
    bounds=[(off['x']-size['x']/2)*sx,(off['y']-size['y']/2)*sy,(off['x']+size['x']/2)*sx,(off['y']+size['y']/2)*sy]
    anim=parts['tk2dSpriteAnimator'][1];library_o=source.ref(obj.assets_file,anim['library']);library=source.read(library_o)
    selected=[next(c for c in library['clips']if c['name']==name)for name in ('Death Air','Death Land')]
    if [(c['fps'],c['wrapMode'],len(c['frames']))for c in selected]!=([(12,2,2),(15,2,6)] if gruzzer else [(12,2,3),(30,2,1)] if mosquito else [(12,2,3),(12,2,3)]):raise ValueError('unvalidated corpse clip timing')
    if any(c.get('loopStart',0)!=0 or any(f.get('triggerEvent',False)for f in c['frames'])for c in selected):
        raise ValueError('unsupported corpse animation events/loop start')
    return {'source':source.sid(obj),'library':source.sid(library_o),'library_object':library_o,'clips':selected,'scale':[sx,sy],'bounds':[round(v*65536)for v in bounds],
            'spawn_offset':[0,0],'gravity':42*65536,'breaker':True,'smash_bounces':3 if gruzzer else 0,'fling_speed':round(death['corpseFlingSpeed']*65536),'bounce_factor':round(bounce*65536),'land_delay_ticks':0,
            'limitations':['Break pieces on landing are not presented',
                           'Fixed-point terrain solver is not complete Box2D']}

def _fat_fly_corpse_source(source,scene,actor):
    """`Corpse Fat Fly` (docs/FAT_FLY.md): fling 20 from the body, gravity 0.8, ObjectBounce 0.6, a circle
    collider (radius 0.6, offset 0.02, -0.01) that the guest carries as its bounding box, free rotation with
    `SpinSelfSimple` (the guest's `CorpseTurn`), a two-frame Death Air and a one-frame looping Death Land."""
    components=list(_components(scene,actor['game_object']))
    deaths=[d for _,typ,d in components if typ=='EnemyDeathEffects']
    if len(deaths)!=1:raise ValueError('actor needs exactly one EnemyDeathEffects')
    death=deaths[0]
    if any(death[k] for k in ('isCorpseRecyclable','corpseFacesRight','lowCorpseArc','rotateCorpse')) or death['corpseFlingSpeed']!=20 \
            or death['corpseSpawnPoint']!={'x':0.,'y':0.,'z':0.}:
        raise ValueError('unsupported corpse launch')
    obj=source.ref(scene.file,death['corpsePrefab']);go=source.read(obj)
    if go['m_Name']!='Corpse Fat Fly':raise ValueError('unvalidated Fat Fly corpse prefab: '+go['m_Name'])
    parts={}
    for ref in go['m_Component']:
        component=source.ref(obj.assets_file,ref['component']);typ=source.typename(component)
        if typ in parts:raise ValueError('duplicate corpse component')
        parts[typ]=(component,source.read(component))
    if any(k not in parts for k in ('Corpse','tk2dSprite','tk2dSpriteAnimator','Rigidbody2D','CircleCollider2D','ObjectBounce','Transform','SpinSelfSimple')) \
            or 'BoxCollider2D' in parts:
        raise ValueError('unsupported Fat Fly corpse prefab')
    corpse=parts['Corpse'][1];body=parts['Rigidbody2D'][1];ob=parts['ObjectBounce'][1];circle=parts['CircleCollider2D'][1]
    if any(corpse[k] for k in ('breaker','bigBreaker','chunker','deathStun','fungusExplode','goopExplode','hatcher','instantChunker','massless','spineBurst','zomHive','resetRotation')) \
            or corpse['landEffects']['m_PathID']:
        raise ValueError('unsupported special corpse')
    if body['m_BodyType']!=0 or body['m_LinearDamping']!=0 or abs(body['m_GravityScale']-.8)>1e-6 or body['m_Constraints']!=0:
        raise ValueError('unsupported corpse body')
    if abs(ob['bounceFactor']-.6)>1e-6 or ob['speedThreshold']!=1 or any(ob[k] for k in ('playSound','playAnimationOnBounce','sendFSMEvent')):
        raise ValueError('unsupported corpse bounce')
    if not circle['m_Enabled'] or circle['m_IsTrigger'] or abs(circle['m_Radius']-.6)>1e-6:
        raise ValueError('unsupported Fat Fly corpse collider')
    sprite=parts['tk2dSprite'][1];transform=parts['Transform'][1]
    if sprite['_color']!={'r':1.0,'g':1.0,'b':1.0,'a':1.0} or sprite['_scale']!={'x':1.0,'y':1.0,'z':1.0} or transform['m_LocalScale']!={'x':1.0,'y':1.0,'z':1.0}:
        raise ValueError('unsupported corpse scale/color')
    matrix=scene.world(scene.go_transform[actor['game_object']]);sx=abs(matrix[0][0]);sy=abs(matrix[1][1])
    off=circle['m_Offset'];r=circle['m_Radius']
    bounds=[(off['x']-r)*sx,(off['y']-r)*sy,(off['x']+r)*sx,(off['y']+r)*sy]
    anim=parts['tk2dSpriteAnimator'][1];library_o=source.ref(obj.assets_file,anim['library']);library=source.read(library_o)
    selected=[next(c for c in library['clips']if c['name']==name)for name in ('Death Air','Death Land')]
    if [(c['fps'],c['wrapMode'],len(c['frames']))for c in selected]!=[(12,2,2),(30,0,1)]:raise ValueError('unvalidated corpse clip timing')
    if any(c.get('loopStart',0)!=0 or any(f.get('triggerEvent',False)for f in c['frames'])for c in selected):
        raise ValueError('unsupported corpse animation events/loop start')
    return {'source':source.sid(obj),'library':source.sid(library_o),'library_object':library_o,'clips':selected,'scale':[sx,sy],'bounds':[round(v*65536)for v in bounds],
            'spawn_offset':[0,0],'gravity':48*65536,'breaker':False,'fling_speed':round(death['corpseFlingSpeed']*65536),'bounce_factor':round(.6*65536),'land_delay_ticks':60,
            'limitations':['The circle body is solved as its bounding box; Corpse Steam and Flame are not presented',
                           'Fixed-point terrain solver is not complete Box2D']}

def _roller_corpse_source(source,scene,actor):
    """`Corpse Roller Spawned` (.hkpsx/baldur/CONTRACT.md): a rolling circle body
    with 0.7 linear damping whose FSM shrinks and destroys it once it slows."""
    components=list(_components(scene,actor['game_object']))
    deaths=[d for _,typ,d in components if typ=='EnemyDeathEffects']
    if len(deaths)!=1:raise ValueError('actor needs exactly one EnemyDeathEffects')
    death=deaths[0]
    if any(death[k] for k in ('isCorpseRecyclable','corpseFacesRight','lowCorpseArc','rotateCorpse')) or death['corpseFlingSpeed']!=15 \
            or death['corpseSpawnPoint']['x']!=0 or abs(death['corpseSpawnPoint']['y']-.2)>1e-6:
        raise ValueError('unsupported corpse launch')
    obj=source.ref(scene.file,death['corpsePrefab']);go=source.read(obj)
    if go['m_Name']!='Corpse Roller Spawned':raise ValueError('unvalidated Roller corpse identity')
    parts={}
    for ref in go['m_Component']:
        component=source.ref(obj.assets_file,ref['component']);typ=source.typename(component)
        if typ in parts:raise ValueError('duplicate corpse component')
        parts[typ]=(component,source.read(component))
    # No Corpse component: the `corpse` FSM owns landing, shrink and destroy.
    if any(k not in parts for k in ('tk2dSprite','tk2dSpriteAnimator','Rigidbody2D','CircleCollider2D','Transform','PlayMakerFSM')) or 'ObjectBounce' in parts or 'Corpse' in parts:
        raise ValueError('unsupported Roller corpse prefab')
    body=parts['Rigidbody2D'][1]
    if body['m_BodyType']!=0 or abs(body['m_LinearDamping']-.7)>1e-6 or abs(body['m_GravityScale']-.8)>1e-6 or body['m_Constraints']!=0:
        raise ValueError('unsupported corpse body')
    fsm=parts['PlayMakerFSM'][1]['fsm']
    if fsm['name']!='corpse' or [st['name'] for st in fsm['states']]!=['Initiate','In Air','Landed','Shrink','Flame Check','Start Flame','Destroy']:
        raise ValueError('unsupported Roller corpse FSM')
    sprite=parts['tk2dSprite'][1];transform=parts['Transform'][1]
    if sprite['_color']!={'r':1.0,'g':1.0,'b':1.0,'a':1.0} or sprite['_scale']!={'x':1.0,'y':1.0,'z':1.0} or transform['m_LocalScale']!={'x':1.0,'y':1.0,'z':1.0}:
        raise ValueError('unsupported corpse scale/color')
    matrix=scene.world(scene.go_transform[actor['game_object']]);sx=abs(matrix[0][0]);sy=abs(matrix[1][1])
    circle=parts['CircleCollider2D'][1];off=circle['m_Offset'];r=circle['m_Radius']
    if circle['m_IsTrigger'] or abs(r-.43)>1e-6 or off['x']!=0 or abs(off['y']+.2)>1e-6:raise ValueError('unsupported Roller corpse collider')
    bounds=[(off['x']-r)*sx,(off['y']-r)*sy,(off['x']+r)*sx,(off['y']+r)*sy]
    anim=parts['tk2dSpriteAnimator'][1];library_o=source.ref(obj.assets_file,anim['library']);library=source.read(library_o)
    selected=[next(c for c in library['clips']if c['name']==name)for name in ('Death Air','Death Land')]
    if [(c['fps'],c['wrapMode'],len(c['frames']))for c in selected]!=[(12,2,3),(30,6,1)]:raise ValueError('unvalidated corpse clip timing')
    return {'source':source.sid(obj),'library':source.sid(library_o),'library_object':library_o,'clips':selected,'scale':[sx,sy],'bounds':[round(v*65536)for v in bounds],
            'spawn_offset':[0,round(.2*65536)],'gravity':48*65536,'breaker':False,'smash_bounces':0,'remove_after_land':120,'fling_speed':15*65536,'bounce_factor':0,'land_delay_ticks':60,
            'limitations':['Circle body as its bounding box; the solver .2 slide replaces 0.7 linear damping; no spin',
                           'Removed 120 ticks after landing instead of the source slow-down/shrink/destroy sequence']}

def _egg_sac_corpse_source(source,scene,actor):
    """`Corpse Egg Sac`: no Rigidbody2D, no collider and no Corpse component.

    Its `Control` FSM is the whole lifetime: Spit plays one clip and waits, then
    Burst plays a second to completion and End deactivates the object. Nothing
    launches or falls, so this is the non-physics corpse form (`hold_ticks`)
    rather than the flung body every other family uses.
    """
    from combat import ticks
    from focus import action_fields
    def scalar(value):
        if isinstance(value,dict):
            if value.get('useVariable'):raise ValueError('dynamic Egg Sac corpse parameter')
            return value['value']
        return value
    components=list(_components(scene,actor['game_object']))
    deaths=[d for _,typ,d in components if typ=='EnemyDeathEffects']
    if len(deaths)!=1:raise ValueError('actor needs exactly one EnemyDeathEffects')
    death=deaths[0]
    # rotateCorpse is set here, but it only copies the owner's z rotation onto a
    # corpse the guest draws upright; there is no launch arc to rotate.
    if not death['m_Enabled'] or any(death[k] for k in ('isCorpseRecyclable','corpseFacesRight','lowCorpseArc','recycle')) \
            or death['corpseFlingSpeed']!=0 or death['corpseSpawnPoint']!={'x':0.,'y':0.,'z':0.} \
            or death['enemyDeathType']!=0 or death['playerDataName']!='EggSac':
        raise ValueError('unsupported Egg Sac corpse launch')
    obj=source.ref(scene.file,death['corpsePrefab']);go=source.read(obj)
    if go['m_Name']!='Corpse Egg Sac':raise ValueError('unvalidated Egg Sac corpse identity')
    parts={}
    for ref in go['m_Component']:
        component=source.ref(obj.assets_file,ref['component']);typ=source.typename(component)
        if typ in parts:raise ValueError('duplicate corpse component')
        parts[typ]=(component,source.read(component))
    if sorted(parts)!=sorted(('Transform','MeshFilter','MeshRenderer','tk2dSprite','tk2dSpriteAnimator',
                              'SetZ','PlayMakerFSM','AudioSource','PreInstantiateGameObject')):
        raise ValueError('unsupported Egg Sac corpse prefab')
    sprite=parts['tk2dSprite'][1];transform=parts['Transform'][1]
    if sprite['_color']!={'r':1.0,'g':1.0,'b':1.0,'a':1.0} or sprite['_scale']!={'x':1.0,'y':1.0,'z':1.0} or transform['m_LocalScale']!={'x':1.0,'y':1.0,'z':1.0}:
        raise ValueError('unsupported corpse scale/color')
    fsm=parts['PlayMakerFSM'][1]['fsm'];states={st['name']:st for st in fsm['states']}
    if fsm['name']!='Control' or fsm['startState']!='Init' or [st['name'] for st in fsm['states']]!=['Init','Spit','Burst','End'] \
            or [(t['fsmEvent']['name'],t['toState']) for st in fsm['states'] for t in st['transitions']]!=[('FINISHED','Spit'),('FINISHED','Burst'),('FINISHED','End')]:
        raise ValueError('unsupported Egg Sac corpse FSM')
    def only(state,action):
        data=states[state]['actionData']
        found=[i for i,n in enumerate(data['actionNames']) if n.rsplit('.',1)[-1]==action and data['actionEnabled'][i]]
        if len(found)!=1:raise ValueError(f'unsupported Egg Sac corpse action {state}/{action}')
        return action_fields(data,found[0])
    wait=only('Spit','Wait');hold=scalar(wait['time'])
    if wait['realTime'] or scalar(wait['finishEvent'])!='FINISHED' or not 0<hold<=10:
        raise ValueError('unsupported Egg Sac corpse hold')
    burst=only('Burst','Tk2dPlayAnimationWithEvents')
    if scalar(burst['animationCompleteEvent'])!='FINISHED' or scalar(burst['animationTriggerEvent']):
        raise ValueError('unsupported Egg Sac corpse burst completion')
    names=[scalar(only('Spit','Tk2dPlayAnimation')['clipName']),scalar(burst['clipName'])]
    # The Shiny the burst releases is a pickup of its own (host/pickups.py `_corpse_shinies`, keyed to this
    # enemy): the guest frees it when this corpse reaches its second clip (game/src/pickups.rs `release`).
    trinket=only('Init','SetFsmInt')
    if scalar(trinket['fsmName'])!='Shiny Control' or scalar(trinket['variableName'])!='Trinket Num':
        raise ValueError('unsupported Egg Sac corpse drop')
    anim=parts['tk2dSpriteAnimator'][1];library_o=source.ref(obj.assets_file,anim['library']);library=source.read(library_o)
    if source.sid(library_o)!=actor['movement_control']['library_source']:
        raise ValueError('Egg Sac corpse animation library differs from the actor library')
    selected=[next(c for c in library['clips'] if c['name']==name) for name in names]
    if [(c['fps'],c['wrapMode'],len(c['frames'])) for c in selected]!=[(12,1,4),(18,2,4)]:
        raise ValueError('unvalidated Egg Sac corpse clip timing')
    if selected[0].get('loopStart',0)!=1 or selected[1].get('loopStart',0)!=0 \
            or any(f.get('triggerEvent',False) for c in selected for f in c['frames']):
        raise ValueError('unsupported Egg Sac corpse animation events/loop start')
    matrix=scene.world(scene.go_transform[actor['game_object']]);sx=abs(matrix[0][0]);sy=abs(matrix[1][1])
    burst_seconds=len(selected[1]['frames'])/selected[1]['fps']
    return {'source':source.sid(obj),'library':source.sid(library_o),'library_object':library_o,'clips':selected,'scale':[sx,sy],
            'bounds':[0,0,0,0],'spawn_offset':[0,0],'gravity':0,'breaker':False,'smash_bounces':0,'fling_speed':0,'bounce_factor':0,
            'hold_ticks':ticks(hold),'remove_after_land':ticks(burst_seconds),'shiny_trinket_num':scalar(trinket['setValue']),
            'limitations':['No rigid body or collider: the corpse holds the first clip in place and is removed when the second completes',
                           'The Shiny it releases (Trinket Num, the Rancid Egg) is a pickup that host/pickups.py places on the floor under the corpse and the guest frees at Burst, coming down on a fixed arc rather than its own fling; the EnemyKillShake, one shot, looping audio and particles are not presented']}

# Corpses read straight from their prefab: the prefab's name, its Corpse part (None when an FSM of its own runs it), the
# flags that part may set and the clips it flies and lies in. Every number comes from the prefab.
PREFAB_CORPSES={
    'Hatcher':('Corpse Hatcher v2','CorpseHatcher',('breaker','hatcher'),('Death Air','Death Land')),
    'acid_walker':('Corpse Acid Walker','Corpse',(),('Death Air','Death Land')),
    'grass_hopper':('Corpse GrassHopper','Corpse',(),('Death Air','Death Land')),
    # Its `corpse` FSM flies in Death Spurt, spurting, and lies in Death; the acid half needs a pool under it.
    'plant_turret':('Corpse Plant Turret',None,(),('Death Spurt','Death')),
}
PREFAB_CORPSES["plant_turret_right"] = PREFAB_CORPSES["plant_turret"]
CORPSE_FLAGS=('breaker','bigBreaker','chunker','deathStun','fungusExplode','goopExplode','hatcher','instantChunker','massless','spineBurst','zomHive','resetRotation')

def _prefab_corpse_source(source,scene,actor,contract):
    """A flung corpse with nothing special but the flags its contract allows."""
    name,part,flags,clips=contract
    deaths=[d for _,typ,d in _components(scene,actor['game_object']) if typ=='EnemyDeathEffects']
    if len(deaths)!=1:raise ValueError('actor needs exactly one EnemyDeathEffects')
    death=deaths[0]
    if any(death[k] for k in ('isCorpseRecyclable','corpseFacesRight','lowCorpseArc','rotateCorpse')) or not 1<=death['corpseFlingSpeed']<=64:
        raise ValueError('unsupported corpse launch')
    obj=source.ref(scene.file,death['corpsePrefab']);go=source.read(obj)
    if go['m_Name']!=name:raise ValueError('unvalidated corpse identity: '+go['m_Name'])
    parts={}
    for ref in go['m_Component']:
        component=source.ref(obj.assets_file,ref['component']);parts[source.typename(component)]=(component,source.read(component))
    if part is not None:
        corpse=parts[part][1]
        if [k for k in CORPSE_FLAGS if corpse.get(k)]!=[k for k in CORPSE_FLAGS if k in flags] or corpse['smashBounces'] or corpse['landEffects']['m_PathID']:
            raise ValueError('unsupported special corpse')
    body=parts['Rigidbody2D'][1]
    if body['m_BodyType']!=0 or not 0<body['m_GravityScale']<=2:raise ValueError('unsupported corpse body')
    bounce=parts['ObjectBounce'][1]['bounceFactor'] if 'ObjectBounce' in parts else 0.
    sprite=parts['tk2dSprite'][1];transform=parts['Transform'][1]
    if sprite['_color']!={'r':1.0,'g':1.0,'b':1.0,'a':1.0} or sprite['_scale']!={'x':1.0,'y':1.0,'z':1.0} or transform['m_LocalScale']!={'x':1.0,'y':1.0,'z':1.0}:
        raise ValueError('unsupported corpse scale/color')
    matrix=scene.world(scene.go_transform[actor['game_object']]);sx=abs(matrix[0][0]);sy=abs(matrix[1][1])
    if actor.get('movement_control',{}).get('kind')=='FsmActor':
        # A placement turned a quarter swaps its axes in the matrix; the corpse is spawned unturned at the prefab's scale.
        sx=sy=1.
    solid=[(k,d) for k,(_,d) in parts.items() if k.endswith('Collider2D') and d['m_Enabled'] and not d['m_IsTrigger']]
    # The Plant Turret's carries its box and an outline; its box is the body the port solves.
    shape,box=next((x for x in solid if x[0]=='BoxCollider2D'),solid[0]);off=box['m_Offset']
    if shape=='BoxCollider2D':lo=[-box['m_Size'][k]/2 for k in 'xy'];hi=[box['m_Size'][k]/2 for k in 'xy']
    elif shape=='CircleCollider2D':lo=[-box['m_Radius']]*2;hi=[box['m_Radius']]*2
    elif shape=='PolygonCollider2D':
        points=[p for path in box['m_Points']['m_Paths'] for p in path]
        lo=[min(p[k] for p in points) for k in 'xy'];hi=[max(p[k] for p in points) for k in 'xy']
    else:raise ValueError('unsupported corpse collider '+shape)
    bounds=[(off['x']+lo[0])*sx,(off['y']+lo[1])*sy,(off['x']+hi[0])*sx,(off['y']+hi[1])*sy]
    library_o=source.ref(obj.assets_file,parts['tk2dSpriteAnimator'][1]['library']);library=source.read(library_o)
    selected=[next(c for c in library['clips'] if c['name']==n) for n in clips]
    spawn=death['corpseSpawnPoint']
    return {'source':source.sid(obj),'library':source.sid(library_o),'library_object':library_o,'clips':selected,'scale':[sx,sy],
            'bounds':[round(v*65536) for v in bounds],'spawn_offset':[round(spawn['x']*65536),round(spawn['y']*65536)],
            'gravity':round(body['m_GravityScale']*60*65536),'breaker':'breaker' in flags,'smash_bounces':0,
            'fling_speed':round(death['corpseFlingSpeed']*65536),'bounce_factor':round(bounce*65536),'tiled':True,'shared':True,
            'limitations':['The body is drawn upright: the free ones do not spin','The spore and bubble clouds are not presented']}

def _guard_corpse_source(source,scene,actor):
    """`Corpse Zombie Guard` and `Corpse Blocker`: an FSM of their own, no Corpse component.

    The Blocker's has no body at all: `Death Stun` jitters for its `Wait`, then `Stun End` plays `Death`, which stays.

    `Death Stun` holds for `Wait` 1 s with velocity zeroed, then `Stun End`
    plays `Death Air` until the body lands and `Landed` plays `Death Land`,
    which stays. It is spawned where the guard stood and never flung (the
    stun zeroes the launch), so it is the hold form: Death Stun for the wait,
    then Death Land. The fall of Death Air, the thrown club and the steam are
    not presented.
    """
    from combat import ticks
    from focus import action_fields
    components=list(_components(scene,actor['game_object']))
    deaths=[d for _,typ,d in components if typ=='EnemyDeathEffects']
    blocker=actor['movement_control']['kind']=='Blocker'
    if len(deaths)!=1 or deaths[0]['playerDataName']!=('Blocker' if blocker else 'ZombieGuard') or deaths[0]['corpseSpawnPoint']!={'x':0.,'y':0.,'z':0.}:
        raise ValueError('unsupported held corpse death')
    obj=source.ref(scene.file,deaths[0]['corpsePrefab']);go=source.read(obj)
    if go['m_Name']!=('Corpse Blocker' if blocker else 'Corpse Zombie Guard'):raise ValueError('unvalidated held corpse identity')
    parts={}
    for ref in go['m_Component']:
        component=source.ref(obj.assets_file,ref['component']);parts[source.typename(component)]=(component,source.read(component))
    fsm=parts['PlayMakerFSM'][1]['fsm'];states={st['name']:st for st in fsm['states']}
    data=states['Death Stun']['actionData']
    waits=[action_fields(data,i) for i,n in enumerate(data['actionNames']) if n.endswith('.Wait') and data['actionEnabled'][i]]
    if len(waits)!=1 or waits[0]['time']['useVariable']:raise ValueError('unsupported Husk Guard corpse stun')
    anim=parts['tk2dSpriteAnimator'][1];library_o=source.ref(obj.assets_file,anim['library']);library=source.read(library_o)
    if not blocker and source.sid(library_o)!=actor['movement_control']['library_source']:
        raise ValueError('Husk Guard corpse library differs from the actor library')
    if library['clips'][anim['defaultClipId']]['name']!='Death Stun':raise ValueError('unsupported Husk Guard corpse start')
    selected=[next(c for c in library['clips'] if c['name']==name) for name in ('Death Stun','Death' if blocker else 'Death Land')]
    matrix=scene.world(scene.go_transform[actor['game_object']]);sx=abs(matrix[0][0]);sy=abs(matrix[1][1])
    return {'source':source.sid(obj),'library':source.sid(library_o),'library_object':library_o,'clips':selected,'scale':[sx,sy],
            'bounds':[0,0,0,0],'spawn_offset':[0,0],'gravity':0,'breaker':False,'smash_bounces':0,'fling_speed':0,'bounce_factor':0,
            'hold_ticks':ticks(waits[0]['time']['value']),'remove_after_land':0,'tiled':True,'shared':blocker,
            'limitations':['Hold form: Death Stun for the source wait, then Death held; the jitter, the steam and the flames are not presented' if blocker else
                           'Hold form: Death Stun for the source wait, then Death Land held; the Death Air fall, the thrown club and the steam are not presented']}

def append_guard_art(source,actors,cooker):
    """The Husk Guard's pooled `Shockwave Spurt` and `Slam Effect R`, cooked
    into its own scene's bank at unit scale."""
    for actor in actors:
        control=actor.get('movement_control',{})
        if not actor['movement_supported'] or control.get('kind')!='HuskGuard':continue
        for kind,ref in control['extra_art'].items():
            library_o=source.file(ref['file']).objects[ref['path_id']];library=source.read(library_o)
            clip=next(c for c in library['clips'] if c['name']==ref['clip'])
            actor[kind+'_clip']=cooker.clip(source.sid(library_o),library_o,clip,1.,1.,tiled=True)

class _ClipCooker:
    """Append tk2d clips from any library into the region frame/clip tables,
    sharing identical (library, clip, scale) entries."""
    def __init__(self,source,atlas,frames,clips):
        self.source=source;self.atlas=atlas;self.frames=frames;self.clips=clips
        self.textures={};self.collections={};self.images={};self.cooked={}
    def share(self,library_o,clips,sx,sy):
        """Cook every frame of `clips` on one palette, for the `clip` calls that follow."""
        from cook import tk_sprite,FOCAL,CAM_Z
        keys=[];items=[]
        for clip in clips:
            for frame in clip['frames']:
                co=self.source.ref(library_o.assets_file,frame['spriteCollection']);sid=self.source.sid(co)
                if sid not in self.collections:self.collections[sid]=self.source.read(co)
                key=(sid,frame['spriteId'],sx,sy)
                if key in self.images or key in [k for k,_ in keys]:continue
                image,box=tk_sprite(self.source,co.assets_file,self.collections[sid],frame['spriteId'],self.textures)
                box=(box[0]*sx,box[1]*sy,box[2]*sx,box[3]*sy)
                if self._drawn(sid,frame['spriteId'],box,key):continue
                keys.append((key,box));items.append((image,(box[2]-box[0])*FOCAL/-CAM_Z,(box[3]-box[1])*FOCAL/-CAM_Z))
        if items:
            for (key,box),texture in zip(keys,self.atlas.add_frames_shared(items)):self.images[key]=(texture,box)
    def _drawn(self,sid,sprite,box,key):
        """Whether the region already draws this source sprite at this exact box (a live actor's own clip: the
        Blocker's `Hit` shows the sprite its corpse's `Death Stun` holds): the frame reuses that texture, which is the
        same source image at the same size, instead of cooking a copy."""
        name=f'{sid}:{sprite}'
        # Only a frame drawn at full alpha (a live actor's `_color` may fade its art; these clips are drawn unfaded).
        found=next((f['texture'] for f in self.frames if f.get('sprite')==name and f.get('alpha')==1.0 and tuple(f['box'])==tuple(box)),None)
        if found is None:return False
        self.images[key]=(found,box);return True
    def clip(self,library_sid,library_o,clip,sx,sy,tiled=False):
        """`tiled` admits a frame wider or taller than one animation slot
        (Atlas.add_tiled); a frame inside one slot cooks the same either way."""
        from cook import tk_sprite,FOCAL,CAM_Z,guest_wrap
        source=self.source
        key=(library_sid,clip['name'],sx,sy)
        if key not in self.cooked:
            start=len(self.frames)
            for frame in clip['frames']:
                co=source.ref(library_o.assets_file,frame['spriteCollection']);sid=source.sid(co)
                if sid not in self.collections:self.collections[sid]=source.read(co)
                image_key=(sid,frame['spriteId'],sx,sy)
                if image_key not in self.images:
                    image,box=tk_sprite(source,co.assets_file,self.collections[sid],frame['spriteId'],self.textures)
                    box=(box[0]*sx,box[1]*sy,box[2]*sx,box[3]*sy)
                if image_key not in self.images and not self._drawn(sid,frame['spriteId'],box,image_key):
                    w,h=(box[2]-box[0])*FOCAL/-CAM_Z,(box[3]-box[1])*FOCAL/-CAM_Z
                    texture=self.atlas.add_tiled(image,w,h) if tiled else self.atlas.add(image,w,h,streamed=True)
                    self.images[image_key]=(texture,box)
                texture,box=self.images[image_key]
                self.frames.append({'texture':texture,'box':box,'sprite':f'{sid}:{frame["spriteId"]}','event':frame})
            self.cooked[key]=len(self.clips)
            self.clips.append({'name':f'{library_sid}/{clip["name"]}','start':start,'count':len(clip['frames']),'fps':clip['fps'],'wrap':guest_wrap(clip),'loopStart':clip.get('loopStart',0)})
        return self.cooked[key]
    def sprite_clip(self,sprite_o,scale):
        """A SpriteRenderer's Unity Sprite as a one-frame looping clip at `scale` (a pooled shot drawn from a prefab)."""
        from cook import native_sprite,FOCAL,CAM_Z
        sid=self.source.sid(sprite_o);key=('sprite',sid,scale,scale)
        if key not in self.cooked:
            image,box=native_sprite(sprite_o)
            box=(box[0]*scale,box[1]*scale,box[2]*scale,box[3]*scale)
            texture=self.atlas.add(image,(box[2]-box[0])*FOCAL/-CAM_Z,(box[3]-box[1])*FOCAL/-CAM_Z,streamed=True)
            start=len(self.frames)
            self.frames.append({'texture':texture,'box':box,'sprite':sid,'event':{'source':'SpriteRenderer'}})
            self.cooked[key]=len(self.clips)
            self.clips.append({'name':f'{sid}/sprite','start':start,'count':1,'fps':1,'wrap':0,'loopStart':0})
        return self.cooked[key]

def _aspid_corpse_source(source,scene,actor):
    """`Corpse Spitter`: gravity .7, no collider (falls out of the scene). The
    guest removes it on its first landing instead."""
    components=list(_components(scene,actor['game_object']))
    deaths=[d for _,typ,d in components if typ=='EnemyDeathEffects']
    if len(deaths)!=1:raise ValueError('actor needs exactly one EnemyDeathEffects')
    death=deaths[0]
    if any(death[k] for k in ('isCorpseRecyclable','corpseFacesRight','lowCorpseArc','rotateCorpse')) or death['corpseFlingSpeed']!=15 \
            or death['corpseSpawnPoint']!={'x':0.,'y':0.,'z':0.}:
        raise ValueError('unsupported corpse launch')
    obj=source.ref(scene.file,death['corpsePrefab']);go=source.read(obj)
    if go['m_Name']!='Corpse Spitter':raise ValueError('unvalidated Aspid corpse identity')
    parts={}
    for ref in go['m_Component']:
        component=source.ref(obj.assets_file,ref['component']);typ=source.typename(component)
        if typ in parts:raise ValueError('duplicate corpse component')
        parts[typ]=(component,source.read(component))
    if any(k not in parts for k in ('Corpse','tk2dSprite','tk2dSpriteAnimator','Rigidbody2D','Transform')) or any(k in parts for k in ('BoxCollider2D','CircleCollider2D','ObjectBounce')):
        raise ValueError('unsupported Aspid corpse prefab')
    corpse=parts['Corpse'][1];body=parts['Rigidbody2D'][1]
    # `massless` is the source flag for a corpse without a collider.
    if not corpse['massless'] or any(corpse[k] for k in ('breaker','bigBreaker','chunker','deathStun','fungusExplode','goopExplode','hatcher','instantChunker','spineBurst','zomHive','resetRotation')):
        raise ValueError('unsupported special corpse')
    if body['m_BodyType']!=0 or body['m_LinearDamping']!=0 or abs(body['m_GravityScale']-.7)>1e-6 or body['m_Constraints']!=4:
        raise ValueError('unsupported corpse body')
    sprite=parts['tk2dSprite'][1];transform=parts['Transform'][1]
    if sprite['_color']!={'r':1.0,'g':1.0,'b':1.0,'a':1.0} or sprite['_scale']!={'x':1.0,'y':1.0,'z':1.0} or transform['m_LocalScale']!={'x':1.0,'y':1.0,'z':1.0}:
        raise ValueError('unsupported corpse scale/color')
    matrix=scene.world(scene.go_transform[actor['game_object']]);sx=abs(matrix[0][0]);sy=abs(matrix[1][1])
    anim=parts['tk2dSpriteAnimator'][1];library_o=source.ref(obj.assets_file,anim['library']);library=source.read(library_o)
    air=next(c for c in library['clips'] if c['name']=='Death Air')
    if (air['fps'],air['wrapMode'],len(air['frames']))!=(12,2,6):raise ValueError('unvalidated corpse clip timing')
    # Half-unit box standing in for the missing collider.
    bounds=[round(-.5*sx*65536),round(-.5*sy*65536),round(.5*sx*65536),round(.5*sy*65536)]
    return {'source':source.sid(obj),'library':source.sid(library_o),'library_object':library_o,'clips':[air,air],'scale':[sx,sy],'bounds':bounds,
            'spawn_offset':[0,0],'gravity':42*65536,'breaker':True,'smash_bounces':0,'remove_after_land':0,'fling_speed':15*65536,'bounce_factor':0,'land_delay_ticks':0,
            'limitations':['No source collider: removed on the first landing instead of falling out of the scene']}

def _acid_flyer_corpse_source(source,scene,actor):
    """`Corpse Acid Fly`: no Corpse component and an empty `corpse` FSM, so
    nothing lands it, smashes it or removes it. It is a permanent physics prop:
    a 0.91 circle, gravity 0.8, ObjectBounce 0.6, spun once by SpinSelfSimple,
    holding Death Air for good."""
    components=list(_components(scene,actor['game_object']))
    deaths=[d for _,typ,d in components if typ=='EnemyDeathEffects']
    if len(deaths)!=1:raise ValueError('actor needs exactly one EnemyDeathEffects')
    death=deaths[0]
    if any(death[k] for k in ('isCorpseRecyclable','corpseFacesRight','lowCorpseArc','rotateCorpse')) or death['corpseFlingSpeed']!=20 \
            or death['corpseSpawnPoint']!={'x':0.,'y':.5,'z':0.}:
        raise ValueError('unsupported corpse launch')
    obj=source.ref(scene.file,death['corpsePrefab']);go=source.read(obj)
    if go['m_Name']!='Corpse Acid Fly':raise ValueError('unvalidated Acid Flyer corpse identity')
    parts={}
    for ref in go['m_Component']:
        component=source.ref(obj.assets_file,ref['component']);typ=source.typename(component)
        if typ in parts:raise ValueError('duplicate corpse component')
        parts[typ]=(component,source.read(component))
    if any(k not in parts for k in ('tk2dSprite','tk2dSpriteAnimator','Rigidbody2D','CircleCollider2D','ObjectBounce','Transform','PlayMakerFSM')) \
            or any(k in parts for k in ('Corpse','BoxCollider2D')):
        raise ValueError('unsupported Acid Flyer corpse prefab')
    fsm=parts['PlayMakerFSM'][1]['fsm']
    if [(st['name'],len(st['transitions']),len(st['actionData']['actionNames'])) for st in fsm['states']]!=[('State 1',0,0)]:
        raise ValueError('unsupported Acid Flyer corpse FSM')
    body=parts['Rigidbody2D'][1];ob=parts['ObjectBounce'][1]
    if body['m_BodyType']!=0 or body['m_LinearDamping']!=0 or abs(body['m_GravityScale']-.8)>1e-6:
        raise ValueError('unsupported corpse body')
    if abs(ob['bounceFactor']-.6)>1e-6 or ob['speedThreshold']!=1 or any(ob[k] for k in ('playSound','playAnimationOnBounce','sendFSMEvent')):
        raise ValueError('unsupported corpse bounce')
    sprite=parts['tk2dSprite'][1];transform=parts['Transform'][1]
    if sprite['_color']!={'r':1.0,'g':1.0,'b':1.0,'a':1.0} or sprite['_scale']!={'x':1.0,'y':1.0,'z':1.0} or transform['m_LocalScale']!={'x':1.0,'y':1.0,'z':1.0}:
        raise ValueError('unsupported corpse scale/color')
    matrix=scene.world(scene.go_transform[actor['game_object']]);sx=abs(matrix[0][0]);sy=abs(matrix[1][1])
    circle=parts['CircleCollider2D'][1];off=circle['m_Offset'];r=circle['m_Radius']
    if circle['m_IsTrigger'] or abs(r-.91)>1e-6 or abs(off['x']+.08)>1e-6 or abs(off['y']+.09)>1e-6:raise ValueError('unsupported Acid Flyer corpse collider')
    bounds=[(off['x']-r)*sx,(off['y']-r)*sy,(off['x']+r)*sx,(off['y']+r)*sy]
    anim=parts['tk2dSpriteAnimator'][1];library_o=source.ref(obj.assets_file,anim['library']);library=source.read(library_o)
    air=next(c for c in library['clips'] if c['name']=='Death Air')
    if (air['fps'],air['wrapMode'],len(air['frames']))!=(30,6,1) or anim['defaultClipId']!=library['clips'].index(air) or not anim['playAutomatically']:
        raise ValueError('unvalidated corpse clip timing')
    return {'source':source.sid(obj),'library':source.sid(library_o),'library_object':library_o,'clips':[air,air],'scale':[sx,sy],'bounds':[round(v*65536)for v in bounds],
            'spawn_offset':[0,round(.5*65536)],'gravity':48*65536,'breaker':False,'smash_bounces':0,'remove_after_land':0,'fling_speed':20*65536,'bounce_factor':round(.6*65536),'land_delay_ticks':0,
            'limitations':['Circle body as its bounding box with no spin; it stays where it comes to rest, as the source never removes it',
                           'Corpse Steam is not presented']}

def append_corpse_art(source,scene,actors,atlas,frames,clips):
    cooker=_ClipCooker(source,atlas,frames,clips)
    from combat import ticks
    for actor in actors:
        if not actor['movement_supported']:continue
        record=corpse_source(source,scene,actor)
        if record is None:continue
        if record['breaker']:
            # `Corpse.Smash` plays Death Land where the body fell and hides it at the clip's end.
            record['remove_after_land']=ticks(len(record['clips'][1]['frames'])/record['clips'][1]['fps'])
        library_o=record.pop('library_object');selected=record.pop('clips');sx,sy=record['scale']
        tiled=record.pop('tiled',False)
        if record.pop('shared',False):cooker.share(library_o,selected,sx,sy)
        for kind,clip in zip(('air','land'),selected):
            record[kind+'_clip']=cooker.clip(record['library'],library_o,clip,sx,sy,tiled)
        actor['corpse']=record
    append_shot_art(source,actors,cooker)
    append_guard_art(source,actors,cooker)
    append_family_shot_art(source,scene,actors,cooker)

def append_family_shot_art(source,scene,actors,cooker):
    """The shot of an enemy family whose host/enemy_families.json row names a shot module (`"shot"`): that module checks the
    prefab and cooks its art (host/plant_turret.py)."""
    import importlib
    from enemy_family import MANIFEST
    for actor in actors:
        control=actor.get('movement_control',{})
        if not actor['movement_supported'] or control.get('kind')!='FsmActor':continue
        row=next(r for r in MANIFEST if r['name']==control['family'])
        if 'shot' in row:importlib.import_module(row['shot']).append_shot_art(source,scene,actor,cooker)

def append_shot_art(source,actors,cooker):
    """Pooled-projectile Idle/Impact clips at the prefab scale times the
    EnemyBullet scale; the source stretch and rotation are not cooked.

    Two families share this path because they share the pool: the Aspid's
    `Spitter Shot R` and the Blocker's `Shot Mawlek`. Both carry the same two
    clip names at the same timings, and each recognizer has already refused a
    prefab whose body or box the pool would get wrong."""
    for actor in actors:
        control=actor.get('movement_control',{})
        if not actor['movement_supported'] or control.get('kind')not in('Aspid','Blocker','FatFly'):continue
        shot=control['shot'];library_o=shot.pop('library_object');library=source.read(library_o)
        scale=shot['scale']
        for kind,name in (('shot','Idle'),('impact','Impact')):
            clip=next(c for c in library['clips'] if c['name']==name)
            actor[kind+'_clip']=cooker.clip(shot['library'],library_o,clip,scale,scale)

def generated_corpse(record):
    if record is None:return 'None'
    if any(k not in record for k in ('air_clip','land_clip','bounds','spawn_offset','bounce_factor')):raise ValueError('corpse source missing cooked art/geometry')
    if type(record['bounce_factor']) is not int or not 0<=record['bounce_factor']<=65536:
        raise ValueError('corpse bounce factor outside Q16 range')
    fields={k:record[k]for k in ('air_clip','land_clip','bounce_factor')}
    fields['fling_speed']=record.get('fling_speed',15*65536)
    fields['gravity']=record.get('gravity',48*65536)
    fields['breaker']=str(bool(record.get('breaker',False))).lower()
    fields['smash_bounces']=int(record.get('smash_bounces',0))
    fields['remove_after_land']=int(record.get('remove_after_land',0))
    fields['hold_ticks']=int(record.get('hold_ticks',0))
    fields.update({k:'['+','.join(map(str,record[k]))+']'for k in ('bounds','spawn_offset')})
    return 'Some(&hk_sim::CorpseSpec {'+','.join(f'{k}:{v}'for k,v in fields.items())+'})'

def append_grass_impact_art(source,scene,atlas,frames,clips):
    """Original shared Slash Impact clip family; static so bursts do not pin LRU slots."""
    from cook import tk_sprite,FOCAL,CAM_Z
    # Resolve through this scene's GrassCut, not an unrelated replacement prefab.
    grasses=[d for typ,d in scene.objects.values()if typ=='GrassCut'and d['m_Enabled']]
    if not grasses:return None
    refs={source.sid(source.ref(scene.file,d['cutEffectPrefab']))for d in grasses if d['cutEffectPrefab']['m_PathID']}
    if len(refs)!=1:raise ValueError('unvalidated mixed GrassCut impact prefabs')
    obj=source.ref(scene.file,next(d['cutEffectPrefab']for d in grasses if d['cutEffectPrefab']['m_PathID']))
    go=source.read(obj);components={}
    for ref in go['m_Component']:
        co=source.ref(obj.assets_file,ref['component']);components[source.typename(co)]=(co,source.read(co))
    if source.sid(obj)!='resources.assets:4006':raise ValueError('unvalidated grass impact source')
    animator=components['tk2dSpriteAnimator'][1];library_o=source.ref(obj.assets_file,animator['library']);library=source.read(library_o)
    color=components['tk2dSprite'][1]['_color']
    if color!={'r':1.,'g':1.,'b':1.,'a':1.}:raise ValueError('unsupported impact tint')
    textures={};collections={};images={};result=[]
    for name in ('Slash Impact 2','Slash Impact 1'):
        clip=next(c for c in library['clips']if c['name']==name)
        if (clip['fps'],clip['wrapMode'],len(clip['frames']))!=(30,2,5):raise ValueError('unvalidated impact clip duration')
        start=len(frames)
        for frame in clip['frames']:
            co=source.ref(library_o.assets_file,frame['spriteCollection']);sid=source.sid(co)
            if sid not in collections:collections[sid]=source.read(co)
            key=(sid,frame['spriteId'])
            if key not in images:
                image,box=tk_sprite(source,co.assets_file,collections[sid],frame['spriteId'],textures)
                # GrassCut source prefab scaleX0.6, scaleY1; sign applied on spawn.
                box=(box[0]*.6,box[1],box[2]*.6,box[3])
                tex=atlas.add(image,(box[2]-box[0])*FOCAL/-CAM_Z,(box[3]-box[1])*FOCAL/-CAM_Z,streamed=False)
                images[key]=(tex,box)
            tex,box=images[key];frames.append({'texture':tex,'box':box,'sprite':f'{sid}:{frame["spriteId"]}','event':frame})
        result.append(len(clips));clips.append({'name':f'{source.sid(library_o)}/{name}','start':start,'count':5,'fps':30,'wrap':2,'loopStart':0})
    return {'source':source.sid(obj),'clips':result,'ticks':10,'timeout_ticks':11,
            'limitations':['Variant choice uses deterministic source-object seed, not pooled Unity Chooser RNG',
                            'Serialized Anim1 name contains trailing newline; original clip family is preserved without claiming PlayMaker scheduling parity',
                            'GrassCut particles and bending remain separate work']}

# Breakable.Break's rigid fling, as a shared definition rather than the four
# Tutorial door sprites it was first written against. Every fragment in the 45
# admitted scenes flings at flingSpeed 10..17 and angleOffset -60, so those are
# the contract, not the room. breakables.rigid_fragment owns the body, bounce
# and spin side; this file owns the art and the solver's per-instance geometry.
FLING_SPEED=[10.,17.]
FLING_ANGLE_OFFSET=-60
# What the scene bank's fragment object can hold (tools/world_metadata.py
# KIND_FRAGMENT): the polygon is one 3..8 point path, the spin a signed six-bit
# count of halves, the start pose 1/64 degree.
FRAGMENT_MAX_POINTS=8
SPIN_HALF_RANGE=(-32,31)
POSE_STEPS=360*64
# SimpleRock turns against its own x speed at a constant, which its Start
# hard-codes (IL SimpleRock::FixedUpdate AddTorque(vx * -7.5)), and its sprite is
# one colour. The 44 pieces of that class share the tint below.
SIMPLE_ROCK_SPIN=-7.5
SIMPLE_ROCK_TINT=(.489,.51,.559)
# FinishingRigidBody: wait asleep, shrink, then SetActive(false); measured on all
# 70 parts, so a changed install fails loudly instead of running a stale timeline.
FINISHING_TIMELINE={'waitDuration':8.,'shrinkDuration':1.,'conclusion':0,'persistOffScreen':0}
def polygon_moment(points):
    """Mass-one uniform polygon centroid/moment; not native Rigidbody2D inertia."""
    area=cx=cy=moment=0.
    if not 3<=len(points)<=16:raise ValueError('door collider vertex budget')
    for (x,y),(u,v) in zip(points,points[1:]+points[:1]):
        cross=x*v-u*y;area+=cross/2;cx+=(x+u)*cross/6;cy+=(y+v)*cross/6
        moment+=cross*(x*x+x*u+u*u+y*y+y*v+v*v)/12
    if abs(area)<1e-8:raise ValueError('degenerate door polygon')
    center=[cx/area,cy/area];inertia=moment/area-sum(x*x for x in center)
    if inertia<=0:raise ValueError('invalid door polygon inertia')
    return center,inertia

def fragment_polygon(components):
    """The fragment's own collider as local points, box or polygon alike."""
    kind=next(typ for typ in components if typ.endswith('Collider2D'))
    collider=components[kind][1]
    offset=collider['m_Offset']
    if kind=='BoxCollider2D':
        x,y=collider['m_Size']['x']/2,collider['m_Size']['y']/2
        paths=[[(-x,-y),(x,-y),(x,y),(-x,y)]]
    elif kind=='PolygonCollider2D':
        paths=[[(p['x'],p['y'])for p in path]for path in collider['m_Points']['m_Paths']]
    else:
        raise ValueError(f'unsupported rigid fragment collider {kind}')
    if len(paths)!=1:raise ValueError('unsupported composite fragment collider')
    return [[x+offset['x'],y+offset['y']]for x,y in paths[0]]



def _tint_ok(color,simple_rock):
    if color=={'r':1.,'g':1.,'b':1.,'a':1.}:return True
    return simple_rock and color['a']==1. and all(abs(color[k]-v)<2e-3 for k,v in zip('rgb',SIMPLE_ROCK_TINT))

def fragment_geometry(components,matrix,local_z):
    """What the guest solver needs of one rigid part that does not come from its art.

    `components` maps type to (id, data); `matrix` is the part's world transform
    (2x2 or larger, row major); `local_z` its own authored rotation about Z in
    degrees. Classifies the part by the spin behaviour it carries (the IL is in
    hk-debris/PLAN.md):
      SpinSelf        random start rotation, AddTorque(vx * spinFactor)
      SimpleRock      random start rotation, AddTorque(vx * -7.5), tinted, finishing
      SpinSelfSimple  authored start rotation, AddTorque(-vx * spinFactor)
      neither         authored start rotation, no torque
    Raises ValueError, naming the reason, for what the solver cannot hold.
    """
    import math
    if 'SpinSelf' in components and ('SpinSelfSimple' in components or 'SimpleRock' in components):
        raise ValueError('fragment carries two spin behaviours')
    renderer=components['SpriteRenderer'][1]
    if renderer['m_FlipX'] or renderer['m_FlipY']:raise ValueError('unsupported fragment sprite color/reflection')
    simple_rock='SimpleRock' in components
    if not _tint_ok(renderer['m_Color'],simple_rock):raise ValueError('unsupported fragment sprite color/reflection')
    if 'SpinSelf' in components:coefficient,random_start=components['SpinSelf'][1]['spinFactor'],True
    elif simple_rock:coefficient,random_start=SIMPLE_ROCK_SPIN,True
    elif 'SpinSelfSimple' in components:coefficient,random_start=-components['SpinSelfSimple'][1]['spinFactor'],False
    else:coefficient,random_start=0.,False
    spin_half=round(coefficient*2)
    if abs(coefficient*2-spin_half)>1e-6 or not SPIN_HALF_RANGE[0]<=spin_half<=SPIN_HALF_RANGE[1]:
        raise ValueError(f'unsupported fragment spin {coefficient}')
    finishing='FinishingRigidBody' in components
    if finishing:
        data=components['FinishingRigidBody'][1]
        if any(data[k]!=v for k,v in FINISHING_TIMELINE.items()):raise ValueError('unmeasured fragment finishing timeline')
    columns=(math.hypot(matrix[0][0],matrix[1][0]),math.hypot(matrix[0][1],matrix[1][1]))
    if not all(.5<=c<=2 for c in columns):raise ValueError('unsupported fragment world scale')
    mirrored=matrix[0][0]*matrix[1][1]-matrix[0][1]*matrix[1][0]<0
    sx,sy=(-columns[0] if mirrored else columns[0]),columns[1]
    points=fragment_polygon(components)
    if len(points)>FRAGMENT_MAX_POINTS:raise ValueError(f'fragment polygon over {FRAGMENT_MAX_POINTS} points')
    center,_=polygon_moment(points)
    _,inertia=polygon_moment([[x*sx,y*sy]for x,y in points])
    return {'spin_half':spin_half,'random_start':random_start,'finishing':finishing,'tint':simple_rock,
        'scale':[round(sx*65536),round(sy*65536)],'centroid':[round(v*65536)for v in center],
        'polygon':[[round(v*65536)for v in p]for p in points],'inertia_estimate':inertia,
        'inv_inertia':round(65536/inertia),'start_pose':round((local_z%360)*64)%POSE_STEPS}


# BreakablePoleSimple's top (host/breakables.py pole_sources): BreakablePoleTopLand, Rigidbody2D, SpinSelf and an
# ObjectBounce on the top, its sprite on its one child at the identity. Measured on all 93 live poles of the admitted
# scenes: mass 1, gravity 1, bounce 0.5, SpinSelf -7.5, one box collider. The guest launches it with the pole's own
# rule (debris.rs `Spec::pole`): speed 20 at 40..60 degrees, mirrored for a hit from the right; no angle offset.
POLE_TOP_BODIES=((0,1.0,0.05,1.0,0),)
def pole_top_components(scene,gid):
    """The pole top's components for `fragment_geometry`, its child's SpriteRenderer folded in."""
    from breakables import RIGID_BOUNCE_FACTORS,_close
    components={typ:(i,d)for i,typ,d in _components(scene,gid)}
    for need in ('Rigidbody2D','SpinSelf','ObjectBounce','BreakablePoleTopLand'):
        if need not in components:raise ValueError(f'pole top without {need}')
    if 'SpriteRenderer' in components:raise ValueError('pole top with its own sprite')
    body=components['Rigidbody2D'][1]
    fields=(body['m_BodyType'],body['m_Mass'],round(body['m_AngularDamping'],4),round(body['m_GravityScale'],4),body['m_Constraints'])
    if body['m_UseAutoMass'] or body['m_LinearDamping'] or not any(all(_close(a,b)for a,b in zip(fields,v))for v in POLE_TOP_BODIES):
        raise ValueError(f'unmeasured pole top body {fields}')
    if not any(_close(components['ObjectBounce'][1]['bounceFactor'],v)for v in RIGID_BOUNCE_FACTORS):
        raise ValueError('unmeasured pole top bounce')
    tid=scene.go_transform[gid]
    children=[t for t in scene.transforms.values() if t['m_Father']['m_PathID']==tid]
    if len(children)!=1:raise ValueError('pole top needs one child')
    child=children[0]
    if child['m_LocalPosition']!={'x':0.,'y':0.,'z':0.} or child['m_LocalScale']!={'x':1.,'y':1.,'z':1.} \
            or abs(child['m_LocalRotation']['z'])>1e-6:
        raise ValueError('pole top sprite is not at the identity')
    renderers=[(i,d)for i,typ,d in _components(scene,child['m_GameObject']['m_PathID'])if typ=='SpriteRenderer']
    if len(renderers)!=1 or not renderers[0][1]['m_Enabled']:raise ValueError('pole top child needs one sprite')
    components['SpriteRenderer']=renderers[0]
    return components


def fragment_records(source,scene,atlas,frames,refusals=None,bounds=None):
    """Every rigid Breakable fragment of the owners in `bounds` (a region's interaction bounds; the whole scene when None).

    Reproduces Breakable.Break's FlingObject path for any instance matching the
    shared definition in breakables.rigid_fragment, not the four Tutorial door
    sprites this was first written against. A part the solver has not been shown
    is a recorded refusal for its owner, never a fragment quietly left out.
    The region filter is the one `breakables` itself uses, so a region cooks art
    and frames for exactly the owners it can break.
    """
    from cook import native_sprite,FOCAL,CAM_Z
    from breakables import breakable_sources,rigid_fragment
    import math
    file=Path(scene.file.name).name
    textures={};records=[];errors=[];refusals=refusals if refusals is not None else []
    owners=breakable_sources(scene,bounds,errors=errors,contract=False)
    if file=='level37':
        # Crossroads Sign Post is an FSM, not a Breakable component. Its
        # FlingObjects action detaches five SpinSelf children. The sign's
        # persistence lives in PlayerData. Only the debris map uses id 127.
        from breakables import collider_polygons
        if (scene.gos[114]['m_Name']!='Crossroads Sign Post'
                or scene.gos[115]['m_Name']!='Debris' or scene.ancestor_gos(115)[0]!=114
                or any(o['state_index']==127 for o in owners)):
            raise ValueError('Crossroads Sign Post debris owner changed')
        typ,trigger=scene.objects[3043]
        points=collider_polygons(scene,114,typ,trigger)[0]
        x,y=zip(*points)
        if not bounds or (max(x)>=bounds[0] and min(x)<=bounds[2]
                          and max(y)>=bounds[1] and min(y)<=bounds[3]):
            parts=sorted(t['m_GameObject']['m_PathID'] for t in scene.transforms.values()
                         if t['m_Father']['m_PathID']==scene.go_transform[115])
            if parts!=[108,109,110,112,113]:
                raise ValueError('Crossroads Sign Post debris changed')
            owners.append({'source':'level37:4664','state_index':127,'mender':True,
                           'fling_speed':FLING_SPEED,'angle_offset':0,
                           'debris':[{'game_object':f'level37:{g}','position':scene.point(g)} for g in parts]})
    for owner in owners:
        selected=[]
        for part in owner['debris']:
            gid=int(part['game_object'].split(':')[-1]);components={typ:(i,d)for i,typ,d in _components(scene,gid)}
            try:
                if part.get('pole'):
                    components=pole_top_components(scene,gid)
                elif rigid_fragment(scene,gid) is None:
                    if owner.get('mender'):raise ValueError('Crossroads Sign Post piece is not rigid')
                    continue
                elif owner['fling_speed']!=FLING_SPEED or round(owner['angle_offset'])!=(0 if owner.get('mender') else FLING_ANGLE_OFFSET):
                    raise ValueError(f"unmeasured fling {owner['fling_speed']} at {owner['angle_offset']}")
                rid,renderer=components['SpriteRenderer'];obj=source.ref(scene.file,renderer['m_Sprite']);sid=source.sid(obj)
                transform=scene.transforms[scene.go_transform[gid]];q=transform['m_LocalRotation']
                if abs(q['x'])>1e-6 or abs(q['y'])>1e-6:raise ValueError('fragment rotated about X or Y')
                local_z=math.degrees(2*math.atan2(q['z'],q['w']))
                matrix=scene.world(scene.go_transform[gid])
                geometry=fragment_geometry(components,matrix,local_z)
            except ValueError as error:
                if owner.get('mender'):raise
                refusals.append({'owner':owner['source'],'part':part['game_object'],'reason':str(error)});continue
            sx,sy=geometry['scale'][0]/65536,geometry['scale'][1]/65536
            key=(sid,sx,sy)
            if key not in textures:
                image,box=native_sprite(obj)
                tex=atlas.add(image,(box[2]-box[0])*abs(sx)*FOCAL/-CAM_Z,(box[3]-box[1])*abs(sy)*FOCAL/-CAM_Z,streamed=False)
                textures[key]=len(frames)
                frames.append({'texture':tex,'box':box,'sprite':sid,'event':{'source':'Breakable debris/SpinSelf'}})
            selected.append({'source':f'{file}:{rid}','game_object':part['game_object'],'sprite':sid,'door_source':owner['source'],
                'door_state':owner['state_index'],'frame':textures[key],'origin':[round(v*65536)for v in part['position'][:2]],
                **geometry,'angle_offset':round(owner['angle_offset']),'pole':bool(part.get('pole')),
                'z':part['position'][2],'order':renderer['m_SortingOrder'],'layer':renderer['m_SortingLayer'],
                'limitations':['Uniform-polygon inertia and 50Hz approximation are not verified Unity native physics',
                    'Source ObjectBounce cache/threshold/reflection and sleep are implemented; contact manifold/inertia/friction remain fixed-point native-physics approximations',
                    'Deterministic RNG differs from Unity; SimpleRock.OnTriggerEnter nail knock is not ported']})
        records.extend(selected)
    return sorted(records,key=lambda p:(-p['z'],p['layer'],p['order'],p['source']))


def append_door_debris_art(source,scene,atlas,frames,refusals=None,bounds=None):
    """Cooked rigid fragments for the owners of this region; see fragment_records.

    `refusals` receives one {owner, part, reason} per part left out, so a caller
    can report them rather than let a refused part look never authored."""
    return fragment_records(source,scene,atlas,frames,refusals,bounds)
