//! A JPEG of plain dots, as its first part (T.81) has it and nothing more. A library for it is 150 KB of the engine.

/// How many codes there are of each length, and what they stand for: the tables that the standard gives as an example.
const FIRST: ([u8; 16], [u8; 12]) =
    ([0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
const REST: ([u8; 16], [u8; 162]) = (
    [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d],
    *b"\x01\x02\x03\x00\x04\x11\x05\x12\x21\x31\x41\x06\x13\x51\x61\x07\x22\x71\x14\x32\x81\x91\xa1\x08\
       \x23\x42\xb1\xc1\x15\x52\xd1\xf0\x24\x33\x62\x72\x82\x09\x0a\x16\x17\x18\x19\x1a\x25\x26\x27\x28\
       \x29\x2a\x34\x35\x36\x37\x38\x39\x3a\x43\x44\x45\x46\x47\x48\x49\x4a\x53\x54\x55\x56\x57\x58\x59\
       \x5a\x63\x64\x65\x66\x67\x68\x69\x6a\x73\x74\x75\x76\x77\x78\x79\x7a\x83\x84\x85\x86\x87\x88\x89\
       \x8a\x92\x93\x94\x95\x96\x97\x98\x99\x9a\xa2\xa3\xa4\xa5\xa6\xa7\xa8\xa9\xaa\xb2\xb3\xb4\xb5\xb6\
       \xb7\xb8\xb9\xba\xc2\xc3\xc4\xc5\xc6\xc7\xc8\xc9\xca\xd2\xd3\xd4\xd5\xd6\xd7\xd8\xd9\xda\xe1\xe2\
       \xe3\xe4\xe5\xe6\xe7\xe8\xe9\xea\xf1\xf2\xf3\xf4\xf5\xf6\xf7\xf8\xf9\xfa",
);

struct Bits {
    to: Vec<u8>,
    left: u32,
    many: u32,
}

impl Bits {
    fn put(&mut self, (code, long): (u32, u32)) {
        for n in (0..long).rev() {
            (self.left, self.many) = (self.left << 1 | code >> n & 1, self.many + 1);
            if self.many == 8 {
                self.to.push(self.left as u8);
                // After a full byte a nought says that it is no mark.
                if self.left == 255 {
                    self.to.push(0);
                }
                (self.left, self.many) = (0, 0);
            }
        }
    }
}

/// The code for each thing, with its length.
fn codes(lengths: &[u8; 16], what: &[u8]) -> [(u32, u32); 256] {
    let (mut all, mut code, mut what) = ([(0, 0); 256], 0, what.iter());
    for (long, many) in (1..).zip(lengths) {
        for it in what.by_ref().take(usize::from(*many)) {
            all[usize::from(*it)] = (code, long);
            code += 1;
        }
        code <<= 1;
    }
    all
}

/// `dots`: four bytes each, the last is not looked at.
pub fn write(dots: &[u8], wide: usize, high: usize) -> Vec<u8> {
    // From the coarse to the fine, along the slants.
    let mut order: Vec<(usize, usize)> = (0..64).map(|n| (n % 8, n / 8)).collect();
    order.sort_by_key(|(u, v)| (u + v, if (u + v) % 2 == 0 { *u } else { *v }));
    // The finer something is, the less of it is kept, and of colour less than of light.
    let keeps =
        [0, 1].map(|colour| order.iter().map(|(u, v)| (4 + (u + v) * (3 + 4 * colour)) as u8).collect::<Vec<_>>());

    let mut to = vec![0xff, 0xd8];
    let mut part = |mark: u8, all: &[&[u8]]| {
        let all = all.concat();
        to.extend([0xff, mark]);
        to.extend((all.len() as u16 + 2).to_be_bytes());
        to.extend(all);
    };
    part(0xdb, &[&[0], &keeps[0], &[1], &keeps[1]]);
    let size = [(high as u16).to_be_bytes(), (wide as u16).to_be_bytes()].concat();
    part(0xc0, &[&[8], &size, &[3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]]);
    part(0xc4, &[&[0], &FIRST.0, &FIRST.1, &[0x10], &REST.0, &REST.1]);
    part(0xda, &[&[3, 1, 0, 2, 0, 3, 0, 0, 63, 0]]);

    let (first, rest) = (codes(&FIRST.0, &FIRST.1), codes(&REST.0, &REST.1));
    let mut waves = [[0f32; 8]; 8];
    for (u, wave) in waves.iter_mut().enumerate() {
        let full = if u == 0 { 0.125f32.sqrt() } else { 0.5 };
        for (x, it) in wave.iter_mut().enumerate() {
            *it = full * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos();
        }
    }
    let mut bits = Bits { to, left: 0, many: 0 };
    // A number is how many bits it has, and then these. One below nought is one less.
    let sized = |it: i32| {
        let long = 32 - it.unsigned_abs().leading_zeros();
        (long, ((if it < 0 { it - 1 } else { it }) as u32 & ((1 << long) - 1), long))
    };
    let mut last = [0; 3];
    for (top, left) in (0..high).step_by(8).flat_map(|y| (0..wide).step_by(8).map(move |x| (y, x))) {
        for (part, last) in last.iter_mut().enumerate() {
            let mut lines = [[0f32; 8]; 8];
            for (y, line) in lines.iter_mut().enumerate() {
                let row = [0, 1, 2, 3, 4, 5, 6, 7].map(|x| {
                    // What goes over the edge is as the edge.
                    let at = ((top + y).min(high - 1) * wide + (left + x).min(wide - 1)) * 4;
                    let [r, g, b] = [dots[at], dots[at + 1], dots[at + 2]].map(f32::from);
                    match part {
                        0 => 0.299 * r + 0.587 * g + 0.114 * b - 128.0,
                        1 => -0.1687 * r - 0.3313 * g + 0.5 * b,
                        _ => 0.5 * r - 0.4187 * g - 0.0813 * b,
                    }
                });
                *line = waves.map(|wave| (0..8).map(|x| wave[x] * row[x]).sum());
            }
            let mut none = 0;
            for (n, (u, v)) in order.iter().enumerate() {
                let it: f32 = (0..8).map(|y| waves[*v][y] * lines[y][*u]).sum();
                let it = (it / f32::from(keeps[part.min(1)][n])).round() as i32;
                if n == 0 {
                    let (long, all) = sized(it - *last);
                    bits.put(first[long as usize]);
                    bits.put(all);
                    *last = it;
                } else if it == 0 {
                    none += 1;
                } else {
                    while none > 15 {
                        bits.put(rest[0xf0]);
                        none -= 16;
                    }
                    let (long, all) = sized(it);
                    bits.put(rest[none << 4 | long as usize]);
                    bits.put(all);
                    none = 0;
                }
            }
            if none > 0 {
                bits.put(rest[0]);
            }
        }
    }
    bits.put((0x7f, 7));
    bits.to.extend([0xff, 0xd9]);
    bits.to
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    /// Read again by the library of somebody else.
    #[test]
    fn what_is_written_is_read_as_it_was() {
        for (wide, high) in [(420, 228), (421, 9), (1, 1), (8, 17)] {
            let hue = |n: usize| {
                [n % wide * 255 / wide, n / wide * 255 / high, n % wide / 40 % 2 * 200, 255].map(|it| it as u8)
            };
            let dots: Vec<u8> = (0..wide * high).flat_map(hue).collect();
            let all = super::write(&dots, wide, high);
            let seen = image::load_from_memory(&all).unwrap().to_rgba8();
            assert_eq!(seen.dimensions(), (wide as u32, high as u32));
            let off: u64 = seen.iter().zip(&dots).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
            assert!(off < 5 * dots.len() as u64, "{wide} by {high}: {} for each", off as f32 / dots.len() as f32);
        }
    }

    /// One wave alone has nothing before it but a long nothing, of every length there is.
    #[test]
    fn each_wave_is_written_alone() {
        for n in 1..64 {
            let wave = |at: usize, u: usize| ((2 * at + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos();
            let dots: Vec<u8> =
                (0..64).flat_map(|it| [(128.0 + 100.0 * wave(it % 8, n % 8) * wave(it / 8, n / 8)) as u8; 4]).collect();
            let seen = image::load_from_memory(&super::write(&dots, 8, 8)).unwrap().to_rgba8();
            let off = seen.pixels().zip(dots.chunks(4)).map(|(a, b)| a.0[0].abs_diff(b[0])).max();
            assert!(off < Some(30), "wave {n}: {off:?}");
        }
    }

    /// The hardest there is: every dot is black or white, and every number large.
    #[test]
    fn noise_is_written_too() {
        let dots: Vec<u8> =
            (0..64 * 64u32).flat_map(|n| [if n.wrapping_mul(2_654_435_761) >> 31 == 0 { 0 } else { 255 }; 4]).collect();
        let seen = image::load_from_memory(&super::write(&dots, 64, 64)).unwrap().to_rgba8();
        let same = seen.pixels().zip(dots.chunks(4)).filter(|(a, b)| (a.0[0] > 127) == (b[0] > 127)).count();
        assert!(same > 64 * 64 * 95 / 100, "{same}");
    }
}
