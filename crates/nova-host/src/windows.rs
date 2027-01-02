//! Windows of other programs that a person lends to an agent. The window of Nova at which they sit lends and works on
//! them; here stands only who has which, as long as that window of Nova is there. So nothing is lent after a crash.

use crate::{
    Host, acts, foreign,
    tools::{self, Held, MORE_TIME, data, is_called, plain, put_did, ran, refuse, step},
    words,
};
use nova_model::{
    Another, Ask, AskId, AskKind, AskState, Body, Choice, Down, InFront, ItemId, Kind, Lent, LentId, LentNeeds, Mark,
    Needs, NoCode, PageAnswer, ThingId, Wants, What, WindowAsk, WindowWant, Work,
    tools::{Deed, Did, DoHere, LENT, short},
};
use nova_store::{Keep, Result, Write};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use uuid::Uuid;

/// How to work in a window, told once to each run that reads one.
const GUIDE: &str = include_str!("window.md");
/// Stands between what somebody says to a thread and the windows it may use. The pretend agent knows it by these words.
pub const LENDS: &str = "The person lends you now, to read and to run:";
/// What a person can say to an agent that wants a window. The window of Nova where it is offers its whole program between
/// them: that is said nowhere else, and lends this one too.
const LEND: &str = "Share window";
const NOT_NOW: &str = "Not now";
/// How long the first look at one that was just lent may take.
const FIRST: Duration = Duration::from_secs(3);
/// How long one waits for a window to come in front.
const SHOWS: Duration = Duration::from_secs(3);
/// Longer names of windows are cut.
const NAME: usize = 120;
/// At most so many are lent by one window of Nova.
const MOST: usize = 8;
/// Longer words of a window to the person are cut.
const SAYS: usize = 1_200;

/// By the window of Nova that lends them.
#[derive(Default)]
pub struct Lends(Mutex<HashMap<u64, Loans>>);

/// After repeated takeovers, let this old connection update only its remaining tabs.
const RETIRED: usize = 64;

#[derive(Default)]
struct Loans {
    live: Vec<Lent>,
    retired: Vec<(ThingId, LentId)>,
}

impl Loans {
    fn has_tab(&self, tab: &Lent) -> bool {
        self.live.iter().any(|it| it.tab && it.to == tab.to && it.id == tab.id)
    }
}

type Need = (ThingId, LentNeeds);

impl Lends {
    fn all(&self) -> MutexGuard<'_, HashMap<u64, Loans>> {
        crate::lock(&self.0)
    }

    /// An empty report can still be followed by another report. Only disconnect forgets the fence.
    pub(super) fn forget(&self, window: u64) {
        self.all().remove(&window);
    }

    /// A reconnect can report the same question before the old window leaves.
    fn are(&self, window: u64, mut lent: Vec<Lent>) -> (Vec<Need>, Vec<Need>) {
        lent.truncate(MOST);
        let needs = |all: &[Lent]| -> Vec<_> { all.iter().filter_map(|it| Some((it.to, it.needs.clone()?))).collect() };
        let mut all = self.all();
        let mut mine = all.remove(&window).unwrap_or_default();
        // serve numbers connections under the core lock. A delayed report can lose even on first sight.
        lent.retain(|it| {
            if !it.tab {
                return true;
            }
            if mine.retired.contains(&(it.to, it.id)) || (mine.retired.len() == RETIRED && !mine.has_tab(it)) {
                return false;
            }
            if all.iter().any(|(&id, other)| id > window && other.has_tab(it)) {
                if mine.retired.len() < RETIRED {
                    mine.retired.push((it.to, it.id));
                }
                return false;
            }
            true
        });
        let mut before = needs(&mine.live);
        let now = needs(&lent);
        mine.live = lent;
        for (&id, other) in &mut *all {
            if id >= window {
                continue;
            }
            for tab in other.live.extract_if(.., |it| it.tab && mine.has_tab(it)) {
                if other.retired.len() < RETIRED {
                    other.retired.push((tab.to, tab.id));
                }
                if let Some(ask) = tab.needs {
                    before.push((tab.to, ask));
                }
            }
        }
        if !mine.live.is_empty() || !mine.retired.is_empty() {
            all.insert(window, mine);
        }
        let has = |list: &[Need], (thing, ask): &Need| list.iter().any(|(to, it)| to == thing && it.id == ask.id);
        let new = now.iter().filter(|it| !has(&before, it)).cloned().collect();
        let mut over = before;
        over.retain(|it| !has(&now, it));
        over.retain(|(thing, ask)| {
            !all.values()
                .flat_map(|loans| &loans.live)
                .any(|it| it.to == *thing && it.needs.as_ref().is_some_and(|n| n.id == ask.id))
        });
        (new, over)
    }

    fn of(&self, thing: ThingId) -> Vec<(u64, Lent)> {
        let all = self.all();
        let each = all.iter().flat_map(|(window, lent)| lent.live.iter().map(|it| (*window, it.clone())));
        let mut mine: Vec<_> = each.filter(|(_, it)| it.to == thing).collect();
        mine.sort_by_key(|(_, it)| it.id);
        mine
    }

    /// The one that this thread means. The last one that was lent wins.
    pub fn find(&self, thing: ThingId, what: &str) -> Option<(u64, Lent)> {
        self.of(thing).into_iter().rev().find(|(_, it)| is_called(it.id.0, &it.name, what))
    }

    /// Every thread that has one.
    pub fn whose(&self) -> Vec<ThingId> {
        self.all().values().flat_map(|it| it.live.iter().map(|it| it.to)).collect()
    }

    /// What a thread is told of them with each message.
    pub fn told(&self, thing: ThingId) -> String {
        let all: Vec<_> = self.of(thing).iter().map(|(_, it)| line(it)).collect();
        if all.is_empty() {
            return String::new();
        }
        format!("\n\n{LENDS}\n{}", data("the person's computer", &all.join("\n")))
    }
}

fn line(it: &Lent) -> String {
    format!("{} {} \"{}\" of {}", short(it.id.0), kind(it), name(&it.name), name(&it.program))
}

fn from(it: &Lent) -> String {
    format!("{} \"{}\"", kind(it), name(&it.name))
}

fn kind(it: &Lent) -> &'static str {
    if it.tab { "tab" } else { "window" }
}

fn name(it: &str) -> String {
    plain(&words::clip(it, NAME))
}

/// What a window waits for is a question of its thread, and so it stands wherever the person looks.
fn waits(w: &mut Write, thing: ThingId, it: LentNeeds) -> Result<()> {
    let id = ItemId(it.id.0);
    if w.thing(thing)?.is_none() {
        return Ok(());
    }
    if let Some(mut item) = w.item(id)? {
        // That window of Nova was away for a moment and still waits.
        let Body::Ask(ask) = &mut item.body else { return Ok(()) };
        if item.thing != thing || ask.needs.is_none() || ask.state != AskState::Over {
            return Ok(());
        }
        ask.state = AskState::Open;
        w.put_item(item)?;
    } else {
        let choice = |label: &str| Choice { label: label.into(), note: String::new() };
        let options = match it.what {
            Needs::Mouse => vec![choice("Allow mouse"), choice("Not now")],
            Needs::Turn => vec![choice("Resume")],
        };
        let kind = AskKind::Choice { options, many: false, free: false };
        let (text, why) = (words::clip(&it.text, SAYS), words::clip(&it.why, SAYS));
        let needs = Some(it.what);
        let ask = Ask {
            id: it.id,
            kind,
            text,
            why,
            window: None,
            needs,
            would: None,
            helper: None,
            wants: Wants::Leave,
            state: AskState::Open,
        };
        w.add(thing, id, None, Body::Ask(ask))?;
    }
    tools::shows(w, thing)
}

/// Nobody has to answer it any more.
fn waits_not(w: &mut Write, thing: ThingId, id: AskId) -> Result<()> {
    let Some(mut item) = w.item(ItemId(id.0))? else { return Ok(()) };
    let Body::Ask(ask) = &mut item.body else { return Ok(()) };
    if item.thing != thing || ask.needs.is_none() || ask.state != AskState::Open {
        return Ok(());
    }
    ask.state = AskState::Over;
    w.put_item(item)?;
    goes_on(w, thing)
}

/// How its thread stands when such a question is gone: its turn goes on, or it rests as before.
pub fn goes_on(w: &mut Write, thing: ThingId) -> Result<()> {
    let Some(mut row) = w.thing(thing)? else { return Ok(()) };
    if tools::asks(w, thing)? {
        return tools::shows(w, thing);
    }
    if w.turn(thing)?.is_none() {
        return acts::rests(w, thing);
    }
    row.mark = Mark::Working { work: Work::Think };
    w.put_thing(row)
}

/// Its next turn begins, so nobody waits for what the person had to do in a window. `all`: not for their mouse either,
/// because nothing is lent after a crash.
pub fn over(w: &mut Write, thing: ThingId, all: bool) -> Result<()> {
    // Something here that cannot be read must not keep the engine from starting: its thread says so by itself.
    for item in w.unfinished(thing).unwrap_or_default() {
        if let Body::Ask(ask) = &item.body
            && ask.needs.is_some_and(|it| all || it == Needs::Turn)
        {
            waits_not(w, thing, ask.id)?;
        }
    }
    Ok(())
}

/// A borrow and its first look share a call and turn, but each has its own item id.
#[derive(Clone, Copy)]
pub(super) struct WindowCall<'a> {
    pub thing: ThingId,
    pub proof: &'a str,
    pub call: Uuid,
    pub started: nova_model::RunId,
}

impl Host {
    /// This window of Nova lends these now.
    pub fn lent(self: &Arc<Self>, window: u64, lent: Vec<Lent>) {
        // Order reports and disconnects with answers, through delivery of the change.
        let mut core = self.core();
        let (new, over) = self.lends.are(window, lent);
        if new.is_empty() && over.is_empty() {
            return;
        }
        // When that cannot be written, the line at its box still says it where it is lent.
        if let Ok(((), news)) = core.store.write(Keep::Soon, |w| {
            over.into_iter().try_for_each(|(thing, it)| waits_not(w, thing, it.id))?;
            new.into_iter().try_for_each(|(thing, it)| waits(w, thing, it))
        }) {
            self.after(&mut core, news);
        }
    }

    /// An agent wants to use a window. It gets one only when the person picks it.
    pub(super) async fn borrow_window(
        self: &Arc<Self>,
        who: WindowCall<'_>,
        window: &str,
        why: &str,
    ) -> Result<String> {
        let WindowCall { thing, call: id, .. } = who;
        let window = words::clip(window.trim(), NAME);
        if window.is_empty() {
            return refuse(NoCode::Invalid, "Say which window: what stands in its bar, or its program.");
        }
        if let Some(it) = self.lends.find(thing, &window) {
            return Ok(self.yours(who, "You have it already.", it).await);
        }
        let before: Vec<_> = self.lends.of(thing).into_iter().map(|(_, it)| it.id).collect();
        if self.lends_unasked(who, &window).await?
            && let Some(it) = self.new_one(thing, &before)
        {
            self.took_window(thing, &it.1)?;
            return Ok(self.yours(who, "The person lends you its whole program, so you have it.", it).await);
        }
        let choice = |label: &str| Choice { label: label.into(), note: String::new() };
        let kind = AskKind::Choice { options: vec![choice(LEND), choice(NOT_NOW)], many: false, free: false };
        let text = format!("Let this agent use the window \"{}\"?", plain(&window));
        let come = self.question(thing, id, kind, text, why.to_owned(), Some(window), Wants::Leave).await?;
        let new = self.new_one(thing, &before);
        Ok(match (come, new) {
            (Held::Came(_), Some(it)) if it.1.whole => {
                self.says_whole(ItemId(id), &it.1.program)?;
                let says = "The person lends it to you, and every other window of its program in this session. Borrow \
                            those by name, and nobody is asked.";
                self.yours(who, says, it).await
            }
            (Held::Came(_), Some(it)) => self.yours(who, "The person lends it to you.", it).await,
            (Held::Came(words), None) if words.ends_with(LEND) => {
                "The person said yes, but not at the computer where the window is, so it is not lent yet. Ask them to press Let an agent use a window there, and end your turn."
                    .into()
            }
            (Held::Came(words), None) => format!("{words}. Do without that window."),
            (come, _) => come.words(),
        })
    }

    /// Only the window of Nova there offers the whole program, so its yes comes as that to one window. The talk says what was
    /// lent.
    fn says_whole(self: &Arc<Self>, question: ItemId, program: &str) -> Result<()> {
        self.write(Keep::Soon, |w| {
            let Some(mut item) = w.item(question)? else { return Ok(()) };
            if let Body::Ask(Ask { kind: AskKind::Choice { options, .. }, .. }) = &mut item.body
                && let Some(yes) = options.first_mut()
            {
                yes.label = format!("Share {} for this session", words::line(program));
                w.put_item(item)?;
            }
            Ok(())
        })
    }

    fn new_one(&self, thing: ThingId, before: &[LentId]) -> Option<(u64, Lent)> {
        self.lends.of(thing).into_iter().rev().find(|(_, it)| !before.contains(&it.id))
    }

    /// The person sees in the talk that this one came without a question.
    fn took_window(self: &Arc<Self>, thing: ThingId, it: &Lent) -> Result<()> {
        self.write(Keep::Soon, |w| {
            let me = self.me(w, thing)?;
            let says = format!("\"{}\" of {}", it.name, it.program);
            tools::put_did(w, &me, ItemId::new(), tools::step(What::Took, None, words::line(&says)))
        })
    }

    /// What the program opened since then and the person lends with it, in words for the agent.
    fn came_along(self: &Arc<Self>, thing: ThingId, before: &[(u64, Lent)]) -> Result<String> {
        let mut new = self.lends.of(thing);
        new.retain(|(_, it)| it.whole && before.iter().all(|(_, old)| old.id != it.id));
        if new.is_empty() {
            return Ok(String::new());
        }
        new.iter().try_for_each(|(_, it)| self.took_window(thing, it))?;
        let all: Vec<_> = new.iter().map(|(_, it)| line(it)).collect();
        let all = data("the person's computer", &all.join("\n"));
        Ok(format!("\nThis opened while you worked, and it is lent to you too:\n{all}"))
    }

    /// Whether the window of Nova that lends a whole program to this thread lends this one of it too. When it does not, or
    /// does not answer, the person is asked as ever.
    async fn lends_unasked(self: &Arc<Self>, who: WindowCall<'_>, name: &str) -> Result<bool> {
        let Some((window, _)) = self.lends.of(who.thing).into_iter().find(|(_, it)| it.whole) else {
            return Ok(false);
        };
        let id = Uuid::now_v7();
        let ask = Down::Another(Another { id, to: who.thing, name: name.into() });
        let Ok((line, answer)) = self.ask_window(who, window, (id, ask)) else { return Ok(false) };
        let (hand, call) = ((who.thing, who.proof, id), Some((who.call, who.started)));
        let answer = self.by_hand(hand, call, (window, &line, answer), FIRST, "It was closed.").await;
        Ok(answer.is_ok_and(|it| it.ok))
    }

    /// With what stands in it: whoever has one reads it next, and that is one turn of a model less. One that hangs or is
    /// busy is lent all the same, so nobody waits long for this look.
    async fn yours(self: &Arc<Self>, who: WindowCall<'_>, says: &str, it: (u64, Lent)) -> String {
        let is = data("the person's computer", &line(&it.1));
        let id = Uuid::now_v7();
        let seen = self.look_at(who, id, it, Some(FIRST)).await.unwrap_or_else(|why| {
            // The call itself went well, so only this step can say that nothing was read.
            let _ = self.write(Keep::Soon, |w| {
                let Some(mut item) = w.item(ItemId(id))? else { return Ok(()) };
                let Body::Did(did) = &mut item.body else { return Ok(()) };
                did.no = Some(why.to_string());
                w.put_item(item)
            });
            format!("It could not be read: {why}")
        });
        format!("{says}\n{is}\n{seen}")
    }

    pub(super) async fn look_at(
        self: &Arc<Self>,
        who: WindowCall<'_>,
        id: Uuid,
        it: (u64, Lent),
        most: Option<Duration>,
    ) -> Result<String> {
        let (from, tab) = (from(&it.1), it.1.tab);
        let before = self.lends.of(who.thing);
        let seen = self.in_window(who, id, it, WindowWant::Look, most).await?;
        let more = self.came_along(who.thing, &before)?;
        let guide = if tab { tools::GUIDE } else { GUIDE };
        self.read_there(who.thing, &seen.read);
        Ok(self.passes.guided(who.proof, data(&from, &seen.text) + &more, guide))
    }

    pub(super) async fn run_in_window(
        self: &Arc<Self>,
        who: WindowCall<'_>,
        it: (u64, Lent),
        program: String,
    ) -> Result<(String, Vec<String>)> {
        let from = from(&it.1);
        let before = self.lends.of(who.thing);
        let done = self.in_window(who, who.call, it, WindowWant::Run { program }, None).await?;
        let more = self.came_along(who.thing, &before)?;
        self.read_there(who.thing, &done.read);
        let (text, pictures) = ran(&from, done);
        Ok((text + &more, pictures))
    }

    /// Reads it, or lets a program work in it. Once: when the call comes again after a break, nobody knows how far it got.
    async fn in_window(
        self: &Arc<Self>,
        who: WindowCall<'_>,
        id: Uuid,
        (window, lent): (u64, Lent),
        want: WindowWant,
        most: Option<Duration>,
    ) -> Result<PageAnswer> {
        let WindowCall { thing, proof, call, started } = who;
        let what = if want == WindowWant::Look { What::Read } else { What::Ran };
        let (again, agent) = self.write(Keep::Disk, |w| {
            let agent = self.who_waits(w, who)?;
            let again = w.item(ItemId(id))?.is_some();
            if !again {
                let me = self.me(w, thing)?;
                let leads = Some(format!("{LENT}{}", lent.id.0));
                let name = words::line(&lent.name);
                put_did(w, &me, ItemId(id), Did { picture: Some(String::new()), leads, ..step(what, None, name) })?;
                foreign::comes(w, thing, &lent.name)?;
            }
            Ok((again, agent))
        })?;
        if again {
            return refuse(NoCode::Failed, "Nova was started again meanwhile, so the window is not lent any more.");
        }
        let patience = self.limits.page.min(self.patience(&agent));
        let (limit, wait) =
            most.map_or((patience, patience + MORE_TIME), |most| (patience.min(most), patience.min(most)));
        let ask = WindowAsk { id, lent: lent.id, limit: limit.as_millis() as u32, want };
        let (line, answer) = self.ask_window(who, window, (id, Down::Window(ask)))?;
        let words = "The window of Nova that lends this was closed in the middle.";
        self.by_hand((thing, proof, id), Some((call, started)), (window, &line, answer), wait, words).await
    }

    /// The person looks for what a step of this session was about, perhaps at another computer. It comes in front on the one
    /// that has it, and nobody works in it. Gives the name of that computer when it is not this one.
    pub(crate) async fn shows_there(self: &Arc<Self>, thing: ThingId, what: InFront) -> Result<Option<String>> {
        let id = Uuid::now_v7();
        let (on, answer) = match what {
            InFront::Lent(lent) => {
                let core = self.core();
                let its = self.lends.of(thing).into_iter().find(|(_, it)| it.id == lent);
                let Some((window, w)) = its.and_then(|(at, _)| Some((at, core.windows.get(&at)?))) else {
                    return refuse(NoCode::Missing, "This window is no longer shared.");
                };
                let on = w.device.as_ref().and_then(|id| core.devices.iter().find(|it| it.id == *id));
                let answer = self.hands.wait(id, window, None);
                crate::say(&w.line, &Down::ShowLent { id, lent });
                (on.map(|it| it.name.clone()), answer)
            }
            InFront::Page(page) => {
                let (known, nick) = self.write(Keep::Soon, |w| Ok((w.thing(page)?, self.nick(w)?)))?;
                if !known.is_some_and(|it| matches!(it.kind, Kind::Page { .. } | Kind::Thread { .. })) {
                    return refuse(NoCode::Missing, "This is not there any more.");
                }
                let core = self.core();
                let here = core.windows.iter().filter(|(_, w)| w.is_here() && !w.small);
                let Some((window, w)) = here.max_by_key(|(at, w)| (w.said, **at)) else {
                    let name = nick.unwrap_or_else(|| self.me.name.clone());
                    return refuse(NoCode::Late, format!("Nova isn't open on {}. Open it there first.", plain(&name)));
                };
                let answer = self.hands.wait(id, *window, None);
                let show = DoHere { id, deed: Deed::Show, place: None, what: Some(page), on: None, to: None };
                crate::say(&w.line, &Down::Here(show));
                (None, answer)
            }
        };
        let done = tokio::time::timeout(SHOWS, answer).await;
        self.hands.all().remove(&id);
        match done {
            Ok(Ok(it)) if it.ok => Ok(on),
            Ok(Ok(it)) => refuse(NoCode::Missing, it.text),
            _ => refuse(NoCode::Failed, "Nova isn't responding there."),
        }
    }
}
