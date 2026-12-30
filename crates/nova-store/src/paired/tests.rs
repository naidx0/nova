//! Cut before each acknowledgment. Each side reopens a file of its own.
#![allow(clippy::unwrap_used)]

use super::*;
use nova_model::{
    Body, ItemId, Kind, Rights, RunId, Said, Sent, Thing, ThingId, Who, WorkspaceId,
    paired::{By, Job, Status},
    tools::When,
};

/// The directory belongs to the opener, so repeated calls really close and reopen the same file.
fn disk() -> Result<impl Fn() -> Result<Store>> {
    let dir = tempfile::tempdir()?;
    Ok(move || Store::open(&dir.path().join("work.db")))
}

fn create(w: &mut Write, thread: ThingId) -> Result<()> {
    let it = Thing::new(thread, WorkspaceId::new(), Kind::Thread { pick: None }, "Check".into(), w.now);
    w.put_thing(it)
}

fn tell(w: &mut Write, id: ItemId, from: ThingId, to: ThingId, words: &str) -> Result<()> {
    let said = Said {
        by: Who::Agent(from),
        text: words.into(),
        files: vec![],
        pick: None,
        sent: Sent::Waiting,
        answers: vec![],
        left_out: false,
    };
    w.add(to, id, None, Body::Said(said))?;
    Ok(())
}

fn took(w: &mut Write, id: Uuid, run: RunId) -> Result<()> {
    let mut item = w.item(ItemId(id))?.unwrap();
    item.run = Some(run);
    let Body::Said(said) = &mut item.body else { panic!() };
    said.sent = Sent::Taken;
    w.put_item(item)
}

fn by(thread: ThingId) -> By {
    By { id: Uuid::now_v7(), thread, rights: Rights::Asks, depth: 0, hops: 0 }
}

fn start(by: By) -> Across {
    Across::Start { by, job: Box::new(Job { words: "Check".into(), agent: "pretend".into(), ..Job::default() }) }
}

fn instead(from: ThingId, to: ThingId, words: &str, wait: bool) -> Across {
    Across::Say { by: by(from), to, words: words.into(), when: When::Instead, wake: false, wait }
}

fn apply(w: &mut Write, request: &Across) -> Result<(Reply, ())> {
    match request {
        Across::Start { by, job } => {
            let thread = ThingId(by.id);
            create(w, thread)?;
            tell(w, ItemId(by.id), by.thread, thread, &job.words)?;
            Ok((Reply::Started { thread, name: "Check".into(), branch: None, commit: None, waiting: false }, ()))
        }
        Across::Say { by, to, words, .. } => {
            tell(w, ItemId(by.id), by.thread, *to, words)?;
            Ok((Reply::Told { thread: *to }, ()))
        }
        Across::Stop { .. } => Ok((Reply::Stopped, ())),
        _ => panic!("there is no work to do"),
    }
}

#[test]
fn both_sides_restart_between_saving_the_work_and_receiving_its_answer() -> Result<()> {
    let (here, there) = (disk()?, disk()?);
    let parent = ThingId::new();
    here()?.write(Keep::Disk, |w| create(w, parent))?;
    let first = by(parent);
    let thread = ThingId(first.id);
    let another =
        Across::Say { by: by(parent), to: thread, words: "More".into(), when: When::Now, wake: false, wait: true };
    for (n, request) in [start(first), another].into_iter().enumerate() {
        // Cut before sending. What was on the disk is the only source after restart.
        here()?.write(Keep::Disk, |w| {
            assert_eq!(w.queue_for("there", &request)?, None);
            Ok(())
        })?;
        let (pending, _) = here()?.write(Keep::Soon, |w| w.outgoing())?;
        assert_eq!(pending.len(), 1);
        let sent = &pending[0];
        assert_eq!(sent.peer, "there");
        let (sent, _) = here()?.write(Keep::Disk, |w| {
            let (call, check) = sent.on_open(w)?.unwrap();
            assert!(check);
            w.sending_to("there", &call)?;
            Ok(call)
        })?;
        assert_eq!(sent.id(), request.id());
        let ((lost, ()), _) = there()?.receive("here", &sent, |w| apply(w, &sent))?;
        // Cut after the far end wrote. Replay must return the same answer without touching the session.
        let ((again, check), _) = here()?.write(Keep::Soon, |w| Ok(w.outgoing()?[0].on_open(w)?.unwrap()))?;
        assert!(!check);
        let ((answer, ()), news) = there()?.receive("here", &again, |_| panic!("already done"))?;
        assert_eq!(answer, lost);
        assert!(answer.result.is_ok());
        assert!(news.items.is_empty() && news.rows.is_empty());
        assert_eq!(there()?.write(Keep::Soon, |w| w.last(thread))?.0, n as u64 + 1);
        here()?.write(Keep::Disk, |w| {
            assert!(w.delivered("there", &answer, |_, _| Ok(()))?.is_some());
            Ok(())
        })?;
        here()?.write(Keep::Disk, |w| {
            assert_eq!(w.queue_for("there", &request)?, Some(answer.clone()));
            assert!(w.outgoing()?.is_empty());
            assert_eq!(w.delivered("there", &answer, |_, _| -> Result<()> { panic!("not twice") })?, None);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_refusal_rolls_back_the_operation_and_keeps_the_reason() -> Result<()> {
    let open = disk()?;
    let it = by(ThingId::new());
    let thread = ThingId(it.id);
    let call = start(it);
    let ((answer, ()), _) = open()?.receive("home", &call, |w| {
        apply(w, &call)?;
        Err(Error::No(no(NoCode::Forbidden, "No.")))
    })?;
    assert_eq!(answer.result, Err(no(NoCode::Forbidden, "No.")));
    assert!(open()?.write(Keep::Soon, |w| w.thing(thread))?.0.is_none());
    let ((same, ()), _) = open()?.receive("home", &call, |_| panic!("a refusal is an answer"))?;
    assert_eq!(answer, same);
    Ok(())
}

#[test]
fn stops_go_first_and_are_bound_to_the_call_and_the_admitted_computer() -> Result<()> {
    let open = disk()?;
    let first = by(ThingId::new());
    let id = first.id;
    let call = start(first);
    let stop = Across::Stop { id: Uuid::now_v7(), start: id };
    open()?.write(Keep::Disk, |w| {
        create(w, first.thread)?;
        w.queue_for("there", &call)?;
        w.queue_for("there", &stop)?;
        Ok(())
    })?;
    let (pending, _) = open()?.write(Keep::Soon, |w| w.outgoing())?;
    assert_eq!(pending.len(), 2);
    assert_eq!(Some(pending[0].id), stop.id());
    let ((saved, ()), _) = open()?.receive("home", &stop, |w| apply(w, &stop))?;
    let ((again, ()), _) = open()?.receive("home", &stop, |_| panic!("the stop ran twice"))?;
    assert_eq!(saved, again);
    let ((blocked, ()), _) = open()?.receive("home", &call, |_| panic!("stopped"))?;
    assert_eq!(blocked.result.unwrap_err().code, NoCode::Forbidden);
    let ((other, ()), _) = open()?.receive("another", &call, |w| apply(w, &call))?;
    assert!(other.result.is_ok());
    let mut changed = call;
    let Across::Start { job, .. } = &mut changed else { unreachable!() };
    job.words = "Different work".into();
    let ((clash, ()), _) = open()?.receive("another", &changed, |_| panic!("reused"))?;
    assert_eq!(clash.result.unwrap_err().code, NoCode::Clash);
    assert!(open()?.write(Keep::Disk, |w| w.queue_for("there", &changed)).is_err());
    Ok(())
}

#[test]
fn a_turn_end_stays_until_the_wake_is_on_disk_and_each_turn_wakes_only_once() -> Result<()> {
    let (here, there) = (disk()?, disk()?);
    let parent = ThingId::new();
    let job = start(by(parent));
    let start = job.id().unwrap();
    let helper = ThingId(start);
    here()?.write(Keep::Disk, |w| {
        create(w, parent)?;
        w.queue_for("there", &job)?;
        Ok(())
    })?;
    let ((accepted, ()), _) = there()?.receive("home", &job, |w| apply(w, &job))?;
    here()?.write(Keep::Disk, |w| w.delivered("there", &accepted, |_, _| Ok(())))?;
    let end =
        |words: &str| End { hops: 0, run: RunId::new(), thread: helper, words: words.into(), status: Status::Done };
    let (one, two) = (end("First"), end("Second"));
    there()?.write(Keep::Disk, |w| {
        for result in [&one, &one, &two] {
            took(w, start, result.run)?;
            w.report_to("home", start, result)?;
        }
        Ok(())
    })?;
    let watch = |received| Across::Watch { id: Uuid::now_v7(), start, received };
    let mut received = None;
    for (n, next) in [&one, &two].into_iter().enumerate() {
        let fetch = watch(received);
        here()?.write(Keep::Disk, |w| w.queue_for("there", &fetch))?;
        let poll = |request: &Across| -> Result<Answer> {
            let ((answer, ()), _) = there()?.receive("home", request, |_| panic!("only checking for news"))?;
            Ok(answer)
        };
        let answer = poll(&fetch)?;
        assert_eq!(answer.result, Ok(Reply::End(next.clone())));
        assert_eq!(poll(&fetch)?, answer);
        // A failed write cannot earn an acknowledgment. The result is still there and nothing woke.
        let failed = here()?.write(Keep::Disk, |w| {
            w.delivered("there", &answer, |w, _| -> Result<()> {
                tell(w, ItemId::new(), helper, parent, &next.words)?;
                Err(Error::No(no(NoCode::Failed, "Disk write failed.")))
            })
        });
        assert!(failed.is_err());
        assert_eq!(here()?.write(Keep::Soon, |w| w.last(parent))?.0, n as u64);
        assert_eq!(poll(&fetch)?, answer);
        here()?.write(Keep::Disk, |w| {
            assert!(
                w.delivered("there", &answer, |w, _| tell(w, ItemId::new(), helper, parent, &next.words))?.is_some()
            );
            Ok(())
        })?;
        // A new subscription after a cut may bring the same turn again before the acknowledgment arrives.
        let duplicate = watch(None);
        here()?.write(Keep::Disk, |w| w.queue_for("there", &duplicate))?;
        let same = poll(&duplicate)?;
        assert_eq!(same.result, answer.result);
        here()?.write(Keep::Disk, |w| {
            assert_eq!(w.delivered("there", &same, |_, _| -> Result<()> { panic!("woke twice") })?, None);
            Ok(())
        })?;
        assert_eq!(here()?.write(Keep::Soon, |w| w.last(parent))?.0, n as u64 + 1);
        received = Some(next.run);
    }
    let last = watch(received);
    let ((quiet, ()), _) = there()?.receive("home", &last, |_| panic!())?;
    assert_eq!(quiet.result, Ok(Reply::Waiting));
    Ok(())
}

#[test]
fn an_end_belongs_to_the_peer_and_the_session_that_were_asked() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut here = Store::open(&dir.path().join("here.db"))?;
    let mut there = Store::open(&dir.path().join("there.db"))?;
    let job = start(by(ThingId::new()));
    let start = job.id().unwrap();
    let watch = Across::Watch { id: Uuid::now_v7(), start, received: None };
    let end = End { hops: 0, run: RunId::new(), thread: ThingId(start), words: "Done".into(), status: Status::Done };
    assert!(there.write(Keep::Disk, |w| w.report_to("home", start, &end)).is_err());
    here.write(Keep::Disk, |w| {
        create(w, source(&job).unwrap())?;
        w.queue_for("there", &job)
    })?;
    assert!(here.write(Keep::Disk, |w| w.queue_for("there", &watch)).is_err());
    let ((accepted, ()), _) = there.receive("home", &job, |w| apply(w, &job))?;
    there.write(Keep::Disk, |w| took(w, start, end.run))?;
    let other = End { thread: ThingId::new(), ..end.clone() };
    assert!(there.write(Keep::Disk, |w| w.report_to("other", start, &end)).is_err());
    assert!(there.write(Keep::Disk, |w| w.report_to("home", start, &other)).is_err());
    here.write(Keep::Disk, |w| {
        assert!(w.delivered("other", &accepted, |_, _| -> Result<()> { panic!("wrong computer") })?.is_none());
        assert_eq!(w.outgoing()?.len(), 1);
        w.delivered("there", &accepted, |_, _| Ok(()))?;
        w.queue_for("there", &watch)?;
        Ok(())
    })?;
    let forged = Answer { id: watch.id().unwrap(), result: Ok(Reply::End(other)) };
    assert!(
        here.write(Keep::Disk, |w| w.delivered("there", &forged, |_, _| -> Result<()> { panic!("wrong session") }))
            .is_err()
    );
    let ((foreign, ()), _) = there.receive("other", &watch, |_| panic!())?;
    assert_eq!(foreign.result.unwrap_err().code, NoCode::Forbidden);
    let ((quiet, ()), _) = there.receive("home", &watch, |_| panic!())?;
    assert_eq!(quiet.result, Ok(Reply::Waiting));
    there.write(Keep::Disk, |w| w.report_to("home", start, &end))?;
    let ((answer, ()), _) = there.receive("home", &watch, |_| panic!())?;
    assert_eq!(answer.result, Ok(Reply::End(end)));
    Ok(())
}

#[test]
fn a_reused_id_does_not_consume_the_original_request() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut ledger = Store::open(&dir.path().join("here.db"))?;
    let first = by(ThingId::new());
    let job = start(first);
    let stop = Across::Stop { id: first.id, start: Uuid::now_v7() };
    ledger.write(Keep::Disk, |w| {
        create(w, first.thread)?;
        w.queue_for("there", &job)
    })?;
    assert!(ledger.write(Keep::Disk, |w| w.queue_for("there", &stop)).is_err());
    let wrong = Answer { id: first.id, result: Ok(Reply::Stopped) };
    assert!(
        ledger
            .write(Keep::Disk, |w| w.delivered("there", &wrong, |_, _| -> Result<()> { panic!("wrong operation") }))
            .is_err()
    );
    assert_eq!(ledger.write(Keep::Soon, |w| w.outgoing())?.0.len(), 1);
    Ok(())
}

#[test]
fn a_later_turn_in_the_same_session_is_not_a_reply_to_the_sender() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut book = Store::open(&dir.path().join("paired.db"))?;
    let job = start(by(ThingId::new()));
    let id = job.id().unwrap();
    let ours = End { hops: 0, run: RunId::new(), thread: ThingId(id), words: "Requested".into(), status: Status::Done };
    let other = End { run: RunId::new(), words: "Private".into(), ..ours.clone() };
    let ((_, ()), _) = book.receive("home", &job, |w| apply(w, &job))?;
    book.write(Keep::Disk, |w| {
        took(w, id, ours.run)?;
        let message = ItemId::new();
        tell(w, message, ThingId::new(), ours.thread, "Another request")?;
        took(w, message.0, other.run)
    })?;
    assert!(book.write(Keep::Disk, |w| w.report_to("home", id, &other)).is_err());
    book.write(Keep::Disk, |w| w.report_to("home", id, &ours))?;
    let watch = Across::Watch { id: Uuid::now_v7(), start: id, received: None };
    let ((answer, ()), _) = book.receive("home", &watch, |_| panic!())?;
    assert_eq!(answer.result, Ok(Reply::End(ours)));
    Ok(())
}

#[test]
fn an_acknowledged_turn_cannot_block_the_next_result() -> Result<()> {
    let open = disk()?;
    let call = start(by(ThingId::new()));
    let id = call.id().unwrap();
    let run = RunId::new();
    let end = End { hops: 0, run, thread: ThingId(id), words: "First".into(), status: Status::Done };
    let watch = |received| Across::Watch { id: Uuid::now_v7(), start: id, received };
    let mut book = open()?;
    book.receive("home", &call, |w| apply(w, &call))?;
    book.write(Keep::Disk, |w| {
        took(w, id, run)?;
        w.report_to("home", id, &end)
    })?;
    let ((first, ()), _) = book.receive("home", &watch(None), |_| panic!())?;
    assert_eq!(first.result, Ok(Reply::End(end.clone())));
    let ack = watch(Some(run));
    let ((quiet, ()), _) = book.receive("home", &ack, |_| panic!())?;
    assert_eq!(quiet.result, Ok(Reply::Waiting));
    drop(book);
    let mut book = open()?;
    // A worker recovering the same committed turn must not put it back in front.
    book.write(Keep::Disk, |w| w.report_to("home", id, &end))?;
    let ((still, ()), _) = book.receive("home", &watch(None), |_| panic!())?;
    assert_eq!(still.result, Ok(Reply::Waiting));
    let next = End { run: RunId::new(), words: "Second".into(), ..end };
    book.write(Keep::Disk, |w| {
        took(w, id, next.run)?;
        w.report_to("home", id, &next)
    })?;
    let ((repeat, ()), _) = book.receive("home", &ack, |_| panic!())?;
    assert_eq!(repeat, quiet);
    let ((second, ()), _) = book.receive("home", &watch(None), |_| panic!())?;
    assert_eq!(second.result, Ok(Reply::End(next)));
    Ok(())
}

#[test]
fn each_caller_hears_a_shared_turn_once_and_every_request_is_acknowledged() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut here = Store::open(&dir.path().join("here.db"))?;
    let mut there = Store::open(&dir.path().join("there.db"))?;
    let (one, two) = (ThingId::new(), ThingId::new());
    here.write(Keep::Disk, |w| {
        create(w, one)?;
        create(w, two)
    })?;
    let job = start(by(one));
    let thread = ThingId(job.id().unwrap());
    let end = End { hops: 0, run: RunId::new(), thread, words: "The answer".into(), status: Status::Done };
    let say = |caller| Across::Say {
        by: by(caller),
        to: thread,
        words: "More".into(),
        when: When::Now,
        wake: false,
        wait: true,
    };
    let mut heard = vec![];
    let mut owed = vec![];
    for call in [job, say(two), say(one)] {
        let start = call.id().unwrap();
        owed.push(start);
        let watch = Across::Watch { id: Uuid::now_v7(), start, received: None };
        here.write(Keep::Disk, |w| w.queue_for("there", &call))?;
        let ((answer, ()), _) = there.receive("home", &call, |w| apply(w, &call))?;
        here.write(Keep::Disk, |w| {
            w.delivered("there", &answer, |_, _| Ok(()))?;
            w.queue_for("there", &watch)
        })?;
        there.write(Keep::Disk, |w| {
            took(w, start, end.run)?;
            w.report_to("home", start, &end)
        })?;
        let ((reply, ()), _) = there.receive("home", &watch, |_| panic!())?;
        let (who, _) =
            here.write(Keep::Disk, |w| w.delivered("there", &reply, |w, _| w.paired_caller("there", start)))?;
        heard.extend(who);
    }
    assert_eq!(heard, [one, two]);
    let (pending, _) = here.write(Keep::Soon, |w| w.outgoing())?;
    for step in pending {
        let Across::Watch { start, received, .. } = here.write(Keep::Soon, |w| step.load(w))?.0 else { panic!() };
        assert_eq!(received, Some(end.run));
        let at = owed.iter().position(|id| *id == start).unwrap();
        owed.swap_remove(at);
    }
    assert!(owed.is_empty());
    Ok(())
}

#[test]
fn waiting_on_an_unchanged_turn_does_not_write_again() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut book = Store::open(&dir.path().join("paired.db"))?;
    let call = start(by(ThingId::new()));
    let start = call.id().unwrap();
    book.receive("home", &call, |w| apply(w, &call))?;
    let watch = Across::Watch { id: Uuid::now_v7(), start, received: None };
    let ((first, ()), _) = book.receive("home", &watch, |_| panic!())?;
    assert_eq!(first.result, Ok(Reply::Waiting));
    let writes = book.db.total_changes();
    for _ in 0..10 {
        let ((again, ()), _) = book.receive("home", &watch, |_| panic!())?;
        assert_eq!(again, first);
    }
    assert_eq!(book.db.total_changes(), writes);
    Ok(())
}

#[test]
fn a_rejected_or_withdrawn_steer_does_not_earn_the_turn_it_missed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut book = Store::open(&dir.path().join("paired.db"))?;
    let thread = ThingId::new();
    book.write(Keep::Disk, |w| create(w, thread))?;
    let by = by(ThingId::new());
    let call = Across::Say { by, to: thread, words: "More".into(), when: When::Now, wake: false, wait: true };
    book.receive("home", &call, |w| apply(w, &call))?;
    let end = End { hops: 0, run: RunId::new(), thread, words: "Earlier".into(), status: Status::Done };
    for sent in [Sent::Waiting, Sent::Starting, Sent::NotSent, Sent::Unsure, Sent::TakenBack, Sent::Taken] {
        book.write(Keep::Disk, |w| {
            let mut item = w.item(ItemId(by.id))?.unwrap();
            item.run = Some(end.run);
            let Body::Said(said) = &mut item.body else { panic!() };
            said.sent = sent;
            said.left_out = sent == Sent::Taken;
            w.put_item(item)
        })?;
        assert!(book.write(Keep::Disk, |w| w.report_to("home", by.id, &end)).is_err(), "{sent:?}");
    }
    let watch = Across::Watch { id: Uuid::now_v7(), start: by.id, received: None };
    let ((quiet, ()), _) = book.receive("home", &watch, |_| panic!())?;
    assert_eq!(quiet.result, Ok(Reply::Waiting));
    Ok(())
}

#[test]
fn a_second_turn_after_the_first_ack_uses_only_the_senders_saved_requests() -> Result<()> {
    let (here, there) = (disk()?, disk()?);
    let caller = ThingId::new();
    let job = start(by(caller));
    let id = job.id().unwrap();
    let helper = ThingId(id);
    let ((accepted, ()), _) = there()?.receive("home", &job, |w| apply(w, &job))?;
    here()?.write(Keep::Disk, |w| {
        create(w, caller)?;
        w.queue_for("there", &job)?;
        w.delivered("there", &accepted, |w, _| {
            w.queue_for("there", &Across::Watch { id: Uuid::now_v7(), start: id, received: None })
        })
    })?;
    let send = || -> Result<Answer> {
        let (mut all, _) = here()?.write(Keep::Soon, |w| w.outgoing())?;
        assert_eq!(all.len(), 1);
        let request = here()?.write(Keep::Soon, |w| all.pop().unwrap().load(w))?.0;
        let ((answer, ()), _) = there()?.receive("home", &request, |_| panic!())?;
        here()?.write(Keep::Disk, |w| {
            w.delivered("there", &answer, |w, _| {
                let Ok(Reply::End(end)) = &answer.result else { panic!("nothing to deliver") };
                tell(w, ItemId::new(), helper, caller, &end.words)
            })
        })?;
        Ok(answer)
    };
    for words in ["First", "Later"] {
        let end = End { hops: 0, run: RunId::new(), thread: helper, words: words.into(), status: Status::Done };
        there()?.write(Keep::Disk, |w| {
            took(w, id, end.run)?;
            w.report_to("home", id, &end)
        })?;
        assert_eq!(send()?.result, Ok(Reply::End(end)));
        assert_eq!(send()?.result, Ok(Reply::Waiting));
        assert_eq!(send()?.result, Ok(Reply::Waiting));
    }
    let last = End { hops: 0, run: RunId::new(), thread: helper, words: "Final".into(), status: Status::Done };
    there()?.write(Keep::Disk, |w| {
        took(w, id, last.run)?;
        w.finish_to("home", id, &last)
    })?;
    assert_eq!(send()?.result, Ok(Reply::End(last.clone())));
    assert_eq!(send()?.result, Ok(Reply::Closed));
    assert!(here()?.write(Keep::Soon, |w| w.outgoing())?.0.is_empty());
    let (n, _) = here()?.write(Keep::Soon, |w| w.last(caller))?;
    assert_eq!(n, 3);
    let other = End { run: RunId::new(), ..last };
    assert!(
        there()?
            .write(Keep::Disk, |w| {
                took(w, id, other.run)?;
                w.report_to("home", id, &other)
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn what_cannot_fit_on_the_line_never_blocks_the_next_request() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut book = Store::open(&dir.path().join("paired.db"))?;
    // Count the escaped wire bytes. Each control character expands to six.
    let large = || "\u{1}".repeat(3 << 20);
    let bad = Across::Find { by: by(ThingId::new()), words: large() };
    assert!(book.write(Keep::Disk, |w| w.queue_for("there", &bad)).is_err());
    let small = Across::Find { by: by(ThingId::new()), words: "Check".into() };
    book.write(Keep::Disk, |w| {
        create(w, source(&small).unwrap())?;
        w.queue_for("there", &small)
    })?;
    let (pending, _) = book.write(Keep::Soon, |w| w.outgoing())?;
    assert_eq!(pending.len(), 1);
    assert_eq!(Some(pending[0].id), small.id());
    let ((answer, ()), _) = book.receive("home", &small, |_| Ok((Reply::Words(large()), ())))?;
    assert_eq!(answer.result.as_ref().unwrap_err().code, NoCode::Invalid);
    let ((again, ()), _) = book.receive("home", &small, |_| panic!("kept the refusal"))?;
    assert_eq!(answer, again);
    Ok(())
}

#[test]
fn checking_disconnected_peers_does_not_read_the_whole_backlog() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut book = Store::open(&dir.path().join("pending.db"))?;
    book.write(Keep::Disk, |w| {
        for _ in 0..64 {
            let call = Across::Find { by: by(ThingId::new()), words: "x".repeat(16384) };
            create(w, source(&call).unwrap())?;
            w.queue_for("offline", &call)?;
        }
        Ok(())
    })?;
    let (pending, _) = book.write(Keep::Soon, |w| w.outgoing())?;
    assert_eq!(pending.len(), 64);
    assert!(serde_json::to_vec(&pending).unwrap().len() < 128 * pending.len());
    Ok(())
}

#[test]
fn a_stop_for_finished_work_does_not_interrupt_a_later_turn() -> Result<()> {
    let open = disk()?;
    for finished in [true, false] {
        let call = start(by(ThingId::new()));
        let id = call.id().unwrap();
        let thread = ThingId(id);
        open()?.receive("home", &call, |w| apply(w, &call))?;
        if finished {
            let end = End { hops: 0, run: RunId::new(), thread, words: "Done".into(), status: Status::Done };
            open()?.write(Keep::Disk, |w| {
                took(w, id, end.run)?;
                w.finish_to("home", id, &end)?;
                tell(w, ItemId::new(), ThingId::new(), thread, "A later task")
            })?;
        }
        for first in [true, false] {
            let stop = Across::Stop { id: Uuid::now_v7(), start: id };
            let ((answer, applied), _) = open()?.receive("home", &stop, |_| Ok((Reply::Stopped, true)))?;
            assert_eq!(answer.result, Ok(Reply::Stopped));
            assert_eq!(applied, first && !finished);
            let ((again, ()), _) = open()?.receive("home", &stop, |_| panic!("already stopped"))?;
            assert_eq!(again, answer);
        }
    }
    Ok(())
}

#[test]
fn a_stop_before_pickup_closes_the_watch_without_inventing_a_turn() -> Result<()> {
    let open = disk()?;
    for running in [false, true] {
        let call = start(by(ThingId::new()));
        let id = call.id().unwrap();
        let end =
            End { hops: 0, run: RunId::new(), thread: ThingId(id), words: String::new(), status: Status::Stopped };
        open()?.receive("home", &call, |w| {
            let (mut reply, ()) = apply(w, &call)?;
            let Reply::Started { waiting, .. } = &mut reply else { panic!() };
            *waiting = !running;
            if running {
                took(w, id, end.run)?;
            }
            Ok((reply, ()))
        })?;
        let watch = Across::Watch { id: Uuid::now_v7(), start: id, received: None };
        let news = || -> Result<Reply> {
            let ((answer, ()), _) = open()?.receive("home", &watch, |_| panic!())?;
            Ok(answer.result.unwrap())
        };
        assert_eq!(news()?, Reply::Waiting);
        let stop = Across::Stop { id: Uuid::now_v7(), start: id };
        open()?.receive("home", &stop, |w| apply(w, &stop))?;
        if running {
            assert_eq!(news()?, Reply::Waiting);
            open()?.write(Keep::Disk, |w| w.finish_to("home", id, &end))?;
            assert_eq!(news()?, Reply::End(end));
        } else {
            assert_eq!(news()?, Reply::Closed);
        }
    }
    Ok(())
}

#[test]
fn stopping_the_caller_still_collects_a_late_result_without_waking_it() -> Result<()> {
    let open = disk()?;
    let caller = ThingId::new();
    let thread = ThingId::new();
    open()?.write(Keep::Disk, |w| create(w, caller))?;
    for same_peer in [true, false] {
        let call = start(by(caller));
        let id = call.id().unwrap();
        let reply = Reply::Started { thread, name: "Job".into(), branch: None, commit: None, waiting: false };
        let watch = Across::Watch { id: Uuid::now_v7(), start: id, received: None };
        let stop = Across::Stop { id: Uuid::now_v7(), start: id };
        let peer = if same_peer { "there" } else { "other" };
        open()?.write(Keep::Disk, |w| {
            w.queue_for("there", &call)?;
            w.delivered("there", &Answer { id, result: Ok(reply) }, |_, _| Ok(()))?;
            w.queue_for("there", &watch)?;
            w.queue_for(peer, &stop)?;
            let answer = Answer { id: stop.id().unwrap(), result: Ok(Reply::Stopped) };
            w.delivered(peer, &answer, |_, _| Ok(()))?;
            Ok(())
        })?;
        let end = End { hops: 0, run: RunId::new(), thread, words: "Done".into(), status: Status::Done };
        let answer = Answer { id: watch.id().unwrap(), result: Ok(Reply::End(end.clone())) };
        open()?.write(Keep::Disk, |w| {
            assert_eq!(w.delivered("there", &answer, |_, _| Ok(true))?.is_some(), !same_peer);
            assert!(w.outgoing()?.iter().any(|it| matches!(it.load(w).unwrap(),
                Across::Watch{start, received:Some(run),..} if start == id && run == end.run)));
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_blank_instead_overtakes_ordinary_work_even_during_a_dial() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut book = Store::open(&dir.path().join("priority.db"))?;
    let caller = ThingId::new();
    let thread = ThingId::new();
    let read = Across::Read { by: by(caller), thread, from: None };
    let say = |words: &str| instead(caller, thread, words, true);
    let stop = say(" \t\n");
    book.write(Keep::Disk, |w| {
        create(w, caller)?;
        w.queue_for("there", &read)?;
        let first = w.outgoing()?.remove(0);
        w.queue_for("there", &say("Change direction"))?;
        assert_eq!(first.on_open(w)?.unwrap().0.id(), read.id());
        w.queue_for("there", &stop)?;
        assert_eq!(first.on_open(w)?.unwrap().0.id(), stop.id());
        assert_eq!(Some(w.outgoing()?[0].id), stop.id());
        Ok(())
    })?;
    Ok(())
}

// The caller already has the answer. Losing the last receipt cannot earn another wake or stop the next turn.
fn lost_ack(w: &mut Write, ack: &Across) -> Result<()> {
    let id = ack.id().unwrap();
    for _ in 0..5 {
        w.unanswered("there", id, |_, _, _| panic!("woke twice"))?;
    }
    let no = Answer { id, result: Err(no(NoCode::Invalid, "Not now.")) };
    w.delivered("there", &no, |_, _| -> Result<()> { panic!("woke twice") })?;
    let pending = w.outgoing()?;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, id);
    Ok(())
}

#[test]
fn an_acknowledged_watch_cannot_replay_deleted_words_on_either_disk() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut here = Store::open(&dir.path().join("here.db"))?;
    let mut there = Store::open(&dir.path().join("there.db"))?;
    let caller = ThingId::new();
    let call = start(by(caller));
    let id = call.id().unwrap();
    let end =
        End { hops: 0, run: RunId::new(), thread: ThingId(id), words: "private result".into(), status: Status::Done };
    let watch = Across::Watch { id: Uuid::now_v7(), start: id, received: None };
    let ((started, ()), _) = there.receive("home", &call, |w| apply(w, &call))?;
    there.write(Keep::Disk, |w| {
        took(w, id, end.run)?;
        w.finish_to("home", id, &end)
    })?;
    let ((result, ()), _) = there.receive("home", &watch, |_| panic!())?;
    assert_eq!(result.result, Ok(Reply::End(end.clone())));
    let (ack, _) = here.write(Keep::Disk, |w| {
        create(w, caller)?;
        w.queue_for("there", &call)?;
        w.delivered("there", &started, |_, _| Ok(()))?;
        w.queue_for("there", &watch)?;
        w.delivered("there", &result, |w, _| tell(w, ItemId::new(), end.thread, caller, &end.words))?;
        w.outgoing()?.remove(0).load(w)
    })?;
    here.write(Keep::Disk, |w| lost_ack(w, &ack))?;
    let ((acknowledged, ()), _) = there.receive("home", &ack, |_| panic!())?;
    assert_eq!(acknowledged.result, Ok(Reply::Closed));
    here.write(Keep::Disk, |w| {
        w.delivered("there", &acknowledged, |_, _| Ok(()))?;
        w.delete_thing(caller)
    })?;
    there.write(Keep::Disk, |w| w.delete_thing(end.thread))?;
    for store in [&mut there, &mut here] {
        while store.clear()? {}
        store.write(Keep::Soon, |w| {
            let count: i64 =
                w.db.query_row("SELECT count(*) FROM kept WHERE instr(json, ?)", [&end.words], |row| row.get(0))?;
            assert_eq!(count, 0);
            Ok(())
        })?;
    }
    let ((old, ()), _) = there.receive("home", &watch, |_| panic!())?;
    assert_eq!(old.result, Ok(Reply::Closed));
    let ((again, ()), _) = there.receive("home", &call, |_| panic!("started twice"))?;
    assert_eq!(again, started);
    Ok(())
}

#[test]
fn only_newly_committed_work_wakes_an_idle_sender() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = Store::open(&dir.path().join("wake.db"))?;
    let stop = Across::Stop { id: Uuid::now_v7(), start: Uuid::now_v7() };
    let put = |w: &mut Write| w.queue_for("there", &stop);
    let failed = store.write(Keep::Disk, |w| {
        put(w)?;
        Err::<(), _>(invalid())
    });
    assert!(failed.is_err());
    let (none, news) = store.write(Keep::Soon, |w| w.outgoing())?;
    assert!(none.is_empty() && !news.paired);
    let (_, news) = store.write(Keep::Disk, put)?;
    assert!(news.paired && news.items.is_empty() && news.rows.is_empty());
    assert!(!store.write(Keep::Disk, put)?.1.paired);
    Ok(())
}

#[test]
fn a_blank_instead_withdraws_only_this_callers_earlier_words_in_that_session() -> Result<()> {
    let open = disk()?;
    let (from, to) = (ThingId::new(), ThingId::new());
    let say = |who, to, words: &str| instead(who, to, words, true);
    let first = say(from, to, "Already on the line");
    let second = say(from, to, "Still here");
    let stop = say(from, to, "");
    let later = say(from, to, "Afterwards");
    let others = [say(ThingId::new(), to, "Another caller"), say(from, ThingId::new(), "Elsewhere")];
    open()?.write(Keep::Disk, |w| {
        create(w, from)?;
        create(w, source(&others[0]).unwrap())?;
        for call in [&first, &second, &others[0], &others[1]] {
            w.queue_for("there", call)?;
        }
        w.sending_to("there", &first)?;
        w.queue_for("elsewhere", &second)?;
        w.queue_for("there", &stop)?;
        w.queue_for("there", &later)?;
        Ok(())
    })?;
    open()?.write(Keep::Soon, |w| {
        let all = w.outgoing()?;
        assert!(all.iter().any(|it| it.peer == "elsewhere" && Some(it.id) == second.id()));
        let here: Vec<_> = all.iter().filter(|it| it.peer == "there").collect();
        assert!(!here.iter().any(|it| Some(it.id) == second.id()), "the unsent words survived");
        assert!(
            here.iter().any(|it| matches!(it.load(w).unwrap(), Across::Stop {start, ..} if Some(start) == first.id()))
        );
        for call in [&others[0], &others[1], &later] {
            assert!(here.iter().any(|it| Some(it.id) == call.id()));
        }
        assert!(w.queue_for("there", &second)?.unwrap().result.is_err());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn a_stop_can_reach_the_receiver_before_or_after_the_words() -> Result<()> {
    let open = disk()?;
    for sent in [false, true] {
        let to = ThingId::new();
        let by = by(ThingId::new());
        let call = Across::Say { by, to, words: "Work".into(), when: When::Next, wake: false, wait: true };
        let stop = Across::Stop { id: Uuid::now_v7(), start: by.id };
        open()?.write(Keep::Disk, |w| create(w, to))?;
        if sent {
            open()?.receive("home", &call, |w| apply(w, &call))?;
        }
        let ((answer, acted), _) = open()?.receive("home", &stop, |_| Ok((Reply::Stopped, true)))?;
        assert_eq!(answer.result, Ok(Reply::Stopped));
        assert_eq!(acted, sent);
        let ((again, acted), _) = open()?.receive("home", &call, |_| Ok((Reply::Told { thread: to }, true)))?;
        assert!(!acted);
        assert_eq!(again.result.is_ok(), sent);
        if sent {
            let watch = Across::Watch { id: Uuid::now_v7(), start: by.id, received: None };
            assert_eq!(
                open()?.receive("home", &watch, |_| -> Result<(Reply, ())> { panic!() })?.0.0.result,
                Ok(Reply::Closed)
            );
        }
    }
    Ok(())
}

#[test]
fn a_stop_refused_during_a_downgrade_is_retried_after_an_update() -> Result<()> {
    let (here, there) = (disk()?, disk()?);
    let call = start(by(ThingId::new()));
    let job = call.id().unwrap();
    let stop = Across::Stop { id: Uuid::now_v7(), start: job };
    there()?.receive("home", &call, |w| apply(w, &call))?;
    here()?.write(Keep::Disk, |w| w.queue_for("there", &stop))?;
    let ((refused, ()), _) = there()?.receive("home", &stop, |_| Err(Error::No(no(NoCode::Invalid, "Not now."))))?;
    assert!(refused.result.is_err());
    here()?.write(Keep::Disk, |w| w.delivered("there", &refused, |_, _| Ok(())))?;
    assert_eq!(here()?.write(Keep::Soon, |w| w.outgoing())?.0.len(), 1);
    there()?.write(Keep::Soon, |w| {
        assert!(w.kept::<bool>(STOP, key("home", job))?.is_some());
        let item = w.item(ItemId(job))?.unwrap();
        assert!(matches!(item.body, Body::Said(s) if s.sent == Sent::TakenBack));
        Ok(())
    })?;
    let ((done, acted), _) = there()?.receive("home", &stop, |_| Ok((Reply::Stopped, true)))?;
    assert!(acted);
    assert_eq!(done.result, Ok(Reply::Stopped));
    here()?.write(Keep::Disk, |w| w.delivered("there", &done, |_, _| Ok(())))?;
    assert!(here()?.write(Keep::Soon, |w| w.outgoing())?.0.is_empty());
    assert!(!there()?.receive("home", &stop, |_| Ok((Reply::Stopped, true)))?.0.1);
    Ok(())
}

#[test]
fn deleted_sessions_leave_no_queued_words_or_read_results() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut here = Store::open(&dir.path().join("here.db"))?;
    let mut there = Store::open(&dir.path().join("there.db"))?;
    let (from, to) = (ThingId::new(), ThingId::new());
    let read = Across::Read { by: by(from), thread: to, from: None };
    let words = "private answer";
    let waiting =
        Across::Say { by: by(from), to, words: "private question".into(), when: When::Next, wake: false, wait: true };
    let ((reply, ()), _) = there.receive("home", &read, |w| {
        create(w, to)?;
        Ok((Reply::Words(words.into()), ()))
    })?;
    here.write(Keep::Disk, |w| {
        create(w, from)?;
        w.queue_for("there", &read)?;
        w.delivered("there", &reply, |_, _| Ok(()))?;
        assert_eq!(w.queue_for("there", &read)?.unwrap().result, Ok(Reply::Words(words.into())));
        w.queue_for("there", &waiting)?;
        w.delete_thing(from)
    })?;
    there.write(Keep::Disk, |w| w.delete_thing(to))?;
    for store in [&mut here, &mut there] {
        while store.clear()? {}
        store.write(Keep::Soon, |w| {
            let count: i64 =
                w.db.query_row("SELECT count(*) FROM kept WHERE instr(json, 'private ')", [], |r| r.get(0))?;
            assert_eq!(count, 0);
            assert!(w.outgoing()?.is_empty());
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_room_or_routine_cannot_send_work_through_a_helper() -> Result<()> {
    use nova_model::{
        Person, PersonId, RoomId, RoutineId,
        rooms::{Guest, May, Room, See},
    };
    let dir = tempfile::tempdir()?;
    let mut book = Store::open(&dir.path().join("scope.db"))?;
    for room in [true, false] {
        let (parent, child) = (ThingId::new(), ThingId::new());
        book.write(Keep::Disk, |w| {
            create(w, parent)?;
            create(w, child)?;
            w.set_chain(child, crate::Chain { by: Some(parent), depth: 1, hops: 0 })?;
            if room {
                let person = || Person { id: PersonId::new(), name: "A".into() };
                let guest = Guest { workspace: false, who: person(), may: May::Read, see: See::All, came: w.now };
                w.put_room(Room {
                    id: RoomId::of(parent),
                    rev: 0,
                    thing: parent,
                    owner: person(),
                    guests: vec![guest],
                    shared: vec![],
                    me: None,
                })?;
            } else {
                w.change_thing(parent, |it| it.routine = Some(RoutineId::new()))?;
            }
            for sender in [parent, child] {
                let call = start(by(sender));
                assert!(matches!(w.queue_for("there",&call),Err(Error::No(reason)) if reason.code==NoCode::Forbidden));
            }
            assert!(w.outgoing()?.is_empty());
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_blank_instead_takes_back_only_the_senders_words_already_in_the_other_queue() -> Result<()> {
    let open = disk()?;
    let (from, other, to) = (ThingId::new(), ThingId::new(), ThingId::new());
    open()?.write(Keep::Disk, |w| create(w, to))?;
    let say = |who, words: &str| instead(who, to, words, false);
    let mine = say(from, "Mine");
    let theirs = say(other, "Theirs");
    let elsewhere = say(from, "Elsewhere");
    for (peer, call) in [("home", &mine), ("home", &theirs), ("away", &elsewhere)] {
        open()?.receive(peer, call, |w| apply(w, call))?;
    }
    open()?.receive("home", &say(from, ""), |_| Ok((Reply::Stopped, ())))?;
    open()?.write(Keep::Soon, |w| {
        for (request, sent) in [(&mine, Sent::TakenBack), (&theirs, Sent::Waiting), (&elsewhere, Sent::Waiting)] {
            assert!(matches!(w.item(ItemId(request.id().unwrap()))?.unwrap().body,Body::Said(it) if it.sent==sent));
        }
        Ok(())
    })?;
    Ok(())
}

#[test]
fn deleting_before_collection_also_clears_the_unread_words() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut book = Store::open(&dir.path().join("unread.db"))?;
    let caller = ThingId::new();
    let call = start(by(caller));
    let id = call.id().unwrap();
    let thread = ThingId(id);
    book.receive("home", &call, |w| apply(w, &call))?;
    let find = Across::Find { by: by(caller), words: "Where".into() };
    let end = End { hops: 1, run: RunId::new(), thread, words: "private end".into(), status: Status::Done };
    book.write(Keep::Disk, |w| {
        create(w, caller)?;
        took(w, id, end.run)?;
        w.finish_to("home", id, &end)?;
        w.queue_for("desktop", &find)?;
        let answer = Answer { id: find.id().unwrap(), result: Ok(Reply::Words("private answer".into())) };
        w.delivered("desktop", &answer, |_, _| Ok(()))?;
        w.delete_thing(caller)?;
        w.delete_thing(thread)?;
        let count: i64 = w.db.query_row("SELECT count(*) FROM kept WHERE instr(json,'private ')", [], |r| r.get(0))?;
        assert_eq!(count, 0);
        Ok(())
    })?;
    let watch = Across::Watch { id: Uuid::now_v7(), start: id, received: None };
    let ((reply, ()), _) = book.receive("home", &watch, |_| panic!())?;
    assert_eq!(reply.result, Ok(Reply::Closed));
    Ok(())
}

#[test]
fn a_change_of_scope_while_dialing_keeps_the_words_here() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut book = Store::open(&dir.path().join("changed.db"))?;
    let caller = ThingId::new();
    let call = start(by(caller));
    book.write(Keep::Disk, |w| {
        assert!(w.queue_for("there", &call).is_err(), "a missing caller was accepted");
        create(w, caller)?;
        w.queue_for("there", &call)?;
        w.change_thing(caller, |it| it.routine = Some(nova_model::RoutineId::new()))?;
        assert!(w.sending_to("there", &call).is_err());
        w.change_thing(caller, |it| it.routine = None)?;
        w.set_chain(caller, crate::Chain { hops: nova_model::paired::HOPS, ..Default::default() })?;
        assert!(w.sending_to("there", &call).is_err());
        w.set_chain(caller, crate::Chain::default())?;
        w.sending_to("there", &call)
    })?;
    Ok(())
}

#[test]
fn a_read_can_be_replayed_only_until_its_owner_collects_it() -> Result<()> {
    let open = disk()?;
    let read = Across::Read { by: by(ThingId::new()), thread: ThingId::new(), from: None };
    let words = "These words must go";
    let ((answer, ()), _) = open()?.receive("home", &read, |_| Ok((Reply::Words(words.into()), ())))?;
    let reply = |peer, call: &Across| -> Result<Answer> {
        Ok(open()?.receive(peer, call, |_| -> Result<(Reply, ())> { panic!() })?.0.0)
    };
    let ack = Across::Collected { id: Uuid::now_v7(), read: answer.id };
    let here = disk()?;
    here()?.write(Keep::Disk, |w| {
        w.queue_for("there", &ack)?;
        lost_ack(w, &ack)?;
        w.removed("there", true, false, |_, _, _| panic!("woke twice"))?;
        assert!(w.outgoing()?.is_empty());
        Ok(())
    })?;
    assert!(reply("other", &ack)?.result.is_err());
    assert_eq!(reply("home", &read)?, answer);
    assert_eq!(reply("home", &ack)?.result, Ok(Reply::Closed));
    assert_eq!(reply("home", &ack)?.result, Ok(Reply::Closed));
    assert_eq!(reply("home", &read)?.result, Ok(Reply::Closed));
    open()?.write(Keep::Soon, |w| {
        let count: i64 = w.db.query_row("SELECT count(*) FROM kept WHERE instr(json,?)", [words], |r| r.get(0))?;
        assert_eq!(count, 0);
        Ok(())
    })?;
    Ok(())
}

#[test]
fn losing_the_stop_cannot_let_the_stopped_work_run_or_hold_up_someone_else() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut book = Store::open(&dir.path().join("lost-stop.db"))?;
    let caller = ThingId::new();
    let call = start(by(caller));
    let other = start(by(caller));
    let stop = Across::Stop { id: Uuid::now_v7(), start: call.id().unwrap() };
    book.write(Keep::Disk, |w| {
        create(w, caller)?;
        for it in [&call, &other, &stop] {
            w.queue_for("there", it)?;
        }
        w.unanswered("there", stop.id().unwrap(), |_, _, _| panic!())?;
        let all = w.outgoing()?;
        let pending = |call: &Across| all.iter().find(|it| Some(it.id) == call.id()).unwrap().on_open(w);
        assert!(pending(&call)?.is_none());
        assert_eq!(pending(&other)?.unwrap().0.id(), other.id());
        assert_eq!(pending(&stop)?.unwrap().0.id(), stop.id());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn a_stop_never_confirms_while_earlier_words_can_still_arrive() -> Result<()> {
    let (home, there) = (disk()?, disk()?);
    let (from, to) = (ThingId::new(), ThingId::new());
    let say = instead(from, to, "On the line", true);
    let blank = instead(from, to, "", false);
    there()?.write(Keep::Disk, |w| create(w, to))?;
    home()?.write(Keep::Disk, |w| {
        create(w, from)?;
        w.queue_for("there", &say)?;
        w.sending_to("there", &say)?;
        w.queue_for("there", &blank)?;
        Ok(())
    })?;
    let (stop, _) = home()?.write(Keep::Soon, |w| {
        let all = w.outgoing()?;
        let pending = all.iter().find(|it| Some(it.id) == blank.id()).unwrap();
        assert!(pending.on_open(w)?.is_none(), "the blank can pass its own stop");
        all[0].load(w)
    })?;
    assert!(matches!(stop, Across::Stop {start, ..} if Some(start) == say.id()));
    let answer = there()?.receive("home", &stop, |_| -> Result<(Reply, ())> { panic!() })?.0.0;
    home()?.write(Keep::Disk, |w| w.delivered("there", &answer, |_, _| Ok(())))?;
    let (id, _) = home()?.write(Keep::Soon, |w| Ok(w.outgoing()?[0].on_open(w)?.unwrap().0.id()))?;
    assert_eq!(id, blank.id());
    let done = there()?.receive("home", &blank, |_| Ok((Reply::Stopped, ())))?.0.0;
    assert_eq!(done.result, Ok(Reply::Stopped));
    let late = there()?.receive("home", &say, |w| apply(w, &say))?.0.0;
    assert!(late.result.is_err());
    there()?.write(Keep::Soon, |w| {
        assert!(w.item(ItemId(say.id().unwrap()))?.is_none());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn a_retry_of_instead_cannot_take_back_the_next_message() -> Result<()> {
    let open = disk()?;
    let (from, to) = (ThingId::new(), ThingId::new());
    let blank = instead(from, to, "", false);
    let next = instead(from, to, "Later", false);
    let other = instead(from, ThingId::new(), "Elsewhere", false);
    let id = blank.id().unwrap();
    open()?.write(Keep::Disk, |w| {
        create(w, from)?;
        w.queue_for("there", &blank)?;
        w.sending_to("there", &blank)?;
        w.unanswered("there", id, |_, _, _| panic!())?;
        w.queue_for("there", &next)?;
        w.queue_for("there", &other)?;
        Ok(())
    })?;
    open()?.write(Keep::Disk, |w| {
        let all = w.outgoing()?;
        let queued = |r: &Across| all.iter().find(|it| Some(it.id) == r.id()).unwrap();
        assert!(queued(&next).on_open(w)?.is_none());
        assert_eq!(queued(&other).on_open(w)?.unwrap().0.id(), other.id());
        let answer = Answer { id, result: Ok(Reply::Stopped) };
        w.delivered("there", &answer, |_, _| Ok(()))?;
        assert_eq!(queued(&next).on_open(w)?.unwrap().0.id(), next.id());
        let last = instead(from, to, "Last", false);
        w.queue_for("there", &last)?;
        let order: Vec<_> = w.outgoing()?.into_iter().filter(|it| it.to == Some(to)).map(|it| it.id).collect();
        assert_eq!(order, [next.id().unwrap(), last.id().unwrap()]);
        Ok(())
    })?;
    Ok(())
}

#[test]
fn reads_who_asked_hears_that_the_session_was_deleted_there() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut here = Store::open(&dir.path().join("here.db"))?;
    let mut there = Store::open(&dir.path().join("there.db"))?;
    let caller = ThingId::new();
    let call = start(by(caller));
    let id = call.id().unwrap();
    here.write(Keep::Disk, |w| {
        create(w, caller)?;
        w.queue_for("there", &call)
    })?;
    let ((started, ()), _) = there.receive("home", &call, |w| apply(w, &call))?;
    let watch = Across::Watch { id: Uuid::now_v7(), start: id, received: None };
    here.write(Keep::Disk, |w| w.delivered("there", &started, |w, _| w.queue_for("there", &watch).map(drop)))?;
    // The person deletes it there while it works. No result was ever sent.
    there.write(Keep::Disk, |w| w.delete_thing(ThingId(id)))?;
    let ((over, ()), _) = there.receive("home", &watch, |_| -> Result<(Reply, ())> { panic!() })?;
    let (told, _) = here.write(Keep::Disk, |w| w.delivered("there", &over, |_, _| Ok(())))?;
    let (left, _) = here.write(Keep::Soon, |w| w.outgoing())?;
    assert!(told.is_some() || !left.is_empty(), "nobody is told, and nobody asks any more: {over:?}");
    Ok(())
}

/// Each says what should be. The other computer has an older Nova, or the session is gone there.
#[test]
fn reads_a_refused_blank_does_not_hold_up_the_next_words_for_ever() -> Result<()> {
    let home = disk()?;
    let (from, to) = (ThingId::new(), ThingId::new());
    let (blank, next) = (instead(from, to, "", false), instead(from, to, "Later", true));
    let refused = || Err(no(NoCode::Missing, "That session is gone."));
    home()?.write(Keep::Disk, |w| {
        create(w, from)?;
        w.queue_for("there", &blank)?;
        w.sending_to("there", &blank)?;
        w.delivered("there", &Answer { id: blank.id().unwrap(), result: refused() }, |_, _| Ok(()))?;
        w.queue_for("there", &next)?;
        Ok(())
    })?;
    // It is asked again and says the same.
    for _ in 0..3 {
        let again = Answer { id: blank.id().unwrap(), result: refused() };
        home()?.write(Keep::Disk, |w| w.delivered("there", &again, |_, _| Ok(())))?;
    }
    let (ready, _) = home()?.write(Keep::Soon, |w| w.ready_to_send())?;
    let goes = ready.iter().any(|it| Some(it.id) == next.id());
    assert!(goes, "the words are never sent and nobody hears why: only {} waits to go", ready.len());
    Ok(())
}

#[test]
fn an_answered_blank_releases_words_already_waiting_across_a_restart() -> Result<()> {
    let home = disk()?;
    let (from, to) = (ThingId::new(), ThingId::new());
    let blank = instead(from, to, "  ", false);
    let next = instead(from, to, "Later", true);
    let id = blank.id().unwrap();
    home()?.write(Keep::Disk, |w| {
        create(w, from)?;
        w.queue_for("there", &blank)?;
        w.sending_to("there", &blank)?;
        w.unanswered("there", id, |_, _, _| panic!())?;
        w.queue_for("there", &next)?;
        assert_eq!(w.ready_to_send()?.iter().map(|it| it.id).collect::<Vec<_>>(), [id]);
        Ok(())
    })?;
    let refusal = Answer { id, result: Err(no(NoCode::Invalid, "Update Nova.")) };
    home()?.write(Keep::Disk, |w| {
        assert!(w.delivered("there", &refusal, |_, _| Ok(()))?.is_some());
        Ok(())
    })?;
    home()?.write(Keep::Disk, |w| {
        assert!(w.delivered("there", &refusal, |_, _| Ok(()))?.is_none());
        assert_eq!(w.queue_for("there", &blank)?.unwrap().result, refusal.result);
        let ready = w.ready_to_send()?;
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].on_open(w)?.unwrap().0.id(), next.id());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn replaying_a_refused_blank_never_withdraws_words_that_came_after_it() -> Result<()> {
    let there = disk()?;
    let (from, to) = (ThingId::new(), ThingId::new());
    let blank = instead(from, to, "", false);
    let next = instead(from, to, "Later", true);
    let refused = there()?
        .receive("home", &blank, |_| -> Result<(Reply, ())> {
            Err(Error::No(no(NoCode::Missing, "That session is gone.")))
        })?
        .0
        .0;
    assert!(refused.result.is_err());
    there()?.receive("home", &next, |w| {
        create(w, to)?;
        apply(w, &next)
    })?;
    let ((again, acted), _) = there()?.receive("home", &blank, |_| Ok((Reply::Stopped, true)))?;
    assert!(!acted);
    assert_eq!(again.result, refused.result);
    there()?.write(Keep::Soon, |w| {
        let item = w.item(ItemId(next.id().unwrap()))?.unwrap();
        assert!(matches!(item.body, Body::Said(it) if it.sent == Sent::Waiting));
        Ok(())
    })?;
    Ok(())
}
