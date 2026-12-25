use super::*;

const NIGHT: &[u8] = include_bytes!("../../../examples/picture/night.png");
const BIRD: &[u8] = include_bytes!("../../../examples/picture/bird.png");

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    [&(data.len() as u32).to_be_bytes()[..], kind, data, &[0; 4]].concat()
}

/// A PNG file with 8 bits a channel, not packed.
fn png(width: usize, height: usize, kind: u8, extra: &[(&[u8; 4], &[u8])], rows: &[u8]) -> Vec<u8> {
    let mut head = [(width as u32).to_be_bytes(), (height as u32).to_be_bytes()].concat();
    head.extend([8, kind, 0, 0, 0]);
    let data: Vec<u8> = rows.chunks(rows.len() / height).flat_map(|r| [&[0], r].concat()).collect();
    let n = data.len() as u16;
    let packed = [&[0x78, 1, 1][..], &n.to_le_bytes(), &(!n).to_le_bytes(), &data].concat();
    let mut f = [b"\x89PNG\r\n\x1a\n", &chunk(b"IHDR", &head)[..]].concat();
    extra.iter().for_each(|(k, d)| f.extend(chunk(k, d)));
    f.extend([chunk(b"IDAT", &packed), chunk(b"IEND", &[])].concat());
    f
}

fn words(b: &[u8]) -> Vec<u16> {
    b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

/// `width` by 1 tiles with a palette of `colors` greys.
fn indexed(width: usize, colors: usize, pixel: impl Fn(usize, usize) -> u8) -> Vec<u8> {
    let rows: Vec<u8> = (0..8).flat_map(|y| (0..8 * width).map(|x| pixel(x, y)).collect::<Vec<_>>()).collect();
    let palette: Vec<u8> = (0..colors).flat_map(|c| [c as u8; 3]).collect();
    png(8 * width, 8, 3, &[(b"PLTE", &palette)], &rows)
}

#[test]
fn planes_and_palettes_of_an_indexed_picture() {
    // Its first row counts 0 to 7; the second tile is of palette 2.
    let f = indexed(2, 48, |x, y| if x < 8 { x as u8 * (y == 0) as u8 } else { 32 + (y == 7) as u8 * 15 });
    let t = convert(&f, Part::Tiles(4)).unwrap();
    assert_eq!(t.len(), 64);
    assert_eq!((t[0], t[1], t[16], t[17]), (0b01010101, 0b00110011, 0b00001111, 0));
    assert_eq!((&t[32 + 14..32 + 16], &t[32 + 30..]), (&[255, 255][..], &[255, 255][..]));
    assert_eq!(words(&convert(&f, Part::Map(4, 100, 1)).unwrap()), [100 | 1 << 10, 101 | 3 << 10]);
    let p = words(&convert(&f, Part::Palette(4)).unwrap());
    assert_eq!((p.len(), p[8], p[47]), (48, 1 | 1 << 5 | 1 << 10, 5 | 5 << 5 | 5 << 10));
}

#[test]
fn mirror_images_are_one_tile() {
    let dot = |x: usize, y: usize| (x == 1 && y == 2) as u8;
    let f = indexed(5, 4, |x, y| {
        let (t, x) = (x / 8, x % 8);
        dot(if t & 1 != 0 { 7 - x } else { x }, if t & 2 != 0 { 7 - y } else { y })
    });
    assert_eq!(words(&convert(&f, Part::Map(2, 0, 0)).unwrap()), [0, 0x4000, 0x8000, 0xc000, 0]);
    assert_eq!(convert(&f, Part::UniqueTiles(2)).unwrap().len(), 16);
    assert_eq!(convert(&f, Part::Tiles(2)).unwrap().len(), 5 * 16);
    // Mode 7 cannot turn them. The map is in the low bytes, the pixels in the high ones.
    let m = words(&convert(&f, Part::Mode7).unwrap());
    assert_eq!((m.len(), [m[0] & 255, m[1] & 255, m[2] & 255, m[3] & 255, m[4] & 255]), (0x4000, [0, 1, 2, 3, 0]));
    assert_eq!((m[17] >> 8, m[64 + 22] >> 8, m[18] >> 8), (1, 1, 0));
    // A screen has 32 tiles in a row, whatever the picture has.
    let s = words(&convert(&f, Part::Screens(2, 7, 0)).unwrap());
    assert_eq!((s.len(), &s[..6]), (1024, &[7, 0x4007, 0x8007, 0xc007, 7, 7][..]));
}

#[test]
fn colors_find_palettes() {
    // Four tiles in RGB: the corner's colour everywhere, and 15 others in each, 30 in all.
    let rgb = |n: usize| [(n % 8 * 32) as u8, (n / 8 * 32) as u8, 128];
    let make = |per: usize| {
        let pixel = |x: usize, y: usize| if y == 0 { 0 } else { 1 + (x / 8 % 2) * per + (y * 8 + x % 8) % per };
        let rows: Vec<u8> = (0..8).flat_map(|y| (0..32).flat_map(|x| rgb(pixel(x, y))).collect::<Vec<_>>()).collect();
        png(32, 8, 2, &[], &rows)
    };
    let f = make(15);
    let p = words(&convert(&f, Part::Palette(4)).unwrap());
    assert_eq!((p.len(), p[0], p[16]), (32, 16 << 10, 16 << 10));
    let m = words(&convert(&f, Part::Map(4, 0, 0)).unwrap());
    // (The two look the same but for the colours, so it is one tile.)
    assert_eq!(m, [0, 0x400, 0, 0x400]);
    let e = convert(&make(16), Part::Tiles(4)).unwrap_err();
    assert_eq!(e, "the tile at 0, 0 has 16 colours; with 4 bits it can have 15 and the background");
    assert_eq!(words(&convert(&make(16), Part::Palette(8)).unwrap()).len(), 33);
}

#[test]
fn what_is_transparent_is_color_0() {
    let rows: Vec<u8> = (0..64).flat_map(|p| [255, 0, 0, if p == 9 { 255 } else { 20 }]).collect();
    let f = png(8, 8, 6, &[], &rows);
    assert_eq!(convert(&f, Part::Tiles(2)).unwrap()[..4], [0, 0, 0x40, 0]);
    assert_eq!(words(&convert(&f, Part::Palette(2)).unwrap()), [0, 31, 0, 0]);
    // An indexed picture's transparent colour may have any number.
    let f = png(8, 8, 3, &[(b"PLTE", &[1; 9]), (b"tRNS", &[255, 255, 0])], &[2; 64]);
    assert_eq!(convert(&f, Part::Tiles(2)).unwrap(), [0; 16]);
}

#[test]
fn what_cannot_be_is_said() {
    let error = |f: &[u8], p| convert(f, p).unwrap_err();
    assert_eq!(error(b"BM", Part::Tiles(4)), "this is not a PNG file");
    assert_eq!(error(BIRD, Part::Tiles(3)), "tiles have 2, 4 or 8 bits for a pixel, not 3");
    let odd = png(9, 8, 0, &[], &[0; 72]);
    assert_eq!(error(&odd, Part::Tiles(4)), "the picture has 9 by 8 pixels; both need to be multiples of 8, the size of a tile");
    let two = indexed(1, 32, |x, _| x as u8 * 4 + 1);
    assert!(error(&two, Part::Tiles(4)).starts_with("the tile at 0, 0 has colours of 2 palettes of 16;"));
    assert_eq!(error(BIRD, Part::Map(4, 1023, 0)), "the picture has 9 different tiles, from number 1023 on; a map can name 1024");
    assert_eq!(error(BIRD, Part::Map(4, 0, 8)), "palette 8 is needed, and there are 0 to 7");
}

#[test]
fn damaged_files_are_errors() {
    for f in [NIGHT, BIRD] {
        assert!(convert(f, Part::Map(4, 0, 0)).is_ok());
        for n in 0..f.len() - 12 {
            assert!(convert(&f[..n], Part::Tiles(4)).is_err(), "the first {n} bytes");
        }
        // Whatever comes of it, there is an answer.
        for k in 8..f.len() {
            for with in [1 + k as u8 % 7, 0x80] {
                let mut g = f.to_vec();
                g[k] ^= with;
                let _ = convert(&g, Part::Map(4, 0, 0));
            }
        }
    }
}
