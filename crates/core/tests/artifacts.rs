//! Artifact storage budgets (perf review W11): a stored version is capped, listing sends metadata, and a long thread's
//! history does not all travel to the page.
use sequence_core::Store;

fn store(tag: &str) -> Store {
    let d = std::env::temp_dir().join(format!("seq-art-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Store::open(d.join("sequence.db")).unwrap()
}

#[test]
fn a_three_megabyte_write_is_stored_cut_with_its_size_and_a_hash() {
    let s = store("cap");
    let t = s.create_thread("T", "claude", None).unwrap();
    let big = "a".repeat(3 * 1024 * 1024);
    let a = s
        .add_artifact(t, "big.txt", "big", "big.txt", "code", "text", &big)
        .unwrap();
    assert!(a.content.len() <= 512 * 1024);
    assert!(a.truncated);
    assert_eq!(a.size, 3 * 1024 * 1024);
    assert_eq!(a.sha256.len(), 64);
    let again = s.artifacts(t).unwrap();
    assert_eq!(again[0].size, 3 * 1024 * 1024);
    assert!(again[0].truncated);
}

#[test]
fn listing_metadata_for_fifty_big_versions_is_small_and_content_comes_by_id() {
    let s = store("meta");
    let t = s.create_thread("T", "claude", None).unwrap();
    for i in 0..50 {
        let body = format!("{i}\n{}", "x".repeat(400 * 1024));
        s.add_artifact(t, "f.txt", "f", "f.txt", "code", "text", &body)
            .unwrap();
    }
    let meta = s.artifacts_meta(t).unwrap();
    assert_eq!(meta.len(), 50);
    assert!(serde_json::to_vec(&meta).unwrap().len() < 64 * 1024);
    assert!(meta.iter().all(|a| a.size > 400 * 1024));
    let got = s.artifact_content(meta[7].id).unwrap().unwrap();
    assert!(got.starts_with("7\n"));
}

#[test]
fn many_distinct_artifacts_list_as_metadata_and_fetch_selected_content_by_id() {
    let s = store("many-keys");
    let t = s.create_thread("T", "claude", None).unwrap();
    let body = "x".repeat(sequence_core::artifacts::MAX_BYTES);
    let mut first_id = None;
    for i in 0..50 {
        let key = format!("file-{i}.txt");
        let row = s
            .add_artifact(t, &key, &key, &key, "code", "text", &body)
            .unwrap();
        if i == 0 {
            first_id = Some(row.id);
        }
    }
    let meta = s.artifacts_meta(t).unwrap();
    assert_eq!(meta.len(), 50, "every version is listed");
    assert!(serde_json::to_vec(&meta).unwrap().len() < 64 * 1024);
    assert!(meta.iter().all(|a| a.size == body.len() as i64));

    let selected = first_id.unwrap();
    assert_eq!(
        s.artifact_content(selected).unwrap().as_deref(),
        Some(body.as_str())
    );
    let same = s
        .add_artifact(
            t,
            "file-0.txt",
            "file-0.txt",
            "file-0.txt",
            "code",
            "text",
            &body,
        )
        .unwrap();
    assert_eq!(same.id, selected, "an unchanged repeat is the same version");
    assert_eq!(s.artifacts_meta(t).unwrap().len(), 50);
}

#[test]
fn metadata_pages_bound_large_distinct_key_lists_and_keep_a_stable_cursor() {
    let s = store("many-key-pages");
    let t = s.create_thread("T", "claude", None).unwrap();
    for i in 0..450 {
        let key = format!("file-{i:04}.txt");
        s.add_artifact(t, &key, &key, &key, "code", "text", "body")
            .unwrap();
    }
    let first = s.artifacts_meta_page(t, None).unwrap();
    assert_eq!(first.items.len(), 200);
    assert_eq!(first.next_before_id, first.items.first().map(|a| a.id));
    assert!(first.items.first().unwrap().id < first.items.last().unwrap().id);
    let inserted = s
        .add_artifact(t, "new.txt", "new", "new.txt", "code", "text", "new")
        .unwrap();
    assert!(inserted.id > first.items.last().unwrap().id);
    let second = s.artifacts_meta_page(t, first.next_before_id).unwrap();
    assert_eq!(second.items.len(), 200);
    assert_eq!(second.next_before_id, second.items.first().map(|a| a.id));
    let third = s.artifacts_meta_page(t, second.next_before_id).unwrap();
    assert_eq!(third.items.len(), 50);
    assert_eq!(third.next_before_id, None);
    assert!(third.items.last().unwrap().id < second.items[0].id);
    assert!(second.items.last().unwrap().id < first.items[0].id);
    let fetched: Vec<_> = third
        .items
        .iter()
        .chain(&second.items)
        .chain(&first.items)
        .map(|a| a.id)
        .collect();
    assert_eq!(fetched.len(), 450);
    assert_eq!(
        fetched
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        450
    );
    assert!(
        !fetched.contains(&inserted.id),
        "the new row belongs above the first-page cursor"
    );
}

#[test]
fn artifact_metadata_fields_are_capped_before_they_can_expand_ipc_pages() {
    let s = store("metadata-field-caps");
    let t = s.create_thread("T", "claude", None).unwrap();
    let too_long = "k".repeat(sequence_core::artifacts::MAX_KEY_BYTES + 1);
    assert!(s
        .add_artifact(t, &too_long, "title", "", "code", "text", "body")
        .is_err());
    let key = "k".repeat(sequence_core::artifacts::MAX_KEY_BYTES);
    s.add_artifact(
        t,
        &key,
        "title",
        &"p".repeat(sequence_core::artifacts::MAX_PATH_BYTES),
        "code",
        "text",
        "body",
    )
    .unwrap();
    let page = s.artifacts_meta_page(t, None).unwrap();
    assert_eq!(page.items.len(), 1);
    assert!(serde_json::to_vec(&page).unwrap().len() <= sequence_core::artifacts::META_PAGE_BYTES);
    assert_eq!(page.next_before_id, None);
}
