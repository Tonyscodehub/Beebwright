//! Acorn DFS disc images (.ssd single-sided, .dsd double-sided interleaved).

use std::path::PathBuf;

pub const SECTORS_PER_TRACK: usize = 10;
pub const SECTOR: usize = 256;

#[derive(Clone, Debug)]
pub struct CatEntry {
    pub name: String,
    pub dir: char,
    pub locked: bool,
    pub load: u32,
    pub exec: u32,
    pub len: u32,
    pub start: u16,
}

pub struct DiscImage {
    pub path: Option<PathBuf>,
    pub data: Vec<u8>,
    pub dsd: bool,
    pub dirty: bool,
}

fn ext18(lo16: u32, hi2: u32) -> u32 {
    let v = lo16 | (hi2 << 16);
    if hi2 == 3 { v | 0xFFFC_0000 } else { v }
}

impl DiscImage {
    pub fn new(path: Option<PathBuf>, data: Vec<u8>) -> Self {
        let dsd = path
            .as_ref()
            .and_then(|p| p.extension())
            .map(|e| e.to_string_lossy().eq_ignore_ascii_case("dsd"))
            .unwrap_or(false);
        let mut d = DiscImage { path, data, dsd, dirty: false };
        let min = if d.dsd { 2 * 80 * 2560 } else { 80 * 2560 };
        if d.data.len() < min {
            d.data.resize(min, 0);
        }
        d
    }

    pub fn blank(path: PathBuf) -> Self {
        let mut d = DiscImage::new(Some(path), vec![]);
        // 80 track, 800 sectors
        d.data[0x107] = (800 & 0xFF) as u8;
        d.data[0x106] = ((800 >> 8) & 3) as u8;
        d.dirty = true;
        d
    }

    pub fn sides(&self) -> usize {
        if self.dsd { 2 } else { 1 }
    }

    /// Byte offset of a sector for a DFS drive number (0 = side 0, 2 = side 1)
    pub fn offset(&self, drive: u8, track: usize, sector: usize) -> Option<usize> {
        let side = match drive & 3 {
            0 => 0,
            2 if self.dsd => 1,
            _ => return None,
        };
        if sector >= SECTORS_PER_TRACK || track >= 80 {
            return None;
        }
        let o = if self.dsd {
            ((track * 2 + side) * SECTORS_PER_TRACK + sector) * SECTOR
        } else {
            (track * SECTORS_PER_TRACK + sector) * SECTOR
        };
        if o + SECTOR <= self.data.len() { Some(o) } else { None }
    }

    /// Offset of logical sector n on a side
    pub fn lsec(&self, drive: u8, n: usize) -> Option<usize> {
        self.offset(drive, n / SECTORS_PER_TRACK, n % SECTORS_PER_TRACK)
    }

    pub fn title(&self, drive: u8) -> String {
        let (Some(s0), Some(s1)) = (self.lsec(drive, 0), self.lsec(drive, 1)) else { return String::new() };
        let mut t: Vec<u8> = self.data[s0..s0 + 8].to_vec();
        t.extend_from_slice(&self.data[s1..s1 + 4]);
        String::from_utf8_lossy(&t).trim_end_matches(|c| c == '\0' || c == ' ').to_string()
    }
    pub fn boot_opt(&self, drive: u8) -> u8 {
        self.lsec(drive, 1).map(|s| (self.data[s + 6] >> 4) & 3).unwrap_or(0)
    }
    pub fn set_boot_opt(&mut self, drive: u8, v: u8) {
        if let Some(s) = self.lsec(drive, 1) {
            self.data[s + 6] = (self.data[s + 6] & 0xCF) | ((v & 3) << 4);
            self.dirty = true;
        }
    }
    pub fn cycle(&self, drive: u8) -> u8 {
        self.lsec(drive, 1).map(|s| self.data[s + 4]).unwrap_or(0)
    }
    pub fn total_sectors(&self, drive: u8) -> usize {
        self.lsec(drive, 1)
            .map(|s| (((self.data[s + 6] & 3) as usize) << 8) | self.data[s + 7] as usize)
            .filter(|&n| n > 0)
            .unwrap_or(800)
    }

    pub fn catalogue(&self, drive: u8) -> Vec<CatEntry> {
        let (Some(s0), Some(s1)) = (self.lsec(drive, 0), self.lsec(drive, 1)) else { return vec![] };
        let n = (self.data[s1 + 5] as usize / 8).min(31);
        let mut v = Vec::new();
        for i in 0..n {
            let e0 = s0 + 8 + i * 8;
            let e1 = s1 + 8 + i * 8;
            let name: String = self.data[e0..e0 + 7]
                .iter()
                .map(|&c| (c & 0x7F) as char)
                .collect::<String>()
                .trim_end()
                .to_string();
            let dirb = self.data[e0 + 7];
            let mixed = self.data[e1 + 6] as u32;
            let load = ext18(self.data[e1] as u32 | ((self.data[e1 + 1] as u32) << 8), (mixed >> 2) & 3);
            let exec = ext18(self.data[e1 + 2] as u32 | ((self.data[e1 + 3] as u32) << 8), (mixed >> 6) & 3);
            let len = self.data[e1 + 4] as u32 | ((self.data[e1 + 5] as u32) << 8) | (((mixed >> 4) & 3) << 16);
            let start = (self.data[e1 + 7] as u16) | (((mixed & 3) as u16) << 8);
            v.push(CatEntry { name, dir: (dirb & 0x7F) as char, locked: dirb & 0x80 != 0, load, exec, len, start });
        }
        v
    }

    pub fn read_file(&self, drive: u8, e: &CatEntry) -> Vec<u8> {
        let mut out = Vec::with_capacity(e.len as usize);
        let mut remaining = e.len as usize;
        let mut s = e.start as usize;
        while remaining > 0 {
            let Some(o) = self.lsec(drive, s) else { break };
            let n = remaining.min(SECTOR);
            out.extend_from_slice(&self.data[o..o + n]);
            remaining -= n;
            s += 1;
        }
        out
    }

    fn write_catalogue(&mut self, drive: u8, title: &str, cycle: u8, boot: u8, total: usize, entries: &[CatEntry]) {
        let (Some(s0), Some(s1)) = (self.lsec(drive, 0), self.lsec(drive, 1)) else { return };
        let tb = title.as_bytes();
        for i in 0..8 {
            self.data[s0 + i] = *tb.get(i).unwrap_or(&0);
        }
        for i in 0..4 {
            self.data[s1 + i] = *tb.get(8 + i).unwrap_or(&0);
        }
        self.data[s1 + 4] = cycle;
        self.data[s1 + 5] = (entries.len() * 8) as u8;
        self.data[s1 + 6] = ((boot & 3) << 4) | ((total >> 8) & 3) as u8;
        self.data[s1 + 7] = total as u8;
        for (i, e) in entries.iter().enumerate() {
            let e0 = s0 + 8 + i * 8;
            let e1 = s1 + 8 + i * 8;
            let nb = e.name.as_bytes();
            for k in 0..7 {
                self.data[e0 + k] = *nb.get(k).unwrap_or(&b' ');
            }
            self.data[e0 + 7] = (e.dir as u8) | if e.locked { 0x80 } else { 0 };
            let hi = |v: u32| -> u32 { if v & 0xFFFF_0000 == 0xFFFF_0000 { 3 } else { (v >> 16) & 3 } };
            self.data[e1] = e.load as u8;
            self.data[e1 + 1] = (e.load >> 8) as u8;
            self.data[e1 + 2] = e.exec as u8;
            self.data[e1 + 3] = (e.exec >> 8) as u8;
            self.data[e1 + 4] = e.len as u8;
            self.data[e1 + 5] = (e.len >> 8) as u8;
            self.data[e1 + 6] = ((hi(e.exec) << 6) | (((e.len >> 16) & 3) << 4) | (hi(e.load) << 2) | ((e.start as u32 >> 8) & 3)) as u8;
            self.data[e1 + 7] = e.start as u8;
        }
        for i in entries.len()..31 {
            for k in 0..8 {
                self.data[s0 + 8 + i * 8 + k] = 0;
                self.data[s1 + 8 + i * 8 + k] = 0;
            }
        }
        self.dirty = true;
    }

    pub fn delete(&mut self, drive: u8, dir: char, name: &str) -> bool {
        let mut cat = self.catalogue(drive);
        let before = cat.len();
        cat.retain(|e| !(e.dir.eq_ignore_ascii_case(&dir) && e.name.eq_ignore_ascii_case(name)));
        if cat.len() == before {
            return false;
        }
        let (t, c, b, tot) = (self.title(drive), self.cycle(drive).wrapping_add(1), self.boot_opt(drive), self.total_sectors(drive));
        self.write_catalogue(drive, &t, c, b, tot, &cat);
        true
    }

    /// Save (replacing any existing file of the same name). Returns false if disc full.
    pub fn save(&mut self, drive: u8, dir: char, name: &str, load: u32, exec: u32, bytes: &[u8]) -> Result<(), &'static str> {
        if let Some(e) = self.catalogue(drive).iter().find(|e| e.dir.eq_ignore_ascii_case(&dir) && e.name.eq_ignore_ascii_case(name)) {
            if e.locked {
                return Err("Locked");
            }
        }
        self.delete(drive, dir, name);
        let mut cat = self.catalogue(drive);
        if cat.len() >= 31 {
            return Err("Cat full");
        }
        let total = self.total_sectors(drive);
        let need = bytes.len().div_ceil(SECTOR).max(0);
        // find a gap: catalogue is ordered by descending start sector
        let mut used: Vec<(usize, usize)> = cat.iter().map(|e| (e.start as usize, (e.len as usize).div_ceil(SECTOR))).collect();
        used.sort();
        let mut pos = 2usize;
        for (s, n) in &used {
            if *s >= pos + need {
                break;
            }
            pos = pos.max(s + n);
        }
        if pos + need > total {
            return Err("Disc full");
        }
        for (i, chunk) in bytes.chunks(SECTOR).enumerate() {
            let Some(o) = self.lsec(drive, pos + i) else { return Err("Disc full") };
            self.data[o..o + chunk.len()].copy_from_slice(chunk);
        }
        cat.push(CatEntry { name: name.to_string(), dir, locked: false, load, exec, len: bytes.len() as u32, start: pos as u16 });
        cat.sort_by(|a, b| b.start.cmp(&a.start));
        let (t, c, b) = (self.title(drive), self.cycle(drive).wrapping_add(1), self.boot_opt(drive));
        self.write_catalogue(drive, &t, c, b, total, &cat);
        Ok(())
    }

    pub fn flush(&mut self) {
        if self.dirty {
            if let Some(p) = &self.path {
                let _ = std::fs::write(p, &self.data);
            }
            self.dirty = false;
        }
    }
}
