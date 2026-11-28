//! Quit to Menu: the program starts again at its title.
//!
//! The source's `ReturnToMainMenu` saves and loads the menu scene; everything the run built is
//! dropped with the scene. Here the run lives in a few hundred statics and the title is boot-only
//! code, so the program is not unwound by hand: the scene core loads it from the disc again and
//! enters it as a switch does (psx-core `switch` to the table's boot scene, this program's own
//! row). `_start` then clears and reloads every static, and `main` reads the card and opens the
//! title as at power-on. The save is written first (main.rs).

/// The switch's first argument word, so the program it starts knows it came from Quit to Menu
/// and skips the boot splash ("QUIT").
const MAGIC: u32 = 0x5449_5551;

/// Whether this run was started by Quit to Menu: the core's handoff block is valid and carries
/// the quit's argument. A power-on, a reset or a launcher's switch leaves other words there.
pub fn entered() -> bool {
    psx_core::link::block_valid()
        && psx_core::link::block_word(psx_core::abi::block::OFF_ARGS) == MAGIC
}

/// Hand the drive back to the scene core and start this program again at its title. Never
/// returns: a refusal (no scene table, or a row this core will not enter) has nothing to go back
/// to that is sound, so it is the core's fatal screen with the core's code.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn to_title() -> ! {
    // The XA player and the stream engine drive the controller themselves: both stop, and the
    // drive is paused, before the core reads anything.
    crate::music::stop();
    crate::disc::stop_for_exit();
    // The core's waits would call into this program's code, which the load overwrites, and the
    // program's interrupt handler must not answer the drive while the core polls it.
    psx_core::link::set_idle_hook(None);
    // SAFETY: interrupts stay off; the switch enters the new program with its own `_start`.
    let _ = unsafe { psx_rt::critical_section::acquire() };
    // The core no longer knows what the drive did: it proves it stopped before its read.
    psx_core::link::release();
    let mut table = [0u32; 64];
    let code = match psx_core::link::read_table(&mut table) {
        Ok(_) => psx_core::link::switch(
            psx_core::abi::table::boot_scene(&table),
            &[MAGIC, 0, 0, 0],
            &mut table,
        ),
        Err(code) => code,
    };
    psx_core::link::fatal(code)
}
