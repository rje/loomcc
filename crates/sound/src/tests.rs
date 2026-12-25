use super::*;

fn wav(samples: &[i16], rate: u32, repeat: Option<(u32, u32)>) -> Vec<u8> {
    let part = |name: &[u8; 4], data: &[u8]| [name, &(data.len() as u32).to_le_bytes()[..], data].concat();
    let half = |v: u16| v.to_le_bytes();
    let word = |v: u32| v.to_le_bytes();
    let format = [&half(1)[..], &half(1), &word(rate), &word(2 * rate), &half(2), &half(16)].concat();
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut all = [&b"WAVE"[..], &part(b"fmt ", &format), &part(b"data", &data)].concat();
    if let Some((a, b)) = repeat {
        let head: Vec<u8> = [0, 0, 0, 60, 0, 0, 0, 1, 0, 0, 0, a, b, 0, 0].iter().flat_map(|v| word(*v)).collect();
        all.extend(part(b"smpl", &head));
    }
    part(b"RIFF", &all)
}

/// The packed sound, unpacked; its pitch, and where it goes on.
fn unpacked(file: &[u8]) -> (Vec<i16>, u16, u16) {
    let b = convert(file, Part::Sounds).unwrap();
    let n = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
    assert_eq!(n(0) as usize, b.len() - 6);
    let last = b.len() - 9;
    assert_eq!(b[last] & 3, 1 | ((n(4) != 0xffff) as u8 * 2), "the last block says so");
    assert!(b[6..last].chunks(9).all(|b| b[0] & 1 == 0));
    (brr::unpack(&b[6..]), n(2), n(4))
}

fn sine(n: usize, per: f64, most: f64) -> Vec<i16> {
    (0..n).map(|k| ((k as f64 * std::f64::consts::TAU / per).sin() * most) as i16).collect()
}

/// How much louder than what is wrong with it, in decibels.
fn cleanness(of: &[i16], got: &[i16]) -> f64 {
    let power = |v: &mut dyn Iterator<Item = f64>| v.map(|x| x * x).sum::<f64>();
    let wrong = power(&mut of.iter().zip(got).map(|(a, b)| *a as f64 - *b as f64));
    10.0 * (power(&mut of.iter().map(|a| *a as f64)) / wrong.max(1.0)).log10()
}

#[test]
fn packed_sounds_are_much_like_the_sound() {
    for (per, most, least) in [(100.0, 30000.0, 40.0), (37.3, 12000.0, 35.0), (7.1, 30000.0, 22.0), (300.0, 900.0, 28.0)] {
        let s = sine(4000, per, most);
        let (got, pitch, repeat) = unpacked(&wav(&s, 16000, None));
        assert_eq!((got.len(), pitch, repeat), (4000, 0x800, 0xffff));
        let c = cleanness(&s, &got);
        assert!(c > least, "a wave of {per} samples: {c:.1} dB");
    }
    // Jumps (the DSP can go to 28672 at once), and no sound at all.
    let square: Vec<i16> = (0..320).map(|k| if k / 20 % 2 == 0 { 28000 } else { -28000 }).collect();
    assert!(cleanness(&square, &unpacked(&wav(&square, 32000, None)).0) > 25.0);
    assert!(unpacked(&wav(&[0; 40], 32000, None)).0.iter().all(|v| *v == 0));
}

#[test]
fn what_repeats_fits_into_blocks() {
    // From sample 10 to 109: neither the place nor the 100 samples are blocks.
    let s = sine(150, 50.0, 20000.0);
    let (got, _, repeat) = unpacked(&wav(&s, 32000, Some((10, 109))));
    assert_eq!((repeat, got.len()), (9, 16 + 400));
    let whole: Vec<i16> = [&[0; 6][..], &s[..110], &s[10..110], &s[10..110], &s[10..110]].concat();
    assert!(cleanness(&whole, &got) > 30.0);
    // The block it goes back to does not count on what was before it.
    let b = convert(&wav(&s, 32000, Some((10, 109))), Part::Sounds).unwrap();
    assert_eq!(b[6 + 9] >> 2 & 3, 0);
}

fn module() -> Vec<u8> {
    let mut f = vec![0; 1084];
    // Sound 1: 64 bytes, all of which repeat; sound 2 is never played.
    f[20 + 22..20 + 30].copy_from_slice(&[0, 32, 0x0f, 50, 0, 0, 0, 32]);
    f[50 + 22..50 + 30].copy_from_slice(&[0, 8, 0, 64, 0, 0, 0, 1]);
    (f[950], f[951]) = (3, 127);
    f[952..955].copy_from_slice(&[1, 0, 1]);
    f[1080..1084].copy_from_slice(b"M.K.");
    let mut patterns = vec![0; 2 * 1024];
    // Pattern 1, row 0: a note, and a volume on channel 3. Row 63: a jump.
    patterns[1024..1028].copy_from_slice(&[1, 0xac, 0x10, 0]);
    patterns[1024 + 12..1024 + 16].copy_from_slice(&[0, 0, 0x0c, 0x20]);
    patterns[2048 - 16..2048 - 12].copy_from_slice(&[0, 0, 0x0b, 1]);
    f.extend(patterns);
    f.extend((0..64).map(|k| if k < 32 { 100 } else { -100i8 as u8 }));
    f.extend([1; 16]);
    f
}

#[test]
fn songs() {
    let f = module();
    let s = convert(&f, Part::Song).unwrap();
    let n = |at: usize| u16::from_le_bytes([s[at], s[at + 1]]);
    assert_eq!(s[..4], [4, 3, 0, 0]);
    // Period 512: 6927.5 samples a second.
    assert_eq!((n(4), n(4 + 1022)), (14188, 7101));
    // Tuned down by an eighth of a semitone: longer periods.
    assert_eq!((n(1028), n(1030), n(1032), n(1034)), (33005, 50, 32768, 64));
    let places = 4 + 1024 + 31 * 4;
    let (first, second) = (n(places) as usize, n(places + 2) as usize);
    assert_eq!((n(places + 4) as usize, second, n(places + 6)), (first, places + 256, 0));
    assert_eq!(s[second..first], [0; 64], "a pattern with nothing in it");
    assert_eq!(s[first..first + 8], [0b1001, 0x21, 0xac, 1, 0x40, 0x0c, 0x20, 0]);
    assert_eq!(s[s.len() - 4..], [1, 0x40, 0x0b, 1]);
    let sounds = convert(&f, Part::Sounds).unwrap();
    assert_eq!(sounds.len(), 31 * 6 + 36);
    assert_eq!((sounds[0], sounds[4], sounds[5]), (36, 0, 0));
    assert!(sounds[42..].iter().all(|b| *b == 0));
}

#[test]
fn what_cannot_be_is_said() {
    let error = |f: &[u8], p| convert(f, p).unwrap_err();
    assert_eq!(error(b"MThd", Part::Sounds), "this is no WAV file, and no MOD file with 31 samples");
    assert!(error(&wav(&[1], 8000, None), Part::Song).starts_with("a WAV file is a sound"));
    assert_eq!(error(&wav(&[], 8000, None), Part::Sounds), "there is no sound in the file");
    assert!(error(&wav(&[5; 120_000], 8000, None), Part::Sounds).starts_with("the sound takes 67500 bytes, and"));
}

#[test]
fn damaged_files_have_an_answer() {
    for f in [module(), wav(&sine(100, 20.0, 9000.0), 8000, Some((3, 90)))] {
        for n in 0..f.len() {
            let _ = (convert(&f[..n], Part::Sounds), convert(&f[..n], Part::Song));
        }
        for k in (0..f.len()).filter(|k| *k < 200 || k % 9 == 0 || (900..1100).contains(k)) {
            for with in [1, 0x7f, 0xff] {
                let mut g = f.clone();
                g[k] ^= with;
                let _ = (convert(&g, Part::Sounds), convert(&g, Part::Song));
            }
        }
    }
}
