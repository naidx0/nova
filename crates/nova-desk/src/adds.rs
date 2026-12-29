//! What is connected with one press: a mailbox, or a server for agents. It asks for one thing at a time, and each says what
//! it needs and where one gets it. The window has the field; a password is only ever in there and in what is handed on.

use nova_model::Server;
use nova_model::servers::{MAIL_PASSWORD, Reach, Works, is_address};
use serde_json::json;

use crate::{
    Added, Desk,
    services::{self, Service, Way},
};

/// Nova's own browser takes the password over from there.
pub const GOOGLE: &str = "https://myaccount.google.com/apppasswords";
const GMAIL: Maker = ("Gmail", "Google", GOOGLE);
const GMAIL_IN: &str = "imap.gmail.com:993";
const GMAIL_OUT: &str = "smtp.gmail.com:465";
const MAILBOX: &str = "New mail comes to the Inbox";
const SERVER: &str = "No agent sees your keys";
const OUTLOOK: &str = "Outlook needs a mail server's command";

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Step {
    #[default]
    No,
    Server,
    /// It asks for the address.
    Mailbox,
    /// Nova does not get in there.
    Closed,
    Password(Place),
    /// The same server with another key.
    Key(Keyed),
}

impl Step {
    /// A listed service declares its header before any request goes out.
    pub fn key_for(service: &Service) -> Option<Self> {
        let Way::At(url) = service.way else { return None };
        let key = service.entry?.key_header()?;
        Some(Self::Key(Keyed { name: service.key.into(), key: key.into(), reach: Reach::Address(url.into()) }))
    }
}

/// A server whose key is missing or was not taken: how it is called, how its key is, and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Keyed {
    name: String,
    key: String,
    reach: Reach,
}

/// What the field for a key is for.
pub const KEY: &str = "Its key";

/// Where the letters of an address are.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    address: String,
    imap: String,
    smtp: String,
    maker: Option<Maker>,
}

/// Who makes the password: how the mail is called, how they are, and on which page.
type Maker = (&'static str, &'static str, &'static str);

/// What it asks for now, in its own words.
#[derive(Clone, Debug, PartialEq)]
pub struct Asks {
    pub title: String,
    /// What the field is for.
    pub field: &'static str,
    /// Nobody may read it from the screen.
    pub secret: bool,
    pub words: String,
    /// Whose password it is.
    pub whose: Option<String>,
    /// What the button says that leads to one, and its page.
    pub make: Option<(String, &'static str)>,
}

#[derive(Debug, Default)]
pub struct Adds {
    step: Step,
    sent: bool,
    wants_mail: bool,
    /// Where the letters of every address are, for a test: in and out.
    pub pretend: Option<(String, String)>,
}

impl Adds {
    /// It was sent off, and there is no answer yet.
    fn waits(&self, d: &Desk) -> bool {
        self.sent && d.added == Some(Added::Asked)
    }

    /// It begins with this one. The field is empty from here on. What was sent off goes on.
    pub fn go(&mut self, d: &mut Desk, step: Step) {
        self.step = step;
        if !self.waits(d) {
            (self.sent, d.added) = (false, None);
        }
    }

    /// The password came from the page of Google, by a press there. So the mail is there, whatever the address ends with.
    pub fn brings(&mut self, d: &mut Desk, address: &str, words: &str) {
        let at = self.pretend.clone().unwrap_or_else(|| (GMAIL_IN.into(), GMAIL_OUT.into()));
        self.go(d, Step::Password(Place { address: address.into(), imap: at.0, smtp: at.1, maker: Some(GMAIL) }));
        self.enter(d, words);
        // Its page asks for another one.
        self.step = Step::No;
    }

    /// The same mailbox again, with another password.
    pub fn again(&mut self, d: &mut Desk, address: &str) {
        if let Some(place) = self.place(address) {
            self.go(d, Step::Password(place));
        }
    }

    /// The same server with another key. One with several, or with one in the middle of its words, is pasted anew.
    pub fn key(&mut self, d: &mut Desk, it: &Server) {
        let within = match &it.reach {
            Reach::Address(url) => url.contains("${"),
            Reach::Program { args, .. } => args.iter().any(|it| it.contains("${")),
        };
        let step = if it.keys.len() > 1 || within {
            Step::Server
        } else {
            let key = it
                .keys
                .first()
                .map(String::as_str)
                .or_else(|| services::known(it)?.entry?.key_header())
                .unwrap_or("Authorization")
                .to_owned();
            Step::Key(Keyed { name: it.name.clone(), key, reach: it.reach.clone() })
        };
        self.go(d, step);
    }

    /// Nobody looks at it any longer. What was sent off goes on, and says here what came of it.
    pub fn leave(&mut self, d: &mut Desk) {
        if self.sent {
            self.step = Step::No;
        } else {
            self.go(d, Step::No);
        }
    }

    /// Enter. True when it asks for the next thing, with an empty field.
    pub fn enter(&mut self, d: &mut Desk, words: &str) -> bool {
        let words = words.trim();
        if words.is_empty() || self.waits(d) {
            return false;
        }
        let text = match &self.step {
            Step::No => return false,
            Step::Mailbox | Step::Closed if is_address(words) => {
                let next = self.place(words).map_or(Step::Closed, Step::Password);
                self.go(d, next);
                return true;
            }
            Step::Password(it) => {
                let Reach::Program { command, args } = Reach::to_mailbox(&it.address, &it.imap, &it.smtp) else {
                    return false;
                };
                // They are shown in groups of four.
                let password: String = words.chars().filter(|c| !c.is_whitespace()).collect();
                json!({"command": command, "args": args, "env": {MAIL_PASSWORD: password}}).to_string()
            }
            Step::Key(it) => {
                // One copies the key alone, and the address wants to hear what kind it is.
                let bare = it.key.eq_ignore_ascii_case("authorization") && !words.contains(char::is_whitespace);
                let words = if bare { format!("Bearer {words}") } else { words.to_owned() };
                let keys = json!({&*it.key: words});
                let one = match &it.reach {
                    Reach::Address(url) => json!({"url": url, "headers": keys}),
                    Reach::Program { command, args } => json!({"command": command, "args": args, "env": keys}),
                };
                json!({"mcpServers": {&*it.name: one}}).to_string()
            }
            _ => words.to_owned(),
        };
        self.wants_mail = !matches!(self.step, Step::Server | Step::Key(_));
        d.add_server(&text, self.wants_mail);
        self.sent = true;
        false
    }

    /// Something for agents, said in one text: a config, a command or an address. False while another is on its way.
    pub fn plug(&mut self, d: &mut Desk, text: &str) -> bool {
        if self.waits(d) {
            return false;
        }
        (self.step, self.wants_mail, self.sent) = (Step::No, false, true);
        d.add_server(text, false);
        true
    }

    /// What was sent off has an answer that nobody looked at.
    pub fn due(&self, d: &Desk) -> bool {
        self.sent && !self.waits(d)
    }

    /// Before each view. True when it is there and the field is empty again. One that was refused can be mended.
    pub fn turn(&mut self, d: &Desk) -> bool {
        if !self.due(d) {
            return false;
        }
        self.sent = false;
        let there = matches!(d.added, Some(Added::There(_)));
        if there {
            self.step = Step::No;
        }
        there
    }

    /// What came of what was sent off, and whether that is bad.
    pub fn came<'a>(&self, d: &'a Desk) -> Option<(&'a str, bool)> {
        match &d.added {
            Some(Added::Asked) => Some(("Adding it", false)),
            Some(Added::No(words)) => Some((words, true)),
            _ => None,
        }
    }

    pub fn asks(&self) -> Option<Asks> {
        let plain = |title: &str, field, words: &str| Asks {
            title: title.into(),
            field,
            secret: false,
            words: words.into(),
            whose: None,
            make: None,
        };
        Some(match &self.step {
            Step::No => return None,
            Step::Server => plain("Connect a service?", "Paste a command, an address, or a config", SERVER),
            Step::Mailbox => plain("Connect a mailbox?", "Your mail address", MAILBOX),
            Step::Closed => plain("Connect a mailbox?", "Your mail address", OUTLOOK),
            Step::Key(it) => Asks {
                title: {
                    let name = services::by_key(&it.name)
                        .filter(|service| matches!(&it.reach, Reach::Address(url) if service.takes(url)))
                        .map_or(it.name.as_str(), |service| service.name);
                    format!("Connect {name}?")
                },
                field: KEY,
                secret: true,
                words: match &it.reach {
                    Reach::Address(url) => services::host(url).map(|host| format!("Only {host} gets this key")),
                    Reach::Program { .. } => None,
                }
                .unwrap_or_else(|| "No agent sees it".into()),
                whose: Some(it.name.clone()),
                make: None,
            },
            Step::Password(it) => Asks {
                title: format!("Connect {}?", it.address),
                field: "The password for apps",
                secret: true,
                words: needs(it),
                whose: Some(it.address.clone()),
                make: it.maker.map(|(_, by, page)| (format!("Make one at {by}"), page)),
            },
        })
    }

    /// It works, but has no mail, and somebody wanted that.
    pub fn no_mail(&self, d: &Desk, it: &Server) -> bool {
        let new = matches!(&d.added, Some(Added::There(ids)) if ids.contains(&it.id));
        new && self.wants_mail && it.works == Works::Yes && it.mail.is_none()
    }

    /// What the providers write on their own pages, read on 22 December 2026. None: it does not take a password.
    fn place(&self, address: &str) -> Option<Place> {
        let at = address.rsplit('@').next().unwrap_or_default().to_lowercase();
        let name = at.split('.').next().unwrap_or_default();
        let place = |imap: &str, smtp: &str, maker| {
            Some(Place { address: address.into(), imap: imap.into(), smtp: smtp.into(), maker })
        };
        if let Some((imap, smtp)) = &self.pretend {
            return place(imap, smtp, Some(GMAIL));
        }
        match (name, &*at) {
            ("outlook" | "hotmail" | "live" | "msn", _) => None,
            (_, "gmail.com" | "googlemail.com") => place(GMAIL_IN, GMAIL_OUT, Some(GMAIL)),
            (_, "icloud.com" | "me.com" | "mac.com") => {
                let maker = ("iCloud", "Apple", "https://account.apple.com");
                place("imap.mail.me.com:993", "smtp.mail.me.com:587", Some(maker))
            }
            ("yahoo", _) => {
                let maker = ("Yahoo", "Yahoo", "https://login.yahoo.com/account/security");
                place("imap.mail.yahoo.com:993", "smtp.mail.yahoo.com:465", Some(maker))
            }
            (_, "fastmail.com") => {
                let maker = ("Fastmail", "Fastmail", "https://app.fastmail.com/settings/security");
                place("imap.fastmail.com:993", "smtp.fastmail.com:465", Some(maker))
            }
            _ => place(&format!("imap.{at}:993"), &format!("smtp.{at}:465"), None),
        }
    }
}

fn needs(it: &Place) -> String {
    match it.maker {
        Some((name, ..)) => format!("{name} needs a password for apps"),
        None => format!("Nova looks at {}", it.imap.split(':').next().unwrap_or_default()),
    }
}
