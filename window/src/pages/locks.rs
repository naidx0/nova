//! How the passwords lie here, in one line with one way out of it, and the recovery code. What lies open is locked on a
//! thread of its own, after the person has what they came for.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use nova_pages::{Code, Counts, Logins, Offer, Opened, hello};
use stencil_ui::{ClipboardData, Document, NodeId, ui};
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
const OTHER_CODE: &str = "This isn't the code for these passwords.";
const STILL: &str = concat!(hello!(), " may still open them, so nothing was removed.");
const NOT_FAR: &str = "Windows Hello doesn't work over Remote Desktop.";
const REMOTE: &str = "Windows Hello doesn't work over Remote Desktop. Your passwords open at the computer itself.";
/// So long the code lies in the clipboard.
const LEAVES: Duration = Duration::from_secs(60);
/// A Mac has one key for whoever has its password, and a new Touch ID keeps it. The code is for when its chip has lost that. On
/// another Mac it is of no use: there the file itself does not open.
#[cfg(target_os = "macos")]
mod said {
    pub const RESET: &str = "This Mac can't open passwords you saved before.";
    pub const RESET_MANY: &str = "can't be opened on this Mac anymore.";
    pub const NO_CODE: &str =
        "If Touch ID or this Mac's password no longer opens your passwords, you need a recovery code.";
    pub const MISSING: &str = "Set a password for this Mac to lock your saved passwords. Until then, other programs on this Mac can read them.";
    pub const SHUT: &str = "Set a password for this Mac to open your saved passwords.";
    pub const CODE: &str =
        "It opens the passwords saved on this Mac. It can't bring them back on another or an erased Mac.";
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
    pub const SHUT: &str = "Set up Windows Hello to open your passwords.";
    pub const CODE: &str =
        "It opens the passwords saved on this PC. It can't bring them back on another or an erased PC.";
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
    /// The person does not have the code.
    without: bool,
    /// The key was gone while all was open, and Hello was asked for a new one. Once.
    anew: bool,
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

    /// As when so many are kept that they are not counted yet.
    pub fn is_counting(&mut self, yes: bool) {
        self.works = yes;
    }
}

/// Another computer shows this one, and Hello is at the computer itself.
fn is_far(nova: &Nova) -> bool {
    #[cfg(test)]
    let far = seen(nova).locks.far;
    #[cfg(not(test))]
    let far = nova_first::remote();
    far && !is_open(nova) && !matches!(seen(nova).signed.has_hello(), Has::One | Has::Unfit)
}

/// Why nothing opens now.
pub(super) fn far(nova: &Nova) -> Option<&'static str> {
    (is_far(nova) && seen(nova).locks.code != Some(Code::NoVault)).then_some(REMOTE)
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
        let (counts, empty) = all.looks(&doors);
        let (code, waits) = (all.code(), all.waits_for_code());
        post.send(move |n: &mut Nova| {
            looked(n, counts, code, waits);
            // An import that was cut left the site alone.
            signed::empty(n, empty);
        });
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
    } else {
        signed::was_used(nova);
    }
}

/// The person is back in this window, perhaps from the settings of the system. What the line says is looked at again. And
/// while all is open and nobody has a code, a key that is gone is replaced: later nothing would open them any more.
pub(super) fn in_front(nova: &mut Nova) {
    // Hello itself was in front.
    if seen(nova).signed.asks() {
        return;
    }
    if seen(nova).locks.code.is_some() {
        looks_in(nova);
    }
    if !is_open(nova) || seen(nova).locks.anew || logins(nova).code() != Code::Missing {
        return;
    }
    holds(nova, |n, there| {
        if there == Some(false) && is_open(n) && !std::mem::replace(&mut web(n).locks.anew, true) {
            lock_now(n);
        }
    });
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

const SETS_UP: Way = ("sets-up-hello", said::OPENS, opens_the_page);
const ENTERS: Way = ("enter-code", "Enter recovery code", enters_code);

/// The one thing that there is to say about all of them, and what one can do about it. Nothing where all is well.
fn line(nova: &Nova) -> Option<(String, Vec<Way>)> {
    let (signed, locks) = (&seen(nova).signed, &seen(nova).locks);
    let (Counts { open, locked, stuck }, has) = (locks.counts, signed.has_hello());
    let (open_now, gone) = (is_open(nova), is_gone(nova));
    let stuck = if gone { locked } else { stuck };
    let arent = if open == 1 { "isn't" } else { "aren't" };
    if signed.opened() == Opened::Changed {
        return Some((signed::CHANGED.into(), vec![]));
    }
    if is_far(nova) && (locked > 0 || open > 0) {
        let says = match (locked, open) {
            (_, 0) => REMOTE.into(),
            (0, _) => format!("{NOT_FAR} {} {arent} locked until you're at the computer itself.", many(open)),
            _ => format!("{REMOTE} {} {arent} locked until then.", many(open)),
        };
        return Some((says, vec![]));
    }
    if locked > 0 && has == Has::None && !open_now && !gone {
        return Some((said::SHUT.into(), [SETS_UP].into_iter().chain(locks.waits.then_some(ENTERS)).collect()));
    }
    if stuck > 0 {
        return Some(if locks.waits && !locks.without {
            (said::RESET.into(), vec![ENTERS, ("no-code", "I don't have it", has_none)])
        } else {
            let ways: [Way; 2] = [("import-again", "Import", imports), ("remove-locked", "Remove", removes)];
            let ways = ways.into_iter().chain(locks.waits.then_some(ENTERS)).collect();
            (format!("{} {}", many(stuck), said::RESET_MANY), ways)
        });
    }
    if open > 0 {
        return match has {
            Has::None => Some((said::MISSING.into(), vec![SETS_UP])),
            Has::Unfit => Some((format!("This {} can't lock your saved passwords.", nova_pages::HELLO), vec![])),
            // What is open now locks itself, so nobody has to press for it.
            Has::One | Has::Silent if !open_now => {
                Some((format!("{} {arent} locked yet.", many(open)), vec![("lock-now", "Lock now", lock_now)]))
            }
            Has::One if !locks.works => Some((format!("{} can't be locked.", many(open)), vec![])),
            _ => None,
        };
    }
    (locked > 0 && locks.code == Some(Code::Missing))
        .then(|| (said::NO_CODE.into(), vec![("save-code", "Save recovery code", saves_code as fn(&mut Nova))]))
}

/// They are told what is left without it.
fn has_none(nova: &mut Nova) {
    web(nova).locks.without = true;
    logins(nova).has_no_code();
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
    let quiet = it.is_none() && seen(nova).locks.counts.locked > 0 && seen(nova).locks.code == Some(Code::Saved);
    ui!(retain doc, at =>
        <div>
            if let Some((words, ways)) = it {
                <div class="site-says" role="status">
                    <p class="connected-when">{words}</p>
                    <span class="site-ways">
                        for (id, name, does) in ways.into_iter(), key = id {
                            <button id={id} class="act bare" on:click={press(does)}>{name}</button>
                        }
                    </span>
                </div>
            } else if quiet {
                <div class="site-quiet"><button id="new-code" class="act bare" on:click={press(saves_code)}>"Make a new recovery code"</button></div>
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
    let (counts, was_open) = (seen(nova).locks.counts, is_open(nova));
    nova.yes_or_no(Ask {
        sign: Icon::Key,
        title: format!("Remove {}?", many(if is_gone(nova) { counts.locked } else { counts.stuck })),
        line: "They can't be opened, and you can't undo this.".into(),
        yes: "Remove",
        grave: true,
        // Somebody may have set it up again since this was asked.
        does: Box::new(move |n, yes| {
            holds(n, move |n, there| {
                let (all, doors, post) = (logins(n), kept_doors(n), n.post());
                if !all.is_open() && there != Some(false) {
                    return yes.ends(n, Err(STILL.into()));
                }
                std::thread::spawn(move || {
                    let done = all.gives_up(&doors, was_open).map(drop);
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
        Ok(code) => {
            let had = logins(nova).code() == Code::Saved;
            nova.yes_or_no(shows(code.into_words(), had));
        }
        Err(why) => nova.tell(why),
    }
}

/// `had`: there is one already, and it counts until this one is saved.
fn shows(code: Zeroizing<String>, had: bool) -> Ask {
    let (copied, done) = (code.clone(), code.clone());
    let until = if had { " The one you have works until you save this one." } else { "" };
    Ask {
        sign: Icon::Key,
        title: "Save your recovery code".into(),
        line: format!("{} Keep it somewhere else, because Nova shows it only once.{until}", said::CODE),
        code: Some(code.to_string()),
        aside: Some(("Copy".into(), Rc::new(move |n| copies(n, &copied)))),
        yes: "Save file",
        // They say that they have it. Closed in another way nobody knows.
        no: Some(("Done", Rc::new(move |n| has_code(n, &done)))),
        does: Box::new(move |n, yes| saves_file(n, yes, code, had)),
        ..Ask::default()
    }
}

/// It is no secret for what keeps a list of all that was copied, and not for long.
fn copies(nova: &mut Nova, code: &Zeroizing<String>) {
    nova.copy_data(marked(code));
    nova.tell("Copied. It leaves the clipboard in a minute.");
    let (post, code) = (nova.post(), code.clone());
    std::thread::spawn(move || {
        std::thread::sleep(LEAVES);
        post.send(move |n: &mut Nova| {
            n.system(move |host| {
                if host.clipboard_text().is_some_and(|it| it == *code) {
                    host.set_clipboard(&ClipboardData::default());
                }
            });
        });
    });
}

/// With what tells the lists of Windows and of others, and a Mac's, to leave it out.
pub(super) fn marked(code: &str) -> ClipboardData {
    let marks: &[&str] = if cfg!(windows) {
        &["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"]
    } else if cfg!(target_os = "macos") {
        &["org.nspasteboard.ConcealedType"]
    } else {
        &[]
    };
    let custom = marks.iter().map(|it| ((*it).to_owned(), 0_u32.to_le_bytes().to_vec())).collect();
    ClipboardData { text: Some(code.into()), custom, ..ClipboardData::default() }
}

fn has_code(nova: &mut Nova, code: &str) {
    match logins(nova).code_is_saved(code) {
        Ok(()) => looks(nova),
        Err(why) => nova.tell(why),
    }
}

fn saves_file(nova: &mut Nova, yes: Yes, code: Zeroizing<String>, had: bool) {
    let filters = vec![FileFilter { name: "Text".into(), extensions: vec!["txt".into()] }];
    let dialog = SaveDialog { name: Some("Nova recovery code.txt".into()), filters, ..SaveDialog::default() };
    nova.saves(dialog, move |n, to| {
        // They closed it, and the code is nowhere else.
        let Some(to) = to.into_iter().next() else { return yes.asks(n, shows(code, had)) };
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
                    yes.asks(n, Ask { line, bad: true, ..shows(code, had) });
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
        aside: Some((
            "I don't have it".into(),
            Rc::new(|n| {
                has_none(n);
                n.shut_over();
            }),
        )),
        yes: "Open",
        does: Box::new(|n, yes| {
            if !Logins::is_code(&yes.words) {
                return yes.asks_again(n, asks_code(TYPO));
            }
            // So that the Hello of now opens them from then on. Where there is none the code alone does it, until the computer
            // locks.
            let closed = nova_pages::closings();
            says_hello(n, NOT_OPENED, false, move |n, opened| {
                let done = opened.and_then(|()| logins(n).recovers_since(&yes.words, closed));
                match done {
                    Ok(true) => {
                        looks(n);
                        yes.ends(n, Ok(()));
                    }
                    Ok(false) => yes.asks_again(n, asks_code(OTHER_CODE)),
                    Err(why) => yes.asks_again(n, asks_code(&why)),
                }
            });
        }),
        ..Ask::default()
    }
}

/// What was typed at a site while all was closed, and is another password than the one that is kept.
pub(super) fn asks_lately(nova: &mut Nova) {
    for it in logins(nova).lately() {
        if !signed::asks_it(nova, &it) {
            nova.asks_by_itself(move |n| _ = n.yes_or_no(asks_which(it, None)));
        }
    }
}

type Goes = Box<dyn FnOnce(&mut Nova)>;

/// Which of the two is right. `then`: what waits for either answer.
pub(super) fn asks_which(it: Offer, then: Option<Goes>) -> Ask {
    let site = signed::said_site(&it.origin).to_owned();
    let (no, then) = (it.clone(), Rc::new(Cell::new(then)));
    let after = Rc::clone(&then);
    Ask {
        sign: Icon::Key,
        title: format!("Update the password for {}?", if it.name.is_empty() { &site } else { &it.name }),
        line: format!("You typed another one at {site}."),
        yes: "Update",
        no: Some((
            "Don't update",
            Rc::new(move |n| {
                _ = logins(n).keeps_lately(&no, false);
                if let Some(then) = after.take() {
                    then(n);
                }
            }),
        )),
        does: Box::new(move |n, yes| {
            let done = logins(n).keeps_lately(&it, true);
            looks(n);
            let goes = then.take().filter(|_| done.is_ok());
            yes.ends(n, done);
            if let Some(goes) = goes {
                goes(n);
            }
        }),
        ..Ask::default()
    }
}
