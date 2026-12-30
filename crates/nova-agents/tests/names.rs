//! What a program can stands in `Can`, told by its driver. Whoever asks for its name to know that has it for one and forgets
//! the others.
#![expect(clippy::unwrap_used, reason = "a test stops where something is missing")]

use std::{
    fs,
    path::{Path, PathBuf},
};

/// These have a name for its logo, its colour, its words, where one gets it, or what it is called elsewhere.
const LOOKS: [&str; 14] = [
    "window/src/marks.rs",
    "window/src/scene.rs",
    "window/src/plenty.rs",
    "window/src/terminal/command.rs",
    "window/src/control/connect.rs",
    "crates/nova-desk/src/known.rs",
    "crates/nova-desk/src/words.rs",
    "crates/nova-desk/src/chart.rs",
    "crates/nova-desk/src/sorts.rs",
    "crates/nova-model/src/prices.rs",
    // The plans that OMP signs in to. One of them is called as an agent is.
    "crates/nova-model/src/service.rs",
    "crates/nova-host/src/updates/managers.rs",
    // One note is about the folder in which Claude Code alone finds skills by itself.
    "crates/nova-desk/src/skills.rs",
    // Pictures of a chart, made of agents that are not there.
    "window/src/talk/chart.rs",
];

fn sources(folder: &Path, all: &mut Vec<PathBuf>) {
    for one in fs::read_dir(folder).unwrap() {
        let path = one.unwrap().path();
        if path.is_dir() {
            sources(&path, all);
        } else if path.extension().is_some_and(|it| it == "rs") {
            all.push(path);
        }
    }
}

/// The lines of a program, not of its tests, that have one of these names alone in quotes.
fn named<'a>(text: &'a str, names: &[String]) -> Vec<&'a str> {
    let code = text.split("#[cfg(test)]\nmod ").next().unwrap();
    let is = |line: &&str| !line.trim_start().starts_with("//") && names.iter().any(|name| line.contains(name));
    code.lines().filter(is).collect()
}

/// The modules that this file has only for its tests, as paths without an ending.
fn only_tests(file: &Path, text: &str) -> Vec<PathBuf> {
    let own = ["main.rs", "lib.rs", "mod.rs"].iter().any(|it| file.ends_with(it));
    let folder = if own { file.parent().unwrap().to_owned() } else { file.with_extension("") };
    let mut lines = text.lines().map(str::trim);
    let mut all = vec![];
    while let Some(line) = lines.next() {
        if line == "#[cfg(test)]"
            && let Some(name) = lines.next().and_then(|it| it.split_once("mod ")?.1.strip_suffix(';'))
        {
            all.push(folder.join(name));
        }
    }
    all
}

#[test]
fn nobody_asks_for_a_name_to_know_what_an_agent_can_do() {
    let names: Vec<_> = nova_agents::agents(vec![]).iter().map(|it| format!("{:?}", it.name())).collect();
    assert_eq!(named("if it == \"codex\" {\n// \"omp\"\n#[cfg(test)]\nmod tests {\n\"grok\"", &names).len(), 1);

    let tree = "mod busy;\n#[cfg(test)]\nmod six;\nmod top;\n#[cfg(test)]\nmod tests {";
    assert_eq!(only_tests(Path::new("src/main.rs"), tree), [Path::new("src/six")]);
    assert_eq!(only_tests(Path::new("src/talk.rs"), tree), [Path::new("src/talk/six")]);

    let native = nova_model::files::real(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let mut all = vec![];
    sources(&native.join("window/src"), &mut all);
    for one in fs::read_dir(native.join("crates")).unwrap() {
        let folder = one.unwrap().path();
        if !folder.ends_with("nova-agents") && folder.join("src").is_dir() {
            sources(&folder.join("src"), &mut all);
        }
    }
    assert!(all.len() > 100, "it looked at {}", all.len());
    let read = |path: &Path| fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let tests: Vec<_> = all.iter().flat_map(|path| only_tests(path, &read(path))).collect();
    let mut found = vec![];
    for path in all {
        let file = path.strip_prefix(&native).unwrap().to_string_lossy().replace('\\', "/");
        let of_tests = tests.iter().any(|it| path.with_extension("").starts_with(it))
            || file.ends_with("tests.rs")
            || file.contains("/tests/")
            || file.ends_with("/check.rs");
        if !of_tests && !LOOKS.contains(&&*file) {
            found.extend(named(&read(&path), &names).iter().map(|line| format!("{file}: {}", line.trim())));
        }
    }
    assert!(found.is_empty(), "say it in `Can` instead:\n{}", found.join("\n"));
}
