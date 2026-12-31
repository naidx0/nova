//! What a helper read on another computer: the answer here names it by the same numbers, and says where it was read.

use super::*;
use nova_model::sources::{Page, Print, Read, Seen, Unread};
use std::collections::{HashMap, HashSet};

const FERRY: &str = "The ferry over the harbour leaves every 20 minutes from the old pier. On Sundays it does not run after \
    eight in the evening. A ticket for one person costs 4 euros and is sold on board.";

/// The made-up site, as the window on that computer sees it.
fn seen(address: &str) -> Seen {
    let no = address.contains("club").then_some(Unread::SignIn);
    let dated = if address.contains("harbour") { "2026-05-14" } else { "" }.into();
    let print = Print::of(FERRY);
    Seen { address: address.into(), title: "The ferry".into(), status: Some(200), no, dated, print, ..Seen::default() }
}

/// That window shows each page that is asked for, until the helper is done.
async fn shows(seat: &mut Seat, helper: ThingId) {
    let mut there = HashSet::new();
    let shows = async {
        loop {
            let Ok(down) = timeout(LONG_ENOUGH / 4, seat.hear()).await else {
                let last: Vec<_> =
                    seat.heard.iter().rev().take(6).map(|it| serde_json::to_string(it).unwrap()).collect();
                panic!("nothing came: {last:#?}")
            };
            let down = down.unwrap();
            let all: HashMap<_, _> = rows(seat)
                .into_values()
                .filter_map(|it| if let Kind::Page { url, .. } = it.kind { Some((it.id, url)) } else { None })
                .collect();
            if all.len() > there.len() {
                there = all.keys().copied().collect::<HashSet<_>>();
                seat.up(&Up::Pages(there.iter().copied().collect()));
            }
            if let Down::Page(ask) = down {
                let read = vec![seen(&all[&ask.page])];
                let answer = PageAnswer { ok: true, text: FERRY.into(), read, ..PageAnswer::default() };
                seat.up(&Up::Paged { id: ask.id, answer });
            }
            if rows(seat).get(&helper).is_some_and(|it| !it.busy() && it.line.contains("4 euros")) {
                break;
            }
        }
    };
    timeout(LONG_ENOUGH, shows).await.expect("the helper is done");
}

fn last(seat: &Seat, of: ThingId) -> Option<Read> {
    let ends = seat.items().into_iter().filter(|it| it.thing == of).filter_map(|it| match it.body {
        Body::Ended(it) => Some(it.read.map(|it| *it)),
        _ => None,
    });
    ends.last().flatten()
}

#[tokio::test]
async fn what_a_helper_read_on_another_computer_has_its_numbers_here_too() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let read =
        |what: &str| tool("read", json!({"what": format!("https://{what}.example/ferry?token=only-for-this-boat")}));
    // In an order a mark would name a page of whoever gives it, so its script has it in two pieces.
    let words = [&*read("harbour"), &read("copies"), &read("club"), "say It costs 4 euros [s", "more 1]."].join("\n");
    asks(&mut near, it.boss, &starts("Ferry", &words)).await;
    let there = helper(&mut far, it.boss, "Ferry").await.id;
    shows(&mut far, there).await;
    until_row(&mut near, there, "its row here", |it| !it.busy()).await;

    // In its talk, which stands here as well.
    let mut look = it.seat(0).await;
    look.open(there);
    until(&mut look, "what was read", |s| last(s, there).is_some()).await;
    assert!(look.talk().iter().any(|it| it.1 == "It costs 4 euros [s1]."), "{:?}", look.talk());
    let read = last(&look, there).unwrap();
    let of = |it: &Page| (it.n, it.address.clone(), it.same, it.no, it.on.clone());
    let desk = Some("Desk".to_owned());
    let is = [
        (1, "https://harbour.example/ferry".to_owned(), None, None, desk.clone()),
        (2, "https://copies.example/ferry".into(), Some(1), None, desk.clone()),
        (3, "https://club.example/ferry".into(), None, Some(Unread::SignIn), desk),
    ];
    assert_eq!(read.pages.iter().map(of).collect::<Vec<_>>(), is);
    assert!(read.names_one() && read.pages.iter().all(|it| it.print.is_empty()));

    // Whoever started it says what came, with all of them behind its answer.
    until(&mut near, "what came of it", |s| last(s, it.boss).is_some_and(|it| it.names_one())).await;
    assert_eq!(last(&near, it.boss).unwrap().pages.iter().map(of).collect::<Vec<_>>(), is);
    // They are in its own list by the same numbers, and an answer to the next question only has the one that it names.
    let all = tool("read", json!({"what": "sources"}));
    asks(&mut near, it.boss, &format!("{all}\nsay They say 4 euros [s1].")).await;
    until(&mut near, "its answer", |s| last(s, it.boss).is_some_and(|it| it.pages.len() == 1)).await;
    let read = last(&near, it.boss).unwrap();
    assert_eq!((read.pages.iter().map(of).collect::<Vec<_>>(), &*read.before), (is[..1].to_vec(), &[1][..]));
    let list = answers(&near);
    for it in ["s1 2026-05-14: https://harbour", "s2 same text as s1", "s3 no source, Needs a sign-in", "read on Desk"]
    {
        assert!(list.contains(it), "{it} in {list}");
    }
    assert!(!list.contains("only-for-this-boat"), "{list}");
}
