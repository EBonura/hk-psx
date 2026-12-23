//! `HeroController.CheckForTerrainThunk`: the nail striking terrain.
//!
//! Every swing starts the coroutine (`attackDir` 0 for a side slash, 1 up, 2 down). For
//! `NAIL_TERRAIN_CHECK_TIME` (0.12 s) it box-casts once per frame from the Knight's collider,
//! a 0.45-unit square, until something answers: sideways from 0.25 above the collider's centre
//! for 2.0 units (right when `facingRight` differs from `wallSliding`), up from its top or down
//! from its bottom for 1.5 units, against the Terrain layers. A hit on a non-trigger collider
//! whose GameObject has no active `NonThunker` spawns `nailTerrainImpactEffectPrefab`, whose
//! AudioSource plays the tink, and ends the checks. It then recoils the Knight: a side hit calls
//! `RecoilLeft` when `facingRight` (else `RecoilRight`), an up hit `RecoilDown`, a down hit nothing.
//! Those are the methods a nail hit on an enemy calls, so `recoil` answers through the same
//! `NailResponse::contact` (hero prefab: RECOIL_HOR_VELOCITY 3.75, RECOIL_HOR_STEPS 8,
//! RECOIL_DOWN_VELOCITY 0, cooked into `NailResponseParams`).
//!
//! The cast here is the swept box against the room's terrain edges: an edge that crosses or
//! lies in the box's whole path counts, the nearest or not. An edge with both ends in one of
//! the scene's `NonThunker` boxes is skipped. No charm lengthens the nail in the port, so the
//! distances are the uncharmed ones.
//!
//! The same cast stands in for the `TinkEffect` on a terrain object (an arena, bone or toll gate,
//! the lift's `Inactive Block`): the source's answers the nail slash's trigger, the port's the cast
//! striking an edge inside the object's box. The box holds edges exactly while the object is there
//! (an open gate's edges are lifted), and an object the nail can reach is one the cast reaches.
use crate::{combat::segments_intersect, empty_edge, NailResponse, NailResponseParams, Player, ONE};

/// 0.12 s at 60 Hz: the checks at 0, 1/60, ... 7/60 s (the timer is tested after each frame's
/// `deltaTime` comes off it, and the eighth leaves it at 0.0033 s).
pub const CHECK_TICKS: u8 = 8;
/// Half the 0.45-unit cast box.
pub const HALF: i32 = 14_746;
/// How far the side cast starts above the collider's centre (0.25 units).
pub const SIDE_RISE: i32 = ONE / 4;
pub const SIDE_DISTANCE: i32 = 2 * ONE;
pub const VERTICAL_DISTANCE: i32 = ONE + ONE / 2;
/// Slack on a `NonThunker` box, so an edge on its outline counts as inside it.
const SLACK: i32 = 4096;
/// A terrain box's kind bits (the cook's TERRAIN_BOX_KIND): its GameObject carries an active
/// `NonThunker`, so an edge inside gives no terrain tink ...
pub const BOX_NON_THUNKER: u8 = 1;
/// ... or a `TinkEffect`, so an edge inside answers the nail with `sword_hit_reject`.
pub const BOX_TINK: u8 = 2;
/// `tick`'s answer bits: the cast struck terrain (`nailTerrainImpactEffectPrefab`'s tink) ...
pub const THUNK: u8 = 1;
/// ... or an edge in a `BOX_TINK` box (the TinkEffect's block effect).
pub const TINK: u8 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerrainThunk {
    left: u8,
    /// `attackDir`: 0 side, 1 up, 2 down.
    dir: u8,
}

impl TerrainThunk {
    pub const fn new() -> Self {
        Self { left: 0, dir: 0 }
    }
    /// A swing of nail `kind` (normal, alternate, up, down) began: the coroutine starts over.
    pub fn start(&mut self, kind: u16) {
        self.left = CHECK_TICKS;
        self.dir = match kind {
            2 => 1,
            3 => 2,
            _ => 0,
        };
    }
    pub fn active(&self) -> bool {
        self.left != 0
    }
    /// The world box the cast sweeps this tick for a Knight whose collider spans `body`
    /// (x0, y0, x1, y1), facing `facing` (+1 right).
    pub fn swept(&self, body: [i32; 4], facing: i32, wall_sliding: bool) -> [i32; 4] {
        let cx = body[0] / 2 + body[2] / 2;
        match self.dir {
            1 => [cx - HALF, body[3] - HALF, cx + HALF, body[3] + HALF + VERTICAL_DISTANCE],
            2 => [cx - HALF, body[1] - HALF - VERTICAL_DISTANCE, cx + HALF, body[1] + HALF],
            _ => {
                let cy = body[1] / 2 + body[3] / 2 + SIDE_RISE;
                let right = (facing > 0) != wall_sliding;
                if right {
                    [cx - HALF, cy - HALF, cx + HALF + SIDE_DISTANCE, cy + HALF]
                } else {
                    [cx - HALF - SIDE_DISTANCE, cy - HALF, cx + HALF, cy + HALF]
                }
            }
        }
    }
    /// One frame of the coroutine: `THUNK` when this frame's cast struck terrain (play the tink, and
    /// the checks end), `TINK` when it struck an edge of a `BOX_TINK` box. `count` edges are read
    /// through `edge`; `boxes` are every scene's terrain boxes in 64ths of a unit, `scenes` the scene each belongs to
    /// and `kinds` its `BOX_*` bits, of which those of `scene` count.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        player: &Player,
        body: [i32; 4],
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
        boxes: &[[i16; 4]],
        scenes: &[u8],
        kinds: &[u8],
        scene: usize,
    ) -> u8 {
        if self.left == 0 {
            return 0;
        }
        self.left -= 1;
        let swept = self.swept(body, player.facing, player.wall_sliding);
        let mut out = 0;
        for i in 0..count {
            let e = edge(i);
            if empty_edge(&e) || !edge_in_box(e, swept) {
                continue;
            }
            out |= answer(e, boxes, scenes, kinds, scene);
        }
        if out & THUNK != 0 {
            self.left = 0;
        }
        out
    }
    /// `CheckForTerrainThunk`'s recoil after a `THUNK`: the side slash's `RecoilLeft`/`RecoilRight`
    /// (away from `facing`, wall slide or not) is `contact` kind 0, the up slash's `RecoilDown`
    /// kind 2; the down slash has none. `contact` keeps `RecoilLeft`'s refusal while recoiling.
    pub fn recoil(&self, response: &mut NailResponse, p: NailResponseParams, player: &mut Player) {
        if self.dir < 2 {
            response.contact(p, self.dir as u16 * 2, player.facing, player);
        }
    }
}

/// What an edge the cast struck answers: `THUNK` unless it lies in a `BOX_NON_THUNKER` box,
/// and `TINK` if it lies in a `BOX_TINK` one.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[inline(never)]
fn answer(e: [i32; 4], boxes: &[[i16; 4]], scenes: &[u8], kinds: &[u8], scene: usize) -> u8 {
    let mut kind = 0;
    for ((b, &s), &k) in boxes.iter().zip(scenes).zip(kinds) {
        if s as usize == scene && edge_within(e, b.map(|v| i32::from(v) << 10)) {
            kind |= k;
        }
    }
    (if kind & BOX_NON_THUNKER == 0 { THUNK } else { 0 }) | (if kind & BOX_TINK != 0 { TINK } else { 0 })
}

fn inside(p: [i32; 2], b: [i32; 4]) -> bool {
    p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3]
}

/// Whether segment `e` (x0, y0, x1, y1) touches box `b`.
pub fn edge_in_box(e: [i32; 4], b: [i32; 4]) -> bool {
    if e[0].max(e[2]) < b[0] || e[0].min(e[2]) > b[2] || e[1].max(e[3]) < b[1] || e[1].min(e[3]) > b[3] {
        return false;
    }
    let (p, q) = ([e[0], e[1]], [e[2], e[3]]);
    if inside(p, b) || inside(q, b) {
        return true;
    }
    let c = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
    (0..4).any(|j| segments_intersect(p, q, c[j], c[(j + 1) % 4]))
}

/// Whether both ends of `e` lie in `b` grown by `SLACK`.
fn edge_within(e: [i32; 4], b: [i32; 4]) -> bool {
    let g = [b[0] - SLACK, b[1] - SLACK, b[2] + SLACK, b[3] + SLACK];
    inside([e[0], e[1]], g) && inside([e[2], e[3]], g)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box as the cook writes it: 64ths of a unit, grown to the next.
    fn coarse(b: [i32; 4]) -> [i16; 4] {
        [b[0] >> 10, b[1] >> 10, (b[2] + 1023) >> 10, (b[3] + 1023) >> 10].map(|v| v as i16)
    }

    // A Knight 1 unit wide and 2 tall standing at the origin.
    const BODY: [i32; 4] = [-ONE / 2, 0, ONE / 2, 2 * ONE];
    fn player(facing: i32) -> Player {
        let mut p = Player::spawn(0, 0);
        p.facing = facing;
        p
    }
    fn run(t: &mut TerrainThunk, p: &Player, edges: &[[i32; 4]], no: &[[i32; 4]]) -> bool {
        let n = no.len();
        let mut boxes = [[0i16; 4]; 4];
        for (b, v) in boxes.iter_mut().zip(no) {
            *b = coarse(*v);
        }
        t.tick(p, BODY, edges.len(), |i| edges[i], &boxes[..n], &[3; 4][..n], &[BOX_NON_THUNKER; 4][..n], 3) & THUNK != 0
    }
    // A wall 2 units to the right (inside the 2.225 reach of the side cast) and one 3 units left.
    const WALL_RIGHT: [i32; 4] = [2 * ONE, -4 * ONE, 2 * ONE, 4 * ONE];
    const WALL_LEFT: [i32; 4] = [-3 * ONE, -4 * ONE, -3 * ONE, 4 * ONE];

    #[test]
    fn a_side_slash_tinks_off_the_wall_it_faces_and_only_once() {
        let mut t = TerrainThunk::new();
        t.start(0);
        assert!(run(&mut t, &player(1), &[WALL_RIGHT], &[]));
        assert!(!t.active());
        assert!(!run(&mut t, &player(1), &[WALL_RIGHT], &[]));
        t.start(1);
        t.dir = 0;
        assert!(!run(&mut t, &player(-1), &[WALL_RIGHT, WALL_LEFT], &[]), "3 units is past the reach");
    }

    #[test]
    fn the_checks_run_eight_frames_then_stop() {
        let mut t = TerrainThunk::new();
        t.start(0);
        for _ in 0..CHECK_TICKS {
            assert!(t.active());
            assert!(!run(&mut t, &player(1), &[WALL_LEFT], &[]));
        }
        assert!(!t.active());
        assert!(!run(&mut t, &player(1), &[WALL_RIGHT], &[]));
    }

    #[test]
    fn a_wall_slide_casts_away_from_the_wall() {
        let mut t = TerrainThunk::new();
        t.start(0);
        let mut p = player(1);
        p.wall_sliding = true;
        assert!(!run(&mut t, &p, &[WALL_RIGHT], &[]));
        let near_left = [-2 * ONE, -4 * ONE, -2 * ONE, 4 * ONE];
        assert!(run(&mut t, &p, &[near_left], &[]));
    }

    #[test]
    fn up_and_down_casts_reach_a_unit_and_a_half() {
        let ceiling = [-4 * ONE, 3 * ONE + ONE / 2, 4 * ONE, 3 * ONE + ONE / 2];
        let floor = [-4 * ONE, -ONE - ONE / 2, 4 * ONE, -ONE - ONE / 2];
        let mut t = TerrainThunk::new();
        t.start(2);
        assert!(run(&mut t, &player(1), &[ceiling], &[]));
        t.start(3);
        assert!(run(&mut t, &player(1), &[floor], &[]));
        t.start(2);
        assert!(!run(&mut t, &player(1), &[floor], &[]));
        let high = [-4 * ONE, 4 * ONE, 4 * ONE, 4 * ONE];
        t.start(2);
        assert!(!run(&mut t, &player(1), &[high], &[]), "4 units up is past 2 + 1.725");
    }

    #[test]
    fn a_non_thunker_box_and_a_removed_edge_give_no_tink() {
        let door = [2 * ONE, -ONE, 2 * ONE + ONE / 2, 3 * ONE];
        let door_face = [2 * ONE, -ONE, 2 * ONE, 3 * ONE];
        let mut t = TerrainThunk::new();
        t.start(0);
        assert!(!run(&mut t, &player(1), &[door_face, [0; 4]], &[door]));
        t.start(0);
        assert!(run(&mut t, &player(1), &[door_face], &[]));
    }

    #[test]
    fn a_tink_box_answers_whether_or_not_it_also_thunks() {
        let gate = [2 * ONE, -ONE, 2 * ONE + ONE / 2, 3 * ONE];
        let gate_face = [2 * ONE, -ONE, 2 * ONE, 3 * ONE];
        let mut t = TerrainThunk::new();
        // An arena gate: NonThunker and TinkEffect. The tink plays, the checks go on.
        t.start(0);
        assert_eq!(t.tick(&player(1), BODY, 1, |_| gate_face, &[coarse(gate)], &[5], &[BOX_NON_THUNKER | BOX_TINK], 5), TINK);
        assert!(t.active());
        // A toll gate: TinkEffect only. Both play, and the checks end.
        t.start(0);
        assert_eq!(t.tick(&player(1), BODY, 1, |_| gate_face, &[coarse(gate)], &[5], &[BOX_TINK], 5), THUNK | TINK);
        assert!(!t.active());
        // An open gate's lifted edge answers nothing.
        t.start(0);
        assert_eq!(t.tick(&player(1), BODY, 1, |_| [0; 4], &[coarse(gate)], &[5], &[BOX_TINK], 5), 0);
        // Another scene's box answers nothing here.
        t.start(0);
        assert_eq!(t.tick(&player(1), BODY, 1, |_| gate_face, &[coarse(gate)], &[6], &[BOX_TINK], 5), THUNK);
    }

    const R: NailResponseParams = NailResponseParams {
        recoil_ticks: 11,
        recoil_speed: 15 * ONE / 4,
        bounce_ticks: 15,
        high_bounce_ticks: 17,
        bounce_speed: 12 * ONE,
        down_speed: 0,
    };
    /// One swing of `kind` against `edges`, recoiling on a thunk as the game does.
    fn swing(kind: u16, p: &mut Player, edges: &[[i32; 4]], no: &[[i32; 4]]) -> NailResponse {
        let mut t = TerrainThunk::new();
        let mut r = NailResponse::new();
        t.start(kind);
        while t.active() {
            if run(&mut t, p, edges, no) {
                t.recoil(&mut r, R, p);
            }
        }
        r
    }

    #[test]
    fn a_side_slash_on_terrain_recoils_away_from_facing() {
        let mut p = player(1);
        let r = swing(0, &mut p, &[WALL_RIGHT], &[]);
        assert_eq!((r.recoil_left, r.recoil_direction), (R.recoil_ticks, -1));
        let wall_left = [-2 * ONE, -4 * ONE, -2 * ONE, 4 * ONE];
        let r = swing(1, &mut player(-1), &[wall_left], &[]);
        assert_eq!((r.recoil_left, r.recoil_direction), (R.recoil_ticks, 1));
        let r = swing(0, &mut player(-1), &[WALL_RIGHT], &[]);
        assert_eq!(r.recoil_left, 0, "a wall behind the Knight is not struck");
    }

    #[test]
    fn an_up_slash_on_a_ceiling_is_recoil_down_and_a_down_slash_none() {
        let ceiling = [-4 * ONE, 3 * ONE, 4 * ONE, 3 * ONE];
        let floor = [-4 * ONE, -ONE, 4 * ONE, -ONE];
        let mut p = player(1);
        p.vy = 10 * ONE;
        p.jumping = true;
        let r = swing(2, &mut p, &[ceiling], &[]);
        assert_eq!((p.vy, p.jumping, r.recoil_left), (R.down_speed, false, 0));
        let mut p = player(1);
        p.vy = -5 * ONE;
        let r = swing(3, &mut p, &[floor], &[]);
        assert_eq!((p.vy, r), (-5 * ONE, NailResponse::new()), "no bounce, no recoil");
    }

    #[test]
    fn a_non_thunker_box_gives_no_recoil() {
        let door = [2 * ONE, -ONE, 2 * ONE + ONE / 2, 3 * ONE];
        let door_face = [2 * ONE, -ONE, 2 * ONE, 3 * ONE];
        let r = swing(0, &mut player(1), &[door_face], &[door]);
        assert_eq!(r, NailResponse::new());
        let ceiling = [-4 * ONE, 3 * ONE, 4 * ONE, 3 * ONE];
        let mut p = player(1);
        p.vy = 10 * ONE;
        swing(2, &mut p, &[ceiling], &[[-5 * ONE, 2 * ONE, 5 * ONE, 4 * ONE]]);
        assert_eq!(p.vy, 10 * ONE);
    }

    #[test]
    fn a_segment_crossing_the_box_without_an_end_inside_counts() {
        let diagonal = [ONE, -4 * ONE, 3 * ONE, 6 * ONE];
        assert!(edge_in_box(diagonal, [0, 0, 2 * ONE + HALF, ONE]));
        assert!(!edge_in_box(diagonal, [-3 * ONE, 0, 0, ONE]));
    }
}
