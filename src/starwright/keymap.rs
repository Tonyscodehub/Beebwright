//! Remappable controls for Starwright. Defaults follow the original BBC Micro Elite layout.

use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bind {
    pub key: u8,
    pub ctrl: bool,
}

const fn b(key: u8) -> Bind {
    Bind { key, ctrl: false }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Climb, Dive, RollLeft, RollRight, YawLeft, YawRight, Faster, Slower, Fire,
    Target, Missile, Unarm, Ecm, Jump, Hyperspace, Galactic, Docking, Pause,
    Front, Rear, Left, Right,
    Launch, Buy, Sell, Equip,
    LongChart, ShortChart, Data, Prices, Status, Inventory, Disk,
    Distance, Home,
}

/// (action, label, default binding)
pub const ACTIONS: [(Act, &str, Bind); 35] = [
    (Act::Climb, "Climb (pull up)", b(0x42)),            // X
    (Act::Dive, "Dive (nose down)", b(0x51)),            // S
    (Act::RollLeft, "Roll anticlockwise", b(0x66)),      // < ,
    (Act::RollRight, "Roll clockwise", b(0x67)),         // > .
    (Act::YawLeft, "Yaw left (thrusters)", b(0x38)),     // [
    (Act::YawRight, "Yaw right (thrusters)", b(0x58)),   // ]
    (Act::Faster, "Increase speed", b(0x62)),            // SPACE
    (Act::Slower, "Decrease speed", b(0x68)),            // ? /
    (Act::Fire, "Fire laser", b(0x41)),                  // A
    (Act::Target, "Target missile", b(0x23)),            // T
    (Act::Missile, "Fire missile", b(0x65)),             // M
    (Act::Unarm, "Unarm missile", b(0x35)),              // U
    (Act::Ecm, "ECM", b(0x22)),                          // E
    (Act::Jump, "Jump drive", b(0x45)),                  // J
    (Act::Hyperspace, "Hyperspace", b(0x54)),            // H
    (Act::Galactic, "Galactic hyperspace", Bind { key: 0x54, ctrl: true }), // CTRL-H
    (Act::Docking, "Docking autopilot", b(0x52)),        // C
    (Act::Pause, "Pause / resume", b(0x69)),             // COPY
    (Act::Front, "Front view", b(0x20)),                 // f0
    (Act::Rear, "Rear view", b(0x71)),                   // f1
    (Act::Left, "Left view", b(0x72)),                   // f2
    (Act::Right, "Right view", b(0x73)),                 // f3
    (Act::Launch, "Launch (docked)", b(0x20)),           // f0
    (Act::Buy, "Buy cargo (docked)", b(0x71)),           // f1
    (Act::Sell, "Sell cargo (docked)", b(0x72)),         // f2
    (Act::Equip, "Equip ship (docked)", b(0x73)),        // f3
    (Act::LongChart, "Long-range chart", b(0x14)),       // f4
    (Act::ShortChart, "Short-range chart", b(0x74)),     // f5
    (Act::Data, "Data on system", b(0x75)),              // f6
    (Act::Prices, "Market prices", b(0x16)),             // f7
    (Act::Status, "Status", b(0x76)),                    // f8
    (Act::Inventory, "Inventory & missions", b(0x77)),   // f9
    (Act::Disk, "Disk / controls (docked)", b(0x47)),    // @
    (Act::Distance, "Chart: distance", b(0x32)),         // D
    (Act::Home, "Chart: reset crosshairs", b(0x36)),     // O
];

#[derive(Clone)]
pub struct KeyMap {
    pub binds: Vec<Bind>,
    pub mouse_flight: bool,
    pub invert_mouse: bool,
    pub sensitivity: f32,
}

impl Default for KeyMap {
    fn default() -> Self {
        KeyMap { binds: ACTIONS.iter().map(|a| a.2).collect(), mouse_flight: true, invert_mouse: false, sensitivity: 1.0 }
    }
}

impl KeyMap {
    pub fn get(&self, a: Act) -> Bind {
        let i = ACTIONS.iter().position(|x| x.0 == a).unwrap();
        self.binds[i]
    }
    pub fn load(dir: &Path) -> Self {
        let mut k = KeyMap::default();
        let Ok(s) = std::fs::read_to_string(dir.join("STARWRIGHT.KEYS")) else { return k };
        for line in s.lines() {
            let Some((name, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match name.trim() {
                "mouse_flight" => k.mouse_flight = v == "1",
                "invert_mouse" => k.invert_mouse = v == "1",
                "sensitivity" => k.sensitivity = v.parse().unwrap_or(1.0f32).clamp(0.2, 4.0),
                n => {
                    if let Some(i) = ACTIONS.iter().position(|a| format!("{:?}", a.0) == n) {
                        let (code, ctrl) = match v.strip_prefix("CTRL+") { Some(r) => (r, true), None => (v, false) };
                        if let Ok(c) = u8::from_str_radix(code, 16) {
                            k.binds[i] = Bind { key: c, ctrl };
                        }
                    }
                }
            }
        }
        k
    }
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let mut s = String::from("; Starwright controls (BBC internal key numbers in hex)\n");
        for (i, a) in ACTIONS.iter().enumerate() {
            let bd = self.binds[i];
            s.push_str(&format!("{:?}={}{:02X}   ; {} = {}\n", a.0, if bd.ctrl { "CTRL+" } else { "" }, bd.key, a.1, bind_name(bd)));
        }
        s.push_str(&format!("mouse_flight={}\ninvert_mouse={}\nsensitivity={}\n", self.mouse_flight as u8, self.invert_mouse as u8, self.sensitivity));
        let _ = std::fs::create_dir_all(dir);
        std::fs::write(dir.join("STARWRIGHT.KEYS"), s).map_err(|e| e.to_string())
    }
}

/// Name of a BBC key (internal key number)
pub fn key_name(k: u8) -> String {
    let n = match k {
        0x00 => "SHIFT", 0x01 => "CTRL", 0x10 => "Q", 0x11 => "3", 0x12 => "4", 0x13 => "5", 0x14 => "f4", 0x15 => "8",
        0x16 => "f7", 0x17 => "-", 0x18 => "^", 0x19 => "LEFT", 0x20 => "f0", 0x21 => "W", 0x22 => "E", 0x23 => "T",
        0x24 => "7", 0x25 => "I", 0x26 => "9", 0x27 => "0", 0x28 => "_", 0x29 => "DOWN", 0x30 => "1", 0x31 => "2",
        0x32 => "D", 0x33 => "R", 0x34 => "6", 0x35 => "U", 0x36 => "O", 0x37 => "P", 0x38 => "[", 0x39 => "UP",
        0x40 => "CAPS LOCK", 0x41 => "A", 0x42 => "X", 0x43 => "F", 0x44 => "Y", 0x45 => "J", 0x46 => "K", 0x47 => "@",
        0x48 => ":", 0x49 => "RETURN", 0x50 => "SHIFT LOCK", 0x51 => "S", 0x52 => "C", 0x53 => "G", 0x54 => "H",
        0x55 => "N", 0x56 => "L", 0x57 => ";", 0x58 => "]", 0x59 => "DELETE", 0x60 => "TAB", 0x61 => "Z", 0x62 => "SPACE",
        0x63 => "V", 0x64 => "B", 0x65 => "M", 0x66 => "<", 0x67 => ">", 0x68 => "?", 0x69 => "COPY", 0x70 => "ESCAPE",
        0x71 => "f1", 0x72 => "f2", 0x73 => "f3", 0x74 => "f5", 0x75 => "f6", 0x76 => "f8", 0x77 => "f9", 0x78 => "\\",
        0x79 => "RIGHT",
        _ => return format!("&{:02X}", k),
    };
    n.to_string()
}

pub fn bind_name(b: Bind) -> String {
    if b.ctrl { format!("CTRL-{}", key_name(b.key)) } else { key_name(b.key) }
}

/// Mouse state supplied by the frontend each frame.
#[derive(Clone, Copy, Default, Debug)]
pub struct Mouse {
    /// pointer position in screen pixels (1280x720 space), if over the window
    pub pos: Option<(f32, f32)>,
    /// raw relative motion this frame (for flight)
    pub dx: f32,
    pub dy: f32,
    pub left: bool,
    pub right: bool,
    pub middle: bool,
    pub wheel: f32,
    /// true while the frontend has captured the pointer for flight
    pub captured: bool,
}
