//! Cooked region indices and bounded, persistent-in-session authored state.
use hk_format::Room;
use psx_math::Wide;
#[path = "debris.rs"]
pub mod debris;
/// A gate, the False Knight's floor or a Blocker's block changed this tick.
/// Their terrain is the scripted-edge set the `apply` chain rebuilds; the
/// simulation re-runs it at once (frame::simulate) instead of leaving it to
/// the next drawn frame, so what collides does not depend on the frame rate.
static mut SCRIPTED_TERRAIN_CHANGED: bool = false;
pub fn scripted_terrain_changed() {
    unsafe {
        SCRIPTED_TERRAIN_CHANGED = true;
    }
}
pub fn take_scripted_terrain_changed() -> bool {
    unsafe { core::mem::take(&mut *(&raw mut SCRIPTED_TERRAIN_CHANGED)) }
}

#[path = "particles.rs"]
pub mod particles;
use hk_sim::hero_attack::AttackType;
use hk_sim::{Grass, HeroHit, Params, Player, ONE};

/// Route telemetry: draws the last `State::apply` hid for state another view lists
/// (`KIND_REMOTE_ART`): a cut patch or broken stone seen from a view that only draws it.
#[no_mangle]
pub static mut HK_REMOTE_ART_HIDDEN: u32 = 0;
/// Route telemetry: waiting links whose bit `run_levers` set (a switch after its `Hit` wait, a toll, a scripted gate).
#[no_mangle]
pub static mut HK_LEVERS_OPENED: u32 = 0;
pub const BREAKABLES_PER_SCENE: usize = 128;
pub const GRASS_PER_SCENE: usize = 1024;
/// A breakable's BreakablePoleSimple bit (tools/world_metadata.py POLE_FLAG), the top bit of its fade.
pub const POLE_FLAG: u16 = 1 << 15;
use hk_format::world_meta::{
    self as meta, KIND_ACTOR, KIND_BENCH, KIND_BREAKABLE, KIND_CAMERA_LOCK, KIND_GATE,
    KIND_FRAGMENT, KIND_FRAGMENT_FRAMES, KIND_GEO_ART, KIND_GEO_ENEMY, KIND_GEO_ROCK, KIND_GEO_VIEW, KIND_GRASS, KIND_MASK_FADE, KIND_NPC,
    KIND_POGO, KIND_REGION_STATICS, KIND_REMOTE_ART, KIND_REMOTE_MASK, KIND_REVEAL_BINDINGS,
    KIND_REVEAL_MASK, KIND_SHROOM,
};

/// The admitted scene bank. Its bytes are immutable until the next exclusive
/// metadata admission, which `State::begin_world_admission` retires views for.
#[cfg(not(test))]
fn admitted_bank() -> Option<hk_format::WorldMeta<'static>> {
    crate::disc::admitted_world_metadata()
}
#[cfg(test)]
extern crate std;
/// Host tests select the bank per thread; the native harness runs tests in parallel.
#[cfg(test)]
std::thread_local! {
    pub static TEST_BANK: core::cell::Cell<&'static [u8]> = const { core::cell::Cell::new(&[]) };
}
#[cfg(test)]
fn admitted_bank() -> Option<hk_format::WorldMeta<'static>> {
    let bytes = TEST_BANK.with(|bank| bank.get());
    (!bytes.is_empty()).then(|| hk_format::WorldMeta::parse(bytes).expect("test bank"))
}

pub fn shade_spawn(scene: usize, death: [i32; 2], has_dash: bool) -> [i32; 2] {
    admitted_bank()
        .filter(|bank| bank.scene_id() as usize == scene)
        .map_or(death, |bank| bank.shade_spawn(death, has_dash))
}

pub fn lake_shade_at(scene: usize, position: [i32; 2]) -> bool {
    admitted_bank().is_some_and(|bank| bank.scene_id() as usize == scene && bank.lake_shade_at(position))
}

/// Bank region of a catalogue region. The last resolution is remembered
/// because uncached edge reads ask once per edge.
#[inline(never)]
pub fn bank_region(region: &Region) -> Option<meta::Region<'static>> {
    let bank = admitted_bank()?;
    #[cfg(not(test))]
    {
        static mut LAST: (usize, usize) = (usize::MAX, 0);
        let last = unsafe { LAST };
        if last.0 == region.global_id {
            if let Some(found) = bank.region(last.1) {
                if found.global_id() as usize == region.global_id {
                    return Some(found);
                }
            }
        }
        let index = (0..bank.region_count()).find(|&i| {
            bank.region(i)
                .is_some_and(|r| r.global_id() as usize == region.global_id)
        })?;
        unsafe { LAST = (region.global_id, index) };
        bank.region(index)
    }
    #[cfg(test)]
    bank.region_by_global_id(region.global_id as u32)
}

/// One mask fade record: a draw list and its linear fade-to-zero duration.
#[derive(Clone, Copy)]
pub struct MaskFade<'a> {
    object: meta::Object<'a>,
}
impl<'a> MaskFade<'a> {
    pub fn draws(&self) -> meta::Indices<'a> {
        self.object.indices(0)
    }
    pub fn ticks(&self) -> u16 {
        self.object.extra(1) as u16
    }
}
/// A breakable read from the bank: its object plus the mask fades that follow it.
#[derive(Clone, Copy)]
pub struct Breakable<'a> {
    region: meta::Region<'a>,
    object: meta::Object<'a>,
    index: usize,
    fades: usize,
}
impl<'a> Breakable<'a> {
    /// Scene-global state id (scene * BREAKABLES_PER_SCENE + state).
    pub fn id(&self) -> usize {
        self.object.state_id() as usize
    }
    pub fn bounds(&self) -> [i32; 4] {
        self.object.bounds()
    }
    pub fn persistent(&self) -> bool {
        self.object.flags() & 1 != 0
    }
    pub fn door_sound(&self) -> bool {
        self.object.flags() & 4 != 0
    }
    pub fn fade_ticks(&self) -> u16 {
        (self.object.flags() & !POLE_FLAG) >> 6
    }
    pub fn off(&self) -> meta::Indices<'a> {
        self.object.indices(0)
    }
    pub fn on(&self) -> meta::Indices<'a> {
        self.object.indices(1)
    }
    pub fn edges(&self) -> meta::Indices<'a> {
        self.object.indices(2)
    }
    /// A hidden wall's or cracked floor's hit counter (flag 8), which the cook
    /// places right after its breakable.
    pub fn secret(&self) -> Option<crate::secret_breaks::Spec<'a>> {
        if self.object.flags() & 8 == 0 {
            return None;
        }
        crate::secret_breaks::Spec::after(self.region, self.index)
    }
    pub fn fades(&self) -> impl Iterator<Item = MaskFade<'a>> + 'a {
        let region = self.region;
        (self.index + 1..self.index + 1 + self.fades)
            .filter_map(move |i| region.object(i).map(|object| MaskFade { object }))
    }
    /// The Knight's `body` against each of the boxes of the cooked hit
    /// polygons, each grown by `grow` on every side: a collapsing floor's
    /// touch, on its one solid box or on any of its trigger boxes.
    #[inline(never)]
    pub fn touches(&self, body: [i32; 4], grow: i32) -> bool {
        self.object.polygons().flatten().any(|polygon| {
            let mut b = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
            for [x, y] in polygon.points().flatten() {
                b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            }
            body[0] <= b[2] + grow && body[2] >= b[0] - grow && body[1] <= b[3] + grow && body[3] >= b[1] - grow
        })
    }
    /// Exact transformed source hit polygons against a nail polygon.
    #[inline(never)]
    pub fn hit_by(&self, polygon: &[[i32; 2]]) -> bool {
        for target in self.object.polygons().flatten() {
            let mut points = [[0i32; 2]; 16];
            let mut count = 0;
            for point in target.points().take(16).flatten() {
                points[count] = point;
                count += 1;
            }
            if polygons_overlap(polygon, &points[..count]) {
                return true;
            }
        }
        false
    }
}
/// Breakables of a bank region in cooked order, each with its trailing fades.
pub struct Breakables<'a> {
    region: Option<meta::Region<'a>>,
    index: usize,
}
impl<'a> Iterator for Breakables<'a> {
    type Item = Breakable<'a>;
    #[inline(never)]
    fn next(&mut self) -> Option<Breakable<'a>> {
        let region = self.region?;
        while let Some(object) = region.object(self.index) {
            let index = self.index;
            self.index += 1;
            if object.kind() != KIND_BREAKABLE {
                continue;
            }
            let mut fades = 0;
            while region
                .object(index + 1 + fades)
                .is_some_and(|o| o.kind() == KIND_MASK_FADE)
            {
                fades += 1;
            }
            return Some(Breakable {
                region,
                object,
                index,
                fades,
            });
        }
        None
    }
}
pub fn breakables(region: meta::Region<'_>) -> Breakables<'_> {
    Breakables {
        region: Some(region),
        index: 0,
    }
}
/// Masks in this region faded by a breakable owned elsewhere:
/// (owner state id, owner total fade ticks, fade).
pub fn remote_masks<'a>(
    region: meta::Region<'a>,
) -> impl Iterator<Item = (usize, u16, MaskFade<'a>)> + 'a {
    region
        .objects()
        .flatten()
        .filter(|o| o.kind() == KIND_REMOTE_MASK)
        .map(|object| {
            (
                object.state_id() as usize,
                object.extra(2) as u16,
                MaskFade { object },
            )
        })
}
/// A grass patch read from the bank: scene-global state id plus the shared
/// `Grass` record (bounds, off draw, on draw).
#[derive(Clone, Copy)]
pub struct Patch {
    pub state: usize,
    pub grass: Grass,
}
pub fn grass<'a>(region: meta::Region<'a>) -> impl Iterator<Item = Patch> + 'a {
    region
        .objects()
        .flatten()
        .filter(|o| o.kind() == KIND_GRASS)
        .map(|object| Patch {
            state: object.state_id() as usize,
            grass: Grass {
                bounds: object.bounds(),
                off_draw: object.extra(0) as usize,
                on_draw: object.extra(1) as usize,
            },
        })
}
/// Grass patches of a catalogue region through the admitted bank.
pub fn region_grass(region: &Region) -> impl Iterator<Item = Patch> {
    bank_region(region).into_iter().flat_map(grass)
}
/// A catalogue region's actor list: the bank's first region, which stores each
/// actor placement of the scene once, and the u16 object indices into it that
/// the region's statics object spans, in listing order (tools/world_metadata.py).
#[inline(never)]
fn actor_list(region: &Region) -> Option<(meta::Region<'static>, meta::Indices<'static>)> {
    let own = bank_region(region)?;
    let statics = own.objects().flatten().find(|o| o.kind() == KIND_REGION_STATICS)?;
    Some((admitted_bank()?.region(0)?, statics.actor_list()))
}
/// The placements `actor_list` names.
fn listed_actors(region: &Region) -> impl Iterator<Item = meta::Object<'static>> {
    actor_list(region)
        .into_iter()
        .flat_map(|(table, list)| list.filter_map(move |local| table.object(local as usize)))
}
/// Supported actor placements of a catalogue region, each with the
/// `SCENE_ACTORS[scene]` type it places. The type is linked once per scene and
/// the placement comes out of the bank object, so a scene pays for the enemy
/// types it introduces rather than for the enemies it stands up.
pub fn region_actors(
    region: &Region,
) -> impl Iterator<Item = (hk_sim::ActorPlacement, &'static hk_sim::ActorSpec)> {
    let specs: &'static [hk_sim::ActorSpec] = scene_specs(region.scene);
    listed_actors(region)
        .filter(|o| o.kind() == KIND_ACTOR && o.flags() & 64 != 0)
        .map(move |o| (actor_placement(&o), &specs[(o.extra(0) & 0xff) as usize]))
}
/// `region_actors` with each placement's position in the region's actor
/// list, which `region_actor` reads back.
pub fn region_actors_indexed(
    region: &Region,
) -> impl Iterator<Item = (usize, hk_sim::ActorPlacement, &'static hk_sim::ActorSpec)> {
    let specs: &'static [hk_sim::ActorSpec] = scene_specs(region.scene);
    listed_actors(region)
        .enumerate()
        .filter(|(_, o)| o.kind() == KIND_ACTOR && o.flags() & 64 != 0)
        .map(move |(i, o)| (i, actor_placement(&o), &specs[(o.extra(0) & 0xff) as usize]))
}
/// The runner audio family the actors of scene `scene_id` play (true: Mossman), None when it places no
/// Runner and no Zombie Shield, so no bank is needed to enter it.
#[cfg(not(test))]
pub fn runner_family(scene_id: usize) -> Option<bool> {
    // From the cook: the next scene's bank is wanted before its specs are read.
    crate::spec_pool::runner_family(scene_id)
}
#[cfg(test)]
pub fn runner_family(scene_id: usize) -> Option<bool> {
    hk_sim::runner_audio_family(SCENE_ACTORS.get(scene_id)?)
}
/// The placement `region_actors_indexed` listed at `index`.
#[inline(never)]
pub fn region_actor(
    region: &Region,
    index: usize,
) -> Option<(hk_sim::ActorPlacement, &'static hk_sim::ActorSpec)> {
    let (table, mut list) = actor_list(region)?;
    let o = table.object(list.nth(index)? as usize)?;
    (o.kind() == KIND_ACTOR && o.flags() & 64 != 0).then(|| {
        (
            actor_placement(&o),
            &scene_specs(region.scene)[(o.extra(0) & 0xff) as usize],
        )
    })
}
/// Upper bound for placement indices: the length of the region's actor list.
pub fn region_actor_count(region: &Region) -> usize {
    actor_list(region).map_or(0, |(_, list)| list.count())
}
/// What a table built from `region_actors` is valid for: the catalogue
/// region, whose bank bytes are the same every time its scene is admitted.
/// None while its bank is not the admitted one (it then lists nothing).
pub fn actors_key(region: &Region) -> Option<usize> {
    bank_region(region).map(|_| region.global_id)
}
/// The placement words of one `KIND_ACTOR` object (hk-format world_meta.rs): the spec index is word 0's low byte.
fn actor_placement(object: &meta::Object<'_>) -> hk_sim::ActorPlacement {
    let flags = object.flags();
    hk_sim::ActorPlacement {
        source_id: object.state_id(),
        x: object.extra(1),
        y: object.extra(2),
        initial_direction: if flags & 1 != 0 { 1 } else { -1 },
        random_start_direction: flags & 2 != 0,
        start_alert: flags & 4 != 0,
        start_right: flags & 8 != 0,
        rotation_q16: ((flags >> 8) & 3) as i32 * 90 * hk_sim::ONE,
        // Payload word 0's high half: the family actor's state offset in words.
        state: ((object.extra(0) as u32 >> 16) * 4) as u16,
        // Payload word 0's second byte (tools/world_metadata.py): the journal name its death records, plus one.
        journal: ((object.extra(0) >> 8) as u8).wrapping_sub(1),
    }
}
/// Reveal mask draw bindings of a catalogue region: (controller, draw) pairs
/// from the region's single `KIND_REVEAL_BINDINGS` object.
pub fn reveal_bindings(
    region: &Region,
) -> impl Iterator<Item = crate::reveal_masks::RevealMaskBinding> {
    let mut pairs = bank_region(region)
        .into_iter()
        .flat_map(|bank| bank.objects().flatten())
        .filter(|o| o.kind() == KIND_REVEAL_BINDINGS)
        .flat_map(|o| o.indices(0));
    core::iter::from_fn(move || {
        let controller = pairs.next()?;
        let draw = pairs.next()?;
        Some(crate::reveal_masks::RevealMaskBinding {
            controller: controller as u8,
            draw,
        })
    })
}
/// A static NailSlash target read from the bank.
#[derive(Clone, Copy)]
pub struct PogoTarget<'a> {
    object: meta::Object<'a>,
}
impl<'a> PogoTarget<'a> {
    pub fn bounds(&self) -> [i32; 4] {
        self.object.bounds()
    }
    /// The owning breakable's state id; a broken owner no longer bounces.
    pub fn breakable(&self) -> Option<usize> {
        (self.object.state_id() != u32::MAX).then_some(self.object.state_id() as usize)
    }
    /// Horizontal and up slashes bounce too, not only the down slash.
    pub fn horizontal_and_up(&self) -> bool {
        self.object.flags() & 1 != 0
    }
    #[inline(never)]
    pub fn hit_by(&self, polygon: &[[i32; 2]]) -> bool {
        for target in self.object.polygons().flatten() {
            let mut points = [[0i32; 2]; 16];
            let mut count = 0;
            for point in target.points().take(16).flatten() {
                points[count] = point;
                count += 1;
            }
            if polygons_overlap(polygon, &points[..count]) {
                return true;
            }
        }
        false
    }
}
/// Source CameraLockArea touching a catalogue region: its trigger, its
/// camera-centre limits as `ValidateBounds` leaves them, and its flags
/// (`camera::LOCK_*`).
#[derive(Clone, Copy)]
pub struct CameraLock {
    /// The lock's scene-unique source id, the same in every view that lists it.
    pub id: u32,
    pub bounds: [i32; 4],
    /// [xmin, xmax, ymin, ymax] of the camera centre.
    pub limits: [i32; 4],
    pub flags: u16,
    /// The secret whose break takes this lock away (a cracked floor's), if any.
    pub owner: Option<usize>,
    /// Ticks after the scene loads that a lifetime FSM disables the lock; 0 never.
    pub expires: u16,
    object: meta::Object<'static>,
}
impl CameraLock {
    /// OnTriggerEnter2D's overlap for the Knight's body box: the bounds when
    /// they are the trigger's one box, else a body corner inside any of its
    /// trigger polygons (the body is far smaller than every lock).
    #[inline(never)]
    #[optimize(size)]
    pub fn touches(&self, body: [i32; 4]) -> bool {
        let b = self.bounds;
        if !(b[0] <= body[2] && b[2] >= body[0] && b[1] <= body[3] && b[3] >= body[1]) {
            return false;
        }
        if self.object.polygon_count() <= 1 {
            return true;
        }
        for polygon in self.object.polygons().skip(1).flatten() {
            let mut points = [[0i32; 2]; 16];
            let mut count = 0;
            for point in polygon.points().take(16).flatten() {
                points[count] = point;
                count += 1;
            }
            for corner in [
                [body[0], body[1]],
                [body[2], body[1]],
                [body[2], body[3]],
                [body[0], body[3]],
            ] {
                if inside(&points[..count], corner) {
                    return true;
                }
            }
        }
        false
    }
}
/// The admitted scene's CameraLockAreas, which ride once in its bank's first
/// region: each one's object index there and trigger bounds, in bank order.
#[inline(never)]
#[optimize(size)]
pub fn camera_lock_objects(mut each: impl FnMut(u16, [i32; 4])) {
    let Some(region) = admitted_bank().and_then(|bank| bank.region(0)) else {
        return;
    };
    for local in 0..region.object_count() {
        if let Some(o) = region
            .object(local)
            .filter(|o| o.kind() == KIND_CAMERA_LOCK)
        {
            each(local as u16, o.bounds());
        }
    }
}
/// One of those locks by its object index.
#[inline(never)]
#[optimize(size)]
pub fn camera_lock(local: u16) -> Option<CameraLock> {
    let object = admitted_bank()?.region(0)?.object(local as usize)?;
    let polygon = object.polygons().next()?.ok()?;
    let mut points = polygon.points().flatten();
    let (low, high) = (points.next()?, points.next()?);
    Some(CameraLock {
        id: object.source_id(),
        bounds: object.bounds(),
        limits: [low[0], high[0], low[1], high[1]],
        flags: object.flags(),
        owner: (object.state_id() != u32::MAX).then_some(object.state_id() as usize),
        expires: object.extra(0) as u16,
        object,
    })
}
/// Source RestBench touching a catalogue region.
#[derive(Clone, Copy)]
pub struct Bench {
    pub bounds: [i32; 4],
    pub seat: [i32; 2],
    /// Knight clips Sit, Sit Idle, Get Off cooked into this view.
    pub clip_base: u16,
}
pub fn benches(region: &Region) -> impl Iterator<Item = Bench> {
    bank_region(region)
        .into_iter()
        .flat_map(|bank| bank.objects().flatten())
        .filter(|o| o.kind() == KIND_BENCH)
        .map(|o| Bench {
            bounds: o.bounds(),
            seat: [o.extra(0), o.extra(1)],
            clip_base: o.extra(2) as u16,
        })
}
/// Source BounceShroom touching a catalogue region. The cooker admits only an
/// axis-aligned box collider, so these bounds are the trigger's exact shape.
#[derive(Clone, Copy)]
pub struct Shroom {
    pub bounds: [i32; 4],
}
pub fn shrooms(region: &Region) -> impl Iterator<Item = Shroom> {
    bank_region(region)
        .into_iter()
        .flat_map(|bank| bank.objects().flatten())
        .filter(|o| o.kind() == KIND_SHROOM)
        .map(|o| Shroom { bounds: o.bounds() })
}
/// A talkable NPC standing in a catalogue region: the npc_control talk trigger
/// the hero body has to be inside, where the NPC stands and the view's clip
/// base for its Idle, Talk Left and Talk Right clips. `source_id` is what binds
/// it to its cooked conversation pages.
#[derive(Clone, Copy)]
pub struct Npc {
    pub bounds: [i32; 4],
    pub position: [i32; 2],
    pub clip_base: u16,
    pub source_id: u32,
}
/// Every NPC of the admitted scene with the catalogue slot of the view holding
/// it (its clips ride in that view's room), for drawing one the camera shows
/// from a neighbouring view. Walks every view's objects: call once per scene,
/// with `step` (the pad checkpoint in the guest) run between views.
pub fn scene_npcs(scene: usize, mut step: impl FnMut(), mut found: impl FnMut(usize, Npc)) {
    let Some(bank) = admitted_bank() else { return };
    if bank.scene_id() as usize != scene {
        return;
    }
    for region in bank.regions() {
        step();
        let Some(slot) = (region.global_id() as usize).checked_sub(1) else {
            continue;
        };
        for o in region.objects().flatten().filter(|o| o.kind() == KIND_NPC) {
            found(
                slot,
                Npc {
                    bounds: o.bounds(),
                    position: [o.extra(0), o.extra(1)],
                    clip_base: o.extra(2) as u16,
                    source_id: o.source_id(),
                },
            );
        }
    }
}
pub fn npcs(region: &Region) -> impl Iterator<Item = Npc> {
    bank_region(region)
        .into_iter()
        .flat_map(|bank| bank.objects().flatten())
        .filter(|o| o.kind() == KIND_NPC)
        .map(|o| Npc {
            bounds: o.bounds(),
            position: [o.extra(0), o.extra(1)],
            clip_base: o.extra(2) as u16,
            source_id: o.source_id(),
        })
}
/// Static targets touching a catalogue region, through the admitted bank.
pub fn pogo_targets(region: &Region) -> impl Iterator<Item = PogoTarget<'static>> {
    bank_region(region)
        .into_iter()
        .flat_map(|bank| bank.objects().flatten())
        .filter(|o| o.kind() == KIND_POGO)
        .map(|object| PogoTarget { object })
}
/// Whether a remote-art carrier's edges are blank, given whether its state bit is set. An
/// ordinary carrier's edges (a gate, a broken stone) go once the bit is set; an inverted one
/// (flag 1: a vine platform's `Activated Plat`) exists only once it is set.
#[inline(always)]
fn remote_edges_blank(carrier_flags: u16, set: bool) -> bool {
    set != (carrier_flags & 1 != 0)
}
/// True when a broken breakable of this region owns room edge `index`.
///
/// Walks the region's objects by index rather than through `Breakables`, whose
/// trailing-fade count this does not need: it is the deepest frame of the
/// Knight's sweep, which runs on the 1 KiB scratchpad stack.
#[inline(never)]
fn broken_edge(broken: &[u32], region: &Region, index: usize) -> bool {
    let Some(bank) = bank_region(region) else {
        return false;
    };
    for local in 0..bank.object_count() {
        let Some(object) = bank.object(local) else {
            continue;
        };
        let id = object.state_id() as usize;
        match object.kind() {
            KIND_BREAKABLE => {
                if broken[id / 32] & (1 << (id % 32)) != 0
                    && object.indices(2).any(|e| e as usize == index)
                {
                    return true;
                }
            }
            // A remote binding (a breakable another view lists) holds its edges too.
            KIND_REMOTE_ART => {
                let flags = object.flags();
                for entry in object.remote_art() {
                    let id = id + entry.state as usize;
                    if !entry.grass
                        && remote_edges_blank(flags, broken[id / 32] & (1 << (id % 32)) != 0)
                        && entry.edges.into_iter().any(|e| e as usize == index)
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}
fn region_breakables(region: &Region) -> Breakables<'static> {
    Breakables {
        region: bank_region(region),
        index: 0,
    }
}
/// The selected region as a runtime value: identity and bounds from the
/// admitted bank, effect tables from the per-scene statics and the variant
/// catalogues the bank's `KIND_REGION_STATICS` object indexes. No region
/// *content* is linked. One small table is still indexed by catalogue
/// slot, and it is the whole per-slot cost of the catalogue, one byte:
/// `disc::REGION_OWNER` (the manifest scene of the slot). The room index inside the scene is the slot
/// minus the scene's first slot, and the scenery packet budget rides in the slot's statics object.
#[derive(Clone, Copy)]
pub struct Region {
    pub global_id: usize,
    pub scene: usize,
    pub bounds: [i32; 4],
    pub collision_bounds: [i32; 4],
    pub camera: [i32; 4],
    pub grass_impact: Option<crate::impact::Spec>,
    pub particle_bank: Option<particles::Bank>,
    pub grass_emitters: &'static [particles::EmitterSpec],
}
/// The scene the False Knight is placed in, for carrying an HKS4 save's won
/// arena into the SceneData store.
#[cfg(not(test))]
pub fn false_knight_scene() -> Option<usize> {
    crate::spec_pool::false_knight_scene()
}
#[cfg(test)]
pub fn false_knight_scene() -> Option<usize> {
    SCENE_ACTORS.iter().position(|specs| hk_sim::places_false_knight(specs))
}
/// Scene owner of a catalogue slot (the catalogue's scene id, not the manifest index): two byte loads.
#[cfg(not(test))]
pub fn scene_of(region_id: usize) -> usize {
    crate::disc::SCENE_IDS[crate::disc::scene_index(region_id)] as usize
}
/// The native harnesses (tests/world_runtime.rs, tools/route_probe.rs) have no disc: they read the generated
/// per-slot scene list, which the guest does not link.
#[cfg(test)]
pub fn scene_of(region_id: usize) -> usize {
    REGION_SCENES[region_id] as usize
}
#[cfg(not(test))]
const REGION_COUNT: usize = crate::disc::REGION_COUNT;
#[cfg(test)]
const REGION_COUNT: usize = REGION_SCENES.len();
/// Build the Region value for a catalogue slot from the admitted bank.
/// None while that slot's scene bank is not the admitted one.
#[inline(always)]
pub fn resident(region_id: usize) -> Option<Region> {
    resident_with_budget(region_id).map(|(region, _)| region)
}
/// `resident`, with the slot's scenery packet budget: the host's `mandatory_packets` for the view, carried in
/// word 0 of its statics object, so no per-view table is linked for it.
#[inline(never)]
pub fn resident_with_budget(region_id: usize) -> Option<(Region, usize)> {
    if region_id >= REGION_COUNT {
        return None;
    }
    let scene = scene_of(region_id);
    let bank = admitted_bank()?;
    if bank.scene_id() as usize != scene {
        return None;
    }
    let region = bank.region_by_global_id(region_id as u32 + 1)?;
    let statics = region
        .object_of_kind(KIND_REGION_STATICS)
        .expect("region statics object in the admitted bank");
    let catalogue =
        |index: i32, len: usize| (index >= 0 && (index as usize) < len).then_some(index as usize);
    Some((
        Region {
            global_id: region_id + 1,
            scene,
            bounds: region.bounds(),
            collision_bounds: region.collision_bounds(),
            camera: region.camera(),
            grass_impact: catalogue(statics.extra(2), IMPACT_CATALOG.len())
                .map(|i| IMPACT_CATALOG[i]),
            particle_bank: catalogue(statics.extra(1), PARTICLE_BANKS.len())
                .map(|i| PARTICLE_BANKS[i]),
            grass_emitters: SCENE_EMITTERS[scene],
        },
        statics.extra(0) as usize,
    ))
}
/// The rigid debris code is the `debris` room module (host/code_modules.py): resident in the scenes
/// whose metadata bank carries pieces, which are the only ones that can launch or draw any.
#[cfg(not(test))]
#[inline(always)]
fn debris_here() -> bool {
    crate::modules::loaded(crate::modules::DEBRIS)
}
#[cfg(test)]
#[inline(always)]
fn debris_here() -> bool {
    true
}
/// A rigid debris piece of the admitted scene by its object index in the bank's
/// first region, where every piece of the scene sits at the head of the list.
#[inline(never)]
pub fn fragment_spec(local: u16) -> Option<debris::Spec> {
    let object = admitted_bank()?.region(0)?.object(local as usize)?;
    debris::decode(&object, local)
}
/// What drawing the piece `local` needs of it (`fragment_spec` without the polygon).
#[inline(never)]
pub fn fragment_look(local: u16) -> Option<debris::Look> {
    let object = admitted_bank()?.region(0)?.object(local as usize)?;
    debris::decode_look(&object)
}
/// The pieces of the scene's Breakable `owner` (a scene-qualified state id), which
/// a break launches.
#[inline(never)]
fn owner_fragments(owner: usize) -> impl Iterator<Item = debris::Spec> {
    let state = (owner % BREAKABLES_PER_SCENE) as u8;
    let region = admitted_bank().and_then(|bank| bank.region(0));
    (0..u16::MAX)
        .map_while(move |local| region?.object(local as usize).map(|object| (local, object)))
        .take_while(|(_, object)| object.kind() == KIND_FRAGMENT)
        .filter_map(|(local, object)| debris::decode(&object, local))
        .filter(move |spec| spec.owner == state)
}
/// The frame the piece `local` has in `region`'s animation bank; None where the
/// region cannot draw it (its owner is not one the region breaks). A region's map
/// is its first object that is not a piece: the pieces head only the first region.
#[inline(never)]
pub fn fragment_frame(region: &Region, local: u16) -> Option<u16> {
    let bank = bank_region(region)?;
    // The map's object index, found once per region: a draw asks for every piece every tick.
    #[cfg(not(test))]
    static mut MAP_AT: (usize, usize) = (usize::MAX, 0);
    #[cfg(not(test))]
    let first = {
        let (id, at) = unsafe { MAP_AT };
        if id == region.global_id {
            at
        } else {
            0
        }
    };
    #[cfg(test)]
    let first = 0;
    for at in first..bank.object_count() {
        let object = bank.object(at)?;
        match object.kind() {
            KIND_FRAGMENT => continue,
            KIND_FRAGMENT_FRAMES => {
                #[cfg(not(test))]
                unsafe {
                    MAP_AT = (region.global_id, at);
                }
                let mut pairs = object.indices(0);
                while let (Some(piece), Some(frame)) = (pairs.next(), pairs.next()) {
                    if piece == local {
                        return Some(frame);
                    }
                }
                return None;
            }
            _ => return None,
        }
    }
    None
}
#[derive(Clone, Copy)]
pub struct Gate {
    pub scene: usize,
    pub target_scene: usize,
    /// Catalogue slot of the destination region containing `spawn`.
    pub target_region: usize,
    pub bounds: [i32; 4],
    pub spawn: [i32; 2],
    /// Initial vertical velocity at the destination (Q16 units per second),
    /// except through a top gate (`side` 3), whose destination is a bottom
    /// gate: then the packed word `bottom_entry` reads.
    pub entry_word: i32,
    /// Source gate side: 1 left, 2 right, 3 top, 4 bottom, 5 door, 6 well ascent, 0 other.
    pub side: u8,
    /// The destination is a door (GatePosition.door): the Knight appears at it with no walk-in, whatever
    /// side he left by (host/world.py `DOOR_ENTRY`, bit 3 of the cooked side nibble).
    pub enters_door: bool,
    /// `Delay Collider` FSM: ticks after the scene starts before this gate's
    /// collider exists (top gates, 3 s).
    pub delay_ticks: u16,
    /// The PlayerData field the gate needs set, as one plus its index in
    /// `GATE_NEEDS`; 0 for none. A door the source hides at load until a field
    /// is set (Dirtmouth's door_sly, until slyRescued) cooks with it.
    pub need: u8,
}
impl Gate {
    /// The Knight's starting vertical speed at the destination.
    pub fn entry_vy(&self) -> i32 {
        // Only a top entry's word is a speed (negative, -12 units/s); bottom and
        // side entries carry the respawn marker there instead (`bottom_entry`,
        // bits 0-29, never negative).
        self.entry_word.min(0)
    }
    /// For a gate up into a bottom gate (host/world.py `bottom_entry_word`):
    /// the destination gate's hazard respawn marker as an offset from `spawn`
    /// (Q16), and its alwaysEnterLeft/Right facing (-1, 1, or 0 to keep his own).
    pub fn bottom_entry(&self) -> ([i32; 2], i32) {
        let w = self.entry_word;
        let field = |shift: u32| (w << (18 - shift)) >> 18 << 10;
        let facing = match (w >> 28) & 3 {
            1 => -1,
            2 => 1,
            _ => 0,
        };
        ([field(0), field(14)], facing)
    }
}
/// `GATE_NEEDS` (host/world.py) bound to their `player_data` fields.
#[cfg(not(test))]
const NEED_FIELDS: [crate::player_data::Field; GATE_NEEDS.len()] = {
    let mut fields = [0; GATE_NEEDS.len()];
    let mut i = 0;
    while i < GATE_NEEDS.len() {
        fields[i] = crate::player_data::find(GATE_NEEDS[i]);
        assert!(fields[i] < crate::player_data::COUNT, "a gate needs a field player_data has no row for");
        i += 1;
    }
    fields
};
/// Whether a gate's need is met now: the source re-evaluates the gate that
/// hides the door on every scene load, and the field only ever goes from unset
/// to set, so testing it when the door is used answers the same.
#[cfg(not(test))]
fn need_met(need: u8) -> bool {
    if need == 0 {
        return true;
    }
    let field = NEED_FIELDS[need as usize - 1];
    if field == crate::player_data::MENDER_STATE {
        return crate::mender_bug::dead(crate::player_data::store());
    }
    // door_jiji answers once its slab is down (`Activate Door`), though the key sets the field as it turns.
    crate::player_data::store().flag(field)
        && !(field == crate::player_data::JIJI_DOOR_UNLOCKED && crate::jiji::door_moving())
}
/// Every gate need met now, bit n for need n + 1 (a sign a need hides: `read_state::ReadPoint::hidden_by`).
pub fn needs_met() -> u8 {
    const _: () = assert!(GATE_NEEDS.len() <= 8, "needs_met packs one bit a need into a u8");
    (0..GATE_NEEDS.len()).fold(0, |bits, i| bits | u8::from(need_met(i as u8 + 1)) << i)
}
#[cfg(test)]
fn need_met(_: u8) -> bool {
    true
}
// The guest links data/regions_guest.rs: regions.rs without its spec statics, which travel in the scene's
// spec chunk (spec_pool.rs). The native harnesses keep the full file and read the statics directly.
#[cfg(not(test))]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/regions_guest.rs"));
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/regions.rs"));
/// The enemy types of scene `scene` (a catalogue scene id), in the order its placements index them.
#[cfg(not(test))]
#[inline(always)]
fn scene_specs(scene: usize) -> &'static [hk_sim::ActorSpec] {
    crate::spec_pool::specs(scene)
}
#[cfg(test)]
#[inline(always)]
fn scene_specs(scene: usize) -> &'static [hk_sim::ActorSpec] {
    SCENE_ACTORS[scene]
}
#[cfg(not(test))]
const _: () = assert!(
    SCENES == crate::disc::SCENE_COUNT,
    "state tables must cover every disc scene"
);

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strike {
    pub broken: u16,
    /// How many of `broken` are BreakablePoleSimple poles, which send the camera no shake.
    pub poles: u16,
    pub door_sounds: u16,
    /// The scene-qualified state id of the last ordinary Breakable this swing broke.
    pub last_broken: Option<usize>,
    pub grass_cut: u16,
    /// The middle of the last grass patch this swing cut (Q16 world), where its sound plays.
    pub grass_cut_at: [i32; 2],
    pub impact_dropped: u16,
    /// The middle of the gate switch this swing struck (Q16 world), where its `Hit` sound plays.
    pub gate_switch_at: Option<[i32; 2]>,
    /// The middle of the vine this swing cut (Q16 world), where `VinePlatformCut`'s sound plays.
    pub vine_cut_at: Option<[i32; 2]>,
    /// A hidden wall or cracked floor this swing hit or broke.
    pub secret: Option<SecretEvent>,
}
/// One accepted hit on a secret: which, its family, the hits it has taken and
/// whether that one broke it, and where its strike effect spawns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecretEvent {
    pub id: usize,
    pub family: u16,
    /// `collapse tute` (secret_breaks::Spec::tute).
    pub tute: bool,
    pub taken: u8,
    pub broke: bool,
    pub origin: [i32; 2],
}
/// Filtered terrain retained until its source region or exclusions change.
/// Coins, Scuttlers, enemies and effects otherwise re-decode and re-filter every
/// edge per body per tick, which exceeded a VBlank with 16 coins and 7 broken objects.
///
/// Edges the terrain tables hold per room: this one, the Knight's, and each
/// slot of the actors' copies (enemies::ActorEdges). Every solver reads its
/// terrain from one of these tables, so a room has to fit: the cook refuses
/// a room with more edges (host/hk-build certificates) and `refresh_edges`
/// asserts it. The largest room cooks 136 edges (Crossroads_10, the False
/// Knight's arena). The limit used to be 128, with an uncached tail for the
/// rooms past it; that tail was a cliff (Crossroads_10's neighbouring view
/// cooked 129 edges and every terrain query rescanned the bank's breakable
/// objects, so each simulation tick lost two VBlanks of pad service, the
/// catch-up loop in main could never drain the queue and `Fault::QueueFull`
/// panicked the guest into `psx_rt::halt`), and it also made every solver
/// generic over a second, slower reader type, 118 KB of duplicated code.
pub const EDGE_CACHE: usize = 144;
/// Slots in the scratch the Lifeblood cocoons, the Great Door and the arena
/// gates share for their exclusions. Eight held two of these; Crossroads_10's
/// first view alone binds eight gate edges, so a third controller in that view
/// would have tripped `append_script_edges`'s assertion on the disc rather
/// than in a test. `host/battle_gates.py` reads this number and refuses a
/// binding that would not fit, which is the check that keeps it honest.
/// Twenty since the False Knight's floor joined them: a broken `Break Floor`
/// is ten edges in the arena's right-hand views, and on a won arena slot 236
/// lifts those beside two gates' seven, seventeen at once.
pub const SCRIPT_EDGE_SLOTS: usize = 20;
/// Moving terrain only the Knight meets, after the room's edges: the lifts' boxes (game/src/lift.rs).
pub const KNIGHT_EXTRA_EDGES: usize = hk_sim::lift::KNIGHT_EDGES;
pub struct State {
    /// The room's edges, then up to `KNIGHT_EXTRA_EDGES` moving ones for the Knight's step (`knight_reader`).
    edge_cache: [[i32; 4]; EDGE_CACHE + KNIGHT_EXTRA_EDGES],
    edge_cache_count: usize,
    edge_cache_generation: u32,
    edge_cache_region_id: usize,
    edge_cache_room_key: usize,
    edge_cache_valid: bool,
    /// Bumped by every exclusion or source change; actor terrain scratch
    /// copies (enemies::ActorEdges) compare it instead of refilling per tick.
    pub edge_epoch: u32,
    world_generation: u32,
    geo_edges: [u16; 32],
    geo_edge_count: usize,
    lifeblood_edges: [u16; SCRIPT_EDGE_SLOTS],
    lifeblood_edge_count: usize,
    debris: debris::Pool,
    pub effect_draw_dropped: u32,
    impacts: crate::impact::Pool,
    broken: [u32; SCENES * BREAKABLES_PER_SCENE / 32],
    // Grass cuts and mask fades are transient: every scene leave resets its
    // scene, and exactly one scene is resident, so these tables hold the
    // resident scene only and are indexed by the state within the scene.
    // `broken` keeps the session-persistent bit of every scene's objects.
    grass: [u32; GRASS_PER_SCENE / 32],
    pub fade_left: [u16; BREAKABLES_PER_SCENE],
    fade_active: [u32; BREAKABLES_PER_SCENE / 32],
    triggers: Triggers,
    gates: Gates,
    pub secrets: crate::secret_breaks::Hits,
    /// Switches hit whose gate has not opened yet: (state id, ticks left). A switch's flag word
    /// holds the source's wait (its `Hit` state plus the gate's own opening) and the bit is set
    /// when it runs out, or when the scene is left, which the source does on a reload.
    pending_levers: [(u32, u16); PENDING_LEVERS],
}
/// Switches that can be waiting at once.
const PENDING_LEVERS: usize = 2;
/// Most gates one scene's first region may list before `State::gate` falls
/// back to reading them from the bank. The largest on the disc lists 6.
const GATE_SLOTS: usize = 8;
/// The admitted scene's gates, decoded once, in bank order.
struct Gates {
    generation: u32,
    /// Catalogue scene id + 1; 0 before the first bind.
    scene: usize,
    count: u8,
    overflow: bool,
    list: [Gate; GATE_SLOTS],
}
const NO_GATE: Gate = Gate {
    scene: 0,
    target_scene: 0,
    target_region: 0,
    bounds: [0; 4],
    spawn: [0; 2],
    entry_word: 0,
    side: 0,
    enters_door: false,
    delay_ticks: 0,
    need: 0,
};
/// Most hazard and checkpoint objects one bank region may list before the
/// trigger tests fall back to scanning every object. The largest region on the
/// disc lists 17: sixteen hazards and a checkpoint.
const TRIGGER_SLOTS: usize = 24;
/// The hazard and checkpoint objects of the region the Knight stands in, in
/// cooked order with their bounds, so the two per-tick trigger tests read a
/// short table instead of decoding every bank object. Hazards come first.
struct Triggers {
    generation: u32,
    /// Bank region global id; 0 before the first bind.
    region: u32,
    hazards: u8,
    count: u8,
    overflow: bool,
    object: [u8; TRIGGER_SLOTS],
    bounds: [[i32; 4]; TRIGGER_SLOTS],
}
const fn local(id: usize) -> usize {
    id % BREAKABLES_PER_SCENE
}
fn fill_edges(
    geo: &[u16],
    life: &[u16],
    broken: &[u32],
    region: &Region,
    room: &Room,
    cache: &mut [[i32; 4]],
) {
    let count = cache.len();
    room.edges_into(cache);
    let mut blank = |i: u16| {
        if (i as usize) < count {
            cache[i as usize] = [0; 4];
        }
    };
    for &i in geo.iter().chain(life) {
        blank(i);
    }
    for b in region_breakables(region).filter(|b| {
        let id = b.id();
        broken[id / 32] & (1 << (id % 32)) != 0
    }) {
        for i in b.edges() {
            blank(i);
        }
    }
    if let Some(bank) = bank_region(region) {
        for object in bank.objects().flatten() {
            if object.kind() != KIND_REMOTE_ART {
                continue;
            }
            let flags = object.flags();
            for entry in object.remote_art() {
                let id = object.state_id() as usize + entry.state as usize;
                if !entry.grass
                    && remote_edges_blank(flags, broken[id / 32] & (1 << (id % 32)) != 0)
                {
                    for i in entry.edges {
                        blank(i);
                    }
                }
            }
        }
    }
}
/// The one type of terrain reader: every solver (`Player::step`, the
/// `Actor::advance_*` family, the sight and ray queries, the pools) is
/// generic over `impl Fn(usize) -> [i32; 4]`, and Rust compiles each of them
/// once per closure type. Four types (the Knight's table, an actor's table,
/// an actor's uncached read, a reference to the first) once made 118 KB of
/// duplicated code. All readers come from here, over a table of
/// at most `EDGE_CACHE` edges, so there is one copy of each solver and its
/// terrain read is a bounds-checked load. Hand a reader to a solver by
/// reference or by value consistently; `&F` and `F` are two instances.
#[inline(always)]
pub fn terrain(table: &[[i32; 4]]) -> impl Fn(usize) -> [i32; 4] + '_ {
    move |index| table[index]
}
impl State {
    pub const fn new() -> Self {
        Self {
            edge_cache: [[0; 4]; EDGE_CACHE + KNIGHT_EXTRA_EDGES],
            edge_cache_count: 0,
            edge_cache_generation: 0,
            edge_cache_region_id: 0,
            edge_cache_room_key: 0,
            edge_cache_valid: false,
            edge_epoch: 0,
            world_generation: 0,
            geo_edges: [0; 32],
            geo_edge_count: 0,
            lifeblood_edges: [0; SCRIPT_EDGE_SLOTS],
            lifeblood_edge_count: 0,
            impacts: crate::impact::Pool::new(),
            debris: debris::Pool::new(),
            effect_draw_dropped: 0,
            broken: [0; SCENES * BREAKABLES_PER_SCENE / 32],
            grass: [0; GRASS_PER_SCENE / 32],
            fade_left: [0; BREAKABLES_PER_SCENE],
            fade_active: [0; BREAKABLES_PER_SCENE / 32],
            triggers: Triggers {
                generation: 0,
                region: 0,
                hazards: 0,
                count: 0,
                overflow: false,
                object: [0; TRIGGER_SLOTS],
                bounds: [[0; 4]; TRIGGER_SLOTS],
            },
            gates: Gates {
                generation: 0,
                scene: 0,
                count: 0,
                overflow: false,
                list: [NO_GATE; GATE_SLOTS],
            },
            secrets: crate::secret_breaks::Hits::new(),
            pending_levers: [(0, 0); PENDING_LEVERS],
        }
    }
    pub fn broken(&self, id: usize) -> bool {
        self.broken[id / 32] & (1 << (id % 32)) != 0
    }
    /// Save Game restore of a persistent breakable: broken, its fade long
    /// finished. An id past this catalogue (a record from a larger one) is
    /// ignored rather than trusted.
    pub fn restore_broken(&mut self, id: usize) {
        if id < SCENES * BREAKABLES_PER_SCENE {
            self.broken[id / 32] |= 1 << (id % 32);
            self.invalidate_edges();
        }
    }
    /// Every broken breakable whose break the source would save: its full
    /// `PersistentBoolItem`. Outside the resident scene that is every set bit,
    /// because leaving a scene clears the others (`reset_scene`); inside it the
    /// admitted bank's flag tells them apart. A breakable listed by two regions
    /// is reported twice, which the store's overwrite makes harmless.
    pub fn for_each_persistent_broken(&self, scene: usize, mut found: impl FnMut(usize)) {
        for (word, &bits) in self.broken.iter().enumerate() {
            let mut bits = bits;
            while bits != 0 {
                let id = word * 32 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if id / BREAKABLES_PER_SCENE != scene {
                    found(id);
                }
            }
        }
        let Some(bank) = admitted_bank() else { return };
        if bank.scene_id() as usize != scene {
            return;
        }
        // By object rather than through `Breakables`, which also counts each
        // one's trailing fades: this only needs the flag and the id.
        for region in bank.regions() {
            for object in region.objects().flatten() {
                let id = object.state_id() as usize;
                if object.kind() == KIND_BREAKABLE && object.flags() & 1 != 0 && self.broken(id) {
                    found(id);
                }
            }
        }
    }
    /// Returns false for an already broken source object, including another
    /// copy of its metadata after loading an overlapping region.
    #[inline(never)]
    pub fn break_object(&mut self, id: usize, fade_ticks: u16) -> bool {
        if self.broken(id) {
            return false;
        }
        self.broken[id / 32] |= 1 << (id % 32);
        let slot = local(id);
        self.fade_left[slot] = fade_ticks;
        if fade_ticks != 0 {
            self.fade_active[slot / 32] |= 1 << (slot % 32);
        }
        self.invalidate_edges();
        true
    }
    pub fn cut(&self, id: usize) -> bool {
        let id = id % GRASS_PER_SCENE;
        self.grass[id / 32] & (1 << (id % 32)) != 0
    }
    pub fn cut_grass(&mut self, id: usize) {
        let id = id % GRASS_PER_SCENE;
        self.grass[id / 32] |= 1 << (id % 32);
    }
    /// The module guard must dominate both the metadata iterator and Body::launch.
    /// Keep one shared copy for ordinary hits and the Crossroads sign.
    #[inline(never)]
    // Compiled for size: once a break.
    #[cfg_attr(not(test), optimize(size))]
    fn fling_pieces(&mut self, scene: usize, owner: usize, kind: u8, facing: i32) {
        if debris_here() {
            self.debris.spawn(scene, owner_fragments(owner), kind, facing);
        }
    }
    /// Sign Control owns persistence. This key only selects the five
    /// fragments in the Crossroads_01 scene bank (host/effects.py).
    #[inline(always)]
    pub fn fling_sign(
        &mut self,
        region: &Region,
        kind: u8,
        sign: [i32; 4],
        slash: Option<&hk_sim::hero_attack::HeroHit>,
    ) {
        const KEY: usize = 127;
        self.fling_pieces(region.scene, KEY, kind, 1);
        if region.grass_impact.is_some() {
            if let Some(hit) = slash.filter(|h| h.hits(sign)) {
                let side = if kind == 6 { -1 } else { 1 };
                let _ = self.impacts.spawn(region.scene, KEY, sign, hit.bounds, side);
            }
        }
    }
    /// A nail hit on an enemy: HealthManager's `slashImpactPrefab` is the
    /// same `Slash Impact R` GrassCut spawns, so the views of a scene with
    /// grass already hold its clips; elsewhere nothing is drawn. It faces
    /// away from the Knight, by the side the nail is on, as GrassCut's does.
    pub fn hit_impact(
        &mut self,
        region: &Region,
        source: usize,
        bounds: [i32; 4],
        player_x: i32,
    ) -> bool {
        let sign = if Wide::of(bounds[0]).plus(bounds[2]).div_pow2(1).cmp_i32(player_x).is_ge() {
            1
        } else {
            -1
        };
        region.grass_impact.is_some()
            && self
                .impacts
                .spawn(region.scene, source, bounds, bounds, sign)
    }
    /// One call per 60 Hz simulation tick, including GPU-wait VBlanks.
    pub fn draw_impacts(&mut self, region: &Region, room: &Room, camera: (i32, i32)) -> u32 {
        let debris = if debris_here() {
            self.debris.draw(
                region.scene,
                fragment_look,
                |piece| fragment_frame(region, piece),
                room,
                camera,
            )
        } else {
            0
        };
        let (impacts, skipped) =
            self.impacts
                .draw_limited(region.scene, region.grass_impact, room, camera, 32 - debris);
        self.effect_draw_dropped = self.effect_draw_dropped.saturating_add(skipped);
        let draw = || particles::pool().draw(region.scene, region.particle_bank, room, camera);
        #[cfg(test)]
        let particles = draw();
        // The draw spills heavily; its frames go on the scratchpad.
        // SAFETY: the renderer calls this between its scenery passes, outside any scratchpad call.
        #[cfg(not(test))]
        let particles = unsafe { crate::spstack::sim(draw) };
        debris + impacts + particles
    }
    /// The break particles that are drawn in front of the Knight and his slash.
    pub fn draw_front_particles(&mut self, scene: usize, camera: (i32, i32)) -> u32 {
        let draw = || particles::pool().draw_front(scene, camera);
        #[cfg(test)]
        return draw();
        // SAFETY: as `draw_impacts`.
        #[cfg(not(test))]
        unsafe {
            crate::spstack::sim(draw)
        }
    }
    /// Rigid debris pieces in flight or at rest.
    pub fn debris_active(&self) -> usize {
        self.debris.active()
    }
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn tick_debris(&mut self, region: &Region, room: &Room) {
        particles::pool().tick(region.scene, region.particle_bank);
        #[cfg(not(test))]
        particles::pool().raise_ambient(region.scene);
        particles::pool().defer_break_tick();
        self.refresh_edges(region, room);
        let count = room.counts[5];
        let edge = terrain(&self.edge_cache[..self.edge_cache_count]);
        if debris_here() {
            self.debris.tick(
                region.scene,
                fragment_spec,
                region.collision_bounds,
                count,
                edge,
            );
        }
    }
    /// The break particles' pass for the simulation ticks since the last picture, before it.
    #[inline(never)]
    #[cfg_attr(target_arch = "mips", optimize(size))]
    pub fn tick_break_particles(&mut self, region: &Region, room: &Room) {
        if particles::pool().active() == 0 {
            return;
        }
        self.refresh_edges(region, room);
        let count = room.counts[5];
        let edge = terrain(&self.edge_cache[..self.edge_cache_count]);
        particles::pool().tick_break(region.scene, region.collision_bounds, count, &edge);
    }
    /// The resident scene payload is immutable. Explicit world generation plus
    /// global region ID and the borrowed room view select the local edge
    /// reference list. The view address only disambiguates two immutable room
    /// slices during one generation; world_generation invalidates it whenever
    /// the reusable arena is replaced.
    #[inline(always)]
    fn edge_cache_matches(&self, region: &Region, room: &Room) -> bool {
        self.edge_cache_valid
            && self.edge_cache_count == room.counts[5]
            && self.edge_cache_generation == self.world_generation
            && self.edge_cache_region_id == region.global_id
            && self.edge_cache_room_key == room as *const Room as usize
    }
    /// Read the same terrain as fill_edges_in_view for the Knight's room.
    /// Exclude any transient lift edges that were appended for the Knight.
    /// The borrow prevents a controller changing exclusions during a query.
    pub(crate) fn cached_actor_edges(&self, region: &Region, room: &Room) -> Option<&[[i32; 4]]> {
        self.edge_cache_matches(region, room).then(|| &self.edge_cache[..self.edge_cache_count])
    }
    /// Retire every view before the reusable world/geometry arena can be
    /// overwritten. Call once for every metadata admission, including a retry
    /// of the same scene at the same address.
    pub fn begin_world_admission(&mut self) {
        self.world_generation = self.world_generation.wrapping_add(1);
        self.invalidate_edges();
    }
    fn invalidate_edges(&mut self) {
        self.edge_cache_count = 0;
        self.edge_cache_valid = false;
        self.edge_epoch = self.edge_epoch.wrapping_add(1);
    }
    /// Rebuild only after an exclusion mutation or source change. Returns true
    /// when the table was rebuilt.
    pub fn refresh_edges(&mut self, region: &Region, room: &Room) -> bool {
        if self.edge_cache_matches(region, room) {
            return false;
        }
        let count = room.counts[5];
        assert!(count <= EDGE_CACHE, "room terrain past the edge table");
        let Self {
            edge_cache,
            edge_cache_count,
            geo_edges,
            geo_edge_count,
            lifeblood_edges,
            lifeblood_edge_count,
            broken,
            ..
        } = self;
        fill_edges(
            &geo_edges[..*geo_edge_count],
            &lifeblood_edges[..*lifeblood_edge_count],
            broken,
            region,
            room,
            &mut edge_cache[..count],
        );
        *edge_cache_count = count;
        self.edge_cache_generation = self.world_generation;
        self.edge_cache_region_id = region.global_id;
        self.edge_cache_room_key = room as *const Room as usize;
        self.edge_cache_valid = true;
        true
    }
    pub fn tick(&mut self) {
        self.impacts.tick();
        self.secrets.tick();
        self.run_levers(false);
        // Only broken source objects with an unfinished fade need a timer
        // update; retain scene-global countdowns and exact simultaneous expiry.
        for (word, active) in self.fade_active.iter_mut().enumerate() {
            let mut bits = *active;
            while bits != 0 {
                let bit = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let time = &mut self.fade_left[word * 32 + bit];
                *time = time.saturating_sub(1);
                if *time == 0 {
                    *active &= !(1 << bit);
                }
            }
        }
    }
    pub fn enemy_death_particles(&mut self, region: &Region, source: u32, position: [i32; 3]) {
        if let Some(bank) = region.particle_bank {
            particles::pool().spawn_death(region.scene, source, position, bank);
        } else {
            // Every other scene's `deathPuffMedPrefab`, cooked at the Crawler's -0.2 below its anchor
            // (host/hk-cook break_effects/scenery.rs); a scene without room for it raises nothing.
            particles::pool().spawn_break_salted(
                region.scene,
                particles::DEATH_PUFF_OWNER,
                [position[0], position[1]],
            );
        }
    }
    #[cfg_attr(not(test), optimize(size))]
    pub fn reset_scene(&mut self, scene: usize) {
        self.begin_world_admission();
        self.impacts.clear_scene(scene);
        self.debris.clear_scene(scene);
        particles::pool().clear_scene(scene);
        assert!(scene < SCENES);
        self.grass.fill(0);
        self.secrets.reset();
        self.run_levers(true);
        // The scene being reset is the admitted one: both callers pass the
        // current region's scene before the next admission.
        let bank = admitted_bank().expect("world metadata admitted for scene reset");
        assert!(
            bank.scene_id() as usize == scene,
            "scene reset needs that scene's bank"
        );
        for object in bank.regions().flat_map(breakables) {
            if !object.persistent() {
                let id = object.id();
                self.broken[id / 32] &= !(1 << (id % 32));
                let slot = local(id);
                self.fade_left[slot] = 0;
                self.fade_active[slot / 32] &= !(1 << (slot % 32));
            }
        }
    }
    /// The live nail swing against the exact transformed source target polygons.
    /// Breakable.Hit breaks on the first hit; health counters are not invented.
    /// A hidden wall or cracked floor counts its hits instead (secret_breaks):
    /// `swing` names the nail swing, which lands once per target, and `body`
    /// is the Knight's box for a floor's `Hero Range`.
    ///
    /// `attack` is the hit's `AttackTypes`. `Breakable.Hit` (and `BreakablePoleSimple`, which takes the `Hero Spell` tag)
    /// breaks on every type. Generic is Thorns of Agony's `Thorn Hit` (no tag): the nail's branch, its effects keyed by the
    /// direction of the wedge (Hit R/U/L/D) that reaches the object. Spell is Vengeful Spirit's ball: `spellHitEffectPrefab`
    /// (`Fireball Hit`, an Animator sprite this port does not cook) in place of the nail's `Slash Impact R` and `Strike Nail
    /// R`, the rest keyed by the ball's `direction` (0 or 180). Every other receiver here wants the `Nail Attack` tag or the
    /// nail's attack type and ignores both: grass (`GrassCut`, `GrassBehaviour`), a vine's `VinePlatformCut`, a switch's
    /// `Switch Control` trigger (host/world_links.py cooks only the `Nail Attack` variant), a toll, and a secret's `Check If
    /// Nail` (a spell's own answer there is `spell_strike`).
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn strike(
        &mut self,
        region: &Region,
        hit: &HeroHit,
        hero_x: i32,
        swing: u32,
        body: [i32; 4],
        attack: AttackType,
    ) -> Strike {
        let mut result = Strike::default();
        let (polygon, bounds) = (hit.points(), hit.bounds);
        for object in region_breakables(region) {
            let id = object.id();
            let raw = object.object.flags();
            // A BreakablePoleSimple (host/breakables.py pole_sources): `OnTriggerEnter2D` answers the `Nail
            // Attack` tag at a damages_enemy `direction` in [0, 45) or [135, 225) (the side slashes, kinds 0
            // and 1) and the `Hero Spell` tag; Thorns' strike carries neither. Its bit is the fade's top one.
            let pole = raw & POLE_FLAG != 0;
            let flags = raw & !POLE_FLAG;
            if pole && (attack == AttackType::Generic || (attack == AttackType::Nail && hit.kind >= 2)) {
                continue;
            }
            if attack != AttackType::Nail && flags & (8 | 16 | 32) != 0 {
                continue;
            }
            if flags & 8 != 0 {
                if let Some(e) = self.strike_secret(object, bounds, polygon, swing, body) {
                    result.broken += u16::from(e.broke);
                    result.secret = Some(e);
                }
                continue;
            }
            // A vine platform's cut (flag 16 with no gate delay) answers side slashes only: the
            // original's `VinePlatformCut.OnTriggerEnter2D` returns for the nail's `direction` in
            // [45, 135) (up) and [225, 360) (down), so the port's kinds 0 and 1 cut it, 2 and 3 do not.
            let vine_refuses = flags & 16 != 0 && flags >> 6 == 0 && hit.kind >= 2;
            if !vine_refuses
                && !self.broken(id)
                && overlap(bounds, object.bounds())
                && object.hit_by(polygon)
                && self.hit_object(id, flags)
            {
                // A switch (flag 16, host/world_links.py) has set its bit, and the terrain and art
                // bound to the bit follow. It breaks nothing: no particles, no debris. It counts as
                // a break for the camera's `EnemyKillShake`, which the source's `Hit` sends too.
                if flags & 16 != 0 {
                    result.broken += 1;
                    // A `Switch Control` switch waits before it opens (its `Hit` state); a Vine
                    // Platform's cut does not, and plays its own sound.
                    let b = object.bounds();
                    let at = Some([b[0] / 2 + b[2] / 2, b[1] / 2 + b[3] / 2]);
                    if flags >> 6 != 0 {
                        result.gate_switch_at = at;
                    } else {
                        result.vine_cut_at = at;
                    }
                    continue;
                }
                let (kind, facing) = if attack == AttackType::Generic {
                    let (at, ob) = (hit.centre(), object.bounds());
                    match hk_sim::thorns::cardinal(ob[0] / 2 + ob[2] / 2 - at[0], ob[1] / 2 + ob[3] / 2 - at[1]) {
                        0 => (0, 1),
                        1 => (2, hit.facing),
                        2 => (0, -1),
                        _ => (3, hit.facing),
                    }
                } else if pole && attack == AttackType::Spell {
                    // A spell sends the top to the right whichever way the ball flies (the x sign stays 1).
                    (hit.kind, 1)
                } else {
                    (hit.kind, hit.facing)
                };
                particles::pool().spawn_break(region.scene, id, kind as u8, facing);
                // `Breakable.Hit`: the nail's impact at the mid-point between it and the object,
                // and Dust Hit Med there.
                let ob = object.bounds();
                let mid = |a: usize, b: usize| {
                    Wide::of(bounds[a]).plus(bounds[b]).plus(ob[a]).plus(ob[b]).div_pow2(2).low()
                };
                let sign = if Wide::of(ob[0]).plus(ob[2]).div_pow2(1).cmp_i32(hero_x).is_ge() {
                    1
                } else {
                    -1
                };
                if attack != AttackType::Spell && region.grass_impact.is_some() {
                    let _ = self.impacts.spawn(region.scene, id, ob, bounds, sign);
                }
                // `Breakable.Hit`'s Dust Hit Med and `Break`'s EnemyKillShake are not the pole's.
                if !pole {
                    particles::pool().spawn_break_salted(
                        region.scene,
                        particles::HIT_DUST_OWNER,
                        [mid(0, 2), mid(1, 3)],
                    );
                }
                result.poles += u16::from(pole);
                self.fling_pieces(region.scene, id, kind as u8, facing);
                result.broken += 1;
                result.last_broken = Some(id);
                result.door_sounds += u16::from(object.door_sound());
            }
        }
        for patch in region_grass(region) {
            if attack == AttackType::Nail
                && !self.cut(patch.state)
                && overlap(bounds, patch.grass.bounds)
                && hk_sim::polygon_hits_box(polygon, patch.grass.bounds)
            {
                self.cut_grass(patch.state);
                result.grass_cut += 1;
                let b = patch.grass.bounds;
                result.grass_cut_at = [b[0] / 2 + b[2] / 2, b[1] / 2 + b[3] / 2];
                if let Some(bank) = region.particle_bank {
                    if let Some(&emitter) = region
                        .grass_emitters
                        .iter()
                        .find(|e| e.state as usize == patch.state % GRASS_PER_SCENE)
                    {
                        particles::pool().spawn_grass(region.scene, emitter, bank);
                    }
                } else {
                    // The scene's own grass leaves (`GrassCut.particles`, break_effects/scenery.rs), cooked
                    // from its first tuft and raised at the tuft cut.
                    particles::pool().spawn_break_salted(
                        region.scene,
                        particles::GRASS_OWNER,
                        result.grass_cut_at,
                    );
                }
                if region.grass_impact.is_some() {
                    let sign = if Wide::of(patch.grass.bounds[0])
                        .plus(patch.grass.bounds[2])
                        .div_pow2(1)
                        .cmp_i32(hero_x)
                        .is_ge()
                    {
                        1
                    } else {
                        -1
                    };
                    if !self.impacts.spawn(
                        region.scene,
                        patch.state,
                        patch.grass.bounds,
                        bounds,
                        sign,
                    ) {
                        result.impact_dropped += 1;
                    }
                }
            }
        }
        result
    }
    /// A secret's particle bursts: its per-hit set, or its break. The effect
    /// cook keys a secret's emitters by owner `id | stage << 13` (stage 0 the
    /// break, 1 and 2 a floor's hits, 3 a wall's every hit).
    pub fn secret_particles(&mut self, region: &Region, e: &SecretEvent, facing: i32) {
        let stage = if e.broke {
            0
        } else if matches!(
            e.family,
            crate::secret_breaks::FAMILY_WALL | crate::secret_breaks::FAMILY_WALL_TK2D
        ) {
            3
        } else {
            e.taken.min(2) as usize
        };
        particles::pool().spawn_break(region.scene, e.id | stage << 13, 2, facing);
    }
    /// A nail swing landed on object `id` whose flag word is `flags`: it breaks after the
    /// fade the word's top bits hold. A switch (flag 16) carries the source's wait there
    /// instead (its `Hit` state, then the gate's own opening): its bit is set when
    /// `run_levers` counts it out. False when the object was already broken, is already
    /// waiting, or both slots are taken.
    #[inline(never)]
    fn hit_object(&mut self, id: usize, flags: u16) -> bool {
        let wait = flags >> 6;
        // A Toll Machine's bit (flag 32, host/world_links.py `toll_record`) is the room's toll module's to set,
        // by paying; the nail leaves it alone.
        if flags & 32 != 0 {
            return false;
        }
        if flags & 16 == 0 || wait == 0 {
            return self.break_object(id, wait);
        }
        let queued = self.queue_lever(id, wait);
        if queued {
            switch_sets_field(id);
        }
        queued
    }
    /// A switch's bit `id` will be set in `wait` ticks. False when it is already waiting or both slots are taken.
    #[inline(never)]
    fn queue_lever(&mut self, id: usize, wait: u16) -> bool {
        if self.pending_levers.iter().any(|&(waiting, ticks)| ticks > 0 && waiting as usize == id) {
            return false;
        }
        match self.pending_levers.iter_mut().find(|slot| slot.1 == 0) {
            Some(slot) => {
                *slot = (id as u32, wait);
                true
            }
            None => false,
        }
    }
    /// A Toll Machine took its price: the scene's toll bit `id` is set after the source's wait, and with the
    /// scene's gates gone (the room's toll module, game/src/toll.rs).
    pub fn toll_paid(&mut self, id: usize, wait: u16) -> bool {
        self.queue_lever(id, wait)
    }
    /// A scripted gate's sender ran (host/world_links.py `scripted_gate_records`, the Mound's Bone Gate opened by
    /// the Snail Shaman, game/src/shaman.rs): its bit `id` is set after the gate's own opening, `wait` ticks.
    pub fn open_scripted_gate(&mut self, id: usize, wait: u16) -> bool {
        self.queue_lever(id, wait)
    }
    /// One tick of the waiting switches, which break when their wait runs out. With `flush`
    /// every waiting switch breaks now: the scene is being left, and the source's switch has
    /// already persisted its hit by then.
    #[inline(never)]
    fn run_levers(&mut self, flush: bool) {
        for index in 0..PENDING_LEVERS {
            let slot = &mut self.pending_levers[index];
            if slot.1 != 0 {
                slot.1 = if flush { 0 } else { slot.1 - 1 };
                if slot.1 == 0 {
                    let id = slot.0 as usize;
                    if self.break_object(id, 0) {
                        unsafe {
                            HK_LEVERS_OPENED = HK_LEVERS_OPENED.wrapping_add(1);
                        }
                    }
                }
            }
        }
    }
    /// One nail swing against one secret whose object carries flag 8.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn strike_secret(
        &mut self,
        object: Breakable,
        bounds: [i32; 4],
        polygon: &[[i32; 2]],
        swing: u32,
        body: [i32; 4],
    ) -> Option<SecretEvent> {
        let spec = object.secret()?;
        let id = object.id();
        if self.broken(id) || !overlap(bounds, object.bounds()) || !object.hit_by(polygon) {
            return None;
        }
        let (taken, broke) = match self.secrets.nail(id, &spec, swing, body) {
            crate::secret_breaks::Outcome::Broken => {
                if !self.break_object(id, 0) {
                    return None;
                }
                (spec.hits(), true)
            }
            crate::secret_breaks::Outcome::Hit(taken) => (taken, false),
            crate::secret_breaks::Outcome::Refused => return None,
        };
        Some(SecretEvent {
            id,
            family: spec.family(),
            tute: spec.tute(),
            taken,
            broke,
            origin: spec.origin(),
        })
    }
    /// Vengeful Spirit's ball against the region's secrets: `Check If Nail`
    /// sends attackType 2 to `Spell Destroy`, which breaks a hidden wall at
    /// once. A cracked floor refuses spells.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn spell_strike(&mut self, region: &Region, ball: [i32; 4]) -> Option<SecretEvent> {
        let square = [
            [ball[0], ball[1]],
            [ball[2], ball[1]],
            [ball[2], ball[3]],
            [ball[0], ball[3]],
        ];
        self.direct_break(region, &square, Some(ball))
    }
    /// Crossroads_21, level58:5201. The tagged club enters the wall trigger
    /// on either of its two live frames. Idle → PD Bool? → Break, without
    /// spending a nail hit or checking the Knight's position.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn guard_swipe(&mut self, region: &Region, facing: i32, position: [i32; 2], elapsed: u16) -> Option<SecretEvent> {
        use hk_sim::husk_guard::{swipe_polygon, SWIPE_FRAME_TICKS};
        if elapsed != SWIPE_FRAME_TICKS && elapsed != SWIPE_FRAME_TICKS * 2 {
            return None;
        }
        let mut points = [[0; 2]; 8];
        self.direct_break(region, swipe_polygon(facing, position, elapsed, &mut points), None)
    }
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn direct_break(&mut self, region: &Region, polygon: &[[i32; 2]], spell: Option<[i32; 4]>) -> Option<SecretEvent> {
        for object in region_breakables(region) {
            let Some(spec) = object.secret() else {
                continue;
            };
            let id = object.id();
            let accepts = match spell {
                Some(ball) => spec.spell() && overlap(ball, object.bounds()),
                None => spec.wall() && self.secrets.idle(id),
            };
            if !accepts || self.broken(id) {
                continue;
            }
            if object.hit_by(polygon) && self.break_object(id, 0) {
                unsafe {
                    crate::secret_breaks::HK_SECRET_BREAKS =
                        crate::secret_breaks::HK_SECRET_BREAKS.wrapping_add(1)
                };
                return Some(SecretEvent {
                    id,
                    family: spec.family(),
                    tute: spec.tute(),
                    taken: spec.hits(),
                    broke: true,
                    origin: spec.origin(),
                });
            }
        }
        None
    }
    /// The Knight's body against the region's collapsing floors (`collapse
    /// small`), once a tick: a first touch of one's solid box is its `Split`
    /// (an event with `broke` false), and 0.4 s later its `Break` takes the
    /// box and the solids under it away through the broken bit, which its
    /// PersistentBoolItem keeps (`Activate` on a reload).
    #[inline(never)]
    pub fn touch_secrets(&mut self, region: &Region, body: [i32; 4]) -> Option<SecretEvent> {
        for object in region_breakables(region) {
            let Some(spec) = object.secret() else {
                continue;
            };
            let id = object.id();
            if !spec.collapse() || self.broken(id) {
                continue;
            }
            let broke = if self.secrets.collapse_due(id) {
                if !self.break_object(id, 0) {
                    continue;
                }
                unsafe {
                    crate::secret_breaks::HK_COLLAPSES =
                        crate::secret_breaks::HK_COLLAPSES.wrapping_add(1)
                };
                true
            } else if self.secrets.touch(id, &spec, || {
                object.touches(body, crate::secret_breaks::COLLAPSE_CONTACT)
            }) {
                false
            } else {
                continue;
            };
            return Some(SecretEvent {
                id,
                family: spec.family(),
                tute: spec.tute(),
                taken: 1,
                broke,
                origin: spec.origin(),
            });
        }
        None
    }
    /// Draw the secrets of the drawn view whose art is off its cooked place (a
    /// wall recoiling, a floor sagging); `apply` hid their cooked draws. Front
    /// draws go with the front pass so each stays in its own layer.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn draw_secrets(&self, view: &Region, camera: (i32, i32), front: bool) -> u32 {
        let mut n = 0;
        let Some(bank) = bank_region(view) else {
            return 0;
        };
        for index in 0..bank.object_count() {
            let Some(object) = bank.object(index) else {
                continue;
            };
            if object.kind() != KIND_BREAKABLE || object.flags() & 8 == 0 {
                continue;
            }
            let Some(spec) = crate::secret_breaks::Spec::after(bank, index) else {
                continue;
            };
            let id = object.state_id() as usize;
            if self.broken(id) || !self.secrets.displaced(id, &spec) {
                continue;
            }
            let recoil = self.secrets.recoil(id, &spec);
            let stage = self.secrets.taken(id);
            for (part, draw) in spec.moving() {
                if crate::render::draw_is_front(draw) != front {
                    continue;
                }
                n += match recoil {
                    Some(offset) => crate::render::draw_scenery_offset(draw, offset, camera),
                    None => spec.quad(stage, part).map_or(0, |quad| {
                        crate::render::draw_scenery_quad(draw, quad, camera)
                    }),
                };
            }
        }
        n
    }
    /// One pass over the region's bank objects: grass and breakable
    /// visibility, then every mask fade (own and remote). Runs every frame.
    #[inline(never)]
    pub fn apply(&self, region: &Region, bone_gate_id: usize) {
        crate::render::reset_visibility();
        let Some(bank) = bank_region(region) else {
            return;
        };
        let mut index = 0;
        let mut owner = (0usize, 0u16);
        let mut remote_hidden = 0u32;
        while let Some(object) = bank.object(index) {
            index += 1;
            match object.kind() {
                KIND_GRASS => {
                    let cut = self.cut(object.state_id() as usize);
                    // The uncut art last: a tuft that leaves nothing behind (host/soft_grass.py)
                    // names one draw twice.
                    crate::render::set_visible(object.extra(1) as usize, cut);
                    crate::render::set_visible(object.extra(0) as usize, !cut);
                }
                KIND_BREAKABLE => {
                    let id = object.state_id() as usize;
                    let broken = self.broken(id);
                    for draw in object.indices(0) {
                        crate::render::set_visible(draw as usize, !broken);
                    }
                    for draw in object.indices(1) {
                        crate::render::set_visible(draw as usize, broken);
                    }
                    owner = (id, object.flags() >> 6);
                    // A secret whose art is displaced draws it itself.
                    if !broken {
                        if let Some(spec) = crate::secret_breaks::Spec::after(bank, index - 1) {
                            if self.secrets.displaced(id, &spec) {
                                for (_, draw) in spec.moving() {
                                    crate::render::set_visible(draw, false);
                                }
                            }
                        }
                    }
                }
                KIND_REMOTE_ART => {
                    for entry in object.remote_art() {
                        let id = object.state_id() as usize + entry.state as usize;
                        let changed = if entry.grass {
                            self.cut(entry.state as usize)
                        } else {
                            self.broken(id)
                        };
                        // The Mound's OPEN waits 42 ticks, then plays four 12 Hz
                        // frames before removing both art and slab. Read the
                        // simulation countdown so skipped renders cannot retime it.
                        if !entry.grass && id == bone_gate_id && !changed {
                            let mut shown = 0;
                            for &(gate, remaining) in &self.pending_levers {
                                if gate as usize == id && (1..=20).contains(&remaining) {
                                    shown = 1 + (20 - remaining) as usize / 5;
                                }
                            }
                            for (index, draw) in entry.off.enumerate() {
                                crate::render::set_visible(draw as usize, index == shown);
                            }
                            continue;
                        }
                        for draw in entry.off {
                            crate::render::set_visible(draw as usize, !changed);
                            remote_hidden += u32::from(changed);
                        }
                        for draw in entry.on {
                            crate::render::set_visible(draw as usize, changed);
                        }
                    }
                }
                KIND_MASK_FADE => self.apply_mask(owner.0, owner.1, MaskFade { object }),
                KIND_REMOTE_MASK => self.apply_mask(
                    object.state_id() as usize,
                    object.extra(2) as u16,
                    MaskFade { object },
                ),
                _ => {}
            }
        }
        // SAFETY: single-threaded telemetry word, written only here.
        unsafe {
            HK_REMOTE_ART_HIDDEN = remote_hidden;
        }
    }
    fn apply_mask(&self, owner: usize, total_ticks: u16, fade: MaskFade) {
        let elapsed = total_ticks.saturating_sub(self.fade_left[local(owner)]);
        let ticks = fade.ticks();
        let gain = if !self.broken(owner) {
            128
        } else if ticks == 0 || elapsed >= ticks {
            0
        } else {
            ((ticks - elapsed) as u32 * 128 / ticks as u32) as u8
        };
        for draw in fade.draws() {
            // Gain scales the vertex colour, which leaves a black mask black
            // until it drops out at zero; a binary black mask fades through the
            // subtractive CLUT the reveal controllers use (Tutorial_01's
            // `Tut_msk_03` and `Secret Mask Top`, which the doors uncover).
            if crate::render::black_mask(draw as usize) {
                crate::render::set_opacity(draw as usize, gain);
            } else {
                crate::render::set_gain(draw as usize, gain);
            }
        }
    }

    /// Only the exact source colliders owned by a broken object disappear.
    pub fn set_geo_edges(&mut self, edges: &[u16]) {
        assert!(edges.len() <= self.geo_edges.len());
        if self.geo_edge_count == edges.len()
            && self.geo_edges[..edges.len()]
                .iter()
                .zip(edges)
                .all(|(a, b)| a == b)
        {
            return;
        }
        self.geo_edges[..edges.len()].copy_from_slice(edges);
        self.geo_edge_count = edges.len();
        self.invalidate_edges();
    }
    /// Refresh local cocoon collider bindings on every region activation.
    pub fn set_lifeblood_edges(&mut self, edges: &[u16]) {
        assert!(edges.len() <= self.lifeblood_edges.len());
        if self.lifeblood_edge_count == edges.len()
            && self.lifeblood_edges[..edges.len()]
                .iter()
                .zip(edges)
                .all(|(a, b)| a == b)
        {
            return;
        }
        self.lifeblood_edges[..edges.len()].copy_from_slice(edges);
        self.lifeblood_edge_count = edges.len();
        self.invalidate_edges();
    }
    /// Append bounded scripted exclusions after the Lifeblood refresh. The two
    /// controllers share this eight-entry scratch; no second terrain cache.
    #[inline(always)]
    pub fn append_script_edges(&mut self, edges: &[u16]) {
        for &edge in edges {
            if self.lifeblood_edges[..self.lifeblood_edge_count].contains(&edge) {
                continue;
            }
            assert!(self.lifeblood_edge_count < self.lifeblood_edges.len());
            self.lifeblood_edges[self.lifeblood_edge_count] = edge;
            self.lifeblood_edge_count += 1;
            self.invalidate_edges();
        }
    }
    /// Every index below `cache.len()` with the same exclusions as edge(),
    /// built in one pass over the short exclusion lists instead of scanning
    /// them once per edge.
    pub fn fill_edges(&self, region: &Region, room: &Room, cache: &mut [[i32; 4]]) {
        fill_edges(
            &self.geo_edges[..self.geo_edge_count],
            &self.lifeblood_edges[..self.lifeblood_edge_count],
            &self.broken,
            region,
            room,
            cache,
        );
    }
    /// The terrain of `room` for one physics query: the table, rebuilt first if
    /// an exclusion or the source changed since it was filled. The reader
    /// borrows the state, so exclusions cannot change while it lives.
    #[inline(always)]
    pub fn edge_reader<'a>(
        &'a mut self,
        region: &Region,
        room: &Room,
    ) -> impl Fn(usize) -> [i32; 4] + 'a {
        self.refresh_edges(region, room);
        terrain(&self.edge_cache[..self.edge_cache_count])
    }
    /// The Knight's terrain: `edge_reader`'s table with `extra` (the lifts' moving boxes) after the room's edges, and
    /// the count to sweep. The same reader type, so his solver is still one copy.
    #[inline(always)]
    pub fn knight_reader<'a>(
        &'a mut self,
        region: &Region,
        room: &Room,
        extra: &[[i32; 4]],
    ) -> (usize, impl Fn(usize) -> [i32; 4] + 'a) {
        self.refresh_edges(region, room);
        let count = self.edge_cache_count;
        let total = count + extra.len();
        self.edge_cache[count..total].copy_from_slice(extra);
        (total, terrain(&self.edge_cache[..total]))
    }
    // The cached read must stay in the caller: returning this four-word value
    // through an outlined MIPS call costs more than decoding the original edge.
    #[inline(always)]
    pub fn edge(&self, region: &Region, room: &Room, index: usize) -> [i32; 4] {
        if index < self.edge_cache_count && self.edge_cache_matches(region, room) {
            return self.edge_cache[index];
        }
        self.edge_uncached(region, room, index)
    }
    /// Materialize a resident actor's terrain once per physics tick. The edge
    /// order and zero sentinels match edge_in_view(), but short exclusion lists
    /// are traversed once rather than once per solver edge query.
    pub fn fill_edges_in_view(
        &self,
        active: &Region,
        active_room: &Room,
        target: &Region,
        target_room: &Room,
        cache: &mut [[i32; 4]],
    ) {
        assert!(cache.len() <= target_room.counts[5]);
        if active.global_id == target.global_id {
            // The table stops at EDGE_CACHE, so a longer request refills rather
            // than reading past what was cached for this room.
            if self.edge_cache_matches(active, active_room) && cache.len() <= self.edge_cache_count
            {
                cache.copy_from_slice(&self.edge_cache[..cache.len()]);
            } else {
                self.fill_edges(active, active_room, cache);
            }
            return;
        }
        target_room.edges_into(cache);
        for b in region_breakables(target).filter(|b| self.broken(b.id())) {
            for i in b.edges() {
                if let Some(edge) = cache.get_mut(i as usize) {
                    *edge = [0; 4];
                }
            }
        }
        if active.scene == target.scene {
            for &i in self.geo_edges[..self.geo_edge_count]
                .iter()
                .chain(&self.lifeblood_edges[..self.lifeblood_edge_count])
            {
                if (i as usize) >= active_room.counts[5] {
                    continue;
                }
                let excluded = active_room.edge(i as usize);
                let reverse = [excluded[2], excluded[3], excluded[0], excluded[1]];
                for edge in cache.iter_mut() {
                    if hk_sim::same_edge(edge, &excluded) || hk_sim::same_edge(edge, &reverse) {
                        *edge = [0; 4];
                    }
                }
            }
        }
    }
    /// Read another resident collision view without applying this view's local
    /// exclusion indices to unrelated edges. Breakables have stable scene IDs;
    /// transient Geo/cocoon/script exclusions are remapped by source segment.
    pub fn edge_in_view(
        &self,
        active: &Region,
        active_room: &Room,
        target: &Region,
        target_room: &Room,
        index: usize,
    ) -> [i32; 4] {
        if active.global_id == target.global_id {
            return self.edge(active, active_room, index);
        }
        let edge = target_room.edge(index);
        if broken_edge(&self.broken, target, index) {
            return [0; 4];
        }
        if active.scene == target.scene {
            for &i in self.geo_edges[..self.geo_edge_count]
                .iter()
                .chain(&self.lifeblood_edges[..self.lifeblood_edge_count])
            {
                if (i as usize) >= active_room.counts[5] {
                    continue;
                }
                let excluded = active_room.edge(i as usize);
                if hk_sim::same_edge(&edge, &excluded)
                    || hk_sim::same_edge(
                        &edge,
                        &[excluded[2], excluded[3], excluded[0], excluded[1]],
                    )
                {
                    return [0; 4];
                }
            }
        }
        edge
    }
    #[inline(never)]
    fn edge_uncached(&self, region: &Region, room: &Room, index: usize) -> [i32; 4] {
        if hk_sim::ascii::has(&self.geo_edges[..self.geo_edge_count], index as u16) {
            return [0; 4];
        }
        if hk_sim::ascii::has(&self.lifeblood_edges[..self.lifeblood_edge_count], index as u16) {
            return [0; 4];
        }
        if broken_edge(&self.broken, region, index) {
            return [0; 4];
        }
        room.edge(index)
    }
    /// List the region's hazards, then its checkpoints, once per region and
    /// world admission. The bank is immutable between admissions.
    #[inline(never)]
    // Compiled for size: once a region.
    #[cfg_attr(not(test), optimize(size))]
    fn bind_triggers(&mut self, region: meta::Region) {
        let id = region.global_id();
        let t = &mut self.triggers;
        if t.region == id && t.generation == self.world_generation {
            return;
        }
        t.region = id;
        t.generation = self.world_generation;
        t.count = 0;
        t.overflow = false;
        for kind in [META_HAZARD, META_CHECKPOINT] {
            for local in 0..region.object_count() {
                let Some(object) = region.object(local) else {
                    continue;
                };
                if object.kind() == kind {
                    if t.count as usize == TRIGGER_SLOTS || local > u8::MAX as usize {
                        t.overflow = true;
                        return;
                    }
                    t.object[t.count as usize] = local as u8;
                    t.bounds[t.count as usize] = object.bounds();
                    t.count += 1;
                }
            }
            if kind == META_HAZARD {
                t.hazards = t.count;
            }
        }
    }
    /// `bank_trigger` through the bound table: the first object of `kind` in
    /// cooked order whose bounds and polygons reach the body.
    /// `skip` passes over objects by source id (a hazard whose damage another
    /// module runs, props::World::owns_hazard).
    fn trigger<'a>(
        &mut self,
        region: meta::Region<'a>,
        kind: u16,
        body: [i32; 4],
        skip: &dyn Fn(u32) -> bool,
    ) -> Option<meta::Object<'a>> {
        self.bind_triggers(region);
        let t = &self.triggers;
        if t.overflow {
            return bank_trigger(region, kind, body, skip);
        }
        let (first, end) = if kind == META_HAZARD {
            (0, t.hazards)
        } else {
            (t.hazards, t.count)
        };
        for slot in first as usize..end as usize {
            if !overlap(body, t.bounds[slot]) {
                continue;
            }
            if let Some(object) = region.object(t.object[slot] as usize) {
                if !skip(object.source_id())
                    && object
                        .polygons()
                        .flatten()
                        .any(|p| bank_polygon_hits(p, body))
                {
                    return Some(object);
                }
            }
        }
        None
    }
    /// The first of the scene's gates that takes the Knight this tick (see
    /// `gate_takes`), from a list decoded once per scene and world
    /// admission. `gates` lists nothing while another scene's bank is
    /// admitted, so nothing is kept then.
    #[inline(never)]
    pub fn gate(
        &mut self,
        scene: usize,
        player: &Player,
        body: [i32; 4],
        up: bool,
        recoiling: bool,
        scene_ticks: u32,
    ) -> Option<Gate> {
        if !admitted_bank().is_some_and(|bank| bank.scene_id() as usize == scene) {
            return None;
        }
        if self.gates.scene != scene + 1 || self.gates.generation != self.world_generation {
            self.bind_gates(scene);
        }
        let g = &self.gates;
        if g.overflow {
            return gate(scene, player, body, up, recoiling, scene_ticks);
        }
        g.list[..g.count as usize]
            .iter()
            .find(|g| gate_takes(g, scene, player, body, up, recoiling, scene_ticks))
            .copied()
    }
    #[inline(never)]
    fn bind_gates(&mut self, scene: usize) {
        let g = &mut self.gates;
        g.scene = scene + 1;
        g.generation = self.world_generation;
        g.count = 0;
        g.overflow = false;
        // `gates(scene)`, walked by index: the caller checked the bank is this scene's.
        let Some(region) = admitted_bank().and_then(|bank| bank.region(0)) else {
            return;
        };
        for local in 0..region.object_count() {
            let Some(o) = region.object(local) else {
                continue;
            };
            if o.kind() != KIND_GATE {
                continue;
            }
            if g.count as usize == GATE_SLOTS {
                g.overflow = true;
                return;
            }
            g.list[g.count as usize] = gate_of(&o, scene);
            g.count += 1;
        }
    }
    /// The gate the Knight is most likely to take next, as (list index, gate):
    /// the nearest trigger box, holding back gates behind him (against his
    /// facing) by BEHIND so a fresh entry does not pick the gate it came in
    /// through. `keep` is the previous answer, kept unless another gate is
    /// clearly nearer, so a Knight between two gates does not flip the
    /// prefetch back and forth. None when the scene lists no gates.
    /// `entry` is the gate the Knight came in by, excluded until he has been
    /// `release` units away from it: standing in it just after the entry says
    /// nothing about going back. `Some(usize::MAX)` asks this call to find it.
    pub fn predict_gate(
        &mut self,
        scene: usize,
        player: &Player,
        keep: Option<usize>,
        entry: &mut Option<usize>,
        release: i32,
    ) -> Option<(usize, Gate, i32)> {
        const BEHIND: i32 = 24; // units
        const HOLD: i32 = 8;
        if !admitted_bank().is_some_and(|bank| bank.scene_id() as usize == scene) {
            return None;
        }
        if self.gates.scene != scene + 1 || self.gates.generation != self.world_generation {
            self.bind_gates(scene);
        }
        let g = &self.gates;
        let score = |gate: &Gate| {
            let b = gate.bounds;
            let dx = (b[0] - player.x).max(player.x - b[2]).max(0) >> 16;
            let dy = (b[1] - player.y).max(player.y - b[3]).max(0) >> 16;
            let centre = (b[0] >> 1) + (b[2] >> 1);
            dx + dy
                + if dx > 0 && (centre - player.x).signum() == -player.facing.signum() {
                    BEHIND
                } else {
                    0
                }
        };
        let list = &g.list[..g.count as usize];
        let distance = |gate: &Gate| {
            let b = gate.bounds;
            ((b[0] - player.x).max(player.x - b[2]).max(0) >> 16)
                + ((b[1] - player.y).max(player.y - b[3]).max(0) >> 16)
        };
        if *entry == Some(usize::MAX) {
            *entry = list
                .iter()
                .enumerate()
                .min_by_key(|(_, gate)| distance(gate))
                .map(|(i, _)| i);
        }
        if let Some(e) = *entry {
            if e >= list.len() || distance(&list[e]) > release {
                *entry = None;
            }
        }
        // The gate the Knight came in by says nothing about where he goes while he
        // walks away from it, but a Knight who turns back toward it inside the release
        // distance is going through it again: that does not wait for him to get away
        // and come back (a quick return left the drive idle until he was through).
        let behind = |gate: &Gate| {
            let b = gate.bounds;
            let dx = (b[0] - player.x).max(player.x - b[2]).max(0) >> 16;
            let centre = (b[0] >> 1) + (b[2] >> 1);
            dx > 0 && (centre - player.x).signum() == -player.facing.signum()
        };
        // HK_OLD_PREDICT keeps the earlier rule (the entry gate is excluded until released).
        let skip = (*entry).filter(|&e| option_env!("HK_OLD_PREDICT").is_some() || behind(&list[e]));
        let (best, gate) = list
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != skip)
            .min_by_key(|(_, gate)| score(gate))?;
        let keep = keep.filter(|&k| Some(k) != skip);
        match keep {
            Some(k) if k < list.len() && score(&list[k]) <= score(gate) + HOLD => {
                Some((k, list[k], score(&list[k])))
            }
            _ => Some((best, *gate, score(gate))),
        }
    }
    /// Exact authored static DamageHero polygons against the Knight body box,
    /// read from the admitted scene bank. Direction points away from the source
    /// object's transform, for normal recoil.
    /// `skip` names hazards, by source id, whose damage is run elsewhere.
    pub fn hazard_contact(
        &mut self,
        region: meta::Region,
        player: &Player,
        params: Params,
        skip: impl Fn(u32) -> bool,
    ) -> Option<(u16, u8, i32)> {
        hazard_of(
            self.trigger(region, META_HAZARD, body_box(player, params), &skip)?,
            player,
        )
    }
    /// What the hazard the nail's world box `nail` reaches answers it with, its third word (tools/world_metadata.py):
    /// 1 a TinkEffect (spikes, worms), 2 a thorn's `Slash Reaction`, 0 nothing. The first hazard the box reaches, through
    /// the table `hazard_contact` reads. `skip` names hazards, by source id, whose TinkEffect is
    /// answered elsewhere (a Goam's, which answers only while its collider is on: props.rs).
    pub fn hazard_answer(
        &mut self,
        region: meta::Region,
        nail: [i32; 4],
        skip: impl Fn(u32) -> bool,
    ) -> i32 {
        self.trigger(region, META_HAZARD, nail, &skip)
            .map_or(0, |hazard| hazard.extra(2))
    }
    /// Authored hazard checkpoint trigger, distinct from a bench or death save:
    /// spawn point and facing from the admitted scene bank.
    pub fn checkpoint(
        &mut self,
        region: meta::Region,
        player: &Player,
        params: Params,
    ) -> Option<([i32; 2], i32)> {
        Some(checkpoint_of(self.trigger(
            region,
            META_CHECKPOINT,
            body_box(player, params),
            &|_| false,
        )?))
    }
}
/// `Switch Control`'s `Player Data?`: a switch with `SetPlayerData` on sets its bool as the hit lands, before `Hit`
/// waits (host/world.py `SWITCH_FIELDS`: Room_Town_Stag_Station's Gate Switch and openedTownBuilding).
#[cfg(not(test))]
fn switch_sets_field(id: usize) {
    for &(state, name) in SWITCH_FIELDS {
        if state as usize == id {
            crate::player_data::store().put(crate::player_data::find(name), true);
            unsafe {
                HK_SWITCH_FIELDS_SET = HK_SWITCH_FIELDS_SET.wrapping_add(1);
            }
        }
    }
}
/// PlayerData bools switches have set (`switch_sets_field`), for routes.
#[cfg(not(test))]
#[no_mangle]
pub static mut HK_SWITCH_FIELDS_SET: u32 = 0;
#[cfg(test)]
fn switch_sets_field(_: usize) {}
fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}
include!("world_polygons.rs");
/// Kind tags of the HKWMTA01 object records this module consumes.
pub const META_HAZARD: u16 = 3;
pub const META_CHECKPOINT: u16 = 4;
/// Copy one bank polygon into a bounded stack buffer for the shared polygon
/// test. Admission already bounded every polygon to 3..16 points.
fn bank_polygon_hits(polygon: hk_format::world_meta::Polygon, body: [i32; 4]) -> bool {
    let mut points = [[0i32; 2]; 16];
    let mut count = 0;
    for point in polygon.points().take(16) {
        let Ok(point) = point else { return false };
        points[count] = point;
        count += 1;
    }
    hk_sim::polygon_hits_box(&points[..count], body)
}
/// The whole-region scan: `State::trigger`'s answer for a region too big for
/// its table, kept out of line so the table path stays small.
#[inline(never)]
fn bank_trigger<'a>(
    region: hk_format::world_meta::Region<'a>,
    kind: u16,
    body: [i32; 4],
    skip: &dyn Fn(u32) -> bool,
) -> Option<hk_format::world_meta::Object<'a>> {
    region.objects().flatten().find(|object| {
        object.kind() == kind
            && !skip(object.source_id())
            && overlap(body, object.bounds())
            && object
                .polygons()
                .flatten()
                .any(|p| bank_polygon_hits(p, body))
    })
}
pub fn body_box(player: &Player, params: Params) -> [i32; 4] {
    [
        player.x - params.half_width,
        player.y + params.bottom,
        player.x + params.half_width,
        player.y + params.top,
    ]
}
/// The damage, the hazard type that respawns the Knight (2 spikes, 3 acid; 0 an ordinary blow) and the side he is on.
fn hazard_of(hazard: meta::Object, player: &Player) -> Option<(u16, u8, i32)> {
    let word = hazard.extra(1);
    let damage = (word & 0xFFFF) as u16;
    if damage == 0 {
        return None;
    }
    let direction = if player.x < hazard.extra(0) { -1 } else { 1 };
    Some((damage, (word >> 16) as u8, direction))
}
fn checkpoint_of(checkpoint: meta::Object) -> ([i32; 2], i32) {
    (
        [checkpoint.extra(0), checkpoint.extra(1)],
        checkpoint.extra(2),
    )
}
/// `State::hazard_contact` without the table: the whole-region scan the
/// tests hold the cached answer to.
#[cfg(test)]
pub fn hazard_contact(
    region: meta::Region,
    player: &Player,
    params: Params,
) -> Option<(u16, u8, i32)> {
    hazard_of(
        bank_trigger(region, META_HAZARD, body_box(player, params), &|_| false)?,
        player,
    )
}
/// `State::checkpoint` without the table, for the tests.
#[cfg(test)]
pub fn checkpoint(
    region: meta::Region,
    player: &Player,
    params: Params,
) -> Option<([i32; 2], i32)> {
    Some(checkpoint_of(bank_trigger(
        region,
        META_CHECKPOINT,
        body_box(player, params),
        &|_| false,
    )?))
}

pub fn contains(bounds: [i32; 4], x: i32, y: i32) -> bool {
    x >= bounds[0] && x <= bounds[2] && y >= bounds[1] && y <= bounds[3]
}
/// Two world boxes touching, which is what a source trigger asks of the hero
/// body rather than of the single point `contains` takes.
pub fn intersects(bounds: [i32; 4], body: [i32; 4]) -> bool {
    bounds[0] <= body[2] && bounds[2] >= body[0] && bounds[1] <= body[3] && bounds[3] >= body[1]
}
/// Predict only the current vertical leg. The same swept terrain solver used
/// by gameplay stops the look-ahead at floors, ceilings and the jump apex.
/// No horizontal movement is assumed; the caller retains its cheap fallback.
pub(crate) fn vertical_exit(
    bounds: [i32; 4],
    player: &Player,
    params: Params,
    edge_count: usize,
    edge: impl Fn(usize) -> [i32; 4],
) -> Option<i32> {
    let direction = player.vy.signum();
    if direction == 0 {
        return None;
    }
    let mut predicted = *player;
    let jump = predicted.was_jump;
    for _ in 0..30 {
        predicted.step(params, 0, jump, edge_count, &edge);
        if direction > 0 && predicted.y > bounds[3] {
            return Some(bounds[3] + ONE / 16);
        }
        if direction < 0 && predicted.y < bounds[1] {
            return Some(bounds[1] - ONE / 16);
        }
        if predicted.grounded || predicted.vy.signum() != direction {
            break;
        }
    }
    None
}
/// Next region the Knight is about to enter, from the admitted bank's
/// neighbour lists (global chunk ids). Neighbours in another scene's bank
/// are not resident and are left to the scene gates.
pub fn upcoming(
    index: usize,
    player: &Player,
    room: &Room,
    state: &State,
    params: Params,
) -> Option<usize> {
    let region = resident(index)?;
    let bounds = region.bounds;
    let bank = bank_region(&region)?;
    let neighbour = |x, y| {
        bank.neighbours().flatten().find_map(|n| {
            let found = admitted_bank()?.region_by_global_id(n)?;
            contains(found.bounds(), x, y).then_some(n as usize - 1)
        })
    };
    let vertical_candidate = (player.vy > ONE && bounds[3] - player.y < 6 * ONE)
        || (player.vy < -ONE && player.y - bounds[1] < 4 * ONE);
    if vertical_candidate {
        if let Some(y) = vertical_exit(bounds, player, params, room.counts[5], |i| {
            state.edge(&region, room, i)
        }) {
            if let Some(next) = neighbour(player.x, y) {
                return Some(next);
            }
        }
    }
    let x = if player.facing > 0 {
        bounds[2] + ONE / 16
    } else {
        bounds[0] - ONE / 16
    };
    neighbour(x, player.y)
}

/// TransitionPoint.TryDoTransition: the Knight's origin inside the trigger,
/// never while recoiling (the source zeroes the velocity and pushes the body
/// back out of the trigger instead), a side gate only while facing into it,
/// and a delayed collider only once `scene_ticks` has passed its delay.
/// `Gate::side` for a TransitionPoint that carries a `Door Control` FSM.
pub const DOOR: u8 = 5;
/// The well has Door Control on departure but enters a bottom gate in Town.
pub const ASCEND: u8 = 6;
/// Door Control waits for the end of entry, then pauses 0.2s before the
/// 3.5s or 10s delay. A title card can mark the area visited mid-wait.
pub fn ascent_delay(visited: bool) -> u16 {
    12 + if visited { 210 } else { 600 }
}
/// The scene's reveal-mask controllers, in binding order, from the first
/// region of the admitted bank. Empty while another scene's bank is admitted.
pub fn reveal_masks(scene: usize) -> impl Iterator<Item = crate::reveal_masks::RevealMask> {
    reveal_objects(scene).map(|o| crate::reveal_masks::RevealMask {
        source_id: o.source_id(),
        bounds: o.bounds(),
        fade_ticks: o.extra(0) as u16,
        initial_opacity: if o.flags() & 2 != 0 { 128 } else { 0 },
        one_way: o.flags() & 1 != 0,
        flags: o.flags(),
        driver: o.extra(1),
        slot: if o.flags() & 32 != 0 { o.extra(2) } else { -1 },
    })
}
/// The authored Idle opacity of one controller, for the frames that render
/// before a scene is bound. Zero when the bank does not cover it.
pub fn reveal_initial_opacity(scene: usize, controller: usize) -> u8 {
    reveal_objects(scene)
        .find(|o| o.state_id() as usize == controller)
        .map_or(0, |o| if o.flags() & 2 != 0 { 128 } else { 0 })
}
/// The exact trigger test the reveal tick falls through to once its own AABB
/// has admitted the hero box. Each polygon is copied into a bounded local
/// because the bank hands out points rather than a slice; admission already
/// held every reveal polygon to three through sixteen of them. An owner with
/// several trigger boxes answers any of them, as Trigger2dEvent does.
pub fn reveal_trigger_reaches(scene: usize, controller: usize, body: [i32; 4]) -> bool {
    let Some(object) = reveal_objects(scene).find(|o| o.state_id() as usize == controller) else {
        return false;
    };
    object.polygons().flatten().any(|trigger| {
        let mut points = [[0i32; 2]; 16];
        let mut count = 0;
        for point in trigger.points().flatten() {
            if count == points.len() {
                return false;
            }
            points[count] = point;
            count += 1;
        }
        count >= 3 && hk_sim::polygon_hits_box(&points[..count], body)
    })
}
fn reveal_objects(scene: usize) -> impl Iterator<Item = meta::Object<'static>> {
    admitted_bank()
        .filter(move |bank| bank.scene_id() as usize == scene)
        .into_iter()
        .flat_map(|bank| {
            bank.region(0).into_iter().flat_map(|region| {
                region
                    .objects()
                    .flatten()
                    .filter(|o| o.kind() == KIND_REVEAL_MASK)
            })
        })
}
/// The Geo an enemy of this scene drops, by its source id. The fling profile
/// is not carried: `mega` selects one of the guest's own `geo::FLING` pair,
/// which is the whole reason this costs one bank object instead of six more
/// constant Q16 words per enemy.
#[derive(Clone, Copy)]
pub struct GeoEnemy {
    pub source_id: u32,
    pub drops: [u16; 3],
    pub offset: [i32; 2],
    pub mega: bool,
}
/// The payout the admitted bank records for one enemy, or None when this scene
/// has no Geo for that source. Reads the first region, where the cooker puts
/// every scene-level object.
pub fn geo_enemy(scene: usize, source: u32) -> Option<GeoEnemy> {
    let bank = admitted_bank().filter(|bank| bank.scene_id() as usize == scene)?;
    let object = bank
        .region(0)?
        .objects()
        .flatten()
        .find(|o| o.kind() == KIND_GEO_ENEMY && o.source_id() == source)?;
    let drops = object.state_id();
    Some(GeoEnemy {
        source_id: source,
        drops: [drops as u16, (drops >> 16) as u16, object.extra(2) as u16],
        offset: [object.extra(0), object.extra(1)],
        mega: object.flags() & 1 != 0,
    })
}
/// The Geo rocks of `scene`, as the first region of its admitted bank holds them (`KIND_GEO_ROCK`). Empty while another
/// scene's bank is the admitted one, which is the swing's answer for a scene it is not in.
pub fn geo_rocks(scene: usize) -> impl Iterator<Item = meta::Object<'static>> {
    admitted_bank()
        .filter(move |bank| bank.scene_id() as usize == scene)
        .into_iter()
        .flat_map(|bank| {
            bank.region(0)
                .into_iter()
                .flat_map(|region| region.objects().flatten().filter(|o| o.kind() == KIND_GEO_ROCK))
        })
}
/// The Geo objects (`KIND_GEO_ART`, `KIND_GEO_VIEW`) of catalogue region `region_id`, or nothing while its scene's bank is
/// not the admitted one.
pub fn geo_view_objects(region_id: usize) -> impl Iterator<Item = meta::Object<'static>> {
    let scene = scene_of(region_id);
    admitted_bank()
        .filter(move |bank| bank.scene_id() as usize == scene)
        .and_then(|bank| bank.region_by_global_id(region_id as u32 + 1))
        .into_iter()
        .flat_map(|region| {
            region
                .objects()
                .flatten()
                .filter(|o| o.kind() == KIND_GEO_ART || o.kind() == KIND_GEO_VIEW)
        })
}
/// The three corners (top left, top right, bottom left) a `KIND_GEO_ART` object's polygon holds.
pub fn geo_art_corners(object: &meta::Object) -> Option<[[i32; 2]; 3]> {
    let polygon = object.polygons().next()?.ok()?;
    let mut corners = [[0; 2]; 3];
    let mut count = 0;
    for point in polygon.points() {
        let point = point.ok()?;
        if count < 3 {
            corners[count] = point;
        }
        count += 1;
    }
    (count == 3).then_some(corners)
}
/// Every admitted gate of a scene, read from the first region of that scene's
/// metadata bank. Empty while another scene's bank is the admitted one, which
/// is the same answer the linked table gave for a scene it did not cover.
pub fn gates(scene: usize) -> impl Iterator<Item = Gate> {
    admitted_bank()
        .filter(move |bank| bank.scene_id() as usize == scene)
        .into_iter()
        .flat_map(move |bank| {
            bank.region(0).into_iter().flat_map(move |region| {
                region
                    .objects()
                    .flatten()
                    .filter(|o| o.kind() == KIND_GATE)
                    .map(move |o| gate_of(&o, scene))
            })
        })
}
/// One `KIND_GATE` object of `scene`'s bank as a `Gate`.
fn gate_of(o: &meta::Object, scene: usize) -> Gate {
    let destination = o.state_id();
    Gate {
        scene,
        target_scene: (destination >> 16 & 0xFF) as usize,
        target_region: (destination & 0xFFFF) as usize,
        bounds: o.bounds(),
        spawn: [o.extra(0), o.extra(1)],
        entry_word: o.extra(2),
        side: (destination >> 24 & 0x7) as u8,
        enters_door: destination >> 27 & 1 != 0,
        delay_ticks: o.flags(),
        need: (destination >> 28) as u8,
    }
}
/// The scan `State::gate` answers from its list, and its fallback for a
/// scene with more gates than the list holds.
#[inline(never)]
pub fn gate(
    scene: usize,
    player: &Player,
    body: [i32; 4],
    up: bool,
    recoiling: bool,
    scene_ticks: u32,
) -> Option<Gate> {
    gates(scene).find(|g| gate_takes(g, scene, player, body, up, recoiling, scene_ticks))
}
/// `TransitionPoint.TryDoTransition` for one gate (see `DOOR` above).
fn gate_takes(
    g: &Gate,
    scene: usize,
    player: &Player,
    body: [i32; 4],
    up: bool,
    recoiling: bool,
    scene_ticks: u32,
) -> bool {
    g.scene == scene
        && !recoiling
        && scene_ticks >= g.delay_ticks as u32
        && need_met(g.need)
        && match g.side {
            // `Door Control` is never walked through: `In Range` is the
            // door's own trigger against the hero body and `Change Scene`
            // waits on `ListenForUp`. Both matter here, because a door
            // collider is a strip of floor about a quarter of a unit tall,
            // so the player point a side gate is tested with sits well
            // above it and would never enter. Town's door_sly and
            // Crossroads_06's door1 are the two in the catalogue.
            DOOR | ASCEND => up && intersects(g.bounds, body),
            1 => contains(g.bounds, player.x, player.y) && player.facing < 0,
            2 => contains(g.bounds, player.x, player.y) && player.facing > 0,
            _ => contains(g.bounds, player.x, player.y),
        }
}
/// `broken_edge`'s index walk against the `Breakables` iteration it replaced,
/// on every cooked disc bank, with every breakable broken, none, and a
/// scattering in between.
#[cfg(test)]
mod broken_edge_tests {
    use super::*;
    #[test]
    fn index_walk_matches_breakable_iteration() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.hkpsx/world-metadata-packed");
        let mut banks: std::vec::Vec<_> = std::fs::read_dir(&dir)
            .expect("cooked disc banks")
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "hkwm"))
            .collect();
        banks.sort();
        let (mut probes, mut owned) = (0u32, 0u32);
        for path in &banks {
            let bytes: &'static [u8] =
                std::boxed::Box::leak(std::fs::read(path).unwrap().into_boxed_slice());
            TEST_BANK.with(|bank| bank.set(bytes));
            let meta = hk_format::WorldMeta::parse(bytes).unwrap();
            for bank_region in meta.regions() {
                let Some(region) = resident(bank_region.global_id() as usize - 1) else {
                    continue;
                };
                // Remote breakable bindings hold edges too (KIND_REMOTE_ART).
                let remote_edges = |index: usize, broken: &[u32]| {
                    bank_region
                        .objects()
                        .flatten()
                        .filter(|o| o.kind() == KIND_REMOTE_ART)
                        .any(|o| {
                            o.remote_art().any(|entry| {
                                let id = o.state_id() as usize + entry.state as usize;
                                !entry.grass
                                    && remote_edges_blank(
                                        o.flags(),
                                        broken[id / 32] & (1 << (id % 32)) != 0,
                                    )
                                    && entry.edges.into_iter().any(|e| e as usize == index)
                            })
                        })
                };
                let top = breakables(bank_region)
                    .flat_map(|b| b.edges())
                    .chain(
                        bank_region
                            .objects()
                            .flatten()
                            .filter(|o| o.kind() == KIND_REMOTE_ART)
                            .flat_map(|o| o.remote_art().flat_map(|entry| entry.edges)),
                    )
                    .max()
                    .map_or(4, |e| e as usize + 2);
                for pattern in 0..3u32 {
                    let broken: std::vec::Vec<u32> = (0..SCENES * BREAKABLES_PER_SCENE / 32)
                        .map(|i| match pattern {
                            0 => 0,
                            1 => u32::MAX,
                            _ => (i as u32).wrapping_mul(0x9e37_79b9),
                        })
                        .collect();
                    for index in 0..top {
                        let want = region_breakables(&region).any(|b| {
                            let id = b.id();
                            broken[id / 32] & (1 << (id % 32)) != 0
                                && b.edges().any(|e| e as usize == index)
                        }) || remote_edges(index, &broken);
                        assert_eq!(
                            broken_edge(&broken, &region, index),
                            want,
                            "{} region {} edge {index}",
                            path.display(),
                            region.global_id
                        );
                        probes += 1;
                        owned += u32::from(want);
                    }
                }
            }
        }
        assert!(owned > 0, "{probes} probes");
    }
}
