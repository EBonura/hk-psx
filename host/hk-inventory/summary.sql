-- The summary numbers (sqlite3 inventory.db < summary.sql). Each row is: query id, label,
-- whole game, first part, covered (first part, the selected port ref). The query text of
-- each id is the SELECT that produced the row.
.mode tabs
.headers off
select 'query', 'label', 'whole_game', 'first_part', 'first_part_covered';
select 'Q1' q, 'scenes' label, count(*) whole, sum(first_part) first_part, sum(first_part and admitted) covered from scope;
select 'Q2', 'transitions (gate objects and scripted loads)', count(*), sum(from_first_part),
       sum(from_first_part and port_state = 'admitted') from transition_cov;
select 'Q3', 'transitions inside the first part (both ends)', sum(first_part_both), sum(first_part_both),
       sum(first_part_both and port_state = 'admitted') from transition_cov;
select 'Q4', 'placements (objects with no owner)', count(*), sum(first_part),
       sum(first_part and state not in ('scene not admitted', 'not imported')) from object_cov where owner_sid = '';
select 'Q5', 'placements, gameplay kinds (no particles, audio, grass, camera locks, triggers)', count(*), sum(first_part),
       sum(first_part and state not in ('scene not admitted', 'not imported'))
  from object_cov where owner_sid = '' and category not in ('particles', 'audio', 'grass', 'camera_lock', 'respawn_trigger', 'scripted', 'music_region');
select 'Q6', 'enemy placements', count(*), sum(first_part), sum(first_part and state like 'behaves%') from object_cov where owner_sid = '' and category = 'enemy';
select 'Q7', 'enemy placements active on a fresh save', count(*), sum(first_part), sum(first_part and state like 'behaves%')
  from object_cov where owner_sid = '' and category = 'enemy' and active_fresh = '1';
select 'Q8', 'distinct placement types (category + family)', count(distinct category || '/' || family),
       count(distinct case when first_part then category || '/' || family end),
       count(distinct case when first_part and state not in ('scene not admitted', 'not imported') then category || '/' || family end)
  from object_cov where owner_sid = '';
select 'Q9', 'PlayMaker FSM components (scenes + prefabs)', count(*), sum(first_part), sum(first_part and interpreter_runs) from fsm_cov;
select 'Q10', 'distinct FSM definitions', count(distinct def), count(distinct case when first_part then def end),
       count(distinct case when first_part and interpreter_runs then def end) from fsm_cov;
select 'Q11', 'distinct action types', count(distinct a.action_type),
       (select count(distinct a2.action_type) from fsm_actions a2 where a2.def in (select def from fsm_cov where first_part)),
       (select count(distinct a3.action_type) from fsm_actions a3 join action_cov c on c.action_type = a3.action_type
          where c.cooker_accepts = 1 and (c.light_tier = 1 or c.boss_tier = 1)
            and a3.def in (select def from fsm_cov where first_part))
  from fsm_actions a;
select 'Q12', 'action types the port interpreter implements (census of 338; whole game; first part)',
       (select count(*) from port_fsm_ops where ref = (select value from settings where key='ref') and cooker_accepts = 1 and (light_tier = 1 or boss_tier = 1)),
       (select count(*) from action_cov where cooker_accepts = 1 and (light_tier = 1 or boss_tier = 1)),
       (select count(distinct a.action_type) from fsm_actions a join action_cov c on c.action_type = a.action_type
          where c.cooker_accepts = 1 and (c.light_tier = 1 or c.boss_tier = 1) and a.def in (select def from fsm_cov where first_part));
select 'Q12b', 'action types in the port census (families.rs MAP): whole game, first part', (select count(*) from action_cov where in_port_census),
       (select count(distinct a.action_type) from fsm_actions a join action_cov c on c.action_type = a.action_type where c.in_port_census and a.def in (select def from fsm_cov where first_part)), '';
select 'Q13', 'audio clips referenced', count(distinct value), count(distinct case when first_part then value end),
       count(distinct case when first_part and asset_on_port then value end) from ref_cov where kind = 'audio_clip';
select 'Q14', 'animation clips named by FSM actions', count(distinct value), count(distinct case when first_part then value end), 'unknown' from ref_cov where kind = 'anim_clip';
select 'Q15', 'text keys (sheet/key)', count(distinct value), count(distinct case when first_part then value end), 'unknown' from ref_cov where kind = 'text';
select 'Q16', 'PlayerData fields read or written', count(distinct name), count(distinct case when first_part then name end),
       count(distinct case when first_part and port_stores then name end) from flag_cov where flag_kind = 'playerdata' and name not like '$%';
select 'Q17', 'scene persistent items', count(distinct name), count(distinct case when first_part then name end), 'unknown' from flag_cov where flag_kind like 'scene_%';
select 'Q18', 'music cues per scene (distinct cues)', count(distinct value), count(distinct case when first_part then value end), '' from ref_cov where kind = 'music_cue';
