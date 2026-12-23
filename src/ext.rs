//! The "Beebwright Modern" sideways ROM and its host side.
//!
//! The ROM is a thin 6502 shell. It claims MOS vectors through the standard
//! extended-vector mechanism; each handler is a host trap (opcode &02 nn) that
//! hands control to this module, which can pass the call on to the original MOS
//! routine, answer it directly, print text through OSWRCH, or raise a BBC error.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use crate::cpu::{Cpu, C};
use crate::disc::DiscImage;
use crate::machine::{Bus, Machine, EXT_SLOT};
use crate::modern::{Modern, WrchAction};
use crate::sound::{bbc_pitch_to_hz, parse_mml, Note, SoundMode, VoiceSettings, Wave};
use crate::video::{GfxMode, PaletteMode};

pub const VERSION: &str = "1.30";

const T_OUT: u8 = 0;
const T_SERVICE: u8 = 1;
const T_VEC: u8 = 0x10;

const V_BYTE: usize = 5;
const V_WORD: usize = 6;
const V_WRCH: usize = 7;
const V_FILE: usize = 9;
const V_ARGS: usize = 10;
const V_BGET: usize = 11;
const V_BPUT: usize = 12;
const V_GBPB: usize = 13;
const V_FIND: usize = 14;
const V_FSC: usize = 15;

const CODE: u16 = 0x8100;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FsMode {
    Disc,
    Host,
}

pub struct OpenFile {
    dir: char,
    name: String,
    data: Vec<u8>,
    ptr: usize,
    modified: bool,
    load: u32,
    exec: u32,
}

pub struct Ext {
    pub rom: Vec<u8>,
    rts_addr: u16,
    out_addr: u16,
    handler: [u16; 16],
    old_vec: [u16; 16],
    pub modern: Modern,
    pub paste: VecDeque<u8>,
    out: VecDeque<u8>,
    saved: (u8, u8, u8, u8),
    pub disc: Option<DiscImage>,
    pub host_dir: PathBuf,
    pub fs_mode: FsMode,
    cur_dir: char,
    cur_drive: u8,
    files: Vec<Option<OpenFile>>,
    cmd_tail: u32,
    pub fs_active: bool,
    pub status: Option<String>,
    pub game: Option<Box<crate::starwright::Game>>,
    /// *DOOM was typed: the machine starts the hosted Doom port after this trap
    pub start_doom: bool,
    pub doom_args: String,
    /// last lines Doom printed if it quit with an error
    pub last_doom_error: Option<String>,
    mos_font: Vec<u8>,
}

fn build_rom() -> (Vec<u8>, u16, u16, [u16; 16]) {
    let mut r = vec![0u8; 16384];
    let svc = CODE;
    // header
    r[3] = 0x4C;
    r[4] = svc as u8;
    r[5] = (svc >> 8) as u8;
    r[6] = 0x82;
    let mut p = 9;
    for &b in b"Beebwright Modern\0" { r[p] = b; p += 1; }
    for &b in VERSION.as_bytes() { r[p] = b; p += 1; }
    let copy_off = p;
    r[p] = 0; p += 1;
    for &b in b"(C)2026 Tony Johncock\0" { r[p] = b; p += 1; }
    r[7] = copy_off as u8;
    r[8] = 1;
    // code
    let mut a = (CODE - 0x8000) as usize;
    let mut emit = |bytes: &[u8], a: &mut usize| {
        for &b in bytes { r[*a] = b; *a += 1; }
    };
    // service entry: TRAP 1 ; RTS
    emit(&[0x02, T_SERVICE, 0x60], &mut a);
    // output loop: out: TRAP 0 ; JSR OSWRCH ; JMP out ; rts: RTS
    let out = 0x8000 + a as u16;
    emit(&[0x02, T_OUT, 0x20, 0xEE, 0xFF, 0x4C, out as u8, (out >> 8) as u8], &mut a);
    let rts = 0x8000 + a as u16;
    emit(&[0x60], &mut a);
    let mut handler = [0u16; 16];
    for (n, h) in handler.iter_mut().enumerate() {
        *h = 0x8000 + a as u16;
        emit(&[0x02, T_VEC + n as u8, 0x60], &mut a);
    }
    (r, out, rts, handler)
}

impl Ext {
    pub fn new(mos: &[u8]) -> Self {
        let (rom, out_addr, rts_addr, handler) = build_rom();
        let host_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("disc")))
            .unwrap_or_else(|| PathBuf::from("disc"));
        Ext {
            rom,
            rts_addr,
            out_addr,
            handler,
            old_vec: [0; 16],
            modern: Modern::new(&mos[0..0x300]),
            paste: VecDeque::new(),
            out: VecDeque::new(),
            saved: (0, 0, 0, 0),
            disc: None,
            host_dir,
            fs_mode: FsMode::Host,
            cur_dir: '$',
            cur_drive: 0,
            files: (0..15).map(|_| None).collect(),
            cmd_tail: 0,
            fs_active: false,
            status: None,
            game: None,
            start_doom: false,
            doom_args: String::new(),
            last_doom_error: None,
            mos_font: mos[0..0x300].to_vec(),
        }
    }
    pub fn reset_soft(&mut self) {
        self.modern.reset();
        self.out.clear();
        self.paste.clear();
    }
    pub fn reset_hard(&mut self) {
        self.reset_soft();
        self.close_all();
        self.cur_dir = '$';
        self.cur_drive = 0;
    }

    pub fn mount(&mut self, path: &Path) -> Result<String, String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        if let Some(d) = self.disc.as_mut() {
            d.flush();
        }
        let img = DiscImage::new(Some(path.to_path_buf()), data);
        let title = img.title(0);
        self.disc = Some(img);
        self.fs_mode = FsMode::Disc;
        self.cur_drive = 0;
        self.cur_dir = '$';
        Ok(title)
    }

    pub fn print(&mut self, s: &str) {
        for ch in s.chars() {
            match ch {
                '\n' => { self.out.push_back(10); self.out.push_back(13); }
                c if (c as u32) < 256 => self.out.push_back(c as u8),
                _ => {}
            }
        }
    }

    fn close_all(&mut self) {
        for i in 0..self.files.len() {
            self.close(i);
        }
        if let Some(d) = self.disc.as_mut() {
            d.flush();
        }
    }
    fn close(&mut self, i: usize) {
        if let Some(f) = self.files[i].take() {
            if f.modified {
                let _ = self.save_file(f.dir, &f.name, &f.data, f.load, f.exec);
            }
        }
    }

    // ---------------- storage backends ----------------
    fn use_disc(&self) -> bool {
        self.fs_mode == FsMode::Disc && self.disc.is_some()
    }

    fn host_name(dir: char, name: &str) -> String {
        let clean: String = name
            .chars()
            .map(|c| if "<>:\"/\\|?*".contains(c) || (c as u32) < 32 { '_' } else { c })
            .collect();
        if dir == '$' { clean } else { format!("{}.{}", dir, clean) }
    }

    fn host_find(&self, dir: char, name: &str) -> Option<PathBuf> {
        let want = Self::host_name(dir, name).to_ascii_lowercase();
        let rd = std::fs::read_dir(&self.host_dir).ok()?;
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.to_ascii_lowercase() == want && e.path().is_file() {
                return Some(e.path());
            }
        }
        None
    }

    fn host_meta(path: &Path) -> (u32, u32) {
        let inf = PathBuf::from(format!("{}.inf", path.display()));
        if let Ok(s) = std::fs::read_to_string(&inf) {
            let toks: Vec<&str> = s.split_whitespace().collect();
            let hex: Vec<u32> = toks.iter().skip(1).filter_map(|t| u32::from_str_radix(t, 16).ok()).collect();
            if hex.len() >= 2 {
                let fix = |v: u32| if v & 0xFF0000 == 0xFF0000 && v <= 0xFFFFFF { v | 0xFF00_0000 } else { v };
                return (fix(hex[0]), fix(hex[1]));
            }
        }
        (0, 0)
    }

    /// (dir, name, load, exec, len, locked)
    fn list(&self) -> Vec<(char, String, u32, u32, u32, bool)> {
        if self.use_disc() {
            let d = self.disc.as_ref().unwrap();
            return d.catalogue(self.cur_drive).into_iter().map(|e| (e.dir, e.name, e.load, e.exec, e.len, e.locked)).collect();
        }
        let mut v = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.host_dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.to_ascii_lowercase().ends_with(".inf") || !e.path().is_file() {
                    continue;
                }
                let (dir, name) = if n.len() > 2 && n.as_bytes()[1] == b'.' {
                    (n.chars().next().unwrap(), n[2..].to_string())
                } else {
                    ('$', n.clone())
                };
                let (l, x) = Self::host_meta(&e.path());
                let len = e.metadata().map(|m| m.len() as u32).unwrap_or(0);
                v.push((dir, name, l, x, len, false));
            }
        }
        v.sort_by(|a, b| (a.0, a.1.to_ascii_lowercase()).cmp(&(b.0, b.1.to_ascii_lowercase())));
        v
    }

    fn info(&self, dir: char, name: &str) -> Option<(u32, u32, u32, bool)> {
        self.list()
            .into_iter()
            .find(|e| e.0.eq_ignore_ascii_case(&dir) && e.1.eq_ignore_ascii_case(name))
            .map(|e| (e.2, e.3, e.4, e.5))
    }

    pub(crate) fn load_file(&self, dir: char, name: &str) -> Option<(Vec<u8>, u32, u32)> {
        if self.use_disc() {
            let d = self.disc.as_ref().unwrap();
            let e = d.catalogue(self.cur_drive).into_iter().find(|e| e.dir.eq_ignore_ascii_case(&dir) && e.name.eq_ignore_ascii_case(name))?;
            return Some((d.read_file(self.cur_drive, &e), e.load, e.exec));
        }
        let p = self.host_find(dir, name)?;
        let data = std::fs::read(&p).ok()?;
        let (l, x) = Self::host_meta(&p);
        Some((data, l, x))
    }

    fn save_file(&mut self, dir: char, name: &str, data: &[u8], load: u32, exec: u32) -> Result<(), (u8, String)> {
        if self.use_disc() {
            let drive = self.cur_drive;
            let d = self.disc.as_mut().unwrap();
            d.save(drive, dir, name, load, exec, data).map_err(|e| (0xC6, e.to_string()))?;
            d.flush();
            return Ok(());
        }
        let _ = std::fs::create_dir_all(&self.host_dir);
        let p = self.host_find(dir, name).unwrap_or_else(|| self.host_dir.join(Self::host_name(dir, name)));
        std::fs::write(&p, data).map_err(|e| (0xC7, format!("Host error: {}", e)))?;
        let inf = format!("{}.inf", p.display());
        let _ = std::fs::write(inf, format!("{}.{} {:08X} {:08X} {:08X}\n", dir, name, load, exec, data.len()));
        Ok(())
    }

    fn delete_file(&mut self, dir: char, name: &str) -> bool {
        if self.use_disc() {
            let drive = self.cur_drive;
            let d = self.disc.as_mut().unwrap();
            let ok = d.delete(drive, dir, name);
            d.flush();
            return ok;
        }
        if let Some(p) = self.host_find(dir, name) {
            let _ = std::fs::remove_file(format!("{}.inf", p.display()));
            return std::fs::remove_file(p).is_ok();
        }
        false
    }

    fn set_meta(&mut self, dir: char, name: &str, load: Option<u32>, exec: Option<u32>) {
        if let Some((data, l, x)) = self.load_file(dir, name) {
            let _ = self.save_file(dir, name, &data, load.unwrap_or(l), exec.unwrap_or(x));
        }
    }

    /// Parse a DFS-style filename: [:d.][D.]name
    pub(crate) fn parse_name(&mut self, s: &str) -> (char, String) {
        let t = s.trim();
        let t = if let Some(q) = t.strip_prefix('"') { q.split('"').next().unwrap_or("") } else { t.split_whitespace().next().unwrap_or("") };
        let mut s = t.to_string();
        if s.len() >= 3 && s.starts_with(':') && s.as_bytes()[2] == b'.' {
            if let Some(d) = s[1..2].parse::<u8>().ok() {
                self.cur_drive = d;
            }
            s = s[3..].to_string();
        }
        if s.len() >= 2 && s.as_bytes()[1] == b'.' {
            let d = s.chars().next().unwrap();
            return (d, s[2..].to_string());
        }
        (self.cur_dir, s)
    }
}

// ---------------------------------------------------------------------------

fn raise(cpu: &mut Cpu, bus: &mut Bus, ext: &mut Ext, num: u8, msg: &str) {
    ext.out.clear();
    bus.poke(0x100, 0x00);
    bus.poke(0x101, num);
    let mut a = 0x102u16;
    for b in msg.bytes() {
        bus.poke(a, b);
        a += 1;
    }
    bus.poke(a, 0);
    cpu.pc = 0x100;
}

fn finish(cpu: &mut Cpu, ext: &mut Ext) {
    if !ext.out.is_empty() {
        ext.saved = (cpu.a, cpu.x, cpu.y, cpu.p);
        cpu.pc = ext.out_addr;
    }
}

fn pass(cpu: &mut Cpu, ext: &Ext, n: usize) {
    cpu.pc = ext.old_vec[n];
}

fn claim(bus: &mut Bus, ext: &mut Ext, n: usize) {
    let vaddr = 0x200 + 2 * n as u16;
    let ext_ptr = 0xFF00 + 3 * n as u16;
    let old = bus.peek16(vaddr);
    if old != ext_ptr {
        ext.old_vec[n] = old;
    }
    bus.poke16(vaddr, ext_ptr);
    let t = 0x0D9F + 3 * n as u16;
    bus.poke16(t, ext.handler[n]);
    bus.poke(t + 2, EXT_SLOT);
}

fn claim_fs(bus: &mut Bus, ext: &mut Ext) {
    for n in V_FILE..=V_FSC {
        claim(bus, ext, n);
    }
    ext.fs_active = true;
}

pub fn handle_trap(m: &mut Machine, id: u8) {
    let Machine { cpu, bus, ext, sound, opts, quit, .. } = m;
    match id {
        T_OUT => {
            if let Some(c) = ext.out.pop_front() {
                cpu.a = c;
            } else {
                let (a, x, y, p) = ext.saved;
                cpu.a = a;
                cpu.x = x;
                cpu.y = y;
                cpu.p = p;
                cpu.pc = ext.rts_addr;
            }
        }
        T_SERVICE => service(cpu, bus, ext, sound, opts, quit),
        _ if id >= T_VEC => {
            let n = (id - T_VEC) as usize;
            match n {
                V_WRCH => wrch(cpu, ext, sound),
                V_BYTE => osbyte(cpu, ext),
                V_WORD => osword(cpu, bus, ext, sound),
                V_FILE..=V_FSC => {
                    fs_call(cpu, bus, ext, n);
                    finish(cpu, ext);
                }
                _ => pass(cpu, ext, n),
            }
        }
        _ => {}
    }
}

fn wrch(cpu: &mut Cpu, ext: &mut Ext, sound: &mut crate::sound::SoundUnit) {
    let v = cpu.a;
    let act = if ext.modern.active { ext.modern.wrch(v) } else { ext.modern.watch_classic(v) };
    if ext.modern.beep {
        ext.modern.beep = false;
        let s = sound.synth.settings_mut(15);
        s.wave = Wave::Square;
        s.attack_cs = 1;
        s.release_cs = 3;
        sound.synth.queue(15, Note { freq: 880.0, volume: 0.6, dur_cs: 12 });
    }
    match act {
        WrchAction::Consume => {}
        WrchAction::Pass(b) => {
            // MOS must see the substituted byte, but OSWRCH preserves A for the caller:
            // the MOS WRCH routine restores A from its own stack copy, so substitute is safe.
            cpu.a = b;
            pass(cpu, ext, V_WRCH);
        }
    }
}

fn osbyte(cpu: &mut Cpu, ext: &mut Ext) {
    let a = cpu.a;
    if a == 0x85 && crate::modern::mode_info(cpu.x).is_some() {
        // screen base for modern modes: they keep their pixels outside BBC RAM,
        // the MOS sits in MODE 7 underneath, so HIMEM stays at &7C00
        cpu.x = 0x00;
        cpu.y = 0x7C;
        return;
    }
    if ext.modern.active {
        match a {
            0x86 => {
                cpu.x = ext.modern.cx as u8;
                cpu.y = ext.modern.cy as u8;
                return;
            }
            0x87 => {
                let m = &ext.modern;
                cpu.x = m.chars[m.cy * m.cols + m.cx];
                cpu.y = m.mode;
                return;
            }
            _ => {}
        }
    }
    pass(cpu, ext, V_BYTE);
}

fn osword(cpu: &mut Cpu, bus: &mut Bus, ext: &mut Ext, sound: &mut crate::sound::SoundUnit) {
    let blk = cpu.x as u16 | ((cpu.y as u16) << 8);
    match cpu.a {
        7 => {
            let chan = bus.peek16(blk);
            if chan & 0xF000 == 0x2000 {
                let voice = (chan & 15) as usize;
                if chan & 0x10 != 0 {
                    sound.synth.flush(voice);
                }
                let amp = bus.peek16(blk + 2) as i16;
                let pitch = bus.peek(blk + 4);
                let d = bus.peek(blk + 6);
                let vol = if amp <= 0 { (-amp).min(15) as f32 / 15.0 } else { 1.0 };
                let freq = if vol == 0.0 { 0.0 } else { bbc_pitch_to_hz(pitch) };
                let dur = if d == 255 { u32::MAX } else { d as u32 * 5 };
                sound.synth.queue(voice, Note { freq, volume: vol, dur_cs: dur });
                return;
            }
        }
        9 if ext.modern.active => {
            let x = bus.peek16(blk) as i16 as i32;
            let y = bus.peek16(blk + 2) as i16 as i32;
            bus.poke(blk + 4, ext.modern.point(x, y).unwrap_or(0xFF));
            return;
        }
        0x70 => {
            let voice = bus.peek(blk) as usize & 15;
            let wave = bus.peek(blk + 1);
            let vol = bus.peek(blk + 2) as f32 / 255.0;
            let pan = bus.peek(blk + 3) as i8 as f32 / 127.0;
            let freq = bus.peek16(blk + 4) as f32;
            let dur = bus.peek16(blk + 6);
            let (a, d, s, r) = (bus.peek(blk + 8), bus.peek(blk + 9), bus.peek(blk + 10), bus.peek(blk + 11));
            {
                let st = sound.synth.settings_mut(voice);
                if wave != 0xFF {
                    st.wave = Wave::from_u8(wave);
                }
                st.pan = pan;
                if a | d | s | r != 0 {
                    st.attack_cs = a as u16;
                    st.decay_cs = d as u16;
                    st.sustain = s as f32 / 255.0;
                    st.release_cs = r as u16;
                }
            }
            sound.synth.queue(voice, Note { freq, volume: vol, dur_cs: if dur == 0xFFFF { u32::MAX } else { dur as u32 } });
            return;
        }
        0x71 => {
            math64(bus, blk);
            return;
        }
        0x73 => {
            // copy len bytes between 32-bit addresses: src(4) dst(4) len(4)
            let src = bus.peek32(blk);
            let dst = bus.peek32(blk + 4);
            let len = bus.peek32(blk + 8).min(16 << 20);
            let tmp: Vec<u8> = (0..len).map(|i| bus.peek32a(src.wrapping_add(i))).collect();
            for (i, b) in tmp.into_iter().enumerate() {
                bus.poke32a(dst.wrapping_add(i as u32), b);
            }
            return;
        }
        0x72 => {
            let m = &ext.modern;
            bus.poke(blk, if m.active { m.mode } else { 0 });
            bus.poke16(blk + 1, m.w as u16);
            bus.poke16(blk + 3, m.h as u16);
            bus.poke(blk + 5, m.cols as u8);
            bus.poke(blk + 6, m.rows as u8);
            bus.poke(blk + 7, m.active as u8);
            return;
        }
        0x7D if ext.disc.is_some() => {
            let c = ext.disc.as_ref().unwrap().cycle(ext.cur_drive);
            bus.poke(blk, c);
            return;
        }
        0x7E if ext.disc.is_some() => {
            let n = ext.disc.as_ref().unwrap().total_sectors(ext.cur_drive) as u32 * 256;
            bus.poke32(blk, n);
            return;
        }
        0x7F if ext.disc.is_some() => {
            osword7f(bus, ext, blk);
            return;
        }
        _ => {}
    }
    pass(cpu, ext, V_WORD);
}

fn osword7f(bus: &mut Bus, ext: &mut Ext, blk: u16) {
    let drive = bus.peek(blk);
    let addr = bus.peek32(blk + 1);
    let np = bus.peek(blk + 5) as u16;
    let cmd = bus.peek(blk + 6) | 0x40;
    let p = |i: u16| bus.peek(blk + 7 + i);
    let res_at = blk + 7 + np;
    let disc = ext.disc.as_mut().unwrap();
    let mut result = 0u8;
    match cmd & 0x7F {
        0x53 | 0x57 | 0x4B | 0x4F | 0x5F => {
            let track = p(0) as usize;
            let sector = p(1) as usize;
            let count = (p(2) & 31) as usize;
            let size = 128usize << ((p(2) >> 5) & 7);
            let write = cmd & 0x7F == 0x4B || cmd & 0x7F == 0x4F;
            let verify = cmd & 0x7F == 0x5F;
            let mut a = addr;
            for i in 0..count {
                match disc.offset(drive, track, sector + i) {
                    Some(o) => {
                        let n = size.min(256);
                        if verify {
                        } else if write {
                            for k in 0..n {
                                disc.data[o + k] = bus.peek((a as u16).wrapping_add(k as u16));
                            }
                            disc.dirty = true;
                        } else {
                            for k in 0..n {
                                let v = disc.data[o + k];
                                bus.poke((a as u16).wrapping_add(k as u16), v);
                            }
                        }
                        a = a.wrapping_add(n as u32);
                    }
                    None => {
                        result = 0x18;
                        break;
                    }
                }
            }
            if write {
                disc.flush();
            }
        }
        0x5B => {
            // read ID: 4 bytes per sector
            let track = p(0);
            let count = (p(2) & 31) as u16;
            for i in 0..count {
                let o = (addr as u16).wrapping_add(i * 4);
                bus.poke(o, track);
                bus.poke(o + 1, 0);
                bus.poke(o + 2, i as u8);
                bus.poke(o + 3, 1);
            }
        }
        0x6C => result = 0x84 | if drive & 1 == 0 { 0x04 } else { 0x40 },
        0x7D => result = 0,
        _ => {}
    }
    bus.poke(res_at, result);
}

fn math64(bus: &mut Bus, blk: u16) {
    let op = bus.peek(blk);
    let rd = |bus: &Bus, o: u16| -> u64 { (0..8).fold(0u64, |acc, i| acc | ((bus.peek(blk + o + i) as u64) << (8 * i))) };
    let wr = |bus: &mut Bus, o: u16, v: u64| {
        for i in 0..8 {
            bus.poke(blk + o + i, (v >> (8 * i)) as u8);
        }
    };
    let a = rd(bus, 1);
    let b = rd(bus, 9);
    let (ia, ib) = (a as i64, b as i64);
    let (fa, fb) = (f64::from_bits(a), f64::from_bits(b));
    let mut status = 0u8;
    let res: Option<u64> = match op {
        0 => Some(ia.wrapping_add(ib) as u64),
        1 => Some(ia.wrapping_sub(ib) as u64),
        2 => Some(ia.wrapping_mul(ib) as u64),
        3 => if ib == 0 { status = 1; None } else { Some(ia.wrapping_div(ib) as u64) },
        4 => if ib == 0 { status = 1; None } else { Some(ia.wrapping_rem(ib) as u64) },
        5 => Some(a & b),
        6 => Some(a | b),
        7 => Some(a ^ b),
        8 => Some(a.wrapping_shl(b as u32)),
        9 => Some(a.wrapping_shr(b as u32)),
        10 => Some(ia.wrapping_neg() as u64),
        11 => if b == 0 { status = 1; None } else { Some(a / b) },
        12 => { status = match ia.cmp(&ib) { std::cmp::Ordering::Less => 0xFF, std::cmp::Ordering::Equal => 0, _ => 1 }; None }
        13 => Some(a.wrapping_mul(b)),
        16 => Some((fa + fb).to_bits()),
        17 => Some((fa - fb).to_bits()),
        18 => Some((fa * fb).to_bits()),
        19 => Some((fa / fb).to_bits()),
        20 => Some(fa.sqrt().to_bits()),
        21 => Some(fa.sin().to_bits()),
        22 => Some(fa.cos().to_bits()),
        23 => Some(fa.tan().to_bits()),
        24 => Some(fa.atan().to_bits()),
        25 => Some(fa.exp().to_bits()),
        26 => Some(fa.ln().to_bits()),
        27 => Some(fa.powf(fb).to_bits()),
        28 => Some((ia as f64).to_bits()),
        29 => Some(fa as i64 as u64),
        30 => { status = match fa.partial_cmp(&fb) { Some(std::cmp::Ordering::Less) => 0xFF, Some(std::cmp::Ordering::Equal) => 0, _ => 1 }; None }
        32 | 33 => {
            let s = if op == 32 { format!("{}", ia) } else { format!("{}", fa) };
            for (i, ch) in s.bytes().take(30).enumerate() {
                bus.poke(blk + 1 + i as u16, ch);
            }
            bus.poke(blk + 1 + s.len().min(30) as u16, 13);
            None
        }
        34 | 35 => {
            let s = bus.peek_str(blk + 1);
            if op == 34 {
                match s.trim().parse::<i64>() { Ok(v) => Some(v as u64), Err(_) => { status = 2; None } }
            } else {
                match s.trim().parse::<f64>() { Ok(v) => Some(v.to_bits()), Err(_) => { status = 2; None } }
            }
        }
        36 => Some((a as u32 as i32 as i64) as u64),
        _ => { status = 0xEE; None }
    };
    if let Some(v) = res {
        wr(bus, 1, v);
    }
    if op != 32 && op != 33 {
        bus.poke(blk + 17, status); // string results may run past offset 17
    }
}

// ---------------------------------------------------------------------------
// Services and * commands

fn cmd_line(bus: &Bus, ptr: u16) -> String {
    bus.peek_str(ptr)
}

/// Match a * command (case-insensitive, with optional '.' abbreviation). Returns the tail.
fn match_cmd<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let l = line.trim_start();
    let word_len = l.bytes().take_while(|c| c.is_ascii_alphabetic()).count();
    let word = &l[..word_len];
    if word.is_empty() {
        return None;
    }
    let rest = &l[word_len..];
    if word.eq_ignore_ascii_case(name) {
        return Some(rest.trim_start());
    }
    if rest.starts_with('.') && name.len() > word.len() && name[..word.len()].eq_ignore_ascii_case(word) {
        return Some(rest[1..].trim_start());
    }
    None
}

fn parse_nums(s: &str) -> Vec<i64> {
    s.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
        .filter_map(|t| {
            if let Some(h) = t.strip_prefix('&') { i64::from_str_radix(h, 16).ok() } else { t.parse().ok() }
        })
        .collect()
}

const HELP: &str = "Beebwright Modern 1.20\n  CPU [6502|GZ32|GZ64]\n  GZASM <file> [org]\n  GZREGS\n  Screen MODEs 16-19 (true colour)\n  HOST           use the disc folder\n  DISC           use the mounted image\n  MOUNT <file>   mount .ssd/.dsd\n  VOICE v,w,a,d,s,r,p\n  PLAY v <MML>   play a tune\n  HUSH           silence synth\n  MODES          list modern modes\n  ENHANCE [ON|OFF|G n|P n|S n]\n  STARWRIGHT     play Starwright\n  DOOM [wad]     Doom on the 65GZ064\n  QUIT\n";

fn service(cpu: &mut Cpu, bus: &mut Bus, ext: &mut Ext, sound: &mut crate::sound::SoundUnit, opts: &mut crate::machine::Options, quit: &mut bool) {
    let a = cpu.a;
    let ptr = bus.peek16(0xF2).wrapping_add(cpu.y as u16);
    match a {
        1 => {
            for n in [V_BYTE, V_WORD, V_WRCH] {
                claim(bus, ext, n);
            }
        }
        2 => {
            if opts.page_1900 && cpu.y < 0x19 {
                cpu.y = 0x19;
            }
        }
        3 => {
            claim_fs(bus, ext);
            let fs = if ext.use_disc() {
                let t = ext.disc.as_ref().unwrap().title(0);
                format!("Disc: {}", if t.is_empty() { "(untitled)".into() } else { t })
            } else {
                "Host folder".to_string()
            };
            ext.print(&format!("Beebwright Modern {} - {}\n", VERSION, fs));
            if cpu.y == 0 {
                // SHIFT-BREAK boot
                if ext.use_disc() {
                    let opt = ext.disc.as_ref().unwrap().boot_opt(0);
                    let cmd = match opt { 1 => "*LOAD !BOOT\r", 2 => "*RUN !BOOT\r", 3 => "*EXEC !BOOT\r", _ => "" };
                    ext.paste.extend(cmd.bytes());
                } else if ext.info('$', "!BOOT").is_some() {
                    ext.paste.extend(b"*EXEC !BOOT\r".iter().copied());
                }
            }
            cpu.a = 0;
        }
        4 => {
            let line = cmd_line(bus, ptr);
            if star_command(cpu, bus, ext, sound, opts, quit, &line) {
                cpu.a = 0;
            }
        }
        9 => {
            let line = cmd_line(bus, ptr);
            let t = line.trim();
            if t.is_empty() {
                ext.print("\nBeebwright Modern 1.20\n  MODERN\n");
            } else if match_cmd(t, "MODERN").is_some() {
                ext.print(&format!("\n{}", HELP));
                cpu.a = 0;
            }
        }
        0x12 => {
            if cpu.y == 4 {
                claim_fs(bus, ext);
                cpu.a = 0;
            }
        }
        _ => {}
    }
    finish(cpu, ext);
}

fn star_command(
    cpu: &mut Cpu,
    bus: &mut Bus,
    ext: &mut Ext,
    sound: &mut crate::sound::SoundUnit,
    opts: &mut crate::machine::Options,
    quit: &mut bool,
    line: &str,
) -> bool {
    if match_cmd(line, "HOST").is_some() {
        ext.fs_mode = FsMode::Host;
        select_fs(cpu, bus, ext);
        return true;
    }
    if match_cmd(line, "DISC").is_some() || match_cmd(line, "DISK").is_some() {
        if ext.disc.is_some() {
            ext.fs_mode = FsMode::Disc;
        }
        select_fs(cpu, bus, ext);
        return true;
    }
    if let Some(rest) = match_cmd(line, "MOUNT") {
        let name = rest.trim().trim_matches('"');
        let p = if Path::new(name).is_absolute() { PathBuf::from(name) } else { ext.host_dir.join(name) };
        let found = if p.exists() {
            Some(p)
        } else {
            ["ssd", "dsd"].iter().map(|e| p.with_extension(e)).find(|q| q.exists())
        };
        match found.map(|f| ext.mount(&f)) {
            Some(Ok(t)) => ext.print(&format!("Mounted {}\n", t)),
            _ => raise(cpu, bus, ext, 0xD6, "Image not found"),
        }
        return true;
    }
    if let Some(rest) = match_cmd(line, "VOICE") {
        let n = parse_nums(rest);
        if n.is_empty() {
            raise(cpu, bus, ext, 0xFE, "Syntax: VOICE v,wave,att,dec,sus,rel,pan");
            return true;
        }
        let v = n[0] as usize & 15;
        let s: &mut VoiceSettings = sound.synth.settings_mut(v);
        if let Some(&w) = n.get(1) { s.wave = Wave::from_u8(w as u8) }
        if let Some(&x) = n.get(2) { s.attack_cs = x.clamp(0, 1000) as u16 }
        if let Some(&x) = n.get(3) { s.decay_cs = x.clamp(0, 1000) as u16 }
        if let Some(&x) = n.get(4) { s.sustain = (x.clamp(0, 15) as f32) / 15.0 }
        if let Some(&x) = n.get(5) { s.release_cs = x.clamp(0, 1000) as u16 }
        if let Some(&x) = n.get(6) { s.pan = (x.clamp(-100, 100) as f32) / 100.0 }
        return true;
    }
    if let Some(rest) = match_cmd(line, "PLAY") {
        let rest = rest.trim();
        let dig = rest.bytes().take_while(|c| c.is_ascii_digit()).count();
        if dig == 0 {
            raise(cpu, bus, ext, 0xFE, "Syntax: PLAY v <MML>");
            return true;
        }
        let v: usize = rest[..dig].parse().unwrap_or(0);
        let mml = rest[dig..].trim_start_matches(|c: char| c == ',' || c.is_whitespace()).trim_matches('"');
        for n in parse_mml(mml) {
            sound.synth.queue(v & 15, n);
        }
        return true;
    }
    if match_cmd(line, "HUSH").is_some() {
        sound.synth.flush_all();
        return true;
    }
    if match_cmd(line, "MODES").is_some() {
        ext.print("Mode Size       Text   Colours\n16   640x480    80x30  16M\n17   800x600    100x37 16M\n18   1280x720   80x45  16M\n19   1920x1080  120x45 16M\n");
        return true;
    }
    if let Some(rest) = match_cmd(line, "ENHANCE") {
        let r = rest.trim().to_ascii_uppercase();
        let nums = parse_nums(&r[r.find(|c: char| c.is_ascii_digit()).unwrap_or(r.len())..]);
        let n = nums.first().copied().unwrap_or(0);
        if r.starts_with("ON") {
            opts.gfx = GfxMode::Smooth;
            opts.palette = PaletteMode::Vivid;
            opts.sound = SoundMode::Enhanced;
        } else if r.starts_with("OFF") {
            opts.gfx = GfxMode::Original;
            opts.palette = PaletteMode::Classic;
            opts.sound = SoundMode::Original;
        } else if r.starts_with('G') {
            opts.gfx = [GfxMode::Original, GfxMode::Sharp, GfxMode::Smooth, GfxMode::Crt, GfxMode::Glow][(n as usize).min(4)];
        } else if r.starts_with('P') {
            opts.palette = [PaletteMode::Classic, PaletteMode::Vivid, PaletteMode::Soft, PaletteMode::Custom][(n as usize).min(3)];
        } else if r.starts_with('S') {
            opts.sound = if n == 0 { SoundMode::Original } else { SoundMode::Enhanced };
        } else {
            ext.print(&format!(
                "Graphics: {}\nPalette:  {}\nSound:    {}\n",
                opts.gfx.name(),
                opts.palette.name(),
                if opts.sound == SoundMode::Enhanced { "Enhanced" } else { "Original" }
            ));
        }
        return true;
    }
    if let Some(rest) = match_cmd(line, "CPU") {
        let r = rest.trim().to_ascii_uppercase();
        let g = match r.as_str() {
            "" => None,
            "6502" | "0" => Some(0),
            "GZ32" | "65GZ032" | "32" => Some(32),
            "GZ64" | "65GZ064" | "64" => Some(64),
            _ => { raise(cpu, bus, ext, 0xFE, "Syntax: CPU 6502|GZ32|GZ64"); return true; }
        };
        if let Some(g) = g {
            cpu.gz = g;
            opts.cpu = g;
        }
        let name = match cpu.gz { 0 => "NMOS 6502", 32 => "65GZ032 (32-bit)", _ => "65GZ064 (64-bit)" };
        ext.print(&format!("CPU: {}\n", name));
        if cpu.gz != 0 {
            ext.print(&format!("Extended RAM: {}MB at &{:08X}\n", crate::machine::EXT_RAM_SIZE >> 20, crate::machine::EXT_RAM_BASE));
        }
        return true;
    }
    if match_cmd(line, "GZREGS").is_some() {
        let mut s = String::new();
        let names = ["R0/Ri", "R1/A ", "R2/X ", "R3/Y ", "R4/G ", "R5/J ", "R6/SP", "R7/PC"];
        for (i, n) in names.iter().enumerate() {
            let v = if i == 0 { cpu.r0_temp } else { cpu.reg(i) };
            if cpu.gz >= 64 { s.push_str(&format!("{} {:016X}\n", n, v)) } else { s.push_str(&format!("{} {:08X}\n", n, v as u32)) }
        }
        s.push_str(&format!("Flags {:04X}  M0 {:08X}  M1 {:08X}\n", cpu.flags16(), cpu.mmu[0], cpu.mmu[1]));
        ext.print(&s);
        return true;
    }
    if let Some(rest) = match_cmd(line, "GZASM") {
        let mut parts = rest.split_whitespace();
        let Some(fname) = parts.next() else {
            raise(cpu, bus, ext, 0xFE, "Syntax: GZASM <file> [org]");
            return true;
        };
        let org = parts.next().and_then(|t| {
            let t = t.trim_start_matches('&').trim_start_matches('$');
            u32::from_str_radix(t, 16).ok()
        });
        let fname = fname.trim_matches('"');
        let path = {
            let p = ext.host_dir.join(fname);
            if p.exists() { Some(p) } else { ["asm", "s", "txt"].iter().map(|e| ext.host_dir.join(format!("{}.{}", fname, e))).find(|p| p.exists()) }
        };
        let src = match path.and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(s) => s,
            None => {
                // fall back to the current filing system (disc image)
                let (d, n) = ext.parse_name(fname);
                match ext.load_file(d, &n) {
                    Some((data, _, _)) => String::from_utf8_lossy(&data).replace('\r', "\n"),
                    None => { raise(cpu, bus, ext, 0xD6, "Source not found"); return true; }
                }
            }
        };
        let res = crate::gzasm::assemble(&src, org.unwrap_or(0x2000));
        for e in res.errors.iter().take(8) {
            ext.print(&format!("{}\n", e));
        }
        if !res.errors.is_empty() {
            ext.print(&format!("{} error(s)\n", res.errors.len()));
            return true;
        }
        let mut total = 0;
        for (a, bytes) in &res.chunks {
            for (i, &b) in bytes.iter().enumerate() {
                bus.poke32a(a.wrapping_add(i as u32), b);
            }
            total += bytes.len();
            ext.print(&format!("&{:08X}-&{:08X} {} bytes\n", a, a + bytes.len() as u32, bytes.len()));
        }
        ext.print(&format!("Assembled {} bytes\n", total));
        if res.uses_gz && cpu.gz == 0 {
            ext.print("Uses 65GZ code: *CPU GZ32 or GZ64 first\n");
        }
        return true;
    }
    if match_cmd(line, "STARWRIGHT").is_some() || match_cmd(line, "SW").is_some() {
        let _ = (cpu, bus);
        let dir = ext.host_dir.clone();
        ext.game = Some(Box::new(crate::starwright::Game::new(&ext.mos_font, dir)));
        return true;
    }
    if let Some(rest) = match_cmd(line, "DOOM") {
        let _ = (cpu, bus);
        // *DOOM [wad name] picks the game when there's more than one WAD in the disc folder
        let wad = rest.trim().trim_matches('"').to_string();
        ext.doom_args = if wad.is_empty() {
            String::new()
        } else if wad.to_ascii_lowercase().ends_with(".wad") {
            format!("-iwad {wad}")
        } else {
            format!("-iwad {wad}.wad")
        };
        ext.start_doom = true;
        return true;
    }
    if match_cmd(line, "QUIT").is_some() {
        *quit = true;
        return true;
    }
    false
}

fn select_fs(cpu: &mut Cpu, bus: &mut Bus, ext: &mut Ext) {
    let _ = cpu;
    claim_fs(bus, ext);
}

// ---------------------------------------------------------------------------
// Filing system

fn file_handle(ext: &Ext, y: u8) -> Option<usize> {
    let i = y.wrapping_sub(0x11) as usize;
    if i < ext.files.len() && ext.files[i].is_some() { Some(i) } else { None }
}

fn fs_call(cpu: &mut Cpu, bus: &mut Bus, ext: &mut Ext, n: usize) {
    let xy = cpu.x as u16 | ((cpu.y as u16) << 8);
    match n {
        V_FILE => {
            let blk = xy;
            let name_s = bus.peek_str(bus.peek16(blk));
            let (dir, name) = ext.parse_name(&name_s);
            if name.is_empty() {
                raise(cpu, bus, ext, 0xCC, "Bad name");
                return;
            }
            match cpu.a {
                0x00 => {
                    let load = bus.peek32(blk + 2);
                    let exec = bus.peek32(blk + 6);
                    let start = bus.peek32(blk + 10);
                    let end = bus.peek32(blk + 14);
                    let len = end.wrapping_sub(start) as usize & 0xFFFF;
                    let data: Vec<u8> = (0..len).map(|i| bus.peek((start as u16).wrapping_add(i as u16))).collect();
                    if let Err((e, m)) = ext.save_file(dir, &name, &data, load, exec) {
                        raise(cpu, bus, ext, e, &m);
                        return;
                    }
                    bus.poke32(blk + 10, len as u32);
                    bus.poke32(blk + 14, 0);
                    cpu.a = 1;
                }
                0xFF => match ext.load_file(dir, &name) {
                    Some((data, load, exec)) => {
                        let addr = if bus.peek(blk + 6) == 0 { bus.peek32(blk + 2) } else { load };
                        for (i, &b) in data.iter().enumerate() {
                            bus.poke((addr as u16).wrapping_add(i as u16), b);
                        }
                        bus.poke32(blk + 2, load);
                        bus.poke32(blk + 6, exec);
                        bus.poke32(blk + 10, data.len() as u32);
                        bus.poke32(blk + 14, 0);
                        cpu.a = 1;
                    }
                    None => raise(cpu, bus, ext, 0xD6, "File not found"),
                },
                0x05 => match ext.info(dir, &name) {
                    Some((l, x, len, locked)) => {
                        bus.poke32(blk + 2, l);
                        bus.poke32(blk + 6, x);
                        bus.poke32(blk + 10, len);
                        bus.poke32(blk + 14, if locked { 0x0A } else { 0 });
                        cpu.a = 1;
                    }
                    None => cpu.a = 0,
                },
                0x06 => {
                    if let Some((l, x, len, _)) = ext.info(dir, &name) {
                        bus.poke32(blk + 2, l);
                        bus.poke32(blk + 6, x);
                        bus.poke32(blk + 10, len);
                        ext.delete_file(dir, &name);
                        cpu.a = 1;
                    } else {
                        cpu.a = 0;
                    }
                }
                0x01..=0x04 => {
                    if ext.info(dir, &name).is_some() {
                        let a = cpu.a;
                        let load = if a == 1 || a == 2 { Some(bus.peek32(blk + 2)) } else { None };
                        let exec = if a == 1 || a == 3 { Some(bus.peek32(blk + 6)) } else { None };
                        if load.is_some() || exec.is_some() {
                            ext.set_meta(dir, &name, load, exec);
                        }
                        cpu.a = 1;
                    } else {
                        cpu.a = 0;
                    }
                }
                0x07 => {
                    let load = bus.peek32(blk + 2);
                    let exec = bus.peek32(blk + 6);
                    let len = bus.peek32(blk + 14).wrapping_sub(bus.peek32(blk + 10)) as usize & 0xFFFF;
                    let _ = ext.save_file(dir, &name, &vec![0; len], load, exec);
                    cpu.a = 1;
                }
                _ => {}
            }
        }
        V_FIND => {
            if cpu.a == 0 {
                if cpu.y == 0 {
                    ext.close_all();
                } else if let Some(i) = file_handle(ext, cpu.y) {
                    ext.close(i);
                }
                return;
            }
            let name_s = bus.peek_str(xy);
            let (dir, name) = ext.parse_name(&name_s);
            let mode = cpu.a & 0xC0;
            let existing = ext.load_file(dir, &name);
            let (data, load, exec) = match (mode, existing) {
                (0x80, _) => (vec![], 0, 0),
                (_, Some(e)) => e,
                (_, None) => {
                    cpu.a = 0;
                    return;
                }
            };
            let Some(slot) = ext.files.iter().position(|f| f.is_none()) else {
                raise(cpu, bus, ext, 0xC0, "Too many open");
                return;
            };
            let modified = mode == 0x80;
            ext.files[slot] = Some(OpenFile { dir, name, data, ptr: 0, modified, load, exec });
            if modified {
                if let Some(f) = ext.files[slot].as_ref() {
                    let (d, n, l, x) = (f.dir, f.name.clone(), f.load, f.exec);
                    let _ = ext.save_file(d, &n, &[], l, x);
                }
            }
            cpu.a = 0x11 + slot as u8;
        }
        V_BGET => {
            let Some(i) = file_handle(ext, cpu.y) else {
                raise(cpu, bus, ext, 0xDE, "Channel");
                return;
            };
            let f = ext.files[i].as_mut().unwrap();
            if f.ptr >= f.data.len() {
                cpu.a = 0xFE;
                cpu.p |= C;
            } else {
                cpu.a = f.data[f.ptr];
                f.ptr += 1;
                cpu.p &= !C;
            }
        }
        V_BPUT => {
            let Some(i) = file_handle(ext, cpu.y) else {
                raise(cpu, bus, ext, 0xDE, "Channel");
                return;
            };
            let f = ext.files[i].as_mut().unwrap();
            if f.ptr >= f.data.len() {
                f.data.resize(f.ptr + 1, 0);
            }
            f.data[f.ptr] = cpu.a;
            f.ptr += 1;
            f.modified = true;
        }
        V_ARGS => {
            let zp = cpu.x as u16;
            if cpu.y == 0 {
                match cpu.a {
                    0 => cpu.a = 4,
                    1 => bus.poke32(zp, ext.cmd_tail),
                    0xFF => {
                        let n = ext.files.len();
                        for i in 0..n {
                            if let Some(f) = ext.files[i].as_mut() {
                                if f.modified {
                                    let (d, nm, data, l, x) = (f.dir, f.name.clone(), f.data.clone(), f.load, f.exec);
                                    f.modified = false;
                                    let _ = ext.save_file(d, &nm, &data, l, x);
                                }
                            }
                        }
                    }
                    _ => {}
                }
                return;
            }
            let Some(i) = file_handle(ext, cpu.y) else {
                raise(cpu, bus, ext, 0xDE, "Channel");
                return;
            };
            let f = ext.files[i].as_mut().unwrap();
            match cpu.a {
                0 => bus.poke32(zp, f.ptr as u32),
                1 => {
                    let p = bus.peek32(zp) as usize & 0xFFFFFF;
                    if p > f.data.len() {
                        f.data.resize(p, 0);
                        f.modified = true;
                    }
                    f.ptr = p;
                }
                2 => bus.poke32(zp, f.data.len() as u32),
                3 => {
                    let p = bus.peek32(zp) as usize & 0xFFFFFF;
                    f.data.resize(p, 0);
                    f.ptr = f.ptr.min(p);
                    f.modified = true;
                }
                _ => {}
            }
        }
        V_GBPB => gbpb(cpu, bus, ext, xy),
        V_FSC => fsc(cpu, bus, ext, xy),
        _ => {}
    }
}

fn gbpb(cpu: &mut Cpu, bus: &mut Bus, ext: &mut Ext, blk: u16) {
    let a = cpu.a;
    let addr = bus.peek32(blk + 1);
    let count = bus.peek32(blk + 5);
    match a {
        1..=4 => {
            let Some(i) = file_handle(ext, bus.peek(blk)) else {
                raise(cpu, bus, ext, 0xDE, "Channel");
                return;
            };
            let f = ext.files[i].as_mut().unwrap();
            if a == 1 || a == 3 {
                f.ptr = bus.peek32(blk + 9) as usize;
            }
            let mut done = 0u32;
            let mut addr16 = addr as u16;
            while done < count {
                if a <= 2 {
                    if f.ptr >= f.data.len() {
                        f.data.resize(f.ptr + 1, 0);
                    }
                    f.data[f.ptr] = bus.peek(addr16);
                    f.modified = true;
                } else {
                    if f.ptr >= f.data.len() {
                        break;
                    }
                    bus.poke(addr16, f.data[f.ptr]);
                }
                f.ptr += 1;
                addr16 = addr16.wrapping_add(1);
                done += 1;
            }
            let ptr = f.ptr as u32;
            bus.poke32(blk + 1, addr.wrapping_add(done));
            bus.poke32(blk + 5, count - done);
            bus.poke32(blk + 9, ptr);
            if done < count { cpu.p |= C } else { cpu.p &= !C }
            cpu.a = 0;
        }
        5 => {
            let title = if ext.use_disc() { ext.disc.as_ref().unwrap().title(ext.cur_drive) } else { "HOST".into() };
            let boot = if ext.use_disc() { ext.disc.as_ref().unwrap().boot_opt(ext.cur_drive) } else { 0 };
            let mut a16 = addr as u16;
            bus.poke(a16, title.len() as u8);
            for b in title.bytes() { a16 = a16.wrapping_add(1); bus.poke(a16, b); }
            bus.poke(a16.wrapping_add(1), boot);
            bus.poke(a16.wrapping_add(2), ext.cur_drive);
            cpu.p &= !C;
        }
        6 | 7 => {
            let a16 = addr as u16;
            bus.poke(a16, 1);
            bus.poke(a16 + 1, b'0' + ext.cur_drive);
            bus.poke(a16 + 2, 1);
            bus.poke(a16 + 3, ext.cur_dir as u8);
            cpu.p &= !C;
        }
        8 => {
            let names: Vec<String> = ext.list().into_iter().filter(|e| e.0 == ext.cur_dir).map(|e| e.1).collect();
            let start = bus.peek32(blk + 9) as usize;
            let mut a16 = addr as u16;
            let mut n = 0u32;
            let mut idx = start;
            while n < count && idx < names.len() {
                let nm = &names[idx];
                bus.poke(a16, nm.len() as u8);
                for b in nm.bytes() { a16 = a16.wrapping_add(1); bus.poke(a16, b); }
                a16 = a16.wrapping_add(1);
                n += 1;
                idx += 1;
            }
            bus.poke32(blk + 5, count - n);
            bus.poke32(blk + 9, idx as u32);
            if n < count { cpu.p |= C } else { cpu.p &= !C }
        }
        _ => {}
    }
}

fn fsc(cpu: &mut Cpu, bus: &mut Bus, ext: &mut Ext, xy: u16) {
    match cpu.a {
        0 => {
            if cpu.x == 4 {
                if let Some(d) = ext.disc.as_mut() {
                    d.set_boot_opt(ext.cur_drive, cpu.y);
                    d.flush();
                }
            }
        }
        1 => {
            cpu.x = match file_handle(ext, cpu.x) {
                Some(i) => {
                    let f = ext.files[i].as_ref().unwrap();
                    if f.ptr >= f.data.len() { 0xFF } else { 0 }
                }
                None => 0,
            };
        }
        2 | 4 => run_file(cpu, bus, ext, xy, false),
        3 => {
            let line = bus.peek_str(xy);
            fs_command(cpu, bus, ext, xy, &line);
        }
        5 => catalogue(ext),
        6 => {
            ext.close_all();
            ext.fs_active = false;
        }
        7 => {
            cpu.x = 0x11;
            cpu.y = 0x1F;
        }
        _ => {}
    }
}

fn run_file(cpu: &mut Cpu, bus: &mut Bus, ext: &mut Ext, xy: u16, from_unknown: bool) {
    let line = bus.peek_str(xy);
    let lt = line.trim_start();
    let skip = line.len() - lt.len();
    let nlen = lt.find(' ').unwrap_or(lt.len());
    let fname = &lt[..nlen];
    let tail_off = skip + nlen + lt[nlen..].len() - lt[nlen..].trim_start().len();
    let (dir, name) = ext.parse_name(fname);
    let found = ext.load_file(dir, &name).or_else(|| if dir != 'L' { None } else { None });
    match found {
        Some((data, load, exec)) => {
            for (i, &b) in data.iter().enumerate() {
                bus.poke((load as u16).wrapping_add(i as u16), b);
            }
            ext.cmd_tail = xy.wrapping_add(tail_off as u16) as u32;
            cpu.pc = exec as u16;
        }
        None => {
            if from_unknown {
                raise(cpu, bus, ext, 0xFE, "Bad command");
            } else {
                raise(cpu, bus, ext, 0xD6, "File not found");
            }
        }
    }
}

fn fmt_info(e: &(char, String, u32, u32, u32, bool)) -> String {
    format!(
        "{}.{:<7} {} {:06X} {:06X} {:06X}\n",
        e.0,
        e.1,
        if e.5 { "L" } else { " " },
        e.2 & 0xFFFFFF,
        e.3 & 0xFFFFFF,
        e.4
    )
}

fn fs_command(cpu: &mut Cpu, bus: &mut Bus, ext: &mut Ext, xy: u16, line: &str) {
    if let Some(rest) = match_cmd(line, "DELETE") {
        let (d, n) = ext.parse_name(rest);
        if !ext.delete_file(d, &n) {
            raise(cpu, bus, ext, 0xD6, "File not found");
        }
        return;
    }
    if let Some(rest) = match_cmd(line, "INFO") {
        let pat = rest.trim();
        let all = pat.is_empty() || pat.contains('*');
        let (d, n) = ext.parse_name(pat);
        let list = ext.list();
        let mut any = false;
        for e in list.iter().filter(|e| all || (e.0.eq_ignore_ascii_case(&d) && e.1.eq_ignore_ascii_case(&n))) {
            ext.print(&fmt_info(e));
            any = true;
        }
        if !any {
            raise(cpu, bus, ext, 0xD6, "File not found");
        }
        return;
    }
    if match_cmd(line, "EX").is_some() {
        for e in ext.list() {
            ext.print(&fmt_info(&e));
        }
        return;
    }
    if let Some(rest) = match_cmd(line, "DIR") {
        let r = rest.trim();
        let r = if r.len() >= 3 && r.starts_with(':') { let d = r.as_bytes()[1]; ext.cur_drive = d.wrapping_sub(b'0') & 3; &r[3..] } else { r };
        if let Some(c) = r.chars().next() {
            ext.cur_dir = c;
        }
        return;
    }
    if let Some(rest) = match_cmd(line, "DRIVE") {
        if let Some(c) = rest.trim().bytes().next() {
            ext.cur_drive = c.wrapping_sub(b'0') & 3;
        }
        return;
    }
    if match_cmd(line, "ACCESS").is_some() || match_cmd(line, "TITLE").is_some() || match_cmd(line, "LIB").is_some() {
        return;
    }
    if let Some(rest) = match_cmd(line, "RENAME") {
        let parts: Vec<&str> = rest.split_whitespace().collect();
        if parts.len() == 2 {
            let (d1, n1) = ext.parse_name(parts[0]);
            let (d2, n2) = ext.parse_name(parts[1]);
            if let Some((data, l, x)) = ext.load_file(d1, &n1) {
                if ext.save_file(d2, &n2, &data, l, x).is_ok() {
                    ext.delete_file(d1, &n1);
                }
                return;
            }
        }
        raise(cpu, bus, ext, 0xD6, "File not found");
        return;
    }
    // otherwise: *name runs a file
    run_file(cpu, bus, ext, xy, true);
}

fn catalogue(ext: &mut Ext) {
    let (title, cyc, boot) = if ext.use_disc() {
        let d = ext.disc.as_ref().unwrap();
        (d.title(ext.cur_drive), format!(" ({:02})", d.cycle(ext.cur_drive)), d.boot_opt(ext.cur_drive))
    } else {
        ("Host folder".to_string(), String::new(), 0)
    };
    let opt = ["off", "LOAD", "RUN", "EXEC"][boot as usize & 3];
    let mut s = format!("{}{}\nDrive {}            Option {} ({})\nDir. :{}.{}          Lib. :0.$\n\n", title, cyc, ext.cur_drive, boot, opt, ext.cur_drive, ext.cur_dir);
    let mut list = ext.list();
    list.sort_by_key(|e| (e.0 != ext.cur_dir, e.0, e.1.to_ascii_uppercase()));
    for (i, e) in list.iter().enumerate() {
        let n = if e.0 == ext.cur_dir { format!("  {}", e.1) } else { format!("{}.{}", e.0, e.1) };
        let n = format!("{:<10}{}", n, if e.5 { "L" } else { " " });
        if i % 2 == 0 {
            s.push_str(&format!("  {:<18}", n));
        } else {
            s.push_str(&format!("{}\n", n));
        }
    }
    if list.len() % 2 == 1 {
        s.push('\n');
    }
    ext.print(&s);
}

pub fn _unused(_: SoundMode) {}
