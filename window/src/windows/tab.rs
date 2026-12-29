//! A tab of the person's own Chrome. They press Nova's button there, and it is lent to the talk that is open here. Chrome
//! lets no program put an extension in, so the first time they do that by hand, and Nova says how.

use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use nova_chrome::{Door, Tab, What};
use nova_model::{Kind, PageAnswer, ThingId, WindowWant};
use nova_pages::{Ask, End, Want};
use nova_windows::{Holder, LentId, News};
use stencil_ui::{Document, NodeId, ui};
use uuid::Uuid;

use super::{At, One, choose, hears, lending, lent_now, seen};
use crate::left::change::guest;
use crate::nova::{Nova, Post};
use crate::press::press;
use crate::reach;
use crate::start::Icon;

const CHROME: &str = "Chrome";
const NOWHERE: &str = "Open the talk that is to use the tab, then press Nova's button in Chrome again.";
const GUEST: &str = "This talk is somebody else's, so your tab is not lent there. Open one of yours and press again.";

#[derive(Default)]
pub struct Chrome {
    /// None in a Nova that is only tried: Chrome knows one.
    pub(super) own: Option<Own>,
    door: Option<Door>,
    /// The folder to load, right after it was made.
    made: Option<PathBuf>,
}

/// What Chrome is told.
#[derive(Clone)]
pub(super) struct Own {
    /// Where Nova keeps its work.
    folder: PathBuf,
    /// What it is to start, and by which name the extension asks for that.
    program: PathBuf,
    name: String,
}

#[cfg(not(feature = "harness"))]
fn own(_: &Nova) -> Option<Own> {
    let here = crate::setup::here().filter(|_| !nova_setup::Places::is_try())?;
    Some(Own { folder: here.data(), program: here.program(), name: nova_chrome::NAME.into() })
}

/// A window that only a program drives is known to the browser of a test, by a name of its own, and never to the Chrome of
/// the person.
#[cfg(feature = "harness")]
fn own(nova: &Nova) -> Option<Own> {
    let name = std::env::var("NOVA_CHROME").ok().filter(|it| it != nova_chrome::NAME)?;
    Some(Own { folder: nova.data.clone(), program: std::env::current_exe().ok()?, name })
}

impl Own {
    /// Gives the folder to load. A test of the window writes nothing anywhere.
    fn tell(&self) -> io::Result<PathBuf> {
        if cfg!(test) {
            return Ok(self.folder.join("chrome").join("extension"));
        }
        nova_chrome::introduce(&self.folder, &self.program, &self.name)
    }

    fn door(&self, post: Post) -> io::Result<Door> {
        Door::open(&self.folder, move |number, what| post.send(move |nova| said(nova, number, what)))
    }
}

/// The window opens. With every version the program lies somewhere else and the extension may be another one, so a Chrome
/// that knows Nova is told anew. Beside the window, because it writes.
pub fn knows(nova: &mut Nova) {
    let Some(own) = own(nova) else { return };
    lending(nova).chrome.own = Some(own.clone());
    let post = nova.post();
    std::thread::spawn(move || {
        if !nova_chrome::is_known(&own.name) || own.tell().is_err() {
            return;
        }
        if let Ok(door) = own.door(post.clone()) {
            post.send(|nova| lending(nova).chrome.door = Some(door));
        }
    });
}

/// Chrome started this program: it carries words between the extension and the window until one of them is gone.
pub fn carry() -> ExitCode {
    let folder = crate::setup::data().or_else(|| crate::start::folder(&[]));
    #[cfg(feature = "harness")]
    let folder = std::env::var_os("NOVA_CHROME_FOLDER").map(PathBuf::from).or(folder);
    folder.map_or(ExitCode::FAILURE, |folder| nova_chrome::program(&folder))
}

/// Nova goes from this computer. One that was only tried was never known to Chrome.
pub fn forget() {
    if cfg!(not(any(test, feature = "harness"))) && !nova_setup::Places::is_try() {
        let _ = nova_chrome::forget(nova_chrome::NAME);
    }
}

fn make(nova: &mut Nova) {
    let Some(own) = seen(nova).chrome.own.clone() else { return };
    let (post, first) = (nova.post(), seen(nova).chrome.door.is_none());
    let made = own.tell().and_then(|folder| Ok((folder, first.then(|| own.door(post)).transpose()?)));
    match made {
        Ok((folder, door)) => {
            let chrome = &mut lending(nova).chrome;
            chrome.made = Some(folder);
            chrome.door = door.or(chrome.door.take());
        }
        Err(why) => nova.tell(format!("Chrome could not be told about Nova: {why}")),
    }
}

/// What comes from Chrome.
pub(super) fn said(nova: &mut Nova, number: u64, what: What) {
    match what {
        What::Lent(tab) => lent(nova, number, tab),
        What::News(news) => {
            let its = |it: &&One| matches!(it.at, At::Tab(_, n) if n == number);
            if let (Some(id), Some(news)) = (seen(nova).lent.iter().find(its).map(|it| it.id), as_window(news)) {
                hears(nova, id, news);
            }
        }
    }
}

/// What a tab says, as a window says it.
fn as_window(news: nova_pages::News) -> Option<News> {
    use nova_pages::{Holder as Has, News as Says};
    Some(match news {
        Says::Title(name) if !name.trim().is_empty() => News::Name(name),
        Says::Held(Has::Nobody) => News::Held(Holder::Nobody),
        Says::Held(Has::Agent(by)) => News::Held(Holder::Agent(by)),
        Says::Held(Has::Person) => News::Held(Holder::Person),
        Says::YourTurn { words, .. } => News::YourTurn(words),
        Says::Failed(why) => News::Gone(why),
        _ => return None,
    })
}

/// The talk that the person has before them: Nova's when that lies over the window, else the one in front or the one that
/// what is in front belongs to.
fn in_front(nova: &Nova) -> Option<ThingId> {
    if let Some(it) = nova.desk.nova().filter(|_| nova.is_open(reach::NAME)) {
        return Some(it);
    }
    let talks = |thing: &ThingId| nova.desk.thing(*thing).is_none_or(|t| matches!(t.kind, Kind::Thread { .. }));
    let main = nova.desk.tab().and_then(|tab| tab.parent().thing());
    nova.desk.front().thing().filter(talks).or_else(|| main.filter(talks))
}

/// It goes to the thread that one chooses for, or else to the one that is open.
fn lent(nova: &mut Nova, number: u64, tab: Tab) {
    let chosen = nova.is_open(choose::NAME).then(|| lending(nova).choice.take()).flatten();
    let (to, ask) = match &chosen {
        Some(it) => (Some(it.to), it.ask),
        None => (in_front(nova), None),
    };
    if chosen.is_some() {
        nova.shut();
    }
    let no = match to {
        Some(to) if guest(nova, to) => GUEST,
        Some(to) => {
            lending(nova).chrome.made = None;
            let one = One::new(LentId(Uuid::new_v4()), to, At::Tab(tab, number), "a tab", CHROME);
            return lent_now(nova, one, ask);
        }
        None => NOWHERE,
    };
    tab.end();
    nova.tell(no);
}

pub(super) fn ask(
    tab: &Tab,
    by: ThingId,
    want: WindowWant,
    limit: Duration,
    done: impl FnOnce(PageAnswer) + Send + 'static,
) -> Option<u64> {
    let want = match want {
        WindowWant::Look => Want::Look { all: false, picture: true },
        WindowWant::Run { program } => Want::Run { program, folder: None },
    };
    tab.ask_run(Ask { by: by.0, want, limit }, move |answer| {
        done(PageAnswer {
            ok: answer.end == End::Done,
            text: answer.text,
            pictures: answer.pictures,
            seen: answer.seen,
            ..Default::default()
        });
    })
}

/// A Mac hides the Library, where the folder lies, from who looks for it.
const LOAD: &str = if cfg!(target_os = "macos") {
    "Press Load unpacked there, then Cmd Shift G, and paste this folder:"
} else {
    "Press Load unpacked there and choose this folder:"
};

/// At the foot of the sheet that lends a window.
pub(super) fn offer(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let it = &seen(nova).chrome;
    let folder = it.made.as_ref().map(|it| it.display().to_string());
    let more = match (&folder, &it.door) {
        (Some(_), _) => "Three steps, once.",
        (None, None) => "Chrome needs a small extension for it, once.",
        // Chrome does not tell whether the extension is there.
        (None, Some(_)) => "Press Nova's button in Chrome, on the tab you want to lend.",
    };
    let does = if it.door.is_none() { "Set it up" } else { "Show me how" };
    ui!(retain doc, at =>
        <div class="lend-foot">
            if it.own.is_some() {
                <section class="lend-tab" aria-label="A tab of Chrome">
                    <i:globe/>
                    <div class="lend-tab-says"><p class="lend-tab-name">"A tab of Chrome"</p><p>{more}</p></div>
                    if let Some(folder) = &folder {
                        <button id="copy-folder" class="act" on:click={{
                            let folder = folder.clone();
                            press(move |n| copy(n, folder.clone()))
                        }}>"Copy the folder"</button>
                    } else {
                        <button id="lend-tab" class="act" on:click={press(make)}>{does}</button>
                    }
                </section>
                if let Some(folder) = &folder {
                    <ol class="lend-steps">
                        <li>"Open chrome://extensions in Chrome and switch on Developer mode."</li>
                        <li>{LOAD}<span class="lend-folder">{folder}</span></li>
                        <li>"On the tab you want to lend, press Nova's button. Chrome keeps it behind the puzzle piece."</li>
                    </ol>
                }
            }
        </div>
    )
}

fn copy(nova: &mut Nova, folder: String) {
    nova.copy(folder);
    nova.tell("Copied.");
}

#[cfg(test)]
impl Chrome {
    /// A Nova that Chrome may know, though a test tells nobody.
    pub fn of(folder: PathBuf) -> Self {
        let own = Own { folder, program: "nova".into(), name: "work.nova.test".into() };
        Self { own: Some(own), ..Self::default() }
    }
}
