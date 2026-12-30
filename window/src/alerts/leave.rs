//! Whether the system lets Nova send messages. A Mac asks the person that once and never again, so it is asked only while
//! they are in Nova and see why, and never from behind the program they work in.

use nova_windows::Messages;
use stencil_ui::{Document, NodeId, ui};

use crate::nova::Nova;
use crate::press::press;

#[cfg(target_os = "macos")]
const NO: (&str, &str) = ("Your Mac does not let Nova send messages.", "Open System Settings");
#[cfg(not(target_os = "macos"))]
const NO: (&str, &str) = ("Windows does not let Nova send messages.", "Open Settings");

pub struct Leave {
    /// Nothing: the system has not answered yet.
    is: Option<Messages>,
    /// Once is enough, whatever comes of it.
    asked: bool,
    #[cfg(test)]
    pub pretend: Messages,
    /// How often the system was asked to ask, and its settings were opened.
    #[cfg(test)]
    pub did: (usize, usize),
}

impl Default for Leave {
    fn default() -> Self {
        Self {
            is: cfg!(any(test, feature = "harness")).then_some(Messages::Free),
            asked: false,
            #[cfg(test)]
            pretend: Messages::Free,
            #[cfg(test)]
            did: (0, 0),
        }
    }
}

/// A message may go out now. While nobody was asked none does: the system would ask right then.
pub fn may(nova: &Nova) -> bool {
    matches!(nova.see::<Leave>().is, Some(Messages::Free | Messages::Yes))
}

fn is(nova: &mut Nova, now: Messages) {
    if nova.see::<Leave>().is != Some(now) {
        nova.my::<Leave>().is = Some(now);
        nova.changed(nova_desk::Show::Control);
    }
}

/// How it stands, without a question to the person. When Nova starts, and when they come back to it: they may have been in
/// the settings of the system.
pub fn looks(nova: &mut Nova) {
    #[cfg(test)]
    {
        let now = nova.see::<Leave>().pretend;
        is(nova, now);
    }
    // A window that a program drives asks a Mac nothing.
    #[cfg(all(feature = "harness", not(test)))]
    is(nova, Messages::Free);
    #[cfg(not(any(test, feature = "harness")))]
    {
        let post = nova.post();
        std::thread::spawn(move || nova_windows::messages(ID, move |now| post.send(move |n| is(n, now))));
    }
}

/// The name of Nova for the system, as `start` gives it.
#[cfg(not(any(test, feature = "harness")))]
const ID: &str = "app.trysequence.nova.window";

/// The person is here and wants to be told, so the system may ask them now.
pub fn asks(nova: &mut Nova) {
    let it = nova.see::<Leave>();
    if it.is != Some(Messages::NotAsked) || it.asked || !nova.desk.focused() || !nova.desk.calls() {
        return;
    }
    nova.quiet::<Leave>().asked = true;
    #[cfg(test)]
    {
        nova.quiet::<Leave>().did.0 += 1;
    }
    #[cfg(not(any(test, feature = "harness")))]
    {
        let post = nova.post();
        nova_windows::asks_for_messages(ID, move |now| post.send(move |n| is(n, now)));
    }
}

fn opens(nova: &mut Nova) {
    #[cfg(test)]
    {
        nova.quiet::<Leave>().did.1 += 1;
    }
    #[cfg(not(any(test, feature = "harness")))]
    nova.system(|host| _ = host.open_url(&nova_windows::page_of_messages(ID)));
    #[cfg(all(feature = "harness", not(test)))]
    let _ = nova;
}

/// Under the switch that is on, when the system refuses. `within` keeps the names of two apart.
pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, within: &str) -> NodeId {
    let no = nova.desk.calls() && nova.see::<Leave>().is == Some(Messages::Off);
    ui!(retain doc, at =>
        <div>
            if no {
                <div class="settings-line"><span role="status" class="settings-about">{NO.0}</span>
                    <button id={format!("{within}calls-allow")} class="act" on:click={press(opens)}>{NO.1}</button>
                </div>
            }
        </div>
    )
}
