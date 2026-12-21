#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("The Beebwright frontend is Windows-only; use the headless binary for tests.");
}

#[cfg(windows)]
fn main() {
    app::run();
}

#[cfg(windows)]
mod app {
    use beebwright::machine::Machine;
    use beebwright::sound::SoundMode;
    use beebwright::video::{GfxMode, PaletteMode, Screen};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::collections::{HashMap, VecDeque};
    use std::num::NonZeroU32;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use winit::application::ApplicationHandler;
    use winit::event::{DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
    use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

    type Ring = Arc<Mutex<VecDeque<f32>>>;

    struct Audio {
        _stream: cpal::Stream,
        ring: Ring,
        rate: f64,
    }

    fn start_audio() -> Option<Audio> {
        let host = cpal::default_host();
        let dev = host.default_output_device()?;
        let cfg = dev.default_output_config().ok()?;
        let rate = cfg.sample_rate().0 as f64;
        let chans = cfg.channels() as usize;
        let ring: Ring = Arc::new(Mutex::new(VecDeque::with_capacity(48000)));
        let fmt = cfg.sample_format();
        let sc: cpal::StreamConfig = cfg.into();
        let err = |e| eprintln!("audio error: {e}");
        let r2 = ring.clone();
        let fill = move |out: &mut dyn FnMut(usize, f32), frames: usize| {
            let mut q = r2.lock().unwrap();
            for f in 0..frames {
                let l = q.pop_front().unwrap_or(0.0);
                let r = q.pop_front().unwrap_or(l);
                for c in 0..chans {
                    out(f * chans + c, if c % 2 == 0 { l } else { r });
                }
            }
        };
        let stream = match fmt {
            cpal::SampleFormat::F32 => dev
                .build_output_stream(&sc, move |d: &mut [f32], _| { let n = d.len() / chans; fill(&mut |i, v| d[i] = v, n) }, err, None)
                .ok()?,
            cpal::SampleFormat::I16 => dev
                .build_output_stream(&sc, move |d: &mut [i16], _| { let n = d.len() / chans; fill(&mut |i, v| d[i] = (v * 32767.0) as i16, n) }, err, None)
                .ok()?,
            cpal::SampleFormat::U16 => dev
                .build_output_stream(&sc, move |d: &mut [u16], _| { let n = d.len() / chans; fill(&mut |i, v| d[i] = ((v * 32767.0) as i32 + 32768) as u16, n) }, err, None)
                .ok()?,
            _ => return None,
        };
        stream.play().ok()?;
        Some(Audio { _stream: stream, ring, rate })
    }

    // ------------------------------------------------------------------ keyboard
    // BBC internal key codes (row << 4 | column)
    fn char_to_bbc(c: char) -> Option<(u8, Option<bool>)> {
        let u = c.to_ascii_uppercase();
        let letter = match u {
            'Q' => 0x10, 'W' => 0x21, 'E' => 0x22, 'R' => 0x33, 'T' => 0x23, 'Y' => 0x44, 'U' => 0x35, 'I' => 0x25,
            'O' => 0x36, 'P' => 0x37, 'A' => 0x41, 'S' => 0x51, 'D' => 0x32, 'F' => 0x43, 'G' => 0x53, 'H' => 0x54,
            'J' => 0x45, 'K' => 0x46, 'L' => 0x56, 'Z' => 0x61, 'X' => 0x42, 'C' => 0x52, 'V' => 0x63, 'B' => 0x64,
            'N' => 0x55, 'M' => 0x65, _ => 0xFF,
        };
        if letter != 0xFF {
            return Some((letter, None));
        }
        let (k, s) = match c {
            '0' => (0x27, false), '1' => (0x30, false), '2' => (0x31, false), '3' => (0x11, false), '4' => (0x12, false),
            '5' => (0x13, false), '6' => (0x34, false), '7' => (0x24, false), '8' => (0x15, false), '9' => (0x26, false),
            '!' => (0x30, true), '"' => (0x31, true), '#' => (0x11, true), '$' => (0x12, true), '%' => (0x13, true),
            '&' => (0x34, true), '\'' => (0x24, true), '(' => (0x15, true), ')' => (0x26, true),
            '-' => (0x17, false), '=' => (0x17, true), '^' => (0x18, false), '~' => (0x18, true),
            '\\' => (0x78, false), '|' => (0x78, true), '@' => (0x47, false), '[' => (0x38, false), '{' => (0x38, true),
            '_' => (0x28, false), '£' | '`' => (0x28, true), ';' => (0x57, false), '+' => (0x57, true),
            ':' => (0x48, false), '*' => (0x48, true), ']' => (0x58, false), '}' => (0x58, true),
            ',' => (0x66, false), '<' => (0x66, true), '.' => (0x67, false), '>' => (0x67, true),
            '/' => (0x68, false), '?' => (0x68, true), ' ' => (0x62, false),
            _ => return None,
        };
        Some((k, Some(s)))
    }

    fn named_to_bbc(k: &NamedKey) -> Option<u8> {
        Some(match k {
            NamedKey::Enter => 0x49,
            NamedKey::Backspace | NamedKey::Delete => 0x59,
            NamedKey::Escape => 0x70,
            NamedKey::Tab => 0x60,
            NamedKey::CapsLock => 0x40,
            NamedKey::ScrollLock => 0x50,
            NamedKey::Shift => 0x00,
            NamedKey::Control => 0x01,
            NamedKey::ArrowLeft => 0x19,
            NamedKey::ArrowRight => 0x79,
            NamedKey::ArrowUp => 0x39,
            NamedKey::ArrowDown => 0x29,
            NamedKey::End | NamedKey::Insert => 0x69,
            NamedKey::Space => 0x62,
            NamedKey::F1 => 0x71,
            NamedKey::F2 => 0x72,
            NamedKey::F3 => 0x73,
            NamedKey::F4 => 0x14,
            NamedKey::F5 => 0x74,
            NamedKey::F6 => 0x75,
            NamedKey::F7 => 0x16,
            NamedKey::F8 => 0x76,
            NamedKey::F9 => 0x77,
            NamedKey::F10 => 0x20,
            _ => return None,
        })
    }

    fn physical_letter(code: KeyCode) -> Option<char> {
        use KeyCode::*;
        Some(match code {
            KeyA => 'A', KeyB => 'B', KeyC => 'C', KeyD => 'D', KeyE => 'E', KeyF => 'F', KeyG => 'G', KeyH => 'H',
            KeyI => 'I', KeyJ => 'J', KeyK => 'K', KeyL => 'L', KeyM => 'M', KeyN => 'N', KeyO => 'O', KeyP => 'P',
            KeyQ => 'Q', KeyR => 'R', KeyS => 'S', KeyT => 'T', KeyU => 'U', KeyV => 'V', KeyW => 'W', KeyX => 'X',
            KeyY => 'Y', KeyZ => 'Z', Digit0 => '0', Digit1 => '1', Digit2 => '2', Digit3 => '3', Digit4 => '4',
            Digit5 => '5', Digit6 => '6', Digit7 => '7', Digit8 => '8', Digit9 => '9',
            _ => return None,
        })
    }

    // ------------------------------------------------------------------ settings
    struct Settings {
        path: PathBuf,
        map: HashMap<String, String>,
    }
    impl Settings {
        fn load() -> Self {
            let path = exe_dir().join("beebwright.ini");
            let mut map = HashMap::new();
            if let Ok(s) = std::fs::read_to_string(&path) {
                for line in s.lines() {
                    if let Some((k, v)) = line.split_once('=') {
                        map.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                    }
                }
            }
            Settings { path, map }
        }
        fn get(&self, k: &str) -> Option<&str> {
            self.map.get(k).map(|s| s.as_str())
        }
        fn save(&self) {
            let mut keys: Vec<_> = self.map.keys().collect();
            keys.sort();
            let mut s = String::from("; Beebwright settings\n");
            for k in keys {
                s.push_str(&format!("{}={}\n", k, self.map[k]));
            }
            let _ = std::fs::write(&self.path, s);
        }
    }

    fn exe_dir() -> PathBuf {
        std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
    }

    // ------------------------------------------------------------------ app
    struct App {
        window: Option<Rc<Window>>,
        surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
        m: Machine,
        audio: Option<Audio>,
        mods: ModifiersState,
        held: HashMap<PhysicalKey, (u8, Option<bool>)>,
        real_shift: bool,
        shift_break_frames: u32,
        next_frame: Instant,
        osd: Option<(String, Instant)>,
        settings: Settings,
        help: bool,
        last_screen: Option<Screen>,
        font: Vec<u8>,
        /// where the emulated screen was last drawn: (ox, oy, dw, dh, screen w, screen h)
        view_rect: (f64, f64, f64, f64, f64, f64),
        captured: bool,
        focused: bool,
    }

    impl App {
        fn new() -> Self {
            let audio = start_audio();
            let rate = audio.as_ref().map(|a| a.rate).unwrap_or(44100.0);
            let mut m = Machine::new(beebwright::MOS_ROM, beebwright::BASIC_ROM, rate);
            let settings = Settings::load();
            let gi = settings.get("graphics").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
            m.opts.gfx = [GfxMode::Original, GfxMode::Sharp, GfxMode::Smooth, GfxMode::Crt, GfxMode::Glow][gi.min(4)];
            let pi = settings.get("palette").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
            m.opts.palette = [PaletteMode::Classic, PaletteMode::Vivid, PaletteMode::Soft, PaletteMode::Custom][pi.min(3)];
            m.opts.sound = if settings.get("sound") == Some("1") { SoundMode::Enhanced } else { SoundMode::Original };
            if let Some(cp) = settings.get("custom_palette") {
                let cols: Vec<u32> = cp.split(',').filter_map(|c| u32::from_str_radix(c.trim().trim_start_matches('#'), 16).ok()).collect();
                if cols.len() == 8 {
                    m.opts.custom_palette.copy_from_slice(&cols);
                }
            }
            m.opts.page_1900 = settings.get("page_1900") != Some("0");
            m.opts.cpu = match settings.get("cpu") { Some("32") => 32, Some("64") => 64, _ => 0 };
            if let Some(d) = settings.get("disc_folder") {
                m.ext.host_dir = PathBuf::from(d);
            }
            let _ = std::fs::create_dir_all(&m.ext.host_dir);
            m.power_on();
            let mut app = App {
                window: None,
                surface: None,
                m,
                audio,
                mods: ModifiersState::empty(),
                held: HashMap::new(),
                real_shift: false,
                shift_break_frames: 0,
                next_frame: Instant::now(),
                osd: None,
                settings,
                help: false,
                last_screen: None,
                font: beebwright::MOS_ROM[0..0x300].to_vec(),
                view_rect: (0.0, 0.0, 1.0, 1.0, 1.0, 1.0),
                captured: false,
                focused: true,
            };
            if let Some(arg) = std::env::args().nth(1) {
                app.open_file(Path::new(&arg));
            }
            app
        }

        fn say(&mut self, s: impl Into<String>) {
            self.osd = Some((s.into(), Instant::now()));
        }

        fn save_settings(&mut self) {
            let g = match self.m.opts.gfx { GfxMode::Original => 0, GfxMode::Sharp => 1, GfxMode::Smooth => 2, GfxMode::Crt => 3, GfxMode::Glow => 4 };
            let p = match self.m.opts.palette { PaletteMode::Classic => 0, PaletteMode::Vivid => 1, PaletteMode::Soft => 2, PaletteMode::Custom => 3 };
            self.settings.map.insert("graphics".into(), g.to_string());
            self.settings.map.insert("palette".into(), p.to_string());
            self.settings.map.insert("cpu".into(), self.m.opts.cpu.to_string());
            self.settings.map.insert("sound".into(), (self.m.opts.sound == SoundMode::Enhanced).then_some("1").unwrap_or("0").into());
            let cp: Vec<String> = self.m.opts.custom_palette.iter().map(|c| format!("{:06X}", c)).collect();
            self.settings.map.entry("custom_palette".into()).or_insert(cp.join(","));
            self.settings.save();
        }

        fn open_file(&mut self, p: &Path) {
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            match ext.as_str() {
                "ssd" | "dsd" | "img" => match self.m.ext.mount(p) {
                    Ok(t) => {
                        self.say(format!("Disc: {}  (booting)", if t.is_empty() { p.file_name().unwrap().to_string_lossy().to_string() } else { t }));
                        self.shift_break();
                        self.settings.map.insert("last_disc".into(), p.display().to_string());
                        self.settings.save();
                    }
                    Err(e) => self.say(format!("Can't open disc: {e}")),
                },
                _ => {
                    if let Ok(s) = std::fs::read_to_string(p) {
                        self.m.paste(&s);
                        self.say("Typing file...");
                    }
                }
            }
        }

        fn shift_break(&mut self) {
            self.m.release_all_keys();
            self.held.clear();
            self.m.set_key(0x00, true);
            self.m.break_key();
            self.shift_break_frames = 40;
        }

        fn apply_shift(&mut self) {
            if self.shift_break_frames > 0 {
                return;
            }
            let over = self.held.values().filter_map(|v| v.1).last();
            let s = over.unwrap_or(self.real_shift);
            self.m.set_key(0x00, s);
        }

        fn key(&mut self, ev: &KeyEvent, el: &ActiveEventLoop) {
            let pressed = ev.state == ElementState::Pressed;
            // ---- host shortcuts (Alt+key, F11, F12)
            if pressed && self.mods.alt_key() {
                if let PhysicalKey::Code(code) = ev.physical_key {
                    let handled = match code {
                        KeyCode::KeyG => { self.m.opts.gfx = self.m.opts.gfx.next(); let n = self.m.opts.gfx.name(); self.say(format!("Graphics: {n}")); true }
                        KeyCode::KeyP => { self.m.opts.palette = self.m.opts.palette.next(); let n = self.m.opts.palette.name(); self.say(format!("Palette: {n}")); true }
                        KeyCode::KeyS => {
                            self.m.opts.sound = if self.m.opts.sound == SoundMode::Original { SoundMode::Enhanced } else { SoundMode::Original };
                            self.say(if self.m.opts.sound == SoundMode::Enhanced { "Sound: Enhanced" } else { "Sound: Original" });
                            true
                        }
                        KeyCode::KeyE => {
                            let on = self.m.opts.gfx == GfxMode::Original;
                            self.m.opts.gfx = if on { GfxMode::Smooth } else { GfxMode::Original };
                            self.m.opts.palette = if on { PaletteMode::Vivid } else { PaletteMode::Classic };
                            self.m.opts.sound = if on { SoundMode::Enhanced } else { SoundMode::Original };
                            self.say(if on { "Enhancements ON" } else { "Enhancements OFF (original)" });
                            true
                        }
                        KeyCode::KeyV => {
                            if let Ok(mut cb) = arboard::Clipboard::new() {
                                if let Ok(t) = cb.get_text() {
                                    self.m.paste(&t);
                                    self.say(format!("Pasting {} characters", t.len()));
                                }
                            }
                            true
                        }
                        KeyCode::KeyO => {
                            if let Some(p) = rfd::FileDialog::new().add_filter("Disc images", &["ssd", "dsd"]).add_filter("BASIC text", &["bas", "txt"]).pick_file() {
                                self.open_file(&p);
                            }
                            true
                        }
                        KeyCode::KeyD => {
                            let _ = std::fs::create_dir_all(&self.m.ext.host_dir);
                            let _ = std::process::Command::new("explorer").arg(&self.m.ext.host_dir).spawn();
                            true
                        }
                        KeyCode::KeyB => { self.shift_break(); self.say("SHIFT+BREAK"); true }
                        KeyCode::KeyC => {
                            let g = match self.m.cpu.gz { 0 => 32, 32 => 64, _ => 0 };
                            self.m.cpu.gz = g;
                            self.m.opts.cpu = g;
                            self.say(match g { 0 => "CPU: NMOS 6502", 32 => "CPU: 65GZ032 (32-bit)", _ => "CPU: 65GZ064 (64-bit)" });
                            true
                        }
                        KeyCode::KeyR => { self.m.power_on(); self.say("Power on reset"); true }
                        KeyCode::KeyH => { self.help = !self.help; true }
                        KeyCode::KeyM => {
                            if let Some(g) = self.m.ext.game.as_mut() {
                                g.keymap.mouse_flight = !g.keymap.mouse_flight;
                                let _ = g.keymap.save(&g.save_dir);
                                let on = g.keymap.mouse_flight;
                                self.say(if on { "Mouse flight ON" } else { "Mouse flight off" });
                            }
                            true
                        }
                        KeyCode::KeyW => {
                            if self.m.ext.game.is_none() { self.m.start_starwright(); self.say("Starwright"); }
                            true
                        }
                        KeyCode::Enter => { self.toggle_fullscreen(); true }
                        KeyCode::KeyQ => { el.exit(); true }
                        _ => false,
                    };
                    if handled {
                        self.save_settings();
                        return;
                    }
                }
            }
            if let Key::Named(NamedKey::F11) = ev.logical_key {
                if pressed { self.toggle_fullscreen(); }
                return;
            }
            if let Key::Named(NamedKey::F12) = ev.logical_key {
                if pressed && !ev.repeat { self.m.break_key(); }
                return;
            }
            if ev.repeat {
                return; // the BBC does its own auto-repeat
            }
            let phys = ev.physical_key;
            if !pressed {
                if let Key::Named(NamedKey::Shift) = ev.logical_key {
                    self.real_shift = false;
                }
                if let Some((code, _)) = self.held.remove(&phys) {
                    if code != 0x00 {
                        self.m.set_key(code, false);
                    }
                }
                self.apply_shift();
                return;
            }
            let mapped: Option<(u8, Option<bool>)> = match &ev.logical_key {
                Key::Named(NamedKey::Shift) => {
                    self.real_shift = true;
                    self.apply_shift();
                    return;
                }
                Key::Named(n) => named_to_bbc(n).map(|c| (c, None)),
                Key::Character(s) => {
                    let letter = if let PhysicalKey::Code(c) = phys { physical_letter(c) } else { None };
                    if self.mods.control_key() || letter.map_or(false, |l| l.is_ascii_alphabetic()) {
                        letter.and_then(char_to_bbc).map(|(k, _)| (k, None))
                    } else {
                        s.chars().next().and_then(char_to_bbc)
                    }
                }
                _ => None,
            };
            if let Some((code, sh)) = mapped {
                self.held.insert(phys, (code, sh));
                self.m.set_key(code, true);
                self.apply_shift();
            }
        }

        fn toggle_fullscreen(&mut self) {
            if let Some(w) = &self.window {
                if w.fullscreen().is_some() {
                    w.set_fullscreen(None);
                } else {
                    w.set_fullscreen(Some(Fullscreen::Borderless(None)));
                }
            }
        }

        fn step(&mut self) {
            self.m.run_frame();
            if let Some(e) = self.m.ext.last_doom_error.take() {
                // Doom quit with an error (for example, no WAD file in the disc folder)
                let _ = rfd::MessageDialog::new()
                    .set_title("Doom")
                    .set_description(format!("Doom stopped:\n\n{e}\n\nPut DOOM.WAD, DOOM2.WAD, or DOOM1.WAD in the disc folder, next to DOOM.ELF."))
                    .show();
            }
            if self.shift_break_frames > 0 {
                self.shift_break_frames -= 1;
                if self.shift_break_frames == 0 {
                    self.m.set_key(0x00, false);
                    self.apply_shift();
                }
            }
            if let Some(a) = &self.audio {
                let mut q = a.ring.lock().unwrap();
                q.extend(self.m.audio.drain(..));
                // keep latency bounded
                let max = (a.rate * 2.0 * 0.25) as usize;
                if q.len() > max {
                    let excess = q.len() - max;
                    q.drain(..excess & !1);
                }
            } else {
                self.m.audio.clear();
            }
        }

        fn draw_text(buf: &mut [u32], bw: usize, bh: usize, font: &[u8], x0: usize, y0: usize, s: &str, scale: usize) {
            for (i, ch) in s.bytes().enumerate() {
                let c = if (32..128).contains(&ch) { ch } else { b'?' } as usize;
                for r in 0..8 {
                    let bits = font[(c - 32) * 8 + r];
                    for b in 0..8 {
                        if bits & (0x80 >> b) != 0 {
                            for yy in 0..scale {
                                for xx in 0..scale {
                                    let x = x0 + (i * 8 + b) * scale + xx;
                                    let y = y0 + r * scale + yy;
                                    if x < bw && y < bh {
                                        buf[y * bw + x] = 0xFFFFFF;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        fn redraw(&mut self) {
            let (Some(w), Some(surf)) = (&self.window, self.surface.as_mut()) else { return };
            let size = w.inner_size();
            let (ww, wh) = (size.width.max(1) as usize, size.height.max(1) as usize);
            if surf.resize(NonZeroU32::new(ww as u32).unwrap(), NonZeroU32::new(wh as u32).unwrap()).is_err() {
                return;
            }
            let scr = self.m.screen();
            let Ok(mut buf) = surf.buffer_mut() else { return };
            buf.fill(0);
            // fit preserving display aspect
            let aspect = scr.aspect as f64;
            let (mut dw, mut dh) = (ww, (ww as f64 / aspect) as usize);
            if dh > wh {
                dh = wh;
                dw = (wh as f64 * aspect) as usize;
            }
            let ox = (ww - dw) / 2;
            let oy = (wh - dh) / 2;
            self.view_rect = (ox as f64, oy as f64, dw.max(1) as f64, dh.max(1) as f64, scr.w as f64, scr.h as f64);
            let xmap: Vec<usize> = (0..dw).map(|x| x * scr.w / dw.max(1)).collect();
            for y in 0..dh {
                let sy = y * scr.h / dh.max(1);
                let srow = &scr.px[sy * scr.w..(sy + 1) * scr.w];
                let drow = &mut buf[(oy + y) * ww + ox..(oy + y) * ww + ox + dw];
                for (d, &sx) in drow.iter_mut().zip(xmap.iter()) {
                    *d = srow[sx];
                }
            }
            let scale = (wh / 400).max(1);
            if let Some((msg, t)) = &self.osd {
                if t.elapsed() < Duration::from_secs(3) {
                    let tw = msg.len() * 8 * scale + 16;
                    for y in 0..(8 * scale + 12).min(wh) {
                        for x in 0..tw.min(ww) {
                            buf[y * ww + x] = 0x202040;
                        }
                    }
                    Self::draw_text(&mut buf, ww, wh, &self.font, 8, 6, msg, scale);
                }
            }
            if self.help {
                let lines = [
                    "Beebwright - BBC Micro, modernised",
                    "",
                    "F12        BREAK    (Ctrl+F12 = CTRL-BREAK)",
                    "Alt+B      SHIFT-BREAK (boot disc)",
                    "Alt+O      Open disc image / BASIC text",
                    "Alt+V      Paste clipboard as typing",
                    "Alt+E      Enhancements on/off",
                    "Alt+G      Graphics: original/sharp/smooth/CRT/glow",
                    "Alt+P      Palette: classic/vivid/soft/custom",
                    "Alt+S      Sound: original/enhanced",
                    "Alt+D      Open the disc folder",
                    "Alt+C      CPU: 6502 / 65GZ032 / 65GZ064",
                    "Alt+M      Starwright mouse flight on/off",
                    "Alt+W      Play Starwright (or *STARWRIGHT)",
                    "*DOOM      Play Doom (*DOOM DOOM2 picks the WAD); mouse turns and fires, Alt frees it",
                    "Alt+R      Power-on reset",
                    "Alt+Enter  Fullscreen (also F11)",
                    "F1-F9,F10  BBC f1-f9, f0   End = COPY",
                    "Alt+H      Close this help",
                ];
                let h = lines.len() * 10 * scale + 20;
                let wdt = 48 * 8 * scale + 20;
                for y in 40..(40 + h).min(wh) {
                    for x in 20..(20 + wdt).min(ww) {
                        buf[y * ww + x] = 0x101830;
                    }
                }
                for (i, l) in lines.iter().enumerate() {
                    Self::draw_text(&mut buf, ww, wh, &self.font, 30, 50 + i * 10 * scale, l, scale);
                }
            }
            let _ = buf.present();
            self.last_screen = None;
        }
    }

    impl ApplicationHandler for App {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            let attrs = Window::default_attributes()
                .with_title("Beebwright - BBC Micro (Alt+H for help)")
                .with_inner_size(winit::dpi::LogicalSize::new(1024.0, 800.0));
            let w = Rc::new(el.create_window(attrs).expect("window"));
            let ctx = softbuffer::Context::new(w.clone()).expect("softbuffer");
            let surf = softbuffer::Surface::new(&ctx, w.clone()).expect("surface");
            self.window = Some(w);
            self.surface = Some(surf);
            if self.osd.is_none() {
                self.say("Alt+H for help");
            }
        }

        fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
            match ev {
                WindowEvent::CloseRequested => {
                    self.m.ext.reset_hard();
                    el.exit();
                }
                WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
                WindowEvent::KeyboardInput { event, .. } => self.key(&event, el),
                WindowEvent::DroppedFile(p) => self.open_file(&p),
                WindowEvent::Focused(f) => {
                    self.focused = f;
                    if !f {
                        self.m.release_all_keys();
                        self.held.clear();
                        self.real_shift = false;
                        self.m.mouse.left = false;
                        self.m.mouse.right = false;
                        self.m.mouse.middle = false;
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let (ox, oy, dw, dh, sw, sh) = self.view_rect;
                    let x = (position.x - ox) / dw * sw;
                    let y = (position.y - oy) / dh * sh;
                    self.m.mouse.pos = if x >= 0.0 && y >= 0.0 && x < sw && y < sh { Some((x as f32, y as f32)) } else { None };
                }
                WindowEvent::CursorLeft { .. } => self.m.mouse.pos = None,
                WindowEvent::MouseInput { state, button, .. } => {
                    let down = state == ElementState::Pressed;
                    match button {
                        MouseButton::Left => self.m.mouse.left = down,
                        MouseButton::Right => self.m.mouse.right = down,
                        MouseButton::Middle => self.m.mouse.middle = down,
                        _ => {}
                    }
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    self.m.mouse.wheel += match delta {
                        MouseScrollDelta::LineDelta(_, y) => y,
                        MouseScrollDelta::PixelDelta(p) => (p.y / 40.0) as f32,
                    };
                }
                WindowEvent::RedrawRequested => self.redraw(),
                _ => {}
            }
        }

        fn device_event(&mut self, _el: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
            if let DeviceEvent::MouseMotion { delta } = event {
                if self.captured {
                    self.m.mouse.dx += delta.0 as f32;
                    self.m.mouse.dy += delta.1 as f32;
                }
            }
        }

        fn about_to_wait(&mut self, el: &ActiveEventLoop) {
            let now = Instant::now();
            // capture the pointer while flying Starwright with the mouse, or playing Doom (Alt releases it)
            let want = self.m.wants_mouse_capture() && self.focused && !self.mods.alt_key() && !self.help;
            if want != self.captured {
                if let Some(w) = &self.window {
                    if want {
                        let ok = w.set_cursor_grab(CursorGrabMode::Confined).or_else(|_| w.set_cursor_grab(CursorGrabMode::Locked)).is_ok();
                        w.set_cursor_visible(!ok);
                        self.captured = ok;
                    } else {
                        let _ = w.set_cursor_grab(CursorGrabMode::None);
                        w.set_cursor_visible(true);
                        self.captured = false;
                    }
                }
                self.m.mouse.captured = self.captured;
            }
            let mut ran = 0;
            if let Some((ring, rate)) = self.audio.as_ref().map(|a| (a.ring.clone(), a.rate)) {
                // audio-paced: keep ~60ms queued
                let target = (rate * 2.0 * 0.06) as usize;
                while ring.lock().unwrap().len() < target && ran < 4 {
                    self.step();
                    ran += 1;
                }
            } else if now >= self.next_frame {
                self.step();
                ran = 1;
                self.next_frame += Duration::from_millis(20);
                if now > self.next_frame + Duration::from_millis(200) {
                    self.next_frame = now;
                }
            }
            if self.m.quit {
                el.exit();
                return;
            }
            if ran > 0 {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            el.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(4)));
        }
    }

    pub fn run() {
        std::panic::set_hook(Box::new(|info| {
            let msg = format!("Beebwright crashed: {}\n", info);
            let _ = std::fs::write(exe_dir().join("beebwright-crash.log"), &msg);
        }));
        let el = EventLoop::new().expect("event loop");
        let mut app = App::new();
        let _ = el.run_app(&mut app);
        app.m.ext.reset_hard();
    }
}
