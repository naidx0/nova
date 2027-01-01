//! Windows of other programs, and tabs of the person's own Chrome, that they lend to agents: which they are, who works in
//! them now, and the way back. What happens in one is done by `nova_windows` and `nova_chrome`; here stands what the
//! person sees and presses in Nova.

mod choose;
mod opening;
mod picture;
mod tab;
#[cfg(test)]
pub mod tests;
mod view;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use nova_chrome::Tab;
use nova_desk::{Desk, View, words};
use nova_model::{
    Another, Answer, AskId, AskState, Lent, LentNeeds, Mark, Needs, PageAnswer, ThingId, Up, WindowAsk, WindowWant,
};
use nova_windows::{Ask, End, Holder, LentId, News, Open, Program, Right, Want, Windows};
use uuid::Uuid;

use crate::nova::{HERE, Nova};
use crate::over;
use crate::start::FACES;
use crate::talk::sees;
use picture::{Picture, Stage};

pub use choose::{NAME, answers, asks_to_open, choose, is_opening, meant, offers, opens_first, whole};
pub use tab::{carry, forget, knows};
pub use view::{Pane, SHEET, chips, lines};

#[derive(Default)]
pub struct Lending {
    /// There from the first time that something is lent or could be.
    windows: Option<Windows>,
    lent: Vec<One>,
    choice: Option<choose::Choice>,
    /// The window that a yes to a question lends. None when it is not clear.
    fits: HashMap<AskId, Option<Open>>,
    fits_at: f64,
    opening: opening::Opening,
    /// When a question that stood there began to mean another window.
    turned: HashMap<AskId, f64>,
    /// What agents wait for, and in which window.
    asked: HashMap<Uuid, (LentId, u64)>,
    /// What each engine knows of.
    told: HashMap<String, Vec<Lent>>,
    /// A broken road still needs a report even if its last loan goes away before the next picture.
    report: HashSet<String>,
    chrome: tab::Chrome,
    /// What is open on the computer of a test. Never what really is.
    #[cfg(test)]
    pretend: Vec<Open>,
    /// This Mac shows it no other program.
    #[cfg(test)]
    blind: bool,
    /// What the person took, gave back and ended.
    #[cfg(test)]
    did: Vec<&'static str>,
}

/// Where an agent works.
#[derive(Clone)]
enum At {
    /// A window, with its living picture beside the talk.
    Window(nova_windows::WindowId, Rc<Stage>),
    /// Chrome shows it, and says itself that it is lent. The number is that of `nova_chrome::Door`.
    Tab(Tab, u64),
}

/// What the host showed between pictures while the person held a window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Between {
    Neither,
    Rested,
    Started,
}

/// What is lent.
struct One {
    id: LentId,
    to: ThingId,
    at: At,
    name: String,
    program: String,
    of: Option<Program>,
    /// The person lends every window of its program to this thread. It stands with each of them and nowhere else, so it is
    /// over with the last one, with the session and with this Nova.
    whole: bool,
    /// Those of them that were open already, for what is new comes along by itself.
    there: HashSet<nova_windows::WindowId>,
    held: Holder,
    /// Returns whose already posted tab news has yet to drain.
    returning: usize,
    /// The turn of its agent went on when this was looked at last.
    works: bool,
    between: Between,
    /// The thread was there. A new one is not until something is said.
    known: bool,
    /// Made small, so that its picture stands still.
    small: bool,
    /// The system does not let Nova show it.
    unseen: bool,
    /// A press that needs the person's own mouse, and waits for their word.
    mouse: Option<String>,
    /// What it does in a moment, unless the person stops it.
    soon: Option<String>,
    /// Why only the person can go on.
    turn: Option<String>,
    /// Either of them as the question that its engine asks for it, wherever the person looks.
    needs: Option<LentNeeds>,
}

impl One {
    fn new(id: LentId, to: ThingId, at: At, name: &str, program: &str) -> Self {
        Self {
            id,
            to,
            at,
            name: name.into(),
            program: program.into(),
            of: None,
            whole: false,
            there: HashSet::new(),
            held: Holder::Nobody,
            returning: 0,
            works: false,
            between: Between::Neither,
            known: false,
            small: false,
            unseen: false,
            mouse: None,
            soon: None,
            turn: None,
            needs: None,
        }
    }

    fn window(&self) -> Option<nova_windows::WindowId> {
        if let At::Window(id, _) = &self.at { Some(*id) } else { None }
    }

    fn stage(&self) -> Option<&Rc<Stage>> {
        if let At::Window(_, stage) = &self.at { Some(stage) } else { None }
    }

    fn tab(&self) -> Option<&Tab> {
        if let At::Tab(tab, _) = &self.at { Some(tab) } else { None }
    }
}

fn seen(nova: &Nova) -> &Lending {
    nova.see()
}

fn lending(nova: &mut Nova) -> &mut Lending {
    nova.my()
}

fn one_mut(nova: &mut Nova, id: LentId) -> Option<&mut One> {
    lending(nova).lent.iter_mut().find(|it| it.id == id)
}

fn tab_of(nova: &Nova, id: LentId) -> Option<Tab> {
    seen(nova).lent.iter().find(|it| it.id == id)?.tab().cloned()
}

/// The windows of this thread, in the order in which they were lent.
fn windows_of(nova: &Nova, thread: ThingId) -> impl Iterator<Item = &One> {
    seen(nova).lent.iter().filter(move |it| it.to == thread && it.window().is_some())
}

/// And its tabs of Chrome.
fn tabs_of(nova: &Nova, thread: ThingId) -> impl Iterator<Item = &One> {
    seen(nova).lent.iter().filter(move |it| it.to == thread && it.tab().is_some())
}

/// What this thread was lent last: its name, and whether it is a window that can stand beside a talk. A tab of Chrome cannot.
pub fn lent_last(nova: &Nova, thread: ThingId) -> Option<(&str, bool)> {
    let one = seen(nova).lent.iter().rfind(|it| it.to == thread)?;
    Some((&one.name, one.window().is_some()))
}

/// The window that its agent works in now, and why only the person can go on there.
pub fn at_work(nova: &Nova, thread: ThingId) -> Option<(&str, Option<&str>)> {
    let one = windows_of(nova, thread).filter(|it| it.turn.is_some() || works(&nova.desk, it)).last()?;
    Some((&one.name, one.turn.as_deref()))
}

/// What the pane beside this thread is called: the one window it shows, or how many.
pub fn called(nova: &Nova, thread: ThingId) -> String {
    let mut all = windows_of(nova, thread);
    match (all.next(), all.count()) {
        (None, _) => words::WINDOWS.into(),
        (Some(one), 0) => one.name.clone(),
        (_, more) => format!("{} windows", more + 1),
    }
}

fn works(desk: &Desk, one: &One) -> bool {
    desk.thing(one.to).is_some_and(|t| busy(t.mark, one))
}

fn busy(mark: Mark, one: &One) -> bool {
    match mark {
        Mark::Working { .. } => true,
        // That it is the person's turn is asked by the window, and no agent waits for the answer.
        Mark::Asks => !one.needs.as_ref().is_some_and(|it| it.what == Needs::Turn),
        _ => false,
    }
}

impl Lending {
    pub(crate) fn changed(&mut self, desk: &Desk, to: ThingId, before: Mark, after: Mark) {
        for one in &mut self.lent {
            if one.to != to
                || one.window().is_none()
                || one.held != Holder::Person
                || one.mouse.is_some()
                || one.between == Between::Started
                || one.needs.as_ref().is_some_and(|it| desk.is_answering(to, it.id))
            {
                continue;
            }
            // The desk can lag a handoff. Only an observed rest can stand in for a resting picture.
            if busy(before, one) && !busy(after, one) && works(desk, one) {
                one.between = Between::Rested;
            } else if matches!(after, Mark::Working { .. })
                && !busy(before, one)
                && !works(desk, one)
                && (one.between == Between::Rested || !one.works && (one.turn.is_none() || one.needs.is_some()))
            {
                one.between = Between::Started;
            }
        }
    }
}

/// Its question stands in the thread now.
fn is_asked(nova: &Nova, one: &One) -> bool {
    one.needs.as_ref().is_some_and(|it| nova.desk.asked(one.to, it.id) == Some(&AskState::Open))
}

/// What the window waits for, for the person who may sit somewhere else. `works`: its agent does.
fn wants(nova: &Nova, one: &One, works: bool) -> Option<LentNeeds> {
    let before = one.needs.as_ref();
    let (what, text) = match (&one.mouse, &one.turn) {
        (Some(what), _) => (Needs::Mouse, format!("Let Nova use your mouse {what}?")),
        // Not before its agent rests: until then nobody waits.
        (None, Some(why)) if !works => (Needs::Turn, why.clone()),
        _ => return None,
    };
    if let Some(it) = before.filter(|it| it.what == what) {
        return Some(it.clone());
    }
    let here = nova.desk.computers().into_iter().find(|it| it.road == Some(HERE)).map_or("", |it| it.name);
    let place = if here.is_empty() { String::new() } else { format!(" on {here}") };
    Some(LentNeeds { id: AskId::new(), what, text, why: format!("In \"{}\"{place}.", one.name) })
}

/// The person answered it, here or anywhere else.
fn answered(nova: &mut Nova, id: LentId, what: Needs, yes: bool) {
    let Some(one) = one_mut(nova, id) else { return };
    one.needs = None;
    match what {
        Needs::Mouse => {
            one.mouse = None;
            let_mouse(nova, id, yes);
        }
        Needs::Turn => let_go_on(nova, id),
    }
}

/// A yes under the picture. When its question stands in the thread, this is the answer to that.
fn answers_it(nova: &mut Nova, id: LentId, what: Needs) {
    let Some(one) = seen(nova).lent.iter().find(|it| it.id == id) else { return };
    match one.needs.as_ref().filter(|it| it.what == what && is_asked(nova, one)) {
        Some(it) => {
            let (to, ask) = (one.to, it.id);
            nova.act(|d| d.answer(to, ask, Answer::Picked(vec![0])));
        }
        None => answered(nova, id, what, true),
    }
}

fn windows(nova: &mut Nova) -> Windows {
    if let Some(there) = &seen(nova).windows {
        return there.clone();
    }
    let post = nova.post();
    let made = Windows::new(move |id, news| post.send(move |n| hears(n, id, news)));
    made.letters(FACES[0].data);
    lending(nova).windows.insert(made).clone()
}

/// Whether this Mac does not show Nova other programs yet.
pub fn blind(nova: &Nova) -> bool {
    #[cfg(test)]
    return seen(nova).blind;
    #[cfg(not(test))]
    {
        let _ = nova;
        !nova_windows::allowed(Right::See)
    }
}

/// The person pressed to let it. The system asks them only once, so it is said where to find it later.
pub fn asks(nova: &mut Nova) {
    #[cfg(test)]
    lending(nova).did.push("asks");
    #[cfg(not(test))]
    nova_windows::asks_for(Right::See);
    if blind(nova) {
        nova.tell(
            "Turn on Nova in System Settings, Privacy & Security, Screen & System Audio Recording, then restart Nova.",
        );
    }
}

/// What could be lent.
fn open(nova: &mut Nova) -> Vec<Open> {
    #[cfg(test)]
    return seen(nova).pretend.clone();
    #[cfg(not(test))]
    {
        #[allow(unused_mut, reason = "only a walk leaves some out")]
        let mut all = windows(nova).open();
        // A window that only a program drives never lends those of the person: this says which it brought along.
        #[cfg(feature = "harness")]
        {
            let only = std::env::var("NOVA_WINDOWS").ok();
            all.retain(|it| only.as_ref().is_some_and(|only| it.name.contains(only)));
        }
        all
    }
}

/// The one that lies in front, without Nova's own. None when Nova cannot reach that one.
pub fn front(nova: &mut Nova) -> Option<Open> {
    open(nova).into_iter().next().filter(|it| it.no.is_none())
}

/// Pictures it when that is called, which takes a moment.
pub fn pictures(
    nova: &mut Nova,
    of: nova_windows::WindowId,
) -> impl FnOnce() -> Result<Vec<u8>, String> + Send + use<> {
    #[cfg(test)]
    lending(nova).did.push("picture");
    let windows = windows(nova);
    move || if cfg!(test) { Ok(vec![]) } else { windows.picture(of) }
}

fn begin(nova: &mut Nova, window: nova_windows::WindowId) -> Result<LentId, String> {
    #[cfg(test)]
    {
        let there = seen(nova).pretend.iter().any(|it| it.id == window);
        there.then(|| LentId(Uuid::from_u128(window.0 as u128))).ok_or("This window was closed.".into())
    }
    #[cfg(not(test))]
    windows(nova).lend(window)
}

/// Lends it to this thread. When a question waited for that, this is the answer.
fn lend(nova: &mut Nova, window: &Open, to: ThingId, ask: Option<AskId>) {
    lend_as(nova, window, to, ask, is_whole(nova, to, window.of));
}

/// `whole`: and every other window of its program until this session is over.
fn lend_as(nova: &mut Nova, window: &Open, to: ThingId, ask: Option<AskId>, whole: bool) {
    let id = match begin(nova, window.id) {
        Ok(id) => id,
        Err(why) => return nova.tell(why),
    };
    if whole && !is_whole(nova, to, window.of) {
        let there: HashSet<_> = open(nova).iter().filter(|it| it.of == window.of).map(|it| it.id).collect();
        its_program(nova, to, window.of, |one| (one.whole, one.there) = (true, there.clone()));
        let mut one = made(nova, id, window, to, true);
        one.there = there;
        lent_now(nova, one, ask);
        return nova.focus_box();
    }
    let one = made(nova, id, window, to, whole);
    lent_now(nova, one, ask);
    nova.focus_box();
}

fn made(nova: &mut Nova, id: LentId, window: &Open, to: ThingId, whole: bool) -> One {
    let at = At::Window(window.id, Rc::new(Stage::new(windows(nova), id, nova.window)));
    One { of: window.of, whole, ..One::new(id, to, at, &window.name, &window.program) }
}

fn is_whole(nova: &Nova, to: ThingId, of: Option<Program>) -> bool {
    of.is_some() && windows_of(nova, to).any(|it| it.whole && it.of == of)
}

/// Each window of this program that the thread has.
fn its_program(nova: &mut Nova, to: ThingId, of: Option<Program>, does: impl FnMut(&mut One)) {
    if of.is_some() {
        lending(nova).lent.iter_mut().filter(|it| it.to == to && it.of == of).for_each(does);
    }
}

/// The person takes a whole program back.
fn take_program(nova: &mut Nova, to: ThingId, of: Program) {
    let mut all = vec![];
    its_program(nova, to, Some(of), |one| {
        one.whole = false;
        all.push(one.id);
    });
    all.into_iter().for_each(|id| end(nova, id));
}

/// The one way to end it. Of a program that is lent whole all windows go.
fn stop(nova: &mut Nova, id: LentId) {
    let whole = seen(nova).lent.iter().find(|it| it.id == id && it.whole);
    match whole.and_then(|it| Some((it.to, it.of?))) {
        Some((to, of)) => take_program(nova, to, of),
        None => end(nova, id),
    }
}

/// An agent wants another window of a program that is lent whole.
pub fn another(nova: &mut Nova, road: &str, it: &Another) {
    let ok = nova.road_for(it.to) == Some(road) && takes(nova, it.to, &it.name);
    nova.ask_road(road, Up::Paged { id: it.id, answer: PageAnswer { ok, ..Default::default() } });
}

/// It has it without a question when it is one of that program, and one more fits.
fn takes(nova: &mut Nova, to: ThingId, words: &str) -> bool {
    let mut all = open(nova);
    all.retain(|it| seen(nova).lent.iter().all(|one| one.window() != Some(it.id)));
    let fits = nova_windows::meant(&all, words).filter(|it| is_whole(nova, to, it.of));
    fits.is_some_and(|it| takes_one(nova, to, it))
}

/// What a program opened of its own while an agent worked in it goes with the others.
fn comes_along(nova: &mut Nova, id: LentId) {
    let one = seen(nova).lent.iter().find(|it| it.id == id && it.whole);
    let Some((to, of)) = one.map(|it| (it.to, it.of)) else { return };
    let mut all = open(nova);
    all.retain(|it| it.of == of);
    let known = |nova: &Nova, it: &Open| {
        windows_of(nova, to).any(|one| one.window() == Some(it.id) || one.of == of && one.there.contains(&it.id))
    };
    let new: Vec<_> = all.iter().filter(|it| it.no.is_none() && !known(nova, it)).collect();
    for it in new {
        takes_one(nova, to, it);
    }
    let there: HashSet<_> = all.iter().map(|it| it.id).collect();
    its_program(nova, to, of, |one| one.there.clone_from(&there));
}

fn takes_one(nova: &mut Nova, to: ThingId, window: &Open) -> bool {
    let many = seen(nova).lent.iter().filter(|it| it.window().is_some()).count();
    if many >= nova_windows::MOST {
        return false;
    }
    let Ok(id) = begin(nova, window.id) else { return false };
    // Nobody chose this one by hand, so what it sends or deletes for good waits a moment for the person.
    #[cfg(test)]
    lending(nova).did.push("warns");
    windows(nova).warns(id);
    let one = made(nova, id, window, to, true);
    lent_now(nova, one, None);
    true
}

/// From over a program: Nova may work in this one until it has answered.
pub fn lends(nova: &mut Nova, window: &Open, to: ThingId) {
    let all: Vec<_> = windows_of(nova, to).map(|it| (it.id, it.window() == Some(window.id))).collect();
    all.iter().filter(|it| !it.1).for_each(|it| end(nova, it.0));
    if !all.iter().any(|it| it.1) {
        lend(nova, window, to, None);
        let mine = windows_of(nova, to).map(|it| it.id).last();
        let Some(id) = mine else { return };
        windows(nova).warns(id);
        // For the message that goes out with it. When that is refused nobody has the window.
        one_mut(nova, id).into_iter().for_each(|one| one.works = true);
    }
}

fn lent_now(nova: &mut Nova, one: One, ask: Option<AskId>) {
    let to = one.to;
    lending(nova).lent.push(one);
    // Before the answer: the engine looks for it when it hears the yes.
    tell_lent(nova);
    if let Some(ask) = ask {
        nova.act(|d| d.answer(to, ask, Answer::Picked(vec![0])));
    }
}

/// The living picture beside the thread, when one looks at that. One types on where one was.
fn show(nova: &mut Nova, to: ThingId) {
    let shown = nova.desk.tab().is_some_and(|tab| tab.pane_of(View::Windows(to)).is_some());
    if nova.desk.front().thing() == Some(to) && !shown {
        nova.act_then_type(|d| d.go(View::Windows(to)));
    }
}

fn take(nova: &mut Nova, id: LentId) {
    #[cfg(test)]
    lending(nova).did.push("take");
    match tab_of(nova, id) {
        Some(tab) => tab.take(),
        None => windows(nova).take(id),
    }
}

fn give_back(nova: &mut Nova, id: LentId) {
    #[cfg(test)]
    lending(nova).did.push("give back");
    match tab_of(nova, id) {
        Some(tab) => tab.give_back(),
        None => windows(nova).give_back(id),
    }
    // What the window says itself can come after the agent has begun. Whoever gives it back again then cuts that off.
    if let Some(one) = one_mut(nova, id) {
        one.held = Holder::Nobody;
        one.between = Between::Neither;
    }
}

fn let_mouse(nova: &mut Nova, id: LentId, yes: bool) {
    #[cfg(test)]
    lending(nova).did.push(if yes { "mouse" } else { "no mouse" });
    windows(nova).let_mouse(id, yes);
}

/// The person does not lend it any more.
fn end(nova: &mut Nova, id: LentId) {
    #[cfg(test)]
    lending(nova).did.push("end");
    match tab_of(nova, id) {
        Some(tab) => tab.end(),
        None => windows(nova).end(id),
    }
}

/// The person is done there, and the agent hears it.
fn let_go_on(nova: &mut Nova, id: LentId) {
    give_back(nova, id);
    let Some(one) = one_mut(nova, id) else { return };
    (one.turn, one.needs) = (None, None);
    let (to, says) = (one.to, if one.tab().is_some() { words::GO_ON } else { words::GO_ON_WINDOW });
    nova.act(|d| d.go_on(to, says));
}

/// What a lent window says of itself. A tab says the same in words of its own: see `tab`.
fn hears(nova: &mut Nova, id: LentId, news: News) {
    let Some(one) = one_mut(nova, id) else { return };
    match news {
        News::Held(_) | News::YourTurn(_) if one.returning != 0 => {}
        News::Held(held) => {
            one.between = Between::Neither;
            (one.held, one.mouse, one.soon) = (held, None, None);
            if let Holder::Agent(_) = held {
                (one.turn, one.works) = (None, true);
            } else if held == Holder::Nobody && one.tab().is_some() {
                one.turn = None;
            }
            if one.turn.is_none() {
                one.needs = None;
            }
        }
        News::Step(words) => {
            let by = one.to;
            sees::does(nova, by, words.replace('"', ""));
        }
        News::Before { png, press } => {
            let by = one.to;
            press.into_iter().for_each(|at| sees::presses(nova, by, at));
            sees::came(nova, by, None, move || png);
        }
        // Another one is another question, also with the same words.
        // A cancelled press may finish after the person took the window.
        News::Mouse(None) if one.window().is_some() && one.mouse.is_none() => {}
        News::Mouse(words) => {
            one.between = Between::Neither;
            (one.mouse, one.needs) = (words, None);
        }
        News::Soon(words) => {
            let comes = words.is_some();
            one.soon = words;
            if comes {
                over::shows(nova);
            }
        }
        News::YourTurn(_) if one.tab().is_some() && one.held != Holder::Person => {}
        News::YourTurn(why) => {
            one.between = Between::Neither;
            (one.turn, one.needs) = (Some(why), None);
        }
        News::Name(name) => one.name = name,
        News::Small(small) => one.small = small,
        News::Unseen(unseen) => one.unseen = unseen,
        News::Gone(_) => {
            lending(nova).lent.retain(|it| it.id != id);
            tell_lent(nova);
        }
    }
}

/// Its agent waits until the person did something in a window.
pub fn waits_there(nova: &Nova, by: ThingId) -> bool {
    seen(nova).lent.iter().any(|it| it.to == by && it.turn.is_some())
}

/// Where this window works beside its session comes in front, or its session with what stands there of a tab of Chrome.
/// False: it is not lent here.
pub fn in_front(nova: &mut Nova, id: nova_model::LentId) -> bool {
    let one = seen(nova).lent.iter().find(|it| it.id.0 == id.0);
    let Some((to, picture)) = one.map(|it| (it.to, it.window().is_some())) else { return false };
    let to = if picture { View::Windows(to) } else { View::Thing(to) };
    nova.act_then_type(|d| d.go(to));
    true
}

/// The person looks for it, perhaps at another computer.
pub fn asked_for(nova: &mut Nova, road: &str, id: Uuid, lent: nova_model::LentId) {
    let ok = in_front(nova, lent);
    let text = if ok { String::new() } else { "This window is no longer shared.".into() };
    nova.ask_road(road, Up::Paged { id, answer: PageAnswer { ok, text, ..Default::default() } });
}

/// An agent wants something of a window that is lent here.
pub fn asked(nova: &mut Nova, road: &str, ask: WindowAsk) {
    let WindowAsk { id, lent, limit, want } = ask;
    let lent = LentId(lent.0);
    let Some(to) = seen(nova).lent.iter().find(|it| it.id == lent).map(|it| it.to) else {
        let text = "The person does not lend this any more.".into();
        return nova.ask_road(
            road,
            Up::Paged { id, answer: PageAnswer { ok: false, text, pictures: vec![], ..Default::default() } },
        );
    };
    let (limit, post) = (Duration::from_millis(limit.into()), nova.post());
    let done = move |answer| {
        post.send(move |n| {
            if lending(n).asked.remove(&id).is_some() {
                sees::does(n, to, String::new());
            }
            // Before the answer: the engine says it with that.
            comes_along(n, lent);
            n.ask(to, Up::Paged { id, answer });
        });
    };
    let remember = |nova: &mut Nova, run| {
        if let Some(run) = run {
            let asked = &mut lending(nova).asked;
            asked.retain(|_, (other, _)| *other != lent);
            asked.insert(id, (lent, run));
        }
    };
    if let Some(tab) = tab_of(nova, lent) {
        return remember(nova, tab::ask(&tab, to, want, limit, done));
    }
    let needs = if matches!(want, WindowWant::Look) { [Right::See; 2] } else { [Right::Press, Right::See] };
    let done = {
        let post = nova.post();
        move |answer: PageAnswer| {
            if !answer.ok {
                post.send(move |n| shut(n, to, needs));
            }
            done(answer);
        }
    };
    let want = match want {
        WindowWant::Look => Want::Look { all: false },
        WindowWant::Run { program } => Want::Run { program },
    };
    let run = windows(nova).ask_run(lent, Ask { by: to.0, want, limit }, move |answer| {
        done(PageAnswer {
            ok: answer.end == End::Done,
            text: answer.text,
            pictures: answer.pictures,
            seen: answer.seen,
            ..Default::default()
        });
    });
    remember(nova, run);
}

/// It did not work. When that is because this Mac does not allow it, the talk says so to the person, too.
fn shut(nova: &mut Nova, to: ThingId, needs: [Right; 2]) {
    if let Some(what) = needs.into_iter().find(|it| !over::rights::has(nova, *it)) {
        over::rights::wants(nova, to, what);
    }
}

/// Whoever asked does not wait any more.
pub fn cut(nova: &mut Nova, id: Uuid) {
    if let Some(&(lent, run)) = seen(nova).asked.get(&id) {
        match tab_of(nova, lent) {
            Some(tab) => tab.cut_run(run),
            None => windows(nova).cut_run(lent, run),
        }
    }
}

/// The engine at the end of this road is gone, and with it whoever worked in a window. The next one there knows of none.
pub fn left(nova: &mut Nova, road: &str) {
    // Even the first Held can still be in the post when the road closes.
    let its = seen(nova).lent.iter().filter(|it| nova.road_for(it.to) == Some(road));
    let its: Vec<_> = its.filter(|it| it.tab().is_some() || it.held != Holder::Nobody).map(|it| it.id).collect();
    for id in its {
        give_back(nova, id);
        let Some(one) = one_mut(nova, id).filter(|it| it.tab().is_some()) else { continue };
        (one.turn, one.needs) = (None, None);
        // Ignore handoffs already in the queue, including this listen's snapshot. A new ask posts after this.
        one.returning += 1;
        nova.post().send(move |n| {
            if let Some(one) = one_mut(n, id) {
                one.returning -= 1;
            }
        });
    }
    if seen(nova).told.contains_key(road) {
        let loans = lending(nova);
        if loans.told.remove(road).is_some_and(|last| !last.is_empty()) {
            loans.report.insert(road.to_owned());
        }
    }
}

/// Escape takes back whatever an agent works in now. False when that is nothing.
pub fn escape(nova: &mut Nova) -> bool {
    let at_work = seen(nova).lent.iter().filter(|it| matches!(it.held, Holder::Agent(_)));
    let all: Vec<LentId> = at_work.map(|it| it.id).collect();
    all.iter().for_each(|id| take(nova, *id));
    !all.is_empty()
}

/// The window of Nova closes: nothing is lent any more.
pub fn leave(nova: &mut Nova) {
    if seen(nova).lent.is_empty() {
        return;
    }
    let all: Vec<LentId> = seen(nova).lent.iter().map(|it| it.id).collect();
    all.into_iter().for_each(|id| end(nova, id));
    lending(nova).lent.clear();
}

/// Each engine hears which windows its threads have.
fn tell_lent(nova: &mut Nova) {
    let loans = seen(nova);
    let roads = loans.told.keys().chain(&loans.report);
    let mut now: HashMap<String, Vec<Lent>> = roads.map(|road| (road.clone(), vec![])).collect();
    for one in &seen(nova).lent {
        let Some(road) = nova.road_for(one.to) else { continue };
        let (name, program) = (one.name.clone(), one.program.clone());
        let (id, tab, needs) = (nova_model::LentId(one.id.0), one.tab().is_some(), one.needs.clone());
        let lent = Lent { id, to: one.to, name, program, tab, whole: one.whole, needs };
        now.entry(road.to_owned()).or_default().push(lent);
    }
    let all: Vec<Lent> = now.values().flatten().cloned().collect();
    if nova.desk.lent != all {
        nova.desk.lent = all;
    }
    if seen(nova).told == now {
        return;
    }
    let loans = lending(nova);
    loans.report.clear();
    let before = std::mem::replace(&mut loans.told, now.clone());
    for (road, lent) in now {
        if before.get(&road) != Some(&lent) {
            nova.ask_road(&road, Up::Lent(lent));
        }
    }
}

/// Before each picture, and before anything of the desk goes to an engine. Gives when the next one is due though nothing
/// happens. Nothing is touched when nothing is different: whoever touches it is drawn again.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    let all: Vec<LentId> = seen(nova).lent.iter().map(|it| it.id).collect();
    for id in all {
        let Some(one) = seen(nova).lent.iter().find(|it| it.id == id) else { continue };
        let (to, was, known) = (one.to, one.works, one.known);
        let now = works(&nova.desk, one) || nova.small && was && nova.desk.is_saying(to);
        let there = nova.desk.thing(to).map(|it| it.settled);
        // An answer on its way looks like work already, and is no new turn that would take the question back.
        let answers = one.needs.as_ref().is_some_and(|it| nova.desk.is_answering(to, it.id));
        // Someone who has to do something there, or took it, keeps it until they are done, or say something else to the agent.
        let waits = one.turn.is_some() || one.held == Holder::Person;
        let began = if one.window().is_some() && one.held == Holder::Person {
            one.between == Between::Started
        } else {
            now && !was
        };
        let free = !answers && one.held != Holder::Nobody && if waits { began } else { !now };
        let answer = one.needs.as_ref().and_then(|it| match nova.desk.asked(to, it.id) {
            Some(AskState::Answered(answer)) => Some((it.what, *answer == Answer::Picked(vec![0]))),
            _ => None,
        });
        // One that was lent in a new tab goes with it, when nothing was said there.
        let open =
            || nova.desk.tabs().iter().any(|tab| tab.inside.iter().chain([&tab.main]).any(|it| it.thing() == Some(to)));
        let left = || known || !open();
        // What was lent from over a program was for that one message.
        let did = nova.small && was && !now && one.turn.is_none();
        let (new, over) = (!known && there.is_some(), there.unwrap_or_else(left) || did);
        let picture = one.window().is_some();
        if (now != was || new || one.between != Between::Neither)
            && let Some(one) = one_mut(nova, id)
        {
            (one.works, one.known, one.between) = (now, known || new, Between::Neither);
        }
        if over {
            stop(nova, id);
        } else if let Some((what, yes)) = answer {
            answered(nova, id, what, yes);
        } else if free {
            give_back(nova, id);
            one_mut(nova, id).into_iter().for_each(|one| one.turn = None);
        }
        if let (Some(windows), true) = (&seen(nova).windows, picture) {
            windows.follow(id, sees::followed(nova, to));
        }
        if let Some(one) = seen(nova).lent.iter().find(|it| it.id == id && !answers) {
            let needs = wants(nova, one, now);
            if needs != one.needs {
                one_mut(nova, id).into_iter().for_each(|one| one.needs = needs.clone());
            }
        }
        // One lent in a new tab has no thread yet that the pane could belong to.
        if new && !over && picture && !nova.small {
            show(nova, to);
        }
    }
    tell_lent(nova);
    if seen(nova).choice.is_some() && !nova.is_open(choose::NAME) {
        lending(nova).choice = None;
    }
    let (next, opens) = (choose::look(nova), opening::turn(nova));
    [next, opens].into_iter().flatten().reduce(f64::min)
}
