use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read source directory") {
        let entry = entry.expect("read source directory entry");
        let file_type = entry.file_type().expect("read source entry type");
        let path = entry.path();
        if file_type.is_dir() {
            rust_files(&path, out);
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn exactly_one_generate_context_expansion() {
    // The old shell held the single expansion (issue #230); the guard now forbids a second
    // expansion ever appearing under the live source trees.
    let mut files = vec![];
    for dir in ["../../crates", "../../native/app/src"] {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(dir);
        if root.is_dir() {
            rust_files(&root, &mut files);
        }
    }
    assert!(!files.is_empty(), "no Rust source files found");
    let count: usize = files
        .iter()
        .map(|path| {
            std::fs::read_to_string(path)
                .expect("read Rust source file")
                .matches("generate_context!(")
                .count()
        })
        .sum();
    assert!(count <= 1, "use the single app_context function");
}
