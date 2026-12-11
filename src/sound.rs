//! SN76489 (original and enhanced renderers) plus the Modern Synth (16 voices).

use std::collections::VecDeque;
use std::f32::consts::PI;

pub const SN_CLOCK: f64 = 4_000_000.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SoundMode {
    Original,
    Enhanced,
}

#[derive(Clone)]
pub struct Sn76489 {
    period: [u16; 4],
    att: [u8; 4],
    latch: usize,
    lfsr: u16,
    phase: [f64; 3],
    noise_phase: f64,
    noise_out: f32,
    // enhanced state
    amp_smooth: [f32; 4],
    chorus_phase: [f64; 3],
    lp: [f32; 2],
    noise_lp: f32,
}

fn vol_table(att: u8) -> f32 {
    if att >= 15 { 0.0 } else { 10f32.powf(-(att as f32) * 2.0 / 20.0) }
}

/// PolyBLEP correction for band-limited square waves
fn poly_blep(t: f64, dt: f64) -> f64 {
    if t < dt {
        let t = t / dt;
        t + t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

impl Default for Sn76489 {
    fn default() -> Self {
        Sn76489 {
            period: [0x3FF; 4],
            att: [15; 4],
            latch: 0,
            lfsr: 0x4000,
            phase: [0.0; 3],
            noise_phase: 0.0,
            noise_out: 0.0,
            amp_smooth: [0.0; 4],
            chorus_phase: [0.0; 3],
            lp: [0.0; 2],
            noise_lp: 0.0,
        }
    }
}

impl Sn76489 {
    pub fn write(&mut self, v: u8) {
        if v & 0x80 != 0 {
            self.latch = ((v >> 4) & 7) as usize;
            let ch = self.latch >> 1;
            if self.latch & 1 != 0 {
                self.att[ch] = v & 15;
            } else if ch < 3 {
                self.period[ch] = (self.period[ch] & 0x3F0) | (v & 15) as u16;
            } else {
                self.period[3] = (v & 7) as u16;
                self.lfsr = 0x4000;
            }
        } else {
            let ch = self.latch >> 1;
            if self.latch & 1 != 0 {
                self.att[ch] = v & 15;
            } else if ch < 3 {
                self.period[ch] = (self.period[ch] & 0x00F) | (((v & 0x3F) as u16) << 4);
            } else {
                self.period[3] = (v & 7) as u16;
                self.lfsr = 0x4000;
            }
        }
    }

    fn tone_freq(&self, ch: usize) -> f64 {
        let n = if self.period[ch] == 0 { 1024 } else { self.period[ch] } as f64;
        SN_CLOCK / (32.0 * n)
    }

    fn noise_rate(&self) -> f64 {
        match self.period[3] & 3 {
            0 => SN_CLOCK / (32.0 * 16.0),
            1 => SN_CLOCK / (32.0 * 32.0),
            2 => SN_CLOCK / (32.0 * 64.0),
            _ => self.tone_freq(2),
        }
    }

    fn step_noise(&mut self, rate: f64, sr: f64) {
        self.noise_phase += rate / sr;
        while self.noise_phase >= 1.0 {
            self.noise_phase -= 1.0;
            let white = self.period[3] & 4 != 0;
            let bit = if white { (self.lfsr ^ (self.lfsr >> 1)) & 1 } else { self.lfsr & 1 };
            self.lfsr = (self.lfsr >> 1) | (bit << 14);
            self.noise_out = if self.lfsr & 1 != 0 { 1.0 } else { -1.0 };
        }
    }

    /// Render one stereo sample.
    pub fn sample(&mut self, sr: f64, mode: SoundMode) -> (f32, f32) {
        match mode {
            SoundMode::Original => {
                let mut s = 0.0f32;
                for ch in 0..3 {
                    let f = self.tone_freq(ch);
                    let v = vol_table(self.att[ch]);
                    if f > sr * 0.45 {
                        s += v; // ultrasonic: used as DC for sample playback
                    } else {
                        self.phase[ch] = (self.phase[ch] + f / sr).fract();
                        s += if self.phase[ch] < 0.5 { v } else { -v };
                    }
                }
                let nr = self.noise_rate();
                self.step_noise(nr, sr);
                s += self.noise_out * vol_table(self.att[3]);
                let o = s * 0.22;
                (o, o)
            }
            SoundMode::Enhanced => {
                // band-limited, de-clicked, chorused, stereo-spread, gently filtered
                const PAN: [f32; 4] = [-0.45, 0.45, 0.0, 0.0];
                let mut l = 0.0f32;
                let mut r = 0.0f32;
                for ch in 0..4 {
                    let target = vol_table(self.att[ch]);
                    self.amp_smooth[ch] += (target - self.amp_smooth[ch]) * 0.02;
                }
                for ch in 0..3 {
                    let f = self.tone_freq(ch);
                    let v = self.amp_smooth[ch];
                    let s = if f > sr * 0.45 {
                        v
                    } else {
                        let dt = f / sr;
                        self.phase[ch] = (self.phase[ch] + dt).fract();
                        let t = self.phase[ch];
                        let mut sq = if t < 0.5 { 1.0 } else { -1.0 };
                        sq += poly_blep(t, dt);
                        sq -= poly_blep((t + 0.5).fract(), dt);
                        // detuned second oscillator for warmth
                        let dt2 = dt * 1.0035;
                        self.chorus_phase[ch] = (self.chorus_phase[ch] + dt2).fract();
                        let t2 = self.chorus_phase[ch];
                        let mut sq2 = if t2 < 0.5 { 1.0 } else { -1.0 };
                        sq2 += poly_blep(t2, dt2);
                        sq2 -= poly_blep((t2 + 0.5).fract(), dt2);
                        // a touch of sine fundamental for body
                        let sine = (t * 2.0 * std::f64::consts::PI).sin();
                        ((sq * 0.55 + sq2 * 0.25 + sine * 0.3) as f32) * v
                    };
                    let p = PAN[ch];
                    l += s * (1.0 - p) * 0.5 * 2.0_f32.sqrt();
                    r += s * (1.0 + p) * 0.5 * 2.0_f32.sqrt();
                }
                let nr = self.noise_rate();
                self.step_noise(nr, sr);
                self.noise_lp += (self.noise_out - self.noise_lp) * 0.35;
                let n = self.noise_lp * self.amp_smooth[3];
                l += n * 0.8;
                r += n * 0.8;
                // gentle low-pass to take the fizz off
                let k = 0.45;
                self.lp[0] += (l - self.lp[0]) * k;
                self.lp[1] += (r - self.lp[1]) * k;
                (self.lp[0] * 0.2, self.lp[1] * 0.2)
            }
        }
    }
}

/// Simple stereo reverb (Schroeder-style) used by the enhanced sound mode.
#[derive(Clone)]
pub struct Reverb {
    combs: Vec<(Vec<f32>, usize, f32)>,
    allp: Vec<(Vec<f32>, usize)>,
}

impl Reverb {
    pub fn new(sr: f64) -> Self {
        let scale = sr / 44100.0;
        let combs = [1116, 1188, 1277, 1356, 1422, 1491]
            .iter()
            .map(|&n| (vec![0.0; (n as f64 * scale) as usize], 0, 0.0))
            .collect();
        let allp = [556, 441, 341]
            .iter()
            .map(|&n| (vec![0.0; (n as f64 * scale) as usize], 0))
            .collect();
        Reverb { combs, allp }
    }
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let input = (l + r) * 0.5;
        let mut outl = 0.0;
        let mut outr = 0.0;
        for (i, (buf, pos, filt)) in self.combs.iter_mut().enumerate() {
            let y = buf[*pos];
            *filt = y * 0.75 + *filt * 0.25;
            buf[*pos] = input + *filt * 0.78;
            *pos = (*pos + 1) % buf.len();
            if i % 2 == 0 { outl += y } else { outr += y }
        }
        let mut o = [outl, outr];
        for (buf, pos) in self.allp.iter_mut() {
            for s in o.iter_mut() {
                let b = buf[*pos];
                let y = -*s + b;
                buf[*pos] = *s + b * 0.5;
                *s = y;
            }
            *pos = (*pos + 1) % buf.len();
        }
        (o[0] * 0.12, o[1] * 0.12)
    }
}

// ---------------------------------------------------------------------------
// Modern Synth
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wave {
    Square,
    Sine,
    Triangle,
    Saw,
    Noise,
    Pulse25,
    Organ,
    Bell,
}

impl Wave {
    pub fn from_u8(v: u8) -> Wave {
        match v {
            0 => Wave::Square,
            1 => Wave::Sine,
            2 => Wave::Triangle,
            3 => Wave::Saw,
            4 => Wave::Noise,
            5 => Wave::Pulse25,
            6 => Wave::Organ,
            _ => Wave::Bell,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct VoiceSettings {
    pub wave: Wave,
    pub attack_cs: u16,
    pub decay_cs: u16,
    pub sustain: f32, // 0..1
    pub release_cs: u16,
    pub pan: f32, // -1..1
}

impl Default for VoiceSettings {
    fn default() -> Self {
        VoiceSettings { wave: Wave::Square, attack_cs: 1, decay_cs: 10, sustain: 0.7, release_cs: 8, pan: 0.0 }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Note {
    pub freq: f32,     // Hz, 0 = rest
    pub volume: f32,   // 0..1
    pub dur_cs: u32,   // centiseconds; u32::MAX = until stopped
}

#[derive(Clone)]
struct Voice {
    set: VoiceSettings,
    queue: VecDeque<Note>,
    cur: Option<Note>,
    remaining: f64, // seconds of current note left (before release)
    phase: f64,
    env: f32,
    stage: u8, // 0 attack 1 decay 2 sustain 3 release 4 idle
    lfsr: u32,
    noise_val: f32,
    noise_phase: f64,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            set: VoiceSettings::default(),
            queue: VecDeque::new(),
            cur: None,
            remaining: 0.0,
            phase: 0.0,
            env: 0.0,
            stage: 4,
            lfsr: 0x1234_5678,
            noise_val: 0.0,
            noise_phase: 0.0,
        }
    }
}

pub const VOICES: usize = 16;

#[derive(Clone)]
pub struct Synth {
    voices: Vec<Voice>,
}

impl Default for Synth {
    fn default() -> Self {
        let mut voices = vec![Voice::default(); VOICES];
        // a few pleasant defaults
        let waves = [Wave::Square, Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Noise, Wave::Pulse25, Wave::Organ, Wave::Bell];
        for (i, v) in voices.iter_mut().enumerate() {
            v.set.wave = waves[i % 8];
            v.set.pan = match i % 4 { 0 => 0.0, 1 => -0.4, 2 => 0.4, _ => 0.0 };
        }
        Synth { voices }
    }
}

impl Synth {
    pub fn settings_mut(&mut self, v: usize) -> &mut VoiceSettings {
        &mut self.voices[v % VOICES].set
    }
    pub fn queue(&mut self, v: usize, n: Note) {
        let voice = &mut self.voices[v % VOICES];
        if voice.queue.len() < 512 {
            voice.queue.push_back(n);
        }
    }
    pub fn flush(&mut self, v: usize) {
        let voice = &mut self.voices[v % VOICES];
        voice.queue.clear();
        if voice.cur.is_some() {
            voice.stage = 3;
            voice.remaining = 0.0;
        }
    }
    pub fn flush_all(&mut self) {
        for i in 0..VOICES { self.flush(i) }
    }
    pub fn queue_len(&self, v: usize) -> usize {
        let voice = &self.voices[v % VOICES];
        voice.queue.len() + voice.cur.is_some() as usize
    }

    pub fn sample(&mut self, sr: f64) -> (f32, f32) {
        let mut l = 0.0f32;
        let mut r = 0.0f32;
        let dt = 1.0 / sr;
        for v in self.voices.iter_mut() {
            if v.cur.is_none() {
                if let Some(n) = v.queue.pop_front() {
                    v.cur = Some(n);
                    v.remaining = if n.dur_cs == u32::MAX { f64::INFINITY } else { n.dur_cs as f64 / 100.0 };
                    v.stage = 0;
                    if v.set.wave != Wave::Noise { /* keep phase continuous */ }
                } else {
                    continue;
                }
            }
            let n = v.cur.unwrap();
            // envelope
            let a = (v.set.attack_cs.max(1) as f32) / 100.0;
            let d = (v.set.decay_cs.max(1) as f32) / 100.0;
            let rl = (v.set.release_cs.max(1) as f32) / 100.0;
            match v.stage {
                0 => { v.env += dt as f32 / a; if v.env >= 1.0 { v.env = 1.0; v.stage = 1 } }
                1 => { v.env -= dt as f32 / d * (1.0 - v.set.sustain); if v.env <= v.set.sustain { v.env = v.set.sustain; v.stage = 2 } }
                2 => {}
                3 => { v.env -= dt as f32 / rl; if v.env <= 0.0 { v.env = 0.0; v.stage = 4 } }
                _ => {}
            }
            v.remaining -= dt;
            if v.remaining <= 0.0 && v.stage < 3 {
                // next note queued straight after? then legato into it with a short release
                v.stage = 3;
            }
            if v.stage == 4 || (v.stage == 3 && !v.queue.is_empty() && v.env < 0.05) {
                v.cur = None;
                v.env = 0.0;
                continue;
            }
            if n.freq <= 0.0 {
                // rest: still runs time but silent
                if v.remaining <= 0.0 { v.cur = None; v.env = 0.0; }
                continue;
            }
            let f = n.freq as f64;
            let inc = f / sr;
            v.phase = (v.phase + inc).fract();
            let t = v.phase;
            let s: f64 = match v.set.wave {
                Wave::Square => {
                    let mut s = if t < 0.5 { 1.0 } else { -1.0 };
                    s += poly_blep(t, inc);
                    s -= poly_blep((t + 0.5).fract(), inc);
                    s * 0.6
                }
                Wave::Pulse25 => {
                    let mut s = if t < 0.25 { 1.0 } else { -1.0 };
                    s += poly_blep(t, inc);
                    s -= poly_blep((t + 0.75).fract(), inc);
                    s * 0.6
                }
                Wave::Sine => (t * 2.0 * std::f64::consts::PI).sin(),
                Wave::Triangle => 1.0 - 4.0 * (t - 0.5).abs(),
                Wave::Saw => {
                    let mut s = 2.0 * t - 1.0;
                    s -= poly_blep(t, inc);
                    s * 0.6
                }
                Wave::Organ => {
                    let w = t * 2.0 * std::f64::consts::PI;
                    (w.sin() + 0.5 * (2.0 * w).sin() + 0.25 * (3.0 * w).sin() + 0.12 * (4.0 * w).sin()) * 0.55
                }
                Wave::Bell => {
                    let w = t * 2.0 * std::f64::consts::PI;
                    // simple FM bell
                    (w + 2.0 * (v.env as f64) * (w * 3.5).sin()).sin()
                }
                Wave::Noise => {
                    v.noise_phase += (f * 8.0) / sr;
                    while v.noise_phase >= 1.0 {
                        v.noise_phase -= 1.0;
                        let x = v.lfsr;
                        let bit = (x ^ (x >> 1) ^ (x >> 21) ^ (x >> 31)) & 1;
                        v.lfsr = (x << 1) | bit;
                        v.noise_val = if v.lfsr & 1 != 0 { 1.0 } else { -1.0 };
                    }
                    v.noise_val as f64 * 0.5
                }
            };
            let out = s as f32 * v.env * n.volume * 0.25;
            let p = v.set.pan.clamp(-1.0, 1.0);
            let ang = (p + 1.0) * PI / 4.0;
            l += out * ang.cos() * 1.4142;
            r += out * ang.sin() * 1.4142;
        }
        (l, r)
    }
}

/// BBC SOUND pitch (quarter semitones, 53 = middle C) to Hz
pub fn bbc_pitch_to_hz(p: u8) -> f32 {
    261.63 * 2f32.powf((p as f32 - 53.0) / 48.0)
}

/// Parse a Music Macro Language string into notes. Supports:
/// A-G (#,+,- accidentals, length digits, dots), R rest, O octave, < >, L default length, T tempo, V volume 0-15.
pub fn parse_mml(s: &str) -> Vec<Note> {
    let b: Vec<char> = s.to_ascii_uppercase().chars().collect();
    let mut i = 0;
    let mut octave = 4i32;
    let mut deflen = 4u32;
    let mut tempo = 120.0f32;
    let mut vol = 12.0f32;
    let mut out = Vec::new();
    let num = |i: &mut usize| -> Option<u32> {
        let st = *i;
        while *i < b.len() && b[*i].is_ascii_digit() { *i += 1 }
        if *i > st { b[st..*i].iter().collect::<String>().parse().ok() } else { None }
    };
    while i < b.len() {
        let c = b[i];
        i += 1;
        match c {
            'A'..='G' | 'R' => {
                let semis = match c { 'C' => 0, 'D' => 2, 'E' => 4, 'F' => 5, 'G' => 7, 'A' => 9, 'B' => 11, _ => -100 };
                let mut semi = semis;
                while i < b.len() && (b[i] == '#' || b[i] == '+' || b[i] == '-') {
                    semi += if b[i] == '-' { -1 } else { 1 };
                    i += 1;
                }
                let len = num(&mut i).unwrap_or(deflen).max(1);
                let mut beats = 4.0 / len as f32;
                let mut dot = 0.5;
                while i < b.len() && b[i] == '.' { beats += 4.0 / len as f32 * dot; dot /= 2.0; i += 1 }
                let secs = beats * 60.0 / tempo;
                let cs = (secs * 100.0).round().max(1.0) as u32;
                let freq = if semis < -50 { 0.0 } else {
                    let midi = (octave + 1) * 12 + semi;
                    440.0 * 2f32.powf((midi as f32 - 69.0) / 12.0)
                };
                out.push(Note { freq, volume: vol / 15.0, dur_cs: cs });
            }
            'O' => { if let Some(n) = num(&mut i) { octave = n as i32 } }
            '<' => octave -= 1,
            '>' => octave += 1,
            'L' => { if let Some(n) = num(&mut i) { deflen = n.max(1) } }
            'T' => { if let Some(n) = num(&mut i) { tempo = (n as f32).clamp(20.0, 600.0) } }
            'V' => { if let Some(n) = num(&mut i) { vol = (n as f32).min(15.0) } }
            _ => {}
        }
    }
    out
}

/// The whole audio unit: SN76489 + Modern Synth + effects.
#[derive(Clone)]
pub struct SoundUnit {
    pub sn: Sn76489,
    pub synth: Synth,
    pub mode: SoundMode,
    pub sample_rate: f64,
    reverb: Reverb,
    pub master: f32,
}

impl SoundUnit {
    pub fn new(sample_rate: f64) -> Self {
        SoundUnit {
            sn: Sn76489::default(),
            synth: Synth::default(),
            mode: SoundMode::Original,
            sample_rate,
            reverb: Reverb::new(sample_rate),
            master: 1.0,
        }
    }
    pub fn set_sample_rate(&mut self, sr: f64) {
        self.sample_rate = sr;
        self.reverb = Reverb::new(sr);
    }
    /// Render `n` stereo samples into `out`, applying timed SN writes (fractional positions 0..1).
    pub fn render(&mut self, n: usize, writes: &[(f64, u8)], out: &mut Vec<f32>) {
        let sr = self.sample_rate;
        let mut wi = 0;
        for i in 0..n {
            let pos = i as f64 / n as f64;
            while wi < writes.len() && writes[wi].0 <= pos {
                self.sn.write(writes[wi].1);
                wi += 1;
            }
            let (mut l, mut r) = self.sn.sample(sr, self.mode);
            let (sl, sr_) = self.synth.sample(sr);
            l += sl;
            r += sr_;
            if self.mode == SoundMode::Enhanced {
                let (rl, rr) = self.reverb.process(l, r);
                l += rl;
                r += rr;
            }
            out.push((l * self.master).clamp(-1.0, 1.0));
            out.push((r * self.master).clamp(-1.0, 1.0));
        }
        while wi < writes.len() {
            self.sn.write(writes[wi].1);
            wi += 1;
        }
    }
}
