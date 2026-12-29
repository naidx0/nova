#[path = "../source.rs"]
mod source;

use std::process::Command;

#[test]
fn a_new_kind_of_work_must_be_played() {
    let output = Command::new(env!("CARGO_BIN_EXE_nova-play")).arg("catalog").output().expect("read catalog");
    assert!(output.status.success(), "the executable must know the action list");
    let words = String::from_utf8(output.stdout).expect("catalog");
    let actions: std::collections::BTreeSet<_> = words.lines().collect();
    assert_eq!(actions.len(), words.lines().count());
    for example in [
        "Say",
        "AccountUse",
        "RoomEnd",
        "ControlReply",
        "ChangesKeep",
        "GetAgents",
        "KeySplit",
        "PhoneSend",
        "ToolStart",
        "ToolPlan",
        "Draft",
        "PhoneDraft",
        "ServerSwitch",
        "AskServerAdd",
        "PlanStart",
        "PlanBegin",
        "PhoneRecover",
        "StepWords",
        "GetRuns",
        "TerminalType",
    ] {
        assert!(actions.contains(example), "{example} was not listed");
    }
    assert!(!actions.contains("ParkThread"));
    assert!(!actions.contains("Account"));
}

fn from_source(planted: bool) -> std::collections::BTreeSet<String> {
    let mut leaves = std::collections::BTreeSet::new();
    for &(file, ty, prefix) in source::INPUTS {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(file);
        let mut code = std::fs::read_to_string(path).expect("command source");
        if planted && ty == "Act" {
            code = code.replace(
                "pub enum Act {",
                "pub enum Act {\n    /// A new command\n    ParkThread {\n        line: u64,\n    },",
            );
        }
        for (leaf, _) in source::variants(&code, ty) {
            if source::branch(ty, &leaf).is_none() {
                assert!(leaves.insert(format!("{prefix}{leaf}")), "duplicate action");
            }
        }
    }
    leaves
}

#[test]
fn compare_the_build_with_live_inputs_and_a_new_multiline_act() {
    let out = Command::new(env!("CARGO_BIN_EXE_nova-play")).arg("catalog").output().expect("catalog");
    assert!(out.status.success());
    let listed: std::collections::BTreeSet<_> =
        String::from_utf8(out.stdout).expect("catalog").lines().map(str::to_owned).collect();
    assert_eq!(listed, from_source(false));
    assert_eq!(from_source(true).difference(&listed).collect::<Vec<_>>(), ["ParkThread"]);
}

#[test]
fn include_every_family_of_model_acts() {
    fn families(code: &str) -> Vec<String> {
        syn::parse_file(code)
            .expect("model source")
            .items
            .into_iter()
            .filter_map(|item| {
                let syn::Item::Enum(family) = item else { return None };
                let name = family.ident.to_string();
                name.strip_prefix("Do").is_some_and(|rest| rest.starts_with(char::is_uppercase)).then_some(name)
            })
            .collect()
    }
    let known = |name: &String| source::INPUTS.iter().any(|(_, ty, _)| ty == name);
    assert_eq!(families("pub enum DoPark { Hold } pub enum Done { Ok }"), ["DoPark"]);
    assert!(!known(&String::from("DoPark")));
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../nova-model/src");
    let mut missing = vec![];
    for file in std::fs::read_dir(path).expect("model inputs") {
        let path = file.expect("model file").path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            let code = std::fs::read_to_string(path).expect("model code");
            missing.extend(families(&code).into_iter().filter(|name| !known(name)));
        }
    }
    assert!(missing.is_empty(), "new sets of acts have no players: {missing:?}");
}
