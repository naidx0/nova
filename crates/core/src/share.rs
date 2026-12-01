//! Send to (docs/plans/pages-share-plan.md, slice 4): a Page, a doc or a passage of a chat goes into another
//! conversation (a Pilot's DM, a group chat) in one step. An artifact arrives as a copy, a new artifact in the
//! target thread with the newest version's content, so its chip opens there as it did where it was made. A passage
//! arrives as the person's own message, quoted, with where it came from.
use crate::artifacts::Artifact;
use crate::store::{Result, Store};

/// The person's line that comes with a sent artifact.
pub fn sent_line(title: &str) -> String {
    format!("Sent \u{201c}{title}\u{201d}")
}

/// A passage as the person's quoted message, with the conversation it came from when it has a title.
pub fn quoted(text: &str, from: Option<&str>) -> String {
    let body = format!("\u{201c}{}\u{201d}", text.trim());
    match from.map(str::trim).filter(|f| !f.is_empty()) {
        Some(f) => format!("{body}\nFrom {f}"),
        None => body,
    }
}

impl Store {
    /// Copies the newest version of artifact `key` of thread `from` into thread `to`, under the same key, and posts
    /// the person's line that carries it. `Ok(None)`: `from` has no such artifact. Sending the same version twice
    /// adds no second copy (`add_artifact` keeps one row per content) but still says it was sent.
    pub fn share_artifact(&self, from: i64, key: &str, to: i64) -> Result<Option<Artifact>> {
        let Some(a) = self
            .artifacts(from)?
            .into_iter()
            .filter(|a| a.key == key)
            .max_by_key(|a| a.version)
        else {
            return Ok(None);
        };
        // The copy has no path: the file sat in the sending chat's folder, and the chip opens it by key here.
        let copy = self.add_artifact(to, &a.key, &a.title, "", &a.kind, &a.language, &a.content)?;
        self.add_message(to, "user", "text", &sent_line(&a.title))?;
        Ok(Some(copy))
    }

    /// Sends the file at `path` (absolute) into thread `to`: a text file arrives as a copy of its words (an artifact
    /// keyed by its name, so it opens there however the sender's folder moves); a PDF, an image or anything else not
    /// text arrives as a chip that opens the file where it is. `Ok(None)`: no such file.
    pub fn share_file(&self, to: i64, path: &std::path::Path) -> Result<Option<Artifact>> {
        let Ok(bytes) = std::fs::read(path) else {
            return Ok(None);
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.is_empty() {
            return Ok(None);
        }
        let language = crate::artifacts::language_of(&name);
        let copy = match String::from_utf8(bytes) {
            Ok(text) if text.len() <= crate::artifacts::MAX_BYTES => self.add_artifact(
                to,
                &name,
                &name,
                "",
                crate::artifacts::kind_of(language),
                language,
                &text,
            )?,
            _ => self.add_artifact(
                to,
                &name,
                &name,
                &path.to_string_lossy(),
                "file",
                language,
                "",
            )?,
        };
        self.add_message(to, "user", "text", &sent_line(&name))?;
        Ok(Some(copy))
    }

    /// Posts `text` into thread `to` as the person's quoted message; `from` names the conversation it came from.
    /// Empty text sends nothing (`Ok(None)`).
    pub fn share_text(&self, to: i64, text: &str, from: Option<&str>) -> Result<Option<i64>> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        self.add_message(to, "user", "text", &quoted(text, from))
            .map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::memory_db().unwrap()
    }

    #[test]
    fn an_artifact_arrives_as_a_copy_of_its_newest_version_with_the_persons_line() {
        let s = store();
        let (from, to) = (
            s.create_thread("Launch", "claude", None).unwrap(),
            s.create_thread("Scout", "claude", None).unwrap(),
        );
        s.add_artifact(from, "week", "Your week", "", "page", "page", "{\"v\":1}")
            .unwrap();
        s.add_artifact(from, "week", "Your week", "", "page", "page", "{\"v\":2}")
            .unwrap();
        let copy = s
            .share_artifact(from, "week", to)
            .unwrap()
            .expect("the copy");
        assert_eq!(
            (copy.thread_id, copy.key.as_str(), copy.kind.as_str()),
            (to, "week", "page")
        );
        assert_eq!(copy.content, "{\"v\":2}", "the newest version");
        let there = s.artifacts(to).unwrap();
        assert_eq!(there.len(), 1);
        let said = s.messages(to, 0, 100).unwrap();
        assert_eq!(
            said.last().map(|m| (m.role.as_str(), m.body.as_str())),
            Some(("user", "Sent \u{201c}Your week\u{201d}"))
        );
        // The original is untouched.
        assert_eq!(s.artifacts(from).unwrap().len(), 2);
    }

    #[test]
    fn sending_again_adds_no_second_copy_and_a_missing_key_sends_nothing() {
        let s = store();
        let (from, to) = (
            s.create_thread("Launch", "claude", None).unwrap(),
            s.create_thread("Scout", "claude", None).unwrap(),
        );
        s.add_artifact(from, "week", "Your week", "", "page", "page", "{}")
            .unwrap();
        s.share_artifact(from, "week", to).unwrap();
        s.share_artifact(from, "week", to).unwrap();
        assert_eq!(s.artifacts(to).unwrap().len(), 1, "one copy per content");
        assert!(s.share_artifact(from, "missing", to).unwrap().is_none());
        assert_eq!(
            s.messages(to, 0, 100).unwrap().len(),
            2,
            "each send is said; the missing one is not"
        );
    }

    #[test]
    fn a_file_arrives_as_its_words_or_as_a_chip_that_opens_it() {
        let s = store();
        let to = s.create_thread("Scout", "claude", None).unwrap();
        let dir =
            std::env::temp_dir().join(format!("share-file-{}-{}", std::process::id(), line!()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.md"), "# Notes\nShip Friday.").unwrap();
        std::fs::write(dir.join("hero.png"), [0x89u8, 0x50, 0x4e, 0x47, 0xff, 0xfe]).unwrap();
        let md = s
            .share_file(to, &dir.join("notes.md"))
            .unwrap()
            .expect("the text file");
        assert_eq!(
            (
                md.key.as_str(),
                md.path.as_str(),
                md.kind.as_str(),
                md.content.as_str()
            ),
            ("notes.md", "", "markdown", "# Notes\nShip Friday.")
        );
        let png = s
            .share_file(to, &dir.join("hero.png"))
            .unwrap()
            .expect("the image");
        assert_eq!(
            (png.key.as_str(), png.kind.as_str(), png.content.as_str()),
            ("hero.png", "file", "")
        );
        assert_eq!(
            png.path,
            dir.join("hero.png").to_string_lossy(),
            "opens the file where it is"
        );
        assert!(s
            .share_file(to, &dir.join("missing.txt"))
            .unwrap()
            .is_none());
        assert_eq!(s.messages(to, 0, 100).unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copy_drops_the_senders_folder_path() {
        let s = store();
        let (from, to) = (
            s.create_thread("Launch", "claude", None).unwrap(),
            s.create_thread("Scout", "claude", None).unwrap(),
        );
        s.add_artifact(
            from,
            "src/plan.md",
            "",
            "src/plan.md",
            "markdown",
            "markdown",
            "# Plan",
        )
        .unwrap();
        let copy = s.share_artifact(from, "src/plan.md", to).unwrap().unwrap();
        assert_eq!((copy.path.as_str(), copy.content.as_str()), ("", "# Plan"));
    }

    #[test]
    fn a_passage_arrives_quoted_with_where_it_came_from() {
        let s = store();
        let to = s.create_thread("Scout", "claude", None).unwrap();
        s.share_text(to, "  Ship the small thing.\n", Some("Launch"))
            .unwrap()
            .expect("sent");
        assert!(
            s.share_text(to, "   ", Some("Launch")).unwrap().is_none(),
            "nothing to send"
        );
        let said = s.messages(to, 0, 100).unwrap();
        assert_eq!(said.len(), 1);
        assert_eq!(
            said[0].body,
            "\u{201c}Ship the small thing.\u{201d}\nFrom Launch"
        );
        assert_eq!(quoted("x", None), "\u{201c}x\u{201d}");
        assert_eq!(quoted("x", Some(" ")), "\u{201c}x\u{201d}");
    }
}
