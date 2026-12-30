//! How many pictures the window drew in each second and how long the longest wait for one was, in milliseconds: `pictures 60
//! 17`. And of each piece of words how many letters, how long after the one before it it came, and how long until its last word
//! was drawn: `piece 26 120 210`. For whoever has to know how words come on a computer that nobody of us sees. Only where
//! somebody made a folder `pieces` in Nova's own, as for `nova-host/src/pieces.rs`. Numbers, and nothing else.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::flow::Ways;

/// So often it looks whether somebody wants to know.
const LOOKS: Duration = Duration::from_secs(10);
const SECOND: Duration = Duration::from_secs(1);
/// The file does not grow beyond so many bytes. That is some days.
const FULL: u64 = 4_000_000;

#[derive(Default)]
pub struct Counted {
    looked: Option<Instant>,
    to: Option<File>,
    /// Since when it counts.
    from: Option<Instant>,
    many: u32,
    before: Option<Instant>,
    longest: Duration,
}

impl Counted {
    pub fn picture(&mut self, folder: &Path, now: Instant, ways: &mut Option<Ways>) {
        if self.looked.is_none_or(|it| now - it >= LOOKS) {
            self.looked = Some(now);
            let file = folder.join("pieces");
            let small = |it: &File| it.metadata().is_ok_and(|it| it.len() < FULL);
            let open = |it: std::path::PathBuf| OpenOptions::new().create(true).append(true).open(it).ok();
            self.to = file.is_dir().then(|| open(file.join("pictures.txt"))).flatten().filter(small);
            *ways = self.to.is_some().then(|| ways.take().unwrap_or_default());
        }
        let Some(file) = &mut self.to else { return };
        for (letters, since, way) in ways.iter_mut().flat_map(|it| it.gone.drain(..)) {
            let _ = writeln!(file, "piece {letters} {:.0} {:.0}", since * 1000.0, way * 1000.0);
        }
        let from = *self.from.get_or_insert(now);
        if now - from >= SECOND {
            // It is only for who measures: what cannot be written is not worth a word on the way of a picture.
            let _ = writeln!(file, "pictures {} {}", self.many, self.longest.as_millis());
            (self.from, self.many, self.longest) = (Some(now), 0, Duration::ZERO);
            // Nobody waited for one while there was nothing to draw.
            self.before = self.before.filter(|it| now - *it < SECOND);
        }
        self.many += 1;
        if let Some(before) = self.before.replace(now) {
            self.longest = self.longest.max(now - before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_counted_only_where_somebody_asks() {
        let folder = tempfile::tempdir().unwrap();
        let (to, begins) = (folder.path().join("pieces"), Instant::now());
        let (mut it, mut ways) = (Counted::default(), None);
        let mut plays = |from: u64, to: u64| {
            (from..to).for_each(|ms| it.picture(folder.path(), begins + Duration::from_millis(ms * 20), &mut ways));
        };
        plays(0, 400);
        assert!(!to.exists(), "nobody asked");
        std::fs::create_dir(&to).unwrap();
        plays(400, 651);
        let all = std::fs::read_to_string(to.join("pictures.txt")).unwrap();
        // It looks again at the tenth second.
        assert_eq!(all, "pictures 50 20\n".repeat(3));
        ways.as_mut().expect("the flow is asked too").gone.push((26, 0.12, 0.21));
        it.picture(folder.path(), begins + Duration::from_secs(14), &mut ways);
        let all = std::fs::read_to_string(to.join("pictures.txt")).unwrap();
        assert!(all.contains("piece 26 120 210\n") && ways.unwrap().gone.is_empty(), "{all}");
    }
}
