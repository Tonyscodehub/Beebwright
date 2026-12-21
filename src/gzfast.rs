//! Fast path for hosted 65GZ064 programs (such as the translated Doom engine).
//!
//! Executes the same instructions with the same results as `gz::exec`, but decodes each
//! instruction once (cached by address) and works directly on extended RAM, with the
//! BBC side paused and interrupts off. Anything it doesn't specialise is handed to the
//! general interpreter for that one instruction.

use crate::cpu::{Cpu, C, N, V, Z};
use crate::gz::{lane_get, lane_set};
use crate::machine::{Bus, EXT_RAM_BASE};

#[derive(Clone, Copy, Default)]
struct Op {
    kind: u8,
    op0: u8,
    b1: u8,
    len: u8,
    imm: u16,
    target: u32,
    /// specialised 32-bit form (F_*), 0 = use the general path
    fast: u8,
    s: u8,
    d: u8,
    sub: u8,
}

// Specialised 32-bit forms with registers R1-R6 only (no R0 / R7 operands)
const F_NONE: u8 = 0;
const F_ALU_OFF: u8 = 1;
const F_ALU_REG: u8 = 2;
const F_ALU_IMM: u8 = 3;
const F_LD_OFF: u8 = 4;
const F_LD_IND: u8 = 5;
const F_ST_OFF: u8 = 6;
const F_ST_IND: u8 = 7;
const F_MOV_REG: u8 = 8;
const F_MOVS_IMM: u8 = 9;
const F_MOV_IMM: u8 = 10;
const F_JMP_IND: u8 = 11;
const F_BRANCH: u8 = 12;
const F_MOVL: u8 = 13;
const F_ALU_IND: u8 = 14;

const K_NONE: u8 = 0;
const K_GENERIC: u8 = 1;
const K_ALU: u8 = 2; // opc 0..7
const K_LD: u8 = 3;
const K_ST: u8 = 4;
const K_MOV: u8 = 5;
const K_MOVL: u8 = 6;
const K_X64: u8 = 7;
const K_SHIFT: u8 = 8;
const K_SWAP: u8 = 9;
const K_MULDIV: u8 = 10;
const K_JSR: u8 = 11;
const K_RTS: u8 = 12;
const K_BRANCH: u8 = 13;
const K_TRAP: u8 = 14;

pub struct GzFast {
    base: u32,
    ops: Vec<Op>,
}

pub enum Stop {
    Budget,
    Trap(u8),
}

#[inline]
fn bits(w: u8, q: bool) -> u32 {
    match w {
        0 => 8,
        1 => 16,
        2 => if q { 32 } else { 16 },
        _ => if q { 64 } else { 32 },
    }
}
#[inline]
fn mask(nb: u32) -> u64 { if nb >= 64 { u64::MAX } else { (1u64 << nb) - 1 } }

struct St<'a> {
    r: [u64; 8],
    r0: u64,
    r0_live: bool,
    r0_next: bool,
    x64: bool,
    p: u8,
    pc: u32,
    ram: &'a mut [u8],
}

impl<'a> St<'a> {
    #[inline]
    fn reg(&self, n: usize) -> u64 {
        match n {
            0 => if self.r0_live { self.r0 } else { 0 },
            7 => self.pc as u64,
            k => self.r[k],
        }
    }
    #[inline]
    fn set(&mut self, n: usize, v: u64) {
        match n {
            0 => { self.r0 = v; self.r0_next = true }
            7 => self.pc = v as u32,
            k => self.r[k] = v,
        }
    }
    #[inline]
    fn zn(&mut self, v: u64, nb: u32) {
        let z = v & mask(nb) == 0;
        let n = (v >> (nb - 1)) & 1 != 0;
        self.p = (self.p & !(Z | N)) | if z { Z } else { 0 } | if n { N } else { 0 };
    }
    #[inline(always)]
    fn rd32(&self, a: u32) -> u32 {
        let o = a.wrapping_sub(EXT_RAM_BASE) as usize;
        match self.ram.get(o..o + 4) {
            Some(s) => u32::from_le_bytes([s[0], s[1], s[2], s[3]]),
            None => 0xFFFF_FFFF,
        }
    }
    #[inline(always)]
    fn wr32(&mut self, a: u32, v: u32) {
        let o = a.wrapping_sub(EXT_RAM_BASE) as usize;
        if let Some(s) = self.ram.get_mut(o..o + 4) {
            s.copy_from_slice(&v.to_le_bytes());
        }
    }
    #[inline]
    fn rd(&self, a: u32, n: u32) -> u64 {
        match n {
            4 => return self.rd32(a) as u64,
            1 => {
                let o = a.wrapping_sub(EXT_RAM_BASE) as usize;
                return self.ram.get(o).copied().unwrap_or(0xFF) as u64;
            }
            2 => {
                let o = a.wrapping_sub(EXT_RAM_BASE) as usize;
                return match self.ram.get(o..o + 2) { Some(s) => u16::from_le_bytes([s[0], s[1]]) as u64, None => 0xFFFF };
            }
            _ => {}
        }
        let o = a.wrapping_sub(EXT_RAM_BASE) as usize;
        match self.ram.get(o..o + n as usize) {
            Some(s) => {
                let mut b = [0u8; 8];
                b[..n as usize].copy_from_slice(s);
                u64::from_le_bytes(b)
            }
            None => mask(8 * n) ,
        }
    }
    #[inline]
    fn wr(&mut self, a: u32, n: u32, v: u64) {
        match n {
            4 => return self.wr32(a, v as u32),
            1 => {
                let o = a.wrapping_sub(EXT_RAM_BASE) as usize;
                if let Some(b) = self.ram.get_mut(o) { *b = v as u8 }
                return;
            }
            2 => {
                let o = a.wrapping_sub(EXT_RAM_BASE) as usize;
                if let Some(s) = self.ram.get_mut(o..o + 2) { s.copy_from_slice(&(v as u16).to_le_bytes()) }
                return;
            }
            _ => {}
        }
        let o = a.wrapping_sub(EXT_RAM_BASE) as usize;
        if let Some(s) = self.ram.get_mut(o..o + n as usize) {
            s.copy_from_slice(&v.to_le_bytes()[..n as usize]);
        }
    }
    #[inline]
    fn imm_ext(&self, imm: u64, nb: u32) -> u64 {
        if nb > 16 { (self.reg(0) & !0xFFFF & mask(nb)) | imm } else { imm }
    }
    #[inline]
    fn add_flags(&mut self, a: u64, b: u64, cin: u64, nb: u32) -> u64 {
        let mk = mask(nb);
        let (a, b) = (a & mk, b & mk);
        let full = (a as u128) + (b as u128) + cin as u128;
        let r = (full as u64) & mk;
        if (full >> nb) & 1 != 0 { self.p |= C } else { self.p &= !C }
        let sign = 1u64 << (nb - 1);
        if (a ^ r) & (b ^ r) & sign != 0 { self.p |= V } else { self.p &= !V }
        self.zn(r, nb);
        r
    }
    /// ALU-style source: [R], [R,off16], R lane, #imm16
    #[inline]
    fn alu_src(&mut self, m: u8, s: usize, w: u8, q: bool, imm: u16) -> (u64, Option<u32>) {
        let nb = bits(w, q);
        match m {
            0 => { let a = self.reg(s) as u32; (self.rd(a, nb / 8), Some(a)) }
            1 => { let a = (self.reg(s).wrapping_add(imm as u64) & 0xFFFF_FFFF) as u32; (self.rd(a, nb / 8), Some(a)) }
            2 => (lane_get(self.reg(s), w, q), None),
            _ => (self.imm_ext(imm as u64, nb), None),
        }
    }
    #[inline]
    fn ls_addr(&mut self, m: u8, r: usize, n: u32, imm: u16) -> u32 {
        let base = self.reg(r);
        match m {
            0 => base as u32,
            1 => base.wrapping_add(imm as u64) as u32,
            2 => {
                if r == 6 {
                    let nb = base.wrapping_add(n as u64);
                    self.set(r, nb);
                    nb as u32
                } else {
                    self.set(r, base.wrapping_add(n as u64));
                    base as u32
                }
            }
            _ => {
                if r == 6 {
                    self.set(r, base.wrapping_sub(n as u64));
                    base as u32
                } else {
                    let nb = base.wrapping_sub(n as u64);
                    self.set(r, nb);
                    nb as u32
                }
            }
        }
    }
}

impl GzFast {
    pub fn new(base: u32, size: usize) -> Self {
        GzFast { base, ops: vec![Op::default(); size] }
    }

    fn decode(ram: &[u8], pc: u32) -> Op {
        let at = |k: u32| {
            let o = pc.wrapping_add(k).wrapping_sub(EXT_RAM_BASE) as usize;
            ram.get(o).copied().unwrap_or(0)
        };
        let op0 = at(0);
        if op0 == 0x02 {
            return Op { kind: K_TRAP, op0, b1: at(1), len: 2, imm: 0, target: 0, ..Default::default() };
        }
        if op0 & 3 != 3 {
            return Op { kind: K_GENERIC, ..Default::default() };
        }
        let b1 = at(1);
        let imm = at(2) as u16 | ((at(3) as u16) << 8);
        let opc = op0 >> 4;
        let m = (op0 >> 2) & 3;
        let sub = (b1 >> 2) & 7;
        let (kind, ext) = match opc {
            0..=7 => (K_ALU, m == 1 || m == 3),
            8 => (K_LD, m == 1),
            9 => (K_ST, m == 1),
            10 => (K_MOV, op0 & 4 != 0),
            11 => match sub {
                0 => (K_JSR, m == 1 || m == 3),
                1 => (K_RTS, false),
                7 => (K_X64, false),
                _ => return Op { kind: K_GENERIC, ..Default::default() },
            },
            12 | 13 => {
                if m != 3 { return Op { kind: K_GENERIC, ..Default::default() } }
                (K_SHIFT, false)
            }
            14 => match sub {
                2 if m == 3 => (K_SWAP, false),
                5 => (K_MOVL, true),
                6 | 7 => (K_MULDIV, m == 1 || m == 3),
                _ => return Op { kind: K_GENERIC, ..Default::default() },
            },
            _ => {
                let ext = b1 & 0x10 != 0;
                let disp: i64 = if ext {
                    let v = ((b1 as u64 & 15) << 16) | imm as u64;
                    ((v << 44) as i64) >> 44
                } else {
                    imm as i16 as i64
                };
                let target = ((pc as i64 + 2).wrapping_add(disp) as u64 & 0xFFFF_FFFF) as u32;
                let test = ((op0 >> 2) & 3) | ((b1 >> 6) << 2);
                return Op { kind: K_BRANCH, op0, b1, len: 4, imm, target, fast: F_BRANCH, sub: test, ..Default::default() };
            }
        };
        let mut op = Op { kind, op0, b1, len: if ext { 4 } else { 2 }, imm, target: 0, ..Default::default() };
        let (s, d, w) = (b1 >> 5, (b1 >> 2) & 7, b1 & 3);
        let plain = |r: u8| (1..=6).contains(&r);
        op.s = s;
        op.d = d;
        op.sub = opc;
        op.fast = match kind {
            K_ALU if w == 3 && plain(d) => match m {
                0 if plain(s) => F_ALU_IND,
                1 if plain(s) => F_ALU_OFF,
                2 if plain(s) => F_ALU_REG,
                3 => F_ALU_IMM,
                _ => F_NONE,
            },
            K_LD if w == 3 && plain(s) && plain(d) && m == 1 => F_LD_OFF,
            K_LD if w == 3 && plain(s) && plain(d) && m == 0 => F_LD_IND,
            K_LD if w == 3 && plain(s) && d == 7 && m == 0 => F_JMP_IND,
            K_ST if w == 3 && plain(s) && plain(d) && m == 1 => F_ST_OFF,
            K_ST if w == 3 && plain(s) && plain(d) && m == 0 => F_ST_IND,
            K_MOV if w == 3 && plain(d) => match op0 & 0x0C {
                0x00 if plain(s) => F_MOV_REG,
                0x0C => F_MOVS_IMM,
                0x04 => F_MOV_IMM,
                _ => F_NONE,
            },
            K_MOVL if plain(s) => F_MOVL,
            _ => F_NONE,
        };
        op
    }

    /// Run until a host trap or until `budget` instructions have executed.
    pub fn run(&mut self, cpu: &mut Cpu, bus: &mut Bus, budget: u64, done: &mut u64) -> Stop {
        let mut st = St {
            r: [0; 8],
            r0: cpu.r0_temp,
            r0_live: false,
            r0_next: cpu.r0_next,
            x64: cpu.x64,
            p: cpu.p,
            pc: cpu.full_pc() as u32,
            ram: &mut bus.ext_ram,
        };
        for k in 1..7 {
            st.r[k] = cpu.reg(k);
        }
        let mut n = 0u64;
        let stop = loop {
            if n >= budget {
                break Stop::Budget;
            }
            n += 1;
            st.r0_live = st.r0_next;
            st.r0_next = false;
            let idx = st.pc.wrapping_sub(self.base) as usize;
            let op = match self.ops.get(idx) {
                Some(o) if o.kind != K_NONE => *o,
                Some(_) => {
                    let o = Self::decode(st.ram, st.pc);
                    self.ops[idx] = o;
                    o
                }
                None => Op { kind: K_GENERIC, ..Default::default() },
            };
            if op.kind == K_GENERIC {
                // hand this one instruction to the general interpreter
                n -= 1;
                let (r, r0, r0_live, r0_next, x64, p, pc) = (st.r, st.r0, st.r0_live, st.r0_next, st.x64, st.p, st.pc);
                drop(st);
                write_back(cpu, &r, r0, r0_live || r0_next, x64, p, pc);
                cpu.r0_live = false;
                cpu.r0_next = r0_live;
                cpu.step(bus, false);
                n += 1;
                if let Some(id) = cpu.trap.take() {
                    cpu.trap = Some(id);
                    *done += n;
                    return Stop::Trap(id);
                }
                st = St { r: [0; 8], r0: cpu.r0_temp, r0_live: false, r0_next: cpu.r0_next, x64: cpu.x64, p: cpu.p, pc: cpu.full_pc() as u32, ram: &mut bus.ext_ram };
                for k in 1..7 {
                    st.r[k] = cpu.reg(k);
                }
                continue;
            }
            st.pc = st.pc.wrapping_add(op.len as u32);
            if op.fast != F_NONE && !st.x64 {
                let (s, d) = (op.s as usize, op.d as usize);
                let imm = op.imm;
                match op.fast {
                    F_LD_OFF => {
                        let v = st.rd32((st.r[s] as u32).wrapping_add(imm as u32));
                        zn32(&mut st, v);
                        st.r[d] = (st.r[d] & !0xFFFF_FFFF) | v as u64;
                    }
                    F_ST_OFF => {
                        let v = st.r[d] as u32;
                        st.wr32((st.r[s] as u32).wrapping_add(imm as u32), v);
                        zn32(&mut st, v);
                    }
                    F_LD_IND => {
                        let v = st.rd32(st.r[s] as u32);
                        zn32(&mut st, v);
                        st.r[d] = (st.r[d] & !0xFFFF_FFFF) | v as u64;
                    }
                    F_ST_IND => {
                        let v = st.r[d] as u32;
                        st.wr32(st.r[s] as u32, v);
                        zn32(&mut st, v);
                    }
                    F_ALU_OFF | F_ALU_REG | F_ALU_IMM | F_ALU_IND => {
                        let src = match op.fast {
                            F_ALU_OFF => st.rd32((st.r[s] as u32).wrapping_add(imm as u32)),
                            F_ALU_REG => st.r[s] as u32,
                            F_ALU_IND => st.rd32(st.r[s] as u32),
                            _ => (st.reg(0) as u32 & 0xFFFF_0000) | imm as u32,
                        };
                        let dst = st.r[d] as u32;
                        let r = match op.sub {
                            0 => { let r = dst | src; zn32(&mut st, r); r }
                            1 => { let r = dst & src; zn32(&mut st, r); r }
                            2 => { let r = dst ^ src; zn32(&mut st, r); r }
                            3 => add32(&mut st, dst, src, 0),
                            4 => { let c = (st.p & C) as u32; add32(&mut st, dst, src, c) }
                            5 | 7 => add32(&mut st, src, !dst, 1),
                            _ => { let c = (st.p & C) as u32; add32(&mut st, src, !dst, c) }
                        };
                        if op.sub != 7 {
                            st.r[d] = (st.r[d] & !0xFFFF_FFFF) | r as u64;
                        }
                    }
                    F_MOV_REG => {
                        let v = st.r[s] as u32;
                        zn32(&mut st, v);
                        st.r[d] = (st.r[d] & !0xFFFF_FFFF) | v as u64;
                    }
                    F_MOVS_IMM => {
                        let v = imm as i16 as i64 as u64;
                        st.p = (st.p & !(Z | N)) | if v == 0 { Z } else { 0 } | if (v as i64) < 0 { N } else { 0 };
                        st.r[d] = v;
                    }
                    F_MOV_IMM => {
                        let v = (st.reg(0) as u32 & 0xFFFF_0000) | imm as u32;
                        zn32(&mut st, v);
                        st.r[d] = (st.r[d] & !0xFFFF_FFFF) | v as u64;
                    }
                    F_JMP_IND => {
                        let v = st.rd32(st.r[s] as u32);
                        zn32(&mut st, v);
                        st.pc = v;
                    }
                    F_MOVL => {
                        let sh = 16 * (op.b1 & 3) as u64;
                        let v = (st.r[s] & !(0xFFFFu64 << sh)) | ((imm as u64) << sh);
                        st.r[s] = v;
                        st.zn(v, 64);
                    }
                    _ => {
                        let p = st.p;
                        let (nf, vf, zf, cf) = (p & N != 0, p & V != 0, p & Z != 0, p & C != 0);
                        let take = match op.sub {
                            0 => !nf, 1 => nf, 2 => !vf, 3 => vf, 4 => !cf, 5 => cf, 6 => !zf, 7 => zf,
                            8 => nf == vf, 9 => nf != vf, 10 => !(zf || (nf != vf)), 11 => zf || (nf != vf),
                            12 => !(nf || zf), 14 => true, _ => false,
                        };
                        if take {
                            st.pc = op.target;
                        }
                    }
                }
                continue;
            }
            let (op0, b1, imm) = (op.op0, op.b1, op.imm);
            let m = (op0 >> 2) & 3;
            let s = (b1 >> 5) as usize;
            let d = ((b1 >> 2) & 7) as usize;
            let w = b1 & 3;
            match op.kind {
                K_TRAP => {
                    break Stop::Trap(b1);
                }
                K_BRANCH => {
                    let test = ((op0 >> 2) & 3) | ((b1 >> 6) << 2);
                    let p = st.p;
                    let (nf, vf, zf, cf) = (p & N != 0, p & V != 0, p & Z != 0, p & C != 0);
                    let take = match test {
                        0 => !nf, 1 => nf, 2 => !vf, 3 => vf, 4 => !cf, 5 => cf, 6 => !zf, 7 => zf,
                        8 => nf == vf, 9 => nf != vf, 10 => !(zf || (nf != vf)), 11 => zf || (nf != vf),
                        12 => !(nf || zf), 14 => true, _ => false,
                    };
                    if take {
                        st.pc = op.target;
                    }
                    continue;
                }
                K_X64 => {
                    st.x64 = true;
                    st.r0_next |= st.r0_live;
                    continue;
                }
                _ => {}
            }
            if !st.x64 && w == 3 {
                // plain 32-bit forms: the bulk of translated code
                match op.kind {
                    K_ALU => {
                        let opc = op0 >> 4;
                        let src = src32(&mut st, m, s, imm);
                        let dst = st.reg(d) as u32;
                        let carry = (st.p & C) as u32;
                        let r = match opc {
                            0 => { let r = dst | src; zn32(&mut st, r); r }
                            1 => { let r = dst & src; zn32(&mut st, r); r }
                            2 => { let r = dst ^ src; zn32(&mut st, r); r }
                            3 => add32(&mut st, dst, src, 0),
                            4 => add32(&mut st, dst, src, carry),
                            5 | 7 => add32(&mut st, src, !dst, 1),
                            _ => add32(&mut st, src, !dst, carry),
                        };
                        if opc != 7 { put32(&mut st, d, r) }
                        continue;
                    }
                    K_LD if m <= 1 => {
                        let a = (st.reg(s) as u32).wrapping_add(if m == 1 { imm as u32 } else { 0 });
                        let v = st.rd32(a);
                        zn32(&mut st, v);
                        if d == 7 { st.pc = v } else { put32(&mut st, d, v) }
                        continue;
                    }
                    K_ST if m <= 1 && !(s == 0 && d == 0) => {
                        let a = (st.reg(s) as u32).wrapping_add(if m == 1 { imm as u32 } else { 0 });
                        let v = st.reg(d) as u32;
                        st.wr32(a, v);
                        zn32(&mut st, v);
                        continue;
                    }
                    K_MOV => {
                        if op0 & 0x08 != 0 {
                            let v = if op0 & 0x04 != 0 { imm as i16 as i64 as u64 } else { st.reg(s) as u32 as i32 as i64 as u64 };
                            st.p = (st.p & !(Z | N)) | if v == 0 { Z } else { 0 } | if (v as i64) < 0 { N } else { 0 };
                            st.set(d, v);
                        } else {
                            let v = if op0 & 0x04 != 0 { (st.reg(0) as u32 & 0xFFFF_0000) | imm as u32 } else { st.reg(s) as u32 };
                            zn32(&mut st, v);
                            put32(&mut st, d, v);
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            let q = std::mem::take(&mut st.x64);
            let nb = bits(w, q);
            match op.kind {
                K_ALU => {
                    let opc = op0 >> 4;
                    let (src, _) = st.alu_src(m, s, w, q, imm);
                    let dst = lane_get(st.reg(d), w, q);
                    let mk = mask(nb);
                    let carry = (st.p & C) as u64;
                    let r = match opc {
                        0 => { let r = dst | src; st.zn(r, nb); r }
                        1 => { let r = dst & src; st.zn(r, nb); r }
                        2 => { let r = (dst ^ src) & mk; st.zn(r, nb); r }
                        3 => st.add_flags(dst, src, 0, nb),
                        4 => st.add_flags(dst, src, carry, nb),
                        5 | 7 => st.add_flags(src, !dst, 1, nb),
                        _ => st.add_flags(src, !dst, carry, nb),
                    };
                    if opc != 7 {
                        let nv = lane_set(st.reg(d), r, w, q);
                        st.set(d, nv);
                    }
                }
                K_LD => {
                    let bytes = nb / 8;
                    let a = st.ls_addr(m, s, bytes, imm);
                    let v = st.rd(a, bytes);
                    st.zn(v, nb);
                    let nv = lane_set(st.reg(d), v, w, q);
                    st.set(d, nv);
                }
                K_ST => {
                    let bytes = nb / 8;
                    let data = lane_get(st.reg(d), w, q);
                    let a = if s == 0 && d == 0 {
                        if m == 1 { imm as u32 } else { 0 }
                    } else {
                        st.ls_addr(m, s, bytes, imm)
                    };
                    st.wr(a, bytes, data);
                    st.zn(data, nb);
                }
                K_MOV => {
                    let sign_ext = op0 & 0x08 != 0;
                    let src = if op0 & 0x04 != 0 {
                        if sign_ext { imm as u64 } else { st.imm_ext(imm as u64, nb) }
                    } else {
                        lane_get(st.reg(s), w, q)
                    };
                    if sign_ext {
                        let sb = if op0 & 0x04 != 0 { 16 } else { nb };
                        let sh = 64 - sb;
                        let v = ((src << sh) as i64 >> sh) as u64;
                        st.zn(v, 64);
                        st.set(d, v);
                    } else {
                        st.zn(src, nb);
                        let nv = lane_set(st.reg(d), src, w, q);
                        st.set(d, nv);
                    }
                }
                K_MOVL => {
                    let sh = 16 * w as u64;
                    let v = (st.reg(s) & !(0xFFFFu64 << sh)) | ((imm as u64) << sh);
                    st.set(s, v);
                    st.zn(v, 64);
                }
                K_SHIFT => {
                    let withc = (b1 >> 4) & 1 != 0;
                    let amt = match (b1 >> 2) & 3 { 0 => 4, k => k as u32 };
                    let v = lane_get(st.reg(s), w, q);
                    let mk = mask(nb);
                    let cin = (st.p & C) as u64;
                    let (r, cout) = if op0 >> 4 == 12 {
                        let fill = if withc && cin == 1 { (1u64 << amt) - 1 } else { 0 };
                        (((v << amt) | fill) & mk, (v >> (nb - amt)) & 1)
                    } else {
                        let fill = if withc && cin == 1 { ((1u64 << amt) - 1) << (nb - amt) } else { 0 };
                        (((v & mk) >> amt) | fill, (v >> (amt - 1)) & 1)
                    };
                    if cout != 0 { st.p |= C } else { st.p &= !C }
                    st.zn(r, nb);
                    let nv = lane_set(st.reg(s), r, w, q);
                    st.set(s, nv);
                }
                K_SWAP => {
                    let v = lane_get(st.reg(s), w, q);
                    let res = match w {
                        0 => v,
                        1 | 2 if !(q && w == 2) => ((v & 0xFF) << 8) | ((v >> 8) & 0xFF),
                        2 => ((v & 0xFFFF) << 16) | ((v >> 16) & 0xFFFF),
                        _ => if q { (v << 32) | (v >> 32) } else { ((v & 0xFFFF) << 16) | ((v >> 16) & 0xFFFF) },
                    };
                    st.zn(res, nb);
                    let nv = lane_set(st.reg(s), res, w, q);
                    st.set(s, nv);
                }
                K_MULDIV => {
                    let (src, _) = st.alu_src(m, s, w, q, imm);
                    let a = lane_get(st.reg(1), w, q);
                    let mk = mask(nb);
                    if (b1 >> 2) & 7 == 6 {
                        let p = (a as u128) * (src as u128);
                        let lo = (p as u64) & mk;
                        let hi = ((p >> nb) as u64) & mk;
                        let nv = lane_set(st.reg(1), lo, w, q);
                        st.set(1, nv);
                        st.set(0, hi);
                        st.zn(lo, nb);
                    } else if src == 0 {
                        st.p |= V;
                    } else {
                        let nv = lane_set(st.reg(1), a / src, w, q);
                        st.set(1, nv);
                        st.set(0, a % src);
                        st.p &= !V;
                        st.zn(a / src, nb);
                    }
                }
                K_JSR => {
                    let wl = b1 & 1;
                    let (target, _) = st.alu_src(m, s, if wl == 1 { 3 } else { 1 }, false, imm);
                    let pcw: u32 = if wl == 1 { 4 } else { 2 };
                    let ret = st.pc.wrapping_sub(1) as u64;
                    let sp = st.reg(6);
                    st.wr(sp.wrapping_sub(pcw as u64 - 1) as u32, pcw, ret);
                    st.set(6, sp.wrapping_sub(pcw as u64));
                    st.pc = if wl == 1 { target as u32 } else { (target & 0xFFFF) as u32 };
                }
                K_RTS => {
                    let wl = b1 & 1;
                    let pcw: u32 = if wl == 1 { 4 } else { 2 };
                    let sp = st.reg(6).wrapping_add(pcw as u64);
                    st.set(6, sp);
                    let v = st.rd(sp.wrapping_sub(pcw as u64 - 1) as u32, pcw);
                    st.pc = (v.wrapping_add(1) & if wl == 1 { 0xFFFF_FFFF } else { 0xFFFF }) as u32;
                }
                _ => unreachable!(),
            }
        };
        let (r, r0, r0_live, r0_next, x64, p, pc) = (st.r, st.r0, st.r0_live, st.r0_next, st.x64, st.p, st.pc);
        write_back(cpu, &r, r0, r0_live || r0_next, x64, p, pc);
        cpu.r0_next = r0_next;
        if let Stop::Trap(id) = stop {
            // like the interpreter: the trap is pending, PC is past it
            cpu.trap = Some(id);
        }
        *done += n;
        stop
    }
}

fn write_back(cpu: &mut Cpu, r: &[u64; 8], r0: u64, _r0_valid: bool, x64: bool, p: u8, pc: u32) {
    for k in 1..7 {
        cpu.set_reg(k, r[k]);
    }
    cpu.r0_temp = r0;
    cpu.x64 = x64;
    cpu.p = p | 0x20;
    cpu.set_reg(7, pc as u64);
    cpu.r0_next = false;
}

#[inline(always)]
fn zn32(st: &mut St, v: u32) {
    st.p = (st.p & !(Z | N)) | if v == 0 { Z } else { 0 } | if v & 0x8000_0000 != 0 { N } else { 0 };
}
#[inline(always)]
fn src32(st: &mut St, m: u8, s: usize, imm: u16) -> u32 {
    match m {
        0 => { let a = st.reg(s) as u32; st.rd32(a) }
        1 => { let a = (st.reg(s) as u32).wrapping_add(imm as u32); st.rd32(a) }
        2 => st.reg(s) as u32,
        _ => (st.reg(0) as u32 & 0xFFFF_0000) | imm as u32,
    }
}
#[inline(always)]
fn put32(st: &mut St, d: usize, v: u32) {
    let nv = (st.reg(d) & !0xFFFF_FFFFu64) | v as u64;
    st.set(d, nv);
}
#[inline(always)]
fn add32(st: &mut St, a: u32, b: u32, cin: u32) -> u32 {
    let full = a as u64 + b as u64 + cin as u64;
    let r = full as u32;
    if full >> 32 != 0 { st.p |= C } else { st.p &= !C }
    if (a ^ r) & (b ^ r) & 0x8000_0000 != 0 { st.p |= V } else { st.p &= !V }
    zn32(st, r);
    r
}
