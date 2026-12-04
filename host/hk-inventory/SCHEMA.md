# hk-inventory: schema

A whole-game inventory of the original Hollow Knight data and a coverage join against the
port. What is missing becomes a query on generated tables instead of something found by
reading. The tables derive from the original game's files, so they are written to a
directory outside this repository and never committed; only the tool, this schema and the
SQL are tracked.

Run everything with `run.sh <out dir> <hollow_knight_Data dir> <repo> <.hkpsx dir> <ref> [ref ...]`
(builds the tool in its own workspace, so the SDK hydration the host workspace needs is not
required). One full extract of 501 scenes takes about half a minute on three threads.

## Subcommands

| Command | Reads | Writes |
| --- | --- | --- |
| `extract <data dir> <out>` | every BuildSettings scene file and the shared asset files of the Windows install, through hk-unity | `<out>/raw/*.tsv` |
| `port <repo> <ref> <.hkpsx or -> <out>` | committed files at a git ref (`git show`) and a build tree's cook outputs | `<out>/port_*.tsv` |
| `measure <inv dir> <port dir> <ref> <scope file> <out>` | raw tables and `port_fsm_ops.tsv` | `blockers.tsv`, `greedy.tsv`, `placements.tsv` |
| `build-db.sh <inv dir> <ref>` | raw and every `port-*` dir | `inventory.db` (sqlite3) with the views of `coverage.sql` |

Ids: `sid` is `file:pathID` (`level7:1001`), the same key the cook writes as `source`.
A scene's level file is its BuildSettings index.

## raw/ (original game)

| Table | One row per | Columns |
| --- | --- | --- |
| scenes | scene | scene, level, area (name prefix), file_bytes (level file size), gameobjects, components, fsm_components, placements, map_zone, environment, darkness (SceneManager), errors |
| gates | gate component or scene load | scene, source_sid (component), gate (GameObject name), kind (`edge`, `door`, `fsm`, `additive`), enabled, active_fresh, target_scene, entry, dynamic (1 = target held in an FSM variable; the authored value is used when there is one, `$name` when not), via |
| objects | GameObject that matches a category rule | scene, sid, path, name, family (name without trailing numbers), category, owner_sid (the placement it belongs to, empty for a placement), active_fresh (active after the load-time PlayerData gates on a fresh save), authored_active, components, fsms, component_sids (JSON), ancestors (GameObject sids from the parent outward, comma-separated) |
| fsm_instances | PlayMakerFSM component (scenes, then prefabs as scene `@<file>`) | scene, component_sid, go_sid, owner_sid, fsm_name, def, template, enabled |
| fsm_defs | distinct FSM definition | def (hash of name, states, enabled action order, transitions, events), fsm_name, template, states, actions_enabled, actions_disabled, action_types, events, global_transitions, first_seen |
| fsm_states | state of a definition | def, state, transitions, actions (enabled action types in order) |
| fsm_actions | (definition, action type) | def, action_type, count |
| refs | reference from a component or an enabled FSM action | scene, owner_sid, go_sid, via (`Type.field` or `fsm:FSM:State:Action`), kind (`audio_clip`, `anim_clip`, `anim_library`, `sprite_collection`, `music_cue`, `atmos_cue`, `fsm_template`, `text` = `sheet/key`, `decode_error`), value, asset_sid |
| flags | persistent value read or written | scene, owner_sid, go_sid, via, flag_kind (`playerdata`, `scene_bool`, `scene_int`), name, access |
| errors | read failure | scene, where, error |

Category rules (first match wins, in this order): HealthManager = enemy; TransitionPoint = gate;
RestBench or `Bench Control` = bench; `npc_control`/`Conversation Control`/`npc_dream_dialogue` = npc;
`Shiny Control` = pickup; GeoRock = geo_rock; `Bottle Control` or "Grub Bottle" = grub; soul totem;
an FSM named like toll, lever/switch, inspect, door, battle; a `Breakable*` component = breakable;
GrassCut/GrassBehaviour/TownGrass = grass; DamageHero = hazard; HazardRespawnTrigger; CameraLockArea;
MusicRegion/AudioZone; any other FSM = scripted; ParticleSystem = particles; AudioSource = audio.
Owner: walking outward, the outermost GameObject of an owning category (all but particles, audio,
grass, camera locks, respawn triggers, hazards); an enemy always owns itself.

## port_*.tsv (the port at a ref)

| Table | Source | Columns |
| --- | --- | --- |
| port_scenes | `host/quality.py` SCENE_TABLE | ref, scene_id, scene, file |
| port_flags | `game/src/player_data.rs` NAMES | ref, id, name |
| port_fsm_ops | `host/hk-fsm/src/families.rs` MAP, `shared/hk-format/src/fsm3/ops.rs` ARITY, `<family>::CONST` references in `shared/hk-sim/src/fsm3_*.rs` (light tier) and `fsm3b/*.rs` (boss tier) | ref, action_type, family, cooker_accepts, light_tier, boss_tier |
| port_walks | `tools/walks/*.walk`, `tools/tapes/*.pins` | ref, walk, signal (`scene_name`, `region_id`, `card`, `include`, `counter`), value |
| port_sids | every `*.json` cook output: each original id it names | file, key_path, sid |
| port_objects | `selected-regions.json` regions[].<list>[] rows, deduplicated per scene | scene, list, source, go_sid, name, controller, movement_supported, fsm_ids, limitations |
| port_regions | `selected-regions.json` regions[] | chunk_id, scene |

## inventory.db (coverage.sql)

`scope` (first_part, admitted, admitted_main per scene), `transitions` and `transition_cov`
(port_state: admitted, dropped, read but not resolved, scripted load with no port record, not
imported, scene not admitted), `loaded_by`, `object_cov` (state per object: scene not admitted,
not imported, named by a cook output, cooked (behaviour unknown), cooked with no controller,
behaves (hand-written), behaves (interpreter); plus mentioned_by and scene_has_walk),
`fsm_cov` (interpreter_runs), `action_cov`, `ref_cov` (asset_on_port), `flag_cov` (port_stores),
`scene_audio`. `summary.sql` prints the headline numbers with their query ids.

Declared, not derived: `interpreter_controllers` (controller kinds whose guest code runs the
original FSM). Not derivable from data and so reported as unknown: whether a cooked non-actor
object behaves like the original, whether an animation clip or text key is on the disc.

## Limits

- Objects only spawned at run time (pooled enemies, summons, effects) are not placements; their
  FSMs are counted from the prefabs in the shared asset files.
- Text keys held in FSM variables, and dynamic scene loads with no authored value, are left as
  `$name`.
- A category is a rule over component and FSM names; `scripted` collects every FSM-driven object
  no earlier rule names.
