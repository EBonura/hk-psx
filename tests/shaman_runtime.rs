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
#[path = "../game/src/movement_audio.rs"]
mod movement_audio;

#[test]
fn the_pickup_owns_the_airborne_body_without_an_ordinary_landing() {
    use shaman::{ORB_TRIGGER, SHAMAN_SCENE, Shaman};
    mod generated {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/params.rs"));
    }
    use generated::PARAMS;
    struct Pd;
    impl shaman::Player for Pd {
        fn fireball(&self) -> u8 { 0 }
        fn set_fireball(&mut self, _: u8) { unreachable!() }
        fn shaman(&self) -> u8 { 2 }
        fn set_shaman(&mut self, _: u8) { unreachable!() }
    }
    let mut s = Shaman::new();
    let mut sound = movement_audio::State::new();
    // First observed Absorb position in the pre-fix east56 control.
    let mut p = hk_sim::Player::spawn(1282043, 703376);
    let mut ordinary = p;
    let floor = |_| [32 << 16, 7 << 16, 0, 7 << 16];
    let mut ordinary_landing = None;
    let mut actor_landing = None;
    for t in 0..=378 {
        let body = [p.x - PARAMS.half_width, p.y + PARAMS.bottom, p.x + PARAMS.half_width, p.y + PARAMS.top];
        assert!(body[3] >= ORB_TRIGGER[1] && body[1] <= ORB_TRIGGER[3]);
        let e = s.step(&mut Pd, SHAMAN_SCENE, body, false, 0, |_| unreachable!());
        assert_eq!(e.orb_taken, t == 0);
        if e.land {
            assert_eq!(actor_landing.replace(t), None);
        }
        if t > 0 {
            ordinary.step(PARAMS, 0, false, 1, floor);
            if ordinary.grounded {
                ordinary_landing.get_or_insert(t);
            }
        }
        let was_grounded = p.grounded;
        if !s.hold_hero(&mut p, false) {
            p.step(PARAMS, 0, false, 1, floor);
        }
        assert_eq!(p.y, 703376, "premature ordinary fall on tick {t}");
        let out = sound.tick(was_grounded, p.grounded, false, false, 12, 122);
        assert_eq!(out.landing, movement_audio::Landing::None);
    }
    assert_eq!(ordinary_landing, Some(19));
    assert_eq!(actor_landing, Some(368));
    assert!(s.step(&mut Pd, SHAMAN_SCENE, [0; 4], false, 0, |_| unreachable!()).wake);
    assert!(!s.hold_hero(&mut p, false));
}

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

#[path = "../game/src/spell_camera.rs"]
mod spell_camera;

#[test]
fn the_four_mound_tweens_return_both_actors_and_parallax_to_the_original_projection() {
    use spell_camera::{actor,depth,factor,project};
    assert_eq!([0,72,150,180,300,315].map(depth), [0,-640,-640,-320,960,0]);
    let quad = [0, 0, 320<<8, 0, 0, 240<<8, 320<<8, 240<<8];
    for age in 0..=345 {
        let t = f64::from(age);
        let sine = |u:f64| (u * std::f64::consts::FRAC_PI_2).sin();
        let z = -2.5*sine((t/72.).min(1.)) + 1.25*((t-150.)/30.).clamp(0.,1.)
            + 5.*((t-180.)/120.).clamp(0.,1.) - 3.75*sine(((t-300.)/15.).clamp(0.,1.));
        assert!((z-f64::from(depth(age))/256.).abs()<0.007);
        for scale in [26045,60693,80015] {
            let f=factor(depth(age),scale);
            let exact=1./(1.-z*f64::from(scale)/4096./(120./12f64.to_radians().tan()));
            assert!((exact-f64::from(f)/4096.).abs()<0.001);
            let world=project(&quad,160<<8,120<<8,scale,depth(age));
            let mut packet=[11,0,22,320,33,240<<16,44,(240<<16)+320,55];
            actor(&mut packet,f);
            assert_eq!([0,2,4,6,8].map(|i|packet[i]),[11,22,33,44,55]);
            for i in 0..4 {
                let xy=packet[1+i*2];
                assert_eq!(xy as i16 as i32,160+((world[2*i]+128)>>8));
                assert_eq!(xy as i32>>16,120+((world[2*i+1]+128)>>8));
            }
        }
    }
}
