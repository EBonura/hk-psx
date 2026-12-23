//! Effects of objects the Breakable cook does not read, cooked as emitters of owners from
//! `FX_OWNER` up and raised by the guest (game/src/fx.rs) where they happen.
//!
//! Two kinds. A particle prefab or a particle system of the scene (the Great Door's dust, a grub
//! jar's glass) goes through the same reader as every Breakable's debris. A rigid sprite object
//! that the original flings (`Particle Rock Small`, `Spatter Blue`, `Blue Glob`, the cocoon's cap)
//! is a burst here: one style whose particles collide with the terrain like the rigid bodies do,
//! cut from the object's own sprites. Both are optional in the scene's art budget (owners at or
//! above `STALACTITE_OWNER`), so a scene that has no room for them goes without and never
//! loses a style of its own.
//!
//! Source ids (installed Windows build, `file:path id`):
//! - Great Door (level6, FSM `Great Door`, state `Hit` and `Break 1`): `Door_dust`
//!   sharedassets6:486, `Dust Hit Med` sharedassets6:500, `Rubble Fall Short` sharedassets6:465,
//!   `Particle Rock Small` resources.assets:4328, `Particle Rock Small Transient` :5223.
//! - Health Cocoon (`HealthCocoon.flingPrefabs`): `Spatter Blue` resources.assets:5399 x50
//!   (speed 5..20, angle 100..440, origin +-1), `Blue Glob` sharedassets6:495 x8..10 (speed 2..8,
//!   origin +-1.5), the `Cocoon Cap` rigid body knocked with `capHitForce` 10.
//! - Grub jar (`Grub Bottle`): its `Pt Glass L` and `Pt Glass S` particle systems.

use super::*;
use crate::cook::{native_sprite, tk_sprite};

pub const FX_OWNER: i64 = 0xD000;
/// World units a light cell is cut for: 32 texels, the most a cell holds.
pub const DISC_CELL: f64 = 2.2;
/// `Dust Hit Med`, where the nail met an object (anchor: the hit).
pub const FX_HIT_DUST: i64 = FX_OWNER | 0x01;
/// The Great Door's `Door_dust` (cooked in place) and its `Rubble Fall Short`.
pub const FX_DOOR_DUST: i64 = FX_OWNER | 0x10;
pub const FX_DOOR_RUBBLE: i64 = FX_OWNER | 0x11;
/// The door's `Particle Rock Small Transient` spray (anchor: the door).
pub const FX_DOOR_CHIPS: i64 = FX_OWNER | 0x12;
/// `Particle Rock Small` at the nail (anchor: the hit).
pub const FX_HIT_CHIPS: i64 = FX_OWNER | 0x13;
/// The nail's impact (`Strike Nail R`): a flash and spark streaks (anchor: the hit).
pub const FX_HIT_FLASH: i64 = FX_OWNER | 0x14;
/// Break 1 rocks and Break 2's two individual door pieces. Keep the former pulse id retired.
pub const FX_DOOR_FAST: i64 = FX_OWNER | 0x16;
pub const FX_DOOR_PIECES: i64 = FX_OWNER | 0x17;
/// The cocoon's spatters and globs (anchor: the cocoon), and its cap flown either way.
pub const FX_COCOON: i64 = FX_OWNER | 0x20;
pub const FX_COCOON_CAP_RIGHT: i64 = FX_OWNER | 0x21;
pub const FX_COCOON_CAP_LEFT: i64 = FX_OWNER | 0x22;
/// A struck Health Scuttler's blood (`SpawnBlood`, colour (0.145, 0.656, 0.860)).
pub const FX_SCUTTLER_BLOOD: i64 = FX_OWNER | 0x23;
/// The hot spring's splashes (`Spa Region`, Enter and Leave; anchor: the Knight on the water line).
pub const FX_SPRING_IN: i64 = FX_OWNER | 0x67;
pub const FX_SPRING_OUT: i64 = FX_OWNER | 0x68;
/// Platforms that shed dust when the Knight lands on them (`collect_platforms`): one owner each, from this one on.
/// The rest of the spring: the ripple under him, the motes and steam about him, a healed mask's burst, a dive's splash.
pub const FX_SPRING_RIPPLE: i64 = FX_OWNER | 0x64;
pub const FX_SPRING_GLOW: i64 = FX_OWNER | 0x65;
pub const FX_SPRING_HEAL: i64 = FX_OWNER | 0x6B;
pub const FX_SPRING_BIG: i64 = FX_OWNER | 0x6C;
pub const FX_PLATFORM: i64 = FX_OWNER | 0x80;
/// HealthCocoon.slashEffects, never raised for a spell opening.
pub const FX_COCOON_SLASH: i64 = FX_OWNER | 0x24;
/// A grub jar's `Pt Glass L` and `Pt Glass S` (anchor: the jar).
pub const FX_JAR_GLASS: i64 = FX_OWNER | 0x30;
/// The False Knight's landing and slam dust, and the mist along his arena's floor.
pub const FX_FK_DUST: i64 = FX_OWNER | 0x40;
pub const FX_FK_BARREL: i64 = FX_OWNER | 0x5a;
pub const FX_SPIKE_BALL: i64 = FX_OWNER | 0x5b;
pub const FX_SPIKE_STRIKE: i64 = FX_OWNER | 0x5c;
pub const FX_SPIKE_BITS: i64 = FX_OWNER | 0x5d;
pub const FX_SPIKE_TRAIL: i64 = FX_OWNER | 0x5e;
pub const FX_SPIKE_MUZZLE: i64 = FX_OWNER | 0x5f;
pub const FX_GULKA_STEAM: i64 = FX_OWNER | 0x62;
pub const FX_GULKA_POP: i64 = FX_OWNER | 0x63;
pub const FX_GULKA_SPLASH: i64 = FX_OWNER | 0x66;
pub const FX_BUBBLES: i64 = acid::BUBBLES as i64;
pub const FX_SPORES: i64 = acid::SPORES as i64;
pub const FX_VAPOUR: i64 = acid::VAPOUR as i64;
pub const FX_VAPOUR_TAIL: i64 = acid::VAPOUR_TAIL as i64;
pub const FX_ORB_GET: i64 = FX_OWNER | 0x5b;
pub const FX_FK_MIST: i64 = FX_OWNER | 0x41;
/// The orange sparks of his first landing.
pub const FX_FK_FIRE: i64 = FX_OWNER | 0x42;
/// Every boss's death, cooked per scene (see `BossLook`): the bleeding through the long death state and the
/// burst when the body opens.
pub const FX_BOSS_BLEED: i64 = FX_OWNER | 0x43;
pub const FX_BOSS_BURST: i64 = FX_OWNER | 0x44;
pub const FX_BOSS_HIT: i64 = FX_OWNER | 0x45;
/// Hornet (Fungus1_04, `collect_hornet`): `EnemyHitEffectsUninfected`'s ghost streaks flung along a hit to the right,
/// up, left and down (anchor: her), her `Stun Effect`, her `Dust HardLand`, her corpse's `Grass` and `Grass Escape`,
/// and the corpse's `Blow` flings of `Slash Effect Ghost1` and `Ghost2`.
pub const FX_HORNET_GHOST_RIGHT: i64 = FX_OWNER | 0x46;
pub const FX_HORNET_GHOST_UP: i64 = FX_OWNER | 0x47;
pub const FX_HORNET_GHOST_LEFT: i64 = FX_OWNER | 0x48;
pub const FX_HORNET_GHOST_DOWN: i64 = FX_OWNER | 0x49;
pub const FX_HORNET_STUN: i64 = FX_OWNER | 0x4a;
pub const FX_HORNET_DUST: i64 = FX_OWNER | 0x4b;
pub const FX_HORNET_GRASS: i64 = FX_OWNER | 0x4c;
pub const FX_HORNET_ESCAPE: i64 = FX_OWNER | 0x4d;
pub const FX_HORNET_GHOSTS_1: i64 = FX_OWNER | 0x4e;
pub const FX_HORNET_GHOSTS_2: i64 = FX_OWNER | 0x4f;
/// King's Pass's opening fall: the crows of `Initial Fall Impact`'s `Flock` (cooked in place).
pub const FX_OPENING_FLOCK: i64 = FX_OWNER | 0x50;
const FX_GP1_GRASS: i64 = FX_OWNER | 0x51;
const FX_CROSSING_GRASS: i64 = FX_OWNER | 0x52;
const FX_CROSSING_DUST: i64 = FX_OWNER | 0x53;
/// The Jiji Door's dust (`Tween Antic`'s four `Whole Dust`, `Slam End`'s `Slam Dust` and `Plat Stream Dust`).
const FX_JIJI_DOOR_ANTIC: i64 = FX_OWNER | 0x54;
const FX_JIJI_DOOR_SLAM: i64 = FX_OWNER | 0x55;
/// Jiji's room: `Approach`'s `Pt Land`, the summoning's `Pt Floor` and `Pt Trail`, and `Spawn`'s `Particle Wave`.
const FX_JIJI_LAND: i64 = FX_OWNER | 0x56;
const FX_JIJI_FLOOR: i64 = FX_OWNER | 0x57;
const FX_JIJI_TRAIL: i64 = FX_OWNER | 0x58;
const FX_JIJI_WAVE: i64 = FX_OWNER | 0x59;
/// Crossroads_10, the False Knight's arena (host/quality.py `scene_id`).
pub const FK_SCENE_ID: i64 = 11;

/// Where the cocoon's bursts leave it, from the cocoon's origin: the `Splat Sprite`'s place, and
/// the `Cocoon Cap`'s local position (Tutorial_01, level6).
const COCOON_BODY: [f64; 3] = [0.388, 0.668, 0.0];
/// Whether the cocoon's flung cap is cooked (see `collect_cocoon`).
const COCOON_CAP_ART: bool = true;
const COCOON_CAP: [f64; 3] = [0.28, 2.31, 0.01];

/// Smoke emitters cooked with half their authored puffs (see `prefab_owner`).
const THIN_SMOKE: [i64; 2] = [FX_DOOR_DUST, FX_HIT_DUST];

/// What a scene carries, found while the first pass has it open.
#[derive(Clone, Copy, Default)]
pub struct Kinds {
    pub door: bool,
    pub cocoon: bool,
    pub jar: bool,
    /// A Geo Rock stands here: its hits raise dust and chips like the door's.
    pub rocks: bool,
    /// A Breakable stands here: its hits raise dust.
    pub breakables: bool,
    /// The False Knight's arena: his landings and slams raise dust and mist.
    pub boss: bool,
    /// A Mossman_Shaker stands here: its gas attack and its death burst raise the scene's boss emitters (`SHAKER_LOOK`).
    pub shaker: bool,
    /// The Vengefly King (`Giant Buzzer`) hangs here: its corpse's `Steam` and `Blow` raise them (`collect_vengefly_king`).
    pub vengefly_king: bool,
    /// The Massive Moss Charger is here: its corpse's do too (`collect_boss_corpse`).
    pub mega_moss_charger: bool,
    /// King's Pass's `Initial Fall Impact` is here: its `Flock` (`collect_opening`).
    pub opening: bool,
    /// Greenpath's Hornet (`Hornet Boss 1`) is here (`collect_hornet`).
    pub hornet: bool,
    pub mender: bool,
    pub spell_pickup: bool,
    pub gp1: bool,
    pub crossing: bool,
    /// The Jiji Door, and Jiji himself.
    pub jiji_door: bool,
    pub jiji: bool,
    /// The hot spring's `Spa Region` (`collect_hot_spring`).
    pub spring: bool,
    /// Platforms that shed dust (`collect_platforms`).
    pub platforms: bool,
}
impl Kinds {
    pub fn any(self) -> bool {
        self.door
            || self.cocoon
            || self.jar
            || self.rocks
            || self.breakables
            || self.boss
            || self.shaker
            || self.vengefly_king
            || self.mega_moss_charger
            || self.opening
            || self.hornet
            || self.mender
            || self.spell_pickup
            || self.gp1
            || self.crossing
            || self.jiji_door
            || self.jiji
    }
}

pub fn detect(sc: &Scene) -> Kinds {
    let mut k = Kinds::default();
    for o in &sc.objects {
        match o.typename.as_str() {
            "HealthCocoon" => k.cocoon = true,
            "Breakable" => k.breakables = true,
            "DustyPlatform" | "LiftPlatform" => k.platforms = true,
            "GameObject" => match o.tree.get("m_Name").and_then(Value::str).as_deref() {
                Some("Hallownest_Main_Gate") => k.door = true,
                Some(name) if name.starts_with("Mossman_Shaker") => k.shaker = true,
                Some("Giant Buzzer") => k.vengefly_king = true,
                Some("Mega Moss Charger") => k.mega_moss_charger = true,
                Some("Initial Fall Impact") => k.opening = true,
                Some("Hornet Boss 1") => k.hornet = true,
                Some("Mender Bug") => k.mender = true,
                Some("Knight Get Fireball") => k.spell_pickup = true,
                Some("Hornet Encounter GP1") => k.gp1 = true,
                Some("Hornet_Fast_Encounter") => k.crossing = true,
                Some("Jiji Door") => k.jiji_door = true,
                Some("Jiji NPC") => k.jiji = true,
                Some("Spa Region") => k.spring = true,
                Some("Grub Bottle") => k.jar = true,
                Some(name) if name.starts_with("Geo Rock") => k.rocks = true,
                _ => {}
            },
            _ => {}
        }
    }
    k
}

// ---------------------------------------------------------------- bursts

/// One flung sprite object as a particle burst.
struct Burst {
    count: i64,
    life: [i64; 2],
    /// Metres (world units) per second.
    speed: [f64; 2],
    /// Launch angles in degrees, counter-clockwise from +X; a range is a circle sector.
    angle: [f64; 2],
    /// Half extents of the box the pieces start in (zero: all at the anchor).
    spread: [f64; 2],
    gravity_scale: f64,
    bounce: f64,
    /// Fraction of its life a collision costs; a splash replaces it.
    life_loss: f64,
    /// Degrees per second of spin, plus or minus.
    spin: f64,
    /// Multiples of the cell's world side.
    size: [f64; 2],
    /// Share of the drawn size the terrain contact uses.
    radius: f64,
    /// (cell, ticks, quarter-scale): a piece that lands turns into this cell for this long.
    splash: Option<(u8, u8, u8)>,
    /// Full size until this fraction of the life, then shrinking away.
    fade_from: f64,
    /// Drawn this many times the size the art is cut for (the cell keeps its texels).
    zoom: f64,
}

/// Sprites stacked as the cells of one sheet (cell 0 at the bottom, where the cook's cell
/// numbering starts), centred on square canvases. Returns the sheet and the world side of a cell.
fn sheet(frames: &[(hk_pil::Image, [f64; 4])]) -> Result<(hk_pil::Image, f64)> {
    let mut side = 1usize;
    let mut per_px = 0.0f64;
    for (im, b) in frames {
        side = side.max(im.width).max(im.height);
        if per_px == 0.0 && im.width > 0 {
            per_px = (b[2] - b[0]) / im.width as f64;
        }
    }
    if per_px <= 0.0 {
        return err("fx sprite without size");
    }
    let n = frames.len();
    let mut out = hk_pil::Image::new(hk_pil::Mode::Rgba, side, side * n);
    for (k, (im, _)) in frames.iter().enumerate() {
        let top = (n - 1 - k) * side;
        out.paste(
            im,
            ((side - im.width) / 2) as i64,
            (top + (side - im.height) / 2) as i64,
            None,
        );
    }
    Ok((out, side as f64 * per_px))
}

fn curve(fade_from: f64) -> Vec<Sample> {
    (0..33)
        .map(|n| {
            let t = n as f64 / 32.0;
            // Fully opaque, and shrinking away over the last part of its life as a rigid
            // piece's FinishingRigidBody does.
            let s = if t <= fade_from {
                1.0
            } else {
                ((1.0 - t) / (1.0 - fade_from)).clamp(0.0, 1.0)
            };
            Sample {
                size: [py_round(s * 65536.0), py_round(s * 65536.0)],
                alpha: [255, 255],
                spin: [0, 0],
            }
        })
        .collect()
}

fn burst_style(b: &Burst, side: f64, gravity: f64, cells: i64, texture: &str) -> Result<Style> {
    let circle = b.spread == [0.0, 0.0] && b.angle[1] > b.angle[0];
    let (shape, arc, radius, shape_scale, velocity) = if circle {
        (10, b.angle[1] - b.angle[0], 0.0, [1.0, 1.0, 1.0], [[0.0; 2]; 3])
    } else {
        // A box start with a cone of velocities: the speed range is carried by the axes
        // (the guest adds `velocity` to a zero launch).
        let (lo, hi) = (b.angle[0].to_radians(), b.angle[1].to_radians());
        let xs = [b.speed[0] * lo.cos(), b.speed[1] * hi.cos()];
        let ys = [b.speed[0] * lo.sin().min(hi.sin()), b.speed[1] * lo.sin().max(hi.sin())];
        let ordered = |v: [f64; 2]| [v[0].min(v[1]), v[0].max(v[1])];
        (
            5,
            0.0,
            0.0,
            [2.0 * b.spread[0], 2.0 * b.spread[1], 0.0],
            [ordered(xs), ordered(ys), [0.0; 2]],
        )
    };
    let qs = |v: [f64; 2]| -> Result<[i64; 2]> { Ok([q(v[0])?, q(v[1])?]) };
    let mut force = [[0i64; 2]; 3];
    let g = q(gravity * b.gravity_scale)?;
    force[1] = [g, g];
    let spin = q(b.spin)?;
    Ok(Style {
        life: b.life,
        speed: if circle { qs(b.speed)? } else { [0, 0] },
        size: qs([side * b.size[0] / b.zoom, side * b.size[1] / b.zoom])?,
        rotation: [0, q(359.0)?],
        colors: [[128; 3]; 2],
        start_alpha: [255; 2],
        additive: 0,
        count: b.count,
        rate: q(10000.0)?,
        shape,
        radius: q(radius)?,
        arc: q(arc)?,
        shape_scale: [q(shape_scale[0])?, q(shape_scale[1])?, q(shape_scale[2])?],
        force,
        velocity: [qs(velocity[0])?, qs(velocity[1])?, qs(velocity[2])?],
        limit: -1,
        dampen: 0,
        spin_speed: [0, 0],
        spin_range: [0, 0],
        collision: true,
        bounce: q(b.bounce)?,
        collision_dampen: 0,
        life_loss: q(b.life_loss)?,
        kill_speed: 0,
        radius_scale: q(b.radius)?,
        opaque: true,
        stretch: 0,
        art_size: 0,
        late: false,
        // Landing splash (ticks, cell, quarters), and always flying on outside the coverage.
        splash: 0x8000
            | b.splash.map_or(0, |(cell, ticks, quarters)| {
                i64::from(ticks) | i64::from(cell) << 8 | i64::from(quarters) << 12
            }),
        samples: curve(b.fade_from)
            .into_iter()
            .map(|mut s| {
                s.size = s.size.map(|v| py_round(v as f64 * b.zoom));
                s.spin = [spin.min(-spin), spin.max(-spin)];
                s
            })
            .collect(),
        cells,
        texture: texture.to_string(),
    })
}

fn rotation_about_z(degrees: f64) -> [[f64; 3]; 3] {
    let (s, c) = degrees.to_radians().sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

#[allow(clippy::too_many_arguments)]
fn push_burst(
    c: &mut Collected,
    scene_id: i64,
    owner: i64,
    b: &Burst,
    frames: &[(hk_pil::Image, [f64; 4])],
    gravity: f64,
    origin: [f64; 3],
    key: &str,
    what: &str,
) -> Result<()> {
    push_burst_with(c, scene_id, owner, b, frames, gravity, origin, key, what, |_| {})
}

/// `push_burst` with a last change to the style before it is kept.
#[allow(clippy::too_many_arguments)]
fn push_burst_with(
    c: &mut Collected,
    scene_id: i64,
    owner: i64,
    b: &Burst,
    frames: &[(hk_pil::Image, [f64; 4])],
    gravity: f64,
    origin: [f64; 3],
    key: &str,
    what: &str,
    adjust: impl FnOnce(&mut Style),
) -> Result<()> {
    let (image, side) = if key == "blue_glob" { glob_sheet(frames)? } else { sheet(frames)? };
    let texture = format!("fx:{key}");
    let mut style = burst_style(b, side, gravity, frames.len() as i64, &texture)?;
    adjust(&mut style);
    if !c.synthetic.iter().any(|t| t.0 == texture) {
        c.synthetic.push((texture.clone(), Arc::new(image)));
    }
    let mut m = [[0.0; 4]; 4];
    let rot = if b.spread == [0.0, 0.0] && b.angle[1] > b.angle[0] {
        rotation_about_z(b.angle[0])
    } else {
        rotation_about_z(0.0)
    };
    for r in 0..3 {
        for k in 0..3 {
            m[r][k] = rot[r][k];
        }
        m[r][3] = origin[r];
    }
    m[3][3] = 1.0;
    let (placed, basis) = placement(&m)?;
    let style = c.style_index(style);
    c.emitters.push(EmitterRow {
        scene: scene_id,
        owner,
        source: owner * 16 + key.bytes().fold(0i64, |h, b| (h * 31 + b as i64) % 4093),
        style,
        angle_offset: 0,
        origin: placed,
        basis,
    });
    c.records.push(Json::Obj(vec![
        ("owner".into(), Json::Str(format!("fx {owner:#x}"))),
        ("name".into(), Json::Str(what.into())),
        ("part".into(), Json::Str(key.into())),
        ("system".into(), Json::Str("synthetic burst".into())),
        ("texture".into(), Json::Str(texture)),
        ("shader".into(), Json::Str("Sprites/Default".into())),
        ("scaling_mode".into(), Json::Int(0)),
        ("ps_sha256".into(), Json::Str(String::new())),
    ]));
    Ok(())
}

// ---------------------------------------------------------------- light

/// A flash, streak, halo, petal or chunk the cook draws itself: light of the effects' own that the
/// original's prefabs make with sprites and lit particles. They are soft additive styles (the
/// guest's soft path adds the texel at its tint times its opacity, `B + F`), so one grey art cell
/// serves every colour: the style's tint names it.
struct Glow {
    /// Emissions per second. A rate above 60 times count gives a single burst.
    rate: f64,
    /// Art: `disc` (a radial falloff), `bar` (a thin line, bright in the middle), `lens` (a
    /// petal, pointed at both ends) or `chunk` (an angular shard).
    art: &'static str,
    count: i64,
    life: [i64; 2],
    /// A circle sector of launch angles (degrees, counter-clockwise from +X) and speeds in
    /// world units per second; `None` starts in place with `velocity` alone.
    angle: Option<[f64; 2]>,
    speed: [f64; 2],
    velocity: [f64; 2],
    /// Half extents of the box the particles start in.
    spread: [f64; 2],
    /// World units on a side (the width of a stretched one).
    size: [f64; 2],
    /// World units on a side that the art is cut for, when that is less than the size drawn: the
    /// cell keeps its few texels and the quad is stretched (the effects' VRAM is eight kilobytes).
    cell: f64,
    /// The size at the end of the life, as a multiple of the start's.
    grow: f64,
    /// Opacity at the start (0..1), held for `hold` of the life and fading to nothing after.
    alpha: f64,
    hold: f64,
    /// Drawn as it is instead of added as light, under this colour (128 a channel leaves it alone).
    drawn: Option<[i64; 3]>,
    /// The colour a fully lit texel adds, 0..255 a channel.
    tint: [f64; 3],
    /// World units of length on each side per unit of speed (0: a square quad).
    stretch: f64,
    gravity_scale: f64,
    /// Drawn over the Knight and his slash rather than behind him.
    front: bool,
    /// Degrees per second of spin, plus or minus; counter-clockwise for one that is `drawn`.
    spin: f64,
    /// Lands on the terrain and bounces (`bounce`), like the rigid pieces.
    collision: bool,
    bounce: f64,
    /// Fraction of its life a collision costs (1: it dies where it hits).
    life_loss: f64,
    /// A Limit Velocity module: the speed it eases down to (negative: none) and the share of the excess it
    /// loses a tick.
    limit: f64,
    dampen: f64,
    /// The cells are the frames of a clip, shown in turn over the particle's life.
    anim: bool,
    /// Degrees (counter-clockwise) every particle starts turned by; `None` turns each at random.
    rotation: Option<f64>,
}
impl Glow {
    const fn new(art: &'static str) -> Glow {
        Glow {
            art,
            rate: 10000.0,
            count: 1,
            life: [6, 6],
            angle: None,
            speed: [0.0, 0.0],
            velocity: [0.0, 0.0],
            spread: [0.0, 0.0],
            size: [1.0, 1.0],
            cell: 1.0,
            grow: 1.0,
            alpha: 1.0,
            hold: 0.0,
            tint: [255.0, 255.0, 255.0],
            drawn: None,
            stretch: 0.0,
            gravity_scale: 0.0,
            front: false,
            spin: 0.0,
            collision: false,
            bounce: 0.0,
            life_loss: 0.0,
            limit: -1.0,
            dampen: 0.0,
            anim: false,
            rotation: None,
        }
    }
}

/// The colour a style stores for a texel that should add `tint`: the guest's soft draw (game/src/
/// break_effects.rs `SOFT_GAIN_HALVES` 6) multiplies it by 3 at full opacity, and the GPU reads 128
/// as 1.0.
fn soft_colors(tint: [f64; 3]) -> [[i64; 3]; 2] {
    let c = tint.map(|v| (v * 128.0 / 255.0 / 3.0).round().clamp(0.0, 255.0) as i64);
    [c, c]
}

/// A 32 by 32 grey cell of light. RGB is the brightness (the soft draw adds it); the alpha only
/// marks where there is any.
fn glow_image(kind: &str) -> hk_pil::Image {
    let n = 32usize;
    let mut im = hk_pil::Image::new(hk_pil::Mode::Rgba, n, n);
    for y in 0..n {
        for x in 0..n {
            let u = (x as f64 + 0.5) / n as f64 * 2.0 - 1.0;
            let v = (y as f64 + 0.5) / n as f64 * 2.0 - 1.0;
            let k = match kind {
                // A soft disc: bright core, long tail.
                "disc" => (1.0 - (u * u + v * v).sqrt()).max(0.0).powf(1.4),
                // A line along x: bright in the middle, fading to both ends, thin across.
                "bar" => {
                    let along = (1.0 - u.abs()).max(0.0).powf(0.6);
                    let across = (1.0 - v.abs() / 0.2).max(0.0);
                    along * across
                }
                // A petal: widest at a third of its length, pointed ends, lit along its middle.
                "lens" | "leaf" => {
                    let w = 0.55 * (1.0 - u * u).max(0.0) * (1.0 - 0.25 * u);
                    if w <= 0.0 || v.abs() >= w {
                        0.0
                    } else {
                        (0.55 + 0.45 * (1.0 - v.abs() / w)) * (1.0 - 0.35 * u.abs())
                    }
                }
                // A glass shard: a long thin triangle, its two facets lit differently.
                "shard" => {
                    // Points of the triangle: (-0.95, 0.05), (0.9, -0.28), (0.55, 0.32).
                    let inside = |x: f64, y: f64| {
                        let e = |ax: f64, ay: f64, bx: f64, by: f64| (bx - ax) * (y - ay) - (by - ay) * (x - ax);
                        let (d1, d2, d3) = (
                            e(-0.95, 0.05, 0.9, -0.28),
                            e(0.9, -0.28, 0.55, 0.32),
                            e(0.55, 0.32, -0.95, 0.05),
                        );
                        !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
                    };
                    if inside(u, v) {
                        let facet = if v > 0.05 - 0.2 * (u + 0.95) { 1.0 } else { 0.62 };
                        facet * (0.78 + 0.22 * ((u + 1.0) / 2.0))
                    } else {
                        0.0
                    }
                }
                // A jagged piece: a pentagon-ish polygon, shaded by a light from the top left.
                _ => {
                    let a = v.atan2(u);
                    let edge = 0.78 + 0.18 * (a * 3.0 + 0.7).sin() + 0.08 * (a * 5.0).cos();
                    let d = (u * u + v * v).sqrt();
                    if d >= edge {
                        0.0
                    } else {
                        (0.62 + 0.38 * (-(u + v) * 0.7).clamp(-1.0, 1.0)).clamp(0.3, 1.0)
                    }
                }
            };
            let l = (k.clamp(0.0, 1.0) * 255.0).round() as u8;
            let at = (y * n + x) * 4;
            let opaque = if kind == "chunk" || kind == "shard" { k > 0.0 } else { l >= 44 };
            im.data[at..at + 4].copy_from_slice(&[l, l, l, if opaque { 255 } else { 0 }]);
        }
    }
    im
}

fn glow_curve(g: &Glow, scale: f64) -> Vec<Sample> {
    let spin = py_round(g.spin * 65536.0);
    (0..33)
        .map(|n| {
            let t = n as f64 / 32.0;
            let size = scale * (1.0 + (g.grow - 1.0) * t);
            let alpha = if t <= g.hold {
                1.0
            } else {
                ((1.0 - t) / (1.0 - g.hold)).clamp(0.0, 1.0)
            };
            Sample {
                size: [py_round(size * 65536.0); 2],
                alpha: [py_round(alpha * 255.0).clamp(0, 255); 2],
                spin: [spin.min(-spin), spin.max(-spin)],
            }
        })
        .collect()
}

/// One light effect as an emitter of `owner`, started at `origin` (world, from the owner's anchor).
fn push_glow(
    c: &mut Collected,
    scene_id: i64,
    owner: i64,
    g: &Glow,
    gravity: f64,
    origin: [f64; 3],
    what: &str,
) -> Result<()> {
    let key = format!("glow_{}", g.art);
    let frames = [(glow_image(g.art), [-0.5, -0.5, 0.5, 0.5])];
    push_glow_art(c, scene_id, owner, g, &frames, &key, gravity, origin, what)
}

/// The light a sprite throws: its luminance times its alpha as the grey of a cell (the guest's soft
/// draw adds the cell at the style's tint), the alpha only marking where there is any.
fn light_frames(frames: &[(hk_pil::Image, [f64; 4])]) -> Vec<(hk_pil::Image, [f64; 4])> {
    frames
        .iter()
        .map(|(im, b)| {
            let mut out = im.to_rgba();
            for px in out.data.chunks_exact_mut(4) {
                let l = (0.299 * f64::from(px[0]) + 0.587 * f64::from(px[1]) + 0.114 * f64::from(px[2]))
                    * f64::from(px[3])
                    / 255.0;
                let l = l.round().clamp(0.0, 255.0) as u8;
                px.copy_from_slice(&[l, l, l, if l >= 24 { 255 } else { 0 }]);
            }
            (out, *b)
        })
        .collect()
}

/// `push_glow` with the art of a clip or a sprite: `frames` are light cells (`light_frames`) and `size`
/// is in world units whatever the sheet's own size.
#[allow(clippy::too_many_arguments)]
fn push_glow_art(
    c: &mut Collected,
    scene_id: i64,
    owner: i64,
    g: &Glow,
    frames: &[(hk_pil::Image, [f64; 4])],
    key: &str,
    gravity: f64,
    origin: [f64; 3],
    what: &str,
) -> Result<()> {
    let key = key.to_string();
    let texture = format!("fx:{key}");
    let (sheet_image, side) = sheet(frames)?;
    let width_scale = if g.art == "bar" { 0.5 } else { 1.0 };
    let burst = Burst {
        count: g.count,
        life: g.life,
        speed: g.speed,
        angle: g.angle.unwrap_or([0.0, 0.0]),
        spread: g.spread,
        gravity_scale: g.gravity_scale,
        bounce: g.bounce,
        life_loss: g.life_loss,
        spin: g.spin,
        // A bar keeps the rows it lights (see `art_bank`), which are a fifth of the canvas: half the
        // quad's old width puts that band at about a pixel and a half.
        size: [g.size[0] * width_scale / side, g.size[1] * width_scale / side],
        radius: 0.4,
        splash: None,
        fade_from: 1.0,
        zoom: 1.0,
    };
    let mut style = burst_style(&burst, side, gravity, frames.len() as i64, &texture)?;
    style.rate = q(g.rate)?;
    // The art is cut for `cell` world units and the quad drawn larger.
    let scale = 1.0;
    // The cells of the light the cook draws itself are cut at the largest size, 32 texels along: a smooth
    // falloff stretches without showing its texels, and a bar or petal keeps only its lit rows.
    style.art_size = if matches!(g.art, "disc" | "bar" | "leaf") { q(DISC_CELL)? } else if g.stretch > 0.0 { q(g.cell)? } else { q(g.cell.min(g.size[0].max(g.size[1])))? };
    style.collision = g.collision;
    if g.limit >= 0.0 {
        style.limit = q(g.limit)?;
        style.dampen = q(g.dampen)?;
    }
    style.additive = 1 | i64::from(g.front) << 1 | i64::from(g.anim) << 2;
    if let Some(r) = g.rotation {
        style.rotation = [q(r)?; 2];
    }
    style.stretch = q(g.stretch)?;
    style.colors = soft_colors(g.tint);
    if let Some(tint) = g.drawn {
        style.additive &= !1;
        style.colors = [tint; 2];
    }
    // The opacity is the style's start alpha, so the curves are few: full, held for `hold`, then gone.
    style.start_alpha = [py_round(g.alpha * 255.0).clamp(0, 255); 2];
    style.samples = glow_curve(g, scale);
    if g.drawn.is_some() {
        let spin = q(g.spin)?;
        style.samples.iter_mut().for_each(|s| s.spin = [spin; 2]);
    }
    style.opaque = true;
    style.splash = if g.collision { 0x8000 } else { 0 };
    if g.angle.is_none() {
        // A start in place: the style carries its velocity (burst_style's cone is for the rest).
        style.velocity = [
            [q(g.velocity[0])?; 2],
            [q(g.velocity[1])?; 2],
            [0; 2],
        ];
    }
    if !c.synthetic.iter().any(|t| t.0 == texture) {
        c.synthetic.push((texture.clone(), Arc::new(sheet_image)));
    }
    let mut m = [[0.0; 4]; 4];
    let rot = match g.angle {
        Some(a) => rotation_about_z(a[0]),
        None => rotation_about_z(0.0),
    };
    for r in 0..3 {
        for k in 0..3 {
            m[r][k] = rot[r][k];
        }
        m[r][3] = origin[r];
    }
    m[3][3] = 1.0;
    let (placed, basis) = placement(&m)?;
    let style = c.style_index(style);
    c.emitters.push(EmitterRow {
        scene: scene_id,
        owner,
        source: owner * 16 + key.bytes().fold(7i64, |h, b| (h * 31 + b as i64) % 4093) + c.emitters.len() as i64 % 7,
        style,
        angle_offset: 0,
        origin: placed,
        basis,
    });
    c.records.push(Json::Obj(vec![
        ("owner".into(), Json::Str(format!("fx {owner:#x}"))),
        ("name".into(), Json::Str(what.into())),
        ("part".into(), Json::Str(key)),
        ("system".into(), Json::Str("synthetic light".into())),
        ("texture".into(), Json::Str(texture)),
        ("shader".into(), Json::Str("Legacy Shaders/Particles/Additive (Soft)".into())),
        ("scaling_mode".into(), Json::Int(0)),
        ("ps_sha256".into(), Json::Str(String::new())),
    ]));
    Ok(())
}

// ---------------------------------------------------------------- sprites

fn native(source: &Source, file: &str, id: i64) -> Result<(hk_pil::Image, [f64; 4])> {
    let f = source.file(file).map_err(|e| e.to_string())?;
    let o = source.object(&f, id).map_err(|e| e.to_string())?;
    let (im, b) = native_sprite(source, &o)?;
    Ok((im.to_rgba(), b))
}

fn tk2d_named(
    source: &Source,
    file: &str,
    collection: i64,
    names: &[&str],
) -> Result<Vec<(hk_pil::Image, [f64; 4])>> {
    let f = source.file(file).map_err(|e| e.to_string())?;
    let o = source.object(&f, collection).map_err(|e| e.to_string())?;
    let coll = source.read(&o).map_err(|e| e.to_string())?;
    let defs = get(&coll, "spriteDefinitions")?.list().unwrap_or(&[]);
    let mut textures = HashMap::new();
    let mut out = Vec::new();
    for name in names {
        let index = defs
            .iter()
            .position(|d| d.get("name").and_then(Value::str).as_deref() == Some(*name))
            .ok_or(format!("no tk2d sprite {name}"))?;
        let (im, b) = tk_sprite(source, &o.file, &coll, index, &mut textures)?;
        out.push((im.to_rgba(), b));
    }
    Ok(out)
}

fn tk2d_ids(
    source: &Source,
    file: &str,
    collection: i64,
    ids: &[usize],
) -> Result<Vec<(hk_pil::Image, [f64; 4])>> {
    let f = source.file(file).map_err(|e| e.to_string())?;
    let o = source.object(&f, collection).map_err(|e| e.to_string())?;
    let coll = source.read(&o).map_err(|e| e.to_string())?;
    let mut textures = HashMap::new();
    let mut out = Vec::new();
    for &id in ids {
        let (im, b) = tk_sprite(source, &o.file, &coll, id, &mut textures)?;
        out.push((im.to_rgba(), b));
    }
    Ok(out)
}

// ---------------------------------------------------------------- collection

fn prefab_obj(source: &Source, file: &str, id: i64) -> Result<Obj> {
    let f = source.file(file).map_err(|e| e.to_string())?;
    source.object(&f, id).map_err(|e| e.to_string())
}

fn push_found(
    c: &mut Collected,
    scene_id: i64,
    owner: i64,
    found: Vec<Emitter>,
    what: &str,
    shift: [f64; 3],
) -> Result<()> {
    for mut e in found {
        for r in 0..3 {
            e.matrix[r][3] -= shift[r];
        }
        let style = c.style_index(e.style.clone());
        let (origin, basis) = placement(&e.matrix)?;
        c.emitters.push(EmitterRow {
            scene: scene_id,
            owner,
            source: e.system.path_id(),
            style,
            angle_offset: 0,
            origin,
            basis,
        });
        c.texture(&e.texture_id, &e.texture);
        c.records.push(Json::Obj(vec![
            ("owner".into(), Json::Str(format!("fx {owner:#x}"))),
            ("name".into(), Json::Str(what.into())),
            ("part".into(), Json::Str(e.part.clone().unwrap_or_default())),
            ("system".into(), Json::Str(e.system.sid())),
            ("texture".into(), Json::Str(e.texture_id.clone())),
            ("shader".into(), Json::Str(e.shader.clone())),
            ("scaling_mode".into(), Json::Int(e.scaling_mode)),
            ("ps_sha256".into(), Json::Str(e.ps_sha256.clone())),
        ]));
    }
    Ok(())
}

/// A particle prefab spawned at `origin` (euler `rotation`), or an ignored record saying why not.
#[allow(clippy::too_many_arguments)]
fn prefab_owner(
    source: &Source,
    c: &mut Collected,
    scene_id: i64,
    owner: i64,
    file: &str,
    id: i64,
    gravity: f64,
    origin: [f64; 3],
    rotation: Option<[f64; 3]>,
    what: &str,
) -> Result<()> {
    let prefab = prefab_obj(source, file, id)?;
    match prefab_emitters_obj(source, &prefab, gravity, origin, rotation, true) {
        Ok(mut found) => {
            // The smoke is drawn by the soft path (a quarter of its light), which is faint on a
            // dark room and costs the same fill as an opaque piece: half of the authored puffs
            // keep the cloud and the frame time (measured: the door's hits took a third of its
            // presented frames with all of them).
            if THIN_SMOKE.contains(&owner) {
                for e in &mut found {
                    e.style.count = (e.style.count + 1) / 2;
                }
            }
            // The door's cloud read as speckle: a few puffs, nearly twice the size.
            if owner == FX_DOOR_DUST || owner == FX_DOOR_RUBBLE {
                for e in &mut found {
                    e.style.count = (e.style.count * 3 / 5).max(1);
                    if owner == FX_DOOR_DUST {
                        for sample in &mut e.style.samples {
                            sample.size = sample.size.map(|v| v * 9 / 5);
                        }
                    }
                }
            }
            push_found(c, scene_id, owner, found, what, [0.0; 3])
        }
        Err(e) => {
            c.ignored.push(ignore(
                Json::Str(format!("fx {owner:#x}")),
                Json::Str(format!("{file}:{id}")),
                format!("unsupported fx particle {what}: {e}"),
            ));
            Ok(())
        }
    }
}

pub fn collect(
    source: &Source,
    sc: &Scene,
    scene_id: i64,
    kinds: Kinds,
    gravity: f64,
    c: &mut Collected,
) -> Result<()> {
    if kinds.door || kinds.rocks || kinds.breakables {
        collect_hits(source, scene_id, gravity, kinds.door || kinds.rocks, kinds.door, c)?;
    }
    if kinds.door {
        collect_door(source, sc, scene_id, gravity, c)?;
    }
    if kinds.cocoon {
        collect_cocoon(source, sc, scene_id, gravity, c)?;
    }
    if kinds.jar {
        collect_jar(source, sc, scene_id, gravity, c)?;
    }
    if kinds.boss {
        collect_boss(scene_id, gravity, c)?;
    }
    if kinds.shaker {
        push_boss_look(c, scene_id, gravity, &SHAKER_LOOK)?;
    }
    if kinds.vengefly_king {
        collect_vengefly_king(source, scene_id, gravity, c)?;
    }
    if kinds.mega_moss_charger {
        // `Corpse Mega Moss Charger` (sharedassets156:26) has the same `Steam` and `Blow`; its grass is the guest's.
        collect_boss_corpse(source, scene_id, gravity, "Corpse Mega Moss Charger", c)?;
    }
    if kinds.opening {
        collect_opening(source, sc, scene_id, gravity, c)?;
    }
    if kinds.hornet {
        collect_hornet(source, scene_id, gravity, c)?;
    }
    // level76:14187 Get creates sharedassets6:443. Its WaveEffectControl
    // updates scale from timer each frame, just as for Hornet and Mender.
    if kinds.spell_pickup {
        if named_go(sc, "Knight Get Fireball") != Some(2548) || scene_id != 44 {
            return err("unrecognized Vengeful Spirit pickup scene");
        }
        white_wave(c, scene_id, gravity)?;
        // level76:9952 (4166): ten sparks over 0.1s. The cone faces up
        // with a flattened base. Use the existing white glow texture.
        push_glow(c, scene_id, FX_ORB_GET, &Glow {
            count: 10, rate: 100.0, life: [15; 2], speed: [8.0; 2],
            angle: Some([65.0, 115.0]), spread: [1.0, 0.0],
            gravity_scale: -2.0, size: [0.2, 0.5],
            hold: 48380.0 / 65535.0, front: true, ..Glow::new("disc")
        }, gravity, [0.0; 3], "SpellGetOrb return")?;
    }
    if kinds.mender {
        // The same uninfected streaks and white wave as Hornet, without
        // her floor dust, grass or stun. Bind the Mender's own death puff.
        if named_go(sc, "Mender Bug") != Some(852) || scene_id != 2 {
            return err("unrecognized Mender Bug scene");
        }
        collect_uninfected(source, scene_id, gravity, c)?;
        prefab_owner(source, c, scene_id, FX_BOSS_BLEED, "resources.assets", 6424, gravity, [0.0; 3], None, "Uninfected Death Pt")?;
        white_wave(c, scene_id, gravity)?;
    }
    if kinds.gp1 {
        collect_gp1(source, sc, scene_id, gravity, c)?;
    }
    if kinds.crossing {
        // These are stationary children. Keep their authored world positions
        // and let the animation trigger them independently of Hornet's path.
        let root = named_go(sc, "Hornet_Fast_Encounter").ok_or("missing crossing")?;
        let children = kids(sc, root)?;
        for (name, owner, count) in [
            ("Grass Explode 1", FX_CROSSING_GRASS, 150),
            ("Dust Land Large", FX_CROSSING_DUST, 12),
        ] {
            let gid = kid(&children, name).ok_or("missing crossing effect")?;
            let Found::Emitter(e) = part_emitter(source, sc, gid, gravity, true, true, None, false, false)? else {
                return err(format!("missing crossing emitter {name}"));
            };
            if e.style.count != count {
                return err(format!("changed crossing count for {name}"));
            }
            push_found(c, scene_id, owner, vec![*e], name, [0.0; 3])?;
        }
    }
    // Both play where they stand, so the guest raises them at no offset. A looping emitter cooks as one turn of its loop,
    // which the guest raises again for as long as its state holds it.
    if kinds.jiji_door {
        let sites = [("Antic Dust", FX_JIJI_DOOR_ANTIC), ("Slam Dust", FX_JIJI_DOOR_SLAM), ("Plat Stream Dust", FX_JIJI_DOOR_SLAM)];
        collect_children(source, sc, scene_id, gravity, c, "Jiji Door", &sites)?;
    }
    if kinds.jiji {
        let sites = [
            ("Pt Land", FX_JIJI_LAND),
            ("Pt Floor", FX_JIJI_FLOOR),
            ("Pt Trail", FX_JIJI_TRAIL),
            ("Particle Wave", FX_JIJI_WAVE),
        ];
        collect_children(source, sc, scene_id, gravity, c, "Jiji NPC", &sites)?;
    }
    Ok(())
}

fn registered_frames(art: &[(hk_pil::Image, [f64; 4])]) -> (Vec<(hk_pil::Image, [f64; 4])>, [f64; 4]) {
    // One canvas for every frame, each at its place against the origin (rows run down from the top).
    let mut u = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for (_, b) in art {
        u = [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])];
    }
    let per_unit = art[0].0.width as f64 / (art[0].1[2] - art[0].1[0]);
    let (w, h) = (((u[2] - u[0]) * per_unit).round() as usize, ((u[3] - u[1]) * per_unit).round() as usize);
    let placed: Vec<(hk_pil::Image, [f64; 4])> = art
        .iter()
        .map(|(im, b)| {
            let mut canvas = hk_pil::Image::new(hk_pil::Mode::Rgba, w, h);
            canvas.paste(im, ((b[0] - u[0]) * per_unit).round() as i64, ((u[3] - b[3]) * per_unit).round() as i64, None);
            (canvas, u)
        })
        .collect();
    (placed, u)
}

/// Break enables child 73. Its Animator plays splat_explode_orange,
/// one sprite every three simulation ticks, including the fading last cel.
fn barrel_splat(source: &Source, scene_id: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    let obj = prefab_obj(source, "sharedassets32.assets", 61)?;
    let clip = source.read(&obj).map_err(|e| e.to_string())?;
    let muscle = get(&clip, "m_MuscleClip")?;
    let bindings = get(&clip, "m_ClipBindingConstant")?;
    let ids = get(bindings, "pptrCurveMapping")?.list().ok_or("missing Splat sprite keys")?;
    if get(&clip, "m_Name")?.str().as_deref() != Some("splat_explode_orange")
        || f(&clip, "m_SampleRate")? != 20.0 || ids.len() != 7
        || (f(muscle, "m_StopTime")? - 0.35).abs() > 0.0001 {
        return err("Falling Barrel Splat animation changed");
    }
    let mut art = Vec::new();
    for (index, key) in ids.iter().enumerate() {
        let sprite = source.deref(&obj.file, key).map_err(|e| e.to_string())?;
        let name = format!("splat_explode_effect{index:04}");
        art.push(named_sprite(source, &sprite.file.name, sprite.path_id(), &name)?);
    }
    let (frames, u) = registered_frames(&art);
    let side = (u[2] - u[0]).max(u[3] - u[1]);
    let origin = [(u[0] + u[2]) * 0.5, (u[1] + u[3]) * 0.5, 0.0];
    push_glow_art(c, scene_id, FX_FK_BARREL, &Glow {
        life: [21; 2], size: [side; 2], cell: 1.65, anim: true,
        hold: 6.0 / 7.0, front: true, rotation: Some(0.0), ..Glow::new("block")
    }, &frames, "fk_splat_orange", gravity, origin, "Falling Barrel Splat")?;
    // The sprite uses a white atlas tinted (1, 0.475862, 0) by the clip,
    // not a light. Modulation at 128 reproduces a white PS1 texel.
    let slot = c.emitters.last().unwrap().style;
    c.styles[slot].additive &= !1;
    c.styles[slot].colors = [[128, 61, 0]; 2];
    Ok(())
}

pub(super) fn collect_barrel(source: &Source, scene_id: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    impact_children(source, scene_id, gravity, c, "sharedassets48.assets", "Falling Barrel",
        &[("Bits", FX_FK_BARREL), ("Dust Puff Med", FX_FK_BARREL)])?;
    barrel_splat(source, scene_id, gravity, c)
}

pub(super) fn collect_spike(source: &Source, scene_id: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    impact_children(source, scene_id, gravity, c, "sharedassets140.assets", "Spike Ball",
        &[("Death Spore", FX_SPIKE_BALL), ("Burst Grass", FX_SPIKE_TRAIL)])?;
    // Both Break and Nail Hit spawn resources.assets:7281. Reuse just
    // the strike core and needles, without the floor light or slash.
    push_nail_strike(c, scene_id, FX_SPIKE_STRIKE, gravity, [0.0; 3], 18, &[], "Strike Nail R")?;
    // Bit1 and Bit3 both use sprite 31, Bit2 uses 30. Keep the exact
    // multiplicity instead of drawing three random cells. The body solver
    // here uses a disc for each box and a sampled spin for SpinSelf.
    for (sprite, name, count) in [(31, "death_particle_01", 2), (30, "death_particle_02", 1)] {
        let frame = named_sprite(source, "sharedassets140.assets", sprite, name)?;
        let bit = Burst {
            count,
            // WaitRandom 3.5..4 seconds, then a 0.3 s shrink.
            life: [228, 258],
            speed: [10.0, 15.0],
            angle: [-45.0, 45.0],
            spread: [0.0; 2],
            gravity_scale: 1.0,
            bounce: 0.6,
            life_loss: 0.0,
            spin: 360.0,
            size: [1.0; 2],
            radius: 0.5,
            splash: None,
            fade_from: 1.0 - 18.0 / 243.0,
            zoom: 1.0,
        };
        push_burst(c, scene_id, FX_SPIKE_BITS, &bit, &[frame], gravity, [0.0; 3], name, name)?;
    }
    // Both Plant Turrets have a separate three-frame Spit Effect child.
    // Its tk2d origin is not centred. Keep the original trim for each frame
    // on a shared canvas, then rotate its centre about the turret pivot.
    let library = prefab_obj(source, "sharedassets140.assets", 154)?;
    let bank = source.read(&library).map_err(|e| e.to_string())?;
    let clip = get(&bank, "clips")?.list().and_then(|v| v.get(6)).ok_or("missing Gulka muzzle clip")?;
    let frames = get(clip, "frames")?.list().ok_or("missing Gulka muzzle poses")?;
    if get(clip, "name")?.str().as_deref() != Some("Spit Effect") || f(clip, "fps")? != 20.0
        || i(clip, "wrapMode")? != 2 || frames.len() != 3 {
        return err("Gulka muzzle clip changed");
    }
    for (frame, sprite) in frames.iter().zip(113..116) {
        let collection = source.deref(&library.file, get(frame, "spriteCollection")?).map_err(|e| e.to_string())?;
        if collection.sid() != "resources.assets:21014" || i(frame, "spriteId")? != sprite {
            return err("Gulka spit artwork changed");
        }
    }
    let art = tk2d_ids(source, "resources.assets", 21014, &[113, 114, 115])?;
    let (art, u) = registered_frames(&art);
    // All twelve children have a -90 degree local turn and identical tint.
    let scale = 0.700631 * 1.5811304;
    let side = (u[2] - u[0]).max(u[3] - u[1]) * scale;
    let origin = [0.13 + (u[1] + u[3]) * 0.5 * scale, 3.98 - (u[0] + u[2]) * 0.5 * scale, -0.001];
    push_glow_art(c, scene_id, FX_SPIKE_MUZZLE, &Glow {
        life: [9; 2], size: [side; 2], cell: 1.65, anim: true,
        hold: 8.0 / 9.0, front: true, rotation: Some(-90.0), ..Glow::new("block")
    }, &art, "gulka_muzzle", gravity, origin, "Spit Effect")?;
    let style = &mut c.styles[c.emitters.last().unwrap().style];
    style.additive &= !1;
    style.colors = [[57, 102, 93]; 2];
    // Death Spurt's Fart state plays "Spurt" (object 44). Done stops it
    // and plays "Start" (object 53), despite the misleading variable name.
    impact_children(source, scene_id, gravity, c, "sharedassets140.assets", "Corpse Plant Turret",
        &[("Corpse Steam", FX_GULKA_STEAM), ("Spurt Start", FX_GULKA_POP)])?;
    if matches!(scene_id, 69 | 73) {
        // resources.assets:4565. The sprite spans eight frames at 15 Hz.
        let bank_obj = prefab_obj(source, "resources.assets", 23874)?;
        let bank = source.read(&bank_obj).map_err(|e| e.to_string())?;
        let clip = get(&bank, "clips")?.list().and_then(|v| v.get(2)).ok_or("missing acid splash")?;
        let frames = get(clip, "frames")?.list().ok_or("missing splash frames")?;
        let ids = [56, 59, 57, 55, 58, 62, 61, 60];
        if get(clip, "name")?.str().as_deref() != Some("Splash_out_of_water")
            || f(clip, "fps")? != 15.0 || i(clip, "wrapMode")? != 2 || frames.len() != ids.len() {
            return err("acid splash clip changed");
        }
        for (pose, id) in frames.iter().zip(ids) {
            let atlas = source.deref(&bank_obj.file, get(pose, "spriteCollection")?).map_err(|e| e.to_string())?;
            if atlas.sid() != "resources.assets:21699" || i(pose, "spriteId")? != id as i64 {
                return err("acid splash pose changed");
            }
        }
        let art = tk2d_ids(source, "resources.assets", 21699, &ids)?;
        let (art, u) = registered_frames(&art);
        let side = (u[2] - u[0]).max(u[3] - u[1]) * 3.5;
        let center = [(u[0]+u[2])*1.75, (u[1]+u[3])*1.75, -0.1];
        push_glow_art(c, scene_id, FX_GULKA_SPLASH, &Glow {
            life: [32; 2], size: [side; 2], cell: side, anim: true, front: true,
            hold: 31.0/32.0, rotation: Some(0.0), ..Glow::new("block")
        }, &art, "gulka_splash", gravity, center, "Acid Splash")?;
        let style = &mut c.styles[c.emitters.last().unwrap().style];
        style.additive &= !1;
        style.colors = [[6, 51, 38]; 2];
        collect_acid(source, scene_id, gravity, c)?;
    }
    Ok(())
}

fn register_particle(
    source: &Source, scene_id: i64, c: &mut Collected, owner: i64, name: &str,
    mut e: Emitter, x: Ext,
) -> Result<()> {
    let notes = x.notes.clone();
    if let Some(grid) = &x.grid {
        let (key, image) = super::scenery::strip(source, &e, grid)?;
        e.style.texture = key.clone();
        if !c.synthetic.iter().any(|t| t.0 == key) {
            c.synthetic.push((key, image));
        }
    } else {
        c.texture(&e.texture_id, &e.texture);
    }
    let style = c.style_index(e.style.clone());
    let (origin, basis) = placement(&e.matrix)?;
    c.emitters.push(EmitterRow {
        scene: scene_id,
        owner,
        source: e.system.path_id(),
        style,
        angle_offset: 0,
        origin,
        basis,
    });
    c.records.push(Json::Obj(vec![
        ("owner".into(), Json::Str(format!("fx {owner:#x}"))),
        ("name".into(), Json::Str(name.into())),
        ("part".into(), Json::Str(e.part.clone().unwrap_or_default())),
        ("system".into(), Json::Str(e.system.sid())),
        ("texture".into(), Json::Str(e.texture_id.clone())),
        ("shader".into(), Json::Str(e.shader.clone())),
        ("scaling_mode".into(), Json::Int(e.scaling_mode)),
        ("ps_sha256".into(), Json::Str(e.ps_sha256.clone())),
        ("approximations".into(), Json::List(notes.into_iter().map(Json::Str).collect())),
    ]));
    Ok(())
}

#[path = "../../../../shared/gulka_acid.rs"]
mod acid;

fn collect_acid(source: &Source, scene_id: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    let corpse = Scene::new(source, "sharedassets140.assets").map_err(|e| e.to_string())?;
    let root = corpse.world(77).map_err(|e| e.to_string())?;
    let resources = Scene::new(source, "resources.assets").map_err(|e| e.to_string())?;
    for (sc, gid, owner, name, expected) in [
        (&corpse, 46, acid::BUBBLES, "Bub Cloud", 103),
        (&corpse, 40, acid::SPORES, "Spore Cloud", 107),
        (&resources, 5175, acid::VAPOUR, "Corpse Acid Steam", 14543),
    ] {
        let mut x = Ext::default();
        let Found::Emitter(e) = part_emitter_ext(
            source, sc, gid, gravity, true, true, Some(1), true, true, Some(&mut x),
        )? else { return err(format!("{name} is missing")); };
        let mut e = *e;
        if e.system.path_id() != expected {
            return err(format!("{name} changed system"));
        }
        // The corpse moves while its two children emit. Steam is detached
        // at Spurt Start with world rotation but does not inherit scale.
        let detached = owner == acid::VAPOUR;
        if detached {
            // Reuse the existing steam sheet at its original texel density.
            // The particle size still ranges up to three world units.
            e.style.art_size = q(2.0)?;
            e.matrix = corpse.world(66).map_err(|e| e.to_string())?;
            for j in 0..3 {
                let len = (0..3).map(|i| e.matrix[i][j].powi(2)).sum::<f64>().sqrt();
                if len <= 0.0 { return err("degenerate steam transform"); }
                for i in 0..3 { e.matrix[i][j] /= len; }
            }
        }
        for (row, parent) in e.matrix.iter_mut().zip(root).take(3) {
            row[3] -= parent[3];
        }
        let ps = source.read(&e.system).map_err(|e| e.to_string())?;
        let rate = get(get(&ps, "EmissionModule")?, "rateOverTime")?;
        let length = f(&ps, "lengthInSec")? * 60.0;
        let mut total = 0.0;
        for tick in 0..if detached { 180 } else { 90 } {
            let t = (tick as f64 + 0.5) / length;
            let prev = total as usize;
            total += values(rate, t)?[0] / 60.0;
            let count = match owner {
                acid::BUBBLES => acid::CLOUDS[tick] & 15,
                acid::SPORES => acid::CLOUDS[tick] >> 4,
                _ => acid::DELAYS.iter().filter(|&&d| d as usize == tick).count() as u8,
            };
            if total as usize - prev != count as usize {
                return err(format!("{name} emission changed on tick {tick}"));
            }
        }
        e.style.rate = q(60.0)?;
        const { assert!(acid::BATCH as i64 <= POOL_CAPACITY) };
        e.style.count = if detached { acid::BATCH as i64 } else { 1 };
        register_particle(source, scene_id, c, owner as i64, name, e, x)?;
        if detached {
            let mut tail = c.emitters.last().unwrap().clone();
            tail.owner = FX_VAPOUR_TAIL;
            c.emitters.push(tail);
        }
    }
    Ok(())
}

fn impact_children(
    source: &Source, scene_id: i64, gravity: f64, c: &mut Collected,
    file: &str, parent: &str, children: &[(&str, i64)],
) -> Result<()> {
    let prefab = Scene::new(source, file).map_err(|e| e.to_string())?;
    let owner = named_go(&prefab, parent).ok_or_else(|| format!("no {parent}"))?;
    let tid = *prefab.go_transform.get(&owner).ok_or_else(|| format!("{parent} transform missing"))?;
    let world = prefab.world(tid).map_err(|e| e.to_string())?;
    let start = c.emitters.len();
    collect_children(source, &prefab, scene_id, gravity, c, parent, children)?;
    // Rebase the prefab on the projectile impact, retaining local offsets.
    for emitter in &mut c.emitters[start..] {
        for (coord, row) in emitter.origin.iter_mut().zip(world) {
            *coord -= super::q(row[3])?;
        }
    }
    Ok(())
}

/// The emitters on the named children of object `parent` (or on their children, where the child is only a folder), one
/// owner each, at their authored places.
/// Gate bit order is (scene, BG Control source id), as in battle_gates.rs.
/// These two children have world transforms. Do not rebase them on the hero.
pub(super) fn collect_gate_dust(
    source: &Source, files: &[(i64, String)], gravity: f64, c: &mut Collected,
) -> Result<()> {
    let mut first = 0;
    for (scene, gates) in [
        (6, &[5064, 5066][..]),
        (9, &[3821, 3854, 3870, 3884]),
        (10, &[1818, 1841]),
        (11, &[8358, 8507, 8512, 8548, 8573]),
        (21, &[6032, 6099]),
        (61, &[7991]),
        (62, &[5083, 5256]),
        (64, &[5649, 5651]),
    ] {
        if let Some((_, file)) = files.iter().find(|s| s.0 == scene) {
            let sc = Scene::new(source, file).map_err(|e| e.to_string())?;
            for (index, &id) in gates.iter().enumerate() {
                let obj = prefab_obj(source, file, id)?;
                let tree = source.read(&obj).map_err(|e| e.to_string())?;
                if get(get(&tree, "fsm")?, "name")?.str().as_deref() != Some("BG Control") {
                    return err(format!("gate {file}:{id} changed controller"));
                }
                let go = source.deref(&obj.file, get(&tree, "m_GameObject")?).map_err(|e| e.to_string())?;
                let name = get(&source.read(&go).map_err(|e| e.to_string())?, "m_Name")?.str().ok_or("gate name")?;
                if named_go(&sc, &name) != Some(go.path_id()) {
                    return err(format!("ambiguous gate {file}:{name}"));
                }
                // Resolve the particle actions, not just two objects with plausible names.
                // The controller fields refer to local variables whose initial values are
                // the scene's own Dust and Raise Dust children.
                let children = kids(&sc, go.path_id())?;
                let states = get(get(&tree, "fsm")?, "states")?.list().ok_or("gate states")?;
                for (stage, child) in [("Close 2", "Dust"), ("Open", "Raise Dust")] {
                    let state = states.iter().find(|s| s.get("name").and_then(Value::str).as_deref() == Some(stage))
                        .ok_or("missing gate dust state")?;
                    let (_, action) = hk_unity::playmaker::enabled(state).into_iter()
                        .find(|(a, _)| a == "PlayParticleEmitter").ok_or("no gate dust action")?;
                    let fields = hk_unity::playmaker::action_fields(get(state, "actionData")?, action, false)
                        .map_err(|e| e.to_string())?;
                    let target = get(crate::common::field(&fields, "gameObject")?, "gameObject")?;
                    if Some(i(get(target, "value")?, "m_PathID")?) != kid(&children, child) {
                        return err(format!("{name} {stage} no longer plays {child}"));
                    }
                }
                let owner = 0xd100 + (first + index) as i64 * 2;
                collect_children(source, &sc, scene, gravity, c, &name,
                    &[("Dust", owner), ("Raise Dust", owner + 1)])?;
            }
        }
        first += gates.len();
    }
    if let Some((_, file)) = files.iter().find(|s| s.0 == 63) {
        let sc = Scene::new(source, file).map_err(|e| e.to_string())?;
        for (ordinal, (id, name, child)) in [
            (686, "Toll Gate Machine", "Dust Box Down"),
            (1811, "Toll Gate Machine (1)", "Dust Box Down"),
            (2280, "Toll Gate", "Dust"),
            (2713, "Toll Gate (1)", "Dust"),
        ].into_iter().enumerate() {
            if named_go(&sc, name) != Some(id) {
                return err(format!("Greenpath toll {file}:{name} changed"));
            }
            collect_children(source, &sc, 63, gravity, c, name, &[(child, 0xd128 + ordinal as i64)])?;
        }
    }
    Ok(())
}

fn collect_children(
    source: &Source,
    sc: &Scene,
    scene_id: i64,
    gravity: f64,
    c: &mut Collected,
    parent: &str,
    sites: &[(&str, i64)],
) -> Result<()> {
    let root = named_go(sc, parent).ok_or_else(|| format!("no {parent}"))?;
    let children = kids(sc, root)?;
    for &(name, owner) in sites {
        let site = kid(&children, name).ok_or_else(|| format!("no {name} under {parent}"))?;
        let mut found = Vec::new();
        for gid in std::iter::once(site).chain(kids(sc, site)?.into_iter().map(|(_, gid)| gid)) {
            // The scenery reader's terms: a whole-sheet animation (`Plat Stream Dust`'s 7 by 2 dust puff) is
            // restacked as one column that plays over the particle's life.
            let mut x = Ext::default();
            let additive = matches!(owner, FX_SPIKE_BALL | FX_SPIKE_TRAIL);
            let got = part_emitter_ext(source, sc, gid, gravity, true, true, None, true, additive, Some(&mut x))
                .map_err(|e| format!("{parent} {name} (object {gid}): {e}"))?;
            if let Found::Emitter(e) = got {
                found.push((*e, x));
            }
        }
        if found.is_empty() {
            return err(format!("{name} under {parent} emits nothing"));
        }
        for (mut e, x) in found {
            if owner == FX_GULKA_STEAM {
                if e.style.count != 8 || e.style.rate != super::q(80.0)? {
                    return err("unexpected Death Spurt rate");
                }
                // An emitter tied to a flying corpse has a new source
                // position each tick. The guest clocks four motes in three.
                e.style.count = 1;
                e.style.rate = super::q(60.0)?;
            }
            if owner == FX_SPIKE_TRAIL {
                // A moving emitter must raise a single mote from each new
                // position. The guest clocks the original 50/second rate.
                if e.style.count != 20 || e.style.rate != super::q(50.0)? {
                    return err(format!("unexpected Burst Grass count/rate: {}/{}", e.style.count, e.style.rate));
                }
                e.style.count = 1;
                // The guest already clocks the source's 50/s by skipping
                // one tick in six. Each admitted mote must start immediately.
                // The wire rate is the divisor for this one-mote burst.
                e.style.rate = super::q(60.0)?;
            }
            register_particle(source, scene_id, c, owner, name, e, x)?;
        }
    }
    Ok(())
}

/// Evade Antic sets x scale to -1 even if HERO CAST SPELL skipped Turn.
/// Mirror the child about Hornet before making the launch relative to her.
fn collect_gp1(
    source: &Source,
    sc: &Scene,
    scene_id: i64,
    gravity: f64,
    c: &mut Collected,
) -> Result<()> {
    let parent = named_go(sc, "Hornet Encounter GP1").ok_or("missing Hornet Encounter GP1")?;
    let grass = kid(&kids(sc, parent)?, "Grass").ok_or("GP1 has no Grass")?;
    let origin = sc.point(parent, 0.0, 0.0, 0.0).map_err(|e| e.to_string())?;
    let Found::Emitter(e) = part_emitter(source, sc, grass, gravity, true, true, None, false, false)? else {
        return err("GP1 Grass has no emitter");
    };
    if e.style.count != 60 || e.style.rate != q(600.0)? || e.style.limit != 0
        || e.texture_id != "resources.assets:237"
    {
        return err("unexpected GP1 Grass system");
    }
    let mut grass = *e;
    // This burst shrinks to zero. Do not reserve three opacity levels for
    // the same blade when the source never fades it.
    grass.style.opaque = grass.style.start_alpha == [255; 2]
        && grass.style.samples.iter().all(|s| s.alpha == [255; 2]);
    for v in &mut grass.matrix[0][..3] {
        *v = -*v;
    }
    grass.matrix[0][3] = 2.0 * origin[0] - grass.matrix[0][3];
    push_found(c, scene_id, FX_GP1_GRASS, vec![grass], "GP1 Grass", origin)
}

/// The False Knight's dust (hkref frames of the fight: a grey-white cloud at every landing and slam,
/// heavy white mist along the floor), made of the soft glow cells the door's dust uses, so the
/// arena's effect art (nearly full) takes no new texels. The dust is a fan of puffs that rise and
/// spread from the feet, the mist a few wide, faint discs that drift along the floor and last.
fn collect_boss(scene_id: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    stun_effect(c, scene_id, gravity)?;
    push_glow(
        c,
        scene_id,
        FX_FK_DUST,
        &Glow {
            count: 8,
            life: [34, 50],
            angle: Some([10.0, 170.0]),
            speed: [1.5, 5.0],
            spread: [3.0, 0.2],
            size: [3.6, 3.6],
            cell: 2.2,
            grow: 1.3,
            alpha: 0.3,
            hold: 0.25,
            tint: [170.0, 180.0, 200.0],
            ..Glow::new("disc")
        },
        gravity,
        [0.0, 0.4, 0.0],
        "False Knight landing dust",
    )?;
    push_glow(
        c,
        scene_id,
        FX_FK_MIST,
        &Glow {
            count: 6,
            life: [150, 210],
            velocity: [0.5, 0.1],
            spread: [9.0, 0.3],
            size: [7.0, 2.8],
            cell: 2.2,
            grow: 1.3,
            alpha: 0.13,
            hold: 0.5,
            tint: [165.0, 180.0, 205.0],
            ..Glow::new("disc")
        },
        gravity,
        [0.0, 0.8, 0.0],
        "False Knight floor mist",
    )?;
    // The entrance landing's orange clouds along the floor (hkref: three, the largest around the boss),
    // each a cluster of overlapping soft discs as the original's are, with a yellow core. Many medium
    // discs of the one 32 texel glow cell (shared with the dust and the mist) stay soft where one huge
    // quad drew hard steps; they fly out slowly (a particle that starts in place and never moves did not
    // last) and rise.
    for (dx, count) in [(-9.0, 7), (0.0, 10), (9.0, 7)] {
        push_glow(
            c,
            scene_id,
            FX_FK_FIRE,
            &Glow {
                count,
                life: [24, 34],
                angle: Some([40.0, 140.0]),
                speed: [0.5, 4.0],
                spread: [3.0, 1.0],
                size: [2.4, 4.0],
                cell: 2.2,
                grow: 1.3,
                alpha: 0.5,
                hold: 0.5,
                tint: [255.0, 120.0, 25.0],
                ..Glow::new("disc")
            },
            gravity,
            [dx, 1.2, 0.0],
            "False Knight entrance cloud",
        )?;
    }
    push_glow(
        c,
        scene_id,
        FX_FK_FIRE,
        &Glow {
            count: 4,
            life: [20, 28],
            angle: Some([40.0, 140.0]),
            speed: [0.5, 2.5],
            spread: [6.0, 0.4],
            size: [1.2, 2.0],
            cell: 2.2,
            grow: 1.3,
            alpha: 0.6,
            hold: 0.5,
            tint: [255.0, 190.0, 80.0],
            ..Glow::new("disc")
        },
        gravity,
        [0.0, 1.0, 0.0],
        "False Knight entrance cloud cores",
    )?;
    push_glow(
        c,
        scene_id,
        FX_FK_FIRE,
        &Glow {
            count: 40,
            life: [40, 60],
            angle: Some([55.0, 125.0]),
            speed: [5.0, 16.0],
            spread: [8.0, 0.3],
            size: [0.5, 0.5],
            cell: 0.35,
            alpha: 1.0,
            hold: 0.5,
            tint: [255.0, 140.0, 40.0],
            gravity_scale: 0.7,
            ..Glow::new("disc")
        },
        gravity,
        [0.0; 3],
        "False Knight entrance sparks",
    )?;
    push_boss_look(c, scene_id, gravity, &FALSE_KNIGHT_LOOK)
}

/// One layer of a boss effect, cooked as an emitter of the soft disc cells (a `size` of a unit or
/// more is a blob, a small one a droplet), raised where the boss is by `game/src/boss_fx.rs`.
struct Layer {
    count: i64,
    size: [f64; 2],
    cell: f64,
    speed: [f64; 2],
    angle: [f64; 2],
    life: [i64; 2],
    spread: [f64; 2],
    alpha: f64,
    tint: [f64; 3],
    gravity_scale: f64,
    /// World units above the boss's feet the layer starts at.
    lift: f64,
    /// World units of length each side per unit of speed (0: a square quad), and whether it draws over the Knight.
    stretch: f64,
    front: bool,
}
/// What a boss looks like dying, as data: `bleed` is raised every twelve ticks of the death's long
/// state (`Steam` for the False Knight) and `burst` once when the body opens (`Blow`). A later boss
/// (Hornet's death, the next scene's) adds one of these and the call in `collect`: the owners are
/// the same two for every scene (`FX_BOSS_BLEED`, `FX_BOSS_BURST`, `game/src/fx.rs`), cooked per
/// scene, so the guest side takes no change. A hit flare layer set goes in the same struct.
struct BossLook {
    name: &'static str,
    bleed: &'static [Layer],
    burst: &'static [Layer],
    /// The nail landing on the boss: raised at the contact point, so `lift` is 0.
    hit: &'static [Layer],
}
/// hkref's death frames (the 10-30 run): the armour does not steam white, it bleeds orange. `Steam`
/// sprays soft blobs and droplets up out of it, `Blow` opens it in one burst of the same, thicker.
/// Additive discs go white-hot where they overlap, so the orange is darker than it looks.
const FALSE_KNIGHT_LOOK: BossLook = BossLook {
    name: "False Knight",
    bleed: &[
        Layer {
            count: 6,
            size: [2.0, 2.6],
            cell: 2.2,
            speed: [6.0, 16.0],
            angle: [45.0, 135.0],
            life: [40, 70],
            spread: [2.5, 0.4],
            alpha: 0.8,
            tint: [195.0, 78.0, 26.0],
            gravity_scale: 0.4,
            lift: 2.0,
            stretch: 0.0,
            front: false,
        },
        Layer {
            count: 10,
            size: [0.4, 0.4],
            cell: 0.35,
            speed: [8.0, 22.0],
            angle: [30.0, 150.0],
            life: [40, 70],
            spread: [2.5, 0.4],
            alpha: 1.0,
            tint: [195.0, 78.0, 26.0],
            gravity_scale: 0.4,
            lift: 2.0,
            stretch: 0.0,
            front: false,
        },
    ],
    burst: &[
        Layer {
            count: 56,
            size: [2.0, 3.0],
            cell: 2.2,
            speed: [5.0, 18.0],
            angle: [25.0, 155.0],
            life: [36, 60],
            spread: [3.0, 0.8],
            alpha: 0.8,
            tint: [195.0, 76.0, 26.0],
            gravity_scale: 0.6,
            lift: 2.2,
            stretch: 0.0,
            front: false,
        },
        Layer {
            count: 48,
            size: [0.4, 0.4],
            cell: 0.35,
            speed: [6.0, 18.0],
            angle: [25.0, 155.0],
            life: [36, 60],
            spread: [3.0, 0.8],
            alpha: 1.0,
            tint: [195.0, 76.0, 26.0],
            gravity_scale: 0.6,
            lift: 2.2,
            stretch: 0.0,
            front: false,
        },
    ],
    // hkref: a white core and a spray of long thin white streaks from the nail's centre, for about ten ticks.
    hit: &[
        Layer {
            count: 1,
            size: [1.6, 1.6],
            cell: 2.2,
            speed: [0.0, 0.0],
            angle: [0.0, 360.0],
            life: [4, 4],
            spread: [0.0, 0.0],
            alpha: 0.9,
            tint: [235.0, 240.0, 255.0],
            gravity_scale: 0.0,
            lift: 0.0,
            stretch: 0.0,
            front: true,
        },
        Layer {
            count: 3,
            size: [0.35, 0.4],
            cell: 0.35,
            speed: [14.0, 26.0],
            angle: [150.0, 210.0],
            life: [8, 12],
            spread: [0.3, 0.3],
            alpha: 1.0,
            tint: [250.0, 245.0, 255.0],
            gravity_scale: 0.0,
            lift: 0.0,
            stretch: 0.12,
            front: true,
        },
        Layer {
            count: 2,
            size: [0.35, 0.4],
            cell: 0.35,
            speed: [14.0, 26.0],
            angle: [-30.0, 30.0],
            life: [8, 12],
            spread: [0.3, 0.3],
            alpha: 1.0,
            tint: [250.0, 245.0, 255.0],
            gravity_scale: 0.0,
            lift: 0.0,
            stretch: 0.12,
            front: true,
        },
        Layer {
            count: 2,
            size: [0.35, 0.4],
            cell: 0.35,
            speed: [14.0, 26.0],
            angle: [35.0, 65.0],
            life: [8, 12],
            spread: [0.3, 0.3],
            alpha: 1.0,
            tint: [250.0, 245.0, 255.0],
            gravity_scale: 0.0,
            lift: 0.0,
            stretch: 0.12,
            front: true,
        },
        Layer {
            count: 2,
            size: [0.35, 0.4],
            cell: 0.35,
            speed: [14.0, 26.0],
            angle: [115.0, 145.0],
            life: [8, 12],
            spread: [0.3, 0.3],
            alpha: 1.0,
            tint: [250.0, 245.0, 255.0],
            gravity_scale: 0.0,
            lift: 0.0,
            stretch: 0.12,
            front: true,
        },
        Layer {
            count: 1,
            size: [0.35, 0.4],
            cell: 0.35,
            speed: [14.0, 26.0],
            angle: [-100.0, -80.0],
            life: [8, 12],
            spread: [0.3, 0.3],
            alpha: 1.0,
            tint: [250.0, 245.0, 255.0],
            gravity_scale: 0.0,
            lift: 0.0,
            stretch: 0.12,
            front: true,
        },
    ],
};
/// The Mossman_Shaker's spores. The original's gas is three ParticleSystems (Gas Antic, Gas Attack, Gas Idle) this port has no
/// presentation for: the gas attack raises `bleed` every twelve ticks (soft yellow-green clouds that spread from the body and
/// thin out), the corpse's `CorpseFungusExplode` spore burst is not raised yet. The look is an estimate, not matched
/// to hkref frames: a visible gap, listed in docs/ENEMY-FAMILIES.md.
const SHAKER_LOOK: BossLook = BossLook {
    name: "Mossman Shaker",
    bleed: &[Layer {
        count: 5,
        size: [2.4, 3.4],
        cell: 2.2,
        speed: [1.0, 5.0],
        angle: [0.0, 360.0],
        life: [30, 50],
        spread: [3.0, 0.8],
        alpha: 0.35,
        tint: [170.0, 190.0, 70.0],
        gravity_scale: 0.0,
        lift: 1.2,
        stretch: 0.0,
        front: true,
    }],
    // The corpse's spore burst (`CorpseFungusExplode`) is not raised yet.
    burst: &[],
    hit: &[],
};
/// Physics2DSettings' gravity, which every Rigidbody2D falls by (the particle systems' is `scene_gravity`'s).
fn physics2d_gravity(source: &Source) -> Result<f64> {
    let file = source.file("globalgamemanagers").map_err(|e| e.to_string())?;
    let info = file.objects.iter().find(|o| o.class_id == 19).ok_or("no Physics2DSettings")?;
    let t = source.read(&Obj { file: file.clone(), info: *info }).map_err(|e| e.to_string())?;
    f(get(&t, "m_Gravity")?, "y")
}

/// A Sprite object's image and bounds, refused unless it carries the name the cook was written against.
fn named_sprite(source: &Source, file: &str, id: i64, name: &str) -> Result<(hk_pil::Image, [f64; 4])> {
    let o = prefab_obj(source, file, id)?;
    let tree = source.read(&o).map_err(|e| e.to_string())?;
    if get(&tree, "m_Name")?.str().as_deref() != Some(name) {
        return err(format!("{file}:{id} is not the sprite {name}"));
    }
    let (im, b) = native_sprite(source, &o)?;
    Ok((im.to_rgba(), b))
}

/// The cells of a texture-sheet animation `tiles` frames across one row, left to right (Unity's frame order),
/// as light cells (`light_frames`).
fn sheet_row_frames(source: &Source, file: &str, id: i64, name: &str, tiles: i64) -> Result<Vec<(hk_pil::Image, [f64; 4])>> {
    let o = prefab_obj(source, file, id)?;
    let tree = source.read(&o).map_err(|e| e.to_string())?;
    if get(&tree, "m_Name")?.str().as_deref() != Some(name) {
        return err(format!("{file}:{id} is not the texture {name}"));
    }
    let im = hk_unity::texture::texture_image(source, &o, true).map_err(|e| e.to_string())?.to_rgba();
    let w = im.width as i64 / tiles;
    let frames: Vec<_> = (0..tiles)
        .map(|n| (im.crop_int(n * w, 0, (n + 1) * w, im.height as i64), [0.0, 0.0, 1.0, 1.0]))
        .collect();
    Ok(light_frames(&frames))
}

/// `Corpse Giant Buzzer`, the Vengefly King's corpse (Fungus1_20_v02 `Giant Buzzer`'s EnemyDeathEffects.corpsePrefab,
/// sharedassets148:38; its FSM `corpse` is pinned by digest in host/vengefly_king.py), read from the install:
///
/// - `Steam` (3 s; raised as `FX_BOSS_BLEED` every twelve ticks): `SpawnBloodTime` every 0.1 s of 12 to 15 at 24 to 30
///   units/s all round, and `Death Puff Boss` (sharedassets32:216) as the `Smoker`, its emission rate 50 a second plus 2
///   a frame and its speed 5 plus 0.5 a frame (clamped to 110).
/// - `Blow` (raised as `FX_BOSS_BURST` once): `Death Explode Boss` (sharedassets32:234, whose own FSM `Additional
///   Effects` does `SpawnBlood` 90 at 5 to 25 all round), and `FlingObjects` of the nine children of `Chunks`
///   (sharedassets148:22) at 5 to 20 units/s between 40 and 140 degrees. Each chunk is a SpriteRenderer sprite on a
///   Rigidbody2D of gravity scale 0.75 with ObjectBounce 0.65 and no FinishingRigidBody: they lie where they land.
///
/// `SpawnBlood` is GlobalPrefabDefaults (resources.assets:26104) spawning `particle_orange blood` (resources.assets:7991)
/// with its burst at the count times `amountMultiplier` 1.3 and its speed times `speedMultiplier` 1.2: force down 40
/// to 50, speed limited to 40, life 4 to 5 s, killed by the terrain (EnergyLossOnCollision 1). The two puff systems
/// share `Particle_orange_smoke` (resources.assets:168, `orange_puff_animated`, nine frames across played once over the
/// life), start colours between (0.89, 0.42, 0) and (1, 0.90, 0.71), sizes 0.5 to 2.5 times 0.78, speeds limited to
/// 0.1 losing a fifth of the excess a frame.
///
/// Cut to the guest's 224-slot pool, as a secret's bursts are: the numbers kept are the counts below, the original's
/// are 600 explosion puffs, 117 drops at the burst and 2 x 16..20 drops and about 10..80 puffs per twelve ticks of
/// `Steam`. Not presented: each chunk's `Corpse Steam` trail (a particle cannot follow another), `Death Explode
/// Boss`'s `Splat Explode Orange`, `Orange Flash` and `Impact Lines` sprites, `Death Puff Boss`'s ramp (a style is
/// fixed: its middle values are kept) and the chunks' Box2D contact spin (they tumble while they fly, then lie still).
fn collect_vengefly_king(source: &Source, scene_id: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    collect_boss_corpse(source, scene_id, gravity, "Corpse Giant Buzzer", c)?;
    // The chunks: the five sprites the nine children show (death_chunks_0000_a three times, 0002_a and 0004_a twice,
    // 0001_a and 0003_a once; the burst picks a cell for each).
    let file = "sharedassets148.assets";
    let chunks = [(14, "death_chunks_0000_a"), (13, "death_chunks_0001_a"), (17, "death_chunks_0002_a"), (15, "death_chunks_0003_a"), (16, "death_chunks_0004_a")]
        .iter()
        .map(|&(id, name)| named_sprite(source, file, id, name))
        .collect::<Result<Vec<_>>>()?;
    let rigid = physics2d_gravity(source)?;
    push_burst_with(
        c,
        scene_id,
        FX_BOSS_BURST,
        &Burst {
            count: 9,
            // They lie for the rest of the visit in the original; a minute here, then they shrink away.
            life: [3600, 3600],
            speed: [5.0, 20.0],
            angle: [40.0, 140.0],
            spread: [0.0, 0.0],
            gravity_scale: 0.75 * rigid / gravity,
            bounce: 0.65,
            life_loss: 0.0,
            spin: 240.0,
            size: [1.0, 1.0],
            radius: 0.35,
            splash: None,
            fade_from: 0.97,
            zoom: 1.0,
        },
        &chunks,
        gravity,
        [0.0; 3],
        "vk_chunks",
        "Corpse Giant Buzzer Chunks x9",
        |style| {
            // Tumbling only while they fly (the first thirty-second of the life, about two seconds).
            for s in style.samples.iter_mut().skip(1) {
                s.spin = [0, 0];
            }
        },
    )
}

/// A boss corpse's `Steam` and `Blow` but for what it flings: see `collect_vengefly_king`.
fn collect_boss_corpse(source: &Source, scene_id: i64, gravity: f64, name: &str, c: &mut Collected) -> Result<()> {
    const PUFF_FILE: &str = "resources.assets";
    let puff = sheet_row_frames(source, PUFF_FILE, 292, "orange_puff_animated", 9)?;
    // `particle_orange blood`: start colours (1, 0.47, 0.13) to (0.73, 0.29, 0.09), size 0.45 to 0.5 at the prefab's
    // scale 0.81, force down 40 to 50 (world), drawn as a stretched billboard (`white_hit_particle`).
    let blood = |count: i64, speed: [f64; 2]| Glow {
        count,
        life: [240, 300],
        angle: Some([0.0, 360.0]),
        speed,
        size: [0.37, 0.41],
        cell: 0.4,
        alpha: 1.0,
        hold: 1.0,
        tint: [235.0, 104.0, 30.0],
        stretch: 0.02,
        gravity_scale: -45.0 / gravity,
        front: true,
        collision: true,
        life_loss: 1.0,
        limit: 40.0,
        dampen: 1.0,
        ..Glow::new("bar")
    };
    // The two puff systems' particles, in the light of their two start colours.
    let puffs = |count: i64, life: [i64; 2], speed: [f64; 2], lift: f64, tint: [f64; 3]| Glow {
        count,
        life,
        angle: Some([0.0, 360.0]),
        speed,
        spread: [1.25, 1.25],
        size: [0.39, 1.95],
        cell: 1.0,
        grow: 0.797 / 0.77,
        // Colour over life: an opacity between 0.27 and 1 held from an eighth of the life to nine tenths.
        alpha: 0.65,
        hold: 0.9,
        tint,
        gravity_scale: lift / gravity,
        front: true,
        limit: 0.1,
        dampen: 0.2,
        anim: true,
        ..Glow::new("puff")
    };
    let deep = [227.0, 107.0, 0.0];
    let pale = [255.0, 229.0, 182.0];
    // Steam, per twelve ticks: two SpawnBloodTime rounds of 16..20 at 28.8..36, and the Smoker's puffs (life 0.3 to
    // 0.6 s, rising on gravity modifier -8, its speed in the middle of the ramp).
    push_glow(c, scene_id, FX_BOSS_BLEED, &blood(6, [28.8, 36.0]), gravity, [0.0; 3], &format!("{name} Steam SpawnBloodTime"))?;
    for (count, tint, what) in [(3, deep, "deep"), (3, pale, "pale")] {
        push_glow_art(
            c,
            scene_id,
            FX_BOSS_BLEED,
            &puffs(count, [18, 36], [5.0, 50.0], -8.0 * gravity, tint),
            &puff,
            "orange_puff",
            gravity,
            [0.0; 3],
            &format!("{name} Steam Death Puff Boss {what}"),
        )?;
    }
    // Blow: Death Explode Boss (life 0.5 to 1 s, speed 1 to 70, force up 10 to 50) and its SpawnBlood 90.
    for (count, tint, what) in [(24, deep, "deep"), (24, pale, "pale")] {
        push_glow_art(
            c,
            scene_id,
            FX_BOSS_BURST,
            &puffs(count, [30, 60], [1.0, 70.0], 30.0, tint),
            &puff,
            "orange_puff",
            gravity,
            [0.0; 3],
            &format!("{name} Blow Death Explode Boss {what}"),
        )?;
    }
    push_glow(c, scene_id, FX_BOSS_BURST, &blood(32, [6.0, 30.0]), gravity, [0.0; 3], "Death Explode Boss SpawnBlood")?;
    Ok(())
}

/// `Stun Effect` (resources.assets 4091), which Hornet's and the False Knight's `Stun Start` spawn at them.
fn stun_effect(c: &mut Collected, scene_id: i64, gravity: f64) -> Result<()> {
    // `Stun Effect`'s seven `stun_impact_effect` frames (resources.assets 2248 and on, 308 x 270 at 64 a unit, times the
    // prefab's 3.2) did not fit the arena's effect VRAM beside the Knight's own (they pushed out the focus motes even cut
    // at a unit a cell), so its white burst is the shared light: a flash that swells over the clip's 0.35 s and a ring
    // of streaks.
    push_glow(
        c,
        scene_id,
        FX_HORNET_STUN,
        &Glow { count: 1, life: [21, 21], size: [4.0, 4.0], grow: 2.5, alpha: 0.9, hold: 0.3, front: true, ..Glow::new("disc") },
        gravity,
        [0.0; 3],
        "Stun Effect flash",
    )?;
    push_glow(
        c,
        scene_id,
        FX_HORNET_STUN,
        &Glow {
            count: 8,
            life: [18, 21],
            angle: Some([0.0, 360.0]),
            speed: [20.0, 30.0],
            size: [0.3, 0.3],
            alpha: 0.9,
            hold: 0.4,
            stretch: 0.04,
            front: true,
            ..Glow::new("bar")
        },
        gravity,
        [0.0; 3],
        "Stun Effect streaks",
    )
}

/// Greenpath's Hornet, read from the install (review 12-04, GHK-4 to GHK-7):
///
/// - `FX_BOSS_HIT`: `Hornet Boss 1`'s `EnemyHitEffectsUninfected` (level133:251) spawns `Uninfected Hit Pt`
///   (sharedassets6:472, a ParticleSystem) at her on every hit.
/// - `FX_HORNET_GHOST_*`: the same component flings `Slash Effect Ghost1` and `Ghost2` (resources.assets 5381 and 5232),
///   2 to 3 of each, Ghost1 at 20 to 35 and Ghost2 at 10 to 35 units/s, within 40 degrees either side of the hit's
///   direction. Each ghost is a white tk2d streak on a gravity-free Rigidbody2D that lives as long as its clip (`Slash
///   Ghost 1` 7 frames, `Slash Ghost 2` 6 frames, at 18 fps). Drawn as the shared white `bar` light stretched along
///   its flight, at the top of each count: no texels of their own.
/// - `FX_HORNET_STUN`: `Control` `Stun Start` spawns `Stun Effect` (resources.assets 4091), seven `stun_impact_effect`
///   sprites over its 0.35 s Animator clip at scale 3.2, drawn here as the shared light (see below).
/// - `FX_HORNET_DUST`: `Hard Land` plays `Dust HardLand` (level133:16).
/// - `FX_HORNET_GRASS` and `FX_HORNET_ESCAPE`: the corpse's (`Corpse Hornet 1`, sharedassets105) `Grass` (32) and
///   `Grass Escape` (33), played by its `Jump` and `End` (opaque bursts: see below).
/// - `FX_BOSS_BURST`: the corpse's `Blow` creates `White Wave` (sharedassets6:443), a 151-pixel white disc whose
///   `WaveEffectControl` grows it to five times its size while it fades out, in about 0.57 s.
/// - `FX_HORNET_GHOSTS_1` and `_2`: `Blow`'s `SpawnRandomObjectsV2` of Ghost1 (8) and Ghost2 (2 to 3), at 2 to 35
///   units/s all round. tests/hornet_fight.rs pins these numbers on the cooked tree.
fn collect_uninfected(source: &Source, scene_id: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    prefab_owner(source, c, scene_id, FX_BOSS_HIT, "sharedassets6.assets", 472, gravity, [0.0; 3], None, "Uninfected Hit Pt")?;
    let ghost = |count: i64, life: i64, speed: [f64; 2], angle: [f64; 2]| Glow {
        count,
        life: [life, life],
        angle: Some(angle),
        speed,
        size: [0.3, 0.3],
        alpha: 0.9,
        hold: 0.4,
        stretch: 0.035,
        front: true,
        ..Glow::new("bar")
    };
    for (owner, middle, what) in [
        (FX_HORNET_GHOST_RIGHT, 0.0, "right"),
        (FX_HORNET_GHOST_UP, 90.0, "up"),
        (FX_HORNET_GHOST_LEFT, 180.0, "left"),
        (FX_HORNET_GHOST_DOWN, 270.0, "down"),
    ] {
        let sector = [middle - 40.0, middle + 40.0];
        push_glow(c, scene_id, owner, &ghost(3, 23, [20.0, 35.0], sector), gravity, [0.0; 3], &format!("Slash Effect Ghost1 {what}"))?;
        push_glow(c, scene_id, owner, &ghost(3, 20, [10.0, 35.0], sector), gravity, [0.0; 3], &format!("Slash Effect Ghost2 {what}"))?;
    }
    push_glow(c, scene_id, FX_HORNET_GHOSTS_1, &ghost(8, 23, [2.0, 35.0], [0.0, 360.0]), gravity, [0.0; 3], "Corpse Blow Ghost1 x8")?;
    push_glow(c, scene_id, FX_HORNET_GHOSTS_2, &ghost(3, 20, [2.0, 35.0], [0.0, 360.0]), gravity, [0.0; 3], "Corpse Blow Ghost2 x3")?;
    Ok(())
}

fn collect_hornet(source: &Source, scene_id: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    collect_uninfected(source, scene_id, gravity, c)?;
    stun_effect(c, scene_id, gravity)?;
    prefab_owner(source, c, scene_id, FX_HORNET_DUST, "level133", 16, gravity, [0.0; 3], None, "Dust HardLand")?;
    // The corpse's two grass systems: the emitter path refuses their Limit Velocity's drag, so they are opaque bursts of
    // their own `particle_grass_01` (resources.assets:237, 24 x 36 texels, drawn a unit tall) with the limit (1 unit/s,
    // dampen 0.09) set on the style. Their 40 and 200 blades are cut to the pool's share, as a secret's bursts are.
    let blade = {
        let o = prefab_obj(source, "resources.assets", 237)?;
        let tree = source.read(&o).map_err(|e| e.to_string())?;
        if get(&tree, "m_Name")?.str().as_deref() != Some("particle_grass_01") {
            return err("resources.assets:237 is not particle_grass_01");
        }
        let im = hk_unity::texture::texture_image(source, &o, true).map_err(|e| e.to_string())?.to_rgba();
        [(im, [-1.0 / 3.0, -0.5, 1.0 / 3.0, 0.5])]
    };
    let grass = |count: i64, life: [i64; 2], speed: [f64; 2], angle: [f64; 2], spread: f64| Burst {
        count,
        life,
        speed,
        angle,
        spread: [spread, 0.0],
        gravity_scale: 0.4,
        bounce: 0.0,
        life_loss: 0.0,
        spin: 0.0,
        size: [0.2, 0.4],
        radius: 0.4,
        splash: None,
        fade_from: 0.8,
        zoom: 1.0,
    };
    let limited = |style: &mut Style| {
        style.collision = false;
        style.limit = q(1.0).unwrap_or(65536);
        style.dampen = q(0.09).unwrap_or(0);
    };
    // `Grass` (sharedassets105:32): a half circle up, radius 0.81, 1 to 10 units/s for 0.8 to 1.3 s.
    push_burst_with(c, scene_id, FX_HORNET_GRASS, &grass(16, [48, 78], [1.0, 10.0], [0.0, 180.0], 0.81), &blade, gravity,
        [0.07, -1.38, 0.0], "hornet_grass", "Corpse Hornet 1 Grass", limited)?;
    // `Grass Escape` (sharedassets105:33): a 90-degree arc turned to 227.7 degrees, radius 1.71, 1 to 30 units/s.
    push_burst_with(c, scene_id, FX_HORNET_ESCAPE, &grass(24, [48, 72], [1.0, 30.0], [227.7, 317.7], 1.71), &blade, gravity,
        [0.0; 3], "hornet_grass", "Corpse Hornet 1 Grass Escape", limited)?;
    white_wave(c, scene_id, gravity)
}

fn white_wave(c: &mut Collected, scene_id: i64, gravity: f64) -> Result<()> {
    push_glow(
        c,
        scene_id,
        FX_BOSS_BURST,
        &Glow {
            count: 1,
            life: [34, 34],
            size: [1.51, 1.51],
            grow: 5.0,
            alpha: 1.0,
            hold: 0.0,
            front: true,
            ..Glow::new("disc")
        },
        gravity,
        [0.0; 3],
        "White Wave",
    )
}

fn push_boss_look(c: &mut Collected, scene_id: i64, gravity: f64, look: &BossLook) -> Result<()> {
    for (owner, layers, what) in [
        (FX_BOSS_BLEED, look.bleed, "bleeding"),
        (FX_BOSS_BURST, look.burst, "death burst"),
        (FX_BOSS_HIT, look.hit, "hit flare"),
    ] {
        for l in layers {
            push_glow(
                c,
                scene_id,
                owner,
                &Glow {
                    count: l.count,
                    life: l.life,
                    angle: Some(l.angle),
                    speed: l.speed,
                    spread: l.spread,
                    size: l.size,
                    cell: l.cell,
                    alpha: l.alpha,
                    hold: 0.5,
                    tint: l.tint,
                    gravity_scale: l.gravity_scale,
                    stretch: l.stretch,
                    front: l.front,
                    ..Glow::new("disc")
                },
                gravity,
                [0.0, l.lift, 0.0],
                &format!("{} {what}", look.name),
            )?;
        }
    }
    Ok(())
}

fn named_go(sc: &Scene, name: &str) -> Option<i64> {
    sc.objects
        .iter()
        .find(|o| {
            o.typename == "GameObject"
                && o.tree.get("m_Name").and_then(Value::str).as_deref() == Some(name)
        })
        .map(|o| o.id)
}

/// Rock chips of `Particle Rock Small`: `DebrisParticle` picks one of `rock_01..04`
/// (tk2d collection resources.assets:22286), scale 1.25..2, rigid, ObjectBounce 0.5.
fn rock_frames(source: &Source) -> Result<Vec<(hk_pil::Image, [f64; 4])>> {
    tk2d_named(
        source,
        "resources.assets",
        22286,
        &["rock_01", "rock_02", "rock_03", "rock_04"],
    )
}

/// `HardLandEffect.OnEnable`'s two `Particle Rock Small Shrinker` sprays (resources.assets:4329,
/// `SpawnAndFling` 2..3 each at speed 12..15 from (0, -0.9), angles 95..140 then 40..85): the rocks of a
/// nail hit (`rock_frames`), raised at the Knight as `owner` in each of `scenes`. A burst holds one count,
/// so the 2..3 is cooked as 3 then 2. The rocks lie for `FinishingRigidBody`'s 8 s and shrink away over 1 s.
pub fn collect_hard_land_rocks(
    source: &Source,
    gravity: f64,
    scenes: &[i64],
    owner: i64,
    c: &mut Collected,
) -> Result<()> {
    if scenes.is_empty() {
        return Ok(());
    }
    let rocks = rock_frames(source)?;
    for &scene_id in scenes {
        for (count, angle) in [(3, [95.0, 140.0]), (2, [40.0, 85.0])] {
            push_burst(
                c,
                scene_id,
                owner,
                &Burst {
                    count,
                    life: [540, 540],
                    speed: [12.0, 15.0],
                    angle,
                    spread: [0.0, 0.0],
                    gravity_scale: 1.0,
                    bounce: 0.5,
                    life_loss: 0.0,
                    spin: 300.0,
                    size: [2.2, 3.4],
                    radius: 0.45,
                    splash: None,
                    fade_from: 8.0 / 9.0,
                    zoom: 1.8,
                },
                &rocks,
                gravity,
                [0.0, -0.9, 0.0],
                "rocks",
                "Particle Rock Small Shrinker, 2..3 at the hard landing",
            )?;
        }
    }
    Ok(())
}

/// One sprite the game spawns where a blow lands, all tk2dSprites of the `EnemyHitEffects` collection
/// (resources.assets:21014) whose animator plays one clip of library resources.assets:21298 once and is then recycled.
/// Its quarter turns are owners of their own, `owner | turn`, sharing one sheet. The frames keep their place against the
/// prefab's origin on one canvas, and each turn's emitter stands at that canvas's centre turned with it. Drawn as light
/// (`light_frames`), after every other effect in the art budget, so it never displaces one.
struct HitSprite {
    owner: i64,
    clip: usize,
    name: &'static str,
    fps: f64,
    frames: &'static [usize],
    scale: f64,
    /// World units the cells are cut for, less than the size drawn.
    cell: f64,
    key: &'static str,
    what: &'static str,
    /// Columns its cells are cut in (1, or 2 for a clip twice as wide as it is high).
    tiles: i64,
    /// Drawn as it is under this colour instead of added as light.
    tint: Option<[i64; 3]>,
}
/// `Block Hit v2` (resources.assets:4957): a TinkEffect's `blockEffect` and the `blockHitPrefab` of a refused blow. The art
/// lies left of the origin (the spark opens back toward the Knight); spawned turned by the slash's direction (right, up,
/// left, down).
pub const FX_TINK: i64 = FX_OWNER | 0x70;
/// `Slam Effect` and `Slam Effect R` (resources.assets:5386): the flash along the ground under a boss's slam, turned to the
/// wall or roof the Gruz Mother hits.
pub const FX_SLAM: i64 = FX_OWNER | 0x74;
/// `Nail Clash Effect` (resources.assets:6616): `nail_clash_tink`'s spark where a blade parries the nail, at the Knight, in
/// a random turn (its RandomRotation).
pub const FX_CLASH: i64 = FX_OWNER | 0x78;
const HIT_SPRITES: [HitSprite; 3] = [
    HitSprite {
        owner: FX_TINK,
        clip: 2,
        name: "Block",
        fps: 20.0,
        frames: &[43, 42, 44, 41],
        scale: 1.0,
        cell: 1.6,
        key: "block_hit",
        what: "TinkEffect blockEffect, Block Hit v2",
        tiles: 1, tint: None,
    },
    HitSprite {
        owner: FX_SLAM,
        clip: 5,
        name: "Slam",
        fps: 18.0,
        frames: &[59, 60, 58, 56, 57, 55],
        scale: 1.0,
        cell: 3.0,
        key: "slam",
        what: "Slam Effect R",
        tiles: 1, tint: None,
    },
    HitSprite {
        owner: FX_CLASH,
        clip: 18,
        name: "Nail Clash",
        fps: 20.0,
        frames: &[117, 116, 118, 119],
        scale: 1.2,
        cell: 2.2,
        key: "nail_clash",
        what: "Nail Clash Effect",
        tiles: 1, tint: None,
    },
];

/// The scenes of each of `HIT_SPRITES`, in its order.
pub type HitScenes = [Vec<i64>; 3];

pub fn collect_hit_sprites(source: &Source, gravity: f64, scenes: &HitScenes, c: &mut Collected) -> Result<()> {
    for (sprite, scenes) in HIT_SPRITES.iter().zip(scenes) {
        if !scenes.is_empty() {
            collect_hit_sprite(source, gravity, scenes, sprite, (21298, 21014), None, c)?;
        }
    }
    Ok(())
}

struct FixedPose {
    at: [f64; 2],
    degrees: f64,
    scale: [f64; 2],
}

/// resources.assets:4666 Hard Land Effect, children of Dust, Grass, Bone
/// and Metal. Their parents are identity and all four child transforms
/// (9893, 9964, 8781, 10011) are identical. Spa and Wet have no lines.
pub fn collect_impact_lines(source: &Source, gravity: f64, scenes: &[i64], c: &mut Collected) -> Result<()> {
    let lines = HitSprite {
        owner: super::HERO_HARD_LAND_OWNER,
        clip: 12,
        name: "Impact Lines",
        fps: 25.0,
        frames: &[100, 99, 101, 98],
        scale: 1.0,
        cell: 2.0,
        key: "hard_land_lines",
        what: "Hard Land Effect, Impact Lines",
        tiles: 1, tint: None,
    };
    let pose = FixedPose {
        at: [-0.042785645, -1.4000001],
        degrees: 2.0 * 0.5452638_f64.atan2(0.8382646).to_degrees(),
        scale: [0.5, 1.3],
    };
    collect_hit_sprite(source, gravity, scenes, &lines, (21298, 21014), Some(pose), c)
}

fn collect_hit_sprite(
    source: &Source, gravity: f64, scenes: &[i64], sprite: &HitSprite,
    (library, collection): (i64, i64), fixed: Option<FixedPose>, c: &mut Collected,
) -> Result<()> {
    const FILE: &str = "resources.assets";
    let library = source.read(&prefab_obj(source, FILE, library)?).map_err(|e| e.to_string())?;
    let clip = get(&library, "clips")?.list().and_then(|l| l.get(sprite.clip)).ok_or("no such clip")?;
    let frames = get(clip, "frames")?.list().unwrap_or(&[]);
    let ids: Vec<usize> = frames
        .iter()
        .map(|f| get(f, "spriteId").ok().and_then(Value::int).unwrap_or(-1) as usize)
        .collect();
    let same_collection = frames
        .iter()
        .all(|f| get(f, "spriteCollection").ok().and_then(Value::pptr) == Some((0, collection)));
    if get(clip, "name")?.str().as_deref() != Some(sprite.name)
        || get(clip, "fps")?.float() != Some(sprite.fps)
        || get(clip, "wrapMode")?.int() != Some(2)
        || ids != sprite.frames
        || !same_collection
    {
        return err(format!("{}'s clip `{}` changed shape", sprite.what, sprite.name));
    }
    let art = tk2d_ids(source, FILE, collection, &ids)?;
    push_hit_frames(gravity, scenes, sprite, fixed, art, c)
}

/// `DustyPlatform.OnCollisionEnter2D` and `LiftPlatform`'s: a landing from above fills the platform with `Plat Dust`
/// (resources.assets:14497), or in Greenpath `Plat Grass` (sharedassets27.assets:759), scaled to the collider less
/// `inset`, at `area * dustRateAreaFactor + dustRateConstant` a second for 0.3 s up to the system's own cap.
/// LiftPlatform's own system (Crossroads_07) is `Plat Dust` along the platform's line at its own rate.
///
/// The guest finds the platform the Knight landed on by these emitters, so each carries its size where a seed would be:
/// `source` is the box's width and height in eighths of a unit, a byte each, and the guest scales the unit box by it.
/// Not cooked: `Plat Stream Dust` (squashed Hierarchy particles) and the chance of `Plat Rocks`.
pub fn collect_platforms(source: &Source, sc: &Scene, scene_id: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    let mut seats: Vec<(i64, [f64; 3], [f64; 2], &str, i64, i64)> = Vec::new();
    for o in &sc.objects {
        let lift = o.typename == "LiftPlatform";
        if !(lift || o.typename == "DustyPlatform") || i(&o.tree, "m_Enabled")? == 0 {
            continue;
        }
        let gid = i(get(&o.tree, "m_GameObject")?, "m_PathID")?;
        if !sc.active(gid) {
            continue;
        }
        let parts = crate::common::components(sc, gid)?;
        let body = parts.iter().find(|p| p.1 == "BoxCollider2D").ok_or("platform without a box")?.2;
        let size = get(body, "m_Size")?;
        let at = sc.point(gid, 0.0, 0.0, 0.0).map_err(|e| e.to_string())?;
        let (w, h) = (f(size, "x")?, f(size, "y")?);
        let (file, prefab, inset, rate) = if lift {
            let emission = part_rate(sc, i(get(&o.tree, "dustParticle")?, "m_PathID")?)?;
            ("resources.assets", 14497, 0.0, emission)
        } else {
            let prefab = i(get(&o.tree, "dustPrefab")?, "m_PathID")?;
            let file = match prefab {
                14497 => "resources.assets",
                759 => "sharedassets27.assets",
                _ => return err(format!("unknown dustPrefab {prefab}")),
            };
            let inset = f(&o.tree, "inset")?;
            let area = (w - inset) * (h - inset);
            (file, prefab, inset, area * f(&o.tree, "dustRateAreaFactor")? + f(&o.tree, "dustRateConstant")?)
        };
        let cap = if lift { POOL_CAPACITY } else if prefab == 759 { 10 } else { 12 };
        let count = (py_round(rate * 0.3)).clamp(1, cap);
        let height = if lift { 0.0 } else { h - inset };
        seats.push((gid, at, [w - inset, height], file, prefab, count));
    }
    seats.sort_by_key(|s| s.0);
    if seats.len() > 32 {
        return err(format!("{} dusty platforms, past the owners' 32", seats.len()));
    }
    for (n, (_, at, [w, h], file, prefab, count)) in seats.into_iter().enumerate() {
        // `dustPrefab` names the system itself: its object is the prefab.
        let system = source.read(&prefab_obj(source, file, prefab)?).map_err(|e| e.to_string())?;
        let whole = prefab_obj(source, file, i(get(&system, "m_GameObject")?, "m_PathID")?)?;
        let mut found = prefab_emitters_obj(source, &whole, gravity, at, None, true)?;
        let [e] = &mut found[..] else { return err("a platform's dust is one system") };
        e.style.count = count;
        let eighths = |v: f64| py_round(v * 8.0).clamp(0, 255);
        let owner = FX_PLATFORM + n as i64;
        push_found(c, scene_id, owner, found, "platform landing dust", [0.0; 3])?;
        let row = c.emitters.last_mut().ok_or("no platform emitter")?;
        row.source = eighths(w) << 8 | eighths(h);
        row.basis = [[65536, 0, 0], [0, 65536, 0], [0, 0, 65536]];
    }
    Ok(())
}

/// A scene particle system's constant emission rate.
fn part_rate(sc: &Scene, id: i64) -> Result<f64> {
    let ps = sc.objects.iter().find(|o| o.id == id).ok_or("no such particle system")?;
    f(get(get(&ps.tree, "EmissionModule")?, "rateOverTime")?, "scalar")
}

/// The hot spring (`Spa Region`): `Splash In Small` (resources.assets:6506) and `Splash Out Small` (6510) stand at the
/// Knight on the water line, SplashAnimator scaling each 1.5 to 2 (its middle here), and `Enter` flings 6 to 8
/// `Spatter White R` (4973) to either side. The droplet's cells are its first sprite and the third of its splash.
pub fn collect_hot_spring(source: &Source, gravity: f64, scene_id: i64, c: &mut Collected) -> Result<()> {
    let splash = |owner, clip, name, frames, key, what| HitSprite {
        owner, clip, name, fps: 15.0, frames, scale: 1.75, cell: 2.0, key, what, tiles: 2, tint: None,
    };
    let rows = [
        splash(FX_SPRING_IN, 3, "Splash_into_water", &[52, 49, 54, 50, 48, 53, 51][..], "spring_in", "Splash In Small"),
        splash(FX_SPRING_OUT, 2, "Splash_out_of_water", &[56, 59, 57, 55, 58, 62, 61, 60][..], "spring_out", "Splash Out Small"),
    ];
    for row in &rows {
        let pose = FixedPose { at: [0.0; 2], degrees: 0.0, scale: [1.0; 2] };
        collect_hit_sprite(source, gravity, &[scene_id], row, (23874, 21699), Some(pose), c)?;
    }
    let drops = [3583, 2851]
        .iter()
        .map(|&id| native(source, "resources.assets", id))
        .collect::<Result<Vec<_>>>()?;
    for angle in [[45.0, 70.0], [115.0, 135.0]] {
        push_burst_with(
            c,
            scene_id,
            FX_SPRING_IN,
            &Burst {
                count: 8,
                life: [60, 120],
                speed: [5.0, 15.0],
                angle,
                spread: [0.0, 0.0],
                gravity_scale: 0.75,
                bounce: 0.0,
                life_loss: 0.0,
                spin: 0.0,
                size: [0.5, 0.9],
                radius: 0.3,
                splash: Some((1, 12, 4)),
                fade_from: 0.8,
                zoom: 1.0,
            },
            &drops,
            gravity,
            [0.0; 3],
            "spatter_white",
            "Spa Region Spatter White R",
            |s| s.additive |= 2 << 4,
        )?;
    }
    // `Splash In Big`, for a dive or a hard landing: sixty drops straight up and `Splash In Black` (6507), drawn at its
    // scale in the small splash's own cells, which the room has no space to hold twice.
    push_burst_with(c, scene_id, FX_SPRING_BIG, &Burst {
        count: 60, life: [60, 120], speed: [10.0, 30.0], angle: [80.0, 100.0], spread: [0.0, 0.0], gravity_scale: 0.75,
        bounce: 0.0, life_loss: 0.0, spin: 0.0, size: [0.5, 0.9], radius: 1.0, splash: Some((1, 12, 4)), fade_from: 0.8,
        zoom: 1.0,
    }, &drops, gravity, [0.0; 3], "spatter_white", "Spa Region Splash In Big", |_| {})?;
    let black = HitSprite { owner: FX_SPRING_BIG, scale: 2.0, tint: Some([0; 3]), ..rows[0] };
    let pose = FixedPose { at: [0.0; 2], degrees: 0.0, scale: [1.0; 2] };
    collect_hit_sprite(source, gravity, &[scene_id], &black, (23874, 21699), Some(pose), c)?;

    let scene = Scene::new(source, "level62").map_err(|e| e.to_string())?;
    let child = |name: &str| named_go(&scene, name).ok_or_else(|| format!("the hot spring has no {name}"));
    // `Ripple`: `Ripple Water`, 70 cels of one thin line at 20 a second. Four of them, one picked every cel's time.
    let line = tk2d_ids(source, "resources.assets", 21699, &[79, 73, 125, 106])?;
    let (mut line, mut u) = registered_frames(&line);
    for (k, v) in u.iter_mut().enumerate() {
        *v *= [0.74, 1.7][k % 2];
    }
    for (_, b) in &mut line {
        *b = u;
    }
    // The line lights six of its canvas's 32 rows and the bank keeps those alone, so its quad is that band: a stretched
    // one, which needs a speed to lie along (it moves a fortieth of a unit in its life).
    let (side, speed) = (u[2] - u[0], 0.5);
    let band = side * 6.0 / 32.0;
    push_glow_art(c, scene_id, FX_SPRING_RIPPLE, &Glow {
        life: [3; 2], size: [band; 2], cell: side, stretch: (side - band) / 2.0 / speed, velocity: [speed, 0.0],
        hold: 1.0, front: true, rotation: Some(0.0), ..Glow::new("block")
    }, &light_frames(&line), "spring_ripple", gravity, [(u[0] + u[2]) / 2.0, 0.0, 0.0], "Spa Region Ripple")?;
    // The motes and steam about the Knight while he stands in it, a tenth of a second of each system's own rate.
    // `Spa Glows Front` is drawn as `Spa Glows` at its own height: a sixth smaller and slower to rise in the original,
    // which is not worth one of the guest's 253 styles.
    for (name, count, at) in [("Spa Glows", 2, -0.68), ("Spa Glows", 2, -1.0), ("Spa Steam", 4, -0.04)] {
        let gid = child(name)?;
        let from = scene.point(gid, 0.0, 0.0, 0.0).map_err(|e| e.to_string())?;
        let mut x = Ext::default();
        let Found::Emitter(e) = part_emitter_ext(
            source, &scene, gid, gravity, true, true, Some(count), true, true, Some(&mut x),
        )? else { return err(format!("{name} is missing")) };
        let mut e = *e;
        for (k, row) in e.matrix.iter_mut().take(3).enumerate() {
            row[3] -= from[k];
        }
        e.matrix[1][3] += at;
        e.style.rate = q(count as f64 * 10.0)?;
        register_particle(source, scene_id, c, FX_SPRING_GLOW, name, e, x)?;
    }
    // `Heal HP`: `Spa Heal HP Burst` at the Knight for every mask, 0.1 s at 500 a second.
    let prefabs = Scene::new(source, "sharedassets31.assets").map_err(|e| e.to_string())?;
    let mut x = Ext::default();
    let Found::Emitter(e) = part_emitter_ext(
        source, &prefabs, 243, gravity, true, true, Some(50), true, true, Some(&mut x),
    )? else { return err("Spa Heal HP Burst is missing") };
    let mut e = *e;
    for row in e.matrix.iter_mut().take(3) {
        row[3] = 0.0;
    }
    register_particle(source, scene_id, c, FX_SPRING_HEAL, "Spa Heal HP Burst", e, x)
}

/// `Slash Reaction`, the FSM on Greenpath's thorns: a nail blow flings two or three `Spatter Orange` (resources.assets:5603)
/// back from the thorns, flashes `Slash Impact` (sharedassets39.assets:67) and drops `Thorn Cut Grass`
/// (sharedassets134.assets:2). `FX_THORN | turn`, by the blow: 0 right, 1 up, 2 left, 3 down.
pub const FX_THORN: i64 = FX_OWNER | 0xA0;

pub fn collect_thorns(source: &Source, gravity: f64, scenes: &[i64], c: &mut Collected) -> Result<()> {
    let drops = [2261, 1662].iter().map(|&id| native(source, "resources.assets", id)).collect::<Result<Vec<_>>>()?;
    let leaves = prefab_obj(source, "sharedassets134.assets", 2)?;
    for &scene in scenes {
        for (turn, fling) in [[110.0, 150.0], [225.0, 315.0], [30.0, 70.0], [45.0, 115.0]].into_iter().enumerate() {
            let owner = FX_THORN + turn as i64;
            push_burst_with(c, scene, owner, &Burst {
                count: 3, life: [60, 120], speed: [14.0, 18.0], angle: fling, spread: [0.0, 0.0], gravity_scale: 0.75,
                bounce: 0.0, life_loss: 0.0, spin: 0.0, size: [0.36 * 0.7, 0.36 * 1.3], radius: 0.18,
                splash: Some((1, 12, 4)), fade_from: 0.8, zoom: 1.0,
            }, &drops, gravity, [0.0; 3], "spatter_orange", "Slash Reaction Spatter Orange", |s| s.additive |= 1 << 4)?;
            // One long streak within 20 degrees of the blow.
            let along = 90.0 * turn as f64;
            push_glow(c, scene, owner, &Glow {
                life: [10; 2], angle: Some([along - 20.0, along + 20.0]), speed: [14.0, 16.0], size: [0.3; 2], stretch: 0.14,
                hold: 0.35, tint: [250.0, 245.0, 255.0], front: true, ..Glow::new("bar")
            }, gravity, [0.0; 3], "Slash Reaction Slash Impact")?;
            let found = prefab_emitters_obj(source, &leaves, gravity, [0.0; 3], None, true)?;
            push_found(c, scene, owner, found, "Slash Reaction Thorn Cut Grass", [0.0; 3])?;
        }
    }
    Ok(())
}

/// What stands in for the Knight while a hazard has him (`HeroController.DieFromHazard`): the spawned `Knight Spike
/// Death` (resources.assets:6517) or `Knight Acid Death` (5764), whose sprites are the Knight's own (library 20600).
/// `HAZARD_DEATH | type`, DamageHero's 2 (spikes) or 3 (acid): game/src/fx.rs.
pub const FX_SPIKE_DEATH: i64 = FX_OWNER | 0x7C | 2;
pub const FX_ACID_DEATH: i64 = FX_OWNER | 0x7C | 3;

/// A clip of the Knight's library: its frames in play order, checked against what the poses below were written for.
fn knight_clip(source: &Source, clip: usize, name: &str, fps: f64, ids: &[usize]) -> Result<Vec<(hk_pil::Image, [f64; 4])>> {
    const FILE: &str = "resources.assets";
    let library = source.read(&prefab_obj(source, FILE, 20600)?).map_err(|e| e.to_string())?;
    let clip = get(&library, "clips")?.list().and_then(|l| l.get(clip)).ok_or("no such Knight clip")?;
    let frames = get(clip, "frames")?.list().unwrap_or(&[]);
    let found = frames.iter().map(|f| i(f, "spriteId").map(|v| v as usize)).collect::<Result<Vec<_>>>()?;
    if get(clip, "name")?.str().as_deref() != Some(name) || (f(clip, "fps")? - fps).abs() > 0.001 || found != ids {
        return err(format!("the Knight's clip {name} changed shape"));
    }
    tk2d_ids(source, FILE, 20598, ids)
}

/// One sprite clip drawn as it is (not as light) in front of the Knight's place, `scale` and `at` its transform's own.
#[allow(clippy::too_many_arguments)]
fn push_pose(
    c: &mut Collected, scene_id: i64, owner: i64, g: Glow, art: &[(hk_pil::Image, [f64; 4])], tint: [i64; 3],
    at: [f64; 2], scale: f64, key: &str, gravity: f64, what: &str,
) -> Result<()> {
    let (frames, u) = registered_frames(art);
    let side = (u[2] - u[0]).max(u[3] - u[1]) * scale;
    let origin = [at[0] + (u[0] + u[2]) * 0.5 * scale, at[1] + (u[1] + u[3]) * 0.5 * scale, 0.0];
    let life = g.life[0] as f64;
    push_glow_art(c, scene_id, owner, &Glow {
        size: [side; 2], cell: side, anim: true, front: true, hold: (life - 1.0) / life, rotation: Some(0.0),
        drawn: Some(tint), ..g
    }, &frames, key, gravity, origin, what)
}

/// Tutorial_01, Crossroads_21, Crossroads_22 and Crossroads_ShamanTemple, whose own particles fill the effect VRAM.
const TURNED_FLING: [i64; 4] = [0, 18, 21, 44];

pub fn collect_hazard_deaths(source: &Source, gravity: f64, spikes: &[i64], acid: &[i64], c: &mut Collected) -> Result<()> {
    const WHITE: [i64; 3] = [128; 3];
    // The antic is the fling's first sprite: cut from the same canvas, the bank stores it once.
    knight_clip(source, 213, "Spike Death Antic", 15.0, &[139])?;
    let fling = knight_clip(source, 24, "Spike Death", 15.0, &[139, 143, 140, 145, 141, 142, 144, 499])?;
    let antic = [registered_frames(&fling).0[0].clone()];
    for &scene in spikes {
        push_pose(c, scene, FX_SPIKE_DEATH, Glow { life: [18; 2], ..Glow::new("block") },
            &antic, WHITE, [0.0; 2], 1.0, "spike_death_antic", gravity, "Knight Spike Death, Spike Death Antic")?;
        // `Pierces` is turned a quarter: its three streaks (`Pierce Spike`, 7 frames at 24 a second, near 6 units long
        // at scale 1) run up through him within 20 degrees of straight. Drawn as one fan of the stretched light bar the
        // other streaks are, at their middle length.
        push_glow(c, scene, FX_SPIKE_DEATH, &Glow {
            count: 3,
            life: [17; 2],
            angle: Some([70.0, 110.0]),
            speed: [9.0; 2],
            size: [0.35; 2],
            stretch: 0.3,
            hold: 0.5,
            front: true,
            ..Glow::new("bar")
        }, gravity, [0.5, 0.75, 0.0], "Knight Spike Death, Pierce Effect")?;
        // `Fling`: 20 units a second at 80 to 100 degrees, gravity scale 0.7, the clip once. The one particle leaves
        // when `Stab`'s 0.3 s wait is over, which is the system's first interval.
        let up = Glow {
            rate: 60.0 / 18.0, life: [32; 2], angle: Some([80.0, 100.0]), speed: [20.0; 2], gravity_scale: 0.7, ..Glow::new("block")
        };
        // The clip is half a turn head first. A room without space for its cels turns the first one instead.
        let (up, art, key) = if TURNED_FLING.contains(&scene) {
            (Glow { spin: -180.0 * 60.0 / 32.0, ..up }, &antic[..], "spike_death_antic")
        } else {
            (up, &fling[..], "spike_death")
        };
        push_pose(c, scene, FX_SPIKE_DEATH, up, art, WHITE, [0.0; 2], 1.0, key, gravity, "Knight Spike Death, Spike Death")?;
    }
    if acid.is_empty() {
        return Ok(());
    }
    // The clip at 12 a second, looping from its third frame, over the 48 ticks he is gone.
    let once = knight_clip(source, 23, "Acid Death", 12.0, &[135, 136, 137, 133, 134, 138])?;
    let dissolve: Vec<_> = [0, 1, 2, 3, 4, 5, 2, 3, 4, 5].map(|k| once[k].clone()).into();
    let splash = tk2d_ids(source, "resources.assets", 21699, &[56, 59, 57, 55, 58, 62, 61, 60])?;
    let resources = Scene::new(source, "resources.assets").map_err(|e| e.to_string())?;
    let root = *resources.go_transform.get(&5764).ok_or("Knight Acid Death has no transform")?;
    let root = resources.world(root).map_err(|e| e.to_string())?;
    for &scene in acid {
        // `Effects`: down at 8 units a second, a tenth of it lost each physics step (50 a second).
        push_pose(c, scene, FX_ACID_DEATH, Glow {
            life: [50; 2], velocity: [0.0, -8.0], limit: 0.0, dampen: 1.0 - 0.9f64.powf(50.0 / 60.0), ..Glow::new("block")
        }, &dissolve, WHITE, [0.0; 2], 1.0, "acid_death", gravity, "Knight Acid Death, Acid Death")?;
        // `Splash Out Medium`: the sprite tinted (0.044, 0.397, 0.294), scale 2.5, 15 frames a second.
        push_pose(c, scene, FX_ACID_DEATH, Glow { life: [32; 2], ..Glow::new("block") },
            &splash, [6, 51, 38], [0.21, -1.55], 2.5, "acid_splash", gravity, "Knight Acid Death, Splash Out Medium")?;
        // What each cloud has given off by `HAZARD RELOAD`, 48 ticks in: the rate's rise over the first 0.4 and 0.6 s
        // and its 200 a second after, up to the system's own cap.
        for (gid, name, system_cap, count) in [(5139, "Spore Cloud", 100, 100), (5243, "Bub Cloud", 50, 50), (6525, "Acid Steam", 15, 15)] {
            let mut x = Ext::default();
            let Found::Emitter(e) = part_emitter_ext(
                source, &resources, gid, gravity, true, true, Some(count), true, true, Some(&mut x),
            )? else { return err(format!("{name} is missing")); };
            let mut e = *e;
            assert!(count <= system_cap && count <= POOL_CAPACITY);
            e.style.rate = q(count as f64 / 0.8)?;
            // The prefab's own place in the file: the guest raises it at the Knight.
            for (row, from) in e.matrix.iter_mut().zip(root).take(3) {
                row[3] -= from[3];
            }
            register_particle(source, scene, c, FX_ACID_DEATH, name, e, x)?;
        }
    }
    Ok(())
}

/// Wet's single Animator (resources.assets:14049, controller 1397) uses a
/// SpriteRenderer instead of a tk2d library. It plays wet_land once at 18 Hz.
pub fn collect_wet_landing(source: &Source, gravity: f64, scenes: &[i64], c: &mut Collected) -> Result<()> {
    const FILE: &str = "resources.assets";
    let splash = HitSprite {
        owner: super::HERO_HARD_LAND_OWNER, clip: 1135, name: "wet_land000", fps: 18.0,
        frames: &[1425, 3040, 2453, 1656, 2950],
        scale: 2.8300571 * 1.0588634, cell: 2.0, key: "wet_land", what: "Hard Land Effect, Wet", tiles: 1, tint: None,
    };
    let clip = source.read(&prefab_obj(source, FILE, splash.clip as i64)?).map_err(|e| e.to_string())?;
    let anim = crate::title_clips::read(&clip);
    let track = anim.curves.iter().find(|v| v.pptr && !v.keys.is_empty()).ok_or("wet landing sprite track")?;
    let fade = anim.curves.iter().find(|v| !v.pptr && v.attribute == 304273561 && !v.keys.is_empty())
        .ok_or("wet landing opacity track")?;
    let fps = splash.fps as f32;
    if get(&clip, "m_Name")?.str().as_deref() != Some(splash.name)
        || get(&clip, "m_SampleRate")?.float() != Some(splash.fps)
        || (anim.length * fps - splash.frames.len() as f32).abs() > 0.001
        || !anim.sprites.iter().map(|&id| id as usize).eq(splash.frames.iter().copied())
        || (0..splash.frames.len()).any(|k| track.frame_at((k as f32 + 0.5) / fps) != k)
    {
        return err("wet landing clip changed shape");
    }
    let art = anim.sprites.iter().map(|&id| native(source, FILE, id)).collect::<Result<Vec<_>>>()?;
    // Combine Wet (10257) and its only child's local transform (10472).
    let pose = FixedPose {
        at: [-0.02 * 1.0588635, 0.81 - 1.52 * 1.0588634],
        degrees: 0.0,
        scale: [1.0; 2],
    };
    push_hit_frames(gravity, scenes, &splash, Some(pose), art, c)?;
    let style = c.styles.iter_mut().find(|s| s.texture == "fx:wet_land").ok_or("wet landing style")?;
    for (n, sample) in style.samples.iter_mut().enumerate() {
        let opacity = fade.at(n as f32 * anim.length / 32.0).clamp(0.0, 1.0);
        sample.alpha = [py_round(f64::from(opacity) * 255.0); 2];
    }
    Ok(())
}

fn push_hit_frames(
    gravity: f64, scenes: &[i64], sprite: &HitSprite, fixed: Option<FixedPose>,
    art: Vec<(hk_pil::Image, [f64; 4])>, c: &mut Collected,
) -> Result<()> {
    let (mut placed, mut u) = registered_frames(&art);
    let (w, h) = (placed[0].0.width, placed[0].0.height);
    // Apply nonuniform scaling around the shared animation pivot before
    // the square texture sheet is centred. Guest quads stay square.
    if let Some(pose) = fixed.as_ref().filter(|p| p.scale != [1.0; 2]) {
        for (i, v) in u.iter_mut().enumerate() {
            *v *= pose.scale[i % 2];
        }
        let width = (w as f64 * pose.scale[0]).round().max(1.0) as usize;
        let height = (h as f64 * pose.scale[1]).round().max(1.0) as usize;
        for (im, b) in &mut placed {
            *im = im.resize(width, height, hk_pil::resample::Filter::Lanczos);
            *b = u;
        }
    }
    let centre = [(u[0] + u[2]) / 2.0 * sprite.scale, (u[1] + u[3]) / 2.0 * sprite.scale];
    // A wide clip in `tiles` columns, each a cell of its own: the art's cells are square and at most 32 texels.
    let width = (u[2] - u[0]) * sprite.scale;
    let side = (width / sprite.tiles as f64).max((u[3] - u[1]) * sprite.scale);
    let light: Vec<_> = (0..sprite.tiles)
        .map(|tile| {
            let column: Vec<_> = placed
                .iter()
                .map(|(im, b)| {
                    let (w, h) = (im.width as i64, im.height as i64);
                    let part = im.crop_int(w * tile / sprite.tiles, 0, w * (tile + 1) / sprite.tiles, h);
                    let wide = (b[2] - b[0]) / sprite.tiles as f64;
                    (part, [b[0] + wide * tile as f64, b[1], b[0] + wide * (tile + 1) as f64, b[3]])
                })
                .collect();
            light_frames(&column)
        })
        .collect();
    let life = (60.0 * art.len() as f64 / sprite.fps).round() as i64;
    for &scene_id in scenes {
        // One emitter: the guest turns it to the blow (particles.rs `spawn_directed`).
        for tile in 0..sprite.tiles {
            let degrees = fixed.as_ref().map_or(0.0, |pose| pose.degrees);
            let (s, k) = degrees.to_radians().sin_cos();
            let at = fixed.as_ref().map_or([0.0; 2], |p| p.at);
            let origin = [at[0] + centre[0] * k - centre[1] * s, at[1] + centre[0] * s + centre[1] * k, 0.0];
            push_glow_art(
                c,
                scene_id,
                sprite.owner,
                &Glow {
                    count: 1,
                    life: [life, life],
                    size: [side, side],
                    cell: sprite.cell,
                    alpha: 1.0,
                    hold: 1.0,
                    front: true,
                    anim: true,
                    rotation: Some(degrees),
                    drawn: sprite.tint,
                    ..Glow::new("block")
                },
                &light[tile as usize],
                &if sprite.tiles == 1 { sprite.key.to_string() } else { format!("{}{tile}", sprite.key) },
                gravity,
                [origin[0] + (tile as f64 - (sprite.tiles - 1) as f64 / 2.0) * width / sprite.tiles as f64, origin[1], 0.0],
                sprite.what,
            )?;
        }
    }
    Ok(())
}

/// The crows of King's Pass's opening fall. `Initial Fall Impact` (Tutorial_01, level6) FSM `Control`,
/// state `Flock`, plays its child `Flock`: one ParticleSystem (no crow objects, `playOnAwake` off) of 24
/// grey silhouettes (1 s at 24 a second) thrown up and to the left from a cone (22.6 degrees about the
/// system's +Z) at 50..80 units a second, 4..7 units across, rising on gravity -0.18, flapping through the
/// four tiles of `flying_bug_silhouette` 11 times over a 3 s life. The authored numbers are asserted and the
/// style built from them; not reproduced: the cone's 1.99 radius (they start at its apex), the velocity
/// over lifetime (x 0..-6) and the fade over the last sixth of the life (they are off screen by then).
fn collect_opening(
    source: &Source,
    sc: &Scene,
    scene_id: i64,
    gravity: f64,
    c: &mut Collected,
) -> Result<()> {
    let impact = named_go(sc, "Initial Fall Impact").ok_or("no Initial Fall Impact")?;
    let flock = kid(&kids(sc, impact)?, "Flock").ok_or("no Flock under Initial Fall Impact")?;
    let components = component_records(sc, flock);
    let component = |kind: &str| -> Result<&Value> {
        components
            .iter()
            .find(|r| r.1 == kind)
            .map(|r| r.2)
            .ok_or_else(|| format!("Flock has no {kind}"))
    };
    let ps = component("ParticleSystem")?;
    let initial = get(ps, "InitialModule")?;
    let range = |key: &str| -> Result<[f64; 2]> { Ok(sorted2(values(get(initial, key)?, 0.0)?)) };
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
    let emission = get(ps, "EmissionModule")?;
    let shape = get(ps, "ShapeModule")?;
    let uv = get(ps, "UVModule")?;
    let authored = near(range("startLifetime")?, [3.0, 3.0])
        && near(range("startSpeed")?, [50.0, 80.0])
        && near(range("startSize")?, [4.0, 7.0])
        && near(values(get(initial, "gravityModifier")?, 0.0)?, [-0.18, -0.18])
        && near(values(get(emission, "rateOverTime")?, 0.0)?, [24.0, 24.0])
        && (f(ps, "lengthInSec")? - 1.0).abs() < 1e-3
        && i(ps, "looping")? == 0
        && i(shape, "type")? == 4
        && (f(shape, "angle")? - 22.6).abs() < 0.05
        && i(uv, "tilesX")? == 4
        && i(uv, "tilesY")? == 1
        && (f(uv, "cycles")? - 11.0).abs() < 1e-3;
    if !authored {
        return err("Initial Fall Impact's Flock is not the authored system");
    }
    let rotation = range("startRotation")?.map(f64::to_degrees);
    let colour = get(get(initial, "startColor")?, "maxColor")?;
    let grey = f(colour, "r")?;
    // The cone's axis is the system's +Z, seen in the plane of the screen.
    let tid = *sc.go_transform.get(&flock).ok_or("Flock has no transform")?;
    let m = sc.world(tid).map_err(|e| e.to_string())?;
    let heading = m[1][2].atan2(m[0][2]).to_degrees();
    let at = [m[0][3], m[1][3], m[2][3]];
    // The art: the renderer's material's sheet, cut into its four tiles (left to right).
    let renderer = component("ParticleSystemRenderer")?;
    let materials = get(renderer, "m_Materials")?.list().unwrap_or(&[]);
    let mo = sc.deref(materials.first().ok_or("Flock has no material")?).map_err(|e| e.to_string())?;
    let mat = source.read(&mo).map_err(|e| e.to_string())?;
    let props = get(&mat, "m_SavedProperties")?;
    let tex_ref = get(pair(get(props, "m_TexEnvs")?, "_MainTex")?, "m_Texture")?;
    let texture = source.deref(&mo.file, tex_ref).map_err(|e| e.to_string())?;
    let sheet_image = hk_unity::texture::texture_image(source, &texture, true).map_err(|e| e.to_string())?;
    let tile = sheet_image.width / 4;
    let frames: Vec<(hk_pil::Image, [f64; 4])> = (0..4)
        .map(|k| {
            let cell = sheet_image
                .crop_int((k * tile) as i64, 0, ((k + 1) * tile) as i64, sheet_image.height as i64)
                .to_rgba();
            (cell, [-0.5, -0.5, 0.5, 0.5])
        })
        .collect();
    let burst = Burst {
        count: 24,
        life: [180, 180],
        speed: [50.0, 80.0],
        angle: [heading - 22.6, heading + 22.6],
        spread: [0.0, 0.0],
        gravity_scale: -0.18,
        bounce: 0.0,
        life_loss: 0.0,
        spin: 0.0,
        size: [4.0, 7.0],
        radius: 0.4,
        splash: None,
        fade_from: 1.0,
        zoom: 4.0,
    };
    let key = "flock";
    let texture_key = format!("fx:{key}");
    let (art, side) = sheet(&frames)?;
    let mut style = burst_style(&burst, side, gravity, frames.len() as i64, &texture_key)?;
    // Emitted over the second at the authored rate, flapping through the tiles over the life, through
    // nothing: the cone throws them past the camera.
    style.rate = q(24.0)?;
    style.rotation = [q(rotation[0])?, q(rotation[1])?];
    style.colors = [[py_round(grey * 128.0); 3]; 2];
    style.additive = 1 << 2;
    style.collision = false;
    style.splash = 0;
    if !c.synthetic.iter().any(|t| t.0 == texture_key) {
        c.synthetic.push((texture_key.clone(), Arc::new(art)));
    }
    let mut placed_matrix = [[0.0; 4]; 4];
    let rot = rotation_about_z(burst.angle[0]);
    for r in 0..3 {
        for k in 0..3 {
            placed_matrix[r][k] = rot[r][k];
        }
        placed_matrix[r][3] = at[r];
    }
    placed_matrix[3][3] = 1.0;
    let (origin, basis) = placement(&placed_matrix)?;
    let style = c.style_index(style);
    c.emitters.push(EmitterRow {
        scene: scene_id,
        owner: FX_OPENING_FLOCK,
        source: sc.objects.iter().find(|o| o.typename == "ParticleSystem" && crate::common::go_of(&o.tree) == Some(flock)).map_or(0, |o| o.id),
        style,
        angle_offset: 0,
        origin,
        basis,
    });
    c.records.push(Json::Obj(vec![
        ("owner".into(), Json::Str(format!("fx {FX_OPENING_FLOCK:#x}"))),
        ("name".into(), Json::Str("Initial Fall Impact / Flock".into())),
        ("part".into(), Json::Str(key.into())),
        ("system".into(), Json::Str(sc.sid(flock))),
        ("texture".into(), Json::Str(texture.sid())),
        ("shader".into(), Json::Str("Sprites/Default".into())),
        ("scaling_mode".into(), Json::Int(0)),
        ("ps_sha256".into(), Json::Str(String::new())),
    ]));
    Ok(())
}

/// What a nail hit raises where it lands (the door's `Hit`, a Geo Rock's `Hit`): `Dust Hit Med` at
/// the nail (euler 180, 90, 270) and `Particle Rock Small` 3..5 at the nail, speed 15..20, angle 100..140.
fn collect_hits(
    source: &Source,
    scene_id: i64,
    gravity: f64,
    chips: bool,
    flash: bool,
    c: &mut Collected,
) -> Result<()> {
    // The scene of the Great Door has no room for the hit dust's art beside the strike's, and the
    // strike's own light stands in for it there.
    if !flash {
        prefab_owner(
            source,
            c,
            scene_id,
            FX_HIT_DUST,
            "sharedassets6.assets",
            500,
            gravity,
            [0.0; 3],
            Some([180.0, 90.0, 270.0]),
            "Dust Hit Med",
        )?;
    }
    if !chips {
        return Ok(());
    }
    push_burst(
        c,
        scene_id,
        FX_HIT_CHIPS,
        &Burst {
            count: 3,
            life: [90, 150],
            speed: [15.0, 20.0],
            angle: [100.0, 140.0],
            spread: [0.0, 0.0],
            gravity_scale: 1.0,
            bounce: 0.5,
            life_loss: 0.0,
            spin: 300.0,
            size: [2.2, 3.4],
            radius: 0.45,
            splash: None,
            fade_from: 0.8,
            zoom: 1.8,
        },
        &rock_frames(source)?,
        gravity,
        [0.0; 3],
        "rocks",
        "Particle Rock Small, 3..5 at the nail",
    )?;
    if !flash {
        return Ok(());
    }
    // The lavender pool of light the strike casts on the floor around the Knight.
    push_glow(
        c,
        scene_id,
        FX_HIT_FLASH,
        &Glow {
            count: 1,
            life: [20, 20],
            size: [5.5, 3.8],
            cell: 0.9,
            alpha: 0.22,
            hold: 0.25,
            tint: [190.0, 175.0, 255.0],
            ..Glow::new("disc")
        },
        gravity,
        [0.0, -0.5, 0.0],
        "Strike light pool",
    )?;
    // `Strike Nail R` and the nail's `Slash Impact` streaks at the hit.
    push_nail_strike(
        c,
        scene_id,
        FX_HIT_FLASH,
        gravity,
        [0.0; 3],
        18,
        &[
            // Three thick streaks fall from the hit through the floor line, two long thin ones cross the door.
            Streaks { count: 3, fan: [-100.0, -80.0], speed: [8.0, 14.0], width: [0.6, 0.8], stretch: 0.08, life: [8, 12] },
            Streaks { count: 2, fan: [15.0, 45.0], speed: [25.0, 35.0], width: [0.18, 0.24], stretch: 0.11, life: [7, 10] },
        ],
        "Strike Nail R",
    )
}

/// A group of the thin white streaks a nail strike throws (the `Slash Impact` sprites: one long tapered
/// streak each): a fan of directions, the speed it flies at, its width, and the length each side
/// as a multiple of the speed.
struct Streaks {
    count: i64,
    fan: [f64; 2],
    speed: [f64; 2],
    width: [f64; 2],
    stretch: f64,
    life: [i64; 2],
}

/// What every nail strike on an object that has `slashEffects` throws (the cocoon's list is `Slash Impact
/// R` and `Strike Nail R`): a white core, a ring of thin short needles (the spark cluster of `Strike Nail R`
/// is about fifteen of them round a white point) and the long streaks of `Slash Impact`, which each object
/// aims its own way (`groups`). All of it white with a trace of lilac: the original's light is not cold.
#[allow(clippy::too_many_arguments)]
fn push_nail_strike(
    c: &mut Collected,
    scene_id: i64,
    owner: i64,
    gravity: f64,
    origin: [f64; 3],
    needles: i64,
    groups: &[Streaks],
    what: &str,
) -> Result<()> {
    let tint = [250.0, 245.0, 255.0];
    push_glow(
        c,
        scene_id,
        owner,
        &Glow {
            count: 1,
            life: [3, 3],
            size: [0.8, 0.8],
            cell: 0.6,
            alpha: 0.75,
            hold: 0.4,
            tint,
            front: true,
            ..Glow::new("disc")
        },
        gravity,
        origin,
        what,
    )?;
    push_glow(
        c,
        scene_id,
        owner,
        &Glow {
            count: needles,
            life: [5, 8],
            angle: Some([0.0, 360.0]),
            speed: [3.0, 7.0],
            size: [0.14, 0.2],
            cell: 1.0,
            alpha: 1.0,
            hold: 0.4,
            tint,
            stretch: 0.15,
            front: true,
            ..Glow::new("bar")
        },
        gravity,
        origin,
        what,
    )?;
    for g in groups {
        push_glow(
            c,
            scene_id,
            owner,
            &Glow {
                count: g.count,
                life: g.life,
                angle: Some(g.fan),
                speed: g.speed,
                size: g.width,
                cell: 1.0,
                alpha: 1.0,
                hold: 0.35,
                tint,
                stretch: g.stretch,
                front: true,
                ..Glow::new("bar")
            },
            gravity,
            origin,
            what,
        )?;
    }
    Ok(())
}

/// The first CreateObject in Hit uses Self. Later effects target the damager instead.
fn door_dust(source: &Source, sc: &Scene, door: i64) -> Result<([f64; 3], Glow)> {
    use crate::common::{fsm, state, states};
    let machine = fsm(&component_records(sc, door), "Great Door")?;
    let hit = state(&states(machine, &[], "Great Door")?, "Hit")?;
    let data = get(hit, "actionData")?;
    let slots = action_slots(data, 0)?;
    if !list_at(data, "actionEnabled", 0)?.truthy()
        || !list_at(data, "actionNames", 0)?.str().unwrap_or_default().ends_with(".CreateObject")
        || !["spawnPoint", "position", "rotation"].iter().all(|k| slot(&slots, k).is_some())
    {
        return err("unsupported Great Door Hit action");
    }
    let target = slot(&slots, "gameObject").ok_or("missing Great Door dust target")?;
    let reference = list_at(data, "fsmGameObjectParams", int_at(data, "paramDataPos", target)? as usize)?;
    let prefab = sc.deref(get(reference, "value")?).map_err(|e| e.to_string())?;
    let (origin, rotation) = spawn_transform(sc, door, machine, data, &slots)?;
    // The symmetric box is projected onto XY. The one degree tilt is subpixel at game scale.
    if truthy(reference, "useVariable")? || prefab.sid() != "sharedassets6.assets:486"
        || rotation != [1.0, 0.0, -180.0]
    {
        return err("unsupported Great Door dust prefab or rotation");
    }
    let system = prefab_obj(source, "sharedassets6.assets", 901)?;
    let ps = source.read(&system).map_err(|e| e.to_string())?;
    let initial = get(&ps, "InitialModule")?;
    let shape = get(&ps, "ShapeModule")?;
    let extent = get(shape, "m_Scale")?;
    let gravity = values(get(initial, "gravityModifier")?, 0.0)?;
    if i(get(&ps, "m_GameObject")?, "m_PathID")? != prefab.path_id()
        || !truthy(shape, "enabled")? || i(shape, "type")? != 5
        || !is_zero(values(get(initial, "startSpeed")?, 0.0)?)
        || truthy(get(&ps, "VelocityModule")?, "enabled")?
        || truthy(get(&ps, "ForceModule")?, "enabled")?
        || i(initial, "gravitySource")? != 0 || gravity[0] != gravity[1]
    {
        return err("unsupported Great Door dust motion");
    }
    // Keep the five enlarged soft cells in the existing bank, with the prefab's motion and bounds.
    Ok((origin, Glow {
        count: 5,
        life: values(get(initial, "startLifetime")?, 0.0)?.map(|s| py_round(s * 60.0)),
        gravity_scale: gravity[0],
        spread: [f(extent, "x")? * 0.5, f(extent, "y")? * 0.5],
        front: origin[2] < 0.0,
        size: [2.8, 4.2],
        cell: 0.6,
        grow: 1.3,
        alpha: 0.32,
        hold: 0.2,
        tint: [160.0, 145.0, 135.0],
        ..Glow::new("disc")
    }))
}

struct DoorLaunch {
    offset: [f64; 3],
    speed: [f64; 2],
    angle: [f64; 2],
    spread: [f64; 2],
    count: i64,
}

/// SpawnRandomObjectsV2 in the two damage states adds its position to Self in world axes.
fn door_launch(sc: &Scene, machine: &Value, name: &str, index: usize, target: &str)
    -> Result<DoorLaunch>
{
    use crate::common::{field, scalar, state, states};
    let stage = state(&states(machine, &[], "Great Door")?, name)?;
    let data = get(stage, "actionData")?;
    if !list_at(data, "actionEnabled", index)?.truthy()
        || !list_at(data, "actionNames", index)?.str().unwrap_or_default().ends_with(".SpawnRandomObjectsV2")
    {
        return err(format!("Great Door {name} lacks its expected launch"));
    }
    let fields = hk_unity::playmaker::action_fields(data, index, true).map_err(|e| e.to_string())?;
    let number = |key| num(&scalar(field(&fields, key)?));
    let prefab = sc.deref(&scalar(field(&fields, "gameObject")?)).map_err(|e| e.to_string())?;
    let owner = owner_variable(machine)?.ok_or("Great Door has no owner")?;
    let count = number("spawnMin")?;
    if prefab.sid() != target || scalar(field(&fields, "spawnPoint")?).str() != Some(owner)
        || number("spawnMax")? != count || count < 1.0 || count.fract() != 0.0
    {
        return err(format!("unsupported Great Door {name} launch"));
    }
    let pos = slot(&action_slots(data, index)?, "position").ok_or("door launch position")?;
    Ok(DoorLaunch {
        offset: vector_parameter(data, pos)?.unwrap_or([0.0; 3]),
        speed: [number("speedMin")?, number("speedMax")?],
        angle: [number("angleMin")?, number("angleMax")?],
        spread: [number("originVariationX")?, number("originVariationY")?],
        count: count as i64,
    })
}

fn collect_door(
    source: &Source,
    sc: &Scene,
    scene_id: i64,
    gravity: f64,
    c: &mut Collected,
) -> Result<()> {
    let gate = named_go(sc, "Hallownest_Main_Gate").ok_or("no gate")?;
    let door = kid(&kids(sc, gate)?, "Door").ok_or("no Door under the gate")?;
    let at = sc.point(door, 0.0, 0.0, 0.0).map_err(|e| e.to_string())?;
    // The original's `Door_dust` and `Rubble Fall Short` are clouds of dust sprites; the sprite
    // art went to the screen as flat grey patches, so they are soft glows of the cook's own:
    // clouds over the door on every hit (below), and dust falling from the lintel on the stage hits.
    push_glow(
        c,
        scene_id,
        FX_DOOR_RUBBLE,
        &Glow {
            count: 6,
            life: [40, 64],
            velocity: [0.0, -3.0],
            spread: [3.0, 0.8],
            size: [2.4, 3.6],
            cell: 0.6,
            grow: 1.3,
            alpha: 0.4,
            hold: 0.2,
            tint: [150.0, 138.0, 128.0],
            ..Glow::new("disc")
        },
        gravity,
        [185.0, 75.0, 0.1],
        "Rubble falling from the lintel",
    )?;
    let rocks = rock_frames(source)?;
    // `Hit`: SpawnRandomObjectsV2 Particle Rock Small Transient 10..12 over the door's height,
    // speed 15..25, angle 100..140, origin spread (0.5, 4.5) about the door.
    let chips = Burst {
        count: 6,
        life: [90, 150],
        speed: [15.0, 25.0],
        angle: [100.0, 140.0],
        spread: [0.5, 4.5],
        gravity_scale: 1.0,
        bounce: 0.0,
        life_loss: 0.0,
        spin: 300.0,
        size: [2.4, 3.6],
        radius: 0.45,
        splash: None,
        fade_from: 0.8,
        zoom: 1.8,
    };
    push_burst(c, scene_id, FX_DOOR_CHIPS, &chips, &rocks, gravity, at, "rocks", "Great Door Hit")?;
    let machine = crate::common::fsm(&component_records(sc, door), "Great Door")?;
    let DoorLaunch { offset, speed, angle, spread, count } =
        door_launch(sc, machine, "Break 1", 3, "resources.assets:5223")?;
    let origin = |delta: [f64; 3]| std::array::from_fn(|k| at[k] + delta[k]);
    push_burst(c, scene_id, FX_DOOR_FAST, &Burst { count, speed, angle, spread, ..chips },
        &rocks, gravity, origin(offset), "rocks", "Great Door Break 1")?;

    // The two rigid pieces are different sprites, each with its own start, speed and inertia.
    // SpinSelf applies velocity.x * 10 torque for one 0.02s step. Approximate its initial
    // angular speed from each unit-mass collider's polar moment; the pool has no torque solver.
    let rigid = physics2d_gravity(source)?;
    let file = "sharedassets6.assets";
    for (index, prefab, sprite, name, key, inertia) in [
        (3, "sharedassets6.assets:505", 374, "additional_destruction_0002_a", "door_piece_a", 0.361964),
        (4, "sharedassets6.assets:482", 223, "additional_destruction_0000_a", "door_piece_b", 0.150027),
    ] {
        let DoorLaunch { offset, speed, angle, spread, count } =
            door_launch(sc, machine, "Break 2", index, prefab)?;
        if count != 1 || speed[0] != speed[1] || angle != [180.0; 2] || spread != [0.0; 2] {
            return err("unsupported Great Door piece launch");
        }
        let spin = q((-speed[0] * 10.0 * 0.02 / inertia).to_degrees())?;
        let frame = named_sprite(source, file, sprite, name)?;
        let piece = Burst {
            count, speed, angle, spread,
            life: [150; 2],
            gravity_scale: 1.0,
            bounce: 0.15,
            life_loss: 0.0,
            spin: 0.0,
            size: [1.0; 2],
            radius: 0.4,
            splash: None,
            fade_from: 0.8,
            zoom: 1.0,
        };
        push_burst_with(c, scene_id, FX_DOOR_PIECES, &piece, &[frame], rigid, origin(offset),
            key, name, |style| {
                style.spin_speed = [spin; 2];
                style.spin_range = [0, 65536];
            })?;
    }
    let (origin, dust) = door_dust(source, sc, door)?;
    push_glow(c, scene_id, FX_DOOR_DUST, &dust, gravity, origin, "Door dust")
}

fn blue_glob_frames(source: &Source) -> Result<Vec<(hk_pil::Image, [f64; 4])>> {
    let file = "sharedassets6.assets";
    let animator = source.read(&prefab_obj(source, file, 1144)?).map_err(|e| e.to_string())?;
    if i(&animator, "defaultClipId")? != 11 || i(get(&animator, "library")?, "m_PathID")? != 1092 {
        return err("unexpected Blue Glob animator");
    }
    let library = source.read(&prefab_obj(source, file, 1092)?).map_err(|e| e.to_string())?;
    let clips = get(&library, "clips")?.list().ok_or("missing glob clips")?;
    let mut ids = Vec::new();
    for (index, name, hz, count) in [(11, "Glob Fall", 20., 7), (12, "Glob Land", 12., 8)] {
        let clip = clips.get(index).ok_or("missing glob clip")?;
        let frames = get(clip, "frames")?.list().ok_or("missing glob frames")?;
        if get(clip, "name")?.str().as_deref() != Some(name) || i(clip, "wrapMode")? != 2
            || f(clip, "fps")? != hz || frames.len() != count {
            return err("Blue Glob clip does not match the two Once playback rates");
        }
        for frame in frames {
            ids.push(usize::try_from(i(frame, "spriteId")?).map_err(|_| "bad glob sprite")?);
        }
    }
    tk2d_ids(source, file, 1135, &ids)
}

// Keep each source sprite's pivot relative to the particle, including the
// downward displacement of the splash. All bounds are integral at 64 px/unit.
fn glob_sheet(frames: &[(hk_pil::Image, [f64; 4])]) -> Result<(hk_pil::Image, f64)> {
    const SIDE: usize = 87;
    let mut out = hk_pil::Image::new(hk_pil::Mode::Rgba, SIDE, SIDE * frames.len());
    for (k, (im, bounds)) in frames.iter().enumerate() {
        let [l, b, r, t] = bounds.map(|v| py_round(v * 64.0));
        let (x, y) = (43 + l, 43 - t);
        if r-l != im.width as i64 || t-b != im.height as i64 || x < 0 || y < 0
            || x + r-l > SIDE as i64 || y + t-b > SIDE as i64 {
            return err("Blue Glob pivot outside the source sheet");
        }
        out.paste(im, x, ((frames.len()-1-k)*SIDE) as i64 + y, None);
    }
    Ok((out, SIDE as f64 / 64.0))
}

fn blue_glob_scale(source: &Source) -> Result<[f64; 2]> {
    let control = prefab_obj(source, "sharedassets6.assets", 1341)?;
    let tree = source.read(&control).map_err(|e| e.to_string())?;
    let size = [f(&tree, "minScale")?, f(&tree, "maxScale")?];
    if i(get(&tree, "m_GameObject")?, "m_PathID")? != 495
        || get(&tree, "landAnim")?.str().as_deref() != Some("Glob Land")
        || !(size[0] > 0.0 && size[0] <= size[1] && size[1].is_finite())
    {
        return err("invalid Blue Glob control or scale");
    }
    Ok(size)
}

fn blue_glob(size: [f64; 2]) -> Burst {
    Burst {
        count: 9,
        life: [150, 240],
        speed: [2.0, 8.0],
        angle: [100.0, 440.0],
        spread: [0.0, 0.0],
        gravity_scale: 0.9,
        bounce: 0.0,
        life_loss: 0.0,
        spin: 0.0,
        size,
        radius: 0.3,
        splash: Some((7, 100, 4)),
        fade_from: 0.8,
        zoom: 2.0,
    }
}

// Keep the admitted 87-texel sheet's cut at 1.2 times its world side (64
// texels per unit). Shrinking the quads must not shrink the source cells,
// move other effects in VRAM, or change the existing 2x sample curve.
fn configure_blue_glob(style: &mut Style) {
    // HKFX style byte 43, bit 3. Only GlobControl waits for a bottom contact.
    style.additive |= 1 << 3;
    style.art_size = py_round(87.0 / 64.0 * 1.2 * 65536.0);
}

/// HealthCocoon.FlingObjects samples an inclusive count and an axis-aligned
/// position independently of the velocity cone. Shape 11 carries world-space
/// half extents in XY. The direction still uses the existing shape-10 arc.
fn cocoon_fling(shell: &Value, prefab: i64) -> Result<(i64, i64, [i64; 3])> {
    let rows = get(shell, "flingPrefabs")?.list().ok_or("missing fling prefabs")?;
    for row in rows {
        if i(get(row, "prefab")?, "m_PathID")? == prefab {
            let lo = i(row, "minAmount")?;
            let hi = i(row, "maxAmount")?;
            if lo < 1 || hi < lo || hi - lo > 15 || hi > POOL_CAPACITY {
                return err("cocoon fling count outside the guest contract");
            }
            let pos = get(row, "originVariation")?;
            let dx = q(f(pos, "x")?)?;
            let dy = q(f(pos, "y")?)?;
            // range([-d, d]) forms the inclusive width 2*d + 1 in a guest i32.
            let max_half = i64::from(i32::MAX / 2);
            if dx < 0 || dy < 0 || dx > max_half || dy > max_half {
                return err("cocoon origin variation outside the guest contract");
            }
            return Ok((hi, (hi - lo) << 4, [dx, dy, 0]));
        }
    }
    err("missing cocoon fling prefab")
}

fn collect_cocoon(
    source: &Source,
    sc: &Scene,
    scene_id: i64,
    gravity: f64,
    c: &mut Collected,
) -> Result<()> {
    let shell = sc.objects.iter().find(|o| o.typename == "HealthCocoon").ok_or("missing HealthCocoon")?;
    let (drops, drop_range, drop_box) = cocoon_fling(&shell.tree, 5399)?;
    let (globs, glob_range, glob_box) = cocoon_fling(&shell.tree, 495)?;
    // Spatter Blue: SpatterOrange sprites[0] flies (stretched), sprites[1..] splash.
    let spatter = [1802, 2025]
        .iter()
        .map(|&id| native(source, "resources.assets", id))
        .collect::<Result<Vec<_>>>()?;
    // `Spatter Blue` x50, flung: the small round blue bubbles of the original (sprite 1802 flies, 2025
    // is the splash it leaves), speed 5 to 20 over a full circle, falling under gravity.
    push_burst_with(
        c,
        scene_id,
        FX_COCOON,
        &Burst {
            count: drops,
            life: [120, 180],
            speed: [5.0, 20.0],
            angle: [100.0, 440.0],
            spread: [0.0, 0.0],
            gravity_scale: 1.0,
            bounce: 0.0,
            life_loss: 0.0,
            spin: 0.0,
            size: [1.15, 1.35],
            radius: 0.3,
            splash: Some((1, 12, 4)),
            fade_from: 0.8,
            zoom: 1.5,
        },
        &spatter,
        gravity,
        COCOON_BODY,
        "spatter_blue",
        "Spatter Blue x50",
        |s| {
            s.shape = 11;
            s.shape_scale = drop_box;
            s.additive |= drop_range;
        },
    )?;
    // The `Splat Effect` the cocoon turns on (cyan, scale 2 by 3, 6 frames at 24 a second) is a burst
    // of 12 to 16 separate aqua leaves (eight here: each is a drawn quad and the route's frame time counts them) that fan up and out of it: leaves here, each a tapered petal
    // (a petal cell cut 32 texels long) flown outward along its own length.
    push_glow(
        c,
        scene_id,
        FX_COCOON,
        &Glow {
            count: 8,
            life: [12, 18],
            angle: Some([10.0, 170.0]),
            speed: [7.0, 15.0],
            size: [1.0, 1.4],
            alpha: 0.95,
            hold: 0.5,
            tint: [0.0, 228.0, 255.0],
            stretch: 0.02,
            front: true,
            ..Glow::new("leaf")
        },
        gravity,
        COCOON_BODY,
        "Splat Effect leaves",
    )?;
    // HealthCocoon places slashEffects at effectOrigin, independently of
    // the Splat Sprite. Spell openings only share the burst and flying cap.
    let origin = get(&shell.tree, "effectOrigin")?;
    push_nail_strike(
        c,
        scene_id,
        FX_COCOON_SLASH,
        gravity,
        [f(origin, "x")?, f(origin, "y")?, f(origin, "z")?],
        10,
        &[Streaks { count: 3, fan: [18.0, 42.0], speed: [26.0, 34.0], width: [0.18, 0.24], stretch: 0.11, life: [8, 12] }],
        "Cocoon slashEffects",
    )?;
    // GlobalPrefabDefaults.SpawnBlood rounds both ScuttlerControl.Hit's
    // endpoints after scaling. The supplied 1.3 multiplier gives 16..=23.
    let defaults = source.read(&prefab_obj(source, "resources.assets", 26104)?).map_err(|e| e.to_string())?;
    let amount = f(&defaults, "amountMultiplier")?;
    let (low, high) = (py_round(12.0 * amount), py_round(18.0 * amount));
    if low < 1 || high < low || high - low > 15 || high > POOL_CAPACITY {
        return err("Scuttler blood count outside the guest contract");
    }
    push_burst_with(
        c,
        scene_id,
        FX_SCUTTLER_BLOOD,
        &Burst {
            count: high,
            life: [90, 150],
            speed: [4.0, 22.0],
            angle: [30.0, 150.0],
            spread: [0.0, 0.0],
            gravity_scale: 1.0,
            bounce: 0.0,
            life_loss: 0.0,
            spin: 0.0,
            size: [0.7, 1.0],
            radius: 0.3,
            splash: Some((1, 12, 4)),
            fade_from: 0.8,
            zoom: 1.0,
        },
        &spatter,
        gravity,
        [0.0; 3],
        "spatter_blue",
        "Health Scuttler blood",
        |s| s.additive |= (high - low) << 4,
    )?;
    // GlobControl.OnEnable samples once and uses the same scale on both axes.
    let glob = blue_glob_frames(source)?;
    // Preserve the two original colour samples for neighbouring FX.
    // These never become upload planes or guest frames.
    if !c.synthetic.iter().any(|t| t.0 == "fx:glob_palette") {
        let sample = sheet(&[glob[0].clone(), glob[7].clone()])?.0;
        c.synthetic.push(("fx:glob_palette".into(), Arc::new(sample)));
    }
    let size = blue_glob_scale(source)?;
    push_burst_with(
        c,
        scene_id,
        FX_COCOON,
        &Burst { count: globs, ..blue_glob(size) },
        &glob,
        gravity,
        COCOON_BODY,
        "blue_glob",
        "Blue Glob x8..10",
        |s| {
            configure_blue_glob(s);
            s.shape = 11;
            s.shape_scale = glob_box;
            s.additive |= glob_range;
        },
    )?;
    // The cap: the Cocoon Cap's SpriteRenderer sprite, knocked away from the Knight. Tutorial_01's
    // effect art has no room for it beside the splat and the globs (the cook drops the costliest
    // style first, and it was always dropped there), so it is not cooked while `COCOON_CAP` is off.
    if COCOON_CAP_ART {
        let cap = get(&shell.tree, "cap")?;
        let body = sc.object(i(cap, "m_PathID")?).ok_or("cap body")?;
        let go = i(get(&body.tree, "m_GameObject")?, "m_PathID")?;
        let renderer = component_records(sc, go)
            .into_iter()
            .find(|r| r.1 == "SpriteRenderer")
            .ok_or("cap sprite renderer")?;
        let sprite = sc
            .deref(get(renderer.2, "m_Sprite")?)
            .map_err(|e| e.to_string())?;
        let (im, b) = native_sprite(source, &sprite)?;
        let cap_frames = vec![(im.to_rgba(), b)];
        for (owner, angle) in [(FX_COCOON_CAP_RIGHT, 30.0), (FX_COCOON_CAP_LEFT, 150.0)] {
            push_burst(
                c,
                scene_id,
                owner,
                &Burst {
                    count: 1,
                    life: [150, 150],
                    speed: [10.0, 10.0],
                    angle: [angle, angle + 1.0],
                    spread: [0.0, 0.0],
                    gravity_scale: 1.0,
                    bounce: 0.3,
                    life_loss: 0.0,
                    spin: 300.0,
                    size: [1.0, 1.0],
                    radius: 0.4,
                    splash: None,
                    fade_from: 0.8,
                    zoom: 1.0,
                },
                &cap_frames,
                gravity,
                COCOON_CAP,
                "cocoon_cap",
                "Cocoon Cap, capHitForce 10",
            )?;
        }
    }
    Ok(())
}

fn collect_jar(
    source: &Source,
    sc: &Scene,
    scene_id: i64,
    gravity: f64,
    c: &mut Collected,
) -> Result<()> {
    // The first jar's `Pt Glass L` and `Pt Glass S`, cooked relative to the jar: the guest raises
    // them at whichever jar broke.
    for o in sc.objects.iter().filter(|o| {
        o.typename == "GameObject"
            && o.tree.get("m_Name").and_then(Value::str).as_deref() == Some("Grub Bottle")
    }) {
        let jar = o.id;
        let origin = sc.point(jar, 0.0, 0.0, 0.0).map_err(|e| e.to_string())?;
        for (name, gid) in kids(sc, jar)? {
            if !name.starts_with("Pt Glass") {
                continue;
            }
            match part_emitter(source, sc, gid, gravity, true, true, None, false, false) {
                Ok(Found::Emitter(mut e)) => {
                    // One opacity level, a third of the art: the jars' own scene (Crossroads_05)
                    // had no room for the glass at three.
                    e.style.opaque = true;
                    // Lit glass: the original's own four pieces (`Pt Glass`, 107 by 428 texels, pale
                    // translucent polygons) as light added to the room in a pale blue.
                    e.style.additive = 1;
                    let sheet_im = hk_unity::texture::texture_image(source, &e.texture, true)
                        .map_err(|x| x.to_string())?
                        .to_rgba();
                    let key = "fx:glass_light".to_string();
                    if !c.synthetic.iter().any(|t| t.0 == key) {
                        let light = light_frames(&[(sheet_im, [0.0, 0.0, 1.0, 1.0])]).remove(0).0;
                        c.synthetic.push((key.clone(), Arc::new(light)));
                    }
                    e.style.texture = key;
                    e.style.colors = soft_colors([170.0, 180.0, 215.0]);
                    e.style.start_alpha = [170, 170];
                    e.style.speed[0] = e.style.speed[0].max(5 * 65536);
                    // The pieces are cut small (13 texels) and drawn large: four 32-texel cells of the
                    // big ones did not fit Crossroads_05's art and the cook dropped them, which left
                    // only the small pieces.
                    e.style.art_size = q(0.9)?;
                    // The original's own speed over the jar, the large pieces 28 (the original has
                    // 20) and a sixth of the small ones.
                    e.style.count = if name.ends_with('L') { e.style.count * 11 / 10 } else { e.style.count / 6 };
                    for sample in &mut e.style.samples {
                        sample.size = sample.size.map(|v| v * 3 / 2);
                    }
                    push_found(c, scene_id, FX_JAR_GLASS, vec![*e], &name, origin)?;
                }
                Ok(_) => {}
                Err(e) => c.ignored.push(ignore(
                    Json::Str(format!("fx {FX_JAR_GLASS:#x}")),
                    Json::Str(format!("{name} {gid}")),
                    format!("unsupported jar glass: {e}"),
                )),
            }
        }
        // The nail's strike on the jar: the spark cluster and the white streaks.
        push_nail_strike(
            c,
            scene_id,
            FX_JAR_GLASS,
            gravity,
            [0.0, 0.7, 0.0],
            14,
            &[
                Streaks { count: 4, fan: [-8.0, 8.0], speed: [14.0, 20.0], width: [0.22, 0.3], stretch: 0.05, life: [6, 9] },
                Streaks { count: 2, fan: [172.0, 188.0], speed: [14.0, 20.0], width: [0.22, 0.3], stretch: 0.05, life: [6, 9] },
            ],
            "Grub jar strike",
        )?;
        break;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn burst() -> Burst {
        Burst {
            count: 50,
            life: [120, 180],
            speed: [5.0, 20.0],
            angle: [100.0, 440.0],
            spread: [0.0, 0.0],
            gravity_scale: 1.0,
            bounce: 0.0,
            life_loss: 0.0,
            spin: 0.0,
            size: [1.15, 1.35],
            radius: 0.3,
            splash: Some((1, 12, 4)),
            fade_from: 0.8,
            zoom: 1.0,
        }
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn gate_emitters_match_both_actions_on_all_twenty_gates() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = Source::from_doctor(&root).unwrap();
        let mut c = Collected {
            styles: vec![], emitters: vec![], textures: vec![],
            synthetic: vec![], records: vec![], ignored: vec![],
        };
        let files = [(6, 40), (9, 44), (10, 45), (11, 46), (21, 59), (61, 149), (62, 132), (64, 159)]
            .map(|(id, level)| (id, format!("level{level}")));
        collect_gate_dust(&source, &files, scene_gravity(&source).unwrap(), &mut c).unwrap();
        assert_eq!(c.emitters.len(), 40);
        for (index, e) in c.emitters.iter().enumerate() {
            assert_eq!(e.owner, 0xd100 + index as i64);
            let s = &c.styles[e.style];
            let (count, rate) = if index % 2 == 0 { (25, 250) }
                else if matches!(e.scene, 61 | 64) { (40, 200) } else { (80, 400) };
            assert_eq!((s.count, s.rate, s.life), (count, rate * 65536, [48, 48]));
        }
        collect_gate_dust(&source, &[(63, "level158".into())], scene_gravity(&source).unwrap(), &mut c).unwrap();
        for (i, e) in c.emitters[40..].iter().enumerate() {
            let s = &c.styles[e.style];
            assert_eq!((e.scene, e.owner), (63, 0xd128 + i as i64));
            assert_eq!(s.count, if i < 2 { 50 } else { 45 });
            assert_eq!((s.rate, s.life), (150 * 65536, [36, 60]));
        }
        assert_eq!(c.emitters.len(), 44);
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn gulka_plays_death_spore() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = Source::from_doctor(&root).unwrap();
        let mut c = Collected {
            styles: vec![], emitters: vec![], textures: vec![],
            synthetic: vec![], records: vec![], ignored: vec![],
        };
        collect_spike(&source, 69, scene_gravity(&source).unwrap(), &mut c).unwrap();
        let e = &c.emitters[0];
        assert_eq!(e.owner, FX_SPIKE_BALL);
        assert_eq!((c.styles[e.style].count, e.origin), (20, [0, 0, -13107]));
        let trail = &c.emitters[1];
        assert_eq!(trail.owner, FX_SPIKE_TRAIL);
        let grass = &c.styles[trail.style];
        assert_eq!(grass.count, 1);
        assert!(grass.rate > 0);
        assert_eq!(((60 << 16) - 1) / grass.rate, 0, "no additional trail delay");
        let strike: Vec<_> = c.emitters.iter().skip(2).take(2).map(|e| {
            assert_eq!(e.owner, FX_SPIKE_STRIKE);
            c.styles[e.style].count
        }).collect();
        assert_eq!(strike, [1, 18]);
        let bits: Vec<_> = c.emitters.iter().skip(4).take(2).map(|e| {
            assert_eq!(e.owner, FX_SPIKE_BITS);
            let style = &c.styles[e.style];
            assert_eq!(style.speed, [10 << 16, 15 << 16]);
            assert_eq!(style.life, [228, 258]);
            assert!(style.collision);
            style.count
        }).collect();
        assert_eq!(bits, [2, 1]);
        let flash = &c.emitters[6];
        assert_eq!(flash.owner, FX_SPIKE_MUZZLE);
        let style = &c.styles[flash.style];
        assert_eq!(style.life, [9; 2]);
        assert_eq!(style.rotation, [-90 << 16; 2]);
        assert_eq!(style.colors, [[57, 102, 93]; 2]);
        assert_eq!(style.additive & 7, 6);
        assert_eq!(c.emitters.len(), 14);
        let mut clouds = c.emitters[10..].iter();
        for (id, life, count) in [(103, [60,72], 1), (107, [60,72], 1), (14543, [36;2], 162), (14543, [36;2], 162)] {
            let e = clouds.next().unwrap();
            let st = &c.styles[e.style];
            assert_eq!((e.source, st.life, st.count), (id, life, count));
        }
        let splash = &c.emitters[9];
        assert_eq!(splash.owner, FX_GULKA_SPLASH);
        let splash = &c.styles[splash.style];
        assert_eq!((splash.life, splash.count, splash.additive), ([32, 32], 1, 6));
        assert_eq!(splash.colors, [[6, 51, 38]; 2]);
        for (e, (owner, count, rate)) in c.emitters[7..].iter()
            .zip([(FX_GULKA_STEAM, 1, 60), (FX_GULKA_POP, 80, 800)]) {
            let s = &c.styles[e.style];
            assert_eq!((e.owner, s.count, s.rate), (owner, count, rate << 16));
            assert_eq!((s.splash, s.additive), (0x0100, 4));
            assert_eq!(s.colors, [[105, 74, 51], [79, 60, 40]]);
        }
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn falling_barrel_plays_both_children() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = Source::from_doctor(&root).unwrap();
        let mut c = Collected {
            styles: vec![], emitters: vec![], textures: vec![],
            synthetic: vec![], records: vec![], ignored: vec![],
        };
        collect_barrel(&source, 11, scene_gravity(&source).unwrap(), &mut c).unwrap();
        let counts: Vec<_> = c.emitters.iter().map(|e| {
            assert_eq!(e.owner, FX_FK_BARREL);
            c.styles[e.style].count
        }).collect();
        assert_eq!(counts, [7, 80, 1]);
        let splat = &c.styles[c.emitters[2].style];
        assert_eq!((splat.life, splat.cells, splat.colors[0]), ([21; 2], 7, [128, 61, 0]));
        assert_eq!(c.emitters[1].origin, [0; 3]);
        assert_eq!(c.emitters[0].origin, [-655, -38666, -655]);
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn cocoon_slash_effects_are_separate_from_the_shared_burst() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = Source::from_doctor(&root).unwrap();
        let gravity = scene_gravity(&source).unwrap();
        for (id, level) in [(0, "level6"), (44, "level76"), (64, "level159")] {
            let sc = Scene::new(&source, level).unwrap();
            let mut c = Collected {
                styles: vec![], emitters: vec![], textures: vec![],
                synthetic: vec![], records: vec![], ignored: vec![],
            };
            collect_cocoon(&source, &sc, id, gravity, &mut c).unwrap();
            let counts = |owner| c.emitters.iter().filter(|e| e.owner == owner)
                .map(|e| c.styles[e.style].count).collect::<Vec<_>>();
            assert_eq!(counts(FX_COCOON), [50, 8, 10], "{level}: only spatter, leaves and globs on a spell");
            assert_eq!(counts(0xd024), [1, 10, 3]);
            for e in c.emitters.iter().filter(|e| e.owner == 0xd024) {
                assert_eq!(e.origin, [0, 52429, 0]);
            }
            let ranges = |owner| c.emitters.iter().filter(|e| e.owner == owner)
                .map(|e| c.styles[e.style].additive >> 4).collect::<Vec<_>>();
            assert_eq!(ranges(FX_COCOON), [0, 0, 2]);
            assert_eq!(counts(FX_SCUTTLER_BLOOD), [23]);
            assert_eq!(ranges(FX_SCUTTLER_BLOOD), [7]);
            assert_eq!(counts(FX_COCOON_CAP_RIGHT), [1]);
            assert_eq!(counts(FX_COCOON_CAP_LEFT), [1]);
        }
    }

    fn verified_effects(scene: i64) -> SceneArt {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = Source::from_doctor(&root).unwrap();
        let mut meta: J = serde_json::from_reader(std::io::BufReader::new(
            std::fs::File::open(root.join("data/regions.json")).unwrap(),
        )).unwrap();
        for field in ["scenes", "regions"] {
            meta[field].as_array_mut().unwrap().retain(|r| r["scene_id"] == scene);
        }
        let mut c = super::super::collect(&source, &meta).unwrap();
        let mut images: HashMap<_, _> = c.synthetic.iter().cloned().collect();
        let mut ignored = std::mem::take(&mut c.ignored);
        let art = pack_scene_art(&source, scene, &c, &mut images, &mut ignored).unwrap();
        refuse_dropped(&ignored).unwrap();
        assert_eq!(over_capacity(&art, &FX_LIMITS), None);
        pack_scene_effects(&art, &mut vec![]).unwrap();
        art
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn hot_spring_splashes_fit_beside_the_scenes_other_effects() {
        let art = verified_effects(24);
        let of = |owner| art.emitters.iter().filter(|e| e.owner == owner).map(|e| &art.styles[e.style]).collect::<Vec<_>>();
        let (enter, leave) = (of(FX_SPRING_IN), of(FX_SPRING_OUT));
        assert_eq!(enter.iter().map(|s| (s.count, s.additive >> 4)).collect::<Vec<_>>(), [(1, 0), (1, 0), (8, 2), (8, 2)]);
        // Each splash is cut in two columns.
        assert_eq!((enter[0].cells, enter[0].life), (7, [28; 2]));
        assert_eq!(leave.iter().map(|s| (s.count, s.cells, s.life)).collect::<Vec<_>>(), [(1, 8, [32; 2]); 2]);
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn dusty_platforms_keep_their_size_and_their_places() {
        // Stone in King's Pass, leaves in Greenpath, the lift platforms of Crossroads_07.
        for (scene, seats, most) in [(0, 18, 12), (46, 7, 10), (4, 25, 22)] {
            let art = verified_effects(scene);
            let rows: Vec<_> = art.emitters.iter().filter(|e| e.owner & !31 == FX_PLATFORM).collect();
            assert_eq!(rows.len(), seats, "scene {scene}");
            for (n, e) in rows.iter().enumerate() {
                assert_eq!(e.owner, FX_PLATFORM + n as i64);
                assert!(e.source >> 8 > 0 && e.source < 65536, "{:x}", e.source);
                assert!((1..=most).contains(&art.styles[e.style].count));
                assert_eq!(art.styles[e.style].shape, 5);
            }
        }
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn wet_landings_play_five_poses_and_fade_only_on_the_last() {
        for scene in [24, 85] {
            let art = verified_effects(scene);
            let mut effects = art.emitters.iter().filter(|e| e.owner == HERO_HARD_LAND_OWNER);
            let style = &art.styles[effects.next().unwrap().style];
            assert_eq!(style.texture, "fx:wet_land");
            assert!(effects.next().is_none());
            assert_eq!(style.cells, 5);
            assert_eq!(style.life, [17; 2]);
            assert!(style.samples[..26].iter().all(|s| s.alpha == [255; 2]));
            assert_eq!(style.samples[32].alpha, [0; 2]);
        }
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn hard_land_lines_share_one_fixed_pose_and_survive_the_tightest_bank() {
        let art = verified_effects(0);
        let mut lines = art.emitters.iter().filter(|e| {
            e.owner == HERO_HARD_LAND_OWNER && art.styles[e.style].texture == "fx:hard_land_lines"
        });
        let line = lines.next().unwrap();
        assert!(lines.next().is_none());
        let style = &art.styles[line.style];
        assert_eq!(line.origin, [-6593, 37629, 0]);
        assert_eq!(style.rotation, [4330971; 2]);
        assert_eq!(style.size, [266240; 2]);
        assert_eq!(style.life, [10; 2]);
        assert_eq!(style.count, 1);
        assert_eq!(style.cells, 4);
        let bank = art.bank.as_ref().unwrap();
        let frames = bank.frames.iter().find(|r| r.0 == style.texture).unwrap();
        assert_eq!(frames.1.len(), 4);
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn mound_white_wave_fits_without_dropping_existing_effects() {
        let art = verified_effects(44);
        let mut wave = art.emitters.iter().filter(|e| e.owner == FX_BOSS_BURST);
        let style = &art.styles[wave.next().unwrap().style];
        assert_eq!(style.count, 1);
        assert_eq!(style.life, [34, 34]);
        assert!(wave.next().is_none());
        let mut arrival = art.emitters.iter().filter(|e| e.owner == FX_ORB_GET);
        let spark = &art.styles[arrival.next().unwrap().style];
        assert_eq!(spark.count, 10);
        assert_eq!(spark.rate, 100 * 65536);
        assert_eq!(spark.life, [15; 2]);
        assert!(arrival.next().is_none());
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn mender_original_bursts_fit_the_crossroads_bank() {
        let art = verified_effects(2);
        let counts = |id| art.emitters.iter().filter(|e| e.owner == id)
            .map(|e| art.styles[e.style].count).collect::<Vec<_>>();
        assert_eq!(counts(FX_HORNET_GHOSTS_1), [8]);
        assert_eq!(counts(FX_HORNET_GHOSTS_2), [3]);
        assert_eq!(counts(FX_BOSS_BURST), [1]);
        assert_eq!(counts(FX_BOSS_HIT), [30]);
        assert_eq!(counts(FX_BOSS_BLEED), [100]);
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn great_door_dust_follows_the_hit_action_and_source_gravity() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = Source::from_doctor(&root).unwrap();
        let sc = Scene::new(&source, "level6").unwrap();
        let gravity = scene_gravity(&source).unwrap();
        let mut c = Collected {
            styles: vec![], emitters: vec![], textures: vec![],
            synthetic: vec![], records: vec![], ignored: vec![],
        };
        collect_door(&source, &sc, 0, gravity, &mut c).unwrap();
        let emitter = |owner| c.emitters.iter().find(|e| e.owner == owner).unwrap();
        let dust = emitter(FX_DOOR_DUST);
        let s = &c.styles[dust.style];
        assert_eq!(dust.origin, [12450529, 4483973, -25559]);
        assert_eq!(s.additive & 2, 2);
        assert_eq!(s.life, [42; 2]);
        assert_eq!(s.velocity, [[0; 2]; 3]);
        assert_eq!(s.force[1], [q(gravity * 0.2).unwrap(); 2]);
        assert_eq!(s.shape_scale[..2], [181060, 728883]);
        assert_eq!(s.count, 5);
        assert_eq!(emitter(FX_DOOR_CHIPS).origin, [12483297, 4483973, 39977]);
        assert_eq!(emitter(FX_DOOR_RUBBLE).origin, [185 * 65536, 75 * 65536, 6554]);
        assert_eq!((c.styles.len(), c.emitters.len()), (6, 6));
    }

    #[test]
    #[ignore = "requires the supplied Unity installation and region metadata"]
    fn great_door_damage_stages_survive_the_tutorial_bank() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = Source::from_doctor(&root).unwrap();
        let mut meta: J = serde_json::from_reader(std::io::BufReader::new(
            std::fs::File::open(root.join("data/regions.json")).unwrap(),
        )).unwrap();
        for field in ["scenes", "regions"] {
            meta[field].as_array_mut().unwrap().retain(|r| r["scene_id"] == 0);
        }
        let mut c = super::super::collect(&source, &meta).unwrap();
        let mut images: HashMap<_, _> = c.synthetic.iter().cloned().collect();
        let mut ignored = std::mem::take(&mut c.ignored);
        let art = pack_scene_art(&source, 0, &c, &mut images, &mut ignored).unwrap();
        refuse_dropped(&ignored).unwrap();
        assert_eq!(over_capacity(&art, &FX_LIMITS), None);
        let raw = pack_scene_effects(&art, &mut vec![]).unwrap();
        eprintln!("Tutorial_01 HKFX {:?}, {} bytes, {} VRAM bytes",
            raw[8..32].chunks_exact(4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).collect::<Vec<_>>(),
            raw.len(), art.bank.as_ref().unwrap().blob.len());
        let by_owner = |owner| art.emitters.iter().filter(|e| e.owner == owner)
            .map(|e| (e, &art.styles[e.style])).collect::<Vec<_>>();
        let normal = by_owner(FX_DOOR_CHIPS);
        let fast = by_owner(FX_DOOR_FAST);
        let pieces = by_owner(FX_DOOR_PIECES);
        assert_eq!((normal.len(), fast.len(), pieces.len()), (1, 1, 2));
        assert_eq!(fast[0].1.count, 12);
        assert_eq!(fast[0].1.texture, normal[0].1.texture);
        assert_eq!(fast[0].0.origin, normal[0].0.origin);
        assert_eq!(fast[0].1.shape_scale, [65536, 9 * 65536, 0]);
        assert_eq!(fast[0].1.velocity[0], [q(30.0 * 140_f64.to_radians().cos()).unwrap(),
            q(25.0 * 100_f64.to_radians().cos()).unwrap()]);
        for ((e, s), (key, y, speed, pixels)) in pieces.iter().zip([
            ("fx:door_piece_a", 5.3, 12, 159), ("fx:door_piece_b", 4.65, 8, 121),
        ]) {
            assert_eq!(s.texture, key);
            assert_eq!(s.count, 1);
            assert_eq!(s.velocity, [[-speed * 65536; 2], [0; 2], [0; 2]]);
            assert_eq!(s.force[1], [q(physics2d_gravity(&source).unwrap()).unwrap(); 2]);
            assert_eq!(s.bounce, q(0.15).unwrap());
            assert!(s.collision && s.spin_speed[0] < 0 && s.spin_range[1] > 0);
            assert_eq!(s.size, [pixels * 65536 / 64; 2]);
            assert_eq!(e.origin, [q(190.48 - 1.2).unwrap(), q(68.42 + y).unwrap(), q(0.61 - 0.1).unwrap()]);
        }
    }

    #[test]
    fn blue_glob_bottom_contact_changes_only_the_style_flag_byte() {
        let mut style = burst_style(&blue_glob([0.6, 1.6]), 87.0 / 64.0, -60., 2, "fx:blue_glob").unwrap();
        let encode = |s: &Style| {
            let data = SceneArt { styles: vec![s.clone()], emitters: vec![], bank: None };
            pack_scene_effects(&data, &mut Vec::new()).unwrap()
        };
        let mut expected = encode(&style);
        expected[32 + 43] |= 8;
        configure_blue_glob(&mut style);
        assert_eq!(encode(&style), expected);
    }

    #[test]
    fn blue_glob_scales_both_cells_without_repacking_the_sheet() {
        let side = 87.0 / 64.0;
        let b = blue_glob([0.6, 1.6]);
        let mut s = burst_style(&b, side, -60., 2, "fx:blue_glob").unwrap();
        configure_blue_glob(&mut s);
        assert_eq!(s.additive, 8, "bottom contact only, with no change to blending");
        assert_eq!(s.art_size, 106906);
        assert_eq!(s.samples[0].size, [2 * 65536; 2]);
        for (n, scale) in [0.6, 1.6].into_iter().enumerate() {
            let drawn = s.size[n] * s.samples[0].size[n] / 65536;
            assert!((drawn - q(side * scale).unwrap()).abs() <= 1);
        }
        assert_eq!(s.splash >> 8 & 15, 7, "landing follows seven falling poses");
        assert_eq!(s.splash >> 12 & 7, 4, "landing keeps the chosen scale");
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn blue_glob_source_matches_the_admitted_sheet() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = Source::from_doctor(&root).unwrap();
        let size = blue_glob_scale(&source).unwrap();
        let event = prefab_obj(&source, "sharedassets6.assets", 1330).unwrap();
        let event = source.read(&event).unwrap();
        assert_eq!(i(get(&event, "m_GameObject").unwrap(), "m_PathID").unwrap(), 495);
        assert!(truthy(&event, "checkDirection").unwrap());
        assert_eq!(i(&event, "otherLayer").unwrap(), 8);
        assert_eq!(size.map(|v| v as f32), [0.6_f32, 1.6_f32]);
        let sprites = tk2d_ids(&source, "sharedassets6.assets", 1135, &[95, 101]).unwrap();
        let (image, side) = sheet(&sprites).unwrap();
        assert_eq!((image.width, image.height), (87, 174));
        assert!((side - 87.0 / 64.0).abs() < 0.00001);
    }

    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn blue_glob_once_clips_require_distinct_projected_cells() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = Source::from_doctor(&root).unwrap();
        let file = "sharedassets6.assets";
        let read = |id| source.read(&prefab_obj(&source, file, id).unwrap()).unwrap();
        let animator = read(1144);
        assert_eq!(i(&animator, "defaultClipId").unwrap(), 11);
        assert_eq!(i(get(&animator, "library").unwrap(), "m_PathID").unwrap(), 1092);
        let library = read(1092);
        let clips = get(&library, "clips").unwrap().list().unwrap();
        let mut ids = Vec::new();
        for (index, name, ticks, expected) in [
            (11, "Glob Fall", 3, &[95, 99, 96, 98, 94, 97, 100][..]),
            (12, "Glob Land", 5, &[101, 102, 103, 104, 105, 108, 107, 106][..]),
        ] {
            let clip = &clips[index];
            assert_eq!(get(clip, "name").unwrap().str().as_deref(), Some(name));
            assert_eq!(i(clip, "wrapMode").unwrap(), 2); // tk2dSpriteAnimationClip.Once
            assert_eq!(f(clip, "fps").unwrap() * ticks as f64, 60.);
            let frames: Vec<usize> = get(clip, "frames").unwrap().list().unwrap().iter()
                .map(|frame| i(frame, "spriteId").unwrap() as usize).collect();
            assert_eq!(frames, expected);
            ids.extend(frames);
        }
        // Isolated bank only. Prove how many distinct planes survive the real
        // Lanczos cut, palette quantization and plane deduplication.
        let measure = |poses: &[usize]| {
            let sprites = tk2d_ids(&source, file, 1135, poses).unwrap();
            let (image, side) = sheet(&sprites).unwrap();
            let mut s = burst_style(&blue_glob([0.6, 1.6]), side, -60., poses.len() as i64, "fx:blue_glob").unwrap();
            configure_blue_glob(&mut s);
            let textures = [(s.texture.clone(), Arc::new(image))];
            let bank = art_bank_split(&[s], &textures, 1, true).unwrap();
            let planes = bank.uploads.iter().filter(|u| u[3..] == [7, 25]).count();
            assert_eq!(planes, poses.len());
            assert_eq!(bank.art.len(), 3 * poses.len());
            (bank.blob.len(), bank.art.len())
        };
        let old = measure(&[95, 101]);
        let full = measure(&ids);
        assert_eq!((full.0 - old.0, full.1 - old.1), (4550, 39));
    }

    #[test]
    fn a_circle_burst_is_a_style_the_guest_loads() {
        let s = burst_style(&burst(), 0.5, -60.0, 2, "fx:test").unwrap();
        assert_eq!(s.samples.len(), 33);
        assert_eq!((s.shape, s.arc), (10, 340 * 65536));
        assert_eq!(s.speed, [5 * 65536, 20 * 65536]);
        assert_eq!(s.force[1], [-60 * 65536; 2]);
        assert!(s.count <= POOL_CAPACITY && s.rate > 0 && s.life[0] > 0);
        // free flight, ticks 12, cell 1, quarters 4.
        assert_eq!(s.additive, 0, "ordinary bursts have no contact-side restriction");
        assert_eq!(s.splash, 0x8000 | 12 | 1 << 8 | 4 << 12);
        assert!(s.splash >> 8 & 15 > 0, "the splash is another cell, never the flying one");
    }

    #[test]
    fn a_box_burst_carries_its_cone_in_the_axis_ranges() {
        let b = Burst {
            spread: [0.5, 4.5],
            angle: [100.0, 140.0],
            speed: [15.0, 25.0],
            splash: None,
            ..burst()
        };
        let s = burst_style(&b, 0.5, -60.0, 4, "fx:test").unwrap();
        assert_eq!((s.shape, s.speed), (5, [0, 0]));
        assert_eq!(s.shape_scale[..2], [65536, 9 * 65536]);
        // Up and to the left: x negative, y positive, and the speed range spans both ends.
        assert!(s.velocity[0][1] < 0 && s.velocity[1][0] > 0);
        assert!(s.velocity[1][1] >= 25 * 65536 * 7660 / 10000, "sin 100 at 25 m/s");
    }

    #[test]
    fn a_sprite_becomes_the_grey_of_its_light() {
        let mut im = hk_pil::Image::new(hk_pil::Mode::Rgba, 2, 1);
        im.data.copy_from_slice(&[255, 255, 255, 255, 255, 255, 255, 40]);
        let out = light_frames(&[(im, [0.0, 0.0, 0.2, 0.1])]);
        assert_eq!(out.len(), 1);
        let d = &out[0].0.data;
        // A white opaque texel is full light; a faint one (alpha 40) is dim, its luminance times its
        // alpha. The box is the sprite's own.
        assert_eq!(d[..4], [255, 255, 255, 255]);
        assert_eq!(d[4..7], [40, 40, 40]);
        assert_eq!(out[0].1, [0.0, 0.0, 0.2, 0.1]);
    }

    #[test]
    fn sheets_stack_cells_from_the_bottom_on_square_canvases() {
        let a = hk_pil::Image::new(hk_pil::Mode::Rgba, 20, 30);
        let b = hk_pil::Image::new(hk_pil::Mode::Rgba, 40, 10);
        let (im, side) = sheet(&[(a, [0.0, 0.0, 0.2, 0.3]), (b, [0.0, 0.0, 0.4, 0.1])]).unwrap();
        assert_eq!((im.width, im.height), (40, 80));
        assert!((side - 0.4).abs() < 1e-9, "40 px at 0.01 units a pixel");
    }
}

#[test]
#[ignore = "requires the supplied Unity installation"]
fn blue_glob_scene_pack() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = Source::from_doctor(&root).unwrap();
    let metadata: J = serde_json::from_slice(&std::fs::read(root.join("data/regions.json")).unwrap()).unwrap();
    let mut c = super::collect(&source, &metadata).unwrap();
    let mut images: HashMap<String, Arc<Image>> = c.synthetic.iter().cloned().collect();
    let mut ignored = Vec::new();
    let mut seen = Vec::new();
    let mut changed = Vec::new();
    let poses = tk2d_ids(&source, "sharedassets6.assets", 1135, &[95, 101]).unwrap();
    let original = Arc::new(sheet(&poses).unwrap().0);
        let texels = |b: &Bank, a: &[i64; 6]| -> Vec<u16> {
            let (u, v, w, h) = (a[0], a[1], a[2], a[3]);
            let x = (a[5] & 15) * 64 + u / 4;
            let y = (a[5] >> 4) * 256 + v;
            let px = (a[4] & 63) * 16;
            let py = a[4] >> 6;
            let word = |wx: i64, wy: i64| -> u16 {
                let up = b.uploads.iter().find(|u| u[1] <= wx && wx < u[1] + u[3] && u[2] <= wy && wy < u[2] + u[4]).unwrap();
                let at = (up[0] + ((wy - up[2]) * up[3] + wx - up[1]) * 2) as usize;
                u16::from_le_bytes([b.blob[at], b.blob[at + 1]])
            };
            let mut out = Vec::new();
            for yy in 0..h {
                for xx in 0..w {
                    let t = (word(x + xx / 4, y + yy) >> (4 * (xx % 4))) & 15;
                    out.push(word(px + i64::from(t), py));
                }
            }
            out
        };

    for scene in 0..90 {
        let data = pack_scene_art(&source, scene, &c, &mut images, &mut ignored).unwrap();
        let mut curves = vec![];
        if let Some(bank) = &data.bank {
            for s in data.styles.iter().filter(|s| s.texture.contains("blue_glob")) {
                let raw = pack_scene_effects(&data, &mut curves).unwrap();
                eprintln!("glob scene {scene} styles {} emitters {} cells {} vram {} art {} uploads {} raw {}",data.styles.len(),data.emitters.len(),s.cells,bank.blob.len(),bank.art.len(),bank.uploads.len(),raw.len());
                seen.push((scene,s.cells));
                let key = "fx:blue_glob";
                assert_eq!(s.splash >> 8 & 15, 7);
                let mut images2 = images.clone();
                images2.insert(key.into(), original.clone());
                for t in c.styles.iter_mut().filter(|v| v.texture == key) {
                    t.cells = 2;
                    t.splash = (t.splash & !0xf00) | 0x100;
                }
                let base = pack_scene_art(&source, scene, &c, &mut images2, &mut ignored).unwrap();
                for t in c.styles.iter_mut().filter(|v| v.texture == key) {
                    t.cells = 15;
                    t.splash = s.splash;
                }
                assert_eq!(base.emitters.len(),data.emitters.len());
                assert_eq!(base.styles.len(),data.styles.len());
                let b = base.bank.unwrap();
                assert_eq!(b.frames.len(), bank.frames.len());
                for (name,frames) in &b.frames {
                    let new_frames = &bank.frames.iter().find(|(k,_)| k==name).unwrap().1;
                    if name == key {
                        let mut seen_poses = std::collections::HashSet::new();
                        for f in new_frames {
                            let pose = texels(bank,&bank.art[f[2] as usize]);
                            assert!(pose.iter().any(|&v| v!=0));
                            assert!(seen_poses.insert(pose));
                        }
                        assert_eq!(seen_poses.len(), 15);
                        continue;
                    }
                    assert_eq!(frames.len(), new_frames.len());
                    for (x,y) in frames.iter().flatten().zip(new_frames.iter().flatten()) {
                        if texels(&b,&b.art[*x as usize]) != texels(bank,&bank.art[*y as usize]) {
                            changed.push((scene,name.clone()));
                        }
                    }
                }
            }
        }
    }
    refuse_dropped(&ignored).unwrap();
    changed.dedup(); assert!(changed.is_empty(), "{changed:?}");
    assert_eq!(seen.len(),3);
    assert!(seen.iter().all(|&(_, cells)| cells==15));
}
