//! A tab goes from one window of the person into another, with what they typed there and what is still on its way. Each
//! window has a desk of its own, and an act has its own number, so one that both send is done once.

use nova_model::{HostId, Item, Ms, Since, ThingId};
use uuid::Uuid;

use crate::acts::Slip;
use crate::chat::Chat;
use crate::places::{Onto, Tab, TabId, View};
use crate::{Desk, Hold, Out, Strip};

/// What is on its way between two windows.
#[derive(Clone, Debug, Default)]
pub struct Moved {
    tab: Option<Tab>,
    slips: Vec<(Uuid, Option<HostId>, Option<String>, Slip)>,
    watches: Vec<(ThingId, bool)>,
    /// What was said, so that it stands there in the first picture.
    talks: Vec<(ThingId, Option<Since>, Vec<Item>)>,
}

impl Moved {
    /// What stands in the tab.
    pub fn things(&self) -> Vec<ThingId> {
        self.tab.iter().flat_map(Tab::views).filter_map(View::thing).collect()
    }
}

impl Desk {
    /// Takes this tab out, so that `land` puts it down in another window. A window never stands without a tab. The page of
    /// a sign-in stays where one pressed: only that window has it.
    pub fn lift(&mut self, id: TabId) -> Option<Moved> {
        if self.places.tab(id)?.views().iter().any(|it| matches!(it, View::Allow(_))) {
            return None;
        }
        let tab = self.places.lift(id)?;
        let all: Vec<ThingId> = tab.views().into_iter().filter_map(View::thing).collect();
        let slips = all.iter().filter_map(|it| self.lifts_slip(*it)).collect();
        let watches = all.iter().filter_map(|it| Some((*it, *self.places.watches.get(it)?))).collect();
        let talks =
            all.iter().filter_map(|it| self.chat(*it)?.gives().map(|(since, items)| (*it, since, items))).collect();
        if self.places.tabs.is_empty() {
            self.new_tab(Strip::Agent);
        }
        self.stale = true;
        Some(Moved { tab: Some(tab), slips, watches, talks })
    }

    /// All words that were typed here and all that did not go out yet, when this window closes for good.
    pub fn lift_words(&mut self) -> Moved {
        let all: Vec<_> = self.slips.keys().copied().collect();
        Moved { slips: all.into_iter().filter_map(|it| self.lifts_slip(ThingId(it))).collect(), ..Moved::default() }
    }

    /// The words in the files of a window that is gone, and those of its files that nobody can read.
    pub fn words_of(kept: Vec<(String, Vec<u8>)>, now: Ms, luck: [u8; 16]) -> (Moved, Vec<(String, Vec<u8>)>) {
        let mut desk = Self::open(kept, now, luck);
        let unread = desk.take().into_iter().filter_map(|it| match it {
            Out::Keep { name, bytes: Some(bytes), .. } if name.starts_with("unread-") => Some((name, bytes)),
            _ => None,
        });
        let unread = unread.collect();
        (desk.lift_words(), unread)
    }

    /// What was typed there goes along, and the box here is empty.
    fn lifts_slip(&mut self, thing: ThingId) -> Option<(Uuid, Option<HostId>, Option<String>, Slip)> {
        let slip = self.slips.get(&thing.0).filter(|it| {
            !it.is_empty() || !it.cards.is_empty() || it.waits_to_go() || it.acts.iter().any(|a| !a.done)
        })?;
        let host = self.hosts.get(slip.h);
        let (host, road) = (host.and_then(|it| it.id), host.and_then(|it| it.road.clone()));
        // How a box stands to what its computer keeps is this window's own.
        let goes = Slip { known: Default::default(), ..slip.clone() };
        if !slip.is_empty() {
            self.typed(thing, "");
            let slip = self.slip(thing);
            *slip = Slip {
                known: std::mem::take(&mut slip.known),
                acts: std::mem::take(&mut slip.acts),
                h: slip.h,
                ..Slip::default()
            };
        }
        self.slip(thing).cards.clear();
        self.keep_slip(thing.0, false);
        Some((thing.0, host, road, goes))
    }

    /// The same before this tab or behind all, as far as sessions and pages keep their sides.
    pub fn land_before(&mut self, it: Moved, before: Option<TabId>) {
        let had: Vec<_> = self.places.tabs.iter().map(|it| it.id).collect();
        self.land(it);
        if let Some(id) = self.places.now.filter(|id| !had.contains(id)) {
            self.put_down(Hold::Tab(id), Onto::Strip(before));
        }
    }

    /// The tab stands in front here, without what this window has open already. A tab in which nothing is goes for it.
    pub fn land(&mut self, it: Moved) {
        for (thing, on) in it.watches {
            self.places.watches.insert(thing, on);
        }
        if let Some(tab) = it.tab {
            let blank: Vec<_> = self.places.tabs.iter().filter(|it| self.is_blank(it)).map(|it| it.id).collect();
            self.places.land(tab);
            blank.into_iter().for_each(|id| self.places.close(id, None));
        }
        for (thing, since, items) in it.talks {
            // What this window has itself is as new.
            if self.chat(thing).is_none() {
                let mut chat = Chat::new(thing, self.is_nova(thing));
                chat.since = since;
                chat.begin(items);
                self.chats.push(chat);
                self.retype(thing);
                self.show(crate::Show::Chat(thing));
            }
        }
        for (about, host, road, mut came) in it.slips {
            let h = self.host_of(about).unwrap_or_else(|| self.host_at(host, road));
            self.seq = came.acts.iter().map(|it| it.seq).fold(self.seq, u64::max);
            self.acts.extend(came.acts.iter().map(|it| (it.id, about)));
            let slip = self.slips.entry(about).or_insert_with(|| Slip { h, ..Slip::default() });
            // The hand was last at those that come.
            let mut cards = std::mem::take(&mut came.cards);
            let here = std::mem::take(&mut slip.cards).into_iter();
            cards.extend(here.filter(|it| !cards.iter().any(|new| (new.0, new.1) == (it.0, it.1))).collect::<Vec<_>>());
            let known = slip.acts.iter().map(|it| it.id).collect::<Vec<_>>();
            slip.acts.extend(came.acts.iter().filter(|it| !known.contains(&it.id)).cloned());
            if slip.is_empty() {
                *slip = Slip {
                    known: std::mem::take(&mut slip.known),
                    acts: std::mem::take(&mut slip.acts),
                    h: slip.h,
                    ..came
                };
            } else if !came.is_empty()
                && !(slip.text.contains(came.text.trim()) && came.files.iter().all(|it| slip.files.contains(it)))
            {
                // Nothing that was typed is lost: both stand there. But for what came before Nova was cut off, and comes again.
                let words = [slip.text.trim_end(), came.text.trim()].into_iter().filter(|it| !it.is_empty());
                slip.text = words.collect::<Vec<_>>().join("\n\n");
                slip.files.extend(came.files);
                slip.there.extend(came.there);
                slip.named.extend(came.named);
                slip.notes.extend(came.notes);
            }
            slip.cards = cards;
            // At once: they go from the disk of the other window only when they are on this one.
            self.keep_slip(about, true);
            self.overlay(about);
            self.show(crate::Show::Box(ThingId(about)));
        }
        self.stale = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HERE, taste};

    fn window(luck: u8) -> Desk {
        let mut desk = Desk::open([], 1_000, [luck; 16]);
        desk.link(HERE);
        desk
    }

    #[test]
    fn the_tab_of_a_sign_in_stays_in_the_window_where_one_pressed() {
        let mut one = window(1);
        let id = nova_model::ServerId::new();
        one.opens_allow(id);
        let tab = one.tab().unwrap().id;
        assert!(one.lift(tab).is_none());
        assert_eq!(one.front(), View::Allow(id));
    }

    /// Nova was cut off when they were written here and lay there still.
    #[test]
    fn words_that_come_twice_stand_there_once() {
        let (mut one, mut other) = (window(1), window(2));
        let thing = one.new_tab(Strip::Agent);
        one.typed(thing, "Half a thought");
        let words = one.lift_words();
        other.new_tab(Strip::Agent);
        (0..2).for_each(|_| other.land(words.clone()));
        assert_eq!(other.paper(thing).text, "Half a thought");
        let at_once = |it: &Out| matches!(it, Out::Keep { name, bytes: Some(_), now: true } if *name == format!("slip-{}", thing.0));
        assert!(other.take().iter().any(at_once), "and at once");
    }

    #[test]
    fn a_tab_lands_in_another_window_with_its_words_and_leaves_none_behind() {
        let (mut one, mut other) = (window(1), window(2));
        let stays = one.new_tab(Strip::Agent);
        one.typed(stays, "Another one");
        let goes = one.new_tab(Strip::Agent);
        one.typed(goes, "Half a thought");
        one.take();
        other.new_tab(Strip::Agent);
        // One on an empty folder writes down once what is set.
        other.take();
        let id = one.places.now.unwrap();
        let moved = one.lift(id).unwrap();
        assert_eq!(one.paper(goes).text, "");
        assert_eq!(one.in_tabs(), [View::New(stays)]);
        assert!(one.places.closed().next().is_none(), "it was not closed");
        other.land(moved);
        assert_eq!(other.in_tabs(), [View::New(goes)], "the empty tab went for it");
        assert_eq!((other.front(), other.paper(goes).text), (View::New(goes), "Half a thought"));
        // Each says so to its own disk, and both files can be read again.
        for (desk, words) in [(&mut one, false), (&mut other, true)] {
            let all: Vec<_> = desk.take();
            let slip = all.iter().rev().find_map(|it| match it {
                Out::Keep { name, bytes, .. } if *name == format!("slip-{}", goes.0) => Some(bytes.is_some()),
                _ => None,
            });
            assert_eq!(slip, Some(words));
            assert!(!all.iter().any(|it| matches!(it, Out::Keep { name, .. } if name == taste::PIECE && words)));
            assert!(desk.places.clone().check().is_some());
        }
    }

    #[test]
    fn a_window_never_stands_without_a_tab_and_what_is_open_there_is_not_opened_twice() {
        let (mut one, mut other) = (window(1), window(2));
        one.go(View::Usage);
        other.go(View::Usage);
        let moved = one.lift(one.places.now.unwrap()).unwrap();
        assert_eq!(one.places.tabs.len(), 1);
        other.land(moved);
        assert_eq!(other.in_tabs().iter().filter(|it| **it == View::Usage).count(), 1);
        assert!(one.lift(99).is_none());
    }

    /// As Usage: looked at from an empty tab, which is still there afterwards.
    #[test]
    fn the_connections_have_one_tab_and_an_empty_one_waits_beside_it() {
        let mut one = window(1);
        let empty = one.new_tab(Strip::Agent);
        one.go(View::Connections);
        one.go(View::New(empty));
        one.go(View::Connections);
        assert_eq!(one.front(), View::Connections);
        assert_eq!(one.in_tabs(), [View::New(empty), View::Connections]);
        assert_eq!(one.look(View::Connections).name, "Connections");
    }

    /// It lies beside the words of the box, so it goes where these go. The hand was last at what comes.
    #[test]
    fn what_is_filled_into_a_card_goes_along_with_its_tab() {
        let (mut one, mut other) = (window(1), window(2));
        let thing = one.new_tab(Strip::Agent);
        let (item, more) = (nova_model::ItemId::new(), nova_model::ItemId::new());
        one.fills_card(thing, item, 0, Some("mine".into()));
        other.fills_card(thing, item, 0, Some("older".into()));
        other.fills_card(thing, more, 1, Some("its own".into()));
        other.land(one.lift(one.places.now.unwrap()).unwrap());
        assert_eq!(other.in_cards(thing, item).collect::<Vec<_>>(), [(0, "mine")]);
        assert_eq!(other.in_cards(thing, more).collect::<Vec<_>>(), [(1, "its own")]);
        assert_eq!(one.in_cards(thing, item).count(), 0);
        assert_eq!(other.paper(thing).text, "", "and it is nothing that stands in the box");
        other.fills_card(thing, item, 0, None);
        assert_eq!(other.in_cards(thing, item).count(), 0);
    }

    #[test]
    fn words_of_a_window_that_closes_stand_under_those_that_are_there() {
        let (mut one, mut other) = (window(1), window(2));
        let thing = one.new_tab(Strip::Agent);
        one.typed(thing, "Under it");
        other.typed(thing, "Here");
        other.land(one.lift_words());
        assert_eq!(other.paper(thing).text, "Here\n\nUnder it");
        assert!(one.lift_words().slips.is_empty(), "once");
    }
}
