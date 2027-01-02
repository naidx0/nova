//! How the passwords lie here, in one line with one way out of it, and the recovery code. What lies open is locked on a
//! thread of its own, after the person has what they came for.

use std::rc::Rc;

use nova_pages::{Code, Counts, Logins, Opened, hello};
use stencil_ui::{Document, NodeId, ui};
use stencil_window::system::{FileFilter, SaveDialog};
use zeroize::Zeroizing;

use super::signed::{self, Has, holds, kept_doors, logins, looks_for_hello, says_hello};
use super::{seen, web};
use crate::float::{Ask, Writes, Yes};
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

const NOT_LOCKED: &str = concat!(hello!(), " didn't confirm, so nothing was locked.");
const NOT_OPENED: &str = concat!(hello!(), " didn't confirm, so nothing was opened.");
const TYPO: &str = "This code has a typo.";
const OTHER_CODE: &str = "This is not the code for these passwords.";
const STILL: &str = concat!(hello!(), " may still open them, so nothing was removed.");
const REMOTE: &str = "Windows Hello doesn't work over Remote Desktop. Your passwords open at the computer itself.";
/// A Mac has one key for whoever has its password, and a new Touch ID keeps it. The code is for when its chip has lost that. On
/// another Mac it is of no use: there the file itself does not open.
#[cfg(target_os = "macos")]
mod said {
    pub const RESET: &str = "This Mac can't open passwords you saved before.";
    pub const RESET_MANY: &str = "can't be opened on this Mac anymore.";
    pub const NO_CODE: &str =
        "If Touch ID or this Mac's password no longer opens your passwords, you need a recovery code.";
    pub const MISSING: &str = "Set a password for this Mac to lock your saved passwords. Until then, other programs on this Mac can read them.";
    pub const OPENS: &str = "Open System Settings";
    pub const PAGE: &str = "x-apple.systempreferences:com.apple.Users-Groups-Settings.extension";
}
#[cfg(not(target_os = "macos"))]
mod said {
    pub const RESET: &str = "Windows Hello was reset.";
    pub const RESET_MANY: &str = "can't be opened anymore, because Windows Hello was reset.";
    pub const NO_CODE: &str = "If you reset Windows Hello, you need a recovery code to open your passwords.";
    pub const MISSING: &str =
        "Set up Windows Hello to lock your saved passwords. Until then, other programs on this PC can read them.";
    pub const OPENS: &str = "Set up Windows Hello";
    pub const PAGE: &str = "ms-settings:signinoptions";
}

#[derive(Default)]
pub struct Locks {
    counts: Counts,
    /// None: nobody looked yet.
    code: Option<Code>,
    /// A code may open what nothing here opens.
    waits: bool,
    /// Whether what opens the lock is still on this computer, as the system said last.
    pub(super) holds: Option<bool>,
    /// How often it signed since Nova began.
    pub(super) signs: u32,
    /// Something is being locked or counted now, and once more after it.
    works: bool,
    again: bool,
    /// Hello was reset, and nobody said so yet.
    pub(super) reset: bool,
    /// Another computer shows this one, in a test.
    #[cfg(test)]
    pub far: bool,
}

#[cfg(test)]
impl Locks {
    /// Nothing is locked or counted now.
    pub fn is_done(&self) -> bool {
        !self.works
    }
}

/// Why nothing opens while another computer shows this one: Hello is at the computer itself.
pub(super) fn far(nova: &Nova) -> Option<&'static str> {
    #[cfg(test)]
    let far = seen(nova).locks.far;
    #[cfg(not(test))]
    let far = nova_first::remote();
    let signed = &seen(nova).signed;
    let shut = signed.has_hello() == Has::None && signed.logins.as_ref().is_some_and(|it| !it.is_open());
    (far && shut && seen(nova).locks.code != Some(Code::NoVault)).then_some(REMOTE)
}

/// Locks what lies open once the vault is open, and counts how everything lies.
pub(super) fn looks(nova: &mut Nova) {
    let (all, doors) = (logins(nova), kept_doors(nova));
    let locks = &mut web(nova).locks;
    if std::mem::replace(&mut locks.works, true) {
        locks.again = true;
        return;
    }
    let post = nova.post();
    std::thread::spawn(move || {
        let counts = all.seals(&doors);
        let (code, waits) = (all.code(), all.waits_for_code());
        post.send(move |n: &mut Nova| looked(n, counts, code, waits));
    });
}

/// Something was kept or removed. Where nobody asked for the numbers yet nobody needs them.
pub(super) fn recounts(nova: &mut Nova) {
    if seen(nova).locks.code.is_some() {
        looks(nova);
    }
}

fn looked(nova: &mut Nova, counts: Counts, code: Code, waits: bool) {
    let locks = &mut web(nova).locks;
    (locks.counts, locks.code, locks.waits, locks.works) = (counts, Some(code), waits, false);
    if counts.stuck > 0 && std::mem::take(&mut locks.reset) {
        nova.warn(said::RESET, true);
    }
    signed::reads_open(nova);
    if std::mem::take(&mut web(nova).locks.again) {
        looks(nova);
    }
}

/// The list came in front. Whether the key is still there counts only for what is locked.
pub(super) fn looks_in(nova: &mut Nova) {
    looks_for_hello(nova);
    looks(nova);
    if logins(nova).code() != Code::NoVault {
        holds(nova, |_, _| {});
    }
}

type Way = (&'static str, &'static str, fn(&mut Nova));

/// The one thing that there is to say about all of them, and what one can do about it. Nothing where all is well.
fn line(nova: &Nova) -> Option<(String, Vec<Way>)> {
    let (signed, locks) = (&seen(nova).signed, &seen(nova).locks);
    let (Counts { open, locked, stuck }, has) = (locks.counts, signed.has_hello());
    let open_now = is_open(nova);
    let stuck = if is_gone(nova) { locked } else { stuck };
    if signed.opened() == Opened::Changed {
        return Some((signed::CHANGED.into(), vec![]));
    }
    if let Some(why) = far(nova).filter(|_| locked > 0) {
        return Some((why.into(), vec![]));
    }
    if stuck > 0 {
        let code: Way = ("enter-code", "Enter recovery code", enters_code);
        return Some(if locks.waits {
            (said::RESET.into(), vec![code])
        } else {
            let many = many(stuck);
            let ways: [Way; 2] = [("import-again", "Import", imports), ("remove-locked", "Remove", removes)];
            (format!("{many} {}", said::RESET_MANY), ways.to_vec())
        });
    }
    if open > 0 {
        return match has {
            Has::None => Some((said::MISSING.into(), vec![("sets-up-hello", said::OPENS, opens_the_page)])),
            Has::Unfit => Some((format!("This {} can't lock your saved passwords.", nova_pages::HELLO), vec![])),
            // What is open now locks itself, so nobody has to press for it.
            Has::One if !open_now => {
                let arent = if open == 1 { "isn't" } else { "aren't" };
                Some((format!("{} {arent} locked yet.", many(open)), vec![("lock-now", "Lock now", lock_now)]))
            }
            Has::One if !locks.works => Some((format!("{} can't be locked.", many(open)), vec![])),
            _ => None,
        };
    }
    (locked > 0 && locks.code == Some(Code::Missing))
        .then(|| (said::NO_CODE.into(), vec![("save-code", "Save recovery code", saves_code as fn(&mut Nova))]))
}

fn is_open(nova: &Nova) -> bool {
    seen(nova).signed.logins.as_ref().is_some_and(Logins::is_open)
}

/// What is locked has lost its key, as the system says.
fn is_gone(nova: &Nova) -> bool {
    seen(nova).locks.holds == Some(false) && !is_open(nova)
}

fn many(n: usize) -> String {
    if n == 1 { "1 saved password".into() } else { format!("{n} saved passwords") }
}

/// That line, above the sites.
pub(super) fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let it = line(nova);
    ui!(retain doc, at =>
        <div>
            if let Some((words, ways)) = it {
                <div class="site-says" role="status">
                    <p class="connected-when">{words}</p>
                    for (id, name, does) in ways.into_iter(), key = id {
                        <button id={id} class="act bare" on:click={press(does)}>{name}</button>
                    }
                </div>
            }
        </div>
    )
}

fn lock_now(nova: &mut Nova) {
    says_hello(nova, NOT_LOCKED, true, |n, opened| {
        if let Err(why) = opened {
            n.tell(why);
        }
    });
}

fn opens_the_page(nova: &mut Nova) {
    nova.browse(said::PAGE.into(), |n| n.tell("The settings didn't open. Open them yourself."));
}

fn imports(nova: &mut Nova) {
    super::brings::chooses(nova);
}

/// For good, so it is said in full.
fn removes(nova: &mut Nova) {
    let counts = seen(nova).locks.counts;
    nova.yes_or_no(Ask {
        sign: Icon::Key,
        title: format!("Remove {}?", many(if is_gone(nova) { counts.locked } else { counts.stuck })),
        line: "They can't be opened, and you can't undo this.".into(),
        yes: "Remove",
        // Somebody may have set it up again since this was asked.
        does: Box::new(|n, yes| {
            holds(n, move |n, there| {
                let (all, doors, post) = (logins(n), kept_doors(n), n.post());
                if !all.is_open() && there != Some(false) {
                    return yes.ends(n, Err(STILL.into()));
                }
                std::thread::spawn(move || {
                    let done = all.gives_up(&doors, false).map(drop);
                    post.send(move |n: &mut Nova| {
                        signed::went(n, doors);
                        yes.ends(n, done);
                    });
                });
            });
        }),
        ..Ask::default()
    });
}

// The recovery code.

/// Makes one and shows it, once. Nothing of it stays here but what it opens.
pub(super) fn saves_code(nova: &mut Nova) {
    if logins(nova).is_open() {
        return shows_code(nova);
    }
    says_hello(nova, NOT_OPENED, true, |n, opened| match opened {
        Ok(()) if logins(n).is_open() => shows_code(n),
        Ok(()) => n.tell(NOT_OPENED),
        Err(why) => n.tell(why),
    });
}

fn shows_code(nova: &mut Nova) {
    match logins(nova).new_code() {
        Ok(code) => _ = nova.yes_or_no(shows(code.into_words())),
        Err(why) => nova.tell(why),
    }
}

fn shows(code: Zeroizing<String>) -> Ask {
    let copied = code.clone();
    let copies = move |n: &mut Nova| {
        n.copy(copied.to_string());
        n.tell("Recovery code copied.");
        has_code(n, &copied);
    };
    Ask {
        sign: Icon::Key,
        title: "Save your recovery code".into(),
        line: "It works only on this computer. Keep it somewhere else, because Nova shows it only once.".into(),
        code: Some(code.to_string()),
        aside: Some(("Copy".into(), Rc::new(copies))),
        yes: "Save file",
        no: Some(("Close", Rc::new(|_| {}))),
        does: Box::new(move |n, yes| saves_file(n, yes, code)),
        ..Ask::default()
    }
}

#[cfg(test)]
pub(super) fn marked(code: &str) -> stencil_ui::ClipboardData {
    stencil_ui::ClipboardData { text: Some(code.into()), ..Default::default() }
}

fn has_code(nova: &mut Nova, code: &str) {
    match logins(nova).code_is_saved(code) {
        Ok(()) => looks(nova),
        Err(why) => nova.tell(why),
    }
}

fn saves_file(nova: &mut Nova, yes: Yes, code: Zeroizing<String>) {
    let filters = vec![FileFilter { name: "Text".into(), extensions: vec!["txt".into()] }];
    let dialog = SaveDialog { name: Some("Nova recovery code.txt".into()), filters, ..SaveDialog::default() };
    nova.saves(dialog, move |n, to| {
        // They closed it, and the code is nowhere else.
        let Some(to) = to.into_iter().next() else { return yes.asks(n, shows(code)) };
        let post = n.post();
        std::thread::spawn(move || {
            let words = Zeroizing::new(format!("Recovery code for your passwords in Nova\r\n\r\n{}\r\n", *code));
            let done = nova_first::whole(&to, words.as_bytes());
            post.send(move |n: &mut Nova| match done {
                Ok(()) => {
                    has_code(n, &code);
                    yes.ends(n, Ok(()));
                }
                Err(why) => {
                    let line = format!("It can't be saved there: {why}.");
                    yes.asks(n, Ask { line, bad: true, ..shows(code) });
                }
            });
        });
    });
}

/// After a reset. The code is looked at first, so that nobody shows who they are for a typo.
fn enters_code(nova: &mut Nova) {
    nova.yes_or_no(asks_code(""));
}

fn asks_code(wrong: &str) -> Ask {
    Ask {
        sign: Icon::Key,
        title: "Enter your recovery code".into(),
        line: if wrong.is_empty() { "It opens the passwords you saved before.".into() } else { wrong.into() },
        bad: !wrong.is_empty(),
        writes: Some(Writes { name: "Recovery code", secret: false }),
        yes: "Open",
        does: Box::new(|n, yes| {
            if !Logins::is_code(&yes.words) {
                return yes.asks(n, asks_code(TYPO));
            }
            // So that the Hello of now opens them from then on. Where there is none the code alone does it, until the computer
            // locks.
            says_hello(n, NOT_OPENED, false, move |n, opened| {
                let done = opened.and_then(|()| logins(n).recovers(&yes.words));
                match done {
                    Ok(true) => {
                        looks(n);
                        yes.ends(n, Ok(()));
                    }
                    Ok(false) => yes.asks(n, asks_code(OTHER_CODE)),
                    Err(why) => yes.asks(n, asks_code(&why)),
                }
            });
        }),
        ..Ask::default()
    }
}

/// What was typed at a site while all was closed, and is another password than the one that is kept.
pub(super) fn asks_lately(nova: &mut Nova) {
    for it in logins(nova).lately() {
        let site = signed::said_site(&it.origin).to_owned();
        let (no, offer) = (it.clone(), it.clone());
        nova.asks_by_itself(move |n| {
            n.yes_or_no(Ask {
                sign: Icon::Key,
                title: format!("Update the password for {}?", if it.name.is_empty() { &site } else { &it.name }),
                line: format!("You typed another one at {site}."),
                yes: "Update",
                no: Some(("Don't update", Rc::new(move |n| _ = logins(n).keeps_lately(&no, false)))),
                does: Box::new(move |n, yes| {
                    let done = logins(n).keeps_lately(&offer, true);
                    looks(n);
                    yes.ends(n, done);
                }),
                ..Ask::default()
            });
        });
    }
}
