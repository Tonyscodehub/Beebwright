//! Original ship and object designs for Starwright, built as convex hulls of point clouds.

use super::math::{v3, Rng, V3};

pub struct Face {
    pub idx: Vec<usize>,
    pub normal: V3,
    pub tint: f32,
}

pub struct Model {
    pub verts: Vec<V3>,
    pub faces: Vec<Face>,
    pub radius: f32,
    pub color: u32,
    /// face index of the docking slot (stations)
    pub slot: Option<usize>,
}

/// Incremental 3D convex hull (fine for a few dozen points).
pub fn hull(pts: &[V3]) -> Vec<Vec<usize>> {
    let n = pts.len();
    let eps = 1e-4;
    // initial tetrahedron
    let mut a = 0;
    let mut b = 1;
    for i in 0..n {
        if (pts[i] - pts[a]).len() > (pts[b] - pts[a]).len() { b = i }
    }
    let mut c = usize::MAX;
    let mut best = 0.0;
    for i in 0..n {
        let ar = (pts[b] - pts[a]).cross(pts[i] - pts[a]).len();
        if ar > best { best = ar; c = i }
    }
    let mut d = usize::MAX;
    best = 0.0;
    let nrm = (pts[b] - pts[a]).cross(pts[c] - pts[a]);
    for i in 0..n {
        let v = nrm.dot(pts[i] - pts[a]).abs();
        if v > best { best = v; d = i }
    }
    let _ = &mut a;
    let centroid = (pts[a] + pts[b] + pts[c] + pts[d]) * 0.25;
    let mut tris: Vec<[usize; 3]> = Vec::new();
    let add = |t: [usize; 3], tris: &mut Vec<[usize; 3]>| {
        let nn = (pts[t[1]] - pts[t[0]]).cross(pts[t[2]] - pts[t[0]]);
        if nn.dot(pts[t[0]] - centroid) < 0.0 { tris.push([t[0], t[2], t[1]]) } else { tris.push(t) }
    };
    add([a, b, c], &mut tris);
    add([a, b, d], &mut tris);
    add([a, c, d], &mut tris);
    add([b, c, d], &mut tris);
    for i in 0..n {
        if [a, b, c, d].contains(&i) { continue }
        let p = pts[i];
        let visible: Vec<bool> = tris
            .iter()
            .map(|t| {
                let nn = (pts[t[1]] - pts[t[0]]).cross(pts[t[2]] - pts[t[0]]).norm();
                nn.dot(p - pts[t[0]]) > eps
            })
            .collect();
        if !visible.iter().any(|&v| v) { continue }
        // horizon edges: edges of visible faces not shared with another visible face
        let mut edges: Vec<(usize, usize)> = Vec::new();
        for (t, &vis) in tris.iter().zip(visible.iter()) {
            if !vis { continue }
            for k in 0..3 {
                let e = (t[k], t[(k + 1) % 3]);
                if let Some(pos) = edges.iter().position(|&x| x == (e.1, e.0)) {
                    edges.remove(pos);
                } else {
                    edges.push(e);
                }
            }
        }
        let mut keep: Vec<[usize; 3]> = tris.iter().zip(visible.iter()).filter(|(_, &v)| !v).map(|(t, _)| *t).collect();
        for (e0, e1) in edges {
            keep.push([e0, e1, i]);
        }
        tris = keep;
    }
    // merge coplanar triangles into polygons
    let mut faces: Vec<(V3, Vec<[usize; 3]>)> = Vec::new();
    for t in tris {
        let nn = (pts[t[1]] - pts[t[0]]).cross(pts[t[2]] - pts[t[0]]).norm();
        if let Some(f) = faces.iter_mut().find(|f| f.0.dot(nn) > 0.9999 && (f.0.dot(pts[t[0]] - pts[f.1[0][0]])).abs() < 0.01) {
            f.1.push(t);
        } else {
            faces.push((nn, vec![t]));
        }
    }
    faces
        .into_iter()
        .map(|(nn, ts)| {
            // order the boundary vertices around the face centroid
            let mut vs: Vec<usize> = ts.iter().flat_map(|t| t.iter().copied()).collect();
            vs.sort();
            vs.dedup();
            let cen = vs.iter().fold(v3(0.0, 0.0, 0.0), |acc, &i| acc + pts[i]) * (1.0 / vs.len() as f32);
            let u = (pts[vs[0]] - cen).norm();
            let w = nn.cross(u);
            vs.sort_by(|&i, &j| {
                let ai = (pts[i] - cen).dot(w).atan2((pts[i] - cen).dot(u));
                let aj = (pts[j] - cen).dot(w).atan2((pts[j] - cen).dot(u));
                ai.partial_cmp(&aj).unwrap()
            });
            vs
        })
        .collect()
}

pub fn build(pts: Vec<V3>, color: u32, seed: u64) -> Model {
    let polys = hull(&pts);
    let mut rng = Rng::new(seed);
    let faces = polys
        .into_iter()
        .map(|idx| {
            let nn = (pts[idx[1]] - pts[idx[0]]).cross(pts[idx[2]] - pts[idx[0]]).norm();
            Face { idx, normal: nn, tint: rng.range(0.86, 1.08) }
        })
        .collect();
    let radius = pts.iter().map(|p| p.len()).fold(0.0, f32::max);
    Model { verts: pts, faces, radius, color, slot: None }
}

fn mirror(half: &[V3]) -> Vec<V3> {
    let mut v = Vec::new();
    for &p in half {
        v.push(p);
        if p.x.abs() > 1e-3 {
            v.push(v3(-p.x, p.y, p.z));
        }
    }
    v
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Kestrel,
    Hornet,
    Lancer,
    Barracuda,
    Drifter,
    Wasp,
    Seraph,
    Bulldog,
    Vorn,
    Asteroid,
    Canister,
    Missile,
    Station,
    Pod,
    Mantis,
    Pike,
    Gannet,
    Tern,
}

pub const ALL_KINDS: [Kind; 18] = [
    Kind::Kestrel, Kind::Hornet, Kind::Lancer, Kind::Barracuda, Kind::Drifter, Kind::Wasp, Kind::Seraph,
    Kind::Bulldog, Kind::Vorn, Kind::Asteroid, Kind::Canister, Kind::Missile, Kind::Station, Kind::Pod,
    Kind::Mantis, Kind::Pike, Kind::Gannet, Kind::Tern,
];

pub struct Spec {
    pub name: &'static str,
    pub hp: f32,
    pub speed: f32,
    pub turn: f32,
    pub laser: f32,
    pub points: u32,
    pub bounty: u32,
}

pub fn spec(k: Kind) -> Spec {
    let s = |name, hp, speed, turn, laser, points, bounty| Spec { name, hp, speed, turn, laser, points, bounty };
    match k {
        Kind::Kestrel => s("Kestrel Mk II", 120.0, 330.0, 1.3, 8.0, 30, 25),
        Kind::Hornet => s("Hornet", 60.0, 380.0, 1.9, 5.0, 20, 15),
        Kind::Lancer => s("Lancer", 110.0, 420.0, 1.8, 9.0, 40, 0),
        Kind::Barracuda => s("Barracuda", 220.0, 260.0, 0.9, 12.0, 60, 60),
        Kind::Drifter => s("Drifter Hauler", 160.0, 180.0, 0.5, 0.0, 10, 0),
        Kind::Wasp => s("Wasp", 45.0, 460.0, 2.3, 4.0, 18, 12),
        Kind::Seraph => s("Seraph", 400.0, 360.0, 1.4, 14.0, 250, 1000),
        Kind::Bulldog => s("Bulldog", 160.0, 300.0, 1.2, 10.0, 50, 40),
        Kind::Vorn => s("Vorn Raider", 260.0, 340.0, 1.6, 13.0, 120, 150),
        Kind::Asteroid => s("Asteroid", 80.0, 30.0, 0.3, 0.0, 2, 0),
        Kind::Canister => s("Cargo canister", 15.0, 20.0, 0.5, 0.0, 1, 0),
        Kind::Missile => s("Missile", 8.0, 700.0, 3.0, 0.0, 1, 0),
        Kind::Station => s("Orbital", 1e9, 0.0, 0.0, 0.0, 0, 0),
        Kind::Pod => s("Escape pod", 10.0, 120.0, 1.0, 0.0, 1, 0),
        Kind::Mantis => s("Mantis", 140.0, 320.0, 1.4, 10.0, 45, 35),
        Kind::Pike => s("Pike", 70.0, 480.0, 2.0, 6.0, 25, 20),
        Kind::Gannet => s("Gannet Freighter", 200.0, 160.0, 0.45, 0.0, 12, 0),
        Kind::Tern => s("Tern Courier", 90.0, 400.0, 1.6, 6.0, 25, 0),
    }
}

pub fn make(k: Kind) -> Model {
    match k {
        Kind::Kestrel => build(mirror(&[
            v3(0.0, 2.0, 70.0), v3(18.0, 6.0, 20.0), v3(56.0, -2.0, -38.0), v3(22.0, 16.0, -40.0),
            v3(20.0, -12.0, -40.0), v3(0.0, 20.0, -30.0), v3(0.0, -14.0, 10.0), v3(36.0, 0.0, -44.0),
        ]), 0xC8B89A, 11),
        Kind::Hornet => build(mirror(&[
            v3(0.0, 0.0, 42.0), v3(30.0, 0.0, -22.0), v3(10.0, 8.0, -24.0), v3(8.0, -6.0, -22.0), v3(0.0, 10.0, -10.0),
        ]), 0xD05A3C, 12),
        Kind::Lancer => build(mirror(&[
            v3(0.0, 0.0, 70.0), v3(10.0, 8.0, -30.0), v3(10.0, -8.0, -30.0), v3(34.0, 0.0, -42.0), v3(0.0, 22.0, -40.0), v3(0.0, -6.0, 30.0),
        ]), 0x4C86E6, 13),
        Kind::Barracuda => build(mirror(&[
            v3(0.0, 4.0, 80.0), v3(26.0, 14.0, 30.0), v3(46.0, 0.0, -50.0), v3(30.0, 26.0, -54.0), v3(30.0, -22.0, -50.0),
            v3(14.0, -20.0, 40.0), v3(0.0, 34.0, -20.0),
        ]), 0x6E7A3A, 14),
        Kind::Drifter => build(mirror(&[
            v3(30.0, 22.0, 70.0), v3(30.0, -22.0, 70.0), v3(40.0, 30.0, -80.0), v3(40.0, -30.0, -80.0), v3(16.0, 10.0, 96.0), v3(16.0, -10.0, 96.0),
        ]), 0xB0A070, 15),
        Kind::Wasp => build(mirror(&[
            v3(0.0, 0.0, 34.0), v3(26.0, 0.0, -10.0), v3(14.0, 0.0, -22.0), v3(0.0, 6.0, -18.0), v3(0.0, -4.0, -16.0),
        ]), 0xE0C040, 16),
        Kind::Seraph => build(mirror(&[
            v3(0.0, 0.0, 60.0), v3(92.0, -4.0, -30.0), v3(40.0, 6.0, -10.0), v3(20.0, 10.0, -40.0), v3(20.0, -8.0, -40.0),
            v3(70.0, 0.0, -46.0), v3(0.0, 14.0, 0.0),
        ]), 0x3A6CFF, 17),
        Kind::Bulldog => build(mirror(&[
            v3(14.0, 10.0, 40.0), v3(14.0, -10.0, 40.0), v3(32.0, 18.0, -30.0), v3(32.0, -18.0, -30.0), v3(0.0, 26.0, -10.0), v3(0.0, -22.0, -10.0),
        ]), 0x8C5E3C, 18),
        Kind::Vorn => {
            let mut p = Vec::new();
            for i in 0..6 {
                let a = i as f32 * std::f32::consts::PI / 3.0;
                p.push(v3(60.0 * a.cos(), 60.0 * a.sin(), 0.0));
                p.push(v3(26.0 * (a + 0.5).cos(), 26.0 * (a + 0.5).sin(), 30.0));
            }
            p.push(v3(0.0, 0.0, 50.0));
            p.push(v3(0.0, 0.0, -36.0));
            build(p, 0x7A3CC8, 19)
        }
        Kind::Asteroid => {
            let mut r = Rng::new(77);
            let p = (0..22).map(|_| r.unit() * r.range(50.0, 85.0)).collect();
            build(p, 0x8A7D6E, 20)
        }
        Kind::Canister => {
            let mut p = Vec::new();
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::PI / 4.0;
                p.push(v3(12.0 * a.cos(), 12.0 * a.sin(), 16.0));
                p.push(v3(12.0 * a.cos(), 12.0 * a.sin(), -16.0));
            }
            build(p, 0xD0D0D8, 21)
        }
        Kind::Missile => build(mirror(&[
            v3(0.0, 0.0, 26.0), v3(3.0, 3.0, -22.0), v3(3.0, -3.0, -22.0), v3(9.0, 0.0, -26.0), v3(0.0, 9.0, -26.0), v3(0.0, -9.0, -26.0),
        ]), 0xF0F0F0, 22),
        Kind::Pod => build(mirror(&[v3(0.0, 0.0, 12.0), v3(8.0, 6.0, -8.0), v3(8.0, -6.0, -8.0), v3(0.0, 10.0, -6.0)]), 0xF08030, 23),
        // forward-swept wings and a raised cockpit hump
        Kind::Mantis => build(mirror(&[
            v3(0.0, 2.0, 58.0), v3(12.0, 6.0, 18.0), v3(50.0, -2.0, 30.0), v3(40.0, 0.0, -20.0), v3(16.0, 12.0, -36.0),
            v3(14.0, -10.0, -34.0), v3(0.0, 18.0, 4.0), v3(0.0, -10.0, 20.0),
        ]), 0x5A8A50, 25),
        // long needle interceptor with small canards
        Kind::Pike => build(mirror(&[
            v3(0.0, 0.0, 78.0), v3(5.0, 4.0, 10.0), v3(16.0, 0.0, 30.0), v3(24.0, 0.0, -34.0), v3(6.0, 7.0, -38.0),
            v3(6.0, -6.0, -38.0), v3(0.0, 12.0, -30.0),
        ]), 0xB0B8C8, 26),
        // stubby container freighter with a wide square stern
        Kind::Gannet => build(mirror(&[
            v3(14.0, 16.0, 64.0), v3(14.0, -12.0, 64.0), v3(36.0, 26.0, 30.0), v3(36.0, -24.0, 30.0), v3(44.0, 30.0, -70.0),
            v3(44.0, -28.0, -70.0), v3(0.0, 34.0, -50.0), v3(0.0, -30.0, -60.0), v3(0.0, 10.0, 80.0),
        ]), 0x9A8A60, 27),
        // twin-boom courier: a slim pod with outboard engine booms
        Kind::Tern => build(mirror(&[
            v3(0.0, 4.0, 52.0), v3(8.0, 8.0, 10.0), v3(8.0, -6.0, 10.0), v3(38.0, 4.0, 6.0), v3(38.0, 4.0, -44.0),
            v3(30.0, -4.0, -46.0), v3(0.0, 12.0, -30.0), v3(0.0, -6.0, -30.0),
        ]), 0xD8D0C0, 28),
        Kind::Station => {
            // a twelve-sided spindle with flat docking face at +z
            let mut p = Vec::new();
            for i in 0..12 {
                let a = i as f32 * std::f32::consts::PI / 6.0 + 0.26;
                p.push(v3(300.0 * a.cos(), 300.0 * a.sin(), 140.0));
                p.push(v3(300.0 * a.cos(), 300.0 * a.sin(), -140.0));
                p.push(v3(160.0 * a.cos(), 160.0 * a.sin(), 260.0));
                p.push(v3(160.0 * a.cos(), 160.0 * a.sin(), -300.0));
            }
            let mut m = build(p, 0xA8B4C4, 24);
            // the face pointing along +z is the dock
            m.slot = m.faces.iter().position(|f| f.normal.z > 0.99);
            m
        }
    }
}
