use crate::system;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// With this set to a folder, everything stays in that folder and in a branch of the registry of its own.
pub const TRY: &str = "NOVA_SETUP_TRY";

/// Long, because a computer that is busy is no fault of the new version: ended too early it would count as broken.
const SHOWS: Duration = Duration::from_secs(30);

/// Every place outside the program that Nova writes to. Nothing in this crate knows another one.
#[derive(Clone, Debug)]
pub struct Places {
    /// The versions, and on Windows and Linux the door.
    pub root: PathBuf,
    /// Where the door lies.
    pub door: PathBuf,
    /// Where a door may lie from before the person put Nova somewhere themselves.
    pub before: Option<PathBuf>,
    /// Where the system looks for programs to show: the Start menu, and on Linux the folder where the shell looks for a
    /// program of this person.
    pub shortcuts: PathBuf,
    /// The branch of the person's registry under which the system looks. Empty for the real one.
    pub branch: String,
    /// The person's work. Only `Home::off` touches it, and only when they said so.
    pub data: PathBuf,
    /// Two windows with the same name are one.
    pub name: String,
    /// How long a new version may take until its window is there.
    pub shows: Duration,
}

impl Places {
    /// The places of a try when there is one, else the real ones.
    pub fn here() -> Option<Self> {
        match std::env::var_os(TRY) {
            Some(folder) => Some(Self::in_folder(folder.into())),
            None => Self::real(),
        }
    }

    pub fn is_try() -> bool {
        std::env::var_os(TRY).is_some()
    }

    /// Everything in one folder. Its name must be new each time: the registry branch is called after it.
    pub fn in_folder(folder: PathBuf) -> Self {
        let id: String = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let id: String = id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let root = folder.join("Programs").join("Nova");
        let (door, before) = if cfg!(target_os = "macos") {
            door(folder.join("Everybody"), folder.join("Applications"))
        } else {
            (root.clone(), None)
        };
        Self {
            door,
            before,
            root,
            shortcuts: folder.join("Start"),
            branch: format!(r"Software\nova-setup-try-{id}\"),
            data: work(&folder),
            name: format!("app.trysequence.nova-try-{id}"),
            shows: std::env::var("NOVA_SETUP_SHOWS")
                .ok()
                .and_then(|ms| ms.parse().ok())
                .map_or(SHOWS, Duration::from_millis),
        }
    }

    #[cfg(windows)]
    fn real() -> Option<Self> {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        let root = local.join(r"Programs\Nova");
        Some(Self {
            door: root.clone(),
            before: None,
            root,
            shortcuts: PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Start Menu\Programs"),
            branch: String::new(),
            data: work(&local),
            name: "app.trysequence.nova".into(),
            shows: SHOWS,
        })
    }

    #[cfg(target_os = "linux")]
    fn real() -> Option<Self> {
        let local = std::env::home_dir()?.join(".local");
        let root = local.join("share/nova-programs");
        Some(Self {
            door: root.clone(),
            before: None,
            root,
            shortcuts: local.join("bin"),
            branch: String::new(),
            data: local.join("share/app.trysequence.nova"),
            name: "app.trysequence.nova".into(),
            shows: SHOWS,
        })
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn real() -> Option<Self> {
        let me = std::env::home_dir()?;
        let library = me.join("Library/Application Support");
        let (door, before) = door("/Applications".into(), me.join("Applications"));
        Some(Self {
            root: library.join("nova-programs"),
            door,
            before,
            shortcuts: PathBuf::new(),
            branch: String::new(),
            data: work(&library),
            name: "app.trysequence.nova".into(),
            shows: SHOWS,
        })
    }
}

/// Whoever had Nova before it was given out has their work under the name of then. It stays there: the sessions and sign-ins
/// of the agents know it by its path.
fn work(at: &Path) -> PathBuf {
    let (now, before) = (at.join("app.trysequence.nova"), at.join("nova-work-new"));
    if !now.exists() && before.join("nova.db").is_file() { before } else { now }
}

/// Whoever dragged Nova to all programs of a Mac looks for it there, and has only that one. Else it goes to their own.
fn door(all: PathBuf, own: PathBuf) -> (PathBuf, Option<PathBuf>) {
    if system::ours(&all.join(system::PROGRAM)) { (all, Some(own)) } else { (own, None) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_work_from_before_is_the_work_and_never_in_place_of_newer_work() {
        let folder = tempfile::tempdir().unwrap();
        let data = || Places::in_folder(folder.path().into()).data;
        let (now, before) = (folder.path().join("app.trysequence.nova"), folder.path().join("nova-work-new"));
        std::fs::create_dir(&before).unwrap();
        assert_eq!(data(), now, "there is no work in it");
        std::fs::write(before.join("nova.db"), "").unwrap();
        assert_eq!(data(), before);
        std::fs::create_dir(&now).unwrap();
        assert_eq!(data(), now);
    }
}
