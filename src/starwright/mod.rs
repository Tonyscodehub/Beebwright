//! Starwright – an original space trading and combat game for Beebwright,
//! drawn in true colour at 1280x720 with the Modern Synth for sound.

pub mod galaxy;
pub mod keymap;

pub mod math;
pub mod models;
pub mod render;
mod ui;

use std::collections::HashMap;
use std::path::PathBuf;

use crate::sound::{parse_mml, Note, Synth, Wave};
use galaxy::{System, COMMODITIES};
use math::{v3, Orient, Rng, V3};
use models::{Kind, Model};
use render::Canvas;
pub use keymap::{Act, KeyMap, Mouse};

pub const DT: f32 = 1.0 / 50.0;
/// Radius of the protected space around a station.
pub const SAFE_ZONE: f32 = 14000.0;

// BBC internal key numbers
pub mod key {
    pub const UP: u8 = 0x39;
    pub const DOWN: u8 = 0x29;
    pub const LEFT: u8 = 0x19;
    pub const RIGHT: u8 = 0x79;
    pub const SPACE: u8 = 0x62;
    pub const SLASH: u8 = 0x68;
    pub const RETURN: u8 = 0x49;
    pub const ESC: u8 = 0x70;
    pub const SHIFT: u8 = 0x00;
    pub const F0: u8 = 0x20;
    pub const F1: u8 = 0x71;
    pub const F2: u8 = 0x72;
    pub const F3: u8 = 0x73;
    pub const F4: u8 = 0x14;
    pub const F5: u8 = 0x74;
    pub const F6: u8 = 0x75;
    pub const F7: u8 = 0x16;
    pub const F8: u8 = 0x76;
    pub const F9: u8 = 0x77;
    pub const A: u8 = 0x41;
    pub const B: u8 = 0x64;
    pub const C: u8 = 0x52;
    pub const D: u8 = 0x32;
    pub const E: u8 = 0x22;
    pub const G: u8 = 0x53;
    pub const H: u8 = 0x54;
    pub const J: u8 = 0x45;
    pub const L: u8 = 0x56;
    pub const M: u8 = 0x65;
    pub const N: u8 = 0x55;
    pub const P: u8 = 0x37;
    pub const S: u8 = 0x51;
    pub const T: u8 = 0x23;
    pub const U: u8 = 0x35;
    pub const V: u8 = 0x63;
    pub const X: u8 = 0x42;
    pub const Y: u8 = 0x44;
    pub const Z: u8 = 0x61;
    pub const I: u8 = 0x25;
    pub const K: u8 = 0x46;
    pub const R: u8 = 0x33;
    pub const MINUS: u8 = 0x17;
    pub const PLUS: u8 = 0x57;
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Pirate,
    Police,
    Trader,
    Hunter,
    Alien,
    Rock,
    Cargo(usize),
    Missile { target: Option<u32>, player: bool },
    Station,
    Pod,
    Mission(u8),
}

#[derive(Clone)]
pub struct Ship {
    pub id: u32,
    pub kind: Kind,
    pub role: Role,
    pub pos: V3,
    pub o: Orient,
    pub speed: f32,
    pub hp: f32,
    pub cool: f32,
    pub missiles: u32,
    pub flash: f32,
    pub hostile: bool,
    pub evade: f32,
    pub spin: (f32, f32),
    pub cloak: bool,
    pub fired: f32,
    /// another ship this one is fighting (None: the player, if hostile)
    pub target: Option<u32>,
    /// this ship's own paint: a livery colour blended into the hull by `tint`
    pub livery: u32,
    pub tint: f32,
    /// where its last laser shot ended (for drawing ship-to-ship fire)
    pub beam_to: V3,
}

#[derive(Clone)]
pub struct Particle {
    pub pos: V3,
    pub vel: V3,
    pub life: f32,
    pub col: u32,
}

/// A point in the player's frame as seen from one of the four views.
pub fn to_view(v: V3, view: u8) -> V3 {
    match view {
        1 => v3(-v.x, v.y, -v.z),
        2 => v3(v.z, v.y, -v.x),
        3 => v3(-v.z, v.y, v.x),
        _ => v,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zone {
    Key(u8, bool),
    Row(usize),
    Chart,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Status,
    Market,
    Equip,
    Galaxy,
    Local,
    Info,
    Missions,
    Disk,
    Briefing,
    Controls,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Title,
    Docked,
    Launching(f32),
    Flight,
    Countdown(f32),
    Hyper(f32),
    Docking(f32),
    Dead(f32),
}

#[derive(Clone, Default)]
pub struct Missions {
    pub state: [u8; 4], // 0 unseen, 1 active, 2 done, 3 failed
    pub m1_target: usize,
    pub m1_deadline: u32,
    pub m2_sys: usize,
    pub m2_killed: bool,
    pub m3_sys: usize,
    pub m3_killed: bool,
    pub m4_sources: [usize; 3],
    pub m4_have: [bool; 3],
    pub m4_dest: usize,
    pub m2_spawned: bool,
    pub m3_spawned: bool,
}

#[derive(Clone)]
pub struct Commander {
    pub name: String,
    pub credits: f32,
    pub fuel: f32,
    pub galaxy: usize,
    pub system: usize,
    pub target: usize,
    pub cargo: [u32; 16],
    pub cargo_cap: u32,
    pub missiles: u32,
    pub ecm: bool,
    pub scoop: bool,
    pub energy_unit: bool,
    pub docking: bool,
    pub galactic: bool,
    pub laser_front: u8,
    pub laser_rear: u8,
    pub laser_side: bool,
    pub yaw_boost: bool,
    pub autolock: bool,
    pub inoculated: bool,
    pub points: u32,
    pub kills: u32,
    pub legal: u32,
    pub left_g1: bool,
    pub jumps_since_g1: u32,
    pub visits: u32,
    pub missions: Missions,
    pub compounds: u32,
}

impl Commander {
    pub fn new() -> Self {
        Commander {
            name: "VOYAGER".to_string(),
            credits: 100.0,
            fuel: 7.0,
            galaxy: 0,
            system: galaxy::START_SYSTEM,
            target: 7,
            cargo: [0; 16],
            cargo_cap: 20,
            missiles: 3,
            ecm: false,
            scoop: false,
            energy_unit: false,
            docking: false,
            galactic: false,
            laser_front: 1,
            laser_rear: 0,
            laser_side: false,
            yaw_boost: false,
            autolock: false,
            inoculated: false,
            points: 0,
            kills: 0,
            legal: 0,
            left_g1: false,
            jumps_since_g1: 0,
            visits: 0,
            missions: Missions::default(),
            compounds: 0,
        }
    }
    pub fn cargo_used(&self) -> u32 {
        self.cargo.iter().enumerate().filter(|(i, _)| COMMODITIES[*i].unit == "t").map(|(_, q)| *q).sum::<u32>() + self.compounds
    }
}

pub struct Game {
    pub canvas: Canvas,
    pub cmdr: Commander,
    pub mode: Mode,
    pub page: Page,
    pub quit: bool,
    pub save_dir: PathBuf,
    pub models: HashMap<Kind, Model>,
    pub galaxy: Vec<System>,
    pub market: galaxy::Market,
    // flight
    pub ships: Vec<Ship>,
    pub particles: Vec<Particle>,
    pub dust: Vec<V3>,
    pub planet: V3,
    pub planet_r: f32,
    pub planet_rot: f32,
    pub sun: V3,
    pub sun_r: f32,
    /// distance still to cover in the current jump-drive burst
    pub jump_left: f32,
    /// seconds until the station will scramble police again
    pub zone_alert: f32,
    pub was_in_zone: bool,
    /// turn rates from the keys (pitch, roll, yaw) and from the mouse stick
    pub krate: (f32, f32, f32),
    pub srate: (f32, f32, f32),
    pub speed: f32,
    pub roll: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub shield_f: f32,
    pub shield_r: f32,
    pub energy: f32,
    pub cabin: f32,
    pub laser_heat: f32,
    pub laser_cool: f32,
    pub firing: f32,
    /// 0 front, 1 rear, 2 left, 3 right
    pub view: u8,
    pub keymap: KeyMap,
    pub mouse: Mouse,
    mprev: Mouse,
    /// virtual joystick from the mouse (-1..1)
    pub stick: (f32, f32),
    /// 0 prices, 1 buy, 2 sell
    pub market_mode: u8,
    pub rebinding: bool,
    pub ctl_back: Option<Page>,
    /// clickable regions built by the last draw: (x0, y0, x1, y1, zone)
    pub zones: Vec<(f32, f32, f32, f32, Zone)>,
    /// chart transform from the last draw: (ox, oy, sx, sy, x0, y0)
    pub chart_xf: (f32, f32, f32, f32, f32, f32),
    pub lock: Option<u32>,
    pub arming: bool,
    pub msg: Vec<(String, f32, u32)>,
    pub spawn_t: f32,
    pub next_id: u32,
    pub rng: Rng,
    pub time: f32,
    pub autodock: bool,
    pub ecm_t: f32,
    pub hit_flash: f32,
    pub in_witchspace: bool,
    /// showing a chart/data page during flight instead of the cockpit
    pub flight_page: bool,
    pub paused: bool,
    /// Ctrl+X while paused: the next hyperspace jump drops into witchspace
    pub force_witch: bool,
    // ui
    pub sel: usize,
    pub cursor: (f32, f32),
    pub briefing: Vec<String>,
    pub after_brief: Option<Page>,
    prev: [[bool; 10]; 8],
    keys: [[bool; 10]; 8],
    pub engine_t: f32,
    pub music_on: bool,
}

impl Game {
    pub fn new(font: &[u8], save_dir: PathBuf) -> Self {
        let mut models = HashMap::new();
        for k in models::ALL_KINDS {
            models.insert(k, models::make(k));
        }
        let cmdr = Commander::new();
        let galaxy = galaxy::galaxy(0);
        let market = galaxy::market(&galaxy[cmdr.system], 0);
        let mut g = Game {
            canvas: Canvas::new(font),
            cmdr,
            mode: Mode::Title,
            page: Page::Status,
            quit: false,
            save_dir,
            models,
            galaxy,
            market,
            ships: vec![],
            particles: vec![],
            dust: vec![],
            planet: v3(0.0, 0.0, 0.0),
            planet_r: 30000.0,
            planet_rot: 0.0,
            sun: v3(0.0, 0.0, 0.0),
            sun_r: 60000.0,
            jump_left: 0.0,
            zone_alert: 0.0,
            was_in_zone: false,
            krate: (0.0, 0.0, 0.0),
            srate: (0.0, 0.0, 0.0),
            speed: 0.0,
            roll: 0.0,
            pitch: 0.0,
            yaw: 0.0,
            shield_f: 1.0,
            shield_r: 1.0,
            energy: 1.0,
            cabin: 0.0,
            laser_heat: 0.0,
            laser_cool: 0.0,
            firing: 0.0,
            view: 0,
            keymap: KeyMap::default(),
            mouse: Mouse::default(),
            mprev: Mouse::default(),
            stick: (0.0, 0.0),
            market_mode: 0,
            rebinding: false,
            ctl_back: None,
            zones: Vec::new(),
            chart_xf: (0.0, 0.0, 1.0, 1.0, 0.0, 0.0),
            lock: None,
            arming: false,
            msg: vec![],
            spawn_t: 6.0,
            next_id: 1,
            rng: Rng::new(0xC0FFEE),
            time: 0.0,
            autodock: false,
            ecm_t: 0.0,
            hit_flash: 0.0,
            in_witchspace: false,
            paused: false,
            force_witch: false,
            flight_page: false,
            sel: 0,
            cursor: (0.0, 0.0),
            briefing: vec![],
            after_brief: None,
            prev: [[false; 10]; 8],
            keys: [[false; 10]; 8],
            engine_t: 0.0,
            music_on: false,
        };
        let s = &g.galaxy[g.cmdr.system];
        g.cursor = (s.x as f32, s.y as f32);
        g.keymap = KeyMap::load(&g.save_dir);
        g
    }

    pub fn act_down(&self, a: Act) -> bool {
        let b = self.keymap.get(a);
        self.down(b.key) && self.down(0x01) == b.ctrl
    }
    pub fn act_hit(&self, a: Act) -> bool {
        let b = self.keymap.get(a);
        self.hit(b.key) && self.down(0x01) == b.ctrl
    }
    /// Whether the frontend should capture the mouse for flight.
    pub fn wants_capture(&self) -> bool {
        self.keymap.mouse_flight && matches!(self.mode, Mode::Flight | Mode::Countdown(_)) && !self.flight_page && !self.paused
    }
    fn clicked(&self) -> bool {
        self.mouse.left && !self.mprev.left
    }
    fn rclicked(&self) -> bool {
        self.mouse.right && !self.mprev.right
    }
    /// translate a mouse click on a drawn zone into input
    fn handle_click(&mut self) {
        if self.mouse.captured {
            return;
        }
        let (l, r) = (self.clicked(), self.rclicked());
        if !l && !r {
            return;
        }
        let Some((mx, my)) = self.mouse.pos else { return };
        let zone = self.zones.iter().rev().find(|z| mx >= z.0 && mx < z.2 && my >= z.1 && my < z.3).map(|z| z.4);
        match zone {
            Some(Zone::Key(k, ctrl)) => {
                let (row, col) = ((k >> 4) as usize & 7, (k & 15) as usize % 10);
                self.keys[row][col] = true;
                self.prev[row][col] = false;
                if ctrl {
                    self.keys[0][1] = true;
                }
            }
            Some(Zone::Row(i)) => {
                if self.sel == i || r {
                    self.sel = i;
                    self.row_action(r);
                } else {
                    self.sel = i;
                }
            }
            Some(Zone::Chart) => {
                let (ox, oy, sx, sy, x0, y0) = self.chart_xf;
                self.cursor = (((mx - x0) / sx + ox).clamp(0.0, 255.0), ((my - y0) / sy + oy).clamp(0.0, 127.0));
            }
            None => {}
        }
    }
    /// act on the selected row of a list page (left click / right click)
    fn row_action(&mut self, right: bool) {
        match self.page {
            Page::Market => {
                if right || self.market_mode == 2 { self.sell(self.sel) } else { self.buy(self.sel) }
            }
            Page::Equip => {
                let list = self.equip_list();
                if let Some(&(e, _, price, _)) = list.get(self.sel) {
                    self.buy_equip(e, price);
                }
            }
            Page::Controls => self.rebinding = true,
            _ => {}
        }
    }

    pub fn sys(&self) -> &System {
        &self.galaxy[self.cmdr.system]
    }

    // ------------------------------------------------------------ input
    fn down(&self, k: u8) -> bool {
        self.keys[(k >> 4) as usize & 7][(k & 15) as usize % 10]
    }
    fn hit(&self, k: u8) -> bool {
        let (r, c) = ((k >> 4) as usize & 7, (k & 15) as usize % 10);
        self.keys[r][c] && !self.prev[r][c]
    }

    pub fn say(&mut self, s: impl Into<String>, col: u32) {
        self.msg.push((s.into(), 3.5, col));
        if self.msg.len() > 4 {
            self.msg.remove(0);
        }
    }

    // ------------------------------------------------------------ sound
    pub fn setup_sound(synth: &mut Synth) {
        let set = |s: &mut Synth, v: usize, w: Wave, a: u16, d: u16, su: f32, r: u16, pan: f32| {
            let st = s.settings_mut(v);
            st.wave = w;
            st.attack_cs = a;
            st.decay_cs = d;
            st.sustain = su;
            st.release_cs = r;
            st.pan = pan;
        };
        set(synth, 0, Wave::Saw, 1, 6, 0.3, 3, 0.0);
        set(synth, 1, Wave::Square, 1, 6, 0.2, 3, 0.25);
        set(synth, 2, Wave::Noise, 1, 60, 0.0, 40, 0.0);
        set(synth, 3, Wave::Noise, 2, 30, 0.2, 20, -0.2);
        set(synth, 4, Wave::Sine, 1, 4, 0.8, 4, 0.0);
        set(synth, 5, Wave::Saw, 2, 10, 0.6, 10, 0.0);
        set(synth, 6, Wave::Noise, 1, 12, 0.0, 8, 0.0);
        set(synth, 7, Wave::Triangle, 6, 10, 1.0, 10, 0.0);
        set(synth, 8, Wave::Organ, 2, 20, 0.6, 15, -0.2);
        set(synth, 9, Wave::Sine, 2, 30, 0.4, 20, 0.25);
        set(synth, 10, Wave::Bell, 1, 40, 0.0, 30, 0.3);
    }
    fn sfx(synth: &mut Synth, v: usize, notes: &[(f32, f32, u32)]) {
        for &(f, vol, d) in notes {
            synth.queue(v, Note { freq: f, volume: vol, dur_cs: d });
        }
    }
    pub fn music(&mut self, synth: &mut Synth) {
        // The Blue Danube (J. Strauss II, 1866, public domain) – opening waltz theme
        synth.flush(8);
        synth.flush(9);
        let mel = "T168 O4 L4 D D F# A2 R >A2 R A2 R <F#2 R F#2 R D D F# A2 R >A2 R A2 R <G2 R G2 R \
                   C# C# E B2 R >B2 R B2 R <G2 R G2 R C# C# E B2 R >B2 R B2 R <A2 R A2 R \
                   D D F# >D2 R D2 R D2 R <F#2 R F#2 R D D F# >D2 R D2 R D2 R <G2 R G2 R \
                   E E G B2. >G2 R <B2 R B2 R >F#2 R <A2 R A2 R D2. R2.";
        let bass = "T168 O2 L4 D2. A A R D2. F# F# R D2. A A R D2. A A R A2. E E R A2. E E R A2. E E R D2. A A R \
                    D2. A A R D2. A A R D2. B B R G2. B B R E2. G G R E2. B B R A2. E E R D2. R2.";
        for n in parse_mml(mel) {
            synth.queue(8, Note { volume: n.volume * 0.7, ..n });
        }
        for n in parse_mml(bass) {
            synth.queue(9, Note { volume: n.volume * 0.6, ..n });
        }
        self.music_on = true;
    }
    pub fn stop_music(&mut self, synth: &mut Synth) {
        synth.flush(8);
        synth.flush(9);
        self.music_on = false;
    }

    // ------------------------------------------------------------ system setup
    fn spawn(&mut self, kind: Kind, role: Role, pos: V3, o: Orient) -> u32 {
        let sp = models::spec(kind);
        let id = self.next_id;
        self.next_id += 1;
        let hostile = matches!(role, Role::Pirate | Role::Alien | Role::Mission(_)) || (role == Role::Police && self.cmdr.legal >= 40);
        let spin = (self.rng.range(-0.4, 0.4), self.rng.range(-0.4, 0.4));
        // individual paint jobs, chosen to suit who's flying
        let liveries: &[u32] = match role {
            Role::Pirate => &[0x202020, 0xA02020, 0x602080, 0xC06010, 0x304030, 0x806040],
            Role::Trader | Role::Hunter => &[0x2060C0, 0xE0E0E0, 0x20A080, 0xE0B020, 0x806050, 0xC04060],
            _ => &[],
        };
        let (livery, tint) = if liveries.is_empty() {
            (0, 0.0)
        } else {
            (liveries[self.rng.below(liveries.len() as u32) as usize], self.rng.range(0.25, 0.55))
        };
        self.ships.push(Ship {
            id,
            kind,
            role,
            pos,
            o,
            speed: sp.speed * 0.6,
            hp: sp.hp,
            cool: self.rng.range(0.5, 2.0),
            missiles: match role { Role::Pirate => self.rng.below(2), Role::Mission(_) => 3, Role::Police => 1, _ => 0 },
            flash: 0.0,
            hostile,
            evade: 0.0,
            spin,
            cloak: false,
            fired: 0.0,
            target: None,
            beam_to: v3(0.0, 0.0, 0.0),
            livery,
            tint,
        });
        id
    }

    /// Enter a system in flight (arrival from hyperspace or launch)
    fn enter_system(&mut self, launched: bool) {
        self.ships.clear();
        self.particles.clear();
        let s = self.sys().clone();
        self.planet_r = s.radius as f32 * 8.0;
        self.sun_r = self.planet_r * 3.0;
        let mut r = Rng::new(s.seed ^ 0xABCD);
        // planet ahead, sun off to the side and far away
        let side = r.range(-1.0, 1.0);
        if launched {
            // station just behind us, planet beyond it
            let st_pos = v3(0.0, 0.0, -900.0);
            let pdir = v3(0.0, 0.0, -1.0);
            self.planet = st_pos + pdir * (self.planet_r * 2.2);
            let o = Orient::facing(v3(0.0, 0.0, 1.0), v3(0.0, 1.0, 0.0));
            self.spawn(Kind::Station, Role::Station, st_pos, o);
            self.speed = 120.0;
        } else {
            self.planet = v3(self.planet_r * 0.3, -self.planet_r * 0.1, self.planet_r * 7.0);
            // station orbits on the near side of the planet, docking face looking at us
            let away = (-self.planet).norm();
            let st_pos = self.planet + away * (self.planet_r * 1.9);
            let o = Orient::facing(away, v3(0.0, 1.0, 0.0));
            self.spawn(Kind::Station, Role::Station, st_pos, o);
            self.speed = 200.0;
        }
        // put the sun on our side of the planet, off to one flank, so the face we
        // see is mostly lit (a gibbous planet) whichever way we arrived
        let toward_us = (-self.planet).norm();
        let flank = toward_us.cross(v3(0.0, 1.0, 0.0)).norm();
        let sign = if side < 0.0 { -1.0 } else { 1.0 };
        self.sun = self.planet + toward_us * (self.planet_r * 26.0) + flank * (sign * (0.5 + side.abs()) * self.planet_r * 18.0) + v3(0.0, self.planet_r * 9.0, 0.0);
        self.dust = (0..160).map(|_| self.rng.unit() * self.rng.range(200.0, 1500.0)).collect();
        self.spawn_t = 5.0;
        self.cmdr.visits += 1;
        // mission spawns
        let m = self.cmdr.missions.clone();
        if !self.in_witchspace {
            if m.state[1] == 1 && !m.m2_killed && self.cmdr.system == m.m2_sys && !m.m2_spawned {
                self.cmdr.missions.m2_spawned = true;
                let c = v3(1500.0, 400.0, 9000.0);
                let o = Orient::facing(v3(0.0, 0.0, -1.0), v3(0.0, 1.0, 0.0));
                self.spawn(Kind::Seraph, Role::Mission(2), c, o);
                for i in 0..3 {
                    let off = v3((i as f32 - 1.0) * 500.0, -300.0, 300.0 + i as f32 * 200.0);
                    self.spawn(Kind::Bulldog, Role::Mission(21), c + off, o);
                }
                self.say("Seraph detected – Commodore Vask's escort is launching", 0xFF8060);
            }
            if m.state[2] == 1 && !m.m3_killed && self.cmdr.system == m.m3_sys && !m.m3_spawned {
                self.cmdr.missions.m3_spawned = true;
                let o = Orient::facing(v3(0.0, 0.0, -1.0), v3(0.0, 1.0, 0.0));
                let id = self.spawn(Kind::Kestrel, Role::Mission(3), v3(-2500.0, 600.0, 7000.0), o);
                if let Some(s) = self.ships.iter_mut().find(|s| s.id == id) {
                    s.cloak = true;
                    s.hp = 380.0;
                    s.missiles = 4;
                }
                self.say("Sensor ghost... something is cloaked nearby", 0xC080FF);
            }
        }
    }

    pub fn arrive_docked(&mut self) {
        self.mode = Mode::Docked;
        self.page = Page::Status;
        self.ships.clear();
        self.lock = None;
        self.autodock = false;
        self.flight_page = false;
        self.view = 0;
        self.market_mode = 0;
        self.shield_f = 1.0;
        self.shield_r = 1.0;
        self.energy = 1.0;
        self.laser_heat = 0.0;
        self.cabin = 0.0;
        self.market = galaxy::market(&self.galaxy[self.cmdr.system], self.cmdr.visits);
        if self.cmdr.legal > 0 {
            self.cmdr.legal = self.cmdr.legal.saturating_sub(4);
        }
        self.check_missions_docked();
    }

    // ------------------------------------------------------------ missions
    fn brief(&mut self, lines: Vec<String>) {
        self.briefing = lines;
        self.after_brief = Some(self.page);
        self.page = Page::Briefing;
    }

    fn nearest_systems<F: Fn(&System) -> bool>(&self, from: usize, f: F, count: usize, max_ly: f32) -> Vec<usize> {
        let here = &self.galaxy[from];
        let mut v: Vec<(f32, usize)> = self
            .galaxy
            .iter()
            .filter(|s| s.index != from && f(s))
            .map(|s| (galaxy::distance_ly(here, s), s.index))
            .filter(|(d, _)| *d <= max_ly)
            .collect();
        v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        v.into_iter().take(count).map(|x| x.1).collect()
    }

    fn check_missions_docked(&mut self) {
        let sysi = self.cmdr.system;
        let s = self.sys().clone();
        let c = self.cmdr.clone();
        let m = &c.missions;
        // completions first
        if m.state[0] == 1 && sysi == m.m1_target && c.galaxy == 0 {
            self.cmdr.missions.state[0] = 2;
            self.cmdr.credits += 500.0;
            self.cmdr.compounds = self.cmdr.compounds.saturating_sub(1); // the seed pod leaves the hold
            self.brief(vec![
                "SEEDSHIP - COMPLETE".into(),
                "".into(),
                format!("The people of {} unload the terraform pod", s.name),
                "and the first green shoots appear within the week.".into(),
                "".into(),
                "The colonial council pays you 500 Cr.".into(),
            ]);
            return;
        }
        if m.state[1] == 1 && m.m2_killed {
            self.cmdr.missions.state[1] = 2;
            self.cmdr.yaw_boost = true;
            self.brief(vec![
                "THE DESERTER - COMPLETE".into(),
                "".into(),
                "Navy intelligence confirms the Seraph is destroyed.".into(),
                "As thanks, the yard fits your ship with prototype".into(),
                "YAW THRUSTERS (Z / X steer much harder now).".into(),
            ]);
            return;
        }
        if m.state[2] == 1 && m.m3_killed {
            self.cmdr.missions.state[2] = 2;
            self.cmdr.autolock = true;
            self.brief(vec![
                "THE PHANTOM - COMPLETE".into(),
                "".into(),
                "Ilsa Morrow's run of victories is over.".into(),
                "Her salvaged targeting core is fitted to your racks:".into(),
                "MISSILE AUTOLOCK - missiles now pick their own targets.".into(),
            ]);
            return;
        }
        if m.state[3] == 1 {
            for k in 0..3 {
                if sysi == m.m4_sources[k] && !m.m4_have[k] {
                    if self.cmdr.cargo_used() < self.cmdr.cargo_cap {
                        self.cmdr.missions.m4_have[k] = true;
                        self.cmdr.compounds += 1;
                        self.say(format!("Volatile compound {} loaded – avoid taking hull damage", k + 1), 0xFFC040);
                    } else {
                        self.say("Hold full – make room for the compound", 0xFF6040);
                    }
                }
            }
            let mm = &self.cmdr.missions;
            if sysi == mm.m4_dest && mm.m4_have.iter().all(|&h| h) {
                self.cmdr.missions.state[3] = 2;
                self.cmdr.compounds = self.cmdr.compounds.saturating_sub(3);
                self.cmdr.credits += 2000.0;
                self.cmdr.inoculated = true;
                self.brief(vec![
                    "FEVER CURE - COMPLETE".into(),
                    "".into(),
                    "The compounds are stable and the cure is synthesised.".into(),
                    "The health ministry pays 2000 Cr and inoculates you,".into(),
                    "so quarantined worlds will now let you dock.".into(),
                ]);
                return;
            }
        }
        // offers
        if m.state[0] == 0 && c.galaxy == 0 && c.credits >= 500.0 && c.points >= 1000 {
            if let Some(&t) = self.nearest_systems(sysi, |s| s.economy >= 6, 1, 40.0).first() {
                self.cmdr.missions.state[0] = 1;
                self.cmdr.missions.m1_target = t;
                self.cmdr.compounds += 1; // the pod occupies a tonne
                let tn = self.galaxy[t].name.clone();
                self.brief(vec![
                    "MISSION: SEEDSHIP".into(),
                    "".into(),
                    format!("The subsistence colony on {} is starving after", tn),
                    "three failed harvests. The colonial office has loaded".into(),
                    "a terraform seed pod into your hold (1 t).".into(),
                    "".into(),
                    format!("Deliver it to {} in this galaxy. Reward: 500 Cr.", tn),
                ]);
                return;
            }
        }
        if m.state[1] == 0 && c.left_g1 && c.jumps_since_g1 >= 8 && c.points >= 1500 && c.credits >= 4000.0 {
            if let Some(&t) = self.nearest_systems(sysi, |s| s.government <= 3, 1, 25.0).first() {
                self.cmdr.missions.state[1] = 1;
                self.cmdr.missions.m2_sys = t;
                self.cmdr.missions.m2_spawned = false;
                let tn = self.galaxy[t].name.clone();
                self.brief(vec![
                    "MISSION: THE DESERTER".into(),
                    "".into(),
                    "Commodore Vask has stolen the navy's prototype SERAPH,".into(),
                    "a fast blue wing-ship, and fled with three BULLDOG".into(),
                    format!("escorts. He was last seen at {}.", tn),
                    "".into(),
                    "Destroy the Seraph. The navy will reward you with".into(),
                    "experimental yaw thrusters.".into(),
                ]);
                return;
            }
        }
        if m.state[2] == 0 && c.left_g1 && c.jumps_since_g1 >= 16 && c.points >= 2500 {
            if let Some(&t) = self.nearest_systems(sysi, |_| true, 3, 30.0).last() {
                self.cmdr.missions.state[2] = 1;
                self.cmdr.missions.m3_sys = t;
                self.cmdr.missions.m3_spawned = false;
                let tn = self.galaxy[t].name.clone();
                self.brief(vec![
                    "MISSION: THE PHANTOM".into(),
                    "".into(),
                    "Ilsa Morrow, the duellist they call the Phantom, has".into(),
                    "challenged you. She flies a cloaked Kestrel that only".into(),
                    "shimmers into view when it fires or comes close, and".into(),
                    "her missiles lock on by themselves.".into(),
                    "".into(),
                    format!("She waits at {}. Win, and her targeting core is yours.", tn),
                ]);
                return;
            }
        }
        if m.state[3] == 0 && c.left_g1 && c.jumps_since_g1 >= 24 && c.points >= 4500 && s.tech >= 10 && (s.government == 5 || s.government == 6) {
            let src = self.nearest_systems(sysi, |x| x.tech >= 8 && !x.quarantine, 3, 60.0);
            if src.len() == 3 {
                self.cmdr.missions.state[3] = 1;
                self.cmdr.missions.m4_sources = [src[0], src[1], src[2]];
                self.cmdr.missions.m4_have = [false; 3];
                self.cmdr.missions.m4_dest = sysi;
                let n: Vec<String> = src.iter().map(|&i| self.galaxy[i].name.clone()).collect();
                self.brief(vec![
                    "MISSION: FEVER CURE".into(),
                    "".into(),
                    format!("A fever is sweeping {}'s orbital habitats.", s.name),
                    "The cure needs three volatile compounds, each made".into(),
                    format!("only at {}, {} and {}.", n[0], n[1], n[2]),
                    "Dock at each to collect one (1 t each), then return here.".into(),
                    "They are unstable: if your shields fail under fire,".into(),
                    "a compound may be lost and must be collected again.".into(),
                    "".into(),
                    "Reward: 2000 Cr and a full inoculation.".into(),
                ]);
            }
        }
    }

    // ------------------------------------------------------------ save / load
    pub fn save(&self) -> Result<(), String> {
        let c = &self.cmdr;
        let m = &c.missions;
        let mut s = String::new();
        let mut kv = |k: &str, v: String| s.push_str(&format!("{}={}\n", k, v));
        kv("name", c.name.clone());
        kv("credits", c.credits.to_string());
        kv("fuel", c.fuel.to_string());
        kv("galaxy", c.galaxy.to_string());
        kv("system", c.system.to_string());
        kv("target", c.target.to_string());
        kv("cargo", c.cargo.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        kv("cargo_cap", c.cargo_cap.to_string());
        kv("missiles", c.missiles.to_string());
        let flags = [c.ecm, c.scoop, c.energy_unit, c.docking, c.galactic, c.yaw_boost, c.autolock, c.inoculated, c.left_g1];
        kv("flags", flags.iter().map(|&b| if b { "1" } else { "0" }).collect::<Vec<_>>().join(","));
        kv("lasers", format!("{},{},{}", c.laser_front, c.laser_rear, c.laser_side as u8));
        kv("points", c.points.to_string());
        kv("kills", c.kills.to_string());
        kv("legal", c.legal.to_string());
        kv("jumps_since_g1", c.jumps_since_g1.to_string());
        kv("visits", c.visits.to_string());
        kv("compounds", c.compounds.to_string());
        kv("mstate", m.state.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        kv("m", format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}",
            m.m1_target, m.m1_deadline, m.m2_sys, m.m2_killed as u8, m.m3_sys, m.m3_killed as u8,
            m.m4_sources[0], m.m4_sources[1], m.m4_sources[2], m.m4_have[0] as u8, m.m4_have[1] as u8, m.m4_have[2] as u8, m.m4_dest
        ));
        let _ = std::fs::create_dir_all(&self.save_dir);
        std::fs::write(self.save_dir.join("STARWRIGHT.CMD"), s).map_err(|e| e.to_string())
    }

    pub fn load(&mut self) -> Result<(), String> {
        let s = std::fs::read_to_string(self.save_dir.join("STARWRIGHT.CMD")).map_err(|_| "No saved commander".to_string())?;
        let mut c = Commander::new();
        for line in s.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let nums = |v: &str| -> Vec<f64> { v.split(',').filter_map(|x| x.trim().parse().ok()).collect() };
            match k {
                "name" => c.name = v.to_string(),
                "credits" => c.credits = v.parse().unwrap_or(100.0),
                "fuel" => c.fuel = v.parse().unwrap_or(7.0),
                "galaxy" => c.galaxy = v.parse().unwrap_or(0),
                "system" => c.system = v.parse().unwrap_or(7),
                "target" => c.target = v.parse().unwrap_or(7),
                "cargo" => { for (i, x) in nums(v).into_iter().enumerate().take(16) { c.cargo[i] = x as u32 } }
                "cargo_cap" => c.cargo_cap = v.parse().unwrap_or(20),
                "missiles" => c.missiles = v.parse().unwrap_or(3),
                "flags" => {
                    let f = nums(v);
                    let b = |i: usize| f.get(i).copied().unwrap_or(0.0) != 0.0;
                    c.ecm = b(0); c.scoop = b(1); c.energy_unit = b(2); c.docking = b(3); c.galactic = b(4);
                    c.yaw_boost = b(5); c.autolock = b(6); c.inoculated = b(7); c.left_g1 = b(8);
                }
                "lasers" => { let f = nums(v); c.laser_front = f.first().copied().unwrap_or(1.0) as u8; c.laser_rear = f.get(1).copied().unwrap_or(0.0) as u8; c.laser_side = f.get(2).copied().unwrap_or(0.0) != 0.0 }
                "points" => c.points = v.parse().unwrap_or(0),
                "kills" => c.kills = v.parse().unwrap_or(0),
                "legal" => c.legal = v.parse().unwrap_or(0),
                "jumps_since_g1" => c.jumps_since_g1 = v.parse().unwrap_or(0),
                "visits" => c.visits = v.parse().unwrap_or(0),
                "compounds" => c.compounds = v.parse().unwrap_or(0),
                "mstate" => { for (i, x) in nums(v).into_iter().enumerate().take(4) { c.missions.state[i] = x as u8 } }
                "m" => {
                    let f: Vec<usize> = nums(v).into_iter().map(|x| x as usize).collect();
                    if f.len() >= 13 {
                        let m = &mut c.missions;
                        m.m1_target = f[0]; m.m1_deadline = f[1] as u32; m.m2_sys = f[2]; m.m2_killed = f[3] != 0;
                        m.m3_sys = f[4]; m.m3_killed = f[5] != 0; m.m4_sources = [f[6], f[7], f[8]];
                        m.m4_have = [f[9] != 0, f[10] != 0, f[11] != 0]; m.m4_dest = f[12];
                    }
                }
                _ => {}
            }
        }
        self.cmdr = c;
        self.galaxy = galaxy::galaxy(self.cmdr.galaxy);
        let s = &self.galaxy[self.cmdr.system];
        self.cursor = (s.x as f32, s.y as f32);
        self.arrive_docked();
        Ok(())
    }

    // ------------------------------------------------------------ main tick
    pub fn tick(&mut self, keys: &[[bool; 10]; 8], mouse: &Mouse, synth: &mut Synth) {
        self.keys = *keys;
        self.mouse = *mouse;
        self.handle_click();
        if self.time == 0.0 {
            Self::setup_sound(synth);
        }
        self.time += DT;
        if self.page == Page::Controls && matches!(self.mode, Mode::Title | Mode::Docked) {
            self.controls_input();
            ui::draw(self);
            self.prev = self.keys;
            self.mprev = self.mouse;
            return;
        }
        if self.hit(key::ESC) && matches!(self.mode, Mode::Title | Mode::Docked) {
            self.stop_music(synth);
            synth.flush_all();
            self.quit = true;
        }
        match self.mode {
            Mode::Title => {
                if !self.music_on {
                    self.music(synth);
                }
                if self.hit(key::SPACE) || self.hit(key::RETURN) {
                    self.stop_music(synth);
                    self.cmdr = Commander::new();
                    self.galaxy = galaxy::galaxy(0);
                    self.arrive_docked();
                } else if self.hit(key::L) {
                    self.stop_music(synth);
                    if let Err(e) = self.load() {
                        self.say(e, 0xFF6040);
                    }
                } else if self.hit(key::K) {
                    self.ctl_back = Some(self.page);
                    self.page = Page::Controls;
                    self.sel = 0;
                }
            }
            Mode::Docked => self.docked_input(synth),
            Mode::Launching(t) => {
                let t = t + DT;
                if t > 1.6 {
                    self.mode = Mode::Flight;
                    self.enter_system(true);
                } else {
                    self.mode = Mode::Launching(t);
                }
            }
            Mode::Docking(t) => {
                let t = t + DT;
                if t > 2.2 {
                    self.arrive_docked();
                    // autosave every time you dock safely
                    match self.save() {
                        Ok(()) => self.say("Commander saved", 0x80FF80),
                        Err(e) => self.say(format!("Autosave failed: {e}"), 0xFF6040),
                    }
                } else {
                    self.mode = Mode::Docking(t);
                }
            }
            Mode::Hyper(t) => {
                let t = t + DT;
                if t > 2.5 {
                    self.mode = Mode::Flight;
                    self.enter_system(false);
                    if self.in_witchspace {
                        self.ships.retain(|s| s.role != Role::Station);
                        for i in 0..3 {
                            let p = v3((i as f32 - 1.0) * 1200.0, 300.0, 6000.0 + i as f32 * 500.0);
                            self.spawn(Kind::Vorn, Role::Alien, p, Orient::facing(v3(0.0, 0.0, -1.0), v3(0.0, 1.0, 0.0)));
                        }
                        self.planet = v3(0.0, 0.0, 1e9);
                        self.sun = v3(0.0, 1e9, 1e9);
                        self.say("WITCHSPACE AMBUSH - Vorn raiders!", 0xFF4040);
                    }
                } else {
                    self.mode = Mode::Hyper(t);
                }
            }
            Mode::Countdown(t) => {
                let nt = t - DT;
                if (t.ceil() as i32) != (nt.ceil() as i32) {
                    Self::sfx(synth, 4, &[(660.0, 0.4, 4)]);
                }
                if nt <= 0.0 {
                    self.do_hyperspace(synth);
                } else {
                    self.mode = Mode::Countdown(nt);
                    self.flight(synth);
                }
            }
            Mode::Flight => self.flight(synth),
            Mode::Dead(t) => {
                let t = t + DT;
                self.update_particles();
                if t > 4.0 && (self.hit(key::SPACE) || self.hit(key::RETURN)) {
                    self.mode = Mode::Title;
                } else {
                    self.mode = Mode::Dead(t);
                }
            }
        }
        for m in self.msg.iter_mut() {
            m.1 -= DT;
        }
        self.msg.retain(|m| m.1 > 0.0);
        ui::draw(self);
        self.prev = self.keys;
        self.mprev = self.mouse;
    }

    // ------------------------------------------------------------ controls screen
    fn controls_input(&mut self) {
        let n = keymap::ACTIONS.len();
        if self.rebinding {
            if self.hit(key::ESC) {
                self.rebinding = false;
                return;
            }
            for row in 0..8u8 {
                for col in 0..10u8 {
                    let k = (row << 4) | col;
                    if k == 0x00 || k == 0x01 || k == key::ESC {
                        continue;
                    }
                    if self.hit(k) {
                        self.keymap.binds[self.sel] = keymap::Bind { key: k, ctrl: self.down(0x01) };
                        self.rebinding = false;
                        let _ = self.keymap.save(&self.save_dir);
                        return;
                    }
                }
            }
            return;
        }
        let half = n.div_ceil(2);
        if self.hit(key::UP) && self.sel > 0 { self.sel -= 1 }
        if self.hit(key::DOWN) && self.sel + 1 < n { self.sel += 1 }
        if self.hit(key::RIGHT) && self.sel < half { self.sel = (self.sel + half).min(n - 1) }
        if self.hit(key::LEFT) && self.sel >= half { self.sel -= half }
        if self.hit(key::RETURN) {
            self.rebinding = true;
        }
        let mut changed = false;
        if self.hit(key::M) { self.keymap.mouse_flight = !self.keymap.mouse_flight; changed = true }
        if self.hit(key::I) { self.keymap.invert_mouse = !self.keymap.invert_mouse; changed = true }
        if self.hit(key::MINUS) { self.keymap.sensitivity = (self.keymap.sensitivity - 0.1).max(0.2); changed = true }
        if self.hit(key::PLUS) { self.keymap.sensitivity = (self.keymap.sensitivity + 0.1).min(4.0); changed = true }
        if self.hit(key::R) {
            let keep = (self.keymap.mouse_flight, self.keymap.invert_mouse, self.keymap.sensitivity);
            self.keymap = KeyMap::default();
            (self.keymap.mouse_flight, self.keymap.invert_mouse, self.keymap.sensitivity) = keep;
            changed = true;
            self.say("Controls reset to the original Elite layout", 0x80FF80);
        }
        if changed {
            let _ = self.keymap.save(&self.save_dir);
        }
        if self.hit(key::ESC) {
            self.page = self.ctl_back.take().unwrap_or(Page::Status);
        }
    }

    // ------------------------------------------------------------ docked
    fn docked_input(&mut self, synth: &mut Synth) {
        if self.page == Page::Briefing {
            if self.hit(key::RETURN) || self.hit(key::SPACE) || self.clicked() {
                self.page = self.after_brief.take().unwrap_or(Page::Status);
                Self::sfx(synth, 4, &[(880.0, 0.3, 3)]);
            }
            return;
        }
        let pages = [
            (Act::Buy, Page::Market, 1u8), (Act::Sell, Page::Market, 2), (Act::Prices, Page::Market, 0),
            (Act::Equip, Page::Equip, 0), (Act::LongChart, Page::Galaxy, 0), (Act::ShortChart, Page::Local, 0),
            (Act::Data, Page::Info, 0), (Act::Status, Page::Status, 0), (Act::Inventory, Page::Missions, 0),
            (Act::Disk, Page::Disk, 0),
        ];
        for (a, p, mm) in pages {
            if self.act_hit(a) {
                if self.page != p {
                    self.sel = 0;
                }
                self.page = p;
                self.market_mode = mm;
            }
        }
        if self.act_hit(Act::Launch) {
            self.mode = Mode::Launching(0.0);
            Self::sfx(synth, 5, &[(120.0, 0.4, 20), (180.0, 0.4, 20), (240.0, 0.4, 30)]);
            return;
        }
        match self.page {
            Page::Market => {
                if self.hit(key::UP) && self.sel > 0 { self.sel -= 1 }
                if self.hit(key::DOWN) && self.sel < 15 { self.sel += 1 }
                let n = if self.down(key::SHIFT) { 10 } else { 1 };
                let buy = self.hit(key::RIGHT) || (self.market_mode == 1 && self.hit(key::RETURN));
                let sell = self.hit(key::LEFT) || (self.market_mode == 2 && self.hit(key::RETURN));
                if buy {
                    for _ in 0..n { self.buy(self.sel) }
                }
                if sell {
                    for _ in 0..n { self.sell(self.sel) }
                }
            }
            Page::Equip => {
                let list = self.equip_list();
                if self.hit(key::UP) && self.sel > 0 { self.sel -= 1 }
                if self.hit(key::DOWN) && self.sel + 1 < list.len() { self.sel += 1 }
                if self.hit(key::RETURN) {
                    if let Some(&(e, _, price, _)) = list.get(self.sel) {
                        self.buy_equip(e, price);
                    }
                }
            }
            Page::Galaxy | Page::Local => self.chart_input(),
            Page::Disk => {
                if self.hit(key::S) {
                    match self.save() {
                        Ok(()) => self.say("Commander saved", 0x80FF80),
                        Err(e) => self.say(e, 0xFF6040),
                    }
                }
                if self.hit(key::L) {
                    if let Err(e) = self.load() {
                        self.say(e, 0xFF6040)
                    } else {
                        self.say("Commander loaded", 0x80FF80)
                    }
                }
                if self.hit(key::N) {
                    self.cmdr = Commander::new();
                    self.galaxy = galaxy::galaxy(0);
                    self.arrive_docked();
                }
                if self.hit(key::K) {
                    self.ctl_back = Some(Page::Disk);
                    self.page = Page::Controls;
                    self.sel = 0;
                }
            }
            _ => {}
        }
    }

    fn chart_input(&mut self) {
        let sp = if self.down(key::SHIFT) { 4.0 } else { 1.2 };
        let local = self.page == Page::Local;
        let k = if local { sp * 0.35 } else { sp };
        if self.down(key::LEFT) { self.cursor.0 -= k }
        if self.down(key::RIGHT) { self.cursor.0 += k }
        if self.down(key::UP) { self.cursor.1 -= k }
        if self.down(key::DOWN) { self.cursor.1 += k }
        if self.act_hit(Act::Home) {
            let h = &self.galaxy[self.cmdr.system];
            self.cursor = (h.x as f32, h.y as f32);
        }
        self.cursor.0 = self.cursor.0.clamp(0.0, 255.0);
        self.cursor.1 = self.cursor.1.clamp(0.0, 127.0);
        // the system nearest the cursor is always the hyperspace destination
        let c = self.cursor;
        if let Some(s) = self.galaxy.iter().min_by(|a, b| {
            let da = (a.x as f32 - c.0).powi(2) + (a.y as f32 - c.1).powi(2);
            let db = (b.x as f32 - c.0).powi(2) + (b.y as f32 - c.1).powi(2);
            da.partial_cmp(&db).unwrap()
        }) {
            self.cmdr.target = s.index;
            let (name, idx) = (s.name.clone(), s.index);
            if self.hit(key::RETURN) {
                self.cursor = (s.x as f32, s.y as f32);
            }
            if self.act_hit(Act::Distance) {
                let d = galaxy::distance_ly(&self.galaxy[self.cmdr.system], &self.galaxy[idx]);
                self.say(format!("{}: {:.1} light years", name, d), 0xFFD860);
            }
        }
    }

    fn buy(&mut self, i: usize) {
        let price = self.market.price[i];
        let c = &COMMODITIES[i];
        if self.market.qty[i] == 0 || self.cmdr.credits < price {
            return;
        }
        if c.unit == "t" && self.cmdr.cargo_used() >= self.cmdr.cargo_cap {
            return;
        }
        self.cmdr.credits -= price;
        self.market.qty[i] -= 1;
        self.cmdr.cargo[i] += 1;
    }
    fn sell(&mut self, i: usize) {
        if self.cmdr.cargo[i] == 0 {
            return;
        }
        self.cmdr.cargo[i] -= 1;
        self.market.qty[i] += 1;
        self.cmdr.credits += self.market.price[i];
    }

    pub fn equip_list(&self) -> Vec<(galaxy::Equip, &'static str, u32, bool)> {
        let tech = self.sys().tech;
        galaxy::EQUIPMENT
            .iter()
            .filter(|e| e.3 <= tech)
            .map(|&(e, n, p, _)| {
                let owned = match e {
                    galaxy::Equip::Fuel => self.cmdr.fuel >= 7.0,
                    galaxy::Equip::Missile => self.cmdr.missiles >= 4,
                    galaxy::Equip::CargoBay => self.cmdr.cargo_cap > 20,
                    galaxy::Equip::Ecm => self.cmdr.ecm,
                    galaxy::Equip::FuelScoop => self.cmdr.scoop,
                    galaxy::Equip::EnergyUnit => self.cmdr.energy_unit,
                    galaxy::Equip::DockingComputer => self.cmdr.docking,
                    galaxy::Equip::GalacticDrive => self.cmdr.galactic,
                    galaxy::Equip::BeamLaser => self.cmdr.laser_front >= 2,
                    galaxy::Equip::MilitaryLaser => self.cmdr.laser_front >= 3,
                    galaxy::Equip::RearLaser => self.cmdr.laser_rear >= 1,
                    galaxy::Equip::SideLasers => self.cmdr.laser_side,
                };
                let price = if e == galaxy::Equip::Fuel { ((7.0 - self.cmdr.fuel) * p as f32).ceil() as u32 } else { p };
                (e, n, price, owned)
            })
            .collect()
    }

    fn buy_equip(&mut self, e: galaxy::Equip, price: u32) {
        use galaxy::Equip::*;
        let list = self.equip_list();
        if list.iter().any(|x| x.0 == e && x.3) {
            self.say("Already fitted", 0xFFC040);
            return;
        }
        if self.cmdr.credits < price as f32 {
            self.say("Not enough credits", 0xFF6040);
            return;
        }
        self.cmdr.credits -= price as f32;
        match e {
            Fuel => self.cmdr.fuel = 7.0,
            Missile => self.cmdr.missiles += 1,
            CargoBay => self.cmdr.cargo_cap = 35,
            Ecm => self.cmdr.ecm = true,
            FuelScoop => self.cmdr.scoop = true,
            EnergyUnit => self.cmdr.energy_unit = true,
            DockingComputer => self.cmdr.docking = true,
            GalacticDrive => self.cmdr.galactic = true,
            BeamLaser => self.cmdr.laser_front = 2,
            MilitaryLaser => self.cmdr.laser_front = 3,
            RearLaser => self.cmdr.laser_rear = 1,
            SideLasers => self.cmdr.laser_side = true,
        }
        self.say("Fitted", 0x80FF80);
    }

    // ------------------------------------------------------------ hyperspace
    fn start_countdown(&mut self) {
        let here = &self.galaxy[self.cmdr.system];
        let there = &self.galaxy[self.cmdr.target];
        let d = galaxy::distance_ly(here, there);
        if self.cmdr.target == self.cmdr.system && !self.in_witchspace {
            self.say("Choose a destination on the chart first (f4 or f5)", 0xFFC040);
        } else if d > self.cmdr.fuel {
            self.say(format!("Out of range: {:.1} LY needed", d), 0xFF6040);
        } else {
            self.mode = Mode::Countdown(10.0);
            self.say(format!("Hyperspace to {} in 10 seconds", there.name), 0x80C0FF);
        }
    }

    fn do_hyperspace(&mut self, synth: &mut Synth) {
        let d = galaxy::distance_ly(&self.galaxy[self.cmdr.system], &self.galaxy[self.cmdr.target]);
        self.cmdr.fuel = (self.cmdr.fuel - d).max(0.0);
        let misjump = (self.rng.chance(0.03) && self.cmdr.points > 200) || self.force_witch;
        self.force_witch = false;
        if misjump {
            self.in_witchspace = true;
        } else {
            self.in_witchspace = false;
            self.cmdr.system = self.cmdr.target;
        }
        if self.cmdr.left_g1 {
            self.cmdr.jumps_since_g1 += 1;
        }
        let s = self.sys().clone();
        self.cursor = (s.x as f32, s.y as f32);
        self.mode = Mode::Hyper(0.0);
        Self::sfx(synth, 5, &[(110.0, 0.5, 20), (220.0, 0.5, 20), (330.0, 0.5, 20), (440.0, 0.5, 20), (880.0, 0.4, 40)]);
    }

    fn galactic_jump(&mut self, synth: &mut Synth) {
        if !self.cmdr.galactic {
            return;
        }
        self.cmdr.galactic = false;
        self.cmdr.galaxy = (self.cmdr.galaxy + 1) % galaxy::GALAXIES;
        if self.cmdr.galaxy != 0 {
            self.cmdr.left_g1 = true;
        }
        self.galaxy = galaxy::galaxy(self.cmdr.galaxy);
        let s = self.cmdr.system;
        self.cmdr.target = s;
        self.in_witchspace = false;
        self.mode = Mode::Hyper(0.0);
        let c = &self.galaxy[s];
        self.cursor = (c.x as f32, c.y as f32);
        Self::sfx(synth, 5, &[(80.0, 0.5, 20), (160.0, 0.5, 20), (320.0, 0.5, 20), (640.0, 0.5, 20), (1280.0, 0.4, 60)]);
    }

    // ------------------------------------------------------------ flight
    fn hostiles_near(&self, r: f32) -> bool {
        self.ships.iter().any(|s| s.hostile && s.pos.len() < r && !matches!(s.role, Role::Missile { .. }))
    }

    fn rotate_world(&mut self, f: impl Fn(V3) -> V3) {
        self.planet = f(self.planet);
        self.sun = f(self.sun);
        for s in self.ships.iter_mut() {
            s.pos = f(s.pos);
            s.o.map(&f);
        }
        for p in self.particles.iter_mut() {
            p.pos = f(p.pos);
            p.vel = f(p.vel);
        }
        for d in self.dust.iter_mut() {
            *d = f(*d);
        }
    }

    /// Inside the station's safe zone?
    pub fn in_safe_zone(&self) -> bool {
        self.ships.iter().any(|s| s.role == Role::Station && s.pos.len() < SAFE_ZONE)
    }

    /// The station launches a police wing. Against pirates, they hunt the nearest
    /// hostiles; against the player (who broke the peace), they come for you.
    fn scramble_police(&mut self, against_player: bool, synth: &mut Synth) {
        if self.zone_alert > 0.0 {
            // already scrambled; if the player is now the problem, turn the wing on them
            if against_player {
                for s in self.ships.iter_mut().filter(|s| s.role == Role::Police) {
                    s.hostile = true;
                    s.target = None;
                }
            }
            return;
        }
        let Some(st) = self.ships.iter().find(|s| s.role == Role::Station).cloned() else { return };
        self.zone_alert = 25.0;
        // launch out of the station's flanks, clear of the docking approach
        let r = self.models[&Kind::Station].radius;
        for k in 0..3 {
            let out = match k { 0 => st.o.side, 1 => -st.o.side, _ => st.o.roof };
            let face = Orient::facing(out, st.o.nose);
            let id = self.spawn(Kind::Lancer, Role::Police, st.pos + out * (r + 260.0), face);
            if let Some(p) = self.ships.iter_mut().find(|s| s.id == id) {
                p.speed = models::spec(Kind::Lancer).speed;
                p.hostile = against_player;
                p.cool = 1.0;
            }
        }
        if against_player {
            self.say("You fired in the safe zone – police are responding", 0xFF4040);
        } else {
            self.say("Station: police scrambled – stay close to the station", 0x80C0FF);
        }
        Self::sfx(synth, 7, &[(660.0, 0.4, 8), (880.0, 0.4, 8), (660.0, 0.4, 8), (880.0, 0.4, 8)]);
    }

    /// Why the jump drive can't engage right now, if it can't.
    fn jump_lock(&self) -> Option<&'static str> {
        if self.ships.iter().any(|s| s.role == Role::Station && s.pos.len() < 20000.0) {
            return Some("station nearby");
        }
        if self.ships.iter().any(|s| s.pos.len() < 8000.0 && !matches!(s.role, Role::Cargo(_) | Role::Rock | Role::Missile { .. } | Role::Station)) {
            return Some("ships nearby");
        }
        if self.planet.len() < self.planet_r * 1.25 {
            return Some("too close to the planet");
        }
        if (self.sun).len() < self.sun_r * 1.6 {
            return Some("too close to the sun");
        }
        None
    }
    fn translate_world(&mut self, dz: f32) {
        let m = v3(0.0, 0.0, dz);
        self.planet = self.planet - m;
        self.sun = self.sun - m;
        for s in self.ships.iter_mut() {
            s.pos = s.pos - m;
        }
        for p in self.particles.iter_mut() {
            p.pos = p.pos - m;
        }
        for d in self.dust.iter_mut() {
            *d = *d - m;
        }
    }

    fn explode(&mut self, pos: V3, col: u32, n: usize, synth: &mut Synth) {
        for _ in 0..n {
            let v = self.rng.unit() * self.rng.range(40.0, 320.0);
            let c = match self.rng.below(4) { 0 => 0xFFF0A0, 1 => 0xFF9020, 2 => col, _ => 0xFF4010 };
            self.particles.push(Particle { pos, vel: v, life: self.rng.range(0.8, 2.2), col: c });
        }
        let vol = (1.0 - pos.len() / 20000.0).clamp(0.2, 1.0);
        Self::sfx(synth, 2, &[(220.0, vol, 90)]);
    }

    fn damage_player(&mut self, amount: f32, from: V3, synth: &mut Synth) {
        let front = from.z > 0.0;
        let sh = if front { &mut self.shield_f } else { &mut self.shield_r };
        let absorbed = amount.min(*sh);
        *sh -= absorbed;
        let rest = amount - absorbed;
        self.energy -= rest * 0.9;
        self.hit_flash = 0.25;
        Self::sfx(synth, 6, &[(90.0, 0.7, 10)]);
        if rest > 0.0 && self.cmdr.compounds > 0 && self.cmdr.missions.state[3] == 1 && self.rng.chance(0.35) {
            // a volatile compound ruptures
            let m = &mut self.cmdr.missions;
            if let Some(k) = (0..3).find(|&k| m.m4_have[k]) {
                m.m4_have[k] = false;
                self.cmdr.compounds -= 1;
                let n = self.galaxy[m.m4_sources[k]].name.clone();
                self.say(format!("A compound ruptured! Collect another at {}", n), 0xFF4040);
            }
        }
        if self.energy <= 0.0 {
            self.die(synth);
        }
    }

    fn die(&mut self, synth: &mut Synth) {
        self.explode(v3(0.0, 0.0, 30.0), 0xFFFFFF, 200, synth);
        self.mode = Mode::Dead(0.0);
        self.speed = 0.0;
        self.ships.clear();
    }

    fn kill_ship(&mut self, idx: usize, by_player: bool, synth: &mut Synth) {
        let s = self.ships.remove(idx);
        let col = self.models[&s.kind].color;
        let n = (self.models[&s.kind].radius / 2.0) as usize + 30;
        self.explode(s.pos, col, n.min(160), synth);
        if self.lock == Some(s.id) {
            self.lock = None;
        }
        if !by_player {
            return;
        }
        let sp = models::spec(s.kind);
        if !matches!(s.role, Role::Missile { .. } | Role::Cargo(_) | Role::Rock) {
            self.cmdr.kills += 1;
        }
        self.cmdr.points += sp.points;
        match s.role {
            Role::Pirate | Role::Alien | Role::Mission(_) => {
                if sp.bounty > 0 {
                    self.cmdr.credits += sp.bounty as f32;
                    self.say(format!("Bounty: {} Cr", sp.bounty), 0x80FF80);
                }
            }
            Role::Police => self.cmdr.legal = self.cmdr.legal.max(64) + 20,
            Role::Trader => self.cmdr.legal += 12,
            _ => {}
        }
        if s.role == Role::Mission(2) {
            self.cmdr.missions.m2_killed = true;
            self.say("The Seraph is destroyed! Dock to report.", 0x80FF80);
        }
        if s.role == Role::Mission(3) {
            self.cmdr.missions.m3_killed = true;
            self.say("The Phantom falls. Dock to claim your prize.", 0x80FF80);
        }
        // drop cargo
        if matches!(s.role, Role::Pirate | Role::Trader) && self.rng.chance(0.5) {
            let c = self.rng.below(16) as usize;
            let o = Orient::facing(self.rng.unit(), v3(0.0, 1.0, 0.0));
            self.spawn(Kind::Canister, Role::Cargo(c), s.pos, o);
        }
        if s.role == Role::Rock && self.rng.chance(0.6) {
            let o = Orient::facing(self.rng.unit(), v3(0.0, 1.0, 0.0));
            self.spawn(Kind::Canister, Role::Cargo(11), s.pos, o);
        }
    }

    fn random_encounter(&mut self) {
        let s = self.sys().clone();
        let danger = (8 - s.government) as f32 / 8.0;
        let roll = self.rng.f();
        let dir = (v3(self.rng.range(-0.8, 0.8), self.rng.range(-0.5, 0.5), self.rng.range(0.3, 1.0))).norm();
        let pos = dir * self.rng.range(8000.0, 13000.0);
        let face_us = Orient::facing(-dir, v3(0.0, 1.0, 0.0));
        if self.in_witchspace {
            return;
        }
        if roll < 0.18 + danger * 0.35 {
            let most = if self.cmdr.points < 100 { 2 } else if danger > 0.6 { 3 } else { 2 };
            let n = 1 + self.rng.below(most);
            let kinds = [Kind::Hornet, Kind::Wasp, Kind::Barracuda, Kind::Kestrel, Kind::Hornet, Kind::Mantis, Kind::Pike, Kind::Mantis];
            for i in 0..n {
                let k = kinds[self.rng.below(kinds.len() as u32) as usize];
                let off = self.rng.unit() * 400.0 * i as f32;
                self.spawn(k, Role::Pirate, pos + off, face_us);
            }
            if n > 1 {
                self.say("Pirates on the scanner!", 0xFF6040);
            }
        } else if roll < 0.55 {
            let o = Orient::facing(dir, v3(0.0, 1.0, 0.0));
            let k = [Kind::Drifter, Kind::Gannet, Kind::Tern, Kind::Drifter][self.rng.below(4) as usize];
            self.spawn(k, Role::Trader, pos, o);
        } else if roll < 0.72 {
            self.spawn(Kind::Lancer, Role::Police, pos, face_us);
        } else if roll < 0.9 {
            for _ in 0..(2 + self.rng.below(4)) {
                let p = pos + self.rng.unit() * self.rng.range(200.0, 1500.0);
                let o = Orient::facing(self.rng.unit(), v3(0.0, 1.0, 0.0));
                self.spawn(Kind::Asteroid, Role::Rock, p, o);
            }
        } else if self.rng.chance(0.25) && self.cmdr.points > 300 {
            self.spawn(Kind::Vorn, Role::Alien, pos, face_us);
            self.say("Vorn raider inbound!", 0xFF4040);
        } else {
            self.spawn(Kind::Kestrel, Role::Hunter, pos, face_us);
        }
    }

    fn flight(&mut self, synth: &mut Synth) {
        if self.act_hit(Act::Pause) {
            self.paused = !self.paused;
        }
        if self.paused {
            if self.down(0x01) && self.hit(key::X) {
                self.force_witch = !self.force_witch;
                if self.force_witch {
                    self.say("Next jump: witchspace", 0xC060FF);
                } else {
                    self.say("Witchspace jump cancelled", 0xA0A0A0);
                }
            }
            return;
        }
        let station_idx = self.ships.iter().position(|s| s.role == Role::Station);
        // ---------------- views and pages (original Elite: f0-f3 views, f4-f9 screens)
        for (a, v) in [(Act::Front, 0u8), (Act::Rear, 1), (Act::Left, 2), (Act::Right, 3)] {
            if self.act_hit(a) {
                self.flight_page = false;
                self.view = v;
            }
        }
        for (a, p, mm) in [
            (Act::LongChart, Page::Galaxy, 0u8), (Act::ShortChart, Page::Local, 0), (Act::Data, Page::Info, 0),
            (Act::Prices, Page::Market, 0), (Act::Status, Page::Status, 0), (Act::Inventory, Page::Missions, 0),
        ] {
            if self.act_hit(a) {
                self.flight_page = true;
                self.page = p;
                self.market_mode = mm;
            }
        }
        let on_chart = self.flight_page && matches!(self.page, Page::Galaxy | Page::Local);
        if on_chart {
            self.chart_input();
        }
        // ---------------- controls
        let (mut tp, mut tr, mut ty) = (0.0f32, 0.0f32, 0.0f32);
        if self.act_down(Act::Climb) { tp += 1.0 }
        if self.act_down(Act::Dive) { tp -= 1.0 }
        if self.act_down(Act::RollRight) { tr += 1.0 }
        if self.act_down(Act::RollLeft) { tr -= 1.0 }
        if self.act_down(Act::YawRight) { ty += 1.0 }
        if self.act_down(Act::YawLeft) { ty -= 1.0 }
        // mouse as a virtual joystick (pointer captured by the frontend)
        let mouse_fly = self.keymap.mouse_flight && self.mouse.captured && !self.flight_page;
        if mouse_fly {
            let k = 0.004 * self.keymap.sensitivity;
            let inv = if self.keymap.invert_mouse { -1.0 } else { 1.0 };
            self.stick.0 = (self.stick.0 + self.mouse.dx * k).clamp(-1.0, 1.0) * 0.985;
            self.stick.1 = (self.stick.1 + self.mouse.dy * k * inv).clamp(-1.0, 1.0) * 0.985;

            if self.mouse.wheel != 0.0 {
                self.speed = (self.speed + self.mouse.wheel * 40.0).clamp(0.0, 420.0);
            }
        } else {
            self.stick = (0.0, 0.0);
        }
        let max_speed = 420.0;
        if self.act_down(Act::Faster) { self.speed = (self.speed + 300.0 * DT).min(max_speed) }
        if self.act_down(Act::Slower) { self.speed = (self.speed - 300.0 * DT).max(0.0) }
        if self.act_hit(Act::Docking) && self.cmdr.docking {
            self.autodock = !self.autodock;
            self.say(if self.autodock { "Docking autopilot engaged" } else { "Docking autopilot off" }, 0x80C0FF);
        }
        if self.act_hit(Act::Hyperspace) && self.mode == Mode::Flight {
            if self.hostiles_near(5000.0) {
                self.say("Mass locked – hostiles nearby", 0xFF6040);
            } else {
                self.start_countdown();
            }
        }
        if self.act_hit(Act::Galactic) && self.mode == Mode::Flight {
            if self.cmdr.galactic {
                self.galactic_jump(synth);
                return;
            } else {
                self.say("No galactic drive fitted", 0xFF6040);
            }
        }
        // Jump drive: each press (or holding the key) fires a burst that carries you
        // a good stretch of the way across the system, until something mass-locks you.
        let lock = self.jump_lock();
        if self.act_hit(Act::Jump) || (self.act_down(Act::Jump) && self.jump_left <= 0.0) {
            if let Some(why) = lock {
                if self.act_hit(Act::Jump) {
                    self.say(format!("Jump drive mass locked – {why}"), 0xFF6040);
                }
            } else if self.jump_left <= 0.0 {
                self.jump_left = (self.planet_r * 0.8).max(20000.0);
                Self::sfx(synth, 5, &[(110.0, 0.35, 4), (165.0, 0.3, 4), (220.0, 0.25, 6)]);
                self.say("Jump", 0x60C0FF);
            }
        }
        if self.jump_left > 0.0 {
            if lock.is_some() {
                self.jump_left = 0.0;
            } else {
                let mut step = (self.jump_left).min((self.planet_r * 4.0).max(100000.0) * DT);
                // don't overshoot into the planet's or sun's mass-lock zone on the last step
                for (c, r) in [(self.planet, self.planet_r * 1.3), (self.sun, self.sun_r * 1.65)] {
                    if c.z > 0.0 {
                        let perp = (c.x * c.x + c.y * c.y).sqrt();
                        if perp < r {
                            let room = c.z - (r * r - perp * perp).sqrt();
                            step = step.min(room.max(0.0));
                        }
                    }
                }
                if step <= 1.0 {
                    self.jump_left = 0.0;
                }
                self.translate_world(step);
                self.jump_left -= step;
            }
        }
        // missiles
        if self.cmdr.autolock && self.lock.is_none() {
            self.lock = self
                .ships
                .iter()
                .filter(|s| s.hostile && !matches!(s.role, Role::Missile { .. }) && s.pos.len() < 9000.0)
                .min_by(|a, b| a.pos.len().partial_cmp(&b.pos.len()).unwrap())
                .map(|s| s.id);
        }
        if (self.act_hit(Act::Target) || (mouse_fly && self.mouse.middle && !self.mprev.middle)) && self.cmdr.missiles > 0 {
            self.arming = true;
            self.say("Missile armed – centre a target", 0xFFC040);
        }
        if self.act_hit(Act::Unarm) {
            self.arming = false;
            self.lock = None;
        }
        if self.arming && self.lock.is_none() {
            if let Some(s) = self.ships.iter().filter(|s| s.pos.z > 0.0 && s.role != Role::Station).find(|s| {
                let perp = (s.pos.x * s.pos.x + s.pos.y * s.pos.y).sqrt();
                perp < s.pos.z * 0.08 + 40.0 && s.pos.z < 12000.0
            }) {
                self.lock = Some(s.id);
                self.arming = false;
                Self::sfx(synth, 4, &[(1200.0, 0.4, 3), (1600.0, 0.4, 3)]);
                self.say("Target locked", 0xFFC040);
            }
        }
        if mouse_fly && self.mouse.right && !self.mprev.right && self.lock.is_none() && self.cmdr.missiles > 0 {
            // right click: arm, and lock straight away if something is centred
            self.arming = true;
        }
        let fire_missile = self.act_hit(Act::Missile) || (mouse_fly && self.mouse.right && !self.mprev.right && self.lock.is_some());
        if fire_missile && self.cmdr.missiles > 0 {
            if let Some(t) = self.lock {
                self.cmdr.missiles -= 1;
                let o = Orient::default();
                let id = self.spawn(Kind::Missile, Role::Missile { target: Some(t), player: true }, v3(0.0, -30.0, 60.0), o);
                if let Some(s) = self.ships.iter_mut().find(|s| s.id == id) {
                    s.speed = 500.0;
                    s.hostile = false;
                }
                self.lock = None;
                Self::sfx(synth, 3, &[(800.0, 0.6, 40)]);
                if let Some(target) = self.ships.iter_mut().find(|s| s.id == t) {
                    if matches!(target.role, Role::Trader | Role::Police | Role::Hunter) {
                        target.hostile = true;
                    }
                }
            } else {
                self.say("No target locked (T to arm)", 0xFFC040);
            }
        }
        if self.act_hit(Act::Ecm) && self.cmdr.ecm {
            let before = self.ships.len();
            self.ships.retain(|s| !matches!(s.role, Role::Missile { player: false, .. }) || s.pos.len() > 8000.0);
            self.energy -= 0.08;
            self.ecm_t = 0.6;
            Self::sfx(synth, 4, &[(300.0, 0.5, 4), (900.0, 0.5, 4), (300.0, 0.5, 4), (900.0, 0.5, 4)]);
            if self.ships.len() < before {
                self.say("ECM: missile destroyed", 0x80FF80);
            }
        }
        // docking autopilot steering
        if self.autodock {
            if let Some(si) = station_idx {
                let st = &self.ships[si];
                let slot = st.pos + st.o.nose * 270.0;
                let approach = st.pos + st.o.nose * 1600.0;
                let to_app = approach;
                let along = (-st.pos).dot(st.o.nose);
                let tgt = if along > 300.0 { slot } else { to_app };
                let d = tgt.norm();
                // bring the target to the centre of the view: up = nose up, right = yaw right
                tp = (d.y * 4.0).clamp(-1.0, 1.0);
                ty = (d.x * 4.0).clamp(-1.0, 1.0);
                if d.z < 0.0 {
                    tp = 1.0;
                }
                let want = if tgt.len() < 800.0 { 90.0 } else { 260.0 };
                self.speed += (want - self.speed).clamp(-200.0 * DT, 200.0 * DT);
                if tgt.len() < 900.0 && along > 150.0 {
                    // close enough: the autopilot completes the docking
                    self.mode = Mode::Docking(0.0);
                    self.music(synth);
                    return;
                }
            }
        }
        let yaw_rate = if self.cmdr.yaw_boost || self.autodock { 1.1 } else { 0.35 };
        // keys: the turn rate builds up the longer you hold the key, so a quick tap
        // is a small nudge (good for lining up with the slot), and the dampers stop
        // the turn promptly when you let go. This applies whether or not the mouse
        // is also flying the ship.
        fn ramp(rate: &mut f32, input: f32, max: f32, accel: f32) {
            if input == 0.0 {
                *rate *= 0.78;
                if rate.abs() < 0.002 { *rate = 0.0 }
            } else {
                let target = input * max;
                let a = if *rate * target < 0.0 { accel * 4.0 } else { accel };
                *rate += (target - *rate).clamp(-a * DT, a * DT);
            }
        }
        ramp(&mut self.krate.0, tp, 1.5, 1.2);
        ramp(&mut self.krate.1, tr, 2.4, 2.4);
        ramp(&mut self.krate.2, ty, yaw_rate, yaw_rate);
        // mouse stick: follow it smoothly
        let (sp_, sr_) = if mouse_fly { (self.stick.1, self.stick.0) } else { (0.0, 0.0) };
        self.srate.0 += (sp_ * 1.5 - self.srate.0) * 0.15;
        self.srate.1 += (sr_ * 2.4 - self.srate.1) * 0.15;
        self.srate.2 = 0.0;
        self.pitch = (self.krate.0 + self.srate.0).clamp(-1.5, 1.5);
        self.roll = (self.krate.1 + self.srate.1).clamp(-2.4, 2.4);
        self.yaw = (self.krate.2 + self.srate.2).clamp(-yaw_rate, yaw_rate);
        let (p, r, y) = (self.pitch * DT, self.roll * DT, self.yaw * DT);
        self.rotate_world(|v| v.rotz(r).rotx(p).roty(-y));
        self.translate_world(self.speed * DT);
        self.planet_rot += DT * 0.01;

        // ---------------- objects
        let mut rng = self.rng.clone();
        let player_legal = self.cmdr.legal;
        let mut enemy_fire: Vec<(f32, V3)> = vec![];
        let mut new_missiles: Vec<V3> = vec![];
        let n = self.ships.len();
        let attackers: Vec<u32> = {
            let mut h: Vec<(f32, u32)> = self
                .ships
                .iter()
                .filter(|s| s.hostile && s.target.is_none() && !matches!(s.role, Role::Missile { .. } | Role::Station | Role::Police))
                .map(|s| (s.pos.len(), s.id))
                .collect();
            h.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            h.into_iter().take(2).map(|x| x.1).collect()
        };
        let mut ship_fire: Vec<(u32, f32, u32)> = vec![];
        for i in 0..n {
            let ids: Vec<(u32, V3)> = self.ships.iter().map(|s| (s.id, s.pos)).collect();
            // ships the police will go after: hostile, and in or near the station's zone
            let prey: Vec<(u32, V3)> = self
                .ships
                .iter()
                .filter(|s| s.hostile && matches!(s.role, Role::Pirate | Role::Alien | Role::Mission(_)))
                .filter(|s| station_idx.map_or(false, |k| (self.ships[k].pos - s.pos).len() < SAFE_ZONE * 1.5))
                .map(|s| (s.id, s.pos))
                .collect();
            let st_pos = station_idx.map(|k| self.ships[k].pos);
            let s = &mut self.ships[i];
            s.flash = (s.flash - DT * 4.0).max(0.0);
            s.fired = (s.fired - DT).max(0.0);
            let sp = models::spec(s.kind);
            if s.role == Role::Police && player_legal >= 40 {
                s.hostile = true;
            }
            let mut steer_to: Option<V3> = None;
            match s.role {
                Role::Station => {
                    let ax = s.o.nose;
                    s.o.map(|v| v.rot_axis(ax, 0.12 * DT));
                    s.o.orthonormalize();
                }
                Role::Rock | Role::Cargo(_) | Role::Pod => {
                    let (a, b) = s.spin;
                    s.o.turn(a * DT, b * DT, 0.0);
                }
                Role::Missile { target, player } => {
                    let tpos = if player { target.and_then(|t| ids.iter().find(|x| x.0 == t)).map(|x| x.1) } else { Some(v3(0.0, 0.0, 0.0)) };
                    match tpos {
                        Some(tp_) => steer_to = Some(tp_ - s.pos),
                        None => s.hp = -1.0,
                    }
                    s.speed = (s.speed + 400.0 * DT).min(sp.speed);
                }
                _ => {
                    // police with nobody assigned pick the nearest hostile near the station
                    if s.role == Role::Police && !s.hostile && s.target.is_none() {
                        let me = s.pos;
                        s.target = prey.iter().min_by(|a, b| (a.1 - me).len().partial_cmp(&(b.1 - me).len()).unwrap()).map(|x| x.0);
                    }
                    let mut dogfight = false;
                    if let Some(t) = s.target {
                        match ids.iter().find(|x| x.0 == t) {
                            Some(&(_, tpos)) => {
                                dogfight = true;
                                let to_t = tpos - s.pos;
                                let dist = to_t.len();
                                if s.evade > 0.0 {
                                    s.evade -= DT;
                                    steer_to = Some(s.o.roof * 300.0);
                                } else if dist < 350.0 {
                                    s.evade = rng.range(0.8, 1.8);
                                } else if !s.hostile && s.pos.len() < 450.0 {
                                    steer_to = Some(s.pos);
                                } else {
                                    steer_to = Some(to_t);
                                }
                                s.speed = sp.speed * 0.9;
                                let aim = s.o.nose.dot(to_t.norm());
                                s.cool -= DT;
                                let need = if s.role == Role::Police { 0.975 } else { 0.99 };
                                if aim > need && dist < 3000.0 && s.cool <= 0.0 && sp.laser > 0.0 {
                                    s.cool = rng.range(0.5, 1.2);
                                    s.fired = 0.25;
                                    s.beam_to = tpos;
                                    let dmg = if s.role == Role::Police { 30.0 } else { sp.laser * 1.5 };
                                    if rng.chance(if s.role == Role::Police { 0.85 } else { 0.7 }) {
                                        ship_fire.push((t, dmg, s.id));
                                    }
                                }
                            }
                            None => s.target = None,
                        }
                    }
                    if dogfight {
                    } else if s.hostile {
                        let to_player = -s.pos;
                        let dist = to_player.len();
                        let attacking = attackers.contains(&s.id) || s.role == Role::Police;
                        if !attacking {
                            // wingmen hang back and circle until it's their turn
                            if dist < 3000.0 {
                                steer_to = Some(s.pos.norm() * 3500.0 + s.o.side * 800.0 - s.pos);
                            } else {
                                steer_to = Some(s.o.side * 600.0 + to_player * 0.2);
                            }
                        } else if s.evade > 0.0 {
                            s.evade -= DT;
                            steer_to = Some(s.pos + s.o.roof * 300.0);
                        } else if dist < 450.0 {
                            s.evade = rng.range(1.0, 2.5);
                        } else {
                            steer_to = Some(to_player);
                        }
                        s.speed = sp.speed * if s.hp < sp.hp * 0.3 { 1.0 } else { 0.85 };
                        // fire lasers when lined up
                        let aim = s.o.nose.dot(to_player.norm());
                        s.cool -= DT;
                        if attacking && aim > 0.993 && dist < 3500.0 && s.cool <= 0.0 && sp.laser > 0.0 {
                            s.cool = rng.range(0.7, 1.6);
                            s.fired = 0.25;
                            s.beam_to = v3(0.0, 0.0, 0.0);
                            // pirates aren't crack shots: further away, more of them miss
                            if rng.chance(0.8 - dist / 7000.0) {
                                let dmg = sp.laser * (1.0 - dist / 5000.0) / 100.0 * 0.6;
                                enemy_fire.push((dmg, s.pos));
                            }
                        }
                        let missile_ok = attacking && s.missiles > 0 && dist < 6000.0 && dist > 1200.0 && rng.chance(0.004);
                        if missile_ok {
                            s.missiles -= 1;
                            new_missiles.push(s.pos + s.o.nose * 80.0);
                        }
                    } else {
                        match s.role {
                            Role::Trader | Role::Police | Role::Hunter => {
                                if let Some(sp_) = st_pos {
                                    if (sp_ - s.pos).len() > 3000.0 {
                                        steer_to = Some(sp_ - s.pos);
                                    }
                                }
                                s.speed = sp.speed * 0.5;
                            }
                            _ => {}
                        }
                    }
                }
            }
            if let Some(dir) = steer_to {
                let d = dir.norm();
                let c = s.o.nose.dot(d).clamp(-1.0, 1.0);
                let ang = c.acos();
                if ang > 1e-3 {
                    let ax = s.o.nose.cross(d).norm();
                    let step = ang.min(sp.turn * if s.hostile { 0.8 } else { 1.0 } * DT);
                    s.o.map(|v| v.rot_axis(ax, step));
                    s.o.orthonormalize();
                }
            }
            s.pos = s.pos + s.o.nose * (s.speed * DT);
            if s.cloak {
                // shimmer when firing or close
                s.flash = 0.0;
            }
        }
        self.rng = rng;
        for (tid, dmg, aid) in ship_fire {
            if let Some(k) = self.ships.iter().position(|x| x.id == tid) {
                let fight_back = self.rng.chance(0.5);
                let t = &mut self.ships[k];
                t.hp -= dmg;
                t.flash = 0.6;
                if matches!(t.role, Role::Pirate | Role::Alien) && t.target.is_none() && fight_back {
                    t.target = Some(aid);
                }
                if t.hp <= 0.0 {
                    self.kill_ship(k, false, synth);
                }
            }
        }
        // pirates in the zone, or shooting at someone in it, bring the police out
        let pirates_in_zone = self.ships.iter().filter(|s| s.role == Role::Station).any(|st| {
            self.ships.iter().any(|s| s.hostile && s.role != Role::Police && !matches!(s.role, Role::Missile { .. }) && (s.pos - st.pos).len() < SAFE_ZONE)
        });
        if (pirates_in_zone && self.in_safe_zone()) || (!enemy_fire.is_empty() && self.in_safe_zone()) {
            self.scramble_police(false, synth);
        }
        for (dmg, from) in enemy_fire {
            Self::sfx(synth, 1, &[(500.0, 0.35, 3), (300.0, 0.3, 3)]);
            self.damage_player(dmg, from, synth);
            if self.mode != Mode::Flight && !matches!(self.mode, Mode::Countdown(_)) {
                return;
            }
        }
        for p in new_missiles {
            let o = Orient::facing(-p, v3(0.0, 1.0, 0.0));
            let id = self.spawn(Kind::Missile, Role::Missile { target: None, player: false }, p, o);
            if let Some(s) = self.ships.iter_mut().find(|s| s.id == id) {
                s.hostile = true;
            }
            self.say("INCOMING MISSILE", 0xFF4040);
            Self::sfx(synth, 4, &[(1400.0, 0.5, 5), (1000.0, 0.5, 5), (1400.0, 0.5, 5)]);
        }
        // missile hits
        let mut i = 0;
        while i < self.ships.len() {
            let s = self.ships[i].clone();
            if let Role::Missile { target, player } = s.role {
                if s.hp < 0.0 || s.pos.len() > 30000.0 {
                    self.ships.remove(i);
                    continue;
                }
                if !player && s.pos.len() < 90.0 {
                    self.ships.remove(i);
                    self.explode(v3(0.0, 0.0, 60.0), 0xFFFFFF, 40, synth);
                    self.damage_player(0.75, s.pos, synth);
                    if !matches!(self.mode, Mode::Flight | Mode::Countdown(_)) {
                        return;
                    }
                    continue;
                }
                if player {
                    if let Some(ti) = self.ships.iter().position(|x| Some(x.id) == target) {
                        if (self.ships[ti].pos - s.pos).len() < 80.0 + self.models[&self.ships[ti].kind].radius * 0.5 {
                            let tgt_role = self.ships[ti].role;
                            self.ships[ti].hp -= 260.0;
                            let mi = self.ships.iter().position(|x| x.id == s.id).unwrap();
                            self.ships.remove(mi);
                            let ti = self.ships.iter().position(|x| Some(x.id) == target).unwrap();
                            if self.ships[ti].hp <= 0.0 && tgt_role != Role::Station {
                                self.kill_ship(ti, true, synth);
                            } else {
                                self.explode(self.ships[ti].pos, 0xFFFFFF, 20, synth);
                            }
                            continue;
                        }
                    }
                }
            }
            i += 1;
        }
        // ---------------- player lasers
        self.laser_cool -= DT;
        self.firing = (self.firing - DT).max(0.0);
        let laser = match self.view { 0 => self.cmdr.laser_front, 1 => self.cmdr.laser_rear, _ => if self.cmdr.laser_side { 1 } else { 0 } };
        let firing = self.act_down(Act::Fire) || (mouse_fly && self.mouse.left);
        if firing && laser > 0 && self.laser_heat < 1.0 && self.laser_cool <= 0.0 {
            let (rate, dmg, heat) = match laser { 1 => (0.16, 20.0, 0.035), 2 => (0.08, 13.0, 0.025), _ => (0.06, 20.0, 0.02) };
            self.laser_cool = rate;
            self.laser_heat += heat;
            self.energy -= 0.004;
            self.firing = 0.08;
            Self::sfx(synth, 0, &[(1500.0 + laser as f32 * 200.0, 0.35, 2), (700.0, 0.3, 2)]);
            let view = self.view;
            let mut best: Option<(usize, f32)> = None;
            for (k, s) in self.ships.iter().enumerate() {
                let vp = to_view(s.pos, view);
                let z = vp.z;
                if z <= 0.0 || z > 7000.0 {
                    continue;
                }
                let perp = (vp.x * vp.x + vp.y * vp.y).sqrt();
                // a little aim assist: the hit cone widens slightly with range (about half a degree)
                let r = self.models[&s.kind].radius * 0.85 * if s.cloak { 0.7 } else { 1.0 } + z * 0.016;
                if perp < r && best.map_or(true, |b| z < b.1) {
                    best = Some((k, z));
                }
            }
            if let Some((k, _)) = best {
                let zone = self.in_safe_zone();
                let mut broke_peace = false;
                let s = &mut self.ships[k];
                if s.role != Role::Station {
                    s.hp -= dmg;
                    s.flash = 0.6;
                    if matches!(s.role, Role::Trader | Role::Police | Role::Hunter) && !s.hostile {
                        s.hostile = true;
                        s.target = None;
                        self.cmdr.legal += 4;
                        broke_peace = zone;
                    }
                    let dead = s.hp <= 0.0;
                    if dead {
                        self.kill_ship(k, true, synth);
                    }
                } else {
                    self.cmdr.legal += 2;
                    broke_peace = zone;
                }
                if broke_peace {
                    // attacking the innocent inside the zone makes you a fugitive here
                    self.cmdr.legal = self.cmdr.legal.max(40) + 10;
                    self.scramble_police(true, synth);
                }
            }
        }
        self.laser_heat = (self.laser_heat - DT * 0.25).max(0.0);
        // ---------------- collisions, scooping, docking
        let mut k = 0;
        while k < self.ships.len() {
            let s = self.ships[k].clone();
            let r = self.models[&s.kind].radius;
            let d = s.pos.len();
            if s.role == Role::Station {
                let slot = s.pos + s.o.nose * 270.0;
                let facing = s.o.nose.z < -0.85; // dock face looking at us
                let in_slot = slot.len() < 160.0 && facing;
                if in_slot {
                    if self.speed > 220.0 {
                        self.say("Approach too fast!", 0xFF6040);
                    } else if self.galaxy[self.cmdr.system].quarantine && !self.cmdr.inoculated {
                        self.say("QUARANTINE: docking refused", 0xFF4040);
                        self.translate_world(-300.0);
                    } else {
                        self.mode = Mode::Docking(0.0);
                        self.music(synth);
                        return;
                    }
                } else if d < r * 0.9 {
                    self.damage_player(0.6, s.pos, synth);
                    self.speed = 0.0;
                    let push = s.pos.norm() * -(r * 0.9 - d + 20.0);
                    self.translate_world(push.z);
                    if !matches!(self.mode, Mode::Flight | Mode::Countdown(_)) {
                        return;
                    }
                }
            } else if d < r + 30.0 && s.role == Role::Police && !s.hostile {
                // friendly police slide past instead of colliding
                self.ships[k].pos = s.pos.norm() * (r + 60.0);
            } else if d < r + 30.0 && !matches!(s.role, Role::Missile { .. }) {
                if let Role::Cargo(c) = s.role {
                    if self.cmdr.scoop && s.pos.z > 0.0 && self.cmdr.cargo_used() < self.cmdr.cargo_cap {
                        self.cmdr.cargo[c] += 1;
                        self.say(format!("Scooped: {}", COMMODITIES[c].name), 0x80FF80);
                        self.ships.remove(k);
                        Self::sfx(synth, 4, &[(700.0, 0.4, 3), (1050.0, 0.4, 4)]);
                        continue;
                    }
                }
                let hp = s.hp;
                self.damage_player((hp / 200.0).clamp(0.1, 1.0), s.pos, synth);
                if !matches!(self.mode, Mode::Flight | Mode::Countdown(_)) {
                    return;
                }
                self.kill_ship(k, false, synth);
                continue;
            }
            if d > 32000.0 && !matches!(s.role, Role::Station | Role::Mission(_)) {
                self.ships.remove(k);
                continue;
            }
            k += 1;
        }
        // ---------------- environment
        let pd = self.planet.len();
        if pd < self.planet_r {
            self.die(synth);
            return;
        }
        let sd = self.sun.len();
        let heat_zone = self.sun_r * 2.6;
        if sd < heat_zone {
            self.cabin += DT * (1.0 - sd / heat_zone) * 0.6;
            if self.cmdr.scoop && self.speed > 100.0 && self.cmdr.fuel < 7.0 {
                self.cmdr.fuel = (self.cmdr.fuel + DT * 0.1).min(7.0);
            }
        } else {
            self.cabin = (self.cabin - DT * 0.05).max(0.0);
        }
        if sd < self.sun_r * 1.05 || self.cabin >= 1.0 {
            self.die(synth);
            return;
        }
        // safe zone
        self.zone_alert = (self.zone_alert - DT).max(0.0);
        let zone = self.in_safe_zone();
        if zone != self.was_in_zone {
            self.was_in_zone = zone;
            if zone {
                self.say("Entering the station's safe zone", 0x60E0FF);
            } else {
                self.say("Leaving the safe zone", 0xA0A0A0);
            }
        }
        // recharge
        let rech = if self.cmdr.energy_unit { 0.06 } else { 0.035 };
        if self.energy > 0.3 {
            self.shield_f = (self.shield_f + DT * rech * 3.0).min(1.0);
            self.shield_r = (self.shield_r + DT * rech * 3.0).min(1.0);
        }
        self.energy = (self.energy + DT * rech).min(1.0);
        self.hit_flash = (self.hit_flash - DT).max(0.0);
        self.ecm_t = (self.ecm_t - DT).max(0.0);
        self.update_particles();
        // dust
        let speed = self.speed;
        for i in 0..self.dust.len() {
            let d = self.dust[i];
            if d.len() > 1600.0 || d.z < -400.0 {
                let mut v = self.rng.unit() * self.rng.range(300.0, 1500.0);
                if speed > 50.0 {
                    v.z = v.z.abs() + 300.0;
                }
                self.dust[i] = v;
            }
        }
        // encounters
        self.spawn_t -= DT;
        if self.spawn_t <= 0.0 {
            self.spawn_t = self.rng.range(9.0, 22.0);
            if self.ships.len() < 12 {
                self.random_encounter();
            }
        }
        // engine hum
        self.engine_t -= DT;
        if self.engine_t <= 0.0 {
            self.engine_t = 0.2;
            if synth.queue_len(7) < 2 {
                let f = 45.0 + self.speed * 0.12;
                synth.queue(7, Note { freq: f, volume: 0.12 + self.speed / 420.0 * 0.25, dur_cs: 22 });
            }
        }
        // warnings
        if (self.planet.len() - self.planet_r) < self.planet_r * 0.15 && (self.time * 2.0) as i32 % 2 == 0 && self.rng.chance(0.05) {
            self.say("ALTITUDE WARNING", 0xFF4040);
        }
    }

    fn update_particles(&mut self) {
        for p in self.particles.iter_mut() {
            p.pos = p.pos + p.vel * DT;
            p.life -= DT;
        }
        self.particles.retain(|p| p.life > 0.0);
    }

    pub fn rank(&self) -> &'static str {
        galaxy::rank(self.cmdr.points)
    }

    pub fn condition(&self) -> (&'static str, u32) {
        if self.mode == Mode::Docked {
            ("Docked", 0x60C0FF)
        } else if self.hostiles_near(9000.0) {
            ("RED", 0xFF4040)
        } else if self.in_safe_zone() {
            ("Safe zone", 0x60E0FF)
        } else if self.energy < 0.5 {
            ("Yellow", 0xFFD040)
        } else {
            ("Green", 0x40FF60)
        }
    }

    /// Test hooks used by the headless runner.
    pub fn debug(&mut self, what: &str) {
        match what {
            "pirates" => {
                for i in 0..3 {
                    let p = v3((i as f32 - 1.0) * 260.0, 60.0 * i as f32, 1500.0 + i as f32 * 300.0);
                    let o = Orient::facing(v3(0.3, 0.1, -1.0), v3(0.0, 1.0, 0.0));
                    let k = [Kind::Hornet, Kind::Barracuda, Kind::Wasp][i];
                    self.spawn(k, Role::Pirate, p, o);
                }
            }
            "fleet" => {
                let kinds = [Kind::Kestrel, Kind::Lancer, Kind::Drifter, Kind::Seraph, Kind::Bulldog, Kind::Vorn, Kind::Asteroid, Kind::Canister];
                for (i, k) in kinds.iter().enumerate() {
                    let x = (i % 4) as f32 * 260.0 - 390.0;
                    let y = if i < 4 { 110.0 } else { -110.0 };
                    let mut o = Orient::facing(v3(0.6, 0.3, -0.8), v3(0.0, 1.0, 0.0));
                    o.turn(0.0, 0.4, 0.0);
                    self.spawn(*k, Role::Rock, v3(x, y, 1100.0), o);
                }
            }
            "station" => {
                if let Some(s) = self.ships.iter_mut().find(|s| s.role == Role::Station) {
                    s.pos = v3(150.0, 80.0, 1600.0);
                    s.o = Orient::facing(v3(-0.2, -0.1, -1.0), v3(0.0, 1.0, 0.0));
                }
            }
            "planet" => {
                self.planet = v3(-self.planet_r * 0.6, -self.planet_r * 0.2, self.planet_r * 2.4);
                self.sun = self.planet + v3(self.planet_r * 30.0, self.planet_r * 15.0, -self.planet_r * 10.0);
            }
            "rich" => {
                self.cmdr.credits = 50000.0;
                self.cmdr.points = 5000;
                self.cmdr.docking = true;
                self.cmdr.galactic = true;
            }
            "dock" => self.arrive_docked(),
            "target" => {
                let o = Orient::facing(v3(0.0, 0.0, -1.0), v3(0.0, 1.0, 0.0));
                self.spawn(Kind::Asteroid, Role::Rock, v3(0.0, 0.0, 900.0), o);
                self.speed = 0.0;
            }
            "killmission" => {
                if let Some(i) = self.ships.iter().position(|s| matches!(s.role, Role::Mission(2) | Role::Mission(3))) {
                    let mut synth = crate::sound::Synth::default();
                    self.kill_ship(i, true, &mut synth);
                }
            }
            "enter" => {
                self.mode = Mode::Flight;
                self.enter_system(false);
            }
            "lock" => {
                self.lock = self.ships.iter().filter(|s| s.role != Role::Station).min_by(|a, b| a.pos.len().partial_cmp(&b.pos.len()).unwrap()).map(|s| s.id);
            }
            "showroom" => {
                // one of every hull, with random paint, lined up ahead (for screenshots)
                self.ships.retain(|s| s.role == Role::Station);
                let ks = [Kind::Hornet, Kind::Wasp, Kind::Mantis, Kind::Pike, Kind::Barracuda, Kind::Kestrel, Kind::Drifter, Kind::Gannet, Kind::Tern];
                for (i, k) in ks.iter().enumerate() {
                    let role = if i < 6 { Role::Pirate } else { Role::Trader };
                    let p = v3((i as f32 % 3.0 - 1.0) * 260.0, (1.0 - (i / 3) as f32) * 170.0, 900.0);
                    let o = Orient::facing(v3(0.6, -0.3, -0.7).norm(), v3(0.0, 1.0, 0.0));
                    let id = self.spawn(*k, role, p, o);
                    if let Some(s) = self.ships.iter_mut().find(|s| s.id == id) { s.hostile = false; s.speed = 0.0; s.spin = (0.0, 0.0); }
                }
                self.speed = 0.0;
                self.planet = v3(0.0, 0.0, 1e9);
            }
            c if c.starts_with("sys ") => {
                if let Ok(n) = c[4..].trim().parse::<usize>() {
                    self.cmdr.system = n % galaxy::SYSTEMS;
                    self.mode = Mode::Flight;
                    self.enter_system(false);
                }
            }
            _ => {}
        }
    }

    pub fn screen(&self) -> crate::video::Screen {
        let mut s = crate::video::Screen::new(render::W, render::H, render::W as f32 / render::H as f32);
        s.px.copy_from_slice(&self.canvas.px);
        s
    }
}

#[cfg(test)]
mod balance {
    use super::*;
    use crate::sound::Synth;
    const NONE: [[bool; 10]; 8] = [[false; 10]; 8];

    fn flying() -> (Game, Synth) {
        let dir = std::env::temp_dir().join("sw_balance");
        let mut g = Game::new(&crate::MOS_ROM[0..0x300], dir);
        let mut s = Synth::default();
        let space = { let mut k = NONE; k[(key::SPACE >> 4) as usize][(key::SPACE & 15) as usize] = true; k };
        let f0 = { let mut k = NONE; k[(key::F0 >> 4) as usize][(key::F0 & 15) as usize] = true; k };
        g.tick(&NONE, &Mouse::default(), &mut s);
        g.tick(&space, &Mouse::default(), &mut s);
        g.tick(&NONE, &Mouse::default(), &mut s);
        g.tick(&f0, &Mouse::default(), &mut s);
        for _ in 0..120 { g.tick(&NONE, &Mouse::default(), &mut s); }
        g.ships.clear();
        g.planet = v3(0.0, 0.0, 5e6);
        g.sun = v3(0.0, 5e6, 5e6);
        g.speed = 150.0;
        (g, s)
    }

    /// Seconds the player survives sitting still against `n` pirates of `kind` (capped at 60).
    fn survive(kind: Kind, n: usize, seed: u64) -> f32 {
        let (mut g, mut s) = flying();
        g.rng = Rng::new(seed);
        for i in 0..n {
            let a = i as f32 * 2.1;
            g.spawn(kind, Role::Pirate, v3(a.cos() * 1500.0, a.sin() * 600.0, 2500.0), Orient::default());
        }
        let mut t = 0.0;
        while t < 60.0 && g.mode == Mode::Flight {
            g.tick(&NONE, &Mouse::default(), &mut s);
            t += DT;
        }
        t
    }

    /// Seconds a player who keeps one pirate in the sights and fires takes to kill it (capped at 60).
    fn kill_time(kind: Kind, seed: u64) -> f32 {
        let (mut g, mut s) = flying();
        g.rng = Rng::new(seed);
        g.spawn(kind, Role::Pirate, v3(300.0, 200.0, 2000.0), Orient::default());
        let fire = { let mut k = NONE; let b = g.keymap.get(keymap::Act::Fire).key; k[(b >> 4) as usize][(b & 15) as usize] = true; k };
        let mut t = 0.0;
        while t < 60.0 && g.ships.iter().any(|s| s.role == Role::Pirate) && g.mode == Mode::Flight {
            // an idealised pilot: swing the view straight at the target (no turn-rate limit)
            if let Some(p) = g.ships.iter().find(|s| s.role == Role::Pirate).map(|s| s.pos) {
                let d = p.norm();
                let c = d.z.clamp(-1.0, 1.0);
                let ax = v3(0.0, 0.0, 1.0).cross(d);
                if ax.len() > 1e-4 {
                    let step = c.acos().min(1.2 * DT);
                    let ax = ax.norm();
                    g.rotate_world(|v| v.rot_axis(ax, -step));
                }
            }
            g.tick(&fire, &Mouse::default(), &mut s);
            t += DT;
        }
        t
    }

    fn with_station(g: &mut Game) {
        let o = Orient::facing(v3(0.0, 0.0, -1.0), v3(0.0, 1.0, 0.0));
        g.spawn(Kind::Station, Role::Station, v3(0.0, 0.0, 3000.0), o);
    }

    #[test]
    fn police_defend_the_safe_zone() {
        let (mut g, mut s) = flying();
        with_station(&mut g);
        g.speed = 0.0;
        for i in 0..2 {
            let id = g.spawn(Kind::Barracuda, Role::Pirate, v3(-900.0 + i as f32 * 1800.0, 300.0, -2500.0), Orient::default());
            assert!(g.ships.iter().any(|s| s.id == id && s.hostile));
        }
        let mut t = 0.0;
        let mut scrambled = false;
        while t < 60.0 && g.mode == Mode::Flight {
            g.tick(&NONE, &Mouse::default(), &mut s);
            t += DT;
            scrambled |= g.ships.iter().any(|s| s.role == Role::Police);
            if scrambled && !g.ships.iter().any(|s| s.role == Role::Pirate) {
                break;
            }
        }
        assert!(scrambled, "police never launched");
        assert_eq!(g.mode, Mode::Flight, "player died in the safe zone");
        assert!(!g.ships.iter().any(|s| s.role == Role::Pirate), "police didn't deal with the pirates in 60 s");
        assert!(g.ships.iter().filter(|s| s.role == Role::Police).all(|s| !s.hostile), "police turned on an innocent player");
        assert!(g.cmdr.legal < 40);
        eprintln!("pirates cleared in {t:.1} s");
    }

    #[test]
    fn attacking_in_the_zone_brings_police_down_on_you() {
        let (mut g, mut s) = flying();
        with_station(&mut g);
        g.speed = 0.0;
        g.spawn(Kind::Drifter, Role::Trader, v3(0.0, 0.0, 1200.0), Orient::default());
        let fire = { let mut k = NONE; let b = g.keymap.get(keymap::Act::Fire).key; k[(b >> 4) as usize][(b & 15) as usize] = true; k };
        for _ in 0..10 { g.tick(&fire, &Mouse::default(), &mut s); }
        assert!(g.cmdr.legal >= 40, "legal status {}", g.cmdr.legal);
        assert!(g.ships.iter().any(|s| s.role == Role::Police && s.hostile), "police should come for the player");
    }

    #[test]
    fn police_respond_after_a_real_launch() {
        let dir = std::env::temp_dir().join("sw_probe");
        let mut g = Game::new(&crate::MOS_ROM[0..0x300], dir);
        let mut s = Synth::default();
        let space = { let mut k = NONE; k[(key::SPACE >> 4) as usize][(key::SPACE & 15) as usize] = true; k };
        let f0 = { let mut k = NONE; k[(key::F0 >> 4) as usize][(key::F0 & 15) as usize] = true; k };
        g.tick(&NONE, &Mouse::default(), &mut s);
        g.tick(&space, &Mouse::default(), &mut s);
        g.tick(&NONE, &Mouse::default(), &mut s);
        g.tick(&f0, &Mouse::default(), &mut s);
        for _ in 0..150 { g.tick(&NONE, &Mouse::default(), &mut s); }
        assert!(g.in_safe_zone());
        let a = g.spawn(Kind::Barracuda, Role::Pirate, v3(800.0, 300.0, 3000.0), Orient::default());
        let b = g.spawn(Kind::Vorn, Role::Pirate, v3(-800.0, -300.0, 3500.0), Orient::default());
        g.tick(&NONE, &Mouse::default(), &mut s);
        assert_eq!(g.ships.iter().filter(|s| s.role == Role::Police).count(), 3, "a wing of three launches");
        for _ in 0..1000 {
            g.tick(&NONE, &Mouse::default(), &mut s);
            if !g.ships.iter().any(|s| s.id == a || s.id == b) { break; }
        }
        assert_eq!(g.mode, Mode::Flight, "player died");
        assert!(!g.ships.iter().any(|s| s.id == a || s.id == b), "police didn't clear the pirates within 20 s");
        assert!(g.ships.iter().filter(|s| s.role == Role::Police).count() >= 2, "police shouldn't be dying to collisions");
    }

    fn planet_brightness(g: &mut Game) -> f32 {
        ui::draw(g);
        let p = to_view(g.planet, g.view);
        let (x, y) = render::project(p).expect("planet in view");
        let (x, y) = (x as i32, y as i32);
        let mut sum = 0.0;
        let mut n = 0.0;
        for dy in -8..=8 {
            for dx in -8..=8 {
                let (xx, yy) = (x + dx, y + dy);
                if xx >= 0 && yy >= 0 && (xx as usize) < render::W && (yy as usize) < render::VIEW_H {
                    let c = g.canvas.px[yy as usize * render::W + xx as usize];
                    sum += (((c >> 16) & 255) + ((c >> 8) & 255) + (c & 255)) as f32 / 3.0;
                    n += 1.0;
                }
            }
        }
        sum / n
    }

    #[test]
    fn planets_are_lit_after_a_real_jump_and_a_launch() {
        for sys in [7usize, 119, 127, 40, 200, 3] {
            let (mut g, mut s) = flying();
            g.cmdr.target = sys;
            g.cmdr.fuel = 7.0;
            g.do_hyperspace(&mut s);
            for _ in 0..200 { g.tick(&NONE, &Mouse::default(), &mut s); if g.mode == Mode::Flight { break; } }
            assert_eq!(g.mode, Mode::Flight);
            g.ships.retain(|s| s.role != Role::Station);
            let b = planet_brightness(&mut g);
            assert!(b > 40.0, "system {sys}: planet centre brightness {b} after jumping in");
        }
        // after launching, look back at the planet
        let (mut g, mut s) = flying();
        g.mode = Mode::Flight;
        g.enter_system(true);
        g.ships.clear();
        g.view = 1;
        let b = planet_brightness(&mut g);
        assert!(b > 40.0, "planet behind after launch: brightness {b}");
    }

    #[test]
    fn ctrl_x_while_paused_forces_witchspace() {
        let (mut g, mut s) = flying();
        let mut keys = NONE;
        let p = g.keymap.get(keymap::Act::Pause).key;
        keys[(p >> 4) as usize][(p & 15) as usize] = true;
        g.tick(&keys, &Mouse::default(), &mut s);
        g.tick(&NONE, &Mouse::default(), &mut s);
        assert!(g.paused);
        let mut cx = NONE;
        cx[0][1] = true;
        cx[(key::X >> 4) as usize][(key::X & 15) as usize] = true;
        g.tick(&cx, &Mouse::default(), &mut s);
        g.tick(&NONE, &Mouse::default(), &mut s);
        assert!(g.force_witch);
        g.cmdr.fuel = 7.0;
        g.cmdr.target = 119;
        g.do_hyperspace(&mut s);
        assert!(g.in_witchspace);
        assert!(!g.force_witch, "only the next jump");
    }

    fn save_ppm(g: &Game, path: &str) {
        let mut out = format!("P6 {} {} 255\n", render::W, render::VIEW_H).into_bytes();
        for c in &g.canvas.px[..render::W * render::VIEW_H] {
            out.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, *c as u8]);
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    #[ignore]
    fn screenshots() {
        let (mut g, mut s) = flying();
        g.debug("sys 40");
        g.debug("showroom");
        for _ in 0..3 { g.tick(&NONE, &Mouse::default(), &mut s); }
        eprintln!("ships {:?}", g.ships.iter().map(|s| (s.kind, s.pos)).collect::<Vec<_>>());
        ui::draw(&mut g);
        save_ppm(&g, "/tmp/pl/t_showroom.ppm");
        let (mut g, mut s) = flying();
        g.spawn(Kind::Mantis, Role::Pirate, v3(2500.0, 900.0, -1500.0), Orient::default());
        g.debug("lock");
        ui::draw(&mut g);
        save_ppm(&g, "/tmp/pl/t_arrow_behind.ppm");
        g.ships[0].pos = v3(5000.0, 300.0, 3000.0);
        ui::draw(&mut g);
        save_ppm(&g, "/tmp/pl/t_arrow_right.ppm");
        g.ships[0].pos = v3(100.0, 50.0, 1500.0);
        ui::draw(&mut g);
        save_ppm(&g, "/tmp/pl/t_bracket.ppm");
    }

    #[test]
    fn report() {
        for (k, n) in [(Kind::Hornet, 1), (Kind::Bulldog, 2), (Kind::Vorn, 3), (Kind::Hornet, 4), (Kind::Barracuda, 3)] {
            let sv: Vec<f32> = (1..=4).map(|sd| survive(k, n, sd)).collect();
            let kt: Vec<f32> = (1..=4).map(|sd| kill_time(k, sd)).collect();
            eprintln!("{:?} x{n}: survive {:?}  kill one {:?}", k, sv, kt);
        }
    }
}
