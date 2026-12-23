# Lifeblood

Three scenes contain a Lifeblood cocoon. Each releases two Health Scuttlers
(Lifeseeds). They share a single texture bank and the same behavior. Each
has its own trigger, position, splat, collision exclusions and saved state.

| Scene | Scene ID | HealthCocoon | Trigger / terrain | Bound views |
| --- | ---: | --- | --- | ---: |
| Tutorial_01 | 0 | level6:12337 | 8330 / 8165 | 11 |
| Crossroads_ShamanTemple | 44 | level76:14324 | 9382 / 9182 | 9 |
| Fungus1_32 | 64 | level159:5727 | 3878 / 3787 | 9 |

## Source behavior

All observations come from the installed Windows Unity build, read without
modifying the installation. Detailed structures, method hashes and asset
provenance remain under ignored `.hkpsx/lifeblood/` and
`.hkpsx/lifeblood-provenance.json`.

- `level6:12337`, HealthCocoon on GameObject 973, sits at approximately
  `(56.9749,62.0903)`. Its nail trigger is the source box
  `[56.0283,62.0453,58.4683,65.4475]`. One valid hit opens it, disables both
  source colliders, and releases exactly two `sharedassets6.assets:436`
  Health Scuttlers. Ordinary decorative plant shells are separate Breakables.
- The authored fling uses speed 10–15, angle 40–140 degrees and ±0.5 units of XY
  spread. ScuttlerControl randomizes scale 1.35–1.5 and maximum speed 6–9. Its
  Rigidbody gravity scale 0.6 combines with source gravity 60 to give 36.
- Scuttlers grant health when struck, not by touching the Knight. Their first
  0.25 seconds reject hits. The three-frame landing animation plays at 12 fps.
  Run immediately accelerates away from the Knight by 0.3 per update. At a
  crossing it holds the previous facing and speed for one update, then reads
  the Knight's position again. The horizontal terrain ray follows velocity
  from the box centre to 0.1 units beyond its leading side. A wall launches
  the Scuttler at speed 5, angle 50–70 or 110–130 degrees. Running resumes
  after 0.5 seconds.
- The initial throw also uses `ObjectBounce` on prefab component 1170.
  Every four 50 Hz physics callbacks it samples position change and speed.
  A new contact above speed 1 reflects the sampled direction at 45% of that
  speed times a random 0.8–1.2. The landing animation runs once, even when
  the first contact immediately sends the Scuttler back into the air.
- ScuttlerControl.Heal waits 1.2 seconds, then sends `ADD BLUE HEALTH`. A registered
  Unity scene-unload callback performs a pending grant early and unregisters
  itself, preventing duplicate grants. `resources.assets:20959` adds exactly
  one to `healthBlue` per event.
- PlayerData.TakeHealth consumes `healthBlue` first and applies only positive
  overflow to ordinary health. Focus heals ordinary masks without replenishing
  blue masks. No-charm UpdateBlueHealth resets the temporary pool; MaxHealth
  calls this reset, while MaxHealthKeepBlue explicitly preserves it.

## Runtime integration

`game/src/lifeblood.rs` owns a fixed two-bug pool and one cocoon-open flag.
`Vitals.blue_health` stores the separate pool. Damage absorption occurs after
existing invulnerability/death/hazard admission checks, so ignored hits consume
neither pool. A blue-only hit still produces the normal admitted recoil or
hazard response.

Main ticks existing Lifeblood state before dispatching the current nail strike.
Newly spawned bugs and newly scheduled rewards therefore retain their full
15- and 72-tick delays. Lifeblood simulation pauses with gameplay and global
hit-freeze. Loading another view of the same Unity scene does not reset it.
Actual scene exits flush pending grants once and discard unstruck loose bugs,
while preserving the opened cocoon under its scene key. On entering a scene
the local flag is restored from that key's value. All three original PersistentBoolItem
components have semiPersistent set. Resting at a bench or dying clears the
opened value but keeps the key. Hazard respawns retain the remaining pool.

The key records the scene in `scenesEncounteredCocoon` when the cocoon opens.
A room visit alone does not count. The source's `GameMap.SetupMap` enables
`pin_blue_health` for mapped rooms with an encounter and a purchased Cocoon Pin.
These children have no pin FSM. Their positions and sprite come from the map
hierarchy, and the map and the cocoon share one saved entry per scene.
Town's Bench Control (level7, object 3934) calls CharmUpdate on Start Rest.
Rest Burst calls MaxHealth and sends UPDATE BLUE HEALTH. The port applies the
result at Rest Burst. `Vitals::rest_at_bench` heals ordinary masks and replaces
the temporary pool with the equipped charms' masks, including zero for a bare
board. Heart supplies two and Core four. Resting twice never stacks them.

The HUD uses the actual first Blue Idle pose from the source health collection,
placed after the normal masks. It is not a blue tint of a white-mask image.
The HUD reserves 22 blue mask slots. The native draw test exercises all 22.

## Art and memory

The startup-only bank is `data/lifeblood.hk`, with generated descriptors in
`data/lifeblood.rs`. It contains fourteen source frames: intact cocoon,
Spawn 4/Land 3/Run 4, the cocoon splat's first pose, and the blue HUD pose. No retail
asset is checked into shared documentation.

The bank occupies **4,902 of 5,120 bytes** reserved at VRAM halfword rectangle
`(352,96,32,80)`, including its CLUT. Textures are divided into lossless strips
where needed; thirty stored parts preserve every admitted frame's pixels.
The full VRAM allocation test also includes framebuffers, animation, scene
pages/palettes, existing HUD, dialogue, Geo and independent break effects.
No gameplay-time texture upload or new SPU allocation is required.

Native layout measurement gives `World` 304 bytes and `Bug` 144 bytes, with only two
bug slots and no heap. Generated metadata and packet storage are additional;
the final guest build report remains authoritative for total RAM/stack usage.
World drawing has an explicit 16-quad limit. The intact cocoon uses five parts;
two visible bugs plus the splat use at most six parts in the admitted states.

## Approximations and remaining work

- The 60 Hz solver schedules bounce samples every 0.08 s on the next simulation
  tick. It reflects confirmed flat floor contacts and vertical walls during
  the initial fling. Slopes, ceiling contacts, simultaneous collisions and
  friction remain approximate. The running ray tests the current cooked terrain
  after movement. Bugs outside the coverage apron wait for terrain.
- ScuttlerControl.Start reverses the flee direction when charm 27 is equipped.
  The port does not yet implement Joni's Blessing.
- Source variation uses a separate deterministic PRNG, not Unity's RNG sequence.
- Art shares a 15-color source RGB palette with the established ordered
  transparent/half/full alpha approximation. Intact cocoon and bug frames use
  the existing camera projection. The cyan splat retains its exact 2×3 world
  scale. The initial pose uses the resident 33×21 texture. Five later poses
  use a single animation slot at a time, up to 64×33.
- Cocoon sweat is missing. The blue mask scales and darkens using the first
  Blue Idle pose in place of the original appear and break frames.
  The source cocoon splat is **not a permanent remnant**: Splat2 has seven
  frames at 24 fps. Its visible poses start at ticks 0, 3, 5, 8, 10 and 13.
  At tick 15 it goes transparent. A full animation queue holds the resident
  pose for that render only. The following render picks up the current pose.
  Entering an already-open room never replays it. The native test runs the
  three scene clocks against their cooked terrain. Console capture is pending.
- A Blue Glob uses the original GlobControl scale interval of 0.6 to 1.6.
  Only bottom contact can start its landing pose. Wall and ceiling impacts
  leave it in flight under gravity. Other spatter still sticks on contact.
  The port uses swept terrain edges. The original uses a box and two extra
  inset support rays, playing Break at a poorly supported ledge. That test,
  Break, Wobble and the intermediate Fall and Land poses remain missing.
  Land has eight frames at 12 Hz and holds the last frame, whereas the
  two-cell particle approximation currently shows the first pose for 100 ticks.
- The particle bank supplies the flying cap, burst and Scuttler blood. The
  Scuttler's Splat child uses the same six poses, scaled at the bug’s
  location while its heal timer runs. Two simultaneous hits share the same
  texture request. The later poses stay linked. The Tutorial room
  cannot afford another two sectors for the approach pack.
  The shared white sprites are tinted cyan on submission. The cocoon's
  Fireball Hit still needs a visual check.
  Validate the particle placement and timing in all three scenes on hardware.
- ScuttlerControl.Hit plays two one-shots per bug. The template in
  sharedassets6.assets:1353 names resources.assets:1308 (enemy_death_sword)
  and 1248 (enemy_damage), each with its own 0.9 to 1.1 pitch draw. These
  clips use voices 15 and 5. A second bug hit in the same swing asks the enemy
  voice pool for its own two channels. Four layers can sound together when
  two pool channels are available. Boss sounds retain priority. Spatial
  playback remains open.

## Validation and route evidence

Run:

```sh
.venv/bin/python host/lifeblood.py
.venv/bin/python -m unittest discover -s tests -p test_lifeblood.py
cargo test --manifest-path shared/hk-sim/Cargo.toml --test lifeblood
cargo test --manifest-path shared/hk-sim/Cargo.toml vitals
cargo test --manifest-path shared/hk-cache/Cargo.toml residency
```

The targeted suite passed eight lifecycle/earned-health tests, eight Vitals
checks, ten residency checks and three host/native presentation checks. Tests
cover source hit lock and delayed grants, no touch reward, duplicate rejection,
scene unload versus view residency, landing/fleeing/bounce, deterministic fling,
blue-first damage and Focus, complete texture splitting and atlas ownership.
The native presentation harness compiles the actual runtime module with traced
GPU calls and verifies blue HUD placement, source art references and cocoon/bug
submission. It is not a substitute for an emulator screenshot or hardware test.

The source target lies in view 62, bounds `[48,59,72,75]`. Nearby source ledges
include x57–64/y45, x64–67/y50, x57–63/y52, x51–64/y57 and x64–69/y58.
The old whole-ascent planner (`.hkpsx/burst-fix2-ascent/`) assumed cleared
breakables and omitted damage, so its actual-CUE route never reached the cocoon.
On September 14 a new continuation from the user's extended crash recording
reached `(57.15,58.39)` on the actual CUE. Its local planner rejects the extracted
hazard polygons; without that check the first jump struck the authored stalactite.
Planning only generates controller inputs; it does not alter guest RAM or the disc.

The 6,168-poll controller tape at
`.hkpsx/lifeblood-validation-plan/attempt5.pxtape` now demonstrates the complete
interaction on the September 11 baseline (`6517d70`):

- The jumping upward nail strike opens the cocoon and releases two bugs.
- Horizontal attacks after landing strike both bugs. Grants arrive 72 simulation
  ticks later, and two original blue masks appear after the ordinary HUD masks.
- Returning to the stalactite produces blue/ordinary health pairs
  `(2,4) -> (1,4) -> (0,4) -> (0,3)`. The first two hits consume only the
  temporary pool; the third damages ordinary health.
- The actual-CUE replay completes without guest/CD/input/geometry-repair faults
  and with unchanged input hashes. Software captures of the cocoon, bugs and
  each health state were inspected. Evidence: `.hkpsx/lifeblood-validation-5/`,
  including `health-sequence.png` and `lifeblood-coverage.json`.

Reproduce against the current build, then check the observed interaction:

```sh
python3 tools/replay_cue.py --tape .hkpsx/lifeblood-validation-plan/attempt5.pxtape --output .hkpsx/lifeblood-recheck --screenshot-interval 30
python3 tools/validate_lifeblood.py --replay .hkpsx/lifeblood-recheck
```

Use a fresh output directory and inspect captures after guest changes. The
coverage gate rejects unearned masks, incomplete damage coverage and death/reset
masquerading as absorption. It does not establish hardware timing or complete
source effect/audio parity.

The current September 14 EXE was rechecked with that same tape in
`.hkpsx/progression-scalar-lifeblood/`: all four coverage checks pass, with zero
faults and unchanged inputs. `health-sequence.png` visibly records two, one and
zero blue masks followed by ordinary damage. Final state is region 44, ordinary
health 3, blue health 0, Geo 30, no deaths. Its crash-prefix burst still records
14 rejected particle spawns; that is separate from the two successful health
grants and remains an effects limitation.

### Which hit reached the Scuttler

In the installed assembly, HealthCocoon.OnTriggerEnter2D checks the Nail Attack
and Hero Spell tags. DamageEnemies.DoDamage delivers a HitInstance through
HitTaker.Hit. Once active, ScuttlerControl.Hit accepts generic damage too.
Its nail impact is specific to AttackTypes.Nail. Keep the route's nail and
Fireball shell openers, and process every damaging polygon or box queued for
live bugs. Preserve nail-first hit order for simultaneous contacts and use
the number hit by the nail to route impact effects. Dream Nail cannot kill.

The native HUD harness places both bugs five units apart at each authored
site, checks activation, and feeds two generic contacts or one ball and one
nail. In both cases two distinct grants must survive a room exit exactly
once. Expected nail impacts are zero and one respectively. The test supplies
contacts directly. Availability of a charm or its targeting AI is outside
this test. The spell impact prefab remains uncooked.
