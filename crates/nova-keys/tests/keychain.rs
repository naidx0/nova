//! No path of Nova reaches the keychain of a Mac but the one that empties it, which would else ask the person after each
//! update, and the one that they press for themselves.

use std::fs;
use std::path::{Path, PathBuf};

/// Who names one of these talks to the keychain.
<<<<<<< the-base
const WAYS: [&str; 6] =
    ["keyring::", "keyring =", "SecItem", "SecKeychain", "-generic-password", "SecretService::connect"];
/// The store of Windows, that of Linux, and what takes over from an older Nova without a question.
const MAY: [&str; 4] =
    ["nova-keys/src/store.rs", "nova-keys/src/linux/service.rs", "nova-keys/src/older.rs", "nova-keys/Cargo.toml"];
||||||| 93a52d7d27
const WAYS: [&str; 5] = ["keyring::", "keyring =", "SecItem", "SecKeychain", "-generic-password"];
/// The store of the other systems, and what takes over from an older Nova without a question.
const MAY: [&str; 3] = ["nova-keys/src/store.rs", "nova-keys/src/older.rs", "nova-keys/Cargo.toml"];
=======
const WAYS: [&str; 6] = ["keyring::", "keyring =", "SecItem", "SecKeychain", "-generic-password", "opens_theirs"];
/// The store of the other systems, what takes over from an older Nova without a question, and what opens the one entry of
/// another browser when the person presses for its sign-ins.
const MAY: [&str; 6] = [
    "nova-keys/src/store.rs",
    "nova-keys/src/older.rs",
    "nova-keys/src/theirs.rs",
    "nova-keys/src/lib.rs",
    "nova-keys/Cargo.toml",
    "nova-pages/src/signins.rs",
];
>>>>>>> as-it-was

fn code(line: &str) -> &str {
    line.split("//").next().unwrap_or_default().split(" #").next().unwrap_or_default()
}

fn reaches(text: &str) -> Vec<&str> {
    text.lines().filter(|line| WAYS.iter().any(|way| code(line).contains(way))).collect()
}

fn files(at: &Path, all: &mut Vec<PathBuf>) {
    for one in fs::read_dir(at).expect("a folder").flatten().map(|one| one.path()) {
        let name = one.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if one.is_dir() && !["target", "tests", "examples"].contains(&&*name) {
            files(&one, all);
        } else if name == "Cargo.toml" || name.ends_with(".rs") {
            all.push(one);
        }
    }
}

#[test]
fn nothing_but_the_sweep_reaches_the_keychain() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut all = vec![];
    for part in ["crates", "window"] {
        files(&root.join(part), &mut all);
    }
    assert!(all.len() > 200, "it looked at nothing: {}", all.len());
    let name = |file: &Path| file.to_string_lossy().replace('\\', "/");
    let found = |file: &PathBuf| !reaches(&fs::read_to_string(file).expect("a file")).is_empty();
    let there: Vec<_> = all.iter().filter(|file| found(file)).map(|file| name(file)).collect();
    let wrong: Vec<_> = there.iter().filter(|file| !MAY.iter().any(|may| file.ends_with(may))).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(there.len(), MAY.len(), "each of them is still needed: {there:#?}");
    // The one that opens the older entries is not even built for a Mac.
    let own = fs::read_to_string(root.join("crates/nova-keys/Cargo.toml")).expect("a file");
    let before = own.split("\nkeyring").next().expect("a part");
    assert!(before.trim_end().ends_with("[target.'cfg(windows)'.dependencies]"), "{before}");
}

/// It finds one that somebody puts there.
#[test]
fn a_planted_one_is_found() {
    let planted =
        "fn f() {}\nlet it = keyring::v1::Entry::new(name, of);\n// The keyring of this Mac.\nkeyring = \"4.2\"\n";
    assert_eq!(reaches(planted).len(), 2);
    assert_eq!(reaches("Command::new(\"security\").arg(\"find-generic-password\")").len(), 1);
    assert_eq!(reaches("unsafe { SecItemCopyMatching(query, found) }").len(), 1);
}
