//! How busy the computer is, said only to who looks at it.
#![cfg(any(windows, target_os = "macos"))]
#![allow(clippy::unwrap_used)]

use crate::house;

use std::time::Duration;

use house::*;
use nova_model::{
    health::{By, Load, Takes},
    rooms::{May, See},
    *,
};
use tokio::time::{Instant, timeout_at};

/// What this one hears of it in so many seconds, and when.
async fn hears(seat: &mut Seat, seconds: f32) -> Vec<(Instant, Load)> {
    let end = Instant::now() + Duration::from_secs_f32(seconds);
    let mut all = vec![];
    while let Ok(down) = timeout_at(end, seat.ear.next()).await {
        if let Down::Busy(load) = down.unwrap() {
            all.push((Instant::now(), load));
        }
    }
    all
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_who_looks_hears_it_and_at_most_once_in_two_seconds() {
    let (house, mut owner) = House::new().await;
    let mut other = here(house.folder.path()).await;
    let (_, mut guest) = house.guest(&mut owner, May::Write, See::All, "Sam").await;
    assert_eq!(hears(&mut owner, 3.0).await, [], "nobody looks yet");

    owner.up(&Up::Busy(true));
    // Somebody else's window may ask as often as it likes.
    guest.up(&Up::Busy(true));
    let began = Instant::now();
    let (told, others, guests) = tokio::join!(hears(&mut owner, 7.0), hears(&mut other, 7.0), hears(&mut guest, 7.0));
    assert!((3..=4).contains(&told.len()), "{told:?}");
    assert!(told[0].0 - began < Duration::from_millis(1800), "the first one comes soon");
    // They leave two seconds apart, and one of them can be a little longer on its way.
    let apart = |all: &[(Instant, Load)]| all.windows(2).all(|two| two[1].0 - two[0].0 > Duration::from_millis(1800));
    assert!(apart(&told), "{told:?}");
    for (_, it) in &told {
        assert!((0.0..=1.0).contains(&it.busy) && it.cores > 0 && it.used > 0.1 && it.used < it.all, "{it:?}");
    }
    assert_eq!((others.len(), guests.len()), (0, 0));

    // Whoever goes back and forth hears it no more often for that.
    let mut hasty = vec![told[told.len() - 1]];
    for _ in 0..12 {
        owner.up(&Up::Busy(false));
        owner.up(&Up::Busy(true));
        hasty.extend(hears(&mut owner, 0.3).await);
    }
    assert!(hasty.len() > 1 && apart(&hasty), "{hasty:?}");

    owner.up(&Up::Busy(false));
    // One can be on its way already.
    hears(&mut owner, 0.3).await;
    assert_eq!(hears(&mut owner, 5.0).await, [], "it said that nobody looks");
}

/// The window is gone in the middle, without a word.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_window_that_closes_takes_its_wish_along() {
    let (house, mut owner) = House::new().await;
    let looks = here(house.folder.path()).await;
    looks.up(&Up::Busy(true));
    drop(looks);
    owner.up(&Up::Busy(true));
    assert!(!hears(&mut owner, 3.0).await.is_empty(), "another one still hears it");
    owner.up(&Up::Busy(false));
    hears(&mut owner, 0.3).await;
    assert_eq!(hears(&mut owner, 3.0).await, []);
}

/// The names of what a person runs beside Nova stay on that computer's screen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn another_computer_hears_nothing_of_other_programs_but_their_sum_and_a_guest_nothing_at_all() {
    let (house, mut owner) = House::new().await;
    let (near, far) = tokio::io::duplex(1 << 20);
    let door = nova_link::Accepted {
        stream: Box::new(far),
        thread: None,
        who: Some("laptop-key".into()),
        active: Box::new(|| true),
    };
    assert!(house.door.send(door).await.is_ok());
    let mut laptop = Seat::at_as(Box::new(near), "Laptop");
    let (_, mut guest) = house.guest(&mut owner, May::Write, See::All, "Sam").await;
    async fn asks(seat: &mut Seat) -> Result<Vec<Takes>, No> {
        seat.up(&Up::Get { id: 77, get: Get::Takes { disk: false } });
        loop {
            match seat.hear().await.unwrap() {
                Down::Got { id: 77, got: Ok(Got::Takes(all)) } => return Ok(all),
                Down::Got { id: 77, got } => return Err(got.expect_err("another answer")),
                _ => {}
            }
        }
    }
    let others = |all: &[Takes]| {
        all.iter()
            .filter_map(|it| if let By::Other(name) = &it.by { Some(name.clone()) } else { None })
            .collect::<Vec<_>>()
    };
    let (here, there) = (asks(&mut owner).await.unwrap(), asks(&mut laptop).await.unwrap());
    assert!(here.iter().any(|it| it.by == By::Nova) && others(&here).iter().any(|it| !it.is_empty()), "{here:?}");
    assert!(there.iter().any(|it| it.by == By::Nova), "{there:?}");
    assert_eq!(others(&there), [""]);
    assert_eq!(asks(&mut guest).await.unwrap_err().code, NoCode::Forbidden);
}

/// One press frees it, and nothing that somebody made goes with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_cleared_is_only_what_is_made_again() {
    let (house, mut owner) = House::new().await;
    let at = |name: &str| house.folder.path().join(name);
    for name in ["small/a", "previews/b/c.glb", "previews/both/d.png", "copies/e/f"] {
        std::fs::create_dir_all(at(name).parent().unwrap()).unwrap();
        std::fs::write(at(name), vec![0; 2_000_000]).unwrap();
    }
    async fn asks(seat: &mut Seat) -> Vec<Takes> {
        seat.up(&Up::Get { id: 78, get: Get::Takes { disk: true } });
        loop {
            if let Down::Got { id: 78, got: Ok(Got::Takes(all)) } = seat.hear().await.unwrap() {
                return all;
            }
        }
    }
    let previews = |all: &[Takes]| all.iter().find(|it| it.by == By::Previews).map(|it| (it.size * 1000.0).round());
    assert_eq!(previews(&asks(&mut owner).await), Some(2.0));
    let (_, mut guest) = house.guest(&mut owner, May::Write, See::All, "Sam").await;
    assert!(matches!(guest.act(Act::Clear).await, Outcome::No(_)) && at("previews/b/c.glb").exists());
    owner.does(Act::Clear).await;
    assert_eq!(previews(&asks(&mut owner).await), None, "it is counted anew");
    assert_eq!(
        ["small/a", "previews/b/c.glb", "previews/both/d.png", "copies/e/f"].map(|it| at(it).exists()),
        [true, false, true, true]
    );
}
