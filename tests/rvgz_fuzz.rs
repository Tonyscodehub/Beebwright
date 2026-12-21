//! Randomised check of the RISC-V -> 65GZ064 translator: random straight-line and branching
//! RV32IM programs run on a reference interpreter and as translated 65GZ code, and every
//! register and data byte must match.
use beebwright::machine::{Machine, EXT_RAM_BASE};
use beebwright::rvgz::{translate_raw, REGS, TRAP_SYSCALL};

const TEXT: u32 = 0x0010_0000;
const DATA: u32 = 0x0018_0000;
const DATA_LEN: usize = 256;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 >> 16) as u32 }
    fn below(&mut self, n: u32) -> u32 { self.next() % n }
}

fn r_type(f7: u32, rs2: u32, rs1: u32, f3: u32, rd: u32, op: u32) -> u32 { (f7 << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op }
fn i_type(imm: i32, rs1: u32, f3: u32, rd: u32, op: u32) -> u32 { (((imm as u32) & 0xFFF) << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op }
fn s_type(imm: i32, rs2: u32, rs1: u32, f3: u32) -> u32 {
    let i = imm as u32 & 0xFFF;
    ((i >> 5) << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | ((i & 31) << 7) | 0x23
}
fn b_type(off: i32, rs2: u32, rs1: u32, f3: u32) -> u32 {
    let i = off as u32;
    (((i >> 12) & 1) << 31) | (((i >> 5) & 0x3F) << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | (((i >> 1) & 15) << 8) | (((i >> 11) & 1) << 7) | 0x63
}

/// x8 always holds DATA (never written), x0..x15 are used
fn random_program(rng: &mut Rng, len: usize) -> Vec<u32> {
    let reg = |rng: &mut Rng| { let r = rng.below(16); if r == 8 { 9 } else { r } };
    let any = |rng: &mut Rng| rng.below(16);
    let imm = |rng: &mut Rng| match rng.below(4) { 0 => rng.below(16) as i32, 1 => -(rng.below(16) as i32), 2 => (rng.below(4096) as i32) - 2048, _ => [0, 1, -1, 2047, -2048][rng.below(5) as usize] };
    let mut p = vec![];
    while p.len() < len {
        let k = rng.below(10);
        let w = match k {
            0 | 1 => {
                let (f3, f7) = [(0, 0), (0, 0x20), (1, 0), (2, 0), (3, 0), (4, 0), (5, 0), (5, 0x20), (6, 0), (7, 0)][rng.below(10) as usize];
                r_type(f7, any(rng), any(rng), f3, reg(rng), 0x33)
            }
            2 => r_type(1, any(rng), any(rng), rng.below(8), reg(rng), 0x33),
            3 | 4 => {
                let f3 = [0, 2, 3, 4, 6, 7, 1, 5][rng.below(8) as usize];
                if f3 == 1 || f3 == 5 {
                    let sh = rng.below(32) as i32 | if f3 == 5 && rng.below(2) == 1 { 0x400 } else { 0 };
                    i_type(sh, any(rng), f3, reg(rng), 0x13)
                } else {
                    i_type(imm(rng), any(rng), f3, reg(rng), 0x13)
                }
            }
            5 => (rng.next() & 0xFFFF_F000) | (reg(rng) << 7) | if rng.below(2) == 0 { 0x37 } else { 0x17 },
            6 => {
                let f3 = [0, 1, 2, 4, 5][rng.below(5) as usize];
                let align = match f3 { 0 | 4 => 1, 1 | 5 => 2, _ => 4 };
                let t = (rng.below(DATA_LEN as u32 - 4) & !(align - 1)) as i32;
                i_type(t - 64, 8, f3, reg(rng), 0x03) // x8 = DATA + 64, so offsets run from -64
            }
            7 => {
                let f3 = rng.below(3);
                let align = 1 << f3;
                let t = (rng.below(DATA_LEN as u32 - 4) & !(align - 1)) as i32;
                s_type(t - 64, any(rng), 8, f3)
            }
            8 => {
                // short forward branch over 1-3 instructions
                let skip = 1 + rng.below(3) as i32;
                let f3 = [0, 1, 4, 5, 6, 7][rng.below(6) as usize];
                b_type(4 * (skip + 1), any(rng), any(rng), f3)
            }
            _ => i_type(imm(rng), any(rng), 0, reg(rng), 0x13),
        };
        p.push(w);
    }
    // room for a final forward branch, then stop
    p.extend_from_slice(&[0x13, 0x13, 0x13]); // nop
    p.push(0x0000_0073); // ecall
    p
}

fn reference(prog: &[u32], regs: &mut [u32; 32], mem: &mut [u8]) {
    let mut pc = TEXT;
    loop {
        let w = prog[((pc - TEXT) / 4) as usize];
        let (op, rd, f3, r1, r2, f7) = (w & 0x7F, (w >> 7) & 31, (w >> 12) & 7, (w >> 15) & 31, (w >> 20) & 31, w >> 25);
        let ii = (w as i32) >> 20;
        let si = (((w & 0xFE00_0000) as i32) >> 20) | ((w >> 7) & 31) as i32;
        let bi = (((w & 0x8000_0000) as i32) >> 19) | ((w & 0x80) << 4) as i32 | ((w >> 20) & 0x7E0) as i32 | ((w >> 7) & 0x1E) as i32;
        let (a, b) = (regs[r1 as usize], regs[r2 as usize]);
        let mut npc = pc + 4;
        let mut v = None;
        let addr = |x: u32| (x - DATA) as usize;
        match op {
            0x37 => v = Some(w & 0xFFFF_F000),
            0x17 => v = Some(pc.wrapping_add(w & 0xFFFF_F000)),
            0x63 => {
                let t = match f3 { 0 => a == b, 1 => a != b, 4 => (a as i32) < (b as i32), 5 => (a as i32) >= (b as i32), 6 => a < b, _ => a >= b };
                if t { npc = pc.wrapping_add(bi as u32) }
            }
            0x03 => {
                let ad = addr(a.wrapping_add(ii as u32));
                v = Some(match f3 {
                    0 => mem[ad] as i8 as i32 as u32,
                    1 => i16::from_le_bytes([mem[ad], mem[ad + 1]]) as i32 as u32,
                    2 => u32::from_le_bytes([mem[ad], mem[ad + 1], mem[ad + 2], mem[ad + 3]]),
                    4 => mem[ad] as u32,
                    _ => u16::from_le_bytes([mem[ad], mem[ad + 1]]) as u32,
                });
            }
            0x23 => {
                let ad = addr(a.wrapping_add(si as u32));
                let n = 1 << f3;
                mem[ad..ad + n].copy_from_slice(&b.to_le_bytes()[..n]);
            }
            0x13 => v = Some(match f3 {
                0 => a.wrapping_add(ii as u32), 2 => ((a as i32) < ii) as u32, 3 => (a < ii as u32) as u32,
                4 => a ^ ii as u32, 6 => a | ii as u32, 7 => a & ii as u32, 1 => a << (ii & 31),
                _ => if w & 0x4000_0000 != 0 { ((a as i32) >> (ii & 31)) as u32 } else { a >> (ii & 31) },
            }),
            0x33 if f7 == 1 => v = Some(match f3 {
                0 => a.wrapping_mul(b),
                1 => (((a as i32 as i64) * (b as i32 as i64)) >> 32) as u32,
                2 => (((a as i32 as i64) * (b as u64 as i64)) >> 32) as u32,
                3 => (((a as u64) * (b as u64)) >> 32) as u32,
                4 => if b == 0 { u32::MAX } else if a == 0x8000_0000 && b == u32::MAX { a } else { ((a as i32) / (b as i32)) as u32 },
                5 => if b == 0 { u32::MAX } else { a / b },
                6 => if b == 0 { a } else if a == 0x8000_0000 && b == u32::MAX { 0 } else { ((a as i32) % (b as i32)) as u32 },
                _ => if b == 0 { a } else { a % b },
            }),
            0x33 => v = Some(match (f3, f7) {
                (0, 0) => a.wrapping_add(b), (0, _) => a.wrapping_sub(b), (1, _) => a << (b & 31),
                (2, _) => ((a as i32) < (b as i32)) as u32, (3, _) => (a < b) as u32, (4, _) => a ^ b,
                (5, 0) => a >> (b & 31), (5, _) => ((a as i32) >> (b & 31)) as u32, (6, _) => a | b, _ => a & b,
            }),
            0x73 => return,
            _ => panic!("bad op"),
        }
        if let Some(v) = v { if rd != 0 { regs[rd as usize] = v } }
        pc = npc;
    }
}

fn run_case(m: &mut Machine, prog: &[u32], regs: &[u32; 32], mem: &[u8]) -> Result<(), String> {
    let img = translate_raw(TEXT, prog, vec![(DATA, mem.to_vec())]).map_err(|e| e.to_string())?;
    let mut rr = *regs;
    let mut rm = mem.to_vec();
    reference(prog, &mut rr, &mut rm);
    m.bus.ext_ram.fill(0);
    for (a, d) in &img.segments {
        let o = (a - EXT_RAM_BASE) as usize;
        m.bus.ext_ram[o..o + d.len()].copy_from_slice(d);
    }
    for r in 0..32 {
        let o = (REGS - EXT_RAM_BASE) as usize + 4 * r;
        m.bus.ext_ram[o..o + 4].copy_from_slice(&regs[r].to_le_bytes());
    }
    m.cpu.gz = 64;
    m.cpu.p |= beebwright::cpu::I;
    m.cpu.set_reg(5, REGS as u64);
    m.cpu.set_reg(6, beebwright::rvgz::GZ_STACK as u64);
    m.cpu.set_reg(7, img.entry as u64);
    m.bus.hosted_gz = true;
    let mut fast = beebwright::gzfast::GzFast::new(beebwright::rvgz::CODE_BASE, img.code_size + 16);
    let mut n = 0;
    match fast.run(&mut m.cpu, &mut m.bus, 100_000, &mut n) {
        beebwright::gzfast::Stop::Trap(id) if id == TRAP_SYSCALL => {}
        _ => return Err("didn't finish".into()),
    }
    m.cpu.trap = None;
    let mut out = String::new();
    for r in 0..32 {
        let o = (REGS - EXT_RAM_BASE) as usize + 4 * r;
        let got = u32::from_le_bytes(m.bus.ext_ram[o..o + 4].try_into().unwrap());
        if got != rr[r] { out += &format!("x{r}: got {got:08x} want {:08x}\n", rr[r]) }
    }
    let o = (DATA - EXT_RAM_BASE) as usize;
    if m.bus.ext_ram[o..o + DATA_LEN] != rm[..] { out += "memory differs\n" }
    if out.is_empty() { Ok(()) } else { Err(out) }
}

#[test]
fn translator_matches_reference() {
    let mut rng = Rng(0x1234_5678_9ABC);
    let mut m = Machine::new(beebwright::MOS_ROM, beebwright::BASIC_ROM, 44100.0);
    for case in 0..20000 {
        let len = 4 + rng.below(40) as usize;
        let prog = random_program(&mut rng, len);
        let mut regs = [0u32; 32];
        for r in 1..16 { regs[r] = match rng.below(4) { 0 => rng.below(64), 1 => rng.next() | 0x8000_0000, 2 => [0, 1, u32::MAX, 0x8000_0000, 0x7FFF_FFFF][rng.below(5) as usize], _ => rng.next() } }
        regs[8] = DATA + 64;
        let mem: Vec<u8> = (0..DATA_LEN).map(|_| rng.next() as u8).collect();
        if let Err(e) = run_case(&mut m, &prog, &regs, &mem) {
            // shrink: replace instructions with nops while it still fails
            let mut p = prog.clone();
            let mut changed = true;
            while changed {
                changed = false;
                for k in 0..p.len() - 4 {
                    if p[k] == 0x13 { continue }
                    let mut q = p.clone();
                    q[k] = 0x13;
                    if run_case(&mut m, &q, &regs, &mem).is_err() { p = q; changed = true }
                }
            }
            let kept: Vec<String> = p.iter().enumerate().filter(|(_, &w)| w != 0x13).map(|(i, w)| format!("{i}:{w:08x}")).collect();
            panic!("case {case}: {e}\nminimal program {kept:?}\nregs {:08x?}\nfinal: {}", &regs[..16], run_case(&mut m, &p, &regs, &mem).err().unwrap_or_default());
        }
    }
}
