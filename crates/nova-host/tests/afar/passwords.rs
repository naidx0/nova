//! Saved passwords go to another computer of the person after a yes at both: sealed to a key that is made for one request,
//! once, for a few minutes. The engines and the line carry it and can read nothing of it. The windows are played here, and
//! every password is made up.
use super::*;
use nova_keys::Key;
use nova_model::passwords::{AskPasswords, Gives, GotPasswords, Marks, Passwords, PasswordsAsk, Sealed, Wish};
use std::fs;
use uuid::Uuid;

const ROAD: &str = "the second";
const SITE: &str = "https://bread.example";
const NAME: &str = "ada-of-the-bakery";
const PASSWORD: &str = "made-up-word-7741";

type Said = std::result::Result<GotPasswords, No>;

/// The window that wants them: only it has the half that opens.
fn wants() -> (Key, Wish) {
    let key = Key::of(Uuid::new_v4().as_bytes());
    let lock = coded(key.lock().bytes());
    (key, Wish { id: Uuid::new_v4(), lock, only: vec![] })
}

fn coded(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn plain(text: &str) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(text).unwrap()
}

/// What the other window does with its yes.
fn seals(wish: &Wish) -> Sealed {
    let lock = nova_keys::Lock::read(&plain(&wish.lock)).unwrap();
    let words = json!([[SITE, NAME, PASSWORD]]).to_string();
    Sealed(coded(&lock.seal(words.as_bytes(), &wish.id.to_string()).unwrap()))
}

fn asks(seat: &Seat, ask: AskPasswords) -> u64 {
    let id = Uuid::now_v7().as_u64_pair().1 >> 12;
    seat.up(&Up::Get { id, get: Get::Passwords(ask) });
    id
}

async fn said(seat: &mut Seat, id: u64) -> Said {
    let its = |down: &Down| match down {
        Down::Got { id: came, got } if *came == id => Some(got.clone()),
        _ => None,
    };
    until(seat, "an answer", |s| s.heard.iter().any(|it| its(it).is_some())).await;
    match seat.heard.iter().find_map(its).unwrap()? {
        Got::Passwords(it) => Ok(it),
        other => panic!("not that: {other:?}"),
    }
}

async fn gets(seat: &mut Seat, ask: AskPasswords) -> Said {
    let id = asks(seat, ask);
    said(seat, id).await
}

/// The person at the first one presses.
fn brings(near: &Seat) -> (Key, Wish, u64) {
    let (key, wish) = wants();
    let id = asks(near, AskPasswords::Bring { road: ROAD.into(), wish: wish.clone() });
    (key, wish, id)
}

fn questions(seat: &Seat) -> Vec<PasswordsAsk> {
    let one = |down: &Down| if let Down::Passwords(it) = down { Some(it.clone()) } else { None };
    seat.heard.iter().filter_map(one).collect()
}

/// The question comes up there. `before`: so many were there already.
async fn question(far: &mut Seat, before: usize) -> PasswordsAsk {
    until(far, "the question", |s| questions(s).len() > before).await;
    questions(far).pop().unwrap()
}

async fn is_over(far: &mut Seat, id: Uuid) {
    until(far, "the question goes", |s| s.heard.iter().any(|it| *it == Down::PageCut { id })).await;
}

/// As a window that is closed: it sends nothing more and hears nothing more. On Windows a line ends only with both.
fn closes(seat: Seat) {
    seat.line.end(None);
}

fn yes(ask: &PasswordsAsk) -> AskPasswords {
    AskPasswords::Says { id: ask.id, gives: Some(Gives::Sealed(seals(ask.wish.as_ref().unwrap()))) }
}

/// Another computer of the person, as a window or as an engine, at the second one.
async fn from_afar(it: &Two) -> Box<dyn Stream> {
    Way2(it.wire.clone()).dial().await.unwrap()
}

/// Nothing of it is anywhere: on the line, in a file, or in what somebody else heard.
fn nobody_read_it(it: &Two, others: &[&Seat]) {
    let line = it.wire.heard.lock().unwrap().clone();
    let holds = |words: &str| line.windows(words.len()).any(|one| one == words.as_bytes());
    assert!(holds("passwords_wish"), "this reads what goes over the line");
    for word in [SITE, "bread.example", NAME, PASSWORD] {
        for word in [word.to_owned(), coded(word.as_bytes())] {
            assert!(!holds(&word), "{word} went over the line");
            for folder in &it.folders {
                assert!(crate::servers::holds(folder.path(), &word).is_empty(), "{word} is in a file or a log");
            }
            assert!(others.iter().all(|it| !it.all().contains(&word)), "{word} was told to somebody");
        }
    }
}

#[tokio::test]
async fn saved_passwords_come_sealed_after_the_yes_there_and_nobody_on_the_way_reads_even_a_site() {
    let (it, mut near, mut far) = Two::new().await;
    let mut beside = it.seat(1).await;
    let (key, wish, id) = brings(&near);
    let ask = question(&mut far, 0).await;
    assert_eq!(
        (&*ask.device, &*ask.name, ask.wish.as_ref()),
        ("the first", "Laptop", Some(&wish)),
        "one sees who asks"
    );
    assert_eq!(question(&mut beside, 0).await, ask, "each window there has it, wherever the person sits");
    // As long as nobody says yes, nothing comes.
    _ = timeout(Duration::from_millis(500), async { while near.hear().await.is_ok() {} }).await;
    assert!(!near.heard.iter().any(|down| matches!(down, Down::Got { id: came, .. } if *came == id)));

    assert_eq!(gets(&mut far, yes(&ask)).await, Ok(GotPasswords::Heard));
    let Ok(GotPasswords::Sealed(sealed)) = said(&mut near, id).await else { panic!("nothing came") };
    let words = key.open(&plain(&sealed.0), &wish.id.to_string()).unwrap();
    assert_eq!(*words, json!([[SITE, NAME, PASSWORD]]).to_string().into_bytes());
    assert_eq!(format!("{sealed:?}"), "(sealed)", "also in a log it says nothing");
    is_over(&mut beside, ask.id).await;
    nobody_read_it(&it, &[&near, &far, &beside]);
    // The yes was for this one time.
    for seat in [&mut far, &mut beside] {
        assert_eq!(gets(seat, yes(&ask)).await.unwrap_err().code, NoCode::Missing);
    }
}

/// How many there are is a number and no question. A no is said as one.
#[tokio::test]
async fn how_many_there_are_disturbs_nobody_and_a_no_brings_nothing() {
    let (it, mut near, mut far) = Two::new().await;
    let id = asks(&near, AskPasswords::Count { road: ROAD.into() });
    let ask = question(&mut far, 0).await;
    assert_eq!(ask.wish, None, "nobody is asked for that");
    // The number is all that one gets for it.
    let more = AskPasswords::Says { id: ask.id, gives: Some(Gives::Sealed(seals(&wants().1))) };
    assert_eq!(gets(&mut far, more).await.unwrap_err().code, NoCode::Invalid);
    let many = AskPasswords::Says { id: ask.id, gives: Some(Gives::Count(187)) };
    assert_eq!(gets(&mut far, many).await, Ok(GotPasswords::Heard));
    assert_eq!(said(&mut near, id).await, Ok(GotPasswords::Count(187)));

    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 1).await;
    assert_eq!(gets(&mut far, AskPasswords::Says { id: ask.id, gives: None }).await, Ok(GotPasswords::Heard));
    assert_eq!(said(&mut near, id).await.unwrap_err().words, "Desk gave none.");
    assert_eq!(gets(&mut far, yes(&ask)).await.unwrap_err().code, NoCode::Missing, "a no stays one");
    drop(it);
}

fn knows(ask: &PasswordsAsk, many: u32) -> AskPasswords {
    AskPasswords::Says { id: ask.id, gives: Some(Gives::Count(many)) }
}

/// Each window knows what was kept while it was open. One that knows of none answers for nobody: the question stands until a
/// person says yes or no, or until no window is left that knows of any.
#[tokio::test]
async fn a_window_that_knows_of_none_does_not_end_the_question() {
    let (it, mut near, mut far) = Two::new().await;
    let mut beside = it.seat(1).await;
    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 0).await;
    question(&mut beside, 0).await;
    assert_eq!(gets(&mut beside, knows(&ask, 3)).await.unwrap_err().code, NoCode::Invalid, "a number is no yes");
    assert_eq!(gets(&mut beside, knows(&ask, 0)).await, Ok(GotPasswords::Heard));
    assert_eq!(gets(&mut far, yes(&ask)).await, Ok(GotPasswords::Heard));
    assert!(matches!(said(&mut near, id).await, Ok(GotPasswords::Sealed(_))));

    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 1).await;
    question(&mut beside, 1).await;
    for seat in [&mut beside, &mut far] {
        assert_eq!(gets(seat, knows(&ask, 0)).await, Ok(GotPasswords::Heard));
    }
    assert_eq!(said(&mut near, id).await.unwrap_err().words, "No passwords are saved on Desk.");

    // The other one goes without a word, and it may have known of some.
    let (_, _, id) = brings(&near);
    let ask = question(&mut beside, 2).await;
    question(&mut far, 2).await;
    assert_eq!(gets(&mut beside, knows(&ask, 0)).await, Ok(GotPasswords::Heard));
    closes(far);
    assert_eq!(said(&mut near, id).await.unwrap_err().words, "Open Nova on Desk and try again.");
}

/// How many there are says the window that knows of most, whoever answers first. One that goes without a word is not
/// waited for.
#[tokio::test]
async fn how_many_there_are_says_the_window_that_knows_of_most() {
    let (it, mut near, mut far) = Two::new().await;
    let mut beside = it.seat(1).await;
    let count = || AskPasswords::Count { road: ROAD.into() };
    let id = asks(&near, count());
    let ask = question(&mut far, 0).await;
    question(&mut beside, 0).await;
    assert_eq!(gets(&mut beside, knows(&ask, 3)).await, Ok(GotPasswords::Heard));
    assert_eq!(gets(&mut far, knows(&ask, 187)).await, Ok(GotPasswords::Heard));
    assert_eq!(said(&mut near, id).await, Ok(GotPasswords::Count(187)));

    let id = asks(&near, count());
    let ask = question(&mut beside, 1).await;
    question(&mut far, 1).await;
    assert_eq!(gets(&mut beside, knows(&ask, 3)).await, Ok(GotPasswords::Heard));
    closes(far);
    assert_eq!(said(&mut near, id).await, Ok(GotPasswords::Count(3)));
}

fn marks(all: &[u64], left: &[u64]) -> Marks {
    Marks { of: "the first".into(), all: all.into(), left: left.into() }
}

fn shows(ask: &PasswordsAsk, all: &[u64], left: &[u64]) -> AskPasswords {
    AskPasswords::Says { id: ask.id, gives: Some(Gives::Which(marks(all, left))) }
}

/// Which there are is a number for each. Every window may know of some that the others do not know of.
#[tokio::test]
async fn which_there_are_say_all_windows_together() {
    let (it, mut near, mut far) = Two::new().await;
    let mut beside = it.seat(1).await;
    let id = asks(&near, AskPasswords::Count { road: ROAD.into() });
    let ask = question(&mut far, 0).await;
    question(&mut beside, 0).await;
    assert_eq!((ask.which, &ask.wish), (true, &None), "nobody is asked for that");
    assert_eq!(gets(&mut beside, shows(&ask, &[7, 3], &[3])).await, Ok(GotPasswords::Heard));
    assert_eq!(gets(&mut far, shows(&ask, &[9, 7], &[9])).await, Ok(GotPasswords::Heard));
    assert_eq!(said(&mut near, id).await, Ok(GotPasswords::Which(marks(&[3, 7, 9], &[3, 9]))));
    // One window knows of none, and that takes nothing away.
    let id = asks(&near, AskPasswords::Count { road: ROAD.into() });
    let ask = question(&mut far, 1).await;
    question(&mut beside, 1).await;
    assert_eq!(gets(&mut far, shows(&ask, &[9], &[])).await, Ok(GotPasswords::Heard));
    assert_eq!(gets(&mut beside, knows(&ask, 0)).await, Ok(GotPasswords::Heard));
    assert_eq!(said(&mut near, id).await, Ok(GotPasswords::Which(marks(&[9], &[]))));

    // They are no yes, and the question stays.
    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 2).await;
    assert!(!ask.which);
    assert_eq!(gets(&mut far, shows(&ask, &[7], &[])).await.unwrap_err().code, NoCode::Invalid);
    assert_eq!(gets(&mut far, yes(&ask)).await, Ok(GotPasswords::Heard));
    assert!(matches!(said(&mut near, id).await, Ok(GotPasswords::Sealed(_))));
}

/// An older Nova hangs up on the word for the marks, and says how many there are. One that asks that way hears no mark.
#[tokio::test]
async fn an_older_nova_says_how_many_there_are_and_hears_it() {
    let (it, mut near, mut far) = Two::new().await;
    *it.wire.knows_no.lock().unwrap() = Some("passwords_which");
    let id = asks(&near, AskPasswords::Count { road: ROAD.into() });
    let ask = question(&mut far, 0).await;
    assert!(!ask.which);
    assert_eq!(gets(&mut far, shows(&ask, &[7], &[])).await.unwrap_err().code, NoCode::Invalid);
    assert_eq!(gets(&mut far, knows(&ask, 187)).await, Ok(GotPasswords::Heard));
    assert_eq!(said(&mut near, id).await, Ok(GotPasswords::Count(187)));
    assert_eq!(questions(&far).len(), 1, "the other word never came so far");
}

/// Only what is new there was asked for, and it is gone meanwhile. That is no error, and not the word that nothing is saved
/// there.
#[tokio::test]
async fn what_was_new_and_is_gone_since_is_no_error() {
    let (_it, mut near, mut far) = Two::new().await;
    let none = No { code: NoCode::Failed, words: "No passwords are saved on Desk.".into() };
    for (n, (only, says)) in [(vec![7], Ok(GotPasswords::Count(0))), (vec![], Err(none))].into_iter().enumerate() {
        let id = asks(&near, AskPasswords::Bring { road: ROAD.into(), wish: Wish { only, ..wants().1 } });
        let ask = question(&mut far, n).await;
        assert_eq!(gets(&mut far, knows(&ask, 0)).await, Ok(GotPasswords::Heard));
        assert_eq!(said(&mut near, id).await, says);
    }
}

/// A key store that cannot be read is no empty one. What another window could read counts more, and "none" counts less.
#[tokio::test]
async fn passwords_that_could_not_be_read_are_not_none() {
    const WHY: &str = "Couldn't read the passwords on Desk.";
    let (it, mut near, mut far) = Two::new().await;
    let mut beside = it.seat(1).await;
    let unread = |ask: &PasswordsAsk| AskPasswords::Says { id: ask.id, gives: Some(Gives::Unread) };
    for (n, (other, comes)) in [(0, Err(WHY)), (3, Ok(GotPasswords::Count(3)))].into_iter().enumerate() {
        let id = asks(&near, AskPasswords::Count { road: ROAD.into() });
        let ask = question(&mut far, n).await;
        question(&mut beside, n).await;
        assert_eq!(gets(&mut far, unread(&ask)).await, Ok(GotPasswords::Heard));
        assert_eq!(gets(&mut beside, knows(&ask, other)).await, Ok(GotPasswords::Heard));
        assert_eq!(said(&mut near, id).await.map_err(|no| no.words), comes.map_err(String::from));
    }
    // The same where the person is to be asked, and nobody could show them anything.
    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 2).await;
    question(&mut beside, 2).await;
    assert_eq!(gets(&mut far, unread(&ask)).await, Ok(GotPasswords::Heard));
    assert_eq!(gets(&mut beside, knows(&ask, 0)).await, Ok(GotPasswords::Heard));
    assert_eq!(said(&mut near, id).await.unwrap_err().words, WHY);
}

/// One hangs and stays open. The engine there gives up on it first, so that what the others said still comes.
#[tokio::test]
async fn how_many_there_are_comes_also_when_one_window_stays_silent() {
    let (it, mut near, mut far) = Two::new().await;
    let mut silent = it.seat(1).await;
    // The one that is asked begins to count when it hears the question, and that is later than the one that asks.
    it.wire.slow.store(500, SeqCst);
    let id = asks(&near, AskPasswords::Count { road: ROAD.into() });
    let ask = question(&mut far, 0).await;
    question(&mut silent, 0).await;
    assert_eq!(gets(&mut far, knows(&ask, 187)).await, Ok(GotPasswords::Heard));
    assert_eq!(said(&mut near, id).await, Ok(GotPasswords::Count(187)));
    drop(silent);
}

/// `nova status` and `nova door` are on a line like a window, and nobody can say yes in them.
#[tokio::test]
async fn a_command_in_a_terminal_is_not_asked_and_not_waited_for() {
    let (it, mut near, mut far) = Two::new().await;
    let mut commands = vec![];
    for name in nova_model::COMMANDS {
        use nova_link::{Local, Road};
        let mut seat = Seat::at_as(Local::of(it.folders[1].path()).unwrap().dial().await.unwrap(), name);
        until(&mut seat, "it is there", |s| s.heard.iter().any(|it| matches!(it, Down::Rows { .. }))).await;
        commands.push(seat);
    }
    let (_, _, id) = brings(&near);
    question(&mut far, 0).await;
    // The only window goes, and with it whoever could say yes.
    closes(far);
    assert_eq!(said(&mut near, id).await.unwrap_err().words, "Open Nova on Desk and try again.");
    for seat in &mut commands {
        _ = timeout(Duration::from_millis(200), async { while seat.hear().await.is_ok() {} }).await;
        assert!(questions(seat).is_empty(), "it does not even hear of it");
    }
}

/// The press and the one that takes it back can come right behind each other. In that order nothing may stand there, and one
/// that takes back what is over takes nothing from the next press.
#[tokio::test]
async fn what_is_taken_back_at_once_leaves_no_question_there() {
    let (_it, mut near, mut far) = Two::new().await;
    asks(&near, AskPasswords::Leave(Uuid::new_v4()));
    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 0).await;
    assert_eq!(gets(&mut far, yes(&ask)).await, Ok(GotPasswords::Heard));
    assert!(matches!(said(&mut near, id).await, Ok(GotPasswords::Sealed(_))));

    for round in 0..40 {
        let (_, wish, id) = brings(&near);
        assert_eq!(gets(&mut near, AskPasswords::Leave(wish.id)).await, Ok(GotPasswords::Heard));
        let no = said(&mut near, id).await.unwrap_err();
        assert!(!no.words.starts_with("Not approved"), "the question stood there to its end, round {round}");
    }
}

/// Who controls the other computer, sits in a room or is a program here says no yes in place of the person.
#[tokio::test]
async fn only_a_window_of_that_computer_itself_says_yes() {
    let (it, mut near, mut far) = Two::new().await;
    let folder = Some(it.work.path().display().to_string());
    far.does(Act::MakeWorkspace { id: it.space, name: "there".into(), folder }).await;
    let boss = it.session(&mut far, "Here").await;
    far.open(boss);
    let mut afar = Seat::at(from_afar(&it).await);
    let mut ada = {
        use nova_model::rooms::{DoRoom, May, See};
        let guest = PersonId::new();
        let room = DoRoom::Invite { workspace: false, thing: boss, guest, may: May::Ask, see: See::All };
        far.does(Act::Room(room)).await;
        let (stream, comes) = tokio::io::duplex(1 << 20);
        let thread = Some(ThingId(guest.0));
        let who = Accepted { stream: Box::new(comes), thread, who: None, active: Box::new(|| true) };
        let door = it.wire.door.lock().unwrap().clone().unwrap();
        assert!(door.send(who).await.is_ok());
        Seat::at(Box::new(stream))
    };
    // What an agent starts is on such a line: it says hello and watches nothing.
    let mut program = {
        use nova_link::{Local, Road};
        let (ear, line, send) = nova_link::open(Local::of(it.folders[1].path()).unwrap().dial().await.unwrap());
        tokio::spawn(send);
        let seat = Seat { ear, line, heard: vec![] };
        seat.up(&Up::Hello { protocol: PROTOCOL, window: "tools".into() });
        seat
    };

    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 0).await;
    for (who, seat) in [("afar", &mut afar), ("a guest", &mut ada), ("a program", &mut program)] {
        for ask in [
            yes(&ask),
            AskPasswords::Bring { road: ROAD.into(), wish: wants().1 },
            AskPasswords::Count { road: ROAD.into() },
            AskPasswords::Leave(ask.wish.as_ref().unwrap().id),
        ] {
            assert_eq!(gets(seat, ask).await.unwrap_err().code, NoCode::Forbidden, "{who}");
        }
        assert!(questions(seat).is_empty(), "{who} does not even hear of it");
    }
    // And the question still stands there for the person.
    assert_eq!(gets(&mut far, yes(&ask)).await, Ok(GotPasswords::Heard));
    assert!(matches!(said(&mut near, id).await, Ok(GotPasswords::Sealed(_))));
}

/// Only a computer that is paired asks, up to the moment in which it would come.
#[tokio::test]
async fn who_is_not_paired_a_guest_and_a_room_get_nothing() {
    let (it, mut near, mut far) = Two::new().await;
    // The words of an engine, from somebody who came in with an invitation.
    let (stream, comes) = tokio::io::duplex(1 << 20);
    let guest = Accepted {
        stream: Box::new(comes),
        thread: Some(ThingId::new()),
        who: Some("the first".into()),
        active: Box::new(|| true),
    };
    let door = it.wire.door.lock().unwrap().clone().unwrap();
    assert!(door.send(guest).await.is_ok());
    let (mut ear, line, send) = nova_link::open(Box::new(stream));
    tokio::spawn(send);
    line.send(nova_link::Out::words(&Passwords::PasswordsWish { wish: wants().1, name: "Laptop".into() }).unwrap());
    assert!(timeout(LONG_ENOUGH, ear.next::<serde_json::Value>()).await.unwrap().is_err(), "it hangs up");
    // The same from a program on that computer itself.
    let local = nova_link::Local::of(it.folders[1].path()).unwrap();
    let (mut ear, line, send) = nova_link::open(nova_link::Road::dial(&local).await.unwrap());
    tokio::spawn(send);
    line.send(nova_link::Out::words(&Passwords::PasswordsWish { wish: wants().1, name: "Laptop".into() }).unwrap());
    assert!(timeout(LONG_ENOUGH, ear.next::<serde_json::Value>()).await.unwrap().is_err(), "it hangs up");
    assert!(questions(&far).is_empty());
    let nobody = AskPasswords::Bring { road: "somebody".into(), wish: wants().1 };
    assert_eq!(gets(&mut near, nobody).await.unwrap_err().code, NoCode::Missing);

    // Taken away while the question stands there: the yes comes too late.
    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 0).await;
    it.wire.paired.store(false, SeqCst);
    _ = gets(&mut far, yes(&ask)).await;
    let no = said(&mut near, id).await;
    assert!(no.is_err(), "{no:?}");
    nobody_read_it(&it, &[&near, &far]);
    let again = AskPasswords::Bring { road: ROAD.into(), wish: wants().1 };
    assert_eq!(gets(&mut near, again).await.unwrap_err().code, NoCode::Missing);
}

/// A few minutes, which are seconds here.
#[tokio::test]
async fn a_request_is_over_after_its_time_and_a_late_yes_gives_nothing() {
    let (it, mut near, mut far) = Two::new().await;
    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 0).await;
    assert_eq!(
        said(&mut near, id).await.unwrap_err().words,
        "Not approved on Desk. Try again when you're at that computer."
    );
    is_over(&mut far, ask.id).await;
    assert_eq!(gets(&mut far, yes(&ask)).await.unwrap_err().code, NoCode::Missing);
    nobody_read_it(&it, &[&near, &far]);
}

/// Taken back, broken off or closed on either side: the question goes, and a yes to it finds nobody.
#[tokio::test]
async fn what_ends_in_the_middle_leaves_nothing_behind() {
    let (it, mut near, mut far) = Two::new().await;
    let (_, wish, id) = brings(&near);
    let ask = question(&mut far, 0).await;
    // Another window cannot take it back.
    let mut beside = it.seat(0).await;
    _ = gets(&mut beside, AskPasswords::Leave(wish.id)).await;
    assert!(!far.heard.contains(&Down::PageCut { id: ask.id }));
    assert_eq!(gets(&mut near, AskPasswords::Leave(wish.id)).await, Ok(GotPasswords::Heard));
    assert!(said(&mut near, id).await.is_err());
    is_over(&mut far, ask.id).await;
    assert_eq!(gets(&mut far, yes(&ask)).await.unwrap_err().code, NoCode::Missing);

    // The line breaks.
    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 1).await;
    it.wire.hiccup();
    assert!(said(&mut near, id).await.is_err());
    is_over(&mut far, ask.id).await;
    assert_eq!(gets(&mut far, yes(&ask)).await.unwrap_err().code, NoCode::Missing);

    // The window that asked is closed, and with it the only key that opens.
    let (_, _, _) = brings(&beside);
    let ask = question(&mut far, 2).await;
    // The question goes with it, and not after its four seconds.
    let began = tokio::time::Instant::now();
    closes(beside);
    is_over(&mut far, ask.id).await;
    assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
    assert_eq!(gets(&mut far, yes(&ask)).await.unwrap_err().code, NoCode::Missing);

    // Nova is closed there while it asks, and one that is not open asks nobody.
    let (_, _, id) = brings(&near);
    question(&mut far, 3).await;
    closes(far);
    assert_eq!(said(&mut near, id).await.unwrap_err().words, "Open Nova on Desk and try again.");
    let (_, _, id) = brings(&near);
    assert_eq!(said(&mut near, id).await.unwrap_err().words, "Open Nova on Desk and try again.");
    let mut far = it.seat(1).await;
    assert_eq!(questions(&far).len(), 0);
    // After all of that it still works.
    let (_, _, id) = brings(&near);
    let ask = question(&mut far, 0).await;
    assert_eq!(gets(&mut far, yes(&ask)).await, Ok(GotPasswords::Heard));
    assert!(matches!(said(&mut near, id).await, Ok(GotPasswords::Sealed(_))));
    nobody_read_it(&it, &[&near, &far]);
}

/// So that nobody presses yes to the second one while they read the first.
#[tokio::test]
async fn one_question_stands_there_at_a_time() {
    let (_it, mut near, mut far) = Two::new().await;
    let (_, _, first) = brings(&near);
    let ask = question(&mut far, 0).await;
    let (_, _, second) = brings(&near);
    assert_eq!(said(&mut near, second).await.unwrap_err().words, "Desk is asked already.");
    assert_eq!(questions(&far).len(), 1);
    assert_eq!(gets(&mut far, yes(&ask)).await, Ok(GotPasswords::Heard));
    assert!(matches!(said(&mut near, first).await, Ok(GotPasswords::Sealed(_))));
}

#[tokio::test]
async fn an_older_nova_over_there_and_one_that_is_away_are_said() {
    let (it, mut near, _far) = Two::new().await;
    it.wire.old.store(true, SeqCst);
    let bring = || AskPasswords::Bring { road: ROAD.into(), wish: wants().1 };
    let no = gets(&mut near, bring()).await.unwrap_err();
    assert_eq!(no.words, "The other computer didn't respond. It may need a Nova update.");
    it.wire.old.store(false, SeqCst);
    it.wire.cut();
    let no = gets(&mut near, bring()).await.unwrap_err();
    assert_eq!(no.words, "The other computer is offline. Try again when it's back online.");
}

/// Nobody knows whether that computer is away, as when it wakes just now or its line only broke. Then nobody says so: it is
/// asked until it answers, and the question comes up there.
#[tokio::test]
async fn a_computer_whose_line_only_broke_is_not_called_away_but_asked_once_it_is_back() {
    let (it, mut near, mut far) = Two::new().await;
    it.wire.unsure.store(true, SeqCst);
    it.wire.cut();
    let wire = it.wire.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(700)).await;
        wire.mend();
    });
    let (_, _, id) = brings(&near);
    let came = tokio::select! {
        ask = question(&mut far, 0) => ask,
        no = said(&mut near, id) => panic!("nobody was asked there: {no:?}"),
    };
    assert_eq!(gets(&mut far, yes(&came)).await, Ok(GotPasswords::Heard));
    assert!(matches!(said(&mut near, id).await, Ok(GotPasswords::Sealed(_))));
}

/// An agent has no tool for any of it, whoever it works for: none by that name, and none that takes a word for it.
#[test]
fn no_tool_of_an_agent_has_a_word_for_saved_passwords() {
    fn names(it: &serde_json::Value, all: &mut Vec<String>) {
        match it {
            serde_json::Value::Object(map) => {
                all.extend(map.keys().cloned());
                map.values().for_each(|it| names(it, all));
            }
            serde_json::Value::Array(list) => list.iter().for_each(|it| names(it, all)),
            _ => {}
        }
    }
    let mut all = vec![];
    let read = |all: &str| serde_json::from_str::<Vec<serde_json::Value>>(all).unwrap();
    for tool in [nova_mcp::TOOLS, nova_mcp::MORE].into_iter().flat_map(read) {
        all.push(tool["name"].as_str().unwrap().to_owned());
        names(&tool["inputSchema"], &mut all);
    }
    assert!(all.iter().any(|it| it == "say") && all.iter().any(|it| it == "words"), "this reads them: {all:?}");
    let of_it = |it: &&String| ["passw", "wish", "sealed", "login"].iter().any(|word| it.to_lowercase().contains(word));
    assert_eq!(all.iter().find(of_it), None);
    // What they do to other computers goes by one file, and that file knows nothing of it.
    let source = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/tools.rs")).unwrap();
    assert!(!source.contains("nova_model::passwords") && !source.contains("Get::Passwords"));
}
