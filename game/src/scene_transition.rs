//! Scene-gate ownership handoff. Spatial region changes never enter this path.
//! All outgoing GPU work and Room borrows end before the arena is reclaimed.
use psx_io::cd::retry::Notice;
#[no_mangle]
pub static mut HK_SCENE_GATE_LOADS: u32 = 0;
#[no_mangle]
pub static mut HK_SCENE_GATE_TICKS: u32 = 0;
/// VBlank at which the gate's screen went fully black (the exit fade's last
/// step, or the blackout when no fade was armed), and VBlanks of black the
/// last gate load had behind it when the picture came back.
static mut BLACK_AT: u32 = 0;
#[no_mangle]
pub static mut HK_GATE_BLACK_CREDIT: u32 = 0;
/// Room loads that began again, and why the last one did (`disc::LoadError`).
#[no_mangle]
pub static mut HK_SCENE_GATE_RETRIES: u32 = 0;
#[no_mangle]
pub static mut HK_SCENE_GATE_ERROR: u32 = 0;
/// The framebuffer row on screen during a load.
static mut SHOWN: u16 = 0;
/// What is written there now: 0 nothing, else `Notice` (1 a sector being tried again, 2 the lid).
#[no_mangle]
pub static mut HK_LOAD_NOTICE: u32 = 0;
/// Say on the black screen why a load is taking so long, or take it away again. Drawn at once through the
/// port, as the exit fade's last frame is, and only after it.
/// The glyph sheet is the title's: no load writes it over.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn tell(notice: Notice) {
    if unsafe { HK_LOAD_NOTICE } != notice as u32 && !crate::exit_fade::active() {
        unsafe { HK_LOAD_NOTICE = notice as u32 };
        crate::exit_fade::clear();
        const LID: &str = "Please close the disc lid.";
        const AGAIN: &str = "DISC READ ERROR. CLEAN THE DISC";
        let (x, line) = match notice {
            Notice::None => return,
            Notice::Lid => (const { crate::dialogue::centred(LID) }, LID),
            Notice::Reading => (const { crate::dialogue::centred(AGAIN) }, AGAIN),
        };
        crate::exit_fade::aim(unsafe { SHOWN });
        crate::dialogue::draw_line(x, 112, line);
        // The blackout without a fade turned the picture off.
        psx_io::gpu::write_display_control(psx_hw::gpu::gp1::display_enable(true));
    }
}
pub fn mark_black(vblank: u32) {
    unsafe {
        BLACK_AT = vblank;
    }
}
#[inline(never)]
/// `shown` and `other` are the framebuffer rows of the frame on screen and of
/// the other buffer: an exit fade still running finishes from them.
#[cfg_attr(not(test), optimize(size))]
pub fn load(
    cache: &mut crate::disc::Cache,
    vram: &mut crate::vram_cache::Cache,
    region: usize,
    clock: u32,
    shown: u16,
    other: u16,
) -> u32 {
    assert!(!crate::render::dma_pending() && !crate::presentation::pending());
    crate::gate_probe::load_start(0);
    crate::gate_probe::set(crate::gate_probe::PREP);
    crate::input::begin_scene_load(clock);
    // The load owns the drive; area music plays on from its FIFO.
    crate::disc::begin_load();
    crate::music::begin_gate(crate::world::scene_of(region));
    // An exit fade in progress keeps the last frame on screen and finishes
    // from it while the load runs (it needs no texture or scene byte);
    // otherwise queue the blackout at VBlank before touching either.
    let fading = crate::exit_fade::armed();
    if !fading {
        // The presenter applies the word at the next edge with GPUSTAT bit 24 up, never held by the cap.
        crate::presentation::set_display_enabled(false);
        while psx_rt::present::is_flip_pending() {
            crate::input::checkpoint();
        }
        crate::gate_probe::note(22, psx_rt::interrupts::vblank_count());
        mark_black(psx_rt::interrupts::vblank_count());
    }
    psx_gpu::draw_sync();
    crate::render::release_scene();
    vram.release();
    if fading {
        crate::exit_fade::start(shown, other);
    } else {
        psx_gpu::fill_rect(0, 0, 320, 480, 0, 0, 0);
        psx_gpu::draw_sync();
    }
    // A gate the Knight walked into: the room's stream tail may follow the load.
    #[cfg(not(test))]
    crate::disc::defer_tail(true);
    unsafe { SHOWN = shown };
    // The reads are tried again below this (disc.rs `cd_stream`). What arrives here is a chunk that read
    // without an error and is not what the disc holds: read the room again from the start, for as long as
    // it takes. There is no going back, the old room's bytes are gone.
    while let Err(error) = cache.select(region) {
        unsafe {
            HK_SCENE_GATE_RETRIES = HK_SCENE_GATE_RETRIES.saturating_add(1);
            HK_SCENE_GATE_ERROR = error as u32;
        }
        cache.begin_again();
        tell(Notice::Reading);
    }
    tell(Notice::None);
    #[cfg(not(test))]
    crate::disc::defer_tail(false);
    // Nothing of the new scene is shown before the fade has reached black.
    while crate::exit_fade::active() {
        crate::input::checkpoint();
    }
    crate::gate_probe::set(crate::gate_probe::DISPLAY);
    vram.admit_scene(region, cache.atlases_ready());
    crate::presentation::set_display_enabled(true);
    while psx_rt::present::is_flip_pending() {
        crate::input::checkpoint();
    }
    crate::disc::end_load();
    let now = crate::input::end_scene_load();
    crate::gate_probe::display_on();
    unsafe {
        HK_GATE_BLACK_CREDIT = psx_rt::interrupts::vblank_count().wrapping_sub(BLACK_AT);
        HK_SCENE_GATE_LOADS = HK_SCENE_GATE_LOADS.saturating_add(1);
        HK_SCENE_GATE_TICKS = HK_SCENE_GATE_TICKS.saturating_add(now.wrapping_sub(clock));
    }
    now
}
