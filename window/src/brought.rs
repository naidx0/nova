//! Finished shaders that this program brings along, so that the first window ever comes as fast as any other.
//!
//! Windows compiles what the graphics card runs, one shader alone for 15 seconds, and the kit keeps the result under a name
//! made of the source, and of the path, the size and the date of the compiler on this computer. So nobody can bring a finished
//! folder. But whoever knows the sources can give each result its name here, and that is what `shaders.bin` holds: every
//! source with what came of it. It is written by `examples/shaders.rs`. What a card asks for and is not in it is compiled as
//! before. The small ones that Windows draws with when there is no card lie by themselves, in `shaders-small.bin`: the driver of a
//! card keeps what it made of the others, and `card.rs` goes by their sum. `shaders-known.bin` says which of them belong to which
//! shader of the kit, so that no start has to translate those to find out.

use std::io::{Read, Write};

use flate2::{Compression, bufread::DeflateDecoder, write::DeflateEncoder};

/// One call to the compiler, and its answer.
#[derive(Clone, Debug, PartialEq)]
pub struct One {
    pub source: String,
    pub entry: String,
    pub profile: String,
    pub flags: u32,
    pub code: Vec<u8>,
}

/// All of them as one file.
#[allow(dead_code, reason = "only the example writes")]
pub fn packed(mut all: Vec<One>) -> Vec<u8> {
    // What is nearly the same stands together, and packs well.
    all.sort_by(|a, b| (&a.source, &a.entry, &a.profile).cmp(&(&b.source, &b.entry, &b.profile)));
    all.dedup();
    let mut to = DeflateEncoder::new(vec![], Compression::best());
    for it in &all {
        for piece in
            [it.source.as_bytes(), it.entry.as_bytes(), it.profile.as_bytes(), &it.flags.to_le_bytes(), &it.code]
        {
            let long = u32::try_from(piece.len()).expect("small enough").to_le_bytes();
            to.write_all(&long).and_then(|()| to.write_all(piece)).expect("it goes into memory");
        }
    }
    to.finish().expect("it goes into memory")
}

/// The other way. `None`: this is no such file.
pub fn unpacked(bytes: &[u8]) -> Option<Vec<One>> {
    ones(bytes).collect()
}

/// The same, one after the other: all at once they take ten times the room of the file. What is no such file ends with `None`.
pub fn ones(bytes: &[u8]) -> Ones<'_> {
    Ones(Some(DeflateDecoder::new(bytes)))
}

pub struct Ones<'a>(Option<DeflateDecoder<&'a [u8]>>);

impl Ones<'_> {
    /// How much of the file is still to be read.
    #[cfg(test)]
    fn left(&self) -> usize {
        self.0.as_ref().map_or(0, |it| it.get_ref().len())
    }
}

impl Iterator for Ones<'_> {
    type Item = Option<One>;

    fn next(&mut self) -> Option<Self::Item> {
        let from = self.0.as_mut()?;
        let mut long = [0; 4];
        let one = match from.read(&mut long[..1]) {
            Ok(0) => None,
            Ok(_) => Some(from.read_exact(&mut long[1..]).ok().and_then(|()| one(from, long))),
            Err(_) => Some(None),
        };
        if !matches!(one, Some(Some(_))) {
            self.0 = None;
        }
        one
    }
}

/// Its source is so `long`.
fn one(from: &mut impl Read, long: [u8; 4]) -> Option<One> {
    let source = String::from_utf8(piece(from, long)?).ok()?;
    let mut next = || {
        let mut long = [0; 4];
        from.read_exact(&mut long).ok()?;
        piece(from, long)
    };
    let (entry, profile) = (String::from_utf8(next()?).ok()?, String::from_utf8(next()?).ok()?);
    let flags = u32::from_le_bytes(*next()?.first_chunk()?);
    Some(One { source, entry, profile, flags, code: next()? })
}

fn piece(from: &mut impl Read, long: [u8; 4]) -> Option<Vec<u8>> {
    let long = u32::from_le_bytes(long) as usize;
    // Nobody takes the word of a broken file for how much room it needs.
    let mut all = Vec::with_capacity(long.min(1 << 20));
    (from.take(long as u64).read_to_end(&mut all).ok()? == long).then_some(all)
}

/// Which kit these come from, what of it takes part, and the sum of the ribbon's own: another one can ask for others.
/// `shaders.from` keeps it beside them.
#[allow(dead_code, reason = "for the example that writes them, and for a test")]
pub fn kit() -> String {
    let lock = include_str!("../Cargo.lock");
    let from = lock.lines().find(|it| it.starts_with("source = \"git+https://github.com/stencil-hq/tern"));
    let start = include_str!("start.rs");
    let mut with: Vec<_> = start.split("plugins = [").skip(1).filter_map(|it| it.split(']').next()).collect();
    with.dedup();
    let ribbon = include_str!("ribbon/ribbon.wgsl").bytes().filter(|it| *it != b'\r');
    let ribbon = ribbon.fold(0xcbf2_9ce4_8422_2325_u64, |all, b| (all ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{}\n{}\nribbon.wgsl {ribbon:016x}\n", from.unwrap_or_default(), with.join("; "))
}

/// One value that goes into or out of a shader.
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub name: String,
    pub index: u32,
    /// The system gives this one, and no buffer holds it.
    pub system: bool,
    /// Else it is a whole number.
    pub float: bool,
    place: u32,
}

impl One {
    /// What goes into it, or out of it.
    pub fn values(&self, out: bool) -> Vec<Value> {
        let part = if out { b"OSGN" } else { b"ISGN" };
        let read = || -> Option<Vec<Value>> {
            let at = self.code.windows(4).position(|it| it == part)?;
            let part = self.code.get(at + 8..)?;
            let number = |at: usize| Some(u32::from_le_bytes(*part.get(at..)?.first_chunk()?));
            (0..number(0)? as usize)
                .map(|n| {
                    let row = |n_th: usize| number(8 + 24 * n + 4 * n_th);
                    let name = part.get(row(0)? as usize..)?.split(|it| *it == 0).next()?;
                    let name = String::from_utf8(name.to_vec()).ok()?;
                    Some(Value { name, index: row(1)?, system: row(2)? != 0, float: row(3)? == 3, place: row(4)? })
                })
                .collect()
        };
        read().unwrap_or_default()
    }

    /// Whether it colours points, in a picture with one sample for each.
    pub fn colours(&self) -> bool {
        self.profile.starts_with("ps") && !self.source.contains("sample ")
    }

    /// Whether it takes the place of a whole one where Windows draws without a graphics card, and never on a card.
    pub fn is_small(&self) -> bool {
        match &*self.entry {
            "fs_painted_box" | "fs_painted_fill" | "fs_painted_path" | "fs_solid_path" | "fs_solid_stroke" => true,
            "fs_one_color" | "fs_sense" | "fs_painted_text" | "fs_moving_text" => true,
            "fs_comp_flat" => self.source.contains("LOCAL_SHAPES = true"),
            "fs_fill" => self.source.contains("SHAPE_CLIPS = true"),
            _ => false,
        }
    }

    /// The empty window draws paths for its icons. The other primitive shader, for shapes without paths, can wait.
    /// The filter is easy to miss in the trace. Without it the first frame takes 100 ms longer on a cold driver.
    pub fn is_first(&self) -> bool {
        self.colours()
            && match &*self.entry {
                "fs_comp" | "fs_comp_blit" | "fs_comp_flat" | "fs_fill" | "fs_filter" | "fs_solid" | "fs_text" => true,
                "fs_prim" => self.source.contains("mesh_paint(") && self.source.contains("RETAINED_PATHS = true"),
                _ => false,
            }
    }

    /// The one of these that gives it everything it asks for.
    pub fn partner<'a>(&self, all: &'a [Self]) -> Option<&'a Self> {
        let asks = self.values(false);
        all.iter().filter(|it| it.profile.starts_with("vs")).find(|it| {
            let gives = it.values(true);
            asks.iter().all(|ask| {
                ask.system || gives.iter().any(|it| (&it.name, it.index, it.place) == (&ask.name, ask.index, ask.place))
            })
        })
    }
}

/// These run on every system, because the kit changes on every system.
#[cfg(test)]
mod tests {
    use super::{One, ones, unpacked};

    const FILES: [&[u8]; 2] = [include_bytes!("shaders.bin"), include_bytes!("shaders-small.bin")];

    fn all() -> Vec<One> {
        unpacked(FILES[0]).unwrap()
    }

    fn small() -> Vec<One> {
        unpacked(FILES[1]).unwrap()
    }

    #[test]
    fn every_bundled_record_matches_the_previous_decoder() {
        use std::io::Read;

        fn previous(bytes: &[u8]) -> Option<Vec<One>> {
            let mut all = vec![];
            flate2::read::DeflateDecoder::new(bytes).read_to_end(&mut all).ok()?;
            let mut left = &all[..];
            let mut piece = || {
                let long = u32::from_le_bytes(*left.split_off(..4)?.first_chunk()?);
                left.split_off(..long as usize).map(<[u8]>::to_vec)
            };
            let mut ones = vec![];
            while let Some(source) = piece() {
                let mut text = || String::from_utf8(piece()?).ok();
                let (entry, profile) = (text()?, text()?);
                let flags = u32::from_le_bytes(*piece()?.first_chunk()?);
                ones.push(One { source: String::from_utf8(source).ok()?, entry, profile, flags, code: piece()? });
            }
            Some(ones)
        }

        for bytes in FILES {
            let expected = previous(bytes).unwrap();
            let actual = unpacked(bytes).unwrap();
            assert!(!expected.is_empty());
            assert_eq!(actual.len(), expected.len());
            for (index, (new, old)) in actual.iter().zip(&expected).enumerate() {
                assert!(new == old, "different shader at {index}: {}", old.entry);
            }
        }
    }

    /// All at once they took ten times the room of the file, and the heap of Windows keeps what a start needed for a moment:
    /// 5 MB, for as long as that window was open.
    #[test]
    fn what_is_brought_is_unpacked_one_after_the_other() {
        for bytes in FILES {
            let mut ones = ones(bytes);
            assert!(ones.next().flatten().is_some());
            let left = ones.left() as f64 / bytes.len() as f64;
            assert!(left > 0.8, "{:.0} % of the file was read for the first of them", 100.0 * (1.0 - left));
        }
    }

    /// Each shader that the kit knows leads to two of these, and nothing was brought to which none leads.
    #[test]
    fn what_is_known_leads_to_all_that_was_brought() {
        use std::collections::BTreeSet;
        let name = |it: One| stencil_ui::gfx::gpu::cache::digest(&(it.source, it.entry)).map(u64::to_le_bytes).concat();
        let brought: BTreeSet<_> = all().into_iter().chain(small()).map(name).collect();
        let (known, rest) = include_bytes!("shaders-known.bin").as_chunks::<66>();
        assert!(!known.is_empty() && rest.is_empty());
        let leads: BTreeSet<_> = known.iter().flat_map(|it| [it[32..48].to_vec(), it[48..64].to_vec()]).collect();
        assert_eq!(leads.difference(&brought).count(), 0, "nobody brings what these lead to");
        assert_eq!(brought.difference(&leads).count(), 0, "so many would be found by translating alone");
    }

    /// Who has a card waits half a second when `shaders.bin` changes, for its driver sees them all once more.
    #[test]
    fn what_draws_without_a_card_lies_by_itself() {
        let named = |all: Vec<One>, small| -> Vec<_> {
            all.into_iter().filter(|it| it.is_small() != small).map(|it| it.entry).collect()
        };
        assert_eq!(named(all(), false), Vec::<String>::new(), "small ones among the whole");
        assert_eq!(named(small(), true), Vec::<String>::new(), "others among the small");
    }

    #[test]
    fn a_shader_can_expand_far_beyond_the_usual_ratio() {
        let shader = One {
            source: "a".repeat(128 * 1024),
            entry: "main".into(),
            profile: "ps".into(),
            flags: 0x1234_5678,
            code: vec![0, 255, 0],
        };
        let bytes = super::packed(vec![shader.clone()]);
        assert!(bytes.len() * 100 < shader.source.len());
        assert_eq!(unpacked(&bytes), Some(vec![shader]));
    }

    #[test]
    fn only_the_first_four_flag_bytes_count_and_all_four_are_required() {
        use super::{Compression, DeflateEncoder, Write};

        let decode = |flags: &[u8]| {
            let mut to = DeflateEncoder::new(vec![], Compression::fast());
            for piece in [b"src".as_slice(), b"main", b"ps", flags, b"code"] {
                to.write_all(&u32::try_from(piece.len()).unwrap().to_le_bytes()).unwrap();
                to.write_all(piece).unwrap();
            }
            unpacked(&to.finish().unwrap())
        };
        let exact = decode(&[1, 2, 3, 4]).unwrap();
        assert_eq!(exact[0].flags, 0x0403_0201);
        assert_eq!(decode(&[1, 2, 3, 4, 5]), Some(exact));
        assert_eq!(decode(&[1, 2, 3]), None);
    }

    /// The kit cannot say on a Mac what it compiles on Windows, but a Mac sees that it is another kit. When this is red, on
    /// Windows: `cargo run --example shaders -- src/shaders.bin`, and commit both files. The ribbon is one of them.
    #[test]
    fn they_were_written_with_this_kit() {
        assert_eq!(
            include_str!("shaders.from").replace('\r', ""),
            super::kit(),
            "the shaders are to be written anew, on Windows"
        );
    }

    /// The kit draws with one sample for a dot and with several, and each needs a program of its own. One that is not here takes
    /// the compiler of Windows more than ten seconds.
    #[test]
    fn the_ribbon_was_brought_for_one_sample_and_for_several() {
        for (what, all) in [("whole", all()), ("small", small())] {
            let its: Vec<_> = all.into_iter().filter(|it| it.source.contains("rb_sheet")).collect();
            let several = its.iter().filter(|it| it.source.contains("sample float2 p")).count();
            assert_eq!((its.len() - several, several), (1, 1), "{what}: with one sample, and with several");
        }
    }

    /// The bytes that its arrays take where it works out which row it wants, and how many registers it has beside them. The first number
    /// of each step says what it is and how long.
    fn arrays(it: &One) -> (u32, u32) {
        let number = |at: usize| u32::from_le_bytes(*it.code[at..].first_chunk().unwrap());
        let mut parts = (0..number(28) as usize).map(|n| number(32 + 4 * n) as usize);
        let steps = parts.find(|at| matches!(&it.code[*at..at + 4], b"SHEX" | b"SHDR")).unwrap() + 8;
        let end = steps + 4 * number(steps + 4) as usize;
        let (mut at, mut bytes, mut registers) = (steps + 8, 0, 0);
        while at < end {
            let first = number(at);
            let long = match first & 0x7ff {
                // Plain numbers stand behind it, and the next one says how many.
                53 => number(at + 4),
                _ => first >> 24 & 0x7f,
            };
            match first & 0x7ff {
                104 => registers = number(at + 4),
                105 => bytes += 16 * number(at + 8),
                _ => {}
            }
            at += 4 * long.max(1) as usize;
        }
        assert_eq!(at, end, "{}: nobody can read this one", it.entry);
        (bytes, registers)
    }

    /// A card has room in its memory for such an array in every thread that it can run at once, and its driver keeps that for good: the
    /// 960 bytes that the ribbon had took 35 MB on a GeForce RTX 2060 Super, as soon as the first one was seen.
    #[test]
    fn none_of_them_has_an_array_that_takes_memory_for_every_thread_of_a_card() {
        let all: Vec<_> = all().into_iter().chain(small()).collect();
        let read = all.iter().filter(|it| arrays(it).1 > 0).count();
        assert!(read * 10 > all.len() * 9, "only {read} say how many registers they have, so this test sees nothing");
        let takes = |it: &One| {
            let what = if it.source.contains("rb_sheet") { "the ribbon" } else { "the kit" };
            Some(format!("{what}, {}: {} bytes", it.entry, arrays(it).0)).filter(|_| arrays(it).0 > 0)
        };
        assert_eq!(all.iter().filter_map(takes).collect::<Vec<_>>(), Vec::<String>::new());
    }

    #[test]
    fn everything_that_colours_can_be_drawn_with() {
        let all = all();
        let alone: Vec<_> = all
            .iter()
            .chain(&small())
            .filter(|it| it.colours() && it.partner(&all).is_none())
            .map(|it| it.entry.clone())
            .collect();
        assert!(alone.is_empty(), "nothing to draw them with: {alone:?}");
    }

    #[test]
    fn the_first_start_only_draws_what_the_empty_window_uses() {
        let mut first: Vec<_> = all().into_iter().filter(One::is_first).collect();
        first.sort_by(|a, b| a.entry.cmp(&b.entry));
        assert_eq!(
            first.iter().map(|it| &*it.entry).collect::<Vec<_>>(),
            ["fs_comp", "fs_comp_blit", "fs_comp_flat", "fs_fill", "fs_filter", "fs_prim", "fs_solid", "fs_text"]
        );
        assert!(first.iter().any(|it| it.entry == "fs_prim" && it.source.contains("RETAINED_PATHS = true")));
    }

    #[test]
    fn what_the_first_picture_needs_is_among_them() {
        // A window opened on existing work can still need all fifteen, even when the first empty one does not.
        let two = ["fs_prim"; 2];
        let rest = [
            "fs_comp",
            "fs_comp_blit",
            "fs_comp_flat",
            "fs_copy",
            "fs_fill",
            "fs_filter",
            "fs_image",
            "fs_rect",
            "fs_shadow",
            "fs_solid",
            "fs_text",
            "fs_text_lcd_darken",
            "fs_text_lcd_ink",
        ];
        let mut asked: Vec<_> = two.into_iter().chain(rest).collect();
        asked.sort_unstable();
        let mut first: Vec<_> = all()
            .into_iter()
            .filter(|it| {
                it.colours()
                    && (rest.contains(&&*it.entry) || it.entry == "fs_prim" && it.source.contains("mesh_paint("))
            })
            .map(|it| it.entry)
            .collect();
        first.sort();
        assert_eq!(first, asked);
    }
}
