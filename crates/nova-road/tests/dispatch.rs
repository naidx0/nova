//! Browser handoff. The transaction can abort even after IndexedDB accepted the write.
#[path = "../src/dispatch.rs"]
mod dispatch;
use dispatch::dispatch;
use nova_desk::{Out, Show};
use nova_model::Up;
use std::{cell::RefCell, io};
use tokio::sync::{Notify, mpsc};

fn waiting() -> Vec<Out> {
    vec![
        Out::Keep { name: "draft".into(), bytes: Some(vec![1]), now: false },
        Out::Keep { name: "act".into(), bytes: Some(vec![2]), now: true },
        Out::Say { road: "web".into(), up: Up::Watch { since: None } },
        Out::Keep { name: "draft".into(), bytes: None, now: true },
        Out::Show(Show::Note("Finished".into())),
    ]
}

#[tokio::test]
async fn a_slow_commit_holds_the_next_message_and_its_receipt() {
    let (up, mut sent) = mpsc::unbounded_channel();
    let waiting_for_disk = Notify::new();
    let committed = Notify::new();
    let writes = RefCell::new(Vec::new());
    let save = async |part: String, bytes: Option<Vec<u8>>| {
        if part == "act" {
            waiting_for_disk.notify_one();
            committed.notified().await;
        }
        writes.borrow_mut().push((part, bytes));
        Ok(())
    };
    let owner = Some(nova_model::HostId::new());
    let job = dispatch(waiting(), owner, &up, save);
    tokio::pin!(job);
    tokio::select! {
        () = waiting_for_disk.notified() => {},
        _ = &mut job => panic!("sent without waiting for the save"),
    }
    assert!(sent.try_recv().is_err());
    assert_eq!(&*writes.borrow(), &[("draft".into(), Some(vec![1]))]);
    committed.notify_one();
    assert_eq!(job.await.expect("completed").as_deref(), Some("Finished"));
    assert_eq!(sent.try_recv().expect("after commit"), (owner, Up::Watch { since: None }));
    assert!(sent.try_recv().is_err());
    assert_eq!(
        *writes.borrow(),
        vec![("draft".into(), Some(vec![1])), ("act".into(), Some(vec![2])), ("draft".into(), None)]
    );
}

#[tokio::test]
async fn an_aborted_transaction_cannot_send_the_act_or_clear_the_draft() {
    let (up, mut sent) = mpsc::unbounded_channel();
    let save = async |part: String, bytes: Option<Vec<u8>>| {
        assert!(bytes.is_some());
        if part == "act" {
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    };
    assert_eq!(dispatch(waiting(), None, &up, save).await.expect_err("aborted").kind(), io::ErrorKind::StorageFull);
    assert!(sent.try_recv().is_err());
}

#[tokio::test]
async fn another_road_never_uses_the_tabs_sender() {
    let (up, mut sent) = mpsc::unbounded_channel();
    let other = Out::Say { road: "other".into(), up: Up::Watch { since: None } };
    assert!(dispatch(vec![other], None, &up, async |_, _| Ok(())).await.is_err());
    assert!(sent.try_recv().is_err());
}

#[test]
fn only_one_check_in_flight_and_only_a_new_answer_counts_after_each_wake() {
    use nova_model::{Down, Get, Got};
    let mut phone = dispatch::Wake::default();
    let answer = |id| Down::Got { id, got: Ok(Got::Older { items: Vec::new(), older: false }) };
    assert!(phone.ask(0).is_none());
    assert!(!phone.heard(&answer(0)));
    let Some(Up::Get { id, get: Get::Older { thing, before: 0, count: 0, light: false } }) = phone.ask(1) else {
        panic!("missing check on wake")
    };
    assert_eq!(id, 0);
    assert!(thing.0.is_nil());
    for wake in 2..=20_000 {
        assert!(phone.ask(wake).is_none());
    }
    assert!(!phone.heard(&answer(1)), "the desk's answer must reach the desk");
    assert_eq!(phone.heard, 0);
    assert!(phone.heard(&answer(id)));
    assert_eq!(phone.heard, 1, "an earlier check cannot clear a later wake");
    assert!(matches!(phone.ask(20_000), Some(Up::Get { id: 0, .. })));
    assert!(phone.heard(&answer(id)));
    assert_eq!(phone.heard, 20_000);
    assert!(phone.ask(20_000).is_none());
}
