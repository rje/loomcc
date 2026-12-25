//! Pictures as the SNES wants them: tiles, maps and palettes from PNG files.
//!
//! For `#embed "hero.png" loomcc::tiles(4)` and its like.

mod png;
#[cfg(test)]
mod tests;

use png::{Image, Pixels};
use std::collections::{BTreeSet, HashMap};

/// What to make of a picture. Tiles have 2, 4 or 8 bits for a pixel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    /// All tiles, row by row.
    Tiles(u32),
    /// Each tile that differs from the others, also from their mirror images, once.
    UniqueTiles(u32),
    /// Where they go: row by row, in the numbers a layer's map has. The number
    /// of the first tile and of the first palette.
    Map(u32, u16, u16),
    /// The same for whole screens of 32 by 32 tiles, one after the other.
    Screens(u32, u16, u16),
    /// The colours.
    Palette(u32),
    /// Map and tiles of mode 7, as video memory has them from address 0.
    Mode7,
}

impl Part {
    /// Is it made of 16-bit numbers? (Low byte first.)
    pub fn words(self) -> bool {
        !matches!(self, Part::Tiles(_) | Part::UniqueTiles(_))
    }
}

type Tile = [u8; 64];

/// The picture with numbers for colours, those of a tile from one palette.
struct Drawing {
    /// In tiles.
    width: usize,
    height: usize,
    /// Each with its palette.
    tiles: Vec<(Tile, u16)>,
    colors: Vec<u16>,
}

fn color(c: [u8; 4]) -> u16 {
    let part = |k: usize| (c[k] >> 3) as u16;
    part(0) | part(1) << 5 | part(2) << 10
}

/// The palettes for tiles with these colours, all of which need room beside
/// color 0: `most` in each palette, 8 palettes.
fn palettes(tiles: &[BTreeSet<u16>], most: usize) -> Option<Vec<Vec<u16>>> {
    let mut sets: Vec<&BTreeSet<u16>> = tiles.iter().collect();
    // The largest first; those that go together find each other.
    sets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut all: Vec<Vec<u16>> = vec![vec![]];
    for s in sets {
        let new = |p: &Vec<u16>| s.iter().filter(|c| !p.contains(c)).count();
        let fits = all.iter_mut().filter(|p| p.len() + new(p) <= most).min_by_key(|p| new(p));
        match fits {
            Some(p) => {
                let add: Vec<u16> = s.iter().filter(|c| !p.contains(c)).copied().collect();
                p.extend(add);
            }
            None => all.push(s.iter().copied().collect()),
        }
    }
    (all.len() <= 8).then_some(all)
}

impl Drawing {
    fn new(image: &Image, bits: u32) -> Result<Drawing, String> {
        let (w, h) = (image.width, image.height);
        if w % 8 != 0 || h % 8 != 0 {
            return Err(format!("the picture has {w} by {h} pixels; both need to be multiples of 8, the size of a tile"));
        }
        let (width, height) = (w / 8, h / 8);
        let place = |t: usize| (t % width * 8, t / width * 8);
        let at = |t: usize, p: usize| (t / width * 8 + p / 8) * w + t % width * 8 + p % 8;
        let one = 1usize << bits;
        let all = 0..width * height;
        match &image.pixels {
            // The picture's own numbers: the artist's palettes stay as they are.
            Pixels::Indexed(numbers, colors) => {
                let mut tiles = vec![];
                for t in all {
                    let number = |p: usize| Some(numbers[at(t, p)] as usize).filter(|&n| colors[n][3] >= 128 && n % one != 0);
                    let used: BTreeSet<usize> = (0..64).filter_map(number).map(|n| n / one).collect();
                    if used.len() > 1 {
                        let (x, y) = place(t);
                        return Err(format!(
                            "the tile at {x}, {y} has colours of {} palettes of {one}; draw it with those of one, or save the picture as RGB and loomcc makes the palettes",
                            used.len()
                        ));
                    }
                    let palette = used.first().copied().unwrap_or(0);
                    if palette > 7 {
                        let (x, y) = place(t);
                        return Err(format!("the tile at {x}, {y} has colours from {} on; there are 8 palettes of {one}", palette * one));
                    }
                    tiles.push((std::array::from_fn(|p| number(p).map_or(0, |n| (n % one) as u8)), palette as u16));
                }
                // Many programs fill the palette up to 256 colours: copied
                // to the SNES, those would wipe out all the others.
                let mut colors: Vec<u16> = colors.iter().map(|c| color(*c)).collect();
                let used = tiles.iter().map(|t| t.1 as usize + 1).max().unwrap_or(1) * one;
                let filling = colors.iter().rev().take_while(|c| Some(*c) == colors.last()).count();
                if filling > 1 {
                    colors.truncate((colors.len() - filling).max(used));
                }
                Ok(Drawing { width, height, tiles, colors })
            }
            Pixels::Colors(pixels) => {
                // Color 0 is what one can see through: the picture's transparent
                // parts, or else the colour in its corner.
                let holes = pixels.iter().any(|p| p[3] < 128);
                let back = if holes { 0 } else { color(pixels[0]) };
                let solid = |p: [u8; 4]| Some(color(p)).filter(|c| if holes { p[3] >= 128 } else { *c != back });
                let sets: Vec<BTreeSet<u16>> = all.clone().map(|t| (0..64).filter_map(|p| solid(pixels[at(t, p)])).collect()).collect();
                if let Some(t) = sets.iter().position(|s| s.len() >= one) {
                    let (x, y) = place(t);
                    let n = sets[t].len();
                    return Err(format!("the tile at {x}, {y} has {n} colours; with {bits} bits it can have {} and the background", one - 1));
                }
                let all_colors = || sets.iter().flatten().collect::<BTreeSet<_>>().len();
                let made = palettes(&sets, one - 1).filter(|p| bits < 8 || p.len() == 1);
                let made = made.ok_or_else(|| {
                    let palettes = if bits == 8 { "one palette" } else { "8 palettes" };
                    format!("the picture has {} colours, and its tiles do not go with {palettes} of {one}", all_colors())
                })?;
                let mut tiles = vec![];
                for (t, set) in all.zip(&sets) {
                    let k = made.iter().position(|p| set.iter().all(|c| p.contains(c))).unwrap();
                    let numbers: HashMap<u16, u8> = made[k].iter().enumerate().map(|(n, c)| (*c, n as u8 + 1)).collect();
                    tiles.push((std::array::from_fn(|p| solid(pixels[at(t, p)]).map_or(0, |c| numbers[&c])), k as u16));
                }
                let mut colors = vec![];
                for p in made {
                    colors.push(back);
                    colors.extend(p);
                    if bits < 8 {
                        colors.resize(colors.len().next_multiple_of(one), 0);
                    }
                }
                Ok(Drawing { width, height, tiles, colors })
            }
        }
    }

    /// The tiles that differ, and for each place one of them and how it is
    /// turned (1: left to right, 2: upside down).
    fn unique(&self, turns: usize) -> (Vec<Tile>, Vec<(usize, u16)>) {
        let mut known: HashMap<Tile, (usize, u16)> = HashMap::new();
        let mut tiles = vec![];
        let mut places = vec![];
        for (t, _) in &self.tiles {
            let found = known.get(t).copied().unwrap_or_else(|| {
                // (Of a tile that is its own mirror image, the way it is counts.)
                for turn in (0..turns).rev() {
                    known.insert(std::array::from_fn(|p| t[p ^ [0, 7, 56, 63][turn]]), (tiles.len(), turn as u16));
                }
                tiles.push(*t);
                (tiles.len() - 1, 0)
            });
            places.push(found);
        }
        (tiles, places)
    }

    /// The map's number for each place.
    fn map(&self, first: u16, palette: u16) -> Result<Vec<u16>, String> {
        let (tiles, places) = self.unique(4);
        if tiles.len() + first as usize > 1024 {
            return Err(format!("the picture has {} different tiles, from number {first} on; a map can name 1024", tiles.len()));
        }
        let entry = |(&(n, turn), (_, p)): (&(usize, u16), &(Tile, u16))| match p + palette {
            p @ 0..=7 => Ok((n as u16 + first) | (p << 10) | (turn << 14)),
            p => Err(format!("palette {p} is needed, and there are 0 to 7")),
        };
        places.iter().zip(&self.tiles).map(entry).collect()
    }
}

/// A tile as video memory has it: pairs of bit planes, row by row.
fn planes(t: &Tile, bits: u32) -> impl Iterator<Item = u8> + '_ {
    let row = |y: usize, plane: u32| (0..8).fold(0, |b, x| b << 1 | t[8 * y + x] >> plane & 1);
    (0..bits / 2).flat_map(move |pair| (0..8).flat_map(move |y| [row(y, 2 * pair), row(y, 2 * pair + 1)]))
}

/// Makes the part of the picture in a PNG file.
pub fn convert(file: &[u8], part: Part) -> Result<Vec<u8>, String> {
    let bits = match part {
        Part::Tiles(b) | Part::UniqueTiles(b) | Part::Map(b, ..) | Part::Screens(b, ..) | Part::Palette(b) => b,
        Part::Mode7 => 8,
    };
    if !matches!(bits, 2 | 4 | 8) {
        return Err(format!("tiles have 2, 4 or 8 bits for a pixel, not {bits}"));
    }
    let d = Drawing::new(&png::read(file)?, bits)?;
    let words = match part {
        Part::Tiles(_) => return Ok(d.tiles.iter().flat_map(|(t, _)| planes(t, bits)).collect()),
        Part::UniqueTiles(_) => return Ok(d.unique(4).0.iter().flat_map(|t| planes(t, bits)).collect()),
        Part::Palette(_) => d.colors,
        Part::Map(_, first, palette) => d.map(first, palette)?,
        Part::Screens(_, first, palette) => {
            let map = d.map(first, palette)?;
            if d.width > 64 || d.height > 64 {
                return Err(format!("the picture has {} by {} tiles; a layer has 64 by 64 at most", d.width, d.height));
            }
            let (across, down) = (d.width.div_ceil(32), d.height.div_ceil(32));
            let cells = (0..across * down).flat_map(|s| (0..1024).map(move |k| (s % across * 32 + k % 32, s / across * 32 + k / 32)));
            cells.map(|(x, y)| if x < d.width && y < d.height { map[y * d.width + x] } else { first }).collect()
        }
        Part::Mode7 => {
            let (tiles, places) = d.unique(1);
            if d.width > 128 || d.height > 128 {
                return Err(format!("the picture has {} by {} pixels; mode 7 has 1024 by 1024", 8 * d.width, 8 * d.height));
            }
            if tiles.len() > 256 {
                return Err(format!("the picture has {} different tiles; mode 7 can have 256", tiles.len()));
            }
            let mut v = vec![0u16; 0x4000];
            places.iter().enumerate().for_each(|(k, p)| v[k / d.width * 128 + k % d.width] = p.0 as u16);
            tiles.iter().flatten().zip(&mut v).for_each(|(p, v)| *v |= (*p as u16) << 8);
            v
        }
    };
    Ok(words.iter().flat_map(|w| w.to_le_bytes()).collect())
}
