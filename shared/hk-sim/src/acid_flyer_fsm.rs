//! The Acid Flyer (Duranda) on the HKFSM03 kernel: each placement's original trees (host/critter_families.json row
//! `acid_flyer`: `Acid Flyer` and every `Tween` on the root) as an alternative to the hand-written controller (acid_flyer.rs)
//! that a dev build selects by the row's cooked switch.
//!
//! The caller is the controller's: it owns the HealthManager, the body and shell boxes, the pogo, the corpse and every draw.
//! The adapter answers in the controller's vocabulary (`acid_flyer::Clip`, the facing, the body's position), so the two are
//! interchangeable there.
//!
//! What the trees are given: their and the hero's positions (`Idle`'s FaceObject, the `Tween`'s GetPosition), and BLOCKED
//! DOWN, which the shell's `Block Bounce` relays to the root on a blocked down-slash (`Bounce Anim` plays `Bounce` once).
//! `Tween`'s iTweenMoveBy moves the body; a placement with a second, Wait-less `Tween` starts it first and the standard one's
//! MoveBy disposes it (iTween.ConflictCheck, `Env::move_tween`), as in the original.
//!
//! What this tier does not carry: `Bounce` is drawn as `Fly` (the controller has no such clip); the shell's own FSMs
//! (`Destroy if parent null`, the follow FSM, `Block Bounce`) are the caller's boxes.
use crate::acid_flyer::Clip;
use crate::critter_family::{fixed_steps, CritterFamily};
use crate::fsm3::{Block, Env, Tree, PH_FIXED, PH_UPDATE};
use hk_format::fsm3::{Bank, NONE8};

include!("../../../data/acid_flyer_fsm3.rs");

const ACID_FLYER: u8 = 0;
/// `events` of the row: BLOCKED DOWN.
const E_BLOCKED_DOWN: usize = 0;

fn bank(graph: u8) -> Bank<'static> {
    let (_, _, _, start, len) = GRAPHS[graph as usize];
    // SAFETY: the cooker parses every bank it emits and the module transport verifies its hash.
    unsafe { Bank::from_verified(&BANK[start as usize..start as usize + len as usize]) }
}

/// Whether the row's switch is on: a constant of the cooked table, so a build with it off (the default) drops the adapter
/// and its bank from the family's module when the caller checks it first.
#[inline(always)]
pub fn switched_on() -> bool {
    FAMILIES[ACID_FLYER as usize].interpreter
}

/// Whether the placement (`scene`, `source`) has a tree in the `acid_flyer` table, and whether its tree drives it.
#[inline(never)]
pub fn family_of(scene: usize, source: u32) -> Option<bool> {
    let row = GRAPHS.iter().find(|(_, s, id, _, _)| *s as usize == scene && *id == source)?;
    Some(FAMILIES[row.0 as usize].interpreter)
}

/// One Acid Flyer's trees.
#[derive(Clone, Copy)]
pub struct AcidFlyerFsm {
    mem: [u32; RUNTIME_ACID_FLYER.div_ceil(4)],
    /// +1 facing right, -1 left (authored: left, the art's own way).
    facing: i8,
    /// The FSM whose MoveBy runs (`Env::move_tween`).
    move_tween: u8,
    dead: bool,
    fixed: u8,
    graph: u8,
    clip: Clip,
    /// Ticks left in the once-clip playing (0xffff: it loops), as `Env::anim_left`.
    anim_left: u16,
}

impl AcidFlyerFsm {
    /// The placement's own trees, not started.
    #[inline(never)]
    pub fn new(scene: usize, source: u32, seed: u32) -> Option<Self> {
        let graph = GRAPHS.iter().position(|(f, s, id, _, _)| *f == ACID_FLYER && *s as usize == scene && *id == source)? as u8;
        let mut me = Self { mem: [0; RUNTIME_ACID_FLYER.div_ceil(4)], facing: -1, move_tween: NONE8, dead: false, fixed: 0, graph, clip: Clip::Fly, anim_left: 0xffff };
        let mut env = Env::new();
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        Some(me)
    }
    fn family(&self) -> &'static CritterFamily {
        &FAMILIES[ACID_FLYER as usize]
    }
    fn block(&mut self) -> Block<'static> {
        // SAFETY: laid out for this bank by `new`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }
    }
    #[inline(always)]
    pub fn facing_right(&self) -> bool {
        self.facing > 0
    }
    #[inline(always)]
    pub fn clip(&self) -> Clip {
        self.clip
    }
    #[inline(always)]
    pub fn dead(&self) -> bool {
        self.dead
    }
    /// The Acid Flyer is killed: its trees stop for good.
    #[inline(never)]
    pub fn die(&mut self) {
        self.dead = true;
        let block = self.block();
        for f in 0..bank(self.graph).fsm_count() {
            block.kill(f);
        }
    }
    fn env(&self, position: [i32; 2], hero: [i32; 2]) -> Env {
        let mut env = Env::new();
        env.pos = [position[0], position[1], 0];
        env.hero = [hero[0], hero[1], 0];
        env.facing = self.facing;
        env.move_tween = self.move_tween;
        env.anim_left = self.anim_left;
        env.clips = self.family().env_clips;
        env
    }
    /// BLOCKED DOWN from the shell: `Idle` goes to `Bounce Anim`.
    #[inline(never)]
    pub fn blocked_down(&mut self, position: [i32; 2], hero: [i32; 2]) {
        let ev = self.family().events[E_BLOCKED_DOWN];
        if self.dead || ev == 0xff {
            return;
        }
        let mut env = self.env(position, hero);
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            tree.event(0, ev);
        }
        self.take(&env);
    }
    fn take(&mut self, env: &Env) -> Option<Clip> {
        self.facing = if env.facing == 0 { self.facing } else { env.facing };
        self.move_tween = env.move_tween;
        self.anim_left = env.anim_left;
        let clips = &self.family().clips;
        let &(id, _) = env.plays[..env.play_count as usize].last()?;
        let slot = clips.iter().position(|c| *c == id)?;
        self.clip = if slot == 1 { Clip::TurnToFly } else { Clip::Fly };
        Some(self.clip)
    }

    /// One 60 Hz tick from the body at `position`: where the trees leave it, and the clip that starts (if one does).
    #[inline(never)]
    pub fn tick(&mut self, position: [i32; 2], hero: [i32; 2]) -> ([i32; 2], Option<Clip>) {
        if self.dead {
            return (position, None);
        }
        if self.anim_left != 0 && self.anim_left != 0xffff {
            self.anim_left -= 1;
        }
        let mut env = self.env(position, hero);
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            for _ in 0..fixed_steps(&mut self.fixed) {
                tree.step(PH_FIXED);
            }
            tree.step(PH_UPDATE);
        }
        let play = self.take(&env);
        ([env.pos[0], env.pos[1]], play)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::ONE;

    fn graph_of_len(len: u16) -> (usize, u32) {
        let (_, scene, id, _, _) = *GRAPHS.iter().find(|g| g.4 == len).expect("graph");
        (scene as usize, id)
    }

    #[test]
    fn it_waits_half_a_second_then_bobs_and_snaps_back_to_its_start() {
        // A placement with one Tween (the shorter bank).
        let short = GRAPHS.iter().map(|g| g.4).min().unwrap();
        let (scene, id) = graph_of_len(short);
        let mut f = AcidFlyerFsm::new(scene, id, 3).expect("tree");
        let start = [10 * ONE, 20 * ONE];
        let mut pos = start;
        let hero = [30 * ONE, 20 * ONE];
        let (mut first_move, mut back, mut far) = (None, None, 0);
        for t in 0..600u32 {
            let (p, _) = f.tick(pos, hero);
            pos = p;
            assert_eq!(pos[0], start[0], "it moves on y alone");
            let d = (pos[1] - start[1]).abs();
            far = far.max(d);
            if d != 0 && first_move.is_none() {
                first_move = Some(t);
            }
            if first_move.is_some() && back.is_none() && t > first_move.unwrap() + 2 && pos[1] == start[1] {
                back = Some(t);
            }
        }
        let first = first_move.expect("it moves");
        assert!((30..=34).contains(&first), "Init's Wait 0.5 s, then the tween ({first})");
        assert!(far > ONE, "a visible bob ({far})");
        assert!(back.is_some(), "Reset Pos snaps it back to where Init found it");
        assert!(f.facing_right(), "FaceObject turns it to the hero on its right");
    }

    #[test]
    fn the_lead_tween_is_disposed_when_the_standard_one_starts() {
        let long = GRAPHS.iter().map(|g| g.4).max().unwrap();
        let (scene, id) = graph_of_len(long);
        let mut f = AcidFlyerFsm::new(scene, id, 3).expect("tree");
        let mut pos = [0, 0];
        let (mut at_half, mut snapped, mut lead_done) = (0, false, true);
        for t in 0..600u32 {
            let (p, _) = f.tick(pos, [-ONE, 0]);
            pos = p;
            if t == 30 {
                at_half = pos[1];
            }
            snapped |= t > 31 && pos[1] == 0;
        }
        assert_ne!(at_half, 0, "the lead moved it before the standard tween started");
        assert!(snapped, "Reset Pos snaps it back to where the standard Init found it");
        // The lead (FSM 1, first in component order) is stuck in its disposed tween for good (it never sends FINISHED), while
        // the standard one (FSM 2) goes on cycling.
        let states = |f: &mut AcidFlyerFsm| (f.block().state(1), f.block().state(2));
        let before = states(&mut f);
        let mut cycled = false;
        for _ in 0..600 {
            pos = f.tick(pos, [-ONE, 0]).0;
            cycled |= states(&mut f).1 != before.1;
        }
        lead_done &= states(&mut f).0 == before.0;
        assert!(lead_done && cycled);
        assert!(!f.facing_right());
    }

    #[test]
    fn blocked_down_plays_bounce_then_flies_again() {
        let (_, scene, id, _, _) = GRAPHS[0];
        let mut f = AcidFlyerFsm::new(scene as usize, id, 3).expect("tree");
        let hero = [ONE, 0];
        let mut pos = [0, 0];
        for _ in 0..5 {
            pos = f.tick(pos, hero).0;
        }
        f.blocked_down(pos, hero);
        let mut flew = None;
        for t in 0..40u32 {
            let (p, play) = f.tick(pos, hero);
            pos = p;
            if play == Some(Clip::Fly) && flew.is_none() {
                flew = Some(t);
            }
        }
        // Bounce lasts its clip's ticks, then Idle plays Fly again.
        assert!(flew.is_some_and(|t| t >= 5), "{flew:?}");
    }
}
