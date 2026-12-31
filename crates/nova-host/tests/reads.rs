//! A file of this computer, read by its person from another one, and by nobody else.
#![allow(clippy::unwrap_used)]

use crate::house::{House, Seat};

use base64::prelude::{BASE64_STANDARD, Engine};
use nova_link::Accepted;
use nova_model::{
    rooms::{May, See},
    *,
};
use std::fs;

impl Seat {
    async fn reads(&mut self, thing: ThingId, name: &str, at: u64) -> Result<FilePiece, No> {
        let id = self.heard.len() as u64 + 1_000;
        self.up(&Up::Get { id, get: Get::File { thing, name: name.into(), at } });
        loop {
            match self.hear().await.unwrap() {
                Down::Got { id: it, got } if it == id => match got {
                    Ok(Got::File(piece)) => return Ok(piece),
                    Ok(other) => panic!("{other:?}"),
                    Err(no) => return Err(no),
                },
                _ => {}
            }
        }
    }
}

/// The owner at another computer of theirs.
async fn elsewhere(house: &House) -> Seat {
    let (near, far) = tokio::io::duplex(1 << 20);
    let door = Accepted { stream: Box::new(far), thread: None, who: Some("laptop".into()), active: Box::new(|| true) };
    assert!(house.door.send(door).await.is_ok());
    Seat::at(Box::new(near))
}

#[tokio::test]
async fn a_file_is_read_from_another_computer_piece_by_piece_and_nothing_else_is() {
    let (house, _owner) = House::new().await;
    let bytes: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
    fs::write(house.work.path().join("photo.png"), &bytes).unwrap();
    fs::create_dir(house.work.path().join("docs")).unwrap();
    let mut far = elsewhere(&house).await;
    let (mut all, mut pieces) = (vec![], 0);
    let last = loop {
        let it = far.reads(house.thread, "photo.png", all.len() as u64).await.unwrap();
        assert_eq!((it.at, it.size), (all.len() as u64, 300_000));
        let piece = BASE64_STANDARD.decode(&it.piece).unwrap();
        if piece.is_empty() {
            break it;
        }
        all.extend(piece);
        pieces += 1;
    };
    assert!(all == bytes && pieces == 3, "{pieces}");
    assert!(last.path.ends_with("photo.png") && !last.path.starts_with(r"\\?\"), "{}", last.path);
    // By its whole path as well, and after somebody wrote it again it says so.
    fs::write(house.work.path().join("photo.png"), b"new").unwrap();
    let again = far.reads(house.thread, &last.path, 0).await.unwrap();
    assert_eq!((again.size, &*again.piece), (3, "bmV3"));
    for (name, code) in [("gone.md", NoCode::Missing), ("docs", NoCode::Failed)] {
        assert_eq!(far.reads(house.thread, name, 0).await.unwrap_err().code, code, "{name}");
    }
}

/// A page shows nothing that a link leads out to. The computer that shows it decides that, by this.
#[cfg(unix)]
#[tokio::test]
async fn a_file_behind_a_link_says_where_it_really_lies() {
    let (house, _owner) = House::new().await;
    let (site, else_where) = (house.work.path().join("site"), house.work.path().join("private"));
    fs::create_dir(&site).unwrap();
    fs::create_dir(&else_where).unwrap();
    fs::write(else_where.join("notes.txt"), "mine").unwrap();
    std::os::unix::fs::symlink(else_where.join("notes.txt"), site.join("one.txt")).unwrap();
    std::os::unix::fs::symlink(&else_where, site.join("all")).unwrap();
    let mut far = elsewhere(&house).await;
    for name in ["site/one.txt", "site/all/notes.txt", "site/../private/notes.txt"] {
        let whole = house.work.path().join(name).to_string_lossy().into_owned();
        let it = far.reads(house.thread, &whole, 0).await.unwrap();
        assert!(it.path.ends_with("/private/notes.txt"), "{name}: {}", it.path);
        let folder = fs::canonicalize(&site).unwrap();
        assert_eq!(far_page::below(&folder.to_string_lossy(), &it.path), None, "{name}");
    }
}

#[tokio::test]
async fn a_guest_reads_no_file_not_even_in_the_folder_of_their_room() {
    let (house, mut owner) = House::new().await;
    let path = house.work.path().join("private.txt");
    fs::write(&path, "nobody else").unwrap();
    let (_, mut guest) = house.guest(&mut owner, May::Ask, See::All, "Bo").await;
    for name in ["private.txt", &*path.to_string_lossy()] {
        assert_eq!(guest.reads(house.thread, name, 0).await.unwrap_err().code, NoCode::Forbidden);
    }
    // Nor what an agent looked at, not even by the step it was in.
    let id = guest.heard.len() as u64 + 1_000;
    guest.up(&Up::Get { id, get: Get::Seen { thing: house.thread, item: ItemId::new() } });
    let no = loop {
        if let Down::Got { id: it, got: Err(no) } = guest.hear().await.unwrap()
            && it == id
        {
            break no;
        }
    };
    assert_eq!(no.code, NoCode::Forbidden);
    assert!(!guest.all().contains("bm9ib2R5"), "its first letters, as they would come");
}
