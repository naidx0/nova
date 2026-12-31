//! The parts of a piece of work, as its agent lists them: which are finished, with what came of each, and which are missing.
//! The one that goes on with the work of another begins here.

use crate::{Body, CallState, Item, Step, StepState, Tool, Why};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Is {
    Finished,
    /// Its agent was at it.
    Now,
    /// Its agent called it done, and there is nothing that came of it. So nobody knows, and it is missing.
    Called,
    #[default]
    #[serde(other)]
    Missing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    #[serde(default)]
    pub is: Is,
    /// What its agent said while it did this. Several that were called done at once have it at the last of them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub said: String,
    /// What it wrote for it, by the paths that the talk has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parts {
    pub all: Vec<Part>,
    /// What it said and wrote after the last part that it finished: it has no name.
    #[serde(default)]
    pub rest: Part,
}

/// Two lists of one work name the same part by the same words.
fn same(a: &str, b: &str) -> bool {
    let words = |it: &str| it.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>();
    words(a) == words(b)
}

/// Those that were called done behind the same place of the talk, and what came of them.
struct Done<'a> {
    behind: u64,
    names: Vec<&'a str>,
    came: Part,
    /// Something else was done since, so what is said from here on belongs to the next.
    over: bool,
}

impl Parts {
    /// Of all that is in the talk. `before`: the parts as they stood when this one took the work over.
    pub fn of<'a>(items: impl IntoIterator<Item = &'a Item>, before: &[Part]) -> Self {
        let mut items: Vec<_> = items.into_iter().collect();
        items.sort_by_key(|it| it.n);
        let lists = items.iter().filter_map(|it| if let Body::Plan(plan) = &it.body { Some(plan) } else { None });
        // The last list that has a part says how it stands. Of what an old list alone has, only what is done counts.
        let mut steps: Vec<(&Step, bool)> = vec![];
        for list in lists {
            steps.iter_mut().for_each(|it| it.1 = false);
            for step in list.phases.iter().flat_map(|it| &it.steps) {
                match steps.iter_mut().find(|it| same(&it.0.text, &step.text)) {
                    Some(it) => *it = (step, true),
                    None => steps.push((step, true)),
                }
            }
        }
        steps.retain(|(step, is_new)| *is_new || step.state == StepState::Done);
        let (done, rest) = came_of(&items, &steps);
        let mut own = Vec::with_capacity(steps.len());
        for (step, _) in &steps {
            let group = done.iter().find(|it| step.at == Some(it.behind) && it.names.contains(&&*step.text));
            let is_last = group.is_some_and(|it| it.names.last() == Some(&&*step.text));
            let is = match (step.state, group) {
                (StepState::Todo, _) => Is::Missing,
                (StepState::Now, _) => Is::Now,
                // An older engine does not say when. Then the word of the agent counts.
                (StepState::Done, None) => Is::Finished,
                (StepState::Done, Some(it)) if it.came.said.is_empty() && it.came.files.is_empty() => Is::Called,
                (StepState::Done, Some(_)) => Is::Finished,
            };
            let came = group.filter(|_| is_last).map(|it| it.came.clone()).unwrap_or_default();
            own.push(Part { name: step.text.clone(), is, ..came });
        }
        Self { all: with(before, own), rest }
    }

    pub fn finished(&self) -> impl Iterator<Item = &Part> {
        self.all.iter().filter(|it| it.is == Is::Finished)
    }

    pub fn missing(&self) -> impl Iterator<Item = &Part> {
        self.all.iter().filter(|it| it.is != Is::Finished)
    }

    /// What comes next: the one that its agent is at, else the first that is missing.
    pub fn next(&self) -> Option<&Part> {
        self.all.iter().find(|it| it.is == Is::Now).or_else(|| self.missing().next())
    }
}

/// What was finished before stays, and no part is there twice. What was missing before still is, unless this one has words of
/// its own for what it still has to do.
fn with(before: &[Part], own: Vec<Part>) -> Vec<Part> {
    let knows = |it: &Part| own.iter().any(|own| same(&own.name, &it.name));
    let missing = || before.iter().filter(|it| it.is != Is::Finished);
    let renamed = !missing().any(knows) && own.iter().any(|it| it.is != Is::Finished);
    let stays = |it: &&Part| it.is == Is::Finished || !knows(it) && !renamed;
    let mut all: Vec<_> = before.iter().filter(stays).cloned().collect();
    let new = own.into_iter().filter(|own| !all.iter().any(|it| same(&it.name, &own.name))).collect::<Vec<_>>();
    // Those that are finished stand first, in the order of the work.
    let at = all.iter().take_while(|it| it.is == Is::Finished).count();
    all.splice(at..at, new);
    all
}

/// Goes through the talk and gives each part what was said and written until it was called done.
fn came_of<'a>(items: &[&Item], steps: &[(&'a Step, bool)]) -> (Vec<Done<'a>>, Part) {
    let mut marks: Vec<Done> = vec![];
    for (step, _) in steps {
        let Some(behind) = step.at.filter(|_| step.state == StepState::Done) else { continue };
        match marks.iter_mut().find(|it| it.behind == behind) {
            Some(it) => it.names.push(&step.text),
            None => marks.push(Done { behind, names: vec![&step.text], came: Part::default(), over: false }),
        }
    }
    marks.sort_by_key(|it| it.behind);
    let (mut marks, mut done, mut now) = (marks.into_iter().peekable(), Vec::<Done>::new(), Part::default());
    let ends = |mark: Done<'a>, now: &mut Part, done: &mut Vec<Done<'a>>| {
        done.push(Done { came: std::mem::take(now), ..mark });
    };
    for item in items {
        while let Some(mark) = marks.next_if(|it| it.behind < item.n) {
            ends(mark, &mut now, &mut done);
        }
        // Many say what came of a part right after they called it done.
        let late = done.last_mut().filter(|it| !it.over && it.came.said.is_empty() && it.came.files.is_empty());
        match &item.body {
            Body::Words { text, .. } if !text.trim().is_empty() => {
                let to = late.map_or(&mut now, |it| &mut it.came);
                if !to.said.is_empty() {
                    to.said += "\n\n";
                }
                to.said += text.trim();
            }
            Body::Call(call) => {
                done.iter_mut().for_each(|it| it.over = true);
                if call.tool == Tool::Write && call.state == CallState::Done && !now.files.contains(&call.target) {
                    now.files.push(call.target.clone());
                }
            }
            Body::Ended(end) => {
                for file in &end.wrote {
                    let known = done.iter().any(|it| it.came.files.contains(&file.path));
                    if !known && !now.files.contains(&file.path) {
                        now.files.push(file.path.clone());
                    }
                }
                // It came to its end, so what it said last is about what it had done.
                while let Some(mark) = marks.next_if(|it| it.behind <= item.n) {
                    ends(mark, &mut now, &mut done);
                }
                if end.why == Why::Done
                    && let Some(last) = done.last_mut()
                {
                    let came = std::mem::take(&mut now);
                    if !came.said.is_empty() {
                        last.came.said = [&*last.came.said, &*came.said].join("\n\n").trim().into();
                    }
                    last.came.files.extend(came.files);
                }
            }
            _ => {}
        }
    }
    for mark in marks {
        ends(mark, &mut now, &mut done);
    }
    (done, now)
}

/// The list as its agent gave it, with the place of the talk behind which each part was called done. `was`: the list before.
pub fn mark(list: &mut crate::Plan, was: Option<&crate::Plan>, last: u64) {
    let was: Vec<_> = was.into_iter().flat_map(|it| &it.phases).flat_map(|it| &it.steps).collect();
    for step in list.phases.iter_mut().flat_map(|it| &mut it.steps).filter(|it| it.state == StepState::Done) {
        let before = was.iter().find(|it| it.state == StepState::Done && same(&it.text, &step.text));
        step.at = before.map_or(Some(last), |it| it.at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Call, Ended, ItemId, Phase, Plan, ThingId};

    fn list(steps: &[(&str, StepState, Option<u64>)]) -> Body {
        let steps =
            steps.iter().map(|(text, state, at)| Step { text: (*text).into(), state: *state, at: *at }).collect();
        Body::Plan(Plan { phases: vec![Phase { name: String::new(), steps }] })
    }

    fn says(text: &str) -> Body {
        Body::Words { text: text.into(), done: true }
    }

    fn wrote(path: &str) -> Body {
        Body::Call(Call { tool: Tool::Write, target: path.into(), state: CallState::Done, ..Call::default() })
    }

    fn reads() -> Body {
        Body::Call(Call { tool: Tool::Read, state: CallState::Done, ..Call::default() })
    }

    fn ended(why: Why) -> Body {
        Body::Ended(Ended { why, ..Ended::default() })
    }

    /// At their places from 1. The list stands where it was first, and is the last one.
    fn talk(bodies: Vec<Body>) -> Vec<Item> {
        let item = |(i, body)| Item {
            id: ItemId::new(),
            thing: ThingId::new(),
            n: i as u64 + 1,
            rev: 0,
            at: 0,
            run: None,
            stands: None,
            body,
        };
        bodies.into_iter().enumerate().map(item).collect()
    }

    fn line(it: &Parts) -> String {
        let part = |it: &Part| format!("{}:{:?}:{}:{}", it.name, it.is, it.said, it.files.join("+"));
        it.all.iter().map(part).collect::<Vec<_>>().join(" | ")
    }

    use StepState::{Done as D, Now as N, Todo as T};

    #[test]
    fn each_part_has_what_was_said_and_written_until_it_was_called_done() {
        let plan = list(&[("A", D, Some(2)), ("B", D, Some(4)), ("C", N, None), ("D", T, None)]);
        let items = talk(vec![says("a"), plan, wrote("b.txt"), says("b"), says("half of c"), wrote("c.txt")]);
        let it = Parts::of(&items, &[]);
        assert_eq!(line(&it), "A:Finished:a: | B:Finished:b:b.txt | C:Now:: | D:Missing::");
        assert_eq!((&*it.rest.said, &*it.rest.files), ("half of c", &["c.txt".to_owned()][..]));
        assert_eq!(it.next().map(|it| &*it.name), Some("C"));
    }

    #[test]
    fn a_part_that_was_called_done_without_a_word_is_missing() {
        let plan = list(&[("A", D, Some(2)), ("B", D, Some(4)), ("C", T, None)]);
        let it = Parts::of(&talk(vec![reads(), plan, reads(), reads(), reads(), says("b?")]), &[]);
        assert_eq!(line(&it), "A:Called:: | B:Called:: | C:Missing::");
        assert_eq!(it.finished().count(), 0);
    }

    #[test]
    fn words_right_behind_the_mark_belong_to_that_part() {
        let plan = list(&[("A", D, Some(2)), ("B", D, Some(4)), ("C", T, None)]);
        let it = Parts::of(&talk(vec![reads(), plan, says("a"), reads(), says("b")]), &[]);
        assert_eq!(line(&it), "A:Finished:a: | B:Finished:b: | C:Missing::");
    }

    #[test]
    fn several_at_once_have_it_at_the_last_of_them() {
        let plan = list(&[("A", D, Some(2)), ("B", D, Some(2)), ("C", T, None)]);
        let it = Parts::of(&talk(vec![says("both"), plan]), &[]);
        assert_eq!(line(&it), "A:Finished:: | B:Finished:both: | C:Missing::");
    }

    /// Its answer comes behind the last part, and a second turn has a list of its own.
    #[test]
    fn the_end_of_a_turn_belongs_to_its_last_part_and_old_lists_leave_only_what_is_done() {
        let old = list(&[("A", D, Some(1)), ("Given up", T, None)]);
        let new = list(&[("B", D, Some(5)), ("C", T, None)]);
        let items = vec![old, says("a"), ended(Why::Done), new, says("b"), says("c?"), ended(Why::Stopped)];
        let it = Parts::of(&talk(items), &[]);
        assert_eq!(line(&it), "A:Finished:a: | B:Finished:b: | C:Missing::");
        assert_eq!(it.rest.said, "c?");
    }

    #[test]
    fn an_older_engine_says_only_that_it_is_done() {
        let it = Parts::of(&talk(vec![says("a"), list(&[("A", D, None), ("B", T, None)])]), &[]);
        assert_eq!(line(&it), "A:Finished:: | B:Missing::");
        assert_eq!(it.rest.said, "a");
    }

    /// The next one lists all again, only what is left, or in words of its own. No part is there twice, and none is lost.
    #[test]
    fn what_was_finished_before_stays_and_nothing_is_there_twice() {
        let part = |name: &str, is| Part { name: name.into(), is, ..Part::default() };
        let before = [part("A", Is::Finished), part("B", Is::Missing), part("C", Is::Missing)];
        let of = |steps: &[(&str, StepState, Option<u64>)]| {
            line(&Parts::of(&talk(vec![says("x"), list(steps)]), &before)).replace("::", "")
        };
        assert_eq!(line(&Parts::of(&[], &before)).replace("::", ""), "A:Finished | B:Missing | C:Missing");
        assert_eq!(of(&[("a", D, None), ("B", D, None), ("C", N, None)]), "A:Finished | B:Finished | C:Now");
        assert_eq!(of(&[("B", N, None)]), "A:Finished | B:Now | C:Missing");
        assert_eq!(of(&[("Do b", D, None), ("Do c", T, None)]), "A:Finished | Do b:Finished | Do c:Missing");
        assert_eq!(of(&[("Look", D, None)]), "A:Finished | Look:Finished | B:Missing | C:Missing");
    }

    #[test]
    fn a_part_keeps_the_place_where_it_was_called_done_first() {
        let of = |body: Body| if let Body::Plan(it) = body { it } else { Plan::default() };
        let was = of(list(&[("A", D, Some(3)), ("B", T, None), ("C", D, Some(4))]));
        let mut now = of(list(&[("A", D, None), ("B", D, None), ("C", N, None)]));
        mark(&mut now, Some(&was), 9);
        assert_eq!(now.phases[0].steps.iter().map(|it| it.at).collect::<Vec<_>>(), [Some(3), Some(9), None]);
    }
}
