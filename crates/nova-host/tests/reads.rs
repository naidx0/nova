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
        self.gets(Get::File { thing, name: name.into(), at }).await
    }

    /// For a place with so many dots, and with what came in it.
    async fn sees(&mut self, thing: ThingId, name: &str, dots: [u32; 2]) -> Result<(FilePiece, Vec<u8>), No> {
        let it = self.gets(Get::Picture { thing, name: name.into(), dots }).await?;
        let bytes = BASE64_STANDARD.decode(&it.piece).unwrap();
        Ok((it, bytes))
    }

    async fn gets(&mut self, get: Get) -> Result<FilePiece, No> {
        let id = self.heard.len() as u64 + 1_000;
        self.up(&Up::Get { id, get });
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

/// No dot is like the one beside it, so it weighs as much as one can.
fn dots(wide: u32, high: u32) -> Vec<u8> {
    let mut n = 7u32;
    let next = |_, _| {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        image::Rgb([(n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8])
    };
    let mut to = std::io::Cursor::new(vec![]);
    image::RgbImage::from_fn(wide, high, next).write_to(&mut to, image::ImageFormat::Png).unwrap();
    to.into_inner()
}

/// One of four megabytes stands in a row of an answer on another computer. It goes there as large as its place is.
#[tokio::test]
async fn a_picture_of_an_answer_goes_to_another_computer_as_large_as_its_place() {
    let (house, _owner) = House::new().await;
    let at = house.work.path().join("shop.png");
    let whole = dots(1_600, 1_000);
    assert!(whole.len() > 4 << 20);
    fs::write(&at, &whole).unwrap();
    let mut far = elsewhere(&house).await;
    for (name, room, light) in [
        ("shop.png", [720, 300], 720 * 300),
        (&*at.to_string_lossy(), [1_600, 1_040], 512 << 10),
        // Nobody gets more by saying that there is room for it.
        ("shop.png", [u32::MAX, u32::MAX], 512 << 10),
        ("shop.png", [0, 0], 512 << 10),
    ] {
        let (it, bytes) = far.sees(house.thread, name, room).await.unwrap();
        assert!(it.path.ends_with("shop.png") && it.at == 0 && it.size == bytes.len() as u64, "{room:?}: all at once");
        assert!(bytes.len() <= light, "{room:?}: {} bytes", bytes.len());
        let is = image::load_from_memory(&bytes).unwrap();
        assert!(is.width() <= room[0].max(1) && is.height() <= room[1].max(1), "{} by {}", is.width(), is.height());
        if room[0] == 720 {
            assert!(is.height() > 200, "sharp enough for its place: {} by {}", is.width(), is.height());
        }
    }
}

/// What it is stands in its first bytes. Its name says nothing, and what is none never leaves this computer this way.
#[tokio::test]
async fn only_what_is_a_picture_goes_as_one() {
    let (house, _owner) = House::new().await;
    let put = |name: &str, bytes: &[u8]| fs::write(house.work.path().join(name), bytes).unwrap();
    let (small, svg) = (dots(40, 20), b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\"/>");
    put("small.txt", &small);
    put("sign.svg", svg);
    put("moves.gif", &[&b"GIF89a"[..], &vec![7; 600 << 10]].concat());
    put("notes.png", b"nobody else");
    put("page.svg", b"<html><body>nobody else<svg/></body></html>");
    put("none.png", b"");
    fs::create_dir(house.work.path().join("docs.png")).unwrap();
    let mut far = elsewhere(&house).await;
    let room = [720, 300];
    assert_eq!(far.sees(house.thread, "small.txt", room).await.unwrap().1, small, "it is as small as that already");
    assert_eq!(far.sees(house.thread, "sign.svg", room).await.unwrap().1, svg);
    let (it, bytes) = far.sees(house.thread, "moves.gif", room).await.unwrap();
    assert_eq!((it.size, bytes.len()), ((600 << 10) + 6, 0), "a picture, and nothing here makes it small");
    for name in ["notes.png", "page.svg", "none.png", "docs.png"] {
        assert_eq!(far.sees(house.thread, name, room).await.unwrap_err().code, NoCode::Failed, "{name}");
    }
    assert_eq!(far.sees(house.thread, "gone.png", room).await.unwrap_err().code, NoCode::Missing);
    assert!(!far.all().contains("bm9ib2R5"), "its first letters, as they would come");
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
        let folder = files::real(&site).unwrap();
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
    fs::write(house.work.path().join("shop.png"), dots(40, 20)).unwrap();
    let no = guest.sees(house.thread, "shop.png", [720, 300]).await.unwrap_err();
    assert_eq!(no.code, NoCode::Forbidden, "nor a picture that an answer names");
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
