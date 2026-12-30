//! What a person does with a session that works on another computer, and a guest who is in it.

use super::*;
use nova_model::{
    PersonId,
    rooms::{DoRoom, May, See},
};

/// A guest speaks to the agents of the computer that they came to. This one works on another, and no agent here takes its place.
#[tokio::test]
async fn a_guest_starts_no_agent_here_in_a_session_that_works_elsewhere() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("There", "say One")).await;
    let there = helper(&mut far, it.boss, "There").await.id;
    until_row(&mut near, there, "it is done", |it| !it.busy() && it.line == "One").await;
    let guest = PersonId::new();
    near.does(Act::Room(DoRoom::Invite { workspace: false, thing: there, guest, may: May::Ask, see: See::All })).await;
    let (stream, comes) = tokio::io::duplex(1 << 20);
    let who =
        Accepted { stream: Box::new(comes), thread: Some(ThingId(guest.0)), who: None, active: Box::new(|| true) };
    assert!(it.comes_in(who).await);
    let mut ada = Seat::at(Box::new(stream));
    ada.open(there);
    ada.does(Act::Room(DoRoom::Name { thing: there, name: "Ada".into() })).await;
    ada.until_said("One").await;
    for text in ["@agent\nsay from a guest", "Only words"] {
        let no = ada.says(there, text).await;
        assert!(matches!(&no, Outcome::No(no) if no.words.contains("sessions of this computer")), "{text}: {no:?}");
    }
    assert!(!it.told(0).contains("from a guest") && !it.told(1).contains("from a guest"));
}

/// It failed there, and the person goes on without it. That is decided on both, with the moment of the press.
#[tokio::test]
async fn one_that_failed_elsewhere_is_set_aside_at_the_moment_of_the_press() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("There", "fail No more")).await;
    let there = helper(&mut far, it.boss, "There").await.id;
    let row = until_row(&mut near, there, "it failed", |it| it.mark == Mark::Stopped).await;
    assert!(row.undecided());
    let at = row.touched - 60_000;
    near.does(Act::Settle { id: there, settled: true, at: Some(at) }).await;
    for seat in [&mut near, &mut far] {
        let row = until_row(seat, there, "it is set aside", |it| it.settled).await;
        assert_eq!((row.without, row.settled_at, row.undecided()), (true, Some(at), false), "{row:?}");
    }
}
