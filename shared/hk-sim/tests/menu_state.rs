#![allow(dead_code)] // includes game modules by path and exercises part of each
                     // cheats asks the board what a hit costs and charges, and reconciles
                     // the all-charms grant. The real module links the cooked catalogue this harness
                     // has no manifest directory for, and an empty board composes to the base
                     // anyway, so the contract is stubbed here; tests/charms_runtime.rs exercises
                     // the real one.
mod charms {
    pub fn grant_all(_: bool) {}
    pub fn on_damage(_: &mut hk_sim::Vitals, _: hk_sim::VitalParams) {}
    pub fn damage_taken(damage: u16) -> u16 {
        damage
    }
}
// The cached live parameters `cheats::params` reads: the cooked base, the
// shop, the charms, then the cheats. The real module (game/src/hero_params.rs)
// composes the shop and the board, which are not linked here, and an empty
// board in a shop nobody visited composes to the base anyway, so only the
// cheats are applied; tests/charms_runtime.rs exercises the real one.
mod hero_params {
    pub fn vitals(cheats: crate::cheats::Settings) -> hk_sim::VitalParams {
        unreachable!("this harness never reads the live parameters")
    }
}
#[allow(clippy::all, unexpected_cfgs)] // game source, linted with the game
#[path = "../../../game/src/cheats.rs"]
mod cheats;
// menu_state sizes the save screen by the profile count.
mod save {
    pub const PROFILES: usize = 4;
}
#[allow(clippy::all, unexpected_cfgs)] // game source, linted with the game
#[path = "../../../game/src/menu_state.rs"]
mod menu_state;
use menu_state::*;
fn tap(s: &mut State, b: u16) -> bool {
    assert!(!s.step(0));
    s.step(b)
}
#[test]
fn first_confirm_preserves_direct_start_and_default_levels() {
    // Start Game opens the save screen; confirming a slot is what starts.
    for b in [START, CROSS, START | CROSS, START | DOWN] {
        let mut s = State::new();
        assert!(!s.step(b));
        assert_eq!(s.page, Page::Profiles);
        assert!(!s.step(0));
        assert!(s.step(CROSS));
        assert_eq!(s.profile, Some(0));
        assert_eq!(s.settings, Settings::new());
    }
}
#[test]
fn options_apply_actual_settings_and_return_without_starting() {
    let mut s = State::new();
    tap(&mut s, DOWN);
    tap(&mut s, CROSS);
    assert_eq!(s.page, Page::Options);
    tap(&mut s, LEFT);
    assert_eq!(s.settings.sfx, 9);
    tap(&mut s, DOWN);
    tap(&mut s, LEFT);
    assert_eq!(s.settings.ambience, 9);
    tap(&mut s, CIRCLE);
    assert_eq!(s.page, Page::Main);
    assert_eq!(s.selected, 1);
    tap(&mut s, UP);
    assert!(!tap(&mut s, START));
    assert!(tap(&mut s, CROSS));
    assert_eq!(
        s.settings,
        Settings {
            sfx: 9,
            ambience: 9,
            ..Settings::new()
        }
    );
}
#[test]
fn controls_and_back_are_functional_and_confirm_never_retriggers_while_held() {
    let mut s = State::new();
    tap(&mut s, UP);
    tap(&mut s, UP);
    tap(&mut s, CROSS);
    assert_eq!(s.page, Page::Controls);
    for _ in 0..100 {
        assert!(!s.step(CROSS));
        assert_eq!(s.page, Page::Controls);
    }
    tap(&mut s, START);
    assert_eq!(s.page, Page::Main);
    assert_eq!(s.selected, 2);
    for _ in 0..100 {
        assert!(!s.step(START));
        assert_eq!(s.page, Page::Main);
    }
    assert_eq!(MAIN_ITEMS.len(), 4);
    assert_eq!(OPTION_ITEMS.len(), 8);
    assert_eq!(CONTROL_LINES.len(), 10);
}
#[test]
fn held_directions_repeat_at_bounded_cadence_and_opposites_cancel() {
    let mut s = State::new();
    s.step(DOWN);
    assert_eq!(s.selected, 1);
    for _ in 0..19 {
        s.step(DOWN);
        assert_eq!(s.selected, 1);
    }
    s.step(DOWN);
    assert_eq!(s.selected, 2);
    for _ in 0..4 {
        s.step(DOWN);
        assert_eq!(s.selected, 2);
    }
    s.step(DOWN);
    assert_eq!(s.selected, 3);
    for _ in 0..60 {
        s.step(UP | DOWN);
        assert_eq!(s.selected, 3);
    }
    s.step(DOWN);
    assert_eq!(s.selected, 0);
}
#[test]
fn volume_limits_are_clamped_and_other_rows_cannot_change_them() {
    let mut s = Settings::new();
    assert!(!s.adjust(0, 1));
    assert!(!s.adjust(99, -1));
    for _ in 0..20 {
        s.adjust(0, -1);
    }
    assert_eq!(s.sfx, 0);
    assert!(!s.adjust(0, -1));
    assert_eq!(s.ambience, 10);
    assert!(s.adjust(0, 127));
    assert_eq!(s.sfx, 10);
    assert!(s.adjust(1, -128));
    assert_eq!(s.ambience, 0);
    let mut m = State::new();
    tap(&mut m, DOWN);
    tap(&mut m, CROSS);
    tap(&mut m, UP);
    assert_eq!(m.selected, OPTION_BACK);
    let old = m.settings;
    tap(&mut m, LEFT);
    assert_eq!(m.settings, old);
    tap(&mut m, CROSS);
    assert_eq!(m.page, Page::Main);
}

#[test]
fn title_cheats_are_explicit_and_confirm_does_not_start_game() {
    let mut s = State::new();
    tap(&mut s, UP);
    tap(&mut s, CROSS);
    assert_eq!(s.page, Page::Cheats);
    assert!(!tap(&mut s, CROSS));
    assert!(s.settings.cheats.invincible);
    for _ in 0..100 {
        assert!(!s.step(CROSS));
    }
    assert!(s.settings.cheats.invincible);
    tap(&mut s, DOWN);
    tap(&mut s, RIGHT);
    assert!(s.settings.cheats.max_nail);
    tap(&mut s, CIRCLE);
    assert_eq!(s.page, Page::Main);
    assert_eq!(s.selected, 3);
    tap(&mut s, DOWN);
    assert!(!tap(&mut s, CROSS));
    assert!(s.settings.cheats.invincible);
}

#[test]
fn music_is_independent_clamped_and_back_preserves_it() {
    let mut s = State::new();
    assert_eq!(s.settings.music, 10);
    tap(&mut s, DOWN);
    tap(&mut s, CROSS);
    tap(&mut s, DOWN);
    tap(&mut s, DOWN);
    assert_eq!(s.selected, 2);
    assert_eq!(OPTION_ITEMS[s.selected], "Music");
    for _ in 0..15 {
        tap(&mut s, LEFT);
    }
    assert_eq!(s.settings.music, 0);
    assert_eq!((s.settings.sfx, s.settings.ambience), (10, 10));
    tap(&mut s, RIGHT);
    assert_eq!(s.settings.music, 1);
    tap(&mut s, CROSS);
    assert_eq!(s.page, Page::Options);
    assert_eq!(s.settings.music, 1);
    tap(&mut s, DOWN);
    assert_eq!(OPTION_ITEMS[s.selected], "Brightness");
    for _ in 0..4 {
        tap(&mut s, DOWN);
    }
    assert_eq!(OPTION_ITEMS[s.selected], "Back");
    assert!(!tap(&mut s, CROSS));
    assert_eq!(s.page, Page::Main);
    assert_eq!(s.selected, 1);
    tap(&mut s, CROSS);
    tap(&mut s, CIRCLE);
    tap(&mut s, UP);
    assert!(!tap(&mut s, START));
    assert!(tap(&mut s, CROSS));
    assert_eq!(s.settings.music, 1);
}

#[test]
fn brightness_and_screen_position_step_within_their_limits_and_print_signed() {
    let mut s = Settings::new();
    assert_eq!((s.brightness, s.screen_x, s.screen_y), (0, 0, 0));
    assert!(s.adjust(3, 1));
    assert_eq!(s.brightness, 1);
    assert!(s.adjust(3, -127));
    assert_eq!(s.brightness, -BRIGHT_STEPS);
    assert!(!s.adjust(3, -1));
    assert!(s.adjust(3, 127));
    assert_eq!(s.brightness, BRIGHT_STEPS);
    assert!(!s.adjust(3, 1));
    for row in [4, 5] {
        for _ in 0..40 {
            s.adjust(row, 1);
        }
        assert!(!s.adjust(row, 1));
        for _ in 0..40 {
            s.adjust(row, -1);
        }
        assert!(!s.adjust(row, -1));
    }
    assert_eq!((s.screen_x, s.screen_y), (-SCREEN_RANGE, -SCREEN_RANGE));
    // Nothing but its own row moves a value.
    assert_eq!((s.sfx, s.ambience, s.music), (10, 10, 10));
    assert!(!s.adjust(OPTION_BACK, 1));
    let mut out = [0u8; 3];
    assert_eq!(signed(0, &mut out), "0");
    assert_eq!(signed(3, &mut out), "+3");
    assert_eq!(signed(-2, &mut out), "-2");
    assert_eq!(signed(16, &mut out), "+16");
    assert_eq!(signed(-16, &mut out), "-16");
    assert_eq!(signed(-10, &mut out), "-10");
    // Through the page: Down to Brightness, Right twice.
    let mut m = State::new();
    tap(&mut m, DOWN);
    tap(&mut m, CROSS);
    for _ in 0..3 {
        tap(&mut m, DOWN);
    }
    assert_eq!(OPTION_ITEMS[m.selected], "Brightness");
    tap(&mut m, RIGHT);
    tap(&mut m, RIGHT);
    assert_eq!(m.settings.brightness, 2);
    assert_eq!(
        (m.settings.sfx, m.settings.ambience, m.settings.music),
        (10, 10, 10)
    );
}

#[test]
fn the_style_row_cycles_through_the_available_styles_and_wraps() {
    assert_eq!(OPTION_ITEMS[STYLE_ROW], "Menu style");
    assert_eq!(STYLE_ROW + 1, OPTION_BACK);
    // Modern first: the source's 1.5.0 default (`MenuStyles.StyleDefault`, the last of the list).
    let mut s = Settings::new();
    assert_eq!(STYLE_NAMES[usize::from(s.style)], "Modern");
    assert_eq!(usize::from(DEFAULT_STYLE), STYLE_NAMES.len() - 1);
    // The list wraps both ways, one step a press however far the delta reaches.
    assert!(s.adjust(STYLE_ROW, 1));
    assert_eq!(STYLE_NAMES[usize::from(s.style)], "Classic");
    assert!(s.adjust(STYLE_ROW, -100));
    assert_eq!(STYLE_NAMES[usize::from(s.style)], "Modern");
    assert!(!s.adjust(STYLE_ROW, 0));
    // The four styles with unlock keys are skipped until their keys are set (`MenuStyle.IsAvailable`).
    for locked in ["Infected", "Shade", "Steel", "Eternal"] {
        let i = STYLE_NAMES.iter().position(|n| *n == locked).unwrap();
        assert!(!s.available(i), "{locked}");
    }
    s.style = 3;
    assert!(s.adjust(STYLE_ROW, 1));
    assert_eq!(STYLE_NAMES[usize::from(s.style)], "Voidheart");
    for (keys, name) in [(1, "Infected"), (2, "Shade"), (4, "Steel"), (8, "Eternal")] {
        let mut t = Settings::new();
        t.unlocked = keys;
        t.style = 3;
        assert!(t.adjust(STYLE_ROW, 1));
        assert_eq!(STYLE_NAMES[usize::from(t.style)], name);
    }
    // The ten styles are all the options row can reach once every key is set.
    s.unlocked = ALL_STYLE_KEYS;
    s.style = 0;
    let mut seen = vec![STYLE_NAMES[0]];
    for _ in 1..STYLE_NAMES.len() {
        assert!(s.adjust(STYLE_ROW, 1));
        seen.push(STYLE_NAMES[usize::from(s.style)]);
    }
    assert_eq!(seen, STYLE_NAMES);
    // Nothing else moved.
    assert_eq!((s.sfx, s.ambience, s.music, s.brightness), (10, 10, 10, 0));
    // Through the page: Cross on the row steps to the next style, Left and Right step either way.
    let mut m = State::new();
    tap(&mut m, DOWN);
    tap(&mut m, CROSS);
    assert_eq!(m.page, Page::Options);
    for _ in 0..STYLE_ROW {
        tap(&mut m, DOWN);
    }
    assert_eq!(m.selected, STYLE_ROW);
    tap(&mut m, CROSS);
    assert_eq!(m.settings.style, 0);
    assert_eq!(m.page, Page::Options);
    tap(&mut m, LEFT);
    assert_eq!(m.settings.style, 9);
    tap(&mut m, RIGHT);
    assert_eq!(m.settings.style, 0);
}

#[test]
fn the_cheats_page_ends_with_the_unlock_action_and_back() {
    assert_eq!(UNLOCK_ROW, CHEAT_ITEMS.len());
    assert_eq!(CHEAT_BACK, UNLOCK_ROW + 1);
    let mut m = State::new();
    // Up from the first row wraps to Cheats; into the page; Up wraps to Back, Up again to the action.
    tap(&mut m, UP);
    tap(&mut m, CROSS);
    assert_eq!((m.page, m.selected), (Page::Cheats, 0));
    tap(&mut m, UP);
    assert_eq!(m.selected, CHEAT_BACK);
    tap(&mut m, UP);
    assert_eq!(m.selected, UNLOCK_ROW);
    assert_eq!(m.settings.unlocked, 0);
    tap(&mut m, CROSS);
    assert_eq!(m.settings.unlocked, ALL_STYLE_KEYS);
    // It toggles nothing: the cheat bits stay as they were.
    assert_eq!(m.settings.cheats.bits(), 0);
    tap(&mut m, DOWN);
    tap(&mut m, CROSS);
    assert_eq!((m.page, m.selected), (Page::Main, 3));
}

#[test]
fn the_prompt_and_its_proportional_label_stay_together_inside_the_screen() {
    for label in ["Inspect", "Rest", "Enter", "Ascend", "Descend", "Shop", "Listen", "Travel"] {
        let width: i16 = label.bytes().map(|c| caps_glyph(c).unwrap().3).sum();
        for x in -64..=384 {
            let (centre, left) = prompt_layout(x, label);
            assert!(left >= 4 && left + width <= 316, "{label} at {x} spans {left} + {width}");
            assert!((24..=296).contains(&centre), "keep the ornament visible");
            assert_eq!(left + width / 2, centre, "{label} at {x}");
            if (40..=280).contains(&x) {
                assert_eq!(i32::from(centre), x, "keep the original marker when it fits");
            }
        }
    }
}

#[path = "../../../game/src/pad_actions.rs"]
#[allow(dead_code)]
mod pad_actions;

/// The Controls page and the cheat labels name no button in words: each line shows its actions' controller
/// icons (a token is `TOKEN` plus the action's number, pad_actions.rs), in this order, and keeps the action's label.
#[test]
fn control_lines_show_their_actions_as_icons_and_keep_the_labels() {
    use pad_actions::*;
    let tokens = |line: &str| -> Vec<u8> { line.bytes().filter(|b| *b < 32).map(|b| b - TOKEN).collect() };
    let want: [(&[u8], &str); 10] = [
        (&[LEFT, RIGHT, MOVE], "move"),
        (&[JUMP, ATTACK], "jump"),
        (&[UP, ATTACK], "nail up"),
        (&[DOWN, ATTACK], "pogo"),
        (&[CAST], "Focus (hold)"),
        (&[QUICK_CAST, DASH], "dash"),
        (&[SUPER_DASH], "Crystal Heart"),
        (&[DREAM_NAIL], "Dream Nail"),
        (&[QUICK_MAP, INVENTORY], "charms"),
        (&[PAUSE, UP], "inspect"),
    ];
    for (line, (actions, label)) in CONTROL_LINES.iter().zip(want) {
        assert_eq!(tokens(line), actions, "{line:?}");
        assert!(line.contains(label), "{line:?}");
    }
    let cheats: [(usize, &[u8]); 6] =
        [(4, &[DASH]), (7, &[SUPER_DASH]), (9, &[DREAM_NAIL]), (10, &[CAST]), (12, &[DOWN, CAST]), (13, &[UP, CAST])];
    for (row, actions) in cheats {
        assert_eq!(tokens(CHEAT_ITEMS[row]), actions, "{:?}", CHEAT_ITEMS[row]);
    }
    // No line spells a button's name, and every token is an action that has a button.
    for line in CONTROL_LINES.iter().chain(CHEAT_ITEMS.iter()) {
        for name in ["L1", "L2", "R1", "R2", "Triangle", "Square", "Select", "Start", "D-pad", "stick", "X:", "O:", " O)"] {
            assert!(!line.contains(name), "{line:?} names {name}");
        }
        for token in tokens(line) {
            assert!((1..BIT.len() as u8).contains(&token) && usize::from(BIT[usize::from(token)]) < SLOTS);
        }
    }
}
