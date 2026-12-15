//! A picture a page of blocks shows: only an image file inside the project, by its kind, with a size cap.
use sequence_core::fsx::image_in;

fn project(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("seq-img-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("proj/shots")).unwrap();
    d
}

#[test]
fn an_image_in_the_project_opens_with_its_type_by_a_relative_or_an_absolute_path() {
    let d = project("ok");
    let root = d.join("proj");
    let png = [0x89u8, b'P', b'N', b'G', 13, 10, 26, 10];
    std::fs::write(root.join("shots/home.png"), png).unwrap();
    std::fs::write(root.join("shots/mark.svg"), "<svg/>").unwrap();
    for p in [
        "shots/home.png",
        root.join("shots/home.png").to_str().unwrap(),
    ] {
        assert_eq!(image_in(&root, p).unwrap(), ("image/png", png.to_vec()));
    }
    assert_eq!(
        image_in(&root, "shots/mark.svg").unwrap().0,
        "image/svg+xml"
    );
}

#[test]
fn a_file_that_is_not_an_image_or_not_in_the_project_or_too_big_is_refused() {
    let d = project("refused");
    let root = d.join("proj");
    std::fs::write(d.join("secret.png"), "no").unwrap();
    std::fs::write(root.join("notes.txt"), "text").unwrap();
    std::fs::write(root.join("huge.jpg"), vec![0u8; 8 * 1024 * 1024 + 1]).unwrap();
    assert!(image_in(&root, "../secret.png").is_err());
    assert!(image_in(&root, d.join("secret.png").to_str().unwrap()).is_err());
    assert!(image_in(&root, "notes.txt").is_err());
    assert!(image_in(&root, "missing.png").is_err());
    assert!(image_in(&root, "shots").is_err());
    assert!(image_in(&root, "huge.jpg")
        .unwrap_err()
        .contains("too large"));
}
