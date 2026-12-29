//! Something of the Inbox at its own place: the conversation in Gmail, the ticket in Linear, the request on GitHub.

use crate::{
    Desk, Need, Reach, Show, View,
    came::{Id, Of, One},
    notice::About,
    services,
};
use nova_model::{Kind, Profile, brain::AskBrain};

/// What its site is called, and where it is there. Without an address its computer has to say it first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub site: String,
    pub url: Option<String>,
}

fn site_in(url: &str) -> Option<&str> {
    let host = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    Some(host.trim_start_matches("www.")).filter(|it| !it.is_empty())
}

impl Desk {
    fn talk_with(&self, of: About) -> Option<&One> {
        match of {
            About::Talk(id) => self.came().of(id).or_else(|| self.waiting_one(id)),
            About::Need(Need::Decision(card)) => {
                self.came().talks().chain(self.waiting()).find(|it| it.card == Some(card))
            }
            _ => None,
        }
    }

    /// Nothing: it has no place outside of Nova, or nobody can say now where that is.
    pub fn place_outside(&self, of: About) -> Option<Place> {
        let decision = if let About::Need(Need::Decision(id)) = of { self.decision(id) } else { None };
        let talk = self.talk_with(of);
        let url = talk.and_then(|it| it.url.clone()).or_else(|| decision.and_then(|it| it.url.clone()));
        // Only what goes over a line that nobody reads along.
        let url = url.filter(|it| site_in(it).is_some());
        let key = talk.map(|it| &*it.feed).or_else(|| decision.map(|it| &*it.source)).unwrap_or_default();
        let feed = self.came().feed(key).map(|it| it.site.clone()).filter(|it| !it.is_empty());
        let name = || services::by_key(key).map(|it| it.name.to_owned());
        let says = |url: &String| site_in(url).map(str::to_owned);
        if url.is_none() {
            // Letters from before that have no address. Their mailbox knows it.
            let here = |it: &One| self.came_at(it.id.on).is_some_and(|h| self.hosts[h].reach == Reach::Here);
            return feed.filter(|_| talk.is_some_and(here)).map(|site| Place { site, url });
        }
        let site = feed.or_else(name).or_else(|| url.as_ref().and_then(says))?;
        Some(Place { site, url })
    }

    /// In a tab of the browser in front, with the sign-ins of the person. Nothing is marked and nothing is cleared.
    /// False: it has no place there.
    pub fn go_there(&mut self, of: About) -> bool {
        let Some(place) = self.place_outside(of) else { return false };
        match (place.url, self.talk_with(of).map(|it| it.id)) {
            (Some(url), _) => self.shows_site(of, &url),
            (None, Some(id)) => _ = self.ask_came(id.on, Of::Place(of), AskBrain::Place(id.n)),
            (None, None) => return false,
        }
        true
    }

    fn shows_site(&mut self, of: About, url: &str) {
        let title = self.talk_with(of).map(|it| it.title.clone()).filter(|it| !it.trim().is_empty());
        let title = title.unwrap_or_else(|| site_in(url).unwrap_or_default().to_owned());
        let page = Kind::Page { url: url.into(), profile: Profile::Mine };
        let from = self.nova().unwrap_or(nova_model::ThingId(uuid::Uuid::nil()));
        self.page_as_tab(from, page, &title);
        if let Some(thing) = self.front().thing() {
            self.show(Show::Bound(thing));
        }
    }

    /// Its computer said where it is. Nothing: nobody knows, so it is read here.
    pub(crate) fn place_came(&mut self, of: About, url: Option<String>) {
        // Whoever went on somewhere else meanwhile is not led away from there.
        let stays = self.front() != View::Control;
        match url.filter(|it| site_in(it).is_some()) {
            Some(url) => {
                let stands = stays.then(|| self.opens_in_a_tab(false));
                self.shows_site(of, &url);
                if let Some(stands) = stands {
                    self.opened_in_a_tab(stands);
                }
            }
            None if stays => {}
            None => self.show(Show::Reads(of)),
        }
    }

    /// All letters of it, also those that lie only in its mailbox.
    pub(crate) fn completes(&mut self, id: Id) {
        if self.came().of(id).is_some_and(|it| it.kind == nova_model::brain::Kind::Mail) {
            self.ask_came(id.on, Of::Whole, AskBrain::Whole(id.n));
        }
    }
}
