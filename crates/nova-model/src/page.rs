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
    /// The site where it stopped, because the person is signed in there and did not say yet whether this thread may use
    /// that. Without a text nothing was done at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed: Option<String>,
    /// The person's extensions are on in every page with their sign-ins, so they would be there too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extended: bool,
    /// The setting that it changed, or that waits for a press.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<crate::tools::Set>,
    /// What it did on a drawing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drew: Option<crate::tools::Drew>,
}

/// What the person says to a thread that comes to a site where they are signed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiteMay {
    /// Every agent, from now on.
    Always,
    /// This one, until Nova is closed.
    Once,
    No,
}

/// What Nova asks before an agent works with a sign-in of the person, and its three answers in the order of `SiteMay`.
pub const SITE_MAY: [&str; 3] = ["Always, for every agent", "This time", "No"];

pub fn site_may(site: &str) -> String {
    format!("Use your sign-in on {site}?")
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
