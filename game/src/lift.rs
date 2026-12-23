//! The lifts of the loaded scene: shared/hk-sim/src/lift.rs runs each one's `Lift Control`, host/lift.py cooks the
//! placements (data/lift.rs).
//!
//! The world cook bakes a lift's collider as terrain where the scene places it and draws its sprites in every view of
//! its scene (host/cook.py forces them in). Here the cooked edges are excluded (`apply`, beside the Blockers' and the
//! gates' exclusions) and the moving box is handed to the Knight's solver after the room's own edges (`edges`); the
//! cooked draws are hidden (`hide`) and drawn again at the lift's height (`draw`). `HeroPlatformStick` is the carry:
//! while the stick is on and the Knight touches the lift, he moves with it before his own step.
//!
//! The state is the scene's, rebuilt as it loads (`Pause`'s WaitForHeroInPosition, then `Init` on the Knight's y).
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/lift.rs"));
use hk_sim::lift::{Contact, Lift, Phase};
use hk_sim::ONE;

/// Lifts one scene holds, and the edges each hands the Knight's solver (shared with world.rs through hk_sim, so the
/// host tools that compile world.rs alone see the same numbers).
const MAX: usize = hk_sim::lift::MAX_PER_SCENE;
pub const EDGES_PER_LIFT: usize = hk_sim::lift::EDGES_PER_LIFT;
pub const EDGES: usize = hk_sim::lift::KNIGHT_EDGES;
/// How far outside its collider the Knight's body still touches a lift: he stands exactly on its top.
const TOUCH: i32 = ONE / 32;

/// The first lift of the scene: its y (Q16), its phase (0 down, 1 up, 2 bob, 3 moving up, 4 moving down, 5
/// settling), and how many times one has moved and has carried the Knight, for routes.
#[no_mangle]
pub static mut HK_LIFT_Y: i32 = 0;
#[no_mangle]
pub static mut HK_LIFT_PHASE: u32 = 0;
#[no_mangle]
pub static mut HK_LIFT_MOVES: u32 = 0;
#[no_mangle]
pub static mut HK_LIFT_RIDES: u32 = 0;

static mut LIVE: [Option<(u8, Lift)>; MAX] = [None; MAX];
static mut CARRIED: bool = false;

/// The lifts' code is the `lift` room module (host/code_modules.py), carried by the scenes that place one. The state
/// above stays resident; elsewhere there is no lift, so the guards below do nothing but forget the last scene's.
#[inline(always)]
fn here() -> bool {
    crate::modules::loaded(crate::modules::LIFT)
}
fn live() -> &'static mut [Option<(u8, Lift)>; MAX] {
    unsafe { &mut *(&raw mut LIVE) }
}
fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}
fn publish() {
    if let Some((_, lift)) = live()[0] {
        unsafe {
            HK_LIFT_Y = lift.y;
            HK_LIFT_PHASE = match lift.phase {
                Phase::Down => 0,
                Phase::Up => 1,
                Phase::Bob { .. } => 2,
                Phase::MovingUp => 3,
                Phase::MovingDown => 4,
                Phase::Settle { .. } => 5,
            };
        }
    }
}
/// A scene has loaded with the Knight at `hero_y`: its lifts take their floors.
#[inline(always)]
pub fn enter_scene(scene: usize, hero_y: i32) {
    if here() {
        enter_scene_here(scene, hero_y)
    } else {
        *live() = [None; MAX];
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn enter_scene_here(scene: usize, hero_y: i32) {
    let mut n = 0;
    *live() = [None; MAX];
    for (i, (spec, _)) in LIFTS.iter().enumerate() {
        if spec.scene as usize == scene && n < MAX {
            live()[n] = Some((i as u8, Lift::enter(spec, hero_y)));
            n += 1;
        }
    }
    unsafe {
        CARRIED = false;
    }
    publish();
}
/// One tick, before the Knight's step: each lift's FSM against his body (`p`'s box about him), and the carry.
#[inline(always)]
pub fn step(player: &mut hk_sim::Player, p: hk_sim::Params) {
    if here() {
        step_here(player, p)
    }
}
#[inline(never)]
fn step_here(player: &mut hk_sim::Player, p: hk_sim::Params) {
    let body = [player.x - p.half_width, player.y + p.bottom, player.x + p.half_width, player.y + p.top];
    for slot in live().iter_mut() {
        let Some((index, lift)) = slot else {
            continue;
        };
        let spec = &LIFTS[*index as usize].0;
        let c = lift.collider(spec);
        let contact = Contact {
            hero_y: player.y,
            touching: overlap(body, [c[0] - TOUCH, c[1] - TOUCH, c[2] + TOUCH, c[3] + TOUCH]),
            head: lift.head(spec).is_some_and(|h| overlap(body, h)),
        };
        let event = lift.step(spec, contact);
        if event.carries && event.dy != 0 {
            player.y += event.dy;
            unsafe {
                CARRIED = true;
            }
        }
        unsafe {
            HK_LIFT_MOVES += u32::from(event.started);
            if event.reached {
                HK_LIFT_RIDES += u32::from(CARRIED);
                CARRIED = false;
            }
        }
    }
    publish();
}
/// The moving boxes as terrain edges, for the Knight's solver; returns how many.
#[inline(always)]
pub fn edges(out: &mut [[i32; 4]; EDGES]) -> usize {
    if here() {
        edges_here(out)
    } else {
        0
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn edges_here(out: &mut [[i32; 4]; EDGES]) -> usize {
    let mut n = 0;
    for (index, lift) in live().iter().flatten() {
        out[n..n + EDGES_PER_LIFT].copy_from_slice(&lift.edges(&LIFTS[*index as usize].0));
        n += EDGES_PER_LIFT;
    }
    n
}
fn rows(slot: usize) -> impl Iterator<Item = &'static (u16, u8, &'static [u16], &'static [u16])> {
    let slot = slot as u16;
    let first = VIEWS.partition_point(|&(row, ..)| row < slot);
    VIEWS[first..].iter().take_while(move |&&(row, ..)| row == slot)
}
fn y_of(index: u8) -> Option<(i32, u8)> {
    live().iter().flatten().find(|(i, _)| *i == index)
        .map(|(_, lift)| (lift.sprite_y(&LIFTS[index as usize].0), lift.cog_step))
}
/// Drop the cooked collider edges of this view's lifts from its terrain: the moving box stands for them.
#[inline(always)]
pub fn apply(state: &mut crate::world::State, region: usize) {
    if here() {
        apply_here(state, region)
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn apply_here(state: &mut crate::world::State, region: usize) {
    for &(_, index, _, edges) in rows(region) {
        if y_of(index).is_some() {
            state.append_script_edges(edges);
        }
    }
}
/// Hide the cooked draws of the drawn view's lifts, after its visibility reset.
#[inline(always)]
pub fn hide(view: usize) {
    if here() {
        hide_here(view)
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn hide_here(view: usize) {
    for &(_, index, draws, _) in rows(view) {
        if y_of(index).is_some() {
            for &draw in draws {
                crate::render::set_visible(draw as usize, false);
            }
        }
    }
}
/// Draw them again at each lift's height, in the scenery pass their draws belong to.
#[inline(always)]
pub fn draw(view: usize, camera: (i32, i32), front: bool) -> u32 {
    if here() {
        draw_here(view, camera, front)
    } else {
        0
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn draw_here(view: usize, camera: (i32, i32), front: bool) -> u32 {
    let mut n = 0;
    for &(_, index, draws, _) in rows(view) {
        let Some((y, step)) = y_of(index) else {
            continue;
        };
        let offset = [0, y - LIFTS[index as usize].1];
        let cogs = COGS[index as usize];
        for (i, &draw) in draws.iter().enumerate() {
            if crate::render::draw_is_front(draw as usize) == front {
                if let Some(&[cx, cy, signed_radius]) = cogs.get(i).filter(|_| step != 0) {
                    // One corner suffices for these squares. The other three
                    // follow by quarter-turns about the original sprite pivot.
                    let a = step as i32 * (12 * ONE);
                    let r = signed_radius.abs();
                    let [x, y] = crate::world::debris::rotate([r, r], if signed_radius < 0 { -a } else { a });
                    let cy = cy + offset[1];
                    let quad = [[cx - y, cy + x], [cx + x, cy + y], [cx - x, cy - y], [cx + y, cy - x]];
                    n += crate::render::draw_scenery_quad(draw as usize, quad, camera);
                } else {
                    n += crate::render::draw_scenery_offset(draw as usize, offset, camera);
                }
            }
        }
    }
    n
}
