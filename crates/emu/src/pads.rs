//! What is plugged into the two ports: joypads, mice, and the adapter for
//! five joypads. A port has two lines, on each of which a device gives a bit
//! with every read, the first after the strobe of $4016.

/// What a mouse did since a program last asked, and the buttons held.
#[derive(Clone, Debug, Default)]
pub struct Mouse {
    pub right: i32,
    pub down: i32,
    /// 1: the left one, 2: the right one.
    pub buttons: u8,
    /// 0 to 2; a program sets it (only reported: `right` and `down` are what
    /// it is told).
    pub speed: u8,
}

/// The state of the ports' lines.
#[derive(Clone, Debug, Default)]
pub struct Lines {
    strobe: bool,
    /// By port and line; the next bit is the highest.
    next: [[u32; 2]; 2],
    /// The second pair of an adapter's lines, in port 2.
    low: [u32; 2],
}

/// The devices.
#[derive(Clone, Debug, Default)]
pub struct Devices {
    /// The buttons held on each pad, in $4218 order (B Y Select Start Up
    /// Down Left Right A X L R, from bit 15 down): port 1 and port 2, and what
    /// is on their second lines.
    pub pads: [u16; 4],
    /// The fourth and fifth joypad: there is an adapter in port 2, with the
    /// second and third in `pads[1]` and `pads[3]`.
    pub five: Option<[u16; 2]>,
    pub mice: [Option<Mouse>; 2],
}

/// Upwards and to the left have the highest bit set.
fn motion(v: &mut i32) -> u32 {
    let n = std::mem::take(v);
    n.unsigned_abs().min(127) | if n < 0 { 0x80 } else { 0 }
}

impl Lines {
    fn latch(&mut self, d: &mut Devices) {
        // A pad says 1 after its 16 bits.
        let pad = |buttons: u16| (buttons as u32) << 16 | 0xffff;
        for port in 0..2 {
            self.next[port] = [pad(d.pads[port]), (d.pads[port + 2] as u32) << 16];
            if let Some(m) = &mut d.mice[port] {
                let report = (m.buttons as u32 & 3) << 6 | (m.speed as u32) << 4 | 1;
                self.next[port][0] = report << 16 | motion(&mut m.down) << 8 | motion(&mut m.right);
            }
        }
        if let Some([fourth, fifth]) = d.five {
            self.next[1][1] = pad(d.pads[3]);
            self.low = [pad(fourth), pad(fifth)];
        }
    }

    fn pair(&mut self, d: &Devices, port: usize, wrio: u8) -> &mut [u32; 2] {
        if port == 1 && d.five.is_some() && wrio & 0x80 == 0 {
            &mut self.low
        } else {
            &mut self.next[port]
        }
    }

    /// A write to $4016.
    pub fn write(&mut self, d: &mut Devices, v: u8) {
        let strobe = v & 1 != 0;
        if self.strobe && !strobe {
            self.latch(d);
        }
        self.strobe = strobe;
    }

    /// The lowest two bits of $4016 or $4017.
    pub fn read(&mut self, d: &mut Devices, port: usize, wrio: u8) -> u8 {
        if self.strobe {
            // The adapter says that it is there; a mouse goes to its next speed.
            if let Some(m) = &mut d.mice[port] {
                m.speed = (m.speed + 1) % 3;
                return 0;
            }
            return (d.pads[port] >> 15) as u8 | ((port == 1 && d.five.is_some()) as u8) << 1;
        }
        let pair = self.pair(d, port, wrio);
        let bits = pair[0] >> 31 | (pair[1] >> 31) << 1;
        *pair = [pair[0] << 1 | 1, pair[1] << 1 | 1];
        bits as u8
    }

    /// What the console reads by itself: $4218 to $421f.
    pub fn read_all(&mut self, d: &mut Devices, wrio: u8) -> [u16; 4] {
        self.latch(d);
        let mut out = [0; 4];
        for port in 0..2 {
            let pair = self.pair(d, port, wrio);
            (out[port], out[port + 2]) = ((pair[0] >> 16) as u16, (pair[1] >> 16) as u16);
            *pair = [pair[0] << 16 | 0xffff, pair[1] << 16 | 0xffff];
        }
        out
    }
}
