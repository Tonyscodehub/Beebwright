//! Modern VDU engine: screen modes 16-19 with 24-bit colour, driven by the normal
//! VDU byte stream (so COLOUR, GCOL, PLOT, MOVE, DRAW, VDU 19 etc all work from BASIC).
//! Also watches the stream in classic modes so it can catch MODE 16-19.

use crate::video::Screen;

pub const VDU_PARAMS: [u8; 32] = [0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 5, 0, 0, 1, 9, 8, 5, 0, 0, 4, 4, 0, 2];

pub struct ModeInfo {
    pub w: usize,
    pub h: usize,
    pub cw: usize,
    pub ch: usize,
}

pub fn mode_info(m: u8) -> Option<ModeInfo> {
    Some(match m {
        16 => ModeInfo { w: 640, h: 480, cw: 8, ch: 16 },
        17 => ModeInfo { w: 800, h: 600, cw: 8, ch: 16 },
        18 => ModeInfo { w: 1280, h: 720, cw: 16, ch: 16 },
        19 => ModeInfo { w: 1920, h: 1080, cw: 16, ch: 24 },
        _ => return None,
    })
}

#[derive(Clone, Copy)]
enum Col {
    Idx(u8),
    Rgb(u32),
}

pub enum WrchAction {
    Consume,
    Pass(u8),
}

pub struct Modern {
    pub active: bool,
    pub mode: u8,
    pub w: usize,
    pub h: usize,
    pub fb: Vec<u32>,
    pub palette: [u32; 256],
    pub font: Vec<[u8; 8]>,
    cw: usize,
    ch: usize,
    pub cols: usize,
    pub rows: usize,
    tfg: Col,
    tbg: Col,
    gfg: Col,
    gbg: Col,
    gfg_act: u8,
    gbg_act: u8,
    // text window (chars, inclusive) and cursor (absolute chars)
    twl: usize,
    twr: usize,
    twt: usize,
    twb: usize,
    pub cx: usize,
    pub cy: usize,
    // graphics window (pixels, inclusive)
    gwl: i32,
    gwr: i32,
    gwt: i32,
    gwb: i32,
    ox: i32,
    oy: i32,
    pts: [(i32, i32); 3], // OS units incl. origin
    vdu5: bool,
    cursor_on: bool,
    disabled: bool,
    cmd: u8,
    params: Vec<u8>,
    need: usize,
    pub chars: Vec<u8>,
    pub frame: u64,
    pub beep: bool,
    // classic-mode stream watcher
    c_cmd: u8,
    c_need: usize,
    c_disabled: bool,
}

fn default_palette() -> [u32; 256] {
    let mut p = [0u32; 256];
    let base = [0x000000, 0xFF0000, 0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF];
    let dim = [0x555555, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xAAAAAA];
    for i in 0..8 {
        p[i] = base[i];
        p[8 + i] = dim[i];
    }
    let lv = [0u32, 95, 135, 175, 215, 255];
    for i in 0..216 {
        let r = lv[i / 36];
        let g = lv[(i / 6) % 6];
        let b = lv[i % 6];
        p[16 + i] = (r << 16) | (g << 8) | b;
    }
    for i in 0..24 {
        let v = 8 + i as u32 * 10;
        p[232 + i] = (v << 16) | (v << 8) | v;
    }
    p
}

impl Modern {
    pub fn new(mos_font: &[u8]) -> Self {
        let mut font = vec![[0u8; 8]; 256];
        for c in 32..128 {
            for r in 0..8 {
                font[c][r] = mos_font[(c - 32) * 8 + r];
                font[c + 128][r] = mos_font[(c - 32) * 8 + r];
            }
        }
        let mut m = Modern {
            active: false,
            mode: 0,
            w: 640,
            h: 480,
            fb: vec![],
            palette: default_palette(),
            font,
            cw: 8,
            ch: 16,
            cols: 80,
            rows: 30,
            tfg: Col::Idx(7),
            tbg: Col::Idx(0),
            gfg: Col::Idx(7),
            gbg: Col::Idx(0),
            gfg_act: 0,
            gbg_act: 0,
            twl: 0, twr: 79, twt: 0, twb: 29,
            cx: 0, cy: 0,
            gwl: 0, gwr: 639, gwt: 0, gwb: 479,
            ox: 0, oy: 0,
            pts: [(0, 0); 3],
            vdu5: false,
            cursor_on: true,
            disabled: false,
            cmd: 0,
            params: vec![],
            need: 0,
            chars: vec![],
            frame: 0,
            beep: false,
            c_cmd: 0,
            c_need: 0,
            c_disabled: false,
        };
        m.set_mode(16);
        m.active = false;
        m
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.need = 0;
        self.c_need = 0;
        self.c_disabled = false;
        self.disabled = false;
    }

    pub fn set_mode(&mut self, n: u8) {
        let mi = mode_info(n).unwrap();
        self.active = true;
        self.mode = n;
        self.w = mi.w;
        self.h = mi.h;
        self.cw = mi.cw;
        self.ch = mi.ch;
        self.cols = mi.w / mi.cw;
        self.rows = mi.h / mi.ch;
        self.fb = vec![0; mi.w * mi.h];
        self.chars = vec![32; self.cols * self.rows];
        self.palette = default_palette();
        self.tfg = Col::Idx(7);
        self.tbg = Col::Idx(0);
        self.gfg = Col::Idx(7);
        self.gbg = Col::Idx(0);
        self.gfg_act = 0;
        self.gbg_act = 0;
        self.vdu5 = false;
        self.cursor_on = true;
        self.disabled = false;
        self.reset_windows();
    }

    fn reset_windows(&mut self) {
        self.twl = 0;
        self.twr = self.cols - 1;
        self.twt = 0;
        self.twb = self.rows - 1;
        self.gwl = 0;
        self.gwr = self.w as i32 - 1;
        self.gwt = 0;
        self.gwb = self.h as i32 - 1;
        self.ox = 0;
        self.oy = 0;
        self.cx = 0;
        self.cy = 0;
        self.pts = [(0, 0); 3];
    }

    fn rgb(&self, c: Col) -> u32 {
        match c {
            Col::Idx(i) => self.palette[i as usize],
            Col::Rgb(v) => v,
        }
    }

    // ---------------- classic-mode watcher ----------------
    /// Called for every OSWRCH byte while a classic mode is active.
    pub fn watch_classic(&mut self, v: u8) -> WrchAction {
        if self.c_need > 0 {
            self.c_need -= 1;
            if self.c_cmd == 22 && self.c_need == 0 && !self.c_disabled {
                if mode_info(v).is_some() {
                    self.set_mode(v);
                    return WrchAction::Pass(7); // MOS goes to MODE 7 (1K of RAM) underneath
                }
            }
            return WrchAction::Pass(v);
        }
        match v {
            21 => self.c_disabled = true,
            6 => self.c_disabled = false,
            0..=31 => {
                self.c_cmd = v;
                self.c_need = VDU_PARAMS[v as usize] as usize;
            }
            _ => {}
        }
        WrchAction::Pass(v)
    }

    // ---------------- modern VDU stream ----------------
    pub fn wrch(&mut self, v: u8) -> WrchAction {
        if self.need > 0 {
            self.params.push(v);
            self.need -= 1;
            if self.cmd == 22 {
                // mode change: either stay modern or drop back to the MOS
                if mode_info(v).is_some() {
                    self.set_mode(v);
                    return WrchAction::Pass(7);
                }
                self.active = false;
                self.c_need = 0;
                return WrchAction::Pass(v);
            }
            if self.need == 0 {
                let cmd = self.cmd;
                let p = std::mem::take(&mut self.params);
                self.exec(cmd, &p);
            }
            return WrchAction::Consume;
        }
        if self.disabled {
            if v == 6 {
                self.disabled = false;
            } else if v < 32 {
                self.cmd = v;
                self.need = VDU_PARAMS[v as usize] as usize;
                self.params.clear();
                if v == 22 { return WrchAction::Pass(22); }
            }
            return WrchAction::Consume;
        }
        if v >= 32 {
            if v == 127 {
                self.delete();
            } else {
                self.put_char(v);
            }
            return WrchAction::Consume;
        }
        self.cmd = v;
        self.need = VDU_PARAMS[v as usize] as usize;
        self.params.clear();
        if v == 22 {
            return WrchAction::Pass(22);
        }
        if self.need == 0 {
            self.exec(v, &[]);
        }
        WrchAction::Consume
    }

    fn exec(&mut self, cmd: u8, p: &[u8]) {
        let s16 = |i: usize| -> i32 { (p[i] as u16 | ((p[i + 1] as u16) << 8)) as i16 as i32 };
        match cmd {
            4 => self.vdu5 = false,
            5 => self.vdu5 = true,
            6 => self.disabled = false,
            7 => self.beep = true,
            8 => self.cursor_left(),
            9 => self.cursor_right(),
            10 => self.line_feed(),
            11 => self.cursor_up(),
            12 => self.cls(),
            13 => {
                if self.vdu5 {
                    self.pts[0].0 = self.gwl * 2;
                } else {
                    self.cx = self.twl
                }
            }
            16 => self.clg(),
            17 => {
                let c = p[0];
                if c & 128 != 0 { self.tbg = Col::Idx(c & 127) } else { self.tfg = Col::Idx(c) }
            }
            18 => {
                let (a, c) = (p[0], p[1]);
                if c & 128 != 0 {
                    self.gbg = Col::Idx(c & 127);
                    self.gbg_act = a;
                } else {
                    self.gfg = Col::Idx(c);
                    self.gfg_act = a;
                }
            }
            19 => {
                let l = p[0] as usize;
                let ph = p[1];
                if ph == 16 {
                    self.palette[l] = ((p[2] as u32) << 16) | ((p[3] as u32) << 8) | p[4] as u32;
                } else if ph < 16 {
                    let base = [0x000000, 0xFF0000, 0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF];
                    self.palette[l] = base[(ph & 7) as usize];
                }
            }
            20 => {
                self.palette = default_palette();
                self.tfg = Col::Idx(7);
                self.tbg = Col::Idx(0);
                self.gfg = Col::Idx(7);
                self.gbg = Col::Idx(0);
                self.gfg_act = 0;
                self.gbg_act = 0;
            }
            21 => self.disabled = true,
            23 => self.vdu23(p),
            24 => {
                let l = (self.ox + s16(0)) / 2;
                let b = (self.oy + s16(2)) / 2;
                let r = (self.ox + s16(4)) / 2;
                let t = (self.oy + s16(6)) / 2;
                if l < r && b < t {
                    self.gwl = l.clamp(0, self.w as i32 - 1);
                    self.gwr = r.clamp(0, self.w as i32 - 1);
                    self.gwt = (self.h as i32 - 1 - t).clamp(0, self.h as i32 - 1);
                    self.gwb = (self.h as i32 - 1 - b).clamp(0, self.h as i32 - 1);
                }
            }
            25 => {
                let k = p[0];
                let x = s16(1);
                let y = s16(3);
                self.plot(k, x, y);
            }
            26 => self.reset_windows(),
            28 => {
                let (l, b, r, t) = (p[0] as usize, p[1] as usize, p[2] as usize, p[3] as usize);
                if l <= r && t <= b && r < self.cols && b < self.rows {
                    self.twl = l;
                    self.twr = r;
                    self.twt = t;
                    self.twb = b;
                    self.cx = l;
                    self.cy = t;
                }
            }
            29 => {
                self.ox = s16(0);
                self.oy = s16(2);
            }
            30 => {
                if self.vdu5 {
                    self.pts[0] = (self.gwl * 2, (self.h as i32 - 1 - self.gwt) * 2);
                } else {
                    self.cx = self.twl;
                    self.cy = self.twt;
                }
            }
            31 => {
                let x = self.twl + p[0] as usize;
                let y = self.twt + p[1] as usize;
                if x <= self.twr && y <= self.twb {
                    self.cx = x;
                    self.cy = y;
                }
            }
            _ => {}
        }
    }

    fn vdu23(&mut self, p: &[u8]) {
        match p[0] {
            1 => self.cursor_on = p[1] != 0,
            128 => {
                let c = Col::Rgb(((p[2] as u32) << 16) | ((p[3] as u32) << 8) | p[4] as u32);
                match p[1] {
                    0 => self.tfg = c,
                    1 => self.tbg = c,
                    2 => self.gfg = c,
                    _ => self.gbg = c,
                }
            }
            129 => {
                // VDU 23,129,r1,g1,b1,r2,g2,b2,0 : vertical gradient fill of graphics window
                let c1 = ((p[1] as u32) << 16) | ((p[2] as u32) << 8) | p[3] as u32;
                let c2 = ((p[4] as u32) << 16) | ((p[5] as u32) << 8) | p[6] as u32;
                let (t, b) = (self.gwt, self.gwb);
                for y in t..=b {
                    let f = (y - t) as u32 * 256 / ((b - t).max(1) as u32 + 1);
                    let col = lerp(c1, c2, f);
                    for x in self.gwl..=self.gwr {
                        self.fb[y as usize * self.w + x as usize] = col;
                    }
                }
            }
            c if c >= 32 => {
                let mut g = [0u8; 8];
                g.copy_from_slice(&p[1..9]);
                self.font[c as usize] = g;
            }
            _ => {}
        }
    }

    // ---------------- text ----------------
    fn draw_glyph(&mut self, c: u8, px: i32, py: i32, fg: u32, bg: Option<u32>, act: u8) {
        let g = self.font[c as usize];
        let sx = self.cw / 8;
        let sy = self.ch / 8;
        for r in 0..8 {
            let bits = g[r];
            for col in 0..8 {
                let on = bits & (0x80 >> col) != 0;
                for yy in 0..sy {
                    for xx in 0..sx {
                        let x = px + (col * sx + xx) as i32;
                        let y = py + (r * sy + yy) as i32;
                        if on {
                            if bg.is_some() {
                                self.put_raw(x, y, fg);
                            } else {
                                self.put_gfx(x, y, fg, act);
                            }
                        } else if let Some(b) = bg {
                            self.put_raw(x, y, b);
                        }
                    }
                }
            }
        }
    }

    fn put_char(&mut self, c: u8) {
        if self.vdu5 {
            let (ox, oy) = self.pts[0];
            let px = ox / 2;
            let py = self.h as i32 - 1 - oy / 2;
            let fg = self.rgb(self.gfg);
            let act = self.gfg_act;
            self.draw_glyph(c, px, py, fg, None, act);
            self.pts[0].0 += self.cw as i32 * 2;
            return;
        }
        let fg = self.rgb(self.tfg);
        let bg = self.rgb(self.tbg);
        let (cx, cy) = (self.cx, self.cy);
        self.draw_glyph(c, (cx * self.cw) as i32, (cy * self.ch) as i32, fg, Some(bg), 0);
        self.chars[cy * self.cols + cx] = c;
        self.cursor_right();
    }

    fn delete(&mut self) {
        if self.vdu5 {
            self.pts[0].0 -= self.cw as i32 * 2;
            return;
        }
        self.cursor_left();
        let bg = self.rgb(self.tbg);
        let (cx, cy) = (self.cx, self.cy);
        self.fill_cell(cx, cy, bg);
        self.chars[cy * self.cols + cx] = 32;
    }

    fn fill_cell(&mut self, cx: usize, cy: usize, col: u32) {
        for y in cy * self.ch..(cy + 1) * self.ch {
            let o = y * self.w;
            self.fb[o + cx * self.cw..o + (cx + 1) * self.cw].fill(col);
        }
    }

    fn cursor_left(&mut self) {
        if self.vdu5 {
            self.pts[0].0 -= self.cw as i32 * 2;
            return;
        }
        if self.cx > self.twl {
            self.cx -= 1;
        } else {
            self.cx = self.twr;
            self.cursor_up();
        }
    }
    fn cursor_right(&mut self) {
        if self.vdu5 {
            self.pts[0].0 += self.cw as i32 * 2;
            return;
        }
        if self.cx < self.twr {
            self.cx += 1;
        } else {
            self.cx = self.twl;
            self.line_feed();
        }
    }
    fn line_feed(&mut self) {
        if self.vdu5 {
            self.pts[0].1 -= self.ch as i32 * 2;
            return;
        }
        if self.cy < self.twb {
            self.cy += 1;
        } else {
            self.scroll(true);
        }
    }
    fn cursor_up(&mut self) {
        if self.vdu5 {
            self.pts[0].1 += self.ch as i32 * 2;
            return;
        }
        if self.cy > self.twt {
            self.cy -= 1;
        } else {
            self.scroll(false);
        }
    }

    fn scroll(&mut self, up: bool) {
        let x0 = self.twl * self.cw;
        let x1 = (self.twr + 1) * self.cw;
        let y0 = self.twt * self.ch;
        let y1 = (self.twb + 1) * self.ch;
        let bg = self.rgb(self.tbg);
        let ch = self.ch;
        if up {
            for y in y0..y1 - ch {
                let (s, d) = ((y + ch) * self.w, y * self.w);
                self.fb.copy_within(s + x0..s + x1, d + x0);
            }
            for y in y1 - ch..y1 {
                self.fb[y * self.w + x0..y * self.w + x1].fill(bg);
            }
            for r in self.twt..self.twb {
                for c in self.twl..=self.twr {
                    self.chars[r * self.cols + c] = self.chars[(r + 1) * self.cols + c];
                }
            }
            for c in self.twl..=self.twr {
                self.chars[self.twb * self.cols + c] = 32;
            }
        } else {
            for y in (y0 + ch..y1).rev() {
                let (s, d) = ((y - ch) * self.w, y * self.w);
                self.fb.copy_within(s + x0..s + x1, d + x0);
            }
            for y in y0..y0 + ch {
                self.fb[y * self.w + x0..y * self.w + x1].fill(bg);
            }
            for r in (self.twt + 1..=self.twb).rev() {
                for c in self.twl..=self.twr {
                    self.chars[r * self.cols + c] = self.chars[(r - 1) * self.cols + c];
                }
            }
            for c in self.twl..=self.twr {
                self.chars[self.twt * self.cols + c] = 32;
            }
        }
    }

    fn cls(&mut self) {
        let bg = self.rgb(self.tbg);
        for y in self.twt * self.ch..(self.twb + 1) * self.ch {
            self.fb[y * self.w + self.twl * self.cw..y * self.w + (self.twr + 1) * self.cw].fill(bg);
        }
        for r in self.twt..=self.twb {
            for c in self.twl..=self.twr {
                self.chars[r * self.cols + c] = 32;
            }
        }
        self.cx = self.twl;
        self.cy = self.twt;
    }

    fn clg(&mut self) {
        let bg = self.rgb(self.gbg);
        let act = self.gbg_act;
        for y in self.gwt..=self.gwb {
            for x in self.gwl..=self.gwr {
                self.put_gfx(x, y, bg, act);
            }
        }
    }

    // ---------------- graphics ----------------
    #[inline]
    fn put_raw(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.fb[y as usize * self.w + x as usize] = c;
        }
    }
    #[inline]
    fn put_gfx(&mut self, x: i32, y: i32, c: u32, act: u8) {
        if x < self.gwl || x > self.gwr || y < self.gwt || y > self.gwb {
            return;
        }
        let i = y as usize * self.w + x as usize;
        let o = self.fb[i];
        self.fb[i] = match act & 7 {
            0 => c,
            1 => o | c,
            2 => o & c,
            3 => o ^ c,
            4 => !o & 0xFFFFFF,
            5 => o,
            6 => o & !c & 0xFFFFFF,
            _ => (o | !c) & 0xFFFFFF,
        };
    }
    fn get(&self, x: i32, y: i32) -> Option<u32> {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            Some(self.fb[y as usize * self.w + x as usize])
        } else {
            None
        }
    }
    fn to_px(&self, p: (i32, i32)) -> (i32, i32) {
        (p.0.div_euclid(2), self.h as i32 - 1 - p.1.div_euclid(2))
    }

    fn hline(&mut self, x0: i32, x1: i32, y: i32, c: u32, act: u8) {
        let (a, b) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        for x in a.max(self.gwl)..=b.min(self.gwr) {
            self.put_gfx(x, y, c, act);
        }
    }

    fn line(&mut self, p0: (i32, i32), p1: (i32, i32), c: u32, act: u8, dotted: bool) {
        let (mut x0, mut y0) = p0;
        let (x1, y1) = p1;
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut n = 0;
        loop {
            if !dotted || n % 2 == 0 {
                self.put_gfx(x0, y0, c, act);
            }
            n += 1;
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    fn triangle(&mut self, a: (i32, i32), b: (i32, i32), c: (i32, i32), col: u32, act: u8) {
        let mut v = [a, b, c];
        v.sort_by_key(|p| p.1);
        let [p0, p1, p2] = v;
        let edge = |pa: (i32, i32), pb: (i32, i32), y: i32| -> f64 {
            if pb.1 == pa.1 { pa.0 as f64 } else { pa.0 as f64 + (pb.0 - pa.0) as f64 * (y - pa.1) as f64 / (pb.1 - pa.1) as f64 }
        };
        for y in p0.1.max(self.gwt)..=p2.1.min(self.gwb) {
            let xa = edge(p0, p2, y);
            let xb = if y < p1.1 { edge(p0, p1, y) } else { edge(p1, p2, y) };
            self.hline(xa.round() as i32, xb.round() as i32, y, col, act);
        }
    }

    fn ellipse(&mut self, c: (i32, i32), rx: i32, ry: i32, col: u32, act: u8, fill: bool) {
        let rx = rx.max(0);
        let ry = ry.max(0);
        if rx == 0 && ry == 0 {
            self.put_gfx(c.0, c.1, col, act);
            return;
        }
        let mut prev_half: Option<i32> = None;
        for dy in -ry..=ry {
            let f = if ry == 0 { 1.0 } else { 1.0 - (dy as f64 / ry as f64).powi(2) };
            let half = (rx as f64 * f.max(0.0).sqrt()).round() as i32;
            let y = c.1 + dy;
            if fill {
                self.hline(c.0 - half, c.0 + half, y, col, act);
            } else {
                // draw edge spans to keep outline closed
                let ph = prev_half.unwrap_or(half);
                let (lo, hi) = if ph < half { (ph, half) } else { (half, ph) };
                let lo = if dy == -ry || dy == ry { 0 } else { lo };
                for x in lo..=hi.max(lo) {
                    self.put_gfx(c.0 - x, y, col, act);
                    self.put_gfx(c.0 + x, y, col, act);
                }
            }
            prev_half = Some(half);
        }
    }

    fn flood(&mut self, sx: i32, sy: i32, col: u32, act: u8, to_fg: Option<u32>, bgc: u32) {
        // to_fg: fill until this colour; else fill while == background colour
        let inside = |m: &Modern, x: i32, y: i32| -> bool {
            if x < m.gwl || x > m.gwr || y < m.gwt || y > m.gwb {
                return false;
            }
            let p = m.fb[y as usize * m.w + x as usize];
            match to_fg { Some(f) => p != f && p != col, None => p == bgc && p != col }
        };
        if !inside(self, sx, sy) {
            return;
        }
        let mut stack = vec![(sx, sy)];
        let mut count = 0usize;
        while let Some((x, y)) = stack.pop() {
            if !inside(self, x, y) {
                continue;
            }
            let mut l = x;
            while inside(self, l - 1, y) { l -= 1 }
            let mut r = x;
            while inside(self, r + 1, y) { r += 1 }
            for xx in l..=r {
                self.put_gfx(xx, y, col, act);
            }
            count += (r - l + 1) as usize;
            if count > 20_000_000 { break; }
            for ny in [y - 1, y + 1] {
                let mut xx = l;
                while xx <= r {
                    if inside(self, xx, ny) {
                        stack.push((xx, ny));
                        while xx <= r && inside(self, xx, ny) { xx += 1 }
                    }
                    xx += 1;
                }
            }
        }
    }

    pub fn plot(&mut self, k: u8, x: i32, y: i32) {
        let (nx, ny) = if k & 4 != 0 { (self.ox + x, self.oy + y) } else { (self.pts[0].0 + x, self.pts[0].1 + y) };
        let newp = (nx, ny);
        let mode = k & 3;
        let (col, act) = match mode {
            1 => (self.rgb(self.gfg), self.gfg_act),
            2 => (0, 4),
            3 => (self.rgb(self.gbg), self.gbg_act),
            _ => (0, 5),
        };
        let draw = mode != 0;
        let cur = self.to_px(self.pts[0]);
        let prev = self.to_px(self.pts[1]);
        let np = self.to_px(newp);
        if draw {
            match k & 0xF8 {
                0x00 | 0x08 | 0x20 | 0x28 | 0x30 | 0x38 => self.line(cur, np, col, act, false),
                0x10 | 0x18 => self.line(cur, np, col, act, true),
                0x40 => self.put_gfx(np.0, np.1, col, act),
                0x48 | 0x58 => {
                    let bgc = self.rgb(self.gbg);
                    let right_only = k & 0xF8 == 0x58;
                    let mut l = np.0;
                    if !right_only {
                        while self.get(l - 1, np.1) == Some(bgc) && l - 1 >= self.gwl { l -= 1 }
                    }
                    let mut r = np.0;
                    while self.get(r + 1, np.1) == Some(bgc) && r + 1 <= self.gwr { r += 1 }
                    if self.get(np.0, np.1) == Some(bgc) { self.hline(l, r, np.1, col, act) }
                }
                0x68 | 0x78 => {
                    let fgc = self.rgb(self.gfg);
                    let right_only = k & 0xF8 == 0x78;
                    let mut l = np.0;
                    if !right_only {
                        while self.get(l - 1, np.1).map_or(false, |c| c != fgc) && l - 1 >= self.gwl { l -= 1 }
                    }
                    let mut r = np.0;
                    while self.get(r + 1, np.1).map_or(false, |c| c != fgc) && r + 1 <= self.gwr { r += 1 }
                    self.hline(l, r, np.1, col, act)
                }
                0x50 => self.triangle(prev, cur, np, col, act),
                0x60 => {
                    let (x0, x1) = (cur.0.min(np.0), cur.0.max(np.0));
                    for yy in cur.1.min(np.1)..=cur.1.max(np.1) {
                        self.hline(x0, x1, yy, col, act);
                    }
                }
                0x70 => {
                    let p4 = (prev.0 + np.0 - cur.0, prev.1 + np.1 - cur.1);
                    self.triangle(prev, cur, np, col, act);
                    self.triangle(prev, np, p4, col, act);
                }
                0x80 => {
                    let bgc = self.rgb(self.gbg);
                    self.flood(np.0, np.1, col, act, None, bgc)
                }
                0x88 => {
                    let fgc = self.rgb(self.gfg);
                    self.flood(np.0, np.1, col, act, Some(fgc), 0)
                }
                0x90 | 0x98 => {
                    let r = (((cur.0 - np.0) as f64).powi(2) + ((cur.1 - np.1) as f64).powi(2)).sqrt().round() as i32;
                    self.ellipse(cur, r, r, col, act, k & 0xF8 == 0x98);
                }
                0xC0 | 0xC8 => {
                    let rx = (cur.0 - prev.0).abs();
                    let ry = (np.1 - prev.1).abs();
                    self.ellipse(prev, rx, ry, col, act, k & 0xF8 == 0xC8);
                }
                _ => {}
            }
        }
        self.pts[2] = self.pts[1];
        self.pts[1] = self.pts[0];
        self.pts[0] = newp;
    }

    /// POINT: logical colour at OS coords (relative to origin), or None
    pub fn point(&self, x: i32, y: i32) -> Option<u8> {
        let (px, py) = self.to_px((self.ox + x, self.oy + y));
        let c = self.get(px, py)?;
        Some(self.palette.iter().position(|&p| p == c).map(|i| i as u8).unwrap_or(255))
    }

    pub fn screen(&self) -> Screen {
        let mut s = Screen::new(self.w, self.h, self.w as f32 / self.h as f32);
        s.px.copy_from_slice(&self.fb);
        if self.cursor_on && !self.vdu5 && (self.frame / 16) % 2 == 0 {
            let y0 = self.cy * self.ch + self.ch - (self.ch / 8).max(2);
            for y in y0..(self.cy + 1) * self.ch {
                for x in self.cx * self.cw..(self.cx + 1) * self.cw {
                    s.px[y * self.w + x] ^= 0xFFFFFF;
                }
            }
        }
        s
    }
}

fn lerp(a: u32, b: u32, f: u32) -> u32 {
    let ch = |s: u32| -> u32 {
        let x = (a >> s) & 255;
        let y = (b >> s) & 255;
        ((x * (256 - f) + y * f) >> 8) & 255
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}
