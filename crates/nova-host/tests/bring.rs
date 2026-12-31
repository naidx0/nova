//! Sessions that other programs began: which ones there are, what comes over, and that nothing ever goes into the original.
#![allow(clippy::unwrap_used)]

use crate::desk::{puppet::*, *};
use nova_agents::Event;
use nova_model::*;
use nova_store::{Keep, Store};
use std::{path::Path, time::Duration};

const ORIGINAL: &str = "0198aaaa-original";

/// A thread of the first agent that is to go on with a copy of that session.
async fn is_to_copy(folder: &Path, a: &std::sync::Arc<Puppet>) -> ThingId {
    let host = Here::start(folder, &[a]);
    let thing = Window::open(folder).thread_with(pick_of("a")).await;
    drop(host);
    let resume = nova_agents::copy_of(ORIGINAL);
    Store::open(&folder.join("nova.db"))
        .unwrap()
        .write(Keep::Disk, |w| w.set_talk(thing, "a", Some(&resume), 0))
        .unwrap();
    thing
}

fn open_card(w: &Window) -> Option<Decision> {
    w.decisions.iter().find(|it| it.state == Decided::Open).cloned()
}

/// Whatever its program says and whenever: without a name of its own there is no copy, its turn is over, and the next start
/// makes a copy again and never goes on in the original.
#[tokio::test]
async fn what_the_original_is_called_is_never_taken_for_a_copy() {
    for (case, at_start, later) in [
        ("at once", Some(ORIGINAL), None),
        ("without a name at once", Some(""), None),
        ("with its turn", None, Some(ORIGINAL)),
        ("without a name with its turn", None, Some("")),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        let thing = is_to_copy(folder.path(), &a).await;
        *a.copies.lock().unwrap() = at_start.map(Into::into);
        let host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        w.say(thing, "go on").await;
        let mut p = programs.next().await;
        assert_eq!(p.resume.as_deref(), Some("fork:0198aaaa-original"), "{case}");
        if let Some(later) = later {
            p.begin().await;
            p.tell(Event::Ready { resume: Some(later.into()), model: None }).await;
        }
        // It was told nothing, or is ended in the middle.
        p.gone().await;
        w.until("the end", |w| !w.ends(thing).is_empty() && !w.busy(thing)).await;
        assert!(
            matches!(&w.ends(thing)[..], [Why::Failed(why)] if why.contains("made no copy")),
            "{case}: {:?}",
            w.ends(thing)
        );
        w.until("the card", |w| open_card(w).is_some()).await;
        let card = open_card(&w).unwrap();
        let ways: Vec<_> = card.choices.iter().map(|it| &*it.label).collect();
        assert_eq!(ways, ["Try again", "Tell it all again", "Leave it"], "{case}");
        assert!(programs.none(), "{case}: nobody is told it all without a word of the person");
        drop(host);
        *a.copies.lock().unwrap() = None;
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        w.say(thing, "and now").await;
        let p = programs.next().await;
        assert_eq!(p.resume.as_deref(), Some("fork:0198aaaa-original"), "{case}: the next message");
    }
}

#[tokio::test]
async fn once_there_is_a_copy_it_goes_on_in_that() {
    for at_start in [Some("copy-1"), None] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        let thing = is_to_copy(folder.path(), &a).await;
        *a.copies.lock().unwrap() = at_start.map(Into::into);
        let host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        w.say(thing, "go on").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        p.tell(Event::Ready { resume: Some("copy-1".into()), model: None }).await;
        p.words(&key, "Done.").await;
        p.end(key, Why::Done).await;
        w.until("the end", |w| w.ends(thing) == [Why::Done] && !w.busy(thing)).await;
        drop(host);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        w.say(thing, "and now").await;
        assert_eq!(programs.next().await.resume.as_deref(), Some("copy-1"));
    }
}

/// Its program could not open the original, whyever. That is no reason to begin a talk that knows nothing.
#[tokio::test]
async fn a_copy_that_does_not_begin_is_said_and_stays_to_be_made() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let thing = is_to_copy(folder.path(), &a).await;
    a.broken.store(true, std::sync::atomic::Ordering::SeqCst);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.say(thing, "go on").await;
    w.until("the end", |w| !w.ends(thing).is_empty() && !w.busy(thing)).await;
    assert!(programs.none());
    a.broken.store(false, std::sync::atomic::Ordering::SeqCst);
    w.say(thing, "once more").await;
    assert_eq!(programs.next().await.resume.as_deref(), Some("fork:0198aaaa-original"));
}
