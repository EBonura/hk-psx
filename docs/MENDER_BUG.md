# Mender Bug source contract

The guest uses the NPC pose bank for this encounter. `game/src/mender_bug.rs`
handles the breakable sign, the chance on scene entry, startle, flight, death
and the saved state that opens the Mender house. The original scene has
one Mender Bug in Crossroads_01 at (48.8383903503418, 11.011002540588379).
The object is level37:852. Its controller is the Mender Bug Ctrl FSM on
level37:4780.

| State | Sign | Mender | House |
| --- | --- | --- | --- |
| 0 | Original | Hidden | Shut |
| 1 | Stump on break, patched sprite next visit | One chance in fifty on each return after a break | Shut |
| 2 | Permanent stump once broken | Dead | Open |

A view change within the scene does not reroll the encounter. The stored
`menderSignBroken` bit is consumed by the roll while the bug is alive.
`menderState` records the first break and later the kill. The journal entry
uses the original `MenderBug` kill counter. Death has its own five emitters,
a directional ghost, both original uninfected sounds, hit stop and camera
shake. The Corpse Mender prefab falls using the shared corpse solver on
the source's straight floor. Its launch speed is zero and a 0.8 gravity
scale still applies.

## Why actor_sources refuses it

`walker_control` raises `Crawler outside the enemy layer: layer 19` on its first
check, because the GameObject sits on layer 19 rather than layer 11. That check
used to share a message with the bouncer one below it; the two are reported
apart now, because the layer is not what keeps this family out. Widening the
layer set to the three `NailSlash` gives its normal bounce on (11, 17, 19)
changes nothing here: the second check then refuses the Mender Bug on
`no single supported Crawler FSM`, since its FSM is `Mender Bug Ctrl`. No other
gate in `actor_sources` selects a recognizer: no `Climber`, no `Walker`, no
`LineOfSightDetector`, no `PersonalObjectPool`, and the name matches none of the
`Buzzer`/`Fly`/`Roller`/`Spitter` prefixes.

## What it is

An uninfected flavour creature, not a combatant. hp 1, enemyType 1, no geo drops,
no `Rigidbody2D`, no `Recoil`, no `DamageHero`: it cannot hurt the hero and it
dies to a single nail hit. `EnemyHitEffectsUninfected` and
`EnemyDeathEffectsUninfected` stand in for the infected pair.

The transform is not unit scale. Its world basis is
`[[0.8374961614608765, 0], [0, 0.8898497819900513]]`, which every existing
recognizer would refuse outright, so this encounter uses the scaled NPC pose
bank. The one enabled `BoxCollider2D` is
1.1518195867538452 by 1.9342988729476929 at offset 0, -0.14642231166362762, edge
radius 0, and that is a local box: the world body is the box through the scale
above.

`EnemyDeathEffectsUninfected`: `corpsePrefab` `sharedassets37.assets:68`
(`Corpse Mender`, a conventional `Corpse` + `ObjectBounce` + `Rigidbody2D`
prefab), `corpseFlingSpeed` 0, `corpseSpawnPoint` zero, `rotateCorpse` 0,
`effectOrigin` zero, `enemyDeathType` 0, `playerDataName` "MenderBug",
`doKillFreeze` 1.

## Animation

Library `sharedassets37.assets:158`, `playAutomatically` true, `isRealtime`
false, default clip index 0.

| index | clip       | frames | fps | wrapMode |
|-------|------------|--------|-----|----------|
| 0     | Idle       | 3      | 12  | 0 (loop) |
| 1     | Fly        | 4      | 12  | 0 (loop) |
| 2     | Death Air  | 4      | 15  | 2 (once) |
| 3     | Death Land | 2      | 12  | 2 (once) |
| 4     | Startle    | 6      | 12  | 2 (once) |

## The FSM

One `PlayMakerFSM`, `Mender Bug Ctrl`, start state `Init`. Its only global
transition is `ZERO HP` to `Killed`.

- `Init`: `GetOwner`, then `NextFrameEvent FINISHED` to `Dead?`.
- `Dead?`: read PlayerData int `menderState`. Equal to or greater than 2 goes to
  `Destroy`; less than 2 goes to `Sign Broken?`.
- `Sign Broken?`: PlayerData bool `menderSignBroken`. False goes to `Destroy`;
  true falls through to `Chance`.
- `Chance`: set `menderSignBroken` false, draw `RandomInt` over 1 to 50
  inclusive, and compare against 50. Only 50 itself (and the unreachable
  greater-than branch) continues to `Idle`; anything less goes to `Destroy`.
  This is the one in fifty appearance rate.
- `Destroy`: the `DestroySelf` action is disabled; the enabled action is
  `ActivateGameObject(self, activate false)`.
- `Idle`: loop the object's own `AudioSource` at volume 1 and the child
  `Hammer`'s at volume 0.15, then wait for `HERO ENTER`.
- `Direction`: `CheckTargetDirection` against the hero. Hero to the right sends
  `RIGHT`, which goes to `Fly Left`; hero to the left sends `LEFT`, which goes
  to `Fly Right`. The bug always flees away from the hero.
- `Fly Left`: `Flight Vector` = (-15, 20, -30).
- `Fly Right`: `Flight Vector` = (15, 20, -30), then read the transform x scale,
  multiply by -1 and write it back, which mirrors the sprite.
- `Startle` (from either): stop the loop audio, destroy the `Hammer` child, play
  a one shot (`sharedassets37.assets` file id 4 path id 22 through audio player
  file id 5 path id 4126, pitch 1 to 1, volume 1), and play `Startle` to
  completion, which sends `FINISHED` to `Fly`.
- `Fly`: play the `Fly` clip, swap the `AudioSource` clip and play it, disable
  the collider (`SetCollider(active false)`), and run `iTweenMoveBy` with
  `vector` = `Flight Vector`, `time` 1.0, `delay` 0, `orientToPath` false,
  `realTime` false, `stopOnExit` true, `loopDontFinish` true, `finishEvent`
  `DESTROY`. The serialized `easeType`, `loopType`, `space` and `axis` are stored
  as enum ordinals 12, 0, 0 and 0; the enum names are not in the serialized data,
  so only the `space` ordinal is safe to read as `UnityEngine.Space.World`.
- `Killed`: set PlayerData int `menderState` to 2.

## The hero trigger

The `HERO ENTER` event comes from the child `Hero Detect`, which carries a
trigger `BoxCollider2D` of 22.229999542236328 by 7.468674659729004 at offset
0, 0.5658745169639587, with local scale 1.194035291671753, 1.123785138130188
and local position 0.02, 1.63, -8.494688034057617. The child scale cancels the
parent scale exactly, so the world trigger is
`[37.7401, 9.2930, 59.9701, 16.7617]`, 22.23 by 7.469 units centred on
48.855, 13.027. Its `hero_detect_region` FSM has `Enter Event` "HERO ENTER",
`Exit Event` and `Stay Event` empty, `Send to Parent` true and `Deparent` false,
so the enter event is forwarded to the parent once and nothing else is sent.

## Controller

The behaviour is three states: hold `Idle` until the hero box overlaps the
trigger, play the six frame `Startle` once (half a second at 12 fps), then move
by the flight vector over one second with easeInSine while looping
`Fly`, with the body collider disabled for the whole flight, and remove the
actor. Nothing in that path reads terrain, gravity or recoil.

## Limits

- Guest randomness uses the SDK generator and a scene entry clock. The
  distribution and timing of the draw follow the source. A run cannot
  reproduce a specific Unity seed.
- The original iTween method maps ease ordinal 12 to easeInSine. The port
  uses a fixed-point sine for x and y. The escape has no z motion in the
  actor plane.
- Mender_startle uses the resident gap between geo and ambience. The original
  loops Mender_hum, Hammering and flap_fast still need bank space in
  Crossroads_01.
- Corpse physics uses the shared fixed-point solver. The landing and the
  unit-scale death clips still need an in-game comparison.
