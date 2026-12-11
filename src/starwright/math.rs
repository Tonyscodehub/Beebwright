//! Small 3D maths kit for Starwright.

use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub fn dot(self, o: V3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: V3) -> V3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V3 {
        let l = self.len();
        if l > 1e-9 { self * (1.0 / l) } else { v3(0.0, 0.0, 1.0) }
    }
    pub fn rotx(self, a: f32) -> V3 {
        let (s, c) = a.sin_cos();
        v3(self.x, self.y * c - self.z * s, self.y * s + self.z * c)
    }
    pub fn roty(self, a: f32) -> V3 {
        let (s, c) = a.sin_cos();
        v3(self.x * c + self.z * s, self.y, -self.x * s + self.z * c)
    }
    pub fn rotz(self, a: f32) -> V3 {
        let (s, c) = a.sin_cos();
        v3(self.x * c - self.y * s, self.x * s + self.y * c, self.z)
    }
    /// rotate about an arbitrary unit axis (Rodrigues)
    pub fn rot_axis(self, k: V3, a: f32) -> V3 {
        let (s, c) = a.sin_cos();
        self * c + k.cross(self) * s + k * (k.dot(self) * (1.0 - c))
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 { v3(self.x + o.x, self.y + o.y, self.z + o.z) }
}
impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 { v3(self.x - o.x, self.y - o.y, self.z - o.z) }
}
impl Mul<f32> for V3 {
    type Output = V3;
    fn mul(self, s: f32) -> V3 { v3(self.x * s, self.y * s, self.z * s) }
}
impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 { v3(-self.x, -self.y, -self.z) }
}

/// Orientation: three orthonormal vectors in the player's frame.
#[derive(Clone, Copy, Debug)]
pub struct Orient {
    pub side: V3,
    pub roof: V3,
    pub nose: V3,
}

impl Default for Orient {
    fn default() -> Self {
        Orient { side: v3(1.0, 0.0, 0.0), roof: v3(0.0, 1.0, 0.0), nose: v3(0.0, 0.0, 1.0) }
    }
}

impl Orient {
    /// facing a direction with a roughly-up hint
    pub fn facing(nose: V3, up: V3) -> Self {
        let nose = nose.norm();
        let mut side = up.cross(nose);
        if side.len() < 1e-4 {
            side = v3(0.0, 0.0, 1.0).cross(nose);
        }
        let side = side.norm();
        let roof = nose.cross(side).norm();
        Orient { side, roof, nose }
    }
    /// model space -> player frame direction
    pub fn apply(&self, p: V3) -> V3 {
        self.side * p.x + self.roof * p.y + self.nose * p.z
    }
    /// player frame direction -> model space
    pub fn inv(&self, p: V3) -> V3 {
        v3(p.dot(self.side), p.dot(self.roof), p.dot(self.nose))
    }
    pub fn map(&mut self, f: impl Fn(V3) -> V3) {
        self.side = f(self.side);
        self.roof = f(self.roof);
        self.nose = f(self.nose);
    }
    pub fn orthonormalize(&mut self) {
        self.nose = self.nose.norm();
        self.side = self.roof.cross(self.nose).norm();
        self.roof = self.nose.cross(self.side).norm();
    }
    /// rotate about own axes (pitch about side, roll about nose, yaw about roof)
    pub fn turn(&mut self, pitch: f32, roll: f32, yaw: f32) {
        if pitch != 0.0 {
            let ax = self.side;
            self.nose = self.nose.rot_axis(ax, -pitch);
            self.roof = self.roof.rot_axis(ax, -pitch);
        }
        if roll != 0.0 {
            let ax = self.nose;
            self.side = self.side.rot_axis(ax, roll);
            self.roof = self.roof.rot_axis(ax, roll);
        }
        if yaw != 0.0 {
            let ax = self.roof;
            self.nose = self.nose.rot_axis(ax, yaw);
            self.side = self.side.rot_axis(ax, yaw);
        }
        self.orthonormalize();
    }
}

/// Deterministic RNG (splitmix64).
#[derive(Clone)]
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }
    pub fn below(&mut self, n: u32) -> u32 {
        if n == 0 { 0 } else { (self.next() % n as u64) as u32 }
    }
    pub fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
    pub fn unit(&mut self) -> V3 {
        loop {
            let v = v3(self.range(-1.0, 1.0), self.range(-1.0, 1.0), self.range(-1.0, 1.0));
            let l = v.len();
            if l > 0.1 && l <= 1.0 {
                return v * (1.0 / l);
            }
        }
    }
}

/// cheap 3D value noise, 0..1
pub fn noise3(p: V3, seed: u32) -> f32 {
    fn h(x: i32, y: i32, z: i32, s: u32) -> f32 {
        let mut n = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263) ^ (z as u32).wrapping_mul(2147483647) ^ s.wrapping_mul(144665);
        n = (n ^ (n >> 13)).wrapping_mul(1274126177);
        ((n ^ (n >> 16)) & 0xFFFF) as f32 / 65535.0
    }
    let (xi, yi, zi) = (p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
    let (xf, yf, zf) = (p.x - p.x.floor(), p.y - p.y.floor(), p.z - p.z.floor());
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v, w) = (s(xf), s(yf), s(zf));
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let c000 = h(xi, yi, zi, seed);
    let c100 = h(xi + 1, yi, zi, seed);
    let c010 = h(xi, yi + 1, zi, seed);
    let c110 = h(xi + 1, yi + 1, zi, seed);
    let c001 = h(xi, yi, zi + 1, seed);
    let c101 = h(xi + 1, yi, zi + 1, seed);
    let c011 = h(xi, yi + 1, zi + 1, seed);
    let c111 = h(xi + 1, yi + 1, zi + 1, seed);
    l(l(l(c000, c100, u), l(c010, c110, u), v), l(l(c001, c101, u), l(c011, c111, u), v), w)
}

pub fn fbm(p: V3, seed: u32) -> f32 {
    let mut a = 0.5;
    let mut f = 1.0;
    let mut t = 0.0;
    for o in 0..4 {
        t += a * noise3(p * f, seed + o);
        a *= 0.5;
        f *= 2.03;
    }
    t / 0.9375
}
