//! The update a start refused, kept for Settings, General, Updates to say once. A start runs before any window, so the
//! refusal waits in the data folder as one of Nova's own sentences; a later update that goes in clears it.

use std::path::{Path, PathBuf};

use super::{Applied, BUSY, LINKED, UNVERIFIED, UNWITHDRAWN};

/// What a start that dropped an update says when its reason is not one of the sentences below.
pub const DROPPED: &str =
    "Nova could not install the update it had downloaded, so it was not installed.";

/// The refusals a start says in its own words; any other error reads as [`DROPPED`].
const SAID: &[&str] = &[UNVERIFIED, LINKED, BUSY, UNWITHDRAWN];

/// The longest text read back: a sentence of [`SAID`] fits many times over.
const MAX_READ: u64 = 1024;

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("update-refused.txt")
}

/// The sentence a person reads for a start's `error`: one of Nova's refusals as it is, anything else [`DROPPED`].
pub fn words(error: &str) -> &'static str {
    SAID.iter()
        .find(|s| **s == error.trim())
        .copied()
        .unwrap_or(DROPPED)
}

/// Runs a start's [`super::apply_pending`]: a refusal is kept for Settings, an update that goes in clears the one kept.
pub fn apply_at_start(data_dir: &Path, exe: &Path, current: &str) -> Result<Applied, String> {
    let r = super::apply_pending(data_dir, exe, current);
    note(data_dir, &r);
    r
}

/// Keeps a start's refusal, or clears the one kept when an update went in.
fn note(data_dir: &Path, r: &Result<Applied, String>) {
    match r {
        Err(e) => keep(data_dir, e),
        Ok(Applied::Replaced(_)) => clear(data_dir),
        Ok(Applied::Nothing) => {}
    }
}

/// Keeps a start's refusal `error` as its sentence ([`words`]).
pub fn keep(data_dir: &Path, error: &str) {
    let _ = std::fs::write(file(data_dir), words(error));
}

/// The refusal a start kept, as its sentence ([`words`] again, so nothing but Nova's own words is shown).
pub fn kept(data_dir: &Path) -> Option<&'static str> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(file(data_dir))
        .ok()?
        .take(MAX_READ)
        .read_to_string(&mut text)
        .ok()?;
    Some(words(&text))
}

/// The refusal was shown, or an update went in: nothing is kept.
pub fn clear(data_dir: &Path) {
    let _ = std::fs::remove_file(file(data_dir));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each refusal a start says comes back as it is; an error from the system, a file that is not Nova's words and a
    /// file past the limit read as the one plain sentence; nothing kept reads as none, and clear removes it.
    #[test]
    fn a_kept_refusal_reads_back_only_in_novas_words() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        assert_eq!(kept(d), None);
        for s in SAID {
            std::fs::write(file(d), words(s)).unwrap();
            assert_eq!(kept(d), Some(*s));
        }
        for other in ["Permission denied (os error 13)", "<b>Click here</b>", ""] {
            std::fs::write(file(d), words(other)).unwrap();
            assert_eq!(kept(d), Some(DROPPED), "{other}");
            std::fs::write(file(d), other).unwrap();
            assert_eq!(
                kept(d),
                Some(DROPPED),
                "a file not written by Nova: {other}"
            );
        }
        std::fs::write(file(d), "x".repeat(MAX_READ as usize * 4)).unwrap();
        assert_eq!(
            kept(d),
            Some(DROPPED),
            "a file past the limit is not read whole"
        );
        clear(d);
        assert_eq!(kept(d), None);
        clear(d);
    }

    /// A start whose update folder is a link refuses aloud ([`LINKED`]) and keeps the sentence; a start with nothing
    /// staged keeps nothing new, and the kept one stays until it is shown.
    #[cfg(unix)]
    #[test]
    fn a_start_that_refuses_keeps_its_sentence() {
        let dir = tempfile::tempdir().unwrap();
        let (data, elsewhere) = (dir.path().join("data"), dir.path().join("elsewhere"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        let exe = dir.path().join("app").join("sequence");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "old").unwrap();
        assert_eq!(
            apply_at_start(&data, &exe, "0.1.0"),
            Ok(Applied::Nothing),
            "control: nothing staged"
        );
        assert_eq!(
            kept(&data),
            None,
            "control: a start that refused nothing keeps nothing"
        );
        let up = super::super::updates_dir(&data);
        std::fs::remove_dir_all(&up).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &up).unwrap();
        assert_eq!(
            apply_at_start(&data, &exe, "0.1.0"),
            Err(LINKED.to_string())
        );
        assert_eq!(kept(&data), Some(LINKED));
        assert_eq!(
            std::fs::read_to_string(&exe).unwrap(),
            "old",
            "the install as it was"
        );
        assert_eq!(
            apply_at_start(&data, &exe, "0.1.0"),
            Err(LINKED.to_string()),
            "said again at the next start"
        );
        note(&data, &Ok(Applied::Nothing));
        assert_eq!(
            kept(&data),
            Some(LINKED),
            "a start with nothing to say leaves the kept one for Settings"
        );
        note(&data, &Ok(Applied::Replaced(exe.clone())));
        assert_eq!(kept(&data), None, "a later update that goes in clears it");
    }
}
