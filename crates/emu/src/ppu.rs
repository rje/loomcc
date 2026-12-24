//! The picture processor: video memory, registers and a scanline renderer.
//! Not modelled: the exact dot at which mid-line register writes act, sprite
//! overflow flags' timing, interlace, and the doubled width of modes 5 and 6
//! (the odd columns are drawn).

pub const WIDTH: usize = 256;

#[derive(Clone, Copy, Default)]
struct Bg {
    map: u16,
    size: u8,
    tiles: u16,
    big: bool,
    h: u16,
    v: u16,
}

pub struct Ppu {
    pub vram: Vec<u16>,
    /// Writes to video memory outside blanking, which a console ignores.
    pub lost_writes: u64,
    pub cgram: [u16; 256],
    pub oam: [u8; 544],
    /// 15-bit colours, `WIDTH` per line, brightness applied.
    pub frame: Vec<u16>,
    /// The last value written to each register $2100-$2133.
    pub regs: [u8; 0x34],
    pal: bool,
    vaddr: u16,
    vlatch: u16,
    caddr: u8,
    clatch: Option<u8>,
    cread: bool,
    oaddr: u16,
    olatch: u8,
    bg: [Bg; 4],
    bg_old: u8,
    bgh_old: u8,
    m7: [i16; 4],
    m7h: i16,
    m7v: i16,
    m7c: [i16; 2],
    m7_old: u8,
    fixed: u16,
    hlatch: u16,
    vlatch_pos: u16,
    hflip: bool,
    vflip: bool,
    latched: bool,
}

/// One layer's pixels on a line: colour (0x8000 set when opaque), priority
/// and, for sprites, whether colour math applies.
type Row = [(u16, u8); WIDTH];
const OPAQUE: u16 = 0x8000;
/// In a sprite pixel: palettes 0-3 take no part in colour math.
const NO_MATH: u8 = 0x80;

impl Ppu {
    pub fn new(pal: bool) -> Ppu {
        Ppu {
            vram: vec![0; 0x8000],
            lost_writes: 0,
            cgram: [0; 256],
            oam: [0; 544],
            frame: vec![0; WIDTH * 239],
            regs: [0; 0x34],
            pal,
            vaddr: 0,
            vlatch: 0,
            caddr: 0,
            clatch: None,
            cread: false,
            oaddr: 0,
            olatch: 0,
            bg: [Bg::default(); 4],
            bg_old: 0,
            bgh_old: 0,
            m7: [0; 4],
            m7h: 0,
            m7v: 0,
            m7c: [0; 2],
            m7_old: 0,
            fixed: 0,
            hlatch: 0,
            vlatch_pos: 0,
            hflip: false,
            vflip: false,
            latched: false,
        }
    }

    pub fn overscan(&self) -> bool {
        self.regs[0x33] & 4 != 0
    }
    pub fn height(&self) -> usize {
        if self.overscan() {
            239
        } else {
            224
        }
    }
    fn forced_blank(&self) -> bool {
        self.regs[0] & 0x80 != 0
    }

    pub(crate) fn start_vblank(&mut self) {
        if !self.forced_blank() {
            self.reload_oam();
        }
    }
    pub(crate) fn start_frame(&mut self) {}

    pub(crate) fn latch(&mut self, h: u32, v: u32) {
        self.hlatch = (h / 4) as u16;
        self.vlatch_pos = v as u16;
        self.latched = true;
    }

    fn reload_oam(&mut self) {
        self.oaddr = (self.regs[2] as u16 | (self.regs[3] as u16 & 1) << 8) << 1;
    }

    fn vmap(&self) -> usize {
        let a = self.vaddr;
        let r = match self.regs[0x15] >> 2 & 3 {
            0 => a,
            1 => a & 0xff00 | (a & 0x1f) << 3 | a >> 5 & 7,
            2 => a & 0xfe00 | (a & 0x3f) << 3 | a >> 6 & 7,
            _ => a & 0xfc00 | (a & 0x7f) << 3 | a >> 7 & 7,
        };
        r as usize & 0x7fff
    }
    fn vstep(&mut self) {
        self.vaddr = self.vaddr.wrapping_add([1, 32, 128, 128][self.regs[0x15] as usize & 3]);
    }

    pub(crate) fn write(&mut self, r: u8, v: u8, vblank: bool) {
        self.regs[r as usize] = v;
        let vram_ok = vblank || self.forced_blank();
        match r {
            0x02 | 0x03 => self.reload_oam(),
            0x04 => {
                let a = self.oaddr as usize & 0x3ff;
                if a >= 0x200 {
                    self.oam[0x200 | a & 0x1f] = v;
                } else if a & 1 == 0 {
                    self.olatch = v;
                } else {
                    self.oam[a - 1] = self.olatch;
                    self.oam[a] = v;
                }
                self.oaddr = (self.oaddr + 1) & 0x3ff;
            }
            0x05 => {
                for i in 0..4 {
                    self.bg[i].big = v & 0x10 << i != 0;
                }
            }
            0x07..=0x0a => {
                let b = &mut self.bg[r as usize - 7];
                b.map = (v as u16 & 0x7c) << 8;
                b.size = v & 3;
            }
            0x0b | 0x0c => {
                let i = (r as usize - 0x0b) * 2;
                self.bg[i].tiles = (v as u16 & 0x07) << 12;
                self.bg[i + 1].tiles = (v as u16 & 0x70) << 8;
            }
            0x0d..=0x14 => {
                let i = (r as usize - 0x0d) / 2;
                if r == 0x0d {
                    self.m7h = sign13((v as u16) << 8 | self.m7_old as u16);
                }
                if r == 0x0e {
                    self.m7v = sign13((v as u16) << 8 | self.m7_old as u16);
                }
                if r <= 0x0e {
                    self.m7_old = v;
                }
                if r & 1 == 1 {
                    self.bg[i].h = ((v as u16) << 8 | (self.bg_old & !7) as u16 | (self.bgh_old & 7) as u16) & 0x3ff;
                    self.bgh_old = v;
                } else {
                    self.bg[i].v = ((v as u16) << 8 | self.bg_old as u16) & 0x3ff;
                }
                self.bg_old = v;
            }
            0x16 | 0x17 => {
                self.vaddr = self.regs[0x16] as u16 | (self.regs[0x17] as u16) << 8;
                self.vlatch = self.vram[self.vmap()];
            }
            0x18 | 0x19 => {
                let hi = r == 0x19;
                self.lost_writes += !vram_ok as u64;
                if vram_ok {
                    let a = self.vmap();
                    let w = &mut self.vram[a];
                    *w = if hi { *w & 0xff | (v as u16) << 8 } else { *w & 0xff00 | v as u16 };
                }
                if hi == (self.regs[0x15] & 0x80 != 0) {
                    self.vstep();
                }
            }
            0x1b..=0x1e => {
                self.m7[r as usize - 0x1b] = ((v as u16) << 8 | self.m7_old as u16) as i16;
                self.m7_old = v;
            }
            0x1f | 0x20 => {
                self.m7c[r as usize - 0x1f] = sign13((v as u16) << 8 | self.m7_old as u16);
                self.m7_old = v;
            }
            0x21 => {
                self.caddr = v;
                self.clatch = None;
                self.cread = false;
            }
            0x22 => match self.clatch.take() {
                None => self.clatch = Some(v),
                Some(lo) => {
                    self.cgram[self.caddr as usize] = lo as u16 | (v as u16 & 0x7f) << 8;
                    self.caddr = self.caddr.wrapping_add(1);
                }
            },
            0x32 => {
                let c = v as u16 & 0x1f;
                for (bit, sh) in [(0x20, 0), (0x40, 5), (0x80, 10)] {
                    if v & bit != 0 {
                        self.fixed = self.fixed & !(0x1f << sh) | c << sh;
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn read(&mut self, r: u8, h: u32, v: u32, can_latch: bool) -> Option<u8> {
        Some(match r {
            0x34..=0x36 => {
                let p = self.m7[0] as i32 * (self.m7[1] >> 8) as i32;
                (p >> (8 * (r - 0x34))) as u8
            }
            0x37 => {
                if can_latch {
                    self.latch(h, v);
                }
                return None;
            }
            0x38 => {
                let a = self.oaddr as usize & 0x3ff;
                self.oaddr = (self.oaddr + 1) & 0x3ff;
                self.oam[if a >= 0x200 { 0x200 | a & 0x1f } else { a }]
            }
            0x39 | 0x3a => {
                let hi = r == 0x3a;
                let b = (if hi { self.vlatch >> 8 } else { self.vlatch }) as u8;
                if hi == (self.regs[0x15] & 0x80 != 0) {
                    self.vlatch = self.vram[self.vmap()];
                    self.vstep();
                }
                b
            }
            0x3b => {
                let c = self.cgram[self.caddr as usize];
                self.cread = !self.cread;
                if self.cread {
                    c as u8
                } else {
                    self.caddr = self.caddr.wrapping_add(1);
                    (c >> 8) as u8
                }
            }
            0x3c => {
                self.hflip = !self.hflip;
                (if self.hflip { self.hlatch } else { self.hlatch >> 8 & 1 }) as u8
            }
            0x3d => {
                self.vflip = !self.vflip;
                (if self.vflip { self.vlatch_pos } else { self.vlatch_pos >> 8 & 1 }) as u8
            }
            0x3e => 0x01,
            0x3f => {
                self.hflip = false;
                self.vflip = false;
                let l = std::mem::take(&mut self.latched);
                (l as u8) << 6 | (self.pal as u8) << 4 | 0x03
            }
            _ => return None,
        })
    }

    // ---- rendering ----

    pub(crate) fn render_line(&mut self, line: u32) {
        let y = line as usize - 1;
        if y >= self.height() {
            return;
        }
        if self.forced_blank() {
            self.frame[y * WIDTH..][..WIDTH].fill(0);
            return;
        }
        let mode = self.regs[5] & 7;
        let mut rows: [Row; 5] = [[(0, 0); WIDTH]; 5];
        let enabled = self.regs[0x2c] | self.regs[0x2d];
        let bpp: &[u8] = match mode {
            0 => &[2, 2, 2, 2],
            1 => &[4, 4, 2],
            2 => &[4, 4],
            3 => &[8, 4],
            4 => &[8, 2],
            5 => &[4, 2],
            6 => &[4],
            _ => &[],
        };
        for (i, &bits) in bpp.iter().enumerate() {
            if enabled & 1 << i != 0 {
                self.render_bg(i, bits, mode, line, &mut rows[i]);
            }
        }
        if mode == 7 && enabled & 3 != 0 {
            let (a, b) = rows.split_at_mut(1);
            self.render_mode7(line, &mut a[0], &mut b[0]);
        }
        if enabled & 0x10 != 0 {
            self.render_sprites(y as i32, &mut rows[4]);
        }
        // (layer, priority), front to back; layer 4 is sprites.
        let order: &[(usize, u8)] = match mode {
            0 => &[(4, 3), (0, 1), (1, 1), (4, 2), (0, 0), (1, 0), (4, 1), (2, 1), (3, 1), (4, 0), (2, 0), (3, 0)],
            1 if self.regs[5] & 8 != 0 => &[(2, 1), (4, 3), (0, 1), (1, 1), (4, 2), (0, 0), (1, 0), (4, 1), (4, 0), (2, 0)],
            1 => &[(4, 3), (0, 1), (1, 1), (4, 2), (0, 0), (1, 0), (4, 1), (2, 1), (4, 0), (2, 0)],
            7 => &[(4, 3), (4, 2), (1, 1), (4, 1), (0, 0), (4, 0), (1, 0)],
            _ => &[(4, 3), (0, 1), (4, 2), (1, 1), (4, 1), (0, 0), (4, 0), (1, 0)],
        };
        let windows: Vec<[bool; WIDTH]> = (0..6).map(|l| self.window(l)).collect();
        let pick = |x: usize, screen: usize| -> (u16, usize, bool) {
            for &(l, p) in order {
                if self.regs[0x2c + screen] & 1 << l == 0 || self.regs[0x2e + screen] & 1 << l != 0 && windows[l][x] {
                    continue;
                }
                let (c, pr) = rows[l][x];
                if c & OPAQUE != 0 && pr & 0x7f == p {
                    return (c & 0x7fff, l, pr & NO_MATH == 0);
                }
            }
            (self.cgram[0], 5, true)
        };
        let (cgw, cga) = (self.regs[0x30], self.regs[0x31]);
        let bright = (self.regs[0] & 15) as u16;
        #[allow(clippy::needless_range_loop)] // x is a screen position
        for x in 0..WIDTH {
            let region = |sel: u8| match sel & 3 {
                0 => false,
                1 => !windows[5][x],
                2 => windows[5][x],
                _ => true,
            };
            let (mut c, l, math) = pick(x, 0);
            let black = region(cgw >> 6);
            if black {
                c = 0;
            }
            if math && cga & 1 << l != 0 && !region(cgw >> 4) {
                let (other, half_ok) = if cgw & 2 != 0 {
                    let (s, sl, _) = pick(x, 1);
                    // The sub screen's backdrop is the fixed colour, unhalved.
                    if sl == 5 {
                        (self.fixed, false)
                    } else {
                        (s, true)
                    }
                } else {
                    (self.fixed, true)
                };
                c = blend(c, other, cga & 0x80 != 0, cga & 0x40 != 0 && half_ok && !black);
            }
            let f = |sh: u16| (c >> sh & 0x1f) * (bright + 1) / 16;
            self.frame[y * WIDTH + x] = if bright == 0 { 0 } else { f(0) | f(5) << 5 | f(10) << 10 };
        }
    }

    /// Where layer `l` (0-3 backgrounds, 4 sprites, 5 colour) is inside its
    /// windows.
    fn window(&self, l: usize) -> [bool; WIDTH] {
        let sel = self.regs[0x23 + l / 2] >> (4 * (l & 1)) & 15;
        let mut out = [false; WIDTH];
        if sel & 0x0a == 0 {
            return out;
        }
        let logic = if l < 4 { self.regs[0x2a] >> (2 * l) } else { self.regs[0x2b] >> (2 * (l - 4)) } & 3;
        for (x, o) in out.iter_mut().enumerate() {
            let inside = |i: usize| (self.regs[0x26 + 2 * i] as usize..=self.regs[0x27 + 2 * i] as usize).contains(&x);
            let a = inside(0) != (sel & 1 != 0);
            let b = inside(1) != (sel & 4 != 0);
            *o = match (sel & 2 != 0, sel & 8 != 0) {
                (true, false) => a,
                (false, true) => b,
                _ => match logic {
                    0 => a | b,
                    1 => a & b,
                    2 => a ^ b,
                    _ => !(a ^ b),
                },
            };
        }
        out
    }

    fn map_entry(&self, bg: &Bg, tx: usize, ty: usize) -> u16 {
        let mut a = bg.map as usize + (ty & 31) * 32 + (tx & 31);
        if tx & 32 != 0 && bg.size & 1 != 0 {
            a += 0x400;
        }
        if ty & 32 != 0 && bg.size & 2 != 0 {
            a += if bg.size & 1 != 0 { 0x800 } else { 0x400 };
        }
        self.vram[a & 0x7fff]
    }

    /// The colour index of pixel (`px`, `py`) of an 8x8 tile.
    fn tile_pixel(&self, base: usize, px: usize, py: usize, bits: u8) -> u8 {
        let mut v = 0;
        for plane in 0..bits as usize / 2 {
            let w = self.vram[(base + 8 * plane + py) & 0x7fff] >> (7 - px);
            v |= ((w & 1 | w >> 7 & 2) as u8) << (2 * plane);
        }
        v
    }

    fn render_bg(&self, i: usize, bits: u8, mode: u8, line: u32, row: &mut Row) {
        let bg = self.bg[i];
        let mosaic = if self.regs[6] & 1 << i != 0 { (self.regs[6] >> 4) as usize + 1 } else { 1 };
        let hires = mode == 5 || mode == 6;
        let (tw, th) = (if bg.big || hires { 16 } else { 8 }, if bg.big { 16 } else { 8 });
        let y0 = line as usize - (line as usize - 1) % mosaic;
        let words = bits as usize * 4;
        let mut key = (usize::MAX, usize::MAX);
        let mut e = 0;
        for (x, out) in row.iter_mut().enumerate() {
            let xm = x - x % mosaic;
            let (mut h, mut v) = (bg.h as usize, bg.v as usize);
            if (mode == 2 || mode == 4 || mode == 6) && (xm + (h & 7)) >= 8 {
                // Offset per tile, from background 3's map.
                let b3 = self.bg[2];
                let col = (xm + (h & 7) - 8) / 8 + b3.h as usize / 8;
                let eh = self.map_entry(&b3, col, b3.v as usize / 8);
                let bit = 0x2000 << i;
                if mode == 4 {
                    if eh & bit != 0 {
                        if eh & 0x8000 != 0 {
                            v = eh as usize & 0x3ff;
                        } else {
                            h = eh as usize & 0x3f8 | h & 7;
                        }
                    }
                } else {
                    let ev = self.map_entry(&b3, col, b3.v as usize / 8 + 1);
                    if eh & bit != 0 {
                        h = eh as usize & 0x3f8 | h & 7;
                    }
                    if ev & bit != 0 {
                        v = ev as usize & 0x3ff;
                    }
                }
            }
            let sx = if hires { (xm + h) * 2 + 1 } else { xm + h };
            let sy = y0 + v;
            let (tx, ty) = (sx / tw, sy / th);
            if key != (tx, ty) {
                key = (tx, ty);
                e = self.map_entry(&bg, tx, ty);
            }
            let (mut px, mut py) = (sx % tw, sy % th);
            if e & 0x4000 != 0 {
                px = tw - 1 - px;
            }
            if e & 0x8000 != 0 {
                py = th - 1 - py;
            }
            let t = (e as usize & 0x3ff) + px / 8 + 16 * (py / 8);
            let c = self.tile_pixel(bg.tiles as usize + (t & 0x3ff) * words, px & 7, py & 7, bits);
            if c == 0 {
                continue;
            }
            let pal = e >> 10 & 7;
            let color = if bits == 8 && self.regs[0x30] & 1 != 0 {
                direct(c, pal)
            } else {
                let idx = match bits {
                    2 => pal * 4 + if mode == 0 { i as u16 * 32 } else { 0 } + c as u16,
                    4 => pal * 16 + c as u16,
                    _ => c as u16,
                };
                self.cgram[idx as usize & 0xff]
            };
            *out = (color | OPAQUE, (e >> 13 & 1) as u8);
        }
    }

    fn render_mode7(&self, line: u32, bg1: &mut Row, bg2: &mut Row) {
        let sel = self.regs[0x1a];
        let mosaic = if self.regs[6] & 1 != 0 { (self.regs[6] >> 4) as i32 + 1 } else { 1 };
        let clip = |v: i32| if v & 0x2000 != 0 { v | !0x3ff } else { v & 0x3ff };
        let [a, b, c, d] = self.m7.map(|v| v as i32);
        let (cx, cy) = (self.m7c[0] as i32, self.m7c[1] as i32);
        let y0 = line as i32 - (line as i32 - 1) % mosaic;
        let y = if sel & 2 != 0 { 255 - y0 } else { y0 };
        let (ho, vo) = (clip(self.m7h as i32 - cx), clip(self.m7v as i32 - cy));
        let ox = ((a * ho) & !63) + ((b * vo) & !63) + ((b * y) & !63) + (cx << 8);
        let oy = ((c * ho) & !63) + ((d * vo) & !63) + ((d * y) & !63) + (cy << 8);
        for x0 in 0..WIDTH as i32 {
            let xm = x0 - x0 % mosaic;
            let x = if sel & 1 != 0 { 255 - xm } else { xm };
            let (px, py) = ((ox + a * x) >> 8, (oy + c * x) >> 8);
            let outside = (px | py) & !0x3ff != 0;
            if outside && sel & 0x80 != 0 && sel & 0x40 == 0 {
                continue;
            }
            let (ux, uy) = (px as usize & 0x3ff, py as usize & 0x3ff);
            let tile = if outside && sel & 0xc0 == 0xc0 { 0 } else { self.vram[uy / 8 * 128 + ux / 8] as usize & 0xff };
            let v = (self.vram[tile * 64 + (uy & 7) * 8 + (ux & 7)] >> 8) as u8;
            if v != 0 {
                let col = if self.regs[0x30] & 1 != 0 { direct(v, 0) } else { self.cgram[v as usize] };
                bg1[x0 as usize] = (col | OPAQUE, 0);
            }
            if self.regs[0x33] & 0x40 != 0 && v & 0x7f != 0 {
                bg2[x0 as usize] = (self.cgram[v as usize & 0x7f] | OPAQUE, v >> 7);
            }
        }
    }

    fn render_sprites(&self, y: i32, row: &mut Row) {
        let sel = self.regs[1];
        let (small, large) = match sel >> 5 {
            0 => ((8, 8), (16, 16)),
            1 => ((8, 8), (32, 32)),
            2 => ((8, 8), (64, 64)),
            3 => ((16, 16), (32, 32)),
            4 => ((16, 16), (64, 64)),
            5 => ((32, 32), (64, 64)),
            6 => ((16, 32), (32, 64)),
            _ => ((16, 32), (32, 32)),
        };
        let base = (sel as usize & 7) << 13;
        let gap = ((sel as usize >> 3 & 3) + 1) << 12;
        let first = if self.regs[3] & 0x80 != 0 { self.oaddr as usize >> 2 & 127 } else { 0 };
        // 32 sprites and 34 tiles a line; the tiles go to the last sprites
        // found, so the first ones are the ones dropped.
        let mut found = Vec::new();
        for k in 0..128 {
            let i = (first + k) & 127;
            let o = &self.oam[4 * i..4 * i + 4];
            let ext = self.oam[0x200 + i / 4] >> (2 * (i & 3));
            let (w, h) = if ext & 2 != 0 { large } else { small };
            let x = o[0] as i32 - if ext & 1 != 0 { 256 } else { 0 };
            let dy = (y - o[1] as i32) & 0xff;
            if dy < h && (x > -w && x < 256 || x == -256) {
                if found.len() == 32 {
                    break;
                }
                found.push((x, dy, w, h, o[2], o[3]));
            }
        }
        let mut tiles = 34;
        let mut line: [Option<(u16, u8)>; WIDTH] = [None; WIDTH];
        for &(x, dy, w, h, tile, attr) in found.iter().rev() {
            let dy = if attr & 0x80 != 0 {
                if w == h {
                    h - 1 - dy
                } else {
                    dy ^ (w - 1)
                }
            } else {
                dy
            };
            for col in 0..w / 8 {
                let sx = x + col * 8;
                if sx <= -8 || sx >= 256 {
                    continue;
                }
                if tiles == 0 {
                    break;
                }
                tiles -= 1;
                let c = if attr & 0x40 != 0 { w / 8 - 1 - col } else { col };
                let t = (tile as usize + ((dy as usize / 8) << 4)) & 0xf0 | (tile as usize + c as usize) & 0x0f;
                let addr = base + t * 16 + if attr & 1 != 0 { gap } else { 0 };
                for px in 0..8 {
                    let at = sx + px;
                    if !(0..256).contains(&at) {
                        continue;
                    }
                    let fx = if attr & 0x40 != 0 { 7 - px } else { px };
                    let v = self.tile_pixel(addr, fx as usize, dy as usize & 7, 4);
                    if v != 0 {
                        let pal = attr >> 1 & 7;
                        let math = if pal < 4 { NO_MATH } else { 0 };
                        let color = self.cgram[128 + pal as usize * 16 + v as usize];
                        line[at as usize] = Some((color | OPAQUE, attr >> 4 & 3 | math));
                    }
                }
            }
        }
        for (o, p) in row.iter_mut().zip(line) {
            if let Some(p) = p {
                *o = p;
            }
        }
    }
}

fn sign13(v: u16) -> i16 {
    ((v << 3) as i16) >> 3
}

fn direct(c: u8, pal: u16) -> u16 {
    let c = c as u16;
    (c & 7) << 2 | (pal & 1) << 1 | (c >> 3 & 7) << 7 | (pal & 2) << 5 | (c >> 6 & 3) << 13 | (pal & 4) << 10
}

fn blend(a: u16, b: u16, sub: bool, half: bool) -> u16 {
    let mut out = 0;
    for sh in [0, 5, 10] {
        let (x, y) = ((a >> sh & 31) as i32, (b >> sh & 31) as i32);
        let mut v = if sub { (x - y).max(0) } else { x + y };
        if half {
            v >>= 1;
        }
        out |= (v.min(31) as u16) << sh;
    }
    out
}
