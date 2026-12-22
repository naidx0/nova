//! Where this window keeps its things. A folder named `nova-data` beside the program makes a copy that stands on its
//! own: it has its own engine, chats and settings, and leaves an installed Nova alone. `scripts/native-build.mjs` makes
//! such a folder.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use nova_link::Options;

/// The profile folder this run was given, or the one beside the program.
pub fn profile() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    chosen(|name| std::env::var_os(name), program.parent()?)
}

/// What the environment names comes first, so a test or a person can always say otherwise.
fn chosen(var: impl Fn(&str) -> Option<OsString>, beside: &Path) -> Option<PathBuf> {
    let named = |name| var(name).filter(|v| !v.is_empty());
    if let Some(profile) = named("SEQUENCE_DEBUG_PROFILE") {
        return Some(profile.into());
    }
    let own = beside.join("nova-data");
    (named("SEQUENCE_DATA").is_none() && own.is_dir()).then_some(own)
}

/// The engine this window works with.
pub fn engine() -> Options {
    let options = Options::from_env();
    match profile() {
        // The engine keeps its store in the installed app's folder unless it is given a profile.
        Some(own) if options.profile.is_none() => Options { data: own.join("data"), profile: Some(own), ..options },
        _ => options,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(vars: &[(&str, &str)], beside: &Path) -> Option<PathBuf> {
        chosen(|name| vars.iter().find(|v| v.0 == name).map(|v| v.1.into()), beside)
    }

    #[test]
    fn a_folder_beside_the_program_holds_everything_unless_the_environment_says_otherwise() {
        let beside = std::env::temp_dir().join(format!("nova-place-{}", std::process::id()));
        std::fs::create_dir_all(&beside).unwrap();
        assert_eq!(with(&[], &beside), None);
        std::fs::create_dir(beside.join("nova-data")).unwrap();
        assert_eq!(with(&[], &beside), Some(beside.join("nova-data")));
        assert_eq!(with(&[("SEQUENCE_DEBUG_PROFILE", "")], &beside), Some(beside.join("nova-data")));
        assert_eq!(with(&[("SEQUENCE_DEBUG_PROFILE", "other")], &beside), Some("other".into()));
        assert_eq!(with(&[("SEQUENCE_DATA", "other")], &beside), None);
        std::fs::remove_dir_all(beside).unwrap();
    }
}
