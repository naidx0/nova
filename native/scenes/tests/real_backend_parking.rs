//! A test that boots the real back end must tell GPUI's test scheduler: seq-shell's tokio workers wake the test's tasks,
//! and without `allow_parking` a loaded machine sees that as non-determinism (test_scheduler.rs: "Detected activity on
//! thread tokio-rt-worker"). model_menu_twin_ids, model_menu_opens_on_ids, back_forward and route_history each failed a gate that way (Nov 24).

/// Each function (a test or the helper it boots through) that installs a `testing::boot*` store, and does not call
/// `allow_parking` in the same body.
fn missing(text: &str) -> Vec<String> {
    let mut hits = Vec::new();
    let starts: Vec<usize> = text.match_indices("fn ").map(|(i, _)| i).filter(|&i| i == 0 || !text[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_')).collect();
    for (k, &s) in starts.iter().enumerate() {
        let body = &text[s..starts.get(k + 1).copied().unwrap_or(text.len())];
        if body.contains("testing::boot") && !body.contains("allow_parking") {
            hits.push(body.split(['(', '<']).next().unwrap_or("").trim_start_matches("fn ").to_string());
        }
    }
    hits
}

#[test]
fn every_test_that_boots_the_real_back_end_allows_parking() {
    let planted = "fn a(cx: &mut T) {\n    install(boot)\n}\nfn b(cx: &mut T) {\n    nova_data::install(nova_data::testing::boot_fakes(\"x\"), cx);\n}\nfn c(cx: &mut T) {\n    cx.executor().allow_parking();\n    nova_data::install(nova_data::testing::boot_temp(\"y\"), cx);\n}\n";
    assert_eq!(missing(planted), ["b"], "the scan finds a planted boot without parking, and only it");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut seen = 0;
    let mut hits = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "rs") && p.file_name().is_some_and(|n| n != "real_backend_parking.rs") {
            seen += 1;
            for f in missing(&std::fs::read_to_string(&p).unwrap()) {
                hits.push(format!("{}: {f}", p.file_name().unwrap().to_string_lossy()));
            }
        }
    }
    assert!(seen > 50, "the scan read the tests ({seen} files)");
    assert!(hits.is_empty(), "boots the real back end without allow_parking: {hits:#?}");
}
