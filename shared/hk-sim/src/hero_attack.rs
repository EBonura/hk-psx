//! The Knight's live attacks for one tick, as typed hit records.
//!
//! Every hero damage source is gathered once per tick into `HeroAttacks`, in
//! the order the receivers have always taken them: the spells first, then the
//! nail, then the Dream Nail. Each entry carries its world shape (transformed
//! once, here, not once per receiver), its damage, its direction and the class
//! that says how a receiver answers it. A new attack (Desolate Dive, Howling
//! Wraiths, a nail art) is one more entry of an existing class.
use crate::{AttackParams, Nail, Player};
use core::mem::MaybeUninit;

/// The distance a hit can translate a target's collider before its leading
/// face reaches terrain. Cardinal directions are right, up, left, down.
/// Callers keep the captured collider and the fixed-step clock.
#[inline(never)]
pub fn recoil_distance(
    body: [i32; 4], direction: u8, requested: i32, count: usize, edge: &dyn Fn(usize) -> [i32; 4],
) -> i32 {
    use crate::ONE;
    use psx_math::Wide;
    // Sweep.Check casts three rays from the leading face, starting
    // .1 inside. Express terrain in signed distance along the sweep
    // and world coordinates across it. Parallel edges cannot cross.
    const SKIN: i32 = (ONE + 5) / 10;
    let axis = (direction & 1) as usize;
    let across = axis ^ 1;
    let positive = direction < 2;
    let sign = if positive { 1 } else { -1 };
    let front = body[axis + if positive { 2 } else { 0 }];
    let (a, b) = (body[across], body[across + 2]);
    let mut distance = requested;
    for i in 0..count {
        let e = edge(i);
        let (u, v) = (e[across], e[across + 2]);
        if u == v || u.max(v) < a || u.min(v) > b {
            continue;
        }
        let x = sign * (e[axis] - front);
        let y = sign * (e[axis + 2] - front);
        if x.max(y) < -SKIN || x.min(y) >= distance {
            continue;
        }
        for ray in [a, a + (b - a) / 2, b] {
            if ray < u.min(v) || ray > u.max(v) {
                continue;
            }
            let d = x + Wide::mul(y - x, ray - u).div_i32_wrap(v - u, psx_math::Rounding::Floor);
            if d >= -SKIN {
                distance = distance.min(d.max(0));
            }
        }
    }
    distance
}

/// How a receiver answers a hit. Receivers branch on this, never on `Source`,
/// so a new attack of an existing class needs no receiver change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// NailSlash: `HealthManager.Hit` with the evasion window, the Knight's
    /// recoil and pogo, SOUL on a landed hit, and every nail-only target
    /// (breakables, grass, switches, props, totems, rocks). The Shade takes every class but Dream.
    Slash,
    /// A spell's `damages_enemy`: `HealthManager.Hit` with no recoil and no
    /// SOUL, and `Spell Destroy` on a hidden wall.
    Spell,
    /// `EnemyDreamnailReaction`: no damage, SOUL once per target.
    Dream,
}

/// What made the hit, for telemetry and source-specific effects only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Fireball,
    Quake,
    Scream,
    Nail,
    DreamNail,
    /// Thorns of Agony's `Thorn Hit` (a `damages_enemy` of attack type Generic: a spell's answer).
    Thorns,
    /// A Glowing Womb hatchling's `Damager` (`DamageEnemies` of attack type Generic, direction 0).
    Hatchling,
}

/// The original's `AttackTypes` as a `damages_enemy` carries it: Nail 0, Generic 1, Spell 2. A receiver that reads the
/// type (`Breakable.Hit`, `HealthManager.TakeDamage`) branches on this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackType {
    /// The nail's slashes (tag `Nail Attack`).
    Nail,
    /// Thorns of Agony's `Thorn Hit` and a hatchling's `Damager` (untagged).
    Generic,
    /// Vengeful Spirit's ball (tag `Hero Spell`) and the other spells' hits.
    Spell,
}

/// Room for the nail's cooked polygons, the Dream Nail's and any later spell's.
pub const MAX_POINTS: usize = 16;

/// One live hero attack, in world space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeroHit {
    pub source: Source,
    pub class: Class,
    pub damage: u16,
    /// The slash kind (0 normal, 1 alternate, 2 up, 3 down) the effects,
    /// corpse flings and recoils are keyed by; 0 for anything horizontal.
    pub kind: u16,
    /// The side the attack faces: 1 right, -1 left. A wall slash's is the
    /// mirror of the Knight's facing.
    pub facing: i32,
    /// The world box around the shape (min x, min y, max x, max y).
    pub bounds: [i32; 4],
    /// Polygon points; `len` 0 means the shape is `bounds` itself.
    points: [[i32; 2]; MAX_POINTS],
    len: u8,
}

impl HeroHit {
    const EMPTY: Self = Self {
        source: Source::Nail,
        class: Class::Slash,
        damage: 0,
        kind: 0,
        facing: 1,
        bounds: [0; 4],
        points: [[0; 2]; MAX_POINTS],
        len: 0,
    };

    /// A Knight-local polygon placed at `at` facing `facing`. The original
    /// Knight collection faces left at positive scale X, so a local point's x
    /// is negated for a right-facing Knight. This is the one copy of the
    /// transform; every nail, wall slash and Dream Nail shape comes from it.
    #[inline]
    pub fn polygon(
        source: Source,
        class: Class,
        local: &[[i32; 2]],
        at: [i32; 2],
        facing: i32,
    ) -> Self {
        Self::placed(source, class, local, [0; 2], crate::ONE, at, facing)
    }

    /// `polygon` with the local points first scaled by `scale` (Q16) about the
    /// local `pivot`, as a child transform's localScale scales its collider
    /// about the child's own position. Kept out of line: each caller would
    /// otherwise carry its own copy of the sixteen-point fill.
    #[inline(never)]
    pub fn placed(
        source: Source,
        class: Class,
        local: &[[i32; 2]],
        pivot: [i32; 2],
        scale: i32,
        at: [i32; 2],
        facing: i32,
    ) -> Self {
        assert!((3..=MAX_POINTS).contains(&local.len()));
        let points: [[i32; 2]; MAX_POINTS] = core::array::from_fn(|i| match local.get(i) {
            Some(p) => {
                let p = scaled(*p, pivot, scale);
                [at[0] - p[0] * facing, at[1] + p[1]]
            }
            None => [0; 2],
        });
        let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for p in &points[..local.len()] {
            bounds[0] = bounds[0].min(p[0]);
            bounds[1] = bounds[1].min(p[1]);
            bounds[2] = bounds[2].max(p[0]);
            bounds[3] = bounds[3].max(p[1]);
        }
        Self {
            source,
            class,
            damage: 0,
            kind: 0,
            facing,
            bounds,
            points,
            len: local.len() as u8,
        }
    }

    /// The nail's swing while its hit window is open: the cooked polygon of
    /// its kind, on the side `Nail::facing` gives (mirrored for a wall slash).
    pub fn nail(
        nail: &Nail,
        p: AttackParams,
        polygons: [&[[i32; 2]]; 4],
        player: &Player,
        damage: u16,
    ) -> Option<Self> {
        Self::nail_scaled(nail, p, polygons, &[[0; 2]; 4], crate::ONE, player, damage)
    }

    /// `nail` with `NailSlash::StartSlash`'s localScale multiplier (Longnail,
    /// Mark of Pride), Q16, applied about each slash's own pivot.
    pub fn nail_scaled(
        nail: &Nail,
        p: AttackParams,
        polygons: [&[[i32; 2]]; 4],
        pivots: &[[i32; 2]; 4],
        scale: i32,
        player: &Player,
        damage: u16,
    ) -> Option<Self> {
        if !nail.hitting(p) {
            return None;
        }
        let kind = nail.kind as usize;
        let mut hit = Self::placed(
            Source::Nail,
            Class::Slash,
            polygons[kind],
            pivots[kind],
            scale,
            [player.x, player.y],
            nail.facing(player),
        );
        hit.kind = nail.kind;
        hit.damage = damage;
        Some(hit)
    }

    /// The Dream Nail's slash, on the Knight's own facing.
    pub fn dream(local: &[[i32; 2]], player: &Player) -> Self {
        Self::polygon(
            Source::DreamNail,
            Class::Dream,
            local,
            [player.x, player.y],
            player.facing,
        )
    }

    /// A box-shaped spell (Vengeful Spirit's ball).
    pub fn spell_box(source: Source, bounds: [i32; 4], damage: u16, facing: i32) -> Self {
        Self {
            source,
            class: Class::Spell,
            damage,
            facing,
            bounds,
            ..Self::EMPTY
        }
    }

    /// The polygon, or an empty slice for a box-shaped hit.
    pub fn points(&self) -> &[[i32; 2]] {
        &self.points[..self.len as usize]
    }

    /// The `AttackTypes` its `damages_enemy` carries; the Dream Nail has none (`EnemyDreamnailReaction`).
    pub fn attack_type(&self) -> Option<AttackType> {
        match (self.class, self.source) {
            (Class::Slash, _) => Some(AttackType::Nail),
            (Class::Spell, Source::Thorns | Source::Hatchling) => Some(AttackType::Generic),
            (Class::Spell, _) => Some(AttackType::Spell),
            (Class::Dream, _) => None,
        }
    }

    /// The same hit with its box written out as a four-point polygon, for the receivers that test an exact shape (a
    /// Breakable's own collider, Hornet's). A polygon hit is returned as it is.
    pub fn outlined(&self) -> Self {
        if self.len != 0 {
            return *self;
        }
        let [x0, y0, x1, y1] = self.bounds;
        let mut hit = *self;
        hit.points[..4].copy_from_slice(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
        hit.len = 4;
        hit
    }

    /// The one overlap test every receiver uses: the exact polygon against
    /// `target`, or the box against it for a box-shaped hit. Kept out of line:
    /// inlined, it grew each boss's strike code in its room module.
    #[inline(never)]
    pub fn hits(&self, target: [i32; 4]) -> bool {
        if self.len == 0 {
            overlap(self.bounds, target)
        } else {
            crate::polygon_hits_box(self.points(), target)
        }
    }

    /// `DirectionUtils.GetCardinalDirection` of `damages_enemy`'s direction:
    /// 0 right, 1 up, 2 left, 3 down.
    pub fn cardinal(&self) -> u8 {
        match self.kind {
            2 => 1,
            3 => 3,
            _ if self.facing > 0 => 0,
            _ => 2,
        }
    }

    /// The down slash, the only one that pogoes.
    pub fn pogo(&self) -> bool {
        self.class == Class::Slash && self.kind == 3
    }

    /// The polygon's vertex mean (each point divided first, as the boss
    /// effects have always placed it); the box centre for a box.
    pub fn centre(&self) -> [i32; 2] {
        let n = self.len as i32;
        if n == 0 {
            let b = self.bounds;
            return [b[0] / 2 + b[2] / 2, b[1] / 2 + b[3] / 2];
        }
        self.points()
            .iter()
            .fold([0, 0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n])
    }
}

fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

/// Vengeful Spirit's ball, up to three of Dive's or Wraiths' hits (they never
/// overlap each other, but either can run while a ball flies), the nail swing
/// the Dream Nail, Thorns of Agony's strike and one Glowing Womb hatchling's (frame.rs takes one hatchling hit a tick;
/// another in contact lands on the next).
pub const MAX_HITS: usize = 8;

/// This tick's live hero attacks, built once after the Knight has moved and
/// swung, and read by every receiver. Only the first `len` slots are written,
/// so an idle tick writes one byte rather than six shapes, and a receiver's
/// walk runs over the live entries alone instead of an unrolled test of every
/// slot (which grew each receiver when the list grew to six).
pub struct HeroAttacks {
    hits: [MaybeUninit<HeroHit>; MAX_HITS],
    len: u8,
}

impl Default for HeroAttacks {
    fn default() -> Self {
        Self::new()
    }
}

impl HeroAttacks {
    pub const fn new() -> Self {
        Self {
            hits: [const { MaybeUninit::uninit() }; MAX_HITS],
            len: 0,
        }
    }

    /// Append one live attack. Receivers see entries in push order; every push
    /// comes before the tick's first `end_swing`.
    pub fn push(&mut self, hit: HeroHit) {
        let slot = self
            .hits
            .get_mut(self.len as usize)
            .expect("more live hero attacks than MAX_HITS");
        slot.write(hit);
        self.len += 1;
    }

    fn live(&self) -> &[HeroHit] {
        // SAFETY: `push` writes every slot below `len` before raising it, and
        // `end_swing` only moves written slots down; `MaybeUninit<T>` has `T`'s layout.
        unsafe { core::slice::from_raw_parts(self.hits.as_ptr().cast(), self.len as usize) }
    }

    pub fn iter(&self) -> impl Iterator<Item = &HeroHit> {
        self.live().iter()
    }

    /// The live hits of one class, in order.
    pub fn of(&self, class: Class) -> impl Iterator<Item = &HeroHit> {
        self.iter().filter(move |h| h.class == class)
    }

    /// The live nail swing, if its hit window is open.
    pub fn slash(&self) -> Option<&HeroHit> {
        self.of(Class::Slash).next()
    }

    /// A hit the Knight takes resets the nail (`respond_to_hurt`), so the swing
    /// stops reaching anything for the rest of the tick. Spells already in
    /// flight and the Dream Nail are not affected, and keep their order.
    #[inline(never)]
    pub fn end_swing(&mut self) {
        // One swing at most: close the gap it leaves.
        let len = self.len as usize;
        if let Some(i) = self.live().iter().position(|h| h.class == Class::Slash) {
            self.hits.copy_within(i + 1..len, i);
            self.len -= 1;
        }
    }
}

/// `pivot + (point - pivot) * scale`, Q16 scale; the identity at `ONE`.
pub fn scaled(point: [i32; 2], pivot: [i32; 2], scale: i32) -> [i32; 2] {
    if scale == crate::ONE {
        return point;
    }
    // A local offset is under 16 units (2^20 in Q16), so the product fits the 64-bit MULT.
    core::array::from_fn(|axis| {
        pivot[axis] + psx_math::int32::mul_shr_i32(point[axis] - pivot[axis], scale, 16)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ONE;
    const P: AttackParams = AttackParams {
        duration: 21,
        cooldown: 25,
        alternate_reset: 30,
        hit_start: 0,
        hit_end: 6,
        ..AttackParams::ZERO
    };
    const TRI: [[i32; 2]; 3] = [[100, 0], [200, 50], [200, -50]];

    fn swing(wall: bool, facing: i32) -> (Nail, Player) {
        let mut n = Nail::new();
        let mut a = Player::spawn(1000, 2000);
        a.grounded = true;
        a.wall_sliding = wall;
        a.facing = facing;
        assert!(n.tick(P, true, 0, &mut a));
        (n, a)
    }

    #[test]
    fn the_transform_mirrors_local_x_and_bounds_the_shape() {
        let right = HeroHit::polygon(Source::Nail, Class::Slash, &TRI, [1000, 2000], 1);
        assert_eq!(right.points(), &[[900, 2000], [800, 2050], [800, 1950]]);
        assert_eq!(right.bounds, [800, 1950, 900, 2050]);
        let left = HeroHit::polygon(Source::Nail, Class::Slash, &TRI, [1000, 2000], -1);
        assert_eq!(left.points(), &[[1100, 2000], [1200, 2050], [1200, 1950]]);
        assert_eq!(left.bounds, [1100, 1950, 1200, 2050]);
    }

    #[test]
    fn a_nail_record_only_exists_in_the_hit_window() {
        let (mut n, mut a) = swing(false, 1);
        let polys = [&TRI[..]; 4];
        let hit = HeroHit::nail(&n, P, polys, &a, 5).expect("live");
        assert_eq!((hit.class, hit.damage, hit.kind, hit.facing), (Class::Slash, 5, 0, 1));
        for _ in 0..6 {
            n.tick(P, false, 0, &mut a);
        }
        assert!(HeroHit::nail(&n, P, polys, &a, 5).is_none());
    }

    #[test]
    fn a_wall_slash_record_is_mirrored_out_of_the_wall() {
        let polys = [&TRI[..]; 4];
        for facing in [1, -1] {
            let (n, a) = swing(true, facing);
            let wall = HeroHit::nail(&n, P, polys, &a, 5).unwrap();
            let plain = HeroHit::polygon(Source::Nail, Class::Slash, &TRI, [a.x, a.y], -facing);
            assert_eq!(wall.facing, -facing);
            assert_eq!(wall.points(), plain.points());
            assert_eq!(wall.cardinal(), if facing > 0 { 2 } else { 0 });
            // It reaches the far side only.
            let far = [a.x + 140 * facing - 5, a.y - 5, a.x + 140 * facing + 5, a.y + 5];
            let near = [a.x - 140 * facing - 5, a.y - 5, a.x - 140 * facing + 5, a.y + 5];
            assert!(wall.hits(far));
            assert!(!wall.hits(near));
        }
    }

    #[test]
    fn a_scaled_slash_grows_about_its_own_pivot_on_both_sides() {
        // Longnail's 1.15 in Q16, about a pivot at local (150, 10).
        let scale = 75366;
        let pivot = [150, 10];
        let polys = [&TRI[..]; 4];
        for facing in [1, -1] {
            let (n, a) = swing(false, facing);
            let plain = HeroHit::nail(&n, P, polys, &a, 5).unwrap();
            let same = HeroHit::nail_scaled(&n, P, polys, &[pivot; 4], ONE, &a, 5).unwrap();
            assert_eq!(same.points(), plain.points(), "ONE is the identity");
            let long = HeroHit::nail_scaled(&n, P, polys, &[pivot; 4], scale, &a, 5).unwrap();
            for (local, got) in TRI.iter().zip(long.points()) {
                let want = scaled(*local, pivot, scale);
                assert_eq!(*got, [a.x - want[0] * facing, a.y + want[1]]);
            }
            // The pivot itself does not move; a point 50 out moves 7 (50 * .15, truncated).
            assert_eq!(scaled(pivot, pivot, scale), pivot);
            assert_eq!(scaled([200, 10], pivot, scale), [207, 10]);
            assert_eq!(scaled([100, 10], pivot, scale), [92, 10]);
            assert_eq!(long.facing, plain.facing);
        }
    }

    #[test]
    fn cardinals_pogo_and_box_hits() {
        let mut h = HeroHit::polygon(Source::Nail, Class::Slash, &TRI, [0, 0], 1);
        for (kind, facing, cardinal) in [(0, 1, 0), (1, -1, 2), (2, 1, 1), (3, -1, 3)] {
            h.kind = kind;
            h.facing = facing;
            assert_eq!(h.cardinal(), cardinal);
            assert_eq!(h.pogo(), kind == 3);
        }
        let ball = HeroHit::spell_box(Source::Fireball, [0, 0, 10, 10], 15, -1);
        assert!(ball.points().is_empty());
        assert!(ball.hits([10, 10, 20, 20]), "touching boxes overlap");
        assert!(!ball.hits([11, 0, 20, 10]));
        assert!(!ball.pogo());
        assert_eq!(ball.centre(), [5, 5]);
    }

    #[test]
    fn the_list_keeps_order_and_a_hurt_ends_only_the_swing() {
        let mut list = HeroAttacks::new();
        list.push(HeroHit::spell_box(Source::Fireball, [0; 4], 15, 1));
        list.push(HeroHit::polygon(Source::Nail, Class::Slash, &TRI, [0, 0], 1));
        list.push(HeroHit::polygon(Source::DreamNail, Class::Dream, &TRI, [0, 0], 1));
        let order: [Source; 3] = core::array::from_fn(|i| list.iter().nth(i).unwrap().source);
        assert_eq!(order, [Source::Fireball, Source::Nail, Source::DreamNail]);
        assert!(list.slash().is_some());
        list.end_swing();
        assert!(list.slash().is_none());
        assert_eq!(list.iter().count(), 2);
        assert_eq!(list.of(Class::Dream).count(), 1);
        let order: [Source; 2] = core::array::from_fn(|i| list.iter().nth(i).unwrap().source);
        assert_eq!(order, [Source::Fireball, Source::DreamNail], "the rest keep their order");
    }
}
