//! Where the person is signed in on one computer stands at all of their computers. The browser is in the windows, so they say it,
//! and the engine keeps it for when none is open. And what they sign out of: whoever hears that keeps it for the computer that
//! it is for.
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
    SignedSite { site: site.into(), address: format!("https://login.{site}"), on, at: at(moment) }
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

/// A word that lets somebody in can stand anywhere in an address, and who they are as well. So only its house goes.
#[tokio::test]
async fn nothing_that_lets_somebody_in_goes_to_another_computer() {
    let (house, mut owner) = House::new().await;
    let mut laptop = elsewhere(&house).await;
    let to = |name: &str, address: &str| SignedSite { address: address.into(), ..site(name, true, 1) };
    let said = vec![
        to("shop.example", "https://olga:s3cret@login.shop.example/in?user=olga&token=abc#olga"),
        // One of these letters is a door.
        to("wiki.example", "https://wiki.example/login/sk-of-nobody-0123456789"),
        to("desk.example", "https://desk.example/in/aB3dE5fG7hJ9kL1mN2pQ4rS6"),
        // It is not what it says it is.
        to("bank.example", "https://evil.example/in"),
        // This computer is another one there, and a file is no website.
        to("localhost:3000", "http://localhost:3000/in"),
        to("notes", "file:///home/olga/notes.html"),
    ];
    assert_eq!(says(&mut owner, said).await, Ok(Got::Signed));
    let is = [
        to("desk.example", "https://desk.example"),
        to("evil.example", "https://evil.example"),
        to("shop.example", "https://login.shop.example"),
        to("wiki.example", "https://wiki.example"),
    ];
    hears(&mut laptop, &is).await;
    // No number of a computer can have one of these in it.
    for word in ["olga", "s3cret", "token", "sk-of-nobody", "aB3dE5", "localhost", "notes.html", "example/in"] {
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

fn out(of: OutOf, on: HostId, moment: Ms) -> SignOut {
    SignOut { of, on, at: at(moment), stays: false, done: false }
}

fn shop() -> OutOf {
    OutOf::Site("shop.example".into())
}

/// What a window knows now of what one signed out of.
fn outs(seat: &Seat) -> Vec<SignOut> {
    let said = |down: &Down| if let Down::Signed(it) = down { Some(it.outs.clone()) } else { None };
    seat.heard.iter().rev().find_map(said).unwrap_or_default()
}

async fn hears_out(seat: &mut Seat, all: &[SignOut]) {
    seat.until("what one signs out of", |s| outs(s) == all).await;
}

/// The computer that it is for is off now. Whichever of the others it meets first tells it.
#[tokio::test]
async fn what_one_signs_out_of_on_a_computer_that_is_off_is_kept_by_the_others() {
    let (mut house, mut owner) = House::new().await;
    let (mut laptop, (_, mut guest)) =
        (elsewhere(&house).await, house.guest(&mut owner, May::Ask, See::All, "Ada").await);
    let (off, lost) = (HostId::new(), HostId::new());
    let all = [out(shop(), off, 1_000), out(OutOf::All, lost, 2_000)];
    let no = guest.act(Act::SignOuts(all.to_vec())).await;
    assert!(matches!(no, Outcome::No(No { code: NoCode::Forbidden, .. })), "{no:?}");
    // It can be said at each computer of the person.
    laptop.does(Act::SignOuts(all.to_vec())).await;
    hears_out(&mut laptop, &all).await;
    hears_out(&mut owner, &all).await;
    owner.says(house.thread, "@agent\nsay Good morning").await;
    guest.until_said("Good morning").await;
    assert!(!guest.all().contains("shop.example"), "{}", guest.all());
    drop((owner, laptop, guest));
    house.host.end();
    (house.door, house.host) = house::start(house.folder.path());
    hears_out(&mut elsewhere(&house).await, &all).await;
}

/// What two computers tell each other crosses on its way, and each says it again when they meet.
#[tokio::test]
async fn of_two_words_about_the_same_the_later_one_counts() {
    let (_house, mut owner) = House::new().await;
    let off = HostId::new();
    let said = out(shop(), off, 1_000);
    let stays = SignOut { stays: true, ..said.clone() };
    let done = SignOut { done: true, ..said.clone() };
    let (anew, other) = (out(shop(), off, 2_000), out(shop(), HostId::new(), 1_500));
    for (case, new, counts) in [
        ("it is said", &said, &said),
        ("and taken back", &stays, &stays),
        ("another computer says it again, as it heard it first", &said, &stays),
        ("it was done before it was taken back", &done, &done),
        ("who took it back says so again", &stays, &done),
        ("the person signs out once more", &anew, &anew),
        ("what was done before that is no news", &done, &anew),
    ] {
        owner.does(Act::SignOuts(vec![new.clone()])).await;
        hears_out(&mut owner, std::slice::from_ref(counts)).await;
        let told = |s: &Seat| s.heard.iter().filter(|it| matches!(it, Down::Signed(_))).count();
        let before = told(&owner);
        owner.does(Act::SignOuts(vec![new.clone(), new.clone()])).await;
        assert_eq!((told(&owner), outs(&owner)), (before, vec![counts.clone()]), "{case}");
    }
    // The same site on another computer is something else.
    owner.does(Act::SignOuts(vec![other.clone()])).await;
    hears_out(&mut owner, &[anew, other]).await;
}

#[tokio::test]
async fn what_only_a_newer_nova_knows_is_given_on_as_it_came() {
    let (house, mut owner) = House::new().await;
    let new = out(OutOf::Unknown(serde_json::json!({"passkey": "shop.example"})), HostId::new(), 1_000);
    owner.does(Act::SignOuts(vec![new.clone()])).await;
    hears_out(&mut owner, std::slice::from_ref(&new)).await;
    hears_out(&mut elsewhere(&house).await, std::slice::from_ref(&new)).await;
    assert!(owner.all().contains(r#""of":{"passkey":"shop.example"}"#), "{}", owner.all());
}

/// A computer can be off for half a year. What is done needs nobody any more.
#[tokio::test]
async fn what_waits_is_kept_and_what_is_done_is_forgotten_after_a_while() {
    let (_house, mut owner) = House::new().await;
    let long_ago = |n: u128| out(shop(), HostId(uuid::Uuid::from_u128(n)), -200 * 24 * 3_600_000);
    let waits = long_ago(1);
    let (done, stays) = (SignOut { done: true, ..long_ago(2) }, SignOut { stays: true, ..long_ago(3) });
    owner.does(Act::SignOuts(vec![done, waits.clone(), stays])).await;
    hears_out(&mut owner, std::slice::from_ref(&waits)).await;
    let many: Vec<_> =
        (0..signed::MOST as Ms + 500).map(|n| out(OutOf::Site(format!("s{n:05}.example")), waits.on, n)).collect();
    owner.does(Act::SignOuts(many.clone())).await;
    hears_out(&mut owner, &many[500..]).await;
}
