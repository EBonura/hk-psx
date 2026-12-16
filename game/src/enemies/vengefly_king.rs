//! Fungus1_20_v02's Vengefly King in the guest: `hk_sim::vengefly_king` on a gravity-free body,
//! drawn from the boss bank host/vengefly_king.py cooks into the scene, with the rescue around it:
//!
//! - `Encounter Control`: once `zoteRescuedBuzzer` is set the King is never seated.
//! - `Unfurl` drops `Zote Buzzer Encounter` from its jaws. Zote's `Fall` hands straight to `Land`,
//!   so he plays `Land` once while gravity 1 takes him to the floor, and waits there for `SAVE`,
//!   the King's `deathBroadcastEvent`: `Save` sets `zoteRescuedBuzzer`. After `Stand`, the
//!   same body presents the spawned conversation prefab until the scene unloads.
//! - Each `Buzzer Summon` is one of the twenty `Buzzer`s seated parked below the room
//!   (host/vengefly_king.py): a second after the summon the fly is released where the spawner's
//!   tween ends, alert. The spawner's own descent and fade-in are not drawn.
//! - `Corpse Giant Buzzer` hangs where the King died (no Rigidbody2D) for `Init`, `Steam` and
//!   `Ready`; at `Blow` it is gone.
//!
//! Everything here is the `gruz_mother` room module's (host/code_modules.py): the resident side
//! asks whether the module is in, then calls these.
use super::{
    draw_bank_parts, Actor, ActorSpec, Draws, Params, Player, RunnerContext, RunnerEvent,
    RunnerEventKind, Runtime, SpawnState, ONE,
};
use hk_format::Room;
use hk_sim::vengefly_king::{self as vk, Action, Clip, Phase, VengeflyKing};

#[cfg(not(test))]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/vengefly_king_art.rs"));
/// The host tests have no cooked data: their fixture stands in (shared/hk-sim/tests/enemy_runtime.rs).
#[cfg(test)]
use crate::vengefly_king_art::*;

/// Zote's states here: not spawned, falling or standing where he landed.
const ZOTE_NONE: u8 = 0;
const ZOTE_FALLING: u8 = 1;
const ZOTE_LANDED: u8 = 2;
/// Gravity scale 1, and the fall clamp every body here uses.
const GRAVITY: i32 = 60 * ONE;
/// `ObjectJitter`'s 0.2 units.
const JITTER: i32 = 13107;

/// The King's run: its controller, the summons still descending and Zote.
#[derive(Clone, Copy)]
pub(super) struct King {
    pub(super) controller: VengeflyKing,
    /// Ticks left of each spawn point's descent (0: none under way).
    descending: [u8; 2],
    zote: [i32; 2],
    zote_vy: i32,
    zote_tick: u16,
    zote_state: u8,
    separated: bool,
    /// The buzz loop is offered (`loop_offer`); its stop ends only this loop.
    buzzing: bool,
    /// The corpse's RumblingMed.
    rumble: bool,
}
impl King {
    pub(super) fn gone(&self) -> bool {
        self.controller.phase() == Phase::Gone && self.zote_state == ZOTE_NONE
    }
}

fn bank(spec: &ActorSpec) -> crate::boss_art::Bank {
    #[cfg(not(test))]
    {
        crate::boss_art::Bank {
            anchor: spec.turn_clip,
            sprites: &VK_ART_SPRITES,
            clips: &VK_ART_CLIPS,
            sequence: &VK_ART_SEQUENCE,
        }
    }
    #[cfg(test)]
    {
        let _ = spec;
        crate::vengefly_king_art::BANK
    }
}

/// `Encounter Control`'s `State 1`: a rescue already made destroys the King on load.
#[inline(never)]
pub(super) fn seat(seed: u32) -> King {
    // A same-scene reload can reseat the King without changing the scene number.
    #[cfg(not(test))]
    crate::dialogue::seat_zote(None);
    let rescued = crate::persist::player(crate::player_data::ZOTE_RESCUED_BUZZER as u32);
    let controller = if rescued { VengeflyKing::gone() } else { VengeflyKing::new(seed) };
    unsafe { HK_VK_PHASE = controller.phase() as u32 }
    King {
        controller,
        descending: [0; 2],
        zote: [0; 2],
        zote_vy: 0,
        zote_tick: 0,
        zote_state: ZOTE_NONE,
        separated: false,
        buzzing: false,
        rumble: false,
    }
}

fn apply(actor: &mut Actor, k: &mut King, actions: vk::Actions) {
    for action in actions.iter() {
        match action {
            Action::RoarLock(on) => unsafe { super::ROAR_LOCK = on },
            Action::Shake(vk::Shake::Big) => crate::camera::request(crate::camera::Shake::Big),
            Action::Shake(vk::Shake::Average) => crate::camera::request(crate::camera::Shake::Average),
            Action::Zote => {
                k.zote = [actor.x + vk::ZOTE_OFFSET[0], actor.y + vk::ZOTE_OFFSET[1]];
                k.zote_state = ZOTE_FALLING;
                k.zote_vy = 0;
                k.zote_tick = 0;
            }
            Action::Summon(n) => {
                // The spawner appears now and descends (the guest's release queue takes one a tick, so the
                // second of a summon goes out a tick after the first).
                k.descending[n as usize] = 1 + n;
                unsafe { HK_VK_SUMMONED = HK_VK_SUMMONED.wrapping_add(1) }
            }
            Action::Sound(sound, pitch) => {
                use crate::scene_sfx as sfx;
                let event = match sound {
                    vk::Sound::Scream => sfx::BIG_BUZZER_SCREAM,
                    vk::Sound::Swoop => sfx::BIG_BUZZER_SWOOP,
                    vk::Sound::FinalHit => sfx::VK_FINAL_HIT,
                    vk::Sound::Gushing => sfx::VK_GUSHING,
                    vk::Sound::ZoteLand => sfx::ZOTE_LAND,
                    vk::Sound::ZoteWound => sfx::ZOTE_BATTLE_WOUND_02,
                };
                sfx::play_pitched(event, pitch as u32);
            }
            Action::MusicSilent => crate::music::boss_silence(60),
            Action::Rumble(on) => k.rumble = on,
            Action::Blown => {
                // `Blow`: the chunks fling and the last spray, then the corpse is gone; MUSIC STING DELAY.
                crate::boss_fx::request(crate::boss_fx::BURST, actor.x, actor.y, actor.scene);
                crate::music::sting(crate::music::BOSS_DEFEAT_TRACK);
            }
            Action::Play(_) => {}
        }
    }
    unsafe { HK_VK_PHASE = k.controller.phase() as u32 }
}

/// The spawners still descending, then Zote: both outlive the King's body.
fn tick_followers(actor: &Actor, k: &mut King, count: usize, edge: &impl Fn(usize) -> [i32; 4], emit: &mut impl FnMut(RunnerEvent)) {
    // The owner's AudioSource: volume 1 from `AudioPlay`, stopped by every antic's `AudioStop` and by the death.
    if k.controller.buzzing() {
        crate::scene_sfx::loop_offer(crate::scene_sfx::BIG_BUZZER_FLYING_LOOP, 4096, 4096);
        k.buzzing = true;
    } else if core::mem::take(&mut k.buzzing) {
        crate::scene_sfx::loop_stop(crate::scene_sfx::BIG_BUZZER_FLYING_LOOP);
    }
    // `Intro Roar` and `Roar Left`/`Right`: the wave and the blood leave his mouth.
    if matches!(k.controller.phase(), Phase::IntroRoar | Phase::SummonRoar) {
        use crate::hit_fx::Gush;
        let facing = k.controller.facing();
        let mouth = [actor.x + facing * 97_649, actor.y - 105_513];
        crate::hit_fx::roar(mouth, Some(if facing > 0 { Gush::KingRight } else { Gush::KingLeft }));
    }
    if k.rumble && k.controller.timer() % 30 == 1 {
        crate::camera::request(crate::camera::Shake::Small);
    }
    // The corpse's blood and smoke through `Steam` (the scene's boss look, host/hk-cook break_effects/fx.rs).
    if k.rumble && k.controller.timer() % 12 == 0 {
        crate::boss_fx::request(crate::boss_fx::BLEED, actor.x, actor.y, actor.scene);
    }
    for n in 0..2 {
        if k.descending[n] != 0 {
            k.descending[n] -= 1;
            if k.descending[n] == 0 {
                let at = vk::SUMMON_AT[n];
                emit(RunnerEvent {
                    scene: actor.scene,
                    source_id: actor.source_id,
                    position: at,
                    facing: 1,
                    kind: RunnerEventKind::ReleaseReserve,
                });
            }
        }
    }
    if k.zote_state == ZOTE_FALLING {
        k.zote_tick = k.zote_tick.saturating_add(1);
        let b = VK_ZOTE_BOX;
        let offset = b[0] + (b[2] - b[0]) / 2;
        let p = Params {
            gravity: GRAVITY,
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        let mut body = Player::spawn(k.zote[0] + offset, k.zote[1]);
        body.vy = k.zote_vy;
        body.grounded = false;
        body.step(p, 0, false, count, edge);
        k.zote = [body.x - offset, body.y];
        k.zote_vy = body.vy;
        if body.grounded {
            k.zote_state = ZOTE_LANDED;
            if k.controller.dead() {
                k.zote_tick = 0;
            }
            unsafe { HK_VK_ZOTE_LANDED = 1 }
        }
    } else if k.zote_state == ZOTE_LANDED {
        k.zote_tick = k.zote_tick.saturating_add(1);
        if k.controller.dead() {
            if k.zote_tick == vk::ZOTE_STAND {
                crate::scene_sfx::play(crate::scene_sfx::ZOTE_GET_UP);
            }
            if k.zote_tick == vk::ZOTE_CONVO {
                #[cfg(not(test))]
                crate::dialogue::seat_zote(Some(k.zote));
            }
            // Idle loops five frames at 12 fps, even on a very long visit.
            if k.zote_tick == vk::ZOTE_CONVO + 25 {
                k.zote_tick = vk::ZOTE_CONVO;
            }
        }
    }
}

/// One tick of the live King: its controller, then the body at the velocity it set.
#[inline(never)]
pub(super) fn advance(
    actor: &mut Actor,
    spec: &ActorSpec,
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
    context: RunnerContext,
    emit: &mut impl FnMut(RunnerEvent),
) {
    let Runtime::VengeflyKing(mut k) = actor.runtime else { return };
    if k.controller.phase() != Phase::Gone {
        let range = VK_RANGE;
        let hero = context.hero_body;
        let in_range = hero[0] <= range[2] && hero[2] >= range[0] && hero[1] <= range[3] && hero[3] >= range[1];
        let actions = k.controller.tick(vk::Senses {
            position: [actor.x, actor.y],
            hero: context.hero,
            in_range,
            markers: VK_MARKERS,
        });
        apply(actor, &mut k, actions);
        actor.walk.direction = k.controller.facing();
        if !k.controller.hanging() {
            fly(actor, &mut k, spec, count, edge);
        }
    }
    tick_followers(actor, &mut k, count, edge, emit);
    actor.runtime = Runtime::VengeflyKing(k);
}

/// The gravity-free body against terrain, as Gruz Mother's.
fn fly(actor: &mut Actor, k: &mut King, spec: &ActorSpec, count: usize, edge: &impl Fn(usize) -> [i32; 4]) {
    // tk2d writes the frame's box into the collider, so the body is the frame showing's.
    let b = frame_box(k, spec);
    let offset = b[0] + (b[2] - b[0]) / 2;
    let v = k.controller.velocity();
    let p = Params {
        speed: v[0].abs(),
        fall: 100 * ONE,
        half_width: (b[2] - b[0]) / 2,
        bottom: b[1],
        top: b[3],
        ..Params::ZERO
    };
    let mut body = Player::spawn(actor.x + offset, actor.y);
    if !k.separated {
        // It hangs where it was authored, its box into the ceiling; the first step out resolves it from the
        // terrain where it can, and flies on from where it hung where it cannot (Box2D pushes it out over a
        // few steps; the solver here steps out of an overlap the same way).
        let _ = hk_sim::resolve_actor_spawn(&mut body, p, count, edge);
        k.separated = true;
        actor.spawn_state = SpawnState::Ready;
    }
    body.vy = v[1];
    body.step(p, v[0].signum(), false, count, edge);
    actor.x = body.x - offset;
    actor.y = body.y;
}

/// The box tk2d last wrote into its collider (the frame showing's), mirrored to its facing, relative
/// to it: the nail's target and its DamageHero.
#[inline(never)]
pub(super) fn frame_box(k: &King, spec: &ActorSpec) -> [i32; 4] {
    let b = match bank(spec).frame(k.controller.clip() as usize, k.controller.timer() as u32) {
        Some(sprite) if VK_SPRITE_BOX.get(sprite).is_some_and(|b| *b != [0; 4]) => VK_SPRITE_BOX[sprite],
        _ => spec.bounds,
    };
    if k.controller.facing() > 0 {
        [-b[2], b[1], -b[0], b[3]]
    } else {
        b
    }
}

/// HealthManager TAKE DAMAGE (the hit that did not kill).
#[inline(never)]
pub(super) fn took_damage(actor: &mut Actor) {
    let Runtime::VengeflyKing(mut k) = actor.runtime else { return };
    let actions = k.controller.took_damage();
    apply(actor, &mut k, actions);
    actor.runtime = Runtime::VengeflyKing(k);
}

/// The death: the corpse takes the body's place, and `SAVE` reaches Zote (`Save` sets
/// `zoteRescuedBuzzer`).
#[inline(never)]
pub(super) fn died(actor: &mut Actor) {
    let Runtime::VengeflyKing(mut k) = actor.runtime else { return };
    let actions = k.controller.die();
    apply(actor, &mut k, actions);
    if k.zote_state != ZOTE_NONE {
        if k.zote_state == ZOTE_LANDED {
            k.zote_tick = 0;
        }
        crate::persist::set_player(crate::player_data::ZOTE_RESCUED_BUZZER as u32);
        unsafe { HK_VK_RESCUED = 1 }
    }
    actor.runtime = Runtime::VengeflyKing(k);
}

/// The corpse's three waits, the spawners still descending and Zote.
#[inline(never)]
pub(super) fn dead_tick(actor: &mut Actor, count: usize, edge: &impl Fn(usize) -> [i32; 4], emit: &mut impl FnMut(RunnerEvent)) {
    let Runtime::VengeflyKing(mut k) = actor.runtime else { return };
    if k.controller.phase() == Phase::Corpse {
        let actions = k.controller.tick(vk::Senses::default());
        apply(actor, &mut k, actions);
    }
    tick_followers(actor, &mut k, count, edge, emit);
    actor.runtime = Runtime::VengeflyKing(k);
}

/// The King or its corpse, and Zote.
#[inline(never)]
pub(super) fn draw(draws: &mut Draws, room: &Room, actor: &Actor, k: &King, spec: &ActorSpec, camera: (i32, i32)) {
    let b = bank(spec);
    if k.controller.phase() != Phase::Gone {
        let flash = if actor.health.dead { 0 } else { actor.health.flash };
        let mut at = (actor.x, actor.y);
        if k.controller.jittering() {
            // ObjectJitter 0.2 on x and y: a fresh offset each frame (a hash of the tick, not Unity's RNG).
            let t = k.controller.timer() as u32;
            let r = t.wrapping_mul(2654435761);
            let spread = |v: u32| ((v & 0xffff) as i32 - 0x8000) * JITTER / 0x8000;
            at = (at.0 + spread(r), at.1 + spread(r >> 16));
        }
        if let Some(sprite) = b.frame(k.controller.clip() as usize, k.controller.timer() as u32) {
            draw_bank_parts(draws, room, &b, sprite, at, k.controller.facing(), camera, flash);
        }
    }
    if k.zote_state != ZOTE_NONE {
        let pose = if k.zote_state == ZOTE_LANDED && k.controller.dead() {
            vk::rescued_pose(k.zote_tick)
        } else {
            (Clip::ZoteLand, k.zote_tick as u32)
        };
        #[cfg(not(test))]
        let pose = if pose.0 == Clip::ZoteIdle { crate::dialogue::zote_pose().unwrap_or(pose) } else { pose };
        if let Some(sprite) = b.frame(pose.0 as usize, pose.1) {
            // Zote's sprite faces right as authored.
            draw_bank_parts(draws, room, &b, sprite, (k.zote[0], k.zote[1]), -1, camera, 0);
        }
    }
}

/// Route telemetry: the King's `Phase` (as `hk_sim::vengefly_king::Phase` numbers it), the flies
/// its summons released, Zote on the floor, and the rescue written.
#[no_mangle]
pub static mut HK_VK_PHASE: u32 = 0;
#[no_mangle]
pub static mut HK_VK_SUMMONED: u32 = 0;
#[no_mangle]
pub static mut HK_VK_ZOTE_LANDED: u32 = 0;
#[no_mangle]
pub static mut HK_VK_RESCUED: u32 = 0;
