-- Coverage join of the original-game inventory against the port (sqlite3).
-- Run by host/hk-inventory/build-db.sh after the TSVs are imported; every table here is
-- derived from those TSVs. The one declared input that is not data is the
-- interpreter_controllers table below (see its comment).

-- Which port ref the "today" columns describe. build-db.sh imports two refs; the coverage
-- views read this one.
create table if not exists settings(key text primary key, value text);

create index if not exists port_sids_sid on port_sids(sid);
create index if not exists port_sids_file on port_sids(file, key_path);
create index if not exists port_objects_source on port_objects(source);
create index if not exists port_objects_go on port_objects(go_sid);
create index if not exists gates_scene_gate on gates(scene, gate);
create index if not exists objects_sid on objects(sid);
create index if not exists fsm_instances_comp on fsm_instances(component_sid);

-- ---------------------------------------------------------------- scope
-- First part: King's Pass, Dirtmouth, Forgotten Crossroads, Greenpath (area by scene-name
-- prefix, boss and additive variants included), plus every Room_ scene one gate away from
-- them. The scope is a filter over the whole-game tables, not a limit on them.
create table scope as
with core as (select scene from scenes where area in ('King''s Pass','Dirtmouth','Forgotten Crossroads','Greenpath')),
rooms as (select distinct g.target_scene as scene from gates g join core c on c.scene = g.scene
          where g.target_scene like 'Room\_%' escape '\'),
-- Admitted: in SCENE_TABLE, or loaded additively by an admitted scene (the cook merges
-- additive boss scenes such as Fungus1_04_boss into their room).
adm as (select ref, scene from port_scenes
        union select p.ref, g.target_scene from gates g join port_scenes p on p.scene = g.scene where g.kind = 'additive')
select s.scene, s.area,
       (s.scene in (select scene from core) or s.scene in (select scene from rooms)) as first_part,
       (s.scene in (select scene from adm where ref = 'origin/main')) as admitted_main,
       (s.scene in (select scene from adm where ref = (select value from settings where key='ref'))) as admitted
from scenes s;

-- ---------------------------------------------------------------- transitions
-- One row per gate GameObject. A TransitionPoint with no authored target takes the target
-- its door FSM loads (Door Control's "New Scene" variable); FSM loads on objects with no
-- TransitionPoint (the Great Door, cutscene exits) and additive loads are their own rows.
create table transitions as
select g.scene, g.gate, g.kind, g.source_sid, g.enabled, g.active_fresh,
       coalesce(nullif(g.target_scene, ''),
                (select f.target_scene from gates f where f.scene = g.scene and f.gate = g.gate and f.kind = 'fsm'
                   and f.target_scene not like '$%' limit 1), '') as target_scene,
       coalesce(nullif(g.entry, ''),
                (select f.entry from gates f where f.scene = g.scene and f.gate = g.gate and f.kind = 'fsm' limit 1), '') as entry,
       g.via
from gates g where g.via = 'TransitionPoint'
union all
select f.scene, f.gate, f.kind, f.source_sid, f.enabled, f.active_fresh, f.target_scene, f.entry, f.via
from gates f
where f.kind in ('fsm', 'additive')
  and not exists (select 1 from gates t where t.scene = f.scene and t.gate = f.gate and t.via = 'TransitionPoint');

create table transition_cov as
select t.*,
       sa.first_part and coalesce(sb.first_part, 0) as first_part_both,
       sa.first_part as from_first_part,
       sa.admitted as from_admitted,
       coalesce(sb.admitted, 0) as to_admitted,
       case
         when not sa.admitted then 'scene not admitted'
         when exists (select 1 from port_sids p where p.file = 'selected-regions.json' and p.key_path = 'scenes.resolved_gates.source' and p.sid = t.source_sid) then 'admitted'
         when exists (select 1 from port_sids p where p.file = 'selected-regions.json' and p.key_path = 'scenes.dropped_gates.source' and p.sid = t.source_sid) then 'dropped'
         when exists (select 1 from port_sids p where p.file = 'selected-regions.json' and p.sid = t.source_sid) then 'read, not resolved'
         when t.via <> 'TransitionPoint' then 'scripted load (no port record)'
         else 'not imported'
       end as port_state
from transitions t
join scope sa on sa.scene = t.scene
left join scope sb on sb.scene = t.target_scene;

-- Who loads each scene (the reverse graph).
create view loaded_by as
select target_scene as scene, group_concat(distinct scene) as loaded_from, count(*) as edges
from transitions where target_scene <> '' and target_scene not like '$%' group by target_scene;

-- ---------------------------------------------------------------- objects
-- Every id of an object: its GameObject and each of its components.
create table object_ids as
select o.scene, o.sid as obj_sid, o.sid as id from objects o
union all
select o.scene, o.sid, j.value from objects o, json_each(o.component_sids) j;
create index object_ids_id on object_ids(id);

-- Port mentions of each object, by output file and key path.
create table object_mentions as
select i.scene, i.obj_sid, p.file, p.key_path
from object_ids i join port_sids p on p.sid = i.id;
create index object_mentions_obj on object_mentions(obj_sid);

-- Cooked per-room rows (selected-regions.json regions[].<list>[]), matched on the
-- GameObject id or any component id.
create table object_cooked as
select distinct i.obj_sid, po.list, po.controller, po.movement_supported, po.fsm_ids, po.limitations
from object_ids i join port_objects po on po.source = i.id
union
select distinct i.obj_sid, po.list, po.controller, po.movement_supported, po.fsm_ids, po.limitations
from object_ids i join port_objects po on po.go_sid = i.id;
create index object_cooked_obj on object_cooked(obj_sid);

-- FSM component ids an interpreter-driven actor row runs.
create table port_interpreter_fsms as
select distinct j.value as component_sid
from port_objects po, json_each('["' || replace(po.fsm_ids, ';', '","') || '"]') j
where po.list = 'actors' and po.fsm_ids <> '' and po.controller in ('WalkLeftRight', 'Gruzzer', 'GruzzerReserve', 'Vengefly', 'FsmActor')
union
select sid from port_sids where file = 'script-bank.json' and key_path = 'instances.source';

-- Controller kinds (regions[].actors[].movement_control.kind) whose guest controller is the
-- HKFSM03 interpreter running the original FSM. Declared, not derived: the mapping from a
-- kind to its guest code is code reading (research/port-fsm.md section 2: game/src/enemies.rs
-- ActorController::Crawler / Gruzzer / GruzzerReserve / Vengefly / FsmActor).
create table interpreter_controllers(kind text primary key);
insert into interpreter_controllers values ('WalkLeftRight'), ('Gruzzer'), ('GruzzerReserve'), ('Vengefly'), ('FsmActor');

-- Walk evidence: scenes a walk names or asserts (region ids mapped through the cook).
create table walk_scenes as
select distinct w.ref, w.walk, w.value as scene from port_walks w where w.signal = 'scene_name'
union
select distinct w.ref, w.walk, r.scene from port_walks w join port_regions r on r.chunk_id = w.value where w.signal = 'region_id'
union
select distinct w.ref, w.walk, 'Town' from port_walks w where w.signal = 'scene_name' and w.value = 'Dirtmouth';

-- The coverage state of every placement (objects with no owner) and of every object.
-- States, in order: scene not admitted; not imported (no port output names it); imported
-- (named by some cook output, not in a room list: behaviour unknown); cooked (a room row exists);
-- behaves (an actor row with a supported controller); interpreter (that controller runs the
-- original FSM). "Drawn but inert" cannot be told apart from "behaves" by data for
-- non-actor objects: it is reported as unknown there.
create table object_cov as
select o.scene, o.sid, o.name, o.family, o.category, o.owner_sid, o.active_fresh, o.fsms,
       s.first_part, s.admitted,
       case
         when not s.admitted then 'scene not admitted'
         when exists (select 1 from object_cooked c where c.obj_sid = o.sid and c.list = 'actors'
                       and c.controller in (select kind from interpreter_controllers)) then 'behaves (interpreter)'
         when exists (select 1 from object_cooked c where c.obj_sid = o.sid and c.list = 'actors'
                       and c.controller <> '' and c.movement_supported = 'true') then 'behaves (hand-written)'
         when exists (select 1 from object_cooked c where c.obj_sid = o.sid and c.list = 'actors') then 'cooked, no controller'
         when exists (select 1 from object_cooked c where c.obj_sid = o.sid) then 'cooked (behaviour unknown)'
         when exists (select 1 from object_mentions m where m.obj_sid = o.sid) then 'named by a cook output'
         else 'not imported'
       end as state,
       (select group_concat(distinct m.file || ':' || m.key_path) from object_mentions m where m.obj_sid = o.sid) as mentioned_by,
       exists (select 1 from walk_scenes w where w.scene = o.scene and w.ref = (select value from settings where key='ref')) as scene_has_walk
from objects o join scope s on s.scene = o.scene;
create index object_cov_scene on object_cov(scene);

-- ---------------------------------------------------------------- FSMs
create table fsm_cov as
select i.*, s.first_part, s.admitted,
       o.category as owner_category, o.name as owner_name,
       (i.component_sid in (select component_sid from port_interpreter_fsms)) as interpreter_runs
from fsm_instances i
left join scope s on s.scene = i.scene
left join objects o on o.sid = i.owner_sid and o.scene = i.scene;

-- Action types and what the port's interpreter does with each (selected ref).
create table action_cov as
select a.action_type,
       coalesce(p.family, '') as family,
       cast(coalesce(p.cooker_accepts, 0) as integer) as cooker_accepts,
       cast(coalesce(p.light_tier, 0) as integer) as light_tier,
       cast(coalesce(p.boss_tier, 0) as integer) as boss_tier,
       (p.action_type is not null) as in_port_census,
       sum(a.count) as uses_whole_game,
       count(distinct a.def) as defs_whole_game
from fsm_actions a
left join port_fsm_ops p on p.action_type = a.action_type and p.ref = (select value from settings where key='ref')
group by a.action_type;

-- ---------------------------------------------------------------- references, flags
create table ref_cov as
select r.*, s.first_part, s.admitted,
       case when r.asset_sid = '' then null
            else exists (select 1 from port_sids p where p.sid = r.asset_sid) end as asset_on_port
from refs r left join scope s on s.scene = r.scene;

create table flag_cov as
select f.*, s.first_part, s.admitted,
       case when f.flag_kind = 'playerdata' then
         exists (select 1 from port_flags p where p.name = f.name and p.ref = (select value from settings where key='ref'))
       end as port_stores
from flags f left join scope s on s.scene = f.scene;

-- Music and ambience per scene (SceneManager cues, music regions, FSM cue changes).
create view scene_audio as
select scene,
       group_concat(distinct case when kind = 'music_cue' then value end) as music_cues,
       group_concat(distinct case when kind = 'atmos_cue' then value end) as atmos_cues
from refs where kind in ('music_cue', 'atmos_cue') group by scene;
