//! Crossroads_01, level37. Sign Control (114), Mender Bug Ctrl (852) and
//! Hero Detect (853). One visit is a scene entry, never a camera bank load.
use crate::player_data::{PlayerData, MENDER_SIGN_BROKEN, MENDER_STATE};
use hk_sim::{HeroAttacks, ONE};

// BoxCollider2D world corners, rounded once after transforming the local boxes.
pub(crate) const SIGN: [i32; 4] = [3282275, 627841, 3301159, 898892];
const BUG: [i32; 4] = [3169063, 656677, 3232282, 769480];
const DETECT: [i32; 4] = [2473338, 609026, 3930203, 1098493];
const X: i32 = 3200673;
const Y: i32 = 721617;
// sharedassets37.assets:68, with the prefab's unit scale. EnemyDeathEffects
// copies only the signs of the actor's scale, not its magnitude.
const CORPSE: hk_sim::CorpseSpec = hk_sim::CorpseSpec {
    air_clip: 3,
    land_clip: 4,
    bounds: [-50345, -58637, 53057, -6144],
    spawn_offset: [0, 0],
    bounce_factor: 13107,
    fling_speed: 0,
    gravity: 48 * ONE,
    breaker: false,
    smash_bounces: 0,
    remove_after_land: 0,
    hold_ticks: 0,
};
// There is no horizontal motion. The cook verifies the uninterrupted
// level37:3167 edge below the spawn in the NPC's own bank.
const FLOOR: [[i32; 4]; 1] = [[63 * ONE, 10 * ONE, 40 * ONE, 10 * ONE]];
const STARTLE: u8 = 30; // six frames at 12 Hz
const FLIGHT: u8 = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Gone,
    Idle,
    Flee,
    Dead,
}

pub struct Visit {
    phase: Phase,
    age: u8,
    right: bool,
    corpse: Option<hk_sim::Corpse>,
}

#[derive(Default)]
pub struct Impact {
    /// The sign's independent FlingObjects direction. A slash can hit
    /// both the sign and its repairer, or only one of them.
    pub sign_fling: Option<core::num::NonZeroU8>,
    pub killed: bool,
    pub nail: bool,
    pub direction: u8,
}

impl Visit {
    const EMPTY: Self = Self { phase: Phase::Gone, age: 0, right: false, corpse: None };

    fn enter(pd: &mut PlayerData, roll: impl FnOnce() -> u32) -> Self {
        let mut visit = Self::EMPTY;
        if !dead(pd) && pd.flag(MENDER_SIGN_BROKEN) {
            // Chance repairs the sign regardless of the random outcome.
            pd.put(MENDER_SIGN_BROKEN, false);
            if roll() == 50 {
                visit.phase = Phase::Idle;
            }
        }
        visit
    }

    #[inline(always)]
    fn step(&mut self, pd: &mut PlayerData, hero: [i32; 4], hits: &HeroAttacks) -> Impact {
        if let Some(body) = &mut self.corpse {
            if body.phase != hk_sim::CorpsePhase::Rest {
                body.tick(CORPSE, FLOOR.len(), &crate::world::terrain(&FLOOR));
            }
        }
        let mut result = Impact::default();
        for hit in hits.iter() {
            if hit.attack_type().is_none() {
                continue;
            }
            if !pd.flag(MENDER_SIGN_BROKEN) && hit.hits(SIGN) {
                pd.put(MENDER_SIGN_BROKEN, true);
                if pd.get(MENDER_STATE) == 0 {
                    pd.set(MENDER_STATE, 1);
                }
                result.sign_fling = core::num::NonZeroU8::new(4 + hit.cardinal());
                // Dust Hit Med at Self, the transform of level37:114. The camera and
                // the resident clip are triggered once by frame.rs from this impact.
                #[cfg(not(test))]
                crate::fx::raise(MENDER_SCENE, crate::fx::HIT_DUST, [3302173, 773325]);
            }
            // SetCollider(false) happens on entering Fly, after Startle.
            if (self.phase == Phase::Idle || self.phase == Phase::Flee && self.age < STARTLE)
                && hit.hits(BUG)
            {
                pd.set(MENDER_STATE, 2);
                result.killed = true;
                result.nail = hit.attack_type() == Some(hk_sim::hero_attack::AttackType::Nail);
                result.direction = hit.cardinal();
                self.phase = Phase::Dead;
                self.corpse = Some(hk_sim::Corpse::drop_at(CORPSE, X, Y, 1, X as u32));
                self.age = 0;
            }
        }
        match self.phase {
            Phase::Idle if hero[2] >= DETECT[0] && hero[0] <= DETECT[2]
                && hero[3] >= DETECT[1] && hero[1] <= DETECT[3] => {
                self.right = hero[0] + hero[2] < 2 * X;
                self.phase = Phase::Flee;
            }
            Phase::Flee => {
                self.age += 1;
                if self.age == STARTLE + FLIGHT {
                    self.phase = Phase::Gone;
                }
            }
            _ => {}
        }
        result
    }

    #[inline(always)]
    fn offset(&self) -> [i32; 2] {
        if let Some(body) = self.corpse {
            return [body.x - X, body.y - Y];
        }
        if self.phase != Phase::Flee || self.age < STARTLE {
            return [0, 0];
        }
        // iTween.GetEasingFunction case 12 calls easeInSine. 90 degrees in 60 ticks.
        let t = i32::from(self.age - STARTLE);
        let gain = ONE - crate::sine::sin(90 * ONE - t * (3 * ONE / 2));
        [if self.right { 15 * gain } else { -15 * gain }, 20 * gain]
    }
}

pub fn dead(pd: &PlayerData) -> bool {
    pd.get(MENDER_STATE) >= 2
}

#[cfg(not(test))]
use crate::{modules, npc_pose::{MENDER_SCENE, MENDER_SIGNS, MENDER_SOURCE}, player_data, world::Npc};

#[cfg(not(test))]
static mut VISIT: Visit = Visit::EMPTY;

#[cfg(not(test))]
pub fn enter(scene: usize, clock: u32) {
    if scene == MENDER_SCENE {
        // Draw once per eligible visit. A new seed at entry avoids
        // repeating the same failed roll on every boot from a saved game.
        let next = Visit::enter(player_data::store(), || psx_fx::NrLcg::new(clock).below(50) + 1);
        unsafe { VISIT = next };
    }
}

#[cfg(not(test))]
#[inline(always)]
pub fn tick(scene: usize, hero: [i32; 4], hits: &HeroAttacks) -> Impact {
    if scene == MENDER_SCENE && modules::here(modules::MENDER_BUG) {
        tick_here(hero, hits)
    } else {
        Impact::default()
    }
}

#[cfg(not(test))]
#[inline(never)]
#[optimize(size)]
fn tick_here(hero: [i32; 4], hits: &HeroAttacks) -> Impact {
    let visit = unsafe { &mut *(&raw mut VISIT) };
    let result = visit.step(player_data::store(), hero, hits);
    if visit.phase == Phase::Flee && visit.age == 0 {
        crate::scene_sfx::play_at(crate::scene_sfx::MENDER_STARTLE, [X, Y]);
    }
    if result.killed {
        use crate::fx;
        // Hit and death each own their effects. The Mender's two ghost
        // prefabs and white wave are the same ones Hornet uses.
        for owner in [
            fx::BOSS_HIT,
            fx::HORNET_GHOST_RIGHT + result.direction as usize,
            fx::BOSS_BLEED,
            fx::HORNET_GHOSTS_1,
            fx::HORNET_GHOSTS_2,
            fx::BOSS_BURST,
        ] {
            fx::raise(MENDER_SCENE, owner, [X, Y]);
        }
    }
    result
}

#[cfg(not(test))]
#[inline(always)]
pub fn apply(scene: usize, view: usize) {
    if scene == MENDER_SCENE && modules::here(modules::MENDER_BUG) {
        apply_here(view);
    }
}

#[cfg(not(test))]
#[inline(never)]
#[optimize(size)]
fn apply_here(view: usize) {
    // Mended hides the original and enables the patched child, including
    // on later visits. A subsequent strike leaves only the base.
    let pd = player_data::store();
    let form = if pd.flag(MENDER_SIGN_BROKEN) { 2 } else { u8::from(pd.get(MENDER_STATE) > 0) };
    for &(slot, draw, art) in MENDER_SIGNS {
        if slot as usize == view && art != form {
            crate::render::set_visible(draw as usize, false);
        }
    }
}

#[cfg(not(test))]
pub fn place(scene: usize, mut npc: Npc) -> Option<Npc> {
    if scene == MENDER_SCENE && npc.source_id == MENDER_SOURCE {
        let visit = unsafe { &*(&raw const VISIT) };
        if visit.phase == Phase::Gone {
            return None;
        }
        let [x, y] = visit.offset();
        npc.position[0] += x;
        npc.position[1] += y;
    }
    Some(npc)
}

#[cfg(not(test))]
pub fn mirrored(scene: usize, npc: Option<Npc>) -> bool {
    scene == MENDER_SCENE && npc.is_some_and(|n| n.source_id == MENDER_SOURCE) && unsafe { VISIT.right }
}

#[cfg(not(test))]
pub fn pose(clock: u32) -> (usize, u32) {
    let v = unsafe { &*(&raw const VISIT) };
    if let Some(body) = v.corpse {
        return (body.clip(CORPSE) as usize, body.animation_tick);
    }
    match v.phase {
        Phase::Flee if v.age < STARTLE => (1, u32::from(v.age)),
        Phase::Flee => (2, u32::from(v.age - STARTLE)),
        _ => (0, clock),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hk_sim::{hero_attack::Source, HeroHit};

    fn strike(bounds: [i32; 4]) -> HeroAttacks {
        let mut hits = HeroAttacks::new();
        hits.push(HeroHit::spell_box(Source::Fireball, bounds, 15, 1));
        hits
    }

    #[test]
    fn sign_repairs_once_each_visit_until_the_death_gate() {
        let mut pd = PlayerData::new();
        let mut v = Visit::enter(&mut pd, || panic!("unbroken"));
        assert_eq!(v.phase, Phase::Gone);
        let mut active = 0;
        for n in 1..=50 {
            assert_eq!(v.step(&mut pd, [0; 4], &strike(SIGN)).sign_fling.unwrap().get(), 4);
            assert!(v.step(&mut pd, [0; 4], &strike(SIGN)).sign_fling.is_none());
            assert_eq!(pd.get(MENDER_STATE), 1);
            assert!(!dead(&pd));
            v = Visit::enter(&mut pd, || n);
            active += u8::from(v.phase == Phase::Idle);
            assert!(!pd.flag(MENDER_SIGN_BROKEN));
        }
        assert_eq!(active, 1);
        v.step(&mut pd, BUG, &HeroAttacks::new());
        assert_eq!(v.phase, Phase::Flee);
        let kill = v.step(&mut pd, BUG, &strike(BUG));
        assert!(kill.killed && !kill.nail);
        assert!(!v.step(&mut pd, BUG, &strike(BUG)).killed);
        assert!(dead(&pd));
        assert_eq!(v.phase, Phase::Dead);
        assert_eq!(v.corpse.unwrap().clip(CORPSE), 3);
        for _ in 0..90 {
            v.step(&mut pd, BUG, &HeroAttacks::new());
        }
        let body = v.corpse.unwrap();
        assert_eq!((body.clip(CORPSE), body.phase), (4, hk_sim::CorpsePhase::Rest));
        assert_eq!((body.x, body.y + CORPSE.bounds[1]), (X, 10 * ONE));
        assert!(v.step(&mut pd, BUG, &strike(SIGN)).sign_fling.is_some());
        let reloaded = Visit::enter(&mut pd, || panic!("dead"));
        assert_eq!(reloaded.phase, Phase::Gone);
        assert!(pd.flag(MENDER_SIGN_BROKEN));
        assert!(dead(&pd));
    }

    #[test]
    fn death_without_a_second_break_leaves_the_sign_until_it_is_struck() {
        let mut pd = PlayerData::new();
        pd.put(MENDER_SIGN_BROKEN, true);
        pd.set(MENDER_STATE, 1);
        let mut v = Visit::enter(&mut pd, || 50);
        assert!(v.step(&mut pd, BUG, &strike(BUG)).sign_fling.is_none());
        assert!(dead(&pd));
        assert!(!pd.flag(MENDER_SIGN_BROKEN));
        let mut bytes = [0u8; 32];
        let n = pd.encode(&mut bytes);
        let mut restored = PlayerData::new();
        restored.decode(&bytes[..n]);
        let mut v = Visit::enter(&mut restored, || panic!("already killed"));
        assert!(dead(&restored));
        assert_eq!(v.phase, Phase::Gone);
        assert!(v.step(&mut restored, BUG, &strike(SIGN)).sign_fling.is_some());
        assert!(restored.flag(MENDER_SIGN_BROKEN));
    }

    #[test]
    fn startle_then_one_second_of_invulnerable_flight_away_from_the_hero() {
        for side in [-1, 1] {
            let mut pd = PlayerData::new();
            pd.put(MENDER_SIGN_BROKEN, true);
            let mut v = Visit::enter(&mut pd, || 50);
            let x = X + side * ONE;
            let hero = [x, 10 * ONE, x + ONE / 4, 11 * ONE];
            v.step(&mut pd, [0; 4], &HeroAttacks::new());
            assert_eq!(v.phase, Phase::Idle);
            for _ in 0..=STARTLE {
                v.step(&mut pd, hero, &HeroAttacks::new());
                assert_eq!(v.offset(), [0, 0]);
            }
            for _ in 0..30 {
                v.step(&mut pd, hero, &strike(BUG));
            }
            assert!(!dead(&pd));
            assert_eq!(v.offset(), [-side * 15 * (ONE - 46341), 20 * (ONE - 46341)]);
            for _ in 30..FLIGHT {
                v.step(&mut pd, hero, &HeroAttacks::new());
            }
            assert_eq!(v.phase, Phase::Gone);
        }
    }
}
