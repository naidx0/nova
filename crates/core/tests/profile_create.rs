use sequence_core::profiles::{self, Source};

fn repo() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn profile_create_writes_a_parseable_repo_profile_and_load_reads_it_back() {
    let repo = repo();
    let profile = profiles::create(
        repo.path(),
        "interviewer",
        "Use for short discovery interviews.",
        "sonnet",
        &["Read", "Grep"],
        "Ask one focused question at a time.",
    )
    .unwrap();
    let loaded = profiles::load(Some(repo.path()));
    let loaded = loaded
        .profiles
        .iter()
        .find(|p| p.name == "interviewer")
        .unwrap();
    assert_eq!(profile.name, loaded.name);
    assert_eq!(loaded.description, "Use for short discovery interviews.");
    assert_eq!(loaded.model, "sonnet");
    assert_eq!(loaded.tools, ["Read", "Grep"]);
    assert_eq!(loaded.body(), "Ask one focused question at a time.\n");
    assert_eq!(loaded.source, Source::Repo);
}

#[test]
fn profile_create_rejects_invalid_fields_without_creating_a_file() {
    let repo = repo();
    let cases = [
        ("Bad Name", "description", "sonnet", &["Read"][..], "body"),
        ("agent", "description", "unknown", &["Read"][..], "body"),
        ("agent", "description", "sonnet", &[""][..], "body"),
        ("agent", "", "sonnet", &["Read"][..], "body"),
        ("agent", "description", "sonnet", &["Read"][..], "  "),
    ];
    for (name, description, model, tools, body) in cases {
        assert!(profiles::create(repo.path(), name, description, model, tools, body).is_err());
    }
    assert!(!repo.path().join(profiles::REPO_DIR).exists());
}

#[test]
fn profile_create_refuses_to_overwrite_an_existing_profile() {
    let repo = repo();
    let dir = repo.path().join(profiles::REPO_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("agent.md");
    std::fs::write(&path, b"keep these bytes").unwrap();
    assert!(profiles::create(
        repo.path(),
        "agent",
        "description",
        "sonnet",
        &["Read"],
        "body"
    )
    .is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"keep these bytes");
}
