//! Native run of the Snail Shaman's state machine (`game/src/shaman.rs`)
//! against the real PlayerData bit numbers. The guest half (drawing, the
//! static, the linked frames) is out of the test build.
#![allow(dead_code)]
#[path = "../game/src/persist.rs"]
mod persist;
mod shade {
    #[derive(Clone, Copy)]
    pub struct Clip { pub start: usize, pub count: usize, pub fps: u32, pub wrap: u8 }
}
#[path = "../game/src/shaman.rs"]
mod shaman;
#[path = "../game/src/read_state.rs"]
mod read_state;

#[test]
fn speedup_cannot_summon_the_orb_or_open_the_gate_before_the_last_page() {
    use shaman::{Phase, Shaman, Talk, KILLED_TRIGGER, MEETING_TRIGGER, SHAMAN_SCENE};
    struct Pd(u8, u8);
    impl shaman::Player for Pd {
        fn fireball(&self) -> u8 { self.1 }
        fn set_fireball(&mut self, value: u8) { self.1 = value }
        fn shaman(&self) -> u8 { self.0 }
        fn set_shaman(&mut self, value: u8) { self.0 = value }
    }
    for (mut pd, body, talk) in [
        (Pd(0, 0), MEETING_TRIGGER, Talk::Meet),
        (Pd(4, 1), KILLED_TRIGGER, Talk::KilledBlocker1),
        (Pd(5, 1), KILLED_TRIGGER, Talk::KilledBlocker2),
    ] {
        let mut s = Shaman::new();
        let start = pd.0;
        assert!(s.step(&mut pd, SHAMAN_SCENE, body, true, 0x10, |_| unreachable!()).opened);
        for (page, lines) in talk.pages().iter().enumerate() {
            let mut reveal = read_state::Reveal::new(100);
            let mut calls = 0;
            let mut tick = |s: &mut Shaman, bits, now| {
                s.step(&mut pd, SHAMAN_SCENE, body, true, bits, |current| {
                    assert_eq!(current, *lines);
                    calls += 1;
                    reveal.continue_page(now, current.iter().map(|line| line.len()).sum())
                })
            };
            assert_eq!(s.phase, Some(Phase::Talk(talk, page)));
            for (bits, now) in [(0, 100), (0x2000, 101), (0x2000, 400), (0, 401)] {
                assert!(!tick(&mut s, bits, now).open_gate);
                assert_eq!(s.phase, Some(Phase::Talk(talk, page)), "early input at {now}");
            }
            let final_page = page + 1 == talk.pages().len();
            let event = tick(&mut s, 0x2000, 402);
            assert_eq!(event.open_gate, final_page && talk != Talk::Meet);
            assert_eq!(calls, 2, "only fresh edges go to the typewriter");
            assert_eq!(reveal.units(102), 53, "one ordinary tick then one fast tick");
        }
        assert_eq!(pd.0, start);
        assert_eq!(s.phase, Some(if talk == Talk::Meet { Phase::Summon(0) } else { Phase::Gate(0) }));
    }
}
