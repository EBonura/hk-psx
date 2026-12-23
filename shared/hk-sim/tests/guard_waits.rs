use hk_sim::husk_guard::{ATTACK_TICKS, COOLDOWN_TICKS, RECOIL_TICKS};

// The original Zombie Guard Wait action zeros its timer on entry. OnUpdate adds
// one deltaTime and fires when the timer is >= the configured number of seconds.
#[test]
fn guard_club_waits_reach_their_deadline_on_the_first_eligible_tick() {
    for (state, ticks, milliseconds) in [
        ("Attack", ATTACK_TICKS, 201),
        ("Attack Recoil", RECOIL_TICKS, 140),
        ("Cooldown", COOLDOWN_TICKS, 210),
    ] {
        let elapsed = u32::from(ticks) * 1000;
        let deadline = milliseconds * 60;
        assert!(elapsed >= deadline, "{state} ends early at tick {ticks}");
        assert!(elapsed - 1000 < deadline, "{state} ends late at tick {ticks}");
    }
}
