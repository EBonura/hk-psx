# Enemy families on the compact actor tier

Enemies whose behaviour is a PlayMaker tree run the original tree on the HKFSM03 kernel (docs/FSM-V2-DESIGN.md)
with no body of their own. A family is a row of `host/enemy_families.json`; there is no per-family recognizer.

## The row

Name prefixes and required components; the FSMs the placement carries (by name, with the `fsm_digest` of each, so
changed retail data fails the cook); which of them the port drops as inert (with the reason); the child object whose
trigger box the tree listens on; the clips the guest binds (at most eight, `clips[0]` is slot 0) and the clip the
object rests on; the limitations written into the cook report.

## Where each part lives

| Step | Python (the path the shipping build uses) | Rust |
| --- | --- | --- |
| Recognise | `host/enemy_family.py`, called from `actors.actor_sources` | `host/hk-cook/src/enemy_family.rs` (feeds `actor_persistence`; `hk-cook-parity actors` compares the control records) |
| Spec and art | `actors.generated_actor_records` (`ActorController::FsmActor`), `cook.append_actor_art` (`art_bindings`, basis scale) | none: the Rust spec path serves only the Mossman and Crossroads_22 scenes |
| Banks and tables | | `host/hk-fsm/src/enemy_family.rs` (`cook-families`, part of `cook_all`): `data/<name>3.hkf3`, `data/enemy_families.rs` |
| Run | | `shared/hk-sim/src/fsm_actor.rs`, `game/src/enemies.rs` `Runtime::FsmActor`, module `actor_fsm` |

## Plant Trap (Fool Eater), landing 1

* No body. tk2d writes a Box sprite's collider into the object each time the frame changes, so the hurt and
  `DamageHero` box exists only on the Snap and first Retract frames (`colliderType` 2 of the sprite definition); the
  cooker turns that into a per-frame table and the guest's `local_bounds` returns it, turned by the placement's quarter
  turn (placements stand on floors, ceilings and walls).
* The `Detector` child's trigger box is authored per placement (four sizes in Fungus1_22), so it is in the control
  record and the actor spec.
* Deviation: the `damages_enemy` relay FSM (29 of the 43 actions of the original: an enemy-versus-enemy damage
  forwarder) is dropped through the manifest's inert list. No route situation has an enemy hit by a Plant Trap.
  Reconsider for the Moss Knight, whose Shot Point carries the same FSM.
* Not presented yet: the Ready Grass particles (`PlayParticleEmitter`, raised as `Env::fx`). The ready bite
  (`AudioPlaySimple` plant_trap_bite_new, its string id in `Out::one_shot`) plays through `Family::sounds` and the scene bank's
  spare row (host/hk-cook/src/scene_sfx.rs SPARE_PRIORITY), where the scene has room for it.
* The corpse is the object's own Death clip played in place (the original's `Corpse Plant Trap` plays the same clip
  and then hides itself); `no_corpse` in the control record.

## Plant Trap against the original (2026-11-03)

`tools/hkref/profiles/pt22.json` (fsmtrace of the original on Fungus1_22 with the Knight placed 1.9 units above the trap at `(29.386, 14.494)`; `HK_REFERENCE_BOXES=1` adds a `box` token with the root's own BoxCollider2D, world size, to every ENV row). Original, game time from the trigger: Ready 0 s, Snap 0.76 s, Retract 1.76 s, Cooldown 2.356 s, Idle again 2.856 s. The port: Snap 45 ticks (0.75 s) after Ready, Retract 60 (1.0 s) after Snap, Retract clip 36 ticks, Cooldown 30 ticks (0.5 s). The collider boxes the original puts on the object while it plays (width x height, world units) are 4.016x1.734, 1.5x3.922, 1.609x3.125, 1.047x3.125, 1.0x2.547 and then off at 2.02 s; the cooked `BOXES_PLANT_TRAP` frames are exactly those five (the sixth entry repeats one), and at rest the original has no live collider. Not compared: frames (the original run carries no screenshots in fsmtrace mode), the Ready Grass particles and growl (not presented).

`walk-plant-trap-kill` (tools/walks/plant-trap-kill.walk, card greenpath-22-switch.mcd): the Knight jumps into the trigger, takes three snaps (5 to 2 masks) and kills the trap with four nail hits through `fight 4 27 33`, closed loop, no cheat, 1,504 ticks, the same twice.

## Mossman_Shaker (2026-11-03): the Runner's Walker with a gas attack

The Shaker's Walker is the Mossman Runner's (speed 2, pauses 1.5 to 2.5 s, walking waits 1.5 to 4 s), so it rides the Runner controller with a third attack, `runner::Attack::Gas` (Fungus Zombie Attack: Ready on sight and alert, Attack Delay 0 to 45 ticks with the Walker still walking, Antic 45 ticks, Attack 48 ticks, CD 30, Idle Pause 30, Reset), recognised in host/runner.py and its Rust twin (pinned FSM fingerprint, clip contract, corpse `Corpse_Mossman_Shaker` as a `CorpseFungusExplode`). Hurt, recoil, death and corpse are the Runner's. The gas hit box is the 7-point polygon of `Gas Hit Box` scaled 0.2 to 1 over 24 ticks (easeOutCirc), DamageHero 1, tested against the Knight's body (`runner::gas_polygon`). The Runner needed no new body hook; the compact-tier body (state block, handlers) is for the boss-tier families.
Visible gaps: the gas is three ParticleSystems in the original (Gas Antic, Gas Attack, Gas Idle); the port raises the scene's boss emitters (`SHAKER_LOOK`, soft yellow-green puffs every 12 ticks of the attack) as a stand-in, not matched to frames. Not presented: the five Impact Lines flashes, the antic particles, the EnemyKillShake camera shake, the corpse's spore burst and flame, the Shaker's own footsteps and gas sounds (its walk loop is neither Runner bank's, so it walks silently and needs no bank).

## Walker families (2026-11-30): the Zombie Swipe tree with the shared Walker

The original `Walker` MonoBehaviour is ported once, in `shared/hk-sim/src/walker.rs`, from the IL of Assembly-CSharp.dll (`Walker`,
`Walker/States`, `Walker/StopReasons`, `WalkerAction`, `StartWalker`, `StopWalker`, `SetWalkerFacing`): the wait for the camera,
the bored stops, the walk, the turn (wall Sweep, the hero seen behind it in the alert range, a hole), `StartMoving`, `Go`, `Stop`,
`ChangeFacing` and `ClearTurnCooldown`, with its `Random.Range` draws from its own generator. Times are Q16.16 ticks. The light tier's
StartWalker, StopWalker and SetWalkerFacing handlers (fsm3_ai.rs) act on it through `Env::walker`.

`host/walker_families.json` row `zombie_swipe`: every admitted ZombieSwipeWalker placement whose attack is the swipe (Zombie Runner,
Barger, Hornhead: 31 placements, three banks that differ only in `Lunge Speed`) has its own `Zombie Swipe` FSM cooked by
`host/hk-fsm` `cook_walker_families` (in `cook_all`) to `data/zombie_swipe_fsm3.rs`. `shared/hk-sim/src/walker_fsm.rs` runs it with
the Walker and answers the Runner's caller in the controller's vocabulary (`runner::Actions`), so the two are interchangeable in
`game/src/enemies.rs`. A dev build (`HK_DEV_RAM=8`) drives the placements with the tree instead of `runner::Runner` when the row's
`interpreter` is true (the cooked `INTERPRETER`); then the rooms that place a Runner carry the tree's action modules
(host/code_modules.py `WALKER_TREE`). The walker and the adapter ride the `fsm3_steer` module (with the WalkerActions). A tree (about 150 bytes) is wider
than a runtime slot may be (`Runtime` is held to 92 bytes), so in the dev build it lives in `enemies::walker_trees` (48 entries,
generation-checked handles); a family switched over for good moves its trees to the room's state block like the compact families'. The controller stays the shipping path
until the lead switches the row over on a walk that matches it (`walk-zombie-swipe-tree`, `HK_WALKER_TREE_TICKS` counts the ticks
the tree drove).

Differences from the original that remain: the chase sound's pitch and clip are drawn by the caller, as for the controller (the
tree's own draw is in `Env::pitch` and `Env::sound_pick`); the Walker's Sweep probes take the body box at the facing they probe
for; Unity's order between the Walker's and the FSM's Update in a frame is not known (the controller's order is used: Walker
first); `TURN LEFT` / `TURN RIGHT` would reach the tree after its pass, not during it (the Zombie Swipe tree has neither event).

### More Walker families (12-01)

`host/walker_families.json` is now a list of rows cooked into one `data/walker_fsm3.rs` (a row per placement naming its
family and bank; per family its switch, its events, which tree clips fill the Runner's Idle, Anticipate, Lunge and Cooldown
slots, and the state whose CheckCollisionSide listens). Row `zombie_leap` (Crossroads_19, 21, 37, 40: six placements, one
bank) runs the Zombie Leap tree: its Attack clip's trigger frame (`Params::Leap::trigger_ticks`) raises Tk2dWatchAnimationEvents'
trigger event, bottom contact feeds CheckCollisionSide(Enter) in its Lunge state, and the tree has neither TOOK DAMAGE nor
RECOIL HORIZONTAL (the hits do nothing to it, as in the original). FindGameObject by the tag "Player" is now the hero (the
cooker writes the tag as INLINE 1), and CheckCollisionSide may leave a side's event unset. Walk `walk-zombie-leap-tree`.
The Mossman_Runner is not a row: its placements are cooked by the Mossman postpass, not as ZombieSwipeWalker actors.

### Critter families (12-01): the Pigeon on its original trees

`host/critter_families.json` row `pigeon` (switch off) and `host/hk-fsm` `critter.rs` (in `cook_all`): each admitted Pigeon placement's
four FSMs (`Pigeon`, the `Hero Range` and `Enemy Range` line-of-sight children, the `Waker`), found on the placement and its
children in the scene file and cooked as one tree to `data/critter_fsm3.rs` (31 placements, one bank, 240 runtime bytes).
`shared/hk-sim/src/pigeon_fsm.rs` (in the `pigeon` module) runs it and answers in `pigeon::Actions`: the `Hero Range` circle's
enter, stay and exit are that child's trigger only (`Env::trigger_fsms`), its RayCast2d casts against the room's edges, the hero's
spell is `HERO CAST SPELL`, AddForce2d runs at 50 fixed steps a second, and the mirror is SetScale, FlipScale and
Tk2dSpriteSetScale together. The game's Pigeon arm runs it in a dev build when the row is on; the tree lives in the dev tree
table beside the Walker trees. Walk `walk-pigeon-tree` (`HK_CRITTER_TREE_FLIGHTS`). Not carried: the children's own positions
(the raycast starts at the bird), ActivateAllChildren, the Waker (switched off before it is called, in the source too), `Set Size`'s scale.

### The Hatcher and its babies on their original trees (12-04)

`host/critter_families.json` rows `hatcher` (the `Hatcher` FSM with the `alert_range` FSM of its `Alert Range New` child; 5 placements,
one bank, 140 runtime bytes) and `hatcher_baby` (`Control`; 45 placements, one bank, 36 runtime bytes), both switched off, cooked by
`critter.rs` into their own table (`table: hatcher`: `data/hatcher3.hkf3`, `data/hatcher_fsm3.rs`; the Pigeon keeps `critter`).
`shared/hk-sim/src/hatcher_fsm.rs` runs them and answers in the controller's vocabulary (`hatcher::Actions`, `BabyActions`); in a dev
build `game/src/enemies.rs` drives a placement with its tree when its row is on (trees in the dev tree table, guarded by
`FSM3_HATCHERS`).

What the light tier gained: FindGameObject by the tag "Extra Tag" is the scene's cage (`ENT_CAGE`, the cooker writes the tag as
INLINE 2); GetChildCount and GetRandomChild of the cage read `Env::cage` (a bit per child still in it); SetPosition, SetVelocity2d and
SendEventByName on a cage child (`ENT_CAGE_CHILD` + bit) become `Env::order`, which the adapter turns into the controller's
`Release`; SetDamageHeroAmount (a request, `Env::damage_hero`; it finishes only when it writes, as in the IL); SetVelocity2d now takes
its `vector` before the components (DoSetVelocity, IL; it was ignored). The baby's `CENTIPEDE DEATH` is what
EnemyDeathEffects.RecieveDeathEvent sends a HealthManager whose `deathReset` is set (IL), so `park` hands it to the tree and `Death`
heals it back to `Inert`.

Differences that remain: the caller's reservation picks the parked baby, not the tree's draw (the tree draws among the cage's
children in authored order; the original's transform order puts a returning child last); a `Fire` that finds the cage emptied by
another Hatcher re-sends its previous child in the original and asks for a release nobody answers here; SPAWN reaches the baby on its
next tick; the flings, one-shot and pitch are not presented.

## Plant Turret (Gulka), 12-01

Row `plant_turret` (11 placements: Fungus1_11 x3, Fungus1_12 x5, Fungus1_29 x3; Fungus1_12's `Plant Turret Right` is a
separate family with its own trigger and tree, documented below). The placement's `Plant Turret` tree runs as authored on the compact tier; what
the row needed that the Plant Trap did not:

* `activator`: the tree is authored off and the object's `FSMActivator` switches it on (FSMActivator.Activate, which also plays the
  animator's default clip, `Sleep`: that is the rest clip, not the authored sprite).
* `turns`: the tree turns the object (iTweenRotateTo back to its rest angle in Check and Hide, LookAt2dGameObjectSmooth toward the
  hero in Shot Pause, Shoot Antic and Fire). Any rotation of unit scale is admitted and the actor keeps its z angle (`FsmActor`
  rotation, drawn as the Climber's); the hurt box still turns by the placement's quarter.
* `body: circle`: no frame carries a collider; the object's CircleCollider2D is its box (`Family::body`).
* `points`: `Shot Spawn` and `Spit Effect`, the children the tree names, as entity handles and local offsets (`Env::points`):
  CreateObject's spawn point is `Shot Spawn` turned by the object's angle.
* `vary` / `unread_initials`: placements differ in `Distance Max` (12, or 18 for Fungus1_12's (4) and (5)), which the control record
  carries (`vary_q16`) and the adapter writes after the tree starts, and in `Angle To Hero`'s initial value, which the tree writes
  (GetAngleToTarget2D) before any action reads it, so the bank holds zero. The digest leaves both out.
* `shot`: host/plant_turret.py checks the `Spike Ball` prefab (0.4 circle trigger, gravity 0.05, DamageHero 1) and cooks its sprite;
  the guest's shot pool flies it (`ShotKind::SpikeBall`): aimed from the spawn point at the hero at 12 units/s (FireAtTarget,
  spread 0), it breaks on terrain and on the hero.
* The adapter starts a turning family's trees on its first step, where the hero is known (the tree reads the hero on entry).

Actions added to the light tier from the IL (Assembly-CSharp.dll): GetRotation, iTweenRotateTo (iTween's clerp and the easeOutCirc
/ easeInOutCirc / linear eases; the cook admits only those, a vector target, no delay, speed or loop), LookAt2dGameObjectSmooth (3
degrees a frame, the goal not wrapped, as DoLookAt has it), RotateTo, GetAngleToTarget2D, FloatAddV2, FloatTestToBool,
BoolTestMulti, WaitRandom, SetInvincible (a request; `HealthManager.invincible` starts as authored, true), CreateObject and
FireAtTarget (a request the adapter turns into a pooled shot), ActivateGameObject of a child (a request), AudioPlaySimple's clip
(`Env::one_shot`); Tk2dPlayAnimationWithEvents now raises its trigger event on the clip's trigger frame (`ClipInfo::trigger`,
`fsm_actor::triggered`). Tests: shared/hk-sim tests/fsm3_kernel.rs (3), tests/fsm_actor.rs (3 turret scenarios on the cooked bank:
asleep out of range or out of the cone, wake-idle-shoot-idle with a spit on Shoot's trigger frame, hide when the hero comes within
5 units and no wake behind a floor).

Walk `walk-plant-turret-kill` (card f11-from-19.mcd): the hk-walkplan route to under the turret at (22.4, 53.2) in Fungus1_11, then
jumps timed off the Shoot clip (`HK_FSM_ACTOR_PLAY`), two hits; `HK_FSM_ACTOR_SHOTS` counts its spits. Not run yet.

Not presented: the Cover and Under sprites (leaves in front, the dark hole behind; the tree detaches them at Initialise), the Spit
Effect flash, Burst Grass (the wake and spit sounds play through `Family::sounds`, where the scene's bank has room), the Spike Ball's break and its return off the nail (`Nail Hit`), the corpse
(the Death clip plays in place; the original flings `Corpse Plant Turret`). iTween starts on the state's entry frame; its own Start
may begin a frame later.

## Aluba (Lazy Flyer Enemy), 12-01

Row `lazy_flyer` (Fungus1_26's one placement; Fungus3_48's is another digest and stays refused). Its `Lazy Flyer` tree flies
the object left and right: Init takes its x and sets Left X and Right X 10 units either side (`Flight Distance`), then (both of
SendRandomEvent's events lead to `Right` in the original) Right or Left sets the x scale to 1 or -1, draws Fly Speed 3 to 4 (Left's
RandomFloat runs from -3 to -4, which the cook now admits: Random.Range takes its ends in either order), Fly plays `Fly` and sets
the velocity for 2 s, Detect Turn sends TURN past either bound, Turn Pause waits 0 to 1 s still flying, Turn Anim plays `Turn` and
decelerates by 0.95 a fixed step, Turn picks the other side. What the row needed:

* `moves`: the object is a kinematic body (Rigidbody2D kinematic, gravity 0, a trigger box: no terrain contact) its tree moves.
  The adapter keeps its velocity and x scale, runs the tree's 50 Hz fixed steps inside the 60 Hz tick (before the update), moves
  it by the velocity each fixed step, mirrors its box and its sprite by the scale's sign, and starts its trees on the first step
  (Init reads its position).
* `scaled` (a uniform 0.83 placement scale is admitted) and `scale_x: 1.0` (SetScale writes x = 1 or -1 on the first step and
  leaves y at 0.83, so the art and the box take x 1, y 0.83). `body: box`: the root BoxCollider2D, scaled. DamageHero 1, 1 HP.
* No Death clip: the object is gone when it dies (the corpse is not presented).
* DecelerateV2 on the light tier (on entry and every fixed step, the boss tier's rule; FIXED_ALWAYS). Every other light bank cooks
  byte-identical to the base.

Test: shared/hk-sim tests/fsm_actor.rs (the beat on the cooked bank: Fly at 3 to 4 units/s, the scale's sign with the velocity, a
Turn at each end, 17.8 to 45.1 over a minute from a start at 31). Walk `walk-aluba-patrol` (card f26-from-25.mcd) watches the beat
from the east shore (512 Fly, 513 Turn on `HK_FSM_ACTOR_PLAY`); over the acid the Knight of the first part cannot reach it, so no
kill walk. Not run yet.

## Acid Walker, 12-01

Row `acid_walker` (8 placements: Fungus1_11, Fungus1_12, Fungus1_13 x6; Fungus3_39's has the same digests). Its `Acid Walker` tree
(authored off, switched on by `FSMActivator`), `Detect Terrain` on the `Wall Range` child and the `FSM` on `Enemy Range` run on the
compact tier as one bank; the Shell's three FSMs are dropped as inert, each with its reason in the row. Init copies Walk Speed, Check
Dir picks Left (x scale 1, the speed negated) or Right (x scale -1), Start Walk sets the velocity and plays `Walk` for half a second,
Walk tests the Wall Range and Enemy Range bools every frame and sends TURN, Turn stops and plays `Turn` to its end, Flip mirrors and
negates the speed. BLOCKED DOWN (from either HealthManager) leads to Blocked Down: `BounceToWalk`, then Walk. What the row needed:

* `gravity`: a moving body that is a dynamic Rigidbody2D (gravity scale 1, rotation frozen). The adapter moves it with the shared
  terrain solver (`advance`'s), the horizontal speed the tree's, and resolves its spawn on the first step. `body: boxes`: the box
  that bounds the root's two solid BoxCollider2Ds (`family_body` in the control record: the spec carries no box of its own).
* `terrain_child`: `Wall Range`'s trigger box (layer Terrain Detector) against the room's edges, mirrored with the x scale
  (`Senses::terrain_inside`, `fsm_actor::box_in_terrain`); its enter, stay and exit go to the FSM on that child
  (`Env::terrain_fsm`), whose Trigger2dEventLayer on layer 8 reads them. No FSM reads the hero (`trigger_fsms` 0): `Enemy Range`
  is on Enemy Detector, which meets only Enemies.
* `shell_child`: the Shell's box (deparent_and_follow: at the object's position every frame, scale 1, so never mirrored). Its
  HealthManager blocks every hit: the slash pass plays the reject sound, answers the nail as an enemy (a bounce from above) and,
  for a down-slash, hands the object's tree BLOCKED DOWN (Block Bounce), as `FsmActor::blocked_down` does at the next tick.
* `blocks_from: 4`: the body's HealthManager is invincible from direction 4, a down-slash only
  (`HealthManager.IsBlockingByDirection`, `fsm_actor::blocks`); `invincible` is off in the spec and the guest tests the direction
  (spells pass: the object is Spell Vulnerable). A blocked down-slash sends BLOCKED DOWN and, as the body carries `BigBouncer`,
  bounces the hero high.

The trigger actions now skip the entry pass: OnTriggerEnter2D and its siblings run before the frame's updates, so a state entered in
this frame's pass missed them. Before this, Detect Terrain's `Enter` led straight back to `Detect`, which raised ENTER again until
the transition budget stopped the FSM.

Test: shared/hk-sim tests/fsm_actor.rs (4: walks the way it faces and turns at a wall, a blocked down-slash plays BounceToWalk,
the direction table, the box-in-terrain test), on the cooked bank. Walk `walk-acid-walker-turn` (card f11-from-19.mcd) watches the
Fungus1_11 walker turn twice from the ledge above its acid. Not run yet.

Not presented: the corpse (it is gone when it dies), the Shell's Block Hit effect, FSMActivator's staggered start. The walk loop
(`Family::voice_loop`, PlayOnAwake, `Walk` AudioPlay, `Blocked Down` AudioStop) plays where the scene's bank has room for it.
Enemy Range never sees another enemy, so two walkers pass through each other.

## The Spitter and the Fat Fly on their original trees (12-04)

Two more critter rows in host/critter_families.json, each in a table of its own and switched off (`interpreter` false), so the
hand-written controllers still drive every build until a dev build turns a row on. `aspid` takes the 18 admitted Aspid placements
(two distinct banks, which differ in `startAlert`): the `spitter` FSM with the `FSM` of its `Unalert Range` child.
`hk_sim::aspid_fsm` gives the tree the LineOfSightDetector (`CheckCanSeeHero`), the `Alert Range New` circle
(`CheckAlertRangeByName`) and the `Unalert Range` circle as the child's trigger volume, whose RayCast2d writes the Spitter's
`Unalert Range` bool; `Fire Long`'s trigger frame is 45 ticks in, and `Fire`'s spawn request comes back as the controller's `Fire`
(FireAtTarget at 15). `fat_fly` takes the 9 FatFly placements: `fat fly bounce` and `Fatty Fly Attack`. `hk_sim::fat_fly_fsm` hands
the last move's contact to `Fly 2`'s Collision2dEvent in the collision pass before the fixed steps (GetCollision2dInfo reads its
normal), TAKE DAMAGE to the attack FSM at once, and turns `Attack`'s four flings into the controller's volley. Both answer in the
controllers' vocabulary; game/src/enemies.rs keeps their trees in `walker_trees` (8 each) behind `FSM3_ASPIDS` and
`FSM3_FAT_FLYS`.

Kernel fixes the two trees needed, each from the IL: SetVelocityAsAngle writes the velocity along the angle (it kept only the sign of x;
a zero x keeps that sign, as the float cosine's residue does at 90 and 270), Decelerate also runs on entry (OnEnter calls
DecelerateSelf), and the light tier runs SpawnObjectFromGlobalPool as CreateObject (it cooked but did nothing; the cook now holds
it to CreateObject's rule, no position or rotation override).

Tests: shared/hk-sim aspid_fsm (3: idle until it sees the hero in its circle, an alert Spitter fires at 15 once a cycle 45 ticks
into Fire Long, unalert after eight seconds out of range) and fat_fly_fsm (3: asleep beyond 25 units, bounces in a box and throws
a volley every few seconds on Attack's trigger frame, TAKE DAMAGE winds it up), on the cooked banks. No walk yet.

Not carried: the pitch and one-shots, `Fire Dribble`'s spatter, the Fat Fly's shot speed variable (the volley is the controller's,
the same 12 on the diagonals).

## Grass Hopper (12-05): a sprite on a child the tree turns

Row `grass_hopper` runs `Crazy Hopper` on all eight Fungus1_23 placements. Only `Grass Hopper (3)` also listens for
`GRIMMKIN SPAWN`. Its two-state deactivation tree matches the Moss Charger's original digest and stays inert until the Grimm
Troupe quest is supported. The manifest's `only_actor` requires that tree on this placement and rejects it on the other seven.
Three pieces are general and any later family can use them:

* `sprite_child`: the tk2dSprite and its animator sit on a child seated on the object (no offset, turn or scale). The recognizer
  (host/enemy_family.py and its Rust twin) and the bank cook (host/hk-fsm `enemy_family.rs`) read the art from that child, and the
  family table names the child's entity handle (`Family::art`).
* Art rotation: SetRotation and Rotate on that child turn the drawn sprite (`Env::art_rotation`), not the body. The caller keeps it
  (`Senses::art_rotation`, `Out::art_rotation`) and the draw adds it to the object's own turn.
* The body under gravity reports all four sides (up 1, right 2, down 4, left 8) and the sides it newly touches
  (`Senses::contacts_enter`), which step `PH_COLLISION_ENTER` before `PH_COLLISION_STAY` (CheckCollisionSideEnter). The authored
  Rigidbody2D gravity scale is in the family table (`Family::gravity_scale`).

A finite clip that ends between two ticks is now rounded up to the next tick (`Land` is 2 frames at 14 fps), as the critter cook does.
`walk-grass-hopper-tree` (card grass-hopper.mcd, seeded) counts the landings (`HK_FSM_ACTOR_CONTACTS`). Not presented: the corpse
(the Death Air and Death Land clips are not bound), the Grass Trail particles and the jump sound; the Damage Flash FSM is inert.

## Right-facing Gulka in Fungus1_12

The family `plant_turret_right` admits just level141:4505. Its controller and the two active
trees on Alert Range are distinct from the other eleven Gulkas. It shares their shot, burst and
corpse. The Spit Effect tree only turns off the absent flash, so its digest is checked but its
animation is still missing.

Alert Range detaches on the next frame without resetting its transform. The cooker converts the
four vertices of level141:2796 to world Q16 once. The actor tests the hero body against the
fixed polygon, while the child tree separately raycasts the terrain. A box around the trigger
would wake the turret at the empty corners. The linked table admits only one stationary
placement per such polygon.

`RotateTo.OnUpdate` runs every frame even though it has no everyFrame field. The cooker
schedules the update and the aiming module owns the handler next to the other targeting
actions. The Walker module remains unused on retail discs. The host replay checks the
same two shot times at zero and positive elevation, cover, close range and an empty corner.
