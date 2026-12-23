//! The Knight's look clips against the cooked ability art: the state machine in
//! game/src/look_pose.rs and the loop-section frame choice in game/src/ability_art.rs.
include!("shade_runtime.rs");
#[path="../game/src/ability_art.rs"]pub mod ability_art;
/// The linked frames' row code is game/build.rs output; the clip and frame choice read only the records.
pub mod linked_art{
    pub static ABILITY_CODED:[u8;0]=[];
    pub static ABILITY_CODED_AT:[u16;0]=[];
    pub fn coded_tile(_:&'static [u8],_:&[u16],_:usize)->Option<&'static [u8]>{Some(&[])}
}
#[path="../game/src/look_pose.rs"]pub mod look_pose;
#[path="../game/src/focus_fx.rs"]mod focus_fx;

#[test]
fn spell_pickup_flashes_the_original_frame_twice_without_healing() {
    let clip = ability_art::ABILITY_CLIPS[ability_art::HEAL_FLASH];
    assert_eq!(clip.count, 1);
    focus_fx::reset();
    for tick in 0..=360 {
        if tick == 0 || tick == 300 {
            focus_fx::white_flash();
        }
        let age = tick % 300;
        let expected = (age < 60).then(|| (clip.start, (128 * (60 - age) / 60) as u8));
        assert_eq!(focus_fx::flash(), expected, "pickup tick {tick}");
        assert_eq!(focus_fx::frames(), [None; 3]);
        assert!(!focus_fx::tick(false, false, 0, 33, false));
    }
    assert_eq!(unsafe { focus_fx::HK_FOCUS_BURSTS }, 0);
    focus_fx::tick(false, true, 0, 33, false);
    assert_eq!(focus_fx::flash(), Some((clip.start, 128)));
    assert_eq!(unsafe { focus_fx::HK_FOCUS_BURSTS }, 1);
    focus_fx::reset();
}

#[test]
fn blocker_shield_poses_fit_their_packs_and_one_slot_each() {
    use ability_art::*;
    // Each single-module package includes a 20-byte directory.
    assert!(include_bytes!("../data/art-thorns.hk").len() + 20 <= 6 * 2048);
    assert!(include_bytes!("../data/art-womb.hk").len() + 20 <= 4 * 2048);
    let mut ids = std::collections::HashSet::new();
    for clip in SHELL_FIRST..SHELL_FIRST + 5 {
        assert!(ready(clip));
        let id = frame_index(clip, 0);
        assert!(ids.insert(id));
        let (w, h) = size(id).unwrap();
        assert!((1..=64).contains(&w) && (1..=64).contains(&h));
        assert!(texel_bytes(id).unwrap() <= 2048);
    }
}

#[path="../game/src/shell_bits.rs"]
mod shell_bits;

#[test]
fn blocker_bits_have_five_consecutive_linked_frames() {
    use ability_art::*;
    for i in 0..5 {
        let id = frame_index(BIT_FIRST + i, 0);
        assert_eq!(id, ABILITY_CLIPS[BIT_FIRST].start + i);
        assert!(ready(BIT_FIRST + i));
        assert!((1..=2048).contains(&texel_bytes(id).unwrap()));
    }
}

#[test]
fn splat2_covers_all_five_later_poses_in_one_slot_each() {
    use ability_art::*;
    assert!(include_bytes!("../data/art-approach.hk").len() + 20 <= 4096);
    for (i, dims) in [(50,27),(56,30),(60,31),(61,33),(64,33)].into_iter().enumerate() {
        let id = frame_index(SPLAT_FIRST + i, 0);
        assert_eq!(size(id), Some(dims));
        assert!(texel_bytes(id).unwrap() <= 2048);
        let mut keys = [0];
        let mut len = 0;
        assert!(request_parts(id..id + 1, &mut keys, &mut len));
        assert_eq!(keys[0], KEY_BASE + id as u16);
        assert!(!request_parts(id..id + 1, &mut keys, &mut len));
    }
}

#[path="../game/src/npc_pose.rs"]pub mod npc_pose;

#[test]
fn custom_conversations_start_at_frame_zero_even_late_in_a_visit() {
    npc_pose::enter_scene(26);
    for _ in 0..240 { npc_pose::tick(None, 0); }
    for speaker in [634, 634, 24] {
        for age in 0..70 {
            npc_pose::tick(Some(speaker), 0);
            assert_eq!(npc_pose::talk_age(), age);
        }
        npc_pose::tick(None, 0);
    }
    npc_pose::tick(Some(634), 0);
    npc_pose::tick(Some(24), 0);
    assert_eq!(npc_pose::talk_age(), 0);
}
