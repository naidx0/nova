//! The QR code of a device code's link (`sequence://join/<code>`, 617), so another device can scan it: version 3
//! (29 by 29 modules), error correction L, byte mode, mask 0. Only what a link of up to 53 bytes needs.

const SIZE: usize = 29;
const DATA: usize = 55;
const ECC: usize = 15;

/// The modules row by row (true is dark), or `None` for text over 53 bytes.
pub fn qr(text: &str) -> Option<Vec<Vec<bool>>> {
    let bytes = text.as_bytes();
    if bytes.len() > DATA - 2 {
        return None;
    }
    let mut words = codewords(bytes);
    words.extend(ecc(&words, ECC));
    let mut g = Grid {
        m: vec![vec![false; SIZE]; SIZE],
        f: vec![vec![false; SIZE]; SIZE],
    };
    for i in 0..SIZE {
        g.set(6, i, i % 2 == 0);
        g.set(i, 6, i % 2 == 0);
    }
    for (cx, cy, r, ring) in [
        (3, 3, 4, 2),
        (SIZE - 4, 3, 4, 2),
        (3, SIZE - 4, 4, 2),
        (22, 22, 2, 1),
    ] {
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                let d = dx.abs().max(dy.abs());
                if (0..SIZE as i32).contains(&x) && (0..SIZE as i32).contains(&y) {
                    g.set(x as usize, y as usize, d != ring && d != 4);
                }
            }
        }
    }
    let bits = format_bits();
    let bit = |i: usize| (bits >> i) & 1 == 1;
    for i in 0..=5 {
        g.set(8, i, bit(i));
    }
    g.set(8, 7, bit(6));
    g.set(8, 8, bit(7));
    g.set(7, 8, bit(8));
    for i in 9..15 {
        g.set(14 - i, 8, bit(i));
    }
    for i in 0..8 {
        g.set(SIZE - 1 - i, 8, bit(i));
    }
    for i in 8..15 {
        g.set(8, SIZE - 15 + i, bit(i));
    }
    g.set(8, SIZE - 8, true);
    // The codewords in two-column zigzags from the bottom right, skipping the timing column; then mask 0.
    let mut i = 0;
    let mut right = SIZE as i32 - 1;
    while right >= 1 {
        if right == 6 {
            right = 5;
        }
        for vert in 0..SIZE {
            for j in 0..2 {
                let x = (right - j) as usize;
                let y = if (right + 1) & 2 == 0 {
                    SIZE - 1 - vert
                } else {
                    vert
                };
                if !g.f[y][x] && i < words.len() * 8 {
                    g.m[y][x] = (words[i >> 3] >> (7 - (i & 7))) & 1 == 1;
                    i += 1;
                }
            }
        }
        right -= 2;
    }
    for y in 0..SIZE {
        for x in 0..SIZE {
            if !g.f[y][x] && (x + y) % 2 == 0 {
                g.m[y][x] = !g.m[y][x];
            }
        }
    }
    Some(g.m)
}

struct Grid {
    m: Vec<Vec<bool>>,
    /// Function modules: finders, timing, alignment and format, never data or mask.
    f: Vec<Vec<bool>>,
}

impl Grid {
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.m[y][x] = dark;
        self.f[y][x] = true;
    }
}

/// Level L (01) and mask 0, with its BCH check bits, masked as the standard says.
fn format_bits() -> u32 {
    let data: u32 = 0b01 << 3;
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    ((data << 10) | rem) ^ 0x5412
}

/// Byte mode: `0100`, an 8-bit length, the bytes, a terminator, then the pad bytes `EC 11`.
fn codewords(bytes: &[u8]) -> Vec<u8> {
    let mut bits = vec![];
    let put = |bits: &mut Vec<bool>, v: u32, n: usize| {
        (0..n).rev().for_each(|i| bits.push((v >> i) & 1 == 1))
    };
    put(&mut bits, 0b0100, 4);
    put(&mut bits, bytes.len() as u32, 8);
    for &b in bytes {
        put(&mut bits, b as u32, 8);
    }
    let room = DATA * 8 - bits.len();
    put(&mut bits, 0, room.min(4));
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut out: Vec<u8> = bits
        .chunks(8)
        .map(|c| c.iter().fold(0, |a, &b| (a << 1) | b as u8))
        .collect();
    for pad in [0xec, 0x11].into_iter().cycle() {
        if out.len() >= DATA {
            break;
        }
        out.push(pad);
    }
    out
}

/// GF(256) with the polynomial 0x11D.
fn mul(x: u8, y: u8) -> u8 {
    let mut z: u32 = 0;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11d);
        z ^= ((y as u32 >> i) & 1) * x as u32;
    }
    z as u8
}

/// The Reed-Solomon check bytes of `data`.
fn ecc(data: &[u8], degree: usize) -> Vec<u8> {
    let mut div = vec![0u8; degree];
    div[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            div[j] = mul(div[j], root);
            if j + 1 < degree {
                div[j] ^= div[j + 1];
            }
        }
        root = mul(root, 2);
    }
    let mut rem = vec![0u8; degree];
    for &b in data {
        let f = b ^ rem.remove(0);
        rem.push(0);
        for (r, d) in rem.iter_mut().zip(&div) {
            *r ^= mul(*d, f);
        }
    }
    rem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_bytes_and_format_bits_match_the_standard() {
        // "HELLO WORLD" at 1-M, the worked example of the standard's tutorials: 16 data and 10 check codewords.
        let data = [
            32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17,
        ];
        assert_eq!(
            ecc(&data, 10),
            [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]
        );
        // The standard's table: level L, mask 0.
        assert_eq!(format_bits(), 0b111011111000100);
    }

    #[test]
    fn a_link_draws_finders_timing_and_both_format_copies_and_reads_back() {
        let link = crate::code::Code::generate(crate::code::CodeKind::Invitation, 0)
            .unwrap()
            .link();
        let m = qr(&link).unwrap();
        assert_eq!((m.len(), m[0].len()), (SIZE, SIZE));
        for (cx, cy) in [(3, 3), (SIZE - 4, 3), (3, SIZE - 4)] {
            assert!(
                m[cy][cx] && !m[cy - 2][cx] && m[cy - 3][cx],
                "a finder at {cx},{cy}"
            );
        }
        assert!((8..SIZE - 8).all(|i| m[6][i] == (i % 2 == 0) && m[i][6] == (i % 2 == 0)));
        assert!(m[SIZE - 8][8], "the dark module");
        let first: u32 = (0..15)
            .map(|i| {
                let (x, y) = match i {
                    0..=5 => (8, i),
                    6 => (8, 7),
                    7 => (8, 8),
                    8 => (7, 8),
                    _ => (14 - i, 8),
                };
                (m[y][x] as u32) << i
            })
            .sum();
        let second: u32 = (0..15)
            .map(|i| {
                (if i < 8 {
                    m[8][SIZE - 1 - i]
                } else {
                    m[SIZE - 15 + i][8]
                } as u32)
                    << i
            })
            .sum();
        assert_eq!((first, second), (format_bits(), format_bits()));
        // Unmask and read the zigzag back: the byte-mode header and the link.
        let mut bits = vec![];
        let mut right = SIZE as i32 - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..SIZE {
                for j in 0..2 {
                    let x = (right - j) as usize;
                    let y = if (right + 1) & 2 == 0 {
                        SIZE - 1 - vert
                    } else {
                        vert
                    };
                    if !is_function(x, y) {
                        bits.push(m[y][x] ^ (x + y).is_multiple_of(2));
                    }
                }
            }
            right -= 2;
        }
        assert_eq!(
            bits.len(),
            70 * 8 + 7,
            "every data module, and the 7 remainder bits"
        );
        let byte = |k: usize| (0..8).fold(0u32, |a, i| (a << 1) | bits[k + i] as u32);
        let nibble = (0..4).fold(0u32, |a, i| (a << 1) | bits[i] as u32);
        assert_eq!((nibble, byte(4)), (0b0100, link.len() as u32));
        let text: Vec<u8> = (0..link.len()).map(|k| byte(12 + 8 * k) as u8).collect();
        assert_eq!(String::from_utf8(text).unwrap(), link);
        assert!(qr(&"x".repeat(54)).is_none() && qr(&"x".repeat(53)).is_some());
    }

    /// Function modules of version 3 written out from the standard's layout, not from the encoder: the three finders
    /// with their separators and format areas, both timing lines, the one alignment pattern.
    fn is_function(x: usize, y: usize) -> bool {
        let (near, far) = (|v: usize| v <= 8, |v: usize| v >= SIZE - 8);
        x == 6
            || y == 6
            || near(x) && near(y)
            || far(x) && near(y)
            || near(x) && far(y)
            || (20..=24).contains(&x) && (20..=24).contains(&y)
    }
}
