//! Two-pass assembler for 6502 + 65GZ032/65GZ064 code (used by *GZASM).
//!
//! Syntax summary (case-insensitive):
//!   label:  or  .label         define a label at the current address
//!   name = expr                define a constant
//!   ORG expr                   set the assembly address (may be above 64K)
//!   EQUB/EQUW/EQUD/EQUQ e,...  data; EQUS "text"; ALIGN n
//!   ; or \ starts a comment.  Numbers: &FF or $FF hex, %1010 binary, 123 decimal, 'c' char.
//!   6502: standard mnemonics and modes (LDA #1 / LDA &70 / LDA (&70),Y / ASL A ...).
//!   65GZ: OP.w src,Rd with widths .B .W .H .L (.Q = 64-bit, emits the X64 prefix).
//!     src: Rn  RnL  RnH  [Rn]  [Rn+off]  [Rn,off]  [Rn++]  [--Rn]  #imm16
//!     registers R0-R7, or Z/RI A X Y G J SP PC
//!   Branches: Bcc label (20-bit GZ form), Bcc.B label (6502 8-bit), Bcc.T / Bcc.N (hints).

use std::collections::HashMap;

#[derive(Debug)]
pub struct AsmResult {
    pub chunks: Vec<(u32, Vec<u8>)>,
    pub errors: Vec<String>,
    pub labels: HashMap<String, i64>,
    pub uses_gz: bool,
    pub start: Option<u32>,
}

struct Ctx<'a> {
    labels: &'a HashMap<String, i64>,
    pass: u8,
}

fn parse_num(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('&').or_else(|| s.strip_prefix('$')).or_else(|| s.strip_prefix("0x")) {
        return i64::from_str_radix(h, 16).ok();
    }
    if let Some(b) = s.strip_prefix('%') {
        return i64::from_str_radix(b, 2).ok();
    }
    if s.len() == 3 && s.starts_with('\'') && s.ends_with('\'') {
        return Some(s.as_bytes()[1] as i64);
    }
    s.parse().ok()
}

impl<'a> Ctx<'a> {
    fn eval(&self, e: &str, pc: i64) -> Result<i64, String> {
        let toks = tokenize(e);
        let mut pos = 0;
        let v = self.expr(&toks, &mut pos, pc)?;
        if pos != toks.len() {
            return Err(format!("bad expression '{}'", e.trim()));
        }
        Ok(v)
    }
    fn expr(&self, t: &[String], p: &mut usize, pc: i64) -> Result<i64, String> {
        let mut v = self.term(t, p, pc)?;
        while *p < t.len() && (t[*p] == "+" || t[*p] == "-" || t[*p] == "|" || t[*p] == "^" || t[*p] == "&&") {
            let op = t[*p].clone();
            *p += 1;
            let r = self.term(t, p, pc)?;
            v = match op.as_str() { "+" => v + r, "-" => v - r, "|" => v | r, "^" => v ^ r, _ => v & r };
        }
        Ok(v)
    }
    fn term(&self, t: &[String], p: &mut usize, pc: i64) -> Result<i64, String> {
        let mut v = self.unary(t, p, pc)?;
        while *p < t.len() && (t[*p] == "*" || t[*p] == "/" || t[*p] == "<<" || t[*p] == ">>") {
            let op = t[*p].clone();
            *p += 1;
            let r = self.unary(t, p, pc)?;
            v = match op.as_str() {
                "*" => v * r,
                "/" => if r == 0 { 0 } else { v / r },
                "<<" => v << r,
                _ => v >> r,
            };
        }
        Ok(v)
    }
    fn unary(&self, t: &[String], p: &mut usize, pc: i64) -> Result<i64, String> {
        if *p >= t.len() {
            return Err("missing value".into());
        }
        let tok = t[*p].clone();
        *p += 1;
        match tok.as_str() {
            "-" => Ok(-self.unary(t, p, pc)?),
            "<" => Ok(self.unary(t, p, pc)? & 0xFF),
            ">" => Ok((self.unary(t, p, pc)? >> 8) & 0xFF),
            "(" => {
                let v = self.expr(t, p, pc)?;
                if *p < t.len() && t[*p] == ")" { *p += 1 }
                Ok(v)
            }
            "*" | "P%" => Ok(pc),
            _ => {
                if let Some(n) = parse_num(&tok) {
                    return Ok(n);
                }
                match self.labels.get(&tok.to_ascii_lowercase()) {
                    Some(&v) => Ok(v),
                    None if self.pass == 1 => Ok(0),
                    None => Err(format!("unknown label '{}'", tok)),
                }
            }
        }
    }
}

fn tokenize(e: &str) -> Vec<String> {
    let mut out = Vec::new();
    let c: Vec<char> = e.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '\'' && i + 2 < c.len() && c[i + 2] == '\'' {
            out.push(c[i..i + 3].iter().collect());
            i += 3;
        } else if "+-*/()|^".contains(ch) {
            out.push(ch.to_string());
            i += 1;
        } else if (ch == '<' || ch == '>') && i + 1 < c.len() && c[i + 1] == ch {
            out.push(format!("{}{}", ch, ch));
            i += 2;
        } else if ch == '<' || ch == '>' {
            out.push(ch.to_string());
            i += 1;
        } else {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || "&$%_.@".contains(c[i])) {
                i += 1;
            }
            if i == st {
                i += 1;
            }
            out.push(c[st..i].iter().collect());
        }
    }
    out
}

fn reg_num(s: &str) -> Option<(usize, Option<u8>)> {
    let u = s.trim().to_ascii_uppercase();
    let (base, lane) = if u.len() > 2 && (u.ends_with('L') || u.ends_with('H')) && u.starts_with('R') && u[1..u.len() - 1].chars().all(|c| c.is_ascii_digit()) {
        (&u[..u.len() - 1], Some(if u.ends_with('L') { 1 } else { 2 }))
    } else {
        (u.as_str(), None)
    };
    let n = match base {
        "Z" | "RI" => 0, "A" => 1, "X" => 2, "Y" => 3, "G" => 4, "J" => 5, "SP" => 6, "PC" => 7,
        _ => {
            let d = base.strip_prefix('R')?;
            let n: usize = d.parse().ok()?;
            if n > 7 { return None; }
            n
        }
    };
    Some((n, lane))
}

#[derive(Debug, Clone)]
enum Opd {
    Reg(usize),
    Ind(usize),
    IndOff(usize, String),
    PostInc(usize),
    PreDec(usize),
    Imm(String),
}

fn parse_opd(s: &str, lane: &mut Option<u8>) -> Option<Opd> {
    let t = s.trim();
    if let Some(i) = t.strip_prefix('#') {
        return Some(Opd::Imm(i.to_string()));
    }
    if t.starts_with('[') && t.ends_with(']') {
        let inner = t[1..t.len() - 1].trim();
        if let Some(r) = inner.strip_suffix("++") {
            return reg_num(r).map(|(n, _)| Opd::PostInc(n));
        }
        if let Some(r) = inner.strip_prefix("--") {
            return reg_num(r).map(|(n, _)| Opd::PreDec(n));
        }
        let split = inner.find(|c| c == ',' || c == '+');
        if let Some(k) = split {
            let (r, off) = (&inner[..k], &inner[k + 1..]);
            return reg_num(r).map(|(n, _)| Opd::IndOff(n, off.to_string()));
        }
        return reg_num(inner).map(|(n, _)| Opd::Ind(n));
    }
    let (n, l) = reg_num(t)?;
    if l.is_some() {
        *lane = l;
    }
    Some(Opd::Reg(n))
}

/// split operands on commas that are not inside brackets/quotes
fn split_ops(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut q = false;
    let mut cur = String::new();
    for ch in s.chars() {
        match ch {
            '"' => { q = !q; cur.push(ch) }
            '[' | '(' if !q => { depth += 1; cur.push(ch) }
            ']' | ')' if !q => { depth -= 1; cur.push(ch) }
            ',' if depth == 0 && !q => { out.push(cur.trim().to_string()); cur.clear() }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

// 6502 opcode table: (mnemonic, [imm, zp, zpx, zpy, abs, absx, absy, ind, indx, indy, imp/acc, rel])
const NA: i16 = -1;
fn op6502(m: &str) -> Option<[i16; 12]> {
    Some(match m {
        "ADC" => [0x69, 0x65, 0x75, NA, 0x6D, 0x7D, 0x79, NA, 0x61, 0x71, NA, NA],
        "AND" => [0x29, 0x25, 0x35, NA, 0x2D, 0x3D, 0x39, NA, 0x21, 0x31, NA, NA],
        "ASL" => [NA, 0x06, 0x16, NA, 0x0E, 0x1E, NA, NA, NA, NA, 0x0A, NA],
        "BIT" => [NA, 0x24, NA, NA, 0x2C, NA, NA, NA, NA, NA, NA, NA],
        "BPL" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x10],
        "BMI" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x30],
        "BVC" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x50],
        "BVS" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x70],
        "BCC" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x90],
        "BCS" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xB0],
        "BNE" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xD0],
        "BEQ" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xF0],
        "BRK" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x00, NA],
        "CLC" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x18, NA],
        "CLD" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xD8, NA],
        "CLI" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x58, NA],
        "CLV" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xB8, NA],
        "CMP" => [0xC9, 0xC5, 0xD5, NA, 0xCD, 0xDD, 0xD9, NA, 0xC1, 0xD1, NA, NA],
        "CPX" => [0xE0, 0xE4, NA, NA, 0xEC, NA, NA, NA, NA, NA, NA, NA],
        "CPY" => [0xC0, 0xC4, NA, NA, 0xCC, NA, NA, NA, NA, NA, NA, NA],
        "DEC" => [NA, 0xC6, 0xD6, NA, 0xCE, 0xDE, NA, NA, NA, NA, NA, NA],
        "DEX" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xCA, NA],
        "DEY" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x88, NA],
        "EOR" => [0x49, 0x45, 0x55, NA, 0x4D, 0x5D, 0x59, NA, 0x41, 0x51, NA, NA],
        "INC" => [NA, 0xE6, 0xF6, NA, 0xEE, 0xFE, NA, NA, NA, NA, NA, NA],
        "INX" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xE8, NA],
        "INY" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xC8, NA],
        "JMP" => [NA, NA, NA, NA, 0x4C, NA, NA, 0x6C, NA, NA, NA, NA],
        "JSR" => [NA, NA, NA, NA, 0x20, NA, NA, NA, NA, NA, NA, NA],
        "LDA" => [0xA9, 0xA5, 0xB5, NA, 0xAD, 0xBD, 0xB9, NA, 0xA1, 0xB1, NA, NA],
        "LDX" => [0xA2, 0xA6, NA, 0xB6, 0xAE, NA, 0xBE, NA, NA, NA, NA, NA],
        "LDY" => [0xA0, 0xA4, 0xB4, NA, 0xAC, 0xBC, NA, NA, NA, NA, NA, NA],
        "LSR" => [NA, 0x46, 0x56, NA, 0x4E, 0x5E, NA, NA, NA, NA, 0x4A, NA],
        "NOP" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xEA, NA],
        "ORA" => [0x09, 0x05, 0x15, NA, 0x0D, 0x1D, 0x19, NA, 0x01, 0x11, NA, NA],
        "PHA" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x48, NA],
        "PHP" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x08, NA],
        "PLA" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x68, NA],
        "PLP" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x28, NA],
        "ROL" => [NA, 0x26, 0x36, NA, 0x2E, 0x3E, NA, NA, NA, NA, 0x2A, NA],
        "ROR" => [NA, 0x66, 0x76, NA, 0x6E, 0x7E, NA, NA, NA, NA, 0x6A, NA],
        "RTI" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x40, NA],
        "RTS" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x60, NA],
        "SBC" => [0xE9, 0xE5, 0xF5, NA, 0xED, 0xFD, 0xF9, NA, 0xE1, 0xF1, NA, NA],
        "SEC" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x38, NA],
        "SED" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xF8, NA],
        "SEI" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x78, NA],
        "STA" => [NA, 0x85, 0x95, NA, 0x8D, 0x9D, 0x99, NA, 0x81, 0x91, NA, NA],
        "STX" => [NA, 0x86, NA, 0x96, 0x8E, NA, NA, NA, NA, NA, NA, NA],
        "STY" => [NA, 0x84, 0x94, NA, 0x8C, NA, NA, NA, NA, NA, NA, NA],
        "TAX" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xAA, NA],
        "TAY" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xA8, NA],
        "TSX" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0xBA, NA],
        "TXA" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x8A, NA],
        "TXS" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x9A, NA],
        "TYA" => [NA, NA, NA, NA, NA, NA, NA, NA, NA, NA, 0x98, NA],
        _ => return None,
    })
}

const BR_TESTS: [&str; 16] = ["BPL", "BMI", "BVC", "BVS", "BCC", "BCS", "BNE", "BEQ", "BGE", "BLT", "BGT", "BLE", "BPO", "", "BRA", ""];
const FLAG_NAMES: [&str; 16] = ["C", "Z", "I", "D", "B", "E", "V", "N", "", "", "FDC", "FIC", "DCA", "ICA", "FTL", "MMU"];

fn alu_code(m: &str) -> Option<u8> {
    Some(match m {
        "OR" => 0, "AND" => 1, "EOR" => 2, "ADD" => 3, "ADDC" => 4, "SUB" => 5, "SUBC" => 6, "CMP" => 7,
        _ => return None,
    })
}

struct Line {
    out: Vec<u8>,
    gz: bool,
}

fn width_of(sfx: &str) -> Option<(u8, bool)> {
    Some(match sfx {
        "B" => (0, false),
        "W" => (1, false),
        "H" => (2, false),
        "L" => (3, false),
        "Q" => (3, true),
        "" => (3, false),
        _ => return None,
    })
}

fn x64_prefix(v: &mut Vec<u8>, q: bool) {
    if q {
        v.extend_from_slice(&[0xB3, 0x1C]);
    }
}

/// Assemble one instruction line. Returns encoded bytes.
fn assemble_insn(ctx: &Ctx, mnem: &str, ops: &str, pc: i64) -> Result<Line, String> {
    let up = mnem.to_ascii_uppercase();
    let (base, sfx) = match up.split_once('.') {
        Some((b, s)) => (b.to_string(), s.to_string()),
        None => (up.clone(), String::new()),
    };
    let opv = split_ops(ops);
    let looks_gz = !sfx.is_empty() || ops.contains('[') || opv.iter().any(|o| reg_num(o).map_or(false, |_| {
        let u = o.trim().to_ascii_uppercase();
        u.starts_with('R') || ["G", "J", "SP", "PC", "Z", "RI"].contains(&u.as_str())
    }));
    let ev = |e: &str| ctx.eval(e, pc);

    // ---- branches
    if let Some(t) = BR_TESTS.iter().position(|&b| b == base && !b.is_empty()) {
        let target = ev(ops)?;
        if sfx == "B" {
            let code = op6502(&base).ok_or("8-bit branch not available for this condition")?[11];
            let off = target - (pc + 2);
            if ctx.pass == 2 && !(-128..=127).contains(&off) {
                return Err("branch out of range".into());
            }
            return Ok(Line { out: vec![code as u8, off as u8], gz: false });
        }
        let taken = if sfx == "N" { 0 } else { 1 };
        let disp = target - (pc + 2);
        if ctx.pass == 2 && !(-(1 << 19)..(1 << 19)).contains(&disp) {
            return Err("branch out of range".into());
        }
        let d = disp as u32 & 0xFFFFF;
        let t = t as u8;
        let b0 = 0xF3 | ((t & 3) << 2);
        let b1 = ((t >> 2) << 6) | (taken << 5) | 0x10 | ((d >> 16) as u8 & 15);
        return Ok(Line { out: vec![b0, b1, d as u8, (d >> 8) as u8], gz: true });
    }

    if base == "X64" {
        return Ok(Line { out: vec![0xB3, 0x1C], gz: true });
    }

    // ---- 6502 (when it doesn't look like GZ syntax)
    if !looks_gz {
        if let Some(tbl) = op6502(&base) {
            let o = ops.trim();
            let ou = o.to_ascii_uppercase();
            let pick = |i: usize| -> Result<u8, String> {
                if tbl[i] == NA { Err(format!("{} does not support that addressing mode", base)) } else { Ok(tbl[i] as u8) }
            };
            if o.is_empty() || ou == "A" {
                return Ok(Line { out: vec![pick(10)?], gz: false });
            }
            if let Some(i) = o.strip_prefix('#') {
                return Ok(Line { out: vec![pick(0)?, ev(i)? as u8], gz: false });
            }
            if ou.starts_with('(') {
                if ou.ends_with(",X)") {
                    let v = ev(&o[1..o.len() - 3])?;
                    return Ok(Line { out: vec![pick(8)?, v as u8], gz: false });
                }
                if ou.ends_with("),Y") {
                    let v = ev(&o[1..o.len() - 3])?;
                    return Ok(Line { out: vec![pick(9)?, v as u8], gz: false });
                }
                let v = ev(&o[1..o.len() - 1])?;
                return Ok(Line { out: vec![pick(7)?, v as u8, (v >> 8) as u8], gz: false });
            }
            let (expr, idx) = if ou.ends_with(",X") { (&o[..o.len() - 2], 1) } else if ou.ends_with(",Y") { (&o[..o.len() - 2], 2) } else { (o, 0) };
            let v = ev(expr)?;
            let zp_ok = (0..256).contains(&v) && ctx.pass == 2 || (ctx.pass == 1 && parse_num(expr).map_or(false, |n| (0..256).contains(&n)));
            let (zi, ai) = match idx { 0 => (1, 4), 1 => (2, 5), _ => (3, 6) };
            if zp_ok && tbl[zi] != NA {
                return Ok(Line { out: vec![tbl[zi] as u8, v as u8], gz: false });
            }
            return Ok(Line { out: vec![pick(ai)?, v as u8, (v >> 8) as u8], gz: false });
        }
    }

    // ---- 65GZ0xx
    let (mut w, q) = width_of(&sfx).ok_or_else(|| format!("bad width .{}", sfx))?;
    let mut out = Vec::new();
    x64_prefix(&mut out, q);
    let imm16 = |e: &str| -> Result<u16, String> { Ok(ev(e)? as u16) };
    let push_imm = |out: &mut Vec<u8>, v: u16| { out.push(v as u8); out.push((v >> 8) as u8); };

    // ALU-style source encoding: returns (mm, reg, imm)
    let alu_src = |o: &Opd| -> Result<(u8, usize, Option<u16>), String> {
        Ok(match o {
            Opd::Ind(r) => (0, *r, None),
            Opd::IndOff(r, off) => (1, *r, Some(imm16(off)?)),
            Opd::Reg(r) => (2, *r, None),
            Opd::Imm(e) => (3, 0, Some(imm16(e)?)),
            _ => return Err("autoincrement/decrement not allowed here".into()),
        })
    };
    let ls_src = |o: &Opd| -> Result<(u8, usize, Option<u16>), String> {
        Ok(match o {
            Opd::Ind(r) => (0, *r, None),
            Opd::IndOff(r, off) => (1, *r, Some(imm16(off)?)),
            Opd::PostInc(r) => (2, *r, None),
            Opd::PreDec(r) => (3, *r, None),
            _ => return Err("memory operand required".into()),
        })
    };
    let need = |n: usize| -> Result<(), String> { if opv.len() == n { Ok(()) } else { Err(format!("{} expects {} operand(s)", base, n)) } };
    let mut lane = None;

    if let Some(code) = alu_code(&base) {
        need(2)?;
        let src = parse_opd(&opv[0], &mut lane).ok_or("bad source operand")?;
        let mut dl = None;
        let Some(Opd::Reg(dst)) = parse_opd(&opv[1], &mut dl) else { return Err("destination must be a register".into()) };
        if sfx.is_empty() { if let Some(l) = dl.or(lane) { w = l } }
        let (mm, s, im) = alu_src(&src)?;
        out.push((code << 4) | (mm << 2) | 3);
        out.push(((s as u8) << 5) | ((dst as u8) << 2) | w);
        if let Some(v) = im { push_imm(&mut out, v) }
        return Ok(Line { out, gz: true });
    }
    match base.as_str() {
        "LD" | "ST" => {
            need(2)?;
            let (mo, ro) = if base == "LD" { (&opv[0], &opv[1]) } else { (&opv[1], &opv[0]) };
            let mem = parse_opd(mo, &mut lane).ok_or("bad memory operand")?;
            let mut rl = None;
            let Some(Opd::Reg(r)) = parse_opd(ro, &mut rl) else { return Err("register operand required".into()) };
            if sfx.is_empty() { if let Some(l) = rl { w = l } }
            let (mm, a, im) = ls_src(&mem)?;
            let opc = if base == "LD" { 8 } else { 9 };
            out.push((opc << 4) | (mm << 2) | 3);
            out.push(((a as u8) << 5) | ((r as u8) << 2) | w);
            if let Some(v) = im { push_imm(&mut out, v) }
        }
        "MOV" | "MOVX" => {
            need(2)?;
            let src = parse_opd(&opv[0], &mut lane).ok_or("bad source")?;
            let mut dl = None;
            let Some(Opd::Reg(d)) = parse_opd(&opv[1], &mut dl) else { return Err("destination must be a register".into()) };
            if sfx.is_empty() { if let Some(l) = dl.or(lane) { w = l } }
            let e = if base == "MOVX" { 0x08 } else { 0 };
            match src {
                Opd::Reg(s) => { out.push(0xA3 | e); out.push(((s as u8) << 5) | ((d as u8) << 2) | w); }
                Opd::Imm(x) => { out.push(0xA7 | e); out.push(((d as u8) << 2) | w); push_imm(&mut out, imm16(&x)?); }
                _ => return Err("MOV takes a register or #immediate".into()),
            }
        }
        "JSR" | "RET" | "RETI" | "TRAP" | "TRAPB" | "LCNTR" | "SCNTR" | "LMMU" | "SMMU" => {
            let wl: u8 = if sfx == "L" || sfx.is_empty() && base != "JSR" { 1 } else if sfx == "W" { 0 } else { 1 };
            match base.as_str() {
                "JSR" => {
                    need(1)?;
                    let src = parse_opd(&opv[0], &mut lane).unwrap_or(Opd::Imm(opv[0].clone()));
                    let (mm, r, im) = alu_src(&src)?;
                    out.push(0xB3 | (mm << 2));
                    out.push(((r as u8) << 5) | wl);
                    if let Some(v) = im { push_imm(&mut out, v) }
                }
                "RET" => { out.push(0xB3); out.push(0x04 | wl) }
                "RETI" => { out.push(0xB3); out.push(0x0C | wl) }
                "TRAP" | "TRAPB" => {
                    need(1)?;
                    let n = ev(&opv[0])? as u8 & 31;
                    out.push(0xB3 | ((n & 3) << 2));
                    out.push(((n >> 2) << 5) | 0x08 | if base == "TRAPB" { 2 } else { 0 } | wl);
                }
                "LCNTR" | "SCNTR" => {
                    need(1)?;
                    let mem = parse_opd(&opv[0], &mut lane).ok_or("bad operand")?;
                    let (mm, r, im) = ls_src(&mem)?;
                    out.push(0xB3 | (mm << 2));
                    out.push(((r as u8) << 5) | 0x10 | if base == "SCNTR" { 2 } else { 0 } | wl);
                    if let Some(v) = im { push_imm(&mut out, v) }
                }
                _ => {
                    need(2)?;
                    let (mo, mr) = if base == "LMMU" { (&opv[0], &opv[1]) } else { (&opv[1], &opv[0]) };
                    let mn: u8 = match mr.trim().to_ascii_uppercase().as_str() { "M0" => 0, "M1" => 1, _ => return Err("MMU register must be M0 or M1".into()) };
                    let mem = parse_opd(mo, &mut lane).ok_or("bad operand")?;
                    let (mm, r, im) = ls_src(&mem)?;
                    out.push(0xB3 | (mm << 2));
                    out.push(((r as u8) << 5) | 0x18 | if base == "SMMU" { 2 } else { 0 } | mn);
                    if let Some(v) = im { push_imm(&mut out, v) }
                }
            }
        }
        "SFLAG" | "CFLAG" => {
            need(1)?;
            let f = opv[0].trim().to_ascii_uppercase();
            let k = FLAG_NAMES.iter().position(|&n| n == f && !n.is_empty()).map(|p| p as u8).map_or_else(|| ev(&f).map(|v| v as u8 & 15), Ok)?;
            let set = if base == "SFLAG" { 0x08 } else { 0 };
            out.push(0xB3 | set | ((k & 1) << 2));
            out.push(((k >> 1) << 5) | 0x14);
        }
        "SHL" | "SHLC" | "SHR" | "SHRC" => {
            let (src_s, cnt) = if opv.len() == 2 { (opv[0].clone(), ev(&opv[1])?) } else if opv.len() == 1 { (opv[0].clone(), 1) } else { return Err("SHL src,count".into()) };
            if !(1..=4).contains(&cnt) { return Err("shift count must be 1-4".into()) }
            let src = parse_opd(&src_s, &mut lane).ok_or("bad operand")?;
            if sfx.is_empty() { if let Some(l) = lane { w = l } }
            let (mm, r, im) = alu_src(&src)?;
            if mm == 3 { return Err("cannot shift an immediate".into()) }
            let opc = if base.starts_with("SHL") { 0xC } else { 0xD };
            let c = if base.ends_with('C') { 0x10 } else { 0 };
            out.push((opc << 4) | (mm << 2) | 3);
            out.push(((r as u8) << 5) | c | (((cnt & 3) as u8) << 2) | w);
            if let Some(v) = im { push_imm(&mut out, v) }
        }
        "INC" | "DEC" | "SWAP" | "MIRROR" | "BIT" | "MUL" | "DIV" => {
            need(1)?;
            let sub = match base.as_str() { "INC" => 0, "DEC" => 1, "SWAP" => 2, "MIRROR" => 3, "BIT" => 4, "MUL" => 6, _ => 7 };
            let src = parse_opd(&opv[0], &mut lane).ok_or("bad operand")?;
            if sfx.is_empty() { if let Some(l) = lane { w = l } }
            let (mm, r, im) = alu_src(&src)?;
            if mm == 3 && sub < 6 { return Err("immediate not allowed here".into()) }
            out.push(0xE3 | (mm << 2));
            out.push(((r as u8) << 5) | (sub << 2) | w);
            if let Some(v) = im { push_imm(&mut out, v) }
        }
        "MOVL" => {
            need(3)?;
            let imm = opv[0].trim().strip_prefix('#').ok_or("MOVL #imm16,Rn,lane")?;
            let (r, _) = reg_num(&opv[1]).ok_or("register required")?;
            let l = ev(&opv[2])? as u8 & 3;
            out.clear();
            out.push(0xEF);
            out.push(((r as u8) << 5) | (5 << 2) | l);
            push_imm(&mut out, imm16(imm)?);
        }
        _ => return Err(format!("unknown instruction {}", mnem)),
    }
    Ok(Line { out, gz: true })
}

pub fn assemble(src: &str, default_org: u32) -> AsmResult {
    let mut labels: HashMap<String, i64> = HashMap::new();
    let mut res = AsmResult { chunks: vec![], errors: vec![], labels: HashMap::new(), uses_gz: false, start: None };
    for pass in 1..=2u8 {
        let mut pc = default_org as i64;
        let mut chunks: Vec<(u32, Vec<u8>)> = vec![(pc as u32, vec![])];
        let mut errors = Vec::new();
        let mut uses_gz = false;
        let mut start = None;
        for (ln, raw) in src.lines().enumerate() {
            // strip comments (not inside quotes)
            let mut line = String::new();
            let mut q = false;
            for ch in raw.chars() {
                if ch == '"' { q = !q }
                if !q && (ch == ';' || ch == '\\') { break }
                line.push(ch);
            }
            let mut l = line.trim().to_string();
            if l.is_empty() {
                continue;
            }
            // labels
            loop {
                if let Some(rest) = l.strip_prefix('.') {
                    let n = rest.split_whitespace().next().unwrap_or("").to_string();
                    if pass == 1 { labels.insert(n.to_ascii_lowercase(), pc); }
                    l = rest[n.len()..].trim().to_string();
                } else if let Some(k) = l.find(':') {
                    let n = l[..k].trim();
                    if !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_') {
                        if pass == 1 { labels.insert(n.to_ascii_lowercase(), pc); }
                        l = l[k + 1..].trim().to_string();
                        continue;
                    }
                    break;
                } else {
                    break;
                }
                if !l.starts_with('.') { break }
            }
            if l.is_empty() {
                continue;
            }
            let ctx = Ctx { labels: &labels, pass };
            let (mnem, rest) = match l.find(char::is_whitespace) {
                Some(k) => (l[..k].to_string(), l[k..].trim().to_string()),
                None => (l.clone(), String::new()),
            };
            // constant definition
            if rest.starts_with('=') {
                match ctx.eval(&rest[1..], pc) {
                    Ok(v) => { labels.insert(mnem.to_ascii_lowercase(), v); }
                    Err(e) => if pass == 2 { errors.push(format!("line {}: {}", ln + 1, e)) },
                }
                continue;
            }
            let mu = mnem.to_ascii_uppercase();
            let mut bytes: Vec<u8> = Vec::new();
            let r: Result<(), String> = (|| {
                match mu.as_str() {
                    "ORG" => {
                        pc = ctx.eval(&rest, pc)?;
                        chunks.push((pc as u32, vec![]));
                        if start.is_none() { start = Some(pc as u32) }
                    }
                    "EQUB" | "EQUW" | "EQUD" | "EQUQ" => {
                        let n = match mu.as_str() { "EQUB" => 1, "EQUW" => 2, "EQUD" => 4, _ => 8 };
                        for e in split_ops(&rest) {
                            let v = ctx.eval(&e, pc)?;
                            for i in 0..n { bytes.push((v >> (8 * i)) as u8) }
                        }
                    }
                    "EQUS" => {
                        for part in split_ops(&rest) {
                            if part.starts_with('"') {
                                bytes.extend(part.trim_matches('"').bytes());
                            } else {
                                bytes.push(ctx.eval(&part, pc)? as u8);
                            }
                        }
                    }
                    "ALIGN" => {
                        let a = ctx.eval(&rest, pc)?.max(1);
                        while (pc + bytes.len() as i64) % a != 0 { bytes.push(0) }
                    }
                    _ => {
                        let line = assemble_insn(&ctx, &mnem, &rest, pc)?;
                        uses_gz |= line.gz;
                        bytes = line.out;
                    }
                }
                Ok(())
            })();
            if let Err(e) = r {
                if pass == 2 { errors.push(format!("line {}: {}", ln + 1, e)) }
                continue;
            }
            if start.is_none() && !bytes.is_empty() { start = Some(pc as u32) }
            chunks.last_mut().unwrap().1.extend_from_slice(&bytes);
            pc += bytes.len() as i64;
        }
        if pass == 2 {
            res.chunks = chunks.into_iter().filter(|c| !c.1.is_empty()).collect();
            res.errors = errors;
            res.uses_gz = uses_gz;
            res.start = start;
        }
    }
    res.labels = labels;
    res
}
