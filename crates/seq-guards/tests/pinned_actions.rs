//! Supply-chain guard: GitHub Actions refs stay pinned to immutable commit IDs.

#[test]
fn external_workflow_actions_use_full_commit_shas() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let workflows = root.join(".github/workflows");
    let mut found = 0;
    for entry in std::fs::read_dir(workflows).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("yml") {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        for line in source.lines() {
            let Some((_, action)) = line.split_once("uses:") else {
                continue;
            };
            let action = action.split_whitespace().next().unwrap_or_default();
            if action.starts_with("./") || action.is_empty() {
                continue;
            }
            found += 1;
            let Some((_, reference)) = action.rsplit_once('@') else {
                panic!(
                    "{} has an unversioned workflow action: {action}",
                    path.display()
                );
            };
            assert_eq!(
                reference.len(),
                40,
                "{} action is not pinned: {action}",
                path.display()
            );
            assert!(
                reference.bytes().all(|b| b.is_ascii_hexdigit()),
                "{} action ref is not a full commit SHA: {action}",
                path.display()
            );
        }
    }
    assert!(found > 0, "expected workflows with external actions");
}
