//! The picture for the page, kept from one turn to the next. A session in the list and a row of the talk is made anew only
//! where the desk says that it is another one, or cannot say. All that is short is made each time.
use super::{talk, thread};
use nova_desk::{Desk, Order, RowId};
use nova_model::{ThingId, rooms::May};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, rc::Rc};

/// The same one as in the picture before, as long as nothing changed in it.
type Kept = Rc<Value>;

/// All that the page shows.
#[derive(Clone, Default)]
pub struct Picture {
    pub rest: Map<String, Value>,
    pub threads: Rc<Vec<Kept>>,
    pub settled: Kept,
    pub rows: Vec<Kept>,
}

#[allow(dead_code)]
impl Picture {
    /// As the page has it once it has heard all of it, but for what an agent wrote.
    pub fn whole(self) -> Value {
        let mut all = self.rest;
        let list = |it: &[Kept]| it.iter().map(|it| Value::clone(it)).collect::<Vec<_>>();
        all.insert("threads".into(), list(&self.threads).into());
        all.insert("settled".into(), Value::clone(&self.settled));
        all.insert("rows".into(), list(&self.rows).into());
        all.into()
    }

    pub fn of(whole: Value) -> Self {
        let Value::Object(mut rest) = whole else { return Self::default() };
        let mut list = |key: &str| match rest.remove(key) {
            Some(Value::Array(all)) => all.into_iter().map(Rc::new).collect(),
            _ => vec![],
        };
        let (threads, rows) = (Rc::new(list("threads")), list("rows"));
        Self { threads, settled: Rc::new(rest.remove("settled").unwrap_or_default()), rows, rest }
    }
}

struct Line {
    id: ThingId,
    stands: Option<u64>,
    is: Option<Kept>,
}

#[derive(Default)]
pub struct Pictures {
    /// The tabs, the session in front, and what else the list follows from.
    order: Option<(Vec<ThingId>, Option<ThingId>, Order)>,
    lines: Vec<Line>,
    at: HashMap<ThingId, usize>,
    /// The places of those without a number.
    loose: Vec<usize>,
    threads: Rc<Vec<Kept>>,
    settled: Kept,
    talk: Option<(ThingId, bool)>,
    rows: HashMap<RowId, ((u32, u32, u8, bool), Kept)>,
}

fn same(a: &Kept, b: &Kept) -> bool {
    Rc::ptr_eq(a, b) || a == b
}

impl Pictures {
    /// Every session that the page knows by its name, first those in the tabs.
    pub fn threads(&mut self, desk: &Desk) -> (Rc<Vec<Kept>>, Kept) {
        let open: Vec<_> = desk.tabs().iter().filter_map(|tab| tab.main.thing()).collect();
        let (current, beside) = (desk.front().thing(), desk.told_beside());
        if let Some((tabs, front, order)) = &self.order
            && (tabs, front) == (&open, &current)
            && desk.keeps(order)
        {
            let more = beside.iter().filter_map(|id| self.at.get(id)).copied();
            let mut again: Vec<_> = self.loose.drain(..).chain(more).collect();
            again.sort_unstable();
            again.dedup();
            let mut other = false;
            for at in again {
                let line = &mut self.lines[at];
                other |= line.turn(desk, desk.line_stands(line.id, &beside));
                if line.stands.is_none() {
                    self.loose.push(at);
                }
            }
            if other {
                self.threads = self.all();
            }
            return (self.threads.clone(), self.settled.clone());
        }
        let order = desk.order();
        let known = self.order.as_ref().is_some_and(|it| it.2.common == order.common);
        let (was, places) = (std::mem::take(&mut self.lines), std::mem::take(&mut self.at));
        self.loose.clear();
        // A helper has no line in the list, but its page has its name.
        let ids = open.iter().chain(desk.threads()).chain(desk.settled()).chain(&current);
        for &id in ids {
            let at = self.lines.len();
            if *self.at.entry(id).or_insert(at) != at {
                continue;
            }
            let old = places.get(&id).map(|at| &was[*at]);
            let is = old.and_then(|it| it.is.clone());
            let mut line = Line { id, stands: old.and_then(|it| it.stands).filter(|_| known), is };
            let stands = desk.line_stands(id, &beside);
            line.turn(desk, stands);
            if stands.is_none() {
                self.loose.push(at);
            }
            self.lines.push(line);
        }
        self.threads = self.all();
        self.settled = Rc::new(super::settled(desk));
        self.order = Some((open, current, order));
        (self.threads.clone(), self.settled.clone())
    }

    fn all(&self) -> Rc<Vec<Kept>> {
        Rc::new(self.lines.iter().filter_map(|it| it.is.clone()).collect())
    }

    /// The rows of the talk in front, and under them what nobody has read yet.
    pub fn rows(&mut self, desk: &Desk, thread: ThingId, allowed: May) -> Vec<Kept> {
        let talk = Some((thread, desk.nova() == Some(thread)));
        let mut was = std::mem::take(&mut self.rows);
        if std::mem::replace(&mut self.talk, talk) != talk {
            was.clear();
        }
        let mut all = vec![];
        for (at, (id, stands)) in desk.row_stands(thread).enumerate() {
            if let Some(it) = was.remove(&id).filter(|it| Some(it.0) == stands) {
                all.push(it.1.clone());
                self.rows.insert(id, it);
            } else if let Some((row, stays)) = talk::row(desk, thread, allowed, at) {
                let row = Rc::new(row);
                if let Some(stands) = stands.filter(|_| stays) {
                    self.rows.insert(id, (stands, row.clone()));
                }
                all.push(row);
            }
        }
        all.extend(talk::waits(desk, thread).into_iter().map(Rc::new));
        all
    }
}

impl Line {
    /// Makes it anew unless it stands as it did, and says whether it is another one then.
    fn turn(&mut self, desk: &Desk, stands: Option<u64>) -> bool {
        if stands.is_some() && std::mem::replace(&mut self.stands, stands) == stands {
            return false;
        }
        self.stands = stands;
        let new = thread(desk, self.id).map(Rc::new);
        if let (Some(old), Some(new)) = (&self.is, &new)
            && same(old, new)
        {
            return false;
        }
        std::mem::replace(&mut self.is, new).is_some() || self.is.is_some()
    }
}

/// Between those that are the same: from where on, how many are gone, and those that are there now.
fn between<'a>(old: &[Kept], new: &'a [Kept]) -> (usize, usize, &'a [Kept]) {
    let from = new.iter().zip(old).take_while(|(a, b)| same(a, b)).count();
    let end = new[from..].iter().rev().zip(old[from..].iter().rev()).take_while(|(a, b)| same(a, b)).count();
    (from, old.len() - from - end, &new[from..new.len() - end])
}

/// What the page has to hear: every part that is another one than it has, and of a talk only the rows between those that
/// are the same. What an agent wrote is made into a page here, so that nothing is made twice. `splices`: the page can take
/// the sessions in the same way. One from before that gets all of them.
pub fn news(shown: &mut Option<Picture>, view: Picture, splices: bool) -> Value {
    let was = shown.replace(view);
    let Some(now) = shown else { return Value::Null };
    let part = |key: &str| was.as_ref().map(|was| was.rest.get(key).unwrap_or(&Value::Null));
    let other = now.rest.iter().filter(|(key, value)| part(key) != Some(value));
    let mut new: Map<_, _> = other.map(|(key, value)| (key.clone(), value.clone())).collect();
    let old = was.as_ref().map_or(&[][..], |it| &it.threads);
    if !was.as_ref().is_some_and(|it| Rc::ptr_eq(&it.threads, &now.threads)) {
        let (from, gone, fresh) = between(old, &now.threads);
        if was.is_none() || gone > 0 || !fresh.is_empty() {
            let all = |it: &[Kept]| it.iter().map(|it| Value::clone(it)).collect::<Vec<_>>();
            let whole =
                if splices { json!({"from":from, "gone":gone, "fresh":all(fresh)}) } else { all(&now.threads).into() };
            new.insert("threads".into(), whole);
        }
    }
    if !was.as_ref().is_some_and(|it| same(&it.settled, &now.settled)) {
        new.insert("settled".into(), Value::clone(&now.settled));
    }
    let (from, gone, fresh) = between(was.as_ref().map_or(&[][..], |it| &it.rows), &now.rows);
    if was.is_none() || gone > 0 || !fresh.is_empty() {
        let mut fresh: Vec<Value> = fresh.iter().map(|it| Value::clone(it)).collect();
        for row in fresh.iter_mut().filter(|row| row["md"] == true) {
            row["html"] = json!(talk::read(row["text"].as_str().unwrap_or_default(), row["live"] == true));
            row["text"].take();
        }
        new.insert("rows".into(), json!({"from":from, "gone":gone, "fresh":fresh}));
    }
    Value::Object(new)
}
