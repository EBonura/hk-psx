"""Hierarchy transforms and original scene records, independent of PS1 packing.

A room the original additively loads a second scene into is read as one scene
here. `SceneAdditiveLoadConditional.Start` picks that scene from a PlayerData
bool, and the port answers the bool once from `SetupNewPlayerData`, the same way
activation.py answers the load-time gates. Crossroads_10 is the only admitted
scene with such a loader today, and what it loads (`Crossroads_10_boss`) is not
a room: it has no tilemap, so tools/cook_scene_pack.py derives no envelope for
it, and its objects, the arena floor included, stand inside Crossroads_10's own
envelope. It is content merged into the room, not a scene of its own. It
loads only while the bool keeps its fresh-save value (`Crossroads_10_boss`
while `falseKnightDefeated` is false); `load_gate` names the bool and that
value for its objects.

With HK_POST_BOSS_SCENES=1 (a dev switch, off by default) a loader's
alternative scene (`altSceneNameToLoad`, what the room loads once the bool
flips) is merged as well, for its enemies only: every GameObject of it that is
not an enemy (a HealthManager), above one or below one is left out, and the
enemies are kept whatever the scene's own load-time gates answer on a fresh
save, since the scene only loads after the bool flips. `after_flag` names the
bool such an object waits for. Rust twin: host/hk-unity/src/scene.rs.
"""
import hashlib,inspect,math,os,pickle,sys
from functools import lru_cache
from pathlib import Path
from activation import Gates, fresh_save_bool, _fresh_save
# Both files number their serialized objects from 1, so a merged scene shifts
# the additive file's ids by this to get one id space. `Scene.sid` still reports
# an object under the file it was really serialized in, so a record points at
# something a source tool can open.
ADDITIVE_ID_BASE=100000

def post_boss_scenes():
    """The HK_POST_BOSS_SCENES dev switch (module docstring)."""
    return os.environ.get('HK_POST_BOSS_SCENES')=='1'

@lru_cache(None)
def _build_settings(source):
    """BuildSettings scene name to level file, with its order assertion."""
    settings=next(o for o in source.file('globalgamemanagers').objects.values() if o.type.name=='BuildSettings')
    files={p.rsplit('/',1)[-1][:-len('.unity')]:f'level{i}' for i,p in enumerate(source.read(settings)['scenes'])}
    if files.get('Town')!='level7':raise ValueError('BuildSettings scene order changed')
    return files

def retarget(tree,id_base,externals):
    """Move one additive object's references into the merged id space.

    A PPtr whose m_FileID is 0 names an object in its own file, so it takes the
    same shift that object's id takes. A PPtr into an external names the file by
    index into *that file's* externals list, and the merged list is a different
    order, so the index is remapped rather than carried over.
    """
    if isinstance(tree,dict):
        if len(tree)==2 and 'm_PathID' in tree and 'm_FileID' in tree:
            if tree['m_PathID']:
                if tree['m_FileID']:tree['m_FileID']=externals[tree['m_FileID']]
                else:tree['m_PathID']+=id_base
            return
        for value in tree.values():retarget(value,id_base,externals)
    elif isinstance(tree,list):
        for value in tree:retarget(value,id_base,externals)

_RETAIL_STAMP={}


def _retail_stamp(directory):
    """Name, size and modification time of every file of the retail data directory: any change
    to the install changes it (the build driver separately hashes every byte before a cook)."""
    key=str(directory)
    if key not in _RETAIL_STAMP:
        digest=hashlib.sha256()
        for path in sorted(Path(directory).rglob('*')):
            if path.is_file():
                info=path.stat();digest.update(f'{path.relative_to(directory)}|{info.st_size}|{info.st_mtime_ns}\n'.encode())
        _RETAIL_STAMP[key]=digest.hexdigest()
    return _RETAIL_STAMP[key]


def read_objects(source,file):
    """Every object of one retail file but its Meshes, in file order, as (path_id, typename, tree)
    or, for one that failed to read, (None, None, error record): what Scene._read reads, kept on disk (scene-read under the cook memo, host/quantize.py
    memo_root) because reading MonoBehaviours through UnityPy's Python reader is most of what
    an asset script or a region worker spends loading a scene (geo.py: 107 of 150 s), and loading
    the pickled answer is about fifteen times faster. The key is the whole retail install's stamp,
    the file's name, host/source.py, this function's code, the locked packages and the Python
    version; the trees come back as fresh objects every time."""
    from quantize import memo_root
    root=memo_root()
    key=None
    if root is not None:
        digest=hashlib.sha256(b'HKSR1')
        digest.update(_retail_stamp(source.directory).encode());digest.update(file.name.encode())
        digest.update((Path(__file__).resolve().parent/'source.py').read_bytes())
        digest.update(inspect.getsource(read_objects).encode())
        digest.update((Path(__file__).resolve().parent/'requirements.lock').read_bytes())
        digest.update(sys.version.encode())
        key=digest.hexdigest();path=root/'scene-read'/key[:2]/key
        try:
            with path.open('rb') as stream:found=pickle.load(stream)
            try:os.utime(path)
            except OSError:pass
            return found
        except (OSError,EOFError,pickle.UnpicklingError):pass
    entries=[]
    for o in list(file.objects.values()):
        # Standalone Mesh payloads are resolved from their renderer/filter
        # references. Particle payloads are safe now that each scene runs in
        # a fresh isolated worker and must remain available to system passes.
        if o.type.name=='Mesh':continue
        try:entries.append((o.path_id,source.typename(o),source.read(o)))
        except Exception as ex:entries.append((None,None,{'id':source.sid(o),'type':source.typename(o),'error':str(ex)}))
    if key is not None:
        try:data=pickle.dumps(entries,protocol=5)
        except (pickle.PicklingError,TypeError,AttributeError):return entries
        path.parent.mkdir(parents=True,exist_ok=True)
        temp=path.with_name(f'{key}.{os.getpid()}.tmp');temp.write_bytes(data);temp.replace(path)
        return pickle.loads(data)
    return entries


class MergedFile:
    """A room's assets file with an additively loaded scene folded into it.

    `Source.ref` reads exactly two things from a file: `objects[path_id]` and
    `externals[file_id-1].path`. This provides both over the merged id space and
    a merged externals list; it is not a UnityPy SerializedFile and does not
    pretend to be one. Objects handed back are the real ones, so `Source.sid`
    and `assets_file` still name the file an object came from.
    """
    def __init__(self,base,objects,externals):
        self.base=base;self.name=base.name;self.objects=objects;self.externals=externals

class Scene:
    # A fixture built through Scene.__new__ carries no gates and hides nothing.
    gated_off=frozenset()
    # (id base, file name) per merged file, highest base first; empty on a fixture.
    _origins=()
    additive=()
    # (id base, PlayerData bool) of each alternative scene merged under HK_POST_BOSS_SCENES.
    after=()
    # (id base, PlayerData bool, the value it holds while the scene loads) of each scene merged for the fresh save.
    loaded=()
    def __init__(self,source,name,merge_additive=True):
        self.source=source;base=source.file(name);self.file=base;self.objects={};self.errors=[]
        self._read(base,0,None)
        self._index()
        merged=self._merge(base) if merge_additive else []
        if merged:
            objects=dict(base.objects);externals=list(base.externals)
            for id_base,file in merged:
                objects.update({i+id_base:o for i,o in file.objects.items()})
                externals.extend(e for e in file.externals if e.path not in {x.path for x in externals})
            self.file=MergedFile(base,objects,externals)
            self._index()
        self._origins=tuple(sorted([(0,Path(base.name).name)]
                                   +[(id_base,Path(file.name).name) for id_base,file in merged],reverse=True))
        self.additive=tuple(Path(file.name).name for _,file in merged)
        self.gates=Gates(self);self.gated_off=self.gates.off
        if self.after:self._keep_after_enemies()
    def _keep_after_enemies(self):
        """The HK_POST_BOSS_SCENES rule for each merged alternative scene (module docstring)."""
        bases=sorted(b for b,_ in self._origins)
        off=set(self.gated_off)
        for base,_ in self.after:
            end=next((b for b in bases if b>base),float('inf'))
            ours=lambda g:base<g<end
            enemies=[t['m_GameObject']['m_PathID'] for i,(k,t) in self.objects.items() if k=='HealthManager' and ours(i)]
            keep=set(enemies)
            for e in enemies:keep.update(self.ancestor_gos(e))
            for g in [g for g in self.gos if ours(g)]:
                if g in keep or any(a in enemies for a in self.ancestor_gos(g)):off.discard(g)
                else:off.add(g)
        self.gated_off=off
        Scene.active.cache_clear()
    def after_flag(self,i):
        """The PlayerData bool an object of a HK_POST_BOSS_SCENES alternative scene waits for, or None."""
        base=next((b for b,_ in self._origins if i>b),0)
        return next((flag for b,flag in self.after if b==base),None)
    def load_gate(self,i):
        """(PlayerData bool, value that keeps the scene loaded) for an object of a scene merged for the fresh save, or
        None for the room's own objects and a HK_POST_BOSS_SCENES alternative (`after_flag`)."""
        base=next((b for b,_ in self._origins if i>b),0)
        return next(((flag,holds) for b,flag,holds in self.loaded if b==base),None)
    def _read(self,file,id_base,externals):
        for path_id,typename,tree in read_objects(self.source,file):
            if path_id is None:
                self.errors.append(tree);continue
            if id_base:
                try:retarget(tree,id_base,externals)
                except Exception as ex:
                    # As when the read and the retarget shared one guard: the object is left out.
                    self.errors.append({'id':f'{Path(file.name).name}:{path_id}','type':typename,'error':str(ex)});continue
            self.objects[path_id+id_base]=(typename,tree)
    def _index(self):
        self.gos={i:d for i,(t,d) in self.objects.items() if t=='GameObject'}
        self.transforms={i:d for i,(t,d) in self.objects.items() if t=='Transform'}
        self.go_transform={d['m_GameObject']['m_PathID']:i for i,d in self.transforms.items()}
    def _authored_active(self,gid):
        """`active` without the load-time gates, which are not answered yet.

        `self.active` memoises, and its answer depends on `gated_off`, which
        `Gates` only fills at the end of construction. The merge runs before
        that, so it walks the authored hierarchy itself rather than seeding the
        cache with answers that a gate would later change.
        """
        while True:
            if gid not in self.gos or gid not in self.go_transform or not self.gos[gid]['m_IsActive']:return False
            father=self.transforms[self.go_transform[gid]]['m_Father']['m_PathID']
            if not father:return True
            if father not in self.transforms:return False
            gid=self.transforms[father]['m_GameObject']['m_PathID']
    def _merge(self,base):
        """Read every scene this room additively loads on a fresh save.

        `SceneAdditiveLoadConditional` tests one PlayerData bool and loads
        `sceneNameToLoad` when it already holds `playerDataBoolValue`, else
        `altSceneNameToLoad`. The extra int/bool tests and the PersistentBoolItem
        branch are refused rather than guessed, because a loader that used them
        would pick a different scene than this answers. Only the room's own
        loaders are read: an additive scene that carried one of its own would be
        a nested merge, and no source scene does that today.
        """
        source=self.source;merged=[]
        loaders=sorted(i for i,(kind,_) in self.objects.items() if kind=='SceneAdditiveLoadConditional')
        for sid in loaders:
            tree=self.objects[sid][1]
            if not tree['m_Enabled'] or not self._authored_active(tree['m_GameObject']['m_PathID']):continue
            if tree['needsPlayerDataInt'] or tree['extraBoolTests'] or tree['extraIntTests'] \
                    or tree['isIntValue'] or tree['usePersistentBoolItem'] or tree['doorTrigger']:
                raise ValueError(f'unsupported SceneAdditiveLoadConditional test set: {source.sid(base.objects[sid])}')
            playerdata=_fresh_save(str(source.directory/'Managed'/'Assembly-CSharp.dll'))
            value=fresh_save_bool(playerdata,tree['needsPlayerDataBool'])
            wanted=tree['sceneNameToLoad'] if value==bool(tree['playerDataBoolValue']) else tree['altSceneNameToLoad']
            # The scene picked for the fresh save loads only while the bool keeps that value: once it flips, Start
            # picks the other name. A loader whose two names agree loads its scene whatever the bool says.
            gate=(tree['needsPlayerDataBool'],value) if tree['sceneNameToLoad']!=tree['altSceneNameToLoad'] else None
            scenes=[(wanted,None)]
            if post_boss_scenes() and wanted==tree['sceneNameToLoad'] and tree['altSceneNameToLoad']:
                scenes.append((tree['altSceneNameToLoad'],tree['needsPlayerDataBool']))
            for wanted,flag in scenes:
                if not wanted:continue
                id_base=self._merge_one(base,merged,wanted)
                if flag:self.after=(*self.after,(id_base,flag))
                elif gate:self.loaded=(*self.loaded,(id_base,*gate))
        return merged
    def _merge_one(self,base,merged,wanted):
        """Read one additive scene into the room's id space as the next merged file."""
        source=self.source
        file=source.file(_build_settings(source)[wanted])
        id_base=ADDITIVE_ID_BASE*(len(merged)+1)
        if max(base.objects)>=id_base or max(file.objects)>=ADDITIVE_ID_BASE:
            raise ValueError('additive merge id base overlaps a source file')
        paths=[e.path for e in base.externals]
        for other in merged:
            paths.extend(e.path for e in other[1].externals if e.path not in paths)
        externals={}
        for index,external in enumerate(file.externals,1):
            if external.path not in paths:paths.append(external.path)
            externals[index]=paths.index(external.path)+1
        self._read(file,id_base,externals)
        merged.append((id_base,file))
        return id_base
    def sid(self,i):
        """`file:id` of one object, under the file it was serialized in."""
        for id_base,name in self._origins:
            if i>id_base:return f'{name}:{i-id_base}'
        return f'{Path(self.file.name).name}:{i}'
    @lru_cache(None)
    def world(self,tid):
        t=self.transforms[tid];q=t['m_LocalRotation'];x,y,z,w=[q[k] for k in 'xyzw'];sc=t['m_LocalScale'];p=t['m_LocalPosition']
        r=[[1-2*(y*y+z*z),2*(x*y-z*w),2*(x*z+y*w),p['x']], [2*(x*y+z*w),1-2*(x*x+z*z),2*(y*z-x*w),p['y']], [2*(x*z-y*w),2*(y*z+x*w),1-2*(x*x+y*y),p['z']], [0,0,0,1]]
        for row in range(3):
            for col,k in enumerate('xyz'):r[row][col]*=sc[k]
        father=t['m_Father']['m_PathID']
        if father:
            a=self.world(father);r=[[sum(a[i][k]*r[k][j] for k in range(4)) for j in range(4)] for i in range(4)]
        return r
    def point(self,gid,x=0,y=0,z=0):
        m=self.world(self.go_transform[gid]);return tuple(sum(m[i][j]*v for j,v in enumerate([x,y,z,1])) for i in range(3))
    def ancestor_gos(self,gid):
        """The GameObjects above `gid` in the transform tree, nearest first."""
        out=[];tid=self.go_transform.get(gid)
        while tid in self.transforms:
            tid=self.transforms[tid]['m_Father']['m_PathID']
            if not tid or tid not in self.transforms:break
            out.append(self.transforms[tid]['m_GameObject']['m_PathID'])
        return out
    @lru_cache(None)
    def active(self,gid):
        # An object whose GameObject could not be read (see self.errors) or that
        # lives in another file is never active in this scene.
        if gid not in self.gos or gid not in self.go_transform:return False
        if not self.gos[gid]['m_IsActive']:return False
        # A PlayerData gate the original evaluates on load and the port does
        # not run (see activation.py) leaves the object out of the world.
        if gid in self.gated_off:return False
        t=self.transforms[self.go_transform[gid]];f=t['m_Father']['m_PathID']
        if f and f not in self.transforms:return False
        return not f or self.active(self.transforms[f]['m_GameObject']['m_PathID'])
