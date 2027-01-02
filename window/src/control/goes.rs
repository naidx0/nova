//! What goes to the company that runs a model once the person allows it. The line under a switch names it, the pointer shows
//! all of it, and the first yes is asked with all of it.

use std::collections::HashSet;

use nova_model::Server;
use nova_model::brain::Kind;

use crate::float::Ask;
use crate::nova::Nova;
use crate::start::Icon;

/// Under the switches for mail.
pub const LETTERS: &str = "Emails are sent to the model's provider";

pub struct Goes {
    /// That the person was asked is kept under this name.
    key: &'static str,
    /// All of it, short.
    all: &'static str,
    /// All of it and when, for who points at it.
    pub whole: &'static str,
}

pub static READS_MAIL: Goes = Goes {
    key: "goes-reads-mail",
    all: "Emails from the last 90 days, including yours",
    whole: "Emails from the last 90 days, including yours. What an agent reads is sent to the company that runs its model.",
};
pub static READS: Goes = Goes {
    key: "goes-reads",
    all: "Anything agents read there",
    whole: "What an agent reads is sent to the company that runs its model.",
};
pub static LEARNS: Goes = Goes {
    key: "goes-learns",
    all: "New conversations once a day, including your messages",
    whole: "Once a day, new conversations from here, including your messages, are sent to the company that runs Nova's model.",
};
static THINKS_MAIL: Goes = Goes {
    key: "goes-thinks-mail",
    all: "Unread emails, new conversations including your messages, and what Nova knows about you",
    whole: "Each unread email with what Nova knows about you, and once a day new conversations including your messages, are sent to the company that runs Nova's model.",
};
static THINKS: Goes = Goes {
    key: "goes-thinks",
    all: "Unread emails and what Nova knows about you",
    whole: "Each unread email, with what Nova knows about you, is sent to the company that runs Nova's model.",
};

/// The one yes for all that Nova's model gets of the letters from there: what it does, and what goes.
pub fn thinks(it: &Server) -> (&'static str, &'static Goes) {
    match it.reach.mailbox() {
        Some(_) => ("Let Nova draft, sort and learn", &THINKS_MAIL),
        None => ("Let Nova draft and sort", &THINKS),
    }
}

/// The line for a place that is no mailbox.
pub fn from(kind: Kind) -> &'static str {
    match kind {
        Kind::Mail => LETTERS,
        Kind::Message => "Messages are sent to the model's provider",
        Kind::Meeting => "Meeting notes are sent to the model's provider",
        Kind::Agent | Kind::Service => "This is sent to the model's provider",
    }
}

/// What the person allowed once already.
#[derive(Default)]
pub struct Allowed(HashSet<&'static str>);

impl Allowed {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        let all = [&READS_MAIL, &READS, &LEARNS, &THINKS_MAIL, &THINKS].map(|it| it.key);
        self.0.extend(all.into_iter().filter(|key| kept.iter().any(|(name, _)| name == key)));
    }
}

/// `on`: the switch goes on with this press.
pub fn lets(nova: &mut Nova, it: &'static Goes, on: bool, does: impl FnOnce(&mut Nova) + 'static) {
    if !on || nova.see::<Allowed>().0.contains(it.key) {
        return does(nova);
    }
    nova.yes_or_no(Ask {
        sign: Icon::Inbox,
        title: "Send this to the model's provider?".into(),
        line: it.all.into(),
        yes: "Allow",
        grave: true,
        does: Box::new(move |n, yes| {
            n.my::<Allowed>().0.insert(it.key);
            n.keep(it.key, Some(b"1".to_vec()));
            does(n);
            yes.ends(n, Ok(()));
        }),
        ..Ask::default()
    });
}
