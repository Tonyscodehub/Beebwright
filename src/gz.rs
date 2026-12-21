//! 65GZ032 extended instruction set (Gideon Zweijtzer, programmer's reference v0.11, May 2003),
//! plus the Beebwright 65GZ064 64-bit extension.
//!
//! Every opcode byte of the form xxxx xx11 introduces a 2-byte extended instruction
//! (optionally followed by a 16-bit immediate/offset/displacement):
//!   byte0 = oooo mm 11, byte1 = SSS DDD ww
//!
//! Points the v0.11 spec leaves open, and how Beebwright settles them:
//! * [reg,offset16] offsets are zero-extended (so [R0,$FE40] reaches SHEILA).
//! * SUB/SUBC/CMP compute Src - Dst (as the spec states); C is the adder carry, i.e. set when
//!   there is no borrow (6502 convention), and SUBC subtracts the inverted carry, like SBC.
//! * TRAP vector table base = MMU register M1 (default &00010000): 32 entries of 2 (.W) or 4 (.L) bytes.
//! * MMU register M0 = page table base. With the MMU flag set, addresses >= &10000 are translated
//!   through 1KB pages: entry = phys_page | 1 (valid). The BBC's own 64K is never remapped.
//! * Interrupts taken while executing above 64K save the upper PC bits in a shadow stack restored by RTI.
//!
//! 65GZ064 (Beebwright extension, uses the spec's "Expansion" slots):
//! * X64 prefix (1011 00 11 / 000 111 00 = &B3 &1C): next instruction's .L means 64 bits and .H the
//!   upper 32 bits; registers R0-R7 are 64 bits wide.
//! * MOVL #imm16,Rn,lane (1110 11 11 / RRR 101 ll): write a 16-bit lane (0-3) of Rn.
//! * MUL src (1110 mm 11 / SSS 110 ww): R1 = R1 * src (low), R0 = high part. Unsigned.
//! * DIV src (1110 mm 11 / SSS 111 ww): R1 = R1 / src, R0 = remainder. Divide by zero sets V.

use crate::cpu::{Bus, Cpu, C, I, N, V, Z, B};

const FLAG_MMU: u16 = 1 << 15;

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
fn mask(nb: u32) -> u64 {
    if nb >= 64 { u64::MAX } else { (1u64 << nb) - 1 }
}
pub fn lane_get(v: u64, w: u8, q: bool) -> u64 {
    match w {
        0 => v & 0xFF,
        1 => v & 0xFFFF,
        2 => if q { (v >> 32) & 0xFFFF_FFFF } else { (v >> 16) & 0xFFFF },
        _ => if q { v } else { v & 0xFFFF_FFFF },
    }
}
pub fn lane_set(old: u64, val: u64, w: u8, q: bool) -> u64 {
    match w {
        0 => (old & !0xFF) | (val & 0xFF),
        1 => (old & !0xFFFF) | (val & 0xFFFF),
        2 => if q { (old & 0xFFFF_FFFF) | ((val & 0xFFFF_FFFF) << 32) } else { (old & !0xFFFF_0000) | ((val & 0xFFFF) << 16) },
        _ => if q { val } else { (old & !0xFFFF_FFFF) | (val & 0xFFFF_FFFF) },
    }
}

impl Cpu {
    pub fn reg_mask(&self) -> u64 {
        if self.gz >= 64 { u64::MAX } else { 0xFFFF_FFFF }
    }
    pub fn reg(&self, n: usize) -> u64 {
        match n & 7 {
            0 => if self.r0_live { self.r0_temp } else { 0 },
            1 => (self.hi[1] & !0xFF) | self.a as u64,
            2 => (self.hi[2] & !0xFF) | self.x as u64,
            3 => (self.hi[3] & !0xFF) | self.y as u64,
            6 => (self.hi[6] & !0xFF) | self.s as u64,
            7 => (self.hi[7] & !0xFFFF) | self.pc as u64,
            k => self.hi[k],
        }
    }
    pub fn set_reg(&mut self, n: usize, v: u64) {
        let v = v & self.reg_mask();
        match n & 7 {
            0 => {
                self.r0_temp = v;
                self.r0_next = true;
            }
            1 => { self.a = v as u8; self.hi[1] = v & !0xFF }
            2 => { self.x = v as u8; self.hi[2] = v & !0xFF }
            3 => { self.y = v as u8; self.hi[3] = v & !0xFF }
            6 => { self.s = v as u8; self.hi[6] = v & !0xFF }
            7 => { self.pc = v as u16; self.hi[7] = v & !0xFFFF }
            k => self.hi[k] = v,
        }
    }
    pub fn flags16(&self) -> u16 {
        ((self.flags_hi as u16) << 8) | self.p as u16
    }
    pub fn set_flags16(&mut self, f: u16) {
        self.p = (f as u8) | 0x20;
        self.flags_hi = (f >> 8) as u8;
    }
    pub fn full_pc(&self) -> u64 {
        (self.hi[7] & !0xFFFF) | self.pc as u64
    }
    fn zn(&mut self, v: u64, nb: u32) {
        let z = v & mask(nb) == 0;
        let n = (v >> (nb - 1)) & 1 != 0;
        self.p = (self.p & !(Z | N)) | if z { Z } else { 0 } | if n { N } else { 0 };
    }
    fn setf(&mut self, f: u8, on: bool) {
        if on { self.p |= f } else { self.p &= !f }
    }
}

fn phys<B_: Bus>(cpu: &Cpu, bus: &mut B_, a: u64) -> u32 {
    let a = a as u32;
    if a >= 0x10000 && cpu.flags16() & FLAG_MMU != 0 {
        let ea = cpu.mmu[0].wrapping_add((a >> 10).wrapping_mul(4));
        let e = (0..4).fold(0u32, |acc, i| acc | ((raw_read(bus, ea.wrapping_add(i)) as u32) << (8 * i)));
        if e & 1 != 0 {
            return (e & !0x3FF) | (a & 0x3FF);
        }
    }
    a
}
#[inline]
fn raw_read<B_: Bus>(bus: &mut B_, a: u32) -> u8 {
    if a < 0x10000 { bus.read(a as u16) } else { bus.read_ext(a) }
}
pub fn mem_read<B_: Bus>(cpu: &Cpu, bus: &mut B_, a: u64, n: u32) -> u64 {
    let a32 = a as u32;
    if a32 >= 0x10000 && cpu.flags16() & FLAG_MMU == 0 {
        if let Some(v) = bus.read_ext_n(a32, n) {
            return v;
        }
    }
    let mut v = 0u64;
    for i in 0..n as u64 {
        let p = phys(cpu, bus, a.wrapping_add(i));
        v |= (raw_read(bus, p) as u64) << (8 * i);
    }
    v
}
pub fn mem_write<B_: Bus>(cpu: &Cpu, bus: &mut B_, a: u64, n: u32, v: u64) {
    let a32 = a as u32;
    if a32 >= 0x10000 && cpu.flags16() & FLAG_MMU == 0 && bus.write_ext_n(a32, n, v) {
        return;
    }
    for i in 0..n as u64 {
        let p = phys(cpu, bus, a.wrapping_add(i));
        let b = (v >> (8 * i)) as u8;
        if p < 0x10000 { bus.write(p as u16, b) } else { bus.write_ext(p, b) }
    }
}

fn push<B_: Bus>(cpu: &mut Cpu, bus: &mut B_, n: u32, v: u64) {
    // 6502-compatible layout: value occupies SP-n+1..SP, then SP -= n
    let sp = cpu.reg(6);
    let base = sp.wrapping_sub(n as u64 - 1);
    mem_write(cpu, bus, base, n, v);
    cpu.set_reg(6, sp.wrapping_sub(n as u64));
}
fn pull<B_: Bus>(cpu: &mut Cpu, bus: &mut B_, n: u32) -> u64 {
    let sp = cpu.reg(6).wrapping_add(n as u64);
    cpu.set_reg(6, sp);
    mem_read(cpu, bus, sp.wrapping_sub(n as u64 - 1), n)
}

/// Load/store style effective address: [R], [R,off16], [R++], [--R] (SP reversed order)
fn ls_addr<B_: Bus>(cpu: &mut Cpu, bus: &mut B_, m: u8, r: usize, n: u32) -> u64 {
    let base = cpu.reg(r);
    match m {
        0 => base,
        1 => base.wrapping_add(cpu.fetch_pub(bus) as u64 | ((cpu.fetch_pub(bus) as u64) << 8)),
        2 => {
            if r == 6 {
                let nb = base.wrapping_add(n as u64);
                cpu.set_reg(r, nb);
                nb
            } else {
                cpu.set_reg(r, base.wrapping_add(n as u64));
                base
            }
        }
        _ => {
            if r == 6 {
                cpu.set_reg(r, base.wrapping_sub(n as u64));
                base
            } else {
                let nb = base.wrapping_sub(n as u64);
                cpu.set_reg(r, nb);
                nb
            }
        }
    }
}

fn imm_ext(cpu: &Cpu, imm: u64, w: u8, q: bool) -> u64 {
    let nb = bits(w, q);
    if nb > 16 { (cpu.reg(0) & !0xFFFF & mask(nb)) | imm } else { imm }
}

/// ALU-style source operand: [R], [R,off16], R (lane), #imm16. Returns (value, memory address if any)
fn alu_src<B_: Bus>(cpu: &mut Cpu, bus: &mut B_, m: u8, s: usize, w: u8, q: bool) -> (u64, Option<u64>) {
    let n = bits(w, q) / 8;
    match m {
        0 => {
            let a = cpu.reg(s);
            (mem_read(cpu, bus, a, n), Some(a))
        }
        1 => {
            let off = cpu.fetch_pub(bus) as u64 | ((cpu.fetch_pub(bus) as u64) << 8);
            let a = cpu.reg(s).wrapping_add(off) & 0xFFFF_FFFF;
            (mem_read(cpu, bus, a, n), Some(a))
        }
        2 => (lane_get(cpu.reg(s), w, q), None),
        _ => {
            let imm = cpu.fetch_pub(bus) as u64 | ((cpu.fetch_pub(bus) as u64) << 8);
            (imm_ext(cpu, imm, w, q), None)
        }
    }
}

fn add_flags(cpu: &mut Cpu, a: u64, b: u64, cin: u64, nb: u32) -> u64 {
    let mk = mask(nb);
    let (a, b) = (a & mk, b & mk);
    let full = (a as u128) + (b as u128) + cin as u128;
    let r = (full as u64) & mk;
    cpu.setf(C, (full >> nb) & 1 != 0);
    let sign = 1u64 << (nb - 1);
    cpu.setf(V, ((a ^ r) & (b ^ r) & sign) != 0);
    cpu.zn(r, nb);
    r
}

/// Execute an extended instruction whose first byte (op0, low bits 11) has been fetched.
pub fn exec<B_: Bus>(cpu: &mut Cpu, bus: &mut B_, op0: u8) -> u32 {
    let instr = cpu.full_pc().wrapping_sub(1);
    let b1 = cpu.fetch_pub(bus);
    let q = std::mem::take(&mut cpu.x64) && cpu.gz >= 64;
    let opc = op0 >> 4;
    let m = (op0 >> 2) & 3;
    let s = (b1 >> 5) as usize;
    let d = ((b1 >> 2) & 7) as usize;
    let w = b1 & 3;
    let nb = bits(w, q);
    let mut cyc = 2;
    match opc {
        0..=7 => {
            let (src, _) = alu_src(cpu, bus, m, s, w, q);
            if m == 1 || m == 3 { cyc = 3 }
            let dst = lane_get(cpu.reg(d), w, q);
            let mk = mask(nb);
            let carry = (cpu.p & C) as u64;
            let r = match opc {
                0 => { let r = dst | src; cpu.zn(r, nb); r }
                1 => { let r = dst & src; cpu.zn(r, nb); r }
                2 => { let r = (dst ^ src) & mk; cpu.zn(r, nb); r }
                3 => add_flags(cpu, dst, src, 0, nb),
                4 => add_flags(cpu, dst, src, carry, nb),
                5 | 7 => add_flags(cpu, src, !dst, 1, nb),
                _ => add_flags(cpu, src, !dst, carry, nb),
            };
            if opc != 7 {
                let nv = lane_set(cpu.reg(d), r, w, q);
                cpu.set_reg(d, nv);
            }
        }
        8 => {
            let n = nb / 8;
            let a = ls_addr(cpu, bus, m, s, n);
            let v = mem_read(cpu, bus, a, n);
            cpu.zn(v, nb);
            let nv = lane_set(cpu.reg(d), v, w, q);
            cpu.set_reg(d, nv);
            if m == 1 { cyc = 3 }
        }
        9 => {
            // byte1 = DDD (address register) SSS (data register) ww
            let (ar, dr) = (s, d);
            let n = nb / 8;
            let data = lane_get(cpu.reg(dr), w, q);
            let a = if ar == 0 && dr == 0 {
                // data has priority: address base is zero
                if m == 1 { cpu.fetch_pub(bus) as u64 | ((cpu.fetch_pub(bus) as u64) << 8) } else { 0 }
            } else {
                ls_addr(cpu, bus, m, ar, n)
            };
            mem_write(cpu, bus, a, n, data);
            cpu.zn(data, nb);
            if m == 1 { cyc = 3 }
        }
        10 => {
            let sign_ext = op0 & 0x08 != 0;
            let src = if op0 & 0x04 != 0 {
                cyc = 3;
                let imm = cpu.fetch_pub(bus) as u64 | ((cpu.fetch_pub(bus) as u64) << 8);
                if sign_ext { imm } else { imm_ext(cpu, imm, w, q) }
            } else {
                lane_get(cpu.reg(s), w, q)
            };
            if sign_ext {
                // source width is w (immediate counts as 16 bits); destination always full width
                let sb = if op0 & 0x04 != 0 { 16 } else { nb };
                let sh = 64 - sb;
                let v = (((src << sh) as i64) >> sh) as u64 & cpu.reg_mask();
                cpu.zn(v, if cpu.gz >= 64 { 64 } else { 32 });
                cpu.set_reg(d, v);
            } else {
                cpu.zn(src, nb);
                let nv = lane_set(cpu.reg(d), src, w, q);
                cpu.set_reg(d, nv);
            }
        }
        11 => {
            let sub = (b1 >> 2) & 7;
            let dbit = (b1 >> 1) & 1;
            let wl = b1 & 1;
            let pcw: u32 = if wl == 1 { 4 } else { 2 };
            match sub {
                0 => {
                    // JSR.W / JSR.L
                    let (target, _) = alu_src(cpu, bus, m, s, if wl == 1 { 3 } else { 1 }, false);
                    let ret = cpu.full_pc().wrapping_sub(1);
                    push(cpu, bus, pcw, ret);
                    let t = if wl == 1 { target & 0xFFFF_FFFF } else { target & 0xFFFF };
                    cpu.set_reg(7, t);
                    cyc = 4;
                }
                1 => {
                    let v = pull(cpu, bus, pcw);
                    cpu.set_reg(7, v.wrapping_add(1) & if wl == 1 { 0xFFFF_FFFF } else { 0xFFFF });
                    cyc = 4;
                }
                2 => {
                    let n = ((op0 >> 2) & 3) as u32 | (((b1 >> 5) as u32) << 2);
                    let next = cpu.full_pc();
                    push(cpu, bus, pcw, next);
                    let f = cpu.flags16();
                    push(cpu, bus, 2, f as u64);
                    cpu.p |= I;
                    if dbit == 1 { cpu.p |= B } else { cpu.p &= !B }
                    let base = cpu.mmu[1] as u64;
                    let vec = mem_read(cpu, bus, base + (n * pcw) as u64, pcw);
                    cpu.set_reg(7, vec);
                    cyc = 7;
                }
                3 => {
                    let f = pull(cpu, bus, 2) as u16;
                    cpu.set_flags16(f);
                    let pc = pull(cpu, bus, pcw);
                    cpu.set_reg(7, pc);
                    cyc = 6;
                }
                4 => {
                    // LCNTR (d=0) / SCNTR (d=1)
                    let a = ls_addr(cpu, bus, m, s, pcw);
                    if dbit == 0 {
                        let v = mem_read(cpu, bus, a, pcw);
                        cpu.set_flags16(v as u16);
                    } else {
                        let f = cpu.flags16() as u64;
                        mem_write(cpu, bus, a, pcw, f);
                    }
                    if m == 1 { cyc = 3 }
                }
                5 => {
                    let k = ((op0 >> 2) & 1) | ((b1 >> 5) << 1);
                    let set = op0 & 0x08 != 0;
                    let mut f = cpu.flags16();
                    if set { f |= 1 << k } else { f &= !(1 << k) }
                    cpu.set_flags16(f);
                }
                6 => {
                    // LMMU (d=0) / SMMU (d=1), register Mn = bit 0
                    let a = ls_addr(cpu, bus, m, s, 4);
                    let r = (b1 & 1) as usize;
                    if dbit == 0 {
                        cpu.mmu[r] = mem_read(cpu, bus, a, 4) as u32;
                        let v = cpu.mmu[r] as u64;
                        cpu.zn(v, 32);
                    } else {
                        let v = cpu.mmu[r] as u64;
                        mem_write(cpu, bus, a, 4, v);
                        cpu.zn(v, 32);
                    }
                    if m == 1 { cyc = 3 }
                }
                _ => {
                    // Expansion: 65GZ064 X64 prefix
                    if cpu.gz >= 64 {
                        cpu.x64 = true;
                        cpu.r0_next |= cpu.r0_live; // keep the R0 chain alive through the prefix
                        return 1;
                    }
                }
            }
        }
        12 | 13 => {
            let withc = (b1 >> 4) & 1 != 0;
            let amt = match (b1 >> 2) & 3 { 0 => 4, k => k as u32 };
            let (v, addr) = if m == 3 { (lane_get(cpu.reg(s), w, q), None) } else { alu_src(cpu, bus, m, s, w, q) };
            let mk = mask(nb);
            let cin = (cpu.p & C) as u64;
            let (r, cout) = if opc == 12 {
                let fill = if withc && cin == 1 { (1u64 << amt) - 1 } else { 0 };
                let cout = (v >> (nb - amt)) & 1;
                (((v << amt) | fill) & mk, cout)
            } else {
                let fill = if withc && cin == 1 { ((1u64 << amt) - 1) << (nb - amt) } else { 0 };
                let cout = (v >> (amt - 1)) & 1;
                (((v & mk) >> amt) | fill, cout)
            };
            cpu.setf(C, cout != 0);
            cpu.zn(r, nb);
            match addr {
                Some(a) => {
                    mem_write(cpu, bus, a, nb / 8, r);
                    cpu.set_reg(0, r);
                }
                None => {
                    let nv = lane_set(cpu.reg(s), r, w, q);
                    cpu.set_reg(s, nv);
                }
            }
            if m == 1 { cyc = 3 }
        }
        14 => {
            let sub = (b1 >> 2) & 7;
            let r = s;
            match sub {
                0..=3 => {
                    let (v, addr) = if m == 3 { (lane_get(cpu.reg(r), w, q), None) } else { alu_src(cpu, bus, m, r, w, q) };
                    let mk = mask(nb);
                    let res = match sub {
                        0 => v.wrapping_add(1) & mk,
                        1 => v.wrapping_sub(1) & mk,
                        2 => match w {
                            0 => v,
                            1 | 2 if !(q && w == 2) => ((v & 0xFF) << 8) | ((v >> 8) & 0xFF),
                            2 => ((v & 0xFFFF) << 16) | ((v >> 16) & 0xFFFF),
                            _ => if q { (v << 32) | (v >> 32) } else { ((v & 0xFFFF) << 16) | ((v >> 16) & 0xFFFF) },
                        },
                        _ => match w {
                            0 => (v as u8).reverse_bits() as u64,
                            1 => (v as u16).reverse_bits() as u64,
                            2 => if q { (v as u32).reverse_bits() as u64 } else { (v as u16).reverse_bits() as u64 },
                            _ => if q { v.reverse_bits() } else { (v as u32).reverse_bits() as u64 },
                        },
                    };
                    cpu.zn(res, nb);
                    if addr.is_some() {
                        cpu.set_reg(0, res);
                    } else {
                        let nv = lane_set(cpu.reg(r), res, w, q);
                        cpu.set_reg(r, nv);
                    }
                }
                4 => {
                    let (v, _) = if m == 3 { (lane_get(cpu.reg(r), w, q), None) } else { alu_src(cpu, bus, m, r, w, q) };
                    let a = lane_get(cpu.reg(1), w, q);
                    cpu.setf(Z, v & a == 0);
                    cpu.setf(N, v & 0x80 != 0);
                    cpu.setf(V, v & 0x40 != 0);
                }
                5 if cpu.gz >= 64 => {
                    // MOVL #imm16,Rn,lane
                    let imm = cpu.fetch_pub(bus) as u64 | ((cpu.fetch_pub(bus) as u64) << 8);
                    let sh = 16 * w as u64;
                    let v = (cpu.reg(r) & !(0xFFFFu64 << sh)) | (imm << sh);
                    cpu.set_reg(r, v);
                    cpu.zn(v, 64);
                    cyc = 3;
                }
                6 | 7 if cpu.gz >= 64 => {
                    let (src, _) = alu_src(cpu, bus, m, r, w, q);
                    let a = lane_get(cpu.reg(1), w, q);
                    let mk = mask(nb);
                    if sub == 6 {
                        let p = (a as u128) * (src as u128);
                        let lo = (p as u64) & mk;
                        let hi = ((p >> nb) as u64) & mk;
                        let nv = lane_set(cpu.reg(1), lo, w, q);
                        cpu.set_reg(1, nv);
                        cpu.set_reg(0, hi);
                        cpu.zn(lo, nb);
                        cyc = 6;
                    } else if src == 0 {
                        cpu.setf(V, true);
                    } else {
                        let nv = lane_set(cpu.reg(1), a / src, w, q);
                        cpu.set_reg(1, nv);
                        cpu.set_reg(0, a % src);
                        cpu.setf(V, false);
                        cpu.zn(a / src, nb);
                        cyc = 12;
                    }
                }
                _ => {
                    // undefined expansion: skip any immediate the mode implies
                    if m == 1 || m == 3 {
                        cpu.fetch_pub(bus);
                        cpu.fetch_pub(bus);
                    }
                }
            }
        }
        _ => {
            // Branch: test = bits 3-2 of op0 (low) and 7-6 of b1 (high)
            let test = ((op0 >> 2) & 3) | ((b1 >> 6) << 2);
            let ext = b1 & 0x10 != 0;
            let lo = cpu.fetch_pub(bus) as u64 | ((cpu.fetch_pub(bus) as u64) << 8);
            let disp: i64 = if ext {
                let v = ((b1 as u64 & 15) << 16) | lo;
                ((v << 44) as i64) >> 44
            } else {
                lo as u16 as i16 as i64
            };
            let p = cpu.p;
            let (n, v, z, c) = (p & N != 0, p & V != 0, p & Z != 0, p & C != 0);
            let take = match test {
                0 => !n, 1 => n, 2 => !v, 3 => v, 4 => !c, 5 => c, 6 => !z, 7 => z,
                8 => n == v, 9 => n != v, 10 => !(z || (n != v)), 11 => z || (n != v),
                12 => !(n || z), 14 => true, _ => false,
            };
            if take {
                let t = (instr.wrapping_add(2) as i64).wrapping_add(disp) as u64 & 0xFFFF_FFFF;
                cpu.set_reg(7, t);
                cyc = 4;
            } else {
                cyc = 3;
            }
        }
    }
    cyc
}
