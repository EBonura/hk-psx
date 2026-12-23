//! Each critter family's hand-written controller and its original tree, driven through the same scene: how long every clip
//! lasts before the next one, and how fast the body goes meanwhile.
extern crate std;
use crate::ONE;
use std::{collections::BTreeMap, format, println, string::String, vec::Vec};

#[derive(Default)]
struct Trace {
    last: Option<(u32, String)>,
    /// Hundredths of a unit a second.
    fastest: u32,
    rows: BTreeMap<String, (u32, u32, u32, u32)>,
}
impl Trace {
    fn play(&mut self, t: u32, clip: String) {
        // Playing the looping clip that already plays changes nothing (tk2dSpriteAnimator.Play).
        if (clip == "Idle" || clip == "Fly") && self.last.as_ref().is_some_and(|l| l.1 == clip) {
            return;
        }
        if let Some((from, was)) = self.last.take() {
            let d = t - from;
            let row = self.rows.entry(format!("{was} > {clip}")).or_insert((0, u32::MAX, 0, 0));
            *row = (row.0 + 1, row.1.min(d), row.2.max(d), row.3.max(self.fastest));
        }
        self.last = Some((t, clip));
        self.fastest = 0;
    }
    fn speed(&mut self, v: [i32; 2]) {
        let [x, y] = v.map(|v| v.unsigned_abs() * 25 / (ONE as u32 / 4));
        self.fastest = self.fastest.max((x * x + y * y).isqrt());
    }
}
/// Every step both take often enough to compare: as many times within a third, a clip of one length the same length to a
/// tick. `HK_PARITY=1` prints the table.
fn compare(family: &str, port: Trace, tree: Trace) {
    for k in port.rows.keys().chain(tree.rows.keys()).collect::<std::collections::BTreeSet<_>>() {
        let (p, t) = (port.rows.get(k).copied(), tree.rows.get(k).copied());
        if std::env::var_os("HK_PARITY").is_some() {
            println!("{family:12} {k:28} port {p:?} tree {t:?}");
        }
        let count = |r: Option<(u32, u32, u32, u32)>| r.map_or(0, |r| r.0);
        if count(p).max(count(t)) < 100 {
            continue;
        }
        let (p, t) = (p.unwrap_or_else(|| panic!("{family}: the port never does {k}")), t.unwrap_or_else(|| panic!("{family}: only the port does {k}")));
        assert!(p.0 * 3 >= t.0 * 2 && t.0 * 3 >= p.0 * 2, "{family} {k}: {} times, {} in the source", p.0, t.0);
        if t.1 == t.2 {
            assert!(p.1.abs_diff(t.1) <= 1 && p.2.abs_diff(t.2) <= 1, "{family} {k}: {}..{} ticks, {} in the source", p.1, p.2, t.1);
        }
    }
}
const SEEDS: u32 = 12;
const TICKS: u32 = 3600;
/// The hero paces 6 units either side of x 30 and leaves for two of every ten seconds.
fn hero(t: u32) -> ([i32; 2], bool) {
    let p = (t % 480) as i32;
    let x = if p < 240 { p } else { 480 - p } * ONE / 20 + 24 * ONE;
    ([x, 10 * ONE], t % 600 < 480)
}

#[test]
fn aspid() {
    use crate::{aspid, aspid::Action, aspid_fsm};
    let (mut port, mut tree) = (Trace::default(), Trace::default());
    let &(_, scene, id, _, _) = &aspid_fsm::GRAPHS[0];
    for seed in 1..=SEEDS {
        let mut a = aspid::Aspid::new([28 * ONE, 16 * ONE], seed);
        let mut b = aspid_fsm::AspidFsm::new(scene as usize, id, seed).unwrap();
        let (mut p, mut q) = ([28 * ONE, 16 * ONE], [28 * ONE, 16 * ONE]);
        (port.last, tree.last) = (None, None);
        for t in 0..TICKS {
            let (h, near) = hero(t);
            for x in a.tick(aspid::Senses { position: p, hero: h, can_see_hero: near, in_unalert_range: near, sight_clear: true }).iter() {
                match x { Action::Play(c, _) => port.play(t, format!("{c:?}")), Action::Fire(v) => { port.play(t, "Fire".into()); port.speed(v) } _ => {} }
            }
            port.speed(a.velocity());
            for x in b.tick(aspid_fsm::Senses { position: q, hero: h, can_see_hero: near, in_alert_range: near, in_unalert_range: near, terrain: &[] }).iter() {
                match x { Action::Play(c, _) => tree.play(t, format!("{c:?}")), Action::Fire(v) => { tree.play(t, "Fire".into()); tree.speed(v) } _ => {} }
            }
            tree.speed(b.velocity());
            for i in 0..2 { p[i] += a.velocity()[i] / 60; q[i] += b.velocity()[i] / 60; }
        }
    }
    compare("aspid", port, tree);
}

#[test]
fn baldur() {
    use crate::{baldur, baldur::Action, baldur_fsm};
    let (mut port, mut tree) = (Trace::default(), Trace::default());
    let &(_, scene, id, _, _) = &baldur_fsm::GRAPHS[0];
    struct B { p: [i32; 2], v: [i32; 2], wall: i32, down: bool }
    impl B {
        fn step(&mut self) {
            self.v[1] -= 48 * ONE / 60;
            for i in 0..2 { self.p[i] += self.v[i] / 60; }
            self.wall = 0;
            self.down = self.p[1] <= 10 * ONE;
            if self.down { self.p[1] = 10 * ONE; self.v[1] = 0; }
            for (w, s) in [(20 * ONE, -1), (40 * ONE, 1)] {
                if (self.p[0] - w) * s >= 0 && self.v[0] * s > 0 { self.p[0] = w; self.wall = s; }
            }
        }
        fn act(&mut self, x: Action, t: u32, tr: &mut Trace) {
            match x {
                Action::VelocityX(v) => self.v[0] = v,
                Action::Velocity(v) => self.v = v,
                Action::Play(c) => tr.play(t, format!("{c:?}")),
                _ => {}
            }
        }
    }
    for seed in 1..=SEEDS {
        let mut a = baldur::Baldur::new(seed);
        let mut b = baldur_fsm::BaldurFsm::new(scene as usize, id, -1, seed).unwrap();
        let new = || B { p: [28 * ONE, 10 * ONE], v: [0; 2], wall: 0, down: true };
        let (mut p, mut q) = (new(), new());
        (port.last, tree.last) = (None, None);
        for t in 0..TICKS {
            let (h, near) = hero(t);
            for x in a.tick(baldur::Senses { actor_x: p.p[0], hero_x: h[0], can_see_hero: near, wall: p.wall != 0, grounded: p.down }).iter() { p.act(x, t, &mut port); }
            port.speed(p.v);
            let side = match q.wall { 1 => baldur_fsm::CONTACT_RIGHT, -1 => baldur_fsm::CONTACT_LEFT, _ => 0 };
            let s = baldur_fsm::Senses { position: q.p, hero: h, in_alert_range: near, can_see_hero: near,
                velocity: [if q.wall != 0 { 0 } else { q.v[0] }, q.v[1]], contacts: side | if q.down { baldur_fsm::CONTACT_DOWN } else { 0 } };
            for x in b.tick(s).iter() { q.act(x, t, &mut tree); }
            tree.speed(q.v);
            p.step();
            q.step();
        }
    }
    compare("baldur", port, tree);
}

#[test]
fn mosquito() {
    use crate::{mosquito, mosquito_fsm};
    let (mut port, mut tree) = (Trace::default(), Trace::default());
    let &(_, scene, id, _, _) = &mosquito_fsm::GRAPHS[0];
    for seed in 1..=SEEDS {
        let at = [28 * ONE, 16 * ONE];
        let mut a = mosquito::Mosquito::new(at, seed);
        let mut b = mosquito_fsm::MosquitoFsm::new(scene as usize, id, seed).unwrap();
        let (mut p, mut q) = (at, at);
        let hit = |p: &mut [i32; 2]| { let h = p[1] < 9 * ONE; if h { p[1] = 9 * ONE } h };
        let (mut hp, mut hq) = (false, false);
        (port.last, tree.last) = (None, None);
        for t in 0..TICKS {
            let (h, near) = hero(t);
            if let Some(c) = a.tick(mosquito::Senses { position: p, hero: h, can_see_hero: near, hit_terrain: hp }).play { port.play(t, format!("{c:?}")) }
            port.speed(a.velocity());
            if let Some(c) = b.tick(mosquito::Senses { position: q, hero: h, can_see_hero: near, hit_terrain: hq }, near).play { tree.play(t, format!("{c:?}")) }
            tree.speed(b.velocity());
            for i in 0..2 { p[i] += a.velocity()[i] / 60; q[i] += b.velocity()[i] / 60; }
            (hp, hq) = (hit(&mut p), hit(&mut q));
        }
    }
    compare("mosquito", port, tree);
}

#[test]
fn fat_fly() {
    use crate::{fat_fly, fat_fly_fsm};
    let (mut port, mut tree) = (Trace::default(), Trace::default());
    let &(_, scene, id, _, _) = &fat_fly_fsm::GRAPHS[0];
    fn wall(p: &mut [i32; 2], v: &mut [i32; 2]) -> Vec<fat_fly::Side> {
        let mut out = Vec::new();
        for i in 0..2 {
            let n = p[i] + v[i] / 60;
            if (8 * ONE..=28 * ONE).contains(&(n - if i == 0 { 10 * ONE } else { 0 })) { p[i] = n; continue; }
            out.push(match (i, v[i] > 0) { (0, true) => fat_fly::Side::Right, (0, false) => fat_fly::Side::Left, (_, true) => fat_fly::Side::Up, _ => fat_fly::Side::Down });
            v[i] = 0;
        }
        out
    }
    for seed in 1..=SEEDS {
        let mut a = fat_fly::FatFly::new(false, seed);
        let mut b = fat_fly_fsm::FatFlyFsm::new(scene as usize, id, false, seed).unwrap();
        let (mut p, mut q) = ([28 * ONE, 16 * ONE], [28 * ONE, 16 * ONE]);
        (port.last, tree.last) = (None, None);
        for t in 0..TICKS {
            let (h, _) = hero(t);
            let s = a.tick([h[0] - p[0], h[1] - p[1]]);
            if let Some(c) = s.play { port.play(t, format!("{c:?}")) }
            if s.volley { port.play(t, "Volley".into()) }
            port.speed(a.velocity());
            let s = b.tick(q, h);
            if let Some(c) = s.play { tree.play(t, format!("{c:?}")) }
            if s.volley { tree.play(t, "Volley".into()) }
            tree.speed(b.velocity());
            let mut v = a.velocity();
            for s in wall(&mut p, &mut v) { a.bonk(s) }
            a.moved(v);
            let mut v = b.velocity();
            for s in wall(&mut q, &mut v) { b.bonk(s) }
            b.moved(v);
        }
    }
    compare("fat_fly", port, tree);
}

#[test]
fn moss_charger() {
    use crate::{moss_charger, moss_charger_fsm};
    let (mut port, mut tree) = (Trace::default(), Trace::default());
    let &(_, scene, id, _, _) = &moss_charger_fsm::GRAPHS[0];
    const FLOOR: [[i32; 4]; 1] = [[-200 * ONE, 9 * ONE, 300 * ONE, 9 * ONE]];
    let start = [30 * ONE, 10 * ONE];
    fn step(p: &mut [i32; 2], mut v: [i32; 2], gravity: i32, to: Option<[i32; 2]>) -> ([i32; 2], bool) {
        if let Some(to) = to { *p = to }
        v[1] -= gravity;
        for i in 0..2 { p[i] += v[i] / 60; }
        let floor = gravity != 0 && p[1] <= 10 * ONE;
        if floor { p[1] = 10 * ONE; v[1] = 0; }
        (v, floor)
    }
    for seed in 1..=SEEDS {
        let mut a = moss_charger::MossCharger::new(start, 2_157_773, seed);
        let mut b = moss_charger_fsm::MossChargerFsm::new(scene as usize, id, [2_157_773, 4 * ONE], ONE, seed).unwrap();
        let (mut p, mut q) = (start, start);
        let (mut fp, mut fq) = (false, false);
        (port.last, tree.last) = (None, None);
        for t in 0..TICKS {
            let (h, near) = hero(t);
            if t % 700 == 650 {
                if let Some(c) = a.blocked_hit(0).play { port.play(t, format!("{c:?}")) }
                if let Some(c) = b.blocked_hit(0, moss_charger_fsm::Senses { position: q, hero: h, in_range: near, floor: fq, terrain: &FLOOR }).play { tree.play(t, format!("{c:?}")) }
            }
            let s = a.tick(moss_charger::Senses { hero_x: h[0], in_range: near, forward_hit: false, ground_hit: true, dig_ground: true, floor: fp });
            if let Some(c) = s.play { port.play(t, format!("{c:?}")) }
            port.speed(a.velocity());
            let v;
            (v, fp) = step(&mut p, a.velocity(), a.gravity_scale(), s.teleport);
            a.moved_to(p, v);
            let s = b.tick(moss_charger_fsm::Senses { position: q, hero: h, in_range: near, floor: fq, terrain: &FLOOR });
            if let Some(c) = s.play { tree.play(t, format!("{c:?}")) }
            tree.speed(b.velocity());
            let v;
            (v, fq) = step(&mut q, b.velocity(), b.gravity_scale(), s.teleport);
            b.moved_to(v, fq);
        }
    }
    compare("moss_charger", port, tree);
}

/// Runner, Leaper and Shaker: the walk's own turns are the shared Walker's, so what is compared is the attack.
fn walker(name: &str, params: crate::runner::Params) {
    use crate::{runner::{Action, Clip, Runner, Senses}, walker_fsm::{self, Probes, WalkerFsm}};
    let (mut port, mut tree) = (Trace::default(), Trace::default());
    let &(_, scene, id, _, _) = walker_fsm::GRAPHS.iter().find(|g| walker_fsm::FAMILIES[g.0 as usize].name == name).unwrap();
    let ticks = |c: Clip| match c { Clip::Anticipate => 30, Clip::Lunge => 25, Clip::Turn => 10, _ => 20 };
    #[derive(Clone, Copy)]
    struct B { p: [i32; 2], v: [i32; 2], down: bool, age: u32 }
    fn act(b: &mut B, x: Action, t: u32, tr: &mut Trace) {
        match x {
            Action::Velocity { x, y } => { b.v = [x.unwrap_or(b.v[0]), y.unwrap_or(b.v[1])]; }
            Action::Play(a) => { b.age = 0; tr.play(t, format!("{:?}", a.clip)) }
            _ => {}
        }
    }
    for seed in 1..=4 * SEEDS {
        let mut a = Runner::with_params(params);
        let mut b = WalkerFsm::new(scene as usize, id, walker_fsm::runner_walker(&params, false), -1, walker_fsm::trigger_ticks(&params), seed).unwrap();
        let mut rng = seed;
        let new = B { p: [28 * ONE, 10 * ONE], v: [0; 2], down: true, age: 0 };
        let (mut p, mut q) = (new, new);
        (port.last, tree.last) = (None, None);
        for t in 0..TICKS {
            let (h, near) = hero(t + seed * 37);
            let edge = |x: i32| [x <= 15 * ONE, x >= 45 * ONE];
            let s = |b: &B, done, facing: i32| Senses { camera_in_start_range: true, hero_x: h[0], actor_x: b.p[0], in_alert_range: near && (h[0] - b.p[0]).abs() < 7 * ONE,
                can_see_hero: near, wall: edge(b.p[0])[usize::from(facing > 0)], floor_ahead: true, completed: done, grounded: b.down };
            let done = a.animation().filter(|c| p.age >= ticks(c.clip) && c.clip != Clip::Walk);
            for x in a.step(s(&p, done, a.facing()), |_, [hi, lo]| { rng = rng.wrapping_mul(0x9E37_79B1).rotate_left(13) ^ 0x5bd1_e995; lo + ((rng >> 7) % u32::from(hi - lo + 1)) as u16 }).iter() { act(&mut p, x, t, &mut port) }
            port.speed(p.v);
            let done = b.animation().filter(|c| q.age >= ticks(c.clip) && c.clip != Clip::Walk);
            for x in b.step(s(&q, done, b.facing()), Probes { wall: edge(q.p[0]), floor_ahead: [true; 2] }).iter() { act(&mut q, x, t, &mut tree) }
            tree.speed(q.v);
            for b in [&mut p, &mut q] {
                b.age += 1;
                b.v[1] -= params.gravity / 60;
                for i in 0..2 { b.p[i] += b.v[i] / 60; }
                b.down = b.p[1] <= 10 * ONE;
                if b.down { b.p[1] = 10 * ONE; b.v[1] = 0; }
            }
        }
    }
    compare(name, port, tree);
}
#[test]
fn walkers() {
    use crate::runner::Params;
    walker("zombie_swipe", Params::RUNNER);
    walker("zombie_leap", Params::LEAPER);
    walker("shaker", Params { attack: crate::runner::Attack::Gas {delay:45,antic_ticks:45,attack_ticks:48,cd_ticks:30,idle_ticks:30}, ..Params::RUNNER });
}

#[test]
fn hatcher() {
    use crate::{hatcher, hatcher::Action, hatcher_fsm};
    let (mut port, mut tree) = (Trace::default(), Trace::default());
    let &(_, scene, id, _, _) = hatcher_fsm::GRAPHS.iter().find(|g| hatcher_fsm::FAMILIES[g.0 as usize].name == "hatcher").unwrap();
    fn act(x: Action, t: u32, tr: &mut Trace) {
        match x {
            Action::Play(c, _) => tr.play(t, format!("{c:?}")),
            Action::Release { velocity, .. } => { tr.play(t, "Release".into()); tr.speed(velocity) }
            _ => {}
        }
    }
    for seed in 1..=SEEDS {
        let mut a = hatcher::Hatcher::new([28 * ONE, 16 * ONE], seed);
        let mut b = hatcher_fsm::HatcherFsm::new(scene as usize, id, seed).unwrap();
        let (mut p, mut q) = ([28 * ONE, 16 * ONE], [28 * ONE, 16 * ONE]);
        (port.last, tree.last) = (None, None);
        for t in 0..TICKS {
            let (h, near) = hero(t);
            for x in a.tick(hatcher::Senses { position: p, hero: h, alert_range: near, cage_children: 4 }).iter() { act(x, t, &mut port) }
            port.speed(a.velocity());
            for x in b.tick(hatcher_fsm::Senses { position: q, hero: h, hero_in_range: near, cage_children: 4, terrain: &[] }).iter() { act(x, t, &mut tree) }
            tree.speed(b.velocity());
            for i in 0..2 { p[i] += a.velocity()[i] / 60; q[i] += b.velocity()[i] / 60; }
        }
    }
    compare("hatcher", port, tree);
}

#[test]
fn moss_walker() {
    use crate::{moss_walker, moss_walker_fsm};
    let (mut port, mut tree) = (Trace::default(), Trace::default());
    const FLOOR: [[i32; 4]; 1] = [[-20 * ONE, -ONE, 20 * ONE, -ONE]];
    for seed in 1..=SEEDS {
        let mut a = moss_walker::MossWalker::new(-1, false, seed, moss_walker::Surface::check_type(0, false));
        let mut b = moss_walker_fsm::MossWalkerFsm::new(46, 7917, -1, 0, false, seed).unwrap();
        let (mut p, mut q) = ([0; 2], [0; 2]);
        (port.last, tree.last) = (None, None);
        for t in 0..TICKS {
            let h = [if t % 900 < 600 { 0 } else { 90 * ONE }, 0];
            let near = |x: i32| (h[0] - x).abs() < 30 * ONE;
            let edge = (-20 * ONE..=20 * ONE).contains(&(p[0] + a.facing() * ONE));
            let s = a.tick(moss_walker::Senses { wake_range: near(p[0]), edge, wall: false, ground: true });
            if let Some(c) = s.play { port.play(t, format!("{c:?}")) }
            port.speed(a.velocity());
            let (s, at) = b.tick(moss_walker_fsm::Senses { position: q, hero: h, hero_in_range: near(q[0]), terrain: &FLOOR });
            if let Some(at) = at { q = at }
            if let Some(c) = s.play { tree.play(t, format!("{c:?}")) }
            tree.speed(b.velocity());
            p[0] += a.velocity()[0] / 60;
            q[0] += b.velocity()[0] / 60;
        }
    }
    compare("moss_walker", port, tree);
}
