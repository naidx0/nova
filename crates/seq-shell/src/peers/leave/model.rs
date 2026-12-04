//! A computer leaving, walked through every order of its events up to a bound: computer A removes computer X while
//! either is on or off, X hears it by the circle or by the account's list, X keeps sending, A held things for X, mail
//! waits, either restarts, the person links them again or asks to at X. [`step`] is the real one; the links, the
//! circle, the wire and what each side holds are a hand model of what the callers do, one event each (devices.rs
//! `unlink`, `end_link`, `on_ended_there`; social.rs `circle_changed`, `drop_circle`; mailbox.rs `mail_in`).
use super::*;
use crate::explore::explore;
use std::collections::BTreeSet;

const A: KeyId = KeyId([1; 32]);
const X: KeyId = KeyId([2; 32]);

/// What one side keeps for the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Hold {
    /// An ask, and the read grants, holds and pendings of the link (`end_link` clears them).
    Ask,
    ReadGrant,
    /// A reply so far, a screen frame being pulled, a read reply, an agent offer sent, an answered approval
    /// (in memory only).
    Reply,
    FrameBlob,
    ReadReply,
    AgentSent,
    Answer,
    /// A corpus grant to the other's key (stored).
    Corpus,
}
const HOLDS: [Hold; 8] = [
    Hold::Ask,
    Hold::ReadGrant,
    Hold::Reply,
    Hold::FrameBlob,
    Hold::ReadReply,
    Hold::AgentSent,
    Hold::Answer,
    Hold::Corpus,
];
/// What devices.rs `end_link` lets go.
const END_LINK: &[Hold] = &[
    Hold::Ask,
    Hold::ReadGrant,
    Hold::Reply,
    Hold::FrameBlob,
    Hold::ReadReply,
    Hold::AgentSent,
    Hold::Answer,
];
/// Kept in memory only: a restart lets them go.
const IN_MEMORY: [Hold; 6] = [
    Hold::Ask,
    Hold::Reply,
    Hold::FrameBlob,
    Hold::ReadReply,
    Hold::AgentSent,
    Hold::Answer,
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Side {
    leave: Leave,
    /// The other is linked here as one of the person's computers.
    linked: bool,
    /// A server linked here over SSH.
    server: bool,
    /// This side removed the other (its circle took the removal).
    removed: bool,
    /// This side heard it was removed.
    out: bool,
    /// The unlink and circle for the other wait to go.
    parting: bool,
    holds: BTreeSet<Hold>,
    online: bool,
    /// Mail from the other waits in this side's mailbox for the link's chat.
    mail: bool,
    /// Mail from the other stayed after it read its mailbox, the link gone.
    left_mail: bool,
    /// It acted on something the other sent after the removal.
    acted: bool,
    /// Hearing its removal ended its server link.
    lost_server: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct World {
    a: Side,
    x: Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    A,
    X,
}

#[derive(Clone, Copy, Debug)]
enum Ev {
    /// The person removes X at A.
    Remove,
    /// A's unlink and circle reach X (both on).
    Deliver,
    /// X reads the account's list, which says A removed it.
    List,
    Switch(Who),
    Restart(Who),
    /// A holds this for X (while linked).
    Hold(Hold),
    /// X sends A something of the link: a reply, an answer, a corpus read.
    Send(Hold),
    /// X drops mail for the link's chat while A is off.
    Mail,
    /// A reads its mailbox.
    MailIn,
    /// The person links them again (a yes on both).
    Relink,
    /// The person at X asks to link again.
    AskAgain,
    /// X links a server over SSH.
    Server,
}

/// Which transition a control breaks on purpose.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Break {
    None,
    /// A acts on what X sends whatever the link (sentence 1).
    NoGate,
    /// A's unlink goes and X never hears it (sentence 2).
    NoDeliver,
    /// `end_link` clears nothing (sentence 3).
    KeepAll,
    /// Linked again, X keeps saying it was removed (sentence 4).
    KeepRejoin,
    /// Mail from a computer no longer let drop is left in the mailbox (sentence 3).
    KeepMail,
    /// Hearing its removal ends X's server link too, as the circle did (sentence 5).
    DropsServer,
}

fn side(w: &mut World, who: Who) -> &mut Side {
    match who {
        Who::A => &mut w.a,
        Who::X => &mut w.x,
    }
}

/// devices.rs `end_link`: the link's chat, its asks, read grants, holds, pendings and accounts go.
fn end_link(s: &mut Side, b: Break) {
    if b != Break::KeepAll {
        s.holds.retain(|h| !END_LINK.contains(h));
    }
}

/// X hears A removed it: social.rs `circle_changed` (by the circle) or `drop_circle` (by the account's list), then
/// devices.rs `on_ended_there` and `end_link`.
fn hears(w: &mut World, b: Break) {
    let x = &mut w.x;
    x.leave = step(&x.leave, Event::EndedThere(A, "a".into())).0;
    x.out = true;
    x.linked = false;
    // By the circle or by the list, only the links with the person's computers end; a server linked over SSH stays.
    if b == Break::DropsServer && x.server {
        x.server = false;
        x.lost_server = true;
    }
    end_link(x, b);
}

fn links(s: &mut Side, other: KeyId, me: KeyId) {
    let computers: Vec<KeyId> = s.linked.then_some(other).into_iter().collect();
    let all = computers.clone();
    s.leave = step(&s.leave, Event::Links { computers, all, me }).0;
}

fn events(_: &World) -> Vec<Ev> {
    let mut v = vec![Ev::Switch(Who::A), Ev::Switch(Who::X)];
    v.extend([Ev::Restart(Who::A), Ev::Restart(Who::X), Ev::Server]);
    v.extend([Ev::Remove, Ev::Deliver, Ev::List, Ev::Mail, Ev::MailIn]);
    v.extend([Ev::Relink, Ev::AskAgain]);
    v.extend(HOLDS.map(Ev::Hold));
    v.extend(HOLDS.map(Ev::Send));
    v
}

fn next(w: &World, e: &Ev, b: Break) -> Result<World, String> {
    let mut w = w.clone();
    match *e {
        Ev::Remove if w.a.linked => {
            w.a.leave = step(&w.a.leave, Event::Removed(X)).0;
            w.a.linked = false;
            w.a.removed = true;
            w.a.parting = true;
            end_link(&mut w.a, b);
            w.a.holds.remove(&Hold::Corpus);
        }
        Ev::Deliver if w.a.parting && w.a.online && w.x.online => {
            w.a.parting = false;
            // social.rs: a circle frame counts only from a linked computer, an unlink only from one linked here.
            if w.x.linked && b != Break::NoDeliver {
                hears(&mut w, b);
            }
        }
        Ev::List if w.a.removed && w.x.linked => hears(&mut w, b),
        Ev::Switch(who) => side(&mut w, who).online ^= true,
        Ev::Restart(who) => {
            let s = side(&mut w, who);
            s.holds.retain(|h| !IN_MEMORY.contains(h));
        }
        Ev::Hold(h) if w.a.linked => {
            w.a.holds.insert(h);
        }
        Ev::Send(h) if w.x.linked && w.a.online && w.x.online => {
            // A takes a link's frame from a linked computer only; a corpus read also from a key it granted.
            let gate = w.a.linked || (h == Hold::Corpus && w.a.holds.contains(&Hold::Corpus));
            if (gate || b == Break::NoGate) && w.a.removed {
                w.a.acted = true;
            }
        }
        Ev::Mail if w.x.linked && w.a.linked && !w.a.online => w.a.mail = true,
        Ev::MailIn if w.a.mail && w.a.online => {
            // mailbox.rs `mail_in`: mail for a chat this computer has is taken, and mail from a sender it no longer lets
            // drop is junk; other mail waits for a chat not here yet.
            if b != Break::KeepMail {
                w.a.mail = false;
            }
            w.a.left_mail = w.a.mail && !w.a.linked;
        }
        Ev::Relink if !w.a.linked && w.a.online && w.x.online => {
            w.a = Side {
                leave: w.a.leave.clone(),
                linked: true,
                holds: w.a.holds.clone(),
                online: true,
                mail: w.a.mail,
                server: w.a.server,
                ..Side::default()
            };
            w.x.linked = true;
            w.x.out = false;
            links(&mut w.a, X, A);
            if b != Break::KeepRejoin {
                links(&mut w.x, A, X);
            }
        }
        Ev::AskAgain if matches!(w.x.leave.again, Some(Rejoin::Out | Rejoin::Asked)) => {
            w.x.leave = step(&w.x.leave, Event::Rejoin(Rejoin::Asking)).0;
        }
        Ev::Server => w.x.server = true,
        _ => return Ok(w),
    }
    sentences(&w)?;
    Ok(w)
}

fn sentences(w: &World) -> Result<(), String> {
    let (a, x) = (&w.a, &w.x);
    if a.acted {
        return Err("sentence 1: A acted on what X sent after it removed X".into());
    }
    let quiet = a.online && x.online && !a.parting;
    if quiet && a.removed && !a.linked && !(x.out && x.leave.ended.iter().any(|(k, _)| *k == A)) {
        return Err(
            "sentence 2: both on and quiet, A removed X and X does not say A ended it".into(),
        );
    }
    if !a.linked {
        if let Some(h) = a.holds.iter().next() {
            return Err(format!(
                "sentence 3: A still holds {h:?} for X after the link ended"
            ));
        }
    }
    if a.left_mail {
        return Err("sentence 3: mail from removed X stays in A's mailbox for good".into());
    }
    if x.out != x.leave.again.is_some() || (x.linked && x.leave.again.is_some()) {
        return Err(format!(
            "sentence 4: X shows {:?} while out={} linked={}",
            x.leave.again.map(Rejoin::line),
            x.out,
            x.linked
        ));
    }
    if x.lost_server {
        return Err("sentence 5: hearing its removal ended X's server link".into());
    }
    Ok(())
}

const DEPTH: usize = 14;

fn start() -> World {
    let on = |linked| Side {
        linked,
        online: true,
        ..Side::default()
    };
    World {
        a: on(true),
        x: on(true),
    }
}

fn walk(b: Break) -> Result<usize, String> {
    explore(start(), DEPTH, events, |w, e| next(w, e, b))
}

#[test]
fn every_order_of_leaving_events_to_the_depth_keeps_the_five_sentences() {
    match walk(Break::None) {
        Ok(n) => println!("{n} states to depth {DEPTH}"),
        Err(e) => panic!("{e}"),
    }
}

const BREAKS: [(Break, &str); 6] = [
    (Break::NoGate, "sentence 1"),
    (Break::NoDeliver, "sentence 2"),
    (Break::KeepAll, "sentence 3"),
    (Break::KeepMail, "sentence 3"),
    (Break::KeepRejoin, "sentence 4"),
    (Break::DropsServer, "sentence 5"),
];

#[test]
fn each_sentence_breaks_in_the_walk_when_one_transition_does() {
    for (b, sentence) in BREAKS {
        match walk(b) {
            Err(e) if e.starts_with(sentence) => println!("{b:?}: {e}"),
            other => panic!("{b:?} should break {sentence}: {other:?}"),
        }
    }
}
