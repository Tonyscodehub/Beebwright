//! RV32IM -> 65GZ064 static binary translator.
//!
//! Lets a C program compiled for 32-bit RISC-V (such as the Doom port) run as native 65GZ064 code.
//! Every RISC-V instruction becomes a short run of 65GZ instructions:
//!
//! * RISC-V registers x0-x31 live in memory at `REGS` and are reached with `[R5,off16]`.
//!   R1-R4 are scratch; R5 holds `REGS`; R6 is the 65GZ stack (helper routines only).
//! * RISC-V memory is 65GZ memory, address for address (the program is linked at 1 MB).
//! * The program's own `.text` is overwritten with a jump table: the 32-bit word at each
//!   RISC-V instruction address holds the address of its translation, so an indirect jump
//!   (`jalr`, including every `ret`) is a single `LD.L R7,[R2]`.
//! * `ecall` becomes host trap &60; the host reads the arguments straight from `REGS`.
//! * Things the 65GZ lacks (variable shifts, signed division, the high half of signed
//!   multiplies, arithmetic shift right) are built from what it has, using the 64-bit extension.

pub const REGS: u32 = 0x0001_0000;
const T_POW2: u16 = 0x100; // 1 << n
const T_SRL: u16 = 0x180; // 1 << (32 - n), n >= 1
const T_SRA: u16 = 0x200; // 0x80000000 >> n
const H_SLL: u16 = 0x280; // helper entry points (32-bit addresses)
const H_SRL: u16 = 0x284;
const H_SRA: u16 = 0x288;
const H_SDIV: u16 = 0x28C;
pub const GZ_STACK: u32 = 0x0001_8000;
pub const CODE_BASE: u32 = 0x0200_0000;
pub const TRAP_SYSCALL: u8 = 0x60;
pub const TRAP_ILLEGAL: u8 = 0x61;

// 65GZ ALU operations
const OR: u8 = 0;
const AND: u8 = 1;
const EOR: u8 = 2;
const ADD: u8 = 3;
const SUB: u8 = 5; // dst = src - dst
const CMP: u8 = 7; // flags of src - dst
// addressing modes for ALU sources / loads
const M_IND: u8 = 0;
const M_OFF: u8 = 1;
const M_REG: u8 = 2;
const M_IMM: u8 = 3;
// branch tests
const T_PL: u8 = 0;
const T_MI: u8 = 1;
const T_CC: u8 = 4;
const T_CS: u8 = 5;
const T_NE: u8 = 6;
const T_EQ: u8 = 7;
const T_GE: u8 = 8;
const T_LT: u8 = 9;
const T_ALWAYS: u8 = 14;

#[derive(Debug)]
pub struct Image {
    /// (address, bytes) to load into 65GZ memory
    pub segments: Vec<(u32, Vec<u8>)>,
    pub entry: u32,
    pub rv_entry: u32,
    pub code_size: usize,
    pub rv_instructions: usize,
    /// offset of each RISC-V instruction's translation (for debugging)
    pub starts: Vec<u32>,
    pub text_base: u32,
}

struct Fixup {
    at: usize,         // offset of the branch in `code`
    target: Target,
    test: u8,
}
#[derive(Clone, Copy)]
enum Target {
    Rv(u32),       // entry point of a RISC-V instruction (its stub, if it has one)
    Body(usize),   // straight into a translated instruction's body
    Local(usize),  // label id
}

/// Which RISC-V register (if any) each scratch register R1-R4 currently holds, and whether
/// that value still has to be written back to memory (dirty). Every exit from straight-line
/// code (branch, jump, call, host trap) writes dirty values back first, so memory is always
/// up to date wherever control can arrive from elsewhere.
#[derive(Clone, Copy, Default, PartialEq)]
struct Cache {
    r: [Option<u32>; 5],
    dirty: [bool; 5],
    age: [u32; 5],
    clock: u32,
}
impl Cache {
    fn find(&self, x: u32) -> Option<u8> { (1..=4).find(|&r| self.r[r] == Some(x)).map(|r| r as u8) }
    fn is_empty(&self) -> bool { self.r.iter().all(|v| v.is_none()) }
    fn touch(&mut self, r: u8) { self.clock += 1; self.age[r as usize] = self.clock }
}

struct Asm {
    code: Vec<u8>,
    fixups: Vec<Fixup>,
    labels: Vec<Option<usize>>,
    far: std::collections::HashSet<usize>, // fixup indices that need the long form
    c: Cache,
}

impl Asm {
    fn b(&mut self, v: u8) { self.code.push(v) }
    fn w16(&mut self, v: u16) { self.code.extend_from_slice(&v.to_le_bytes()) }
    fn ins(&mut self, op0: u8, b1: u8) { self.b(op0); self.b(b1) }
    fn pos(&self) -> usize { self.code.len() }
    fn new_label(&mut self) -> usize { self.labels.push(None); self.labels.len() - 1 }
    fn place(&mut self, l: usize) { self.labels[l] = Some(self.code.len()) }

    /// ALU op: dst(lane w) = dst OP src
    fn alu(&mut self, op: u8, m: u8, s: u8, d: u8, w: u8, imm: u16) {
        self.ins((op << 4) | (m << 2) | 3, (s << 5) | (d << 2) | w);
        if m == M_OFF || m == M_IMM { self.w16(imm) }
    }
    fn ld(&mut self, m: u8, a: u8, d: u8, w: u8, off: u16) {
        self.ins(0x83 | (m << 2), (a << 5) | (d << 2) | w);
        if m == M_OFF { self.w16(off) }
    }
    fn st(&mut self, m: u8, a: u8, data: u8, w: u8, off: u16) {
        self.ins(0x93 | (m << 2), (a << 5) | (data << 2) | w);
        if m == M_OFF { self.w16(off) }
    }
    /// MOV register to register (lane w)
    fn mov(&mut self, s: u8, d: u8, w: u8) { self.ins(0xA3, (s << 5) | (d << 2) | w) }
    /// MOVS: sign-extend lane w of s into all of d
    fn movs(&mut self, s: u8, d: u8, w: u8) { self.ins(0xAB, (s << 5) | (d << 2) | w) }
    /// MOV #imm16 into lane w (zero-extended within the lane)
    fn mov_imm(&mut self, d: u8, w: u8, imm: u16) { self.ins(0xA7, (d << 2) | w); self.w16(imm) }
    /// MOVS #imm16 sign-extended into all of d
    fn movs_imm(&mut self, d: u8, imm: u16) { self.ins(0xAF, (d << 2) | 3); self.w16(imm) }
    /// MOVL #imm16 into 16-bit lane `lane` of r (65GZ064)
    fn movl(&mut self, r: u8, lane: u8, imm: u16) { self.ins(0xEF, (r << 5) | (5 << 2) | lane); self.w16(imm) }
    fn x64(&mut self) { self.ins(0xB3, 0x1C) }
    fn asl(&mut self, r: u8, n: u8) { self.ins(0xCF, (r << 5) | ((n & 3) << 2) | 3) }
    fn lsr(&mut self, r: u8, n: u8) { self.ins(0xDF, (r << 5) | ((n & 3) << 2) | 3) }
    fn swap32(&mut self, r: u8) { self.ins(0xEF, (r << 5) | (2 << 2) | 3) }
    fn mul(&mut self, m: u8, r: u8, imm_off: u16) {
        self.ins(0xE3 | (m << 2), (r << 5) | (6 << 2) | 3);
        if m == M_OFF || m == M_IMM { self.w16(imm_off) }
    }
    fn div(&mut self, m: u8, r: u8, off: u16) {
        self.ins(0xE3 | (m << 2), (r << 5) | (7 << 2) | 3);
        if m == M_OFF || m == M_IMM { self.w16(off) }
    }
    fn jsr_mem(&mut self, off: u16) { self.ins(0xB7, (5 << 5) | 1); self.w16(off) }
    fn rts(&mut self) { self.ins(0xB3, (1 << 2) | 1) }
    fn trap(&mut self, id: u8) { self.b(0x02); self.b(id) }

    /// 32-bit constant into r
    fn const32(&mut self, r: u8, v: u32) {
        let s = v as i32;
        if (-32768..=32767).contains(&s) {
            self.movs_imm(r, v as u16);
        } else {
            self.mov_imm(r, 3, v as u16);
            self.movl(r, 1, (v >> 16) as u16);
        }
    }

    fn branch(&mut self, test: u8, t: Target) {
        let idx = self.fixups.len();
        let at = self.pos();
        self.fixups.push(Fixup { at, target: t, test });
        if self.far.contains(&idx) {
            // inverted short branch over an absolute jump: 4 + 4 + 4 + 2 bytes
            self.code.extend_from_slice(&[0; 14]);
        } else {
            self.code.extend_from_slice(&[0; 4]);
        }
    }
}

fn enc_branch(test: u8, disp: i64) -> [u8; 4] {
    let v = (disp as u64) & 0xF_FFFF;
    [0xF3 | ((test & 3) << 2), ((test >> 2) << 6) | 0x10 | ((v >> 16) as u8 & 15), v as u8, (v >> 8) as u8]
}

struct Elf {
    text: (u32, Vec<u8>),
    segments: Vec<(u32, Vec<u8>, u32)>, // addr, data, memsz
    entry: u32,
}

fn parse_elf(b: &[u8]) -> Result<Elf, String> {
    let u16_ = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let u32_ = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    if b.len() < 52 || &b[0..4] != b"\x7FELF" || b[4] != 1 || u16_(18) != 0xF3 {
        return Err("not a 32-bit RISC-V ELF".into());
    }
    let entry = u32_(24);
    let (phoff, phent, phnum) = (u32_(28) as usize, u16_(42) as usize, u16_(44) as usize);
    let (shoff, shent, shnum, shstr) = (u32_(32) as usize, u16_(46) as usize, u16_(48) as usize, u16_(50) as usize);
    let mut segments = vec![];
    for i in 0..phnum {
        let p = phoff + i * phent;
        if u32_(p) == 1 {
            let (off, vaddr, filesz, memsz) = (u32_(p + 4) as usize, u32_(p + 8), u32_(p + 16) as usize, u32_(p + 20));
            segments.push((vaddr, b[off..off + filesz].to_vec(), memsz));
        }
    }
    let str_off = u32_(shoff + shstr * shent + 16) as usize;
    let mut text = None;
    for i in 0..shnum {
        let sh = shoff + i * shent;
        let name_off = str_off + u32_(sh) as usize;
        let name: Vec<u8> = b[name_off..].iter().take_while(|&&c| c != 0).copied().collect();
        if name == b".text" {
            let (addr, off, size) = (u32_(sh + 12), u32_(sh + 16) as usize, u32_(sh + 20) as usize);
            text = Some((addr, b[off..off + size].to_vec()));
        }
    }
    Ok(Elf { text: text.ok_or("no .text section")?, segments, entry })
}

/// Translate a RV32IM ELF executable into a 65GZ064 memory image.
pub fn translate(elf_bytes: &[u8]) -> Result<Image, String> {
    translate_elf(parse_elf(elf_bytes)?)
}

/// Translate bare RISC-V code (tests): `words` at `base`, entry at `base`, plus data segments.
pub fn translate_raw(base: u32, words: &[u32], data: Vec<(u32, Vec<u8>)>) -> Result<Image, String> {
    let text: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let segments = data.into_iter().map(|(a, d)| { let n = d.len() as u32; (a, d, n) }).collect();
    translate_elf(Elf { text: (base, text), segments, entry: base })
}

fn translate_elf(elf: Elf) -> Result<Image, String> {
    let (tbase, tdata) = &elf.text;
    let n = tdata.len() / 4;
    let words: Vec<u32> = (0..n).map(|i| u32::from_le_bytes(tdata[i * 4..i * 4 + 4].try_into().unwrap())).collect();

    let mut far = std::collections::HashSet::new();
    loop {
        let mut a = Asm { code: vec![], fixups: vec![], labels: vec![], far: far.clone(), c: Cache::default() };
        let helpers = emit_helpers(&mut a);
        let mut starts = vec![0usize; n];
        let mut entries = vec![usize::MAX; n];
        let mut pending: Vec<(usize, Cache)> = vec![];
        // Instructions entered with registers cached get an entry stub that loads them from
        // memory and branches into the body. Stubs go right after the next instruction that
        // can't fall through (a jump, call, or return), so they stay within a short branch
        // of their body: a long jump would need R4, which the stub has just loaded.
        let emit_stubs = |a: &mut Asm, pending: &mut Vec<(usize, Cache)>, entries: &mut Vec<usize>| {
            for (i, c) in pending.drain(..) {
                entries[i] = a.pos();
                for r in 1..=4u8 {
                    if let Some(x) = c.r[r as usize] {
                        a.ld(M_OFF, 5, r, 3, (x * 4) as u16);
                    }
                }
                a.branch(T_ALWAYS, Target::Body(i));
            }
        };
        for (i, &w) in words.iter().enumerate() {
            starts[i] = a.pos();
            let incoming = a.c;
            if incoming.is_empty() {
                entries[i] = starts[i];
            } else {
                pending.push((i, incoming));
            }
            emit_one(&mut a, tbase + 4 * i as u32, w);
            let op = w & 0x7F;
            if op == 0x6F || op == 0x67 {
                emit_stubs(&mut a, &mut pending, &mut entries);
            }
        }
        emit_stubs(&mut a, &mut pending, &mut entries);
        // resolve branches
        let mut new_far = vec![];
        for (k, f) in a.fixups.iter().enumerate() {
            let target = match f.target {
                Target::Rv(t) => {
                    let idx = t.wrapping_sub(*tbase) / 4;
                    if t < *tbase || idx as usize >= n { return Err(format!("branch to {t:08x} outside .text")) }
                    entries[idx as usize]
                }
                Target::Body(i) => starts[i],
                Target::Local(l) => a.labels[l].expect("unplaced label"),
            } as i64;
            let at = f.at as i64;
            if a.far.contains(&k) {
                if let Target::Body(i) = f.target {
                    return Err(format!("entry stub for instruction {i} is out of short-branch range"));
                }
                let skip = 14 - 2; // over const32 (8) + MOV R4->R7 (2)
                let abs = CODE_BASE as i64 + target;
                let mut bytes = enc_branch(f.test ^ 1, skip).to_vec();
                bytes.extend_from_slice(&[0xA7, (4 << 2) | 3, abs as u8, (abs >> 8) as u8]);
                bytes.extend_from_slice(&[0xEF, (4 << 5) | (5 << 2) | 1, (abs >> 16) as u8, (abs >> 24) as u8]);
                bytes.extend_from_slice(&[0xA3, (4 << 5) | (7 << 2) | 3]);
                a.code[f.at..f.at + 14].copy_from_slice(&bytes);
            } else {
                let disp = target - (at + 2);
                if !(-(1 << 19)..(1 << 19)).contains(&disp) {
                    new_far.push(k);
                    continue;
                }
                a.code[f.at..f.at + 4].copy_from_slice(&enc_branch(f.test, disp));
            }
        }
        if !new_far.is_empty() {
            far.extend(new_far);
            continue;
        }
        // build the memory image
        let mut segments = vec![];
        for (addr, data, memsz) in &elf.segments {
            let mut d = data.clone();
            d.resize(*memsz as usize, 0);
            segments.push((*addr, d));
        }
        // jump table over the program's own .text
        let mut table = Vec::with_capacity(n * 4);
        for s in &entries {
            table.extend_from_slice(&(CODE_BASE + *s as u32).to_le_bytes());
        }
        segments.push((*tbase, table));
        // shift tables and helper addresses
        let mut regs = vec![0u8; 0x300];
        for k in 0..32u32 {
            let o = |base: u16| base as usize + 4 * k as usize;
            regs[o(T_POW2)..o(T_POW2) + 4].copy_from_slice(&(1u32 << k).to_le_bytes());
            let srl = if k == 0 { 0 } else { 1u32 << (32 - k) };
            regs[o(T_SRL)..o(T_SRL) + 4].copy_from_slice(&srl.to_le_bytes());
            regs[o(T_SRA)..o(T_SRA) + 4].copy_from_slice(&(0x8000_0000u32 >> k).to_le_bytes());
        }
        for (off, h) in [(H_SLL, helpers[0]), (H_SRL, helpers[1]), (H_SRA, helpers[2]), (H_SDIV, helpers[3])] {
            regs[off as usize..off as usize + 4].copy_from_slice(&(CODE_BASE + h as u32).to_le_bytes());
        }
        segments.push((REGS, regs));
        let entry_idx = (elf.entry - tbase) / 4;
        let code_size = a.code.len();
        segments.push((CODE_BASE, a.code));
        return Ok(Image {
            segments,
            entry: CODE_BASE + entries[entry_idx as usize] as u32,
            rv_entry: elf.entry,
            code_size,
            rv_instructions: n,
            starts: starts.iter().map(|&s| s as u32).collect(),
            text_base: *tbase,
        });
    }
}

/// Helper routines: sll, srl, sra (R1 = value, R2 = amount) and signed divide
/// (R1 / R2 -> R1 quotient, R2 remainder). Returns their offsets.
fn emit_helpers(a: &mut Asm) -> [usize; 4] {
    // sll: R1 <<= R2 (via multiply by 1 << n)
    let sll = a.pos();
    a.alu(AND, M_IMM, 0, 2, 3, 31);
    a.asl(2, 2);
    a.alu(ADD, M_REG, 5, 2, 3, 0);
    a.mul(M_OFF, 2, T_POW2);
    a.rts();
    // srl: R1 >>= R2 (high word of R1 * 2^(32-n))
    let srl = a.pos();
    let done = a.new_label();
    a.alu(AND, M_IMM, 0, 2, 3, 31);
    a.branch(T_EQ, Target::Local(done));
    a.asl(2, 2);
    a.alu(ADD, M_REG, 5, 2, 3, 0);
    a.mul(M_OFF, 2, T_SRL);
    a.mov(0, 1, 3);
    a.place(done);
    a.rts();
    // sra: ((x ^ 0x80000000) >>> n) - (0x80000000 >>> n)
    let sra = a.pos();
    let done = a.new_label();
    a.alu(AND, M_IMM, 0, 2, 3, 31);
    a.branch(T_EQ, Target::Local(done));
    a.alu(EOR, M_IMM, 0, 1, 2, 0x8000);
    a.asl(2, 2);
    a.alu(ADD, M_REG, 5, 2, 3, 0);
    a.mul(M_OFF, 2, T_SRL);
    a.mov(0, 1, 3);
    a.ld(M_OFF, 2, 3, 3, T_SRA);
    a.alu(SUB, M_REG, 1, 3, 3, 0); // R3 = R1 - R3
    a.mov(3, 1, 3);
    a.place(done);
    a.rts();
    // signed divide with RISC-V semantics (x / 0 = -1, x % 0 = x)
    let sdiv = a.pos();
    let dz = a.new_label();
    let p1 = a.new_label();
    let p2 = a.new_label();
    let p3 = a.new_label();
    let p4 = a.new_label();
    a.mov(2, 2, 3);
    a.branch(T_EQ, Target::Local(dz));
    a.mov(1, 3, 3); // R3 = dividend (sign of remainder)
    a.mov(1, 4, 3);
    a.alu(EOR, M_REG, 2, 4, 3, 0); // R4 = sign of quotient
    a.mov(1, 1, 3);
    a.branch(T_PL, Target::Local(p1));
    a.alu(SUB, M_IMM, 0, 1, 3, 0); // R1 = 0 - R1
    a.place(p1);
    a.mov(2, 2, 3);
    a.branch(T_PL, Target::Local(p2));
    a.alu(SUB, M_IMM, 0, 2, 3, 0);
    a.place(p2);
    a.div(M_REG, 2, 0);
    a.mov(0, 2, 3); // remainder
    a.mov(4, 4, 3);
    a.branch(T_PL, Target::Local(p3));
    a.alu(SUB, M_IMM, 0, 1, 3, 0);
    a.place(p3);
    a.mov(3, 3, 3);
    a.branch(T_PL, Target::Local(p4));
    a.alu(SUB, M_IMM, 0, 2, 3, 0);
    a.place(p4);
    a.rts();
    a.place(dz);
    a.mov(1, 2, 3);
    a.movs_imm(1, 0xFFFF);
    a.rts();
    [sll, srl, sra, sdiv]
}

fn sext(v: u32, bits: u32) -> i32 { ((v << (32 - bits)) as i32) >> (32 - bits) }

impl Asm {
    fn spill(&mut self, r: u8) {
        let ri = r as usize;
        if self.c.dirty[ri] {
            if let Some(x) = self.c.r[ri] {
                // another copy of x elsewhere may take over the dirty flag instead of storing
                self.st(M_OFF, 5, r, 3, (x * 4) as u16);
            }
            self.c.dirty[ri] = false;
        }
    }
    /// write every dirty value back to memory (registers keep their cached values)
    fn flush(&mut self) {
        for r in 1..=4u8 {
            self.spill(r);
        }
    }
    fn flush_clear(&mut self) {
        self.flush();
        self.c = Cache::default();
    }
    /// forget a register's value without storing it (it is about to be overwritten);
    /// a dirty value is written back first unless another register holds the same RISC-V register
    fn clobber(&mut self, r: u8) {
        let ri = r as usize;
        if self.c.dirty[ri] {
            let x = self.c.r[ri];
            let other = (1..=4u8).find(|&o| o != r && self.c.r[o as usize] == x);
            match other {
                Some(o) => self.c.dirty[o as usize] = true,
                None => self.spill(r),
            }
        }
        self.c.r[ri] = None;
        self.c.dirty[ri] = false;
    }
    /// a scratch register not in `avoid`: an empty one if possible, else the least recently used
    fn alloc(&mut self, avoid: &[u8]) -> u8 {
        let cand = (1..=4u8).filter(|r| !avoid.contains(r));
        let pick = cand
            .clone()
            .find(|&r| self.c.r[r as usize].is_none())
            .or_else(|| cand.min_by_key(|&r| self.c.age[r as usize]))
            .expect("no free register");
        self.clobber(pick);
        self.c.touch(pick);
        pick
    }
    /// a register holding RISC-V register x (loaded if necessary)
    fn get(&mut self, x: u32, avoid: &[u8]) -> u8 {
        if let Some(r) = self.c.find(x) {
            self.c.touch(r);
            return r;
        }
        let r = self.alloc(avoid);
        self.ld(M_OFF, 5, r, 3, (x * 4) as u16);
        self.c.r[r as usize] = Some(x);
        r
    }
    /// RISC-V register x into the specific register r
    fn get_into(&mut self, r: u8, x: u32) {
        if self.c.r[r as usize] == Some(x) {
            self.c.touch(r);
            return;
        }
        self.clobber(r);
        match self.c.find(x) {
            Some(o) => self.mov(o, r, 3),
            None => self.ld(M_OFF, 5, r, 3, (x * 4) as u16),
        }
        self.c.r[r as usize] = Some(x);
        self.c.touch(r);
    }
    /// a register holding x, with Z and N set from it
    fn get_flags(&mut self, x: u32, avoid: &[u8]) -> u8 {
        if let Some(r) = self.c.find(x) {
            self.mov(r, r, 3);
            self.c.touch(r);
            return r;
        }
        self.get(x, avoid)
    }
    /// a register holding x that may be overwritten with the result for rd
    fn work(&mut self, x: u32, rd: u32, fixed: Option<u8>, avoid: &[u8]) -> u8 {
        if let Some(r) = fixed {
            if self.c.r[r as usize] == Some(x) && x == rd {
                self.c.r[r as usize] = None;
                self.c.dirty[r as usize] = false;
                self.c.touch(r);
                return r;
            }
            self.get_into(r, x);
            self.clobber(r);
            return r;
        }
        if let Some(r) = self.c.find(x) {
            if x == rd {
                // the old value of rd is dead: overwrite in place
                self.c.r[r as usize] = None;
                self.c.dirty[r as usize] = false;
                self.c.touch(r);
                return r;
            }
            let d = self.alloc(&[avoid, &[r]].concat());
            self.mov(r, d, 3);
            return d;
        }
        let d = self.alloc(avoid);
        self.ld(M_OFF, 5, d, 3, (x * 4) as u16);
        d
    }
    /// ALU source operand for RISC-V register x: a scratch register holding it, or memory
    fn src(&self, x: u32) -> (u8, u8, u16) {
        match self.c.find(x) {
            Some(o) => (M_REG, o, 0),
            None => (M_OFF, 5, (x * 4) as u16),
        }
    }
    fn regs_of(&self, x: u32) -> Vec<u8> {
        (1..=4u8).filter(|&r| self.c.r[r as usize] == Some(x)).collect()
    }
    /// register r now holds the new value of RISC-V register x (written back later)
    fn def(&mut self, r: u8, x: u32) {
        self.def_lazy(r, x);
        if std::env::var("RVGZ_EAGER").is_ok() { self.spill(r) }
    }
    fn def_lazy(&mut self, r: u8, x: u32) {
        for o in 1..=4usize {
            if self.c.r[o] == Some(x) {
                self.c.r[o] = None;
                self.c.dirty[o] = false;
            }
        }
        if x != 0 {
            self.c.r[r as usize] = Some(x);
            self.c.dirty[r as usize] = true;
        } else {
            self.c.r[r as usize] = None;
            self.c.dirty[r as usize] = false;
        }
        self.c.touch(r);
    }
    /// a scratch register (not in `avoid`) loaded with a constant
    fn tconst(&mut self, v: u32, avoid: &[u8]) -> u8 {
        let r = self.alloc(avoid);
        self.const32(r, v);
        r
    }
}

/// add a sign-extended immediate to work register r (which holds no cached value)
fn add_imm(a: &mut Asm, r: u8, imm: i32) {
    add_imm_keep(a, r, imm, &[])
}
fn add_imm_keep(a: &mut Asm, r: u8, imm: i32, keep: &[u8]) {
    if imm == 0 {
        return;
    }
    if (1..0x10000).contains(&imm) {
        a.alu(ADD, M_IMM, 0, r, 3, imm as u16);
    } else {
        let t = a.tconst(imm as u32, &[keep, &[r]].concat());
        a.alu(ADD, M_REG, t, r, 3, 0);
    }
}

fn shift_left_const(a: &mut Asm, r: u8, mut k: u32) {
    if k >= 16 {
        a.swap32(r);
        a.mov_imm(r, 1, 0);
        k -= 16;
    }
    if k > 0 {
        a.mul(M_IMM, r, 1u16 << k); // r is R1 (MUL's accumulator)
    }
}
fn shift_right_const(a: &mut Asm, r: u8, mut k: u32) {
    if k >= 16 {
        a.swap32(r);
        a.mov_imm(r, 2, 0);
        k -= 16;
    }
    while k > 0 {
        let s = k.min(4);
        a.lsr(r, s as u8);
        k -= s;
    }
}

fn emit_one(a: &mut Asm, pc: u32, w: u32) {
    let op = w & 0x7F;
    let rd = (w >> 7) & 31;
    let f3 = (w >> 12) & 7;
    let r1 = (w >> 15) & 31;
    let r2 = (w >> 20) & 31;
    let f7 = w >> 25;
    let ii = sext(w >> 20, 12);
    let si = sext(((w >> 25) << 5) | ((w >> 7) & 31), 12);
    let bi = sext(((w >> 31) << 12) | (((w >> 7) & 1) << 11) | (((w >> 25) & 0x3F) << 5) | (((w >> 8) & 15) << 1), 13);
    let ji = sext(((w >> 31) << 20) | (((w >> 12) & 0xFF) << 12) | (((w >> 20) & 1) << 11) | (((w >> 21) & 0x3FF) << 1), 21);
    match op {
        0x37 | 0x17 => {
            if rd != 0 {
                let v = if op == 0x37 { w & 0xFFFF_F000 } else { pc.wrapping_add(w & 0xFFFF_F000) };
                let r = a.tconst(v, &[]);
                a.def(r, rd);
            }
        }
        0x6F => {
            a.flush();
            if rd != 0 {
                let r = a.tconst(pc + 4, &[]);
                a.st(M_OFF, 5, r, 3, (rd * 4) as u16);
            }
            a.branch(T_ALWAYS, Target::Rv(pc.wrapping_add(ji as u32)));
            a.c = Cache::default();
        }
        0x67 => {
            a.flush();
            let t = if ii == 0 {
                a.get(r1, &[])
            } else {
                let t = a.work(r1, u32::MAX, None, &[]);
                add_imm(a, t, ii);
                t
            };
            if rd != 0 {
                let r = a.tconst(pc + 4, &[t]);
                a.st(M_OFF, 5, r, 3, (rd * 4) as u16);
            }
            a.ld(M_IND, t, 7, 3, 0); // jump through the table
            a.c = Cache::default();
        }
        0x63 => {
            a.flush();
            let t = Target::Rv(pc.wrapping_add(bi as u32));
            if r2 == 0 && f3 <= 5 {
                a.get_flags(r1, &[]);
                let test = match f3 { 0 => T_EQ, 1 => T_NE, 4 => T_MI, 5 => T_PL, _ => unreachable!() };
                a.branch(test, t);
            } else {
                let keep = a.regs_of(r1);
                let d = a.get(r2, &keep);
                let (m, s, off) = a.src(r1);
                a.alu(CMP, m, s, d, 3, off); // flags of rs1 - rs2
                let test = match f3 { 0 => T_EQ, 1 => T_NE, 4 => T_LT, 5 => T_GE, 6 => T_CC, 7 => T_CS, _ => { a.trap(TRAP_ILLEGAL); a.c = Cache::default(); return } };
                a.branch(test, t);
            }
        }
        0x03 => {
            if rd == 0 { return }
            let width = match f3 { 0 | 4 => 0, 1 | 5 => 1, _ => 3 };
            let d;
            if (0..0x10000).contains(&ii) {
                let base = a.get(r1, &[]);
                d = a.alloc(&[base]);
                a.ld(M_OFF, base, d, width, ii as u16);
            } else {
                d = a.work(r1, u32::MAX, None, &[]);
                add_imm(a, d, ii);
                a.ld(M_IND, d, d, width, 0);
            }
            match f3 {
                0 => a.movs(d, d, 0),
                1 => a.movs(d, d, 1),
                4 => a.alu(AND, M_IMM, 0, d, 3, 0xFF),
                5 => a.alu(AND, M_IMM, 0, d, 3, 0xFFFF),
                _ => {}
            }
            a.def(d, rd);
        }
        0x23 => {
            let width = match f3 { 0 => 0, 1 => 1, _ => 3 };
            let base = a.get(r1, &[]);
            let v = a.get(r2, &[base]);
            if (0..0x10000).contains(&si) {
                a.st(M_OFF, base, v, width, si as u16);
            } else {
                let t = a.alloc(&[base, v]);
                a.mov(base, t, 3);
                add_imm_keep(a, t, si, &[v]);
                a.st(M_IND, t, v, width, 0);
            }
        }
        0x13 => {
            if rd == 0 { return }
            match f3 {
                0 => {
                    if r1 == 0 {
                        let r = a.tconst(ii as u32, &[]);
                        a.def(r, rd);
                    } else {
                        let d = a.work(r1, rd, None, &[]);
                        add_imm(a, d, ii);
                        a.def(d, rd);
                    }
                }
                2 | 3 => {
                    // slti / sltiu
                    let skip = a.new_label();
                    let keep = a.regs_of(r1);
                    let d = a.alloc(&keep);
                    let t = a.alloc(&[keep.as_slice(), &[d]].concat());
                    a.const32(t, ii as u32);
                    a.movs_imm(d, 1);
                    let (m, s, off) = a.src(r1);
                    a.alu(CMP, m, s, t, 3, off);
                    a.branch(if f3 == 2 { T_LT } else { T_CC }, Target::Local(skip));
                    a.mov_imm(d, 3, 0);
                    a.place(skip);
                    a.def(d, rd);
                }
                4 | 6 | 7 => {
                    let aop = match f3 { 4 => EOR, 6 => OR, _ => AND };
                    let d = a.work(r1, rd, None, &[]);
                    if (0..0x10000).contains(&ii) {
                        a.alu(aop, M_IMM, 0, d, 3, ii as u16);
                    } else {
                        let t = a.tconst(ii as u32, &[d]);
                        a.alu(aop, M_REG, t, d, 3, 0);
                    }
                    a.def(d, rd);
                }
                1 => {
                    let k = (ii & 31) as u32;
                    let d = if k % 16 != 0 { a.work(r1, rd, Some(1), &[]) } else { a.work(r1, rd, None, &[]) };
                    shift_left_const(a, d, k);
                    a.def(d, rd);
                    if k % 16 != 0 { a.spill(d) } // see mul: R0 is live after MUL
                }
                5 => {
                    let k = (ii & 31) as u32;
                    let d = a.work(r1, rd, None, &[]);
                    if w & 0x4000_0000 != 0 && k != 0 {
                        a.alu(EOR, M_IMM, 0, d, 2, 0x8000); // bias
                        shift_right_const(a, d, k);
                        let t = a.tconst(0x8000_0000u32 >> k, &[d]);
                        a.alu(SUB, M_REG, d, t, 3, 0); // t = d - t
                        a.def(t, rd);
                        return;
                    }
                    shift_right_const(a, d, k);
                    a.def(d, rd);
                }
                _ => unreachable!(),
            }
        }
        0x33 => {
            if rd == 0 { return }
            if f7 == 1 {
                match f3 {
                    0 | 3 => {
                        let keep = a.regs_of(r2);
                        let d = a.work(r1, rd, Some(1), &keep);
                        let (m, s, off) = if r1 == r2 { (M_REG, d, 0) } else { a.src(r2) };
                        a.mul(m, s, off);
                        if f3 == 3 { a.mov(0, 1, 3) }
                        a.def(d, rd);
                        // R0 (the high word) stays live for one instruction, where it would
                        // leak into a 32-bit immediate: make that instruction the write-back
                        if f3 == 0 { a.spill(d) }
                    }
                    1 | 2 => {
                        // signed (x unsigned) high word through a 64-bit multiply
                        a.flush_clear();
                        a.ld(M_OFF, 5, 1, 3, (r1 * 4) as u16);
                        a.movs(1, 1, 3);
                        if f3 == 1 {
                            a.ld(M_OFF, 5, 2, 3, (r2 * 4) as u16);
                            a.movs(2, 2, 3);
                        } else {
                            a.x64();
                            a.mov_imm(2, 3, 0);
                            a.ld(M_OFF, 5, 2, 3, (r2 * 4) as u16);
                        }
                        a.x64();
                        a.mul(M_REG, 2, 0);
                        a.x64();
                        a.swap32(1);
                        a.def(1, rd);
                    }
                    5 | 7 => {
                        a.flush_clear();
                        let dz = a.new_label();
                        let done = a.new_label();
                        a.ld(M_OFF, 5, 2, 3, (r2 * 4) as u16);
                        a.branch(T_EQ, Target::Local(dz));
                        a.ld(M_OFF, 5, 1, 3, (r1 * 4) as u16);
                        a.div(M_REG, 2, 0);
                        if f3 == 7 { a.mov(0, 1, 3) }
                        a.branch(T_ALWAYS, Target::Local(done));
                        a.place(dz);
                        if f3 == 5 { a.movs_imm(1, 0xFFFF) } else { a.ld(M_OFF, 5, 1, 3, (r1 * 4) as u16) }
                        a.place(done);
                        a.def(1, rd);
                    }
                    _ => {
                        a.flush_clear();
                        a.ld(M_OFF, 5, 1, 3, (r1 * 4) as u16);
                        a.ld(M_OFF, 5, 2, 3, (r2 * 4) as u16);
                        a.jsr_mem(H_SDIV);
                        if f3 == 6 { a.mov(2, 1, 3) }
                        a.def(1, rd);
                    }
                }
                return;
            }
            match (f3, f7) {
                (0, 0) | (4, _) | (6, _) | (7, _) => {
                    let aop = match f3 { 0 => ADD, 4 => EOR, 6 => OR, _ => AND };
                    let keep = a.regs_of(r2);
                    let d = a.work(r1, rd, None, &keep);
                    let (m, s, off) = if r2 == r1 { (M_REG, d, 0) } else { a.src(r2) };
                    a.alu(aop, m, s, d, 3, off);
                    a.def(d, rd);
                }
                (0, _) => {
                    let keep = a.regs_of(r1);
                    let d = a.work(r2, rd, None, &keep);
                    let (m, s, off) = if r2 == r1 { (M_REG, d, 0) } else { a.src(r1) };
                    a.alu(SUB, m, s, d, 3, off);
                    a.def(d, rd);
                }
                (2, _) | (3, _) => {
                    let skip = a.new_label();
                    let keep = [a.regs_of(r1), a.regs_of(r2)].concat();
                    let d = a.alloc(&keep);
                    let t = a.get(r2, &[keep.as_slice(), &[d]].concat());
                    a.movs_imm(d, 1);
                    let (m, s, off) = a.src(r1);
                    a.alu(CMP, m, s, t, 3, off);
                    a.branch(if f3 == 2 { T_LT } else { T_CC }, Target::Local(skip));
                    a.mov_imm(d, 3, 0);
                    a.place(skip);
                    a.def(d, rd);
                }
                (1, _) | (5, _) => {
                    a.flush_clear();
                    a.ld(M_OFF, 5, 1, 3, (r1 * 4) as u16);
                    a.ld(M_OFF, 5, 2, 3, (r2 * 4) as u16);
                    a.jsr_mem(match (f3, f7) { (1, _) => H_SLL, (5, 0) => H_SRL, _ => H_SRA });
                    a.def(1, rd);
                }
                _ => { a.flush(); a.trap(TRAP_ILLEGAL); a.c = Cache::default() }
            }
        }
        0x0F => {} // fence
        0x73 => { a.flush(); a.trap(TRAP_SYSCALL); a.c = Cache::default() }
        _ => { a.flush(); a.trap(TRAP_ILLEGAL); a.c = Cache::default() }
    }
}
