//! What was done, one thing after another: why, in the agent's own words, and what that is made of. It stands over the
//! lines, and a step that is pressed has only its lines below.

use nova_model::ThingId;
use nova_model::changes::{By, Fact, Step, Told};
use stencil_ui::{Document, NodeId, ui};

use super::view::{counts, name_of};
use super::{Pane, both, lay_out};
use crate::nova::Nova;
use crate::press::press;

/// More steps than this fold.
const MANY: usize = 8;
/// So much is said of each of several until it is pressed.
const FACTS: usize = 3;
/// What an agent says before it says something.
const LEADS: [&str; 9] =
    ["now ", "next, ", "first, ", "okay, ", "let me ", "let's ", "i'll ", "i will ", "i'm going to "];

#[derive(Default)]
pub struct Story {
    /// The step that is looked at: its words and its place, so that one stays there when others go.
    pub on: Option<(String, String)>,
    unfolded: bool,
}

impl Story {
    /// Which of them that is now.
    pub fn at(&self, steps: &[Step]) -> Option<usize> {
        self.on.as_ref().and_then(|on| steps.iter().position(|it| (&it.words, &it.place) == (&on.0, &on.1)))
    }
}

fn with(nova: &mut Nova, thing: ThingId, does: impl FnOnce(&mut Story)) {
    lay_out(nova, thing, |pane| {
        does(&mut pane.story);
        pane.pictured += 1;
    });
}

/// Its first sentence that says something, without the words around it.
pub fn plain(words: &str) -> String {
    let all = || words.lines().flat_map(|it| it.split(". ")).map(str::trim);
    // What stands before "Now" is about the step before.
    let next = all().find(|it| it.starts_with("Now ") || it.starts_with("Next, "));
    let mut it = next.or_else(|| all().find(|it| it.split(' ').count() > 2)).unwrap_or(words.trim());
    while let Some(lead) =
        LEADS.iter().find(|lead| it.get(..lead.len()).is_some_and(|it| it.eq_ignore_ascii_case(lead)))
    {
        it = &it[lead.len()..];
    }
    let it = it.trim_end_matches(['.', ':']);
    it.chars().take(1).flat_map(char::to_uppercase).chain(it.chars().skip(1)).collect()
}

/// Whether there is something to say about who did it.
fn by_words(by: By) -> &'static str {
    match by {
        By::Any | By::Agent => "",
        By::Unclear => {
            "Changed while the agent was working, but not reported by it. Could be a command, you, or another app."
        }
        By::Other => "Changed by another session.",
        By::Later => "Changed after the session finished.",
    }
}

/// For what came, what went and so on, in the order of `Told`.
const LOOKS: [&str; 4] = ["", "ch-of", "ch-plus", "ch-minus ch-cut-out"];

/// All that one sees of it before its lines.
pub fn draw(doc: &mut Document, at: NodeId, pane: &Pane, thing: ThingId) {
    let steps = pane.look.as_ref().filter(|_| pane.leads()).map_or(&[][..], |it| &it.steps);
    let story = &pane.story;
    let at_step = story.at(steps);
    let folds = steps.len() > MANY && !story.unfolded;
    let shown = |i: &usize| !folds || *i + 1 < MANY || at_step == Some(*i);
    ui!(retain doc, at =>
        <div class="ch-map" role="group" aria-label="Summary of changes">
            if !steps.is_empty() { <div class="ch-story">
                for i in (0..steps.len()).filter(shown), key = i { <div>{|doc: &mut Document, at| one(doc, at, thing, &steps[i], i, (steps.len() > 1, at_step == Some(i)))}</div> }
                if folds { <button class="ch-step" on:click={press(move |n| with(n, thing, |it| it.unfolded = true))}>
                    <span></span><span class="ch-reason">{format!("{} more", (0..steps.len()).filter(|i| !shown(i)).count())}</span>
                </button> }
            </div> }
            if pane.both.shows() { {|doc: &mut Document, at| both::draw(doc, at, pane, thing)} }
        </div>
    );
}

/// What is told, without this name and what stood between it and the next one.
fn without(told: &[(Told, String)], own: &str) -> Vec<(Told, String)> {
    let between = |it: Option<&(Told, String)>| it.is_some_and(|it| it.1 == ", ");
    let mut told: Vec<_> = told.iter().filter(|it| it.1 != format!("inside {own}: ")).cloned().collect();
    if let Some(at) = told.iter().position(|it| it.0 != Told::Plain && it.1 == own) {
        told.remove(at);
        if between(told.get(at)) {
            told.remove(at);
        } else if at > 0 && between(told.get(at - 1)) {
            told.remove(at - 1);
        }
    }
    told
}

fn one(doc: &mut Document, at: NodeId, thing: ThingId, step: &Step, i: usize, (several, open): (bool, bool)) -> NodeId {
    let (folder, name) = name_of(&step.place);
    let (title, folder) = match (&*step.words, name) {
        ("", "") => ("Also changed".to_owned(), ""),
        ("", name) => (name.to_owned(), folder),
        (words, _) if open => (words.to_owned(), ""),
        (words, _) => (plain(words), ""),
    };
    // Where the name of its file is the title, it is not said again.
    let own = if step.words.is_empty() { name } else { "" };
    let most = if open || !several { usize::MAX } else { FACTS };
    // Those that are new, gone or renamed are named in what was done, and others may follow them there.
    let first = step.files.split(" and ").next().unwrap_or_default();
    let named = |it: &Fact| {
        it.told
            .iter()
            .map(|it| &*it.1)
            .collect::<String>()
            .strip_prefix(first)
            .is_some_and(|it| it.is_empty() || it.starts_with([',', ' ']))
    };
    let told = step.facts.iter().any(named);
    let files = (!step.files.is_empty() && !told).then(|| ("In", vec![(Told::Plain, step.files.clone())]));
    let facts = step.facts.iter().take(most).map(|it| (&*it.what, without(&it.told, own))).chain(files);
    let by = Some(by_words(step.by)).filter(|it| open && !it.is_empty());
    let on = (step.words.clone(), step.place.clone());
    ui!(retain doc, at =>
        <button class="ch-step" class:on={open} class:all={open || !several} aria-pressed={open.to_string()}
            on:click={press(move |n| { with(n, thing, |it| it.on = (!open).then(|| on.clone())); n.focus_box(); })}>
            <span class="ch-no">{several.then(|| (i + 1).to_string())}</span>
            <span class="ch-does-so">
                <span class="ch-reason">{title}if !folder.is_empty() { <span class="ch-by">{folder}</span> }</span>
                if let Some(by) = by { <span class="ch-by">{by}</span> }
                for (n, (what, all)) in facts.enumerate(), key = n {
                    <span class="ch-fact"><span class="ch-what">{what}</span><span class="ch-told" class:fades={several && !open}>
                        for (n, (told, words)) in all.into_iter().enumerate(), key = n { <span class={LOOKS[told as usize]}>{words}</span> }
                    </span></span>
                }
            </span>
            // Those of a single one stand at the top.
            if several { {|doc: &mut Document, at| counts(doc, at, step.added, step.removed, 0)} }
        </button>
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_with_the_name_of_its_file_does_not_say_it_again() {
        let of = |all: &[&str]| -> Vec<_> {
            let is = |it: &str| if [", ", ""].contains(&it) || it.contains(' ') { Told::Plain } else { Told::Name };
            all.iter().map(|it| (is(it), (*it).to_owned())).collect()
        };
        for (told, want) in [
            (&["", "pay.ts", ", ", "pay"][..], &["", "pay"][..]),
            (&["", "pay", ", ", "pay.ts"], &["", "pay"]),
            (&["", "pay.ts"], &[""]),
            (&["", "a", ", ", "pay.ts", " and 3 more"], &["", "a", " and 3 more"]),
            (&["inside pay.ts: ", "sum"], &["sum"]),
            (&["", "cart.ts"], &["", "cart.ts"]),
        ] {
            assert_eq!(without(&of(told), "pay.ts"), of(want));
        }
    }

    #[test]
    fn a_reason_is_one_plain_sentence() {
        for (words, want) in [
            ("Each payment has an id. The bank knows it again.", "Each payment has an id"),
            ("Found it. The slider in main.rs reads the wrong colour.", "The slider in main.rs reads the wrong colour"),
            ("The tests pass. Now let me write it down", "Write it down"),
            ("I'll make the button wider", "Make the button wider"),
            ("Done", "Done"),
            ("Über alles.", "Über alles"),
        ] {
            assert_eq!(plain(words), want);
        }
    }
}
