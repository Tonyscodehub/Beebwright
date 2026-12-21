//! NMOS 6502 core with decimal mode and the commonly used undocumented opcodes.
//! Opcode &02 inside the extension ROM is a host trap (see ext.rs).

pub trait Bus {
    fn read(&mut self, addr: u16) -> u8;
    fn write(&mut self, addr: u16, val: u8);
    /// true if a trap opcode at this PC should be treated as a host trap
    fn trap_allowed(&self, pc: u16) -> bool;
    /// 32-bit accesses above the BBC's 64K (65GZ0xx extended memory)
    fn read_ext(&mut self, _addr: u32) -> u8 { 0xFF }
    fn write_ext(&mut self, _addr: u32, _val: u8) {}
    /// Fast multi-byte access to extended RAM (little-endian, n <= 8); None = use byte access
    fn read_ext_n(&mut self, _addr: u32, _n: u32) -> Option<u64> { None }
    fn write_ext_n(&mut self, _addr: u32, _n: u32, _v: u64) -> bool { false }
    /// true if host traps may run from code in extended memory (a hosted 65GZ program is running)
    fn ext_trap_allowed(&self) -> bool { false }
}

pub const C: u8 = 0x01;
pub const Z: u8 = 0x02;
pub const I: u8 = 0x04;
pub const D: u8 = 0x08;
pub const B: u8 = 0x10;
pub const U: u8 = 0x20;
pub const V: u8 = 0x40;
pub const N: u8 = 0x80;

#[derive(Clone)]
pub struct Cpu {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    pub p: u8,
    pub pc: u16,
    pub trap: Option<u8>,
    pub nmi_pending: bool,
    /// 0 = NMOS 6502, 32 = 65GZ032, 64 = 65GZ064
    pub gz: u8,
    /// bits above the 6502-visible part of each register R0-R7 (R4/R5 entirely)
    pub hi: [u64; 8],
    pub r0_temp: u64,
    pub r0_live: bool,
    pub r0_next: bool,
    pub x64: bool,
    pub flags_hi: u8,
    pub mmu: [u32; 2],
    irq_hi: Vec<(u8, u64)>,
}

impl Default for Cpu {
    fn default() -> Self {
        let mut hi = [0u64; 8];
        hi[6] = 0x100;
        Cpu {
            a: 0, x: 0, y: 0, s: 0xFD, p: U | I, pc: 0, trap: None, nmi_pending: false,
            gz: 0, hi, r0_temp: 0, r0_live: false, r0_next: false, x64: false, flags_hi: 0,
            mmu: [0, 0x0001_0000], irq_hi: Vec::new(),
        }
    }
}

// base cycle counts
const CYC: [u8; 256] = [
    7, 6, 2, 8, 3, 3, 5, 5, 3, 2, 2, 2, 4, 4, 6, 6, //0
    2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, //1
    6, 6, 2, 8, 3, 3, 5, 5, 4, 2, 2, 2, 4, 4, 6, 6, //2
    2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, //3
    6, 6, 2, 8, 3, 3, 5, 5, 3, 2, 2, 2, 3, 4, 6, 6, //4
    2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, //5
    6, 6, 2, 8, 3, 3, 5, 5, 4, 2, 2, 2, 5, 4, 6, 6, //6
    2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, //7
    2, 6, 2, 6, 3, 3, 3, 3, 2, 2, 2, 2, 4, 4, 4, 4, //8
    2, 6, 2, 6, 4, 4, 4, 4, 2, 5, 2, 5, 5, 5, 5, 5, //9
    2, 6, 2, 6, 3, 3, 3, 3, 2, 2, 2, 2, 4, 4, 4, 4, //A
    2, 5, 2, 5, 4, 4, 4, 4, 2, 4, 2, 4, 4, 4, 4, 4, //B
    2, 6, 2, 8, 3, 3, 5, 5, 2, 2, 2, 2, 4, 4, 6, 6, //C
    2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, //D
    2, 6, 2, 8, 3, 3, 5, 5, 2, 2, 2, 2, 4, 4, 6, 6, //E
    2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, //F
];

impl Cpu {
    #[inline]
    fn setzn(&mut self, v: u8) {
        self.p = (self.p & !(Z | N)) | (if v == 0 { Z } else { 0 }) | (v & N);
    }
    #[inline]
    fn flag(&mut self, f: u8, on: bool) {
        if on { self.p |= f } else { self.p &= !f }
    }
    #[inline]
    fn fetch<B_: Bus>(&mut self, bus: &mut B_) -> u8 {
        let v = if self.hi[7] > 0xFFFF {
            bus.read_ext(((self.hi[7] & !0xFFFF) | self.pc as u64) as u32)
        } else {
            bus.read(self.pc)
        };
        self.pc = self.pc.wrapping_add(1);
        // code running above 64K carries into the upper PC bits at a 64K boundary
        if self.pc == 0 && self.hi[7] > 0xFFFF {
            self.hi[7] = self.hi[7].wrapping_add(0x10000);
        }
        v
    }
    pub fn fetch_pub<B_: Bus>(&mut self, bus: &mut B_) -> u8 {
        self.fetch(bus)
    }
    #[inline]
    fn fetch16<B_: Bus>(&mut self, bus: &mut B_) -> u16 {
        let lo = self.fetch(bus) as u16;
        let hi = self.fetch(bus) as u16;
        lo | (hi << 8)
    }
    #[inline]
    pub fn push<B_: Bus>(&mut self, bus: &mut B_, v: u8) {
        bus.write(0x100 | self.s as u16, v);
        self.s = self.s.wrapping_sub(1);
    }
    #[inline]
    pub fn pull<B_: Bus>(&mut self, bus: &mut B_) -> u8 {
        self.s = self.s.wrapping_add(1);
        bus.read(0x100 | self.s as u16)
    }
    fn read16zp<B_: Bus>(bus: &mut B_, a: u8) -> u16 {
        bus.read(a as u16) as u16 | ((bus.read(a.wrapping_add(1) as u16) as u16) << 8)
    }

    pub fn reset<B_: Bus>(&mut self, bus: &mut B_) {
        self.s = 0xFD;
        self.p = U | I;
        self.pc = bus.read(0xFFFC) as u16 | ((bus.read(0xFFFD) as u16) << 8);
        self.trap = None;
        self.hi[7] = 0;
        self.hi[6] = 0x100;
        self.r0_live = false;
        self.r0_next = false;
        self.x64 = false;
        self.flags_hi = 0;
        self.irq_hi.clear();
    }

    fn interrupt<B_: Bus>(&mut self, bus: &mut B_, vector: u16, brk: bool) {
        if self.hi[7] > 0xFFFF {
            // running above 64K: remember the bank for the matching RTI
            self.irq_hi.push((self.s.wrapping_sub(3), self.hi[7]));
            self.hi[7] = 0;
        }
        let pc = self.pc;
        self.push(bus, (pc >> 8) as u8);
        self.push(bus, pc as u8);
        let p = (self.p | U) & !B | if brk { B } else { 0 };
        self.push(bus, p);
        self.p |= I;
        self.pc = bus.read(vector) as u16 | ((bus.read(vector + 1) as u16) << 8);
    }

    fn adc(&mut self, v: u8) {
        let c = (self.p & C) as u16;
        if self.p & D != 0 {
            let a = self.a as u16;
            let mut lo = (a & 0x0F) + (v as u16 & 0x0F) + c;
            let mut hi = (a & 0xF0) + (v as u16 & 0xF0);
            if lo > 9 { lo += 6; }
            if lo > 0x0F { hi += 0x10; }
            let bin = (a + v as u16 + c) & 0xFF;
            self.flag(Z, bin == 0);
            self.flag(N, hi & 0x80 != 0);
            self.flag(V, ((a ^ hi) & 0x80 != 0) && ((a ^ v as u16) & 0x80 == 0));
            if hi > 0x90 { hi += 0x60; }
            self.flag(C, hi > 0xFF);
            self.a = ((lo & 0x0F) | (hi & 0xF0)) as u8;
        } else {
            let sum = self.a as u16 + v as u16 + c;
            let r = sum as u8;
            self.flag(C, sum > 0xFF);
            self.flag(V, (!(self.a ^ v) & (self.a ^ r) & 0x80) != 0);
            self.a = r;
            self.setzn(r);
        }
    }
    fn sbc(&mut self, v: u8) {
        if self.p & D != 0 {
            let c = 1 - (self.p & C) as i16;
            let a = self.a as i16;
            let bin = (self.a as u16).wrapping_sub(v as u16).wrapping_sub(c as u16);
            let mut lo = (a & 0x0F) - (v as i16 & 0x0F) - c;
            let mut hi = (a & 0xF0) - (v as i16 & 0xF0);
            if lo & 0x10 != 0 { lo -= 6; hi -= 0x10; }
            if hi & 0x100 != 0 { hi -= 0x60; }
            let r = bin as u8;
            self.flag(C, bin < 0x100);
            self.flag(V, ((self.a ^ v) & (self.a ^ r) & 0x80) != 0);
            self.setzn(r);
            self.a = ((lo & 0x0F) | (hi & 0xF0)) as u8;
        } else {
            self.adc(!v);
        }
    }
    fn cmp(&mut self, r: u8, v: u8) {
        let d = r.wrapping_sub(v);
        self.flag(C, r >= v);
        self.setzn(d);
    }
    fn asl(&mut self, v: u8) -> u8 { self.flag(C, v & 0x80 != 0); let r = v << 1; self.setzn(r); r }
    fn lsr(&mut self, v: u8) -> u8 { self.flag(C, v & 1 != 0); let r = v >> 1; self.setzn(r); r }
    fn rol(&mut self, v: u8) -> u8 { let c = self.p & C; self.flag(C, v & 0x80 != 0); let r = (v << 1) | c; self.setzn(r); r }
    fn ror(&mut self, v: u8) -> u8 { let c = (self.p & C) << 7; self.flag(C, v & 1 != 0); let r = (v >> 1) | c; self.setzn(r); r }

    /// Execute one instruction (or take an interrupt). Returns 2MHz cycles used.
    pub fn step<B_: Bus>(&mut self, bus: &mut B_, irq: bool) -> u32 {
        self.r0_live = self.r0_next;
        self.r0_next = false;
        if self.r0_live {
            // an instruction that wrote R0 makes the next one atomic
            let op = self.fetch(bus);
            return self.exec_op(bus, op);
        }
        if self.nmi_pending {
            self.nmi_pending = false;
            self.interrupt(bus, 0xFFFA, false);
            return 7;
        }
        if irq && self.p & I == 0 {
            self.interrupt(bus, 0xFFFE, false);
            return 7;
        }
        let op = self.fetch(bus);
        self.exec_op(bus, op)
    }

    fn exec_op<B_: Bus>(&mut self, bus: &mut B_, op: u8) -> u32 {
        if self.gz != 0 && op & 3 == 3 {
            return crate::gz::exec(self, bus, op);
        }
        let mut cyc = CYC[op as usize] as u32;
        let mut extra = 0u32;

        // ---------- addressing helpers as closures over self/bus ----------
        macro_rules! zp { () => {{ self.fetch(bus) as u16 }}; }
        macro_rules! zpx { () => {{ self.fetch(bus).wrapping_add(self.x) as u16 }}; }
        macro_rules! zpy { () => {{ self.fetch(bus).wrapping_add(self.y) as u16 }}; }
        macro_rules! abs { () => {{ self.fetch16(bus) }}; }
        macro_rules! absx { ($pen:expr) => {{ let b = self.fetch16(bus); let a = b.wrapping_add(self.x as u16); if $pen && (a & 0xFF00) != (b & 0xFF00) { extra = 1; } a }}; }
        macro_rules! absy { ($pen:expr) => {{ let b = self.fetch16(bus); let a = b.wrapping_add(self.y as u16); if $pen && (a & 0xFF00) != (b & 0xFF00) { extra = 1; } a }}; }
        macro_rules! indx { () => {{ let z = self.fetch(bus).wrapping_add(self.x); Cpu::read16zp(bus, z) }}; }
        macro_rules! indy { ($pen:expr) => {{ let z = self.fetch(bus); let b = Cpu::read16zp(bus, z); let a = b.wrapping_add(self.y as u16); if $pen && (a & 0xFF00) != (b & 0xFF00) { extra = 1; } a }}; }
        macro_rules! imm { () => {{ let a = self.pc; self.pc = self.pc.wrapping_add(1); a }}; }
        macro_rules! branch { ($cond:expr) => {{
            let off = self.fetch(bus) as i8;
            if $cond {
                let np = self.pc.wrapping_add(off as i16 as u16);
                cyc += 1 + if (np & 0xFF00) != (self.pc & 0xFF00) { 1 } else { 0 };
                self.pc = np;
            }
        }}; }
        macro_rules! rmw { ($addr:expr, $f:ident) => {{ let a = $addr; let v = bus.read(a); bus.write(a, v); let r = self.$f(v); bus.write(a, r); }}; }

        match op {
            // LDA
            0xA9 => { let a = imm!(); self.a = bus.read(a); self.setzn(self.a) }
            0xA5 => { let a = zp!(); self.a = bus.read(a); self.setzn(self.a) }
            0xB5 => { let a = zpx!(); self.a = bus.read(a); self.setzn(self.a) }
            0xAD => { let a = abs!(); self.a = bus.read(a); self.setzn(self.a) }
            0xBD => { let a = absx!(true); self.a = bus.read(a); self.setzn(self.a) }
            0xB9 => { let a = absy!(true); self.a = bus.read(a); self.setzn(self.a) }
            0xA1 => { let a = indx!(); self.a = bus.read(a); self.setzn(self.a) }
            0xB1 => { let a = indy!(true); self.a = bus.read(a); self.setzn(self.a) }
            // LDX
            0xA2 => { let a = imm!(); self.x = bus.read(a); self.setzn(self.x) }
            0xA6 => { let a = zp!(); self.x = bus.read(a); self.setzn(self.x) }
            0xB6 => { let a = zpy!(); self.x = bus.read(a); self.setzn(self.x) }
            0xAE => { let a = abs!(); self.x = bus.read(a); self.setzn(self.x) }
            0xBE => { let a = absy!(true); self.x = bus.read(a); self.setzn(self.x) }
            // LDY
            0xA0 => { let a = imm!(); self.y = bus.read(a); self.setzn(self.y) }
            0xA4 => { let a = zp!(); self.y = bus.read(a); self.setzn(self.y) }
            0xB4 => { let a = zpx!(); self.y = bus.read(a); self.setzn(self.y) }
            0xAC => { let a = abs!(); self.y = bus.read(a); self.setzn(self.y) }
            0xBC => { let a = absx!(true); self.y = bus.read(a); self.setzn(self.y) }
            // STA
            0x85 => { let a = zp!(); bus.write(a, self.a) }
            0x95 => { let a = zpx!(); bus.write(a, self.a) }
            0x8D => { let a = abs!(); bus.write(a, self.a) }
            0x9D => { let a = absx!(false); bus.write(a, self.a) }
            0x99 => { let a = absy!(false); bus.write(a, self.a) }
            0x81 => { let a = indx!(); bus.write(a, self.a) }
            0x91 => { let a = indy!(false); bus.write(a, self.a) }
            // STX / STY
            0x86 => { let a = zp!(); bus.write(a, self.x) }
            0x96 => { let a = zpy!(); bus.write(a, self.x) }
            0x8E => { let a = abs!(); bus.write(a, self.x) }
            0x84 => { let a = zp!(); bus.write(a, self.y) }
            0x94 => { let a = zpx!(); bus.write(a, self.y) }
            0x8C => { let a = abs!(); bus.write(a, self.y) }
            // transfers
            0xAA => { self.x = self.a; self.setzn(self.x) }
            0xA8 => { self.y = self.a; self.setzn(self.y) }
            0x8A => { self.a = self.x; self.setzn(self.a) }
            0x98 => { self.a = self.y; self.setzn(self.a) }
            0xBA => { self.x = self.s; self.setzn(self.x) }
            0x9A => { self.s = self.x }
            // stack
            0x48 => { let a = self.a; self.push(bus, a) }
            0x08 => { let p = self.p | B | U; self.push(bus, p) }
            0x68 => { self.a = self.pull(bus); self.setzn(self.a) }
            0x28 => { self.p = (self.pull(bus) & !B) | U }
            // logic
            0x29 | 0x25 | 0x35 | 0x2D | 0x3D | 0x39 | 0x21 | 0x31 |
            0x09 | 0x05 | 0x15 | 0x0D | 0x1D | 0x19 | 0x01 | 0x11 |
            0x49 | 0x45 | 0x55 | 0x4D | 0x5D | 0x59 | 0x41 | 0x51 |
            0x69 | 0x65 | 0x75 | 0x6D | 0x7D | 0x79 | 0x61 | 0x71 |
            0xE9 | 0xE5 | 0xF5 | 0xED | 0xFD | 0xF9 | 0xE1 | 0xF1 | 0xEB |
            0xC9 | 0xC5 | 0xD5 | 0xCD | 0xDD | 0xD9 | 0xC1 | 0xD1 => {
                let a = match op & 0x1F {
                    0x09 => imm!(),
                    0x0B => imm!(),
                    0x05 => zp!(),
                    0x15 => zpx!(),
                    0x0D => abs!(),
                    0x1D => absx!(true),
                    0x19 => absy!(true),
                    0x01 => indx!(),
                    0x11 => indy!(true),
                    _ => unreachable!(),
                };
                let v = bus.read(a);
                match op >> 5 {
                    1 => { self.a &= v; self.setzn(self.a) }
                    0 => { self.a |= v; self.setzn(self.a) }
                    2 => { self.a ^= v; self.setzn(self.a) }
                    3 => self.adc(v),
                    7 => self.sbc(v),
                    6 => { let r = self.a; self.cmp(r, v) }
                    _ => unreachable!(),
                }
            }
            // CPX / CPY
            0xE0 => { let a = imm!(); let v = bus.read(a); let r = self.x; self.cmp(r, v) }
            0xE4 => { let a = zp!(); let v = bus.read(a); let r = self.x; self.cmp(r, v) }
            0xEC => { let a = abs!(); let v = bus.read(a); let r = self.x; self.cmp(r, v) }
            0xC0 => { let a = imm!(); let v = bus.read(a); let r = self.y; self.cmp(r, v) }
            0xC4 => { let a = zp!(); let v = bus.read(a); let r = self.y; self.cmp(r, v) }
            0xCC => { let a = abs!(); let v = bus.read(a); let r = self.y; self.cmp(r, v) }
            // BIT
            0x24 | 0x2C => {
                let a = if op == 0x24 { zp!() } else { abs!() };
                let v = bus.read(a);
                self.flag(Z, self.a & v == 0);
                self.p = (self.p & !(N | V)) | (v & (N | V));
            }
            // INC/DEC memory
            0xE6 => { let a = zp!(); let v = bus.read(a).wrapping_add(1); bus.write(a, v); self.setzn(v) }
            0xF6 => { let a = zpx!(); let v = bus.read(a).wrapping_add(1); bus.write(a, v); self.setzn(v) }
            0xEE => { let a = abs!(); let o = bus.read(a); bus.write(a, o); let v = o.wrapping_add(1); bus.write(a, v); self.setzn(v) }
            0xFE => { let a = absx!(false); let o = bus.read(a); bus.write(a, o); let v = o.wrapping_add(1); bus.write(a, v); self.setzn(v) }
            0xC6 => { let a = zp!(); let v = bus.read(a).wrapping_sub(1); bus.write(a, v); self.setzn(v) }
            0xD6 => { let a = zpx!(); let v = bus.read(a).wrapping_sub(1); bus.write(a, v); self.setzn(v) }
            0xCE => { let a = abs!(); let o = bus.read(a); bus.write(a, o); let v = o.wrapping_sub(1); bus.write(a, v); self.setzn(v) }
            0xDE => { let a = absx!(false); let o = bus.read(a); bus.write(a, o); let v = o.wrapping_sub(1); bus.write(a, v); self.setzn(v) }
            0xE8 => { self.x = self.x.wrapping_add(1); self.setzn(self.x) }
            0xC8 => { self.y = self.y.wrapping_add(1); self.setzn(self.y) }
            0xCA => { self.x = self.x.wrapping_sub(1); self.setzn(self.x) }
            0x88 => { self.y = self.y.wrapping_sub(1); self.setzn(self.y) }
            // shifts
            0x0A => { let v = self.a; self.a = self.asl(v) }
            0x4A => { let v = self.a; self.a = self.lsr(v) }
            0x2A => { let v = self.a; self.a = self.rol(v) }
            0x6A => { let v = self.a; self.a = self.ror(v) }
            0x06 => rmw!(zp!(), asl), 0x16 => rmw!(zpx!(), asl), 0x0E => rmw!(abs!(), asl), 0x1E => rmw!(absx!(false), asl),
            0x46 => rmw!(zp!(), lsr), 0x56 => rmw!(zpx!(), lsr), 0x4E => rmw!(abs!(), lsr), 0x5E => rmw!(absx!(false), lsr),
            0x26 => rmw!(zp!(), rol), 0x36 => rmw!(zpx!(), rol), 0x2E => rmw!(abs!(), rol), 0x3E => rmw!(absx!(false), rol),
            0x66 => rmw!(zp!(), ror), 0x76 => rmw!(zpx!(), ror), 0x6E => rmw!(abs!(), ror), 0x7E => rmw!(absx!(false), ror),
            // jumps
            0x4C => { self.pc = self.fetch16(bus) }
            0x6C => {
                let a = self.fetch16(bus);
                let lo = bus.read(a) as u16;
                let hi = bus.read((a & 0xFF00) | (a.wrapping_add(1) & 0x00FF)) as u16;
                self.pc = lo | (hi << 8);
            }
            0x20 => {
                let a = self.fetch16(bus);
                let r = self.pc.wrapping_sub(1);
                self.push(bus, (r >> 8) as u8);
                self.push(bus, r as u8);
                self.pc = a;
            }
            0x60 => { let lo = self.pull(bus) as u16; let hi = self.pull(bus) as u16; self.pc = (lo | (hi << 8)).wrapping_add(1) }
            0x40 => {
                let s0 = self.s;
                self.p = (self.pull(bus) & !B) | U;
                let lo = self.pull(bus) as u16; let hi = self.pull(bus) as u16; self.pc = lo | (hi << 8);
                if let Some(&(s, h)) = self.irq_hi.last() {
                    if s == s0 {
                        self.irq_hi.pop();
                        self.hi[7] = h;
                    }
                }
            }
            0x00 => { self.pc = self.pc.wrapping_add(1); self.interrupt(bus, 0xFFFE, true) }
            // branches
            0x10 => branch!(self.p & N == 0), 0x30 => branch!(self.p & N != 0),
            0x50 => branch!(self.p & V == 0), 0x70 => branch!(self.p & V != 0),
            0x90 => branch!(self.p & C == 0), 0xB0 => branch!(self.p & C != 0),
            0xD0 => branch!(self.p & Z == 0), 0xF0 => branch!(self.p & Z != 0),
            // flags
            0x18 => self.p &= !C, 0x38 => self.p |= C,
            0x58 => self.p &= !I, 0x78 => self.p |= I,
            0xD8 => self.p &= !D, 0xF8 => self.p |= D,
            0xB8 => self.p &= !V,
            0xEA => {}

            // ---- host trap ----
            0x02 => {
                if bus.trap_allowed(self.pc.wrapping_sub(1)) || (self.hi[7] > 0xFFFF && bus.ext_trap_allowed()) {
                    let id = self.fetch(bus);
                    self.trap = Some(id);
                }
                // otherwise behave as a 1-byte NOP instead of locking up
            }

            // ---- undocumented ----
            0xA7 => { let a = zp!(); let v = bus.read(a); self.a = v; self.x = v; self.setzn(v) }
            0xB7 => { let a = zpy!(); let v = bus.read(a); self.a = v; self.x = v; self.setzn(v) }
            0xAF => { let a = abs!(); let v = bus.read(a); self.a = v; self.x = v; self.setzn(v) }
            0xBF => { let a = absy!(true); let v = bus.read(a); self.a = v; self.x = v; self.setzn(v) }
            0xA3 => { let a = indx!(); let v = bus.read(a); self.a = v; self.x = v; self.setzn(v) }
            0xB3 => { let a = indy!(true); let v = bus.read(a); self.a = v; self.x = v; self.setzn(v) }
            0x87 => { let a = zp!(); bus.write(a, self.a & self.x) }
            0x97 => { let a = zpy!(); bus.write(a, self.a & self.x) }
            0x8F => { let a = abs!(); bus.write(a, self.a & self.x) }
            0x83 => { let a = indx!(); bus.write(a, self.a & self.x) }
            0x0B | 0x2B => { let a = imm!(); self.a &= bus.read(a); self.setzn(self.a); self.flag(C, self.a & 0x80 != 0) }
            0x4B => { let a = imm!(); self.a &= bus.read(a); let v = self.a; self.a = self.lsr(v) }
            0x6B => {
                let a = imm!(); self.a &= bus.read(a);
                let c = self.p & C; self.a = (self.a >> 1) | (c << 7); self.setzn(self.a);
                self.flag(C, self.a & 0x40 != 0); self.flag(V, ((self.a >> 6) ^ (self.a >> 5)) & 1 != 0);
            }
            0xCB => { let a = imm!(); let v = bus.read(a); let t = self.a & self.x; self.flag(C, t >= v); self.x = t.wrapping_sub(v); self.setzn(self.x) }
            // RMW combos: SLO RLA SRE RRA DCP ISB
            0x03 | 0x07 | 0x0F | 0x13 | 0x17 | 0x1B | 0x1F |
            0x23 | 0x27 | 0x2F | 0x33 | 0x37 | 0x3B | 0x3F |
            0x43 | 0x47 | 0x4F | 0x53 | 0x57 | 0x5B | 0x5F |
            0x63 | 0x67 | 0x6F | 0x73 | 0x77 | 0x7B | 0x7F |
            0xC3 | 0xC7 | 0xCF | 0xD3 | 0xD7 | 0xDB | 0xDF |
            0xE3 | 0xE7 | 0xEF | 0xF3 | 0xF7 | 0xFB | 0xFF => {
                let a = match op & 0x1F {
                    0x03 => indx!(), 0x07 => zp!(), 0x0F => abs!(), 0x13 => indy!(false),
                    0x17 => zpx!(), 0x1B => absy!(false), 0x1F => absx!(false), _ => unreachable!(),
                };
                let v = bus.read(a);
                bus.write(a, v);
                let r = match op >> 5 {
                    0 => { let r = self.asl(v); self.a |= r; self.setzn(self.a); r }
                    1 => { let r = self.rol(v); self.a &= r; self.setzn(self.a); r }
                    2 => { let r = self.lsr(v); self.a ^= r; self.setzn(self.a); r }
                    3 => { let r = self.ror(v); self.adc(r); r }
                    6 => { let r = v.wrapping_sub(1); let aa = self.a; self.cmp(aa, r); r }
                    7 => { let r = v.wrapping_add(1); self.sbc(r); r }
                    _ => unreachable!(),
                };
                bus.write(a, r);
            }
            // NOPs of various lengths
            0x1A | 0x3A | 0x5A | 0x7A | 0xDA | 0xFA => {}
            0x80 | 0x82 | 0x89 | 0xC2 | 0xE2 => { self.pc = self.pc.wrapping_add(1) }
            0x04 | 0x44 | 0x64 => { let a = zp!(); bus.read(a); }
            0x14 | 0x34 | 0x54 | 0x74 | 0xD4 | 0xF4 => { let a = zpx!(); bus.read(a); }
            0x0C => { let a = abs!(); bus.read(a); }
            0x1C | 0x3C | 0x5C | 0x7C | 0xDC | 0xFC => { let a = absx!(true); bus.read(a); }
            // remaining JAMs and unstable ops: treat as 1-byte NOP
            _ => {}
        }
        cyc + extra
    }
}
