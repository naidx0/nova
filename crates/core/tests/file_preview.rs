//! Opening a file a chat mentions (perf review W14): only a regular file inside the project, read with a cap.
#![cfg(unix)]
use sequence_core::fsx::{preview_in, Preview};

fn project(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("seq-prev-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("proj/src")).unwrap();
    d
}

#[test]
fn a_file_in_the_project_opens_by_a_relative_or_an_absolute_path() {
    let d = project("ok");
    let root = d.join("proj");
    std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    for p in [
        "src/main.rs",
        "./src/main.rs",
        root.join("src/main.rs").to_str().unwrap(),
    ] {
        let Preview {
            text,
            truncated,
            binary,
            path,
        } = preview_in(&root, p).unwrap();
        assert_eq!(text, "fn main() {}\n");
        assert!(!truncated && !binary);
        assert_eq!(path, "src/main.rs");
    }
}

#[test]
fn a_path_out_of_the_project_is_refused_however_it_gets_there() {
    let d = project("escape");
    let root = d.join("proj");
    std::fs::write(d.join("secret.txt"), "no").unwrap();
    std::os::unix::fs::symlink("../secret.txt", root.join("link.txt")).unwrap();
    assert!(preview_in(&root, "../secret.txt").is_err());
    assert!(preview_in(&root, "src/../../secret.txt").is_err());
    assert!(preview_in(&root, d.join("secret.txt").to_str().unwrap()).is_err());
    assert!(
        preview_in(&root, "link.txt").is_err(),
        "a link that leads out is out"
    );
    assert!(preview_in(&root, "missing.rs").is_err());
}

#[test]
fn a_fifo_a_binary_and_a_big_file_are_each_handled() {
    let d = project("kinds");
    let root = d.join("proj");
    let fifo = root.join("pipe");
    let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let t = std::time::Instant::now();
    assert!(preview_in(&root, "pipe").is_err());
    assert!(t.elapsed() < std::time::Duration::from_millis(500));
    std::fs::write(root.join("img.bin"), [0u8, 159, 146, 150, 0, 1]).unwrap();
    assert!(preview_in(&root, "img.bin").unwrap().binary);
    std::fs::write(root.join("big.txt"), "x".repeat(400 * 1024)).unwrap();
    let big = preview_in(&root, "big.txt").unwrap();
    assert!(big.truncated);
    assert_eq!(big.text.len(), 256 * 1024);
}
