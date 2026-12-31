//! What one sees of a file, before and now, as it lies on this computer.
#![allow(clippy::unwrap_used)]

use crate::world;

use std::fs;

use nova_model::changes::*;
use world::*;

#[test]
fn the_old_page_has_its_old_looks_and_no_place_grows_for_ever() {
    let w = World::new();
    // Not text: git must give back each byte of it.
    let logo = |last| [0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 255, last];
    let page = |says| {
        format!(
            "<!doctype html><html><head><link rel=stylesheet href=\"css/a.css\"></head><img src=\"logo.png\"><p>{says}</html>"
        )
    };
    w.write("shop/index.html", page("Old"));
    w.write("shop/css/a.css", "p { color: red }");
    w.write("shop/logo.png", logo(1));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "A shop"]);
    w.write("shop/index.html", page("New"));
    w.write("shop/css/a.css", "p { color: green }");
    w.write("shop/logo.png", logo(2));
    w.write("shop/fresh.png", logo(3));
    let folder = w.room.path().join("previews");
    // One more than fits lies there already, the oldest first.
    fs::create_dir(&folder).unwrap();
    for (name, at) in [("1", 1_000), ("2", 2_000)] {
        let file = fs::File::create(folder.join(name)).unwrap();
        file.set_len(30 << 20).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(at)).unwrap();
    }
    let look = w.look(Span::Folder);
    let at = |path: &str| look.files.iter().position(|it| it.path == path).unwrap() as u32;
    let got =
        w.book.both(&look.id, &[at("shop/index.html"), at("shop/logo.png"), at("shop/fresh.png")], &folder).unwrap();
    assert!(!folder.join("1").exists() && folder.join("2").exists());
    let [Some(pages), Some(logos), None] = &got[..] else { panic!("one that is new has no before: {got:?}") };
    assert_eq!(logos.each_ref().map(|it| fs::read(it).unwrap()), [logo(1).to_vec(), logo(2).to_vec()]);
    for (side, says, colour) in [(0, "Old", "red"), (1, "New", "green")] {
        let page = fs::read_to_string(&pages[side]).unwrap();
        let named = |end: &str| {
            let name = page.split('"').find(|it| it.ends_with(end)).unwrap().rsplit('/').next().unwrap();
            fs::read(folder.join(name)).unwrap()
        };
        assert!(page.contains(says) && String::from_utf8(named(".css")).unwrap().contains(colour), "{page}");
        assert_eq!(named(".png"), logo(side as u8 + 1));
    }
    // Asked again it is the same, and nothing is written twice.
    let count = || fs::read_dir(&folder).unwrap().count();
    let before = count();
    assert_eq!(w.book.both(&look.id, &[at("shop/index.html")], &folder).unwrap()[0].as_ref(), Some(pages));
    assert_eq!(count(), before);
}
