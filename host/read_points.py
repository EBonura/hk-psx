"""Cook original tablet triggers, localized pages and a tiny original-font strip."""
import base64, hashlib, io, json, math, re, shutil, struct, subprocess
from pathlib import Path
import xml.etree.ElementTree as ET
from source import Source, ROOT
from scene import Scene
from breakables import _components, collider_polygons
from focus import action_fields


def language_sheet(source, name):
    # Derive the installed reader's key rather than distributing it or retail text.
    import dnfile
    from dncil.cil.body.reader import read_method_body_from_bytes
    assembly=source.directory/'Managed/Assembly-CSharp.dll'
    pe=dnfile.dnPE(str(assembly));typ=next(t for t in pe.net.mdtables.TypeDef.rows if str(t.TypeName)=='StringEncrypt')
    methods={str(m.row.Name):m.row for m in typ.MethodList};keys=[]
    for i in read_method_body_from_bytes(pe.get_data(methods['.cctor'].Rva,100000)).instructions:
        if i.opcode.name=='ldstr':keys.append(pe.net.user_strings.get(i.operand.rid).value.encode('utf8'))
    body=read_method_body_from_bytes(pe.get_data(methods['DecryptData'].Rva,100000));settings={};ctor=None
    for n,i in enumerate(body.instructions):
        if i.opcode.name in ('newobj','callvirt'):
            row=pe.net.mdtables.tables[i.operand.table].rows[i.operand.rid-1]
            if i.opcode.name=='newobj':ctor=str(row.Class.row.TypeNamespace)+'.'+str(row.Class.row.TypeName)
            if str(row.Name) in ['set_Mode','set_Padding']:settings[str(row.Name)]=body.instructions[n-1].opcode.name
    if len(keys)!=1 or len(keys[0])!=32 or ctor!='System.Security.Cryptography.RijndaelManaged' or settings!={'set_Mode':'ldc.i4.2','set_Padding':'ldc.i4.2'}:
        raise ValueError('Unrecognized installed language reader')
    f=source.file('resources.assets');matches=[o for o in f.objects.values() if o.type.name=='TextAsset' and o.read().m_Name==name]
    if len(matches)!=1:raise ValueError('Ambiguous source language sheet')
    obj=matches[0];raw=base64.b64decode(source.read(obj)['m_Script'],validate=True)
    openssl=shutil.which('openssl')
    if not openssl:raise ValueError('OpenSSL is required to read the installed language sheet')
    xml=subprocess.run([openssl,'enc','-d','-aes-256-ecb','-K',keys[0].hex()],input=raw,capture_output=True,check=True).stdout
    entries={e.attrib['name']:e.text or '' for e in ET.fromstring(xml)}
    return entries,{'source':source.sid(obj),'sha256':hashlib.sha256(obj.get_raw_data()).hexdigest(),
                    'reader_sha256':hashlib.sha256(assembly.read_bytes()).hexdigest()}


GLYPH_U0=4


def font_advances_cooked():
    """The glyph advances of ASCII 32..126 that hk-cook dialogue-art cooked with the strip."""
    metrics=json.loads((ROOT/'data/font-metrics.json').read_text())
    advances=metrics['advances']
    if len(advances)!=95 or not all(1<=a<=13 for a in advances):raise ValueError('data/font-metrics.json has no usable advances')
    return advances


def wrap_page(text, advances, width=272, lines_per_page=8, icon_advance=None):
    """`icon_advance`: the text may hold controller icon tokens (characters 14 to 31, menus_text.pad_token),
    each that many pixels wide; without it a control character is refused as before."""
    text=text.replace('<br>','\n').replace('’',"'").replace('‘',"'").replace('“','"').replace('”','"')
    if '<' in text or '>' in text or any(ord(c)>126 or (ord(c)<32 and c!='\n' and (icon_advance is None or ord(c)<14)) for c in text):
        raise ValueError('Unsupported tablet text markup/character')
    if icon_advance is not None:
        glyphs=advances
        class _Advances:
            def __getitem__(self,i):return icon_advance if i<0 else glyphs[i]
        advances=_Advances()
    lines=[]
    for para in text.split('\n'):
        line=''
        # Split at spaces alone when the text holds icon tokens: characters 28 to 31 are space to str.split().
        for word in (para.split() if icon_advance is None else [w for w in para.split(' ') if w]):
            candidate=(line+' '+word).strip()
            if sum(advances[ord(c)-32] for c in candidate)>width:
                if not line:raise ValueError('Tablet word exceeds panel width')
                lines.append(line);line=word
                if sum(advances[ord(c)-32] for c in line)>width:raise ValueError('Tablet word exceeds panel width')
            else:line=candidate
        lines.append(line)
    while lines and not lines[-1]:lines.pop()
    return [lines[i:i+lines_per_page] for i in range(0,len(lines),lines_per_page)] or [[]]


# A door whose room is not on the disc. The source's own locked doors are the
# model: Dirtmouth's `Jiji Door` (Conversation Control) keeps door_jiji's
# collider off, shows an Inspect prompt and, with no Simple Key, opens a
# dialogue box on `Prompts` JIJI_DOOR_NOKEY. Doors the source locks keep their
# own prompt and line. A door the source would simply open (its Door Control
# loads a room that is not on the disc) is left shut: no prompt and no text,
# the way the original presents a door that cannot be entered (Dirtmouth's
# door_sly before the rescue). The port writes no words of its own here.
LOCKED_DOORS={'door_jiji':('Inspect','JIJI_DOOR_NOKEY'),'door_tram':('Inspect','TRAM_DOOR_NOPASS')}
SHUT_DOORS=[]


def door_points(source,advances):
    report=json.loads((ROOT/'data/regions.json').read_text())
    on_disc={s['scene_name'] for s in report['scenes']};prompts=None;points=[];scenes={}
    SHUT_DOORS.clear()
    for scene in report['scenes']:
        for gate in scene['gates']:
            name=gate['name'];control=gate.get('door_control')
            # Door Control's own target, which is what a door actually loads
            # (Crossroads_01's well door serializes another).
            if (not name.startswith('door') or 'dreamReturn' in name or not gate['enabled'] or control is None
                    or control['target_scene'] in on_disc or 'trigger_bounds' not in gate):
                continue
            sc=scenes.get(scene['file']) or scenes.setdefault(scene['file'],Scene(source,scene['file']))
            pid=int(gate['source'].split(':')[1]);data=source.read(sc.file.objects[pid])
            gid=data['m_GameObject']['m_PathID'] if 'm_GameObject' in data else pid
            children=[sc.transforms[v['m_PathID']]['m_GameObject']['m_PathID'] for v in sc.transforms[sc.go_transform[gid]]['m_Children']]
            markers=[c for c in children if sc.gos[c]['m_Name']=='Prompt Marker']
            if len(markers)!=1:raise ValueError(f'{scene["scene_name"]} {name}: no single Prompt Marker')
            if name not in LOCKED_DOORS:
                SHUT_DOORS.append({'scene':scene['scene_name'],'door':name,'target':control['target_scene'],'source':gate['source']})
                continue
            label,key=LOCKED_DOORS[name]
            if prompts is None:prompts,_=language_sheet(source,'EN_Prompts')
            text=prompts[key]
            x0,y0,x1,y1=gate['trigger_bounds']
            points.append({'source':gate['source'],'scene':scene['scene_id'],'polygon':[[x0,y0],[x1,y0],[x1,y1],[x0,y1]],
                           'marker':sc.point(markers[0])[:2],'key':key or name,'label':label,
                           'pages':wrap_page(text,advances),'door':name,'target':control['target_scene']})
    return points


# Signs and tablets read through the `inspect_region` FSM (Greenpath's lore tablets, the
# pilgrim's sign, the map shop's notice). The Knight enters its trigger, the prompt shows the
# FSM's `Prompt Name`, UP opens `Game Text Convo` of `Game Text Sheet`. Only the Lore Tablets
# sheet is cooked: the other users of this FSM in the admitted scenes are NPC hands with their
# own conditions (the Hunter's `Listen`), which are not tablets.
REGION_STATES=('Idle','In Range','Can Talk?','Take Control','Box Up','Read','Convo End')


def hidden_by(sc, gid):
    """The need number (host/world.py GATE_NEEDS, one-based; 0 none) under which a sign the fresh save shows is hidden.

    A building swap (`Check Opened` on Town's Mappers_house) turns its `closed` child on and `open` off on a fresh save
    and the other way round once its field is set, so a sign under `closed` ("For all your mapping supplies, we will be
    opening soon") goes away when the shop opens. host/activation.py records the fresh-save branch as an `activates`
    row named `parent/child`; a sign below that child is hidden while the row's field is set.
    """
    from world import GATE_NEEDS
    chain=[gid]+sc.ancestor_gos(gid);names=[sc.gos[a]['m_Name'] for a in chain]
    paths={f'{parent}/{child}' for child,parent in zip(names,names[1:])}
    rows=[r for r in sc.gates.activates if '/' in r['object'] and r['object'] in paths]
    if not rows:return 0
    fields={r['field'] for r in rows}
    if len(fields)!=1 or next(iter(fields)) not in GATE_NEEDS:
        raise ValueError(f'{names[0]}: shown by {sorted(fields)}, which GATE_NEEDS does not number alone')
    return GATE_NEEDS.index(next(iter(fields)))+1


def region_points(source,advances,entries):
    report=json.loads((ROOT/'data/regions.json').read_text());points=[];skipped=[]
    for scene in report['scenes']:
        sc=Scene(source,scene['file'])
        for ident,(kind,t) in sc.objects.items():
            if kind!='PlayMakerFSM' or t['fsm'].get('name')!='inspect_region':continue
            fsm=t['fsm'];gid=t['m_GameObject']['m_PathID']
            variables={v['name']:v['value'] for v in fsm['variables']['stringVariables']}
            if not sc.active(gid):continue
            if variables.get('Game Text Sheet')!='Lore Tablets':
                skipped.append(f"{scene['scene_name']}:{sc.gos[gid]['m_Name']}:{variables.get('Game Text Sheet')}");continue
            states={st['name']:st for st in fsm['states']}
            if not all(n in states for n in REGION_STATES):raise ValueError('Unknown inspect_region states')
            def actions(name):
                d=states[name]['actionData'];return [(n.rsplit('.',1)[-1],action_fields(d,i)) for i,n in enumerate(d['actionNames']) if d['actionEnabled'][i]]
            if [n for n,_ in actions('In Range')].count('ListenForUp')!=1:raise ValueError('Unknown inspect_region input contract')
            if [n for n,_ in actions('Read')][:1]!=['CallMethodProper']:raise ValueError('Unknown inspect_region dispatch')
            colliders=[(i,k,c) for i,k,c in _components(sc,gid) if k=='BoxCollider2D' and c['m_Enabled'] and c['m_IsTrigger']]
            if len(colliders)!=1:raise ValueError('Unknown inspect_region trigger')
            ci,ck,ct=colliders[0];polys=collider_polygons(sc,gid,ck,ct)
            if len(polys)!=1:raise ValueError('Unknown inspect_region trigger shape')
            transform=sc.transforms[sc.go_transform[gid]]
            markers=[sc.transforms[v['m_PathID']]['m_GameObject']['m_PathID'] for v in transform['m_Children'] if sc.gos[sc.transforms[v['m_PathID']]['m_GameObject']['m_PathID']]['m_Name']=='Prompt Marker']
            if len(markers)!=1:raise ValueError('Unknown inspect_region prompt marker')
            key=variables['Game Text Convo']
            pages=[wrapped for page in entries[key].split('<page>') for wrapped in wrap_page(page,advances)]
            if not 1<=len(pages)<=8:raise ValueError(f'{key}: tablet page budget exceeded')
            if any(sum(len(line.replace(' ','')) for line in page)+len('X:NextO:Close')>384 for page in pages):
                raise ValueError(f'{key}: tablet glyph packet budget exceeded')
            points.append({'source':source.sid(sc.file.objects[ident]),'source_sha256':hashlib.sha256(sc.file.objects[ident].get_raw_data()).hexdigest(),
                           'collider':source.sid(sc.file.objects[ci]),'scene':scene['scene_id'],'polygon':polys[0],
                           'marker':sc.point(markers[0])[:2],'key':key,'label':variables['Prompt Name'],'pages':pages,
                           'hidden_by':hidden_by(sc,gid)})
    print('inspect_region: cooked',sorted(p['key'] for p in points),'skipped',skipped)
    return points


def cook():
    source=Source();sc=Scene(source,'level6');entries,sheet=language_sheet(source,'EN_Lore Tablets')
    f=source.file('resources.assets');font_obj=next(o for o in f.objects.values() if o.type.name=='Font' and o.read().m_Name=='Perpetua')
    # The glyph strip and its advances are cooked by hk-cook dialogue-art (host/hk-cook/src/font_strip.rs):
    # anti-aliased Perpetua at the PS1 size, one baseline, advances rounded to the pixel.
    advances=font_advances_cooked()
    if len((ROOT/'data/read_font.hk').read_bytes())!=12832:raise ValueError('data/read_font.hk is not the 12832 byte font image')
    points=[]
    for ident,(kind,t) in sc.objects.items():
        if kind!='PlayMakerFSM':continue
        fsm=t['fsm'];variables={v['name']:v['value'] for v in fsm['variables']['stringVariables']}
        if variables.get('Sheet Name')!='Lore Tablets':continue
        gid=t['m_GameObject']['m_PathID']
        if not sc.active(gid):continue
        key=variables['Convo Name'];states={st['name']:st for st in fsm['states']}
        def actions(name):
            d=states[name]['actionData'];return [(n.rsplit('.',1)[-1],action_fields(d,i)) for i,n in enumerate(d['actionNames']) if d['actionEnabled'][i]]
        listens=[v for n,v in actions('In Range') if n=='ListenForUp']
        if len(listens)!=1 or listens[0]['wasPressed']!='UP PRESSED' or listens[0]['isPressed']:
            raise ValueError('Unknown tablet input contract')
        methods=[v['methodName']['value'] for n,v in actions('Can Inspect?') if n=='CallMethodProper']
        if methods!=['CanInput']+['GetState']*6:raise ValueError('Unknown tablet eligibility contract')
        calls=[v for n,v in actions('Send Text') if n=='CallMethodProper']
        if len(calls)!=1 or calls[0]['methodName']['value']!='StartConversation':raise ValueError('Unknown dialogue dispatch')
        colliders=[(i,k,c) for i,k,c in _components(sc,gid) if k=='BoxCollider2D' and c['m_Enabled'] and c['m_IsTrigger']]
        if len(colliders)!=1:raise ValueError('Unknown tablet trigger')
        ci,ck,ct=colliders[0];polys=collider_polygons(sc,gid,ck,ct)
        if len(polys)!=1:raise ValueError('Unknown tablet trigger shape')
        transform=sc.transforms[sc.go_transform[gid]]
        markers=[sc.transforms[v['m_PathID']]['m_GameObject']['m_PathID'] for v in transform['m_Children'] if sc.gos[sc.transforms[v['m_PathID']]['m_GameObject']['m_PathID']]['m_Name']=='Prompt Marker']
        if len(markers)!=1:raise ValueError('Unknown prompt marker')
        label=next(v['setValue']['value'] for n,v in actions('Init') if n=='SetFsmString')
        pages=[wrapped for page in entries[key].split('<page>') for wrapped in wrap_page(page,advances)]
        if not 1<=len(pages)<=8:raise ValueError('Tablet page budget exceeded')
        if any(sum(len(line.replace(' ','')) for line in page)+len('X:NextO:Close')>384 for page in pages):
            raise ValueError('Tablet glyph packet budget exceeded')
        points.append({'source':source.sid(sc.file.objects[ident]),'source_sha256':hashlib.sha256(sc.file.objects[ident].get_raw_data()).hexdigest(),
                       'collider':source.sid(sc.file.objects[ci]),'scene':0,'polygon':polys[0],
                       'marker':sc.point(markers[0])[:2],'key':key,'label':label,'pages':pages})
    if len(points)!=3:raise ValueError('Expected three supported Tutorial tablets')
    points+=region_points(source,advances,entries)
    points+=door_points(source,advances)
    out=['// Generated from the local Windows source.','pub static POINTS:&[ReadPoint]=&[']
    for p in sorted(points,key=lambda p:(p['scene'],p['key'])):
        poly=','.join('['+','.join(str(round(v*65536)) for v in xy)+']' for xy in p['polygon'])
        marker=','.join(str(round(v*65536)) for v in p['marker'])
        pages=','.join('&['+','.join(json.dumps(line) for line in page)+']' for page in p['pages'])
        out.append('ReadPoint{scene:'+str(p['scene'])+',source_id:'+p['source'].split(':')[1]+',polygon:&['+poly+'],marker:['+marker+'],pages:&['+pages+'],label:'+json.dumps(p['label'])+',hidden_by:'+str(p.get('hidden_by',0))+'},')
    out.extend(['];','pub const ADVANCES:[u8;95]=['+','.join(map(str,advances))+'];'])
    (ROOT/'data/read_points.rs').write_text('\n'.join(out)+'\n')
    audit=ROOT/'.hkpsx/read-points';audit.mkdir(exist_ok=True)
    (audit/'provenance.json').write_text(json.dumps({'points':points,'sheet':sheet,'font_source':source.sid(font_obj),'font_sha256':hashlib.sha256(font_obj.get_raw_data()).hexdigest(),
      'outputs':{name:hashlib.sha256((ROOT/'data'/name).read_bytes()).hexdigest() for name in ['read_points.rs','read_font.hk']},
      'shut_doors':SHUT_DOORS,
      'adaptations':['Doors whose room is not on the disc are shut (no prompt, no text); see shut_doors','Bounded static page layout at320x240','Cross advances, Circle closes','Original hero alignment/turn animation, dialogue sounds and Focus-specific prompt art remain unimplemented']},indent=2)+'\n')
    print('Cooked',sum(1 for p in points if 'door' not in p),'original tablet interactions and',sum(1 for p in points if 'door' in p),'locked doors;',len(SHUT_DOORS),'shut doors;',sum(len(p['pages']) for p in points),'pages; font image 12832 bytes')

if __name__=='__main__':cook()
