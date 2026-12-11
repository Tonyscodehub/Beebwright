//! MOS 6522 VIA (timers, interrupt flags, ports). Port side effects handled by the bus.

#[derive(Clone)]
pub struct Via {
    pub ora: u8,
    pub orb: u8,
    pub ddra: u8,
    pub ddrb: u8,
    pub t1c: i32,
    pub t1l: u16,
    pub t2c: i32,
    pub t2l_lo: u8,
    pub t1_fired: bool,
    pub t2_fired: bool,
    pub sr: u8,
    pub acr: u8,
    pub pcr: u8,
    pub ifr: u8,
    pub ier: u8,
    half: u32,
}

pub const INT_CA2: u8 = 0x01;
pub const INT_CA1: u8 = 0x02;
pub const INT_SR: u8 = 0x04;
pub const INT_CB2: u8 = 0x08;
pub const INT_CB1: u8 = 0x10;
pub const INT_T2: u8 = 0x20;
pub const INT_T1: u8 = 0x40;

impl Default for Via {
    fn default() -> Self {
        Via {
            ora: 0, orb: 0, ddra: 0, ddrb: 0,
            t1c: 0xFFFF, t1l: 0xFFFF, t2c: 0xFFFF, t2l_lo: 0xFF,
            t1_fired: true, t2_fired: true,
            sr: 0, acr: 0, pcr: 0, ifr: 0, ier: 0, half: 0,
        }
    }
}

impl Via {
    pub fn irq(&self) -> bool {
        self.ifr & self.ier & 0x7F != 0
    }
    pub fn set_flag(&mut self, f: u8) {
        self.ifr |= f;
    }
    /// advance by 2MHz cycles
    pub fn tick(&mut self, cycles2: u32) {
        self.half += cycles2;
        let n = (self.half / 2) as i32;
        self.half %= 2;
        if n == 0 {
            return;
        }
        self.t1c -= n;
        while self.t1c < -1 {
            self.t1c += self.t1l as i32 + 2;
            if self.acr & 0x40 != 0 || !self.t1_fired {
                self.ifr |= INT_T1;
                self.t1_fired = true;
            }
        }
        if self.acr & 0x20 == 0 {
            self.t2c -= n;
            while self.t2c < -1 {
                self.t2c += 0x10000;
                if !self.t2_fired {
                    self.ifr |= INT_T2;
                    self.t2_fired = true;
                }
            }
        }
    }
    /// reads of registers other than port A/B (handled by bus with input values)
    pub fn read(&mut self, reg: u8, pa_in: u8, pb_in: u8) -> u8 {
        match reg & 15 {
            0 => {
                self.ifr &= !(INT_CB1 | INT_CB2);
                (self.orb & self.ddrb) | (pb_in & !self.ddrb)
            }
            1 => {
                self.ifr &= !(INT_CA1 | INT_CA2);
                pa_in
            }
            15 => pa_in,
            2 => self.ddrb,
            3 => self.ddra,
            4 => {
                self.ifr &= !INT_T1;
                self.t1c as u16 as u8
            }
            5 => (self.t1c as u16 >> 8) as u8,
            6 => self.t1l as u8,
            7 => (self.t1l >> 8) as u8,
            8 => {
                self.ifr &= !INT_T2;
                self.t2c as u16 as u8
            }
            9 => (self.t2c as u16 >> 8) as u8,
            10 => self.sr,
            11 => self.acr,
            12 => self.pcr,
            13 => {
                let mut v = self.ifr & 0x7F;
                if self.irq() { v |= 0x80; }
                v
            }
            14 => self.ier | 0x80,
            _ => 0xFF,
        }
    }
    pub fn write(&mut self, reg: u8, v: u8) {
        match reg & 15 {
            0 => { self.orb = v; self.ifr &= !(INT_CB1 | INT_CB2); }
            1 => { self.ora = v; self.ifr &= !(INT_CA1 | INT_CA2); }
            15 => self.ora = v,
            2 => self.ddrb = v,
            3 => self.ddra = v,
            4 | 6 => self.t1l = (self.t1l & 0xFF00) | v as u16,
            5 => {
                self.t1l = (self.t1l & 0x00FF) | ((v as u16) << 8);
                self.t1c = self.t1l as i32 + 1;
                self.ifr &= !INT_T1;
                self.t1_fired = false;
            }
            7 => { self.t1l = (self.t1l & 0x00FF) | ((v as u16) << 8); self.ifr &= !INT_T1; }
            8 => self.t2l_lo = v,
            9 => {
                self.t2c = (self.t2l_lo as i32 | ((v as i32) << 8)) + 1;
                self.ifr &= !INT_T2;
                self.t2_fired = false;
            }
            10 => { self.sr = v; }
            11 => self.acr = v,
            12 => self.pcr = v,
            13 => self.ifr &= !(v & 0x7F),
            14 => {
                if v & 0x80 != 0 { self.ier |= v & 0x7F } else { self.ier &= !(v & 0x7F) }
            }
            _ => {}
        }
    }
}
