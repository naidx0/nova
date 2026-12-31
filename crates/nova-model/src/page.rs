//! An agent's hand on a page. Pages live in a window, so the host passes the call on to the window that has the page.

use crate::ThingId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What an agent wants of a page. The window that has the page alive answers with `Up::Paged` and the same `id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageAsk {
    pub id: Uuid,
    pub page: ThingId,
    /// The thread that asks.
    pub by: ThingId,
    /// In milliseconds. After it the window answers with what there is.
    pub limit: u32,
    pub want: PageWant,
    /// A page of the person: where it was when they gave it (`place_of`). It is read there and nowhere else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<String>,
    /// This thread may have the sign-ins of the person at all. Where others are at the table and where nobody sits it may not,
    /// whatever the person lets agents do. An older engine does not say it, and then nobody has them.
    #[serde(default)]
    pub person: bool,
    /// Nobody sits at this thread, a run of a routine, and the page may have the sign-ins of the person all the same. It stops
    /// before a press that is not known to be harmless. Beside this `person` is false, so an older window gives it none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alone: Option<Alone>,
}

/// What the person allowed to one that works by itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alone {
    /// The sites where it presses anything.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub always: Vec<String>,
    /// This one press, one time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once: Option<PagePress>,
}

/// A press before which it stopped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PagePress {
    pub site: String,
    /// As the person reads it: `Press "Send"`. Its name is the page's, so it is no word of Nova's.
    pub what: String,
}

/// To an agent that wants to read on where the person went after they gave it the page.
pub const WENT_ON: &str = "The person went somewhere else in this page since they gave it to you. You may read it only \
                           where it was then. If you need what is there now, ask them to name the page again with @.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageWant {
    /// The page as short text: what is in sight.
    Look,
    Run {
        program: String,
        /// Files that go into the page come only from below it.
        folder: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageAnswer {
    /// False when it came to no good end; the text says why.
    pub ok: bool,
    /// For the agent.
    pub text: String,
    /// PNG in base64.
    pub pictures: Vec<String>,
    /// What the page or program looked like, for the talk and not for the model: PNG or JPEG in base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
    /// Whether one signs in on what a picture shows. `None`: nobody looked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<bool>,
    /// The site where it stopped, because the person is signed in there and did not say yet whether this thread may use
    /// that. Without a text nothing was done at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed: Option<String>,
    /// The sites where it was in the person's own account.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accounts: Vec<String>,
    /// What it pressed that nobody takes back, by Nova's own words for it, `delete` or `pay`, and the site where that was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grave: Vec<(String, String)>,
    /// Nobody sits there, so it stopped before this, which was not done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<PagePress>,
    /// It used `Alone::once`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pressed: bool,
    /// The person's extensions are on in every page with their sign-ins, so they would be there too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extended: bool,
    /// The setting that it changed, or that waits for a press.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<crate::tools::Set>,
    /// What it did on a drawing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drew: Option<crate::tools::Drew>,
    /// The pages of the web that it read there, in their order. An older window does not say it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read: Vec<crate::sources::Seen>,
}

/// What the person says to a thread that comes to a site where they are signed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiteMay {
    /// Every agent on every site, from now on. It travels as `Always` with a word beside it: see `Down::PageMay`.
    #[serde(skip)]
    Everywhere,
    /// Every agent on this site, from now on.
    Always,
    /// This one, until Nova is closed.
    Once,
    No,
}

/// What Nova asks when an agent comes to the first site where the person is signed in, and the answers.
pub const SIGN_INS: &str = "Let agents use your sign-ins?";
pub const SITE_MAY: [&str; 3] = ["Everywhere", "This site", "No"];
/// The person pressed for this agent at its page, while it asked: neither for all agents nor for good. No answer in the talk
/// says this.
pub const JUST_THIS: &str = "This agent, this time";

/// To a press before which a run of a routine stopped.
pub const PRESS_MAY: [&str; 3] = ["Once", "Always on this site", "No"];

/// The line under it. `extended`: their extensions would be there, too.
pub fn site_may(site: &str, extended: bool) -> String {
    format!("You are signed in on {site}{}.", if extended { ", with your extensions" } else { "" })
}

/// The person has a page, and whoever works there waits for them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Yours {
    pub page: ThingId,
    /// The thread that waits.
    pub by: ThingId,
    /// Why only the person can go on. Nothing: they took it themselves.
    pub turn: Option<String>,
}
