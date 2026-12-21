//! A small MUS (Doom music format) player with its own simple synthesiser:
//! tone instruments get a soft square/saw mix with an envelope, percussion gets
//! filtered noise. Plays whatever music lumps the WAD contains.

#[derive(Default)]
pub struct MusPlayer {
    song: Vec<u8>,
    score: usize,
    pos: usize,
    playing: bool,
    paused: bool,
    looping: bool,
    volume: f32,
    wait: f64, // seconds until the next event
    chans: [Chan; 16],
    voices: Vec<Voice>,
    noise: u32,
}

#[derive(Default, Clone, Copy)]
struct Chan {
    vol: f32,
    pan: f32,
    bend: f32,
    instr: u8,
    last_vel: u8,
}

struct Voice {
    chan: u8,
    note: u8,
    freq: f64,
    phase: f64,
    amp: f32,
    env: f32,
    released: bool,
    perc: bool,
    lp: f32,
}

impl MusPlayer {
    /// SYS_MUSIC: register, play, stop, volume, pause, resume, playing
    pub fn command(&mut self, op: u32, b: u32, c: u32, ram: &[u8]) -> u32 {
        match op {
            0 => {
                if let Some(s) = crate::doomhost::slice(ram, b, c) {
                    if s.len() > 16 && &s[0..4] == b"MUS\x1A" {
                        self.song = s.to_vec();
                        self.score = u16::from_le_bytes([s[6], s[7]]) as usize;
                        return 1;
                    }
                }
                0
            }
            1 => {
                if !self.song.is_empty() {
                    self.pos = self.score;
                    self.playing = true;
                    self.paused = false;
                    self.looping = c != 0;
                    self.wait = 0.0;
                    self.voices.clear();
                    for ch in self.chans.iter_mut() {
                        *ch = Chan { vol: 100.0 / 127.0, pan: 0.5, bend: 0.0, instr: 0, last_vel: 100 };
                    }
                }
                0
            }
            2 => { self.playing = false; self.voices.clear(); 0 }
            3 => { self.volume = b as f32 / 127.0; 0 }
            4 => { self.paused = true; 0 }
            5 => { self.paused = false; 0 }
            6 => self.playing as u32,
            _ => 0,
        }
    }

    fn byte(&mut self) -> u8 {
        let v = self.song.get(self.pos).copied().unwrap_or(0x60);
        self.pos += 1;
        v
    }

    fn events(&mut self) {
        loop {
            if self.pos >= self.song.len() {
                self.finish();
                return;
            }
            let ev = self.byte();
            let ch = (ev & 15) as usize;
            match (ev >> 4) & 7 {
                0 => {
                    let note = self.byte() & 127;
                    for v in self.voices.iter_mut().filter(|v| v.chan as usize == ch && v.note == note) {
                        v.released = true;
                    }
                }
                1 => {
                    let n = self.byte();
                    let note = n & 127;
                    if n & 128 != 0 {
                        self.chans[ch].last_vel = self.byte() & 127;
                    }
                    let perc = ch == 15;
                    let freq = 440.0 * 2f64.powf((note as f64 - 69.0) / 12.0);
                    let amp = self.chans[ch].last_vel as f32 / 127.0;
                    if self.voices.len() > 24 {
                        self.voices.remove(0);
                    }
                    self.voices.push(Voice { chan: ch as u8, note, freq, phase: 0.0, amp, env: 0.0, released: false, perc, lp: 0.0 });
                }
                2 => {
                    let b = self.byte();
                    self.chans[ch].bend = (b as f32 - 128.0) / 64.0; // +/- 2 semitones
                }
                3 => { self.byte(); }
                4 => {
                    let (ctl, val) = (self.byte(), self.byte() & 127);
                    match ctl {
                        0 => self.chans[ch].instr = val,
                        3 => self.chans[ch].vol = val as f32 / 127.0,
                        4 => self.chans[ch].pan = val as f32 / 127.0,
                        _ => {}
                    }
                }
                6 => {
                    self.finish();
                    return;
                }
                _ => { self.byte(); }
            }
            if ev & 0x80 != 0 {
                let mut t = 0u32;
                loop {
                    let b = self.byte();
                    t = t * 128 + (b & 127) as u32;
                    if b & 128 == 0 { break }
                }
                self.wait += t as f64 / 140.0;
                return;
            }
        }
    }

    fn finish(&mut self) {
        if self.looping {
            self.pos = self.score;
        } else {
            self.playing = false;
        }
    }

    /// Mix music into `out` (interleaved stereo) over its last `n` frames.
    pub fn mix(&mut self, out: &mut [f32], n: usize, sr: f64) {
        if !self.playing || self.paused || self.song.is_empty() {
            return;
        }
        let base = out.len() - 2 * n;
        let gain = 0.12 * self.volume.max(0.0);
        for i in 0..n {
            let mut guard = 0;
            while self.wait <= 0.0 && self.playing && guard < 256 {
                self.events();
                guard += 1;
            }
            if !self.playing { return }
            self.wait -= 1.0 / sr;
            let (mut l, mut r) = (0.0f32, 0.0f32);
            for v in self.voices.iter_mut() {
                let c = self.chans[v.chan as usize];
                // envelope: quick attack, gentle decay to sustain, release on note off
                if v.released {
                    v.env -= 8.0 / sr as f32;
                } else if v.env < 1.0 {
                    v.env = (v.env + 400.0 / sr as f32).min(1.0);
                }
                let s = if v.perc {
                    self.noise ^= self.noise << 13;
                    self.noise ^= self.noise >> 17;
                    self.noise ^= self.noise << 5;
                    if self.noise == 0 { self.noise = 1 }
                    let w = (self.noise & 0xFFFF) as f32 / 32768.0 - 1.0;
                    v.lp += (w - v.lp) * (0.15 + (v.note as f32 - 35.0).max(0.0) * 0.015).min(0.9);
                    if !v.released { v.env -= 30.0 / sr as f32; if v.env <= 0.0 { v.released = true } }
                    v.lp * 1.6
                } else {
                    let f = v.freq * 2f64.powf(c.bend as f64 / 12.0);
                    v.phase = (v.phase + f / sr).fract();
                    let p = v.phase as f32;
                    let sq = if p < 0.5 { 0.6 } else { -0.6 };
                    let saw = 2.0 * p - 1.0;
                    // brighter for organs/leads/guitars, rounder for pianos and pads
                    let bright = match c.instr { 16..=39 => 0.7, 80..=95 => 0.8, _ => 0.35 };
                    sq * (1.0 - bright) + saw * bright * 0.7
                };
                let a = s * v.amp * v.env.max(0.0) * c.vol * gain;
                l += a * (1.0 - c.pan);
                r += a * c.pan;
            }
            self.voices.retain(|v| !(v.released && v.env <= 0.0));
            out[base + 2 * i] += l;
            out[base + 2 * i + 1] += r;
        }
    }
}
