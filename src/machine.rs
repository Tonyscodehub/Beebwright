//! BBC Model B machine: memory map, ROM paging, SHEILA I/O, frame loop.

use crate::cpu::{Bus as CpuBus, Cpu};
use crate::ext::Ext;
use crate::sound::{SoundMode, SoundUnit};
use crate::via::{self, Via};
use crate::video::{GfxMode, PaletteMode, Screen, Video, CLASSIC, SOFT, VIVID};

pub const CYCLES_PER_FRAME: u64 = 40_000; // 2MHz / 50Hz
pub const EXT_SLOT: u8 = 15;
pub const BASIC_SLOT: u8 = 14;

pub struct Bus {
    /// a hosted 65GZ program (e.g. Doom) is running: its host traps are allowed
    pub hosted_gz: bool,
    pub ram: Vec<u8>,
    pub mos: Vec<u8>,
    pub roms: Vec<Option<Vec<u8>>>,
    pub romsel: u8,
    pub sysvia: Via,
    pub uservia: Via,
    pub video: Video,
    pub latch: u8,
    pub keys: [[bool; 10]; 8],
    pub links: u8,
    pub cycles: u64,
    pub frame_start: u64,
    pub sn_writes: Vec<(u64, u8)>,
    adc_done_at: Option<u64>,
    adc_chan: u8,
    /// 65GZ0xx extended RAM, mapped at &00010000 upwards
    pub ext_ram: Vec<u8>,
    /// video register writes this frame: (cycles since vsync, kind 0=CRTC 1=ULA, address, value)
    pub vlog: Vec<(u32, u8, u8, u8)>,
    pub vstart: Option<Video>,
    /// the last completed frame's starting state and log, used for rendering
    pub last_vstart: Option<Video>,
    pub last_vlog: Vec<(u32, u8, u8, u8)>,
}

pub const EXT_RAM_BASE: u32 = 0x0001_0000;
pub const EXT_RAM_SIZE: usize = 64 * 1024 * 1024;

impl Bus {
    /// 32-bit side-effect-free access used by host code (OSWORD &73, *GZASM)
    pub fn peek32a(&self, a: u32) -> u8 {
        if a < 0x10000 { self.peek(a as u16) } else { self.ext_ram.get((a - EXT_RAM_BASE) as usize).copied().unwrap_or(0xFF) }
    }
    pub fn poke32a(&mut self, a: u32, v: u8) {
        if a < 0x10000 {
            self.poke(a as u16, v)
        } else if let Some(b) = self.ext_ram.get_mut((a - EXT_RAM_BASE) as usize) {
            *b = v;
        }
    }
    pub fn screenlen(&self) -> u16 {
        [0x4000, 0x5000, 0x2000, 0x2800][((self.latch >> 4) & 3) as usize]
    }
    fn key(&self, row: u8, col: u8) -> bool {
        if row == 0 && (2..=9).contains(&col) {
            // keyboard links (startup options); bit set = link "pressed"
            return self.links & (1 << (9 - col)) != 0;
        }
        if col > 9 { return false; }
        self.keys[row as usize & 7][col as usize]
    }
    fn any_key(&self) -> bool {
        self.keys[1..].iter().any(|r| r.iter().any(|&k| k))
    }
    fn sys_pa_pins(&self) -> u8 {
        let out = self.sysvia.ora & self.sysvia.ddra;
        let mut pins = out | !self.sysvia.ddra & 0x7F;
        pins &= 0x7F;
        if self.latch & 8 == 0 {
            let col = out & 15;
            let row = (out >> 4) & 7;
            if self.key(row, col) {
                pins |= 0x80;
            }
        }
        pins
    }
    /// side-effect free read (for host code)
    pub fn peek(&self, a: u16) -> u8 {
        match a {
            0x0000..=0x7FFF => self.ram[a as usize],
            0x8000..=0xBFFF => match &self.roms[self.romsel as usize & 15] {
                Some(r) => r[(a - 0x8000) as usize],
                None => 0xFF,
            },
            0xC000..=0xFBFF | 0xFF00..=0xFFFF => self.mos[(a - 0xC000) as usize],
            _ => 0xFF,
        }
    }
    pub fn poke(&mut self, a: u16, v: u8) {
        if a < 0x8000 {
            self.ram[a as usize] = v;
        }
    }
    pub fn peek16(&self, a: u16) -> u16 {
        self.peek(a) as u16 | ((self.peek(a.wrapping_add(1)) as u16) << 8)
    }
    pub fn peek32(&self, a: u16) -> u32 {
        (0..4).fold(0u32, |acc, i| acc | ((self.peek(a.wrapping_add(i)) as u32) << (8 * i)))
    }
    pub fn poke16(&mut self, a: u16, v: u16) {
        self.poke(a, v as u8);
        self.poke(a.wrapping_add(1), (v >> 8) as u8);
    }
    pub fn poke32(&mut self, a: u16, v: u32) {
        for i in 0..4 {
            self.poke(a.wrapping_add(i), (v >> (8 * i)) as u8);
        }
    }
    /// read a CR-terminated string
    pub fn peek_str(&self, a: u16) -> String {
        let mut s = String::new();
        for i in 0..256u16 {
            let c = self.peek(a.wrapping_add(i));
            if c == 13 || c == 0 {
                break;
            }
            s.push(c as char);
        }
        s
    }

    pub fn irq(&self) -> bool {
        self.sysvia.irq() || self.uservia.irq()
    }

    pub fn tick(&mut self, c: u32) {
        self.cycles += c as u64;
        self.sysvia.tick(c);
        self.uservia.tick(c);
        if self.latch & 8 != 0 {
            if self.any_key() {
                self.sysvia.set_flag(via::INT_CA2);
            }
        } else {
            // manual scan: CA2 reflects any key (rows 1-7) in the selected column
            let col = (self.sysvia.ora & 15) as usize;
            if col < 10 && (1..8).any(|r| self.keys[r][col]) {
                self.sysvia.set_flag(via::INT_CA2);
            }
        }
        if let Some(t) = self.adc_done_at {
            if self.cycles >= t {
                self.adc_done_at = None;
                self.sysvia.set_flag(via::INT_CB1);
            }
        }
    }

    fn io_read(&mut self, a: u16) -> u8 {
        match a & 0xFFE0 {
            0xFE00 => {
                if a & 8 == 0 {
                    self.video.crtc_read(a)
                } else if a & 1 == 0 {
                    0x02 // ACIA status: transmit register empty
                } else {
                    0
                }
            }
            0xFE40 => {
                let r = (a & 15) as u8;
                let pa = self.sys_pa_pins();
                self.sysvia.read(r, pa, 0xFF)
            }
            0xFE60 => {
                let r = (a & 15) as u8;
                self.uservia.read(r, 0xFF, 0xFF)
            }
            0xFEC0 => match a & 3 {
                0 => 0x40 | (self.adc_chan & 3) | if self.adc_done_at.is_some() { 0x80 } else { 0 } | 0x30,
                1 => 0x80, // centred joystick
                _ => 0x00,
            },
            _ => 0xFE,
        }
    }

    fn io_write(&mut self, a: u16, v: u8) {
        match a & 0xFFE0 {
            0xFE00 => {
                if a & 8 == 0 {
                    self.video.crtc_write(a, v);
                    self.vlog.push(((self.cycles - self.frame_start) as u32, 0, (a & 1) as u8, v));
                }
            }
            0xFE20 => {
                if a & 0x10 == 0 {
                    self.video.ula_write(a, v);
                    self.vlog.push(((self.cycles - self.frame_start) as u32, 1, (a & 1) as u8, v));
                } else {
                    self.romsel = v & 15
                }
            }
            0xFE40 => {
                let r = (a & 15) as u8;
                self.sysvia.write(r, v);
                if r == 0 || r == 2 {
                    let ob = self.sysvia.orb & self.sysvia.ddrb;
                    let bit = ob & 7;
                    let val = (ob >> 3) & 1;
                    let old = self.latch;
                    if val != 0 { self.latch |= 1 << bit } else { self.latch &= !(1 << bit) }
                    if old & 1 != 0 && self.latch & 1 == 0 {
                        let data = self.sysvia.ora;
                        self.sn_writes.push((self.cycles, data));
                    }
                } else if (r == 1 || r == 15) && self.latch & 1 == 0 {
                    // data presented while write-enable already low
                    self.sn_writes.push((self.cycles, v));
                }
            }
            0xFE60 => self.uservia.write((a & 15) as u8, v),
            0xFEC0 => {
                if a & 3 == 0 {
                    self.adc_chan = v & 3;
                    let ten = v & 8 != 0;
                    self.adc_done_at = Some(self.cycles + if ten { 20_000 } else { 8_000 });
                }
            }
            _ => {}
        }
    }
}

impl CpuBus for Bus {
    #[inline]
    fn read(&mut self, a: u16) -> u8 {
        if a < 0x8000 {
            self.ram[a as usize]
        } else if (0xFC00..0xFF00).contains(&a) {
            self.io_read(a)
        } else {
            self.peek(a)
        }
    }
    #[inline]
    fn write(&mut self, a: u16, v: u8) {
        if a < 0x8000 {
            self.ram[a as usize] = v;
        } else if (0xFC00..0xFF00).contains(&a) {
            self.io_write(a, v);
        }
    }
    fn trap_allowed(&self, pc: u16) -> bool {
        (0x8000..0xC000).contains(&pc) && self.romsel == EXT_SLOT
    }
    fn read_ext(&mut self, a: u32) -> u8 {
        self.ext_ram.get(a.wrapping_sub(EXT_RAM_BASE) as usize).copied().unwrap_or(0xFF)
    }
    #[inline]
    fn read_ext_n(&mut self, a: u32, n: u32) -> Option<u64> {
        let o = a.wrapping_sub(EXT_RAM_BASE) as usize;
        let s = self.ext_ram.get(o..o + n as usize)?;
        let mut b = [0u8; 8];
        b[..n as usize].copy_from_slice(s);
        Some(u64::from_le_bytes(b))
    }
    #[inline]
    fn write_ext_n(&mut self, a: u32, n: u32, v: u64) -> bool {
        let o = a.wrapping_sub(EXT_RAM_BASE) as usize;
        match self.ext_ram.get_mut(o..o + n as usize) {
            Some(s) => { s.copy_from_slice(&v.to_le_bytes()[..n as usize]); true }
            None => false,
        }
    }
    fn ext_trap_allowed(&self) -> bool {
        self.hosted_gz
    }
    fn write_ext(&mut self, a: u32, v: u8) {
        if let Some(b) = self.ext_ram.get_mut(a.wrapping_sub(EXT_RAM_BASE) as usize) {
            *b = v;
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub gfx: GfxMode,
    pub palette: PaletteMode,
    pub sound: SoundMode,
    pub custom_palette: [u32; 8],
    pub page_1900: bool,
    pub cpu: u8,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            gfx: GfxMode::Original,
            palette: PaletteMode::Classic,
            sound: SoundMode::Original,
            custom_palette: VIVID,
            page_1900: true,
            cpu: 0,
        }
    }
}

pub struct Machine {
    pub cpu: Cpu,
    pub bus: Bus,
    pub ext: Ext,
    pub sound: SoundUnit,
    pub opts: Options,
    pub audio: Vec<f32>,
    /// Doom running natively on the 65GZ064 (see rvgz and doomhost)
    pub doom: Option<Box<crate::doomhost::DoomHost>>,
    /// headless tests: run Doom on a deterministic clock
    pub doom_lockstep: bool,
    /// Doom mouse turning speed (1.0 = one Doom unit per mouse count)
    pub doom_mouse_speed: f32,
    doom_fast: Option<crate::gzfast::GzFast>,
    /// RISC-V text base and translation offsets, for mapping a 65GZ address back (debugging)
    pub doom_map: Option<(u32, Vec<u32>)>,
    /// mouse state from the frontend (used by Starwright)
    pub mouse: crate::starwright::Mouse,
    sample_acc: f64,
    pub quit: bool,
}

impl Machine {
    pub fn new(mos: &[u8], basic: &[u8], sample_rate: f64) -> Self {
        let mut roms: Vec<Option<Vec<u8>>> = vec![None; 16];
        roms[BASIC_SLOT as usize] = Some(basic.to_vec());
        let ext = Ext::new(mos);
        roms[EXT_SLOT as usize] = Some(ext.rom.clone());
        let bus = Bus {
            ram: vec![0; 0x8000],
            mos: mos.to_vec(),
            roms,
            romsel: 0,
            sysvia: Via::default(),
            uservia: Via::default(),
            video: Video::new(mos),
            latch: 0,
            keys: [[false; 10]; 8],
            links: 0,
            cycles: 0,
            frame_start: 0,
            sn_writes: Vec::new(),
            adc_done_at: None,
            adc_chan: 0,
            ext_ram: vec![0; EXT_RAM_SIZE],
            hosted_gz: false,
            vlog: Vec::new(),
            vstart: None,
            last_vstart: None,
            last_vlog: Vec::new(),
        };
        let mut m = Machine {
            cpu: Cpu::default(),
            bus,
            ext,
            sound: SoundUnit::new(sample_rate),
            opts: Options::default(),
            audio: Vec::new(),
            doom: None,
            doom_lockstep: false,
            doom_mouse_speed: 1.0,
            doom_fast: None,
            doom_map: None,
            mouse: Default::default(),
            sample_acc: 0.0,
            quit: false,
        };
        m.power_on();
        m
    }

    pub fn power_on(&mut self) {
        for b in self.bus.ram.iter_mut() {
            *b = 0;
        }
        self.bus.sysvia = Via::default();
        self.bus.uservia = Via::default();
        self.bus.latch = 0;
        self.ext.reset_hard();
        self.bus.ext_ram.fill(0);
        self.cpu.gz = self.opts.cpu;
        self.stop_game_and_sound();
        self.cpu.reset(&mut self.bus);
    }

    /// Leave Starwright if it's running and silence everything (BREAK and power-on
    /// both silence the sound on a real BBC, so the synth does the same).
    fn stop_game_and_sound(&mut self) {
        if self.ext.game.take().is_some() {
            self.release_all_keys();
        }
        self.sound.synth = crate::sound::Synth::default();
        self.sound.sn = Default::default();
    }

    /// BREAK key
    pub fn break_key(&mut self) {
        self.stop_game_and_sound();
        self.ext.reset_soft();
        self.cpu.reset(&mut self.bus);
    }

    pub fn set_key(&mut self, code: u8, down: bool) {
        let row = (code >> 4) as usize & 7;
        let col = (code & 15) as usize;
        if col < 10 {
            self.bus.keys[row][col] = down;
        }
    }
    pub fn release_all_keys(&mut self) {
        self.bus.keys = [[false; 10]; 8];
    }

    /// Feed pasted text into the MOS keyboard buffer (buffer 0 at &0300, indices &E0-&FF).
    fn feed_paste(&mut self) {
        while let Some(&c) = self.ext.paste.front() {
            let end = self.bus.peek(0x2E1);
            let mut next = end.wrapping_add(1);
            if next == 0 {
                next = 0xE0;
            }
            if next == self.bus.peek(0x2D8) {
                break; // buffer full
            }
            self.bus.poke(0x300 + end as u16, c);
            self.bus.poke(0x2E1, next);
            self.ext.paste.pop_front();
        }
    }

    pub fn run_frame(&mut self) {
        if self.doom.is_some() {
            self.run_doom_frame();
            return;
        }
        if let Some(game) = self.ext.game.as_mut() {
            // Starwright runs natively; the BBC is paused inside the *STARWRIGHT command
            let mouse = self.mouse;
            game.tick(&self.bus.keys, &mouse, &mut self.sound.synth);
            self.mouse.dx = 0.0;
            self.mouse.dy = 0.0;
            self.mouse.wheel = 0.0;
            if game.quit {
                self.ext.game = None;
                self.release_all_keys();
                self.sound.synth = crate::sound::Synth::default();
            }
            self.bus.sn_writes.clear();
            self.sound.mode = self.opts.sound;
            self.sample_acc += self.sound.sample_rate / 50.0;
            let n = self.sample_acc as usize;
            self.sample_acc -= n as f64;
            self.sound.render(n, &[], &mut self.audio);
            return;
        }
        if !self.ext.paste.is_empty() && self.bus.peek(0x2E1) >= 0xE0 {
            self.feed_paste();
        }
        self.bus.frame_start = self.bus.cycles;
        self.bus.vlog.clear();
        self.bus.vstart = Some(self.bus.video.clone());
        self.bus.sysvia.set_flag(via::INT_CA1); // vsync
        let end = self.bus.cycles + CYCLES_PER_FRAME;
        while self.bus.cycles < end {
            let irq = self.bus.irq();
            let c = self.cpu.step(&mut self.bus, irq);
            self.bus.tick(c);
            if let Some(id) = self.cpu.trap.take() {
                crate::ext::handle_trap(self, id);
                if std::mem::take(&mut self.ext.start_doom) {
                    if let Err(e) = self.start_doom() {
                        self.ext.print(&format!("{e}\n"));
                    }
                    return;
                }
            }
        }
        self.bus.video.frame += 1;
        self.ext.modern.frame += 1;
        self.bus.last_vstart = self.bus.vstart.take();
        self.bus.last_vlog = std::mem::take(&mut self.bus.vlog);
        // audio
        self.sound.mode = self.opts.sound;
        self.sample_acc += self.sound.sample_rate / 50.0;
        let n = self.sample_acc as usize;
        self.sample_acc -= n as f64;
        let fs = self.bus.frame_start;
        let writes: Vec<(f64, u8)> = self
            .bus
            .sn_writes
            .drain(..)
            .map(|(c, v)| (((c.saturating_sub(fs)) as f64 / CYCLES_PER_FRAME as f64).min(1.0), v))
            .collect();
        self.sound.render(n, &writes, &mut self.audio);
    }

    pub fn palette(&self) -> [u32; 8] {
        match self.opts.palette {
            PaletteMode::Classic => CLASSIC,
            PaletteMode::Vivid => VIVID,
            PaletteMode::Soft => SOFT,
            PaletteMode::Custom => self.opts.custom_palette,
        }
    }

    pub fn screen(&self) -> Screen {
        if let Some(d) = &self.doom {
            return Screen { w: crate::doomhost::W, h: crate::doomhost::H, px: d.fb.clone(), aspect: 4.0 / 3.0 };
        }
        if let Some(g) = &self.ext.game {
            return g.screen();
        }
        if self.ext.modern.active {
            return self.ext.modern.screen();
        }
        let pal = self.palette();
        if let Some(vs) = &self.bus.last_vstart {
            // any mid-frame ULA write (mode/palette split) -> raster-accurate path
            if !vs.teletext() && !self.bus.video.teletext() && self.bus.last_vlog.iter().any(|e| e.1 == 1) {
                let mut vs = vs.clone();
                vs.frame = self.bus.video.frame;
                return vs.render_raster(&self.bus.last_vlog, &self.bus.ram, self.bus.screenlen(), self.opts.gfx, &pal);
            }
        }
        self.bus.video.render(&self.bus.ram, self.bus.screenlen(), self.opts.gfx, &pal)
    }

    /// Whether the running game wants the pointer captured for mouse flight.
    pub fn wants_mouse_capture(&self) -> bool {
        self.doom.is_some() || self.ext.game.as_ref().map_or(false, |g| g.wants_capture())
    }

    /// Load DOOM.ELF from the disc folder, translate it to 65GZ064 code, and start it.
    pub fn start_doom(&mut self) -> Result<(), String> {
        let dir = self.ext.host_dir.clone();
        let elf_path = std::fs::read_dir(&dir)
            .map_err(|e| format!("Can't read the disc folder: {e}"))?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.file_name().map_or(false, |n| n.to_string_lossy().eq_ignore_ascii_case("DOOM.ELF")))
            .ok_or("DOOM.ELF isn't in the disc folder")?;
        let elf = std::fs::read(&elf_path).map_err(|e| format!("Can't read DOOM.ELF: {e}"))?;
        self.start_doom_elf(&elf, dir)
    }

    pub fn start_doom_elf(&mut self, elf: &[u8], dir: std::path::PathBuf) -> Result<(), String> {
        let img = crate::rvgz::translate(elf)?;
        self.bus.ext_ram.fill(0);
        for (addr, data) in &img.segments {
            let o = (addr - EXT_RAM_BASE) as usize;
            self.bus.ext_ram[o..o + data.len()].copy_from_slice(data);
        }
        self.cpu.gz = 64;
        self.cpu.p |= crate::cpu::I;
        self.cpu.set_reg(5, crate::rvgz::REGS as u64);
        self.cpu.set_reg(6, crate::rvgz::GZ_STACK as u64);
        self.cpu.set_reg(7, img.entry as u64);
        self.bus.hosted_gz = true;
        self.release_all_keys();
        let mut host = crate::doomhost::DoomHost::new(dir, self.doom_lockstep);
        host.args = std::mem::take(&mut self.ext.doom_args);
        host.log = format!(
            "65GZ064: translated {} RISC-V instructions into {} KB of 65GZ code\n",
            img.rv_instructions,
            img.code_size / 1024
        );
        self.doom = Some(Box::new(host));
        self.doom_fast = Some(crate::gzfast::GzFast::new(crate::rvgz::CODE_BASE, img.code_size + 16));
        self.doom_map = Some((img.text_base, img.starts));
        Ok(())
    }

    /// One emulated frame of Doom: run the 65GZ064 flat out until the program has
    /// presented a frame and gone back to waiting, or the frame's time budget is used.
    fn run_doom_frame(&mut self) {
        let mut doom = self.doom.take().unwrap();
        doom.update_keys(&self.bus.keys);
        if self.mouse.captured {
            doom.mouse_dx += self.mouse.dx * self.doom_mouse_speed;
            doom.mouse_buttons = self.mouse.left as u32 | (self.mouse.right as u32) << 1 | (self.mouse.middle as u32) << 2;
        } else {
            doom.mouse_buttons = 0;
        }
        self.mouse.dx = 0.0;
        self.mouse.dy = 0.0;
        let t0 = std::time::Instant::now();
        doom.yielded = false;
        let sr = self.sound.sample_rate;
        let mut steps = 0u64;
        let mut fast = self.doom_fast.take().unwrap();
        'run: loop {
            for _ in 0..1 {
                let stop = fast.run(&mut self.cpu, &mut self.bus, 2_000_000, &mut steps);
                if let crate::gzfast::Stop::Trap(_) = stop {
                    let id = self.cpu.trap.take().unwrap_or(0);
                    match id {
                        crate::rvgz::TRAP_SYSCALL => doom.syscall(&mut self.bus.ext_ram, sr),
                        _ => {
                            doom.log.push_str(&format!("\n65GZ064: bad instruction near &{:08X}\n", self.cpu.full_pc()));
                            doom.exit = Some(1);
                        }
                    }
                    if doom.exit.is_some() {
                        break 'run;
                    }
                    if doom.yielded && (doom.lockstep || doom.frames > 0) {
                        break 'run;
                    }
                }
            }
            if !doom.lockstep && t0.elapsed().as_millis() >= 18 {
                break;
            }
            if doom.lockstep && steps > 400_000_000 {
                break;
            }
        }
        self.doom_fast = Some(fast);
        doom.instructions += steps;
        // audio: the BBC side is silent while Doom runs; mix Doom's effects and music
        self.sample_acc += self.sound.sample_rate / 50.0;
        let n = self.sample_acc as usize;
        self.sample_acc -= n as f64;
        self.bus.sn_writes.clear();
        self.sound.render(n, &[], &mut self.audio);
        let len = self.audio.len();
        doom.mix(&mut self.audio[..len], n);
        doom.music.mix(&mut self.audio[..len], n, sr);
        if let Some(code) = doom.exit {
            eprint!("{}", doom.log);
            self.bus.hosted_gz = false;
            self.cpu.gz = 0;
            self.power_on();
            if code != 0 {
                let last: String = doom.log.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
                self.ext.last_doom_error = Some(last);
            }
            return;
        }
        self.doom = Some(doom);
    }

    /// Launch Starwright directly (frontend shortcut).
    pub fn start_starwright(&mut self) {
        let dir = self.ext.host_dir.clone();
        self.ext.game = Some(Box::new(crate::starwright::Game::new(&self.bus.mos[0..0x300], dir)));
    }

    /// Queue text to be typed (paste).
    pub fn paste(&mut self, text: &str) {
        for ch in text.chars() {
            let c = match ch {
                '\n' => 13,
                '\r' => continue,
                '£' => 0x60,
                c if (c as u32) < 256 => c as u8,
                _ => continue,
            };
            self.ext.paste.push_back(c);
        }
    }
}

impl Machine {
    /// The RISC-V instruction address whose translation contains the current 65GZ PC.
    pub fn doom_rv_pc(&self) -> Option<u32> {
        let (base, starts) = self.doom_map.as_ref()?;
        let off = (self.cpu.full_pc() as u32).checked_sub(crate::rvgz::CODE_BASE)?;
        let i = match starts.binary_search(&off) { Ok(i) => i, Err(0) => return None, Err(i) => i - 1 };
        Some(base + 4 * i as u32)
    }
}
