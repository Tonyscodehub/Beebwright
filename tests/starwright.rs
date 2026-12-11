use beebwright::sound::Synth;
use beebwright::starwright::{key, Game, Mode, Mouse, Page, Role};

fn press(k: u8) -> [[bool; 10]; 8] {
    let mut m = [[false; 10]; 8];
    m[(k >> 4) as usize][(k & 15) as usize] = true;
    m
}
const NONE: [[bool; 10]; 8] = [[false; 10]; 8];

fn tap(g: &mut Game, s: &mut Synth, k: u8) {
    g.tick(&press(k), &Mouse::default(), s);
    g.tick(&NONE, &Mouse::default(), s);
}
fn run(g: &mut Game, s: &mut Synth, n: usize, k: Option<u8>) {
    for _ in 0..n {
        g.tick(&k.map(press).unwrap_or(NONE), &Mouse::default(), s);
    }
}

fn new_game() -> (Game, Synth) {
    let dir = std::env::temp_dir().join("sw_test");
    let mut g = Game::new(&beebwright::MOS_ROM[0..0x300], dir);
    let mut s = Synth::default();
    run(&mut g, &mut s, 2, None);
    tap(&mut g, &mut s, key::SPACE);
    assert_eq!(g.mode, Mode::Docked);
    (g, s)
}

#[test]
fn shoot_target() {
    let (mut g, mut s) = new_game();
    tap(&mut g, &mut s, key::F0);
    run(&mut g, &mut s, 100, None);
    assert_eq!(g.mode, Mode::Flight);
    g.ships.retain(|x| x.role == Role::Station);
    g.debug("target");
    let before = g.cmdr.points;
    run(&mut g, &mut s, 150, Some(key::A));
    assert!(!g.ships.iter().any(|x| x.role == Role::Rock), "asteroid should be destroyed");
    assert!(g.cmdr.points > before);
}

#[test]
fn autodock_after_launch() {
    let (mut g, mut s) = new_game();
    g.cmdr.docking = true;
    tap(&mut g, &mut s, key::F0);
    run(&mut g, &mut s, 120, None);
    g.ships.retain(|x| x.role == Role::Station);
    g.spawn_t = 1e9;
    tap(&mut g, &mut s, key::C);
    let mut docked = false;
    for _ in 0..6000 {
        g.tick(&NONE, &Mouse::default(), &mut s);
        if g.mode == Mode::Docked {
            docked = true;
            break;
        }
    }
    assert!(docked, "autopilot failed to dock, mode {:?}", g.mode);
}

#[test]
fn hyperspace_jump() {
    let (mut g, mut s) = new_game();
    let here = g.cmdr.system;
    let tgt = (0..256).filter(|&i| i != here).min_by(|&a, &b| {
        let d = |i: usize| beebwright::starwright::galaxy::distance_ly(&g.galaxy[here], &g.galaxy[i]);
        d(a).partial_cmp(&d(b)).unwrap()
    }).unwrap();
    g.cmdr.target = tgt;
    tap(&mut g, &mut s, key::F0);
    run(&mut g, &mut s, 100, None);
    g.ships.retain(|x| x.role == Role::Station);
    g.spawn_t = 1e9;
    tap(&mut g, &mut s, key::H);
    run(&mut g, &mut s, 700, None);
    assert_eq!(g.cmdr.system, tgt);
    assert_eq!(g.mode, Mode::Flight);
}

#[test]
fn missions_flow() {
    let (mut g, mut s) = new_game();
    // Mission 1: Seedship
    g.cmdr.points = 1100;
    g.cmdr.credits = 600.0;
    g.debug("dock");
    assert_eq!(g.page, Page::Briefing);
    assert_eq!(g.cmdr.missions.state[0], 1);
    tap(&mut g, &mut s, key::RETURN);
    g.cmdr.system = g.cmdr.missions.m1_target;
    g.debug("dock");
    assert_eq!(g.cmdr.missions.state[0], 2);
    tap(&mut g, &mut s, key::RETURN);
    // Mission 2: Deserter
    g.cmdr.left_g1 = true;
    g.cmdr.galaxy = 1;
    g.galaxy = beebwright::starwright::galaxy::galaxy(1);
    g.cmdr.jumps_since_g1 = 9;
    g.cmdr.points = 1600;
    g.cmdr.credits = 5000.0;
    g.debug("dock");
    assert_eq!(g.cmdr.missions.state[1], 1, "deserter offered");
    tap(&mut g, &mut s, key::RETURN);
    g.cmdr.system = g.cmdr.missions.m2_sys;
    g.debug("enter");
    assert!(g.ships.iter().any(|x| x.role == Role::Mission(2)), "seraph spawned");
    g.debug("killmission");
    g.debug("dock");
    assert!(g.cmdr.yaw_boost);
    tap(&mut g, &mut s, key::RETURN);
    // Mission 3: Phantom
    g.cmdr.jumps_since_g1 = 17;
    g.cmdr.points = 2600;
    g.debug("dock");
    assert_eq!(g.cmdr.missions.state[2], 1, "phantom offered");
    tap(&mut g, &mut s, key::RETURN);
    g.cmdr.system = g.cmdr.missions.m3_sys;
    g.debug("enter");
    assert!(g.ships.iter().any(|x| x.role == Role::Mission(3) && x.cloak));
    g.debug("killmission");
    g.debug("dock");
    assert!(g.cmdr.autolock);
    tap(&mut g, &mut s, key::RETURN);
    // Mission 4: Fever cure – find a suitable world
    g.cmdr.jumps_since_g1 = 25;
    g.cmdr.points = 4700;
    let w = g.galaxy.iter().find(|x| x.tech >= 10 && (x.government == 5 || x.government == 6)).expect("suitable world").index;
    g.cmdr.system = w;
    g.debug("dock");
    assert_eq!(g.cmdr.missions.state[3], 1, "fever cure offered");
    tap(&mut g, &mut s, key::RETURN);
    let src = g.cmdr.missions.m4_sources;
    for k in 0..3 {
        g.cmdr.system = src[k];
        g.debug("dock");
    }
    assert_eq!(g.cmdr.compounds, 3);
    g.cmdr.system = w;
    g.debug("dock");
    assert_eq!(g.cmdr.missions.state[3], 2);
    assert!(g.cmdr.inoculated);
}

#[test]
fn save_load_roundtrip() {
    let (mut g, mut s) = new_game();
    g.cmdr.credits = 1234.5;
    g.cmdr.points = 777;
    g.save().unwrap();
    g.cmdr.credits = 0.0;
    g.load().unwrap();
    assert_eq!(g.cmdr.points, 777);
    assert!((g.cmdr.credits - 1234.5).abs() < 0.01);
    run(&mut g, &mut s, 1, None);
}

#[test]
fn chart_in_flight_selects_and_jumps() {
    let (mut g, mut s) = new_game();
    tap(&mut g, &mut s, key::F0);
    run(&mut g, &mut s, 100, None);
    g.ships.retain(|x| x.role == Role::Station);
    g.spawn_t = 1e9;
    let home = g.cmdr.system;
    tap(&mut g, &mut s, key::F5);
    assert!(g.flight_page);
    run(&mut g, &mut s, 25, Some(key::RIGHT));
    assert_ne!(g.cmdr.target, home, "moving the cursor should pick a destination");
    let tgt = g.cmdr.target;
    let d = beebwright::starwright::galaxy::distance_ly(&g.galaxy[home], &g.galaxy[tgt]);
    assert!(d <= g.cmdr.fuel, "nearest system to the right should be in range ({d})");
    tap(&mut g, &mut s, key::H);
    run(&mut g, &mut s, 700, None);
    assert_eq!(g.cmdr.system, tgt);
    tap(&mut g, &mut s, key::F0);
    assert!(!g.flight_page);
    assert_eq!(g.view, 0);
}

#[test]
fn elite_default_keys_and_rebind() {
    let (mut g, mut s) = new_game();
    // docked: f1 buy cargo, f2 sell, f3 equip, f8 status
    tap(&mut g, &mut s, key::F1);
    assert_eq!((g.page, g.market_mode), (Page::Market, 1));
    tap(&mut g, &mut s, key::RETURN);
    assert!(g.cmdr.cargo.iter().sum::<u32>() >= 1, "RETURN buys on the buy screen");
    tap(&mut g, &mut s, key::F2);
    assert_eq!(g.market_mode, 2);
    tap(&mut g, &mut s, key::F8);
    assert_eq!(g.page, Page::Status);
    // launch, then X climbs and S dives
    tap(&mut g, &mut s, key::F0);
    run(&mut g, &mut s, 100, None);
    run(&mut g, &mut s, 10, Some(key::X));
    assert!(g.pitch > 0.15, "X should pull up (pitch {})", g.pitch);
    run(&mut g, &mut s, 20, Some(key::S));
    assert!(g.pitch < -0.3, "S should dive");
    tap(&mut g, &mut s, key::F2);
    assert_eq!(g.view, 2, "f2 is the left view in flight");
    // rebind Fire to Z via the controls screen
    g.mode = Mode::Docked;
    g.page = Page::Disk;
    tap(&mut g, &mut s, key::K);
    assert_eq!(g.page, Page::Controls);
    let fire = beebwright::starwright::keymap::ACTIONS.iter().position(|a| a.0 == beebwright::starwright::Act::Fire).unwrap();
    g.sel = fire;
    tap(&mut g, &mut s, key::RETURN);
    assert!(g.rebinding);
    tap(&mut g, &mut s, key::Z);
    assert_eq!(g.keymap.get(beebwright::starwright::Act::Fire).key, key::Z);
    tap(&mut g, &mut s, key::R);
    assert_eq!(g.keymap.get(beebwright::starwright::Act::Fire).key, key::A);
}

#[test]
fn mouse_flight_and_clicks() {
    let (mut g, mut s) = new_game();
    // click the footer's Equip entry (f3) to change page
    run(&mut g, &mut s, 1, None);
    let z = g.zones.iter().find(|z| z.4 == beebwright::starwright::Zone::Key(key::F3, false)).copied().expect("equip zone");
    let click = Mouse { pos: Some(((z.0 + z.2) / 2.0, (z.1 + z.3) / 2.0)), left: true, ..Default::default() };
    g.tick(&NONE, &click, &mut s);
    g.tick(&NONE, &Mouse::default(), &mut s);
    assert_eq!(g.page, Page::Equip);
    // launch and fly with the mouse
    tap(&mut g, &mut s, key::F0);
    run(&mut g, &mut s, 100, None);
    assert!(g.wants_capture());
    let m = Mouse { captured: true, dy: 60.0, ..Default::default() };
    for _ in 0..10 { g.tick(&NONE, &m, &mut s); }
    assert!(g.pitch > 0.2, "pulling the mouse back climbs (pitch {})", g.pitch);
    let w = Mouse { captured: true, wheel: 3.0, ..Default::default() };
    let before = g.speed;
    g.tick(&NONE, &w, &mut s);
    assert!(g.speed > before);
}

#[test]
fn jump_drive_bursts_and_mass_locks() {
    let (mut g, mut s) = new_game();
    tap(&mut g, &mut s, key::F0);
    run(&mut g, &mut s, 100, None);
    // just launched: the station is right behind us, so J is mass locked
    let before = g.planet.z;
    tap(&mut g, &mut s, key::J);
    run(&mut g, &mut s, 25, None);
    assert!((g.planet.z - before).abs() < 2000.0, "jumped while next to the station");
    assert!(g.msg.iter().any(|m| m.0.contains("mass locked")));
    // out in clear space: one tap covers a big chunk of the way to the planet
    g.ships.clear();
    g.planet.z = g.planet_r * 8.0;
    g.planet.x = 0.0;
    g.planet.y = 0.0;
    let before = g.planet.z;
    tap(&mut g, &mut s, key::J);
    run(&mut g, &mut s, 50, None);
    let moved = before - g.planet.z;
    assert!(moved > g.planet_r * 0.7, "one jump moved only {moved}");
    // holding J keeps jumping, then the planet's mass lock stops us short of it
    run(&mut g, &mut s, 600, Some(key::J));
    assert!(g.planet.z.abs() >= g.planet_r * 1.2, "flew into the planet ({})", g.planet.z);
    assert!(g.planet.z < before - g.planet_r * 4.0, "holding J didn't keep jumping");
}

#[test]
fn key_taps_are_small_nudges() {
    for captured in [false, true] {
        let (mut g, mut s) = new_game();
        tap(&mut g, &mut s, key::F0);
        run(&mut g, &mut s, 100, None);
        g.ships.clear();
        g.planet.x = 0.0;
        g.planet.y = 0.0;
        g.planet.z = 400000.0;
        // mouse flight on and the pointer captured is the default in the real app
        let m = Mouse { captured, ..Default::default() };
        let x = { let mut k = [[false; 10]; 8]; k[4][2] = true; k };
        // a 0.12 s tap of climb, then let it settle
        for _ in 0..6 { g.tick(&x, &m, &mut s); }
        for _ in 0..50 { g.tick(&NONE, &m, &mut s); }
        let ang = (g.planet.y.atan2(g.planet.z)).abs().to_degrees();
        assert!(ang > 0.3 && ang < 1.8, "tap turned {ang} degrees (captured {captured})");
        assert!(g.pitch.abs() < 0.01, "dampers should stop the turn");
        // holding for a second still turns briskly
        for _ in 0..50 { g.tick(&x, &m, &mut s); }
        let ang2 = (g.planet.y.atan2(g.planet.z)).abs().to_degrees();
        assert!(ang2 - ang > 25.0, "holding turned only {}", ang2 - ang);
    }
}

#[test]
fn starter_trade_route_pays() {
    use beebwright::starwright::galaxy::{self, COMMODITIES};
    let g = galaxy::galaxy(0);
    let home = &g[galaxy::START_SYSTEM];
    let ind = &g[119];
    assert!(galaxy::distance_ly(home, ind) < 3.0);
    assert!(home.government >= 5 && ind.government >= 5, "both ends should be safe");
    // over several visits, buying the best staple at home and the best manufactured good
    // at the industrial world should make a clear profit each way
    for v in 0..6 {
        let (a, b) = (galaxy::market(home, v), galaxy::market(ind, v));
        let best_out = (0..16).filter(|&i| !COMMODITIES[i].illegal && a.qty[i] > 0).map(|i| b.price[i] / a.price[i]).fold(0.0, f32::max);
        let best_back = (0..16).filter(|&i| !COMMODITIES[i].illegal && b.qty[i] > 0).map(|i| a.price[i] / b.price[i]).fold(0.0, f32::max);
        assert!(best_out > 1.8, "outbound margin only {best_out}");
        assert!(best_back > 1.8, "return margin only {best_back}");
    }
}

#[test]
fn docking_autosaves() {
    let (mut g, mut s) = new_game();
    tap(&mut g, &mut s, key::F0);
    run(&mut g, &mut s, 50, None);
    g.cmdr.credits = 4321.0;
    g.mode = Mode::Docking(2.15);
    run(&mut g, &mut s, 5, None);
    assert_eq!(g.mode, Mode::Docked);
    g.cmdr.credits = 1.0;
    g.load().expect("autosave should exist");
    assert_eq!(g.cmdr.credits, 4321.0);
}
