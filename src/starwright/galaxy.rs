//! Procedural galaxies, systems and markets for Starwright (all original content).

use super::math::Rng;

pub const GALAXIES: usize = 8;
pub const SYSTEMS: usize = 256;
/// Where a new commander starts (galaxy 1).
pub const START_SYSTEM: usize = 7;

pub const ECONOMIES: [&str; 8] = [
    "Core Industrial", "Industrial", "Frontier Industrial", "Mixed Industrial",
    "Mixed Agrarian", "Lush Agrarian", "Agrarian", "Subsistence",
];
pub const GOVERNMENTS: [&str; 8] = [
    "Lawless", "Warlord Clans", "Syndicate", "Junta", "Collective", "Federation", "Republic", "Megacorp",
];

const SYLL: [&str; 40] = [
    "ka", "ver", "lo", "tis", "ar", "on", "bri", "sel", "du", "mar", "qu", "en", "zi", "ra", "the", "ol",
    "vex", "an", "ces", "ti", "ul", "ro", "ny", "sa", "ber", "di", "xe", "ga", "in", "mo", "is", "re",
    "tha", "ko", "lun", "pe", "dra", "ve", "ys", "or",
];

#[derive(Clone, Debug)]
pub struct System {
    pub galaxy: usize,
    pub index: usize,
    pub name: String,
    pub x: u8,
    pub y: u8,
    pub economy: usize,
    pub government: usize,
    pub tech: u8,
    pub population: f32, // billions
    pub productivity: u32,
    pub radius: u32,
    pub quarantine: bool,
    pub seed: u64,
    pub planet_hue: u32,
    pub description: String,
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub fn system(g: usize, i: usize) -> System {
    let seed = 0x5EED_0000_u64 ^ ((g as u64) << 32) ^ (i as u64).wrapping_mul(0x9E37_79B9);
    let mut r = Rng::new(seed);
    let n = 2 + r.below(3) as usize;
    let mut name = String::new();
    for _ in 0..n {
        name.push_str(SYLL[r.below(SYLL.len() as u32) as usize]);
    }
    let name = cap(&name);
    let x = r.below(256) as u8;
    let y = r.below(128) as u8;
    let mut government = r.below(8) as usize;
    let mut economy = r.below(8) as usize;
    if government >= 6 && economy >= 6 {
        economy -= 2; // stable governments rarely subsist
    }
    // The starter cluster in galaxy 1: a safe farming world with two industrial
    // neighbours a short hop away, so a new commander has a profitable run from day one.
    if g == 0 {
        match i {
            START_SYSTEM => { economy = 5; government = 6 }   // Pedra: Lush Agrarian Republic
            119 => { economy = 0; government = 7 }            // Drakoga: Core Industrial Megacorp
            127 => { economy = 1; government = 5 }            // Selduxe: Industrial Federation
            _ => {}
        }
    }
    let tech = (1 + (7 - economy) as u32 / 2 + government as u32 / 2 + r.below(7)).min(15) as u8;
    let population = (tech as f32 * 0.4 + r.range(0.2, 4.0)) * if economy >= 4 { 0.8 } else { 1.2 };
    let productivity = ((8 - economy) as u32 * 900 + (government as u32 + 1) * 400) * (tech as u32 + 2);
    let radius = 2400 + r.below(5600);
    let quarantine = r.chance(0.05);
    let planet_hue = r.below(6);
    let description = describe(&name, &mut r);
    System { galaxy: g, index: i, name, x, y, economy, government, tech, population, productivity, radius, quarantine, seed, planet_hue, description }
}

fn describe(name: &str, r: &mut Rng) -> String {
    const A: [&str; 10] = ["noted", "famous", "infamous", "admired", "notorious", "celebrated", "mocked", "envied", "pitied", "quietly known"];
    const B: [&str; 16] = [
        "drifting sky-reefs", "glass deserts", "tidal canyons", "mineral springs", "aurora storms", "singing dunes",
        "fungal forests", "orbital gardens", "salt seas", "floating markets", "ancient ruins", "ice cathedrals",
        "volcanic spires", "bioluminescent oceans", "ring shadows", "migrating herds",
    ];
    const C: [&str; 12] = [
        "its reckless pilots", "a bitter trade war", "endless bureaucracy", "a fondness for opera", "strong spirits",
        "deadly fevers", "clockwork artisans", "a love of gambling", "pirate havens", "fierce debating clubs",
        "chaotic festivals", "a meticulous navy",
    ];
    let a = A[r.below(10) as usize];
    let b = B[r.below(16) as usize];
    let c = C[r.below(12) as usize];
    match r.below(3) {
        0 => format!("{} is {} for its {} and {}.", name, a, b, c),
        1 => format!("The world of {} is {} for {} and {}.", name, a, c, b),
        _ => format!("{} is a world of {}, {} for {}.", name, b, a, c),
    }
}

pub fn galaxy(g: usize) -> Vec<System> {
    (0..SYSTEMS).map(|i| system(g, i)).collect()
}

pub fn distance_ly(a: &System, b: &System) -> f32 {
    let dx = a.x as f32 - b.x as f32;
    let dy = (a.y as f32 - b.y as f32) * 2.0;
    (dx * dx + dy * dy).sqrt() / 4.0
}

// ------------------------------------------------------------------ market

pub struct Commodity {
    pub name: &'static str,
    pub base: f32,
    pub gradient: f32, // price change per economy step (towards subsistence)
    pub unit: &'static str,
    pub illegal: bool,
}

pub const COMMODITIES: [Commodity; 16] = [
    Commodity { name: "Grain", base: 8.0, gradient: -1.4, unit: "t", illegal: false },
    Commodity { name: "Fabrics", base: 11.0, gradient: -1.8, unit: "t", illegal: false },
    Commodity { name: "Isotopes", base: 22.0, gradient: -2.2, unit: "t", illegal: false },
    Commodity { name: "Spirits", base: 26.0, gradient: -3.6, unit: "t", illegal: false },
    Commodity { name: "Fine Goods", base: 92.0, gradient: 9.0, unit: "t", illegal: false },
    Commodity { name: "Stims", base: 60.0, gradient: 6.0, unit: "t", illegal: true },
    Commodity { name: "Processors", base: 85.0, gradient: 12.0, unit: "t", illegal: false },
    Commodity { name: "Heavy Machinery", base: 58.0, gradient: 8.0, unit: "t", illegal: false },
    Commodity { name: "Hull Alloys", base: 34.0, gradient: 3.5, unit: "t", illegal: false },
    Commodity { name: "Weapons", base: 72.0, gradient: 6.5, unit: "t", illegal: true },
    Commodity { name: "Hides", base: 48.0, gradient: -3.0, unit: "t", illegal: false },
    Commodity { name: "Ore", base: 12.0, gradient: -0.8, unit: "t", illegal: false },
    Commodity { name: "Gold", base: 38.0, gradient: -0.5, unit: "kg", illegal: false },
    Commodity { name: "Iridium", base: 62.0, gradient: -1.8, unit: "kg", illegal: false },
    Commodity { name: "Crystals", base: 18.0, gradient: -0.9, unit: "g", illegal: false },
    Commodity { name: "Xeno Relics", base: 55.0, gradient: 0.0, unit: "t", illegal: false },
];

#[derive(Clone)]
pub struct Market {
    pub price: [f32; 16],
    pub qty: [u32; 16],
}

pub fn market(s: &System, visit: u32) -> Market {
    let mut r = Rng::new(s.seed ^ (visit as u64).wrapping_mul(0xA24B_AED4_963E_E407));
    let mut price = [0f32; 16];
    let mut qty = [0u32; 16];
    for (i, c) in COMMODITIES.iter().enumerate() {
        let eco = s.economy as f32 - 3.5;
        let mut p = c.base + c.gradient * eco + r.range(-0.08, 0.08) * c.base;
        if s.quarantine {
            p *= 1.6;
        }
        price[i] = p.max(1.0);
        let q = (40.0 - c.gradient * eco * 3.0 + r.range(-12.0, 12.0)).max(0.0) as u32;
        qty[i] = if i == 15 { 0 } else if c.illegal && s.government >= 5 { q / 4 } else { q };
    }
    Market { price, qty }
}

// ------------------------------------------------------------------ equipment

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Equip {
    Fuel,
    Missile,
    CargoBay,
    Ecm,
    FuelScoop,
    EnergyUnit,
    DockingComputer,
    GalacticDrive,
    BeamLaser,
    MilitaryLaser,
    RearLaser,
    SideLasers,
}

pub const EQUIPMENT: [(Equip, &str, u32, u8); 12] = [
    (Equip::Fuel, "Fuel (per light year)", 2, 1),
    (Equip::Missile, "Seeker missile", 30, 1),
    (Equip::CargoBay, "Expanded cargo bay", 400, 1),
    (Equip::Ecm, "ECM jammer", 600, 2),
    (Equip::FuelScoop, "Fuel scoop", 520, 5),
    (Equip::EnergyUnit, "Auxiliary energy unit", 1500, 8),
    (Equip::DockingComputer, "Docking autopilot", 1500, 9),
    (Equip::GalacticDrive, "Galactic drive", 5000, 10),
    (Equip::BeamLaser, "Beam laser", 1000, 4),
    (Equip::MilitaryLaser, "Military laser", 6000, 10),
    (Equip::RearLaser, "Rear pulse laser", 400, 3),
    (Equip::SideLasers, "Side pulse lasers (pair)", 700, 5),
];

pub const RANKS: [(u32, &str); 8] = [
    (0, "Novice"), (80, "Cadet"), (300, "Pilot"), (800, "Wingman"), (1500, "Veteran"), (3000, "Ace"), (6000, "Hotshot"), (12000, "Legend"),
];

pub fn rank(points: u32) -> &'static str {
    RANKS.iter().rev().find(|r| points >= r.0).map(|r| r.1).unwrap_or("Novice")
}
