//! A question that the person put aside: it waits as one line over the box until they want it. That is this window's own.
//! Its agent waits on or works on, and nobody else hears of it. It is kept beside the words of the box, as what is filled into a
//! card is, so it is on the disk as well, and goes when its question is over.

use nova_model::parts::{self, Back};
use nova_model::plans::Plan;
use nova_model::{AskId, Body, ItemId, Sent, ThingId, Who};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::chat::Chat;
use crate::{Desk, Show};

/// What is kept of one stands among what is filled into the cards of an answer, as if it were this one of them.
const AT_BOX: usize = 2_000;

/// What can wait over the box of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtBox {
    Asks(AskId),
    /// A card of this answer, and which one of them.
    Card(ItemId, usize),
    /// A plan, as it was when they saw it.
    Plan(Uuid),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    aside: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ticks: Vec<u32>,
    /// This one was put aside once, so it stays over the box until it is answered, or the person writes on past the open one.
    #[serde(skip_serializing_if = "Option::is_none")]
    card: Option<usize>,
    /// The same of a plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    plan: Option<Uuid>,
}

impl AtBox {
    /// Under which name it is kept. There is one plan in a session.
    fn of(self, thing: ThingId) -> ItemId {
        match self {
            Self::Asks(ask) => ItemId(ask.0),
            Self::Card(item, _) => item,
            Self::Plan(_) => ItemId(thing.0),
        }
    }
}

impl Desk {
    /// These wait as a line, or stand there whole again.
    pub fn puts_aside(&mut self, thing: ThingId, all: &[AtBox], aside: bool) {
        for it in all {
            let mut kept = self.at_box(thing, it.of(thing));
            kept.aside = aside;
            match *it {
                AtBox::Asks(_) => {}
                // One that never was a line goes with the next message, as always.
                AtBox::Card(_, nth) => kept.card = kept.card.or(aside.then_some(nth)),
                AtBox::Plan(version) => kept.plan = (aside || kept.plan == Some(version)).then_some(version),
            }
            self.keeps_at_box(thing, it.of(thing), kept);
        }
        self.show(Show::Box(thing));
    }

    pub fn is_put_aside(&self, thing: ThingId, it: AtBox) -> bool {
        let kept = self.at_box(thing, it.of(thing));
        kept.aside
            && match it {
                AtBox::Asks(_) => true,
                AtBox::Card(_, nth) => kept.card == Some(nth),
                AtBox::Plan(version) => kept.plan == Some(version),
            }
    }

    /// This plan was put aside once, and stays at the box as a card does.
    pub(crate) fn keeps_plan(&self, it: &Plan) -> bool {
        self.at_box(it.thing, ItemId(it.thing.0)).plan == Some(it.version())
    }

    /// What is ticked in a question that stands alone, before it is given.
    pub fn ticked(&self, thing: ThingId, ask: AskId) -> Vec<u32> {
        self.at_box(thing, ItemId(ask.0)).ticks
    }

    pub fn ticks(&mut self, thing: ThingId, ask: AskId, ticks: Vec<u32>) {
        let kept = self.at_box(thing, ItemId(ask.0));
        self.keeps_at_box(thing, ItemId(ask.0), Kept { ticks, ..kept });
        self.show(Show::Box(thing));
    }

    fn at_box(&self, thing: ThingId, item: ItemId) -> Kept {
        let is = self.in_cards(thing, item).find(|it| it.0 == AT_BOX);
        is.and_then(|it| serde_json::from_str(it.1).ok()).unwrap_or_default()
    }

    fn keeps_at_box(&mut self, thing: ThingId, item: ItemId, kept: Kept) {
        let is = Some(&kept).filter(|it| **it != Kept::default()).and_then(|it| serde_json::to_string(it).ok());
        self.fills_card(thing, item, AT_BOX, is);
    }

    /// The newest card of an answer that was put aside once and waits still: nobody answered it, its agent did not ask the same
    /// anew, and its session is not settled.
    pub(crate) fn card_aside<'a>(&self, thing: ThingId, chat: &'a Chat) -> Option<(ItemId, usize, &'a str)> {
        self.thing(thing).filter(|it| !it.settled)?;
        let all = self.slips.get(&thing.0).into_iter().flat_map(|it| it.cards.iter().rev());
        let all = all.filter(|it| it.1 == AT_BOX).filter_map(|it| {
            let nth = serde_json::from_str::<Kept>(&it.2).ok()?.card?;
            let item = chat.item(it.0)?;
            let Body::Words { text, done: true } = &item.body else { return None };
            let form = parts::forms(text).nth(nth)?;
            let over = |it: &nova_model::Item| match &it.body {
                Body::Words { text, done: true } => parts::forms(text).any(|it| it.is_anew(&form)),
                Body::Said(said) if matches!(said.by, Who::Me | Who::Person(_)) => {
                    let counts = !said.left_out && said.sent != Sent::TakenBack;
                    counts && Back::read(&said.text).is_some_and(|it| !it.not_now && form.hears(&it))
                }
                _ => false,
            };
            (!chat.after(it.0).any(over)).then_some((item.n, (it.0, nth, &**text)))
        });
        all.max_by_key(|it| it.0).map(|it| it.1)
    }

    /// The person wrote on past a card or a plan that stands open there: from now on it is as any other that they wrote past.
    pub(crate) fn past_open_cards(&mut self, thing: ThingId) {
        let Some(slip) = self.slips.get(&thing.0) else { return };
        let stood = |it: Kept| (it.card.is_some() || it.plan.is_some()) && !it.aside;
        let open = |it: &&(ItemId, usize, String)| it.1 == AT_BOX && serde_json::from_str(&it.2).is_ok_and(stood);
        for item in slip.cards.iter().filter(open).map(|it| it.0).collect::<Vec<_>>() {
            self.fills_card(thing, item, AT_BOX, None);
        }
    }
}
