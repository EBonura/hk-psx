# The Hollow Shade, Geo loss and the soul limiter

`shared/hk-sim/src/shade.rs` ports the PlayMaker `Shade Control` FSM of the
`Hollow Shade` prefab; `game/src/shade.rs` runs it, owns the persistent record
and draws it; `host/shade.py` audits the prefab and cooks its art. Source
records and CIL are in .hkpsx/shade/CONTRACT.md.

## Death

Hero Death Anim drains SOUL to zero, moves the whole wallet into `geoPool`,
records the Shade (scene, position and `shadeHealth` = clamp(maxHealth / 2,
1, 99), whose own HP is `nailDamage` times that, so 10 here) and starts the
soul limiter. A second death forfeits the earlier Shade's Geo.

The Windows build has 266 tagged objects across 77 of the 87 base scenes.
The cook reads each marker's world position and Spawn Offset. At death the
guest compares squared Q16 distances, then applies the winning offset.
All markers have world Z zero. Exact ties keep the first cooked object.
The death position is the fallback when no marker is active. Only the
resolved position goes into the existing save fields, so an old save keeps
its recorded coordinates.

Fungus1_04's lower marker requires `hasDash`. While Hornet lives, a Shade
can appear there only when the room-loan table assigns its art a slot
(see HORNET.md). Crossroads_ShamanTemple
has one marker with offset (4, 10). Fungus1_26's marker selects Special Type 1.
The Lake state disables Alert Range New and enables Alert Range Lake. The
box extends 12.51 units left and 0.50 right at spawn. Its parent receives
ALERT on entry, without the circle's sight requirement. The box mirrors with
the Shade and tracks overlap during combat, including a retreat into Idle.

The save retains the original death target and starting HP while the live
instance moves and takes damage. Scene re-entry uses that target again.
Crossing an internal view boundary preserves the fight, including wounds,
remaining casts, flying projectiles and any recovery animation. A new death
can still place a new Shade in the same scene.
Only the exact stored Lake marker position selects the box. An older save
with a moving Shade's coordinates cannot recover its original marker.

## The Shade

It spawns when the Knight enters the scene that recorded it. Init faces the
Knight once at placement. The Lake special case forces the original left
facing instead. Fly, Position and Fireball Pos turn when the Knight crosses
to the other side. Outside the Lake, the Shade stays idle until the
hero is inside its 7.27-unit alert circle with a clear line of sight, then
Startle and Fly: ChaseObject accelerates 0.2 per fixed step per axis and
ChaseObjectV2 adds 0.16 along the direction, both clamped to 4 units/s. After
1 to 2 s it takes the attack chain (see "The Shade's spells"), which without a
cast falls straight through to Position: DistanceFly holds 3 units out while always
levelling with the hero's y (`targetsHeight`), and a hero within 5 units and
0.2 of the Shade's own height triggers Slash Antic, a half-second wind-up,
then an 8 units/s lunge whose five-point damage polygon is live for the five
ticks of the Slash state alone.
Drifting more than 25 units (`Max Roam`) from the spawn retreats and resets it
to Idle: the iTween takes it back over 1 s on easeInOutCubic, and its collider
is off from Retreat Start to Retreat Reset, so it can neither be hit nor hurt
the Knight on the way. Contact and the Slash each deal 1. The Hollow Shade
body (resources.assets:4541) stays active as Shade Control enables its
separate Slash child (5782). The body's upper edge is 0.20 units above
the origin and the Slash reaches only 0.017 there. The guest checks both
volumes and reports one contact if either touches. The parent HealthManager
has enemyType 3, so nail hits do not grant SOUL.

A nonlethal blow also moves the Shade. Recoil on the root has speed 15,
duration 0.15 s, and no freeze or upward suppression. The guest accumulates
50 Hz steps, sweeps the leading face with three parallel terrain rays from
0.1 units inside it, and ends the displacement at the first obstruction.
The chase velocity, saved marker and saved health do not change with the
sweep. This tests cooked terrain edges, so frame phase and level geometry
can still differ from Unity. A lethal blow goes directly to Death Start.

The Knight responds separately. The root is on layer 11 without a
NonBouncer or BigBouncer. NailSlash checks that collider on trigger entry
and stay even during damage evasion. The player can pogo off its body
without parrying the Slash child. Only the child grants parry invulnerability.
Its nail_clash_tink FSM checks the layer-16 Clash Tink contour against the
same blade. Slash and AltSlash have distinct damage and Tink contours, so
a parry can also occur just beyond the edge of the damage polygon.

The lethal update runs the corpse's Death Start. It returns the pool to the
wallet and clears the saved record even when the pool is empty. The SOUL
limit follows that record on the next hero parameter refresh. Saving or
leaving the room during the death animation cannot revive the Shade. Its
art stays pinned while the corpse plays out. `HK_SHADE_KILLS` counts
completed animations, so check the wallet, `HK_SHADE_PRESENT` and
`HK_SHADE_GEO_POOL` for the earlier recovery.

The nail entering the live Slash parries it once a Slash (`nail_clash_tink`,
the same FSM as the Mawlek's arms, through `nail_parry`): `NailParry`'s 0.25 s
of parry invulnerability, EnemyKillShake, the parry sound where the scene's
bank has it, and the recoil the slash's direction picks (back from a side
slash, down from an up slash, a bounce from a down slash). The Shade ignores
the PARRIED it is sent, as Shade Control has no transition for it.

While a Shade is owed, `StartSoulLimiter` caps the vessel at 66 rather than
99, and the HUD bar with it.

## The Shade's spells

Hero Death Anim's `Set Shade` copies the Knight's `fireballLevel` into
`shadeFireballLevel`, and `Check MP` sets `shadeMP` from `MPReserveMax` (0, 33,
66, 99 or 132 SOUL of reserve vessels give 1 to 5 casts); the port writes both
into PlayerData (ids 115 and 116) at the death, and the Shade's `Init` reads
them when it spawns (`Spells`). `shadeQuakeLevel` and `shadeScreamLevel` are
not kept: no first-part run owns Desolate Dive or Howling Wraiths, and
`host/shade.py` fails the cook if `Quake?`, `Scream?`, `Will Quake` or `Will
Scream` stops being gated on its level above 0. A first-part Shade therefore
has Vengeful Spirit or nothing, and one cast (two with a fused vessel).

Fly's ATTACK and Position's END run `Quake?` and `Scream?` (both fall
through), then Attack Choice: FIREBALL at .2 against SLASH at .8. Sp Check sends
a FIREBALL back to the roll without Fireball Level 1 or a cast left, so then
only SLASH comes of it (and the port draws no roll: a Shade without a cast
draws exactly what it drew before). With both, Fireball Pos spends one of `SP`
and holds 12 units out, level with the Knight (DistanceFly 12, speed 4,
acceleration .2), until he is within 1 of that distance and level or 3 s pass.
Cast Antic slows both speeds to .8 a fixed step for .5 s; Cast Charge stops it,
and Left 2 or Right 2 set `X Speed` to 10 away from the side it faces and
make a Shade Cast Ring at it (scale 2). After Charge Wait's .25 s, Shoot R or
Shoot L makes the Shadow Ball at the Shade, flying 20 units a second toward the
side it faces, and Cast sets the Shade's speed to `X Speed` (the recoil),
shakes the camera (`AverageShake`) and plays Cast; Decel slows it by .9 a
fixed step until the clip ends (40 ticks), and Cooldown does the same for .25 s
before Fly. The ball is a gravity-free trigger: no terrain stops it. Its
`Shadow ball` FSM waits 1 s, then Fade plays Fireball End (it multiplies a copy
of the speed and never sets it back, so the ball keeps flying) and destroys it;
its `damages_hero` hurts 1 throughout. It is an object of its own, so it flies
on when the Shade dies or retreats.

Drawn: Cast Antic, Cast Charge and Cast, the Cast Ring (at the sprite's unit
density, its quad at the ring's 2x scale) and the ball's Fireball (looping from
frame 1, tk2d LoopSection) and Fireball End. Every effect frame wider or taller
than an animation slot is cut into slot-sized pieces at the cook. All of it is
in `art_shade` (30,386 bytes before, 50,092 now; a third palette row). Not
presented: Cast Antic's ObjectJitter, `Black Wave Default R` (a
WaveEffectControl sprite) and the ball's light. Charge Wait plays
`hollow_shade_fireball`.
`HK_SHADE_BALLS` counts the balls cast and `HK_SHADE_BALL_HITS` the
ticks one overlapped the Knight.

The Shade's clips now follow their tk2d wrap modes: `TurnToFly` (LoopSection
from frame 4) loops its flying frames after a turn where the port used to hold
its last frame, and Cast Charge ping-pongs.

## Presentation

The Shade can appear in any scene. Its carried pack streams into the shared
64x64 animation slots under keys above `SCENE_TEXTURE_CAPACITY`. The current
pack has two resident 16-colour CLUTs above the dialogue palette.

Slash and its Slash Effect child both play two frames at 24 fps. Each effect
fits in the unused rows below the corresponding body frame, so one cache
key selects both. The effect draws behind the body at the child's local
scale and offset. Slash Box disables damage while leaving the child visible
until Slash CD deactivates it. A parry uses the shared FreezeMoment(3) and
NailParryRecover path.

Particles (`shade.rs` `fx`) use the `hit_fx` pool: the trail, the retreat's and
the charge's streams, the ball's, the burst of a hit and the ring of its death,
with the slashes `EnemyHitEffectsShade` and `Death Start` throw. The source's
rates are thinned to what the pool holds. Its four sounds (`hollow_shade_startle`,
the sword, the fireball and the death scream) are in the Focus bank, which every
room keeps, in the bytes freed by ending `hero_fireball` 60 dB under its peak
(`focus_audio.rs` `SILENCE_DB`). Its flight loop, `hollow_shade_fly`, has no room.

Outstanding presentation includes death orbs, the Soul Orb HUD event, the
light, Nail Clash Effect and the map compass.
Journal and story records and the Quake, Scream, Friendly and Jar branches
are still incomplete.

## When the card is written

Never on its own. The source autosaves on a bench rest and again on death;
this port asks instead. Sitting heals and sets the respawn marker as the source
does, then a "Save game?" prompt takes Yes or No, and only Yes writes. Death
records the Shade, the Geo pool and the soul limiter in memory alone, so they
reach the card on the next confirmed bench save or Save and Quit. That is a
deliberate departure from the source, at the project owner's request, not an
unimplemented autosave.

## Saving safely

`Card::write` frees a file's directory entry before writing its data and only
restores it at the end, so a save that used one file spent roughly 190 ms in a
state where the old copy was already unfindable and the new one not yet
readable. Measured by stopping the emulator at cycle points across the write:
every cut in that window left a card the game could not load at all, with the
previous save destroyed. `game/src/save.rs` now alternates between two files,
each carrying a sequence number, and takes the valid record with the higher
sequence at boot. An interrupted write therefore never touches the copy being
relied on. `tools/validate_power_cut.py`, which the build runs after the
routes, cuts power early, mid, late and just past the transfer and requires a
loadable save every time.

## Routes

`kings-death` kills the Knight for real: it walks the King's Pass traversal
with the nail silent past the fifth breakable, so the Crawler there survives
and the sixth obstacle stays unbroken, leaving the Knight standing beside both
until it dies. Check the new marker position before the Shade starts moving.
The wallet is zero, so the Geo transfer is the other route's job.

The old `kings-return` recipe assumed that dying wrote a card. For a
reload check, use Save and Quit after respawning, then Continue and
recover the Shade. Verify that a second death replaces the stored record.

`town-shade` boots from `tools/cards/town-shade.mcd`, a card whose save record
already carries a Shade six units from the Dirtmouth bench with a 99-Geo pool,
so the whole loop is exercised without a recorded death: it spawns, chases,
takes three masks off the Knight, dies to the nail, and returns the pool on top
of the saved six.
