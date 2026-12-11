//! Starwright screens: cockpit, dashboard, station pages, charts, title.

use super::galaxy::{self, COMMODITIES, ECONOMIES, GOVERNMENTS};
use super::math::{v3, Orient, V3};
use super::models::Kind;
use super::render::{self, mix, rgb, Canvas, H, VIEW_H, W};
use super::keymap::{self, Act};
use super::{to_view, Game, Mode, Page, Role, Zone};

const PANEL: u32 = 0x0B1020;
const FRAME: u32 = 0x2A3A60;
const TXT: u32 = 0xE6EEFF;
const DIM: u32 = 0x8090B8;
const HI: u32 = 0xFFD860;

fn bg_stars(c: &mut Canvas, seed: u32, h: usize) {
    c.px[..W * h].fill(0x05070E);
    let mut s = seed;
    for _ in 0..500 {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        let x = (s >> 8) as usize % W;
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        let y = (s >> 8) as usize % h;
        let b = ((s >> 4) & 0xFF) as f32 / 255.0;
        let col = rgb(0.5 + b * 0.5, 0.55 + b * 0.45, 0.7 + b * 0.3);
        c.px[y * W + x] = mix(0x05070E, col, 0.3 + b * 0.7);
    }
}

fn header(c: &mut Canvas, title: &str) {
    c.blend_rect(0, 0, W as i32, 64, 0x101830, 0.85);
    c.fill_rect(0, 64, W as i32, 2, FRAME);
    c.text_c(640, 18, title, HI, 3);
}

/// Footer of clickable actions, labelled with their current key bindings.
fn footer_acts(g: &mut Game, items: &[(Act, &str)]) {
    let y = H as i32 - 34;
    g.canvas.fill_rect(0, y, W as i32, 34, 0x0A0F1E);
    let labels: Vec<(String, keymap::Bind)> = items.iter().map(|&(a, l)| {
        let b = g.keymap.get(a);
        (format!("{} {}", keymap::bind_name(b), l), b)
    }).collect();
    let total: usize = labels.iter().map(|l| l.0.len() + 2).sum::<usize>().saturating_sub(2);
    let scale: f32 = if total * 16 <= 1260 { 2.0 } else if total * 12 <= 1260 { 1.5 } else { 1.25 };
    let cw = 8.0 * scale;
    let mut x = (1280.0 - total as f32 * cw) / 2.0;
    let hover = g.mouse.pos;
    for (text, b) in labels {
        let w = text.len() as f32 * cw;
        let over = hover.map_or(false, |(mx, my)| mx >= x && mx < x + w && my >= y as f32);
        if over {
            g.canvas.fill_rect(x as i32 - 4, y + 2, w as i32 + 8, 30, 0x1E3060);
        }
        g.canvas.text_f(x, y as f32 + (34.0 - 8.0 * scale) / 2.0, &text, if over { HI } else { DIM }, scale);
        g.zones.push((x - 4.0, y as f32, x + w + 4.0, H as f32, Zone::Key(b.key, b.ctrl)));
        x += w + 2.0 * cw;
    }
}

const DOCKED_FOOTER: [(Act, &str); 11] = [
    (Act::Launch, "Launch"), (Act::Buy, "Buy"), (Act::Sell, "Sell"), (Act::Equip, "Equip"), (Act::LongChart, "Chart"),
    (Act::ShortChart, "Local"), (Act::Data, "Data"), (Act::Prices, "Prices"), (Act::Status, "Status"), (Act::Inventory, "Cargo"), (Act::Disk, "Disk"),
];
const FLIGHT_FOOTER: [(Act, &str); 10] = [
    (Act::Front, "Front"), (Act::Rear, "Rear"), (Act::Left, "Left"), (Act::Right, "Right"), (Act::LongChart, "Chart"),
    (Act::ShortChart, "Local"), (Act::Data, "Data"), (Act::Prices, "Prices"), (Act::Status, "Status"), (Act::Inventory, "Cargo"),
];

pub fn draw(g: &mut Game) {
    g.zones.clear();
    if g.page == Page::Controls && matches!(g.mode, Mode::Title | Mode::Docked) {
        controls(g);
        messages(g, 80);
        return;
    }
    match g.mode {
        Mode::Title => title(g),
        Mode::Docked => {
            match g.page {
                Page::Status => status(g),
                Page::Market => market(g),
                Page::Equip => equip(g),
                Page::Galaxy => chart(g, false),
                Page::Local => chart(g, true),
                Page::Info => info(g),
                Page::Missions => missions(g),
                Page::Disk => disk(g),
                Page::Briefing => briefing(g),
                Page::Controls => {}
            }
            if g.page != Page::Briefing {
                footer_acts(g, &DOCKED_FOOTER);
            }
            messages(g, 80);
        }
        Mode::Launching(t) | Mode::Docking(t) => tunnel(g, t, matches!(g.mode, Mode::Docking(_))),
        Mode::Hyper(t) => hyper(g, t),
        Mode::Flight | Mode::Countdown(_) if g.flight_page => {
            match g.page {
                Page::Galaxy => chart(g, false),
                Page::Local => chart(g, true),
                Page::Missions => missions(g),
                Page::Market => market(g),
                Page::Status => status(g),
                _ => info(g),
            }
            if let Mode::Countdown(t) = g.mode {
                g.canvas.text_c(640, 600, &format!("HYPERSPACE {}", t.ceil() as i32), 0x80C0FF, 3);
            }
            let (cond, col) = g.condition();
            footer_acts(g, &FLIGHT_FOOTER);
            g.canvas.text(1130, 24, cond, col, 2);
            if g.in_safe_zone() {
                g.canvas.text(1094, 50, "SAFE ZONE", 0x60E0FF, 2);
            }
            messages(g, 80);
        }
        Mode::Flight | Mode::Countdown(_) => {
            cockpit(g);
            dashboard(g);
        }
        Mode::Dead(t) => {
            cockpit(g);
            dashboard(g);
            let c = &mut g.canvas;
            c.blend_rect(0, 0, W as i32, VIEW_H as i32, 0x300000, (t / 3.0).min(0.6));
            c.text_c(640, 200, "GAME OVER", 0xFF5040, 6);
            if t > 4.0 {
                c.text_c(640, 300, "Press SPACE", TXT, 2);
            }
        }
    }
}

fn messages(g: &mut Game, y: i32) {
    let msgs = g.msg.clone();
    for (i, (m, t, col)) in msgs.iter().enumerate() {
        let a = (*t).min(1.0);
        g.canvas.text_c(640, y + i as i32 * 22, m, mix(0, *col, a), 2);
    }
}

fn rotating_model(g: &mut Game, kind: Kind, cx: f32, cy: f32, dist: f32, h_lim: usize) {
    let t = g.time;
    let mut o = Orient::default();
    o.turn(0.35, 0.0, t * 0.6);
    let pos = v3((cx - render::CX) / render::FOCAL * dist, -(cy - render::CY) / render::FOCAL * dist, dist);
    let light = v3(-0.5, 0.7, -0.4).norm();
    g.canvas.z[..W * h_lim.min(VIEW_H)].fill(0.0);
    let models = std::mem::take(&mut g.models);
    let m = &models[&kind];
    g.canvas.model(m, pos, &o, light, m.color, 0.0, 0.0);
    g.models = models;
}

fn title(g: &mut Game) {
    bg_stars(&mut g.canvas, 7, H);
    let t = g.time;
    // a planet in the background
    g.canvas.z.fill(0.0);
    g.canvas.planet(v3(-8000.0, -1500.0, 30000.0), 6500.0, v3(0.6, 0.5, -0.5).norm(), 3, 0, t * 0.03);
    rotating_model(g, Kind::Kestrel, 760.0, 330.0, 380.0, VIEW_H);
    let c = &mut g.canvas;
    c.text_c(640, 60, "S T A R W R I G H T", HI, 5);
    c.text_c(640, 120, "a Beebwright original", DIM, 2);
    c.text_c(640, 548, "SPACE  new commander     L  load commander     K  controls     ESCAPE  quit", TXT, 2);
    let k = |a: Act| keymap::bind_name(g.keymap.get(a));
    let l1 = format!("{} {} climb/dive   {} {} roll   {} {} speed   {} fire   {} {} missile", k(Act::Climb), k(Act::Dive), k(Act::RollLeft), k(Act::RollRight), k(Act::Faster), k(Act::Slower), k(Act::Fire), k(Act::Target), k(Act::Missile));
    let l2 = format!("{} hyperspace   {} jump   {} docking   {} ECM   {}-{} views   {} pause", k(Act::Hyperspace), k(Act::Jump), k(Act::Docking), k(Act::Ecm), k(Act::Front), k(Act::Right), k(Act::Pause));
    let mouse = if g.keymap.mouse_flight { "Mouse: fly with the mouse, left fire, right missile, wheel throttle" } else { "Mouse flight off (K to change)" };
    let c = &mut g.canvas;
    c.text_c(640, 590, &l1, DIM, 2);
    c.text_c(640, 616, &l2, DIM, 2);
    c.text_c(640, 642, mouse, DIM, 2);
    g.zones.push((0.0, 0.0, W as f32, 540.0, Zone::Key(0x62, false)));
    messages(g, 676);
}

fn status(g: &mut Game) {
    bg_stars(&mut g.canvas, 3, H);
    header(&mut g.canvas, &format!("COMMANDER {}", g.cmdr.name));
    let s = g.sys().clone();
    let tgt = g.galaxy[g.cmdr.target].clone();
    let (cond, ccol) = g.condition();
    let c = &g.cmdr;
    let mut lines: Vec<(String, String)> = vec![
        ("Present system".into(), format!("{} (galaxy {})", s.name, c.galaxy + 1)),
        ("Hyperspace target".into(), format!("{} ({:.1} LY)", tgt.name, galaxy::distance_ly(&s, &tgt))),
        ("Condition".into(), cond.into()),
        ("Fuel".into(), format!("{:.1} light years", c.fuel)),
        ("Cash".into(), format!("{:.1} Cr", c.credits)),
        ("Legal status".into(), if c.legal == 0 { "Clean".into() } else if c.legal < 40 { "Offender".into() } else { "Fugitive".into() }),
        ("Rank".into(), format!("{}  ({} points, {} kills)", g.rank(), c.points, c.kills)),
        ("Cargo".into(), format!("{} / {} t", c.cargo_used(), c.cargo_cap)),
        ("Missiles".into(), format!("{}", c.missiles)),
    ];
    let mut eq = vec![];
    eq.push(["", "Pulse laser", "Beam laser", "Military laser"][c.laser_front as usize].to_string());
    if c.laser_rear > 0 { eq.push("Rear pulse laser".into()) }
    if c.laser_side { eq.push("Side pulse lasers".into()) }
    if c.ecm { eq.push("ECM jammer".into()) }
    if c.scoop { eq.push("Fuel scoop".into()) }
    if c.energy_unit { eq.push("Auxiliary energy unit".into()) }
    if c.docking { eq.push("Docking autopilot".into()) }
    if c.galactic { eq.push("Galactic drive".into()) }
    if c.cargo_cap > 20 { eq.push("Expanded cargo bay".into()) }
    if c.yaw_boost { eq.push("Yaw thrusters".into()) }
    if c.autolock { eq.push("Missile autolock".into()) }
    if c.inoculated { eq.push("Inoculated".into()) }
    lines.push(("Equipment".into(), eq.join(", ")));
    let col = ccol;
    let cv = &mut g.canvas;
    for (i, (k, v)) in lines.iter().enumerate() {
        let y = 100 + i as i32 * 40;
        cv.text(60, y, k, DIM, 2);
        let vc = if k == "Condition" { col } else { TXT };
        // wrap long equipment line
        if v.len() > 44 {
            let (a, b) = v.split_at(v[..44].rfind(", ").map(|p| p + 2).unwrap_or(44));
            cv.text(360, y, a, vc, 2);
            cv.text(360, y + 22, b, vc, 2);
        } else {
            cv.text(360, y, v, vc, 2);
        }
    }
    rotating_model(g, Kind::Kestrel, 1010.0, 330.0, 330.0, VIEW_H);
}

fn market(g: &mut Game) {
    bg_stars(&mut g.canvas, 4, H);
    let name = g.sys().name.clone();
    let title = match g.market_mode { 1 => "BUY CARGO", 2 => "SELL CARGO", _ => "MARKET PRICES" };
    header(&mut g.canvas, &format!("{} - {}", name.to_uppercase(), title));
    for i in 0..16 {
        let y = 116.0 + i as f32 * 30.0;
        g.zones.push((60.0, y - 5.0, 1220.0, y + 21.0, Zone::Row(i)));
    }
    let cv = &mut g.canvas;
    cv.text(80, 84, "COMMODITY", DIM, 2);
    cv.text(480, 84, "UNIT", DIM, 2);
    cv.text(600, 84, "PRICE", DIM, 2);
    cv.text(780, 84, "FOR SALE", DIM, 2);
    cv.text(980, 84, "IN HOLD", DIM, 2);
    for (i, c) in COMMODITIES.iter().enumerate() {
        let y = 116 + i as i32 * 30;
        if i == g.sel {
            cv.fill_rect(60, y - 5, 1160, 26, 0x1E3060);
        }
        let col = if c.illegal { 0xFF9080 } else { TXT };
        cv.text(80, y, c.name, col, 2);
        cv.text(480, y, c.unit, DIM, 2);
        cv.text(600, y, &format!("{:7.1}", g.market.price[i]), TXT, 2);
        let q = g.market.qty[i];
        cv.text(780, y, &if q == 0 { "-".to_string() } else { format!("{}{}", q, c.unit) }, TXT, 2);
        let h = g.cmdr.cargo[i];
        if h > 0 {
            cv.text(980, y, &format!("{}{}", h, c.unit), HI, 2);
        }
    }
    let how = match g.market_mode { 1 => "RETURN/Right buy", 2 => "RETURN/Left sell", _ => "Right buy  Left sell" };
    let info = format!("Cash {:.1} Cr   Hold {}/{} t   {}  (SHIFT x10, or click)", g.cmdr.credits, g.cmdr.cargo_used(), g.cmdr.cargo_cap, how);
    cv.text_c(640, 610, &info, HI, 2);
}

fn equip(g: &mut Game) {
    bg_stars(&mut g.canvas, 5, H);
    let tech = g.sys().tech;
    header(&mut g.canvas, &format!("SHIPYARD  (tech level {})", tech));
    let list = g.equip_list();
    for i in 0..list.len() {
        let y = 100.0 + i as f32 * 36.0;
        g.zones.push((60.0, y - 6.0, 1220.0, y + 24.0, Zone::Row(i)));
    }
    let cv = &mut g.canvas;
    for (i, (_, name, price, owned)) in list.iter().enumerate() {
        let y = 100 + i as i32 * 36;
        if i == g.sel {
            cv.fill_rect(60, y - 6, 1160, 30, 0x1E3060);
        }
        cv.text(90, y, name, if *owned { DIM } else { TXT }, 2);
        cv.text(820, y, &if *owned { "fitted".to_string() } else { format!("{:6} Cr", price) }, if *owned { DIM } else { HI }, 2);
    }
    cv.text_c(640, 610, &format!("Cash {:.1} Cr     Up/Down select   RETURN buy (or click twice)", g.cmdr.credits), HI, 2);
}

fn chart(g: &mut Game, local: bool) {
    bg_stars(&mut g.canvas, 6, H);
    let title = if local { "LOCAL CHART".to_string() } else { format!("GALACTIC CHART {}", g.cmdr.galaxy + 1) };
    header(&mut g.canvas, &title);
    let here = g.sys().clone();
    let (ox, oy, sc, scy) = if local {
        (here.x as f32 - 42.0, here.y as f32 - 19.0, 14.0, 14.0)
    } else {
        (0.0, 0.0, 4.6, 4.1)
    };
    let x0 = 50.0;
    let y0 = 84.0;
    let to_s = |x: f32, y: f32| (x0 + (x - ox) * sc, y0 + (y - oy) * scy);
    g.chart_xf = (ox, oy, sc, scy, x0, y0);
    g.zones.push((0.0, 70.0, W as f32, 625.0, Zone::Chart));
    let fuel_r = g.cmdr.fuel * 4.0;
    let cv = &mut g.canvas;
    let (hx, hy) = to_s(here.x as f32, here.y as f32);
    cv.circle(hx, hy, fuel_r * sc, fuel_r * scy * 0.5, 0x2E7040, 96, true);
    let galaxy_sys = g.galaxy.clone();
    for s in &galaxy_sys {
        let (sx, sy) = to_s(s.x as f32, s.y as f32);
        if sx < 30.0 || sx > 1250.0 || sy < 80.0 || sy > 625.0 {
            continue;
        }
        let col = match s.economy { 0..=2 => 0x80C0FF, 3 | 4 => 0xC0E080, _ => 0xFFC080 };
        let r = if local { 3.0 + s.radius as f32 / 2000.0 } else { 1.6 };
        cv.glow_dot(sx, sy, r * 2.0, col, 1.0, H);
        if s.quarantine {
            cv.circle(sx, sy, r * 3.0, r * 3.0, 0xFF4040, 12, false);
        }
        if local {
            cv.text(sx as i32 + 8, sy as i32 - 6, &s.name, TXT, 1);
        }
    }
    // mission markers
    let m = &g.cmdr.missions;
    let mut marks = vec![];
    if m.state[0] == 1 && g.cmdr.galaxy == 0 { marks.push(m.m1_target) }
    if m.state[1] == 1 && !m.m2_killed { marks.push(m.m2_sys) }
    if m.state[2] == 1 && !m.m3_killed { marks.push(m.m3_sys) }
    if m.state[3] == 1 {
        for k in 0..3 { if !m.m4_have[k] { marks.push(m.m4_sources[k]) } }
        marks.push(m.m4_dest);
    }
    for i in marks {
        let s = &galaxy_sys[i];
        let (sx, sy) = to_s(s.x as f32, s.y as f32);
        cv.circle(sx, sy, 10.0, 10.0, 0xFF60FF, 16, false);
    }
    // target and cursor
    let t = &galaxy_sys[g.cmdr.target];
    let (tx, ty) = to_s(t.x as f32, t.y as f32);
    cv.circle(tx, ty, 8.0, 8.0, HI, 16, false);
    let (cx, cy) = to_s(g.cursor.0, g.cursor.1);
    cv.line(cx - 14.0, cy, cx + 14.0, cy, 0xFFFFFF, 1.5, (0, H as i32));
    cv.line(cx, cy - 14.0, cx, cy + 14.0, 0xFFFFFF, 1.5, (0, H as i32));
    let near = galaxy_sys.iter().min_by(|a, b| {
        let da = (a.x as f32 - g.cursor.0).powi(2) + (a.y as f32 - g.cursor.1).powi(2);
        let db = (b.x as f32 - g.cursor.0).powi(2) + (b.y as f32 - g.cursor.1).powi(2);
        da.partial_cmp(&db).unwrap()
    }).unwrap();
    let d = galaxy::distance_ly(&here, near);
    cv.text(60, 660, &format!("{}  {:.1} LY  {}  {}  tech {}", near.name, d, ECONOMIES[near.economy], GOVERNMENTS[near.government], near.tech + 1), TXT, 2);
    let hk = |a: Act| keymap::bind_name(g.keymap.get(a));
    let help = format!("Destination: {}   (cursor keys or click to move; {} distance, {} home, {} hyperspace)", t.name, hk(Act::Distance), hk(Act::Home), hk(Act::Hyperspace));
    let cv = &mut g.canvas;
    cv.text(60, 632, &help, HI, 1);
}

fn info(g: &mut Game) {
    bg_stars(&mut g.canvas, 8, H);
    let s = g.galaxy[g.cmdr.target].clone();
    let here = g.sys().clone();
    header(&mut g.canvas, &format!("DATA ON {}", s.name.to_uppercase()));
    g.canvas.z.fill(0.0);
    g.canvas.planet(v3(9000.0, 0.0, 26000.0), 6500.0, v3(-0.7, 0.4, -0.5).norm(), s.seed as u32, s.planet_hue, g.time * 0.05);
    let cv = &mut g.canvas;
    let rows = [
        ("Distance", format!("{:.1} light years", galaxy::distance_ly(&here, &s))),
        ("Economy", ECONOMIES[s.economy].to_string()),
        ("Government", GOVERNMENTS[s.government].to_string()),
        ("Tech level", format!("{}", s.tech + 1)),
        ("Population", format!("{:.1} billion", s.population)),
        ("Productivity", format!("{} M Cr", s.productivity)),
        ("Radius", format!("{} km", s.radius)),
        ("Status", if s.quarantine { "QUARANTINE".to_string() } else { "Open".to_string() }),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        cv.text(60, 100 + i as i32 * 38, k, DIM, 2);
        cv.text(320, 100 + i as i32 * 38, v, if *k == "Status" && s.quarantine { 0xFF5050 } else { TXT }, 2);
    }
    // wrap description
    let mut line = String::new();
    let mut y = 430;
    for w in s.description.split(' ') {
        if line.len() + w.len() > 40 {
            cv.text(60, y, &line, HI, 2);
            y += 26;
            line.clear();
        }
        line.push_str(w);
        line.push(' ');
    }
    cv.text(60, y, &line, HI, 2);
}

fn missions(g: &mut Game) {
    bg_stars(&mut g.canvas, 9, H);
    header(&mut g.canvas, "INVENTORY AND MISSIONS");
    let m = g.cmdr.missions.clone();
    let names = ["Seedship", "The Deserter", "The Phantom", "Fever Cure"];
    let gname = |i: usize| g.galaxy.get(i).map(|s| s.name.clone()).unwrap_or_default();
    let mut lines: Vec<(String, u32)> = vec![];
    for i in 0..4 {
        let st = ["Not yet offered", "Active", "Complete", "Failed"][m.state[i] as usize];
        lines.push((format!("{:<14} {}", names[i], st), if m.state[i] == 1 { HI } else if m.state[i] == 2 { 0x80FF80 } else { DIM }));
        if m.state[i] == 1 {
            let d = match i {
                0 => format!("   Deliver the seed pod to {}", gname(m.m1_target)),
                1 => if m.m2_killed { "   Seraph destroyed - dock to report".into() } else { format!("   Hunt the Seraph at {}", gname(m.m2_sys)) },
                2 => if m.m3_killed { "   Phantom defeated - dock to claim".into() } else { format!("   Duel the Phantom at {}", gname(m.m3_sys)) },
                _ => {
                    let mut s = String::from("   Compounds: ");
                    for k in 0..3 {
                        s.push_str(&format!("{} {}  ", gname(m.m4_sources[k]), if m.m4_have[k] { "[x]" } else { "[ ]" }));
                    }
                    lines.push((s, TXT));
                    format!("   Deliver to {}", gname(m.m4_dest))
                }
            };
            lines.push((d, TXT));
        }
    }
    lines.push(("".into(), TXT));
    let c = &g.cmdr;
    lines.push((format!("Points {}   Jumps since leaving galaxy 1: {}", c.points, c.jumps_since_g1), DIM));
    lines.push(("".into(), TXT));
    let mut cargo: Vec<String> = COMMODITIES.iter().enumerate().filter(|(i, _)| c.cargo[*i] > 0).map(|(i, k)| format!("{}{} {}", c.cargo[i], k.unit, k.name)).collect();
    if c.compounds > 0 {
        cargo.push(format!("{}t mission cargo", c.compounds));
    }
    lines.push((format!("Fuel {:.1} LY   Cash {:.1} Cr   Hold {}/{} t", c.fuel, c.credits, c.cargo_used(), c.cargo_cap), HI));
    let mut row = String::from("Cargo: ");
    if cargo.is_empty() {
        row.push_str("none");
    }
    for item in cargo {
        if row.len() + item.len() > 70 {
            lines.push((row.clone(), TXT));
            row = String::from("       ");
        }
        row.push_str(&item);
        row.push_str("  ");
    }
    lines.push((row, TXT));
    let cv = &mut g.canvas;
    for (i, (l, col)) in lines.iter().enumerate() {
        cv.text(70, 100 + i as i32 * 32, l, *col, 2);
    }
}

fn disk(g: &mut Game) {
    bg_stars(&mut g.canvas, 10, H);
    header(&mut g.canvas, "COMMANDER FILE");
    let cv = &mut g.canvas;
    cv.text_c(640, 200, "S  save commander", TXT, 3);
    cv.text_c(640, 260, "L  load commander", TXT, 3);
    cv.text_c(640, 320, "N  new commander", TXT, 3);
    cv.text_c(640, 380, "K  controls and mouse", TXT, 3);
    cv.text_c(640, 460, "Saved as STARWRIGHT.CMD in the disc folder", DIM, 2);
    cv.text_c(640, 500, "ESCAPE (while docked) returns to BASIC", DIM, 2);
}

fn briefing(g: &mut Game) {
    bg_stars(&mut g.canvas, 11, H);
    let lines = g.briefing.clone();
    let cv = &mut g.canvas;
    cv.blend_rect(120, 70, 1040, 560, 0x101830, 0.85);
    cv.fill_rect(120, 70, 1040, 3, HI);
    for (i, l) in lines.iter().enumerate() {
        let (col, sc) = if i == 0 { (HI, 3) } else { (TXT, 2) };
        cv.text(160, 100 + i as i32 * 40, l, col, sc);
    }
    cv.text_c(640, 590, "Press RETURN", DIM, 2);
}

fn controls(g: &mut Game) {
    bg_stars(&mut g.canvas, 12, H);
    header(&mut g.canvas, "CONTROLS");
    let n = keymap::ACTIONS.len();
    let half = n.div_ceil(2);
    for (i, a) in keymap::ACTIONS.iter().enumerate() {
        let (col, row) = (i / half, i % half);
        let x = 40 + col as i32 * 620;
        let y = 82 + row as i32 * 27;
        g.zones.push((x as f32 - 6.0, y as f32 - 4.0, (x + 600) as f32, (y + 22) as f32, Zone::Row(i)));
        let selected = i == g.sel;
        if selected {
            g.canvas.fill_rect(x - 6, y - 4, 606, 24, if g.rebinding { 0x603020 } else { 0x1E3060 });
        }
        let bind = if selected && g.rebinding { "press a key...".to_string() } else { keymap::bind_name(g.keymap.binds[i]) };
        let default = g.keymap.binds[i] == a.2;
        g.canvas.text(x, y, a.1, TXT, 2);
        g.canvas.text(x + 400, y, &bind, if selected && g.rebinding { HI } else if default { DIM } else { 0x80FF80 }, 2);
    }
    let km = g.keymap.clone();
    let cv = &mut g.canvas;
    let y = 82 + half as i32 * 27 + 8;
    cv.text(40, y, &format!("M  mouse flight: {}", if km.mouse_flight { "ON" } else { "off" }), HI, 2);
    cv.text(420, y, &format!("I  invert mouse: {}", if km.invert_mouse { "ON" } else { "off" }), HI, 2);
    cv.text(820, y, &format!("- +  sensitivity: {:.1}", km.sensitivity), HI, 2);
    cv.text_c(640, y + 34, "Arrows select   RETURN (or click) rebind   R original Elite keys   ESCAPE back", DIM, 2);
    cv.text_c(640, y + 60, "Changed keys are shown in green and saved to STARWRIGHT.KEYS in the disc folder", DIM, 1);
}

fn tunnel(g: &mut Game, t: f32, docking: bool) {
    let cv = &mut g.canvas;
    cv.px.fill(0x02030A);
    let k = if docking { t / 2.2 } else { 1.0 - t / 1.6 };
    for i in 0..18 {
        let z = ((i as f32 / 18.0) + t * 0.9).fract();
        let r = 30.0 + (1.0 - z) * 700.0 * (0.4 + k);
        let col = mix(0x203060, 0x80C0FF, 1.0 - z);
        // rotating hexagon rings
        let rot = t * if docking { 1.2 } else { -1.2 };
        let mut prev: Option<(f32, f32)> = None;
        for s in 0..=6 {
            let a = rot + s as f32 * std::f32::consts::TAU / 6.0;
            let p = (640.0 + r * a.cos(), 360.0 + r * a.sin() * 0.75);
            if let Some(q) = prev {
                cv.line(q.0, q.1, p.0, p.1, col, 2.0, (0, H as i32));
            }
            prev = Some(p);
        }
    }
    let label = if docking { "DOCKING" } else { "LAUNCHING" };
    cv.text_c(640, 640, label, HI, 3);
}

fn hyper(g: &mut Game, t: f32) {
    let name = g.sys().name.clone();
    let cv = &mut g.canvas;
    cv.px.fill(0x000000);
    for i in 0..220 {
        let a = i as f32 * 2.399;
        let base = ((i * 7919) % 1000) as f32 / 1000.0;
        let r0 = (base + t * 0.6).fract() * 700.0;
        let r1 = r0 + 40.0 + t * 120.0;
        let col = rgb(0.5 + 0.5 * (a * 1.3).sin(), 0.5 + 0.5 * (a * 0.7 + 2.0).sin(), 0.8);
        cv.line(640.0 + r0 * a.cos(), 360.0 + r0 * a.sin(), 640.0 + r1 * a.cos(), 360.0 + r1 * a.sin(), col, 1.5, (0, H as i32));
    }
    cv.text_c(640, 340, &if g.in_witchspace { "?????".to_string() } else { name }, 0xFFFFFF, 4);
}

// ---------------------------------------------------------------- flight view

fn cockpit(g: &mut Game) {
    let view = g.view;
    let rear = view != 0;
    let dirf = |v: V3| to_view(v, view);
    let light = dirf(g.sun).norm();
    g.canvas.clear_view(0x020309);
    // dust
    let dust: Vec<V3> = g.dust.iter().map(|&d| dirf(d)).collect();
    for d in dust {
        if let Some((x, y)) = render::project(d) {
            if y < VIEW_H as f32 {
                let b = (1.0 - d.z / 1600.0).clamp(0.2, 1.0);
                g.canvas.plot(x as i32, y as i32, mix(0, 0xB0C0E0, b));
            }
        }
    }
    let sun = dirf(g.sun);
    g.canvas.sun(sun, g.sun_r, 0xFFC060);
    let planet = dirf(g.planet);
    let sys = g.sys().clone();
    if !g.in_witchspace {
        // light the planet from where the sun actually is relative to the planet
        let plight = (sun - planet).norm();
        g.canvas.planet(planet, g.planet_r, plight, sys.seed as u32, sys.planet_hue, g.planet_rot);
    }
    // ships, far to near
    let models = std::mem::take(&mut g.models);
    let mut order: Vec<usize> = (0..g.ships.len()).collect();
    order.sort_by(|&a, &b| g.ships[b].pos.len().partial_cmp(&g.ships[a].pos.len()).unwrap());
    for i in order {
        let s = g.ships[i].clone();
        let pos = dirf(s.pos);
        let mut o = s.o;
        o.map(dirf);
        let m = &models[&s.kind];
        let mut color = if s.tint > 0.0 { mix(m.color, s.livery, s.tint) } else { m.color };
        if let Role::Cargo(_) = s.role {
            color = 0xD8D0B0;
        }
        let cloak = if s.cloak {
            if s.fired > 0.0 || s.pos.len() < 900.0 { 0.45 } else { 0.95 }
        } else {
            0.0
        };
        g.canvas.model(m, pos, &o, light, color, s.flash, cloak);
        if s.role == Role::Station {
            g.canvas.slot(pos, &o, 260.0, 80.0, 30.0);
        }
        // enemy laser beams
        if s.fired > 0.15 {
            if s.target.is_some() {
                // ship-to-ship fire: police beams in blue, pirate beams in red
                let col = if s.role == Role::Police { 0x40A0FF } else { 0xFF4020 };
                if let (Some((x, y)), Some((x2, y2))) = (render::project(pos), render::project(dirf(s.beam_to))) {
                    g.canvas.line(x, y, x2, y2, col, 2.0, (0, VIEW_H as i32));
                }
            } else if !rear {
                if let Some((x, y)) = render::project(pos) {
                    g.canvas.line(x, y, 640.0 + (x - 640.0) * 0.1, 470.0, 0xFF4020, 2.0, (0, VIEW_H as i32));
                }
            }
        }
        if Some(s.id) == g.lock {
            if let Some((x, y)) = render::project(pos) {
                g.canvas.circle(x, y, 26.0, 26.0, 0xFFD040, 20, false);
            }
        }
    }
    g.models = models;
    // particles
    let parts = g.particles.clone();
    for p in parts {
        let pp = dirf(p.pos);
        if let Some((x, y)) = render::project(pp) {
            let r = (3000.0 / pp.z).clamp(1.0, 8.0);
            g.canvas.glow_dot(x, y, r, p.col, p.life.min(1.0), VIEW_H);
        }
    }
    // player lasers
    let laser = match view { 0 => g.cmdr.laser_front, 1 => g.cmdr.laser_rear, _ => if g.cmdr.laser_side { 1 } else { 0 } };
    if g.firing > 0.0 && laser > 0 {
        let col = match laser { 1 => 0x40FF80, 2 => 0x40C0FF, _ => 0xFF40FF };
        for &(x0, y0) in &[(240.0, 520.0), (1040.0, 520.0)] {
            g.canvas.line(x0, y0, 640.0, 260.0, col, 3.0, (0, VIEW_H as i32));
            g.canvas.line(x0, y0, 640.0, 260.0, 0xFFFFFF, 1.0, (0, VIEW_H as i32));
        }
    }
    // crosshair
    let cv = &mut g.canvas;
    let cc = if rear { 0xFFA040 } else { 0x80FFB0 };
    for &(a, b, c, d) in &[(610.0, 260.0, 628.0, 260.0), (652.0, 260.0, 670.0, 260.0), (640.0, 230.0, 640.0, 248.0), (640.0, 272.0, 640.0, 290.0)] {
        cv.line(a, b, c, d, cc, 1.5, (0, VIEW_H as i32));
    }
    if rear {
        cv.text_c(640, 8, ["", "REAR VIEW", "LEFT VIEW", "RIGHT VIEW"][view as usize], 0xFFA040, 2);
    }
    if g.hit_flash > 0.0 {
        cv.blend_rect(0, 0, W as i32, VIEW_H as i32, 0xFF2010, g.hit_flash * 0.6);
    }
    if g.ecm_t > 0.0 {
        cv.blend_rect(0, 0, W as i32, VIEW_H as i32, 0x4080FF, g.ecm_t * 0.3);
    }
    if let Mode::Countdown(t) = g.mode {
        cv.text_c(640, 40, &format!("HYPERSPACE {}", t.ceil() as i32), 0x80C0FF, 4);
    }
    if g.paused {
        cv.text_c(640, 200, "PAUSED", HI, 5);
        if g.force_witch {
            cv.text_c(640, 270, "Next jump: witchspace (CTRL+X to cancel)", 0xC060FF, 2);
        }
    }
    target_arrow(g);
    // keep messages clear of the big countdown at the top
    messages(g, if matches!(g.mode, Mode::Countdown(_)) { 118 } else { 60 });
}

fn bar(c: &mut Canvas, x: i32, y: i32, w: i32, v: f32, col: u32, label: &str) {
    c.text(x, y, label, DIM, 1);
    c.fill_rect(x + 30, y, w, 9, 0x182038);
    let fill = (v.clamp(0.0, 1.0) * w as f32) as i32;
    for i in 0..fill {
        let t = i as f32 / w as f32;
        c.fill_rect(x + 30 + i, y, 1, 9, mix(col, 0xFFFFFF, t * 0.25));
    }
}

fn dashboard(g: &mut Game) {
    let top = VIEW_H as i32;
    {
        let c = &mut g.canvas;
        c.fill_rect(0, top, W as i32, (H - VIEW_H) as i32, PANEL);
        c.fill_rect(0, top, W as i32, 2, FRAME);
    }
    let lt = g.laser_heat;
    let (cond, ccol) = g.condition();
    let alt = ((g.planet.len() - g.planet_r) / (g.planet_r * 2.0)).clamp(0.0, 1.0);
    let (sf, sr, fuel, cab) = (g.shield_f, g.shield_r, g.cmdr.fuel / 7.0, g.cabin);
    let c = &mut g.canvas;
    bar(c, 20, top + 18, 200, sf, 0x40A0FF, "FS");
    bar(c, 20, top + 40, 200, sr, 0x40A0FF, "AS");
    bar(c, 20, top + 62, 200, fuel, 0x40FF80, "FU");
    bar(c, 20, top + 84, 200, cab, 0xFF6040, "CT");
    bar(c, 20, top + 106, 200, lt, 0xFFA040, "LT");
    bar(c, 20, top + 128, 200, alt, 0x80FF80, "AL");
    // missiles
    for i in 0..4 {
        let col = if (i as u32) < g.cmdr.missiles { if g.lock.is_some() && i == 0 { 0xFF4040 } else if g.arming && i == 0 { 0xFFD040 } else { 0x40FF60 } } else { 0x182038 };
        c.fill_rect(20 + i * 30, top + 156, 22, 14, col);
    }
    let speed = g.speed / 420.0;
    bar(c, 1030, top + 18, 200, speed, 0xFFD040, "SP");
    // roll / pitch indicators
    c.text(1030, top + 40, "RL", DIM, 1);
    c.fill_rect(1060, top + 40, 200, 9, 0x182038);
    c.fill_rect(1160 + (g.roll / 2.0 * 95.0) as i32 - 3, top + 40, 6, 9, 0xFFD040);
    c.text(1030, top + 62, "DC", DIM, 1);
    c.fill_rect(1060, top + 62, 200, 9, 0x182038);
    c.fill_rect(1160 + (g.pitch / 1.2 * 95.0) as i32 - 3, top + 62, 6, 9, 0xFFD040);
    // energy banks
    let e = g.energy;
    for k in 0..4 {
        let v = ((e * 4.0) - (3 - k) as f32).clamp(0.0, 1.0);
        bar(c, 1030, top + 88 + k * 20, 200, v, 0x40FF60, &format!("{}", 4 - k));
    }
    // scanner
    let (scx, scy, rx, ry) = (640.0, top as f32 + 100.0, 330.0, 70.0);
    c.circle(scx, scy, rx, ry, 0x2A4A3A, 64, false);
    c.circle(scx, scy, rx * 0.5, ry * 0.5, 0x1F3A2E, 48, true);
    c.line(scx - rx, scy, scx + rx, scy, 0x1F3A2E, 1.0, (0, H as i32));
    c.line(scx, scy - ry, scx, scy + ry, 0x1F3A2E, 1.0, (0, H as i32));
    let range = 12000.0;
    let ships = g.ships.clone();
    for s in &ships {
        if s.cloak && s.fired <= 0.0 {
            continue;
        }
        let p = s.pos;
        if p.len() > range {
            continue;
        }
        let x = scx + p.x / range * rx;
        let y = scy - p.z / range * ry;
        let h = -p.y / range * 120.0;
        let col = match s.role {
            Role::Station => 0x60C0FF,
            Role::Police => 0x4060FF,
            Role::Trader | Role::Hunter => if s.hostile { 0xFF4040 } else { 0xE0E0E0 },
            Role::Rock | Role::Cargo(_) => 0xA08060,
            Role::Missile { .. } => 0xFFFF40,
            Role::Mission(_) => 0xFF40FF,
            _ => if s.hostile { 0xFF4040 } else { 0xC0C0C0 },
        };
        c.line(x, y, x, y + h, col, 1.2, (top, H as i32));
        c.fill_rect(x as i32 - 3, (y + h) as i32 - 2, 7, 4, col);
    }
    // compass: station or planet direction
    let tgt = ships.iter().find(|s| s.role == Role::Station).map(|s| s.pos).unwrap_or(g.planet);
    let d = tgt.norm();
    let (ccx, ccy) = (930.0, top as f32 + 100.0);
    c.circle(ccx, ccy, 34.0, 34.0, FRAME, 32, false);
    let col = if d.z > 0.0 { 0x40FF60 } else { 0xFF4040 };
    c.glow_dot(ccx + d.x * 30.0, ccy - d.y * 30.0, 6.0, col, 1.0, H);
    c.text(870, top + 150, cond, ccol, 2);
    let sysname = g.sys().name.clone();
    let c = &mut g.canvas;
    c.text(270, top + 150, &if g.in_witchspace { "Witchspace".to_string() } else { sysname }, DIM, 2);
    if g.autodock {
        c.text(270, top + 18, "AUTODOCK", 0x80C0FF, 2);
    }
    if g.mouse.captured && g.keymap.mouse_flight {
        // virtual stick position
        let (bx, by) = (270.0, top as f32 + 100.0);
        c.circle(bx + 40.0, by, 34.0, 34.0, FRAME, 24, false);
        c.glow_dot(bx + 40.0 + g.stick.0 * 30.0, by + g.stick.1 * 30.0, 6.0, 0xFFD860, 1.0, H);
        c.text(250, top + 146 - 20, "MOUSE", DIM, 1);
    }
}

/// When a ship is locked as a missile target, show where it is: a bracket round
/// it if it's in view, or an arrow at the edge of the view pointing towards it.
fn target_arrow(g: &mut Game) {
    let Some(id) = g.lock else { return };
    let Some(s) = g.ships.iter().find(|s| s.id == id) else { return };
    let p = to_view(s.pos, g.view);
    let col = 0xFFC040;
    let clip = (0, VIEW_H as i32);
    let (cx, cy) = (render::CX, render::CY);
    let margin = 28.0;
    let (w, h) = (render::W as f32, VIEW_H as f32);
    if let Some((x, y)) = render::project(p) {
        if x > margin && x < w - margin && y > margin && y < h - margin {
            let r = 18.0;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let (bx, by) = (x + sx * r, y + sy * r);
                g.canvas.line(bx, by, bx - sx * 8.0, by, col, 2.0, clip);
                g.canvas.line(bx, by, bx, by - sy * 8.0, col, 2.0, clip);
            }
            return;
        }
    }
    // off screen or behind: arrow at the edge, pointing the way to turn
    let (mut dx, mut dy) = (p.x, -p.y);
    if dx.abs() < 1e-3 && dy.abs() < 1e-3 {
        dy = 1.0;
    }
    let len = (dx * dx + dy * dy).sqrt();
    dx /= len;
    dy /= len;
    let kx = if dx.abs() > 1e-6 { (cx - margin) / dx.abs() } else { f32::MAX };
    let ky = if dy.abs() > 1e-6 { (cy - margin) / dy.abs() } else { f32::MAX };
    let k = kx.min(ky);
    let (tx, ty) = (cx + dx * k, cy + dy * k);
    let (bx, by) = (tx - dx * 26.0, ty - dy * 26.0);
    let (nx, ny) = (-dy * 13.0, dx * 13.0);
    for t in 0..7 {
        let f = t as f32 / 6.0;
        g.canvas.line(tx, ty, bx + nx * (f * 2.0 - 1.0), by + ny * (f * 2.0 - 1.0), col, 2.0, clip);
    }
    let dist = s.pos.len();
    g.canvas.text_c((bx - dx * 22.0) as i32, (by - dy * 22.0 - 6.0) as i32, &format!("{:.0}", dist / 100.0), col, 1);
}
