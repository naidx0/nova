//! What lies in an archive, one file after the other and never on the disk. Whoever made it is not trusted: how much it holds
//! is counted before anything is unpacked, and nothing grows larger than it said it would.

use std::io::{Read, Seek, SeekFrom};

use flate2::{Crc, Decompress, FlushDecompress, Status};
use zeroize::Zeroizing;

/// So many files, and so much in one of them and in all. Safari saves two for each of its people and three for everybody.
const FILES: usize = 200;
const ONE: usize = 64 << 20;
const ALL: usize = 128 << 20;

#[derive(Debug, PartialEq)]
pub enum Why {
    /// Torn, locked with a password, or in a way that no browser packs.
    Broken,
    TooMuch,
}

pub fn is_one(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

fn number<const N: usize>(bytes: &[u8], at: usize) -> Result<usize, Why> {
    let its = at.checked_add(N).and_then(|end| bytes.get(at..end)).ok_or(Why::Broken)?;
    Ok(its.iter().rev().fold(0, |all, it| all << 8 | usize::from(*it)))
}

fn begins(bytes: &[u8], at: usize, with: &[u8]) -> Result<(), Why> {
    bytes.get(at..).filter(|it| it.starts_with(with)).map(|_| ()).ok_or(Why::Broken)
}

/// How far from its end an archive has to say where the list of its files is.
const END: usize = 22 + 0xffff;
/// To look into, there may be more of them, with a list of this size.
const MANY: usize = 20_000;
const LIST: u64 = 16 << 20;

struct File {
    from: usize,
    packed: usize,
    squeezed: bool,
    locked: bool,
    size: usize,
    sum: usize,
}

/// At the end stands how many there are and where their list begins, and behind that at most a remark.
fn ends(tail: &[u8]) -> Result<(usize, usize), Why> {
    let last = tail.len().saturating_sub(22);
    let end = (0..=last).rev().find(|at| begins(tail, *at, b"PK\x05\x06").is_ok()).ok_or(Why::Broken)?;
    Ok((number::<2>(tail, end + 10)?, number::<4>(tail, end + 16)?))
}

fn listed(list: &[u8], many: usize) -> Result<Vec<File>, Why> {
    let (mut files, mut at) = (vec![], 0);
    for _ in 0..many {
        begins(list, at, b"PK\x01\x02")?;
        let short = |more| number::<2>(list, at + more);
        let long = |more| number::<4>(list, at + more);
        let how = short(10)?;
        let locked = short(8)? & 1 == 1 || !matches!(how, 0 | 8);
        files.push(File {
            from: long(42)?,
            packed: long(20)?,
            squeezed: how == 8,
            locked,
            size: long(24)?,
            sum: long(16)?,
        });
        at += 46 + short(28)? + short(30)? + short(32)?;
    }
    Ok(files)
}

/// The beginning of each file, at most `most` of it, and of those that are locked nothing.
pub fn heads(archive: &mut (impl Read + Seek), most: usize, mut gives: impl FnMut(&[u8])) -> Result<(), Why> {
    let mut read = |from: SeekFrom, most: u64| {
        let mut bytes = Zeroizing::new(vec![]);
        let done = archive.seek(from).and_then(|_| archive.by_ref().take(most).read_to_end(&mut bytes));
        done.map(|_| bytes).map_err(|_| Why::Broken)
    };
    let tail = read(SeekFrom::End(-(END as i64)), END as u64).or_else(|_| read(SeekFrom::Start(0), END as u64))?;
    let (many, from) = ends(&tail)?;
    if many > MANY {
        return Err(Why::TooMuch);
    }
    for it in listed(&read(SeekFrom::Start(from as u64), LIST)?, many)?.iter().filter(|it| !it.locked && it.size > 0) {
        let head = read(SeekFrom::Start(it.from as u64), 30)?;
        begins(&head, 0, b"PK\x03\x04")?;
        let begin = it.from + 30 + number::<2>(&head, 26)? + number::<2>(&head, 28)?;
        let packed = read(SeekFrom::Start(begin as u64), it.packed.min(most) as u64)?;
        if it.squeezed {
            let mut head = Zeroizing::new(Vec::with_capacity(most));
            // It ends in the middle, for there is more of it: what came until then is what is asked for.
            _ = Decompress::new(false).decompress_vec(&packed, &mut head, FlushDecompress::Sync);
            gives(&head);
        } else {
            gives(&packed);
        }
    }
    Ok(())
}

/// `gives` gets what is in each file. A name is not asked for: a browser writes it in the language of the computer.
pub fn each(bytes: &[u8], mut gives: impl FnMut(&[u8])) -> Result<(), Why> {
    let (many, from) = ends(&bytes[bytes.len().saturating_sub(END)..])?;
    if many > FILES {
        return Err(Why::TooMuch);
    }
    let files = listed(bytes.get(from..).ok_or(Why::Broken)?, many)?;
    if files.iter().any(|it| it.locked) {
        return Err(Why::Broken);
    }
    if files.iter().any(|it| it.size > ONE) || files.iter().map(|it| it.size).sum::<usize>() > ALL {
        return Err(Why::TooMuch);
    }
    for it in files.iter().filter(|it| it.size > 0) {
        begins(bytes, it.from, b"PK\x03\x04")?;
        let begin = it.from + 30 + number::<2>(bytes, it.from + 26)? + number::<2>(bytes, it.from + 28)?;
        let whole = unpacks(bytes.get(begin..begin + it.packed).ok_or(Why::Broken)?, it)?;
        let mut sum = Crc::new();
        sum.update(&whole);
        if sum.sum() as usize != it.sum {
            return Err(Why::Broken);
        }
        gives(&whole);
    }
    Ok(())
}

/// Straight into its room, which never grows: there may be passwords in it, and a room left behind is not wiped.
fn unpacks(packed: &[u8], it: &File) -> Result<Zeroizing<Vec<u8>>, Why> {
    let mut whole = Zeroizing::new(Vec::with_capacity(it.size + 1));
    if !it.squeezed {
        whole.extend_from_slice(if packed.len() == it.size { packed } else { return Err(Why::Broken) });
        return Ok(whole);
    }
    let done = Decompress::new(false).decompress_vec(packed, &mut whole, FlushDecompress::Finish);
    match done {
        _ if whole.len() > it.size => Err(Why::TooMuch),
        Ok(Status::StreamEnd) if whole.len() == it.size => Ok(whole),
        _ => Err(Why::Broken),
    }
}

/// An archive as a browser packs it, for the tests. `says`: how large the files are said to be, if not as they are.
#[cfg(test)]
pub fn packs(files: &[(&str, &[u8])], says: Option<u32>) -> Vec<u8> {
    use std::io::Write as _;
    let (mut all, mut list) = (vec![], vec![]);
    let short = |it: usize| (it as u16).to_le_bytes();
    for (name, words) in files {
        let mut packed = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
        packed.write_all(words).expect("it is packed");
        let packed = packed.finish().expect("it is packed");
        let mut sum = Crc::new();
        sum.update(words);
        let mut head = vec![20, 0, 0, 8, 8, 0, 0, 0, 0, 0];
        head.extend(sum.sum().to_le_bytes());
        head.extend((packed.len() as u32).to_le_bytes());
        head.extend(says.unwrap_or(words.len() as u32).to_le_bytes());
        head.extend([short(name.len()), short(0)].concat());
        list.extend([b"PK\x01\x02\x14\x00".as_slice(), &head, &[0; 10], &(all.len() as u32).to_le_bytes()].concat());
        list.extend(name.as_bytes());
        all.extend([b"PK\x03\x04".as_slice(), &head, name.as_bytes(), &packed].concat());
    }
    let from = (all.len() as u32).to_le_bytes();
    let many = short(files.len());
    let end = [b"PK\x05\x06\0\0\0\0".as_slice(), &many, &many, &(list.len() as u32).to_le_bytes(), &from, &[0; 2]];
    all.extend(list);
    all.extend(end.concat());
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8]) -> Result<Vec<Vec<u8>>, Why> {
        let mut all = vec![];
        each(bytes, |it| all.push(it.to_vec())).map(|()| all)
    }

    #[test]
    fn an_archive_gives_what_is_in_it_and_never_more_than_it_says() {
        let two = packs(&[("a", b"bread".as_slice()), ("b", b""), ("c", b"salt")], None);
        assert_eq!(read(&two), Ok(vec![b"bread".to_vec(), b"salt".to_vec()]));
        // Some megabytes of nothing that say to be a few letters.
        let bomb = vec![0; 8 << 20];
        assert_eq!(read(&packs(&[("a", &bomb)], Some(9))), Err(Why::TooMuch));
        assert_eq!(read(&packs(&[("a", b"bread")], Some(6))), Err(Why::Broken));
        // One that is too large, many that are it together, and too many of them. Nothing of it is unpacked.
        assert_eq!(read(&packs(&[("a", b"")], Some((ONE + 1) as u32))), Err(Why::TooMuch));
        assert_eq!(read(&packs(&[("a", b"".as_slice()); 3], Some(ONE as u32))), Err(Why::TooMuch));
        assert_eq!(read(&packs(&vec![("a", b"x".as_slice()); FILES + 1], None)), Err(Why::TooMuch));
        assert_eq!(read(&packs(&vec![("a", b"x".as_slice()); FILES], None)).map(|it| it.len()), Ok(FILES));
    }

    #[test]
    fn an_archive_that_is_torn_anywhere_is_refused_and_ends_nothing() {
        let whole = packs(&[("a", b"bread and butter".as_slice()), ("b", b"salt")], None);
        for at in 0..whole.len() {
            assert_eq!(read(&whole[..at]), Err(Why::Broken), "cut at {at}");
            // Any answer is good that is one.
            for with in [0, 0x7f, 0xff] {
                let mut torn = whole.clone();
                torn[at] = with;
                _ = read(&torn);
            }
        }
        let mut locked = whole.clone();
        let list = whole.windows(4).position(|it| it == b"PK\x01\x02").expect("a list");
        locked[list + 8] |= 1;
        assert_eq!(read(&locked), Err(Why::Broken));
    }
}
