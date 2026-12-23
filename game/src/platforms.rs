//! The floating platforms (`DustyPlatform`, `LiftPlatform`) under a landing. Their dust is cooked as emitters
//! (host/hk-cook break_effects/fx.rs `collect_platforms`) that carry the platform's box.

/// The Knight landed with his feet at `at`: a DustyPlatform or LiftPlatform under them sheds its dust, at most once in
/// its `cooldownDuration` (0.45 s).
#[inline(never)]
#[optimize(size)]
pub fn landed(scene: usize, at: [i32; 2], half_width: i32) {
    static mut READY: u32 = 0;
    let now = unsafe { crate::HK_SIM_TICKS };
    if now.wrapping_sub(unsafe { READY }) as i32 <= 0 {
        return;
    }
    for e in crate::world::particles::break_effects::scene_emitters(scene) {
        let Some([w, h]) = e.platform() else { continue };
        let up = at[1] - e.origin[1];
        // The box the dust fills is the collider less its inset, so the feet stand a little over it.
        if (at[0] - e.origin[0]).abs() < w / 2 + half_width && up >= 0 && up < h / 2 + PLATFORM_REACH {
            unsafe { READY = now.wrapping_add(27) };
            crate::fx::raise(scene, usize::from(e.owner), [0; 2]);
            crate::scene_sfx::platform_dust(at);
            return;
        }
    }
}
const PLATFORM_REACH: i32 = 0xC000;
