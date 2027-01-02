//! Several things that an agent asks at once: one card with all of its questions, and what it guessed filled in. One of them is
//! open at a time. Answered, it closes into its line, the next one opens in the same movement, and the card stays as high as it
//! is. What is sent are words that the agent reads as facts. The card, the bubble and every other window read them again
//! (`nova_model::parts::Back`), so nothing else has to know what was answered.

use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;

use chrono::{Datelike, Days, Duration, Local, NaiveDate};
use nova_desk::{AtBox, CameBack, Part, RowId, Show, words};
use nova_model::parts::{self, Back, Field, Form, How, Line, Number, One, Question, Told};
use nova_model::rooms::May;
use nova_model::{Answer, AskId, Body, ItemId, Sent, ThingId, Who, own_name};
use serde::{Deserialize, Serialize};
use stencil_ui::gfx::Vec2;
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, Key, NodeId, PointerButton, ScrollBehavior, ScrollBlock, Sheet, sheet, ui};

use super::amount::{self, bare};
use super::picks::within;
use crate::glide::{self, SLIDES};
use crate::helpers;
use crate::marks;
use crate::nova::Nova;
use crate::press::{self, drawn_in, hand, made_in, soon, taken};
use crate::rove;
use crate::start::Icon;
use crate::talk::{self, aside, one_file};

pub const SHEET: Sheet = sheet!("card.css");

pub const LANG: &str = parts::ASKS;

/// The cell of `icons/own`, for a line around it.
const CELL: &str = "M7.232 0.603A1.536 1.536 0 0 1 8.768 0.603L14.022 3.637A1.536 1.536 0 0 1 14.790 4.967L14.790 11.033A1.536 1.536 0 0 1 14.022 12.363L8.768 15.397A1.536 1.536 0 0 1 7.232 15.397L1.978 12.363A1.536 1.536 0 0 1 1.210 11.033L1.210 4.967A1.536 1.536 0 0 1 1.978 3.637Z";
const SEND: &str = "[data-does=send-card]";
const OPEN: &str = ".ask-body.is-open";
/// So many letters stand beside the name of a choice. More of them are a sentence, and that stands under it.
const NOTE: usize = 24;
/// A press comes so soon after what it was meant for has gone, in milliseconds.
const TWICE: f64 = 350.0;

/// Whose talk it stands in, in which answer, and which card of that it is.
type Place = (ThingId, RowId, usize);

/// What the person did with a card so far. The desk keeps it beside the words of the box, for when Nova starts again.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Held {
    /// The question that is open, by its number.
    open: usize,
    /// What they gave to each, as they typed it. None: nobody touched it, so it is as its agent guessed.
    given: Vec<Option<Vec<String>>>,
    /// Of these nothing is sent. What was given to one stays, for who opens it again.
    skipped: BTreeSet<usize>,
    /// They put it away, or opened it again after that.
    away: Option<bool>,
    /// The desk wrote this down: what was given to it, taken back while nobody drew it.
    #[serde(skip_serializing_if = "Option::is_none")]
    came: Option<CameBack>,
    /// The Monday in sight, when that is not the week of the day that is chosen.
    #[serde(skip)]
    week: Option<NaiveDate>,
    /// The keyboard is in it.
    #[serde(skip)]
    keys: Option<Keys>,
}

/// Which of the controls of the open question has the keyboard, and how many letters stand before the caret.
#[derive(Clone, Copy)]
struct Keys(Option<usize>, Option<usize>);

/// At the root. A row that is scrolled away is gone, and each line that comes draws its answer anew.
#[derive(Default)]
struct Kept {
    all: HashMap<Place, Held>,
    /// What was given to the questions that this talk waits with, and which these were.
    asks: HashMap<ThingId, (Vec<AskId>, Held)>,
    /// What was given to this one is wanted back here. It comes into sight once it asks again, to be written in or not.
    wanted: Option<(Place, bool)>,
    /// This one just went from the talk to the box, and there one saw it.
    leaves: Option<(Place, Vec2)>,
}

struct Card {
    form: Rc<Form>,
    /// Nothing more of it comes.
    whole: bool,
    place: Option<Place>,
    heard: Heard,
    held: Held,
    /// The line that the open one just closed into.
    came: Option<usize>,
    /// The open one opened with the last press.
    opened: bool,
    /// It stands over the box since then, and no press that was on its way when it came is for it.
    over_box: Option<f64>,
    /// So high the open one is there by itself.
    own: f32,
    /// Its agent waits for each of these by itself, and has written none of them into an answer.
    asks: Option<Rc<Asks>>,
}

/// Several questions of one moment, which an agent asked with a tool of its own.
#[derive(Default, PartialEq)]
struct Asks {
    thing: ThingId,
    /// At whose box it stands.
    at: ThingId,
    ids: Vec<AskId>,
    /// Which of them take words of one's own.
    free: Vec<bool>,
    /// The helper who asks them, at the box of the one whom it helps.
    by: Option<(ThingId, ThingId, String)>,
    /// So many others wait behind them.
    more: usize,
}

/// How it stood before it was sent or put away: how high, and the rows under the open one, with how much higher they stand
/// once that is a line.
struct Stood {
    high: f32,
    rows: Vec<NodeId>,
    by: f32,
}

/// What became of one card, and what its reader may do there.
#[derive(Clone, Default, Hash)]
struct Heard {
    back: Option<Back>,
    /// Its agent has not read that, so it can still be taken back: the files that go with it.
    waits: Option<Vec<String>>,
    /// The person said something else since.
    past: bool,
    /// Who is at this window may ask its agent.
    may: bool,
    /// That agent works on this computer, so a file that one chooses here is there.
    here: bool,
    /// Its agent went on with work, so it waits over the box, and only a line of it is left here.
    loose: bool,
    /// That agent works, and hears nothing until it is done.
    later: bool,
    /// So much else was put aside at the box over which it stands.
    more: usize,
}

/// A card that stands over the box of a talk: one of an answer while its agent works on, or several questions that it waits for.
pub struct Over {
    place: Place,
    form: Rc<Form>,
    heard: Heard,
    /// What the desk has of it, and for which questions that was.
    held: Option<(Vec<AskId>, Held)>,
    asks: Option<Rc<Asks>>,
}

/// The same for all cards of an answer, each with what it asks. And what is filled in and not sent, by the number of the card.
pub struct All(Vec<(Form, Heard)>, HashMap<usize, Held>);

impl Hash for All {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.iter().for_each(|it| it.1.hash(state));
    }
}

impl All {
    /// Quick, because each row that is drawn asks this: `text` is what stands in it, and `past` whether anything was said since.
    pub fn of(nova: &Nova, thing: ThingId, id: RowId, text: &str, past: bool) -> Self {
        let may = nova.desk.room(thing).is_none_or(|it| it.may() == May::Ask);
        let here = !nova.desk.is_far(thing) && !nova.desk.thing(thing).is_some_and(|it| it.inside);
        let waits_there = nova.desk.loose(thing).filter(|it| it.0 == id.item && may).map(|it| it.1);
        let all = parts::forms(text).enumerate().map(|(nth, form)| {
            let (mut away, mut back, mut waits) = (None, None, None);
            // Asked the very same twice before that, both have their answer.
            for item in nova.desk.below(thing, id.item) {
                let Body::Said(said) = &item.body else { continue };
                if said.left_out || said.sent == Sent::TakenBack || !matches!(said.by, Who::Me | Who::Person(_)) {
                    continue;
                }
                let Some(it) = Back::read(&said.text).filter(|it| form.hears(it)) else { continue };
                if !it.not_now {
                    back = Some(it);
                    waits = (said.sent != Sent::Taken).then(|| said.files.clone());
                    break;
                }
                away = Some(it);
            }
            let back = back.or(away);
            let loose = back.is_none() && waits_there == Some(nth);
            (form, Heard { back, waits, past, may, here, loose, later: false, more: 0 })
        });
        let held = nova.desk.in_cards(thing, id.item);
        Self(all.collect(), held.filter_map(|(nth, is)| Some((nth, serde_json::from_str(is).ok()?))).collect())
    }
}

impl Over {
    /// The one that stands over the box of this talk now.
    pub fn of(nova: &Nova, thing: ThingId) -> Option<Self> {
        let (item, nth, text) = nova.desk.loose(thing)?;
        let id = RowId { item, part: Part::Item };
        let said =
            |it: &Body| matches!(it, Body::Said(it) if it.by == Who::Me && !it.left_out && it.sent != Sent::TakenBack);
        let past = nova.desk.below(thing, item).any(|it| said(&it.body));
        let All(all, mut held) = All::of(nova, thing, id, text, past);
        let (form, mut heard) = all.into_iter().nth(nth).filter(|it| it.1.loose)?;
        heard.later = nova.desk.paper(thing).later;
        let held = held.remove(&nth).map(|it| (vec![], it));
        Some(Self { place: (thing, id, nth), form: form.into(), heard, held, asks: None })
    }

    /// These wait for an answer at once. `at`: whose box it is. `all`: how many wait there.
    pub fn several(nova: &Nova, at: ThingId, thing: ThingId, asked: &[Asked<'_>], all: usize) -> Option<Self> {
        let first = asked.first()?.0.id;
        let form = Form { lines: asked.iter().map(|it| Line::Asks(question(it))).collect(), ..Form::default() };
        let ids: Vec<_> = asked.iter().map(|it| it.0.id).collect();
        let by = nova.desk.asker(thing, first).unwrap_or(thing);
        let who = nova.desk.thing(by).filter(|_| by != at).map(|it| (at, by, it.name.clone()));
        let read = |id: &AskId| {
            let (_, is) = nova.desk.in_cards(thing, ItemId(id.0)).find(|it| it.0 == 0)?;
            serde_json::from_str(is).ok()
        };
        Some(Self {
            place: (thing, RowId { item: ItemId(first.0), part: Part::Item }, 0),
            form: form.into(),
            heard: Heard { may: nova.desk.room(thing).is_none_or(|it| it.may() == May::Ask), ..Heard::default() },
            held: ids.iter().find_map(read),
            asks: Some(Rc::new(Asks {
                thing,
                at,
                ids,
                free: asked.iter().map(|it| it.0.free).collect(),
                by: who,
                more: all.saturating_sub(asked.len()),
            })),
        })
    }

    /// Which one it is. There is only one place for the questions that wait.
    pub fn key(&self) -> Option<(RowId, usize)> {
        self.asks.is_none().then_some((self.place.1, self.place.2))
    }

    /// So much else was put aside at this box.
    pub fn beside(mut self, more: usize) -> Self {
        self.heard.more = more;
        self
    }

    /// What is put aside with it, when it is the card of an answer. That of several questions is each of them.
    pub fn at_box(&self) -> Option<AtBox> {
        self.asks.is_none().then_some(AtBox::Card(self.place.1.item, self.place.2))
    }

    /// It was folded in the talk, before its agent went on.
    pub fn is_folded(&self) -> bool {
        self.asks.is_none() && self.held.as_ref().is_some_and(|it| it.1.away == Some(true))
    }

    pub fn title(&self) -> String {
        title(&self.form)
    }

    /// How far the person got, as the desk has it.
    pub fn far(&self) -> String {
        let held = self.held.clone().map(|(ids, it)| self.asks.as_ref().map_or(it.clone(), |asks| asks.of(&ids, it)));
        held.map_or_else(String::new, |it| it.far(self.form.questions().count()))
    }

    /// It is what the person is asked now, so its button is the white one.
    pub fn is_next(&self) -> bool {
        !self.heard.past
    }

    /// One saw it in the talk a moment ago, and it comes from there.
    pub fn was_seen(&self, doc: &Document) -> bool {
        doc.state::<Kept>(doc.root()).and_then(|it| it.leaves).is_some_and(|it| it.0 == self.place)
    }

    pub fn draw(&self, doc: &mut Document, at: NodeId) -> NodeId {
        let was = doc.state::<Card>(at).filter(|it| it.form == self.form && it.asks == self.asks);
        if was.is_none() {
            // One of them was answered elsewhere, or one more came: the others stand there as before.
            let same = |it: &&Card| it.asks.as_ref().zip(self.asks.as_ref()).is_some_and(|(a, b)| a.shares(b));
            let old = doc.state::<Card>(at).filter(same);
            let since = old.and_then(|it| it.over_box);
            let went = |it: &Card| {
                let id = it.key(it.held.open).1.filter(|_| it.held.keys.is_some());
                id.is_some_and(|id| self.asks.as_ref().is_none_or(|it| !it.ids.contains(&id)))
            };
            if old.is_some_and(went) {
                crate::keys::field_went(doc);
            }
            let over_box = Some(since.unwrap_or(doc.now + TWICE));
            doc.set_state(at, Card { over_box, asks: self.asks.clone(), ..Card::new(self.form.clone(), true) });
        }
        let held = self.held_in(doc);
        settles(doc, at, self.place, self.heard.clone(), held)
    }

    /// What was filled in, here or before Nova started.
    fn held_in(&self, doc: &Document) -> Option<Held> {
        let kept = doc.state::<Kept>(doc.root());
        let Some(asks) = &self.asks else {
            let held = with(kept.and_then(|it| it.all.get(&self.place)).cloned(), self.held.clone().map(|it| it.1));
            // It stands here because its agent waits for it: a "Not now" of before was never heard.
            return held.map(|it| Held { away: None, ..it });
        };
        let (ids, held) = kept.and_then(|it| it.asks.get(&asks.thing)).cloned().unzip();
        let known = self.held.clone().or(ids.zip(held.clone()));
        known.map(|(ids, it)| asks.of(&ids, with(held, Some(it)).unwrap_or_default()))
    }

    /// What the words in the box answer while its agent stands still for several: which of them is open, and whether that takes
    /// words of one's own.
    pub fn answers(&self, doc: &Document) -> Option<(&str, bool)> {
        let asks = self.asks.as_ref()?;
        let open = self.held_in(doc).map_or(0, |it| it.open);
        Some((self.form.questions().nth(open)?.name(), asks.free.get(open) == Some(&true)))
    }
}

/// A question of an agent, and the place of the answer that it would take.
type Asked<'a> = (nova_desk::Question<'a>, Option<usize>);

fn question((asked, takes): &Asked<'_>) -> Question {
    let name = |it: &nova_model::Choice| words::advised(&it.label).unwrap_or(&it.label).to_owned();
    // A card knows an answer by its name. When two are called the same, the later one has its number.
    let own = |n: usize, it: &nova_model::Choice| {
        let twice = asked.choices[..n].iter().any(|other| name(other) == name(it));
        if twice { format!("{} ({})", name(it), n + 1) } else { name(it) }
    };
    let one = |(n, it): (usize, &nova_model::Choice)| One {
        name: own(n, it).into(),
        note: it.note.clone(),
        guess: *takes == Some(n),
    };
    Question::of(asked.text, asked.choices.iter().enumerate().map(one).collect(), asked.many, asked.why)
}

impl Asks {
    fn shares(&self, other: &Self) -> bool {
        self.ids.iter().any(|it| other.ids.contains(it))
    }

    /// What was given to these, each to the one that it is for. When the one that was open is gone, the first that nobody
    /// touched opens.
    fn of(&self, was: &[AskId], held: Held) -> Held {
        let at = |id: &AskId| was.iter().position(|it| it == id);
        let given: Vec<_> = self.ids.iter().map(|id| held.given.get(at(id)?).cloned().flatten()).collect();
        let is = |id: &AskId| at(id).is_some_and(|n| held.skipped.contains(&n));
        let skipped: BTreeSet<_> = self.ids.iter().enumerate().filter(|it| is(it.1)).map(|it| it.0).collect();
        let open = was.get(held.open).and_then(|id| self.ids.iter().position(|it| it == id));
        let first = || (0..given.len()).find(|n| given[*n].is_none() && !skipped.contains(n));
        // Who types into one that goes gives no answer to the next one with the letters that follow.
        let keys = held.keys.filter(|_| open.is_some());
        Held { open: open.or_else(first).unwrap_or(0), given, skipped, keys, ..held }
    }
}

/// `filled`: the desk has that from before Nova started, or from the window that this tab was in. What came back goes over what
/// is here once the card knows what it asks.
fn with(held: Option<Held>, filled: Option<Held>) -> Option<Held> {
    let Some(filled) = filled else { return held };
    let held = held.unwrap_or_default();
    let Held { week, keys, .. } = held;
    Some(if filled.came.is_some() { Held { came: filled.came, ..held } } else { Held { week, keys, ..filled } })
}

/// It went out of the talk: from where one saw it it goes to its place over the box, in one movement.
pub fn lands(doc: &mut Document) {
    let root = doc.root();
    let Some((place, from)) = doc.state_mut::<Kept>(root).and_then(|it| it.leaves.take()) else { return };
    let card = over_box(doc, place).and_then(|at| drawn_in(doc, at, ".ask-card"));
    if let Some(card) = card.filter(|_| !crate::pace::at_once(doc)) {
        let to = doc.rect(card).raw();
        glide::goes(doc, card, from - Vec2::new(to.x, to.y), SLIDES);
    }
}

impl Held {
    /// As it was when this was sent.
    fn before(form: &Form, back: &Back, files: &[String]) -> Self {
        // In the order of the questions. Two of them can have a file of the same name.
        let mut files = files.to_vec();
        let mut file = |name: String| Some(files.remove(files.iter().position(|it| own_name(it) == name)?));
        let given = form.questions().zip(&back.lines).map(|(question, told)| match told.how {
            How::Guessed | How::Never | How::Follows => None,
            How::Open => (!question.field.guess().is_empty()).then(Vec::new),
            How::Changed | How::Given => {
                let given = question.given(&told.is).into_iter();
                Some(match &question.field {
                    Field::Number(it) => given.map(|is| it.of(&is).map_or(is, |is| bare(it, is))).collect(),
                    Field::File => given.filter_map(&mut file).collect(),
                    _ => given.collect(),
                })
            }
        });
        Self { given: given.collect(), away: Some(false), ..Self::default() }
    }

    /// How many of so many have an answer of the person. Nothing while none has.
    fn far(&self, of: usize) -> String {
        let is = |(n, it): (usize, &Option<Vec<String>>)| {
            it.as_ref().is_some_and(|it| !it.is_empty()) && !self.skipped.contains(&n)
        };
        match self.given.iter().enumerate().filter(|it| is(*it)).count() {
            0 => String::new(),
            n => format!("{n} of {of} answered"),
        }
    }

    /// Something of it would be lost.
    fn counts(&self) -> bool {
        !self.skipped.is_empty() || self.given.iter().any(Option::is_some)
    }

    /// So does whether it is folded.
    fn stays(&self) -> bool {
        self.counts() || self.away == Some(true)
    }
}

impl Card {
    fn new(form: impl Into<Rc<Form>>, whole: bool) -> Self {
        let form = form.into();
        let held = Held { given: vec![None; form.questions().count()], ..Held::default() };
        let (place, came, over_box, own, asks) = Default::default();
        Self { form, whole, place, heard: Heard::default(), held, came, opened: false, over_box, own, asks }
    }

    fn count(&self) -> usize {
        self.form.questions().count()
    }

    /// What this one is known by. When one before it goes it stays as it is, with the keyboard in it.
    fn key(&self, n: usize) -> (usize, Option<AskId>) {
        let id = self.asks.as_ref().and_then(|it| it.ids.get(n)).copied();
        (if id.is_none() { n } else { 0 }, id)
    }

    fn question(&self, n: usize) -> Option<&Question> {
        self.form.questions().nth(n)
    }

    /// What the person gave to this one, skipped or not. None: it is as its agent guessed.
    fn typed(&self, n: usize) -> Option<&Vec<String>> {
        self.held.given.get(n)?.as_ref()
    }

    /// They were at this one: something stands in it that is sent, or nothing.
    fn touched(&self, n: usize) -> Option<bool> {
        if self.held.skipped.contains(&n) { Some(false) } else { self.typed(n).map(|it| !it.is_empty()) }
    }

    /// The answers to this question as they would be sent now.
    fn given(&self, n: usize) -> Vec<String> {
        if self.held.skipped.contains(&n) { vec![] } else { self.filled(n) }
    }

    /// What stands in it, skipped or not.
    fn filled(&self, n: usize) -> Vec<String> {
        let Some(question) = self.question(n) else { return vec![] };
        let Some(given) = self.typed(n) else { return question.field.guess() };
        match (&question.field, given.first()) {
            // What is no number is an answer all the same.
            (Field::Number(it), Some(words)) => vec![it.of(words).map_or_else(|| words.clone(), |is| it.says(is))],
            _ => given.clone(),
        }
    }

    /// What would be sent now. The path of a file goes beside the words, and its name stands in them.
    fn back(&self) -> (Back, Vec<String>) {
        let mut files = vec![];
        let given = self.form.questions().enumerate().map(|(n, question)| {
            let given = self.given(n);
            if question.field != Field::File {
                return given;
            }
            let names = given.iter().map(|it| own_name(it).to_owned()).collect();
            files.extend(given);
            names
        });
        let given: Vec<_> = given.collect();
        (self.form.back(&given), files)
    }

    /// This was sent, here or elsewhere, and can come back: then all of it is in the card. Two files can have one name.
    fn holds(&mut self, back: &Back, files: &[String]) {
        self.held.given.resize(self.count(), None);
        let (words, with) = self.back();
        if !back.not_now && (words != *back || with != files) {
            self.held = Held::before(&self.form, back, files);
        }
    }

    /// The day that is chosen in this one.
    fn day(&self, n: usize) -> Option<NaiveDate> {
        self.filled(n).first().and_then(|it| day_of(it))
    }

    /// Beside what is offered there one can say something else.
    fn takes_words(&self, n: usize, question: &Question) -> bool {
        question.takes_words() && self.asks.as_ref().is_none_or(|it| it.free.get(n) == Some(&true))
    }

    /// As its agent hears it, when it waits for this one by itself.
    fn answer(&self, n: usize) -> Answer {
        let given = self.given(n);
        let place = |it: &String| match self.question(n).map(|it| &it.field) {
            Some(Field::List { all, .. }) => all.iter().position(|one| one.name == *it).map(|it| it as u32),
            _ => None,
        };
        match given.iter().map(place).collect() {
            _ if given.is_empty() => Answer::Deny,
            Some(places) => Answer::Picked(places),
            None => Answer::Words(given.join(", ")),
        }
    }

    /// What stands at the end of its line.
    fn says(&self, n: usize, question: &Question) -> String {
        let given = self.given(n);
        match () {
            () if question.field == Field::Never => "Can't ask for this here".into(),
            () if !given.is_empty() => reads(question, given),
            () if self.touched(n).is_some() => words::SKIPPED.into(),
            () => "Not answered".into(),
        }
    }

    /// What was answered for good.
    fn over(&self) -> Option<&Back> {
        self.heard.back.as_ref().filter(|it| !it.not_now)
    }

    fn is_away(&self) -> bool {
        self.over().is_none() && self.held.away.unwrap_or(self.heard.back.is_some())
    }

    /// It stands over the box now, and here a line leads to it.
    fn is_left(&self) -> bool {
        self.heard.loose && self.over_box.is_none()
    }

    /// Something can be pressed in it.
    fn open(&self) -> bool {
        self.place.is_some() && self.heard.may && self.over().is_none()
    }

    /// And sent.
    fn asks(&self) -> bool {
        self.whole && self.open()
    }

    /// Nothing was said since, so it is what the person is asked now.
    fn is_next(&self) -> bool {
        self.asks() && !self.heard.past && self.heard.back.is_none()
    }

    /// The first question behind the open one that nobody touched.
    fn next(&self) -> Option<usize> {
        (self.held.open + 1..self.count()).find(|n| self.touched(*n).is_none())
    }

    /// The first one that nobody touched.
    fn untouched(&self) -> Option<usize> {
        (0..self.count()).find(|n| self.touched(*n).is_none())
    }

    /// What its line says at the end while it is folded.
    fn stands(&self) -> String {
        let (far, named) = (self.held.far(self.count()), !self.form.title.is_empty());
        match () {
            () if self.is_left() => "Answer below".into(),
            // So it was put away before one could put it aside, and its agent heard that.
            () if self.heard.back.is_some() => {
                if named {
                    questions(self.count())
                } else {
                    "Not now".into()
                }
            }
            () if !far.is_empty() || !named => far,
            () => questions(self.count()),
        }
    }
}

fn title(form: &Form) -> String {
    if form.title.is_empty() { questions(form.questions().count()) } else { form.title.clone() }
}

pub fn questions(n: usize) -> String {
    words::many(n, "question", "questions")
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn day_of(words: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(words, "%Y-%m-%d").ok()
}

fn monday(day: NaiveDate) -> NaiveDate {
    day - Days::new(day.weekday().num_days_from_monday().into())
}

/// `Sat 20 March`, and which year when that is not clear.
fn day(is: NaiveDate) -> String {
    let far = (is - today()).num_days().abs() > 330;
    is.format(if far { "%a %-d %B %Y" } else { "%a %-d %B" }).to_string()
}

/// As one reads what was given to this one.
fn reads(question: &Question, given: Vec<String>) -> String {
    match &question.field {
        Field::Day { .. } => given.first().map_or_else(String::new, |it| day_of(it).map_or_else(|| it.clone(), day)),
        Field::File => words::and(given.iter().map(|it| own_name(it).to_owned()).collect()),
        _ => words::and(given),
    }
}

/// `whole`: nothing more of it comes.
pub fn draw(doc: &mut Document, at: NodeId, form: Form, whole: bool) -> NodeId {
    doc.set_state(at, Card::new(form, whole));
    shows(doc, at)
}

/// What a line of the card is now. Each has a number that it keeps.
enum Row<'a> {
    Says(&'a str),
    Line(usize, &'a Question),
    Told(&'a Question, &'a Told),
    /// The open one, whichever that is.
    Slot,
}

/// Draws the card as it stands. What is there already stays, so a press shows in the next picture and nothing begins anew.
fn shows(doc: &mut Document, at: NodeId) -> NodeId {
    let Some(card) = doc.take_state::<Card>(at) else { return at };
    let (left, over, title) = (card.is_left(), card.over(), title(&card.form));
    let away = left || card.is_away();
    let asks = !away && (card.is_next() || card.over_box.is_some() && card.asks());
    let mut n = 0;
    let rows = card.form.lines.iter().enumerate().map(|(i, line)| match line {
        Line::Says(words) => (1_000 + i, Row::Says(words)),
        Line::Asks(question) => {
            let nth = n;
            n += 1;
            match over.and_then(|it| it.lines.get(nth)) {
                Some(told) => (nth + 1, Row::Told(question, told)),
                None if nth == card.held.open => (0, Row::Slot),
                None => (nth + 1, Row::Line(nth, question)),
            }
        }
    });
    let rows: Vec<_> = if away { vec![] } else { rows.collect() };
    let more = card.heard.more + card.asks.as_ref().map_or(0, |it| it.more);
    let node = ui!(retain doc, at =>
        <div class="ask-card" class:is-away={away} class:is-over={over.is_some()} class:is-asking={asks} class:stands-open={card.held.away == Some(false) && over.is_none()} role="group" aria-label={&title}
            on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}
            on:focusin={|doc: &mut Document, ev: &mut Event| has_keys(doc, ev, true)} on:focusout={|doc: &mut Document, ev: &mut Event| has_keys(doc, ev, false)}>
            <div class="ask-ground"/>
            if away {
                <button class="ask-away" aria-expanded={(!left).then_some("false")} title={if left { "Go to question" } else { "Open" }}
                    on:click={|doc: &mut Document, ev: &mut Event| opens_again(doc, ev.current)}>
                    <i class="ask-mark"><i:asks/></i><b class="ask-title fades">{&title}</b>
                    <span class="ask-is">{card.stands()}</span>
                </button>
            } else {
                <div class="ask-head"><i class="ask-mark">if over.is_some() { <i:done/> } else { <i:asks/> }</i><b class="ask-title fades">{&title}</b>
                    if let Some((at, by, name)) = card.asks.as_ref().and_then(|it| it.by.clone()) { <button class="act bare ask-by" title="Show its page" on:click={press::opens(move |n| helpers::shows(n, at, by))}><span class="fades">{name}</span></button> }
                    if more > 0 { <span class="ask-more">{format!("{more} more")}</span> }
                    if card.asks() { {|doc: &mut Document, at| aside::button(doc, at, |doc, ev| if is_meant(doc, ev) { puts_away(doc, ev.current) })} }
                </div>
                <div class="ask-list" class:scrolls={card.over_box.is_some()} class:soft-end={card.over_box.is_some()} inert={!card.open() && over.is_none()}>
                    for (key, row) in &rows, key = *key {
                        <div class="ask-row" class:is-slot={matches!(row, Row::Slot)} class:comes={card.came.is_some_and(|it| it + 1 == *key)}>
                            {|doc: &mut Document, at| match row {
                                Row::Says(words) => ui!(retain doc, at => <div class="ask-says">{*words}</div>),
                                Row::Line(n, question) => line(doc, at, &card, *n, question),
                                Row::Told(question, told) => record(doc, at, question, told),
                                Row::Slot => slot(doc, at, &card),
                            }}
                        </div>
                    }
                </div>
                if card.whole && card.place.is_some() && over.is_none() {
                    <div class="ask-foot">
                        if card.heard.may {
                            if card.heard.later { <span class="ask-later fades">{words::READS_DONE}</span> }
                            <button class="act large" class:main={card.is_next()} data-does="send-card" on:click={|doc: &mut Document, ev: &mut Event| if is_meant(doc, ev) { sends(doc, ev.current) }}>"Send"</button>
                        } else { <span class="ask-only">"You don't have permission to answer"</span> }
                    </div>
                }
            }
        </div>
    );
    doc.set_state(at, card);
    node
}

/// What stands before a question: its number while it waits, a full cell with a tick once something is chosen.
fn sign(doc: &mut Document, at: NodeId, n: usize, done: bool) -> NodeId {
    ui!(retain doc, at =>
        <i class="ask-sign" aria-hidden="true">
            if done { <svg viewBox="0 0 16 16"><path d={CELL}/></svg><i:{Icon::Check}/> } else { <span class="digits">{(n + 1).to_string()}</span> }
        </i>
    )
}

fn line(doc: &mut Document, at: NodeId, card: &Card, n: usize, question: &Question) -> NodeId {
    let is = card.says(n, question);
    let (done, skipped) = (card.touched(n) == Some(true), card.touched(n) == Some(false));
    ui!(retain doc, at =>
        <button class="ask-line" class:is-done={done} class:is-skipped={skipped} aria-expanded="false" aria-label={format!("{}: {is}", question.name())}
            on:click={move |doc: &mut Document, ev: &mut Event| if is_meant(doc, ev) { goes_to(doc, ev.current, n) }}>
            {|doc: &mut Document, at| sign(doc, at, n, done)}
            <b class="fades">{question.name()}</b>
            <span class="ask-is fades" class:is-nothing={card.given(n).is_empty()}>{&is}</span>
        </button>
    )
}

/// How it was answered, and nothing of it is pressed. The head has the full cell for all of them, so a line has only its tick.
fn record(doc: &mut Document, at: NodeId, question: &Question, told: &Told) -> NodeId {
    let open = matches!(told.how, How::Open | How::Never);
    let is = match told.how {
        How::Open => "Skipped".into(),
        How::Never => "Can't ask for this here".into(),
        _ => reads(question, question.given(&told.is)),
    };
    ui!(retain doc, at =>
        <div class="ask-line" class:is-done={!open} class:is-skipped={open} class:is-own={matches!(told.how, How::Changed | How::Given)}>
            <i class="ask-sign" aria-hidden="true">if !open { <i:{Icon::Check}/> }</i>
            <b class="fades">{question.name()}</b>
            <span class="ask-is fades" class:is-nothing={open}>{is}</span>
        </div>
    )
}

/// The open question. All of them lie on each other in it, so it is as high as the highest, whichever is seen.
fn slot(doc: &mut Document, at: NodeId, card: &Card) -> NodeId {
    let open = card.held.open;
    let done = |n: usize| card.touched(n) == Some(true);
    ui!(retain doc, at =>
        <div class="ask-slot" class:turns={card.came.is_some()}>
            <div class="ask-bodies">
                for (n, question) in card.form.questions().enumerate().filter(|it| card.whole || it.0 == open), key = card.key(n) {
                    <div class="ask-body" class:is-open={n == open} class:is-done={done(n)} class:is-skipped={card.held.skipped.contains(&n)} inert={n != open}>
                        <div class="ask-top" class:has-turns={matches!(question.field, Field::Day { .. })}>
                            {|doc: &mut Document, at| sign(doc, at, n, done(n))}
                            <div><b class="ask-asks">{question.name()}</b>if !question.why.is_empty() { <span class="ask-why">{&question.why}</span> }</div>
                        </div>
                        {|doc: &mut Document, at| control(doc, at, card, n, question)}
                    </div>
                }
            </div>
            <div class="ask-ways">
                if card.open() {
                    <button class="act bare" data-does="skip" title="Skip this question" on:click={|doc: &mut Document, ev: &mut Event| if is_meant(doc, ev) { skips(doc, ev.current) }}>"Skip"</button>
                    if !card.whole || card.next().is_some() { <button class="act" data-does="next" on:click={|doc: &mut Document, ev: &mut Event| if is_meant(doc, ev) { goes_on(doc, ev.current) }}>"Next"</button> }
                }
            </div>
        </div>
    )
}

/// What one answers it with.
fn control(doc: &mut Document, at: NodeId, card: &Card, n: usize, question: &Question) -> NodeId {
    let name = marks::listed(&[question.name(), &question.why]);
    let typed = card.typed(n).map(|it| it.first().map_or("", String::as_str));
    match &question.field {
        Field::List { all, many } => {
            list(doc, at, n, &name, (all, *many, card.takes_words(n, question)), &card.filled(n))
        }
        Field::Number(it) => number(doc, at, n, &name, it, typed),
        Field::Day { .. } => week(doc, at, n, &name, card),
        Field::Words { hint, guess } => {
            let mut field = NodeId::default();
            let node = ui!(retain doc, at =>
                <div class="ask-with"><textarea ref={&mut field} class="types ask-words" rows="2" placeholder={hint.as_str()} aria-label={&name}
                    on:input={move |doc: &mut Document, ev: &mut Event| types(doc, ev, n)}></textarea></div>
            );
            doc.sync_input_value(field, FieldIdentity::Stable, typed.unwrap_or(guess));
            node
        }
        Field::File if card.heard.here => file(doc, at, n, typed.filter(|it| !it.is_empty())),
        Field::File => ui!(retain doc, at => <div class="ask-with ask-none">"Add the file to the box below."</div>),
        Field::Never => {
            ui!(retain doc, at => <div class="ask-with ask-none">"Nova never asks for passwords, cards or keys here."</div>)
        }
    }
}

/// `given`: those that are chosen, and own words behind them. `takes`: one can type these.
fn list(
    doc: &mut Document,
    at: NodeId,
    n: usize,
    name: &str,
    (all, many, takes): (&[One], bool, bool),
    given: &[String],
) -> NodeId {
    let on = |one: &One| given.contains(&one.name);
    let own = given.iter().find(|it| !all.iter().any(|one| one.name == **it)).map_or("", String::as_str);
    let front = all.iter().position(on).unwrap_or(0);
    let mut field = NodeId::default();
    let node = ui!(retain doc, at =>
        <div class="ask-with ask-ones" class:is-many={many} class:is-rows={all.iter().any(|it| it.note.chars().count() > NOTE)} role={if many { "group" } else { "radiogroup" }} aria-label={name}>
            for (i, one) in all.iter().enumerate(), key = i {
                <button class="ask-one" class:on={on(one)} role={if many { "checkbox" } else { "radio" }} aria-checked={on(one).to_string()} tabindex={rove::stop(many || i == front)} title={(i >= rove::NUMBERED).then_some(rove::LETTERS)}
                    on:click={move |doc: &mut Document, ev: &mut Event| if is_meant(doc, ev) { picks(doc, ev.current, i, true) }}>
                    <i class="ask-tick" aria-hidden="true">if on(one) { <i:{Icon::Check}/> } else if i < rove::NUMBERED { <span class="digits">{(i + 1).to_string()}</span> }</i>
                    <b>{&one.name}</b>if !one.note.is_empty() { <span class="ask-note">{&one.note}</span> }
                </button>
            }
            if takes {
                <input ref={&mut field} class="ask-own" class:on={!own.is_empty()} placeholder="Something else" aria-label={format!("Something else, {name}")}
                    on:input={move |doc: &mut Document, ev: &mut Event| types(doc, ev, n)}/>
            }
        </div>
    );
    if takes {
        doc.sync_input_value(field, FieldIdentity::Stable, own);
    }
    node
}

/// `typed`: what stands there, when that is not the guess.
fn number(doc: &mut Document, at: NodeId, n: usize, name: &str, all: &Number, typed: Option<&str>) -> NodeId {
    let is = typed.map_or(all.guess, |it| all.of(it));
    let shown = typed.map_or_else(|| is.map_or_else(String::new, |it| bare(all, it)), str::to_owned);
    ui!(retain doc, at =>
        <div class="ask-with ask-amount">
            {|doc: &mut Document, at| amount::field(doc, at, all, (name, &shown, is), false, move |doc, ev| types(doc, ev, n))}
            {|doc: &mut Document, at| amount::rail(doc, at, all, is, move |doc, ev, down| pulls(doc, ev, n, down))}
        </div>
    )
}

/// Any day. One week is in sight, with a way to the ones beside it.
fn week(doc: &mut Document, at: NodeId, n: usize, name: &str, card: &Card) -> NodeId {
    let (chosen, today) = (card.day(n), today());
    let first = card.held.week.filter(|_| n == card.held.open).unwrap_or_else(|| monday(chosen.unwrap_or(today)));
    let days: Vec<_> = (0..7).map(|it| first + Days::new(it)).collect();
    let front = days.iter().position(|it| Some(*it) == chosen).unwrap_or(0);
    let (from, to) = (days[0], days[6]);
    let when = match () {
        () if from.month() == to.month() => from.format("%B %Y").to_string(),
        () if from.year() == to.year() => format!("{} to {}", from.format("%B"), to.format("%B %Y")),
        () => format!("{} to {}", from.format("%B %Y"), to.format("%B %Y")),
    };
    ui!(retain doc, at =>
        <div class="ask-with">
            <div class="ask-turns"><span class="ask-when digits">{when}</span>
                <button class="icon mid" data-does="earlier" title="Earlier" aria-label="Earlier" on:click={|doc: &mut Document, ev: &mut Event| turns(doc, ev.current, -7)}><i:{Icon::ArrowLeft}/></button>
                <button class="icon mid" data-does="later" title="Later" aria-label="Later" on:click={|doc: &mut Document, ev: &mut Event| turns(doc, ev.current, 7)}><i:{Icon::ArrowRight}/></button>
            </div>
            <div class="ask-days" role="radiogroup" aria-label={name}>
                for (i, it) in days.iter().copied().enumerate(), key = i {
                    <button class="ask-day" class:on={Some(it) == chosen} class:is-today={it == today} role="radio" aria-checked={(Some(it) == chosen).to_string()} aria-label={it.format("%A %-d %B").to_string()} tabindex={rove::stop(i == front)}
                        on:click={move |doc: &mut Document, ev: &mut Event| if is_meant(doc, ev) { takes(doc, ev.current, it) }}>
                        <span>{it.format("%a").to_string()}</span><b class="digits">{it.format("%-d").to_string()}</b>
                    </button>
                }
            </div>
        </div>
    )
}

fn file(doc: &mut Document, at: NodeId, n: usize, path: Option<&str>) -> NodeId {
    ui!(retain doc, at =>
        <div class="ask-with ask-file">
            <button class="act large" class:on={path.is_some()} data-does="choose-file" on:click={move |doc: &mut Document, ev: &mut Event| chooses(doc, ev.current, n)}>
                <i:{Icon::FileText}/><span class="fades">{path.map_or("Choose a file", own_name)}</span></button>
        </div>
    )
}

/// What holds the card that this stands in, and has its state.
fn card_of(doc: &Document, node: NodeId) -> Option<NodeId> {
    doc.closest(node, ".ask-card").and_then(|it| doc.parent(it))
}

fn open(doc: &Document, at: NodeId) -> Option<usize> {
    doc.state::<Card>(at).map(|it| it.held.open)
}

/// The second of two quick clicks was for the question before, that the first one closed. And one that was on its way when the
/// card came over the box was for what stood there.
fn is_meant(doc: &mut Document, ev: &Event) -> bool {
    let now = doc.now;
    let Some(card) = card_of(doc, ev.current).and_then(|at| doc.state_mut::<Card>(at)) else { return true };
    let early = ev.clicks > 0 && card.over_box.is_some_and(|since| now < since);
    !(std::mem::take(&mut card.opened) && ev.clicks == 2 || early)
}

/// The person did something with it: it is kept and seen at once.
fn does(doc: &mut Document, at: NodeId, what: impl FnOnce(&mut Card)) {
    let Some(mut card) = doc.take_state::<Card>(at) else { return };
    what(&mut card);
    keeps(doc, &card);
    notes(doc, &card);
    doc.set_state(at, card);
    shows(doc, at);
}

fn keeps(doc: &mut Document, card: &Card) {
    let Some(place) = card.place else { return };
    let root = doc.root();
    let mut kept = doc.take_state::<Kept>(root).unwrap_or_default();
    match &card.asks {
        Some(asks) => _ = kept.asks.insert(asks.thing, (asks.ids.clone(), card.held.clone())),
        None => _ = kept.all.insert(place, card.held.clone()),
    }
    doc.set_state(root, kept);
}

/// The same on the disk, beside the words of the box, for when Nova starts again.
fn notes(doc: &mut Document, card: &Card) {
    let Some((thing, id, nth)) = card.place else { return };
    let Some(asks) = card.asks.clone() else {
        let is = serde_json::to_string(&card.held).ok().filter(|_| card.held.stays());
        return soon(doc, move |n| n.act(|d| d.fills_card(thing, id.item, nth, is)));
    };
    // Under each of them, as any can be answered elsewhere while Nova is not there. One alone stands on a card only because of
    // this, so there it stays, also when nothing is filled in any more.
    let counts = card.held.counts() || asks.ids.len() == 1;
    let is = serde_json::to_string(&(&asks.ids, &card.held)).ok().filter(|_| counts);
    soon(doc, move |n| n.act(|d| asks.ids.iter().for_each(|id| d.fills_card(thing, ItemId(id.0), 0, is.clone()))));
}

/// None: it is as its agent guessed again.
fn gives(doc: &mut Document, at: NodeId, n: usize, given: Option<Vec<String>>) {
    does(doc, at, |card| {
        if let Some(it) = card.held.given.get_mut(n) {
            *it = given;
        }
        card.held.skipped.remove(&n);
    });
}

/// This one is open from now on. The lines between the two go to their new place, and the open one goes past them. Everything
/// is laid out once, where it ends.
fn opens(doc: &mut Document, at: NodeId, to: usize) {
    let (Some(from), Some(list)) = (open(doc, at), drawn_in(doc, at, ".ask-list")) else { return };
    if from == to {
        return;
    }
    let rows = doc.children(list).to_vec();
    let stood: Vec<_> = rows.into_iter().map(|it| (it, doc.offset_in(it, list).y)).collect();
    does(doc, at, |card| {
        (card.came, card.opened) = (Some(card.held.open), true);
        card.held.open = to;
        card.held.week = None;
        card.held.skipped.remove(&to);
    });
    // The box says which of them its words are for.
    if let Some(asks) = doc.state::<Card>(at).and_then(|it| it.asks.clone()) {
        soon(doc, move |n| n.changed(Show::Box(asks.at)));
    }
    if crate::pace::at_once(doc) {
        return;
    }
    fits(doc, at);
    // Asked for where it stands it is laid out first.
    doc.rect(list);
    for (node, was) in stood {
        if !doc.contains(node) {
            continue;
        }
        let by = was - doc.offset_in(node, list).y;
        if by != 0.0 {
            glide::goes(doc, node, Vec2::new(0.0, by), SLIDES);
        }
    }
}

/// Over the box there can be less room than the highest of its questions takes. The one that is open then is only as high as it
/// needs, so that one sees how it goes on.
pub fn fits(doc: &mut Document, at: NodeId) {
    if doc.state::<Card>(at).is_none_or(|it| it.over_box.is_none()) {
        return;
    }
    let (Some(list), Some(body)) = (drawn_in(doc, at, ".ask-list"), drawn_in(doc, at, OPEN)) else { return };
    // Asked for its zoom it is laid out first.
    let zoom = doc.current_zoom(body);
    let own = doc.box_size(body).h / zoom;
    if doc.state_mut::<Card>(at).is_some_and(|it| (std::mem::replace(&mut it.own, own) - own).abs() > 0.1) {
        doc.style(list).var("--own", &format!("{own}px"));
    }
}

/// What stands in the open one is taken.
fn on(doc: &mut Document, at: NodeId, given: Option<Vec<String>>) {
    let Some(card) = doc.state::<Card>(at) else { return };
    let n = card.held.open;
    // What was typed stays as it was typed.
    let given = given.or_else(|| card.typed(n).cloned()).unwrap_or_else(|| card.filled(n));
    gives(doc, at, n, Some(given));
    leaves(doc, at);
}

/// The next one that nobody touched opens. Behind the last one comes Send.
fn leaves(doc: &mut Document, at: NodeId) {
    match doc.state::<Card>(at).and_then(Card::next) {
        Some(next) => {
            opens(doc, at, next);
            enters(doc, at);
        }
        None => {
            if let Some(send) = drawn_in(doc, at, SEND) {
                doc.focus(send);
                doc.scroll_into_view(send, ScrollBlock::Nearest);
            }
        }
    }
}

fn goes_on(doc: &mut Document, from: NodeId) {
    if let Some(at) = card_of(doc, from) {
        on(doc, at, None);
    }
}

fn skips(doc: &mut Document, from: NodeId) {
    if let Some(at) = card_of(doc, from) {
        does(doc, at, |card| _ = card.held.skipped.insert(card.held.open));
        leaves(doc, at);
    }
}

fn goes_to(doc: &mut Document, from: NodeId, to: usize) {
    if let Some(at) = card_of(doc, from) {
        opens(doc, at, to);
        enters(doc, at);
    }
}

/// The keyboard goes to what one answers the open question with, and that is brought into sight. False: there is none.
fn enters(doc: &mut Document, at: NodeId) -> bool {
    let Some(body) = drawn_in(doc, at, OPEN) else { return false };
    let first = [".ask-number, .ask-words", ".ask-one.on, .ask-day.on", ".ask-own.on", ".ask-one, .ask-day, .act"];
    let first = first.iter().find_map(|it| drawn_in(doc, body, it));
    let Some(first) = first.or_else(|| within(doc, at, ".ask-ways .act").last().copied()) else { return false };
    doc.focus(first);
    if doc.has_class(first, "ask-number") {
        doc.select_input(first);
    } else if doc.matches(first, "input, textarea") {
        doc.select_input_range(first, usize::MAX, usize::MAX);
    }
    if let Some(slot) = drawn_in(doc, at, ".ask-slot") {
        doc.scroll_into_view(slot, ScrollBlock::Nearest);
    }
    true
}

/// From the empty box of a talk to the newest card there that asks something.
pub fn enter(doc: &mut Document, field: NodeId) -> bool {
    let Some(talk) = doc.closest(field, ".talk") else { return false };
    let card = within(doc, talk, ".ask-card.is-asking").last().and_then(|it| doc.parent(*it));
    card.is_some_and(|at| enters(doc, at))
}

/// One of the list. `goes`: where one takes one, that is the answer.
fn picks(doc: &mut Document, from: NodeId, nth: usize, goes: bool) {
    let Some(at) = card_of(doc, from) else { return };
    let Some(card) = doc.state::<Card>(at) else { return };
    let n = card.held.open;
    let Some(Field::List { all, many }) = card.question(n).map(|it| &it.field) else { return };
    let Some(name) = all.get(nth).map(|it| it.name.clone()) else { return };
    if !many {
        return if goes { on(doc, at, Some(vec![name])) } else { gives(doc, at, n, Some(vec![name])) };
    }
    let mut given = card.filled(n);
    match given.iter().position(|it| *it == name) {
        Some(is) => _ = given.remove(is),
        None => given.push(name),
    }
    // In the order of the list, and own words behind it.
    given.sort_by_key(|it| all.iter().position(|one| one.name == *it).unwrap_or(all.len()));
    gives(doc, at, n, Some(given));
}

fn takes(doc: &mut Document, from: NodeId, day: NaiveDate) {
    if let Some(at) = card_of(doc, from) {
        on(doc, at, Some(vec![day.to_string()]));
    }
}

fn turns(doc: &mut Document, from: NodeId, by: i64) {
    let Some(at) = card_of(doc, from) else { return };
    does(doc, at, |card| {
        let first = card.held.week.unwrap_or_else(|| monday(card.day(card.held.open).unwrap_or_else(today)));
        card.held.week = first.checked_add_signed(Duration::days(by));
    });
}

/// So many days further, over the end of the week too.
fn days(doc: &mut Document, at: NodeId, by: i64) {
    does(doc, at, |card| {
        let n = card.held.open;
        let to = card.day(n).map_or_else(|| Some(today()), |it| it.checked_add_signed(Duration::days(by)));
        card.held.week = None;
        if let (Some(given), Some(to)) = (card.held.given.get_mut(n), to) {
            *given = Some(vec![to.to_string()]);
            card.held.skipped.remove(&n);
        }
    });
    if let Some(day) = drawn_in(doc, at, &format!("{OPEN} .ask-day.on")) {
        doc.focus(day);
    }
}

/// In `on:input` of a field: its words are the answer from the first letter on.
fn types(doc: &mut Document, ev: &Event, n: usize) {
    let text = doc.input_value(ev.current).to_owned();
    // The card has these words from now on. Else the kit takes the next empty field for the one before them.
    doc.sync_input_value(ev.current, FieldIdentity::Stable, &text);
    let caret = text.get(..doc.node(ev.current).input().caret()).map(|it| it.chars().count());
    let Some(at) = card_of(doc, ev.current) else { return };
    does(doc, at, |card| {
        if let Some(keys) = &mut card.held.keys {
            keys.1 = caret;
        }
        let ticked = card.filled(n);
        let mut given: Vec<_> = Some(text).filter(|it| !it.trim().is_empty()).into_iter().collect();
        let mut guessed = false;
        if let Some(Field::List { all, many }) = card.question(n).map(|it| &it.field) {
            // Beside those that are ticked, or instead of the one. Taken out again, that one is as it was guessed.
            if *many {
                let ticked = ticked.into_iter().filter(|it| all.iter().any(|one| one.name == *it));
                given = ticked.chain(given).collect();
            }
            guessed = !many && given.is_empty();
        }
        if let Some(it) = card.held.given.get_mut(n) {
            *it = (!guessed).then_some(given);
        }
        card.held.skipped.remove(&n);
    });
}

/// What the open question counts, and where it stands now.
fn number_of(doc: &Document, at: NodeId) -> Option<(usize, Number, Option<f64>)> {
    let card = doc.state::<Card>(at)?;
    let n = card.held.open;
    let Field::Number(all) = &card.question(n)?.field else { return None };
    let is = card.typed(n).map_or(all.guess, |it| all.of(it.first()?));
    Some((n, all.clone(), is))
}

/// The hand has the rail, and the number goes along with it.
fn pulls(doc: &mut Document, ev: &mut Event, n: usize, down: bool) {
    if down && ev.button == PointerButton::Primary && !is_meant(doc, ev) {
        return;
    }
    let Some(at) = card_of(doc, ev.current) else { return };
    let Some((_, all, _)) = number_of(doc, at).filter(|it| it.0 == n) else { return };
    let field = drawn_in(doc, at, &format!("{OPEN} .ask-number"));
    if let Some(to) = amount::pulled(doc, ev, down, field, &all) {
        gives(doc, at, n, Some(vec![bare(&all, to)]));
    }
}

/// The card at this place, wherever its row was drawn since. Over the box it is before the line that is left of it.
fn at_place(doc: &Document, place: Place) -> Option<NodeId> {
    let cards = within(doc, doc.root(), ".ask-card").into_iter().filter_map(|it| doc.parent(it));
    let mut cards = cards.filter(|it| doc.state::<Card>(*it).is_some_and(|it| it.place == Some(place)));
    over_box(doc, place).or_else(|| cards.next())
}

/// A card has its place over a box.
pub struct OverBox;

/// All of those that do not go. Mostly there is none, and then nothing is looked through for it.
fn over_boxes(doc: &Document) -> Vec<NodeId> {
    let some = !made_in::<OverBox>(doc, doc.root()).is_empty();
    if some { within(doc, doc.root(), ".over-card:not(.card-goes) .ask-card") } else { vec![] }
}

fn over_box(doc: &Document, place: Place) -> Option<NodeId> {
    let is = |it: &Card| it.over_box.is_some() && it.place == Some(place);
    let cards = over_boxes(doc).into_iter();
    cards.filter_map(|it| doc.parent(it)).find(|it| doc.state::<Card>(*it).is_some_and(is))
}

fn chooses(doc: &mut Document, from: NodeId, n: usize) {
    let Some(place) = card_of(doc, from).and_then(|it| doc.state::<Card>(it)?.place) else { return };
    hand(doc, move |nova| {
        one_file(nova, move |nova, path: PathBuf| {
            nova.later(move |doc, _| {
                let Some(at) = at_place(doc, place) else { return };
                gives(doc, at, n, Some(vec![path.to_string_lossy().into_owned()]));
                if open(doc, at) == Some(n) {
                    on(doc, at, None);
                }
            });
        });
    });
}

fn keys(doc: &mut Document, ev: &mut Event) {
    let Some(at) = doc.parent(ev.current) else { return };
    let target = ev.target;
    if doc.state::<Card>(at).is_none_or(|it| !it.open() || it.is_away()) {
        return;
    }
    let mods = ev.mods;
    if mods.secondary
        || mods.alt
        || mods.shift && !matches!(ev.key, Some(Key::Char(_)))
        || mods.primary && ev.key != Some(Key::Enter)
    {
        return;
    }
    // Held, it is for the question that was open when it went down.
    if matches!(ev.key, Some(Key::Enter | Key::Escape)) && crate::keys::is_held(doc) {
        return taken(ev);
    }
    if mods.primary {
        taken(ev);
        return sends(doc, target);
    }
    let is = |doc: &Document, what: &str| doc.closest(target, what).is_some();
    match ev.key {
        // Wherever one is in it, and nothing of it is lost.
        Some(Key::Escape) => {
            taken(ev);
            puts_away(doc, target);
        }
        // A button of its own does what stands on it.
        Some(Key::Enter) if !is(doc, ".ask-line, .act, .icon") => {
            taken(ev);
            let other = is(doc, ".ask-day:not(.on), .ask-ones:not(.is-many) .ask-one:not(.on)");
            if other { _ = doc.click(target) } else { goes_on(doc, target) }
        }
        Some(Key::Char(it @ '1'..='9')) if !doc.matches(target, "input, textarea") => {
            let nth = it as usize - '1' as usize;
            let Some(pick) = within(doc, at, &format!("{OPEN} .ask-one")).get(nth).copied() else { return };
            taken(ev);
            doc.focus(pick);
            picks(doc, pick, nth, false);
        }
        Some(Key::Char(_)) if !doc.matches(target, "input, textarea") => {
            let all = within(doc, at, &format!("{OPEN} .ask-one"));
            if let Some(pick) = rove::spelled(doc, ev, &all)
                && !is(doc, ".is-many")
                && let Some(nth) = all.iter().position(|it| *it == pick && *it != target)
            {
                picks(doc, pick, nth, false);
            }
        }
        Some(Key::Up | Key::Down | Key::PageUp | Key::PageDown) if is(doc, ".ask-number") => {
            taken(ev);
            let Some((n, all, is)) = number_of(doc, at) else { return };
            if let Some(to) = amount::stepped(&all, is, ev.key) {
                gives(doc, at, n, Some(vec![bare(&all, to)]));
            }
        }
        Some(key @ (Key::Left | Key::Right | Key::Up | Key::Down)) if is(doc, ".ask-day") => {
            taken(ev);
            let by = match key {
                Key::Left => -1,
                Key::Right => 1,
                Key::Up => -7,
                _ => 7,
            };
            days(doc, at, by);
        }
        Some(_) if is(doc, ".ask-one") => {
            let each = format!("{OPEN} .ask-one");
            let one = !is(doc, ".is-many");
            if rove::along(doc, ev, ev.current, &each, [&[Key::Left, Key::Up], &[Key::Right, Key::Down]])
                && let Some(pick) = doc.focused().filter(|it| one && *it != target)
                && let Some(nth) = within(doc, at, &each).iter().position(|it| *it == pick)
            {
                picks(doc, pick, nth, false);
            }
        }
        _ => {}
    }
}

/// What was given goes to its agent.
fn sends(doc: &mut Document, from: NodeId) {
    let Some(at) = card_of(doc, from) else { return };
    let Some(card) = doc.state::<Card>(at).filter(|it| it.asks()) else { return };
    let Some((thing, id, nth)) = card.place else { return };
    if let Some(asks) = card.asks.clone() {
        let all = (0..card.count()).map(|n| card.answer(n)).collect();
        return answers(doc, &asks, all);
    }
    let (back, files) = card.back();
    let words = back.says();
    if card.over_box.is_some() {
        return hand(doc, move |n| {
            n.act(|d| {
                d.fills_card(thing, id.item, nth, None);
                d.say_back(thing, &words, files);
            });
            talk::sent(n, thing);
        });
    }
    let Some((is, was)) = stood(doc, at) else { return };
    if let Some(card) = doc.state_mut::<Card>(at) {
        card.came = Some(card.held.open);
    }
    hand(doc, move |n| {
        talk::looks_at(n, thing, is, true);
        n.act(|d| {
            // First, so that the disk has it in one place at every moment.
            d.fills_card(thing, id.item, nth, None);
            d.say_back(thing, &words, files);
        });
        n.focus_box();
        n.later(move |doc, _| draws_up(doc, at, was));
    });
}

/// Each of the questions that its agent waits for hears its own.
fn answers(doc: &mut Document, asks: &Asks, all: Vec<Answer>) {
    let (thing, all) = (asks.thing, asks.ids.iter().copied().zip(all).collect::<Vec<_>>());
    let root = doc.root();
    if let Some(kept) = doc.state_mut::<Kept>(root) {
        kept.asks.remove(&thing);
    }
    hand(doc, move |n| {
        n.act_then_type(|d| {
            for (id, answer) in all {
                d.fills_card(thing, ItemId(id.0), 0, None);
                match answer {
                    Answer::Words(words) => d.answer_in_words(thing, id, &words),
                    answer => d.answer(thing, id, answer),
                }
            }
        });
    });
}

/// Which question of a card is open over the box of this talk: what is typed there is for that one.
pub fn open_over(doc: &Document, to: ThingId) -> Option<AskId> {
    over_boxes(doc).into_iter().find_map(|it| {
        let card = doc.state::<Card>(doc.parent(it)?)?;
        let asks = card.asks.as_ref()?;
        asks.ids.get(card.held.open).copied().filter(|_| asks.at == to)
    })
}

/// The person wrote in the box instead: that is for the one that is open, as one of its answers when it is called so or by its
/// number. Then the next one that nobody touched opens, and with the last of them all of it goes.
pub fn answers_in_words(nova: &mut Nova, (thing, first): (ThingId, AskId), words: String) {
    nova.later(move |doc, _| {
        let is = |it: &Card| it.asks.as_ref().is_some_and(|it| it.thing == thing);
        let cards = over_boxes(doc).into_iter();
        let at = cards.filter_map(|it| doc.parent(it)).find(|it| doc.state::<Card>(*it).is_some_and(is));
        let Some((at, card)) = at.and_then(|at| Some((at, doc.state::<Card>(at)?))) else {
            // It went in this very moment, and the words are not lost with it.
            return hand(doc, move |n| n.act(|d| d.answer_in_words(thing, first, &words)));
        };
        let n = card.held.open;
        let called = match card.question(n).map(|it| &it.field) {
            Some(Field::List { all, .. }) => {
                let nth = || words.parse::<usize>().ok()?.checked_sub(1).filter(|it| *it < all.len());
                let called = all.iter().position(|it| it.name.to_lowercase() == words.to_lowercase()).or_else(nth);
                called.map(|it| all[it].name.clone())
            }
            _ => None,
        };
        gives(doc, at, n, Some(vec![called.unwrap_or(words)]));
        let Some(card) = doc.state::<Card>(at) else { return };
        if let Some(next) = card.next().or_else(|| card.untouched()) {
            return opens(doc, at, next);
        }
        let all = (0..card.count()).map(|n| card.answer(n)).collect();
        if let Some(asks) = card.asks.clone() {
            answers(doc, &asks, all);
        }
    });
}

/// The card and where it stands, which the talk keeps when it gets higher or lower. And how it was.
fn stood(doc: &mut Document, at: NodeId) -> Option<((NodeId, f32), Stood)> {
    let card = drawn_in(doc, at, ".ask-card")?;
    let is = doc.rect(card).raw();
    let mut was = Stood { high: is.h, rows: vec![], by: 0.0 };
    let [slot, line] = [".ask-slot", ".ask-line"].map(|it| doc.parent(drawn_in(doc, at, it)?));
    if let (Some(slot), Some(line)) = (slot, line) {
        was.by = doc.box_size(slot).h - doc.box_size(line).h;
        let rows = doc.parent(slot).map(|it| doc.children(it).to_vec()).unwrap_or_default();
        was.rows = rows.into_iter().skip_while(|it| *it != slot).skip(1).collect();
    }
    Some(((card, is.y), was))
}

/// It got lower. The lines under the one that was open, its edge, and what stands under it in this answer go up together, as the
/// rows of the talk under that do.
fn draws_up(doc: &mut Document, at: NodeId, was: Stood) {
    let Some(card) = drawn_in(doc, at, ".ask-card").filter(|_| !crate::pace::at_once(doc)) else { return };
    // Asked for where it stands it is laid out first.
    let by = was.high - doc.rect(card).raw().h;
    for row in was.rows.into_iter().filter(|it| doc.contains(*it)).collect::<Vec<_>>() {
        glide::goes(doc, row, Vec2::new(0.0, was.by), SLIDES);
    }
    if by <= 0.0 {
        return;
    }
    if let Some(ground) = drawn_in(doc, card, ".ask-ground") {
        glide::draws_up(doc, ground, by);
    }
    let mut node = at;
    while let Some(up) = doc.parent(node).filter(|_| !doc.has_class(node, "talk-row")) {
        for under in doc.children(up).iter().copied().skip_while(|it| *it != node).skip(1).collect::<Vec<_>>() {
            glide::goes(doc, under, Vec2::new(0.0, by), SLIDES);
        }
        node = up;
    }
}

/// One line is left of it, over the box or where it stands in the talk, and its agent hears nothing.
fn puts_away(doc: &mut Document, from: NodeId) {
    let Some(at) = card_of(doc, from) else { return };
    let Some(card) = doc.state::<Card>(at).filter(|it| it.asks()) else { return };
    let Some((thing, ..)) = card.place else { return };
    if card.over_box.is_some() {
        let to = card.asks.as_ref().map_or(thing, |it| it.at);
        return aside::puts(doc, to);
    }
    folds(doc, at, true);
}

fn opens_again(doc: &mut Document, from: NodeId) {
    let Some(at) = card_of(doc, from) else { return };
    let Some(place) = doc.state::<Card>(at).filter(|it| it.is_left()).and_then(|it| it.place) else {
        return folds(doc, at, false);
    };
    match over_box(doc, place) {
        Some(at) => _ = enters(doc, at),
        None => hand(doc, move |n| aside::opens_card(n, place.0, AtBox::Card(place.1.item, place.2))),
    }
}

/// One that was folded in the talk before its agent went on is opened over the box.
pub fn unfolds(nova: &mut Nova, thing: ThingId, all: &[AtBox]) {
    for it in all {
        let AtBox::Card(item, nth) = *it else { continue };
        let is = nova.desk.in_cards(thing, item).find(|it| it.0 == nth);
        let held = is.and_then(|it| serde_json::from_str::<Held>(it.1).ok()).filter(|it| it.away == Some(true));
        let Some(held) = held.map(|it| Held { away: None, ..it }) else { continue };
        let is = serde_json::to_string(&held).ok().filter(|_| held.stays());
        nova.act(|d| d.fills_card(thing, item, nth, is));
        let place = (thing, RowId { item, part: Part::Item }, nth);
        nova.later(move |doc, _| {
            let root = doc.root();
            let held = doc.state_mut::<Kept>(root).and_then(|it| it.all.get_mut(&place));
            held.into_iter().for_each(|it| it.away = None);
        });
    }
}

/// The keyboard goes into the card that stands in this place over a box. False: none does.
pub fn enter_over(doc: &mut Document, place: NodeId) -> bool {
    let card = drawn_in(doc, place, ".over-card:not(.card-goes) .ask-card").and_then(|it| doc.parent(it));
    card.is_some_and(|at| enters(doc, at))
}

/// It is put away or opened again. The talk has to see how everything stood before that.
fn folds(doc: &mut Document, at: NodeId, away: bool) {
    let Some((thing, ..)) = doc.state::<Card>(at).and_then(|it| it.place) else { return };
    let Some((is, was)) = stood(doc, at) else { return };
    hand(doc, move |n| {
        talk::looks_at(n, thing, is, false);
        n.later(move |doc, _| {
            does(doc, at, |card| card.held.away = Some(away));
            draws_up(doc, at, was);
            if !away {
                enters(doc, at);
            }
        });
        if away {
            n.focus_box();
        }
    });
}

/// The person wants back what they said there. When it is what they gave to a card, that one has all of it, and comes into sight
/// however far up it stands. `writes`: to change it. False: no card has it, so it is changed as words.
pub fn comes_back(nova: &mut Nova, thing: ThingId, item: ItemId, given: (&str, &[String]), writes: bool) -> bool {
    let Some(back) = Back::read(given.0) else { return false };
    let Some((id, nth, form)) = nova.desk.form_of(thing, item, &back) else { return false };
    let (place, files) = ((thing, id, nth), given.1.to_vec());
    nova.later(move |doc, _| {
        let there = at_place(doc, place);
        let mut card = there.and_then(|at| doc.take_state::<Card>(at)).unwrap_or_else(|| Card::new(form, true));
        card.place = Some(place);
        if let Some(held) = doc.state::<Kept>(doc.root()).and_then(|it| it.all.get(&place).cloned()) {
            card.held = held;
        }
        card.holds(&back, &files);
        card.held.away = Some(false);
        keeps(doc, &card);
        notes(doc, &card);
        let root = doc.root();
        if let Some(kept) = doc.state_mut::<Kept>(root) {
            kept.wanted = Some((place, writes));
        }
        let Some(at) = there else {
            return soon(doc, move |n| n.act(|d| d.go_to(thing, Some(id.item))));
        };
        doc.set_state(at, card);
        shows(doc, at);
        is_wanted(doc, at);
    });
    true
}

/// It asks again, and somebody waits for that. Whoever draws it for the first time does so before it has a place in the talk: then
/// it is looked at once more when it has one.
fn is_wanted(doc: &mut Document, at: NodeId) {
    if !doc.is_attached(at) {
        doc.after_for(at, 0.0, move |doc| {
            if doc.is_attached(at) {
                is_wanted(doc, at);
            }
        });
        return;
    }
    let asks = |it: &&Card| it.open() && !it.is_away() && !it.is_left();
    let place = doc.state::<Card>(at).filter(asks).and_then(|it| it.place);
    let root = doc.root();
    let wanted = doc.state_mut::<Kept>(root).and_then(|it| it.wanted.take_if(|it| Some(it.0) == place));
    if let Some((_, writes)) = wanted {
        if writes {
            enters(doc, at);
        }
        comes_up(doc, at);
    }
}

/// All of it stands in sight over the box, or where there is no room for that the question that is open. The box lies over the
/// end of what one scrolls, and an answer can be higher than its window, with the card anywhere in it.
pub fn comes_up(doc: &mut Document, at: NodeId) {
    let Some(talk) = doc.closest(at, ".talk").filter(|_| doc.closest(at, ".dock").is_none()) else { return };
    let [Some(scroll), Some(dock)] = [".talk-scroll", ".dock"].map(|it| drawn_in(doc, talk, it)) else { return };
    let (top, end) = (doc.rect(scroll).raw().y + talk::GONE, doc.rect(dock).raw().y);
    let all = [Some(at), drawn_in(doc, at, ".ask-slot")].map(|it| it.map(|it| doc.rect(it).raw()));
    let Some(it) = all.into_iter().flatten().find(|it| it.h <= end - top) else { return };
    let by = (it.y - top).min(0.0) + (it.y + it.h - end).max(0.0);
    if by != 0.0 {
        doc.scroll_to(scroll, 0.0, doc.node(scroll).scroll.y + by, ScrollBehavior::Auto);
    }
}

/// The controls of the open question, in the order in which Tab goes through them.
fn controls(doc: &Document, at: NodeId) -> Vec<NodeId> {
    drawn_in(doc, at, OPEN).map(|it| within(doc, it, "button, input, textarea")).unwrap_or_default()
}

fn has_keys(doc: &mut Document, ev: &Event, on: bool) {
    let Some(at) = doc.parent(ev.current) else { return };
    let keys = on.then(|| Keys(controls(doc, at).iter().position(|it| *it == ev.target), None));
    let Some(mut card) = doc.take_state::<Card>(at) else { return };
    card.held.keys = keys;
    // The last one stays open when it is skipped. Who goes into it again wants it after all.
    let back = matches!(keys, Some(Keys(Some(_), _))) && card.held.skipped.remove(&card.held.open);
    keeps(doc, &card);
    if back {
        notes(doc, &card);
    }
    doc.set_state(at, card);
    if back {
        shows(doc, at);
    }
}

/// The row of an answer was drawn, with all cards that are in it.
pub fn stands(doc: &mut Document, row: NodeId, (thing, id): (ThingId, RowId), mut all: All) {
    for (nth, node) in within(doc, row, ".ask-card").into_iter().enumerate() {
        let filled = all.1.remove(&nth);
        let Some(at) = doc.parent(node) else { continue };
        let Some(card) = doc.state::<Card>(at) else { continue };
        // While it still comes there is less of it here than in the words of the row, and nobody answered that.
        let same = all.0.iter().position(|it| it.0 == *card.form).or((!card.whole).then_some(0));
        let heard = same
            .filter(|it| *it < all.0.len())
            .map(|it| if card.whole { all.0.remove(it).1 } else { all.0[it].1.clone() });
        let (place, heard) = ((thing, id, nth), heard.unwrap_or_default());
        if filled.is_some() && heard.back.as_ref().is_some_and(|it| !it.not_now) && heard.waits.is_none() {
            // Its agent has read it, so it stands in the talk for good.
            soon(doc, move |n| n.act(|d| d.fills_card(thing, id.item, nth, None)));
        }
        let kept = doc.state::<Kept>(doc.root()).and_then(|it| it.all.get(&place).cloned());
        settles(doc, at, place, heard, with(kept, filled));
    }
}

/// It knows where it stands now, what became of it, and what was filled in.
fn settles(doc: &mut Document, at: NodeId, place: Place, heard: Heard, held: Option<Held>) -> NodeId {
    let Some(mut card) = doc.take_state::<Card>(at) else { return at };
    let stood = card.place.replace(place).is_some() && !card.is_left();
    card.heard = heard;
    card.held = held.unwrap_or(card.held);
    card.held.given.resize(card.count(), None);
    let came = card.held.came.take().filter(|_| card.over().is_none());
    if let Some((back, files)) = card.heard.back.clone().zip(card.heard.waits.clone()) {
        card.holds(&back, &files);
        keeps(doc, &card);
    } else if let Some((back, files)) = came.and_then(|it| Some((Back::read(&it.words)?, it.files))) {
        card.holds(&back, &files);
        keeps(doc, &card);
        notes(doc, &card);
    }
    let left = card.is_left();
    if left && stood {
        leaves_from(doc, at, place);
    }
    let keys = card.held.keys.filter(|_| !left);
    doc.set_state(at, card);
    let node = shows(doc, at);
    // It was drawn anew while one was at it. Until then the old one has the keyboard, so this is asked now and not before.
    if let Some(Keys(nth, caret)) = keys.filter(|_| doc.focused().is_none()) {
        match nth.and_then(|it| controls(doc, at).get(it).copied()) {
            Some(it) => {
                doc.focus(it);
                caret.into_iter().for_each(|caret| doc.select_input_range(it, caret, caret));
            }
            None => _ = enters(doc, at),
        }
    }
    is_wanted(doc, at);
    node
}

/// Where one saw it last, when that was in sight.
fn leaves_from(doc: &mut Document, at: NodeId, place: Place) {
    let Some(card) = drawn_in(doc, at, ".ask-card") else { return };
    let Some(scroll) = doc.closest(at, ".talk-scroll") else { return };
    let (is, sees) = (doc.rect_now(card).raw(), doc.rect(scroll).raw());
    if is.y + is.h > sees.y && is.y < sees.y + sees.h {
        let root = doc.root();
        let mut kept = doc.take_state::<Kept>(root).unwrap_or_default();
        kept.leaves = Some((place, Vec2::new(is.x, is.y)));
        doc.set_state(root, kept);
    }
}

/// In the bubble of the person: what is not as it was guessed. The card has the rest.
pub fn bubble(doc: &mut Document, at: NodeId, back: &Back) -> NodeId {
    let own: Vec<_> =
        back.lines.iter().filter(|it| matches!(it.how, How::Changed | How::Given | How::Follows)).collect();
    let sums = back.lines.iter().any(|it| it.how == How::Follows);
    let guessed = back.lines.iter().any(|it| it.how == How::Guessed);
    let rest = match (own.is_empty(), guessed) {
        _ if back.not_now => "Not now",
        (true, true) => "Used the agent's guesses",
        (true, false) => "All skipped",
        (false, true) if sums => "The rest unchanged",
        (false, true) => "The rest as guessed",
        (false, false) if own.len() < back.lines.len() => "The rest skipped",
        (false, false) => "",
    };
    ui!(retain doc, at =>
        <div class="ask-back">
            for (n, it) in own.iter().enumerate(), key = n {
                <div><span>{&it.asks}</span><b>{day_of(&it.is).map_or_else(|| it.is.clone(), day)}</b></div>
            }
            if !rest.is_empty() { <div class="ask-rest" class:is-more={!own.is_empty()}>{rest}</div> }
        </div>
    )
}

/// So high it stands in for before it is drawn.
pub fn height(form: &Form) -> f32 {
    100.0 + 164.0 + 36.0 * form.lines.len().saturating_sub(1) as f32
}
