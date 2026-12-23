//! The Hollow Shade left behind by death, and the Geo pool it carries.
//!
//! The Shade can appear in whichever scene the Knight died in, so its frames
//! are not in any room's atlas: the carried art pack reaches VRAM through
//! the shared 64x64 animation slots under keys above `SCENE_TEXTURE_CAPACITY`.
//! Only its CLUTs are resident. Behaviour is hk_sim::shade; see docs/SHADE.md.
//! The Shadow Ball and the Shade Cast Ring it makes when it casts are drawn
//! from the same pack, each frame cut into slot-sized pieces (`EFFECT_PIECES`).
use psx_fx::NrLcg;
use hk_sim::shade::{Action, Clip as Pose, Phase, Senses, Shade, ShadowBall, Spells};
use psx_math::Wide;
use hk_sim::{Params, Player, ONE};

#[derive(Clone, Copy)]
pub struct Clip {
    pub start: usize,
    pub count: usize,
    pub fps: u32,
    pub wrap: u8,
}
impl Clip {
    /// The frame `age` ticks in, by the clip's tk2d wrap mode: Loop (0), LoopSection (1, from
    /// `loop_start`, tk2d's `loopStart`), PingPong (3), and Once or Single (held on the last frame).
    fn frame(self, loop_start: u8, age: u32) -> usize {
        let loop_start = usize::from(loop_start);
        let n = hk_sim::fixed::mul_div_floor(age, self.fps, 60) as usize;
        match self.wrap {
            0 => n % self.count,
            1 if n >= self.count => loop_start + (n - loop_start) % (self.count - loop_start),
            3 if self.count > 1 => {
                let period = 2 * self.count - 2;
                let k = n % period;
                if k < self.count { k } else { period - k }
            }
            _ => n.min(self.count - 1),
        }
    }
}
#[derive(Clone, Copy)]
pub struct Frame {
    pub offset: usize,
    pub width: u16,
    pub height: u16,
    pub clut: usize,
    pub bounds: [i32; 4],
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/shade.rs"));
// `SHADE_CODED_AT`: where each frame's packbits code starts after the palettes (host/code_modules.py `shade_coded`).
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/shade_coded.rs"));
/// The Shade's palettes and frames, each frame packbits-coded: a carried data package (modules.rs
/// `carry`), in the pool only while the Shade's scene is, not linked.
#[cfg(not(test))]
fn data() -> Option<&'static [u8]> {
    crate::modules::data(crate::modules::ART_SHADE)
}
#[cfg(test)]
fn data() -> Option<&'static [u8]> {
    Some(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../data/shade-coded.hk"
    )))
}
/// Animation-cache keys start above every room's texture table.
pub const KEY_BASE: u16 = crate::disc::SCENE_TEXTURE_CAPACITY as u16;
#[no_mangle]
pub static mut HK_SHADE_PRESENT: u32 = 0;
#[no_mangle]
pub static mut HK_SHADE_GEO_POOL: u32 = 0;
#[no_mangle]
pub static mut HK_SHADE_HP: u32 = 0;
/// Completed corpse animations. The saved debt clears earlier, on Death Start.
#[no_mangle]
pub static mut HK_SHADE_KILLS: u32 = 0;
/// Shadow Balls the Shade has cast (Shoot R / Shoot L), and the ticks one overlapped the Knight.
#[no_mangle]
pub static mut HK_SHADE_BALLS: u32 = 0;
#[no_mangle]
pub static mut HK_SHADE_BALL_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_SHADE_X: i32 = 0;
#[no_mangle]
pub static mut HK_SHADE_Y: i32 = 0;

/// Everything death records and a save has to carry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub present: bool,
    pub scene: u32,
    pub position: [i32; 2],
    pub hp: u16,
    pub geo_pool: u32,
}
/// `Alert Range Lake` sends ALERT only on entry. Keep tracking the overlap
/// during combat so returning to Idle inside the box cannot trigger it twice.
#[derive(Clone, Copy)]
enum Alert {
    Circle,
    Lake { inside: bool },
}

// resources.assets:4563, relative to the Shade at scale +1. Checked against
// the installed BoxCollider2D by test_shade_markers.py.
const LAKE_BOX: [i32; 4] = [-820077, -474624, 32768, 380897];

impl Alert {
    fn detect(
        &mut self,
        idle: bool,
        position: [i32; 2],
        facing: i32,
        body: [i32; 4],
        visible: impl FnOnce() -> bool,
    ) -> bool {
        let [x, y] = position;
        match self {
            Self::Circle => {
                if !idle {
                    return false;
                }
                let dx = x.clamp(body[0], body[2]) - x;
                let dy = y.clamp(body[1], body[3]) - y;
                hk_sim::fixed::within(dx, dy, ALERT_RADIUS) && visible()
            }
            Self::Lake { inside } => {
                let [l, b, r, t] = LAKE_BOX;
                let (l, r) = if facing < 0 { (l, r) } else { (-r, -l) };
                let now = World::overlap([x + l, y + b, x + r, y + t], body);
                let entered = now && !*inside;
                *inside = now;
                idle && entered
            }
        }
    }
}

struct Live {
    alert: Alert,
    control: Shade,
    position: [i32; 2],
    hp: u16,
    clip: usize,
    age: u32,
    facing: i32,
    /// HealthManager invincibility between nail hits, as the actors use.
    hit_cooldown: u16,
    recoil: Recoil,
    /// `nail_clash_tink` answered this Slash already (one trigger entry a swing).
    parried: bool,
}

/// Hollow Shade 4541's Recoil is a separate terrain sweep, not a change to
/// ChaseObject velocity. FixedUpdate subtracts .02 after each translation
/// until the .15 s duration expires (eight steps). Never save this motion.
#[derive(Default)]
struct Recoil {
    distance: i32,
    direction: u8,
    remaining: u8,
    clock: u8,
}

impl Recoil {
    fn start(&mut self, hit: &hk_sim::HeroHit, body: [i32; 4], nail_magnitude: i32) {
        use hk_sim::hero_attack::Source;
        if self.remaining != 0 {
            return;
        }
        self.direction = if hit.source == Source::Thorns {
            let at = hit.centre();
            hk_sim::thorns::cardinal(
                body[0] / 2 + body[2] / 2 - at[0],
                body[1] / 2 + body[3] / 2 - at[1],
            )
        } else {
            hit.cardinal()
        };
        let magnitude = match hit.source {
            Source::Nail => nail_magnitude,
            Source::Hatchling => 0,
            _ => 3 * ONE / 2,
        };
        self.distance = (15 * magnitude + 25) / 50;
        self.remaining = 8;
    }

    fn tick(&mut self, position: &mut [i32; 2], count: usize, edge: &impl Fn(usize) -> [i32; 4]) {
        self.clock += 5;
        if self.clock < 6 {
            return;
        }
        self.clock -= 6;
        if self.remaining == 0 {
            return;
        }
        self.remaining -= 1;
        if self.distance == 0 {
            return;
        }
        let distance = hk_sim::hero_attack::recoil_distance(
            World::body(*position), self.direction, self.distance, count, edge,
        );
        let axis = (self.direction & 1) as usize;
        position[axis] += if self.direction < 2 { distance } else { -distance };
        if distance < self.distance {
            self.distance = 0; // isRecoilSweeping clears on the first obstruction.
        }
    }
}
/// A Shade Cast Ring where Left 2 or Right 2 made it, facing as the Shade did.
#[derive(Clone, Copy)]
struct Ring {
    position: [i32; 2],
    facing: i32,
    age: u16,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Events {
    /// The x of whatever touched the hero body this tick (the Shade's body or
    /// Slash, or the Shadow Ball): DamageHero's direction source.
    pub touched: Option<i32>,
    /// The Shade died: this much Geo returns to the wallet.
    pub returned_geo: u32,
}
pub struct World {
    record: Record,
    live: Option<Live>,
    /// The Shadow Ball and the Cast Ring are objects of their own: they outlive
    /// the cast, and the ball the Shade's death.
    ball: Option<ShadowBall>,
    ring: Option<Ring>,
    seed: u32,
}
const HIT_COOLDOWN: u16 = 12;
/// Hornet fills the ordinary pool. Only an owed Shade or its remaining effects
/// may use the arena's dedicated art loan. Skip speculative XA preloads.
#[cfg(any(feature = "hornet", test))]
fn defer_arena_art(required: bool, placement: impl FnOnce() -> Option<u8>) -> bool {
    // Kind 3 includes the absent marker 255. open_lease checks the bounds of
    // all assigned placements before code or art can use the room.
    !required || !placement().is_some_and(|slot| slot >> 6 != 3)
}
// Out of line: it reads HK_ROOM_LOANS, which the loan probe's reserve pass links as a placeholder. Inlined into a
// room module (jiji::live::entered reaches it through World::enter_scene), the table's contents changed that
// module's size between the reserve and relink passes, and the probe refuses inputs that move.
#[cfg(all(feature = "hornet", not(test)))]
#[inline(never)]
fn waits_for_hornet(scene: usize, required: bool) -> bool {
    scene == crate::enemies::hornet::HORNET_ART_SCENE
        && !crate::persist::player(crate::persist::HORNET_1_DEFEATED)
        && defer_arena_art(required, || {
            // ART_SHADE is the first carried module in the linked table.
            crate::disc::manifest_index(scene).map(|index| crate::modules::HK_ROOM_LOANS[index][0])
        })
}
#[cfg(any(not(feature = "hornet"), test))]
fn waits_for_hornet(_scene: usize, _required: bool) -> bool {
    false
}
/// Source `shadeHealth` is clamp(maxHealth / 2, 1, 99) and the Shade's own HP
/// is `nailDamage` times that, which is the prefab's 10 at this port's values.
pub fn death_health(max_health: u16, nail_damage: u16) -> u16 {
    nail_damage.saturating_mul((max_health / 2).clamp(1, 99))
}
/// The tick the Shade appears on, which no two visits share: the source rolls Unity's own generator, which no visit resets.
/// The tapes' disc keeps one stream, so that a tape's Shade does the same on every layout.
fn moment() -> u32 {
    #[cfg(any(test, feature = "route-input"))]
    return 0;
    #[cfg(not(any(test, feature = "route-input")))]
    unsafe {
        crate::HK_SIM_TICKS
    }
}
/// Without `moment` every power-on gives the same Shades in the same order, and each one's rolls are the last one's less the
/// first: none of the first fourteen opened with a cast.
fn next_seed(seed: u32, moment: u32) -> u32 {
    NrLcg::step(seed ^ moment)
}
impl World {
    pub const fn new() -> Self {
        Self {
            record: Record {
                present: false,
                scene: 0,
                position: [0; 2],
                hp: 0,
                geo_pool: 0,
            },
            live: None,
            ball: None,
            ring: None,
            seed: 0x5ade,
        }
    }
    pub fn record(&self) -> Record {
        self.record
    }
    pub fn restore(&mut self, record: Record) {
        self.record = record;
        self.leave_scene();
        self.publish();
    }
    /// Discard only the scene objects. The debt follows the Knight through a gate.
    pub fn leave_scene(&mut self) {
        self.live = None;
        self.ball = None;
        self.ring = None;
    }
    /// The saved Shade belongs to its gate. After recovery its projectile
    /// and cast ring still draw from the same package until their last frame.
    /// During boss XA, preload before the music takes the drive.
    fn art_scene(&self, current: Option<usize>, boss: bool) -> Option<usize> {
        let scene = if self.record.present {
            Some(self.record.scene as usize)
        } else {
            current.filter(|_| self.active_here() || boss)
        };
        scene.filter(|&s| !waits_for_hornet(s, self.record.present || self.active_here()))
    }
    /// Return the exact manifest index requested so the ability budget
    /// follows the same pin even when a gate targets a different scene.
    #[cfg(not(test))]
    pub fn carry(&self, current: Option<usize>) -> Option<usize> {
        let index = self.art_scene(current, current.is_some_and(crate::frame::boss_due))
            .and_then(crate::disc::manifest_index);
        crate::modules::carry(crate::modules::ART_SHADE, index);
        index
    }
    /// The soul limiter runs exactly while a Shade is owed.
    pub fn soul_limited(&self) -> bool {
        self.record.present
    }
    /// Hero Death Anim's Remove Geo and Set Shade, in that order. A second
    /// death overwrites the pool, so the earlier Shade's Geo is forfeit.
    pub fn record_death(&mut self, scene: usize, position: [i32; 2], hp: u16, wallet: u32) {
        self.restore(Record {
            present: true,
            scene: scene as u32,
            position,
            hp,
            geo_pool: wallet,
        });
    }
    /// The main loop selects both a new scene and each spatial view within it.
    pub fn select_view(
        &mut self,
        scene: usize,
        same_scene: bool,
        hero_x: i32,
        spells: impl FnOnce() -> Spells,
        lake_at: impl FnOnce([i32; 2]) -> bool,
    ) {
        // SceneManager.Start does not run again on a view seam or a hazard
        // respawn. This includes projectiles and the corpse after recovery.
        // A true gate or death discards them even on a same-scene return.
        // Keep the initial loan check for a Shade that has yet to spawn.
        if !same_scene || !self.active_here() {
            self.enter_scene(scene, spells(), lake_at);
            if let Some(live) = &mut self.live {
                if matches!(live.alert, Alert::Circle) {
                    live.control.face_at_spawn(hero_x);
                    live.facing = live.control.facing();
                }
            }
        }
    }

    /// SceneManager::Start instantiates the Shade when the scene matches; its
    /// `Init` reads `spells` from PlayerData (`shadeFireballLevel`, `shadeMP`).
    pub fn enter_scene(&mut self, scene: usize, spells: Spells, lake_at: impl FnOnce([i32; 2]) -> bool) {
        self.ball = None;
        self.ring = None;
        self.live = if self.record.present && self.record.scene as usize == scene && !waits_for_hornet(scene, true) {
            self.seed = next_seed(self.seed, moment());
            Some(Live {
                alert: if lake_at(self.record.position) { Alert::Lake { inside: false } } else { Alert::Circle },
                control: Shade::new(self.record.position, self.seed, spells),
                position: self.record.position,
                hp: self.record.hp,
                clip: CLIP_IDLE,
                age: 0,
                facing: -1,
                hit_cooldown: 0,
                recoil: Recoil::default(),
                parried: false,
            })
        } else {
            None
        };
        self.publish();
    }
    pub fn present_here(&self) -> bool {
        self.live.is_some()
    }
    /// The Shade, or a Shadow Ball or Cast Ring it made, is in this scene: `tick` has work.
    pub fn active_here(&self) -> bool {
        self.live.is_some() || self.ball.is_some() || self.ring.is_some()
    }
    pub fn position(&self) -> Option<[i32; 2]> {
        self.live.as_ref().map(|l| l.position)
    }
    fn body(position: [i32; 2]) -> [i32; 4] {
        [
            position[0] + BODY_BOUNDS[0],
            position[1] + BODY_BOUNDS[1],
            position[0] + BODY_BOUNDS[2],
            position[1] + BODY_BOUNDS[3],
        ]
    }
    fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
        a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
    }
    /// resources.assets:5782. The Slash child's PolygonCollider2D after
    /// local scale and translation (Q16), mirrored with the root.
    fn blade([x, y]: [i32; 2], facing: i32) -> [[i32; 2]; 5] {
        const SLASH_POINTS: [[i32; 2]; 5] = [
            [-158686, -14494], [66686, 1114], [-85735, -63111],
            [-175453, -56808], [-209589, -39414],
        ];
        SLASH_POINTS.map(|[dx, dy]| [x - facing * dx, y + dy])
    }
    /// Broad phase for DamageHero only. The diagonal blade leaves empty corners.
    fn slash_box(position: [i32; 2], facing: i32) -> [i32; 4] {
        let (x0, x1) = if facing < 0 {
            (position[0] + SLASH_BOUNDS[0], position[0] + SLASH_BOUNDS[2])
        } else {
            (position[0] - SLASH_BOUNDS[2], position[0] - SLASH_BOUNDS[0])
        };
        [
            x0,
            position[1] + SLASH_BOUNDS[1],
            x1,
            position[1] + SLASH_BOUNDS[3],
        ]
    }
    /// `nail_clash_tink`: the nail entering the live Slash parries it, once a
    /// Slash. The caller answers for the Knight (`NailParry` and the recoil).
    #[inline(never)]
    pub fn parry(&mut self, slash: &hk_sim::HeroHit, player: &Player, scale: i32) -> bool {
        let Some(live) = self.live.as_mut() else {
            return false;
        };
        if !live.control.slashing() || live.parried
            || !crate::clash::overlaps(&Self::blade(live.position, live.facing), slash, player, scale)
        {
            return false;
        }
        live.parried = true;
        true
    }
    /// A parry on the Slash child and contact with the root collider
    /// share one nail response even when both overlap on the same tick.
    pub fn answer_nail(
        &self,
        hit: &hk_sim::HeroHit,
        parried: bool,
        params: hk_sim::NailResponseParams,
        response: &mut hk_sim::NailResponse,
        player: &mut Player,
    ) {
        // NailSlash.OnTriggerEnter2D (also called on Stay): the layer-11
        // root has neither NonBouncer nor BigBouncer. Evasion suppresses
        // HealthManager damage only. Retreat disables the whole collider.
        if parried || self.live.as_ref().is_some_and(|live| {
            live.control.vulnerable() && hit.hits(Self::body(live.position))
        }) {
            response.contact(params, hit.kind, hit.facing, player);
        }
    }
    /// One 60 Hz step against the scene terrain.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn tick(
        &mut self,
        hero: [i32; 2],
        hero_body: [i32; 4],
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
    ) -> Events {
        let mut events = Events::default();
        if let Some(ring) = self.ring.as_mut() {
            ring.age += 1;
            if ring.age >= hk_sim::shade::RING_TICKS {
                self.ring = None;
            }
        }
        if let Some(ball) = self.ball.as_mut() {
            if !ball.fading() {
                fx::ball(ball.position());
            }
            if !ball.tick() {
                self.ball = None;
            } else if Self::overlap(ball.bounds(BALL_BOUNDS), hero_body) {
                // `damages_hero` on the ball: DamageHero takes its side from the ball.
                events.touched = Some(ball.position()[0]);
                unsafe {
                    HK_SHADE_BALL_HITS = HK_SHADE_BALL_HITS.saturating_add(1);
                }
            }
        }
        let Some(live) = self.live.as_mut() else {
            return events;
        };
        // DamageHero's direction is taken from where the Shade stood before it moved.
        let before = live.position[0];
        live.age = live.age.saturating_add(1);
        let can_see_hero = live.alert.detect(
            live.control.phase() == Phase::Idle, live.position, live.facing, hero_body,
            || !segment_hits_terrain(live.position, hero, count, &edge),
        );
        let senses = Senses {
            position: live.position,
            hero,
            can_see_hero,
        };
        let actions = live.control.tick(senses);
        for action in actions.iter() {
            match action {
                Action::Play(pose, frame) => {
                    live.clip = pose_clip(pose);
                    live.age = frame;
                    match pose {
                        Pose::Startle => fx::sound(fx::STARTLE, live.position, 4096),
                        // `Slash Antic`'s pitch is drawn between 0.85 and 1.
                        Pose::SlashAntic => fx::sound(fx::SWORD, live.position, 3482),
                        Pose::CastCharge => fx::sound(fx::FIREBALL, live.position, 4096),
                        _ => {}
                    }
                }
                Action::Facing(facing) => live.facing = facing,
                Action::MoveTo(position) => live.position = position,
                Action::SlashOn => live.parried = false,
                Action::Ring => {
                    self.ring = Some(Ring {
                        position: live.position,
                        facing: live.facing,
                        age: 0,
                    })
                }
                Action::Shoot(facing) => {
                    self.ball = Some(ShadowBall::new(live.position, facing));
                    unsafe {
                        HK_SHADE_BALLS = HK_SHADE_BALLS.saturating_add(1);
                    }
                }
                Action::Shake => shake(),
                Action::Velocity(_) | Action::SlashOff => {}
            }
        }
        fx::tick(live.control.phase(), live.position);
        let v = live.control.velocity();
        if v != [0; 2] && live.control.phase() != Phase::Retreat {
            let mut body = Player::spawn(live.position[0], live.position[1]);
            let params = Params {
                speed: v[0].abs(),
                fall: 100 * ONE,
                half_width: (BODY_BOUNDS[2] - BODY_BOUNDS[0]) / 2,
                bottom: BODY_BOUNDS[1],
                top: BODY_BOUNDS[3],
                ..Params::ZERO
            };
            body.vy = v[1];
            body.step(params, v[0].signum(), false, count, &edge);
            live.position = [body.x, body.y];
        }
        live.recoil.tick(&mut live.position, count, &edge);
        if live.hit_cooldown > 0 {
            live.hit_cooldown -= 1;
        }
        // Slash enables the child's DamageHero trigger. The parent's
        // DamageHero stays active, including the strip above that trigger.
        if live.control.vulnerable()
            && (Self::overlap(Self::body(live.position), hero_body)
                || (live.control.slashing()
                    && Self::overlap(Self::slash_box(live.position, live.facing), hero_body)
                    && hk_sim::polygon_hits_box(&Self::blade(live.position, live.facing), hero_body)))
        {
            events.touched = Some(before);
        }
        // Hollow Shade Death, Death Start: EndSoulLimiter, AddGeoQuietly,
        // clear geoPool and shadeScene. Only the corpse survives the hit.
        if live.control.phase() == Phase::DeathStart && self.record.present {
            // Death Start sends AverageShake to CameraParent even if the
            // wallet was empty. The camera handles priority and options.
            shake();
            events.returned_geo = self.record.geo_pool;
            self.record = Record::default();
        }
        if live.control.phase() == Phase::Gone {
            self.live = None;
            unsafe {
                HK_SHADE_KILLS = HK_SHADE_KILLS.saturating_add(1);
            }
        }
        // Hero Death Anim owns the saved spawn and starting health. A chase
        // or a wound only changes this instance until recovery clears both.
        self.publish();
        events
    }
    /// A nail strike. Returns whether it connected.
    #[cfg(test)]
    pub fn strike(&mut self, polygon: &[[i32; 2]], damage: u16) -> bool {
        use hk_sim::hero_attack::{Source, Class};
        if polygon.len() < 3 {
            return false;
        }
        // Fixture polygons are already in world space.
        let mut hit = hk_sim::HeroHit::polygon(Source::Nail, Class::Slash, polygon, [0; 2], -1);
        hit.facing = 1;
        hit.damage = damage;
        self.strike_by(&hit, ONE)
    }
    /// `strike` by any hero attack's own overlap test (`HeroHit::hits`: a spell is a box).
    pub fn strike_by(&mut self, hit: &hk_sim::HeroHit, nail_magnitude: i32) -> bool {
        let Some(live) = self.live.as_mut() else {
            return false;
        };
        if !live.control.vulnerable() || live.hit_cooldown != 0 {
            return false;
        }
        let body = Self::body(live.position);
        if hit.damage == 0 || !hit.hits(body) {
            return false;
        }
        live.hit_cooldown = HIT_COOLDOWN;
        live.hp = live.hp.saturating_sub(hit.damage);
        let position = live.position;
        let actions = if live.hp == 0 {
            // The caller consumes the Death Start event in this same update.
            live.control.die()
        } else {
            live.recoil.start(hit, body, nail_magnitude);
            live.control.took_damage(Senses {
                position,
                hero: position,
                can_see_hero: false,
            })
        };
        fx::struck(position, hit.cardinal(), live.hp == 0);
        for action in actions.iter() {
            if let Action::Play(pose, frame) = action {
                live.clip = pose_clip(pose);
                live.age = frame;
            }
        }
        self.publish();
        true
    }
    fn publish(&self) {
        let (position, hp) = self.live.as_ref().map_or(
            (self.record.position, self.record.hp),
            |live| (live.position, live.hp),
        );
        unsafe {
            HK_SHADE_PRESENT = u32::from(self.record.present);
            HK_SHADE_GEO_POOL = self.record.geo_pool;
            HK_SHADE_HP = hp as u32;
            HK_SHADE_X = position[0];
            HK_SHADE_Y = position[1];
        }
    }
    fn frame_index(&self) -> Option<usize> {
        let live = self.live.as_ref()?;
        let clip = SHADE_CLIPS[live.clip];
        Some(clip.start + clip.frame(SHADE_LOOP_STARTS[live.clip], live.age))
    }
    /// The effects drawn this tick: each one's first piece in SHADE_FRAMES, how many,
    /// where it is and its x scale's sign (the art is authored at scale +1).
    fn effects(&self) -> [Option<((u16, u8), [i32; 2], i32)>; 2] {
        let piece = |clip: usize, age: u32| {
            let c = EFFECT_CLIPS[clip];
            EFFECT_PIECES[c.start + c.frame(EFFECT_LOOP_STARTS[clip], age)]
        };
        [
            self.ring.map(|r| (piece(EFFECT_CAST_RING, u32::from(r.age)), r.position, r.facing)),
            self.ball.map(|b| {
                let p = if b.fading() {
                    piece(EFFECT_FIREBALL_END, u32::from(b.age - hk_sim::shade::BALL_TICKS))
                } else {
                    piece(EFFECT_FIREBALL, u32::from(b.age))
                };
                (p, b.position(), b.facing)
            }),
        ]
    }
    // A missing package counts as late art. Only look it up for a live Shade
    // or one of its effects, which can outlast the Shade.
    fn art_ready(&self) -> bool {
        self.active_here() && data().is_some()
    }
    /// Append this frame's animation key, as the actors do.
    pub fn append_needed(&self, needed: &mut [u16], len: &mut usize) {
        if !self.art_ready() {
            return;
        }
        let mut push = |index: usize| {
            if *len < needed.len() {
                needed[*len] = KEY_BASE + index as u16;
                *len += 1;
            }
        };
        if let Some(index) = self.frame_index() {
            push(index);
        }
        for ((first, count), _, _) in self.effects().into_iter().flatten() {
            for k in 0..count {
                push(first as usize + k as usize);
            }
        }
    }
}
fn pose_clip(pose: Pose) -> usize {
    match pose {
        Pose::Idle => CLIP_IDLE,
        Pose::Startle => CLIP_STARTLE,
        Pose::Fly => CLIP_FLY,
        Pose::TurnToFly => CLIP_TURNTOFLY,
        Pose::SlashAntic => CLIP_SLASH_ANTIC,
        Pose::Slash => CLIP_SLASH,
        Pose::SlashCd => CLIP_SLASH_CD,
        Pose::RetreatStart => CLIP_RETREAT_START,
        Pose::RetreatEnd => CLIP_RETREAT_END,
        Pose::DeathStart => CLIP_DEATH_START,
        Pose::Death => CLIP_DEATH,
        Pose::CastAntic => CLIP_CAST_ANTIC,
        Pose::CastCharge => CLIP_CAST_CHARGE,
        Pose::Cast => CLIP_CAST,
    }
}
/// What the Shade sounds like and the dark motes it sheds, from its prefabs (resources.assets 4541 and its Hit Shade,
/// Shadow Ball and Hollow Shade Death): `hit_fx`'s pool, so a count is the source's where that pool holds it.
#[cfg(not(test))]
mod fx {
    use super::Phase;
    use crate::hit_fx::{self, Grains, MoteKind};
    pub const STARTLE: usize = 0;
    pub const SWORD: usize = 1;
    pub const SCREAM: usize = 2;
    pub const FIREBALL: usize = 3;
    /// `Shade Particles`, the corpse's too.
    const TRAIL: Grains = Grains {
        kind: MoteKind::Shade, count: 20, life: (60, 120), speed: (0, 1), size: (16, 16), angle: (0, 359),
        at: (0, -4), half: 8, fall: 0, drag: 0,
    };
    /// `Retreat Particles`, 200 a second.
    const RETREAT: Grains = Grains { count: 90, life: (30, 42), at: (0, -11), ..TRAIL };
    /// The Shadow Ball's, 80 a second.
    const BALL: Grains = Grains { count: 36, life: (75, 120), speed: (2, 2), size: (3, 12), at: (5, -4), half: 16, ..TRAIL };
    /// `Hit Shade`, 45: thrown along the blow and stopped short.
    const HIT: Grains = Grains { count: 24, life: (30, 84), speed: (10, 130), angle: (-25, 25), at: (0, 0), drag: 51, ..TRAIL };
    /// `Particle Wave` of the death, 390: a ring opening at 20 units a second.
    const WAVE: Grains = Grains { count: 48, life: (42, 60), speed: (18, 22), half: 4, ..TRAIL };
    /// `Charge Particles`, 50 a second from a ring 3.2 units out.
    const GATHER: Grains = Grains { kind: MoteKind::Gather, count: 50, life: (32, 32), speed: (6, 6), size: (12, 20), half: 0, ..TRAIL };
    fn stream(grains: &Grains, at: [i32; 2]) {
        hit_fx::stream(grains, at, 1, 0);
    }
    pub fn sound(clip: usize, at: [i32; 2], low: u32) {
        crate::scene_sfx::shade(clip, at, low);
    }
    #[inline(never)]
    #[cfg_attr(target_arch = "mips", optimize(size))]
    pub fn tick(phase: Phase, at: [i32; 2]) {
        match phase {
            Phase::CastAntic | Phase::ChargeWait => stream(&GATHER, at),
            Phase::Retreat => stream(&RETREAT, at),
            Phase::RetreatStart | Phase::RetreatEnd | Phase::Gone => {}
            _ => stream(&TRAIL, at),
        }
    }
    pub fn ball(at: [i32; 2]) {
        stream(&BALL, at);
    }
    /// `EnemyHitEffectsShade`, and what `Death Start` adds to it.
    #[inline(never)]
    #[cfg_attr(target_arch = "mips", optimize(size))]
    pub fn struck(at: [i32; 2], cardinal: u8, dead: bool) {
        crate::audio::hurt();
        sound(STARTLE, at, 4096);
        if dead {
            sound(SCREAM, at, 4096);
            hit_fx::throw(&WAVE, at, 1, 0);
            hit_fx::fan(at, 4, 0, 180);
        } else {
            hit_fx::throw(&HIT, at, 1, i32::from(cardinal));
            hit_fx::fan(at, 2, 90 * i32::from(cardinal), 40);
        }
    }
}
#[cfg(test)]
mod fx {
    use super::Phase;
    pub const FIREBALL: usize = 3;
    pub const STARTLE: usize = 0;
    pub const SWORD: usize = 1;
    std::thread_local! {
        pub static LOG: std::cell::RefCell<Vec<(&'static str, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    fn log(what: &'static str, n: usize) {
        LOG.with_borrow_mut(|l| l.push((what, n)));
    }
    pub fn sound(clip: usize, _at: [i32; 2], _low: u32) {
        log("sound", clip);
    }
    pub fn tick(phase: Phase, _at: [i32; 2]) {
        log("tick", phase as usize);
    }
    pub fn ball(_at: [i32; 2]) {
        log("ball", 0);
    }
    pub fn struck(_at: [i32; 2], cardinal: u8, dead: bool) {
        log(if dead { "dead" } else { "struck" }, cardinal.into());
    }
}
/// Cast and Death Start both request `AverageShake`.
#[cfg(not(test))]
fn shake() {
    crate::camera::request(crate::camera::Shake::Average);
}
#[cfg(test)]
std::thread_local! { static SHAKE_REQUESTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
fn shake() {
    SHAKE_REQUESTS.set(SHAKE_REQUESTS.get() + 1);
}
/// A cooked layer and its Y offset in the animation slot, in drawing order.
/// Both Slash clips start at frame 0 and advance at 24 fps. Their frames
/// always travel as pairs. The child's z is +.001, just behind the body.
fn layers(index: usize) -> impl Iterator<Item = (usize, u16)> {
    let body = SHADE_CLIPS[CLIP_SLASH];
    let child = (body.start..body.start + body.count).contains(&index).then(|| {
        let effect = SHADE_CLIPS[CLIP_SLASH_EFFECT];
        (effect.start + (index - body.start), SHADE_FRAMES[index].height)
    });
    child.into_iter().chain(core::iter::once((index, 0)))
}

fn layer_bounds(index: usize, row: u16) -> [i32; 4] {
    let bounds = SHADE_FRAMES[index].bounds;
    if row == 0 {
        return bounds;
    }
    // Slash Effect frames retain sprite-local bounds. Apply 5782's transform
    // before the parent's facing mirror, as for the damage polygon.
    let x = |v| Wide::mul(v, 83233).shr_i32(16) - 3187;
    [x(bounds[0]), bounds[1] - 767, x(bounds[2]), bounds[3] - 767]
}

pub fn upload_frame(
    index: usize,
    mut send: impl FnMut(u16, u16, u16, &[u8], usize) -> u32,
) -> Option<u32> {
    let mut bytes = 0;
    for (layer, row) in layers(index) {
        let (src, len, width, height) = coded(layer)?;
        if width > 64 || height > 64 || row > 64 - height || len > 2048 {
            return None;
        }
        bytes += send(row, width, height, src, len);
    }
    Some(bytes)
}

/// One Shade layer: its packbits code, its texel bytes, width and height.
fn coded(index: usize) -> Option<(&'static [u8], usize, u16, u16)> {
    let frame = SHADE_FRAMES.get(index)?;
    let len = (frame.width as usize + 3) / 4 * 2 * frame.height as usize;
    let data = data()?;
    #[cfg(not(test))]
    presentation::palettes(data);
    let start = PALETTE_BYTES + *SHADE_CODED_AT.get(index)? as usize;
    let end = PALETTE_BYTES + *SHADE_CODED_AT.get(index + 1)? as usize;
    Some((data.get(start..end)?, len, frame.width, frame.height))
}
/// Straight-line terrain occlusion, as the flying actors use for sight.
fn segment_hits_terrain(
    a: [i32; 2],
    b: [i32; 2],
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
) -> bool {
    let (ox, oy) = (a[0], a[1]);
    let (rx, ry) = (b[0] - ox, b[1] - oy);
    for i in 0..count {
        let e = edge(i);
        let (x0, y0, x1, y1) = (e[0], e[1], e[2], e[3]);
        let (sx, sy) = (x1 - x0, y1 - y0);
        let denominator = Wide::mul(rx, sy).mul_sub(ry, sx);
        if denominator.is_zero() {
            continue;
        }
        let t = Wide::mul(x0 - ox, sy).mul_sub(y0 - oy, sx);
        let u = Wide::mul(x0 - ox, ry).mul_sub(y0 - oy, rx);
        let (t, u) = if denominator.is_negative() { (-t, -u) } else { (t, u) };
        let denominator = denominator.abs();
        if !t.is_negative() && t <= denominator && !u.is_negative() && u <= denominator {
            return true;
        }
    }
    false
}

#[cfg(not(test))]
mod presentation {
    use super::*;
    use psx_gpu::{
        material::{BlendMode, TextureMaterial},
        prim::QuadTextured,
    };
    use psx_vram::{upload_bytes, Clut, VramRect};
    #[no_mangle]
    pub static mut HK_SHADE_DRAWN: u32 = 0;
    static mut PALETTES_UP: bool = false;
    /// One resident CLUT row per cooked palette, above the dialogue palette:
    /// uploaded the first time the Shade's art is in, and again after
    /// `upload` (boot, retry) forgets them.
    pub fn upload() {
        unsafe {
            PALETTES_UP = false;
        }
    }
    pub(super) fn palettes(data: &[u8]) {
        if unsafe { PALETTES_UP } || data.len() < PALETTE_BYTES {
            return;
        }
        for i in 0..PALETTE_COUNT {
            upload_bytes(
                VramRect::new(
                    CLUT_RECT.0,
                    CLUT_RECT.1 + i as u16,
                    CLUT_RECT.2,
                    CLUT_RECT.3,
                ),
                &data[i * 32..i * 32 + 32],
            );
        }
        unsafe {
            PALETTES_UP = true;
        }
    }
    impl World {
        #[inline(never)]
        pub fn draw(&self, camera: (i32, i32)) -> u32 {
            if !self.art_ready() {
                return 0;
            }
            let mut drawn = 0;
            if let (Some(index), Some(live)) = (self.frame_index(), self.live.as_ref()) {
                // The Shade's art faces left and its facing -1 is left: it mirrors for facing +1.
                for (layer, row) in layers(index) {
                    if quad(index, layer, row, live.position, -live.facing, camera) {
                        drawn += 1;
                        if row == 0 {
                            unsafe {
                                HK_SHADE_DRAWN = HK_SHADE_DRAWN.saturating_add(1);
                            }
                        }
                    }
                }
            }
            // The ring and the ball are authored at x scale +1 and take their own sign.
            for ((first, count), at, sign) in self.effects().into_iter().flatten() {
                for k in 0..count {
                    let i = first as usize + k as usize;
                    drawn += u32::from(quad(i, i, 0, at, sign, camera));
                }
            }
            drawn
        }
    }
    /// One cooked frame at `at`, its x scaled by `sign` (1 or -1).
    fn quad(index: usize, layer: usize, row: u16, at: [i32; 2], sign: i32, camera: (i32, i32)) -> bool {
            let frame = SHADE_FRAMES[layer];
            let (u, v) = crate::render::animation_uv(KEY_BASE + index as u16);
            let v = v + row as u8;
            let b = layer_bounds(layer, row);
            let world = [[b[0], b[3]], [b[2], b[3]], [b[0], b[1]], [b[2], b[1]]];
            let vertices = world.map(|[x, y]| {
                let x = at[0] + x * sign;
                let y = at[1] + y;
                (
                    160 + hk_sim::fixed::project(x, camera.0, crate::KNIGHT_SCALE as i32, 28),
                    120 - hk_sim::fixed::project(y, camera.1, crate::KNIGHT_SCALE as i32, 28),
                )
            });
            if vertices.iter().all(|p| p.0 < 0)
                || vertices.iter().all(|p| p.0 >= 320)
                || vertices.iter().all(|p| p.1 < 0)
                || vertices.iter().all(|p| p.1 >= 240)
            {
                return false;
            }
            let right = (u16::from(u) + frame.width - 1) as u8;
            let bottom = (u16::from(v) + frame.height - 1) as u8;
            let clut = Clut::new(CLUT_RECT.0, CLUT_RECT.1 + frame.clut as u16).uv_word();
            let tpage = crate::render::animation_tpage_word(KEY_BASE + index as u16);
            let template = QuadTextured::with_material(
                [(0, 0); 4],
                [(u, v), (right, v), (u, bottom), (right, bottom)],
                TextureMaterial::blended(clut, tpage, (128, 128, 128), BlendMode::Average),
            );
            crate::render::resident_quad(&template, vertices.map(|(x, y)| (x as i16, y as i16)));
            true
    }
}
#[cfg(not(test))]
pub use presentation::upload;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lake_alert_is_entry_only_and_mirrors_after_a_turn() {
        let mut alert = Alert::Lake { inside: false };
        let position = [58 * ONE, 20 * ONE];
        let left = [46 * ONE, 19 * ONE, 47 * ONE, 21 * ONE];
        let right = [69 * ONE, 19 * ONE, 70 * ONE, 21 * ONE];
        let no_ray = || panic!("the Lake trigger never casts a visibility ray");
        assert!(!alert.detect(true, position, -1, right, no_ray));
        assert!(alert.detect(true, position, -1, left, no_ray));
        assert!(!alert.detect(true, position, -1, left, no_ray));
        assert!(!alert.detect(false, position, 1, left, no_ray));
        assert!(!alert.detect(false, position, 1, right, no_ray));
        assert!(!alert.detect(true, position, 1, right, no_ray));
        assert!(!alert.detect(true, position, 1, left, no_ray));
        assert!(alert.detect(true, position, 1, right, no_ray));
    }

    #[test]
    fn ordinary_shades_only_query_visibility_in_idle_and_in_range() {
        let mut alert = Alert::Circle;
        let near = [7 * ONE, 0, 8 * ONE, ONE];
        assert!(!alert.detect(false, [0, 0], -1, near, || panic!()));
        assert!(!alert.detect(true, [-ONE, 0], -1, near, || panic!()));
        assert!(!alert.detect(true, [0, 0], -1, near, || false));
        assert!(alert.detect(true, [0, 0], -1, near, || true));
    }

    #[test]
    fn a_chase_does_not_move_the_saved_lake_marker_or_reduce_respawn_health() {
        let start = [3824681, 1347420]; // level154:771
        let mut w = World::new();
        w.record_death(76, start, 10, 41);
        w.enter_scene(76, Spells::default(), |p| p == start);
        let live = w.live.as_mut().unwrap();
        live.position[0] -= ONE;
        live.hp = 5;
        let hero = [46 * ONE, 20 * ONE];
        let body = [hero[0], hero[1], hero[0] + ONE, hero[1] + ONE];
        w.tick(hero, body, 1, |_| panic!("Lake entry cannot be blocked by terrain"));
        assert_eq!(w.live.as_ref().unwrap().control.phase(), Phase::Startle);
        assert_eq!(w.record().position, start);
        assert_eq!(w.record().hp, 10);
        let mut resumed = World::new();
        resumed.restore(w.record());
        resumed.enter_scene(76, Spells::default(), |p| p == start);
        assert_eq!(resumed.position(), Some(start));
        assert_eq!(resumed.live.as_ref().unwrap().hp, 10);
        assert_eq!(resumed.record().geo_pool, 41);
        resumed.tick(hero, body, 0, |_| unreachable!());
        assert_eq!(resumed.live.as_ref().unwrap().control.phase(), Phase::Startle);
    }

    #[test]
    fn one_attack_in_five_is_a_cast_from_the_first_shade_of_a_session_on() {
        // The first attack of the first Shade, for 1,000 moments it could appear on, 97 ticks apart.
        let first_attack = |seed| {
            let mut s = Shade::new([0; 2], seed, Spells { fireball: 1, mp: 1 });
            let senses = Senses { position: [0; 2], hero: [4 * ONE, 0], can_see_hero: true };
            for _ in 0..400 {
                s.tick(senses);
                match s.phase() {
                    Phase::FireballPos => return true,
                    Phase::Position => return false,
                    _ => {}
                }
            }
            panic!("no attack")
        };
        let casts = (0..1000).filter(|i| first_attack(next_seed(World::new().seed, 600 + 97 * i))).count();
        assert!((160..=240).contains(&casts), "{casts} casts in 1,000");
        // The fault this replaced.
        let mut seed = World::new().seed;
        assert!((0..14).all(|_| { seed = next_seed(seed, 0); !first_attack(seed) }));
    }

    #[test]
    fn the_recorded_health_follows_the_source_formula() {
        // maxHealth 5 and nailDamage 5 reproduce the prefab's HealthManager 10.
        assert_eq!(death_health(5, 5), SHADE_HP);
        assert_eq!(death_health(1, 5), 5, "clamped to at least one hit");
        assert_eq!(death_health(9, 5), 20);
    }
    #[test]
    fn a_second_death_overwrites_the_pool_and_the_place() {
        let mut w = World::new();
        assert!(!w.soul_limited());
        w.record_death(3, [ONE, 2 * ONE], 10, 41);
        assert!(w.soul_limited());
        w.record_death(7, [0, 0], 10, 0);
        assert_eq!(w.record().geo_pool, 0, "the earlier pool is forfeit");
        assert_eq!(w.record().scene, 7);
    }
    #[test]
    fn death_start_requests_one_average_shake_even_without_a_geo_pool() {
        for geo in [0, 70] {
            let mut world = World::new();
            world.record_death(62, [0, 0], 10, geo);
            world.enter_scene(62, Spells::default(), |_| false);
            let nail = [[-ONE, 0], [ONE, 0], [0, ONE]];
            let before = SHAKE_REQUESTS.get();
            assert!(world.strike(&nail, 10));
            assert!(!world.strike(&nail, 10));
            for t in 0..=hk_sim::shade::DEATH_START_TICKS + hk_sim::shade::DEATH_TICKS {
                let e = world.tick([0; 2], [0; 4], 0, |_| unreachable!());
                assert_eq!(e.returned_geo, if t == 0 { geo } else { 0 });
                assert_eq!(SHAKE_REQUESTS.get(), before + 1, "Death Start + {t}, Geo {geo}");
            }
        }
    }
    #[test]
    fn a_fight_is_heard_and_sheds_motes_in_the_order_its_states_play() {
        let log = |what: &str| fx::LOG.with_borrow(|l| l.iter().filter(|e| e.0 == what).map(|e| e.1).collect::<Vec<_>>());
        fx::LOG.with_borrow_mut(Vec::clear);
        let mut world = World::new();
        world.record_death(62, [0, 0], 10, 0);
        world.enter_scene(62, Spells { fireball: 1, mp: 2 }, |_| false);
        let (hero, body) = ([4 * ONE, 0], [4 * ONE - ONE / 4, -ONE, 4 * ONE + ONE / 4, ONE]);
        let mut casts = 0;
        for _ in 0..3600 {
            let was = world.live.as_ref().unwrap().control.phase();
            world.tick(hero, body, 0, |_| unreachable!());
            let now = world.live.as_ref().unwrap().control.phase();
            casts += usize::from(was != Phase::ChargeWait && now == Phase::ChargeWait);
        }
        let sounds = log("sound");
        assert_eq!(sounds[0], fx::STARTLE);
        assert_eq!(sounds.iter().filter(|&&s| s == fx::STARTLE).count(), 1);
        assert!(sounds.contains(&fx::SWORD), "the sword sounds at each Slash Antic");
        assert_eq!((sounds.iter().filter(|&&s| s == fx::FIREBALL).count(), casts), (casts, 2), "the cast sounds once a Shadow Ball");
        assert!(log("ball").len() > 60);
        let nail = [[-9 * ONE, -9 * ONE], [9 * ONE, -9 * ONE], [0, 9 * ONE]];
        while !world.strike(&nail, 5) {
            world.tick(hero, body, 0, |_| unreachable!());
        }
        while !world.strike(&nail, 5) {
            world.tick(hero, body, 0, |_| unreachable!());
        }
        assert_eq!((log("struck"), log("dead")), (vec![0], vec![0]));
    }
    #[test]
    fn init_faces_the_knight_once_without_a_phantom_turn_but_lake_forces_left() {
        for (entry_x, lake, expected) in [(ONE, false, 1), (-ONE, false, -1), (0, false, -1), (ONE, true, -1)] {
            let mut w = World::new();
            w.record_death(3, [0; 2], 10, 70);
            w.select_view(3, false, entry_x, Spells::default, |_| lake);
            let live = w.live.as_ref().unwrap();
            assert_eq!(live.facing, expected);
            assert_eq!(live.control.facing(), expected);
            assert_eq!(live.clip, CLIP_IDLE);
            // Crossing the marker while still idle does not rerun Init.
            w.select_view(3, true, -entry_x, Spells::default, |_| lake);
            assert_eq!(w.live.as_ref().unwrap().facing, expected);
            let x = expected * 2 * ONE;
            w.tick([x, 0], hero_box(x, 0), 0, |_| unreachable!());
            assert_eq!(w.live.as_ref().unwrap().clip, CLIP_STARTLE);
            for _ in 0..=hk_sim::shade::STARTLE_TICKS {
                w.tick([x, 0], hero_box(x, 0), 0, |_| unreachable!());
            }
            assert_eq!(w.live.as_ref().unwrap().clip, CLIP_FLY);
            w.tick([-x, 0], hero_box(-x, 0), 0, |_| unreachable!());
            assert_eq!(w.live.as_ref().unwrap().clip, CLIP_TURNTOFLY);
        }
    }

    #[test]
    fn crossing_a_view_preserves_a_wounded_shade_but_reentering_the_scene_respawns_it() {
        let mut w = World::new();
        let arena = 62;
        let at = [5179966, 2241331]; // earned Fungus1_04 marker
        let dx = at[0] + ONE;
        let hit = [[at[0] - ONE, at[1]], [dx, at[1]], [at[0], at[1] + ONE]];
        w.record_death(arena, at, 10, 70);
        w.select_view(arena, false, dx, Spells::default, |_| false);
        assert!(w.strike(&hit, 5));
        let player = [dx, at[1]];
        w.tick(player, hero_box(dx, at[1]), 0, |_| unreachable!());
        let seed = w.seed;
        let before = w.position();
        let age = w.live.as_ref().unwrap().age;
        w.select_view(arena, true, dx, Spells::default, |_| false);
        let live = w.live.as_ref().unwrap();
        assert_eq!(live.hp, 5);
        assert_eq!(live.age, age);
        assert_eq!(w.position(), before);
        assert_eq!(w.seed, seed);
        assert!(!w.strike(&hit, 5), "hit immunity spans a view boundary");
        assert_eq!(w.record().hp, 10, "the stored death still carries full health");
        w.select_view(3, false, dx, Spells::default, |_| false);
        assert!(!w.active_here());
        w.select_view(arena, false, dx, Spells::default, |_| false);
        assert_eq!(w.live.as_ref().unwrap().hp, 10);
        assert_eq!(w.position(), Some(at));
        assert!(w.strike(&hit, 10));
        assert_eq!(w.tick(player, hero_box(dx, at[1]), 0, |_| unreachable!()).returned_geo, 70);
        w.select_view(arena, true, dx, Spells::default, |_| false);
        assert!(w.active_here(), "the corpse still plays after recovery");
        assert_eq!(w.tick(player, hero_box(dx, at[1]), 0, |_| unreachable!()).returned_geo, 0);
        w.record_death(arena, player, 15, 23);
        w.select_view(arena, false, dx, Spells::default, |_| false);
        assert_eq!(w.position(), Some(player));
        assert_eq!(w.live.as_ref().unwrap().hp, 15);
        assert_eq!(w.record().geo_pool, 23);
    }

    #[test]
    fn a_hazard_preserves_the_shot_but_a_new_death_cannot_inherit_it() {
        let mut w = World::new();
        w.record_death(3, [0, 0], 10, 72);
        w.select_view(3, false, ONE, Spells::default, |_| false);
        w.ball = Some(ShadowBall::new([0, 0], 1));
        w.ring = Some(Ring { position: [0, 0], facing: 1, age: 4 });
        // A hazard reload repositions the Knight within the running scene.
        w.select_view(3, true, -ONE, || panic!("hazard reloaded spells"), |_| unreachable!());
        assert!(w.ball.is_some());
        assert_eq!(w.ring.unwrap().age, 4);
        // Actual death can return to a bench in this very scene.
        w.record_death(3, [2 * ONE, 0], 15, 31);
        assert!(!w.active_here(), "a stale shot would block the replacement Shade");
        w.select_view(3, true, ONE, Spells::default, |_| false);
        assert_eq!(w.position(), Some([2 * ONE, 0]));
        assert_eq!(w.live.as_ref().unwrap().hp, 15);
        assert_eq!(w.record().geo_pool, 31);
    }

    #[test]
    fn arena_shade_survives_continue_and_returns_geo_once() {
        let arena = 62; // Fungus1_04
        let at = [26 * ONE, 28 * ONE];
        let mut dead = World::new();
        dead.record_death(arena, at, 10, 41);
        let mut w = World::new();
        w.restore(dead.record());
        assert_eq!(w.art_scene(None, false), Some(arena));
        w.enter_scene(3, Spells::default(), |_| false);
        assert_eq!(w.position(), None);
        assert_eq!(w.art_scene(Some(3), false), Some(arena));
        w.enter_scene(arena, Spells::default(), |_| false);
        assert_eq!(w.position(), Some(at));
        assert!(w.soul_limited());
        assert_eq!(w.art_scene(Some(arena), true), Some(arena));
        let hit = [[at[0] - ONE, at[1]], [at[0] + ONE, at[1]], [at[0], at[1] + ONE]];
        assert!(w.strike(&hit, 10));
        assert!(!w.strike(&hit, 10));
        // strike_shade and tick run in the same update. Death Start credits
        // the pool before even the first frame of the corpse has played.
        let first = w.tick([0; 2], [0; 4], 0, |_| unreachable!());
        assert_eq!(first.returned_geo, 41);
        assert!(!w.soul_limited());
        assert_eq!(w.record(), Record::default());
        let mut resumed = World::new();
        resumed.restore(w.record());
        resumed.enter_scene(arena, Spells::default(), |_| false);
        assert!(!resumed.active_here(), "a save during the animation cannot revive the Shade");

        // Losing ownership of the pool must not evict the corpse's art.
        let duration = hk_sim::shade::DEATH_START_TICKS + hk_sim::shade::DEATH_TICKS;
        for _ in 1..duration {
            assert_eq!(w.art_scene(Some(arena), false), Some(arena));
            assert!(w.frame_index().is_some());
            let event = w.tick([0; 2], [0; 4], 0, |_| unreachable!());
            assert_eq!(event.returned_geo, 0);
        }
        assert_eq!(w.art_scene(Some(arena), false), None);
        w.enter_scene(arena, Spells::default(), |_| false);
        assert_eq!(w.position(), None);
    }
    #[test]
    fn nail_slash_bounces_on_the_body_even_when_damage_is_evaded() {
        use hk_sim::hero_attack::{Class, Source};
        let mut w = World::new();
        w.record_death(62, [0; 2], 10, 70);
        w.enter_scene(62, Spells::default(), |_| false);
        let mut hit = hk_sim::HeroHit::polygon(
            Source::Nail, Class::Slash, &[[-ONE, 0], [ONE, 0], [0, ONE]], [0; 2], 1,
        );
        hit.kind = 3;
        hit.damage = 5;
        let mut player = Player::spawn(0, ONE);
        let mut response = hk_sim::NailResponse::new();
        let p = hk_sim::NailResponseParams {
            recoil_ticks: 6, recoil_speed: ONE, bounce_ticks: 8,
            high_bounce_ticks: 10, bounce_speed: ONE, down_speed: -ONE,
        };
        assert!(!w.parry(&hit, &player, ONE), "no Slash is active");
        w.answer_nail(&hit, false, p, &mut response, &mut player);
        assert_eq!(response.bounce_left, p.bounce_ticks);
        assert!(w.strike_by(&hit, ONE));
        assert!(!w.strike_by(&hit, ONE));
        hit.kind = 0;
        w.answer_nail(&hit, false, p, &mut response, &mut player);
        assert_eq!(response.recoil_direction, -1);
        assert_eq!(response.recoil_left, p.recoil_ticks);
        response = hk_sim::NailResponse::new();
        w.live.as_mut().unwrap().position[0] = 6 * ONE;
        w.answer_nail(&hit, false, p, &mut response, &mut player);
        assert_eq!(response.recoil_left, 0, "a miss does not cause recoil");
        w.answer_nail(&hit, true, p, &mut response, &mut player);
        assert_eq!(response.recoil_left, p.recoil_ticks, "a Slash parry still recoils outside the body");
        w.enter_scene(7, Spells::default(), |_| false);
        response = hk_sim::NailResponse::new();
        w.answer_nail(&hit, false, p, &mut response, &mut player);
        assert_eq!(response.recoil_left, 0);
    }

    #[test]
    fn nonlethal_nails_sweep_in_attack_direction_without_changing_the_saved_spawn() {
        use hk_sim::hero_attack::{Class, Source};
        let unit = 19661; // Q16 nearest 15 * .02
        for (kind, facing, dx, dy) in [(0, 1, unit, 0), (1, -1, -unit, 0), (2, -1, 0, unit), (3, 1, 0, -unit)] {
            let mut w = World::new();
            w.record_death(62, [0; 2], 10, 70);
            w.enter_scene(62, Spells::default(), |_| false);
            let mut hit = hk_sim::HeroHit::polygon(
                Source::Nail, Class::Slash, &[[-ONE, 0], [ONE, 0], [0, ONE]], [0; 2], facing,
            );
            hit.kind = kind;
            assert!(!w.strike_by(&hit, ONE), "zero damage cannot consume the cooldown");
            hit.damage = 5;
            assert!(w.strike_by(&hit, ONE));
            assert!(!w.strike_by(&hit, ONE), "cooldown prevents a second sweep");
            for steps in [0, 1, 2] {
                w.tick([-ONE, 0], [0; 4], 0, |_| unreachable!());
                assert_eq!(w.position(), Some([steps * dx, steps * dy]));
            }
            assert_eq!(w.record().position, [0; 2]);
            assert_eq!(w.record().hp, 10);
            w.enter_scene(62, Spells::default(), |_| false);
            assert_eq!(w.live.as_ref().unwrap().recoil.remaining, 0);
        }
    }

    #[test]
    fn recoil_moves_for_eight_fixed_steps_and_uses_the_attack_multiplier() {
        use hk_sim::hero_attack::Source;
        for (source, magnitude, step) in [
            (Source::Nail, ONE, 19661), (Source::Nail, 2 * ONE, 39322),
            (Source::Fireball, ONE, 29491), (Source::Hatchling, ONE, 0),
        ] {
            let mut sweep = Recoil::default();
            let mut position = [0; 2];
            let hit = hk_sim::HeroHit::spell_box(source, BODY_BOUNDS, 5, 1);
            sweep.start(&hit, BODY_BOUNDS, magnitude);
            for _ in 0..12 {
                sweep.tick(&mut position, 0, &|_| unreachable!());
            }
            assert_eq!(sweep.remaining, 0);
            assert_eq!(position, [8 * step, 0]);
        }
    }

    #[test]
    fn recoil_clips_to_the_first_ray_hit_and_stops_even_if_the_wall_disappears() {
        let [l, b, r, t] = BODY_BOUNDS;
        let centre = b + (t - b) / 2;
        let gap = ONE / 8;
        for (direction, edge, expect) in [
            (0, [r + gap, b, r + gap, b + 1], [gap, 0]), // lower corner only
            (0, [r + gap + 10, centre + 10, r + gap - 10, centre - 10], [gap, 0]),
            (2, [l - gap, t, l - gap, t - 1], [-gap, 0]), // upper corner only
            (1, [-1, t + gap, 1, t + gap], [0, gap]),
            (3, [r, b - gap, l, b - gap], [0, -gap]),
            (0, [r - 100, t, r - 100, b], [0, 0]), // in the .1 skin
        ] {
            let mut sweep = Recoil { distance: 19661, direction, remaining: 8, clock: 5 };
            let mut position = [0; 2];
            sweep.tick(&mut position, 3, &|i| match i {
                0 => [r + 2 * gap, b, r + 2 * gap, t],
                1 => [0; 4],
                _ => edge,
            });
            assert_eq!(position, expect);
            sweep.tick(&mut position, 0, &|_| unreachable!());
            assert_eq!(position, expect);
        }
    }

    #[test]
    fn vengeful_spirit_wounds_and_kills_the_shade_once_per_cooldown() {
        let mut w = World::new();
        w.record_death(7, [0, 0], 10, 5);
        w.enter_scene(7, Spells::default(), |_| false);
        // A spell is box shaped (no polygon), so only `HeroHit::hits` can test it.
        let ball = hk_sim::HeroHit::spell_box(hk_sim::hero_attack::Source::Fireball, [-ONE, -ONE, ONE, ONE], 15, 1);
        assert!(ball.points().is_empty());
        assert!(!w.strike(ball.points(), ball.damage), "the polygon test alone misses a box");
        let far = hk_sim::HeroHit::spell_box(hk_sim::hero_attack::Source::Fireball, [20 * ONE, 0, 22 * ONE, ONE], 15, 1);
        assert!(!w.strike_by(&far, ONE));
        assert!(w.strike_by(&ball, ONE));
        assert!(!w.strike_by(&ball, ONE), "the hit cooldown holds the same ball off");
        assert_eq!(w.tick([0; 2], [0; 4], 0, |_| unreachable!()).returned_geo, 5);
    }
    #[test]
    fn empty_pool_releases_the_limiter_before_leaving_the_scene() {
        let mut w = World::new();
        w.record_death(7, [0, 0], 10, 0);
        w.enter_scene(7, Spells::default(), |_| false);
        let hit = [[-ONE, 0], [ONE, 0], [0, ONE]];
        assert!(w.strike(&hit, 10));
        assert_eq!(w.tick([0; 2], [0; 4], 0, |_| unreachable!()).returned_geo, 0);
        assert!(!w.soul_limited());
        w.enter_scene(3, Spells::default(), |_| false);
        w.enter_scene(7, Spells::default(), |_| false);
        assert!(!w.active_here());
    }
    #[test]
    fn live_arena_requires_a_real_shade_and_an_assigned_loan() {
        assert!(defer_arena_art(false, || panic!("no speculative preload")));
        assert!(defer_arena_art(true, || None));
        for slot in 0..=u8::MAX {
            assert_eq!(defer_arena_art(true, || Some(slot)), slot >= 192);
        }
    }
    #[test]
    fn recovery_keeps_art_through_the_last_projectile_or_ring_frame() {
        let mut w = World::new();
        assert_eq!(w.art_scene(Some(3), false), None);
        assert_eq!(w.art_scene(Some(3), true), Some(3));
        w.record_death(7, [0, 0], 10, 41);
        assert_eq!(w.art_scene(None, false), Some(7));
        assert_eq!(w.art_scene(Some(3), true), Some(7));
        w.record = Record::default();
        for ball in [false, true] {
            w.ring = Some(Ring { position: [0, 0], facing: 1, age: 0 });
            let duration = if ball {
                w.ball = Some(ShadowBall::new([0, 0], 1));
                hk_sim::shade::BALL_TICKS + hk_sim::shade::BALL_END_TICKS
            } else {
                hk_sim::shade::RING_TICKS
            };
            for _ in 0..duration {
                assert!(!w.soul_limited());
                assert_eq!(w.art_scene(Some(7), false), Some(7));
                w.tick([0, 0], [0; 4], 0, |_| [0; 4]);
            }
            assert_eq!(w.art_scene(Some(7), false), None);
        }
        w.ball = Some(ShadowBall::new([0, 0], 1));
        w.ring = Some(Ring { position: [0, 0], facing: 1, age: 0 });
        w.restore(Record::default());
        assert!(!w.active_here());
        assert_eq!(w.art_scene(Some(7), false), None);
    }
    #[test]
    fn the_shade_only_spawns_in_the_scene_that_recorded_it() {
        let mut w = World::new();
        w.record_death(3, [ONE, 2 * ONE], 10, 41);
        w.enter_scene(4, Spells::default(), |_| false);
        assert!(!w.present_here());
        assert!(!w.art_ready(), "an absent Shade needs no art");
        w.enter_scene(3, Spells::default(), |_| false);
        assert!(w.present_here());
        assert!(w.art_ready());
        w.live = None;
        w.ring = Some(Ring { position: [0, 0], facing: 1, age: 0 });
        assert!(w.art_ready(), "a ring alone needs art");
    }
    #[test]
    fn every_clip_index_resolves_to_a_cooked_frame() {
        for clip in SHADE_CLIPS {
            assert!(clip.count > 0 && clip.start + clip.count <= SHADE_FRAMES.len());
        }
        for index in 0..SHADE_FRAMES.len() {
            let (code, len, w, h) = coded(index).expect("frame code");
            assert_eq!(len, (w as usize + 3) / 4 * 2 * h as usize);
            assert!(len <= 2048, "a frame must fit one animation slot");
            let mut words = 0;
            crate::unpack::decode_words(code, len, |_| words += 1);
            assert_eq!(words, len.div_ceil(4), "the code holds the whole frame");
            let bytes = upload_frame(index, |_, _, _, _, n| n as u32).unwrap();
            assert!((1..=2048).contains(&bytes));
            if !(39..=40).contains(&index) {
                assert_eq!(bytes as usize, len);
            }
        }
        assert!(upload_frame(SHADE_FRAMES.len(), |_, _, _, _, _| panic!()).is_none());
    }
    mod hero {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/params.rs"));
    }

    fn hero_box(x: i32, y: i32) -> [i32; 4] {
        let p = hero::PARAMS;
        [x - p.half_width, y + p.bottom, x + p.half_width, y + p.top]
    }

    fn lunging(side: i32) -> World {
        let mut w = World::new();
        w.record_death(3, [0, 0], 10, 41);
        w.enter_scene(3, Spells::default(), |_| false);
        let x = side * 2 * ONE;
        for _ in 0..900 {
            w.tick([x, 0], hero_box(x, 0), 0, |_| unreachable!());
            let live = w.live.as_ref().unwrap();
            if live.control.slashing() {
                assert_eq!(live.facing, side);
                return w;
            }
        }
        panic!("no Slash");
    }

    #[test]
    fn visible_slash_and_body_share_one_animation_slot_in_lockstep() {
        for side in [-1, 1] {
            let mut w = lunging(side);
            for tick in 0..7 {
                let mut keys = [0; 1];
                let mut len = 0;
                w.append_needed(&mut keys, &mut len);
                assert_eq!(len, 1);
                let key = usize::from(keys[0] - KEY_BASE);
                let live = w.live.as_ref().unwrap();
                assert_eq!(live.control.slashing(), tick < 5);
                assert_eq!(live.facing, side);
                let parts = layers(key).collect::<Vec<_>>();
                assert_eq!(parts.last(), Some(&(key, 0)));
                assert_eq!(parts.len(), if tick < 6 { 2 } else { 1 }, "tick {tick}");
                let mut uploads = Vec::new();
                let bytes = upload_frame(key, |row, width, height, src, size| {
                    let mut words = 0;
                    crate::unpack::decode_words(src, size, |word| words += u32::from(word != 0));
                    assert!(words > 0);
                    uploads.push((row, width, height));
                    size as u32
                }).unwrap();
                assert_eq!(uploads.len(), parts.len());
                if tick < 6 {
                    let phase = usize::from(tick >= 3);
                    assert_eq!(key, 39 + phase);
                    assert_eq!(parts[0], (70 + phase, SHADE_FRAMES[key].height));
                    let (child, row) = parts[0];
                    assert_eq!(SHADE_FRAMES[child].clut, 1);
                    assert_eq!(SHADE_FRAMES[key].clut, 0);
                    assert_eq!(uploads[0], [(25, 56, 17), (27, 53, 11)][phase]);
                    assert_eq!(bytes, [926, 794][phase]);
                    let bounds = layer_bounds(child, row);
                    assert_eq!(bounds, [
                        [-216472, -66303, 95652, 6401],
                        [-187861, -39679, 104755, 7425],
                    ][phase]);
                } else {
                    assert_eq!(live.clip, CLIP_SLASH_CD);
                }
                let x = side * 2 * ONE;
                w.tick([x, 0], hero_box(x, 0), 0, |_| unreachable!());
            }
        }
    }

    #[test]
    fn shade_slash_excludes_the_empty_corners_above_and_below_the_tip() {
        for side in [-1, 1] {
            for (dy, expected) in [(-13, false), (18, false), (-8, true), (0, true)] {
                let mut w = lunging(side);
                let [x, y] = w.position().unwrap();
                let at = [x + side * 3 * ONE, y + dy * ONE / 16];
                let body = hero_box(at[0], at[1]);
                let events = w.tick(at, body, 0, |_| unreachable!());
                let at = w.position().unwrap();
                assert!(w.live.as_ref().unwrap().control.slashing());
                assert!(!World::overlap(World::body(at), body));
                assert!(World::overlap(World::slash_box(at, side), body));
                assert_eq!(events.touched.is_some(), expected, "side={side}, dy={dy}/16");
            }
        }
    }

    #[test]
    fn shade_parry_needs_clash_tink_to_reach_the_blade() {
        for side in [-1, 1] {
            // Eighth-unit offsets from the Slash origin. At +1.5 only
            // the underslung Tink reaches, even outside the nail's box.
            for (kind, dx, dy, expected) in [
                (0, 51, -5, false), (1, 51, -2, false),
                (0, 19, 12, true), (1, 18, 12, true),
                (2, 37, -7, false), (2, 37, -4, true),
                (3, 36, -1, false), (3, 36, 2, true),
            ] {
                let mut w = lunging(side);
                let [x, y] = w.position().unwrap();
                let mut player = Player::spawn(x + side * dx * ONE / 8, y + dy * ONE / 8);
                player.facing = -side;
                let mut nail = hk_sim::Nail::default();
                nail.active = true;
                nail.age = hero::ATTACK_PARAMS.hit_start;
                nail.kind = kind;
                let hit = hk_sim::HeroHit::nail(&nail, hero::ATTACK_PARAMS, hero::NAIL_POLYGONS, &player, 5).unwrap();
                assert_eq!(w.parry(&hit, &player, ONE), expected, "side={side}, kind={kind}, dx={dx}, dy={dy}");
                assert!(!w.parry(&hit, &player, ONE));
            }
        }
    }

    #[test]
    fn a_lunge_keeps_the_body_dangerous_above_the_slash() {
        for side in [-1, 1] {
            let mut w = World::new();
            w.record_death(3, [0, 0], 10, 41);
            w.enter_scene(3, Spells::default(), |_| false);
            let x = side * 2 * ONE;
            for _ in 0..900 {
                w.tick([x, 0], [x - ONE / 4, -ONE / 2, x + ONE / 4, ONE / 2], 0, |_| unreachable!());
                if w.live.as_ref().unwrap().control.slashing() {
                    break;
                }
            }
            let live = w.live.as_ref().unwrap();
            assert!(live.control.slashing());
            let [x, y] = live.position;
            let facing = live.facing;
            let above = [x - ONE / 4, y + ONE / 10, x + ONE / 4, y + 2 * ONE];
            assert!(World::overlap(World::body([x, y]), above));
            assert!(!World::overlap(World::slash_box([x, y], facing), above));
            let hit = w.tick([x, y + ONE], above, 0, |_| unreachable!());
            assert!(w.live.as_ref().unwrap().control.slashing());
            assert_eq!(hit.touched, Some(x), "the body still hurts during Slash");

            let [x, y] = w.position().unwrap();
            let ahead = x + facing * 2 * ONE;
            let reach = [ahead - ONE / 4, y - ONE, ahead + ONE / 4, y + ONE];
            assert!(!World::overlap(World::body([x, y]), reach));
            let hit = w.tick([ahead, y], reach, 0, |_| unreachable!());
            assert_eq!(hit.touched, Some(x), "the Slash child also hurts");
            assert_eq!(w.record().geo_pool, 41);
        }
    }
    #[test]
    fn the_nail_parries_the_live_slash_once_a_slash() {
        let mut w = World::new();
        w.record_death(3, [0, 0], 10, 0);
        w.enter_scene(3, Spells::default(), |_| false);
        // The hero two units to the left and level: Fly, Position, Slash Antic, Slash.
        let hero = [-2 * ONE, 0];
        let body = [hero[0] - ONE / 4, hero[1] - ONE / 2, hero[0] + ONE / 4, hero[1] + ONE / 2];
        let mut player = Player::spawn(hero[0], hero[1]);
        player.facing = 1;
        let mut nail = hk_sim::Nail::default();
        nail.active = true;
        nail.age = hero::ATTACK_PARAMS.hit_start;
        let slash = hk_sim::HeroHit::nail(&nail, hero::ATTACK_PARAMS, hero::NAIL_POLYGONS, &player, 5).unwrap();
        let mut parries = 0;
        let mut slashing = 0;
        for _ in 0..900 {
            w.tick(hero, body, 0, |_| [0; 4]);
            let live = w.live.as_ref().unwrap();
            if live.control.slashing() {
                slashing += 1;
            }
            if w.parry(&slash, &player, ONE) {
                assert!(w.live.as_ref().unwrap().control.slashing());
                parries += 1;
            }
            if w.live.as_ref().unwrap().control.phase() == hk_sim::shade::Phase::SlashCd {
                break;
            }
        }
        assert_eq!(slashing, 5, "the Slash lasts .083 seconds");
        assert_eq!(parries, 1, "one parry a Slash");
    }
    #[test]
    fn a_shade_with_vengeful_spirit_shoots_a_ball_that_hurts_from_its_side_and_outlives_it() {
        let mut w = World::new();
        w.record_death(3, [0, 0], 10, 0);
        w.enter_scene(3, Spells { fireball: 1, mp: 1 }, |_| false);
        let mut cast = false;
        for tick in 0..30_000 {
            // The hero six units to the right of the spawn until the Shade is startled (the
            // alert circle is 7.27), then ten: Fireball Pos backs off toward twelve.
            let hero = [if tick < 60 { 6 } else { 10 } * ONE, 0];
            let body = [hero[0] - ONE / 4, hero[1] - ONE / 2, hero[0] + ONE / 4, hero[1] + ONE / 2];
            w.tick(hero, body, 0, |_| [0; 4]);
            if w.ball.is_some() {
                cast = true;
                break;
            }
        }
        assert!(cast, "a Shade with a cast and Vengeful Spirit casts");
        // Shot toward the side the Shade faces, which is the hero's (FaceObject every frame).
        let ball = w.ball.unwrap();
        w.select_view(3, true, 0, || panic!("crossing cannot replenish SP"), |_| unreachable!());
        assert_eq!(w.ball.unwrap().position(), ball.position());
        assert_eq!(w.live.as_ref().unwrap().control.spells().mp, 0);
        let shade_x = w.live.as_ref().unwrap().position[0];
        assert_eq!(ball.facing, if 10 * ONE > shade_x { 1 } else { -1 });
        // The ball is the Shade's own object: the Shade's death does not take it.
        w.live = None;
        w.ring = None;
        assert!(w.art_ready(), "a ball alone needs art");
        let at = ball.position();
        let near = at[0] + 3 * ONE * ball.facing;
        let body = [near - ONE / 4, at[1] - ONE / 2, near + ONE / 4, at[1] + ONE / 2];
        let mut from = None;
        for _ in 0..30 {
            if let Some(x) = w.tick([near, at[1]], body, 0, |_| [0; 4]).touched {
                from = Some(x);
                break;
            }
        }
        let from = from.expect("the Shadow Ball reaches the hero");
        assert_eq!((near - from).signum(), ball.facing, "it hurts from the side it came from");
        assert!(w.active_here() && !w.present_here());
        let mut needed = [0u16; 24];
        let mut len = 0;
        w.append_needed(&mut needed, &mut len);
        assert!(len >= 1, "the ball's pieces are asked for");
    }
    #[test]
    fn every_effect_frame_is_cut_into_slot_sized_pieces() {
        for clip in EFFECT_CLIPS {
            for n in 0..clip.count {
                let (first, count) = EFFECT_PIECES[clip.start + n];
                assert!(count >= 1);
                for k in 0..count {
                    let frame = SHADE_FRAMES[first as usize + k as usize];
                    assert!(frame.width <= 64 && frame.height <= 64);
                }
            }
        }
    }
}
