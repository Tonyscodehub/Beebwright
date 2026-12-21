//! Headless runner for testing: headless <frames> [--paste TEXT]... [--mount file] [--key code] [--gfx n] --out file.ppm
use beebwright::machine::Machine;
use beebwright::video::{GfxMode, PaletteMode};
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut m = Machine::new(beebwright::MOS_ROM, beebwright::BASIC_ROM, 44100.0);
    let mut out = String::from("out.ppm");
    let mut wav: Option<String> = None;
    let mut i = 1;
    // script: sequence of actions
    while i < args.len() {
        match args[i].as_str() {
            "--run" => { let n: usize = args[i + 1].parse().unwrap(); for _ in 0..n { m.run_frame(); } i += 2; }
            "--paste" => { m.paste(&args[i + 1].replace("\\n", "\n")); i += 2; }
            "--mount" => { let t = m.ext.mount(std::path::Path::new(&args[i + 1])); eprintln!("mount: {:?}", t); i += 2; }
            "--host" => { m.ext.host_dir = args[i + 1].clone().into(); i += 2; }
            "--shiftbreak" => { m.set_key(0x00, true); m.break_key(); for _ in 0..60 { m.run_frame(); } m.set_key(0x00, false); i += 1; }
            "--break" => { m.break_key(); i += 1; }
            "--gfx" => { m.opts.gfx = [GfxMode::Original, GfxMode::Sharp, GfxMode::Smooth, GfxMode::Crt, GfxMode::Glow][args[i + 1].parse::<usize>().unwrap()]; i += 2; }
            "--pal" => { m.opts.palette = [PaletteMode::Classic, PaletteMode::Vivid, PaletteMode::Soft, PaletteMode::Custom][args[i + 1].parse::<usize>().unwrap()]; i += 2; }
            "--key" => { let c = u8::from_str_radix(&args[i + 1], 16).unwrap(); m.set_key(c, true); for _ in 0..5 { m.run_frame(); } eprintln!("held: EC={:02X} ED={:02X} ifr={:02X} latch={:02X}", m.bus.peek(0xEC), m.bus.peek(0xED), m.bus.sysvia.ifr, m.bus.latch); m.set_key(c, false); i += 2; }
            "--state" => { eprintln!("latch={:02X} ier={:02X} ifr={:02X} ddra={:02X} ora={:02X} pcr={:02X} keysA={}", m.bus.latch, m.bus.sysvia.ier, m.bus.sysvia.ifr, m.bus.sysvia.ddra, m.bus.sysvia.ora, m.bus.sysvia.pcr, m.bus.keys[4][1]); i += 1; }
            "--bench" => { let n: usize = args[i + 1].parse().unwrap(); let t = std::time::Instant::now(); for _ in 0..n { m.run_frame(); let _ = m.screen(); } eprintln!("{} frames+render in {:?} ({:.2} ms/frame)", n, t.elapsed(), t.elapsed().as_secs_f64()*1000.0/n as f64); i += 2; }
            "--vlog" => { let vs = m.bus.last_vstart.as_ref().unwrap(); eprintln!("crtc {:?} ctrl {:02X}", vs.crtc, vs.ula_ctrl); for e in m.bus.last_vlog.iter().filter(|e| e.1==1) { eprintln!("  t={} line={:.1} a={} v={:02X}", e.0, e.0 as f64/128.0, e.2, e.3); } i += 1; }
            "--hold" => { let c = u8::from_str_radix(&args[i + 1], 16).unwrap(); let n: usize = args[i + 2].parse().unwrap(); m.set_key(c, true); for _ in 0..n { m.run_frame(); } m.set_key(c, false); m.run_frame(); i += 3; }
            "--snap" => { let s = m.screen(); let mut f = std::fs::File::create(&args[i + 1]).unwrap(); write!(f, "P6\n{} {}\n255\n", s.w, s.h).unwrap(); let mut b = Vec::new(); for p in &s.px { b.push((p >> 16) as u8); b.push((p >> 8) as u8); b.push(*p as u8); } f.write_all(&b).unwrap(); i += 2; }
            "--sw" => { if let Some(g) = m.ext.game.as_mut() { g.debug(&args[i + 1]); } i += 2; }
            "--doomrt" => {
                // --doomrt <doom.elf> <wad dir> <seconds>: real-time run, as the Windows app does
                let elf = std::fs::read(&args[i + 1]).unwrap();
                let secs: f64 = args[i + 3].parse().unwrap();
                m.doom_lockstep = false;
                m.start_doom_elf(&elf, args[i + 2].clone().into()).unwrap();
                let t = std::time::Instant::now();
                let mut peak = 0.0f32;
                let mut sum2 = 0.0f64;
                let mut ns = 0usize;
                let mut next = std::time::Instant::now();
                while t.elapsed().as_secs_f64() < secs && m.doom.is_some() {
                    m.audio.clear();
                    m.run_frame();
                    for v in &m.audio { peak = peak.max(v.abs()); sum2 += (*v as f64) * (*v as f64); ns += 1; }
                    next += std::time::Duration::from_millis(20);
                    if let Some(w) = next.checked_duration_since(std::time::Instant::now()) { std::thread::sleep(w) }
                }
                if let Some(d) = m.doom.as_ref() {
                    eprintln!("[real time: {} frames shown in {:.1}s = {:.1} fps; audio peak {:.3}, rms {:.4}]", d.frames, t.elapsed().as_secs_f64(), d.frames as f64 / t.elapsed().as_secs_f64(), peak, (sum2 / ns.max(1) as f64).sqrt());
                    let s = m.screen();
                    let mut f = std::fs::File::create("/tmp/doomrt.ppm").unwrap();
                    write!(f, "P6 {} {} 255\n", s.w, s.h).unwrap();
                    let b: Vec<u8> = s.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
                    f.write_all(&b).unwrap();
                }
                i += 4;
            }
            "--doom" => {
                // --doom <doom.elf> <wad dir> <frames> <out dir> <save every>: deterministic Doom run
                let elf = std::fs::read(&args[i + 1]).unwrap();
                let frames: u64 = args[i + 3].parse().unwrap();
                let (dir, every): (&str, u64) = (&args[i + 4], args[i + 5].parse().unwrap());
                m.doom_lockstep = true;
                m.start_doom_elf(&elf, args[i + 2].clone().into()).unwrap();
                let t = std::time::Instant::now();
                if let Some(d) = m.doom.as_mut() { d.capture = Some((dir.into(), every)); }
                if let Ok(k) = std::env::var("TRACE_FROM").map(|v| v.parse::<u64>().unwrap()) {
                    // run until the k-th host call has completed, then single-step and log RISC-V addresses
                    let mut calls = 0u64;
                    let mut fast = beebwright::gzfast::GzFast::new(beebwright::rvgz::CODE_BASE, 4 << 20);
                    let mut n = 0u64;
                    let sr = 44100.0;
                    while calls < k {
                        if let beebwright::gzfast::Stop::Trap(_) = fast.run(&mut m.cpu, &mut m.bus, 1 << 30, &mut n) {
                            m.cpu.trap = None;
                            m.doom.as_mut().unwrap().syscall(&mut m.bus.ext_ram, sr);
                            calls += 1;
                        }
                    }
                    let mut out = String::new();
                    let mut last = None;
                    let mut count = 0;
                    while count < 3000 {
                        let pc = m.doom_rv_pc();
                        if pc != last { if let Some(p) = pc { out += &format!("{p:08x}\n"); count += 1; } last = pc; }
                        if let beebwright::gzfast::Stop::Trap(_) = fast.run(&mut m.cpu, &mut m.bus, 1, &mut n) {
                            m.cpu.trap = None;
                            m.doom.as_mut().unwrap().syscall(&mut m.bus.ext_ram, sr);
                        }
                    }
                    std::fs::write("/tmp/gz_trace.txt", out).unwrap();
                    std::process::exit(0);
                }
                let limit: u64 = std::env::var("DOOM_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(u64::MAX);
                let play = std::env::var("DOOM_PLAY").ok();
                let mut last_f = 0usize;
                loop {
                    let Some(f) = m.doom.as_ref().map(|d| d.frames) else { break };
                    if f >= frames { break }
                    if let Some(mode) = &play {
                        // start a new game from the menu, then (if "mouse") turn and fire with the mouse
                        let d = m.doom.as_mut().unwrap();
                        // (frame, key, down): menu, New Game, episode, skill
                        const STEPS: [(u64, i32, bool); 8] = [(30, 27, true), (32, 27, false), (38, 13, true), (40, 13, false), (46, 13, true), (48, 13, false), (54, 13, true), (56, 13, false)];
                        while last_f < STEPS.len() && f >= STEPS[last_f].0 {
                            d.press(STEPS[last_f].1, STEPS[last_f].2);
                            last_f += 1;
                        }
                        if mode == "wasd" {
                            // hold W (forward) then D (strafe right), then use E
                            if f >= 90 && f < 92 { d.press(b'w' as i32, true) }
                            if f >= 110 && f < 112 { d.press(b'w' as i32, false); d.press(b'd' as i32, true) }
                            if f >= 120 && f < 122 { d.press(b'd' as i32, false) }
                        }
                        let _ = d;
                        if mode == "mouse" {
                            // as the Windows app does: pointer captured, motion and buttons in m.mouse
                            m.mouse.captured = true;
                            if (90..110).contains(&f) { m.mouse.dx += 30.0 }
                            m.mouse.left = (115..125).contains(&f);
                        }
                    }
                    let d = m.doom.as_ref().unwrap();
                    if d.instructions > limit {
                        eprint!("{}", d.log);
                        eprintln!("\n[stopped after {} instructions, {} frames] 65GZ pc &{:08X} = RISC-V {:08X?}", d.instructions, d.frames, m.cpu.full_pc(), m.doom_rv_pc().map(|v| format!("{v:08x}")));
                        for _ in 0..8 { m.cpu.step(&mut m.bus, false); eprintln!("  pc &{:08X} rv {:?}", m.cpu.full_pc(), m.doom_rv_pc().map(|v| format!("{v:08x}"))); }
                        std::process::exit(1);
                    }
                    m.run_frame();
                }
                if let Some(d) = m.doom.as_ref() {
                    eprint!("{}", d.log);
                    let el = t.elapsed().as_secs_f64();
                    eprintln!("[{} frames, {} 65GZ instructions in {:.1}s: {:.1} M instr/s, {:.1} frames/s]",
                        d.frames, d.instructions, el, d.instructions as f64 / el / 1e6, d.frames as f64 / el);
                }
                i += 6;
            }
            "--out" => { out = args[i + 1].clone(); i += 2; }
            "--wav" => { wav = Some(args[i + 1].clone()); m.audio.clear(); i += 2; }
            "--dump" => {
                let a = u16::from_str_radix(&args[i + 1], 16).unwrap();
                let s: Vec<String> = (0..16).map(|k| format!("{:02X}", m.bus.peek(a + k))).collect();
                eprintln!("{:04X}: {}  pc={:04X}", a, s.join(" "), m.cpu.pc);
                i += 2;
            }
            _ => { eprintln!("unknown arg {}", args[i]); i += 1; }
        }
    }
    let s = m.screen();
    let mut f = std::fs::File::create(&out).unwrap();
    write!(f, "P6\n{} {}\n255\n", s.w, s.h).unwrap();
    let mut buf = Vec::with_capacity(s.w * s.h * 3);
    for p in &s.px { buf.push((p >> 16) as u8); buf.push((p >> 8) as u8); buf.push(*p as u8); }
    f.write_all(&buf).unwrap();
    eprintln!("screen {}x{} aspect {:.2}, modern={}, pc={:04X}", s.w, s.h, s.aspect, m.ext.modern.active, m.cpu.pc);
    if let Some(w) = wav {
        let data: Vec<i16> = m.audio.iter().map(|v| (v * 32767.0) as i16).collect();
        let mut f = std::fs::File::create(w).unwrap();
        let n = data.len() * 2;
        f.write_all(b"RIFF").unwrap(); f.write_all(&(36 + n as u32).to_le_bytes()).unwrap(); f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap(); f.write_all(&1u16.to_le_bytes()).unwrap(); f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&44100u32.to_le_bytes()).unwrap(); f.write_all(&(44100u32 * 4).to_le_bytes()).unwrap(); f.write_all(&4u16.to_le_bytes()).unwrap(); f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap(); f.write_all(&(n as u32).to_le_bytes()).unwrap();
        for d in data { f.write_all(&d.to_le_bytes()).unwrap(); }
        let peak = m.audio.iter().fold(0f32, |a, &b| a.max(b.abs()));
        eprintln!("audio samples {} peak {:.3}", m.audio.len(), peak);
    }
}
