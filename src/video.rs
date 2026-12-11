//! 6845 CRTC + Video ULA + SAA5050-style teletext, rendered per frame,
//! with the optional enhancement pipeline (upscaling, palettes, smoothing, CRT).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GfxMode {
    Original,
    Sharp,
    Smooth,
    Crt,
    Glow,
}

impl GfxMode {
    pub fn next(self) -> Self {
        match self {
            GfxMode::Original => GfxMode::Sharp,
            GfxMode::Sharp => GfxMode::Smooth,
            GfxMode::Smooth => GfxMode::Crt,
            GfxMode::Crt => GfxMode::Glow,
            GfxMode::Glow => GfxMode::Original,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            GfxMode::Original => "Original",
            GfxMode::Sharp => "Upscaled (sharp)",
            GfxMode::Smooth => "Upscaled (smooth)",
            GfxMode::Crt => "Upscaled (CRT)",
            GfxMode::Glow => "Upscaled (vector glow)",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaletteMode {
    Classic,
    Vivid,
    Soft,
    Custom,
}

impl PaletteMode {
    pub fn next(self) -> Self {
        match self {
            PaletteMode::Classic => PaletteMode::Vivid,
            PaletteMode::Vivid => PaletteMode::Soft,
            PaletteMode::Soft => PaletteMode::Custom,
            PaletteMode::Custom => PaletteMode::Classic,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            PaletteMode::Classic => "Classic",
            PaletteMode::Vivid => "Vivid",
            PaletteMode::Soft => "Soft",
            PaletteMode::Custom => "Custom",
        }
    }
}

pub const CLASSIC: [u32; 8] = [0x000000, 0xFF0000, 0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF];
pub const VIVID: [u32; 8] = [0x0E0E16, 0xF0453C, 0x3DDC64, 0xFFD94A, 0x3F6BF0, 0xD653D6, 0x3ED6E6, 0xF4F4F0];
pub const SOFT: [u32; 8] = [0x1B1D26, 0xE07A6F, 0x8BCB7A, 0xF0D98A, 0x6F8FD8, 0xC08BD0, 0x7FCFD0, 0xECE8DF];

pub struct Screen {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
    /// display aspect ratio (width / height) the image should be shown at
    pub aspect: f32,
}

impl Screen {
    pub fn new(w: usize, h: usize, aspect: f32) -> Self {
        Screen { w, h, px: vec![0; w * h], aspect }
    }
}

#[derive(Clone)]
pub struct Video {
    pub crtc: [u8; 18],
    pub crtc_addr: u8,
    pub ula_ctrl: u8,
    pub ula_pal: [u8; 16],
    pub frame: u64,
    pub font: Vec<u8>, // 96 chars * 8 from MOS (&C000)
}

const CRTC_MASK: [u8; 18] = [0xFF, 0xFF, 0xFF, 0xFF, 0x7F, 0x1F, 0x7F, 0x7F, 0xF3, 0x1F, 0x7F, 0x1F, 0x3F, 0xFF, 0x3F, 0xFF, 0x3F, 0xFF];

impl Video {
    pub fn new(mos: &[u8]) -> Self {
        Video { crtc: [0; 18], crtc_addr: 0, ula_ctrl: 0, ula_pal: [0; 16], frame: 0, font: mos[0..0x300].to_vec() }
    }
    pub fn crtc_write(&mut self, addr: u16, v: u8) {
        if addr & 1 == 0 {
            self.crtc_addr = v & 31;
        } else if (self.crtc_addr as usize) < 16 {
            let r = self.crtc_addr as usize;
            self.crtc[r] = v & CRTC_MASK[r];
        }
    }
    pub fn crtc_read(&self, addr: u16) -> u8 {
        if addr & 1 == 1 && (14..=17).contains(&self.crtc_addr) {
            self.crtc[self.crtc_addr as usize]
        } else {
            0
        }
    }
    pub fn ula_write(&mut self, addr: u16, v: u8) {
        if addr & 1 == 0 {
            self.ula_ctrl = v;
        } else {
            self.ula_pal[(v >> 4) as usize] = v & 15;
        }
    }
    pub fn teletext(&self) -> bool {
        self.ula_ctrl & 2 != 0
    }

    fn glyph_row(&self, ch: u8, row: usize) -> u8 {
        if (32..128).contains(&ch) { self.font[(ch as usize - 32) * 8 + row] } else { 0 }
    }

    pub fn apply_log(&mut self, kind: u8, a: u8, v: u8) {
        match kind {
            0 => self.crtc_write(a as u16, v),
            _ => self.ula_write(a as u16, v),
        }
    }

    fn lut(&self) -> [u8; 16] {
        let flash = self.ula_ctrl & 1 != 0;
        let mut lut = [0u8; 16];
        for (i, l) in lut.iter_mut().enumerate() {
            let p = self.ula_pal[i];
            let mut c = (p & 7) ^ 7;
            if p & 8 != 0 && flash {
                c ^= 7;
            }
            *l = c;
        }
        lut
    }

    /// Raster-accurate render: `self` is the video state at the start of the frame (vsync) and
    /// `log` the ULA/CRTC writes made during the frame (cycle offset, kind 0=CRTC 1=ULA, addr, value).
    /// Each scanline uses the ULA mode and palette in force when the beam reached it,
    /// so split-screen software (Elite's MODE 4/5 split, for example) displays correctly.
    pub fn render_raster(&self, log: &[(u32, u8, u8, u8)], mem: &[u8], screenlen: u16, gfx: GfxMode, pal: &[u32; 8]) -> Screen {
        let mut st = self.clone();
        let r1 = self.crtc[1] as usize;
        let r6 = self.crtc[6] as usize;
        let r9 = (self.crtc[9] & 31) as usize;
        if r1 == 0 || r6 == 0 || r1 > 128 {
            return Screen::new(640, 512, 4.0 / 3.0);
        }
        let total = (self.crtc[4] as usize + 1) * (r9 + 1) + self.crtc[5] as usize;
        let vline = self.crtc[7] as usize * (r9 + 1);
        // beam reaches displayed line 0 this many scanlines after vsync; 2-line calibration
        // measured against split-screen software timed on real hardware (Elite)
        let off = total.saturating_sub(vline).saturating_sub(2);
        let lines = (r6 * (r9 + 1)).min(300);
        let start = ((self.crtc[12] as usize) << 8) | self.crtc[13] as usize;
        let mut grid = vec![0u8; 640 * lines];
        let mut min_hx = 8usize;
        let mut li = 0;
        for y in 0..lines {
            let t = ((off + y) * 128) as u32;
            while li < log.len() && log[li].0 <= t {
                let (_, k, a, v) = log[li];
                st.apply_log(k, a, v);
                li += 1;
            }
            let fast = st.ula_ctrl & 0x10 != 0;
            let field = [10usize, 20, 40, 80][((st.ula_ctrl >> 2) & 3) as usize];
            let ppb = (field / if fast { 10 } else { 5 }).max(1);
            let nw = r1 * ppb;
            let hx = ((if fast { 8 } else { 16 }) / ppb).max(1);
            min_hx = min_hx.min(hx);
            let lut = st.lut();
            let row = y / (r9 + 1);
            let ra = y % (r9 + 1);
            let line = &mut grid[y * 640..(y + 1) * 640];
            if ra >= 8 {
                continue;
            }
            let xoff = 640usize.saturating_sub(nw * hx) / 2 / hx * hx;
            for c in 0..r1 {
                let ma = (start + row * r1 + c) & 0x3FFF;
                let mut addr = (((ma & 0x1FFF) << 3) | ra) as u32;
                if addr & 0x8000 != 0 {
                    addr = addr.wrapping_sub(screenlen as u32);
                }
                let mut b = mem[(addr & 0x7FFF) as usize];
                for p in 0..ppb {
                    let idx = ((b >> 4) & 8) | ((b >> 3) & 4) | ((b >> 2) & 2) | ((b >> 1) & 1);
                    b = (b << 1) | 1;
                    let col = lut[idx as usize];
                    let x0 = xoff + (c * ppb + p) * hx;
                    for k in 0..hx {
                        if x0 + k < 640 {
                            line[x0 + k] = col;
                        }
                    }
                }
            }
        }
        let aspect = 4.0 / 3.0 * (512.0 / (lines as f32 * 2.0)).clamp(0.5, 2.0);
        if gfx == GfxMode::Original {
            let g = expand(&grid, 640, lines, 1, 2);
            let mut s = Screen::new(640, lines * 2, aspect);
            for (o, &i) in s.px.iter_mut().zip(g.iter()) {
                *o = pal[i as usize & 7];
            }
            return s;
        }
        let sc = min_hx.min(2);
        let w = 640 / sc;
        let mut g = vec![0u8; w * lines];
        for y in 0..lines {
            for x in 0..w {
                g[y * w + x] = grid[y * 640 + x * sc];
            }
        }
        let g = expand(&g, w, lines, 1, 2 / sc);
        finish(g, w, lines * 2 / sc, lines, gfx, pal, aspect)
    }

    /// Render the current frame. `screenlen` is the hardware wraparound size.
    pub fn render(&self, mem: &[u8], screenlen: u16, gfx: GfxMode, pal: &[u32; 8]) -> Screen {
        if self.teletext() {
            let scale = if gfx == GfxMode::Original { 1 } else { 2 };
            let (w, h, idx) = self.render_teletext(mem, scale);
            let mut s = Screen::new(w, h, 4.0 / 3.0);
            for (o, &i) in s.px.iter_mut().zip(idx.iter()) {
                *o = pal[i as usize & 7];
            }
            if gfx != GfxMode::Sharp {
                smooth(&mut s);
            }
            if gfx == GfxMode::Crt {
                crt(&mut s, 4);
            }
            if gfx == GfxMode::Glow {
                glow(&mut s);
            }
            return s;
        }
        let (nw0, nh, grid0) = self.render_native(mem, screenlen);
        if nw0 == 0 || nh == 0 {
            return Screen::new(640, 512, 4.0 / 3.0);
        }
        // pixel width from the ULA clock (as the hardware does), centred in a 640-wide line
        let fast = self.ula_ctrl & 0x10 != 0;
        let ppb = nw0 / (self.crtc[1] as usize).max(1);
        let hx0 = ((if fast { 8 } else { 16 }) / ppb.max(1)).max(1);
        let hx = hx0.min(2).max(1);
        let unit = hx0 / hx; // repeat each native pixel this many times at 'hx' granularity
        let nw = 640 / hx;
        let mut grid = vec![0u8; nw * nh];
        let content = (nw0 * unit).min(nw);
        let xoff = (nw - content) / 2;
        for y in 0..nh {
            for x in 0..content {
                grid[y * nw + xoff + x] = grid0[y * nw0 + x / unit];
            }
        }
        let target_w = nw * hx;
        if gfx == GfxMode::Original {
            let g = expand(&grid, nw, nh, hx, 2);
            let mut s = Screen::new(target_w, nh * 2, 4.0 / 3.0 * (nh as f32 * 2.0 / 512.0).recip().min(1.5).max(0.5) * 0.0 + 4.0 / 3.0);
            s.aspect = 4.0 / 3.0 * (512.0 / (nh as f32 * 2.0)).clamp(0.5, 2.0);
            for (o, &i) in s.px.iter_mut().zip(g.iter()) {
                *o = pal[i as usize & 7];
            }
            return s;
        }
        // enhanced: make (near) square cells, then Scale2x up to >= 1280 wide
        let sc = hx.min(2);
        let (w, h) = (0, 0);
        let g = expand(&grid, nw, nh, hx / sc, 2 / sc);
        let _ = (w, h);
        let aspect = 4.0 / 3.0 * (512.0 / (nh as f32 * 2.0)).clamp(0.5, 2.0);
        finish(g, nw * hx / sc, nh * 2 / sc, nh, gfx, pal, aspect)
    }

    /// Bitmap modes: returns native pixel grid of physical colour indices.
    pub fn render_native(&self, mem: &[u8], screenlen: u16) -> (usize, usize, Vec<u8>) {
        let r1 = self.crtc[1] as usize;
        let r6 = self.crtc[6] as usize;
        let r9 = (self.crtc[9] & 31) as usize;
        if r1 == 0 || r6 == 0 || r1 > 128 {
            return (0, 0, vec![]);
        }
        let fast = self.ula_ctrl & 0x10 != 0;
        let field = [10usize, 20, 40, 80][((self.ula_ctrl >> 2) & 3) as usize];
        let ppb = (field / if fast { 10 } else { 5 }).max(1);
        let nw = r1 * ppb;
        let lines = (r6 * (r9 + 1)).min(300);
        let start = ((self.crtc[12] as usize) << 8) | self.crtc[13] as usize;
        let cur = ((self.crtc[14] as usize) << 8) | self.crtc[15] as usize;
        let cur_mode = (self.crtc[10] >> 5) & 3;
        let cur_on = match cur_mode {
            0 => true,
            1 => false,
            2 => (self.frame / 8) % 2 == 0,
            _ => (self.frame / 16) % 2 == 0,
        } && self.ula_ctrl & 0xE0 != 0;
        let cs = (self.crtc[10] & 31) as usize;
        let ce = (self.crtc[11] & 31) as usize;
        let flash = self.ula_ctrl & 1 != 0;
        let mut lut = [0u8; 16];
        for (i, l) in lut.iter_mut().enumerate() {
            let p = self.ula_pal[i];
            let mut c = (p & 7) ^ 7;
            if p & 8 != 0 && flash {
                c ^= 7;
            }
            *l = c;
        }
        let mut grid = vec![0u8; nw * lines];
        let mut y = 0;
        'outer: for row in 0..r6 {
            for ra in 0..=r9 {
                if y >= lines {
                    break 'outer;
                }
                let line = &mut grid[y * nw..(y + 1) * nw];
                if ra < 8 {
                    for c in 0..r1 {
                        let ma = (start + row * r1 + c) & 0x3FFF;
                        let mut addr = (((ma & 0x1FFF) << 3) | ra) as u32;
                        if addr & 0x8000 != 0 {
                            addr = addr.wrapping_sub(screenlen as u32);
                        }
                        let mut b = mem[(addr & 0x7FFF) as usize];
                        let curs = cur_on && ma == cur && ra >= cs && ra <= ce;
                        for p in 0..ppb {
                            let idx = ((b >> 4) & 8) | ((b >> 3) & 4) | ((b >> 2) & 2) | ((b >> 1) & 1);
                            b = (b << 1) | 1;
                            let mut col = lut[idx as usize];
                            if curs {
                                col ^= 7;
                            }
                            line[c * ppb + p] = col;
                        }
                    }
                } else if cur_on {
                    // cursor can sit on the gap lines (mode 3/6 use lines 8,9 for the underline)
                    for c in 0..r1 {
                        let ma = (start + row * r1 + c) & 0x3FFF;
                        if ma == cur && ra >= cs && ra <= ce {
                            for p in 0..ppb {
                                line[c * ppb + p] ^= 7;
                            }
                        }
                    }
                }
                y += 1;
            }
        }
        (nw, lines, grid)
    }

    /// Teletext glyph bitmap at 8x8 source, scale2x'd to 16x16 (character rounding).
    fn tt_glyph(&self, code: u8) -> [u8; 64] {
        let mut src = [0u8; 64];
        let ch = match code {
            0x23 => 0x60, // £
            0x5F => 0x23, // #
            _ => code,
        };
        for r in 0..8 {
            let bits = match code {
                0x60 => if r == 3 { 0xFE } else { 0 }, // long dash
                0x7F => 0xFE,
                _ => self.glyph_row(ch, r),
            };
            for c in 0..8 {
                src[r * 8 + c] = (bits >> (7 - c)) & 1;
            }
        }
        src
    }

    /// Render teletext into an index grid. scale 1 => 640x500, scale 2 => 1280x1000.
    pub fn render_teletext(&self, mem: &[u8], scale: usize) -> (usize, usize, Vec<u8>) {
        let cw = 16 * scale;
        let chh = 20 * scale;
        let w = 40 * cw;
        let h = 25 * chh;
        let mut out = vec![0u8; w * h];
        let r1 = (self.crtc[1] as usize).clamp(1, 40);
        let rows = (self.crtc[6] as usize).clamp(1, 25);
        let start = ((self.crtc[12] as usize) << 8) | self.crtc[13] as usize;
        let cur = ((self.crtc[14] as usize) << 8) | self.crtc[15] as usize;
        let cur_mode = (self.crtc[10] >> 5) & 3;
        let cur_on = match cur_mode {
            0 => true,
            1 => false,
            2 => (self.frame / 8) % 2 == 0,
            _ => (self.frame / 16) % 2 == 0,
        };
        let flash_on = (self.frame % 50) < 37;
        // pre-build glyph caches at the required resolution
        let mut cache: Vec<Vec<u8>> = Vec::with_capacity(96);
        for code in 32u8..128 {
            let g8 = self.tt_glyph(code);
            let mut g = scale2x(&g8, 8, 8); // 16x16 rounded
            let mut gw = 16;
            let mut gh = 16;
            if scale == 2 {
                g = scale2x(&g, gw, gh);
                gw = 32;
                gh = 32;
            }
            let _ = (gw, gh);
            cache.push(g);
        }
        let mut lower_row = false;
        for row in 0..rows {
            let mut fg = 7u8;
            let mut bg = 0u8;
            let mut gfx = false;
            let mut sep = false;
            let mut flash = false;
            let mut dbl = false;
            let mut hold = false;
            let mut held = 32u8;
            let mut held_sep = false;
            let mut conceal = false;
            let mut any_dbl = false;
            for col in 0..40usize {
                let ma = (start + row * r1 + col) & 0x3FFF;
                let addr = 0x7C00 | (ma & 0x3FF);
                let c = if col < r1 { mem[addr] & 0x7F } else { 32 };
                let mut draw = c;
                let mut draw_sep = sep;
                if c < 32 {
                    match c {
                        12 => { dbl = false; }
                        9 => flash = false,
                        24 => conceal = true,
                        25 => sep = false,
                        26 => sep = true,
                        28 => bg = 0,
                        29 => bg = fg,
                        30 => hold = true,
                        _ => {}
                    }
                    if hold && gfx { draw = held; draw_sep = held_sep; } else { draw = 32; }
                }
                // draw cell
                let x0 = col * cw;
                let y0 = row * chh;
                let show_fg = !(flash && !flash_on) && !conceal;
                let cell_dbl = dbl;
                if cell_dbl { any_dbl = true; }
                for py in 0..chh {
                    // source row within character (0..chh) depending on double height
                    let sy = if lower_row {
                        if cell_dbl { (py + chh) / 2 } else { usize::MAX }
                    } else if cell_dbl {
                        py / 2
                    } else {
                        py
                    };
                    let o = (y0 + py) * w + x0;
                    for px in 0..cw {
                        let on = sy != usize::MAX && show_fg && self.tt_pixel(draw, gfx, draw_sep, px, sy, scale, &cache);
                        out[o + px] = if on { fg } else { bg };
                    }
                }
                if cur_on && ma == cur {
                    for py in (chh - 2 * scale)..chh {
                        let o = (y0 + py) * w + x0;
                        for px in 0..cw {
                            out[o + px] ^= 7;
                        }
                    }
                }
                if c >= 32 && gfx && (c & 0x20) != 0 {
                    held = c;
                    held_sep = sep;
                }
                if c < 32 {
                    match c {
                        1..=7 => { fg = c; gfx = false; conceal = false; held = 32; }
                        17..=23 => { fg = c - 16; gfx = true; conceal = false; }
                        8 => flash = true,
                        13 => { dbl = true; held = 32; }
                        31 => hold = false,
                        _ => {}
                    }
                }
            }
            lower_row = if lower_row { false } else { any_dbl };
        }
        (w, h, out)
    }

    fn tt_pixel(&self, c: u8, gfx: bool, sep: bool, px: usize, py: usize, scale: usize, cache: &[Vec<u8>]) -> bool {
        if c < 32 {
            return false;
        }
        if gfx && (c & 0x20) != 0 {
            // mosaic: 2 columns x 3 rows; row heights 6/8/6 (x scale)
            let col = if px < 8 * scale { 0 } else { 1 };
            let r = if py < 6 * scale { 0 } else if py < 14 * scale { 1 } else { 2 };
            let bit = match (r, col) {
                (0, 0) => 0x01, (0, 1) => 0x02,
                (1, 0) => 0x04, (1, 1) => 0x08,
                (2, 0) => 0x10, _ => 0x40,
            };
            if c & bit == 0 {
                return false;
            }
            if sep {
                let lx = px - col * 8 * scale;
                let (ry0, rh) = match r { 0 => (0, 6), 1 => (6, 8), _ => (14, 6) };
                let ly = py - ry0 * scale;
                if lx < 2 * scale || ly >= (rh - 2) * scale {
                    return false;
                }
            }
            return true;
        }
        let gs = 16 * scale;
        let top = 2 * scale;
        if py < top || py >= top + gs {
            return false;
        }
        cache[(c - 32) as usize][(py - top) * gs + px] != 0
    }
}

/// Shared enhancement pipeline: Scale2x up to >= 1280 wide, palette, then smoothing / CRT / glow.
pub fn finish(mut g: Vec<u8>, mut w: usize, mut h: usize, native_lines: usize, gfx: GfxMode, pal: &[u32; 8], aspect: f32) -> Screen {
    while w < 1280 {
        g = scale2x(&g, w, h);
        w *= 2;
        h *= 2;
    }
    let mut s = Screen::new(w, h, aspect);
    for (o, &i) in s.px.iter_mut().zip(g.iter()) {
        *o = pal[i as usize & 7];
    }
    if gfx != GfxMode::Sharp {
        smooth(&mut s);
    }
    if gfx == GfxMode::Crt {
        crt(&mut s, h / native_lines.max(1));
    }
    if gfx == GfxMode::Glow {
        glow(&mut s);
    }
    s
}

/// Vector-monitor glow: a soft bloom around bright pixels, added back over the image.
pub fn glow(s: &mut Screen) {
    let (w, h) = (s.w, s.h);
    let f = 4;
    let (sw, sh) = (w / f, h / f);
    let mut small = vec![[0f32; 3]; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let mut acc = [0f32; 3];
            for yy in 0..f {
                for xx in 0..f {
                    let p = s.px[(y * f + yy) * w + x * f + xx];
                    acc[0] += ((p >> 16) & 255) as f32;
                    acc[1] += ((p >> 8) & 255) as f32;
                    acc[2] += (p & 255) as f32;
                }
            }
            let n = (f * f) as f32;
            small[y * sw + x] = [acc[0] / n, acc[1] / n, acc[2] / n];
        }
    }
    // two passes of separable box blur
    for _ in 0..2 {
        let r = 3i32;
        let mut tmp = small.clone();
        for y in 0..sh {
            for x in 0..sw {
                let mut a = [0f32; 3];
                let mut n = 0.0;
                for k in -r..=r {
                    let xx = x as i32 + k;
                    if xx >= 0 && (xx as usize) < sw {
                        let v = small[y * sw + xx as usize];
                        a[0] += v[0]; a[1] += v[1]; a[2] += v[2];
                        n += 1.0;
                    }
                }
                tmp[y * sw + x] = [a[0] / n, a[1] / n, a[2] / n];
            }
        }
        for y in 0..sh {
            for x in 0..sw {
                let mut a = [0f32; 3];
                let mut n = 0.0;
                for k in -r..=r {
                    let yy = y as i32 + k;
                    if yy >= 0 && (yy as usize) < sh {
                        let v = tmp[yy as usize * sw + x];
                        a[0] += v[0]; a[1] += v[1]; a[2] += v[2];
                        n += 1.0;
                    }
                }
                small[y * sw + x] = [a[0] / n, a[1] / n, a[2] / n];
            }
        }
    }
    for y in 0..h {
        let fy = (y as f32 / f as f32 - 0.5).max(0.0);
        let y0 = (fy as usize).min(sh - 1);
        let y1 = (y0 + 1).min(sh - 1);
        let ty = fy - y0 as f32;
        for x in 0..w {
            let fx = (x as f32 / f as f32 - 0.5).max(0.0);
            let x0 = (fx as usize).min(sw - 1);
            let x1 = (x0 + 1).min(sw - 1);
            let tx = fx - x0 as f32;
            let p = s.px[y * w + x];
            let mut out = 0u32;
            for (ci, sh_) in [(0usize, 16u32), (1, 8), (2, 0)] {
                let a = small[y0 * sw + x0][ci] * (1.0 - tx) + small[y0 * sw + x1][ci] * tx;
                let b = small[y1 * sw + x0][ci] * (1.0 - tx) + small[y1 * sw + x1][ci] * tx;
                let bl = a * (1.0 - ty) + b * ty;
                let base = ((p >> sh_) & 255) as f32;
                let v = (base + bl * 1.6).min(255.0) as u32;
                out |= v << sh_;
            }
            s.px[y * w + x] = out;
        }
    }
}

/// nearest-neighbour expansion of an index grid
pub fn expand(src: &[u8], w: usize, h: usize, fx: usize, fy: usize) -> Vec<u8> {
    if fx == 1 && fy == 1 {
        return src.to_vec();
    }
    let ow = w * fx;
    let mut out = vec![0u8; ow * h * fy];
    for y in 0..h {
        let srow = &src[y * w..(y + 1) * w];
        let base = y * fy * ow;
        for (x, &v) in srow.iter().enumerate() {
            for k in 0..fx {
                out[base + x * fx + k] = v;
            }
        }
        for r in 1..fy {
            out.copy_within(base..base + ow, base + r * ow);
        }
    }
    out
}

/// Scale2x / EPX on an index grid: doubles resolution and rounds diagonal edges.
pub fn scale2x(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let ow = w * 2;
    let mut out = vec![0u8; ow * h * 2];
    for y in 0..h {
        for x in 0..w {
            let e = src[y * w + x];
            let b = if y > 0 { src[(y - 1) * w + x] } else { e };
            let hh = if y + 1 < h { src[(y + 1) * w + x] } else { e };
            let d = if x > 0 { src[y * w + x - 1] } else { e };
            let f = if x + 1 < w { src[y * w + x + 1] } else { e };
            let (e0, e1, e2, e3) = if b != hh && d != f {
                (
                    if d == b { d } else { e },
                    if b == f { f } else { e },
                    if d == hh { d } else { e },
                    if hh == f { f } else { e },
                )
            } else {
                (e, e, e, e)
            };
            let o = (y * 2) * ow + x * 2;
            out[o] = e0;
            out[o + 1] = e1;
            out[o + ow] = e2;
            out[o + ow + 1] = e3;
        }
    }
    out
}

#[inline]
fn blend(a: u32, b: u32, wa: u32, wb: u32) -> u32 {
    let t = wa + wb;
    let r = (((a >> 16) & 255) * wa + ((b >> 16) & 255) * wb) / t;
    let g = (((a >> 8) & 255) * wa + ((b >> 8) & 255) * wb) / t;
    let bl = ((a & 255) * wa + (b & 255) * wb) / t;
    (r << 16) | (g << 8) | bl
}

/// Edge-aware anti-aliasing: softens only where colours change.
pub fn smooth(s: &mut Screen) {
    let w = s.w;
    let h = s.h;
    let src = s.px.clone();
    for y in 1..h.saturating_sub(1) {
        for x in 1..w - 1 {
            let i = y * w + x;
            let c = src[i];
            let l = src[i - 1];
            let r = src[i + 1];
            let u = src[i - w];
            let d = src[i + w];
            if l == c && r == c && u == c && d == c {
                continue;
            }
            let avg = blend(blend(l, r, 1, 1), blend(u, d, 1, 1), 1, 1);
            s.px[i] = blend(c, avg, 5, 3);
        }
    }
}

/// CRT look: scanline shading and a little horizontal glow.
pub fn crt(s: &mut Screen, line_h: usize) {
    let w = s.w;
    let lh = line_h.max(2);
    for y in 0..s.h {
        let phase = y % lh;
        let f = if phase == lh - 1 { 62 } else if phase == 0 { 92 } else { 100 };
        let row = &mut s.px[y * w..(y + 1) * w];
        let mut prev = row[0];
        for x in 0..w {
            let c = row[x];
            let next = if x + 1 < w { row[x + 1] } else { c };
            let g = blend(blend(prev, next, 1, 1), c, 1, 2);
            prev = c;
            let r = (((g >> 16) & 255) * f / 100).min(255);
            let gg = (((g >> 8) & 255) * f / 100).min(255);
            let b = ((g & 255) * f / 100).min(255);
            row[x] = (r << 16) | (gg << 8) | b;
        }
    }
}
