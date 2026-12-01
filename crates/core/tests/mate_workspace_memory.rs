//! Wave 16 (docs/plans/PLAN-agent-loop.md slice 5): a teammate's memory has a `workspace:<id>` scope next to the folder scope.
//! A turn in a project gets the teammate's global entries, that project's, and those of every workspace the project is linked into;
//! never another workspace's, never another teammate's.
use sequence_core::matememory::{workspace_scope, GLOBAL, PROMPT_TOKENS};
use sequence_core::workspaces::LinkKind;
use sequence_core::Store;

fn texts(v: Vec<sequence_core::matememory::MateMemory>) -> Vec<String> {
    let mut t: Vec<String> = v.into_iter().map(|m| m.text).collect();
    t.sort();
    t
}

#[test]
fn a_turn_gets_the_memory_of_the_workspaces_its_project_is_in_and_no_others() {
    let s = Store::memory_db().unwrap();
    let acme = s.create_workspace("Acme", "max").unwrap().id;
    let other = s.create_workspace("Other", "max").unwrap().id;
    s.workspace_link(&acme, "max", LinkKind::Project, "/work/site")
        .unwrap();
    s.workspace_link(&other, "max", LinkKind::Project, "/work/docs")
        .unwrap();
    s.mate_remember("juniper", GLOBAL, "global note", None)
        .unwrap();
    s.mate_remember("juniper", &workspace_scope(&acme), "acme note", None)
        .unwrap();
    s.mate_remember("juniper", &workspace_scope(&other), "other note", None)
        .unwrap();
    s.mate_remember("miso", &workspace_scope(&acme), "miso acme note", None)
        .unwrap();

    let in_site = texts(
        s.mate_recall_in("juniper", Some("/work/site"), PROMPT_TOKENS)
            .unwrap(),
    );
    assert_eq!(in_site, ["acme note", "global note"]);
    let in_docs = texts(
        s.mate_recall_in("juniper", Some("/work/docs"), PROMPT_TOKENS)
            .unwrap(),
    );
    assert_eq!(in_docs, ["global note", "other note"]);
    // A folder in no workspace, and no folder at all: global only.
    assert_eq!(
        texts(
            s.mate_recall_in("juniper", Some("/elsewhere"), PROMPT_TOKENS)
                .unwrap()
        ),
        ["global note"]
    );
    assert_eq!(
        texts(s.mate_recall_in("juniper", None, PROMPT_TOKENS).unwrap()),
        ["global note"]
    );
    // Another teammate's workspace memory is its own.
    assert_eq!(
        texts(
            s.mate_recall_in("miso", Some("/work/site"), PROMPT_TOKENS)
                .unwrap()
        ),
        ["miso acme note"]
    );
}

#[test]
fn a_workspace_scope_is_accepted_and_other_scopes_still_are_not() {
    let s = Store::memory_db().unwrap();
    assert!(s
        .mate_remember("juniper", "workspace:ws1", "ok", None)
        .is_ok());
    assert!(s.mate_remember("juniper", "nonsense", "bad", None).is_err());
}
