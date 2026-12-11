//! Software renderer for Starwright: z-buffered flat-shaded polygons, planets, sun, text.

use super::math::{fbm, v3, Orient, V3};
use super::models::Model;

pub const W: usize = 1280;
pub const H: usize = 720;
pub const VIEW_H: usize = 520;
pub const FOCAL: f32 = 640.0;
pub const CX: f32 = 640.0;
pub const CY: f32 = 260.0;
const NEAR: f32 = 4.0;

pub struct Canvas {
    pub px: Vec<u32>,
    pub z: Vec<f32>,
    pub font: Vec<u8>,
}

#[inline]
pub fn rgb(r: f32, g: f32, b: f32) -> u32 {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u32;
    (c(r) << 16) | (c(g) << 8) | c(b)
}
#[inline]
pub fn split(c: u32) -> (f32, f32, f32) {
    (((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0)
}
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let (ar, ag, ab) = split(a);
    let (br, bg, bb) = split(b);
    rgb(ar + (br - ar) * t, ag + (bg - ag) * t, ab + (bb - ab) * t)
}
pub fn add(a: u32, b: u32, t: f32) -> u32 {
    let (ar, ag, ab) = split(a);
    let (br, bg, bb) = split(b);
    rgb(ar + br * t, ag + bg * t, ab + bb * t)
}

pub fn project(p: V3) -> Option<(f32, f32)> {
    if p.z < NEAR {
        return None;
    }
    Some((CX + p.x / p.z * FOCAL, CY - p.y / p.z * FOCAL))
}

impl Canvas {
    pub fn new(font: &[u8]) -> Self {
        Canvas { px: vec![0; W * H], z: vec![0.0; W * VIEW_H], font: font.to_vec() }
    }
    pub fn clear_view(&mut self, col: u32) {
        self.px[..W * VIEW_H].fill(col);
        self.z.fill(0.0);
    }
    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, col: u32) {
        for yy in y.max(0)..(y + h).min(H as i32) {
            let row = yy as usize * W;
            for xx in x.max(0)..(x + w).min(W as i32) {
                self.px[row + xx as usize] = col;
            }
        }
    }
    pub fn blend_rect(&mut self, x: i32, y: i32, w: i32, h: i32, col: u32, t: f32) {
        for yy in y.max(0)..(y + h).min(H as i32) {
            let row = yy as usize * W;
            for xx in x.max(0)..(x + w).min(W as i32) {
                let i = row + xx as usize;
                self.px[i] = mix(self.px[i], col, t);
            }
        }
    }
    #[inline]
    pub fn plot(&mut self, x: i32, y: i32, col: u32) {
        if x >= 0 && y >= 0 && (x as usize) < W && (y as usize) < H {
            self.px[y as usize * W + x as usize] = col;
        }
    }
    #[inline]
    pub fn plot_add(&mut self, x: i32, y: i32, col: u32, t: f32) {
        if x >= 0 && y >= 0 && (x as usize) < W && (y as usize) < H {
            let i = y as usize * W + x as usize;
            self.px[i] = add(self.px[i], col, t);
        }
    }
    /// anti-aliased-ish thick line (Wu-style by sampling), clipped to [y0,y1)
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, col: u32, width: f32, clip_y: (i32, i32)) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        let steps = len.ceil() as i32;
        let hw = width * 0.5;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = x0 + dx * t;
            let y = y0 + dy * t;
            let r = hw.ceil() as i32 + 1;
            for oy in -r..=r {
                for ox in -r..=r {
                    let px = x.round() as i32 + ox;
                    let py = y.round() as i32 + oy;
                    if py < clip_y.0 || py >= clip_y.1 {
                        continue;
                    }
                    let d = ((px as f32 - x).powi(2) + (py as f32 - y).powi(2)).sqrt();
                    let a = (hw + 0.5 - d).clamp(0.0, 1.0);
                    if a > 0.0 && px >= 0 && (px as usize) < W {
                        let idx = py as usize * W + px as usize;
                        self.px[idx] = mix(self.px[idx], col, a);
                    }
                }
            }
        }
    }
    pub fn glow_dot(&mut self, x: f32, y: f32, r: f32, col: u32, strength: f32, clip_h: usize) {
        let ri = r.ceil() as i32;
        for oy in -ri..=ri {
            for ox in -ri..=ri {
                let px = x as i32 + ox;
                let py = y as i32 + oy;
                if px < 0 || py < 0 || px as usize >= W || py as usize >= clip_h {
                    continue;
                }
                let d = ((ox * ox + oy * oy) as f32).sqrt() / r;
                if d < 1.0 {
                    let a = (1.0 - d).powi(2) * strength;
                    let i = py as usize * W + px as usize;
                    self.px[i] = add(self.px[i], col, a);
                }
            }
        }
    }
    pub fn circle(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, col: u32, steps: usize, dashed: bool) {
        let mut prev: Option<(f32, f32)> = None;
        for i in 0..=steps {
            let a = i as f32 / steps as f32 * std::f32::consts::TAU;
            let p = (cx + rx * a.cos(), cy + ry * a.sin());
            if let Some(q) = prev {
                if !dashed || i % 2 == 0 {
                    self.line(q.0, q.1, p.0, p.1, col, 1.5, (0, H as i32));
                }
            }
            prev = Some(p);
        }
    }

    pub fn text(&mut self, x: i32, y: i32, s: &str, col: u32, scale: i32) {
        for (i, ch) in s.chars().enumerate() {
            let c = ch as u32;
            let c = if (32..128).contains(&c) { c as usize } else { 63 };
            for r in 0..8 {
                let bits = self.font[(c - 32) * 8 + r];
                for b in 0..8 {
                    if bits & (0x80 >> b) != 0 {
                        self.fill_rect(x + (i as i32 * 8 + b) * scale, y + r as i32 * scale, scale, scale, col);
                    }
                }
            }
        }
    }
    /// text at a fractional scale (e.g. 1.5 for 12-pixel characters)
    pub fn text_f(&mut self, x: f32, y: f32, s: &str, col: u32, scale: f32) {
        for (i, ch) in s.chars().enumerate() {
            let c = ch as u32;
            let c = if (32..128).contains(&c) { c as usize } else { 63 };
            for r in 0..8 {
                let bits = self.font[(c - 32) * 8 + r];
                for b in 0..8 {
                    if bits & (0x80 >> b) != 0 {
                        let x0 = (x + (i as f32 * 8.0 + b as f32) * scale).round() as i32;
                        let x1 = (x + (i as f32 * 8.0 + b as f32 + 1.0) * scale).round() as i32;
                        let y0 = (y + r as f32 * scale).round() as i32;
                        let y1 = (y + (r as f32 + 1.0) * scale).round() as i32;
                        self.fill_rect(x0, y0, x1 - x0, y1 - y0, col);
                    }
                }
            }
        }
    }
    pub fn text_c(&mut self, cx: i32, y: i32, s: &str, col: u32, scale: i32) {
        let w = s.chars().count() as i32 * 8 * scale;
        self.text(cx - w / 2, y, s, col, scale);
    }

    // ---------------- 3D ----------------
    fn tri(&mut self, a: (f32, f32, f32), b: (f32, f32, f32), c: (f32, f32, f32), col: u32) {
        // a/b/c = (sx, sy, 1/z)
        let minx = a.0.min(b.0).min(c.0).floor().max(0.0) as i32;
        let maxx = a.0.max(b.0).max(c.0).ceil().min(W as f32 - 1.0) as i32;
        let miny = a.1.min(b.1).min(c.1).floor().max(0.0) as i32;
        let maxy = a.1.max(b.1).max(c.1).ceil().min(VIEW_H as f32 - 1.0) as i32;
        if minx > maxx || miny > maxy {
            return;
        }
        let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        if area.abs() < 1e-6 {
            return;
        }
        let inv = 1.0 / area;
        for y in miny..=maxy {
            let py = y as f32 + 0.5;
            // find span by solving edge functions along the row
            let mut xs = minx as f32;
            let mut xe = maxx as f32 + 1.0;
            for (p, q) in [(a, b), (b, c), (c, a)] {
                // edge function e(x) = (q.0-p.0)*(py-p.1) - (q.1-p.1)*(x-p.0), sign should match area
                let k = -(q.1 - p.1);
                let m = (q.0 - p.0) * (py - p.1) + (q.1 - p.1) * p.0;
                let sgn = area.signum();
                // need sgn*(k*x + m) >= 0
                let kk = k * sgn;
                let mm = m * sgn;
                if kk.abs() < 1e-9 {
                    if mm < 0.0 {
                        xs = 1.0;
                        xe = 0.0;
                    }
                } else if kk > 0.0 {
                    xs = xs.max(-mm / kk);
                } else {
                    xe = xe.min(-mm / kk);
                }
            }
            let x0 = (xs - 0.5).ceil().max(minx as f32) as i32;
            let x1 = (xe - 0.5).floor().min(maxx as f32) as i32;
            if x0 > x1 {
                continue;
            }
            let row = y as usize * W;
            for x in x0..=x1 {
                let pxf = x as f32 + 0.5;
                let w0 = ((b.0 - pxf) * (c.1 - py) - (b.1 - py) * (c.0 - pxf)) * inv;
                let w1 = ((c.0 - pxf) * (a.1 - py) - (c.1 - py) * (a.0 - pxf)) * inv;
                let w2 = 1.0 - w0 - w1;
                let iz = a.2 * w0 + b.2 * w1 + c.2 * w2;
                let i = row + x as usize;
                if iz > self.z[i] {
                    self.z[i] = iz;
                    self.px[i] = col;
                }
            }
        }
    }

    /// Draw a model. `light` = unit vector towards the sun (player frame).
    #[allow(clippy::too_many_arguments)]
    pub fn model(&mut self, m: &Model, pos: V3, o: &Orient, light: V3, color: u32, flash: f32, cloak: f32) {
        if pos.z + m.radius < NEAR {
            return;
        }
        // whole-object frustum cull
        if let Some((sx, sy)) = project(pos) {
            let r = m.radius / pos.z * FOCAL;
            if sx + r < 0.0 || sx - r > W as f32 || sy + r < 0.0 || sy - r > VIEW_H as f32 {
                return;
            }
            if r < 0.7 {
                self.plot(sx as i32, sy as i32, color);
                return;
            }
        }
        let verts: Vec<V3> = m.verts.iter().map(|&v| pos + o.apply(v)).collect();
        let (br, bg, bb) = split(color);
        for (fi, f) in m.faces.iter().enumerate() {
            let n = o.apply(f.normal);
            let p0 = verts[f.idx[0]];
            if n.dot(p0) >= 0.0 {
                continue; // back face
            }
            let diff = n.dot(light).max(0.0);
            let view = (-p0).norm();
            let half = (light + view).norm();
            let spec = n.dot(half).max(0.0).powi(24) * 0.35;
            let amb = 0.22;
            let fill = n.dot(view).max(0.0) * 0.22; // soft headlight so shadow sides still read
            let k = (amb + fill + diff * 0.78) * f.tint;
            let mut c = rgb(br * k + spec, bg * k + spec, bb * k + spec + 0.02);
            let _ = fi;
            if flash > 0.0 {
                c = mix(c, 0xFFFFFF, flash);
            }
            if cloak > 0.0 {
                c = mix(c, 0x0A0C14, cloak);
            }
            // clip polygon against near plane
            let mut poly: Vec<V3> = Vec::with_capacity(f.idx.len() + 2);
            let n_ = f.idx.len();
            for k in 0..n_ {
                let a = verts[f.idx[k]];
                let b = verts[f.idx[(k + 1) % n_]];
                if a.z >= NEAR {
                    poly.push(a);
                }
                if (a.z >= NEAR) != (b.z >= NEAR) {
                    let t = (NEAR - a.z) / (b.z - a.z);
                    poly.push(a + (b - a) * t);
                }
            }
            if poly.len() < 3 {
                continue;
            }
            let sp: Vec<(f32, f32, f32)> = poly
                .iter()
                .map(|p| (CX + p.x / p.z * FOCAL, CY - p.y / p.z * FOCAL, 1.0 / p.z))
                .collect();
            for k in 1..sp.len() - 1 {
                self.tri(sp[0], sp[k], sp[k + 1], c);
            }
        }
    }

    /// Docking slot: a dark inset rectangle with lit edges on the station's front face.
    pub fn slot(&mut self, pos: V3, o: &Orient, z: f32, hw: f32, hh: f32) {
        let n = o.nose;
        let c = pos + o.apply(v3(0.0, 0.0, z));
        if n.dot(c) >= 0.0 {
            return;
        }
        let q: Vec<V3> = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].iter().map(|&(x, y)| pos + o.apply(v3(x, y, z + 1.0))).collect();
        if q.iter().any(|p| p.z < NEAR) {
            return;
        }
        let sp: Vec<(f32, f32, f32)> = q.iter().map(|p| (CX + p.x / p.z * FOCAL, CY - p.y / p.z * FOCAL, 1.0 / p.z + 1e-7)).collect();
        self.tri(sp[0], sp[1], sp[2], 0x05070C);
        self.tri(sp[0], sp[2], sp[3], 0x05070C);
        for k in 0..4 {
            let (a, b) = (sp[k], sp[(k + 1) % 4]);
            self.line(a.0, a.1, b.0, b.1, 0x60D0FF, 1.6, (0, VIEW_H as i32));
        }
    }

    /// Shaded procedural planet. `rot` turns the surface pattern.
    pub fn planet(&mut self, pos: V3, radius: f32, light: V3, seed: u32, hue: u32, rot: f32) {
        if pos.z <= radius * 0.2 {
            return;
        }
        let d2 = pos.dot(pos);
        if d2 <= radius * radius {
            return;
        }
        let Some((sx, sy)) = project(pos) else { return };
        // conservative screen bound (off-axis spheres project to ellipses)
        let sr = radius / (d2 - radius * radius).sqrt() * FOCAL * (1.0 + (sx - CX).abs().max((sy - CY).abs()) / FOCAL) * 1.15;
        let (mut x0, mut x1, mut y0, mut y1) = (
            (sx - sr).floor().max(0.0) as i32,
            (sx + sr).ceil().min(W as f32 - 1.0) as i32,
            (sy - sr).floor().max(0.0) as i32,
            (sy + sr).ceil().min(VIEW_H as f32 - 1.0) as i32,
        );
        if sr > 260.0 {
            // big and close: just test the whole view
            x0 = 0;
            x1 = W as i32 - 1;
            y0 = 0;
            y1 = VIEW_H as i32 - 1;
        }
        if x0 > x1 || y0 > y1 {
            return;
        }
        let palettes: [[u32; 3]; 10] = [
            [0x1F4FA8, 0x3E8F3A, 0xD9D2B0], // ocean world
            [0x8A3B1E, 0xC9763A, 0xF0C080], // desert
            [0x2B6B6B, 0x6FB5A8, 0xE8F4F0], // ice / teal
            [0x4A2A6E, 0x8A5AB8, 0xE0C8F0], // violet gas
            [0x3A4A1E, 0x7A8A3A, 0xC8C890], // jungle
            [0x6A6A72, 0xA0A0A8, 0xE0E0E6], // rock
            [0x5A1A10, 0xA8402A, 0xF0A070], // iron red
            [0x10404A, 0x2A8A70, 0xC0E8A0], // shallow seas
            [0x5A4A20, 0xB89A50, 0xF4E4B0], // ochre banded
            [0x1A2A5A, 0x4A6AC0, 0xD0E0FF], // deep blue ice
        ];
        // every world gets its own variation: half the systems use the extra
        // palettes, and each is tinted, clouded, and given an atmosphere by its seed
        let mut sr_ = seed.wrapping_mul(2654435761).rotate_left(7);
        let mut next = || { sr_ ^= sr_ << 13; sr_ ^= sr_ >> 17; sr_ ^= sr_ << 5; (sr_ & 0xFFFF) as f32 / 65535.0 };
        let idx = if next() < 0.45 { 6 + hue as usize % 4 } else { hue as usize % 6 };
        let tints = [0xFF8040, 0x40FF80, 0x4080FF, 0xFF40C0, 0xFFE040, 0x40E0E0];
        let tint = tints[(next() * 5.99) as usize];
        let ta = next() * 0.3;
        let pal = palettes[idx].map(|c| mix(c, tint, ta));
        let cloud_cut = 0.45 + next() * 0.2;
        let land = 0.40 + next() * 0.16;
        let atmos = [0x5A8AE0, 0x80E0C0, 0xE0A070, 0xC080F0, 0xA0C0FF][(next() * 4.99) as usize];
        let step = if sr > 520.0 { 3 } else if sr > 200.0 { 2 } else { 1 };
        let dz = 1.0f32;
        let mut y = y0;
        while y <= y1 {
            let mut x = x0;
            while x <= x1 {
                // ray through pixel
                let dir = v3((x as f32 + 0.5 - CX) / FOCAL, -(y as f32 + 0.5 - CY) / FOCAL, dz).norm();
                let b = dir.dot(pos);
                let c = d2 - radius * radius;
                let disc = b * b - c;
                if disc > 0.0 {
                    let t = b - disc.sqrt();
                    let hit = dir * t;
                    let n = (hit - pos) * (1.0 / radius);
                    let lit = n.dot(light);
                    let local = n.roty(rot);
                    let h = fbm(local * 2.6, seed);
                    let base = if h < land { pal[0] } else if h < land + 0.14 { mix(pal[0], pal[1], (h - land) / 0.14) } else { mix(pal[1], pal[2], ((h - land - 0.14) / 0.3).min(1.0)) };
                    let cloud = (super::math::noise3(local * 5.0 + v3(rot, 0.0, 0.0), seed + 99) * 0.65
                        + super::math::noise3(local * 10.3, seed + 98) * 0.35
                        - cloud_cut)
                        .max(0.0)
                        * 2.2;
                    let mut col = mix(base, 0xFFFFFF, cloud.min(0.8));
                    let shade = (lit * 0.9 + 0.1).max(0.03);
                    let (r, g, bb) = split(col);
                    col = rgb(r * shade, g * shade, bb * shade);
                    // atmosphere rim
                    let rim = (1.0 - (-n.dot(dir)).max(0.0)).powi(3);
                    col = add(col, atmos, rim * 0.55 * (lit + 0.3).clamp(0.0, 1.0));
                    let iz = 1.0 / t;
                    for yy in y..(y + step).min(y1 + 1) {
                        for xx in x..(x + step).min(x1 + 1) {
                            let i = yy as usize * W + xx as usize;
                            if iz > self.z[i] {
                                self.z[i] = iz;
                                self.px[i] = col;
                            }
                        }
                    }
                }
                x += step;
            }
            y += step;
        }
    }

    pub fn sun(&mut self, pos: V3, radius: f32, col: u32) {
        let Some((sx, sy)) = project(pos) else { return };
        let d = pos.len();
        let sr = (radius / d * FOCAL).max(2.0);
        let glow = sr * 4.0;
        let x0 = (sx - glow).max(0.0) as i32;
        let x1 = (sx + glow).min(W as f32 - 1.0) as i32;
        let y0 = (sy - glow).max(0.0) as i32;
        let y1 = (sy + glow).min(VIEW_H as f32 - 1.0) as i32;
        let iz = 1.0 / d;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let r = ((x as f32 - sx).powi(2) + (y as f32 - sy).powi(2)).sqrt();
                let i = y as usize * W + x as usize;
                if r <= sr {
                    if iz > self.z[i] {
                        self.z[i] = iz;
                        let core = 1.0 - (r / sr) * 0.4;
                        self.px[i] = mix(col, 0xFFFFF0, core * 0.7);
                    }
                } else if r < glow && self.z[i] == 0.0 {
                    let a = (1.0 - (r - sr) / (glow - sr)).powi(2) * 0.85;
                    self.px[i] = add(self.px[i], col, a);
                }
            }
        }
    }
}
