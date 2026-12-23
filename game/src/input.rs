//! Main-thread-only cooperative pad service; never called from interrupt context.
use crate::input_sampler::{Fault, Sampler};
static mut SAMPLER: Sampler = Sampler::new();
/// The controller ports through the SDK's one reader for the whole program, menus and gameplay
/// alike: a poll the driver rejects reads as the last clean state instead of every button
/// released, so a held button cannot fire twice, and the first poll of a pad runs the analog
/// handshake (the game reads the left stick). See PAD-ANALOG.md.
static mut PADS: psx_pad::Controllers = psx_pad::Controllers::new();
/// The original's default controller layout on the PS1 pad, one for one.
///
/// Source: the Steam build's `Assembly-CSharp.dll` (1.5.78), `ControllerMapping..ctor`,
/// which `GameSettings.ResetGamepadSettings` installs for every gamepad type and
/// `InputHandler.MapControllerButtons` binds: jump = Action1, attack = Action3,
/// dash = RightTrigger, cast = Action2, superDash = LeftTrigger, dreamNail =
/// Action4, quickMap = LeftBumper, quickCast = RightBumper. InControl's
/// PlayStation naming puts Action1..4 on Cross, Circle, Square, Triangle, and the
/// triggers and bumpers on L2/R2 and L1/R1. The PS4 build adds the inventory on
/// the touchpad button (`InputControlType.TouchPadButton`) and pause on Options;
/// the PS1 pad has neither, so they take Select and Start. Movement is the d-pad
/// and the left stick on the same four direction actions
/// (`InputHandler.SetupNonMappableBindings`).
pub mod bind {
    use psx_pad::button;
    pub const JUMP: u16 = button::CROSS;
    pub const ATTACK: u16 = button::SQUARE;
    /// Tap casts, hold focuses (`Spell Control`'s Button Down Time).
    pub const CAST: u16 = button::CIRCLE;
    pub const DASH: u16 = button::R2;
    pub const SUPER_DASH: u16 = button::L2;
    pub const DREAM_NAIL: u16 = button::TRIANGLE;
    pub const QUICK_MAP: u16 = button::L1;
    pub const QUICK_CAST: u16 = button::R1;
    pub const INVENTORY: u16 = button::SELECT;
    pub const PAUSE: u16 = button::START;
}
/// Left-stick deflection (of 127) beyond which a push counts as a d-pad press (a push of 48 or more), per axis, so a
/// diagonal push sets two bits like a diagonal on the d-pad. Celeste's threshold
/// (pico8-psx `shared/src/input.rs`): wide enough that a worn stick registers,
/// narrow enough that centre drift (12 to 20 counts on a console SCPH-110) does
/// not. The original reads its stick through the same direction actions as the
/// d-pad (InControl, `HeroActions.left/right/up/down`), so the stick is a
/// second d-pad here as well.
const STICK_THRESHOLD: i16 = 47;
/// The Journal is the only consumer of the second stick. Read the last clean
/// poll during pause without another SIO transfer or injecting gameplay bits.
pub fn journal_page_buttons() -> u16 {
    const _: () = assert!(crate::journal::PAGE_UP == psx_pad::button::L2
        && crate::journal::PAGE_DOWN == psx_pad::button::R2);
    // SAFETY: poll_bits and the pause step run on the same main thread.
    let state = unsafe { (&*(&raw const PADS)).last(psx_pad::Port::One) };
    if !state.mode.has_sticks() {
        return 0;
    }
    crate::journal::stick_page(state.sticks.right_centered().1, STICK_THRESHOLD)
}

/// One poll of port 1 through the reader, as button bits with the left stick
/// folded into the d-pad (a pad with no sticks adds nothing). Menus, dialogue and play all
/// read the pad through `poll_bits`, so all of them answer the stick.
pub fn poll_bits() -> u16 {
    // SAFETY: a token is a logic guard, not a memory-safety one (see `psx_io::periph`); the pad
    // is polled from the main thread only, and the memory card shares SIO0 only between polls.
    let mut port = unsafe { psx_io::periph::ControllerPort::steal() };
    let state = *unsafe { &mut *(&raw mut PADS) }.poll(&mut port, psx_pad::Port::One);
    // The SDK's one stick rule: sticks count when the pad reports them (analog or config mode).
    state.buttons.bits() | psx_pad::stick_bits_of::<STICK_THRESHOLD>(&state)
}
#[no_mangle]
pub static mut HK_INPUT_POLLS: u32 = 0;
#[no_mangle]
pub static mut HK_INPUT_MISSED_VBLANKS: u32 = 0;
#[no_mangle]
pub static mut HK_INPUT_QUEUE_PEAK: u32 = 0;
#[no_mangle]
pub static mut HK_INPUT_FAULT: u32 = 0;
#[no_mangle]
pub static mut HK_INPUT_LOADING_SAMPLES: u32 = 0;
#[no_mangle]
pub static mut HK_INPUT_LOADING_TICKS: u32 = 0;
#[no_mangle]
pub static mut HK_INPUT_BLOCKED_VBLANKS: u32 = 0;
/// Samples a full input queue dropped (the simulation was 16 ticks behind).
#[no_mangle]
pub static mut HK_INPUT_DROPPED_SAMPLES: u32 = 0;
/// Simulation ticks skipped because more than `MAX_LAG` waited for it.
#[no_mangle]
pub static mut HK_INPUT_SKIPPED_TICKS: u32 = 0;
/// Most observed ticks the simulation may trail its input by before ticks are
/// skipped. Half the queue: every validated route peaks at 4 or less, and
/// the other half absorbs one render or tick of up to eight VBlanks before
/// the queue itself has to drop a sample.
pub const MAX_LAG: u32 = 8;
/// Samples polled but not yet consumed by the simulation, at the last publish.
#[no_mangle]
pub static mut HK_INPUT_PENDING: u32 = 0;
/// Samples consumed so far (one per simulated tick) and the last one's
/// buttons, for main to publish with the tick's results (HK_SIM_TICKS).
pub static mut CONSUMED: u32 = 0;
pub static mut CONSUMED_PAD: u32 = 0;
// Out of line and at size (dev 8 MiB fit, 12-06): three callers, once a poll at most.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn publish_stats() {
    unsafe {
        let stats = SAMPLER.stats();
        HK_INPUT_PENDING = SAMPLER.pending_count() as u32;
        HK_INPUT_POLLS = stats.polls;
        HK_INPUT_MISSED_VBLANKS = stats.missed_vblanks;
        HK_INPUT_QUEUE_PEAK = stats.pending_peak;
        HK_INPUT_LOADING_SAMPLES = stats.loading_samples;
        HK_INPUT_LOADING_TICKS = stats.loading_ticks;
        HK_INPUT_BLOCKED_VBLANKS = stats.blocked_vblanks;
        HK_INPUT_DROPPED_SAMPLES = stats.dropped_samples;
        HK_INPUT_SKIPPED_TICKS = stats.skipped_ticks;
        crate::HK_PAD_POLL_MAX_VBLANK_GAP = stats.max_poll_gap;
    }
}
/// The video period counter, for timing a card operation.
pub fn vblanks() -> u32 {
    psx_rt::interrupts::vblank_count()
}
/// Wait `n` video periods without servicing the pad (card retries, where the
/// card must be left alone and the sampler may not exist yet).
pub fn wait_vblanks(n: u32) {
    let end = psx_rt::interrupts::vblank_count().wrapping_add(n);
    while (psx_rt::interrupts::vblank_count().wrapping_sub(end) as i32) < 0 {
        core::hint::spin_loop();
    }
}
/// Explicitly pause input consumption for a scene replacement. Enter before
/// blocking work; all subsequent checkpoints still service pad/audio/display.
pub fn begin_scene_load(sim_clock: u32) {
    unsafe {
        if let Err(fault) = SAMPLER.begin_scene_load(sim_clock) {
            failed(fault);
        }
    }
    publish_stats();
    checkpoint();
}
/// Memory card frames own SIO0 for longer than a VBlank; count their poll
/// gaps as blocked rather than missed until the scene load ends.
pub fn begin_blocking_transfer() {
    unsafe {
        if let Err(fault) = SAMPLER.begin_blocking_transfer() {
            failed(fault);
        }
    }
}
/// Return the observed resume boundary, never an unpolled hardware timestamp.
pub fn end_scene_load() -> u32 {
    checkpoint();
    unsafe {
        match SAMPLER.end_scene_load() {
            Ok(tick) => tick,
            Err(fault) => failed(fault),
        }
    }
}
/// Use after end_scene_load to seed edge detectors from the last loading poll.
pub fn held_buttons() -> u16 {
    unsafe { SAMPLER.held_buttons() }
}
/// Controller polls the sampler has taken so far (what `HK_INPUT_POLLS` publishes
/// at the next checkpoint).
pub fn polls() -> u32 {
    unsafe { SAMPLER.stats().polls }
}
/// The buttons the last controller poll read, for `lock_requested`.
static mut LAST_POLLED: u16 = 0;
/// A route under psoxide-gate holds L3 (a button no tape and no game screen uses) from the moment
/// a scene load starts until gameplay is published; seeing it down at that point asks for
/// `lock_resume`. A player's pad never does, and the open-loop routes never do, so their
/// timing is what it always was.
pub fn lock_requested() -> bool {
    #[cfg(not(feature = "walk-lockstep"))]
    return unsafe { LAST_POLLED } & psx_pad::button::L3 != 0;
    // Once a walk has asked for the lockstep it has the lock at every load, a step that let L3 go or not.
    #[cfg(feature = "walk-lockstep")]
    return unsafe { LAST_POLLED } & psx_pad::button::L3 != 0 || unsafe { LOCKSTEP };
}
/// Route lock: end the scene load's catch-up on a poll boundary. Everything the
/// pad did since the load resumed is acknowledged as loading input, and the call
/// returns just after a fresh poll, so the simulation's first tick consumes the
/// poll after it. The caller publishes `HK_GAME_MODE = 1` at once; a closed-loop
/// route (psoxide-gate) starts its next stretch of tape at the poll count where
/// it sees that, so every disc then feeds the stretch to the simulation on the
/// same tick, whatever the region setup cost on this layout (docs/ROUTES.md,
/// "Phase"). `clock` is the last tick the simulation ran, none since the load.
pub fn lock_resume(clock: u32) -> u32 {
    begin_scene_load(clock);
    let taken = polls();
    while polls() == taken {
        checkpoint();
    }
    end_scene_load()
}
/// Walk lockstep (feature `walk-lockstep`, which only a dev disc builds; a shipping build has none of this).
///
/// A walk (psoxide-gate, `sync = "poll"`) reads guest RAM as each pad poll starts and sets the pad that
/// poll reads. The game polls once per VBlank and the simulation consumes the samples later, up to
/// `HK_INPUT_PENDING` of them behind, by as many as the layout's frame times leave waiting, so the walk
/// decided on a state some ticks old and each reaction landed on another tick on every disc. Once a
/// walk holds L3 and R3 together at a gameplay poll (a player's pad and the route tapes never do), the
/// gameplay poll is taken by the tick that consumes it, just before that tick runs, and stamped with
/// that tick: every poll then sees the state of the tick before it, on any layout. The frame, the ticks
/// it runs and the checkpoints' services are what they were; only the pad poll moves. Scene loads poll
/// on the VBlank clock as ever. It lasts until the console is switched off.
/// Lockstep polls taken (feature `walk-lockstep`, dev discs only): one per consumed gameplay tick once a
/// walk has armed the lockstep; scene loads, which poll on the VBlank clock, are not counted. Walks count
/// passes and cap waits on this word instead of `HK_INPUT_POLLS`, so a run takes the same steps on the same
/// ticks on every layout. A walk with `lockstep off` never arms it, so this stays 0 there.
#[cfg(feature = "walk-lockstep")]
#[no_mangle]
pub static mut HK_WALK_POLLS: u32 = 0;
#[cfg(feature = "walk-lockstep")]
const LOCKSTEP_ASK: u16 = psx_pad::button::L3 | psx_pad::button::R3;
#[cfg(feature = "walk-lockstep")]
static mut LOCKSTEP: bool = false;
/// The VBlank of the last checkpoint that reached the pad service in lockstep: a VBlank with no
/// checkpoint at all still counts in `HK_INPUT_MISSED_VBLANKS`.
#[cfg(feature = "walk-lockstep")]
static mut LOCKSTEP_SEEN: u32 = 0;
/// `poll_slow` is taking the lockstep poll: its clock is the tick, not the VBlank counter.
#[cfg(feature = "walk-lockstep")]
static mut LOCKSTEP_TAKING: bool = false;
#[cfg(feature = "walk-lockstep")]
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn lockstep_arm() {
    unsafe {
        LOCKSTEP = true;
        LOCKSTEP_SEEN = psx_rt::interrupts::vblank_count();
    }
}
/// A checkpoint in lockstep: true when it takes no poll (gameplay), false in a scene load, which
/// polls as ever.
#[cfg(feature = "walk-lockstep")]
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn lockstep_defer(now: u32) -> bool {
    unsafe {
        let seen = LOCKSTEP_SEEN;
        LOCKSTEP_SEEN = now;
        if SAMPLER.loading() {
            SAMPLER.resume_poll_clock(seen);
            return false;
        }
        SAMPLER.unpolled(now.wrapping_sub(seen));
        true
    }
}
/// The lockstep poll for `tick`, taken as the tick consumes it. Samples polled before the walk asked
/// for the lockstep are consumed first.
#[cfg(feature = "walk-lockstep")]
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn lockstep_poll(tick: u32) {
    unsafe {
        if SAMPLER.pending_count() != 0 {
            return;
        }
        LOCKSTEP_TAKING = true;
        poll_slow(tick);
        LOCKSTEP_TAKING = false;
        LOCKSTEP_SEEN = psx_rt::interrupts::vblank_count();
    }
}
fn failed(fault: Fault) -> ! {
    unsafe {
        HK_INPUT_FAULT = fault.code();
    }
    panic!("input sampler contract");
}
pub fn start(tick: u32) {
    unsafe {
        if let Err(fault) = SAMPLER.start(tick) {
            failed(fault);
        }
    }
}
/// The cooperative checkpoint: the presenter, the exit fade, the audio and CD services and the
/// pad poll, in that order. Called from the disc, module and VRAM loops, the scene gate and the
/// renderer's loops (render code runs on the 1 KB scratchpad stack, and the build's stack check
/// proves this fits by walking the static call graph, the fade's direct GPU writes included).
/// One copy: it is called from dozens of sites and none is hot enough to earn its own.
#[inline(never)]
pub fn checkpoint() {
    crate::presentation::checkpoint();
    crate::exit_fade::service();
    crate::music::service();
    let now = psx_rt::interrupts::vblank_count();
    if unsafe { SAMPLER.poll_due(now) } {
        poll_slow(now);
    }
}
/// `checkpoint` for code that runs on the 1 KB scratchpad stack (the renderer): the same services and pad
/// poll, but the boss song's drive commands wait for the next `checkpoint` (music.rs `service_scratch`).
/// They go through the scene core's CD slot, which the scratchpad stack has no room for, and the core's
/// rule keeps CD work off a scratchpad stack.
#[inline(never)]
pub fn checkpoint_scratch() {
    crate::presentation::checkpoint();
    crate::exit_fade::service();
    crate::music::service_scratch();
    let now = psx_rt::interrupts::vblank_count();
    if unsafe { SAMPLER.poll_due(now) } {
        poll_slow(now);
    }
}
/// Only the pad half of `checkpoint`, for code that runs inside one (an SPU
/// upload from the audio service): take a poll that has come due, and nothing
/// else, so the services are never re-entered.
#[inline]
pub fn poll_only() {
    let now = psx_rt::interrupts::vblank_count();
    if unsafe { SAMPLER.poll_due(now) } {
        poll_slow(now);
    }
}
// Keep the hardware transaction and stats publication out of idle checkpoints.
#[inline(never)]
fn poll_slow(now: u32) {
    #[cfg(feature = "walk-lockstep")]
    if unsafe { LOCKSTEP && !LOCKSTEP_TAKING } && lockstep_defer(now) {
        return;
    }
    unsafe {
        #[cfg(feature = "gate-events")]
        let missed = SAMPLER.missed();
        let result = SAMPLER.checkpoint(now, || {
            let bits = poll_bits();
            LAST_POLLED = bits;
            #[cfg(feature = "walk-lockstep")]
            if bits & LOCKSTEP_ASK == LOCKSTEP_ASK {
                lockstep_arm();
            }
            // The lockstep poll is stamped with the tick that takes it (`lockstep_poll`).
            #[cfg(feature = "walk-lockstep")]
            if LOCKSTEP_TAKING {
                HK_WALK_POLLS = HK_WALK_POLLS.wrapping_add(1);
                return (now, bits);
            }
            (psx_rt::interrupts::vblank_count(), bits)
        });
        match result {
            Ok(false) => {}
            Ok(true) => {
                publish_stats();
                #[cfg(feature = "gate-events")]
                {
                    let more = SAMPLER.missed().wrapping_sub(missed);
                    if more != 0 {
                        crate::gate_probe::event(16, more, crate::gate_probe::stall_ctx());
                    }
                }
            }
            Err(fault) => failed(fault),
        }
    }
}
/// Before a catch-up run to `now`: if more than `MAX_LAG` ticks wait, skip
/// the oldest so the run starts `MAX_LAG` behind, and return the tick to
/// continue from (the simulation clock after the skip).
pub fn bound_lag(now: u32) -> Option<u32> {
    let skipped = unsafe {
        match SAMPLER.bound_lag(now, MAX_LAG) {
            Ok(skipped) => skipped,
            Err(fault) => failed(fault),
        }
    };
    if skipped.is_some() {
        publish_stats();
    }
    skipped
}
/// The original reads input in Update and moves the Hero in the next
/// FixedUpdate, which runs at 50 Hz while the screen refreshes at 60: five of
/// every six frames hold a FixedUpdate and one holds none. A press read in a
/// frame therefore moves the Knight on the next frame when that one has a
/// step and a frame later when it has not, 1 or 2 ticks, 7/6 on average. Its
/// menus, dialogue and shop answer in Update, at once. With `original-latency`
/// (on by default) the Knight's simulation takes LEFT, RIGHT and CROSS from the
/// tick before (`hero_latency`) on the ticks that hold a step (`STEP_PHASE`)
/// and keeps what the last step took on the one that holds none, while no menu,
/// panel or prompt reads the pad (frame::menu_reads_pad); everything else, and
/// the Knight while one does, reads the pad as polled. The phase starts at a
/// step after every scene load, as the original's accumulator carries none
/// across a load that is worth copying. After a scene load the previous tick
/// is the last loading poll (`seed_latency`).
/// The phase after a load: zero has no step on the first tick, then
/// five ticks with one. Any of 0..=5 is as good as the others,
/// a live original's accumulator being wherever its frame times left it; the
/// route tapes, which are open-loop, pin one that keeps their fights going
/// (`HK_LATENCY_PHASE` overrides it for the build, to find such a one; the
/// even phases carry journey-kings through, the odd ones do not).
#[cfg(feature = "original-latency")]
const PHASE_AT_LOAD: u8 = match option_env!("HK_LATENCY_PHASE") { Some(s) => (s.as_bytes()[0] - b'0') % 6, None => 0 };
#[cfg(feature = "original-latency")]
static mut LATENCY: crate::hero_pad::Latency = crate::hero_pad::Latency::new(PHASE_AT_LOAD);
/// The Knight's view of this tick's pad: `raw` with the late buttons of the
/// previous consumed tick. Call once per consumed tick, before anything skips it.
#[inline]
pub fn hero_latency(raw: u16) -> u16 {
    #[cfg(feature = "original-latency")]
    unsafe {
        return (*(&raw mut LATENCY)).delayed(raw);
    }
    #[cfg(not(feature = "original-latency"))]
    raw
}
/// Whether this tick holds one of the original's 50 Hz steps; ask after `hero_latency`.
#[inline]
pub fn source_step() -> bool {
    #[cfg(feature = "original-latency")]
    unsafe {
        return (*(&raw const LATENCY)).stepped();
    }
    #[cfg(not(feature = "original-latency"))]
    true
}
/// The pad the Knight reads this tick (hero_pad.rs `hero`): as polled while a menu, panel or prompt reads
/// the pad, else `delayed`, this tick's `hero_latency`.
#[inline]
pub fn hero_pad(raw: u16, delayed: u16, menu: bool) -> u16 {
    #[cfg(feature = "original-latency")]
    unsafe {
        return (*(&raw mut LATENCY)).hero(raw, delayed, menu);
    }
    #[cfg(not(feature = "original-latency"))]
    raw
}
/// After a scene load or card write: the tick before the next one is the last
/// loading poll, whose hold the sampler resumes from.
#[inline]
pub fn seed_latency() {
    #[cfg(feature = "original-latency")]
    unsafe {
        (*(&raw mut LATENCY)).seed(SAMPLER.held_buttons(), PHASE_AT_LOAD);
    }
}
/// Scene-load telemetry for the route phase study (`load-log`, implied by
/// default): per scene-gate load, four words. Poll count and VBlank count
/// when the load resumed, then the same two when the region setup that follows
/// published `HK_GAME_MODE = 1`. The difference of the poll counts is how many
/// ticks of held pad the simulation owes before a closed-loop stretch starts.
#[cfg(feature = "load-log")]
#[no_mangle]
pub static mut HK_LOAD_LOG: [u32; 64] = [0; 64];
/// Loads logged so far (the log keeps the last sixteen).
#[cfg(feature = "load-log")]
#[no_mangle]
pub static mut HK_LOAD_LOG_COUNT: u32 = 0;
#[cfg(feature = "load-log")]
pub fn log_resume() {
    unsafe {
        let i = (HK_LOAD_LOG_COUNT as usize & 15) * 4;
        HK_LOAD_LOG[i] = polls();
        HK_LOAD_LOG[i + 1] = psx_rt::interrupts::vblank_count();
    }
}
#[cfg(feature = "load-log")]
pub fn log_published() {
    unsafe {
        let i = (HK_LOAD_LOG_COUNT as usize & 15) * 4;
        HK_LOAD_LOG[i + 2] = polls();
        HK_LOAD_LOG[i + 3] = psx_rt::interrupts::vblank_count();
        HK_LOAD_LOG_COUNT = HK_LOAD_LOG_COUNT.wrapping_add(1);
    }
}
/// Route re-encoding telemetry (`tick-log`): per consumed tick, the poll
/// ordinal of its sample and whether the Knight read it late (bit 31).
#[cfg(feature = "tick-log")]
#[no_mangle]
pub static mut HK_TICK_LOG: [u32; 16] = [0; 16];
#[cfg(feature = "tick-log")]
#[no_mangle]
pub static mut HK_TICK_LOG_COUNT: u32 = 0;
#[cfg(feature = "tick-log")]
pub fn log_tick(hero: bool) {
    unsafe {
        let ordinal = SAMPLER
            .stats()
            .polls
            .wrapping_sub(SAMPLER.pending_count() as u32);
        HK_TICK_LOG[(HK_TICK_LOG_COUNT & 15) as usize] = ordinal | (u32::from(hero) << 31);
        HK_TICK_LOG_COUNT = HK_TICK_LOG_COUNT.wrapping_add(1);
    }
}
pub fn consume(tick: u32) -> u16 {
    // The main-loop clock read can cross VBlank after its preceding checkpoint.
    // Observe actual current time before consuming; never poll a historical tick.
    checkpoint();
    #[cfg(feature = "walk-lockstep")]
    if unsafe { LOCKSTEP } {
        lockstep_poll(tick);
    }
    unsafe {
        match SAMPLER.consume(tick) {
            Ok(bits) => {
                CONSUMED = CONSUMED.wrapping_add(1);
                CONSUMED_PAD = bits as u32;
                bits
            }
            Err(fault) => failed(fault),
        }
    }
}
