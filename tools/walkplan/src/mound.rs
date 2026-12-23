//! Test the actual input fragment against the cooked Ancestral Mound. The ordinary
//! search steers at takeoff and therefore cannot discover this first jump.
use super::*;

#[test]
#[ignore = "requires the player's own cooked Crossroads_ShamanTemple packs"]
fn east_climb_uses_delayed_steering_without_removing_a_single_edge() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scene = "Crossroads_ShamanTemple";
    let edges = load_edges(&root, scene, &[]).unwrap();
    set_hazards(load_hazards(&root, scene).unwrap());

    // With the same total jump hold but steering left immediately, the old
    // planner hits the underside before reaching the first shelf.
    let start = standing(&edges, 129.5, 27.39).unwrap();
    let direct = simulate_jump(&start, &edges, -1, 39, 39).unwrap();
    assert!(units(direct.apex) < 32.23);

    let mut lines = include_str!("../../walks/mound-east-climb.walk")
        .lines()
        .map(|line| line.split('#').next().unwrap().trim())
        .filter(|line| !line.is_empty());
    assert_eq!(lines.next(), Some("at 129.5 27.39"));
    let inputs = lines
        .map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            let (dir, jump, duration) = match fields.as_slice() {
                ["hold", "cross", "for", n] => (0, true, n),
                ["hold", "left+cross", "for", n] => (-1, true, n),
                ["hold", "right+cross", "for", n] => (1, true, n),
                ["wait", n] => (0, false, n),
                _ => panic!("unexpected climb instruction {line}"),
            };
            (dir, jump, duration.parse::<i32>().unwrap())
        })
        .collect::<Vec<_>>();

    for offset in -4..=4 {
        for delay in -2..=2 {
            let x = 129.5 + f64::from(offset) / 10.0;
            let mut player = standing(&edges, x, 27.39).unwrap();
            assert!((units(player.y) - 27.39).abs() < 0.02);
            clear_touch();
            let mut landings = Vec::new();
            for (i, &(dir, jump, ticks)) in inputs.iter().enumerate() {
                for _ in 0..ticks + if i == 0 { delay } else { 0 } {
                    let ground = player.grounded;
                    step(&mut player, &edges, dir, jump);
                    assert!(!touched(), "hazard from x {x} delay {delay}");
                    if !ground && player.grounded {
                        landings.push((units(player.y) * 100.0).round() as i32);
                    }
                }
            }
            assert_eq!(landings, [3224, 3751, 4275, 4739], "x {x} delay {delay}");
            assert!(player.grounded && (118.0..124.0).contains(&units(player.x)));
        }
    }
}
