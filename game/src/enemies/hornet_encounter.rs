//! Hornet's three Greenpath sightings in the guest: `hk_sim::hornet_encounter` on an actor drawn
//! from the scene's actor bank (her NPC library's clips, host/hornet_encounter.py), reading and
//! writing PlayerData `hornetGreenpath`.
//!
//! She has no HealthManager and no DamageHero, so `EnemyWorld::tick` gives her no nail, spell,
//! Dream Nail or contact pass. GP1 and GP2 move by velocity alone (no collider of their own);
//! GP3's solid `Particle` box is solved against terrain with the actor solver from her jump on.
//! In `Idle` GP3 rests where she is authored, which in the source is on the floor.
//!
//! `advance` is the `pigeon` room module's (host/code_modules.py); the resident side asks whether
//! the module is in (`Actor::hornet_encounter`) before calling it.
use super::{Actor, ActorSpec, RunnerContext};
use hk_sim::hornet_encounter::{Action, Encounter, Phase, Senses, Sighting, Sound, WORLD_EDGE};
use hk_sim::{ActorController, Params, Player};

/// Sightings that left `Idle` (bit per `Sighting`), passed `Init`'s gate (bit 8 on) and were
/// destroyed after running (bit 16 on), since boot: the walk's still points.
#[no_mangle]
pub static mut HK_HORNET_SIGHTINGS: u32 = 0;
/// The last advanced sighting and its phase: `(sighting + 1) << 8 | phase`, 0 when none has run.
#[no_mangle]
pub static mut HK_HORNET_SIGHT_PHASE: u32 = 0;
/// `hornetGreenpath` as a sighting last read or wrote it.
#[no_mangle]
pub static mut HK_HORNET_GREENPATH: u32 = 0;

/// Everything the resident side reads (spawn, the tick's skip, the draw) is a field or a one-line
/// accessor, so no resident call reaches into the module: the cooked clip id is resolved here, in
/// `advance`, and kept.
#[derive(Clone, Copy)]
pub(super) struct Sighted {
    pub(super) controller: Encounter,
    pub(super) animation_tick: u32,
    /// The cooked clip playing (`Sighted::cooked_clip` of the controller's clip).
    pub(super) clip: u16,
}
impl Sighted {
    /// `playAutomatically`'s `Idle`, which is the spec's `walk_clip`, until `Init` runs.
    #[inline(always)]
    pub(super) fn new(sighting: u8, walk_clip: u16) -> Self {
        let sighting = match sighting {
            0 => Sighting::Gp1,
            1 => Sighting::Gp2,
            _ => Sighting::Gp3,
        };
        Self { controller: Encounter::new(sighting), animation_tick: 0, clip: walk_clip }
    }
    /// The cooked clip the controller is playing: slot 0 is `walk_clip`, 1 `turn_clip`, the rest
    /// the controller's array.
    fn cooked_clip(&self, spec: &ActorSpec) -> u16 {
        let ActorController::HornetEncounter { clips, .. } = spec.controller else {
            panic!("HornetEncounter runtime with other metadata")
        };
        let sighting = self.controller.sighting();
        match sighting.slot(self.controller.clip()) {
            Some(0) | None => spec.walk_clip,
            Some(1) => spec.turn_clip,
            Some(slot) => clips[slot - 2],
        }
    }
}

/// One 60 Hz step: the two range overlaps against the Knight's body, the FSM, then the body.
// Its own function so the sighting can stream as a code module.
#[inline(never)]
pub(super) fn advance(
    actor: &mut Actor,
    h: &mut Sighted,
    spec: &ActorSpec,
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
    context: RunnerContext,
) {
    if h.controller.gone() {
        return;
    }
    let sighting = h.controller.sighting() as u32;
    let origin = [actor.x, actor.y];
    let hero = context.hero_body;
    let field = crate::player_data::HORNET_GREENPATH;
    let senses = Senses {
        counter: crate::persist::int(field),
        turn_range: h.controller.turn_range(origin).is_some_and(|b| super::overlap(hero, b)),
        evade_range: super::overlap(hero, h.controller.evade_range(origin)),
        spell_cast: context.spell_cast,
    };
    let before = h.controller.phase();
    h.animation_tick = h.animation_tick.saturating_add(1);
    let actions = h.controller.tick(senses);
    apply(actor, h, spec, actions);
    let after = h.controller.phase();
    unsafe {
        if before == Phase::Init {
            HK_HORNET_GREENPATH = senses.counter as u32;
            if after != Phase::Gone {
                HK_HORNET_SIGHTINGS |= 1 << (8 + sighting);
            }
        }
        if matches!(before, Phase::Init | Phase::Idle) && !matches!(after, Phase::Idle | Phase::Gone) {
            HK_HORNET_SIGHTINGS |= 1 << sighting;
        }
    }
    actor.walk.direction = h.controller.facing();
    let v = h.controller.velocity();
    let solved = h.controller.sighting().has_body()
        && matches!(h.controller.phase(), Phase::Leave | Phase::InAir | Phase::Land | Phase::JumpOut);
    if solved {
        // `gravityScale` 1 on the Physics2DSettings 60, against terrain only: her `Particle` layer
        // does not collide with the Knight. The box is the cooked one, which she never mirrors.
        let b = spec.bounds;
        let offset = b[0] + (b[2] - b[0]) / 2;
        let p = Params {
            speed: v[0].abs(),
            gravity: hk_sim::hornet_encounter::GP3_GRAVITY,
            fall: 100 * hk_sim::ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        let mut body = Player::spawn(actor.x + offset, actor.y);
        body.vy = v[1];
        let before = body.x;
        body.step(p, v[0].signum(), false, count, edge);
        // A blocking contact zeroes the normal velocity (Box2D, no friction).
        let vx = if v[0] != 0 && body.x - before != v[0] / 60 { 0 } else { v[0] };
        actor.x = body.x - offset;
        actor.y = body.y;
        actor.vy = body.vy;
        actor.grounded = body.grounded;
        let landed = h.controller.moved([vx, body.vy], body.grounded);
        apply(actor, h, spec, landed);
    } else {
        actor.x += v[0] / 60;
        actor.y += v[1] / 60;
    }
    // The source keeps her for the rest of her wait, by when she is far outside the room; take her
    // off the board at the edge of the validated coordinate range rather than let her leave it.
    if actor.x.abs() > WORLD_EDGE || actor.y.abs() > WORLD_EDGE {
        actor.x = actor.x.clamp(-WORLD_EDGE, WORLD_EDGE);
        actor.y = actor.y.clamp(-WORLD_EDGE, WORLD_EDGE);
        h.controller.leave();
    }
    unsafe {
        HK_HORNET_SIGHT_PHASE = (sighting + 1) << 8 | h.controller.phase() as u32;
        if h.controller.gone() && before != Phase::Init {
            HK_HORNET_SIGHTINGS |= 1 << (16 + sighting);
        }
    }
}

fn apply(actor: &Actor, h: &mut Sighted, spec: &ActorSpec, actions: hk_sim::hornet_encounter::Actions) {
    use crate::scene_sfx as sfx;
    for action in actions.iter() {
        match action {
            Action::Play(_) => {
                h.animation_tick = 0;
                h.clip = h.cooked_clip(spec);
            }
            Action::SetCounter(value) => {
                crate::persist::set_int(crate::player_data::HORNET_GREENPATH, value);
                unsafe { HK_HORNET_GREENPATH = value as u32 }
            }
            Action::Sound(sound) => {
                let event = if sound == Sound::Yell {
                    sfx::HORNET_YELL_03
                } else if sound == Sound::Jump {
                    sfx::HORNET_JUMP
                } else {
                    sfx::HORNET_LAND
                };
                sfx::play_at(event, [actor.x, actor.y]);
            }
            // `CameraLockArea H` is cooked as an authored lock area and not switched per save,
            // and GP1's `Grass` burst is not presented (host/hornet_encounter.py limitations).
            Action::RemoveCameraLock | Action::Grass => {}
        }
    }
}
