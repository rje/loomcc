//! PNG files: what an image editor saves, to pixels.

/// A picture's pixels, by row.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Pixels,
}

pub enum Pixels {
    /// Numbers of colours, and the colours with their opacity.
    Indexed(Vec<u8>, Vec<[u8; 4]>),
    /// Red, green, blue and opacity.
    Colors(Vec<[u8; 4]>),
}

/// Bits, the lowest of each byte first.
struct Bits<'a> {
    from: &'a [u8],
    at: usize,
    held: u32,
    count: u32,
}

const SHORT: &str = "the file ends too early";
const DAMAGED: &str = "the file is damaged";

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Result<usize, String> {
        while self.count < n {
            self.held |= (*self.from.get(self.at).ok_or(SHORT)? as u32) << self.count;
            self.at += 1;
            self.count += 8;
        }
        let v = self.held & ((1 << n) - 1);
        self.held >>= n;
        self.count -= n;
        Ok(v as usize)
    }
}

/// A Huffman code: how many codes each length has, and what they stand for.
struct Code {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Code {
    fn new(lengths: &[u8]) -> Result<Code, String> {
        let mut counts = [0u16; 16];
        lengths.iter().for_each(|&l| counts[l as usize] += 1);
        counts[0] = 0;
        let mut left = 1i32;
        for n in &counts[1..] {
            left = left * 2 - *n as i32;
            if left < 0 {
                return Err(DAMAGED.into());
            }
        }
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|&s| lengths[s as usize] != 0).collect();
        symbols.sort_by_key(|&s| lengths[s as usize]);
        Ok(Code { counts, symbols })
    }

    fn read(&self, bits: &mut Bits) -> Result<usize, String> {
        let (mut code, mut first, mut index) = (0usize, 0usize, 0usize);
        for n in &self.counts[1..] {
            code |= bits.take(1)?;
            let n = *n as usize;
            if code < first + n {
                return Ok(self.symbols[index + code - first] as usize);
            }
            index += n;
            first = (first + n) << 1;
            code <<= 1;
        }
        Err(DAMAGED.into())
    }
}

/// Unpacks a zlib stream (RFC 1950 and 1951) of at most `most` bytes.
fn inflate(from: &[u8], most: usize) -> Result<Vec<u8>, String> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    if from.len() < 2 || from[0] & 15 != 8 || from[1] & 0x20 != 0 {
        return Err(DAMAGED.into());
    }
    let mut bits = Bits { from, at: 2, held: 0, count: 0 };
    let mut out: Vec<u8> = vec![];
    loop {
        let last = bits.take(1)? == 1;
        let (literals, distances) = match bits.take(2)? {
            0 => {
                (bits.held, bits.count) = (0, 0);
                let n = bits.take(16)?;
                if bits.take(16)? != n ^ 0xffff {
                    return Err(DAMAGED.into());
                }
                let end = bits.at + n;
                out.extend_from_slice(from.get(bits.at..end).ok_or(SHORT)?);
                bits.at = end;
                if out.len() > most {
                    return Err(DAMAGED.into());
                }
                if last {
                    return Ok(out);
                }
                continue;
            }
            1 => {
                let l = [[8; 144].as_slice(), &[9; 112], &[7; 24], &[8; 8]].concat();
                (Code::new(&l)?, Code::new(&[5; 30])?)
            }
            2 => {
                let (l, d, n) = (bits.take(5)? + 257, bits.take(5)? + 1, bits.take(4)? + 4);
                let mut lengths = [0u8; 19];
                for &k in &ORDER[..n] {
                    lengths[k] = bits.take(3)? as u8;
                }
                let code = Code::new(&lengths)?;
                let mut all: Vec<u8> = vec![];
                while all.len() < l + d {
                    let (v, n) = match code.read(&mut bits)? {
                        16 => (*all.last().ok_or(DAMAGED)?, 3 + bits.take(2)?),
                        17 => (0, 3 + bits.take(3)?),
                        18 => (0, 11 + bits.take(7)?),
                        v => (v as u8, 1),
                    };
                    all.extend(std::iter::repeat_n(v, n));
                }
                if all.len() > l + d {
                    return Err(DAMAGED.into());
                }
                (Code::new(&all[..l])?, Code::new(&all[l..])?)
            }
            _ => return Err(DAMAGED.into()),
        };
        loop {
            match literals.read(&mut bits)? {
                256 => break,
                v if v < 256 => out.push(v as u8),
                v => {
                    let length = match v - 257 {
                        k @ 0..=7 => 3 + k,
                        k @ 8..=27 => {
                            let extra = k / 4 - 1;
                            3 + ((4 + k % 4) << extra) + bits.take(extra as u32)?
                        }
                        28 => 258,
                        _ => return Err(DAMAGED.into()),
                    };
                    let back = match distances.read(&mut bits)? {
                        k @ 0..=3 => 1 + k,
                        k @ 4..=29 => {
                            let extra = k / 2 - 1;
                            1 + ((2 + k % 2) << extra) + bits.take(extra as u32)?
                        }
                        _ => return Err(DAMAGED.into()),
                    };
                    let start = out.len().checked_sub(back).ok_or(DAMAGED)?;
                    (start..start + length).for_each(|k| out.push(out[k]));
                }
            }
            if out.len() > most {
                return Err(DAMAGED.into());
            }
        }
        if last {
            return Ok(out);
        }
    }
}

/// The largest side: what the SNES can scroll over in mode 7 is 1024.
const MOST: usize = 16384;

pub fn read(file: &[u8]) -> Result<Image, String> {
    let mut rest = file.strip_prefix(b"\x89PNG\r\n\x1a\n").ok_or("this is not a PNG file")?;
    let mut head: Option<[u8; 13]> = None;
    let (mut packed, mut palette, mut clear) = (vec![], vec![], vec![]);
    loop {
        let (start, after) = rest.split_at_checked(8).ok_or(SHORT)?;
        let n = u32::from_be_bytes([start[0], start[1], start[2], start[3]]) as usize;
        let (data, after) = after.split_at_checked(n).ok_or(SHORT)?;
        rest = after.get(4..).ok_or(SHORT)?;
        match &start[4..] {
            b"IHDR" => head = Some(data.try_into().map_err(|_| DAMAGED)?),
            b"PLTE" => palette = data.chunks_exact(3).map(|c| [c[0], c[1], c[2], 255]).collect(),
            b"tRNS" => clear = data.to_vec(),
            b"IDAT" => packed.extend_from_slice(data),
            b"IEND" => break,
            // Capitals: chunks that a reader has to know.
            k if k[0].is_ascii_uppercase() => return Err(format!("an unknown part '{}'", String::from_utf8_lossy(k))),
            _ => {}
        }
    }
    let head = head.ok_or(DAMAGED)?;
    let size = |k: usize| u32::from_be_bytes([head[k], head[k + 1], head[k + 2], head[k + 3]]) as usize;
    let (width, height, depth, kind) = (size(0), size(4), head[8] as usize, head[9]);
    if width == 0 || height == 0 || width > MOST || height > MOST {
        return Err(format!("{width} by {height} pixels are not a size for a SNES picture"));
    }
    if head[12] != 0 {
        return Err("interlaced PNG files are not supported: save it without interlacing (Adam7)".into());
    }
    let channels = match (kind, depth) {
        (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => 1,
        (2, 8 | 16) => 3,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => return Err(DAMAGED.into()),
    };
    let row = (width * channels * depth).div_ceil(8);
    let mut data = inflate(&packed, (row + 1) * height)?;
    if data.len() != (row + 1) * height {
        return Err(SHORT.into());
    }
    // Each row says how it differs from the pixel to its left and the row above.
    let step = (channels * depth).div_ceil(8);
    for y in 0..height {
        let (before, this) = data.split_at_mut(y * (row + 1));
        let above = if y > 0 { &before[(y - 1) * (row + 1) + 1..] } else { &[][..] };
        let (filter, this) = this.split_at_mut(1);
        for x in 0..row {
            let up = above.get(x).copied().unwrap_or(0);
            let (left, corner) = if x < step { (0, 0) } else { (this[x - step], above.get(x - step).copied().unwrap_or(0)) };
            let guess = match filter[0] {
                0 => 0,
                1 => left,
                2 => up,
                3 => ((left as u16 + up as u16) / 2) as u8,
                4 => {
                    let (a, b, c) = (left as i16, up as i16, corner as i16);
                    let (pa, pb, pc) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
                    if pa <= pb && pa <= pc {
                        left
                    } else if pb <= pc {
                        up
                    } else {
                        corner
                    }
                }
                _ => return Err(DAMAGED.into()),
            };
            this[x] = this[x].wrapping_add(guess);
        }
    }
    // One channel of one pixel, as it is in the file.
    let sample = |x: usize, y: usize, c: usize| -> u16 {
        let r = &data[y * (row + 1) + 1..];
        let k = x * channels + c;
        match depth {
            8 => r[k] as u16,
            16 => (r[2 * k] as u16) << 8 | r[2 * k + 1] as u16,
            _ => (r[k * depth / 8] >> (8 - depth - k * depth % 8)) as u16 & ((1 << depth) - 1),
        }
    };
    let places = || (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    let pixels = if kind == 3 {
        palette.iter_mut().zip(&clear).for_each(|(p, a): (&mut [u8; 4], _)| p[3] = *a);
        let numbers: Vec<u8> = places().map(|(x, y)| sample(x, y, 0) as u8).collect();
        if numbers.iter().any(|n| *n as usize >= palette.len()) {
            return Err("a pixel has a colour that the palette does not have".into());
        }
        Pixels::Indexed(numbers, palette)
    } else {
        let byte = |v: u16| if depth == 16 { (v >> 8) as u8 } else { (v * 255 / ((1 << depth) - 1)) as u8 };
        // (One colour may stand for "nothing here".)
        let clear: Vec<u16> = clear.chunks_exact(2).map(|c| (c[0] as u16) << 8 | c[1] as u16).collect();
        let pixel = |(x, y)| {
            let v: Vec<u16> = (0..channels).map(|c| sample(x, y, c)).collect();
            let color = if channels < 3 { [v[0]; 3] } else { [v[0], v[1], v[2]] };
            let opaque = match channels {
                2 | 4 => byte(v[channels - 1]),
                _ => 255 * (v != clear) as u8,
            };
            [byte(color[0]), byte(color[1]), byte(color[2]), opaque]
        };
        Pixels::Colors(places().map(pixel).collect())
    };
    Ok(Image { width, height, pixels })
}
