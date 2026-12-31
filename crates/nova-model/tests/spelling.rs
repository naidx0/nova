//! A folder has one spelling: who asks the system where something really is asks `files::real`.
use std::path::{Path, PathBuf};

/// Who may ask by itself, how often, and why. What ends with a slash is a whole folder.
const MAY: [(&str, usize, &str); 6] = [
    ("crates/nova-model/src/files.rs", 2, "`real` itself, and its test"),
    ("crates/nova-model/tests/spelling.rs", 3, "this"),
<<<<<<< the-base
    ("crates/nova-setup/", 16, "compares only what it asked itself, and brings none of Nova's words along"),
||||||| ffdb144dc2
    ("crates/nova-setup/", 14, "compares only what it asked itself, and brings none of Nova's words along"),
=======
    ("crates/nova-setup/", 15, "compares only what it asked itself, and brings none of Nova's words along"),
>>>>>>> as-it-was
    ("window/src/setup/one.rs", 1, "its name for the open window is the same in every version of Nova"),
    ("window/src/setup/mac/", 5, "only on a Mac"),
    ("window/src/setup/", 3, "only on a Mac"),
];

/// The lines of code that ask the system.
fn asks(code: &str) -> usize {
    code.lines().filter(|it| !it.trim_start().starts_with("//") && it.contains("canonicalize")).count()
}

/// Each file that asks, and how often.
fn all(top: &Path) -> Vec<(String, usize)> {
    let (mut left, mut all): (Vec<PathBuf>, _) = (vec![top.join("crates"), top.join("window")], vec![]);
    while let Some(folder) = left.pop() {
        for at in std::fs::read_dir(folder).expect("a folder").map(|it| it.expect("an entry").path()) {
            let name = at.file_name().unwrap_or_default().to_string_lossy();
            if at.is_dir() && !["target", "vendor"].contains(&&*name) {
                left.push(at);
            } else if name.ends_with(".rs") {
                let many = asks(&std::fs::read_to_string(&at).expect("a file"));
                let name = at.strip_prefix(top).expect("below").to_string_lossy().replace('\\', "/");
                all.extend((many > 0).then_some((name, many)));
            }
        }
    }
    all
}

/// What nobody allowed, and what was allowed and is not there any more.
fn wrong(all: &[(String, usize)]) -> Vec<String> {
    let of = |file: &str| MAY.iter().position(|(at, ..)| file == *at || at.ends_with('/') && file.starts_with(at));
    let new = all.iter().filter(|it| of(&it.0).is_none()).map(|it| it.0.clone());
    let other = MAY.iter().enumerate().filter_map(|(n, (at, most, _))| {
        let many: usize = all.iter().filter(|it| of(&it.0) == Some(n)).map(|it| it.1).sum();
        (many != *most).then(|| format!("{at} asks {many} times, not {most}"))
    });
    new.chain(other).collect()
}

#[test]
fn whoever_asks_where_something_really_is_asks_for_its_one_spelling() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut all = all(&top);
    assert_eq!(wrong(&all), [""; 0], "ask nova_model::files::real");

    // It sees one more, in a file that has none and in one that may.
    let planted = "/// Where it is.\nlet at = path\n    .canonicalize()?;\nlet at = path.map(fs::canonicalize);";
    assert_eq!((asks(planted), asks("// canonicalize gives another one")), (2, 0));
    all.push(("window/src/stood.rs".into(), asks(planted)));
    assert_eq!(wrong(&all), ["window/src/stood.rs"]);
    all.push(("window/src/setup/one.rs".into(), 1));
    assert_eq!(wrong(&all).len(), 2);
}
