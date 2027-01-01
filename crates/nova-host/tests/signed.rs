//! Where the person is signed in on one computer stands at all of their computers. The browser is in the windows, so they say it,
//! and the engine keeps it for when none is open.
use super::house::{self, House, Seat};
use nova_link::Accepted;
use nova_model::{
    rooms::{May, See},
    *,
};

/// A moment of this hour, and all of them lie behind now.
fn at(moment: Ms) -> Ms {
    static BEGAN: std::sync::OnceLock<Ms> = std::sync::OnceLock::new();
    BEGAN.get_or_init(|| nova_store::now() - 3_600_000) + moment
}

fn site(site: &str, on: bool, moment: Ms) -> SignedSite {
    SignedSite { site: site.into(), address: format!("https://login.{site}/in"), on, at: at(moment) }
}

/// What a window knows of it now. Nothing: nobody told it.
fn knows(seat: &Seat) -> Option<Vec<SignedSite>> {
    let said = |down: &Down| if let Down::Signed(it) = down { Some(it.sites.clone()) } else { None };
    seat.heard.iter().rev().find_map(said)
}

async fn says(seat: &mut Seat, all: Vec<SignedSite>) -> Result<Got, No> {
    let id = uuid::Uuid::now_v7().as_u64_pair().1 >> 12;
    seat.up(&Up::Get { id, get: Get::Signed(all) });
    loop {
        if let Down::Got { id: came, got } = seat.hear().await.unwrap()
            && came == id
        {
            return got;
        }
    }
}

async fn hears(seat: &mut Seat, all: &[SignedSite]) {
    seat.until("where one is signed in", |s| knows(s).as_deref() == Some(all)).await;
}

/// The person at another computer of theirs.
async fn elsewhere(house: &House) -> Seat {
    let (near, far) = tokio::io::duplex(1 << 20);
    let door = Accepted { stream: Box::new(far), thread: None, who: Some("laptop".into()), active: Box::new(|| true) };
    assert!(house.door.send(door).await.is_ok());
    Seat::at(Box::new(near))
}

#[tokio::test]
async fn all_computers_of_a_person_hear_where_they_are_signed_in_on_this_one_and_a_guest_does_not() {
    let (house, mut owner) = House::new().await;
    let (mut laptop, (_, mut guest)) =
        (elsewhere(&house).await, house.guest(&mut owner, May::Ask, See::All, "Ada").await);
    let all = [site("bank.example", true, 2_000), site("shop.example", true, 1_000)];
    assert_eq!(says(&mut owner, vec![all[1].clone(), all[0].clone()]).await, Ok(Got::Signed));
    hears(&mut owner, &all).await;
    hears(&mut laptop, &all).await;
    hears(&mut house::here(house.folder.path()).await, &all).await;
    hears(&mut elsewhere(&house).await, &all).await;
    // What is so on this computer only a window of this computer knows.
    for seat in [&mut laptop, &mut guest] {
        let no = says(seat, vec![site("forum.example", true, 3_000)]).await;
        assert!(matches!(no, Err(No { code: NoCode::Forbidden, .. })), "{no:?}");
    }
    assert_eq!(says(&mut owner, vec![site("shop.example", false, 4_000)]).await, Ok(Got::Signed));
    hears(&mut laptop, &[all[0].clone(), site("shop.example", false, 4_000)]).await;
    owner.says(house.thread, "@agent\nsay Good morning").await;
    guest.until_said("Good morning").await;
    assert!(!guest.all().contains(".example"), "{}", guest.all());
}

/// Each window has its own list, and the one that was open longest does not know what the other one saw.
#[tokio::test]
async fn of_two_windows_the_one_counts_that_knows_it_since_later() {
    let (house, mut first) = House::new().await;
    let mut second = house::here(house.folder.path()).await;
    let old = vec![site("bank.example", true, 1_000), site("shop.example", true, 1_000)];
    assert_eq!(says(&mut first, old.clone()).await, Ok(Got::Signed));
    assert_eq!(
        says(&mut second, vec![site("shop.example", false, 2_000), site("wiki.example", true, 2_000)]).await,
        Ok(Got::Signed)
    );
    let now =
        [site("bank.example", true, 1_000), site("shop.example", false, 2_000), site("wiki.example", true, 2_000)];
    hears(&mut first, &now).await;
    hears(&mut second, &now).await;
    // It says its old list once more, as it does when it opens. Nothing of it is news, so nobody hears anything.
    assert_eq!(says(&mut first, old).await, Ok(Got::Signed));
    for seat in [&mut second, &mut first] {
        assert_eq!(says(seat, now.to_vec()).await, Ok(Got::Signed));
    }
    let told = |s: &Seat| s.heard.iter().filter(|it| matches!(it, Down::Signed(_))).count();
    assert_eq!((knows(&first).as_deref(), knows(&second).as_deref()), (Some(&now[..]), Some(&now[..])));
    assert!(told(&first) <= 3 && told(&second) <= 3, "{} and {}", told(&first), told(&second));
}

#[tokio::test]
async fn it_is_still_known_when_no_window_is_open_and_the_engine_began_anew() {
    let (mut house, mut owner) = House::new().await;
    let all = [site("shop.example", true, 1_000)];
    assert_eq!(says(&mut owner, all.to_vec()).await, Ok(Got::Signed));
    drop(owner);
    house.host.end();
    (house.door, house.host) = house::start(house.folder.path());
    hears(&mut elsewhere(&house).await, &all).await;
}

/// A word that lets somebody in can stand in an address, and who they are as well.
#[tokio::test]
async fn nothing_that_lets_somebody_in_goes_to_another_computer() {
    let (house, mut owner) = House::new().await;
    let mut laptop = elsewhere(&house).await;
    let to = |name: &str, address: &str| SignedSite { address: address.into(), ..site(name, true, 1) };
    let said = vec![
        to("shop.example", "https://ada:s3cret@login.shop.example/in?user=ada&token=abc#ada"),
        // One of these letters is a door.
        to("wiki.example", "https://wiki.example/login/sk-of-nobody-0123456789/in"),
        to("desk.example", "https://desk.example/in/aB3dE5fG7hJ9kL1mN2pQ4rS6"),
        // It is not what it says it is.
        to("bank.example", "https://evil.example/in"),
        // This computer is another one there, and a file is no website.
        to("localhost:3000", "http://localhost:3000/in"),
        to("notes", "file:///home/ada/notes.html"),
    ];
    assert_eq!(says(&mut owner, said).await, Ok(Got::Signed));
    let is = [
        to("desk.example", "https://desk.example"),
        to("evil.example", "https://evil.example/in"),
        to("shop.example", "https://login.shop.example/in"),
        to("wiki.example", "https://wiki.example"),
    ];
    hears(&mut laptop, &is).await;
    for word in ["ada", "s3cret", "token", "sk-of-nobody", "aB3dE5", "localhost", "notes.html"] {
        assert!(!laptop.all().contains(word), "{word} is in {}", laptop.all());
    }
}

/// What one left long ago is nobody's business any more, and a clock that went wrong for a day keeps nobody signed in.
#[tokio::test]
async fn a_site_that_one_left_is_forgotten_and_a_wrong_clock_does_no_harm() {
    let (_house, mut owner) = House::new().await;
    let days = |n: Ms| n * 24 * 3_600_000;
    let (left, old) = (site("left.example", false, -days(91)), site("old.example", true, -days(400)));
    let ahead = site("shop.example", true, days(300));
    assert_eq!(says(&mut owner, vec![left, old.clone(), ahead]).await, Ok(Got::Signed));
    owner
        .until("no time that is still to come", |s| {
            knows(s)
                .is_some_and(|it| it.iter().any(|it| it.on && it.site == "shop.example" && it.at <= nova_store::now()))
        })
        .await;
    assert!(knows(&owner).unwrap().iter().all(|it| it.site != "left.example"), "{:?}", knows(&owner));
    let out = SignedSite { at: nova_store::now(), ..site("shop.example", false, 0) };
    assert_eq!(says(&mut owner, vec![out.clone()]).await, Ok(Got::Signed));
    hears(&mut owner, &[old, out]).await;
}

/// So many are no list of a person. What is newest stays.
#[tokio::test]
async fn a_list_without_an_end_is_cut() {
    let (_house, mut owner) = House::new().await;
    let many: Vec<_> = (0..signed::MOST as Ms + 500).map(|n| site(&format!("s{n:05}.example"), true, n)).collect();
    assert_eq!(says(&mut owner, many.clone()).await, Ok(Got::Signed));
    hears(&mut owner, &many[500..]).await;
}
