# Damage resolution

P15 step 4 asks for damage resolution to be centralized: hit source and type,
damage amount, invulnerability, contact rules, hit-stop, multi-hit cooldown and
death ordering. This is the audit of what the port does today, written before
changing anything, plus the one defect the audit found.

## Where damage is decided

Two separate systems, correctly separate.

**The Knight taking damage** goes through `Vitals::hurt`, which owns the whole
rule set: blue masks absorb first, the invulnerability window refuses a second
hit, `freeze_ticks` is the hit-stop, `recoil_ticks` and `recoil_speed` are the
knockback, `hazard_pending` routes a hazard to its respawn marker instead of a
recoil, and `death_ticks` orders the death. Every caller reaches it through
`cheats::Settings::hurt`, which layers two things on top: the Invincibility
cheat, which keeps hazard recovery but takes no damage, and the Shade Cloak,
which returns `Hurt::Ignored` for contact damage because the source's
`TakeDamage` returns while `cState.shadowDashing` for hazardType 1 only. Spikes
and acid still take the Knight back to his respawn marker mid-dash.

**An enemy taking damage** goes through `ActorHealth::hit`, which owns its own
rules: `evasion_ticks` is the multi-hit cooldown, `invincible` blocks, and
`damage_override` clamps to one. `SubtractHealth` clamps overkill at -50 rather
than wrapping, which the port matches.

## Baldur Shell (charm 5, partial)

The Windows assembly sets `blockerHits` to four in `PlayerData.SetupNewPlayerData` and
`PlayerData.MaxHealth`. Town’s `Bench Control` (level7, object 3934) calls `CharmUpdate` at
`Start Rest`, which calls `MaxHealth`. A new life or a bench rest restores the four
blocks. Healing with Focus, a room change and a spike or acid recovery preserve the count.

`Spell Control` (level4, object 910) enables `cState.focusing` on entering `Focus Start`
and clears it at cancel or finish. During that window `HeroController.TakeDamage` checks
charm 5, positive remaining hits and damage type 1. An already ignored hit spends nothing.
The original also gives a successful Carefree Melody shield priority. That effect is absent
here. The current cook contains contact type 1 and hazards 2 and 3. Its one-bit hazard
field would need extending before adding type 0, which also recoils but bypasses the shell.

`Blocker Shield` (level4, object 136, FSM 941) spends one block per accepted contact.
The fourth breaks the shell. A block still freezes and recoils the Knight and interrupts
Focus. The normal and blue masks stay intact and Grubsong pays nothing. The next contact
after the shell breaks uses normal damage rules.

Each accepted block arms the 0.2-second enemy push from `Pusher` (level4, object 60).
Three layer-17 polygons detect enemies on layer 11. The triggers are Hit L (35, eight vertices, 180°), Hit U (111,
four vertices, 90°) and Hit R (112, mirrored eight vertices, 0°). Each sends `BeginRecoil`
at magnitude 2 on entry. Enemy ticks advance the window for twelve ticks, so a damage freeze pauses it.
A moving target can leave and enter a trigger again. An active recoil cannot be replaced.
An overlap spanning two triggers starts the first in the authored child order (R, L, U),
which is a deterministic choice where the source physics callback order is unknown.

The HUD uses the 13 sprites from resources.assets library 21758 at 12 fps,
including the 15-tick pause on equip. The compact 8- and 16-pixel poses
occupy unused parts of the SOUL page, with one palette at (368, 482).
Room changes preserve the remaining hits. The position below the SOUL orb
still needs a capture comparison.

The shell around the Knight uses the five poses in library 21758. The shield opens over four frames at 20 fps, holds during Focus, and closes over three frames. A block interrupts it with the three-frame 18 fps impact. On the last block it holds the break pose until the original 0.83 second wait expires. Each pose uses one animation slot.

Missing presentation includes the impact crack, fragments, and the
close, impact and open sounds (clips 1230, 1318 and 1357).

## Every path that hurts the Knight

| Source | Call site | Amount |
| --- | --- | --- |
| Enemy contact | `enemies.rs`, in the actor loop | the actor's `contact_damage` |
| Enemy projectile | `enemies.rs`, through `tick_shots` | 1 |
| Static hazard volume | `main.rs`, after `world::hazard_contact` | the cooked volume's |
| The Hollow Shade | `main.rs`, on `shade_events.touched` | 1 |
| Falling out of the world | `main.rs`, when no region contains the Knight | 1, as a hazard |

## The defect

Four of those five call sites run the same response after a hit that was not
ignored:

    dialogue::cancel(); audio::hurt(); nail = Nail::new();
    nail_response = NailResponse::new(); focus.interrupt(); focus_audio::interrupt();

The fifth, falling out of the world, omits `dialogue::cancel()`. So a dialogue
open when the Knight leaves the world survives the hazard respawn, while the
same dialogue is cancelled by every other kind of damage. It is a narrow window,
since a dialogue is only open at a tablet or an NPC, but it is reachable and it
is wrong.

That is not a typo worth fixing in isolation. It is what a duplicated response
block produces: five copies, and the fifth drifted. The centralization step 4
asks for is the fix, because a new damage source then cannot forget a step.

## What it centralizes on

Two functions in `main.rs`, and no damage path outside them.

`respond_to_hurt(hurt, ...)` owns everything that follows a hit the Knight
actually took, including the `HK_DEATHS` count. The enemy paths compute their
`Hurt` inside `EnemyWorld::tick`, so they reach the response through this
directly.

`apply_hurt(..., damage, direction, hazard)` is the debit plus that response,
and it is what every other source calls. The per-source differences are inputs,
not variations: the amount and direction the caller already computes, `hazard`
to route to the respawn marker, and `player.shadow_dashing`, which is read off
the player rather than passed because no caller may forget it.

Grepping `main.rs` for `cheats.hurt(` or `HK_DEATHS` now returns two lines, both
inside these helpers. The fall-out-of-the-world path cancels dialogue like every
other, because it no longer has its own copy to drift.

## Not in this audit

The source's `damageMode`, parry invulnerability and the `INVUL_TIME_*` variants
beyond the plain and hazard windows, except where Desolate Dive uses them:
`SetDamageModeFSM(1)` from `Quake1 Down` to `Quake Finish` and the
`INVUL_TIME_QUAKE` window `QuakeInvuln` starts both let contact damage pass
(hazardType 1) and not spikes or acid, as the Shade Cloak's dash does, so they
reach the same `Hurt::Ignored` through `Player::ignores_contact`. Armour and shields, which no admitted enemy
has: the Zombie Shield and Guard are on the unsupported roster. Hit-stop is
implemented as `freeze_ticks` on the Knight only; the source also freezes the
attacker, which the port does not.
