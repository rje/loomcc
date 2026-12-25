//! The DSP's packed samples: 16 in a block of 9 bytes, each 4 bits of
//! difference from what the two before let expect.

/// The four ways to expect a sample from the two before it, the last one
/// first; numbers of 15 bits, as the DSP has them.
fn expect(filter: u8, last: i32, before: i32) -> i32 {
    match filter {
        0 => 0,
        1 => last + (-last >> 4),
        2 => 2 * last + (-(3 * last) >> 5) - before + (before >> 4),
        _ => 2 * last + (-(13 * last) >> 6) - before + ((3 * before) >> 4),
    }
}

/// The step that 4 bits and a block's shift stand for.
fn step(nibble: i32, shift: u8) -> i32 {
    match shift {
        0..=12 => (nibble << shift) >> 1,
        _ => (nibble >> 3) * 2048,
    }
}

/// The DSP keeps 15 bits, after a clamp to 16.
fn keep(v: i32) -> i32 {
    ((v.clamp(-0x8000, 0x7fff) << 1) as i16 >> 1) as i32
}

/// The samples of packed blocks, 16 bits each (the lowest always 0).
pub fn unpack(blocks: &[u8]) -> Vec<i16> {
    let mut out = vec![];
    let (mut last, mut before) = (0, 0);
    for b in blocks.chunks_exact(9) {
        for k in 0..16 {
            let byte = b[1 + k / 2] as i8 as i32;
            let nibble = if k % 2 == 0 { byte >> 4 } else { byte << 28 >> 28 };
            let v = keep(step(nibble, b[0] >> 4) + expect(b[0] >> 2 & 3, last, before));
            (last, before) = (v, last);
            out.push((v << 1) as i16);
        }
    }
    out
}

/// Packs one block as well as can be; `alone`: it may not count on the
/// samples before, because it is played after different ones.
fn block(samples: &[i32], (last, before): (i32, i32), alone: bool) -> ([u8; 9], (i32, i32)) {
    let mut best: Option<(i64, [u8; 9], (i32, i32))> = None;
    for filter in 0..if alone { 1 } else { 4 } {
        for shift in 0..13 {
            let (mut a, mut b) = (last, before);
            let mut bytes = [0u8; 9];
            bytes[0] = shift << 4 | filter << 2;
            let mut wrong = 0i64;
            for (k, &want) in samples.iter().enumerate() {
                let base = expect(filter, a, b);
                let near = ((want - base) * 2) >> shift;
                let choice = |n: i32| {
                    let v = keep(step(n, shift) + base);
                    (((v - want) as i64).pow(2), n, v)
                };
                let (error, n, v) = [near, near + 1].map(|n| choice(n.clamp(-8, 7))).into_iter().min().unwrap();
                wrong += error;
                bytes[1 + k / 2] |= (n as u8 & 15) << if k % 2 == 0 { 4 } else { 0 };
                (a, b) = (v, a);
            }
            if best.as_ref().is_none_or(|b| wrong < b.0) {
                best = Some((wrong, bytes, (a, b)));
            }
        }
    }
    let (_, bytes, end) = best.unwrap();
    (bytes, end)
}

/// Packs a sound, and says at which byte it goes on after its end.
pub fn pack(samples: &[i16], repeat: Option<usize>) -> (Vec<u8>, Option<usize>) {
    // (The DSP's filter between samples goes wrong with the very largest.)
    let mut s: Vec<i32> = samples.iter().map(|&v| (v as i32 >> 1).clamp(-0x3fa0, 0x3fa0)).collect();
    let repeat = repeat.filter(|&r| r < s.len());
    let mut from = None;
    if let Some(r) = repeat {
        // Both the place and the length have to be whole blocks: silence in
        // front, and the part that repeats more than once.
        let front = (16 - r % 16) % 16;
        s.splice(0..0, std::iter::repeat_n(0, front));
        let start = r + front;
        let part = s[start..].to_vec();
        while (s.len() - start) % 16 != 0 {
            s.extend(&part);
        }
        from = Some(start / 16);
    }
    s.resize(s.len().next_multiple_of(16), 0);
    let mut out = vec![];
    let mut state = (0, 0);
    let count = s.len() / 16;
    for (n, part) in s.chunks(16).enumerate() {
        let (mut bytes, end) = block(part, state, n == 0 || from == Some(n));
        state = end;
        if n == count - 1 {
            bytes[0] |= 1 | (from.is_some() as u8) << 1;
        }
        out.extend(bytes);
    }
    (out, from.map(|f| f * 9))
}
