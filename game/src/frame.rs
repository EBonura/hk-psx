//! The frame loop's stages, and the state they carry between them.
//!
//! These left `main` because one function's generated code has to fit inside
//! what a MIPS PC16 branch reaches. Past that the integrated assembler refuses
//! with "out of range PC16 fixup", which names no file, no function and no
//! line, and it only refuses when a branch pair happens to span too far: `main`
//! was over the limit and linking by luck, so every feature touching the frame
//! loop was another roll of the same die. `#[inline(never)]` on the four stage
//! functions below is what keeps them out of `main`, and it is the only place
//! in this port where that attribute has a reason of its own.
use super::*;

/// What the frame loop carries from one tick to the next.
///
/// The stages touch upwards of thirty of these between them, so a struct is
/// what lets them be functions at all: passing the locals would have replaced
/// one unreadable function with several unreadable signatures. Grouped by what
/// owns the value, not by type.
pub struct Game {
    // The Knight and the moves that take his body.
    pub player: Player,
    pub vitals: hk_sim::Vitals,
    pub nail: Nail,
    pub nail_response: hk_sim::NailResponse,
    /// The swing's `CheckForTerrainThunk` checks.
    pub thunk: hk_sim::terrain_thunk::TerrainThunk,
    pub focus: hk_sim::Focus,
    pub dream: hk_sim::DreamNail,
    pub cast: hk_sim::Cast,
    // The world he stands in. `geo` and `life` are the two arenas that outlive
    // a scene load, so they stay the statics they were and are held by
    // reference; every other world is owned here.
    pub state: world::State,
    pub reveals: reveal_masks::State,
    pub enemies: enemies::EnemyWorld,
    pub pusher: enemies::Pusher,
    pub door: great_door::World,
    pub shade: shade::World,
    pub bench: bench::State,
    pub camera: camera::Camera,
    /// The look clip the Knight plays while he stands (look_pose.rs).
    pub look: crate::look_pose::LookPose,
    pub geo: &'static mut geo::World,
    pub life: &'static mut lifeblood::World,
    pub props: &'static mut props::World,
    pub pickups: &'static mut pickups::World,
    // Screens and the input edges they read.
    pub settings: menu::Settings,
    pub pause_menu: pause::State,
    pub shop_screen: shop::Screen,
    pub paused: bool,
    pub start_held: bool,
    pub inventory_held: bool,
    pub prev_pad: ButtonState,
    // The seated save prompt and what follows it: the notice while the card is
    // written, the result, and a failure the player has to see (save_ui.rs).
    pub save_ui: save_ui::Ui,
    // A rest made while a title card was up: the card takes its quick fade-out first and the
    // seated prompt opens when it has gone, so the two are never drawn together.
    pub save_after_card: bool,
    // Pending Save Game record, written at the frame boundary once the player
    // accepts the bench prompt. Nothing else ever writes the card.
    pub save_requested: Option<save::Save>,
    /// Quit to Menu chose to leave: the record above is the quit's, and once it is written the
    /// program starts again at the title (`main.rs`, `quit::to_title`).
    pub quitting: bool,
    // Bench respawn marker: scene, seat, facing, catalogue slot. None means the
    // new-game spawn.
    pub respawn: Option<(usize, [i32; 2], i32, usize)>,
    // The hazard respawn marker, which a checkpoint volume moves.
    pub safe: (i32, i32, usize),
    pub safe_facing: i32,
    /// The Knight came in through a top gate and is still falling: `safe` moves to where he lands.
    /// The original sets the entry gate's `respawnMarker` (HeroController.FinishedEnteringScene)
    /// and respawns on `FindGroundPoint` under it; a top gate's marker stands under the gate, so
    /// its ground point is the floor the drop lands on, not the entry point in mid-air.
    pub safe_on_landing: bool,
    pub attacks: u32,
    // Ticks since the current scene started (source Delay Collider gates).
    pub scene_ticks: u32,
    pub gate_cooldown: u16,
    pub ascent_wait: u16,
    pub region_id: usize,
    /// The view being drawn: the scene view whose cooked camera range holds
    /// the camera (disc::Cache::camera_view), usually `region_id`'s own.
    pub view: usize,
    /// A gate taken and fading out (source CameraFade FadingOut) before the
    /// scene is left; see `EXIT_FADE_TICKS`.
    pub exit: Option<Exit>,
    /// The spell orb's `Check Fall` has reached black: move the Knight to where
    /// he wakes, on the next simulation tick (shaman.rs).
    pub wake: bool,
    /// Ticks since a death's wait ended or since a hazard took the Knight, before the respawn: see `DEATH_HOLD_TICKS`.
    pub death_hold: u16,
}
/// `GameManager.PlayerDead`: after `DEATH_WAIT` (the vitals' 171 ticks, which start when the killing hit's
/// hit stop ends) the camera fades out and `ReadyForRespawn` follows 0.8 s later.
pub const DEATH_HOLD_TICKS: u16 = 48;
/// The camera's `RESPAWN FADE` out (its `CameraFade` state `RespawnFadingOut` waits 0.75 s, measured on the
/// original with hkref: 38 physics steps), so the screen is black for only the last 3 of the 48 ticks.
pub const DEATH_FADE_TICKS: u16 = 45;
/// Total health (masks and Lifeblood) at or below which a hit can kill, so the Death clip is carried:
/// the most any one hit takes is two masks, doubled by Fragile and Unbreakable overcharming.
const LOW_HEALTH: u32 = 4;
/// Frames the Death clip was due and its pack had not arrived, for the route pins (none expected).
#[no_mangle]
pub static mut HK_STREAM_ART_LATE: u32 = 0;
/// Ticks spent in that fade and hold across the run, for the route pins.
#[no_mangle]
pub static mut HK_DEATH_HOLD_TICKS: u32 = 0;
/// Source `CameraFade` FSM, state FadingOut: CameraFadeOut over 0.33 s.
/// The camera holds and a side-gate Knight keeps running out while it fades.
pub const EXIT_FADE_TICKS: u16 = 20;
/// The first ticks of that fade are ordinary frames (the Knight runs on); the
/// rest runs on the last of them while the next scene loads (exit_fade).
pub const EXIT_LIVE_TICKS: u16 = match option_env!("HK_EXIT_LIVE_TICKS") {
    Some(s) => {
        let b = s.as_bytes();
        let mut i = 0;
        let mut v = 0u16;
        while i < b.len() {
            v = v * 10 + (b[i] - b'0') as u16;
            i += 1;
        }
        v
    }
    None => 6,
};
#[derive(Clone, Copy)]
pub struct Exit {
    pub gate: world::Gate,
    pub door_exit: bool,
    pub age: u16,
    pub dir: i32,
}
impl Game {
    /// Ticks since the Knight died: the vitals' own countdown, then the hold of the fade.
    pub fn death_age(&self) -> u32 {
        (VITAL_PARAMS.death_ticks - self.vitals.death_ticks) as u32 + self.death_hold as u32
    }
    /// The Knight's `Death` clip and its age while he is dead (the Hero Death object plays it where
    /// he fell, the renderer being off).
    pub fn death_pose(&self) -> Option<(usize, u32)> {
        // The body goes when the clip ends (`End` turns the mesh renderer off).
        let age = self.death_age();
        (self.vitals.dead
            && age < ability_art::clip_ticks(ability_art::DEATH)
            && ability_art::ready(ability_art::DEATH))
        .then_some((ability_art::DEATH, age))
    }
    /// Keep the streamed Knight art (ability_art.rs `STREAMS`) in the room pool for the moments that
    /// need it, and let it go otherwise (modules.rs `carry`; a gate reads what a scene carries, the
    /// pool's background fetch reads what the current scene carries).
    ///
    /// The Death clip is wanted from the time a hit could kill (`LOW_HEALTH`, or any boss fight) until
    /// the clip ends. A boss song takes the drive for the whole fight, so the song waits for the fetch
    /// (modules.rs `fetch_pending`). The respawn clips are fetched once the Death clip is over, in the room
    /// he died in (a boss room too: the song is fading out by then, main.rs `boss_silence`), behind the
    /// death fade. When the respawn load starts they are carried into the scene he wakes in
    /// (`frame::respawn`), which keeps them through that gate, until he is up. So the Death clip and the
    /// respawn clips are never wanted at once, and the build's pool guarantee counts the larger of the two
    /// (host/hk-build/module_publish.rs `carried_of`).
    #[cfg(not(test))]
    #[inline(never)]
    pub fn carry_streamed_art(&self, current: usize) {
        // Nearly every frame nothing is wanted and nothing was: two compares, no table work.
        static mut CARRYING: bool = false;
        // Each test once: inlined twice, the bench's and the music's tests were paid twice.
        let dying = self.vitals.dead;
        let hazard = self.bench.recovering() || self.vitals.hazard_pending;
        let respawning = self.bench.respawning() || hazard;
        let drowsy = self.bench.drowsy();
        // A boss fight, or the False Knight's room while he lives: `Music` starts Boss1 as he lands, and the song
        // waits for the Death clip (`fetch_pending`), so the clip is fetched on the way to the arena. Asked for only
        // at the landing, its fetch and install held the song back 172 ticks.
        let boss = boss_due(current);
        let low = u32::from(self.vitals.health) + u32::from(self.vitals.blue_health) <= LOW_HEALTH || boss;
        let quiet = !dying && !low && !respawning && !drowsy;
        if quiet && unsafe { !CARRYING } {
            return;
        }
        unsafe {
            CARRYING = !quiet;
        }
        let here = crate::disc::manifest_index(current);
        let dying = self.vitals.dead;
        let clip_over = dying && self.death_age() >= ability_art::clip_ticks(ability_art::DEATH);
        let death = (dying && !clip_over) || (!dying && !respawning && low);
        let wake = if hazard {
            here
        } else if respawning {
            crate::disc::manifest_index(world::scene_of(self.respawn.map_or(0, |r| r.3)))
        } else if clip_over || (self.bench.drowsy() && !death) {
            // A bench rest near `Resting`'s 10 s: `Sit Fall Asleep` is in the same pack. The Death clip takes the
            // same pool place (HK_ROOM_LOANS), so while it is wanted the pack is not asked for: the Knight keeps
            // sitting (bench.rs asks once a rest) and nothing is retried or pushed out.
            here
        } else {
            None
        };
        crate::modules::carry(crate::modules::ART_DEATH, here.filter(|_| death));
        crate::modules::carry(crate::modules::ART_WAKE, wake);
        if dying && !clip_over && !ability_art::ready(ability_art::DEATH) {
            unsafe {
                HK_STREAM_ART_LATE = HK_STREAM_ART_LATE.saturating_add(1);
            }
        }
    }
    /// Carry the ability art (`art_fx` for the movement abilities' poses and effects, `art_fx_spell`
    /// for Vengeful Spirit, `art_thorns` and `art_womb` for the two charms, `art_spell` for Desolate Dive and Howling
    /// Wraiths, their poses included, `art_late` for the Dream Nail's and the Crystal Heart's poses) into the scene
    /// while the Knight owns an ability that draws one, so every gate reads them with the scene's own art, as far as they
    /// fit the pool there (`modules::fx_fit`). The first four are the abilities this disc's pickups grant, and the build
    /// guarantees every room has them room beside the Shade's art, the Death clip and the respawn clips
    /// (host/code_modules.py `OWNED`), so they always draw; the last two only a cheat grants, and they take what is left. Asked again only when the scene, what he owns or what fits changes: nearly
    /// every frame it is one compare.
    #[cfg(not(test))]
    #[inline(never)]
    pub fn carry_ability_art(&self, current: usize, shade_scene: Option<usize>) {
        static mut ASKED: (usize, u8) = (usize::MAX, 0);
        let here = crate::disc::manifest_index(current);
        // Four shield poses occupy unused space in two already budgeted packs.
        // Request them at equip, including on a file without Thorns or Womb.
        let shell = crate::charms::state().equipped(5);
        let wants = u8::from(ability_fx::wants_move(&self.player))
            | u8::from(ability_fx::wants_spell(self.cast.has_fireball)) << 1
            // Thorns of Agony worn: its counter's `Thorn Attack` (`art_thorns`).
            | u8::from(shell || hero_params::get(self.settings.cheats).thorns != 0) << 2
            // Glowing Womb worn: its hatchlings (`art_womb`, game/src/womb.rs).
            | u8::from(shell || womb::wants_art(hero_params::get(self.settings.cheats).womb)) << 3
            | u8::from(ability_fx::wants_quake_scream(&self.cast)) << 4
            // The Dream Nail or the Crystal Heart owned: their poses (`art_late`).
            | u8::from(self.dream.has_dream_nail || self.player.has_super_dash) << 5;
        let wants = here.map_or(0, |scene| crate::modules::fx_fit(scene, shade_scene == Some(scene), wants));
        if unsafe { ASKED } == (current, wants) {
            return;
        }
        unsafe {
            ASKED = (current, wants);
        }
        crate::modules::carry(crate::modules::ART_FX, here.filter(|_| wants & 1 != 0));
        crate::modules::carry(crate::modules::ART_FX_SPELL, here.filter(|_| wants & 2 != 0));
        crate::modules::carry(crate::modules::ART_THORNS, here.filter(|_| wants & 4 != 0));
        crate::modules::carry(crate::modules::ART_WOMB, here.filter(|_| wants & 8 != 0));
        crate::modules::carry(crate::modules::ART_SPELL, here.filter(|_| wants & 16 != 0));
        crate::modules::carry(crate::modules::ART_LATE, here.filter(|_| wants & 32 != 0));
    }
    /// Screen darkness for the fade of a death or of a hazard (`HAZARD FADE`, the same 0.75 s), 0 (none) to 255 (black).
    pub fn death_shade(&self) -> u8 {
        let into = if self.vitals.hazard_pending {
            u32::from(self.death_hold)
        } else if !self.vitals.dead {
            return 0;
        } else {
            self.death_age().saturating_sub(VITAL_PARAMS.death_ticks as u32)
        };
        (into.min(DEATH_FADE_TICKS as u32) * 255 / DEATH_FADE_TICKS as u32) as u8
    }
    /// Screen darkness for the exit fade, 0 (none) to 255 (black).
    pub fn exit_shade(&self) -> u8 {
        self.exit.map_or(0, |e| {
            ((e.age.min(EXIT_FADE_TICKS) as u32 * 255) / EXIT_FADE_TICKS as u32) as u8
        })
    }
}

/// Frames that drew an NPC of another view than the Knight's (one the camera shows).
#[no_mangle]
pub static mut HK_VIEW_NPC_DRAWS: u32 = 0;
/// RENDER: the visual frame for the simulation state as it stands.
///
/// `camera` is the frame's camera, read once in main for the view bind and
/// the other-view NPC test as well.
#[inline(never)]
///
/// `view` is the drawn view (`game.view`), whose draw indices every scenery
/// visibility below is keyed to; `r` and `room` stay the Knight's own view for
/// actors, clips and colliders. Enemies need nothing more: every view of a
/// scene lists all of its actors and the pool is scene-wide (world::region_actors),
/// so an actor draws wherever the camera shows it. An NPC is cooked into the one
/// view holding it, with its clips in that view's room, so `other_npc` is one
/// the camera shows from another view than the Knight's, with that view's room.
/// The False Knight's landing or slam dust (`enemies::take_fk_dust`): at his feet on the arena's floor,
/// the mist along it and the entrance's sparks.
#[cfg(not(test))]
#[inline(never)]
fn raise_fk_dust() {
    /// The arena floor's y, world units (the Knight stands at 27.45 and is a unit tall).
    const FLOOR_Y: i32 = 27 * 65536 + 13_000;
    if let Some((kind, at, scene)) = crate::boss_fx::take() {
        let owner = match kind {
            crate::boss_fx::BLEED => fx::BOSS_BLEED,
            crate::boss_fx::BURST => fx::BOSS_BURST,
            _ => fx::BOSS_HIT,
        };
        fx::raise(scene, owner, at);
    }
    let Some((scene, x, kind)) = crate::enemies::take_fk_dust() else {
        return;
    };
    let at = [x, FLOOR_Y];
    fx::raise(scene, fx::FK_DUST, at);
    if kind & 2 != 0 {
        fx::raise(scene, fx::FK_MIST, at);
    }
    if kind & 4 != 0 {
        fx::raise(scene, fx::FK_FIRE, at);
    }
}
/// The hero vignette darkens scenery through its own colour modulation; its centre is the Knight's
/// (Vignette local y -0.58). It follows him a sixteenth of the draws each game tick (`tick`); a frame's
/// own call only makes the words a new view or scene still lacks.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub(super) fn vignette(game: &Game, scene: usize, camera: (i32, i32), tick: bool) {
    #[cfg(feature = "hero-vignette")]
    render::set_vignette(
        (crate::hero_light::vignette_scene(scene) && !game.vitals.dead).then(|| {
            (
                160 + (((game.player.x - camera.0) >> 8) * crate::KNIGHT_SCALE >> 20),
                120 - (((game.player.y - 38011 - camera.1) >> 8) * crate::KNIGHT_SCALE >> 20),
            )
        }),
        camera,
        tick,
    );
}
#[cfg(test)]
fn raise_fk_dust() {}
/// Bind the same ordered set of draw changes for the spare-time prefix and
/// the actual frame. The prefix key includes visibility, gain and opacity,
/// including which draw was touched first. Only drawn frames count for stats.
#[inline(never)]
pub(super) fn apply_view(game: &mut Game, view: &world::Region, drawn: bool) {
    game.state.apply(view, shaman::BONE_GATE_ID);
    if view.scene == 63 && crate::modules::loaded(crate::modules::TOLL) {
        toll::hide(game.view, &game.state);
    }
    apply_reveal_masks(&game.reveals, view);
    geo_render::apply(game.geo, &mut game.state, game.region_id, game.view);
    lifeblood::apply(game.life, &mut game.state, game.region_id, game.view);
    props::apply(game.view);
    lift::hide(game.view);
    crate::jiji::hide(game.view);
    crate::mender_bug::apply(view.scene, game.view);
    crate::scene_triggers::apply_glows(game.view);
    pickups::apply(game.view);
    decor::apply(game.view, game.scene_ticks, drawn);
    great_door::apply(&game.door, &mut game.state, game.region_id);
    // After the Lifeblood refresh, which is what clears the exclusion list, and
    // beside the door's for the same reason. A gate that lifts inside a
    // simulation tick reaches the terrain on the next frame's rebuild, which is
    // two seconds after the boss dies with nothing standing in the doorway.
    battle_gates::apply(&mut game.state, game.region_id, game.view);
    blocker_terrain::apply(&mut game.state, game.region_id);
    lift::apply(&mut game.state, game.region_id);
}

pub fn render(
    game: &mut Game,
    cache: &disc::Cache,
    r: &world::Region,
    view: &world::Region,
    room: &Room,
    other_npc: Option<(world::Npc, &Room)>,
    fb: &mut DoubleBuffer,
    npc: Option<world::Npc>,
    camera: (i32, i32),
    sim_clock: u32,
) -> u32 {
    // Keep the bank for the bell and grate even when the Stag is away.
    let station = npc.as_ref().map(|n| (n, room)).or_else(|| other_npc.as_ref().map(|(n, bank)| (n, *bank)));
    // A station's Stag is drawn only while he stands there: the bell can bring him mid-visit, after the region's
    // NPC was read (game/src/stag.rs).
    // Jiji is out of sight until the Knight comes near, and while the Shade he raised lives (game/src/jiji.rs).
    let here = |n: &world::Npc| !crate::stag::gone(r.scene, n.source_id) 
        && !crate::jiji::hidden(n.source_id)
        && !crate::hunter::hidden(n.source_id);
    let npc = npc.filter(here).and_then(|n| crate::mender_bug::place(r.scene, n));
    let other_npc = other_npc.filter(|(n, _)| here(n))
        .and_then(|(n, bank)| Some((crate::mender_bug::place(r.scene, n)?, bank)));
    apply_view(game, view, true);
    // Build and start kicking the back pass now, before the actors, the
    // working set and its uploads below, so the GPU starts drawing while the
    // CPU does that work. Only where nothing bound below can change one of its
    // packets (render::early_back), with this view's own room, and an
    // other view's NPC only when its frame binds nothing the back pass reads
    // (render::early_back_frame); the uploads then wait for its DMA. The packet order is the
    // same either way.
    // The Shaman's veil at full strength subtracts white from everything drawn
    // before it (the world and the HUD): every one of those pixels ends black
    // whatever it was, so the scenery passes under it are not drawn.
    let veiled = shaman::shade() == 255;
    let spell_actor = shaman::spell_pose(game.player.y);
    if let Some((clip, age, _)) = spell_actor {
        let start = match clip { 0 => 0, 1 => 180, 2 => shaman::ABSORB_TICKS, _ => 315 };
        render::spell_lens(start + age as u16);
    }
    // The bench owns the body first, then an ability, then the room clip.
    let kneel = pickups::kneel_frame(game.pickups, game.region_id);
    // Thorns of Agony's counter takes the body after the death and the bench, as its pose did; its parts are asked
    // for below, and the Knight's own frame stays the fallback when the cache has no room for them.
    let bench_pose = game.bench.room_pose(game_map::seated_clip(), room.counts[4], |i| room.clip(i));
    let (pose, thorns) = if bench_pose.is_some() || kneel.is_some() || spell_actor.is_some() {
        (None, None)
    } else if let Some(p) = game.death_pose().or_else(|| game.bench.ability_animation()) {
        (Some(p), None)
    } else if let Some(parts) = thorns_parts() {
        (None, Some(parts))
    } else {
        (
            ability_pose(&game.player, &game.dream, &game.cast)
                .or_else(|| dialogue::approach_pose(game.pickups.approach))
                .or_else(shaman::turn_pose)
                .or_else(|| game.look.pose()),
            None,
        )
    };
    // The five Collect Magical clips close the first Mound view's table.
    // Keep drawing from that bank even if the camera crosses a view seam.
    let magical = spell_actor.and_then(|_| cache.room_for(disc::scene_region(disc::scene_index(game.region_id))));
    let body_room = magical.as_ref().unwrap_or(room);
    let body_frame = if let (Some((slot, age, _)), Some(bank)) = (spell_actor, magical.as_ref()) {
        clip_frame(bank, bank.counts[4] - 5 + slot, age)
    } else if let Some(f) = kneel {
        f
    } else if let Some((clip, age)) = bench_pose {
        clip_frame(room, clip, age)
    } else {
        knight_frame(room, &game.player, &game.focus)
    };
    let effect_frame = nail_frame(room, &game.nail);
    let ability_frame = pose.map(|(clip, age)| ability_art::frame_index(clip, age));
    // The Knight's own art is the request that most often misses (his frame
    // advances), and a miss makes the uploads wait for the early back pass's
    // whole DMA with the CPU idle: such a frame draws in the ordinary order.
    let knight_key = match ability_frame {
        Some(i) => ability_art::KEY_BASE + i as u16,
        None => u32_at(body_room.frame(body_frame), 0) as u16,
    };
    let view_npc_frame = other_npc
        .filter(|(v, _)| npc.is_none_or(|n| n.source_id != v.source_id))
        .map(|(v, vroom)| {
            let (slot, age) = npc_pose(r.scene, vroom, &v, sim_clock, game.player.x);
            (v.position, clip_frame(vroom, v.clip_base as usize + slot, age), vroom)
        });
    // The `Shade Form` sprite rides in Jiji's own bank.
    let form_frame = npc.map(|n| (n, room)).into_iter().chain(other_npc).find_map(|(n, nroom)| {
        crate::jiji::form(n.source_id).map(|(slot, age)| (clip_frame(nroom, n.clip_base as usize + slot, age), nroom))
    });
    let early = form_frame.is_none() && view_npc_frame.is_none_or(|(_, f, vroom)| render::early_back_frame(vroom, f))
        && game.view == game.region_id
        && render::early_back(room)
        && animation_cache::resident(knight_key)
        && effect_frame.is_none_or(|f| animation_cache::resident(u32_at(room.frame(f), 0) as u16));
    let mut prims = 0;
    if early {
        render::begin_frame(fb.draw_origin().1);
        // The early back pass draws with the vignette words too, so they
        // refresh here as on any other frame (the bound view is this room's).
        vignette(game, r.scene, camera, false);
        // Both scenery passes run with their frames in the scratchpad (spstack.rs).
        // The frame's clear (9, 13, 20) is the presenter's, linked in front of the first part.
        if !veiled {
            prims += unsafe { spstack::sim(|| render::scenery(camera, false)) };
        }
        unsafe {
            render::HK_EARLY_BACK_FRAMES = render::HK_EARLY_BACK_FRAMES.wrapping_add(1);
        }
    }
    let door_frame = game.door.frame(game.region_id, camera);
    let mut enemy_draws = game.enemies.prepare_draws(r, room, camera);
    if let Some((first, tick)) = crate::scene_triggers::crossing(r.scene) {
        enemy_draws.crossing(room, camera, first, tick);
    }
    // Vengeful Spirit's projectile carries its own frame and key.
    let ball_frame = game
        .cast
        .ball_bounds(hero_params::get(game.settings.cheats).fireball)
        .map(|_| ability_art::frame_index(ability_art::BALL, game.cast.ball.life as u32));
    // The view's NPC, whose clips ride in this view's own room bank.
    let npc_frame = npc.map(|npc| {
        let (slot, age) = npc_pose(r.scene, room, &npc, sim_clock, game.player.x);
        let talks = npc.source_id != grubfather::GRUBFATHER_SOURCE;
        let frame = clip_frame(room, npc.clip_base as usize + slot, age);
        // Myla's pickaxe: the strike frame of her Idle clip (scene_sfx::myla_strike).
        if slot == 0 && talks {
            let first = room.clip(npc.clip_base as usize)[0] as usize;
            crate::scene_sfx::myla_strike(camera, npc.position, frame - first);
        }
        let shake = crate::hunter::shake(npc.source_id);
        ([npc.position[0] + shake[0], npc.position[1] + shake[1]], frame)
    });
    // One key per slot the cache can be asked for in a frame. A tiled
    // actor or NPC contributes one key per tile, so twelve no longer
    // bounds the working set.
    let mut needed = [0u16; hk_cache::MAX_REQUESTS];
    needed[0] = knight_key;
    // Collect Magical uses the Mound's static atlas. Its tile is already
    // bound and has no stream payload. Linked ability keys are outside the
    // room texture table and always need an animation slot.
    let mut needed_len = usize::from(ability_frame.is_some() || render::streamed(knight_key as usize));
    if let Some(f) = effect_frame {
        needed[needed_len] = u32_at(room.frame(f), 0) as u16;
        needed_len += 1;
    }
    game.shade.append_needed(&mut needed, &mut needed_len);
    if let Some(i) = ball_frame {
        needed[needed_len] = ability_art::KEY_BASE + i as u16;
        needed_len += 1;
    }
    let fx_frames = if game.vitals.dead {
        [None, None, None]
    } else {
        focus_fx::frames()
    };
    let flash = if game.vitals.dead {
        None
    } else {
        focus_fx::flash()
    };
    let shield = if game.vitals.dead || game.door.hidden() { None } else { crate::hud::shield_frame() };
    for i in fx_frames.into_iter().flatten().chain(flash.map(|(i, _)| i)).chain(shield) {
        needed[needed_len] = ability_art::KEY_BASE + i as u16;
        needed_len += 1;
    }
    if let Some(f) = door_frame {
        // A door pose is a rectangle of slots (host/great_door.py DOOR_MAX_AXIS).
        render::append_frame_keys(room, f, &mut needed, &mut needed_len);
    }
    if let Some((_, f, vroom)) = view_npc_frame {
        render::append_frame_keys(vroom, f, &mut needed, &mut needed_len);
    }
    if let Some((f, nroom)) = form_frame {
        render::append_frame_keys(nroom, f, &mut needed, &mut needed_len);
    }
    if let Some((_, f)) = npc_frame {
        // An NPC frame larger than one 64x64 slot binds a rectangle of
        // them, so it can contribute several keys.
        render::append_frame_keys(room, f, &mut needed, &mut needed_len);
    }
    enemy_draws.append_needed(&mut needed, &mut needed_len);
    crate::boss_hooks::append_needed(&mut needed, &mut needed_len);
    // Arena gates, before anything that may yield its slots: a gate that drops
    // out of a frame would be pop-in (HK_GATE_ART_DROPPED).
    let gate_draws = battle_gate_art::prepare(
        room,
        game.region_id,
        r.scene,
        camera,
        &mut needed,
        &mut needed_len,
    );
    let drip_draws = drip::prepare(
        room,
        game.region_id,
        r.scene,
        camera,
        &mut needed,
        &mut needed_len,
    );
    // Last, because the charm board is the one caller that yields when
    // the view behind it has already claimed the frame's whole cache.
    charms::append_needed(
        game.paused,
        &game.pause_menu.charms,
        &mut needed,
        &mut needed_len,
    );
    // Keep the paused portrait at its existing priority.
    if game.paused {
        crate::journal::append_needed(true, &game.pause_menu.journal, &mut needed, &mut needed_len);
    }
    // Quit keeps simulation paused but replaces the list with the card notice.
    let show_pause = game.paused && !game.quitting;
    let item_visible = dialogue::card_modal() || shaman::presenting_spell();
    crate::dialogue_art::append_needed(
        if !show_pause {
            if item_visible {
                // Item Get draws the same crest and flourish as the pause list.
                crate::dialogue_art::Art::Pause
            } else if crate::dialogue::panel_up(game.save_ui) {
                crate::dialogue_art::Art::Panel
            } else if crate::dialogue::prompt_up() {
                crate::dialogue_art::Art::Prompt
            } else {
                crate::dialogue_art::Art::None
            }
        } else if game.pause_menu.pane_open() {
            crate::dialogue_art::Art::Board
        } else {
            crate::dialogue_art::Art::Pause
        },
        &mut needed,
        &mut needed_len,
    );
    if game.shop_screen.window() && !game.paused && crate::modules::loaded(crate::modules::SHOP) {
        crate::shop_art::append_needed(game.shop_screen.counter, &mut needed, &mut needed_len);
    }
    // After the board: a prop that finds no room is left out of the frame.
    game.props
        .append_needed(camera, game.geo, &mut needed, &mut needed_len);
    // Chests and pickups draw from the Knight's view's own actor bank.
    let pickup_draws =
        game.pickups
            .append_needed(room, game.region_id, &mut needed, &mut needed_len);
    // The grubs freed so far, at home in the Grubfather's room (game/src/grubfather.rs), from the same bank.
    let grub_homes = (crate::modules::loaded(crate::modules::GRUBFATHER) && r.scene == grubfather::GRUBFATHER_SCENE)
        .then(|| grubfather::homes_prepare(room, camera, &mut needed, &mut needed_len));
    // The ability effects and then the slashes are the things that may go undrawn when the cache is
    // spoken for.
    // Thorns' vines before the ability effects: they are the Knight's own pose while the counter runs.
    let thorns = thorns.filter(|parts| ability_art::request_parts(parts.clone(), &mut needed, &mut needed_len));
    let fx = !game.vitals.dead && !game.door.hidden() && ability_fx::request(&mut needed, &mut needed_len);
    let hatchlings = womb::request(&mut needed, &mut needed_len);
    let crack = hit_fx::request_crack(&mut needed, &mut needed_len);
    let slashes = hit_fx::request(&mut needed, &mut needed_len);
    let orbs = matches!(spell_actor, Some((0 | 1, _, _)));
    let motes = hit_fx::request_motes(camera, &mut needed, &mut needed_len, orbs);
    let corpse_parts = crate::hurt_fx::request(&mut needed, &mut needed_len);
    let splat = game.life.request_splats(&mut needed, &mut needed_len);
    let bits = hit_fx::request_bits(&mut needed, &mut needed_len);
    // The corner notification must not displace a dialogue panel, world art or a hit effect.
    if !game.paused {
        crate::journal::append_needed(false, &game.pause_menu.journal, &mut needed, &mut needed_len);
    }
    if early {
        render::bind_animation(room, &needed[..needed_len], true);
    } else {
        render::begin(room, &needed[..needed_len], fb.draw_origin().1);
        vignette(game, r.scene, camera, false);
        // The frame's clear (9, 13, 20) is the presenter's, linked in front of the first part.
        if !veiled {
            prims += unsafe { spstack::sim(|| render::scenery(camera, false)) };
        }
    }
    let split = !veiled && render::split_terrain();
    if split {
        prims += game.props.draw(camera, Some(true));
        prims += unsafe { spstack::sim(|| render::terrain(camera)) };
    }
    if !veiled {
        prims += game.state.draw_secrets(view, camera, false);
        prims += lift::draw(game.view, camera, false);
        prims += crate::jiji::draw(game.view, camera, false);
    }
    // Behind everything else drawn over the scenery: the homes sit far back in the room.
    if let Some(homes) = &grub_homes {
        prims += homes.draw(room, camera);
    }
    prims += enemy_draws.draw();
    prims += crate::boss_hooks::draw();
    prims += game.props.draw(camera, split.then_some(false));
    prims += pickup_draws.draw(room, camera);
    render::kick_ready();
    // The break particles' one pass for the ticks since the last picture (world.rs), here and not before
    // the frame: the GPU has the background to draw meanwhile, and only the draws below read the pool.
    game.state.tick_break_particles(r, room);
    prims += game.state.draw_impacts(r, room, camera);
    if let Some(f) = door_frame {
        let away = if game.player.x < great_door::POSITION[0] { 1 } else { -1 };
        prims += great_door::draw(room, f, camera, game.door.flinch_x(away));
    }
    prims += gate_draws.draw(camera);
    prims += drip_draws.draw(camera);
    prims += game.shade.draw(camera);
    prims += geo_render::draw(game.geo, game.view, camera);
    prims += lifeblood::draw(game.life, game.region_id, camera, splat);
    render::kick_ready();
    // Behind the Knight: the NPC sits a hair further from the camera.
    if let Some((n, bank)) = station {
        if crate::modules::loaded(crate::modules::TOLL) {
            prims += crate::stag::draw(n, bank, camera);
        }
    }
    if r.scene == 63 && crate::modules::loaded(crate::modules::TOLL) {
        if let Some(bank) = cache.room_for(disc::scene_region(disc::scene_index(game.region_id))) {
            prims += toll::draw(&bank, camera);
        }
    }
    if let Some((position, f)) = npc_frame {
        prims += draw_at(room, f, position, camera, crate::mender_bug::mirrored(r.scene, npc));
    }
    if let Some((f, nroom)) = form_frame {
        prims += draw_at(nroom, f, crate::jiji::FORM_AT, camera, false);
    }
    if let Some((position, f, vroom)) = view_npc_frame {
        prims += draw_at(vroom, f, position, camera, crate::mender_bug::mirrored(r.scene, other_npc.map(|p| p.0)));
        unsafe {
            HK_VIEW_NPC_DRAWS = HK_VIEW_NPC_DRAWS.wrapping_add(1);
        }
    }
    if crate::modules::loaded(crate::modules::SHAMAN) {
        let finishing = matches!(spell_actor, Some((2, 0..=29, _)));
        let pickup = ((orbs && motes) || finishing).then_some([game.player.x, game.player.y]);
        prims += shaman::draw(r.scene, sim_clock, camera, cache, game.region_id, pickup);
    }
    shaman::prepare_veil();
    prims += blocker_roller::draw(camera);
    // The original's HeroLight sits just behind the Knight: everything drawn
    // so far brightens, the Knight and the front scenery do not.
    #[cfg(feature = "hero-light")]
    {
        if !game.vitals.dead && !game.door.hidden() {
            prims += crate::hero_light::draw_light(r.scene, game.player.x, game.player.y, camera);
        }
    }
    // InvulnerablePulse darkens the Knight toward black and back on simulation
    // time (Vitals::invulnerable_pulse), whatever the frame rate.
    let pulse = game.vitals.invulnerable_pulse();
    let tint = (128 - u32::from(pulse) * 128 / u32::from(hk_sim::PULSE_TICKS)) as u8;
    // Glowing Womb's hatchlings fly just behind the Knight (z 0.0041 to 0.0049 against his 0.004).
    if hatchlings {
        prims += womb::draw(camera);
    }
    // The Dash Burst and the wings sit a hair behind the Knight (local z 0.001).
    if fx {
        prims += ability_fx::draw(&game.player, camera);
    }
    if motes {
        prims += crate::hurt_fx::draw_splat(false, [game.player.x, game.player.y], camera);
    }
    if (!game.vitals.dead || ability_frame.is_some()) && !game.vitals.hazard_pending && !game.door.hidden() {
        prims += match (thorns, ability_frame) {
            (Some(parts), _) => parts
                .map(|i| ability_art::draw(i, game.player.x, game.player.y, game.player.facing, camera, tint))
                .sum(),
            (None, Some(i)) => ability_art::draw(
                i,
                game.player.x,
                game.player.y,
                game.player.facing,
                camera,
                tint,
            ),
            (None, None) => {
                // During Get Fireball only the cutscene actor moves.
                let body_camera = match spell_actor {
                    Some((_, _, y)) => (camera.0, camera.1 + game.player.y - y),
                    None => camera,
                };
                draw_frame(body_room, body_frame, &game.player, body_camera, tint);
                1
            }
        };
    }
    if bits {
        prims += hit_fx::draw_bits(camera);
    }
    if let Some(i) = shield {
        prims += ability_art::draw(i, game.player.x, game.player.y, game.player.facing, camera, 128);
    }
    // The crack over the dark slashes, as the original's white runs unbroken across them; the burst's dots and an
    // infected enemy's glow and puffs over both.
    if slashes {
        prims += hit_fx::draw(camera);
    }
    if crack {
        prims += hit_fx::draw_crack(camera);
    }
    if motes {
        prims += hit_fx::draw_motes(camera);
        prims += crate::hurt_fx::draw_splat(true, [0, 0], camera);
    }
    if corpse_parts {
        prims += crate::hurt_fx::draw(camera);
    }
    // The flash of a break and the light it throws go over the Knight and his slash.
    prims += game.state.draw_front_particles(r.scene, camera);
    // Lines Anim and Heal Anim sit just in front of the Knight, additive.
    for i in fx_frames.into_iter().flatten() {
        prims += ability_art::draw_additive(
            i,
            game.player.x,
            game.player.y,
            game.player.facing,
            camera,
            128,
        );
    }
    if let Some(f) = effect_frame {
        // A wall slash draws SlashEffect mirrored, as its NailSlash.scale is.
        let mut slash = game.player;
        slash.facing = game.nail.facing(&game.player);
        draw_frame_scaled(
            room,
            f,
            &slash,
            camera,
            128,
            charms::NAIL_PIVOTS[game.nail.kind as usize],
            hero_params::current().slash_scale,
        );
        prims += 1;
    }
    if let Some(i) = ball_frame {
        // `draw` mirrors for facing +1 because the Knight's atlas faces left; the
        // Fireball's own sprite faces right, so the cast direction is its mirror.
        prims += ability_art::draw(
            i,
            game.cast.ball.x,
            game.cast.ball.y,
            -game.cast.ball.facing,
            camera,
            128,
        );
    }
    // Hoisted because the HUD needs three fields of it.
    let vitals = game.settings.cheats.params();
    if !veiled {
        prims += unsafe { spstack::sim(|| render::scenery(camera, true)) };
        prims += game.state.draw_secrets(view, camera, true);
        prims += lift::draw(game.view, camera, true);
        prims += crate::jiji::draw(game.view, camera, true);
    }
    // The spell's blast and impact cross the floor in the original: over the front scenery.
    if fx {
        prims += ability_fx::draw_world(&game.player, camera);
    }
    // The heal's white flash: over the world, under the HUD.
    if let Some((i, tint)) = flash {
        prims += ability_art::draw_additive(
            i,
            game.player.x,
            game.player.y,
            game.player.facing,
            camera,
            tint,
        );
    }
    if spell_actor.is_some() { render::spell_lens(0); }
    if crate::hud::shown() {
        prims += crate::low_health::draw();
    }
    // The Geo coin is a cell of the panel font now (dialogue::prepare draws it
    // with the count); it still counts as the frame's one HUD primitive.
    prims += 1;
    dialogue::prepare(
        camera,
        game.geo.wallet(),
        // The quit's "Saving" notice in place of the pause list it was chosen from.
        show_pause.then_some((&game.pause_menu, &game.settings)),
        vitals.max_health.saturating_add(game.vitals.blue_health),
        game.save_ui,
    );
    game_map::prepare(
        r.scene,
        [game.player.x, game.player.y],
        (game.paused && game.pause_menu.map.open).then_some(game.pause_menu.map.area),
    );
    if crate::modules::loaded(crate::modules::SHOP) {
        shop::prepare(&game.shop_screen, camera, game.paused);
    }
    #[cfg(feature = "hornet")]
    if crate::modules::loaded(crate::modules::HORNET_ART) {
        crate::enemies::hornet::convo_prepare();
    }
    // A big item's card (dialogue.rs), resident, over everything else of the panel.
    dialogue::card_prepare();
    if let (Some(p), false) = (pickups::prompt(), game.paused) {
        dialogue::panel_prompt(camera, p, "INSPECT");
    }
    // Keep the speaker's name off the full-screen item crest.
    title_card::prepare(game.paused || item_visible);
    crate::reminder::prepare(game.paused);
    crate::hud_msg::prepare(game.paused);
    crate::scene_triggers::prepare(game.paused);
    render::submit(
        game.vitals.health,
        vitals.max_health,
        game.vitals.soul,
        vitals.max_soul,
        game.paused,
        game.vitals.blue_health,
        game.door
            .shade()
            .max(game.exit_shade())
            .max(game.death_shade())
            .max(game.bench.fade_shade()),
    );
    prims
}

/// The half of a tick that runs whether or not the Knight is under control:
/// conversations, the shop counter, the cooked scripts, ambience and the pause
/// menu. Returns whether a screen took this tick's input.
/// The pause menu's tick: its step, the clips its moves answer with, the settings it changes and the quit.
/// Runs only while paused, so out of line and compiled for size (the dev 8 MiB fit, 12-05).
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn pause_tick(game: &mut Game, r: &world::Region, pad: ButtonState) {
    crate::low_health::paused();
    let before = (
        game.settings.sfx,
        game.settings.ambience,
        game.settings.music,
        game.settings.master,
    );
    let toggles = (game.settings.shake, game.settings.hud, game.settings.brightness);
    let previous_cheats = game.settings.cheats;
    let screen = (
        game.pause_menu.row,
        game.pause_menu.controls,
        game.pause_menu.cheats,
    );
    // The Options page, the quit question and the panes: an open or close is a submit, a cursor a select.
    let sub = (game.pause_menu.options, game.pause_menu.confirm_quit, game.pause_menu.pane());
    let cursor = (
        game.pause_menu.option,
        game.pause_menu.quit_yes,
        game.pause_menu.inventory.cursor,
        game.pause_menu.inventory.arrow,
        game.pause_menu.map.area,
    );
    // The charm board's own cursor and whether it is up: the same select and submit
    // clips the pause list answers with (the inventory's own clips are not cooked).
    let board = (game.pause_menu.charms.open, game.pause_menu.charms.place());
    let page = (game.pause_menu.journal.open, game.pause_menu.journal.cursor, game.pause_menu.journal.arrow);
    game.pause_menu.charms.at_bench = game.bench.at_bench();
    let blue_before = charms::blue_health();
    let pages = if game.pause_menu.journal.open { input::journal_page_buttons() } else { 0 };
    if game.pause_menu.step(pad.bits() | pages, &mut game.settings) {
        game.paused = false;
        game.player.was_jump = pad.is_held(button::CROSS);
        audio::ui_confirm();
    }
    // A sub-screen opened or closed is the source's submit/cancel; a row
    // move is its select.
    if game.paused
        && ((screen.1, screen.2, board.0)
            != (
                game.pause_menu.controls,
                game.pause_menu.cheats,
                game.pause_menu.charms.open,
            )
            || page.0 != game.pause_menu.journal.open
            || sub != (game.pause_menu.options, game.pause_menu.confirm_quit, game.pause_menu.pane()))
    {
        audio::ui_confirm();
    } else if game.paused
        && (screen
            != (
                game.pause_menu.row,
                game.pause_menu.controls,
                game.pause_menu.cheats,
            )
            || board.1 != game.pause_menu.charms.place()
            || (page.1, page.2) != (game.pause_menu.journal.cursor, game.pause_menu.journal.arrow)
            || cursor
                != (
                    game.pause_menu.option,
                    game.pause_menu.quit_yes,
                    game.pause_menu.inventory.cursor,
                    game.pause_menu.inventory.arrow,
                    game.pause_menu.map.area,
                ))
    {
        audio::ui_select();
    } else if game.paused
        && (before
            != (
                game.settings.sfx,
                game.settings.ambience,
                game.settings.music,
                game.settings.master,
            )
            || toggles != (game.settings.shake, game.settings.hud, game.settings.brightness)
            || previous_cheats != game.settings.cheats)
    {
        audio::ui_slider();
    }
    // `CharmUpdate` at the bench: a Lifeblood charm put on or taken off moves the blue masks.
    if game.bench.at_bench() && charms::blue_health() != blue_before {
        game.vitals.reset_blue_health();
        game.vitals.add_blue_health(charms::blue_health());
    }
    game.settings.cheats.apply(
        previous_cheats,
        &mut game.vitals,
        VITAL_PARAMS,
        game.pause_menu.action,
    );
    if game.pause_menu.action == cheats::Action::AddGeo {
        game.geo.add_quietly(cheats::GEO_GRANT, geo::GEO_PARAMS);
        cheats::mark_geo_granted();
    }
    // Quit to Menu: the source's `ReturnToMainMenu` saves first. The world stays paused
    // under the "Saving" notice; main.rs writes the record and starts the title.
    if game.pause_menu.quit_requested {
        game.pause_menu.quit_requested = false;
        game.quitting = true;
        game.save_requested = Some(quit_record(game, r.scene));
        game.save_ui.quit();
        audio::ui_confirm();
    }
    if before
        != (
            game.settings.sfx,
            game.settings.ambience,
            game.settings.music,
            game.settings.master,
        )
    {
        // `AUDIO_MASTER_VOL` scales every channel.
        let mix = |level: u8| crate::menu::state::mixed(level, game.settings.master);
        audio::set_volume(mix(game.settings.sfx));
        focus_audio::set_volume(mix(game.settings.sfx));
        geo_audio::set_volume(mix(game.settings.sfx));
        runner_audio::set_volume(mix(game.settings.sfx));
        ambience::set_volume(mix(game.settings.ambience));
        music::set_volume(mix(game.settings.music));
    }
    if toggles.2 != game.settings.brightness {
        crate::display::set_brightness(game.settings.brightness);
    }
}

#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn interact(
    game: &mut Game,
    r: &world::Region,
    npcs: &[Option<(usize, world::Npc)>],
    pad: ButtonState,
    crossing: bool,
) -> bool {
    // Spell Control relinquishes input from the antic through Spell End,
    // or from Focus Start through Regain Control. A tap is still undecided
    // during Button Down Time, when inventory and interaction remain legal.
    let spell_locked = game.focus.locks_control() || game.cast.locks_control() || game.player.casting();
    let can_inspect = !crossing
        && !game.pickups.kneeling()
        && !game.paused
        && !game.door.pending()
        && !game.vitals.dead
        && game.player.grounded
        // Slopes can keep the Knight grounded during a Cloak dash.
        // CanTalk, CanInteract and CanQuickMap also require !dashing.
        && game.player.dash_left == 0
        // CanInteract and CanQuickMap want cState.onGround, which a hard landing leaves false.
        && !game.player.hard_landing()
        && game.vitals.can_control()
        && !spell_locked;
    // `Map Control`: the map button held opens the quick map when nothing else
    // owns the Knight (`CanQuickMap`, no panel, no shop), or from a bench's `Resting` (`Open Map`).
    let can_read = can_inspect && game.nail.can_inspect(&game.player);
    let map_shortcut = game_map::tick(
        pad.bits(),
        can_read
            && (!game.bench.locks_control() || game.bench.resting())
            && !game.shop_screen.open
            && !dialogue::other_panel_open()
            && !game.save_ui.modal(),
        game.player.grounded,
        game.bench.seated(),
    );
    let can_collect = can_read && !game_map::open();
    let can_inspect = can_inspect && !game.nail.active && !game_map::open();
    // `Check Proximity`: a prompt's object walks the Knight to his place first, and its module sees UP once he is there.
    let presses = pad;
    let pad = ButtonState::from_bits(dialogue::approach(
        r.scene,
        &game.player,
        can_inspect,
        game.shop_screen.prompt,
        pad.bits(),
    ));
    // Latch before either tablets or speakers can consume a final Start or Select.
    let owned_by_panel = dialogue::open() || game.shop_screen.open;
    dialogue::tick(r.scene, &game.player, PARAMS, can_inspect, pad.bits());
    // npc_control's own range trigger, cooked into the bank of the view that
    // holds the NPC's art: the hero body inside it is what UP answers.
    let body = [
        game.player.x - PARAMS.half_width,
        game.player.y + PARAMS.bottom,
        game.player.x + PARAMS.half_width,
        game.player.y + PARAMS.top,
    ];
    let npc_in_range = npcs
        .iter()
        .flatten()
        .map(|(_, n)| n)
        .filter(|n| {
            n.bounds[0] <= body[2]
                && n.bounds[2] >= body[0]
                && n.bounds[1] <= body[3]
                && n.bounds[3] >= body[1]
        })
        .map(|n| n.source_id)
        .next();
    // Cornifer's map is paid for here, like Sly's stock below.
    let paid = dialogue::npc_tick(
        r.scene,
        body,
        game.player.facing,
        npc_in_range,
        // `Inert` while the first-visit area title is up (title_card::npcs_inert).
        can_inspect && !title_card::npcs_inert(),
        game.paused,
        pad.bits(),
        game.geo.wallet(),
    );
    if paid > 0 {
        game.geo.take(paid, geo::GEO_PARAMS);
    }
    // The Snail Shaman and the spell's orb, whose trigger takes the hero body
    // whatever he is doing (host/shaman.py).
    #[cfg(feature = "hornet")]
    if crate::modules::loaded(crate::modules::HORNET_ART) {
        crate::enemies::hornet::convo_tick(pad.bits());
    }
    if dialogue::card_tick(pad.bits()) {
        scene_sfx::play(scene_sfx::SPELL_INFORMATION_SCREEN);
    }
    // The Shaman's conversation and pickup are room logic in the `shaman` module his rooms carry.
    if game.paused {
        shaman::paused(pad.bits());
    } else if crate::modules::loaded(crate::modules::SHAMAN) {
        let event = shaman::tick(r.scene, body, can_inspect && !dialogue::open(), pad.bits(), &mut game.state);
        if event.summon {
            // Meet's Turn Hero? faces the incoming spell on either approach.
            game.player.facing = -1;
        }
        if event.orb_taken {
            // Orb contact: HeroController.RelinquishControl resets attacks,
            // bounce and recoil before the cutscene owns the body.
            game.nail = Nail::new();
            game.nail_response = hk_sim::NailResponse::new();
        }
        if event.wake {
            game.wake = true;
        }
        if event.set_respawns {
            // Check Fall uses a ground death marker and an independent hazard point.
            let (at, facing, slot) = shaman::SPELL_DEATH;
            game.respawn = Some((r.scene, at, facing, slot));
            crate::player_data::store().put(crate::player_data::PORT_RESPAWN_ON_GROUND, true);
            let ([x, y], facing, slot) = shaman::SPELL_HAZARD;
            game.safe = (x, y, slot);
            game.safe_facing = facing;
            game.safe_on_landing = false;
        }
        if event.risen {
            game.bench.rise();
        }
    } else {
        shaman::idle(r.scene, pad.bits());
    }
    // The Toll Machines (game/src/toll.rs), in the rooms that place one: UP in range, the Yes/No box, the Geo.
    if crate::modules::loaded(crate::modules::TOLL) {
        let eligible = can_inspect && (toll::open() || !dialogue::open());
        let paid = toll::tick(r.scene, body, eligible, pad.bits(), game.geo.wallet(), &mut game.state);
        if paid > 0 {
            game.geo.take(paid, geo::GEO_PARAMS);
        }
    } else {
        toll::idle(pad.bits());
    }
    // The Jiji Door and Jiji (game/src/jiji.rs), in the two rooms that carry their module.
    if crate::modules::loaded(crate::modules::JIJI) {
        let eligible = can_inspect && (crate::jiji::open() || !dialogue::open());
        if !game.paused {
            crate::jiji::tick(r.scene, body, &mut game.player, eligible, pad.bits(), &mut game.shade);
        }
    } else {
        crate::jiji::idle(pad.bits());
    }
    // The stag stations ride the same module (game/src/stag.rs): the bell, the Stag, his menu.
    if crate::modules::loaded(crate::modules::TOLL) {
        let eligible = can_inspect && (crate::stag::open() || !dialogue::open());
        crate::stag::tick(crate::stag::take_slash(), body, eligible, pad.bits());
    } else {
        crate::stag::idle(pad.bits());
    }
    // Sly's `Shop Region`, whose trigger answers UP the way an
    // NPC's does. It takes the same hero body, so the shop and a
    // conversation cannot disagree about where the Knight is.
    // Its code rides the shop module (every counter's scene carries it); without it there is no counter here.
    let paid = if crate::modules::loaded(crate::modules::SHOP) {
        shop::tick(
            &mut game.shop_screen,
            r.scene,
            body,
            can_inspect && !dialogue::open(),
            pad.bits(),
            game.geo.wallet(),
        )
    } else {
        shop::idle(&mut game.shop_screen, pad.bits());
        0
    };
    // The NPC title follows whoever is speaking (title_card.rs `npc_tick`).
    title_card::npc_tick(
        r.scene,
        dialogue::npc_title_visible()
            || crate::stag::title()
            || crate::shaman::open()
            || game.shop_screen.talk.is_some(),
    );
    // Keep direction edges independent of CanInspect. While paused even
    // touch pickups wait for simulation to resume.
    let up = presses.is_held(button::UP);
    let down = presses.is_held(button::DOWN);
    if game.paused {
        game.pickups.sample_inspect(up, down);
    } else {
        game.pickups.hornet_defeated = persist::player(persist::HORNET_1_DEFEATED) && !crate::enemies::cloak_waiting();
        game.pickups.hunter_met = crate::hunter::spat();
        if matches!(r.scene, 0 | 42 | 52) {
            game.pickups.shiny_drop_tick(|at| {
                game.geo.shiny_drop(r.scene, at, unsafe { HK_SIM_TICKS })
            });
        }
        if r.scene == grubfather::GRUBFATHER_SCENE {
            let paid = persist::int(crate::player_data::GRUB_REWARDS);
            let issued = paid >= 5;
            if paid >= 10 {
                game.pickups.grubsong_tick(true, charms::state().owns(3), |at| {
                    game.geo.grubsong(r.scene, at, unsafe { HK_SIM_TICKS })
                });
            }
            let blocked = !game.vitals.can_control()
                || matches!(game.player.super_dash, hk_sim::SuperDash::Travelling(_));
            if let Some(piece) = game.pickups.grub_piece_tick(issued, blocked, body) {
                take_pickup(r.scene, piece);
            }
        }
        if game.pickups.collect_pad(
            body,
            can_collect && !dialogue::open() && !game.shop_screen.open,
            up,
            down,
            persist::player(persist::FALSE_KNIGHT_DEFEATED),
            crate::enemies::arena_piece_ready(),
            |p| take_pickup(r.scene, p),
        ) {
            game.nail.relinquish(&mut game.player);
        }
        // Shiny Control grants at its own state (after Big Get Flash for the Cloak).
        if let Some(p) = game.pickups.inspect_tick(
            game.player.x,
            game.player.facing,
            !game.vitals.can_control(),
            game.vitals.dead || game.vitals.hazard_pending,
        ) {
            take_pickup(r.scene, p);
        }
    }
    if paid > 0 {
        game.geo.take(paid, geo::GEO_PARAMS);
    }
    // The Grubfather's `King Control` (game/src/grubfather.rs), in his room only: anywhere else
    // the next entry is a fresh scene load. A pause stops his clock, as timeScale 0 does.
    if crate::modules::loaded(crate::modules::GRUBFATHER) && r.scene == grubfather::GRUBFATHER_SCENE {
        if !game.paused {
            grubfather::tick(game.player.x, body, &mut game.geo);
        }
    } else {
        grubfather::idle();
    }
    // The cooked FSM programs. Their trigger volumes take the
    // same hero body the NPC range does, so a script and an NPC
    // standing in the same place agree on where the Knight is.
    script::tick(r.scene, body);
    // The scenes' own trigger boxes (scene_triggers.rs): the control reminders, the respawn triggers,
    // Elderbug's ranges and the opening credits.
    let hero = hero_params::get(game.settings.cheats);
    if !game.paused {
        crate::npc_pose::tick(dialogue::npc_speaking(), game.player.x);
    }
    if let Some(moved) = crate::scene_triggers::tick(&crate::scene_triggers::Inputs {
        dismiss_look_down: game.camera.dismiss_look_down(),
        scene: r.scene,
        body,
        hero_x: game.player.x,
        bits: pad.bits(),
        paused: game.paused,
        panel: dialogue::open(),
        focusing: game.focus.lines_active(),
        health: game.vitals.health,
        max_health: hero.vitals.max_health,
        soul: game.vitals.soul,
        focus_cost: hero.focus.cost as u16,
        speaking: dialogue::npc_speaking(),
    }) {
        // `SetBenchRespawn`: where a death wakes him, and whether on the ground or on the bench there.
        game.respawn = Some((r.scene, moved.at, moved.facing, moved.region));
        crate::player_data::store().put(crate::player_data::PORT_RESPAWN_ON_GROUND, moved.ground);
    }
    ambience::tick();
    let start = pad.is_held(button::START);
    let mut ui_consumed = game.paused;
    // Start and Select must not cover a card question, warning or failure.
    // The write countdown assumes each presented frame shows the warning.
    if game.save_ui.menu_edge(start, &mut game.start_held)
        && !game.pickups.kneeling()
        && !owned_by_panel
        && !dialogue::open()
        && !game.shop_screen.open
        && !game.quitting
        && !(game.paused && game.pause_menu.button_inventory_open())
        // `Die` and `DieFromHazard` set `disablePause` until he is back: a quit there would keep the Geo a death takes.
        && (game.paused || !(game.vitals.dead || game.vitals.hazard_pending || game.bench.waking_on_ground()))
    {
        game.paused = !game.paused;
        ui_consumed = true;
        if game.paused {
            crate::inventory::set_wallet(game.geo.wallet());
            game.pause_menu.enter(pad.bits());
        }
    }
    // The inventory button (Select) opens the inventory on its remembered pane (pause.rs
    // `enter_inventory`), and closes whatever pause screen is up.
    let inventory = pad.is_held(input::bind::INVENTORY);
    // `HeroController::CanOpenInventory` (IL): refused while dead or in a hazard respawn, recoiling, frozen,
    // transitioning or dashing, or while something else holds the Knight, unless he sits at a bench; closing always
    // works. (Asleep, waking or getting off, the bench holds control and he is not seated.)
    let can_open = game.vitals.can_control()
        && !spell_locked
        && !game.pickups.kneeling()
        && !game.vitals.needs_death_respawn()
        && game.player.dash_left == 0
        && !game.door.pending()
        && (!game.bench.locks_control() || game.bench.seated());
    let inventory_edge = game.save_ui.menu_edge(inventory, &mut game.inventory_held);
    if (inventory_edge || (map_shortcut && !ui_consumed && !game.save_ui.modal()))
        && (game.paused || can_open)
        && !owned_by_panel
        && !dialogue::open()
        && !game.shop_screen.open
        && !game.quitting
    {
        game.paused = !game.paused;
        ui_consumed = true;
        if game.paused {
            crate::inventory::set_wallet(game.geo.wallet());
            game.pause_menu.enter_inventory(pad.bits(), map_shortcut);
        } else {
            game.player.was_jump = pad.is_held(button::CROSS);
        }
    }
    if game.paused && !game.quitting {
        pause_tick(game, r, pad);
    }
    if game.paused
        || (dialogue::other_panel_open() && !dialogue::npc_motion().is_some_and(|(dir, _)| dir != 0))
        || game.shop_screen.open
        || (game.door.pending() && !game.door.entering())
        || game.vitals.dead
        || !game.vitals.can_control()
        || game.focus.locks_control()
    {
        audio::stop_footsteps();
    }
    crate::hud::set_shown(game.settings.hud);
    crate::camera::set_shake(game.settings.shake);
    game.settings
        .cheats
        .maintain(&mut game.vitals, VITAL_PARAMS);
    cheats::publish(game.settings.cheats);
    // StartSoulLimiter lowers maxMP itself while a Shade is owed (`hero_params` composes it).
    hero_params::set_soul_limited(game.shade.soul_limited());
    game.vitals.soul = game.vitals.soul.min(game.settings.cheats.params().max_soul);
    unsafe {
        HK_PAUSED = u32::from(game.paused);
        HK_PAUSE_CONTROLS = u32::from(game.paused && game.pause_menu.controls);
        HK_PAUSE_OPTIONS = u32::from(game.paused && game.pause_menu.options);
        HK_OPTIONS = u32::from(game.settings.master)
            | u32::from(game.settings.shake) << 8
            | u32::from(game.settings.hud) << 9
            | u32::from(game.settings.brightness as u8) << 16;
        HK_SFX_LEVEL = game.settings.sfx as u32;
        HK_AMBIENCE_LEVEL = game.settings.ambience as u32;
    }
    ui_consumed
}

/// Whether a menu, panel or prompt reads the pad this tick: the pause menu,
/// a conversation, lore tablet, map, the shop and the bench's save prompt,
/// including the hold each keeps until its closing press is released. The
/// Knight then reads the pad as polled too (input::hero_latency is for play).
pub fn menu_reads_pad(game: &Game) -> bool {
    game.paused
        || dialogue::open()
        || dialogue::consumes_actions()
        || game.shop_screen.consumes_actions()
        || game.save_ui.modal()
}

/// The Cheats page's Reset session row, confirmed: the development reset, read from the disc as a
/// code module (host/code_modules.py `dev_reset`), run, and evicted. Only a test disc has the row
/// (pause.rs `reset_row`). The read is bracketed like a scene load, so the polls it holds up are
/// dropped and not missed. Returns the simulation clock to resume from, the Knight's edge
/// detectors seeded from the buttons held at its end.
#[inline(never)]
pub fn reset_session(game: &mut Game, target: &mut Option<usize>, sim_clock: u32) -> u32 {
    crate::hit_stop::reset();
    game.death_hold = 0;
    input::begin_scene_load(sim_clock);
    disc::begin_load();
    if pause::reset_row() && modules::install_on_demand(modules::DEV_RESET) {
        debug_reset(game, target);
        modules::evict_boot(modules::DEV_RESET);
    }
    disc::end_load();
    let now = input::end_scene_load();
    input::seed_latency();
    let held = ButtonState::from_bits(input::held_buttons());
    game.player.was_jump = held.is_held(button::CROSS);
    game.start_held = held.is_held(button::START);
    game.inventory_held = held.is_held(input::bind::INVENTORY);
    now
}

/// The development reset (`reset_session`): back to the new-game spawn with every counter the
/// route tables read cleared. A code module: never call it but through `reset_session`.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn debug_reset(game: &mut Game, target: &mut Option<usize>) {
    game.geo.reset(geo::GEO_PARAMS);
    unsafe {
        HK_GEO_LOST = 0;
    }
    game.life.reset();
    game.door.reset();
    battle_gates::reset();
    music::boss(false);
    title_card::reset();
    blocker_roller::reset();
    dialogue::reset();
    script::reset();
    persist::reset();
    game.state = world::State::new();
    game.reveals = reveal_masks::State::new();
    game.enemies = enemies::EnemyWorld::new();
    game.pusher = enemies::Pusher::OFF;
    game.shade.leave_scene();
    game.vitals = game.settings.cheats.new_vitals(VITAL_PARAMS);
    thorns_reset();
    womb::reset();
    // The pool is resident rather than a field of the world state, so replacing
    // that state no longer empties it. Same clearing, now said out loud.
    world::particles::reset();
    audio::reset_movement();
    game.player = Player::spawn(SPAWN.0, SPAWN.1);
    game.safe = (SPAWN.0, SPAWN.1, 0);
    game.safe_facing = 1;
    game.nail = Nail::new();
    game.nail_response = hk_sim::NailResponse::new();
    game.thunk = hk_sim::terrain_thunk::TerrainThunk::new();
    game.focus.interrupt();
    focus_audio::interrupt();
    game.attacks = 0;
    *target = Some(0);
    game.paused = false;
    unsafe {
        HK_BREAK_COUNT = 0;
        HK_DEATHS = 0;
        HK_DEATH_HOLD_TICKS = 0;
        HK_STREAM_ART_LATE = 0;
        HK_POSE_ART_LATE = 0;
        hit_fx::HK_HIT_FX_BURSTS = 0;
        hit_fx::HK_HIT_FX_INFECTED = 0;
        bench::HK_BENCH_WAKES = 0;
        bench::HK_GROUND_WAKES = 0;
        HK_ENEMY_HITS = 0;
        HK_ENEMY_KILLS = 0;
        HK_HAZARD_RESPAWNS = 0;
        HK_FOCUS_STARTED = 0;
        HK_FOCUS_COMPLETED = 0;
        HK_FOCUS_HEALED = 0;
        HK_FOCUS_DRAINED = 0;
        HK_FOCUS_REFUNDED = 0;
    }
    // The boss counters and its live mirror: the actor is gone with the enemy
    // world above, so nothing would otherwise clear what the last fight left.
    unsafe {
        enemies::HK_FK_TRIGGERED = 0;
        enemies::HK_FK_DROPPED = 0;
        enemies::HK_FK_STAGGERS = 0;
        enemies::HK_FK_CONVERSIONS = 0;
        enemies::HK_FK_DEATHS = 0;
        enemies::HK_FK_HP = 0;
        enemies::HK_FK_HEAD_HP = 0;
        enemies::HK_FK_ACTIVE = 0;
        enemies::HK_FK_EXPOSED = 0;
        enemies::HK_FK_STUNNED = 0;
        enemies::HK_FK_ARENA = 0;
        enemies::HK_FK_ACTIVATED = 0;
        enemies::HK_FK_BARRELS = 0;
        enemies::HK_FK_BARRELS_BROKEN = 0;
    }
}

/// Quit to Menu's record: what the Knight has now, and the respawn he would
/// wake at (the last bench, or the new-game spawn before one), as the source's
/// `SaveGame` keeps `respawnScene` and `respawnMarker`. `here` is the scene the
/// Knight is in, whose broken walls the SceneData list takes.
/// The clip slot and age of an NPC in this view or a neighbouring one. While he talks the Knight's side selects Talk
/// Left or Right.
fn npc_pose(scene: usize, room: &Room, npc: &world::Npc, clock: u32, hero_x: i32) -> (usize, u32) {
    if scene == crate::npc_pose::MENDER_SCENE && npc.source_id == crate::npc_pose::MENDER_SOURCE {
        return crate::mender_bug::pose(clock);
    }
    if npc.source_id == grubfather::GRUBFATHER_SOURCE {
        let (slot, age) = grubfather::pose();
        return (slot as usize, age);
    }
    if scene == crate::sly::SLY_SCENE && crate::sly::owns(npc.source_id) {
        return crate::sly::pose(clock);
    }
    if let Some(age) = dialogue::talk_age(npc.source_id, clock) {
        return (if hero_x >= npc.position[0] { 2 } else { 1 }, age);
    }
    standing_pose(room, npc, clock)
}

/// A talking NPC's slot and age outside its conversation: the clip his FSMs last played (npc_pose.rs), or `Idle` on
/// the frame clock.
fn standing_pose(room: &Room, npc: &world::Npc, sim_clock: u32) -> (usize, u32) {
    crate::npc_pose::standing(npc.source_id, sim_clock, |slot| {
        let clip = npc.clip_base as usize + slot;
        (clip < room.counts[4]).then(|| room.clip(clip))
    })
}
fn quit_record(game: &Game, here: usize) -> save::Save {
    let (seat, facing, slot) = game
        .respawn
        .map_or(([SPAWN.0, SPAWN.1], 1, 0), |(_, seat, facing, slot)| (seat, facing, slot));
    save_record(game, here, world::scene_of(slot), seat, facing, slot)
}
/// The Save Game record for a respawn at `seat`: a bench the player chose to
/// save at, or the spell's wake point, where the source saves by itself.
/// `here` is the scene the Knight is in.
fn save_record(
    game: &Game,
    here: usize,
    scene: usize,
    seat: [i32; 2],
    facing: i32,
    region: usize,
) -> save::Save {
    // The charm board, Sly's half and the NPC cursors join PlayerData now; the
    // rest of it was written there as it happened. Likewise the walls and rocks
    // join the SceneData list; the cocoon, the secrets and the arena wrote theirs
    // as it happened.
    crate::player_data::snapshot();
    persist::snapshot(&game.state, game.geo, here);
    save::Save {
        scene: scene as u32,
        seat,
        facing,
        region: region as u32,
        geo: game.geo.wallet(),
        door_hits: game.door.saved_hits(),
        shade: game.shade.record(),
        sequence: 0,
        version: 6,
    }
}
/// `Check Fall`'s `Black`: face right on the ground with `AddMPCharge(100)`.
/// `Set Respawns` follows later in interact. A card write still requires a manual save.
fn wake(game: &mut Game) {
    let [x, y] = shaman::WAKE_AT;
    audio::reset_movement();
    game.player = Player::spawn(x, y);
    // Check Fall calls SetBackOnGround. This is not another landing.
    game.player.grounded = true;
    game.player.facing = 1;
    game.nail = Nail::new();
    game.nail_response = hk_sim::NailResponse::new();
    game.thunk = hk_sim::terrain_thunk::TerrainThunk::new();
    game.focus.interrupt();
    focus_audio::interrupt();
    let hero = hero_params::get(game.settings.cheats);
    game.vitals.add_soul(hero.vitals, hero.reserve, shaman::WAKE_SOUL);
    // He lies where he wakes until he gets up (the source's prostrate Knight).
    game.bench.prone();
}
/// What the camera reads off the Knight: position, body box (the trigger
/// collider), facing and the cState flags CameraTarget tests.
pub fn camera_hero(game: &Game) -> camera::Hero {
    let p = &game.player;
    camera::Hero {
        x: p.x,
        y: p.y,
        body: [
            p.x - PARAMS.half_width,
            p.y + PARAMS.bottom,
            p.x + PARAMS.half_width,
            p.y + PARAMS.top,
        ],
        facing: p.facing,
        dashing: p.dash_left > 0,
        super_dashing: matches!(p.super_dash, hk_sim::SuperDash::Travelling(_)),
        falling: !p.grounded && p.vy < 0 && p.dash_left == 0,
        transitioning: game.door.entering(),
    }
}
/// Thorns of Agony's `Thorn Hit` around the Knight: its four `Hit U/R/D/L` wedges make a disc of about 5.3 units, here one
/// 12-gon of that radius (Q16, Knight-local), centred `THORN_Y` below him.
const THORN_POLYGON: [[i32; 2]; 12] = {
    const R: i32 = 347_341; // 5.3 units
    const C: i32 = 300_806; // R * cos 30
    const S: i32 = 173_670; // R * sin 30
    [[R, 0], [C, S], [S, C], [0, R], [-S, C], [-C, S], [-R, 0], [-C, -S], [-S, -C], [0, -R], [S, -C], [C, -S]]
};
const THORN_Y: i32 = -34_079; // -0.52 units
/// Thorns of Agony's `Thorn Counter` (hk_sim::thorns): the strike still due, if any. Dropped (`thorns_reset`) wherever the
/// Knight's life or scene ends: a death respawn, a hazard respawn, a gate, a session reset.
static mut THORNS: hk_sim::thorns::Counter = hk_sim::thorns::Counter::new();
/// The strike's damage on the tick it lands, else 0; `damage` is the composed `HeroParams::thorns` (0 without the charm).
#[inline(never)]
fn thorns_due(vitals: &hk_sim::Vitals, damage: u16) -> u16 {
    // SAFETY: single-threaded guest; only the simulation tick touches it.
    let counter = unsafe { &mut *core::ptr::addr_of_mut!(THORNS) };
    let strike = counter.tick(vitals, damage);
    // `Counter Start`'s `AudioPlayerOneShotSingle`: `hero_thorn_counter`, from the spell block where it is in SPU.
    if counter.started() {
        scene_sfx::play(scene_sfx::HERO_THORN_COUNTER);
    }
    strike
}
/// Glowing Womb's tick (game/src/womb.rs) with this frame's Knight, terrain and charms: the hit a hatchling lands, if any.
/// `paused` is PlayerData `disablePause` (a conversation holds the Knight).
#[inline(never)]
fn womb_tick(game: &mut Game, r: &world::Region, room: &Room, paused: bool) -> Option<HeroHit> {
    let hero = hero_params::get(game.settings.cheats);
    // Fury of the Fallen at exactly one mask: `OnEnable` adds 5 to the hatchling's damage.
    let fury = hero.fury.0 != 0 && game.vitals.health == hero.fury.2;
    let at_bench = game.bench.at_bench();
    let edge = game.state.edge_reader(r, room);
    let world = womb::World {
        scene: r.scene,
        hero: [game.player.x, game.player.y],
        paused,
        at_bench,
        fury,
        edge_count: room.counts[5],
        edge: &edge,
    };
    womb::tick(hero.womb, &mut game.vitals, &world)
}
/// `Counter Start` plays `Thorn Attack` on the Knight (`StopAnimationControl` until `Counter End`): the parts of the
/// clip's frame at its age while the counter runs and its `art_thorns` pack is resident; elsewhere his own pose stays.
fn thorns_parts() -> Option<core::ops::Range<usize>> {
    // SAFETY: as `thorns_due`.
    let elapsed = unsafe { (*core::ptr::addr_of!(THORNS)).elapsed() }?;
    ability_art::ready(ability_art::THORN_ATTACK).then(|| ability_art::thorn_parts(u32::from(elapsed)))
}
/// Ticks the Knight was held by Thorns of Agony's counter, for the walks.
#[no_mangle]
pub static mut HK_THORN_HELD: u32 = 0;
/// `Counter Start` to `Counter End`: the Knight is held where he is (hk_sim::thorns::Counter::holding).
fn thorns_holding() -> bool {
    // SAFETY: as `thorns_due`.
    unsafe { (*core::ptr::addr_of!(THORNS)).holding() }
}
fn thorns_reset() {
    // SAFETY: as `thorns_due`.
    unsafe { (*core::ptr::addr_of_mut!(THORNS)).reset() }
}
/// Fury of the Fallen's `Fury` FSM (hk_sim::fury): ticked at the start of a simulation tick, so it sees the hits of the
/// tick before, as the FSM's one-frame `Pause` after `HERO DAMAGED` does.
static mut FURY: hk_sim::fury::Fury = hk_sim::fury::Fury::new();
/// Times the charm woke (`Activate`), for the walks.
#[no_mangle]
pub static mut HK_FURY_WAKES: u32 = 0;
#[inline(never)]
fn fury_tick(vitals: &hk_sim::Vitals, fury: (u16, u16, u16)) {
    let at = if fury.0 == 0 { 0 } else { fury.2 };
    // SAFETY: single-threaded guest; only the simulation tick touches it.
    let change = unsafe { (*core::ptr::addr_of_mut!(FURY)).tick(at, vitals.health, vitals.blue_health) };
    if change == Some(hk_sim::fury::Change::Woke) {
        // `Activate`'s `AudioPlayerOneShotSingle`: `hero_fury_charm_burst`, from the spell block where it is in SPU.
        scene_sfx::play(scene_sfx::HERO_FURY_CHARM_BURST);
        unsafe { HK_FURY_WAKES = HK_FURY_WAKES.wrapping_add(1) };
    }
}
/// The swing (`Game::attacks`) a TinkEffect last answered: one answer a swing, as the trigger enters
/// once per swing; the original's own 0.25 s `nextTinkTime` is shorter than the time between swings.
static mut TINK_SWING: u32 = u32::MAX;
/// TinkEffect answers, and the recoils they gave the Knight, for the walks.
#[no_mangle]
pub static mut HK_TINKS: u32 = 0;
#[no_mangle]
pub static mut HK_TINK_RECOILS: u32 = 0;
/// Down slashes that bounced the Knight off a Goam (props.rs `goam_struck`).
#[no_mangle]
pub static mut HK_GOAM_POGOS: u32 = 0;
/// `TinkEffect.OnTriggerEnter2D` for the nail (`Nail Attack`) on spikes, a Goam whose collider is on, a
/// gate or a lift block, by slash `kind` (0 and 1 side, 2 up, 3 down) facing `facing`: the
/// `Block Hit v2` sound (pitch 0.85 to 1.15, scene_sfx::tink), `EnemyKillShake`, the hero's
/// RecoilLeft for a right slash, RecoilRight for a left one and RecoilDown for an up one (a down
/// slash has none; its bounce is NailSlash's), and the `blockEffect` spark turned 0, 90, 180 or
/// 270 degrees by the slash's direction. The spark stands 2 units from the Knight that way, where
/// the Goams' `useNailPosition` puts it; the original puts a spike's at the struck face of its
/// collider instead.
#[inline(never)]
fn tink_answer(game: &mut Game, scene: usize, kind: u16, facing: i32) {
    unsafe {
        if TINK_SWING == game.attacks {
            return;
        }
        TINK_SWING = game.attacks;
        HK_TINKS = HK_TINKS.wrapping_add(1);
    }
    scene_sfx::tink();
    camera::request(camera::Shake::Kill);
    let (turn, dx, dy) = match kind {
        2 => (1, 0, 2 * ONE),
        3 => (3, 0, -2 * ONE),
        _ if facing > 0 => (0, 2 * ONE, 0),
        _ => (2, -2 * ONE, 0),
    };
    fx::raise(scene, fx::TINK | turn, [game.player.x + dx, game.player.y + dy]);
    if kind != 3 && game.vitals.can_control() {
        game.nail_response.contact(
            hero_params::get(game.settings.cheats).nail_response,
            kind,
            facing,
            &mut game.player,
        );
        unsafe {
            HK_TINK_RECOILS = HK_TINK_RECOILS.wrapping_add(1);
        }
    }
}
/// The FSM `Slash Reaction` of Greenpath's thorns: `enemy_damage` at pitch 0.7 to 1 and the bits, streak and grass of
/// `fx::THORN`, 1.62 units past the slash to a side, 1.1 above it, 1.26 below. It listens again 0.25 s later, longer than
/// a slash lasts, so once a swing.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn thorn_answer(game: &mut Game, scene: usize, kind: u16, facing: i32) {
    unsafe {
        if TINK_SWING == game.attacks {
            return;
        }
        TINK_SWING = game.attacks;
    }
    audio::thorn_hit();
    // The slash objects' own places about the Knight, then the reaction's offset.
    let (turn, dx, dy) = match kind {
        2 => (1, 0, 179 * ONE / 100),
        3 => (3, facing * 16 * ONE / 100, -285 * ONE / 100),
        _ if facing > 0 => (0, 162 * ONE / 100, -41 * ONE / 100),
        _ => (2, -162 * ONE / 100, -41 * ONE / 100),
    };
    fx::raise(scene, fx::THORN | turn, [game.player.x + dx, game.player.y + dy]);
}
/// UPDATE: one simulation tick that the player's input drives. Death and the
/// hazard respawn take the tick instead when they are owed one.
/// `PlayerDead` once the hold is over: the Shade, the semi-persistent reset and the respawn at the last bench.
/// Once per death, so out of line and compiled for size (the dev 8 MiB fit, 12-05): `simulate` runs it
/// from the one tick that starts the respawn load.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn death_respawn(game: &mut Game, r: &world::Region, target: &mut Option<usize>) {
    game.death_hold = 0;
    hit_fx::clear();
    crate::hurt_fx::clear();
    ability_fx::clear();
    // The screen is already black; the load carries on from there (exit_fade.rs).
    exit_fade::arm(255, 1);
    // A fight lost ends its XA song (faded since the killing blow); the arena resets for the
    // next try, and the respawn scene's music is applied afresh.
    music::boss(false);
    music::respawn();
    dialogue::reload_scene();
    // Hero Death Anim: Remove Geo moves the wallet into the pool the
    // Shade carries and Set Shade records where and how strong it is.
    // The source also saves here; this port never writes the card on
    // its own, so the Shade reaches it at the next bench the player
    // chooses to save at.
    let params = game.settings.cheats.params();
    // `Set Shade` copies `fireballLevel` and `Check MP` sets `shadeMP` to one cast plus
    // one per 33 SOUL of `MPReserveMax` (0 to 132; any other value leaves it as it was).
    {
        let pd = crate::player_data::store();
        let reserve = i32::from(crate::shop::soul_reserve());
        if reserve % 33 == 0 && (0..=132).contains(&reserve) {
            pd.set(crate::player_data::SHADE_MP, 1 + reserve / 33);
        }
        pd.set(
            crate::player_data::SHADE_FIREBALL_LEVEL,
            i32::from(persist::level(persist::FIREBALL_LEVEL)),
        );
    }
    // Resolve before the respawn gate replaces the dying scene's metadata.
    let death = [game.player.x, game.player.y];
    let position = world::shade_spawn(r.scene, death, persist::player(persist::HAS_DASH));
    game.shade.record_death(
        r.scene,
        position,
        shade::death_health(params.max_health, params.nail_damage),
        game.geo.wallet(),
    );
    unsafe {
        HK_GEO_LOST = HK_GEO_LOST.saturating_add(game.geo.death());
    }
    game.geo.leave_scene(r.scene, geo::GEO_PARAMS);
    game.geo.reset_enemies(r.scene);
    // `GameManager.PlayerDead` resets every semi-persistent item: the soul
    // totems refill and the enemies killed this life are back.
    persist::reset_semi_persistent();
    game.life.reset();
    game.props.leave();
    game.pickups.leave();
    if !game.door.opened() {
        game.door.reset();
    }
    blocker_roller::reset();
    dialogue::cancel();
    game.state.reset_scene(r.scene);
    game.reveals.reset_scene(r.scene);
    game.enemies.reset_scene(r.scene);
    game.pusher = enemies::Pusher::OFF;
    runner_audio::reset();
    game.vitals = game.settings.cheats.new_vitals(VITAL_PARAMS);
    // `MaxHealth` -> `UpdateBlueHealth`: the worn Lifeblood charms' masks.
    game.vitals.add_blue_health(charms::blue_health());
    thorns_reset();
    womb::reset();
    // Respawn at the last bench (standing at its seat) or the new-game spawn.
    let (spawn, facing, slot) = game
        .respawn
        .map_or(((SPAWN.0, SPAWN.1), 1, 0), |(_, seat, facing, slot)| {
            ((seat[0], seat[1]), facing, slot)
        });
    audio::reset_movement();
    game.player = Player::spawn(spawn.0, spawn.1);
    game.player.facing = facing;
    game.safe = (spawn.0, spawn.1, slot);
    game.safe_facing = facing;
    game.safe_on_landing = false;
    game.bench.reset();
    // A bench respawn wakes asleep on the bench (Bench Control's `Init Resting`); the new-game
    // spawn gets up from the ground (`HeroController.Respawn`'s `Wake Up Ground`).
    // A RespawnTrigger of type 0 (`port.respawnOnGround`) wakes him on the ground at its marker.
    game.bench.respawn(
        game.respawn.is_some() && !crate::player_data::store().flag(crate::player_data::PORT_RESPAWN_ON_GROUND),
    );
    game.nail = Nail::new();
    game.nail_response = hk_sim::NailResponse::new();
    game.thunk = hk_sim::terrain_thunk::TerrainThunk::new();
    game.focus.interrupt();
    focus_audio::interrupt();
    *target = Some(slot);
    // The load that starts now reads what the scene carries: the respawn clips go with it.
    #[cfg(not(test))]
    game.carry_streamed_art(r.scene);
}

/// `DieFromHazard` (spikes 2, acid 3): the renderer goes off and `Knight Spike Death` or `Knight Acid Death` plays where
/// he was touched, each with a `FreezeMoment(1)`. Its AverageShake and `hero_damage` are the hit's own.
#[cfg_attr(not(test), optimize(size))]
fn hazard_death(scene: usize, kind: u8, at: [i32; 2]) {
    crate::hit_stop::freeze_moment(1);
    crate::fx::raise(scene, crate::fx::HAZARD_DEATH | usize::from(kind), at);
    if kind == 3 {
        scene_sfx::play(scene_sfx::ACID_SPLASH);
    }
}

/// A hazard respawn (spikes, acid): the Knight back at the last safe ground. Rare, out of line and at size,
/// as `death_respawn`.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn hazard_respawn(game: &mut Game, target: &mut Option<usize>) {
    game.death_hold = 0;
    dialogue::cancel();
    unsafe {
        HK_HAZARD_RESPAWNS += 1;
    }
    audio::reset_movement();
    game.player = Player::spawn(game.safe.0, game.safe.1);
    game.player.facing = game.safe_facing;
    // The hazard wake clip owns control until its final standing frame.
    game.bench.hazard_wake();
    game.door.end_drop();
    game.nail = Nail::new();
    game.nail_response = hk_sim::NailResponse::new();
    game.thunk = hk_sim::terrain_thunk::TerrainThunk::new();
    game.focus.interrupt();
    focus_audio::interrupt();
    game.vitals
        .finish_hazard_respawn(game.settings.cheats.params());
    // A strike due when the hazard hit is not struck after the respawn.
    thorns_reset();
    // `HAZARD RELOAD` recycles the hatchlings.
    womb::hazard_reload();
    *target = Some(game.safe.2);
}

/// `Grub Control`'s AudioPlayRandom tables (level39 FSM 4852), by `props::GRUB_CRY`, `GRUB_ALERT`,
/// `GRUB_SAD` and `GRUB_LEAVE`, followed by Dig's one-shot (sharedassets39.assets:18).
static GRUB_SOUNDS: [&[scene_sfx::Sfx]; 5] = [
    &[
        scene_sfx::GRUB_SAD_IDLE_01,
        scene_sfx::GRUB_SAD_IDLE_02,
        scene_sfx::GRUB_SAD_IDLE_03,
        scene_sfx::GRUB_SAD_IDLE_04,
    ],
    &[scene_sfx::GRUB_ALERT, scene_sfx::GRUB_IDLE_OR_LOOK_1, scene_sfx::GRUB_IDLE_OR_LOOK_2],
    &[scene_sfx::GRUB_SAD_1, scene_sfx::GRUB_SAD_2, scene_sfx::GRUB_SAD_3],
    &[scene_sfx::GRUB_FREE_1, scene_sfx::GRUB_FREE_2],
    &[scene_sfx::GRUB_BURROW],
];

/// What the living Knight's half of a tick hands on to the half he shares with a dead one.
struct Acting {
    door_exit: bool,
    read_consumes: bool,
    locked: bool,
    /// His steering, and whether he attacked, jumped or dashed: the camera's look input.
    dir: i32,
    reset_look: bool,
}
/// The view lookup cache for the spat Roller's terrain, as each placed actor keeps its own.
static mut ROLLER_LOCATED: disc::Located = disc::Located::NONE;
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn simulate(
    game: &mut Game,
    r: &world::Region,
    room: &Room,
    cache: &disc::Cache,
    meta_region: usize,
    (pad, current): (ButtonState, ButtonState),
    target: &mut Option<usize>,
    spatial_target: &mut bool,
) {
    battle_gates::tick();
    game.pickups.tick_chests(|chest| spawn_chest_items(game.geo, r.scene, chest));
    hit_fx::tick(room.counts[5], game.state.edge_reader(r, room));
    fury_tick(&game.vitals, hero_params::get(game.settings.cheats).fury);
    hit_fx::shell_step([game.player.x, game.player.y], crate::hud::shell_break_ended());
    crate::hud::tick(game.vitals.health, game.vitals.soul, game.geo.wallet(), game.vitals.blocker_hits, game.focus.focusing());
    crate::hurt_fx::tick(game.vitals.health, game.vitals.blue_health, game.vitals.dead, [game.player.x, game.player.y]);
    crate::low_health::tick(game.vitals.health, game.vitals.blue_health);
    ability_fx::tick();
    drip::tick(r.scene);
    hot_spring::tick(r.scene, game);
    // What the enemies see is the camera as the previous tick left it: in the
    // original their FSMs run in Update and read the camera transform its
    // LateUpdate moved the frame before. Ours moves in this tick's camera step
    // below, after the hero, before the enemies, so read it here. A simulation
    // fact, not the drawn view's: it must not depend on how often frames draw.
    let camera = game.camera.position();
    if let Some(mut e) = game.exit.take() {
        e.age += 1;
        if e.dir != 0 {
            // HeroController exit: run on through a side gate at RUN_SPEED.
            let p = &mut game.player;
            p.x += e.dir * (great_door::ENTRY.speed / 60);
            p.facing = e.dir;
            if p.animation != 1 {
                p.animation = 1;
                p.animation_tick = 0;
            } else {
                p.animation_tick = p.animation_tick.wrapping_add(1);
            }
        } else if !matches!(e.gate.side, world::DOOR | world::ASCEND) {
            // HeroController exit, gravity off: up through a top gate faster each step, on down through a bottom one.
            game.player.y += hk_sim::leave_scene::rise(e.gate.side, game.player.vy, e.age);
        } else {
            // `Door Control` `Enter Anim?`: `Enter` (no admitted door sets `Over Hero`) while the screen fades.
            let p = &mut game.player;
            p.animation = DOOR_CLIP_BASE as u16;
            p.animation_tick = u32::from(e.age - 1);
        }
        if e.age >= EXIT_LIVE_TICKS {
            if e.age < EXIT_FADE_TICKS {
                let shade = ((e.age as u32 * 255) / EXIT_FADE_TICKS as u32) as u8;
                crate::exit_fade::arm(shade, (EXIT_FADE_TICKS - e.age) as u32);
            }
            take_gate(game, r, e.gate, e.door_exit, target);
        } else {
            game.exit = Some(e);
        }
        return;
    }
    game.gate_cooldown = game.gate_cooldown.saturating_sub(1);
    if game.ascent_wait != 0 && !game.door.entering() {
        game.ascent_wait -= 1;
    }
    game.scene_ticks = game.scene_ticks.saturating_add(1);
    if core::mem::take(&mut game.wake) {
        wake(game);
    }
    game.state.tick();
    game.state.tick_debris(r, room);
    presentation::checkpoint();
    // `HERO DAMAGED`, from the last tick's hit: no cast outlives one, however he comes back from it.
    if !game.vitals.can_control() {
        game.cast.interrupt();
    }
    // Dead or in a hazard's death he does nothing, but the world goes on around him once the hit stop is over, until the
    // respawn. No attack of his is left in it and his body is out of its reach, so nothing is struck, paid for or recorded.
    let living = !game.vitals.dead && !game.vitals.hazard_pending;
    let respawns = game.vitals.needs_death_respawn() || game.vitals.hazard_pending;
    let respawning = respawns && game.death_hold >= DEATH_HOLD_TICKS;
    if respawning {
        if game.vitals.needs_death_respawn() {
            death_respawn(game, r, target);
        } else {
            hazard_respawn(game, target);
        }
    } else if respawns {
        // The camera has faded out and `PlayerDead` (0.8 s before `ReadyForRespawn`) or `PlayerDeadFromHazard` (which
        // fades at once, 0.8 s before `HazardRespawn`) waits.
        game.death_hold += 1;
        unsafe {
            HK_DEATH_HOLD_TICKS += u32::from(game.vitals.needs_death_respawn());
        }
    }
    scene_sfx::tick();
    let mut attacks = HeroAttacks::new();
    let acting = if living {
        let door_exit = game.door.tick(r.scene);
        // Both inspect templates own control until END INSPECT, including
        // the Cloak's Big Get Flash and its ability card.
        let pickup_locked = game.pickups.kneeling();
        let read_consumes = pickup_locked || game.bench.recovering() || dialogue::consumes_actions() || game.shop_screen.consumes_actions();
        // Hornet's RelinquishControl makes CanInput false in both CanCast
        // and CanFocus. Keep sampling the buttons through the lock so an
        // R1 held across RegainControl cannot look like a new press.
        #[cfg(feature = "hornet")]
        let encounter_locked = enemies::hero_locked();
        #[cfg(not(feature = "hornet"))]
        let encounter_locked = false;
        // Source Spell Control: the cast button waits Button Down Time
        // for a release. Let go inside that and it casts; keep holding
        // and the Focus starts instead. One button, two moves.
        let cast_button =
            pad.is_held(input::bind::CAST) && !read_consumes && game.vitals.can_control();
        let cast_blocked =
            !game.vitals.can_control() || game.door.pending() || read_consumes
                || dialogue::prevents_cast() || shaman::prevents_cast() || thorns_holding();
        game.cast.has_fireball =
            game.settings.cheats.spell || persist::level(persist::FIREBALL_LEVEL) > 0;
        // Dive and Wraiths: a level above 1 plays as level 1 (host/spells.py).
        game.cast.has_quake =
            game.settings.cheats.quake || persist::level(persist::QUAKE_LEVEL) > 0;
        game.cast.has_scream =
            game.settings.cheats.scream || persist::level(persist::SCREAM_LEVEL) > 0;
        game.cast.aim = i8::from(pad.is_held(button::UP)) - i8::from(pad.is_held(button::DOWN));
        let was_antic = game.cast.phase == hk_sim::CastPhase::Antic;
        let hero = hero_params::get(game.settings.cheats);
        // `Vessel Drain` tops the vessel up from the reserve; a spend below restarts its pause.
        game.vitals.drain_reserve(hero.vitals);
        let soul_before = game.vitals.soul;
        // A Dive or Wraiths already running goes on before anything new is cast.
        match game.player.spell_tick(&QUAKE_PARAMS, &SCREAM_PARAMS) {
            hk_sim::SpellCue::None => {}
            cue => {
                // `TakeMP` in `Level Check 2` and `Scream Burst 1`: the same `MP Cost`.
                game.vitals.soul = game.vitals.soul.saturating_sub(hero.fireball.cost);
                if cue == hk_sim::SpellCue::Burst {
                    // `Scream Burst 1`'s `HERO CAST SPELL` broadcast.
                    unsafe { enemies::HERO_CAST_SPELL = true }
                    camera::request(camera::Shake::Big);
                    // `hero_scream_spell` began with the antic; the cast sound stands in where it cannot.
                    if !scene_sfx::spell_ready() {
                        ability_sound(audio::FIREBALL);
                    }
                    ability_fx::scream(&game.player);
                }
            }
        }
        game.cast.tick_buttons(
            hero.fireball,
            FIREBALL_ANTIC_TICKS,
            FIREBALL_CAST_TICKS,
            cast_button,
            pad.is_held(input::bind::QUICK_CAST) && !read_consumes && game.vitals.can_control(),
            &mut game.vitals.soul,
            &game.player,
            cast_blocked,
            game.focus.locks_control() || encounter_locked,
        );
        if let Some(choice) = game.cast.take_chosen() {
            // RelinquishControl: no bounce carries into the spell.
            game.nail_response = hk_sim::NailResponse::new();
            // `Quake Antic`'s and `Scream Antic1`'s AudioPlay.
            if choice == hk_sim::Choice::Quake {
                game.player.start_quake(&QUAKE_PARAMS);
                // `Quake Antic`'s EnemyKillShake.
                camera::request(camera::Shake::Kill);
                scene_sfx::play(scene_sfx::HERO_QUAKE_SPELL_PREPARE);
                unsafe { HK_SPELL_QUAKES = HK_SPELL_QUAKES.wrapping_add(1) }
            } else {
                game.player.start_scream();
                scene_sfx::play(scene_sfx::HERO_SCREAM_SPELL);
                unsafe { HK_SPELL_SCREAMS = HK_SPELL_SCREAMS.wrapping_add(1) }
            }
        }
        // `Fireball Top`'s `Cast Left`/`Cast Right` play the cast as the ball leaves.
        if was_antic && game.cast.phase == hk_sim::CastPhase::Recoil {
            // `Fireball Recoil`'s `HERO CAST SPELL` broadcast (the source sends it once `Fireball 1`'s
            // clip has run, a few frames after the ball leaves; the port sends it as the ball leaves).
            unsafe { enemies::HERO_CAST_SPELL = true }
            ability_sound(audio::FIREBALL);
            ability_fx::cast(&game.player);
        }
        let focus_events = game.focus.step_after_tap(
            hero.focus,
            hero.vitals,
            hk_sim::FocusInput {
                held: cast_button
                    && game.cast.held_past_tap(hero.fireball)
                    && !game.cast.locks_control(),
                // CanFocus wants cState.onGround, which a hard landing leaves false.
                grounded: game.player.grounded && !game.player.hard_landing(),
                can_start: game.vitals.can_control()
                    && !encounter_locked
                    // A dash begun during Button Down Time can still follow a slope.
                    && game.player.dash_left == 0
                    && !game.player.casting()
                    && !game.door.pending()
                    && !thorns_holding()
                    && (!game.nail.active || game.nail.age >= hero.focus.attack_recovery_ticks),
            },
            &mut game.vitals,
        );
        focus_audio::tick(&game.focus, focus_events);
        // `TakeMP` for a spell and each Focus drain step send `MP DRAIN` on to the reserve.
        if game.vitals.soul < soul_before || focus_events.drained > 0 {
            game.vitals.soul_spent();
        }
        if focus_fx::tick(
            game.focus.lines_active(),
            focus_events.completed,
            game.vitals.soul as u16,
            hero.focus.cost as u16,
            game.vitals.health >= hero.vitals.max_health,
        ) {
            ability_sound(audio::FOCUS_READY);
            world::particles::pool().spawn_break_at(
                r.scene,
                focus_fx::MOTES_OWNER,
                [game.player.x, game.player.y],
            );
        }
        // Dust L and Dust R at the Knight's feet, in world space, while Focus runs.
        if focus_fx::dust_due() {
            world::particles::pool().spawn_break_at(
                r.scene,
                focus_fx::DUST_OWNER,
                [game.player.x, game.player.y],
            );
        }
        game.settings
            .cheats
            .maintain(&mut game.vitals, VITAL_PARAMS);
        unsafe {
            HK_FOCUS_STARTED += u32::from(focus_events.started);
            HK_FOCUS_COMPLETED += u32::from(focus_events.completed);
            HK_FOCUS_HEALED += u32::from(focus_events.healed);
            HK_FOCUS_DRAINED += u32::from(focus_events.drained);
            HK_FOCUS_REFUNDED += u32::from(focus_events.refunded);
        }
        if focus_events.started {
            game.nail = Nail::new();
            game.nail_response = hk_sim::NailResponse::new();
            game.thunk = hk_sim::terrain_thunk::TerrainThunk::new();
            game.player.vy = 0;
            game.player.jumping = false;
        }
        // Copied out because the closure below would otherwise hold a borrow of
        // the state struct across every mutation in the rest of the tick.
        let prev_pad = game.prev_pad;
        let pressed = |b: u16| pad.is_held(b) && !prev_pad.is_held(b);
        // The Knight's own one-shots follow the state edges of this tick, the
        // dash and Crystal Heart inputs below included.
        let before = game.player;
        game.player.has_dash = game.settings.cheats.dash || persist::player(persist::HAS_DASH);
        game.player.has_walljump =
            game.settings.cheats.claw || persist::player(persist::HAS_WALLJUMP);
        game.player.has_double_jump =
            game.settings.cheats.wings || persist::player(persist::HAS_DOUBLE_JUMP);
        game.player.has_super_dash =
            game.settings.cheats.heart || persist::player(persist::HAS_SUPER_DASH);
        game.player.has_shade_cloak =
            game.settings.cheats.cloak || persist::player(persist::HAS_SHADOW_DASH);
        game.player.super_dash_input(
            PARAMS,
            pad.is_held(input::bind::SUPER_DASH)
                && game.vitals.can_control()
                && !locked_for_dash(&game.focus, &game.door, &game.bench)
                && !game.player.hard_landing()
                && !thorns_holding(),
        );
        // Dashmaster's `DASH_COOLDOWN_CH` is armed here.
        game.player.dash_input(
            hero_params::get(game.settings.cheats).movement(PARAMS, game.player.grounded),
            pad.is_held(input::bind::DASH)
                && !pickup_locked
                && game.vitals.can_control()
                && !locked_for_dash(&game.focus, &game.door, &game.bench)
                && !game.player.hard_landing()
                && !thorns_holding(),
        );
        // The seated prompt owns input while it is up, so the bench
        // neither reads a leave press nor starts another rest.
        if game.save_after_card && !title_card::up() {
            game.save_after_card = false;
            game.save_ui.ask();
        }
        let asking = game.save_ui.modal() || game.save_after_card;
        let edges = save_ui::Edges {
            up: pressed(button::UP),
            down: pressed(button::DOWN),
            cross: pressed(button::CROSS),
            circle: pressed(button::CIRCLE),
        };
        let prompt = game.save_ui;
        let agreed = game.save_ui.step(edges).is_some();
        // The bench's "Save game?" answers with the menu clips: a row move is a select, a
        // choice (Yes, No, or closing a failure) a submit.
        match (prompt, game.save_ui) {
            (save_ui::Ui::Ask(a), save_ui::Ui::Ask(b)) | (save_ui::Ui::Format(a), save_ui::Ui::Format(b))
                if a != b =>
            {
                audio::ui_select()
            }
            (save_ui::Ui::Ask(_) | save_ui::Ui::Format(_) | save_ui::Ui::Failed(_), now)
                if now != prompt =>
            {
                audio::ui_confirm()
            }
            _ => {}
        }
        if agreed {
            let stand = [game.bench.seat()[0], game.player.y];
            game.save_requested = Some(save_record(
                game,
                r.scene,
                r.scene,
                stand,
                game.player.facing,
                game.region_id,
            ));
        }
        let bench_events = {
            let hero_body = [
                game.player.x - PARAMS.half_width,
                game.player.y + PARAMS.bottom,
                game.player.x + PARAMS.half_width,
                game.player.y + PARAMS.top,
            ];
            let free = !(game.focus.locks_control()
                || dialogue::open()
                || game.door.pending()
                || read_consumes
                || asking)
                && game.vitals.can_control()
                && !game.player.hard_landing()
                && !game.player.casting()
                && !game.nail.active;
            let leave = !asking
                && [
                    button::CROSS,
                    button::SQUARE,
                    button::LEFT,
                    button::RIGHT,
                    button::UP,
                    button::DOWN,
                ]
                .iter()
                .any(|&b| pressed(b));
            let grounded = game.player.grounded;
            let turn = i32::from(pressed(button::RIGHT)) - i32::from(pressed(button::LEFT));
            game.bench.tick(
                r,
                hero_body,
                &mut game.player,
                grounded,
                free,
                !asking && pressed(button::UP),
                leave,
                turn,
                game_map::open(),
            )
        };
        // `Charm Equip Msg`'s `Up` ends on a direction or jump press; `Charm Msg Down` 1 s after the Knight gets up.
        if bench_events.got_up {
            crate::hud_msg::end_in(crate::hud_msg::CENTRE, 60);
        }
        if [button::UP, button::DOWN, button::LEFT, button::RIGHT, button::CROSS].iter().any(|&b| pressed(b)) {
            crate::hud_msg::end_in(crate::hud_msg::CENTRE, 0);
        }
        if bench_events.sat {
            game.vitals.restore_shell();
            scene_sfx::play(scene_sfx::BENCH_REST);
        }
        // Rest updates at Save Game. A bench respawn also charts newly
        // explored rooms at Startle, without resting or prompting a save.
        if bench_events.rest || bench_events.woke {
            // The bench updates the map with the quill (`Update Map`: UpdateGameMap, then Map Update Msg if a room
            // joined it; its `Set` always takes `Unseen`, the large board, for 3 s, and plays ui_map_update).
            if game_map::update_game_map() {
                if bench_events.rest {
                    game.bench.update_map();
                }
                crate::hud_msg::show(crate::hud_msg::CORNER, crate::hud_msg::corner(crate::mapper::MAP_UPDATED, 44, 180, crate::hud_msg::UPDATE), 0);
                scene_sfx::voice_one(scene_sfx::UI_MAP_UPDATE);
            }
        }
        if bench_events.rest {
            // Resting resets every semi-persistent item: the totems and cocoons refill
            // and the enemies killed since are back.
            persist::reset_semi_persistent();
            // Rest Burst: HERO REVIVED and the respawn marker, then ask.
            // The source saves here without asking; this port never
            // writes the card unless the player says so.
            game.vitals
                .rest_at_bench(game.settings.cheats.params(), charms::blue_health());
            // Sitting keeps the Knight's floor y; the source seat y is the sprite's, and a
            // body spawned there starts inside the floor and falls through it.
            let stand = [game.bench.seat()[0], game.player.y];
            game.respawn = Some((r.scene, stand, game.player.facing, game.region_id));
            crate::player_data::store().put(crate::player_data::PORT_RESPAWN_ON_GROUND, false);
            // `Charm Prompt?`: once a charm is owned, the first rest raises `Charm Equip Msg` (CHARM_REMINDER, without
            // its button info) at y 2.77 on the HUD; its 4.5 s `Up`. Centred: the prefab's x is off the 4:3 view.
            let store = crate::player_data::store();
            if crate::shop::charms_owned(charms::state()) > 0 && !store.flag(crate::player_data::CHARM_BENCH_MSG) {
                store.put(crate::player_data::CHARM_BENCH_MSG, true);
                let msg = crate::hud_msg::Msg { line: charms::BENCH_REMINDER, x: 160, y: 81 - 18, hold: 270, board: 0 };
                crate::hud_msg::show(crate::hud_msg::CENTRE, msg, 0);
            }
            // A title card that is up fades out quickly first (the source's fadeOutTimeFast,
            // which its Area Title Control runs when a conversation starts); the prompt follows.
            if title_card::up() {
                title_card::quick_out();
                game.save_after_card = true;
            } else {
                game.save_ui.ask();
            }
        }
        let other_lock = game.focus.locks_control()
            || dialogue::other_panel_open()
            || game.shop_screen.open
            || game.door.pending()
            || game.bench.locks_control()
            || game.save_ui.modal()
            || game.cast.locks_control()
            || game.player.casting()
            || game.pickups.kneeling()
            // `Update` skips LookForInput in `hard_landing`, and CanJump, CanAttack and CanDash
            // refuse the state: no steering, jump, dash or strike until the timer runs out.
            || game.player.hard_landing()
            // Thorns of Agony's `Counter Start` relinquishes control until `Counter End`.
            || thorns_holding();
        let map_open = game_map::open();
        let locked = other_lock || map_open;
        // Take Control: the Dream Nail owns the Knight from Start to End.
        game.dream.has_dream_nail =
            game.settings.cheats.dream || persist::player(persist::HAS_DREAM_NAIL);
        game.dream.tick(
            DREAM_NAIL_PARAMS,
            pad.is_held(input::bind::DREAM_NAIL) && game.vitals.can_control(),
            &game.player,
            locked,
        );
        let locked = locked || game.dream.locks_control();
        let npc_motion = game.pickups.approach
            .map(|walk| (walk.direction(), walk.facing()))
            .or_else(dialogue::npc_motion);
        let axis = i32::from(pad.is_held(button::RIGHT)) - i32::from(pad.is_held(button::LEFT));
        // Keep the action lock (including jump and dash). Only the map FSM
        // can request a horizontal step through the normal terrain sweep.
        let map_dir = if map_open
            && !other_lock
            && game.vitals.can_control()
            && game.player.grounded
            && game.player.dash_left == 0
            && !game.dream.locks_control()
        {
            game_map::walk(axis, game.player.facing)
        } else {
            0
        };
        let dir = if game.door.entering() {
            game.door.forced_direction()
        } else if let Some((direction, facing)) = npc_motion {
            game.player.facing = facing;
            direction
        } else if locked {
            map_dir
        } else {
            game.player.movement_axis(
                PARAMS, axis, current.is_held(button::RIGHT), current.is_held(button::LEFT),
            )
        };
        let was_grounded = game.player.grounded;
        let hard_locked = game.player.hard_landing();
        let jump = !locked && !read_consumes && pad.is_held(button::CROSS);
        let could_jump = was_grounded
            && !game.player.was_jump
            && jump
            && game.vitals.can_control()
            && game.nail_response.bounce_left == 0;
        // `Lift Control` runs before the Knight moves: a lift that carries him (`HeroPlatformStick`) moves him by
        // its own step, and its box is in the terrain his step meets (game/src/lift.rs).
        lift::step(&mut game.player, PARAMS);
        let mut lift_edges = [[0; 4]; lift::EDGES];
        let lift_count = lift::edges(&mut lift_edges);
        if game.door.drop_starts() {
            game.player.vy = -12 * ONE;
        }
        if game.door.apply_entry(&mut game.player) {
            // Source entry owns position/animation while input is locked.
        } else if shaman::hold_hero(&mut game.player, pad.is_held(button::CROSS)) {
            // Only the separate cutscene actor is subject to gravity.
        } else if thorns_holding() {
            // `Thorn Counter`: `SetPosition` and a zero `SetVelocity2d` every frame and no gravity, so not even a
            // recoil moves him until `Counter End`.
            game.player.vy = 0;
            game.player.jumping = false;
            game.player.was_jump = pad.is_held(button::CROSS);
            unsafe { HK_THORN_HELD = HK_THORN_HELD.wrapping_add(1) };
        } else if game.bench.locks_control() {
            // Seated or getting off: the bench owns position and animation.
            game.player.grounded = true;
            game.player.jumping = false;
            game.player.was_jump = pad.is_held(button::CROSS);
        } else if game.pickups.kneeling()
            && game.pickups.approach.is_none()
            && game.player.grounded
            && game.vitals.recoil_velocity(VITAL_PARAMS).is_none()
        {
            // Kneeling to a shiny: `Hero Down` stops the Knight where he stands.
            // A hit during the Cloak flash can still leave him airborne.
            game.player.jumping = false;
            game.player.was_jump = pad.is_held(button::CROSS);
        } else if let Some((vx, vy)) = game.vitals.recoil_velocity(VITAL_PARAMS) {
            // A hit takes the Knight out of `hard_landing` (his state becomes no_input).
            game.player.end_hard_landing();
            let mut p = PARAMS;
            p.speed = vx.abs();
            p.gravity = 0;
            game.player.vy = vy;
            game.player.jumping = false;
            let (count, edge) = game.state.knight_reader(r, room, &lift_edges[..lift_count]);
            game.player.step(p, vx.signum(), false, count, &edge);
            game.player.facing = -game.vitals.recoil_direction;
        } else {
            if could_jump {
                audio::jump();
            }
            // A bottom entry's drop carries the source's entry speed, not RUN_SPEED.
            // `Move` reads Sprintmaster on the ground only, as the step begins.
            let hero = hero_params::get(game.settings.cheats);
            let params = if map_dir != 0 && npc_motion.is_none() && !game.door.entering() {
                hk_sim::Params { speed: game_map::WALK_SPEED, ..PARAMS }
            } else if npc_motion.is_some() && !game.door.entering() {
                hk_sim::Params { speed: dialogue::NPC_WALK_SPEED, ..PARAMS }
            } else if game.door.dropping() {
                hk_sim::Params {
                    speed: great_door::ENTER_HOR,
                    ..PARAMS
                }
            } else {
                hero.movement(PARAMS, game.player.grounded)
            };
            if !crate::input::source_step() {
                game.player.between_steps();
            }
            // The terrain sweep spills heavily; its frames go on the scratchpad.
            unsafe {
                spstack::sim(|| {
                    let (count, edge) = game.state.knight_reader(r, room, &lift_edges[..lift_count]);
                    game.nail_response.step(
                        hero.nail_response,
                        params,
                        &mut game.player,
                        dir,
                        jump,
                        count,
                        &edge,
                    )
                })
            };
            game.door.landed(game.player.grounded);
            // A jump held through the lock is not a new press when control returns.
            if hard_locked {
                game.player.was_jump = pad.is_held(button::CROSS);
            }
        }
        hero_sounds(&before, &game.player);
        ability_fx::on_edges(&before, &game.player);
        great_door::probe(
            game.door.entering(),
            game.player.grounded,
            game.player.y,
            game.player.jumping,
        );
        // FallCheck, ShouldHardLand and DoHardLanding. A gate entry's drop is `no_input` in the
        // source, which lands through FinishedEnteringScene, never a hard landing.
        // A Dive's fall is `no_input` too: it lands in `Quake1 Land`, never a hard landing.
        // `collapse tute`'s `Force Hard Landing`, the frame after its `Break`.
        if unsafe { core::mem::take(&mut *core::ptr::addr_of_mut!(FORCE_HARD_LANDING)) } {
            game.player.force_hard_landing(hard_landing::RULE);
        }
        let hard = game.player.hard_landing_tick(
            hard_landing::RULE,
            was_grounded,
            !game.door.entering() && !game.player.casting(),
        );
        if hard {
            hard_landing::landed(r.scene, &mut game.player);
        }
        if game.player.grounded && !was_grounded {
            platforms::landed(r.scene, [game.player.x, game.player.y + PARAMS.bottom], PARAMS.half_width);
        }
        // `Quake1 Land`: BigShake, `hero_quake_spell_impact` and `Q Slam`'s blast. Where the impact
        // cannot play the hard landing's sound stands in, and the Focus dust for the blast where its
        // art is not resident.
        let quake_landed = game.player.spell == hk_sim::HeroSpell::QuakeLand(0);
        let impact = quake_landed && scene_sfx::spell_ready();
        if impact {
            scene_sfx::play(scene_sfx::HERO_QUAKE_SPELL_IMPACT);
        }
        if quake_landed {
            camera::request(camera::Shake::Big);
            if !ability_fx::quake_land(&game.player) {
                world::particles::pool().spawn_break_at(
                    r.scene,
                    focus_fx::DUST_OWNER,
                    [game.player.x, game.player.y],
                );
            }
        }
        hard_landing::tick(r.scene, &game.player);
        // The impact is the landing's only sound: no landing for the movement sounds to answer.
        audio::movement_tick(
            was_grounded || impact,
            game.player.grounded,
            (game.door.entry_footsteps()
                || (dir != 0 && (!locked || npc_motion.is_some() || map_dir != 0)))
                && game.vitals.can_control()
                && game.vitals.recoil_velocity(VITAL_PARAMS).is_none(),
            hard || quake_landed,
            || scene_sfx::footsteps(world::body_box(&game.player, PARAMS)),
        );
        let vertical = i32::from(pad.is_held(button::UP)) - i32::from(pad.is_held(button::DOWN));
        // SAFETY: single-threaded; only `nail_parry` sets it.
        if unsafe { core::mem::take(&mut *(&raw mut PARRIED)) } {
            game.nail.parried();
            // `Nail Clash Effect` at the Knight, turned at random.
            fx::raise(r.scene, fx::CLASH | (game.attacks as usize & 3), [game.player.x, game.player.y]);
        }
        let attacked = game.nail.tick(
            hero_params::get(game.settings.cheats).attack,
            pad.is_held(button::SQUARE) && game.vitals.can_control() && !locked && !read_consumes,
            vertical,
            &mut game.player,
        );
        if attacked {
            game.attacks = game.attacks.wrapping_add(1);
            game.geo.begin_attack();
            audio::nail_kind(game.nail.kind);
            // DoAttack hands CheckForTerrainThunk the stick's direction, which a
            // wall slash (kind 0) does not change.
            game.thunk.start(Nail::direction(vertical, &game.player));
        }
        // `CheckForTerrainThunk`: the swing's box cast, once a tick for 0.12 s, plays the tink off terrain.
        if game.thunk.active() {
            let body = [
                game.player.x - PARAMS.half_width,
                game.player.y + PARAMS.bottom,
                game.player.x + PARAMS.half_width,
                game.player.y + PARAMS.top,
            ];
            let player = game.player;
            let struck = game.thunk.tick(
                &player,
                body,
                room.counts[5],
                game.state.edge_reader(r, room),
                scene_sfx::TERRAIN_BOX,
                scene_sfx::TERRAIN_BOX_SCENE,
                scene_sfx::TERRAIN_BOX_KIND,
                r.scene,
            );
            if struck & hk_sim::terrain_thunk::THUNK != 0 {
                scene_sfx::nail_terrain();
                // Its RecoilLeft/RecoilRight/RecoilDown, through the enemy hit's NailResponse
                // (`enemies::nail_answer`, gated alike; the source's own gate is controlReqlinquished).
                if game.vitals.can_control() {
                    game.thunk.recoil(
                        &mut game.nail_response,
                        hero_params::get(game.settings.cheats).nail_response,
                        &mut game.player,
                    );
                }
            }
            // A gate's, a toll gate's or the lift block's TinkEffect. A wall slash faces away from
            // the wall the Knight faces (`HeroHit::facing`).
            if struck & hk_sim::terrain_thunk::TINK != 0 {
                let facing = if game.player.wall_sliding { -game.player.facing } else { game.player.facing };
                let kind = game.nail.kind;
                tink_answer(game, r.scene, kind, facing);
            }
        }
        // Every hero attack live this tick, transformed once for all the
        // receivers below. The Knight does not move again before the last of
        // them; a hit he takes in between ends the swing (`end_swing`).
        let thorns = thorns_due(&game.vitals, hero_params::get(game.settings.cheats).thorns);
        hero_attacks(
            &game.nail,
            &game.cast,
            &game.dream,
            &game.player,
            &game.settings.cheats,
            game.vitals.health,
            &mut attacks,
        );
        // Glowing Womb's hatchlings (game/src/womb.rs): the spawner, their bodies, and the one hit a hatchling lands this
        // tick, which every receiver below takes as it takes a spell's.
        if let Some(hit) = womb_tick(game, r, room, read_consumes) {
            attacks.push(hit);
        }
        if thorns != 0 {
            let mut hit = HeroHit::polygon(
                hk_sim::hero_attack::Source::Thorns,
                hk_sim::hero_attack::Class::Spell,
                &THORN_POLYGON,
                [game.player.x, game.player.y + THORN_Y],
                1,
            );
            hit.damage = thorns;
            attacks.push(hit);
            // `Counter`'s `AverageShake`.
            camera::request(camera::Shake::Average);
            unsafe {
                HK_THORNS = HK_THORNS.saturating_add(1);
            }
        }
        // HeroController.Bounce returns early while cState.shroomBouncing,
        // so an ordinary pogo cannot cut a shroom's rise short.
        if game.vitals.can_control()
            && !strike_shroom(r, &attacks, &mut game.player)
            && !game.player.shroom_bouncing
        {
            // A Goam (props.rs `goam_struck`) is a plain bouncer while its collider is on; the
            // static pogo table does not hold it, since `Worm Control` owns that collider.
            match attacks.slash().filter(|hit| hit.pogo() && game.props.goam_struck(hit.points())) {
                Some(hit) => {
                    let before = game.nail_response.bounce_left;
                    game.nail_response.contact(
                        hero_params::get(game.settings.cheats).nail_response,
                        hit.kind,
                        hit.facing,
                        &mut game.player,
                    );
                    if before == 0 && game.nail_response.bounce_left != 0 {
                        unsafe {
                            HK_GOAM_POGOS = HK_GOAM_POGOS.wrapping_add(1);
                        }
                    }
                }
                None => {
                    enemies::pogo_contact(r, &game.state, &mut game.player, &attacks, &mut game.nail_response);
                }
            }
        }
        let dashed = before.dash_left == 0 && game.player.dash_left > 0;
        Some(Acting { door_exit, read_consumes, locked, dir, reset_look: attacked || could_jump || dashed })
    } else {
        // A ball in flight goes on to its wall.
        game.cast.fly(hero_params::get(game.settings.cheats).fireball);
        None
    };
    'world: {
        if respawning {
            break 'world;
        }
        // Neither a blow nor a contact below moves him before the last of them has read this.
        let hero_body = if acting.is_some() {
            [
                game.player.x - PARAMS.half_width,
                game.player.y + PARAMS.bottom,
                game.player.x + PARAMS.half_width,
                game.player.y + PARAMS.top,
            ]
        } else {
            hk_sim::runner_senses::NO_BODY
        };
        // The stag station's `Bell` answers the nail (game/src/stag.rs, `damages_enemy`).
        crate::stag::note_slash(attacks.slash().filter(|hit| hit.damage > 0).map(|hit| hit.bounds));
        let mut strike = match attacks.slash() {
            Some(hit) => game.state.strike(
                r,
                hit,
                game.player.x,
                game.attacks,
                hero_body,
                hk_sim::hero_attack::AttackType::Nail,
            ),
            None => world::Strike::default(),
        };
        // Thorns' strike (attack type Generic) and Vengeful Spirit's ball (Spell) break a Breakable as the nail does
        // (`Breakable.Hit` takes every type; `BreakablePoleSimple` the `Hero Spell` tag); nothing else the swing reaches
        // here answers them. An object the swing broke this tick is already broken, and the ball, which flies on through
        // what it breaks, finds it broken on the next.
        for hit in attacks.of(hk_sim::hero_attack::Class::Spell) {
            let Some(attack) = hit.attack_type() else { continue };
            let other =
                game.state.strike(r, &hit.outlined(), game.player.x, game.attacks, hero_body, attack);
            if attack == hk_sim::hero_attack::AttackType::Spell {
                unsafe { HK_SPELL_BREAKS = HK_SPELL_BREAKS.saturating_add(u32::from(other.broken)) };
            }
            strike.broken += other.broken;
            strike.poles += other.poles;
            strike.door_sounds += other.door_sounds;
            strike.last_broken = other.last_broken.or(strike.last_broken);
        }
        let mender = crate::mender_bug::tick(r.scene, hero_body, &attacks);
        if let Some(fling) = mender.sign_fling {
            strike.broken += 1;
            game.state.fling_sign(r, fling.get(), crate::mender_bug::SIGN, attacks.slash());
            // Crossroads Sign Post, level37:4664. Break plays sharedassets6:92 at
            // pitch .85–1.15 and sends EnemyKillShake (Effect Type 0). The
            // nearby BreakablePoleSimple poles stay silent to the camera.
            audio::great_door_hit();
        }
        if mender.killed {
            crate::journal::record_kill(crate::journal::MENDER_ORIGINAL);
            audio::mender_death();
            camera::request(camera::Shake::Kill);
            crate::hit_stop::freeze_moment(crate::hit_stop::KILL);
            if mender.nail {
                hero_params::soul_gain(&mut game.vitals, game.settings.cheats);
            }
        }
        unsafe {
            HK_BREAK_COUNT = HK_BREAK_COUNT.saturating_add(strike.broken as u32);
        }
        // `Breakable.Break` ends by sending `EnemyKillShake` to the camera on
        // every break, a hidden wall's own `AverageShake` (secret_feedback, which
        // outranks it) included.
        let ordinary_breaks =
            strike.broken - strike.poles - u16::from(strike.secret.is_some_and(|e| e.broke));
        if ordinary_breaks > 0 {
            camera::request(camera::Shake::Kill);
            unsafe {
                HK_BREAK_SHAKES = HK_BREAK_SHAKES.saturating_add(ordinary_breaks as u32);
            }
        }
        if let Some(e) = strike.secret {
            secret_feedback(game, r, e);
        }
        // Vengeful Spirit breaks a hidden wall outright (`Spell Destroy`). Thorns' strike is attack type Generic,
        // which no hidden wall answers.
        let spell_break = attacks
            .of(hk_sim::hero_attack::Class::Spell)
            .filter(|hit| hit.source != hk_sim::hero_attack::Source::Thorns)
            .find_map(|hit| game.state.spell_strike(r, hit.bounds));
        if let Some(e) = spell_break {
            secret_feedback(game, r, e);
        }
        // A collapsing floor the Knight touches (`collapse small`): `Split` plays its dust and
        // breakable_wall_hit_1 / _2, and its `Break` 0.4 s later is a secret's break.
        // `collapse tute`'s `Crumble` plays breakable_wall_hit_2 alone and shakes (`AverageShake`).
        if let Some(e) = game.state.touch_secrets(r, hero_body) {
            if e.broke {
                secret_feedback(game, r, e);
            } else {
                game.state.secret_particles(r, &e, game.player.facing);
                if e.tute {
                    crate::secret_breaks::tute_hit_sound();
                    camera::request(camera::Shake::Average);
                } else {
                    crate::secret_breaks::wall_hit_sound();
                }
            }
        }
        if strike.door_sounds > 0 {
            audio::door();
        }
        // `GrassBehaviour.CutReact`: one of the patch's `cutSounds` (the last patch the swing cut).
        if strike.grass_cut > 0 {
            scene_sfx::grass_cut(strike.grass_cut_at);
        }
        if let Some(at) = strike.gate_switch_at {
            scene_sfx::gate_switch(at);
        }
        if let Some(at) = strike.vine_cut_at {
            scene_sfx::vine_cut(at);
        }
        // Barrels, poles and wagons break with their own clip where the scene bank has room.
        if let Some(event) = strike.last_broken.and_then(scene_sfx::break_sound) {
            if scene_sfx::resident(event) {
                scene_sfx::play(event);
            }
        }
        raise_fk_dust();
        let ball_before = game.cast.ball_bounds_before(hero_params::get(game.settings.cheats).fireball);
        let mining = strike_geo(game.geo, r.scene, &attacks, ball_before);
        if mining.hits > 0 {
            geo_audio::hit();
        }
        // `Geo Rock`'s `Hit`: Strike Nail R, Dust Hit Med and three to five chips at the rock; the
        // last hit adds `EnemyKillShake` and the rest of the chips.
        if let Some((at, bounds)) = mining.at {
            game.state
                .hit_impact(r, game.attacks as usize, bounds, game.player.x);
            fx::raise(r.scene, fx::HIT_DUST, at);
            fx::raise(r.scene, fx::HIT_CHIPS, at);
            fx::raise(r.scene, fx::HIT_FLASH, at);
            if mining.depleted > 0 {
                camera::request(camera::Shake::Kill);
                fx::raise(r.scene, fx::HIT_CHIPS, at);
                fx::raise(r.scene, fx::HIT_CHIPS, at);
            }
        }
        if mining.depleted > 0 {
            geo_audio::break_rock();
            geo_render::apply(game.geo, &mut game.state, game.region_id, game.view);
        }
        // Soul totems: `Hit` flings 8 or 9 soul orbs of AddMPCharge(2) and
        // shakes the camera; the SOUL lands on the hit rather than in flight.
        soul_totems::tick();
        title_card::tick(hero_body);
        let totem_soul = strike_totems(r.scene, &attacks, game.attacks);
        if totem_soul > 0 {
            let hero = hero_params::get(game.settings.cheats);
            game.vitals.add_soul(hero.vitals, hero.reserve, totem_soul);
            scene_sfx::play(scene_sfx::SOUL_TOTEM_SLASH);
            camera::request(camera::Shake::Kill);
        }
        // A break or depleted rock invalidated the edge table; rebuild it now so the
        // rest of this tick (enemies, coins, Lifeblood) does not fall back to the
        // per-query breakable scan, which cost several VBlanks with three coins.
        if strike.broken > 0 || mining.depleted > 0 || spell_break.is_some() {
            game.state.refresh_edges(r, room);
        }
        presentation::checkpoint();
        let blue = lifeblood::tick(
            game.life,
            r.scene,
            game.player.x,
            r.collision_bounds,
            room.counts[5],
            game.state.edge_reader(r, room),
        );
        // `ADD BLUE HEALTH` reaches him through a hazard's death too.
        if !game.vitals.dead {
            game.vitals.add_blue_health(blue);
        }
        // lifeblood::apply sets the shared scripted-edge scratch rather than
        // appending to it, so the door's exclusions and the gates' are gone for
        // the rest of this tick and only come back on the next render. Both are
        // re-applied here in render's own order, which is the order the other
        // three call sites already use.
        //
        // Unreachable today: no catalogue slot carries both a struck cocoon and
        // an arena gate, and none carries a cocoon and the Great Door. It is
        // written anyway because the symptom is a wall that exists for one
        // simulation tick, which is close to undiagnosable from a bug report.
        let (life_strike, spell_opened, nail_hits) = lifeblood::strike_lifeblood(game.life, r.scene, &attacks);
        // `ScuttlerControl.Hit` runs once per struck bug: its sound, the nail's strike and slash
        // impact where it was, `EnemyKillShake` and the blue blood, for each of them.
        for (index, at) in life_strike.hits().enumerate() {
            audio::scuttler_hit(index != 0);
            // Each ScuttlerControl.Hit, not the cocoon breaking or the later heal.
            if crate::journal::owned() {
                crate::journal::record_kill(crate::journal::LIFESEED_ORIGINAL);
            }
            if index < usize::from(nail_hits) {
                let quarter = hk_sim::ONE / 4;
                game.state.hit_impact(
                    r,
                    game.attacks as usize,
                    [at[0] - quarter, at[1] - quarter, at[0] + quarter, at[1] + quarter],
                    game.player.x,
                );
            }
            camera::request(camera::Shake::Kill);
            fx::raise(r.scene, fx::SCUTTLER_BLOOD, at);
        }
        if life_strike.opened {
            audio::cocoon_break();
            // `HealthCocoon.OnTriggerEnter2D`: the nail's slash and strike at its top (a spell's
            // `spellEffects` instead, not cooked), the `EnemyKillShake`, the cap knocked away from
            // what struck it (the Knight's nail or the ball), and the flung spatters and globs (the
            // Scuttlers are `lifeblood`'s own).
            let at = lifeblood::origin(r.scene);
            if spell_opened.is_none() {
                let top = at[1] + hk_sim::ONE * 4 / 5;
                let quarter = hk_sim::ONE / 4;
                game.state.hit_impact(
                    r,
                    game.attacks as usize,
                    [at[0] - quarter, top - quarter, at[0] + quarter, top + quarter],
                    game.player.x,
                );
            }
            camera::request(camera::Shake::Kill);
            fx::cocoon(r.scene, at, game.player.x, spell_opened);
            persist::set(persist::Kind::Cocoon, r.scene, 0, 1);
            lifeblood::apply(game.life, &mut game.state, game.region_id, game.view);
            great_door::apply(&game.door, &mut game.state, game.region_id);
            battle_gates::apply(&mut game.state, game.region_id, game.view);
            blocker_terrain::apply(&mut game.state, game.region_id);
            lift::apply(&mut game.state, game.region_id);
        }
        let door_hit = strike_great_door(&mut game.door, r.scene, &attacks);
        if door_hit.hit {
            scene_sfx::great_door_hit();
            // The source's `Hit` state: a nail impact where the nail met the
            // door, `EnemyKillShake` (`AverageShake` when the hit changed its
            // pose), and the sound. The effect owners below supply the debris and dust.
            let (x, y) = (great_door::BOUNDS[0], game.player.y + hk_sim::ONE / 2);
            let quarter = hk_sim::ONE / 4;
            game.state.hit_impact(
                r,
                game.door.hits() as usize,
                [x - quarter, y - quarter, x + quarter, y + quarter],
                game.player.x,
            );
            camera::request(if door_hit.damage.is_some() {
                camera::Shake::Average
            } else {
                camera::Shake::Kill
            });
            // `Hit`: Door_dust over the door and chips at the nail and door.
            // Contact dust depends on the scene bank.
            // Hits 4, 8 and 13 add `breakable_wall_death` to the hit's own sound.
            if (door_hit.damage.is_some() || door_hit.opened) && scene_sfx::resident(scene_sfx::BREAKABLE_WALL_DEATH) {
                scene_sfx::play(scene_sfx::BREAKABLE_WALL_DEATH);
            }
            fx::raise(r.scene, fx::DOOR_DUST, [0, 0]);
            fx::raise(r.scene, fx::HIT_DUST, [x, y]);
            fx::raise(r.scene, fx::HIT_CHIPS, [x, y]);
            fx::raise(r.scene, fx::DOOR_CHIPS, [0, 0]);
            // One Strike Nail for each Hit. The damage states add their own debris.
            fx::raise(r.scene, fx::HIT_FLASH, [x, y]);
            if let Some(damage) = door_hit.damage {
                fx::raise(r.scene, fx::DOOR_RUBBLE, [0, 0]);
                let owner = match damage {
                    great_door::Damage::FastChips => fx::DOOR_FAST,
                    great_door::Damage::DoorPieces => fx::DOOR_PIECES,
                };
                fx::raise(r.scene, owner, [0, 0]);
            }
        }
        if door_hit.opened {
            crate::ambience::stop_cave_wind();
            great_door::apply(&game.door, &mut game.state, game.region_id);
            dialogue::cancel();
            game.focus.interrupt();
            focus_audio::interrupt();
        }
        // Snapshot the Focus gate after any door interruption, before the
        // first contact. All damage paths below share Vitals::hurt.
        charms::guard_focus(&mut game.vitals, &game.focus);
        let blocks = game.vitals.blocker_hits;
        {
            let props_strike = strike_props(game.props, r.scene, &attacks, hero_body);
            // StalactiteControl: `breakSound` for a break, `hitSound` for a bat
            // (the scene voice keeps the later), or the enemy-hit clip where the
            // scene bank has no room for them, as for a freed grub; `Strike Nail R`
            // where it was struck (the Slash Impact stands in), and a break's
            // dust and flung rocks.
            let clip = if props_strike.broken > 0 {
                scene_sfx::STALACTITE_DEATH
            } else {
                scene_sfx::STALACTITE_IMPACT
            };
            let struck = props_strike.broken | props_strike.batted;
            if struck > 0 && scene_sfx::resident(clip) {
                scene_sfx::play(clip);
            } else if struck > 0 {
                audio::enemy_hit();
            }
            // `Bottle Control`'s Shatter: `EnemyKillShake` and the glass.
            if let Some(jar) = props_strike.jar {
                camera::request(camera::Shake::Kill);
                fx::raise(r.scene, fx::JAR_GLASS, jar);
                if scene_sfx::resident(scene_sfx::CRYSTAL_BREAK_1) {
                    scene_sfx::play(scene_sfx::CRYSTAL_BREAK_1);
                } else {
                    audio::enemy_hit();
                }
            }
            if let Some(b) = props_strike.impact {
                game.state
                    .hit_impact(r, game.attacks as usize, b, game.player.x);
            }
            if let Some((slot, index, at)) = props_strike.shattered {
                props::stalactite_dust(r.scene, slot, index, 0, at);
                game.props.fling(game.geo, at);
            }
            if let Some((slot, index, at)) = props_strike.embedded {
                // The fallen stalactite is a `Breakable`: its `Break` sends `EnemyKillShake`.
                camera::request(camera::Shake::Kill);
                props::stalactite_dust(r.scene, slot, index, 2, at);
            }
            // `Chest Control`'s `Open`: saved at once, and `Spawn Items` flings
            // its Geo through the coin pool.
            if let Some(chest) = strike_chests(game.pickups, &attacks, hero_body) {
                open_chest(r.scene, chest);
            }
            let touched = game.props.tick(
                hero_body,
                [game.player.x, game.player.y],
                room.counts[5],
                game.state.edge_reader(r, room),
            );
            if let Some((sound, at)) = touched.grub {
                scene_sfx::play_held_at(GRUB_SOUNDS[sound as usize], at);
            }
            if touched.fell > 0 && scene_sfx::resident(scene_sfx::STALACTITE_BREAK) {
                scene_sfx::play(scene_sfx::STALACTITE_BREAK);
            }
            if let Some((slot, index, at)) = touched.landed {
                props::stalactite_dust(r.scene, slot, index, 1, at);
            }
            if let Some(direction) = touched.hurt {
                if apply_hurt(
                    &game.settings.cheats,
                    &mut game.vitals,
                    &mut game.player,
                    &mut game.nail,
                    &mut game.nail_response,
                    &mut game.focus,
                    1,
                    direction,
                    false,
                ) != hk_sim::Hurt::Ignored
                {
                    attacks.end_swing();
                }
            }
        }
        if let Some(acting) = &acting {
            // HeroController's look state: it runs while `hero_state` is idle,
            // and attacking, jumping, dashing or losing control resets it. A conversation whose
            // Conversation Control has `Hero Look` holds LookUp or LookDown while it is open (`Box Down`: the end clip).
            let (shaman_look, shaman_end) = shaman::hero_look();
            let convo_look = if shaman_look { 1 } else { dialogue::hero_look() };
            let control = !acting.locked
                && game.vitals.can_control()
                && game.vitals.recoil_velocity(VITAL_PARAMS).is_none();
            let idle = control
                && game.player.grounded
                && acting.dir == 0
                && game.player.dash_left == 0
                && !game.door.entering();
            let look = camera::LookInput {
                idle,
                up: pad.is_held(button::UP),
                down: pad.is_held(button::DOWN),
                moving: acting.dir != 0,
                reset: acting.reset_look || !control,
            };
            let hero = camera_hero(game);
            camera::hero_rumble(game.focus.lines_active(), game.player.fall_ticks, hard_landing::RULE.fall_ticks);
            game.camera.tick(r, &hero, look, game.scene_ticks, &|id| {
                game.state.broken(id)
            });
            // HeroAnimationController: the look clips belong to a standing Knight only.
            game.look.tick(
                if convo_look != 0 { convo_look } else { game.camera.look_anim() },
                convo_look != 0 || shaman_end || game.look.ending()
                    || (idle && !game.nail.active && game.focus.animation().is_none()),
            );
        }
        if game.shade.active_here() {
            parry_shade(
                &mut game.shade,
                &attacks,
                &game.vitals,
                &mut game.nail_response,
                &mut game.player,
            );
            strike_shade(&mut game.shade, &attacks, hero_params::get(game.settings.cheats).nail_magnitude);
            let shade_events = game.shade.tick(
                [game.player.x, game.player.y],
                hero_body,
                room.counts[5],
                game.state.edge_reader(r, room),
            );
            if let Some(from) = shade_events.touched {
                let direction = if game.player.x < from {
                    -1
                } else {
                    1
                };
                if apply_hurt(
                    &game.settings.cheats,
                    &mut game.vitals,
                    &mut game.player,
                    &mut game.nail,
                    &mut game.nail_response,
                    &mut game.focus,
                    1,
                    direction,
                    false,
                ) != hk_sim::Hurt::Ignored
                {
                    attacks.end_swing();
                }
            }
            if shade_events.returned_geo > 0 {
                game.geo
                    .add_quietly(shade_events.returned_geo, geo::GEO_PARAMS);
                geo_audio::pickup(1);
            }
        }
        // The Elder Baldur's spat Roller: three nail hits of SOUL, a mask to touch.
        {
            // The swing's own damage, as every other receiver reads it, rather than the composed nail
            // record: a per-swing modifier (Fury of the Fallen) is in the hit and not in the record.
            // Its terrain is that of the view it is in: the Knight's while it is inside it, else the resident
            // view that holds it (inside that view's collision apron), else the Knight's apron, else none.
            let roller_edges = blocker_roller::at().and_then(|[x, y]| {
                if world::contains(r.bounds, x, y) {
                    return Some(enemies::view_edges(&game.state, r, room, r, room));
                }
                let other = unsafe {
                    spstack::sim(|| {
                        let located = &mut *core::ptr::addr_of_mut!(ROLLER_LOCATED);
                        let i = cache.locate_cached(r.scene, x, y, located)?;
                        Some((world::resident(i)?, cache.room_for(i)?))
                    })
                };
                match other {
                    Some((view, view_room)) if view.scene == r.scene && world::contains(view.collision_bounds, x, y) => {
                        Some(enemies::view_edges(&game.state, r, room, &view, &view_room))
                    }
                    _ if world::contains(r.collision_bounds, x, y) => Some(enemies::view_edges(&game.state, r, room, r, room)),
                    _ => None,
                }
            });
            let roller = blocker_roller::tick(
                r.scene,
                [game.player.x, game.player.y],
                hero_body,
                &attacks,
                hero_params::get(game.settings.cheats).nail_magnitude,
                roller_edges.map(|edges| (edges.len(), world::terrain(edges))),
            );
            // NailSlash on a layer 11 collider without NonBouncer: the Knight's own recoil, or his bounce off
            // a down slash, on every tick the swing overlaps it.
            if let Some((kind, facing)) = roller.slashed {
                if game.vitals.can_control() {
                    game.nail_response.contact(
                        hero_params::get(game.settings.cheats).nail_response,
                        kind,
                        facing,
                        &mut game.player,
                    );
                }
            }
            if roller.hits > 0 {
                hero_params::soul_gain(&mut game.vitals, game.settings.cheats);
            }
            if roller.hits + roller.spell_hits > 0 {
                audio::enemy_hit();
            }
            if roller.killed {
                // EnemyDeathEffects on sharedassets50.assets:59 is recyclable.
                // Each defeated spawn advances the same entry as a placed Baldur.
                crate::journal::record_kill(crate::journal::ROLLER_ORIGINAL);
                camera::request(camera::Shake::Kill);
                audio::enemy_death(hit_fx::Death::Infected);
                crate::hit_stop::freeze_moment(crate::hit_stop::KILL);
            }
            if let Some(direction) = roller.touched {
                if apply_hurt(
                    &game.settings.cheats,
                    &mut game.vitals,
                    &mut game.player,
                    &mut game.nail,
                    &mut game.nail_response,
                    &mut game.focus,
                    1,
                    direction,
                    false,
                ) != hk_sim::Hurt::Ignored
                {
                    attacks.end_swing();
                }
            }
        }
        // `Quake1 Land`'s (and `Q2 Land`'s) `HERO CAST SPELL` broadcast, on the tick the Dive meets the floor.
        if acting.is_some() && matches!(game.player.spell, hk_sim::HeroSpell::QuakeLand(0)) {
            unsafe { enemies::HERO_CAST_SPELL = true }
        }
        let enemy_events = game.enemies.tick(
            r,
            room,
            &mut game.state,
            &mut game.player,
            &mut game.vitals,
            &attacks,
            &mut game.nail_response,
            game.settings.cheats,
            [camera.0, camera.1, -2496922],
            runner_event,
            // Asked once per near off-view actor per tick; the bank scans spill heavily.
            // The answer is some fifty words, so it is written where it is wanted instead of returned through the
            // stack switch.
            |scene, x, y, located| unsafe {
                let mut found = None;
                spstack::sim(|| {
                    if let Some(i) = cache.locate_cached(scene, x, y, located) {
                        found = world::resident(i).zip(cache.room_for(i));
                    }
                });
                found
            },
        );
        if game.pusher.ticks != 0 {
            game.enemies.push_enemies(&mut game.pusher, r.scene, game.player.x, game.player.y);
        }
        if let Some(e) = enemy_events.wall_break {
            secret_feedback(game, r, e);
        }
        // A gate, the floor or a Blocker's block moved during the enemies'
        // tick: rebuild the scripted terrain now, in render's order, so the
        // rest of this tick (the ball, coins, the next tick's hero) collides
        // with it whatever the frame rate. The source destroys a dead
        // Blocker's block with it and moves its gates in the same frame.
        if world::take_scripted_terrain_changed() {
            lifeblood::apply(game.life, &mut game.state, game.region_id, game.view);
            great_door::apply(&game.door, &mut game.state, game.region_id);
            battle_gates::apply(&mut game.state, game.region_id, game.view);
            blocker_terrain::apply(&mut game.state, game.region_id);
            lift::apply(&mut game.state, game.region_id);
            game.state.refresh_edges(r, room);
        }
        // The wall stop comes after the enemies have seen the ball: in the
        // source the fireball's damage trigger and its terrain contact land in
        // the same physics step, so a ball that reaches a wall still hits what
        // it overlaps there. A Blocker's hurtbox is its Terrain Block's own
        // footprint, so stopping first made every Elder Baldur unkillable.
        game.cast.stop_at_wall(
            hero_params::get(game.settings.cheats).fireball,
            room.counts[5],
            game.state.edge_reader(r, room),
        );
        if acting.is_some() {
            ability_fx::emit(r.scene, &game.player, &game.cast.ball);
            // Each death the journal records (`EnemyDeathEffects.RecordKillForJournal`), whether or not it pays Geo.
            game.enemies.take_journal_deaths(r.scene, crate::journal::record_kill);
            game.enemies.take_geo_deaths(r.scene, |source, x, y| {
                let Some(e) = world::geo_enemy(r.scene, source) else {
                    return false;
                };
                game.geo.spawn_enemy(
                    r.scene,
                    source,
                    [x, y],
                    geo::EnemySpec {
                        source_id: e.source_id,
                        scene: r.scene as u8,
                        drops: charms::geo_drops(e.drops),
                        fling: geo::FLING[e.mega as usize],
                        offset: e.offset,
                    },
                )
            });
        }
        // Gruz Mother's burster `Geo`: FlingObjectsFromGlobalPool 50 Geo Small,
        // 15 to 30 a second between 80 and 100 degrees, 0.75 either way.
        // Over a dead Knight they would go with the scene before he could reach them.
        if let Some((scene, origin)) = enemies::take_burster_geo().filter(|_| !game.vitals.dead) {
            game.geo.spawn_chest(
                scene,
                0x6a5f_6d00,
                origin,
                geo::Fling {
                    speed: [15 * ONE, 30 * ONE],
                    angle: [80 * ONE, 100 * ONE],
                    spread: [49152, 49152],
                },
                [hk_sim::gruz_mother::BURSTER_GEO, 0, 0],
            );
        }
        // Dead, he gathers none.
        let h = geo::HERO_BOX;
        game.geo.set_swarm(hero_params::current().swarm && r.scene != grubfather::GRUBFATHER_SCENE);
        let collected = game.geo.tick(
            r.scene,
            geo::GEO_PARAMS,
            if acting.is_some() {
                [
                    game.player.x + h[0],
                    game.player.y + h[1],
                    game.player.x + h[2],
                    game.player.y + h[3],
                ]
            } else {
                hk_sim::runner_senses::NO_BODY
            },
            [game.player.x, game.player.y],
            r.collision_bounds,
            room.counts[5],
            game.state.edge_reader(r, room),
        );
        if collected.collected > 0 {
            geo_audio::pickup(collected.last_value);
        }
        presentation::checkpoint();
        let Some(Acting { door_exit, read_consumes, .. }) = acting else { break 'world };
        let prev_pad = game.prev_pad;
        let pressed = |b: u16| pad.is_held(b) && !prev_pad.is_held(b);
        unsafe {
            HK_ENEMY_HITS += enemy_events.hits as u32;
            HK_THORN_HITS += enemy_events.thorn_hits as u32;
            womb::HK_WOMB_ENEMY_HITS += enemy_events.womb_hits as u32;
            womb::HK_WOMB_KILLS += enemy_events.womb_kills as u32;
            HK_ENEMY_KILLS += enemy_events.kills as u32;
            HK_SOUL = game.vitals.soul as u32;
        }
        if enemy_events.dream_soul > 0 {
            let hero = hero_params::get(game.settings.cheats);
            game.vitals.add_soul(hero.vitals, hero.reserve, enemy_events.dream_soul);
        }
        if enemy_events.hits > 0 {
            audio::enemy_hit();
            // The Slash Impact at the nail, facing away from the Knight.
            if let Some(b) = nail_bounds(&attacks) {
                game.state
                    .hit_impact(r, game.attacks as usize, b, game.player.x);
            }
        }
        // `EnemyDeathEffects.EmitInfectedEffects` ends in
        // ShakeCameraIfVisible("EnemyKillShake"). The False Knight requests
        // its own, higher-priority shakes, which this one never displaces.
        if enemy_events.kills > 0 {
            // The small death shakes nothing and the large one the heavier.
            match enemy_events.death {
                hit_fx::Death::Infected => camera::request(camera::Shake::Kill),
                hit_fx::Death::Small => {}
                hit_fx::Death::Large => camera::request(camera::Shake::Average),
            }
            audio::enemy_death(enemy_events.death);
            // `RecieveDeathEvent`: `FreezeMoment(1)` while `doKillFreeze` (true on every death-effects component cooked).
            crate::hit_stop::freeze_moment(crate::hit_stop::KILL);
        }
        // `HealthManager.Invincible`, unless the enemy prevents its effect: the world stops and the camera shakes.
        if enemy_events.blocked > 0 {
            camera::request(camera::Shake::Kill);
            crate::hit_stop::freeze_moment(crate::hit_stop::KILL);
        }
        respond_to_hurt(
            enemy_events.hurt,
            &mut game.player,
            &mut game.nail,
            &mut game.nail_response,
            &mut game.focus,
        );
        if enemy_events.hurt != hk_sim::Hurt::Ignored {
            attacks.end_swing();
        }
        let bank_region = cache
            .world_metadata()
            .region(meta_region)
            .expect("admitted world metadata covers the selected region");
        // Spikes and Goams carry a TinkEffect. A Goam's answers only while its collider is on (props.rs),
        // so its cooked hazard, if it has one, is left out of the static table's answer.
        if let Some(hit) = attacks.slash() {
            let (kind, facing) = (hit.kind, hit.facing);
            let props = &*game.props;
            let answer = if props.goam_struck(hit.points()) {
                1
            } else {
                game.state.hazard_answer(bank_region, hit.bounds, |id| props.owns_hazard(id))
            };
            match answer {
                0 => {}
                2 => thorn_answer(game, r.scene, kind, facing),
                _ => tink_answer(game, r.scene, kind, facing),
            }
        }
        if let Some((damage, kind, direction)) =
            game.state
                .hazard_contact(bank_region, &game.player, PARAMS, |id| {
                    game.props.owns_hazard(id)
                })
        {
            if apply_hurt(
                &game.settings.cheats,
                &mut game.vitals,
                &mut game.player,
                &mut game.nail,
                &mut game.nail_response,
                &mut game.focus,
                damage,
                direction,
                kind != 0,
            ) == hk_sim::Hurt::Hazard
            {
                hazard_death(r.scene, kind, [game.player.x, game.player.y]);
            }
        }
        // Every damage-type-1 contact above can consume a block. Fire once,
        // including on the last hit, with scaled time held during hit-stop.
        if game.vitals.blocker_hits < blocks {
            scene_sfx::play(scene_sfx::HERO_BLOCKER_CHARM_BLOCK);
            game.pusher.arm();
            // Blocker Shield/Break turns on Hit Crack only on the last block.
            if game.vitals.blocker_hits == 0 {
                hit_fx::flash_crack([game.player.x, game.player.y], game.player.facing);
            }
        }
        if game.safe_on_landing && game.player.grounded {
            game.safe_on_landing = false;
            if let Some(id) = cache.locate(r.scene, game.player.x, game.player.y) {
                game.safe = (game.player.x, game.player.y, id);
            }
        }
        if let Some((spawn, facing)) = game.state.checkpoint(bank_region, &game.player, PARAMS) {
            if let Some(id) = cache.locate(r.scene, spawn[0], spawn[1]) {
                game.safe = (spawn[0], spawn[1], id);
                game.safe_facing = facing;
                game.safe_on_landing = false;
            }
        }
        // A stag ride (game/src/stag.rs): `Fade`, then the Knight arrives at the destination's door_stagExit
        // (`CinematicPlayer.FinishVideo`), through the same exit fade and `take_gate` as any door.
        if let Some(to) = crate::stag::take_travel() {
            game.exit = Some(Exit {
                gate: world::Gate {
                    scene: r.scene,
                    target_scene: to.scene,
                    target_region: to.region,
                    bounds: [0; 4],
                    spawn: to.spawn,
                    entry_word: 0,
                    side: 0,
                    enters_door: true,
                    delay_ticks: 0,
                    need: 0,
                },
                door_exit: false,
                age: 0,
                dir: 0,
            });
            audio::stop_footsteps();
        }
        let cooling = game.gate_cooldown != 0;
        unsafe { dialogue::DOOR_PROMPT = None };
        if (if door_exit { !cooling } else { !game.door.pending() || game.door.dropping() })
            && !game.vitals.dead
            && !game.vitals.hazard_pending
        {
            let gate = if door_exit {
                Some(
                    world::gates(r.scene)
                        .find(|g| g.target_scene == great_door::TARGET_SCENE)
                        .expect("Great Door exit gate"),
                )
            } else {
                // A door answers UP against the hero body; every other
                // gate keeps the point test it has always used.
                let hero_body = [
                    game.player.x - PARAMS.half_width,
                    game.player.y + PARAMS.bottom,
                    game.player.x + PARAMS.half_width,
                    game.player.y + PARAMS.top,
                ];
                // The cooldown keeps a Knight from bouncing back through the
                // gate he came in by. A bottom gate is exempt: he arrives
                // three units above it and rising, and the source has no such
                // wait, so walking straight back down the hole goes down. Side
                // gates are exempt too: he is walked in through the trigger
                // facing away from it, and a Knight who turns straight back
                // goes back through, as in the source.
                // One scan as if the door were pressed: a door gate found without UP or DOWN (`In Range` listens
                // for both) only raises its `Enter` marker; any other gate takes the Knight as before.
                let found = game
                    .state
                    .gate(
                        r.scene,
                        &game.player,
                        hero_body,
                        !read_consumes,
                        game.vitals.recoil_ticks != 0,
                        game.scene_ticks,
                    )
                    .filter(|g| !cooling || g.side == 4 || (g.side <= 2 && g.side != 0));
                let press = pressed(button::UP) || pressed(button::DOWN);
                match found {
                    Some(g) if g.side == world::ASCEND && game.ascent_wait != 0 => None,
                    Some(g) if matches!(g.side, world::DOOR | world::ASCEND) && !press => {
                        if !dialogue::open() {
                            unsafe { dialogue::DOOR_PROMPT = crate::scene_triggers::door_marker(r.scene, g.bounds) };
                        }
                        None
                    }
                    taken => taken,
                }
            };
            // A tour takes only its own listed gates, never one the Knight stands in.
            let gate = if crate::gate_tour::active() {
                crate::gate_tour::due(r.scene).and_then(|(to, region)| {
                    world::gates(r.scene)
                        .find(|g| g.target_scene == to && g.target_region == region)
                })
            } else {
                gate
            };
            if let Some(g) = gate {
                crate::gate_tour::taken();
                crate::gate_probe::trigger(r.scene, g.target_scene);
                // Read ahead from now: the fade covers the drive's work.
                crate::disc::prefetch_hint(crate::disc::scene_index(g.target_region));
                // The other runner audio family: let this room's voices release
                // during the fade, so the bank swap at the gate need not wait.
                if crate::disc::bank_pending(crate::disc::scene_index(g.target_region)) {
                    crate::gate_probe::ctx(6);
                    crate::runner_audio::release_voices();
                }
                if door_exit {
                    // The Great Door's own FADE OUT INSTANT: no fade here.
                    take_gate(game, r, g, door_exit, target);
                } else {
                    let dir = match g.side {
                        1 => -1,
                        2 => 1,
                        _ => 0,
                    };
                    game.exit = Some(Exit {
                        gate: g,
                        door_exit,
                        age: 0,
                        dir,
                    });
                    audio::stop_footsteps();
                }
            }
        }
        // The next region is taken when the origin leaves the bounds, and also when the body plus one tick of
        // movement (x +-1, y -2..+0.5) reaches past the region's collision clip: Fungus1_01b's region 727 has
        // its clip at its bounds (y 6), so a Knight falling from it kept 727 until his origin left y 6, with
        // his feet 1.39 below it and the y 5 floor outside the clip: he fell through it. Located at the
        // reach edge that left the clip, which the region's own bounds (inside its clip) never hold.
        // The reach box is tested against the clip only on a tick that is near its edge; the point to
        // locate is worked out only then.
        let (hx, hy) = (game.player.x, game.player.y);
        let c = r.collision_bounds;
        let outside = !world::contains(r.bounds, hx, hy);
        if target.is_none()
            && !game.vitals.dead
            && !game.vitals.hazard_pending
            && (outside
                || hx - ONE < c[0]
                || hx + ONE > c[2]
                || hy - 2 * ONE < c[1]
                || hy + ONE / 2 > c[3])
        {
            let (px, py) = if outside {
                (hx, hy)
            } else {
                (
                    if hx - ONE < c[0] { hx - ONE } else if hx + ONE > c[2] { hx + ONE } else { hx },
                    if hy - 2 * ONE < c[1] { hy - 2 * ONE } else if hy + ONE / 2 > c[3] { hy + ONE / 2 } else { hy },
                )
            };
            if let Some(id) = cache.locate(r.scene, px, py) {
                *target = Some(id);
                *spatial_target = true;
            } else if outside {
                apply_hurt(
                    &game.settings.cheats,
                    &mut game.vitals,
                    &mut game.player,
                    &mut game.nail,
                    &mut game.nail_response,
                    &mut game.focus,
                    1,
                    0,
                    true,
                );
            }
        }
    }
    // A dying Knight's hatchlings end (`K HATCHLING END`) while his death plays.
    if game.vitals.dead {
        womb_tick(game, r, room, true);
    }
    let fired = game.reveals.tick(&game.player, PARAMS, |controller, body| {
        world::reveal_trigger_reaches(r.scene, controller, body)
    });
    if fired != 0 {
        // A one-way controller firing takes the `unmasker` sound branch only
        // when its placement sets `Play Sound`.
        if game.reveals.chimes(fired) && scene_sfx::resident(scene_sfx::SECRET_DISCOVERED) {
            scene_sfx::play(scene_sfx::SECRET_DISCOVERED);
        }
        persist::record_secrets(r.scene, game.reveals.revealed());
    }
}
/// A hidden wall's or cracked floor's answer to an accepted hit, or to its
/// break (host/secret_breaks.py has the states each comes from).
/// Set by `collapse tute`'s `Break`; the next tick's hard-landing check takes it.
static mut FORCE_HARD_LANDING: bool = false;
#[cfg_attr(not(test), optimize(size))]
fn secret_feedback(game: &mut Game, r: &world::Region, e: world::SecretEvent) {
    use crate::secret_breaks::{FAMILY_WALL, FAMILY_WALL_TK2D};
    let wall = matches!(e.family, FAMILY_WALL | FAMILY_WALL_TK2D);
    // `Strike Nail R` at the wall's pivot, or two units under a floor's
    // owner; the port draws its nail Slash Impact there.
    let o = e.origin;
    let half = hk_sim::ONE / 2;
    // `collapse tute` has no `Strike Nail R`.
    if !e.tute {
        game.state.hit_impact(
            r,
            e.id,
            [o[0] - half, o[1] - half, o[0] + half, o[1] + half],
            game.player.x,
        );
    }
    game.state.secret_particles(r, &e, game.player.facing);
    if e.tute && e.broke {
        // `collapse tute` `Break`: `BigShake`, breakable_wall_death, break_wall_after_tutorial_area
        // (6.7 s, on the bank's own voice) and false_knight_land_1st_time at once, then `Force Hard
        // Landing` the next frame.
        camera::request(camera::Shake::Big);
        for event in [scene_sfx::BREAKABLE_WALL_DEATH, scene_sfx::FALSE_KNIGHT_LAND_1ST_TIME] {
            if scene_sfx::resident(event) {
                scene_sfx::play(event);
            }
        }
        if scene_sfx::resident(scene_sfx::BREAK_WALL_AFTER_TUTORIAL_AREA) {
            if let Some((address, rate, gain, pitch, _)) = scene_sfx::collapse_sample() {
                if address == crate::runner_audio::BANK_BASE {
                    crate::runner_audio::play_collapse(rate, pitch);
                } else {
                    audio::shared_clip(address, rate, gain, pitch);
                }
            }
        }
        unsafe { FORCE_HARD_LANDING = true };
        game.reveals.fire_driver(e.id % world::BREAKABLES_PER_SCENE);
        return;
    }
    if e.broke {
        // Both families' `Break` send `AverageShake` and play two clips at
        // once; the second rides the shared voice so the first is not cut.
        camera::request(camera::Shake::Average);
        // A scene whose bank had no room for a clip (host/scene_sfx.py prints
        // the refusals; the False Knight's room has none left) skips it.
        if scene_sfx::resident(scene_sfx::BREAKABLE_WALL_DEATH) {
            scene_sfx::play(scene_sfx::BREAKABLE_WALL_DEATH);
        }
        let second = if wall {
            scene_sfx::SECRET_DISCOVERED
        } else {
            scene_sfx::BARREL_DEATH_1
        };
        // A collapsing floor's `Break` plays breakable_wall_death alone.
        if e.family != crate::secret_breaks::FAMILY_COLLAPSE && scene_sfx::resident(second) {
            scene_sfx::play_shared(second);
        }
        game.reveals.fire_driver(e.id % world::BREAKABLES_PER_SCENE);
    } else if wall {
        // `AudioPlayRandom`: breakable_wall_hit_1 or _2 at 1:1, pitch .85..1.15.
        crate::secret_breaks::wall_hit_sound();
    } else {
        // break_floor `Hit 1` / `Hit 2`: barrel_death_1 and `EnemyKillShake`.
        if scene_sfx::resident(scene_sfx::BARREL_DEATH_1) {
            scene_sfx::play(scene_sfx::BARREL_DEATH_1);
        }
        camera::request(camera::Shake::Kill);
    }
}
/// Leave the scene through gate `g` (after its exit fade): the source scene's
/// state resets, the Knight spawns at the destination entry and `target`
/// names the destination region, which the main loop loads.
#[cfg_attr(not(test), optimize(size))]
fn take_gate(
    game: &mut Game,
    r: &world::Region,
    g: world::Gate,
    door_exit: bool,
    target: &mut Option<usize>,
) {
    let side_entry = (g.scene == 0 && g.target_scene == great_door::TARGET_SCENE)
        || (g.scene == great_door::TARGET_SCENE && g.target_scene == 0);
    let (spawn, id) = if side_entry {
        let entry = if g.target_scene == 0 {
            &great_door::RETURN_ENTRY
        } else {
            &great_door::ENTRY
        };
        (entry.spawn, entry.region)
    } else {
        (g.spawn, g.target_region)
    };
    hit_fx::clear();
    crate::hurt_fx::clear();
    ability_fx::clear();
    thorns_reset();
    // `LEAVING SCENE`: the hatchlings alive go with the Knight as a count.
    womb::leaving_scene(hero_params::get(game.settings.cheats).womb);
    game.geo.leave_scene(r.scene, geo::GEO_PARAMS);
    game.geo.reset_enemies(r.scene);
    game.vitals.add_blue_health(game.life.leave_scene());
    let facing = game.player.facing;
    blocker_roller::reset();
    dialogue::cancel();
    game.state.reset_scene(r.scene);
    game.reveals.leave_scene();
    game.enemies.reset_scene(r.scene);
    game.pusher = enemies::Pusher::OFF;
    game.shade.leave_scene();
    runner_audio::reset();
    audio::reset_movement();
    game.player = Player::spawn(spawn[0], spawn[1]);
    // The Great Door pair walks in through its audited entries; every
    // other side gate uses the same source sequence toward the scene
    // interior (a right exit enters at the destination's left gate).
    if side_entry {
        if door_exit {
            game.door.begin_entry(g.target_scene);
        } else {
            game.door
                .begin_gate_entry(g.target_scene, if g.target_scene == 0 { -1 } else { 1 });
        }
        game.player.grounded = true;
    } else if let Some(dir) = great_door::walk_in_direction(g.side, g.enters_door) {
        game.door.begin_gate_entry(g.target_scene, dir);
        game.player.facing = dir;
        game.player.grounded = true;
    } else if g.enters_door {
        game.door.begin_door_entry(g.target_scene);
        game.player.grounded = true;
    } else if matches!(g.side, 3 | world::ASCEND) {
        // Up through a top gate is in through the destination's
        // bottom one, which rises out of it rather than dropping.
        let (_, forced) = g.bottom_entry();
        let facing = if forced != 0 { forced } else { facing };
        game.player.y += great_door::BOTTOM_ENTRY_RAISE;
        game.player.facing = facing;
        game.door.begin_bottom_entry(g.target_scene, facing);
    } else {
        game.door.end_drop();
        game.player.vy = g.entry_vy();
    }
    game.nail = Nail::new();
    game.nail_response = hk_sim::NailResponse::new();
    game.thunk = hk_sim::terrain_thunk::TerrainThunk::new();
    game.focus.interrupt();
    focus_audio::interrupt();
    *target = Some(id);
    game.safe = (game.player.x, game.player.y, id);
    game.safe_facing = game.player.facing;
    game.safe_on_landing = g.entry_vy() < 0;
    if g.entry_word > 0 {
        // TransitionPoint.respawnMarker: a hazard before he lands puts him on
        // the ledge beside the hole he rose out of, not over it; after a side
        // entry (set down outside the room, host/world.py) on the ground under
        // the gate's marker, as HeroController.FinishedEnteringScene sets it.
        let (marker, _) = g.bottom_entry();
        game.safe.0 = spawn[0] + marker[0];
        game.safe.1 = spawn[1] + marker[1];
    }
    game.gate_cooldown = 90;
}

/// The Knight's one-shots that follow a state edge of one player step
/// (HeroController and the Superdash FSM, resources.assets):
/// `HeroDash` plays the dash, or `shadowDashClip` when the dash is a shade
/// dash; `DoWallJump` the wall jump; `DoDoubleJump` `doubleJumpClip`; `Update`
/// `mantisClawClip` once on the first frame of a wall slide; the Superdash
/// FSM's charge, `Ground/Wall Charged`, the burst, `Hit Wall` and `Air Cancel`.
fn hero_sounds(before: &Player, after: &Player) {
    if before.dash_left == 0 && after.dash_left > 0 {
        audio::hero_extra(if after.shadow_dashing {
            audio::SHADE_DASH
        } else {
            audio::DASH
        });
    }
    if !before.wall_locked && after.wall_locked {
        audio::hero_extra(audio::WALLJUMP);
    }
    if !before.double_jumping && after.double_jumping {
        audio::hero_extra(audio::WINGS);
    }
    if !before.wall_sliding && after.wall_sliding {
        audio::hero_extra(audio::CLAW);
    }
    use hk_sim::SuperDash as S;
    match (before.super_dash, after.super_dash) {
        (S::Off, S::Charging(_)) => ability_sound(audio::SUPER_CHARGE),
        (S::Charging(_), S::Ready) => ability_sound(audio::SUPER_READY),
        (S::Charging(_) | S::Ready, S::Travelling(_)) => ability_sound(audio::SUPER_BURST),
        (S::Travelling(_), S::Recovering(_)) => ability_sound(audio::SUPER_WALL),
        (S::Travelling(_), S::Off) if !after.grounded => ability_sound(audio::SUPER_BRAKE),
        _ => {}
    }
}

/// One of the Knight's ability one-shots from the Focus bank, once it is in SPU.
#[inline(never)]
pub(crate) fn ability_sound(index: usize) {
    if focus_audio::ready() {
        audio::ability(index, focus_audio::ABILITY_SAMPLES[index]);
    }
}

/// A boss fight wants or holds its XA song, or one is ahead in `scene`: the False Knight's room while he lives,
/// Hornet's while she is undefeated. The song takes the drive for the whole fight and so waits for what the fight
/// carries (modules.rs `fetch_pending`); asked for only at the song's cue, the fetch and install held Boss1 back 172
/// ticks after his landing and BossHornet 124 after her `Music` state. Asked for on the way in, the cue starts the song.
#[cfg(not(test))]
#[inline(never)]
pub fn boss_due(scene: usize) -> bool {
    use crate::persist::player;
    #[cfg(feature = "hornet")]
    if scene == crate::enemies::hornet::HORNET_ART_SCENE && !player(crate::persist::HORNET_1_DEFEATED) {
        return true;
    }
    music::boss_active()
        || (world::false_knight_scene() == Some(scene) && !player(crate::persist::FALSE_KNIGHT_DEFEATED))
}
