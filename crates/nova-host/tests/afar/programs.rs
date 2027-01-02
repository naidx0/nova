//! Helpers on another computer whose sessions a program at the door began.

use super::*;
use crate::door::{Other, lets, opens, start};
use nova_model::door::{Call as Says, DoDoor};

/// #652 and #665. The person takes the yes of a program back. All that it has at work stops, also what a helper on another
/// computer started there.
#[tokio::test]
async fn a_yes_that_is_taken_back_reaches_the_helpers_of_a_helper_elsewhere() {
    let (it, mut near, mut far) = Two::new().await;
    let folder = it.folders[0].path();
    opens(&mut near, folder).await;
    let (id, key) = lets(folder, &mut near, "Editor", Rights::All).await;
    let mut other = Other::enters(folder, &key).await.unwrap();
    let under = tool("start", json!({"name": "Under it", "words": "wait"}));
    let (of, _) = other.starts(start(&it.shop(0), &starts("Has one", &format!("{under}\nwait")))).await;
    let there = helper(&mut far, of, "Has one").await.id;
    let under = helper(&mut far, there, "Under it").await.id;
    until_row(&mut far, under, "it works", |it| it.busy()).await;
    until_row(&mut near, there, "at work here", |it| it.busy() && !it.line.starts_with("On its way")).await;
    near.does(Act::Door(DoDoor::End { id })).await;
    until_row(&mut far, there, "the helper stops", |it| !it.busy()).await;
    until_row(&mut far, under, "what it started stops too", |it| !it.busy()).await;
}

/// The same when the helper itself is through and only what it started still works.
#[tokio::test]
async fn a_yes_that_is_taken_back_reaches_them_when_the_helper_itself_rests() {
    let (it, mut near, mut far) = Two::new().await;
    let folder = it.folders[0].path();
    opens(&mut near, folder).await;
    let (id, key) = lets(folder, &mut near, "Editor", Rights::All).await;
    let mut other = Other::enters(folder, &key).await.unwrap();
    let under = tool("start", json!({"name": "Under it", "words": "wait"}));
    let (of, _) = other.starts(start(&it.shop(0), &starts("Has one", &under))).await;
    let there = helper(&mut far, of, "Has one").await.id;
    let under = helper(&mut far, there, "Under it").await.id;
    until_row(&mut near, there, "it waits for it", |it| it.line == "Waiting for Under it").await;
    near.does(Act::Door(DoDoor::End { id })).await;
    until_row(&mut far, under, "what it started stops too", |it| !it.busy()).await;
}

/// #652 and #665. A program with less than the person gives it no more on the other computer, also when it gets less later.
#[tokio::test]
async fn a_helper_elsewhere_of_a_program_never_may_more_than_the_program() {
    let (it, mut near, mut far) = Two::new().await;
    near.does(Act::Rights(Rights::All)).await;
    far.does(Act::Rights(Rights::All)).await;
    let folder = it.folders[0].path();
    opens(&mut near, folder).await;
    let (id, key) = lets(folder, &mut near, "Editor", Rights::Asks).await;
    let mut other = Other::enters(folder, &key).await.unwrap();
    let (of, n) = other.starts(start(&it.shop(0), &starts("Asks there", "say One"))).await;
    let there = helper(&mut far, of, "Asks there").await.id;
    until_row(&mut near, there, "it is done", |it| !it.busy() && it.line == "One").await;
    assert!(it.told(1).contains("rights Asks"), "it began without asking: {}", it.told(1));
    other.follows(of, n - 1).await;
    near.does(Act::Door(DoDoor::May { id, may: Rights::Reads })).await;
    let more = tool("say", json!({"to": there.0, "words": "say Two"}));
    let more = Says::Say { thing: of, item: ItemId::new(), text: more, files: vec![], now: false };
    assert!(matches!(other.asks(more).await, nova_model::door::Reply::Said { .. }));
    until_told(&it, 1, "Two").await;
    let told = it.told(1);
    let (before, _) = told.split_once("Two").unwrap();
    assert!(before.contains("rights Reads"), "it heard more words with the old rights: {told}");
}

/// #652 and #665. A session of a program gets none of the person's services, sign-ins and sessions. A helper of it on another
/// computer is no way around that.
#[tokio::test]
async fn a_helper_elsewhere_of_a_program_is_one_of_that_program_there_too() {
    let (it, mut near, mut far) = Two::new().await;
    near.does(Act::Rights(Rights::All)).await;
    far.does(Act::Rights(Rights::All)).await;
    let space = WorkspaceId::new();
    far.does(Act::MakeWorkspace { id: space, name: "own".into(), folder: None }).await;
    let mine = ThingId::new();
    let kind = Kind::Thread { pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }) };
    far.does(Act::Make { id: mine, workspace: space, kind, name: Some("Of the person".into()) }).await;
    far.does(say(mine, "say Mine", How::Next)).await;
    let folder = it.folders[0].path();
    opens(&mut near, folder).await;
    let (_, key) = lets(folder, &mut near, "Editor", Rights::All).await;
    let mut other = Other::enters(folder, &key).await.unwrap();
    let looks = tool("find", json!({}));
    let (of, _) = other.starts(start(&it.shop(0), &starts("Looks there", &looks))).await;
    let there = helper(&mut far, of, "Looks there").await.id;
    until_row(&mut near, there, "it is done", |it| !it.busy() && !it.line.starts_with("On its way")).await;
    let who = |which| it.told(which).lines().rfind(|it| it.starts_with("who ")).unwrap_or_default().to_owned();
    assert!(who(0).contains("program"), "{}", who(0));
    assert!(who(1).contains("program"), "it counts as one of the person there: {}", who(1));
    far.open(there);
    until(&mut far, "what it found", |s| !answers(s).is_empty()).await;
    let seen = answers(&far);
    assert!(!seen.contains("Of the person"), "it sees the sessions of the person there: {seen}");
    // How its own helper ran it may check, as every session.
    near.open(of);
    let text = tool("find", json!({"words": "Looks"}));
    let asks = Says::Say { thing: of, item: ItemId::new(), text, files: vec![], now: false };
    assert!(matches!(other.asks(asks).await, nova_model::door::Reply::Said { .. }));
    until(&mut near, "how it ran", |s| answers(s).contains("\nHow ") && answers(s).contains(" on Desk (")).await;
}
