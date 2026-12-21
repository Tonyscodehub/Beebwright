//! Host side of Doom running on the 65GZ064: the services the translated program reaches
//! through host trap &60 (files, timer, video, keyboard, sound effects, and music).
//!
//! The Doom engine itself is id Software's GPL source (via doomgeneric), compiled for RISC-V
//! and translated to 65GZ064 code by `rvgz`; it lives in `DOOM.ELF` in the disc folder.
//! Game data is the player's own WAD file (DOOM.WAD, DOOM2.WAD, DOOM1.WAD, or Freedoom).

use crate::rvgz::REGS;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::Instant;

pub const W: usize = 320;
pub const H: usize = 200;

const SYS_EXIT: u32 = 1;
const SYS_WRITE: u32 = 2;
const SYS_OPEN: u32 = 3;
const SYS_READ: u32 = 4;
const SYS_FWRITE: u32 = 5;
const SYS_SEEK: u32 = 6;
const SYS_CLOSE: u32 = 7;
const SYS_TICKS: u32 = 8;
const SYS_PRESENT: u32 = 9;
const SYS_GETKEY: u32 = 10;
const SYS_SLEEP: u32 = 11;
const SYS_SFX_PLAY: u32 = 12;
const SYS_SFX_STOP: u32 = 13;
const SYS_SFX_PLAYING: u32 = 14;
const SYS_REMOVE: u32 = 15;
const SYS_RENAME: u32 = 16;
const SYS_SFX_UPDATE: u32 = 17;
const SYS_MUSIC: u32 = 18;
const SYS_ARGS: u32 = 19;
const SYS_MOUSE: u32 = 20;

struct Channel {
    data: Vec<u8>,
    pos: f64,
    step: f64,
    vol: f32,
    sep: f32,
}

pub struct DoomHost {
    dir: PathBuf,
    files: Vec<Option<File>>,
    pub fb: Vec<u32>,
    pub frames: u64,
    /// set when the program sleeps or presents a frame: ends this emulated frame's work
    pub yielded: bool,
    pub exit: Option<i32>,
    pub log: String,
    keys: VecDeque<i32>,
    prev_keys: [[bool; 10]; 8],
    start: Instant,
    /// deterministic clock for tests: time only passes when the program sleeps
    pub lockstep: bool,
    vms: u64,
    channels: Vec<Option<Channel>>,
    pub music: crate::musplay::MusPlayer,
    pub instructions: u64,
    /// tests: save every Nth presented frame as PPM into this folder
    pub capture: Option<(PathBuf, u64)>,
    /// command line passed to the engine, e.g. "-iwad doom2.wad"
    pub args: String,
    /// mouse movement not yet passed to the game, and button state (bit 0 left, 1 right, 2 middle)
    pub mouse_dx: f32,
    pub mouse_buttons: u32,
    sent_buttons: u32,
}

/// BBC key matrix code -> Doom key code
fn doom_key(code: u8) -> Option<i32> {
    let letters = [
        (0x41, 'a'), (0x64, 'b'), (0x52, 'c'), (0x32, 'd'), (0x22, 'e'), (0x43, 'f'), (0x53, 'g'), (0x54, 'h'),
        (0x25, 'i'), (0x45, 'j'), (0x46, 'k'), (0x56, 'l'), (0x65, 'm'), (0x55, 'n'), (0x36, 'o'), (0x37, 'p'),
        (0x10, 'q'), (0x33, 'r'), (0x51, 's'), (0x23, 't'), (0x35, 'u'), (0x63, 'v'), (0x21, 'w'), (0x42, 'x'),
        (0x44, 'y'), (0x61, 'z'), (0x27, '0'), (0x30, '1'), (0x31, '2'), (0x11, '3'), (0x12, '4'), (0x13, '5'),
        (0x34, '6'), (0x24, '7'), (0x15, '8'), (0x26, '9'),
    ];
    if let Some(&(_, c)) = letters.iter().find(|(k, _)| *k == code) {
        return Some(c as i32);
    }
    Some(match code {
        0x39 => 0xAD, // up
        0x29 => 0xAF, // down
        0x19 => 0xAC, // left
        0x79 => 0xAE, // right
        0x01 => 0x80 + 0x1D, // CTRL: fire
        0x00 => 0x80 + 0x36, // SHIFT: run
        0x40 => 0x80 + 0x38, // CAPS LOCK: strafe modifier (Alt)
        0x62 => b'e' as i32, // SPACE: use / open, like E
        0x66 => b',' as i32, // , strafe left
        0x67 => b'.' as i32, // . strafe right
        0x49 => 13,          // RETURN
        0x70 => 27,          // ESCAPE: menu
        0x60 => 9,           // TAB: map
        0x59 => 0x7F,        // DELETE: backspace
        0x17 => b'-' as i32, // map zoom out
        0x57 => b'=' as i32, // ; key: map zoom in
        0x69 => 0xFF,        // COPY: pause
        0x71 => 0x80 + 0x3B, // f1..f9 -> F1..F9
        0x72 => 0x80 + 0x3C,
        0x73 => 0x80 + 0x3D,
        0x14 => 0x80 + 0x3E,
        0x74 => 0x80 + 0x3F,
        0x75 => 0x80 + 0x40,
        0x16 => 0x80 + 0x41,
        0x76 => 0x80 + 0x42,
        0x77 => 0x80 + 0x43,
        0x20 => 0x80 + 0x44, // f0 -> F10
        _ => return None,
    })
}

impl DoomHost {
    pub fn new(dir: PathBuf, lockstep: bool) -> Self {
        let mut files = Vec::new();
        files.resize_with(64, || None);
        DoomHost {
            dir,
            files,
            fb: vec![0; W * H],
            frames: 0,
            yielded: false,
            exit: None,
            log: String::new(),
            keys: VecDeque::new(),
            prev_keys: [[false; 10]; 8],
            start: Instant::now(),
            lockstep,
            vms: 0,
            channels: (0..16).map(|_| None).collect(),
            music: crate::musplay::MusPlayer::default(),
            instructions: 0,
            capture: None,
            args: String::new(),
            mouse_dx: 0.0,
            mouse_buttons: 0,
            sent_buttons: 0,
        }
    }

    /// Turn BBC keyboard matrix changes into Doom key events.
    pub fn update_keys(&mut self, keys: &[[bool; 10]; 8]) {
        for row in 0..8 {
            for col in 0..10 {
                let (now, was) = (keys[row][col], self.prev_keys[row][col]);
                if now != was {
                    if let Some(k) = doom_key(((row << 4) | col) as u8) {
                        self.keys.push_back(k | if now { 0x100 } else { 0 });
                    }
                }
            }
        }
        self.prev_keys = *keys;
    }

    /// Queue a key press and release directly (tests, frontends).
    pub fn press(&mut self, doom_key: i32, down: bool) {
        self.keys.push_back(doom_key | if down { 0x100 } else { 0 });
    }

    pub fn ticks(&self) -> u64 {
        if self.lockstep { self.vms } else { self.start.elapsed().as_millis() as u64 }
    }

    fn path(&self, ram: &[u8], p: u32) -> PathBuf {
        let s = cstr(ram, p);
        let name = s.rsplit(['/', '\\']).next().unwrap_or(&s).to_string();
        // match case-insensitively, so DOOM.WAD and doom.wad both work
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().eq_ignore_ascii_case(&name) {
                    return e.path();
                }
            }
        }
        self.dir.join(name)
    }

    /// Handle one host call. `ram` is the 65GZ extended RAM (base &10000).
    pub fn syscall(&mut self, ram: &mut [u8], sample_rate: f64) {
        let rg = |ram: &[u8], n: usize| rd32(ram, REGS + 4 * n as u32);
        if let Ok(path) = std::env::var("REGDUMP") {
            use std::io::Write as _;
            let mut f = std::fs::OpenOptions::new().append(true).create(true).open(path).unwrap();
            let mut b = vec![0u8; 4];
            for k in 0..32 { b.extend_from_slice(&rg(ram, k).to_le_bytes()) }
            let _ = f.write_all(&b);
        }
        let (n, a, b, c) = (rg(ram, 17), rg(ram, 10), rg(ram, 11), rg(ram, 12));
        let (d, e, f) = (rg(ram, 13), rg(ram, 14), rg(ram, 15));
        let ret: u32 = match n {
            SYS_EXIT => {
                self.exit = Some(a as i32);
                self.yielded = true;
                0
            }
            SYS_WRITE => {
                if let Some(s) = slice(ram, b, c) {
                    self.log.push_str(&String::from_utf8_lossy(s));
                    if self.log.len() > 64 * 1024 {
                        let cut = self.log.len() - 32 * 1024;
                        self.log.drain(..cut);
                    }
                }
                c
            }
            SYS_OPEN => {
                let path = self.path(ram, a);
                let r = if b & 1 != 0 {
                    OpenOptions::new().write(true).create(true).truncate(true).read(b & 4 != 0).open(&path)
                } else if b & 2 != 0 {
                    OpenOptions::new().append(true).create(true).open(&path)
                } else {
                    File::open(&path)
                };
                match r {
                    Ok(f) => match (3..self.files.len()).find(|&i| self.files[i].is_none()) {
                        Some(i) => { self.files[i] = Some(f); i as u32 }
                        None => u32::MAX,
                    },
                    Err(_) => u32::MAX,
                }
            }
            SYS_READ => match (self.files.get_mut(a as usize).and_then(|f| f.as_mut()), slice_mut(ram, b, c)) {
                (Some(f), Some(buf)) => {
                    let mut got = 0;
                    while got < buf.len() {
                        match f.read(&mut buf[got..]) {
                            Ok(0) | Err(_) => break,
                            Ok(k) => got += k,
                        }
                    }
                    got as u32
                }
                _ => u32::MAX,
            },
            SYS_FWRITE => match (self.files.get_mut(a as usize).and_then(|f| f.as_mut()), slice(ram, b, c)) {
                (Some(f), Some(buf)) => f.write_all(buf).map(|_| c).unwrap_or(u32::MAX),
                _ => u32::MAX,
            },
            SYS_SEEK => match self.files.get_mut(a as usize).and_then(|f| f.as_mut()) {
                Some(f) => {
                    let pos = match c { 0 => SeekFrom::Start(b as u64), 1 => SeekFrom::Current(b as i32 as i64), _ => SeekFrom::End(b as i32 as i64) };
                    f.seek(pos).map(|p| p as u32).unwrap_or(u32::MAX)
                }
                None => u32::MAX,
            },
            SYS_CLOSE => {
                if let Some(f) = self.files.get_mut(a as usize) { *f = None }
                0
            }
            SYS_TICKS => self.ticks() as u32,
            SYS_PRESENT => {
                if b as usize == W && c as usize == H {
                    if let Some(s) = slice(ram, a, (W * H * 4) as u32) {
                        for (i, px) in s.chunks_exact(4).enumerate() {
                            self.fb[i] = u32::from_le_bytes([px[0], px[1], px[2], 0]);
                        }
                    }
                }
                self.frames += 1;
                if let Some((dir, every)) = &self.capture {
                    if self.frames % every == 0 {
                        let mut out = format!("P6 {W} {H} 255\n").into_bytes();
                        for p in &self.fb {
                            out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                        }
                        let _ = std::fs::write(dir.join(format!("f{:05}.ppm", self.frames)), out);
                    }
                }
                0
            }
            SYS_GETKEY => self.keys.pop_front().map(|k| k as u32).unwrap_or(u32::MAX),
            SYS_SLEEP => {
                if self.lockstep { self.vms += a.max(1) as u64 }
                self.yielded = true;
                0
            }
            SYS_SFX_PLAY => {
                if let (Some(ch), Some(data)) = (self.channels.get_mut(a as usize), slice(ram, b, c)) {
                    *ch = Some(Channel {
                        data: data.to_vec(),
                        pos: 0.0,
                        step: d as f64 / sample_rate,
                        vol: e as f32 / 127.0,
                        sep: f as f32 / 255.0,
                    });
                }
                0
            }
            SYS_SFX_STOP => {
                if let Some(ch) = self.channels.get_mut(a as usize) { *ch = None }
                0
            }
            SYS_SFX_PLAYING => self.channels.get(a as usize).map_or(0, |c| c.is_some() as u32),
            SYS_SFX_UPDATE => {
                if let Some(Some(ch)) = self.channels.get_mut(a as usize) {
                    ch.vol = b as f32 / 127.0;
                    ch.sep = c as f32 / 255.0;
                }
                0
            }
            SYS_REMOVE => std::fs::remove_file(self.path(ram, a)).map(|_| 0).unwrap_or(u32::MAX),
            SYS_RENAME => std::fs::rename(self.path(ram, a), self.path(ram, b)).map(|_| 0).unwrap_or(u32::MAX),
            SYS_MUSIC => self.music.command(a, b, c, ram),
            SYS_MOUSE => {
                // movement turns; vertical movement isn't passed on (keys walk)
                let dx = self.mouse_dx.round() as i32;
                if dx == 0 && self.mouse_buttons == self.sent_buttons {
                    u32::MAX
                } else {
                    self.mouse_dx -= dx as f32;
                    self.sent_buttons = self.mouse_buttons;
                    if let Some(buf) = slice_mut(ram, a, 8) {
                        buf[0..4].copy_from_slice(&dx.to_le_bytes());
                        buf[4..8].copy_from_slice(&0i32.to_le_bytes());
                    }
                    self.mouse_buttons
                }
            }
            SYS_ARGS => {
                let bytes = self.args.as_bytes();
                let n = bytes.len().min(b as usize);
                if let Some(buf) = slice_mut(ram, a, n as u32 + 1) {
                    buf[..n].copy_from_slice(&bytes[..n]);
                    buf[n] = 0;
                }
                n as u32
            }
            _ => u32::MAX,
        };
        wr32(ram, REGS + 40, ret);
    }

    /// Mix the sound effects into `out` (interleaved stereo) over its last `n` frames.
    pub fn mix(&mut self, out: &mut [f32], n: usize) {
        let base = out.len() - 2 * n;
        for slot in self.channels.iter_mut() {
            let Some(ch) = slot else { continue };
            let (gl, gr) = (ch.vol * (1.0 - ch.sep) * 0.5, ch.vol * ch.sep * 0.5);
            let mut done = false;
            for i in 0..n {
                let k = ch.pos as usize;
                if k >= ch.data.len() {
                    done = true;
                    break;
                }
                let s = (ch.data[k] as f32 - 128.0) / 128.0;
                out[base + 2 * i] += s * gl;
                out[base + 2 * i + 1] += s * gr;
                ch.pos += ch.step;
            }
            if done {
                *slot = None;
            }
        }
    }
}

fn rd32(ram: &[u8], a: u32) -> u32 {
    let o = (a - crate::machine::EXT_RAM_BASE) as usize;
    u32::from_le_bytes([ram[o], ram[o + 1], ram[o + 2], ram[o + 3]])
}
fn wr32(ram: &mut [u8], a: u32, v: u32) {
    let o = (a - crate::machine::EXT_RAM_BASE) as usize;
    ram[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
pub fn slice(ram: &[u8], a: u32, n: u32) -> Option<&[u8]> {
    let o = a.checked_sub(crate::machine::EXT_RAM_BASE)? as usize;
    ram.get(o..o + n as usize)
}
fn slice_mut(ram: &mut [u8], a: u32, n: u32) -> Option<&mut [u8]> {
    let o = a.checked_sub(crate::machine::EXT_RAM_BASE)? as usize;
    ram.get_mut(o..o + n as usize)
}
fn cstr(ram: &[u8], a: u32) -> String {
    let mut s = String::new();
    let Some(o) = a.checked_sub(crate::machine::EXT_RAM_BASE) else { return s };
    for &c in ram.iter().skip(o as usize).take(260) {
        if c == 0 { break }
        s.push(c as char);
    }
    s
}
