//! A plan in the whole window, with the real engine and its pretend agent. The words of a step are the script it plays.

use std::cell::RefCell;

use nova_desk::View;
use nova_model::{
    StepId, ThingId,
    plans::{By, DoPlan, Plan, Set, State},
};
use serde_json::{Value, json};
use stencil_ui::a11y::audit::audit;
use stencil_ui::css::Property;
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton};

use super::{Field, Plans, field_id};
use crate::glide;
use crate::nova::box_id;
use crate::tests::Screen;

const NONE: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };
const ALT: Modifiers = Modifiers { alt: true, ..NONE };

struct Shop {
    s: Screen,
    home: ThingId,
}

fn field(s: &Screen, home: ThingId, field: Field) -> String {
    format!("#{}", field_id(s.window.nova.see::<Plans>().line(home, field).unwrap().key))
}

/// All that the page says, with what stands in its fields and what its buttons are called.
fn page(s: &Screen) -> String {
    let ui = &s.window.ui;
    let mut all = vec![s.says(".plan"), s.says(".plan-glass")];
    all.extend(s.all(".plan textarea").into_iter().map(|it| ui.input_value(it).to_owned()));
    all.extend(s.all(".plan [aria-label], .plan-glass [aria-label]").into_iter().map(|it| name(s, it)));
    all.join("\n")
}

fn name(s: &Screen, node: NodeId) -> String {
    let ui = &s.window.ui;
    let named = ui.attr(node, "aria-label").and_then(|it| it.text()).map(|it| it.into_owned());
    named.unwrap_or_else(|| ui.text_content(node).trim().into())
}

fn focused(s: &Screen) -> String {
    s.window.ui.focused().map_or(String::new(), |it| name(s, it))
}

fn nameless(s: &mut Screen) {
    let mut all = audit(&mut s.window.ui);
    all.retain(|it| {
        s.window.ui.closest(it.node, ".plan, .plan-glass, .talk-foot, .compose, .crew-glass, .step-now").is_some()
    });
    let all: Vec<_> = all
        .iter()
        .map(|it| {
            (it.role, it.problem, s.window.ui.attr(it.node, "id").cloned(), s.window.ui.attr(it.node, "class").cloned())
        })
        .collect();
    assert!(all.is_empty(), "{all:?}");
}

impl Shop {
    /// The agent of a thread wrote this plan, and its page is open.
    fn with(plan: Value) -> Self {
        let mut shop = Self::unopened(plan);
        shop.press(&format!("#change-{}", shop.home));
        shop
    }

    fn unopened(plan: Value) -> Self {
        let mut s = Screen::new();
        s.say(&format!("tool plan {plan}"));
        let home = s.window.nova.here().unwrap();
        s.until("the plan", |s| s.window.nova.desk.plan(home).is_some());
        s.until("the agent is done", |s| s.window.nova.desk.running().is_empty());
        s.run(64.0);
        Self { s, home }
    }

    fn plan(&self) -> &Plan {
        self.s.window.nova.desk.plan(self.home).unwrap()
    }

    fn words(&self) -> Vec<&str> {
        self.plan().steps.iter().map(|step| step.words.as_str()).collect()
    }

    fn ids(&self) -> Vec<StepId> {
        self.plan().steps.iter().map(|step| step.id).collect()
    }

    fn page(&self) -> String {
        page(&self.s)
    }

    fn has(&self, what: &str) -> bool {
        self.page().contains(what)
    }

    fn there(&self, what: &str) -> bool {
        !self.s.all(what).is_empty()
    }

    fn press(&mut self, what: &str) {
        self.s.press(what);
        self.s.run(200.0);
    }

    fn key(&mut self, key: Key) {
        self.s.key(key, NONE);
    }

    fn types(&mut self, words: &str) {
        self.s.types(words);
    }

    fn edit(&mut self, what: EditCommand) {
        self.s.does(InputEvent::Command(what));
        self.s.run(32.0);
    }

    /// A press into the words of a step, behind the last of them.
    fn behind(&mut self, at: usize) {
        let place = field(&self.s, self.home, Field::Step(self.plan().steps[at].id));
        self.press(&place);
        self.edit(EditCommand::MoveDocEnd { extend: false });
    }

    fn clear(&mut self) {
        self.edit(EditCommand::SelectAll);
        self.edit(EditCommand::DeleteBackward);
    }

    fn who(&mut self, at: usize) {
        let who = format!("#who-{}", self.plan().steps[at].id);
        self.press(&who);
    }

    fn helper(&mut self, at: usize) {
        self.who(at);
        self.press("#by-helper");
    }

    fn until(&mut self, what: &str, so: impl Fn(&Plan) -> bool) {
        let home = self.home;
        self.s.until(what, |s| s.window.nova.desk.plan(home).is_some_and(&so));
        self.s.run(64.0);
    }

    /// Goes on in both windows until it is so in this one.
    fn with_other(&mut self, other: Screen, what: &str, so: impl Fn(&Screen) -> bool) {
        let other = RefCell::new(other);
        self.s.until(what, |s| {
            other.borrow_mut().frame();
            so(s)
        });
        self.s.run(64.0);
    }
}

/// Every time an agent began, with the step it was given.
fn began(s: &Screen) -> Vec<String> {
    s.log().lines().filter(|line| line.contains("began ")).map(Into::into).collect()
}

fn sundays() -> Value {
    json!({
        "title": "Open the shop on Sundays too",
        "why": "People ask for it every week",
        "steps": [
            {"words": "say Open from 11 to 16", "needs": [], "folder": "hours"},
            {"words": "say The page shows Sunday", "needs": [], "folder": "page"},
            {"words": "say Everybody knows", "needs": [1, 2]},
            {"words": "say All is well"},
        ],
    })
}

#[test]
fn a_plan_is_changed_like_a_page_started_once_and_seen_to_its_end() {
    let mut shop = Shop::unopened(sundays());
    let line = format!("#doing-{}", shop.home);
    shop.press(&format!("#change-{}", shop.home));
    assert_eq!(shop.s.window.nova.desk.front(), View::Plan(shop.home), "it stands beside the talk");
    assert!(shop.has("People ask for it every week"), "{}", shop.page());
    assert!(
        shop.plan().begins() == 1 && !shop.has("at once"),
        "a session does one after the other, and nobody explains it: {}",
        shop.page()
    );

    // Other hours, and two of the steps for helpers.
    shop.behind(0);
    shop.clear();
    shop.types("say Open from 10 to 14");
    shop.helper(0);
    shop.helper(1);
    assert_eq!(shop.words()[0], "say Open from 10 to 14", "it counts as soon as one goes on");
    assert_eq!(shop.plan().begins(), 2);
    nameless(&mut shop.s);
    shop.press("#start-plan");
    assert_eq!(shop.s.window.nova.see::<Plans>().at(shop.home), None, "nobody asked to write");
    shop.until("the plan is done", Plan::over);
    let came: Vec<&str> = shop.plan().steps.iter().map(|step| step.came.as_str()).collect();
    assert_eq!(came, ["Open from 10 to 14", "The page shows Sunday", "Everybody knows", "All is well"]);
    let homes: Vec<bool> = shop.plan().steps.iter().map(|step| step.thing == Some(shop.home)).collect();
    assert_eq!(homes, [false, false, true, true]);
    let mut all = began(&shop.s);
    let count = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), count, "each once");
    assert!(shop.has("4 of 4 done") && !shop.there("#start-plan"), "{}", shop.page());
    assert!(!shop.there(&line), "above the box nothing is left to say");
    nameless(&mut shop.s);
}

#[test]
fn enter_makes_a_step_backspace_takes_it_and_alt_with_an_arrow_moves_it() {
    let mut shop = Shop::with(sundays());
    shop.behind(1);
    shop.key(Key::Enter);
    shop.types("say Ask the bakery");
    shop.key(Key::Enter);
    shop.types("say Ask the florist");
    shop.key(Key::Up);
    assert_eq!(
        shop.words()[1..5],
        ["say The page shows Sunday", "say Ask the bakery", "say Ask the florist", "say Everybody knows"]
    );

    // In the middle of a sentence it becomes two.
    shop.behind(2);
    (0..7).for_each(|_| shop.edit(EditCommand::MoveLeft { extend: false }));
    shop.key(Key::Enter);
    assert_eq!(shop.words()[2..4], ["say Ask the", "bakery"]);
    shop.key(Key::Backspace);
    shop.types(" old");
    shop.key(Key::Down);
    assert_eq!(shop.words()[2], "say Ask the old bakery", "one writes on where it was");

    shop.behind(2);
    shop.s.key(Key::Up, ALT);
    shop.s.key(Key::Up, ALT);
    assert_eq!(shop.words()[..2], ["say Ask the old bakery", "say Open from 11 to 16"]);
    shop.types("!");
    shop.s.key(Key::Down, ALT);
    shop.types("!");
    shop.key(Key::Escape);
    assert_eq!(shop.words()[..2], ["say Open from 11 to 16", "say Ask the old bakery!!"], "the keyboard goes with it");

    shop.behind(1);
    shop.clear();
    shop.key(Key::Backspace);
    assert_eq!(shop.words().len(), 5, "an empty one goes away");
    assert!(!shop.words().contains(&"say Ask the old bakery!!"));
}

#[test]
fn letters_that_come_faster_than_pictures_all_stand_in_the_next_step() {
    let mut shop = Shop::with(sundays());
    shop.behind(3);
    let enter =
        InputEvent::KeyDown { key: Key::Enter, mods: NONE, repeat: false, physical: stencil_ui::Physical::default() };
    shop.s.does(enter.clone());
    "say One".chars().for_each(|c| shop.s.does(InputEvent::Text(c.into())));
    shop.s.does(enter);
    "say Two".chars().for_each(|c| shop.s.does(InputEvent::Text(c.into())));
    shop.key(Key::Escape);
    assert_eq!(shop.words()[3..], ["say All is well", "say One", "say Two"]);
}

#[test]
fn what_is_typed_into_a_step_is_there_after_the_window_closed_in_the_middle_of_a_word() {
    let mut shop = Shop::with(sundays());
    shop.behind(3);
    shop.types(" and goo");
    let home = shop.home;
    shop.s.window.nova.leave();
    let mut s = shop.s.again();
    s.until("it is there", |s| {
        s.window.nova.desk.plan(home).is_some_and(|it| it.steps[3].words == "say All is well and goo")
    });
}

#[test]
fn what_is_typed_is_on_the_other_computer_while_one_still_stands_in_it() {
    let mut shop = Shop::with(sundays());
    let (mut other, home) = (shop.s.beside(), shop.home);
    other.until("the plan", |s| s.window.nova.desk.plan(home).is_some());
    shop.behind(0);
    shop.types(" and in the evening");
    let of = Field::Step(shop.ids()[0]);
    let at = Some(of);
    assert_eq!(shop.s.window.nova.see::<Plans>().at(home), at);
    assert!(!shop.words()[0].contains("evening"), "not each letter is a change");
    let mine = RefCell::new(&mut shop.s);
    other.until("a moment later", |s| {
        mine.borrow_mut().frame();
        s.window.nova.desk.plan(home).unwrap().steps[0].words.ends_with("in the evening")
    });
    assert_eq!(shop.s.window.nova.see::<Plans>().at(home), at, "and one can write on");
    shop.types(" too");
    let place = shop.s.one(&field(&shop.s, home, of));
    assert!(shop.s.window.ui.input_value(place).ends_with("evening too"));
}

#[test]
fn a_thread_without_a_plan_has_an_empty_page_to_write_on() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("the answer", |s| s.says(".answer").contains("Hello"));
    let home = s.window.nova.here().unwrap();
    s.press(&format!("#plus-{home}"));
    s.choose("Write a plan");
    s.run(200.0);
    let mut shop = Shop { s, home };
    assert!(!shop.there("#start-plan"), "there is nothing to start");
    for words in ["Clean the shop", "Guests come", "say Swept", "say Mopped"] {
        shop.types(words);
        shop.key(Key::Enter);
    }
    let plan = shop.plan();
    assert_eq!((plan.title.as_str(), plan.why.as_str()), ("Clean the shop", "Guests come"));
    assert_eq!(shop.words(), ["say Swept", "say Mopped"]);
    assert!(plan.steps.iter().all(|step| step.by == By::Here && step.state == State::Todo));
    shop.press("#start-plan");
    shop.until("the plan is done", Plan::over);
}

#[test]
fn a_step_that_stopped_says_why_and_again_begins_anew_with_its_history() {
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [
        {"words": "fail The bank is closed", "helper": true}, {"words": "say Written down", "helper": true},
    ]}));
    shop.press("#start-plan");
    shop.until("it stopped", |it| matches!(it.steps[0].state, State::Stopped(_)));
    let (id, first) = (shop.ids()[0], shop.plan().steps[0].thing);
    assert_eq!(shop.s.says(&format!("#under-{id}")).trim(), "The bank is closed");
    assert_eq!(shop.plan().steps[1].state, State::Todo, "the rest waits");
    let mut middle = |what: &str| {
        let [_, y, _, high] = shop.s.rect(shop.s.one(&format!("#{what}-{id}")));
        y + high / 2.0
    };
    assert_eq!(middle("again"), middle("under"), "why it stopped and what one presses stand on one line");

    // Other words, and once more with these.
    shop.behind(0);
    shop.clear();
    shop.types("say Paid");
    shop.press(&format!("#again-{id}"));
    shop.until("all is done", Plan::over);
    let step = &shop.plan().steps[0];
    assert_eq!((&*step.came, step.before.len()), ("Paid", 1));
    let past = format!("#past-{id}");
    assert_eq!(shop.s.says(&past).trim(), "Tried once before: The bank is closed");
    nameless(&mut shop.s);
    shop.press(&past);
    assert_eq!(shop.s.window.nova.here(), first, "one can read what was tried");
}

/// The agent said that it could not. So its turn ends with that word and why, not with "Done", and the large button is the one
/// that helps: nothing runs that could be stopped.
#[test]
fn where_a_step_stopped_the_turn_ends_with_why_and_the_plan_offers_again() {
    let why = "src/button.ts is open in another session";
    let stops = format!("read src/pay.ts\ncall plan {{\"state\": \"stopped\", \"came\": \"{why}\"}}\nsay I leave it.");
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [
        {"words": "say Read"}, {"words": stops}, {"words": "say Written down"},
    ]}));
    shop.press("#start-plan");
    shop.until("it stopped", |it| matches!(it.steps[1].state, State::Stopped(_)));
    let thing = shop.plan().thing;
    shop.s.window.nova.act(|d| d.go(View::Thing(thing)));
    // How long that took says the line over the answer (182, #755).
    shop.s.until("its end", |s| s.says(".row-ended .ended-how").contains("Stopped"));
    shop.s.run(300.0);
    assert!(shop.s.all(".row-ended .end-failed").len() == 1, "{}", shop.s.text());
    assert_eq!(shop.s.says(".ended").trim(), why);
    assert!(!shop.s.text().contains("Planned src"), "{}", shop.s.text());
    // That it told its plan so is no step that one has to read.
    // Who comes back finds all of it in one line.
    shop.s.window.nova.act(|d| d.go(View::Control));
    shop.s.run(600.0);
    shop.s.window.nova.act(|d| d.go(View::Thing(thing)));
    shop.s.run(600.0);
    // What it did stands in the hint of that line (182, #755).
    let hint = |it| shop.s.window.ui.attr(it, "title").and_then(|it| it.text().map(|it| it.to_string()));
    let hints: Vec<_> = shop.s.all(".took").into_iter().filter_map(hint).collect();
    let plans = hints.iter().filter(|it| it.contains("Planned")).count();
    assert!(hints.iter().any(|it| it.contains("ead pay.ts")) && plans == 1, "only where it made the plan: {hints:?}");

    shop.s.window.nova.act(|d| d.go(View::Plan(thing)));
    shop.s.run(300.0);
    assert!(shop.there("#again-plan") && !shop.there("#stop-plan"), "{}", shop.page());
    shop.s.shot("stands-still");
    shop.press("#again-plan");
    shop.until("it was tried again", |it| it.steps[1].before.len() == 1 && !it.at_work());
}

/// When that was and the sign for copying belong to the word that it stopped, and not to the why under it, however long that is.
#[test]
fn what_is_told_of_a_turn_that_stopped_stands_right_behind_that_word() {
    let why = "src/button.ts is open in another session, which changes it too";
    let stops = format!("call plan {{\"state\": \"stopped\", \"came\": \"{why}\"}}\nsay I leave it.");
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [{"words": stops}, {"words": "say Written down"}]}));
    shop.press("#start-plan");
    shop.until("it stopped", |it| matches!(it.steps[0].state, State::Stopped(_)));
    let thing = shop.plan().thing;
    shop.s.window.nova.act(|d| d.go(View::Thing(thing)));
    // How long that took says the line over the answer (182, #755).
    shop.s.until("its end", |s| s.says(".row-ended .ended-how").contains("Stopped"));
    for wide in [1_200.0, 480.0] {
        shop.s.window.ui.set_viewport(wide, 800.0, 2.0);
        shop.s.run(600.0);
        shop.s.shot(&format!("stopped-{wide}"));
        let [word, copy, under] = [".row-ended .told-end", ".row-ended .told-copy", ".row-ended .ended"]
            .map(|it| shop.s.rect(shop.s.one(it)));
        let gap = copy[0] - word[0] - word[2];
        assert!((0.0..16.0).contains(&gap), "{gap} between them at {wide}: {word:?}, {copy:?}");
        assert!((copy[1] + copy[3] / 2.0 - word[1] - word[3] / 2.0).abs() <= 1.0, "on one line: {word:?}, {copy:?}");
        assert!(under[1] >= word[1] + word[3] && under[2] > word[2], "why stands under both: {word:?}, {under:?}");
        assert!(under[0] + under[2] <= wide, "and is not cut: {under:?}");
    }
}

/// Nobody wrote these words to the agent but the plan. So none of them is a bubble of the person: each stands as a quiet line at
/// the left, where the work is, and one that is tried again says that.
#[test]
fn a_step_is_a_quiet_line_in_the_talk_and_no_bubble_of_the_person() {
    let stops = "call plan {\"state\": \"stopped\", \"came\": \"The bank is closed\"}\nsay I leave it.";
    let mut shop = Shop::with(
        json!({"title": "Taxes", "steps": [{"words": "say Read"}, {"words": stops}, {"words": "say Written"}]}),
    );
    shop.press("#start-plan");
    shop.until("it stopped", |it| matches!(it.steps[1].state, State::Stopped(_)));
    let (thing, again) = (shop.plan().thing, shop.ids()[1]);
    shop.press(&format!("#again-{again}"));
    shop.until("it stopped once more", |it| {
        it.steps[1].before.len() == 1 && matches!(it.steps[1].state, State::Stopped(_))
    });
    shop.s.window.nova.act(|d| d.go(View::Thing(thing)));
    shop.s.until("both tries", |s| s.all(".of-nova").len() == 3);
    shop.s.run(300.0);
    shop.s.shot("steps-in-the-talk");
    let lines = shop.s.each(".of-nova .work-line");
    assert_eq!(lines[0].trim(), "say Read");
    assert!(lines[1].starts_with("call plan") && !lines[1].contains("once before"), "{lines:?}");
    assert!(lines[2].starts_with("call plan") && lines[2].contains("once before"), "{lines:?}");
    assert_eq!(shop.s.all(".row-mine").len(), 1, "the wish for a plan: {}", shop.s.text());
    let [answer, line] = [".row-answer .md", ".of-nova"].map(|it| shop.s.rect(shop.s.all(it)[0])[0]);
    assert!((answer - line).abs() < 2.0, "it begins where the answer does: {line}, {answer}");

    // What one writes is a bubble as ever.
    shop.s.press(&format!("[id=\"{}\"]", crate::nova::box_id(thing)));
    shop.s.types("say Thanks");
    shop.s.key(Key::Enter, Modifiers::default());
    shop.s.until("its bubble", |s| s.each(".row-mine .bubble").iter().any(|it| it.contains("say Thanks")));
}

/// A limit is no fault: the step has the clock and not the cross, the list is not red, and it says that it goes on by itself. After
/// "Do not" it says when that could be.
#[test]
fn a_step_at_the_limit_of_its_agent_waits_and_says_when_it_goes_on() {
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [
        {"words": "say Read"}, {"words": "say I begin\nlimit 60"}, {"words": "say Written down"},
    ]}));
    shop.press("#start-plan");
    shop.until("it stands", |it| matches!(it.steps[1].state, State::Stopped(_)));
    shop.s.until("nobody works", |s| s.window.nova.desk.running().is_empty());
    shop.s.run(600.0);
    let under = format!("#under-{}", shop.ids()[1]);
    assert!(!shop.there(".plan .pl-cross") && shop.there(".plan .held"), "{}", shop.page());
    shop.s.until("it says when", |s| s.says(&under).contains("Resumes automatically at "));
    assert!(!shop.there(&format!("#again-{}", shop.ids()[1])), "it would only meet the limit again");
    assert!(!shop.s.text().contains("1 failed"), "{}", shop.s.text());
    let button = |s: &Screen, says: &str| {
        let all = s.all("button").into_iter();
        all.filter(|it| s.window.ui.text_content(*it).starts_with(says)).next()
    };
    let press = |shop: &mut Shop, says: &str| {
        shop.s.until(says, |s| button(s, says).is_some());
        let at = button(&shop.s, says).unwrap();
        shop.s.press_with(at, PointerButton::Primary);
    };
    press(&mut shop, "Cancel");
    shop.s.until("it waits for the person", |s| s.says(&under).contains("Limit resets at "));
    assert!(!shop.there(&format!("#again-{}", shop.ids()[1])), "it would only meet the limit again");
    press(&mut shop, "Resume at ");
    shop.s.until("it says so", |s| s.says(&under).contains("Resumes automatically at "));
}

/// Another session met the limit, so the next step waits. Those that are done keep what came of them: each of them said "Plan
/// opens" in its place.
#[test]
fn what_is_done_keeps_its_words_while_the_next_step_waits_for_the_plan() {
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [
        {"words": "say It is ten to four"}, {"words": "say Two of them\nhold go"}, {"words": "say Written down"},
    ]}));
    shop.press("#start-plan");
    shop.until("the second", |it| it.steps[1].state == State::Works);
    shop.s.key(Key::Char('t'), Modifiers { primary: true, ..NONE });
    shop.s.say("say So do I\nlimit 60");
    let other = shop.s.window.nova.here().unwrap();
    shop.s.until("the limit", |s| s.window.nova.desk.thing(other).is_some_and(|it| it.limit.is_some()));
    std::fs::write(shop.s.folder().join("go"), "").unwrap();
    let home = shop.home;
    shop.s.until("the third waits", |s| s.window.nova.desk.waits_for_plan(home).is_some());
    shop.s.window.nova.act_then_type(|d| d.go(View::Thing(home)));
    shop.s.run(600.0);
    shop.press(&format!("#done-{home}"));
    shop.s.run(400.0);
    let under = |at: usize| shop.s.says(&format!("#under-{}", shop.ids()[at])).trim().to_owned();
    assert_eq!([under(0), under(1)], ["It is ten to four", "Two of them"]);
    assert!(under(2).starts_with("Limit resets at "), "{}", under(2));
}

#[test]
fn a_step_at_work_works_by_the_old_words_until_it_is_told_the_new_ones() {
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [{"words": "sleep 60000", "helper": true}]}));
    shop.press("#start-plan");
    shop.until("it works", |it| it.steps[0].state == State::Works);
    let (id, thing) = (shop.ids()[0], shop.plan().steps[0].thing.unwrap());
    let tell = format!("#tell-{id}");
    assert!(!shop.there(&tell), "there is nothing to tell");
    shop.behind(0);
    shop.clear();
    shop.types("say Five");
    shop.key(Key::Escape);
    shop.until("both words", |it| it.steps[0].old.is_some());
    assert!(shop.has("Working with the earlier text: sleep 60000"), "{}", shop.page());
    nameless(&mut shop.s);
    shop.press(&tell);
    shop.until("told", |it| it.steps[0].old.is_none());
    assert!(!shop.has("the old words"), "{}", shop.page());
    shop.s.window.nova.act(|d| d.go(View::Thing(thing)));
    shop.s.until("its session heard them", |s| s.says(".talk").contains("say Five"));
}

#[test]
fn a_step_can_be_done_again_while_it_works_by_the_old_words() {
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [{"words": "sleep 60000", "helper": true}]}));
    shop.press("#start-plan");
    shop.until("it works", |it| it.steps[0].state == State::Works);
    let id = shop.ids()[0];
    shop.behind(0);
    shop.clear();
    shop.types("say Five");
    shop.until("it says so while one still stands in it", |it| it.steps[0].old.is_some());
    shop.press(&format!("#again-{id}"));
    shop.until("it is done", Plan::over);
    let step = &shop.plan().steps[0];
    assert_eq!((&*step.came, &*step.before[0].words), ("Five", "sleep 60000"));
}

#[test]
fn what_an_agent_writes_into_a_plan_that_has_started_counts_when_the_person_takes_it() {
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [
        {"words": "sleep 60000", "helper": true}, {"words": "say Two"}, {"words": "say Three"},
    ]}));
    shop.press("#start-plan");
    shop.until("it works", |it| it.steps[0].state == State::Works);
    let change = json!({"change": true, "steps": [
        {"step": "2", "words": "say Better"}, {"step": "3", "drop": true}, {"after": "1", "words": "say Between"},
    ]});
    let home = shop.home;
    shop.press(&format!("#{}", box_id(home)));
    shop.s.say(&format!("tool plan {change}"));
    shop.until("three wishes", |it| it.steps.iter().filter(|step| !step.wishes.is_empty()).count() == 3);
    assert_eq!(shop.words(), ["sleep 60000", "say Between", "say Two", "say Three"]);
    let all = shop.page();
    assert!(all.contains("Step 2 of 3\n"), "what is proposed is no step yet\n{all}");
    assert!(all.contains("Proposed: say Better") && all.contains("Proposed: remove this step"), "{all}");
    nameless(&mut shop.s);

    // The arrows pass what cannot be written in.
    shop.behind(0);
    shop.key(Key::Down);
    assert_eq!(shop.s.window.nova.see::<Plans>().at(home), Some(Field::Step(shop.ids()[2])));
    for (what, at) in [("leave", 3), ("take", 2), ("leave", 1)] {
        let key = format!("#{what}-{}", shop.ids()[at]);
        shop.press(&key);
    }
    assert_eq!(shop.words(), ["sleep 60000", "say Better", "say Three"]);
    assert!(!shop.has("Proposed"), "{}", shop.page());
}

/// The words went into the proposal, and were gone with it when the person left it.
#[test]
fn backspace_below_a_proposal_writes_nothing_into_it() {
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [
        {"words": "sleep 60000", "helper": true}, {"words": "say Two"}, {"words": "say Three"},
    ]}));
    shop.press("#start-plan");
    shop.until("it works", |it| it.steps[0].state == State::Works);
    let home = shop.home;
    shop.press(&format!("#{}", box_id(home)));
    shop.s.say(&format!("tool plan {}", json!({"change": true, "steps": [{"after": "1", "words": "say Between"}]})));
    shop.until("the proposal", |it| it.steps.iter().any(|step| step.proposed()));
    let all = ["sleep 60000", "say Between", "say Two", "say Three"];
    assert_eq!(shop.words(), all);

    shop.behind(2);
    shop.edit(EditCommand::MoveDocStart { extend: false });
    shop.key(Key::Backspace);
    shop.key(Key::Escape);
    assert_eq!(shop.words(), all);
    // An empty one goes away as ever, and one writes on in the next above that can be written in.
    shop.behind(2);
    shop.clear();
    shop.key(Key::Backspace);
    assert_eq!(shop.words(), ["sleep 60000", "say Between", "say Three"]);
    assert_eq!(shop.s.window.nova.see::<Plans>().at(home), Some(Field::Step(shop.ids()[0])));
}

#[test]
fn behind_a_step_stands_who_does_it_when_it_begins_and_where_it_works() {
    let mut shop = Shop::with(sundays());
    let ids = shop.ids();
    let needs = |shop: &Shop, at: usize| shop.plan().steps[at].needs.clone();
    let after = |id| format!("#after-{id}");
    let [words, who] = [".pl-step .pl-reads, .pl-step .pl-field", ".pl-who .fades"].map(|it| {
        let node = shop.s.all(it)[0];
        let [_, y, _, h] = shop.s.rect(node);
        y + h.min(24.0) / 2.0
    });
    assert!((words - who).abs() <= 1.0, "who does it stands on the line of the step: {who}, {words}");
    shop.who(2);
    assert!(shop.has("After “say Open from 11 to 16” and “say The page shows Sunday”"), "{}", shop.page());
    assert!(!shop.there(&after(ids[0])), "the others show when one wants them");
    shop.press("#after-others");
    assert!(!shop.there(&after(ids[2])), "not after itself");
    assert!(!shop.there(&after(ids[3])), "nor after one that waits for it");
    // It stays open while one ticks.
    shop.press(&after(ids[0]));
    assert_eq!(needs(&shop, 2), Some(vec![ids[1]]));
    shop.press(&after(ids[0]));
    assert_eq!(needs(&shop, 2), Some(vec![ids[0], ids[1]]));
    shop.press("#at-once");
    assert_eq!(needs(&shop, 2), Some(vec![]));
    shop.who(2);
    shop.press("#after-above");
    assert_eq!(needs(&shop, 2), None);
    shop.who(2);
    shop.press("#after-others");
    shop.press(&after(ids[0]));
    shop.press(&after(ids[0]));
    assert_eq!(needs(&shop, 2), Some(vec![]));
    assert!(shop.there(&after(ids[0])), "one can choose another one");
    shop.press("#after-above");
    shop.helper(2);
    shop.who(2);
    let folder = field(&shop.s, shop.home, Field::Folder(ids[2]));
    shop.press(&folder);
    shop.types("letters");
    nameless(&mut shop.s);
    shop.key(Key::Enter);
    shop.s.run(300.0);
    assert!(!shop.there("#at-once"), "Enter closes it");
    let step = &shop.plan().steps[2];
    assert_eq!((&step.by, &*step.folder), (&By::Helper(None), "letters"));
    assert!(shop.has("Who does it: A helper in letters"), "it says where\n{}", shop.page());

    // What tells that it is done is written on the page.
    shop.who(3);
    shop.press("#say-done");
    shop.types("The till is open");
    shop.key(Key::Escape);
    assert_eq!(shop.plan().steps[3].done_when, "The till is open");
    shop.who(1);
    shop.press("#mark-done");
    shop.who(0);
    shop.press("#remove-step");
    assert_eq!(shop.words(), ["say The page shows Sunday", "say Everybody knows", "say All is well"]);
    assert_eq!(shop.plan().steps[0].state, State::Done);
}

#[test]
fn the_folder_counts_when_the_glass_closes_by_a_press_beside_it() {
    let mut shop = Shop::with(sundays());
    shop.who(0);
    let folder = field(&shop.s, shop.home, Field::Folder(shop.ids()[0]));
    shop.press(&folder);
    shop.types("/late");
    let title = field(&shop.s, shop.home, Field::Title);
    shop.press(&title);
    shop.s.run(300.0);
    assert!(!shop.there(".plan-glass"));
    assert_eq!(shop.plan().steps[0].folder, "hours/late");
}

#[test]
fn a_helper_can_have_a_model_of_its_own() {
    let mut plan = sundays();
    plan["steps"][1]["model"] = "slow".into();
    let mut shop = Shop::with(plan);
    let by = |shop: &Shop, at: usize| shop.plan().steps[at].by.clone();
    let By::Helper(Some(pick)) = by(&shop, 1) else { panic!("{:?}", by(&shop, 1)) };
    let name = shop.s.window.nova.desk.pick_name(shop.home, &pick).0;
    assert!(shop.has(&format!("Who does it: {name} in page")), "{}", shop.page());
    // What another step or thread has can be had here too.
    shop.who(0);
    assert!(shop.has(&format!("A helper with {name}")), "{}", shop.page());
    shop.press("#by-0");
    assert_eq!(by(&shop, 0), by(&shop, 1));
}

#[test]
fn one_step_is_stopped_and_the_others_go_on() {
    let step = |folder: &str| json!({"words": "sleep 60000", "helper": true, "needs": [], "folder": folder});
    let mut shop = Shop::with(json!({"title": "Two at once", "steps": [step("a"), step("b")]}));
    shop.press("#start-plan");
    shop.until("both work", |it| it.steps.iter().all(|step| step.state == State::Works));
    shop.who(0);
    assert!(!shop.there("#by-helper"), "who does it is settled while it works");
    shop.press("#stop-step");
    shop.until("the first stopped", |it| matches!(it.steps[0].state, State::Stopped(_)));
    assert!(shop.has("You stopped it."), "{}", shop.page());
    assert_eq!(shop.plan().steps[1].state, State::Works);
    shop.press("#stop-plan");
    shop.until("all of it", |it| it.steps.iter().all(|step| matches!(step.state, State::Stopped(_))));
}

#[test]
fn how_many_work_at_a_time_is_said_and_can_be_changed() {
    let step = |folder: &str| json!({"words": "sleep 60000", "helper": true, "needs": [], "folder": folder});
    let mut shop = Shop::with(json!({"title": "Two", "steps": [step("a"), step("b"), step("a")]}));
    assert!(shop.has("At most 3 at a time"), "{}", shop.page());
    assert_eq!(shop.plan().begins(), 2, "two work in the same folder");
    let rules = format!("#rules-{}", shop.home);
    shop.press(&rules);
    let (head, counts) = (shop.s.one(".plan-glass .head"), shop.s.one(".plan-counts"));
    assert!(shop.s.rect(head)[2] >= shop.s.rect(counts)[2], "what it asks stands on one line over the numbers");
    shop.press("#together");
    assert!(shop.plan().together && shop.plan().begins() == 3, "{}", shop.page());
    shop.press("#at-a-time-1");
    assert_eq!((shop.plan().at_once, shop.plan().together), (1, true));
    assert!(shop.has("One step at a time") && shop.plan().begins() == 1, "{}", shop.page());
    nameless(&mut shop.s);
}

#[test]
fn what_three_devices_wrote_apart_is_all_there_and_one_press_takes_the_one_that_was_read() {
    let mut shop = Shop::with(json!({"title": "Sundays", "steps": [{"words": "Closed on Sundays"}]}));
    let (thing, step) = (shop.home, shop.ids()[0]);
    for words in ["Ten to four", "Ten to five", "Ten to six"] {
        let mut other = shop.s.beside();
        other.until("the plan", |s| s.window.nova.desk.plan(thing).is_some());
        // It had not heard of the others when it was written.
        let set = Set::Words { words: words.into(), was: "Closed on Sundays".into() };
        other.window.nova.act(|d| d.do_plan(DoPlan::Step { thing, step, set }));
        shop.with_other(other, "it is here", |s| page(s).contains(words));
    }
    assert_eq!(shop.words(), ["Ten to four"]);
    for words in ["Ten to five", "Ten to six"] {
        assert!(shop.has(&format!("Also edited on another device: {words}")), "{}", shop.page());
    }
    nameless(&mut shop.s);
    shop.press(&format!("#take-{step}-1"));
    assert_eq!(shop.words(), ["Ten to six"]);
    assert!(shop.has("Also edited on another device: Ten to five"), "the third is still there");
    shop.press(&format!("#leave-{step}"));
    assert_eq!(shop.words(), ["Ten to six"]);
    assert!(!shop.has("Also edited on another device"), "{}", shop.page());
}

#[test]
fn a_step_is_one_row_until_it_has_something_to_say() {
    let mut shop = Shop::with(json!({"title": "Clean the shop", "steps": [
        {"words": "sleep 60000", "helper": true, "needs": [], "folder": "a"}, {"words": "say Mopped"}, {"words": "say Aired"}, {"words": "say Closed"}]}));
    let ids = shop.ids();
    let high = |shop: &mut Shop| {
        shop.s.run(300.0);
        ids.iter()
            .map(|id| {
                let it = shop.s.one(&format!(".pl-step[data-step=\"{id}\"]"));
                shop.s.rect(it)[3]
            })
            .collect::<Vec<_>>()
    };
    let one = high(&mut shop);
    assert!(one.iter().all(|it| *it == one[0]), "{one:?}");
    // The icon of whoever will do it, without a sign at its foot: nobody is at it yet.
    let sign = |shop: &Shop| {
        shop.s
            .all(".pl-step .who")
            .into_iter()
            .map(|it| ["who-named", "works"].into_iter().find(|is| shop.s.window.ui.has_class(it, is)))
            .collect::<Vec<_>>()
    };
    assert_eq!(sign(&shop), [Some("who-named")]);
    let whose = |shop: &Shop, of: &str| {
        let agent = shop.s.window.ui.attr(shop.s.one(of), "data-agent").and_then(|it| Some(it.text()?.into_owned()));
        agent.expect("an agent")
    };
    let to_come = whose(&shop, ".pl-step .who");
    assert!(!to_come.is_empty());
    shop.press("#start-plan");
    shop.until("it begins", |it| it.steps[0].thing.is_some());
    // There were empty lines under all of them from Start on.
    let now = high(&mut shop);
    assert!(now[0] > one[0] && now[1..] == one[1..], "{one:?}, {now:?}");
    // Who does it is the same sign in the line over the box, and stands there once.
    shop.s.run(500.0);
    assert_eq!(sign(&shop), [Some("works")]);
    assert_eq!([whose(&shop, ".talk-now .who"), whose(&shop, ".pl-step .who")], [to_come.clone(), to_come]);
}

/// In a narrow talk the words of the step were gone, and half of the line was empty.
#[test]
fn the_line_of_a_plan_says_its_step_wherever_there_is_room() {
    let mut shop = Shop::unopened(json!({"title": "Two", "steps": [{"words": "sleep 60000"}, {"words": "say Good"}]}));
    shop.press(&format!("#{}", box_id(shop.home)));
    shop.key(Key::Tab);
    shop.key(Key::Enter);
    shop.until("it begins", |it| it.begun());
    for wide in [860.0, 1440.0, 480.0] {
        shop.s.window.ui.set_viewport(wide, 800.0, 1.0);
        shop.s.run(700.0);
        assert_eq!(shop.s.sees(".step-now .fades"), ["sleep 60000"], "at {wide}");
        if shop.s.all(".talk-does").is_empty() {
            let [line, step] = [".talk-now", ".step-now"].map(|it| shop.s.one(it));
            assert!(shop.s.rect(step)[0] - shop.s.rect(line)[0] < 1.0, "it begins where the line does at {wide}");
        }
    }
}

#[test]
fn a_step_that_goes_on_another_computer_takes_its_glass_with_it() {
    let mut shop = Shop::with(sundays());
    let (thing, step) = (shop.home, shop.ids()[1]);
    shop.who(1);
    assert!(shop.there(".plan-glass"));
    let mut other = shop.s.beside();
    other.until("the plan", |s| s.window.nova.desk.plan(thing).is_some());
    other.window.nova.act(|d| d.do_plan(DoPlan::Step { thing, step, set: Set::Gone }));
    shop.with_other(other, "it is gone", |s| s.window.nova.desk.plan(thing).unwrap().steps.len() == 3);
    shop.s.run(300.0);
    assert!(!shop.there(".plan-glass"), "nothing lies over the page");
    // The first press counts.
    shop.press("#start-plan");
    assert_eq!(shop.plan().starts, 1);
}

#[test]
fn a_step_goes_where_one_drags_it_and_escape_leaves_it_where_it_was() {
    let mut shop = Shop::with(sundays());
    let ids = shop.ids();
    let row = |shop: &mut Shop, at: usize| {
        let row = shop.s.one(&format!(".pl-step[data-step=\"{}\"]", ids[at]));
        shop.s.rect(row)
    };
    let drops = |shop: &mut Shop, (x, y): (f32, f32)| {
        shop.s.does(InputEvent::PointerUp {
            x,
            y,
            button: PointerButton::Primary,
            pointer: Pointer::default(),
            mods: NONE,
        });
        shop.s.run(64.0);
    };
    // By its sign, onto the upper half of the first and then the lower half of the last.
    let sign = |[x, y, ..]: [f32; 4]| (x + 7.0, y + 16.0);
    let (from, [x, y, ..]) = (sign(row(&mut shop, 2)), row(&mut shop, 0));
    let to = (x + 90.0, y + 3.0);
    shop.s.carries(from, to);
    assert!(shop.there(".pl-held"), "it is in the hand");
    assert!(
        shop.there(".pl-lands.pl-top"),
        "a line says where it lands {:?}",
        shop.s.window.nova.see::<Plans>().held.map(|it| it.lands)
    );
    let held = shop.s.one(".pl-held");
    let [hx, hy, ..] = shop.s.rect(held);
    assert!(
        (hx - to.0 - 12.0).abs() < 1.0 && (hy - to.1 - 10.0).abs() < 1.0,
        "its words are at the pointer: {hx}, {hy}, {to:?}"
    );
    assert_eq!(shop.s.says(".pl-held").trim(), "say Everybody knows");
    drops(&mut shop, to);
    let moved = [ids[2], ids[0], ids[1], ids[3]];
    assert_eq!(shop.ids(), moved);
    assert!(!shop.there(".pl-lands") && !shop.there(".pl-held"));

    let (from, [x, y, _, h]) = (sign(row(&mut shop, 2)), row(&mut shop, 3));
    let to = (x + 90.0, y + h - 3.0);
    shop.s.carries(from, to);
    assert!(shop.there(".pl-lands"));
    shop.key(Key::Escape);
    assert!(!shop.there(".pl-lands") && !shop.there(".pl-held"));
    drops(&mut shop, to);
    assert_eq!(shop.ids(), moved);

    // Onto its own place it says nothing, and the glass moves it without a drag.
    let to = (from.0 + 60.0, from.1 + 8.0);
    shop.s.carries(from, to);
    assert!(shop.there(".pl-held") && !shop.there(".pl-lands"));
    drops(&mut shop, to);
    assert_eq!(shop.ids(), moved);
    shop.who(0);
    assert!(!shop.there("#move-up"), "it is on top");
    shop.press("#move-down");
    assert_eq!(shop.ids(), ids_of([0, 2, 1, 3], &ids));
}

fn ids_of(at: [usize; 4], ids: &[StepId]) -> Vec<StepId> {
    at.map(|at| ids[at]).to_vec()
}

#[test]
fn what_is_written_in_a_step_that_is_dragged_away_is_not_lost() {
    let mut shop = Shop::with(sundays());
    shop.behind(0);
    shop.types(" sharp");
    let ids = shop.ids();
    let of = |at: usize| format!(".pl-step[data-step=\"{}\"]", ids[at]);
    let (a, b) = (shop.s.one(&of(0)), shop.s.one(&of(2)));
    let ([x, y, ..], [bx, by, _, bh]) = (shop.s.rect(a), shop.s.rect(b));
    shop.s.pulls((x + 7.0, y + 16.0), (bx + 60.0, by + bh - 3.0));
    assert_eq!(shop.ids(), ids_of([1, 2, 0, 3], &ids));
    assert_eq!(shop.words()[2], "say Open from 11 to 16 sharp");
}

fn own_list() -> Shop {
    let mut s = Screen::new();
    s.say("plan say Swept, say Mopped\nwait");
    let home = s.window.nova.here().unwrap();
    s.until("its list", |s| !s.all(&format!("#doing-{home}")).is_empty());
    s.run(64.0);
    Shop { s, home }
}

/// It stood beside the talk and over the box at the same time. Now it is said once: at the box until it begins, then as the
/// step it is at, and what it is about on its own page.
#[test]
fn a_plan_comes_at_the_box_and_is_said_once() {
    let mut shop = Shop::unopened(sundays());
    let home = shop.home;
    let [frame, line, page] = [".plan-comes".to_owned(), format!("#doing-{home}"), ".plan".into()];
    let there = |shop: &Shop| [&frame, &line, &page].map(|it| shop.there(it));
    assert_eq!(there(&shop), [true, false, false]);
    assert!(!shop.s.says(".talk").contains("Plan:"), "nor in the talk: {}", shop.s.says(".talk"));
    assert_eq!(
        shop.s.says(".plan-names"),
        "1say Open from 11 to 162say The page shows Sunday3say Everybody knows4say All is well"
    );
    let sign = shop.s.one(".plan-comes .asked .plan-strokes");
    assert_eq!(super::strokes::says(&shop.s.window.ui, sign), [0, 0, 4], "nothing of it is done");
    let buttons: Vec<_> = shop.s.all(".plan-starts button").into_iter().map(|it| name(&shop.s, it)).collect();
    assert_eq!(buttons, ["Start", "Change", "Dismiss"]);
    nameless(&mut shop.s);
    // It is one shape with the box and as wide.
    let ([x, _, w, _], [bx, _, bw, _]) = (shop.s.rect(shop.s.one(".question-place")), shop.s.rect(shop.s.one(".box")));
    assert!((x - bx).abs() < 1.0 && (w - bw).abs() < 1.0, "{x} {w} over {bx} {bw}");

    shop.press(&format!("#change-{home}"));
    assert_eq!(there(&shop), [false, false, true]);
    let shown = shop.s.window.nova.desk.tab().unwrap().pane_of(View::Plan(home)).unwrap();
    shop.s.window.nova.act(|d| d.close_pane(shown));
    shop.s.run(300.0);
    assert_eq!(there(&shop), [true, false, false]);
    // Dismiss clears the message in one press. Continuing the talk still leaves a short way to the plan.
    shop.press(&format!("#{}", box_id(home)));
    shop.s.say("say Thank you");
    shop.s.until("the answer", |s| s.says(".answer").contains("Thank you"));
    shop.s.run(400.0);
    assert_eq!((there(&shop), shop.s.says(".step-now")), ([false, true, false], "Open the shop on Sundays too".into()));
    shop.press(&format!("#dismiss-{home}"));
    assert_eq!((there(&shop), shop.s.says(".step-now")), ([false, true, false], "Plan".into()));
    assert_eq!(shop.s.window.ui.focused(), Some(shop.s.one(&format!("#{}", box_id(home)))));
}

/// The agent goes on after it wrote the plan. The first Escape says what a second one does, also over the plan.
#[test]
fn escape_says_that_one_more_stops_also_while_a_plan_stands_at_the_box() {
    let mut s = Screen::new();
    s.say(&format!("tool plan {}\nhold", sundays()));
    s.until("the plan", |s| !s.all(".plan-comes").is_empty());
    let home = s.window.nova.here().unwrap();
    assert!(s.window.nova.desk.paper(home).works);
    s.window.nova.focus_box();
    s.run(100.0);
    let none = Modifiers { alt: false, alt_right: false, shift: false, primary: false, secondary: false };
    s.key(Key::Escape, none);
    s.until("it asks", |s| s.says(".box-above").contains("Press Esc again to stop"));
    s.run(400.0);
    let ([_, y, _, h], [_, top, _, _]) = (s.rect(s.one(".talk-does .fades")), s.rect(s.one(".question-place")));
    assert!(h > 0.0 && y + h <= top + 1.0, "{y} {h} over {top}");
    assert!(s.window.nova.desk.paper(home).works && !s.all(".plan-comes").is_empty());
    s.key(Key::Escape, none);
    s.until("it stopped", |s| !s.window.nova.desk.paper(home).works);
}

/// Its sign was a list with ticks, and "1 of 3" had to be read. A stroke stands for each step now, and no ring: every ring for a
/// number is out (50, 51, 125).
#[test]
fn upright_strokes_say_how_far_a_plan_is() {
    let steps =
        json!({"title": "Three", "steps": [{"words": "say One"}, {"words": "sleep 60000"}, {"words": "say Three"}]});
    let mut shop = Shop::unopened(steps);
    let says = |shop: &Shop| super::strokes::says(&shop.s.window.ui, shop.s.one(".talk-now .plan-strokes"));
    let home = shop.home;
    shop.press(&format!("#{}", box_id(home)));
    shop.s.say("say Thank you");
    shop.s.until("the answer", |s| s.says(".answer").contains("Thank you"));
    shop.s.run(400.0);
    assert_eq!(says(&shop), [0, 0, 3]);
    shop.press(&format!("#start-{home}"));
    shop.until("the second", |it| it.steps[1].state == State::Works);
    shop.s.run(400.0);
    assert_eq!((says(&shop), shop.s.says(".step-now")), ([1, 1, 1], "sleep 60000".into()));
    let line = shop.s.one(&format!("#doing-{home}"));
    assert_eq!(name(&shop.s, line), "sleep 60000, step 2 of 3, running", "who does not see it hears the numbers");
    // Side by side with the ground between them, each as high as the others: what is done is blue, what runs is the brightest of
    // all, and what comes next is pale.
    shop.s.window.ui.set_viewport(1440.0, 900.0, 4.0);
    shop.s.run(400.0);
    let [x, y, w, h] = shop.s.rect(shop.s.one(".talk-now .plan-strokes"));
    assert_eq!((w, h), (10.0, 12.0));
    let image = shop.s.image();
    let at = |right: f32, down: f32| image.pixel(((x + right) * 4.0) as u32, ((y + down) * 4.0) as u32).rgb();
    let blue = |it: stencil_ui::color::Rgb8| i32::from(it.0[2]) - i32::from(it.0[0]);
    for down in [2.0, 6.0, 10.0] {
        let [first, gap, second, other, third] = [1.0, 3.0, 5.0, 7.0, 9.0].map(|right| at(right, down));
        let says = format!("{down}: {first:?} {second:?} {third:?} on {gap:?}");
        assert!(blue(first) > 40 && blue(second) < 8 && blue(third) < 8, "{says}");
        assert!(first.contrast(gap) >= 4.5 && second.contrast(first) >= 1.3 && first.contrast(third) >= 3.0, "{says}");
        assert!(third.0[0] > gap.0[0].max(other.0[0]) + 10, "{says}");
    }
}

/// "Better color on the plan bars, like a lighter blue when done maybe": what is done was grey in the line, grey on the page and
/// green where a helper did it. It is one blue wherever a plan is drawn, and a step that failed or runs has none of it.
#[test]
fn what_is_done_in_a_plan_has_one_colour_wherever_it_is_drawn() {
    use stencil_ui::css::Property;
    let colours = |s: &Screen, of: &str| -> Vec<_> {
        let ink = |it| s.window.ui.node(it).style().computed.color(Property::Color).to_rgba8();
        s.all(of).into_iter().map(ink).collect()
    };
    let done = |s: &Screen| {
        let style = &s.window.ui.node(s.one(".window")).style().computed;
        style.var_color("--plan-done").expect("a colour of its own").to_rgba8()
    };
    let steps = json!([
        {"words": "say One"}, {"words": "say Two", "needs": [], "helper": true},
        {"words": "fail The till is locked", "needs": [], "helper": true}, {"words": "sleep 60000"},
    ]);
    let mut shop = Shop::with(json!({"title": "Four", "steps": steps}));
    shop.press("#start-plan");
    shop.until("two are done, one failed and one runs", |it| {
        it.steps.iter().filter(|it| it.state == State::Done).count() == 2
            && it.steps.iter().any(|it| matches!(it.state, State::Stopped(_)))
    });
    shop.s.run(2_500.0);
    // What is done is one line, and a press shows it.
    shop.press(&format!("#done-{}", shop.home));
    shop.s.run(300.0);
    let blue = done(&shop.s);
    assert_eq!(colours(&shop.s, ".plan .pl-step .pl-tick"), [blue], "{}", shop.page());
    assert_eq!(colours(&shop.s, ".plan .pl-step .sign-done"), [blue], "{}", shop.page());
    assert!(colours(&shop.s, ".plan .pl-step .sign-wrong").iter().all(|it| *it != blue));
    // The list that an agent keeps for itself, beside its talk and out of the box.
    for wide in [1440.0, 700.0] {
        let mut shop = own_list_at_work();
        at(&mut shop, wide);
        // The step that the list has its ring at is the one that runs here too.
        let sign = shop.s.one(".step-now .plan-strokes");
        assert_eq!(super::strokes::says(&shop.s.window.ui, sign), [2, 1, 2], "{wide}");
        shop.press(&format!("#doing-{}", shop.home));
        shop.s.run(500.0);
        assert_eq!(colours(&shop.s, ".plan-done .plan-tick"), [blue], "{wide}: {}", shop.s.text());
        shop.press(&format!("#done-{}", shop.home));
        shop.s.run(300.0);
        assert_eq!(colours(&shop.s, ".plan-list .past .plan-tick"), [blue; 2], "{wide}: {}", shop.s.text());
        assert!(colours(&shop.s, ".plan-of-list:not(.past) .plan-tick").iter().all(|it| *it != blue), "{wide}");
    }
}

const OWN: &str =
    "+Read how the till rounds, +Round each line once, Tell the kitchen of it, Run the tests, Write it down";

/// An agent in the middle of the list that it keeps for itself.
fn own_list_at_work() -> Shop {
    let mut s = Screen::new();
    s.say(&format!("say Each line of the till is rounded once now. I tell the kitchen next.\nplan {OWN}\nwait"));
    let home = s.window.nova.here().unwrap();
    s.until("its list", |s| !s.all(&format!("#doing-{home}")).is_empty());
    s.run(64.0);
    Shop { s, home }
}

/// `NOVA_PICTURES=<folder>`: real plans in the middle of their work, in each place where one is drawn. `NOVA_LOOK` tries another
/// colour: `:root { --plan-done: #a8d0ff; }`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_is_done_in_a_plan() {
    for look in ["ultra", "night"] {
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            let size = format!("{look}-{wide}");
            let steps = json!([
                {"words": "say Open from 11 to 16"}, {"words": "say The page shows Sunday", "needs": [], "helper": true},
                {"words": "fail The table of taxes is locked", "needs": [], "helper": true},
                {"words": "sleep 60000"}, {"words": "Tell everybody"}, {"words": "Look whether the bus comes"},
            ]);
            let why = "People ask for it every week, and the bakery next door is open as well.";
            let mut shop = Shop::with(json!({"title": "Open the shop on Sundays too", "why": why, "steps": steps}));
            shop.s.window.nova.act(|d| _ = d.set("frame", look));
            shop.press("#start-plan");
            shop.until("it is in the middle", |it| {
                it.steps.iter().filter(|it| it.state == State::Done).count() == 2
                    && it.steps.iter().any(|it| matches!(it.state, State::Stopped(_)))
            });
            shop.s.run(2_500.0);
            shop.s.still_at(&format!("plan-page-{size}"), wide, high);
            let mut shop = own_list_at_work();
            shop.s.window.nova.act(|d| _ = d.set("frame", look));
            shop.s.still_at(&format!("plan-line-{size}"), wide, high);
            shop.press(&format!("#doing-{}", shop.home));
            shop.s.run(500.0);
            shop.s.still_at(&format!("plan-list-{size}"), wide, high);
        }
    }
}

/// Of many steps there are six strokes that fill, and the last one is full only when all is done.
#[test]
fn of_many_steps_there_are_six_strokes() {
    use nova_desk::Far::{Done, ToCome, Works};
    let of = |done: usize, works: usize, all: usize| {
        let far = |at| {
            if at < done {
                Done
            } else if at < done + works {
                Works
            } else {
                ToCome
            }
        };
        super::strokes::of(&(0..all).map(far).collect::<Vec<_>>())
    };
    assert_eq!(of(2, 1, 4), [Done, Done, Works, ToCome], "a few are told apart");
    assert_eq!(of(0, 1, 12), [Works, ToCome, ToCome, ToCome, ToCome, ToCome]);
    assert_eq!(of(6, 1, 12), [Done, Done, Done, Works, ToCome, ToCome]);
    assert_eq!(of(11, 1, 12), [Done, Done, Done, Done, Done, Works]);
    assert_eq!(of(11, 0, 12), [Done, Done, Done, Done, Done, ToCome]);
    assert_eq!(of(12, 0, 12), [Done; 6]);
}

/// "Getting rid of the plan is super hard and annoying and difficult."
#[test]
fn one_press_removes_a_plan_with_its_page_and_undo_brings_it_back() {
    let steps =
        json!({"title": "Sundays", "steps": [{"words": "say One"}, {"words": "fail Closed"}, {"words": "say Three"}]});
    let mut shop = Shop::unopened(steps);
    let home = shop.home;
    let start = shop.plan().start();
    shop.s.window.nova.act(|d| d.do_plan(start));
    shop.until("a step that stopped", |it| matches!(it.steps[1].state, State::Stopped(_)));
    shop.s.run(300.0);
    super::open(&mut shop.s.window.nova, home);
    shop.s.run(300.0);
    let gone = |shop: &Shop| shop.s.window.nova.desk.plan(home).is_none();
    // From the page and from the line over the box. What `+` opens is only what comes into the talk.
    for way in ["page", "line"] {
        shop.press(&if way == "page" { "#remove-plan".to_owned() } else { format!("#remove-plan-{home}") });
        assert!(gone(&shop), "{way}");
        assert!(!shop.there(".step-now") && !shop.there("#remove-plan"), "{way}: neither the line nor its page");
        assert!(shop.s.text().contains("The plan is removed"), "{way}");
        let (says, undo) = shop.s.window.nova.way().expect("Undo");
        assert_eq!(says, nova_desk::words::UNDO);
        undo(&mut shop.s.window.nova);
        shop.s.until("it is back", |s| s.window.nova.desk.plan(home).is_some_and(|it| it.steps.len() == 3));
        shop.s.run(300.0);
        assert!(shop.there(".step-now"), "{way}");
    }
    shop.press(&format!("#plus-{home}"));
    let says = shop.s.says(".pop .mi");
    assert!(says.contains("Open the plan") && !says.contains("Remove the plan"), "{says}");
    shop.s.key(Key::Escape, Modifiers::default());
    shop.s.run(300.0);
    shop.press(&format!("#remove-plan-{home}"));
    shop.s.window.nova.leave();
    shop.s = shop.s.again();
    shop.s.until("the talk", |s| !s.all(&format!("#{}", box_id(home))).is_empty());
    shop.s.run(300.0);
    assert!(gone(&shop) && !shop.there(".step-now"), "also in the next window");
}

/// The agent took it away because the person said so. The talk says it, with the way back beside it.
#[test]
fn a_plan_that_its_agent_removed_is_a_line_with_undo_in_the_talk() {
    let mut shop = Shop::unopened(json!({"title": "Sundays", "steps": [{"words": "say One"}, {"words": "say Two"}]}));
    let home = shop.home;
    shop.s.say("tool plan {\"state\": \"removed\"}\nsay It is gone.");
    shop.s.until("it is gone", |s| s.window.nova.desk.plan(home).is_none() && s.text().contains("It is gone."));
    shop.s.run(300.0);
    assert!(shop.s.text().contains("Removedthe plan Sundays"), "{}", shop.s.text());
    assert!(!shop.there(".step-now"));
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        shop.s.picture(&std::path::Path::new(&folder).join("plan-removed-by-its-agent.png"));
    }
    shop.press("[aria-label=\"Undo Removed the plan Sundays\"]");
    shop.s.until("it is back", |s| s.window.nova.desk.plan(home).is_some_and(|it| it.steps.len() == 2));
    shop.s.run(300.0);
    assert!(shop.there(".step-now"));
    assert!(!shop.there("[aria-label=\"Undo Removed the plan Sundays\"]"), "nothing is left to bring back");
}

fn offer() -> Shop {
    Shop::unopened(json!({"title":"Do you want a PR?", "steps":[{"words":"say A pull request"}]}))
}

/// It was dark on dark. 4.5 to 1 is for what is read (WCAG 2, 1.4.3), and here as it is drawn: the ground can be glass.
#[test]
fn start_on_a_new_plan_can_be_read_in_every_look() {
    let mut shop = offer();
    shop.s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let start = shop.s.one(&format!("#start-{}", shop.home));
    let mut wrong = vec![];
    for look in nova_desk::Ground::ALL {
        shop.s.window.nova.act(|d| _ = d.set("frame", look.key()));
        shop.s.over_nothing();
        shop.s.run(400.0);
        let [x, y, _, h] = shop.s.rect(start);
        let ground = shop.s.image().pixel(x as u32 + 10, (y + h / 2.0) as u32).rgb();
        let ink = shop.s.window.ui.node(start).style().computed.color(Property::Color).to_rgba8().rgb();
        let is = ink.contrast(ground);
        if is < 4.5 {
            wrong.push(format!("{}: {ink:?} on {ground:?} has {is:.2}", look.name()));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn dismiss_keeps_the_plan_and_draft_and_leaves_only_the_way_to_it_also_after_reopening() {
    let mut shop = offer();
    let home = shop.home;
    let field = format!("#{}", box_id(home));
    shop.press(&field);
    shop.types("Keep this draft");
    let plan = shop.plan().clone();
    shop.press(&format!("#dismiss-{home}"));
    // Nothing was left there once, and nobody found the plan again.
    let left = |shop: &Shop| !shop.there(".plan-comes, .plan-starts") && shop.s.says(".talk-now") == "Plan";
    assert!(left(&shop), "{}", shop.s.says(".talk-now"));
    assert_eq!(shop.plan(), &plan);
    assert_eq!(shop.s.window.ui.focused(), Some(shop.s.one(&field)));
    assert_eq!(shop.s.window.ui.input_value(shop.s.one(&field)), "Keep this draft");
    shop.s.window.nova.leave();
    shop.s = shop.s.again();
    shop.s.until("the same plan", |s| s.window.nova.desk.plan_comes(home) == Some(&plan));
    shop.s.run(300.0);
    assert!(left(&shop), "{}", shop.s.says(".talk-now"));
    nameless(&mut shop.s);
    shop.press(&format!("#plus-{home}"));
    shop.s.choose("Open the plan");
    shop.s.run(300.0);
    assert!(shop.there("#start-plan") && shop.plan().waits());
    shop.press("#start-plan");
    shop.until("the saved plan finishes", Plan::over);
    assert_eq!(shop.plan().steps[0].came, "A pull request");
}

#[test]
fn dismiss_by_key_leaves_a_new_offer_alone() {
    let mut shop = offer();
    let home = shop.home;
    shop.press(&format!("#{}", box_id(home)));
    shop.key(Key::Tab);
    assert_eq!(focused(&shop.s), "Start");
    shop.key(Key::Tab);
    shop.key(Key::Tab);
    assert_eq!(focused(&shop.s), "Dismiss");
    shop.key(Key::Enter);
    shop.s.run(300.0);
    assert!(!shop.there(".plan-comes, .plan-starts"));
    assert!(shop.plan().waits());
    shop.s.say(&format!("tool plan {}", sundays()));
    shop.s.until("the new offer", |s| s.says(".plan-comes").contains("Open the shop on Sundays too"));
    assert_eq!(shop.s.all(&format!("#dismiss-{home}")).len(), 1);
}

#[test]
fn the_short_offer_has_start_and_dismiss_and_the_running_step_has_neither() {
    let mut shop = Shop::unopened(json!({"title":"Do you want a PR?", "steps":[{"words":"sleep 60000"}]}));
    let home = shop.home;
    shop.press(&format!("#{}", box_id(home)));
    shop.s.say("say Thank you");
    shop.s.until("the answer", |s| s.says(".answer").contains("Thank you"));
    shop.s.run(400.0);
    assert_eq!(shop.s.says(".step-now"), "Do you want a PR?");
    let controls = [format!("#start-{home}"), format!("#dismiss-{home}")];
    for wide in [1440.0, 860.0] {
        shop.s.window.ui.set_viewport(wide, 800.0, 1.0);
        shop.s.run(300.0);
        let [a, b] = controls.each_ref().map(|id| shop.s.rect(shop.s.one(id)));
        assert!(a[0] + a[2] <= b[0] && a[1] == b[1] && b[0] + b[2] <= wide && b[3] >= 28.0, "{a:?} {b:?}");
        nameless(&mut shop.s);
    }
    shop.press(&controls[0]);
    shop.until("it starts", Plan::begun);
    shop.s.run(300.0);
    assert_eq!(shop.s.says(".step-now"), "sleep 60000");
    assert!(controls.iter().all(|id| !shop.there(id)));
}

#[test]
fn dismiss_remains_reachable_in_a_split_with_a_running_command_and_a_long_title() {
    let mut shop = Shop::unopened(
        json!({"title":"Prepare a pull request for the files in the payment service and check the build on all platforms", "steps":[{"words":"say Done"}]}),
    );
    let home = shop.home;
    let field = format!("#{}", box_id(home));
    shop.press(&field);
    shop.s.say("run npm run build\nwait");
    shop.s.until("the next turn", |s| s.says(".told-now:not(.bye)").contains("Build the project"));
    // Below the split breakpoint the new pane takes the place of the talk.
    shop.s.press(".side-turns");
    shop.s.window.ui.set_viewport(900.0, 710.0, 1.0);
    shop.s.run(400.0);
    let dismiss = format!("#dismiss-{home}");
    let [left, _, width, _] = shop.s.rect(shop.s.one(".talk-now"));
    let [x, _, w, _] = shop.s.rect(shop.s.one(&dismiss));
    assert!(width < 500.0 && x >= left && x + w <= left + width + 1.0, "{left} + {width} vs {x} + {w}");
    let says = shop.s.one(".talk-says");
    assert!(shop.s.rect(says)[2] >= 52.0, "the offer obscures what is running: {:?}", shop.s.rect(says));
    shop.press(&dismiss);
    assert!(!shop.there(".plan-starts") && shop.plan().waits());
    let [x, _, w, _] = shop.s.rect(shop.s.one(".plan-off"));
    assert!(w >= 16.0 && x >= left && x + w <= left + width + 1.0, "the way to it is in sight: {x} + {w}");
    assert!(shop.s.says(".told-now:not(.bye)").contains("Build the project"), "dismissing should never stop a turn");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_plan_offer() {
    let mut shop = Shop::unopened(
        json!({"title":"Do you want a PR?", "steps":[{"words":"Open a draft pull request for the changes to checkout."}]}),
    );
    let home = shop.home;
    let sizes = [(860.0, 760.0), (1440.0, 900.0)];
    let capture = |s: &mut Screen, name: &str| {
        for (wide, high) in sizes {
            s.still_at(&format!("{name}-{wide}"), wide, high);
        }
    };
    capture(&mut shop.s, "offer");
    shop.press(&format!("#{}", box_id(home)));
    shop.s.say("say Thank you");
    shop.s.until("the answer", |s| s.says(".answer").contains("Thank you"));
    capture(&mut shop.s, "short");
    shop.press(&format!("#dismiss-{home}"));
    capture(&mut shop.s, "dismissed");
    shop.press(&format!("#plus-{home}"));
    shop.s.choose("Open the plan");
    capture(&mut shop.s, "saved");
}

#[test]
fn start_at_the_box_leaves_the_line_that_says_how_far_it_is() {
    let mut shop = Shop::unopened(json!({"title": "Two", "steps": [{"words": "sleep 60000"}, {"words": "say Good"}]}));
    // Out of the empty box Tab goes to Start.
    shop.press(&format!("#{}", box_id(shop.home)));
    shop.key(Key::Tab);
    assert_eq!(focused(&shop.s), "Start");
    shop.key(Key::Enter);
    shop.until("it begins", |it| it.begun());
    shop.s.run(500.0);
    assert!(!shop.there(".plan-comes") && !shop.there(".plan"));
    assert_eq!(shop.s.says(".step-now"), "sleep 60000");
}

#[test]
fn of_many_steps_the_box_has_the_first_six() {
    let names = |count: usize| {
        let steps: Vec<_> = (1..=count).map(|n| json!({"words": format!("Look at shop {n}")})).collect();
        let shop = Shop::unopened(json!({"title": "Shops", "steps": steps}));
        shop.s.all(".plan-names .fades, .plan-more").into_iter().map(|it| name(&shop.s, it)).collect::<Vec<_>>()
    };
    assert_eq!(names(7).len(), 7, "one more is no reason to say so");
    let ten = names(10);
    assert_eq!((ten.len(), &*ten[5], &*ten[6]), (7, "Look at shop 6", "4 more"));
}

/// Each step was five lines of raw marks and whole paths, with what tells that it is done as loud as itself.
#[test]
fn a_wordy_step_is_its_name_until_one_opens_it() {
    let mut shop = Shop::with(wordy());
    let ids = shop.ids();
    let of = |at: usize, what: &str| format!(".pl-step[data-step=\"{}\"] {what}", ids[at]);
    let name = "Add the harbour shop's web counter beside desk";
    assert_eq!(
        shop.s.sees(".pl-name"),
        [name, "Extend till-core receipt v2", "Close the Contract 08 gap on till-core"]
    );
    let raw = |shop: &mut Shop| {
        [".plan", ".step-now", ".plan-comes"].map(|it| shop.s.sees(it).concat()).concat().contains('`')
    };
    assert!(!raw(&mut shop) && !shop.there(".pl-done"), "{}", shop.s.says(".plan"));
    let high = |shop: &mut Shop| {
        let it = shop.s.one(&of(0, ".pl-what"));
        shop.s.rect(it)[3]
    };
    assert!(high(&mut shop) < 60.0, "{}", high(&mut shop));
    nameless(&mut shop.s);

    shop.press(&of(0, ".pl-name"));
    assert!(high(&mut shop) > 100.0 && !raw(&mut shop));
    // What is seen of them: the folder of a file is only there for whoever copies.
    let ui = &shop.s.window.ui;
    let seen = |code| {
        ui.children(code).iter().filter(|it| ui.node(**it).is_text()).map(|it| ui.text_content(*it)).collect::<String>()
    };
    let codes: Vec<String> = shop.s.all(&of(0, ".pl-words code")).into_iter().map(seen).collect();
    assert!(
        shop.s.all(&of(0, ".pl-words .link-from")).into_iter().all(|it| shop.s.rect(it)[2] == 0.0),
        "its folder is not seen"
    );
    assert!(codes.contains(&"serve.mjs".into()) && codes.contains(&"bench".into()), "files by their names: {codes:?}");
    assert!(shop.s.says(&of(0, ".pl-done")).starts_with("Done when"));
    assert_eq!(shop.s.all(".pl-done").len(), 1, "only of this one");
    let (words, who) = (shop.s.one(&of(0, ".pl-what")), shop.s.one(&of(0, ".pl-who")));
    let ([_, y, _, h], [_, below, ..]) = (shop.s.rect(words), shop.s.rect(who));
    assert!(below >= y + h - 1.0, "who does it lies on its words: {below} and they end at {}", y + h);
    nameless(&mut shop.s);
    let fold = format!("#fold-{}", ids[0]);
    assert_eq!(
        shop.s
            .window
            .ui
            .attr(shop.s.one(&fold), "aria-expanded")
            .and_then(|it| it.text().map(|it| it.into_owned()))
            .as_deref(),
        Some("true")
    );

    // One writes in the words themselves, and nothing of them is lost by reading.
    let was = shop.words()[0].to_owned();
    let text = shop.s.all(&of(0, ".pl-drawn p"))[0];
    // Its first word: in the middle of it a file has its link.
    let [x, y, ..] = shop.s.rect(text);
    shop.s.press_at(x + 8.0, y + 10.0, PointerButton::Primary);
    shop.s.run(100.0);
    assert!(focused(&shop.s).starts_with("Step 1 of 3"), "{}", focused(&shop.s));
    shop.types(" And `more`.");
    shop.key(Key::Escape);
    shop.until("it is written", |it| it.steps[0].words != was);
    assert_eq!(shop.words()[0], format!("{was} And `more`."));
    assert!(!raw(&mut shop));
    shop.press(&fold);
    assert_eq!(shop.s.sees(".pl-name")[0], name);
}

/// What it is for has two lines, and says when there is more.
#[test]
fn a_long_goal_has_two_lines_and_a_short_one_no_button() {
    let mut shop = Shop::with(wordy());
    shop.s.window.ui.set_viewport(1000.0, 900.0, 1.0);
    shop.s.run(300.0);
    let high = |shop: &mut Shop| {
        let it = shop.s.one(".pl-goal");
        shop.s.rect(it)[3]
    };
    assert!(high(&mut shop) < 50.0, "{}", high(&mut shop));
    let title = shop.s.one(".pl-title");
    // It was one line, and in a pane of half a window half of its title was cut.
    let title = shop.s.rect(title)[3];
    assert!((40.0..64.0).contains(&title), "two lines: {title}");
    // The red of a line that was taken out has a class "cut".
    let ink =
        |it: &str| shop.s.window.ui.node(shop.s.all(it)[0]).style().computed.color(stencil_ui::css::Property::Color);
    assert_eq!(ink(".pl-goal"), ink(".pl-why"));
    shop.press(".pl-more");
    assert!(high(&mut shop) > 60.0, "{}", high(&mut shop));
    shop.press(".pl-more");
    assert!(high(&mut shop) < 50.0);
    // One writes in what is drawn there, in the title too.
    for (at, name) in [(".pl-goal", "Why"), (".pl-title .pl-drawn", "Title")] {
        let [x, y, ..] = {
            let it = shop.s.one(at);
            shop.s.rect(it)
        };
        shop.s.press_at(x + 8.0, y + 10.0, PointerButton::Primary);
        shop.s.run(100.0);
        assert_eq!(focused(&shop.s), name);
    }
    let mut shop = Shop::with(sundays());
    assert!(shop.s.sees(".pl-more").is_empty());
}

/// "A helper" stood as loose words at the edge, and how it is going in another sign.
#[test]
fn a_helper_is_one_sign_with_its_state_and_its_time_stands_behind_what_it_does() {
    let mut shop = Shop::with(json!({"title": "Four", "steps": [
        {"words": "sleep 60000", "helper": true, "needs": [], "folder": "a"},
        {"words": "ask rm old.txt", "helper": true, "needs": [], "folder": "b"},
        {"words": "say Good", "helper": true, "needs": [], "folder": "c"},
        {"words": "say Later", "helper": true},
    ]}));
    shop.s.asks_first();
    let signs = |shop: &Shop| {
        shop.s
            .all(".pl-step .pl-sign .who")
            .into_iter()
            .map(|it| {
                ["who-named", "works", "asks", "done", "failed"]
                    .into_iter()
                    .find(|is| shop.s.window.ui.has_class(it, is))
                    .unwrap()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(signs(&shop), ["who-named"; 4]);
    let icons = shop.s.all(".pl-step .pl-sign .who > .who-is").into_iter().map(|it| shop.s.rect(it)[2]);
    assert_eq!(icons.collect::<Vec<_>>(), [16.0; 4], "nobody has them yet, and one sees who will");
    let who = shop.s.one(&format!("#who-{}", shop.ids()[0]));
    assert_eq!(
        shop.s.window.ui.node(who).style().computed.number(stencil_ui::css::Property::Opacity),
        Some(0.0),
        "it comes with the pointer"
    );
    shop.press("#start-plan");
    shop.until("each is somewhere else", |it| it.steps[1].state == State::Waits && it.steps[2].state == State::Done);
    shop.press(&format!("#done-{}", shop.home));
    assert_eq!(signs(&shop), ["done", "works", "asks", "who-named"]);
    let under = shop.s.one(&format!("#under-{}", shop.ids()[0]));
    let ui = &shop.s.window.ui;
    let parts: Vec<_> =
        ui.children(under).iter().map(|it| (ui.has_class(*it, "pl-says-now"), ui.text_content(*it))).collect();
    assert!(parts.len() == 2 && parts[0].0 && !parts[0].1.is_empty() && parts[1].1.ends_with('s'), "{parts:?}");
}

#[test]
fn the_agents_own_list_becomes_a_plan_with_one_press() {
    let mut shop = own_list();
    shop.s.no_side();
    shop.press(&format!("#doing-{}", shop.home));
    assert!(shop.s.says(".plan-glass").contains("say Mopped"));
    let there = |what: &str| shop.s.all(&format!(".plan-of-list{what}")).len();
    assert_eq!(
        (there(".now .glyph"), there(" .glyph"), there(".now .pl-nth")),
        (1, 1, 0),
        "the step it is at has the cells, as on the page"
    );
    nameless(&mut shop.s);
    shop.press("#make-plan");
    shop.until("a plan", |it| it.steps.len() == 2);
    assert_eq!(shop.s.window.nova.desk.front(), View::Plan(shop.home), "its page is there");
    assert!(shop.has("say Swept") && shop.there("#start-plan"), "{}", shop.page());
}

#[test]
fn a_page_beside_the_agents_own_list_says_that_there_is_one_and_takes_it() {
    let mut shop = own_list();
    let home = shop.home;
    shop.press(&format!("#plus-{home}"));
    shop.s.choose("Write a plan");
    shop.s.run(200.0);
    assert!(shop.has("The agent works by a list of its own, 2 steps"), "{}", shop.page());
    nameless(&mut shop.s);
    shop.press("#take-list");
    shop.until("a plan", |it| it.steps.len() == 2);
    assert!(shop.has("say Swept") && shop.there("#start-plan"), "{}", shop.page());
    assert!(!shop.there("#take-list") && !shop.has("a list of its own"), "one plan: {}", shop.page());
}

/// Tab until what is called so has the ring.
fn tab_to(shop: &mut Shop, name: &str) {
    let mut seen = vec![];
    for _ in 0..90 {
        shop.key(Key::Tab);
        let at = focused(&shop.s);
        if at == name {
            return;
        }
        seen.push(at);
    }
    panic!("Tab never comes to {name}: {seen:?}");
}

#[test]
fn all_of_it_goes_with_the_keys_alone_and_is_heard() {
    let mut shop = Shop::unopened(sundays());
    let press = |shop: &mut Shop| {
        shop.key(Key::Enter);
        shop.s.run(300.0);
    };
    // Past the box and once round the window, as every other place.
    tab_to(&mut shop, "Dismiss");
    shop.key(Key::Tab);
    assert_eq!(
        shop.s.window.ui.focused(),
        Some(shop.s.one(&format!("#plus-{}", shop.home))),
        "past the box, not round these four for ever"
    );
    tab_to(&mut shop, "Change");
    press(&mut shop);
    assert_eq!((shop.s.window.nova.desk.front(), &*focused(&shop.s)), (View::Plan(shop.home), "Plan"));

    // Who does the first step.
    tab_to(&mut shop, "Step 1 of 4");
    tab_to(&mut shop, "Who does it: This session in hours");
    press(&mut shop);
    assert_eq!(focused(&shop.s), "This session", "the ring is in the glass");
    shop.key(Key::Down);
    assert_eq!(focused(&shop.s), "A helper, in a session of its own");
    press(&mut shop);
    assert_eq!(shop.plan().steps[0].by, By::Helper(None));
    assert_eq!(focused(&shop.s), "Who does it: A helper in hours", "one is where one was");

    // The second one goes on top, and gets other words.
    tab_to(&mut shop, "Step 2 of 4");
    shop.s.key(Key::Up, ALT);
    assert_eq!(shop.words()[0], "say The page shows Sunday");
    assert_eq!(focused(&shop.s), "Step 1 of 4", "the ring goes with it");
    shop.edit(EditCommand::MoveDocEnd { extend: false });
    shop.types(" too");
    tab_to(&mut shop, "Start");
    press(&mut shop);
    assert_eq!(focused(&shop.s), "Plan", "the button is gone");
    shop.until("the plan is done", Plan::over);
    assert_eq!(shop.plan().steps[0].came, "The page shows Sunday too");
}

/// Who asks has its question at the box. With its page beside, all who help stand there, who needs the person first, and a
/// press goes to its thread.
#[test]
fn above_the_box_stand_the_helpers_and_a_press_goes_to_one() {
    let mut shop = Shop::with(json!({"title": "Two", "steps": [
        {"words": "sleep 60000", "helper": true, "needs": [], "folder": "a"},
        {"words": "ask rm old.txt", "helper": true, "needs": [], "folder": "b"},
    ]}));
    shop.s.asks_first();
    shop.press("#start-plan");
    shop.until("one works and one waits", |it| it.steps[0].state == State::Works && it.steps[1].state == State::Waits);
    shop.s.until("its question", |s| s.all(".question-of").len() == 1);
    nameless(&mut shop.s);
    // On the page its question stands under its words, in one line.
    let ids = shop.ids();
    let [words, under] =
        [field(&shop.s, shop.home, Field::Step(ids[1])), format!("#under-{}", ids[1])].map(|it| shop.s.one(&it));
    let ([x, y, _, h], [ux, uy, uw, uh]) = (shop.s.rect(words), shop.s.rect(under));
    assert!(
        (ux + 6.0 - x).abs() < 1.0 && uy >= y + h && uw > 60.0 && uh < 30.0,
        "{ux} {uy} {uw} {uh} under {x} {y} {h}"
    );
    shop.press(".question-of");
    shop.s.watch();
    shop.s.until("both hang there", |s| s.all(".helper").len() == 2);
    let all: Vec<String> = shop.s.all(".helper").into_iter().map(|it| name(&shop.s, it)).collect();
    assert!(all[0].ends_with("Needs you") && all[1].ends_with("Working"), "who needs one is first: {all:?}");
    nameless(&mut shop.s);
    let (asks, node) = (shop.plan().steps[1].thing, shop.s.all(".helper")[0]);
    shop.s.goes_to(node);
    assert_eq!(shop.s.window.nova.here(), asks);
}

/// Words as people really write them, as long as they may be, in a window as narrow as one can make it: nothing runs out
/// of the page, and all that can be pressed is there to be pressed.
#[test]
fn unkind_words_break_nothing_on_the_page() {
    let mut shop = unkind();
    let ids = shop.ids();
    for wide in [1440.0, 700.0] {
        shop.s.window.ui.set_viewport(wide, 900.0, 1.0);
        shop.s.run(300.0);
        let all = shop.s.one(".plan");
        let [left, _, w, _] = shop.s.rect(all);
        let mut keys: Vec<String> = ids
            .iter()
            .flat_map(|id| ["who", "under", "again", "past", "wish", "take", "leave"].map(|it| format!("#{it}-{id}")))
            .collect();
        keys.extend((1..3).flat_map(|nth| ["wish", "take", "leave"].map(|it| format!("#{it}-{}-{nth}", ids[2]))));
        let mut seen = 0;
        for key in keys {
            let Some(node) = shop.s.all(&key).first().copied() else { continue };
            let [x, _, w_, high] = shop.s.rect(node);
            seen += 1;
            let long = shop.s.window.ui.scroll_size(node).w;
            assert!(long <= w_ + 1.0, "{wide}: the words of {key} are {long} wide and have {w_}");
            assert!(
                x >= left - 1.0 && x + w_ <= left + w + 1.0,
                "{wide}: {key} at {x}, {w_} wide, runs out of {left}, {w} wide"
            );
            assert!(w_ >= 24.0 && high >= 23.5, "{wide}: {key} is {w_} by {high}");
        }
        assert!(seen >= 12, "{wide}: only {seen} of them are there");
        nameless(&mut shop.s);
    }
}

fn unkind() -> Shop {
    let far = "https://shop.example.com/admin/opening-hours/weekend-and-holidays/2026/sunday?view=calendar&staff=all&from=2026-12-27";
    let folder = "sites/warehouse-and-online-shop/checkout/payment-providers/invoice-and-direct-debit";
    let why = "The till says that the drawer number 14 was not closed yesterday evening, so nobody can change anything before";
    let mut shop = Shop::with(json!({
        "title": "Sonntagsöffnungszeiten für alle Filialen einschließlich der Lebensmittelabteilungsverwaltung in Garmisch-Partenkirchen",
        "why": format!("See {far} for what was agreed with everybody"),
        "steps": [
            {"words": format!("fail {why}"), "needs": [], "folder": folder, "helper": true, "done": format!("{far} answers")},
            {"words": "A", "needs": []},
            {"words": "Thêm giờ mở cửa ngày Chủ nhật cho tất cả các cửa hàng ở Thành phố Hồ Chí Minh", "helper": true, "folder": "b"},
            {"words": "افتح المتجر يوم الأحد من العاشرة حتى الثانية", "needs": [1, 2, 3]},
        ],
    }));
    let (thing, ids) = (shop.home, shop.ids());
    shop.press("#start-plan");
    for times in 0..3 {
        shop.until("it stopped again", |it| {
            matches!(it.steps[0].state, State::Stopped(_)) && it.steps[0].before.len() == times
        });
        if times < 2 {
            shop.press(&format!("#again-{}", ids[0]));
        }
    }
    // Written on three more computers, each a long one.
    for at in 0..3 {
        let words =
            format!("{at} {}", "A sentence that somebody wrote on the train and never looked at again. ".repeat(4));
        let set = Set::Words { words, was: "before all of it".into() };
        shop.s.window.nova.act(|d| d.do_plan(DoPlan::Step { thing, step: ids[2], set }));
    }
    shop.s.run(64.0);
    shop
}

#[test]
#[ignore = "pictures to look at"]
fn pictures() {
    let shoot = |s: &mut Screen, name: &str, wide: f32| {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(400.0);
        s.shot(&format!("plan-{name}-{wide}"));
    };
    let mut shop = Shop::with(json!({
        "title": "Open the shop on Sundays too",
        "why": "People ask for it every week, and the bakery next door is open as well.",
        "steps": [
            {"words": "say Open from 11 to 16", "needs": [], "folder": "hours", "helper": true},
            {"words": "sleep 60000", "needs": [], "folder": "page", "helper": true},
            {"words": "ask rm old-hours.txt", "needs": [], "folder": "staff", "helper": true},
            {"words": "fail The table of taxes is locked", "needs": [], "folder": "tax", "helper": true},
            {"words": "Try it as somebody who has never been here: look for the hours, order something for a Sunday, and call it off again.", "needs": [1, 2, 3, 4]},
            {"words": "Tell everybody", "done": "The letter is written and nobody has got it yet"},
        ],
    }));
    shop.s.asks_first();
    let ids = shop.ids();
    for wide in [900.0, 2000.0, 1440.0] {
        shoot(&mut shop.s, "before", wide);
    }
    shop.who(4);
    shoot(&mut shop.s, "step", 1440.0);
    shop.key(Key::Escape);
    shop.press(&format!("#rules-{}", shop.home));
    shoot(&mut shop.s, "rules", 1440.0);
    shop.key(Key::Escape);
    shop.s.run(300.0);
    let of = |at: usize| format!(".pl-step[data-step=\"{}\"]", ids[at]);
    let (a, b) = (shop.s.one(&of(1)), shop.s.one(&of(4)));
    let ([x, y, ..], [_, to, _, h]) = (shop.s.rect(a), shop.s.rect(b));
    shop.s.carries((x + 7.0, y + 16.0), (x + 60.0, to + h - 8.0));
    shoot(&mut shop.s, "drag", 1440.0);
    shop.key(Key::Escape);
    shop.press("#start-plan");
    shop.until("each is somewhere else", |it| {
        it.steps[0].state == State::Done
            && it.steps[2].state == State::Waits
            && matches!(it.steps[3].state, State::Stopped(_))
    });
    shoot(&mut shop.s, "goes", 1440.0);
    let home = shop.home;
    // The box now answers the helper first. Answer before asking the session to change its plan.
    shop.press(&format!("#{}", box_id(home)));
    shop.s.say("Leave the old hours alone");
    shop.until("the helper heard the answer", |it| it.steps[2].state == State::Done);
    shop.s.until("the box belongs to the session", |s| s.all(".question-of").is_empty());
    let change = json!({"change": true, "steps": [
        {"step": "6", "words": "Tell everybody who has asked, by letter"}, {"step": "5", "drop": true},
        {"after": "2", "words": "Look whether the bus comes on Sundays"},
    ]});
    let set = Set::Words { words: "The page shows Sunday, and the bakery".into(), was: "sleep 60000".into() };
    shop.s.window.nova.act(|d| {
        d.do_plan(DoPlan::Step { thing: home, step: ids[1], set });
        d.step_again(home, ids[3]);
    });
    shop.press(&format!("#{}", box_id(home)));
    shop.s.say(&format!("tool plan {change}"));
    shop.until("all of it", |it| {
        it.steps.iter().filter(|step| !step.wishes.is_empty()).count() == 3
            && it.steps.iter().any(|step| !step.before.is_empty() && matches!(step.state, State::Stopped(_)))
    });
    shoot(&mut shop.s, "changed", 1440.0);
    let mut shop = unkind();
    shoot(&mut shop.s, "unkind", 1440.0);
    shoot(&mut shop.s, "unkind", 700.0);
    shop.who(0);
    shoot(&mut shop.s, "unkind-glass", 700.0);
    let mut shop = own_list();
    shoot(&mut shop.s, "list", 1440.0);
    shop.press(&format!("#doing-{}", shop.home));
    shoot(&mut shop.s, "list-open", 1440.0);
}

/// How long it takes from a key to the picture in the longest plan, without the graphics card:
/// `cargo test --release -- --ignored --exact --nocapture plans::tests::sixty_steps_are_drawn_in_time`
#[test]
#[ignore = "a measurement"]
fn sixty_steps_are_drawn_in_time() {
    let mut took = vec![];
    for count in [4, 60] {
        let steps: Vec<_> = (0..count)
            .map(|at| json!({"words": format!("Step {at}: {}", "look at the hours and at the staff ".repeat(5)), "done": "It is there"}))
            .collect();
        let mut shop = Shop::with(json!({"title": "A long day", "steps": steps}));
        // The title opens the long step. The second press writes in it.
        shop.press(&format!(".pl-step[data-step=\"{}\"] .pl-name", shop.ids()[0]));
        shop.behind(0);
        assert!(focused(&shop.s).starts_with("Step 1 of "), "{}", focused(&shop.s));
        let row = shop.s.one(&field(&shop.s, shop.home, Field::Step(shop.ids()[0])));
        let before = shop.s.rect(row)[3];
        let mut all: Vec<f64> = (0..200)
            .map(|_| {
                let from = std::time::Instant::now();
                shop.s.does(InputEvent::Text("a".into()));
                shop.s.frame();
                shop.s.rect(row);
                from.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        assert!(shop.s.window.ui.input_value(row).ends_with(&"a".repeat(200)), "each letter came");
        assert!(shop.s.rect(row)[3] > before, "and was laid out");
        all.sort_by(f64::total_cmp);
        println!(
            "{count} steps, 200 letters: from the key to the picture half under {:.2} ms, 99 of 100 under {:.2} ms",
            all[100], all[198]
        );
        took.push(all[198]);
    }
    assert!(took[1] < 8.0, "{took:?}");
}

#[test]
fn a_press_into_a_sentence_from_the_talk_writes_there_at_once() {
    let mut shop = Shop::with(sundays());
    let home = shop.home;
    shop.press(&format!("#{}", box_id(home)));
    let first = field(&shop.s, home, Field::Step(shop.ids()[0]));
    shop.press(&first);
    assert_eq!(focused(&shop.s), "Step 1 of 4");
    // Beside the words the page has it, and a press into the box brings it back.
    shop.press(&format!("#{}", box_id(home)));
    shop.types("hello");
    assert_eq!(shop.s.window.nova.desk.paper(home).text, "hello");
}

#[test]
fn a_sentence_with_umlauts_becomes_two_where_the_caret_is() {
    let mut shop = Shop::with(json!({"title": "Grüße", "steps": [{"words": "Größe prüfen für Öl"}]}));
    shop.behind(0);
    (0..6).for_each(|_| shop.edit(EditCommand::MoveLeft { extend: false }));
    shop.key(Key::Enter);
    assert_eq!(shop.words(), ["Größe prüfen", "für Öl"]);
    shop.types("nur ");
    shop.key(Key::Escape);
    assert_eq!(shop.words()[1], "nur für Öl", "the caret stands before what went down");
    shop.behind(1);
    (0..10).for_each(|_| shop.edit(EditCommand::MoveLeft { extend: false }));
    shop.key(Key::Backspace);
    shop.types("!");
    shop.key(Key::Escape);
    assert_eq!(shop.words(), ["Größe prüfen! nur für Öl"], "and where both came together");
}

fn long(count: usize) -> Shop {
    let steps: Vec<_> = (0..count).map(|at| json!({"words": format!("Step {at}")})).collect();
    Shop::with(json!({"title": "A long day", "steps": steps}))
}

#[test]
fn where_one_writes_is_in_sight_and_a_drag_goes_on_beyond_the_end_of_the_page() {
    let mut shop = long(50);
    let page = format!("#{}", super::page_id(shop.home));
    let page = shop.s.one(&page);
    let [x, y, w, h] = shop.s.rect(page);
    shop.behind(0);
    for _ in 0..40 {
        shop.key(Key::Down);
        let at = shop.s.window.ui.focused().unwrap();
        let [_, top, _, high] = shop.s.rect(at);
        assert!(
            top >= y && top + high <= y + h,
            "{} stands at {top}, the page goes from {y} to {}",
            focused(&shop.s),
            y + h
        );
    }
    assert_eq!(focused(&shop.s), "Step 41 of 50");
    // From the end to the first: the page goes along while the pointer rests at its upper end, also when it is above it.
    let row = shop.s.window.ui.focused().unwrap();
    let id = shop.ids()[40];
    let [_, top, _, high] = shop.s.rect(row);
    shop.s.carries((x + 35.0, top + high / 2.0), (x + w / 2.0, y - 20.0));
    shop.s.run(6000.0);
    assert!(shop.s.window.ui.node(page).scroll.y < 1.0, "it is at its beginning");
    let to = (x + w / 2.0, y + 90.0);
    shop.s.does(InputEvent::PointerMove { x: to.0, y: to.1, pointer: Pointer::default(), mods: NONE });
    shop.s.run(48.0);
    let first = shop.s.one(&format!(".pl-step[data-step=\"{}\"]", shop.ids()[0]));
    let [_, top, ..] = shop.s.rect(first);
    let to = (to.0, top + 3.0);
    shop.s.does(InputEvent::PointerMove { x: to.0, y: to.1, pointer: Pointer::default(), mods: NONE });
    shop.s.run(48.0);
    let (pointer, button) = (Pointer::default(), PointerButton::Primary);
    shop.s.does(InputEvent::PointerUp { x: to.0, y: to.1, button, pointer, mods: NONE });
    shop.s.run(64.0);
    assert_eq!(shop.ids()[0], id);
}

#[test]
fn a_step_stays_in_the_hand_when_it_is_done_meanwhile() {
    let mut shop = Shop::with(sundays());
    let ids = shop.ids();
    let of = |at: usize| format!(".pl-step[data-step=\"{}\"]", ids[at]);
    assert_eq!(shop.s.each(".pl-sign .pl-nth"), ["1", "2", "3", "4"], "what is to come has its number and no dot");
    let (a, b) = (shop.s.one(&format!("{} .pl-nth", of(0))), shop.s.one(&of(2)));
    let (from, [x, y, _, h]) = (shop.s.middle(a), shop.s.rect(b));
    shop.s.carries(from, (x + 60.0, y + 3.0));
    let (thing, step) = (shop.home, ids[0]);
    shop.s.window.nova.act(|d| d.do_plan(DoPlan::Step { thing, step, set: Set::Done }));
    shop.s.run(48.0);
    let (x, y, pointer, button) = (x + 60.0, y + h - 3.0, Pointer::default(), PointerButton::Primary);
    shop.s.does(InputEvent::PointerMove { x, y, pointer, mods: NONE });
    shop.s.frame();
    shop.s.does(InputEvent::PointerUp { x, y, button, pointer, mods: NONE });
    shop.s.run(64.0);
    assert_eq!(shop.ids(), ids_of([1, 2, 0, 3], &ids));
    assert!(!shop.there(".pl-held"));
}

#[test]
fn a_press_on_start_right_behind_the_last_letter_starts_with_it() {
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [{"words": "say Four"}]}));
    shop.behind(0);
    let start = shop.s.one("#start-plan");
    let ((x, y), pointer, button) = (shop.s.middle(start), Pointer::default(), PointerButton::Primary);
    // No picture comes between them.
    "teen".chars().for_each(|c| shop.s.does(InputEvent::Text(c.into())));
    shop.s.does(InputEvent::PointerMove { x, y, pointer, mods: NONE });
    shop.s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods: NONE });
    shop.s.does(InputEvent::PointerUp { x, y, button, pointer, mods: NONE });
    shop.until("it is done", Plan::over);
    assert_eq!((&*shop.plan().steps[0].came, shop.plan().steps[0].before.len()), ("Fourteen", 0));
}

#[test]
fn what_is_dragged_is_at_the_pointer_also_when_everything_is_larger_and_the_page_was_scrolled() {
    let mut shop = long(50);
    shop.s.window.nova.act(|d| {
        while d.size() < 150 {
            d.resize(1);
        }
    });
    shop.s.run(200.0);
    shop.s.wheel(".pl-page", 300.0);
    shop.s.run(300.0);
    let page = shop.s.one(".pl-page");
    assert!(shop.s.window.ui.node(page).scroll.y > 200.0);
    let [x, y, _, h] = shop.s.rect(page);
    let signs = shop.s.all(".pl-step .pl-nth");
    let from = signs.into_iter().map(|it| shop.s.middle(it)).find(|at| at.1 > y + 100.0).unwrap();
    let to = (x + 200.0, y + h / 2.0);
    shop.s.carries(from, to);
    let held = shop.s.one(".pl-held");
    let [hx, hy, ..] = shop.s.rect(held);
    assert!((hx - to.0 - 18.0).abs() < 1.5 && (hy - to.1 - 15.0).abs() < 1.5, "{hx}, {hy} beside {to:?}");
}

#[test]
fn a_pull_over_the_words_of_what_is_proposed_marks_them_and_moves_nothing() {
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [
        {"words": "sleep 60000", "helper": true}, {"words": "say Two"}, {"words": "say Three"},
    ]}));
    shop.press("#start-plan");
    shop.until("it works", |it| it.steps[0].state == State::Works);
    let change = json!({"change": true, "steps": [{"after": "1", "words": "Look whether the bus comes on Sundays"}]});
    let talk = format!("#{}", box_id(shop.home));
    shop.press(&talk);
    shop.s.say(&format!("tool plan {change}"));
    shop.until("a proposal", |it| it.steps.len() == 4);
    let ids = shop.ids();
    let words = shop.s.one(".pl-reads");
    let [x, y, ..] = shop.s.rect(words);
    let last = shop.s.one(&format!(".pl-step[data-step=\"{}\"]", ids[3]));
    let [_, down, _, high] = shop.s.rect(last);
    shop.s.carries((x + 2.0, y + 10.0), (x + 100.0, y + 20.0));
    assert!(!shop.there(".pl-held"));
    let marked = stencil_ui::input::selection_text(&shop.s.window.ui);
    assert!(marked.starts_with("Look whe"), "{marked:?}");
    shop.s.pulls((x + 2.0, y + 10.0), (x + 100.0, down + high - 3.0));
    assert_eq!(shop.ids(), ids);
}

/// What an agent writes when nobody holds it back: whole paragraphs with code in them, and paths from the root on.
fn wordy() -> Value {
    json!({
        "title": "Bakery till: one counter for the shop, the web orders and the 13 delivery vans",
        "why": "Decide between the old till and the new `till-core` on equal footing, bring the web orders into the existing receipt v2 without a second table, and put all of it behind Contract 08 for the shop in the harbour and the vans that are offline half of the day.",
        "steps": [
            {"words": "Add the harbour shop's web counter (`counter/serve.mjs`) beside `desk` (Rust `till-core`) and `web+shop` inside `/srv/bakery/product/tills/counter/bench/` (`counters.py` + `bench.py`), equalize prices, taxes, printers, snapshots, budgets, and seeded order copies, and run a controlled comparison (including scripted offline + card terminal / cash drawer trials and restart/cancellation checks).", "needs": [], "folder": "counter", "helper": true, "done": "Both counters take the same made-up orders, prices, taxes and budgets, with normalized passes/seconds/tokens/costs/errors in one table."},
            {"words": "Extend `till-core` receipt v2 (`dev/bakery/product/tills/counter/src/run.rs:157-274`) under `bakery-books/proposals/03-receipts.md:44-55`'s `price_decision` parent, emitting `{drawer, query}` pairs (since the counter's paging cache evicts drawers), cashier/till/branch/commit/cost/refusals, and a clean permissioned exporter (`may_print`) into the bookkeeper's grouped lines.", "helper": true, "folder": "receipts", "done": "One versioned schema (`receipt_v3` / `price_decision`) holds cashier, commit, spend, branch, call ids and refusals, and keeps the private books apart from the shop's own journal."},
            {"words": "Close the Contract 08 (`08-counter-tools.md`) gap on `till-core` (`core/next` already has `/v1/describe`, single `/v1/ask`, `/v1/entries`, `/v1/act`): add batched `ask`, unified `open`, and draft-only `propose`, wire one shared drawer for the winning counter and verify with the 259-question suite.", "helper": true, "folder": "core", "done": "`till-core` offers batched `ask` (1 to 8 questions), unified `open` and draft-only `propose` over one drawer."},
        ],
    })
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_wordy_plan() {
    let shoot = |s: &mut Screen, name: &str| {
        for wide in [900.0, 1500.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(600.0);
            s.shot(&format!("wordy-{name}-{wide}"));
        }
    };
    let mut shop = Shop::unopened(wordy());
    shoot(&mut shop.s, "comes");
    shop.press(&format!("#change-{}", shop.home));
    shoot(&mut shop.s, "page");
    let fold = format!("#fold-{}", shop.ids()[0]);
    shop.press(&fold);
    shoot(&mut shop.s, "open");
    shop.press(&fold);
    shop.press("#start-plan");
    shop.s.run(400.0);
    shoot(&mut shop.s, "goes");
    let shown = shop.s.window.nova.desk.tab().unwrap().pane_of(View::Plan(shop.home)).unwrap();
    shop.s.window.nova.act(|d| d.close_pane(shown));
    shoot(&mut shop.s, "line");
}

/// A step whose helper waits for its plan kept the light of one at work and counted on, for hours.
#[test]
fn a_step_whose_helper_waits_for_its_plan_has_no_light_and_says_until_when() {
    let mut shop = Shop::with(json!({"title": "Taxes", "steps": [{"words": "limit 95", "helper": true}]}));
    shop.press("#start-plan");
    shop.until("it works", |it| it.steps[0].state == State::Works);
    let helper = |shop: &Shop| shop.plan().steps[0].thing;
    let home = shop.home;
    shop.s.until("its helper waits", |s| {
        let plan = s.window.nova.desk.plan(home).unwrap();
        plan.steps[0].thing.is_some_and(|it| s.window.nova.desk.waits_for_plan(it).is_some())
    });
    shop.s.run(1_000.0);
    assert!(helper(&shop).is_some());
    assert_eq!(shop.s.all(".pl-step .who.limit > .held").len(), 1, "the sign of a limit");
    assert!(shop.s.all(".pl-step .who.works").is_empty(), "it looks as if it were at work");
    // Its limit is an hour and a half from now, which late in the day is tomorrow.
    let says = shop.s.says(".pl-step .pl-says-now");
    assert!(says.starts_with("Limit resets ") && says.contains(" at "), "{}", shop.page());
    assert!(shop.s.all(".pl-step .pl-since").is_empty(), "no second is counted while nobody works");
    assert!(shop.s.all(".talk-now .who.works").is_empty(), "nor in the line over the box");
}

/// As narrow as a side gets, with its half of the gap between the two.
const NARROW: std::ops::Range<f32> = 324.0..330.0;

/// How wide the plan stands beside its talk. None: it does not.
fn side(shop: &mut Shop) -> Option<f32> {
    let there = shop.s.all(".pane .plan").into_iter().next()?;
    Some(shop.s.rect(there)[2])
}

fn is_narrow(shop: &mut Shop) -> bool {
    side(shop).is_some_and(|it| NARROW.contains(&it))
}

fn at(shop: &mut Shop, wide: f32) {
    shop.s.window.ui.set_viewport(wide, 900.0, 1.0);
    shop.s.run(600.0);
}

/// "Be cool if plan stays even on the right side" (125). One press on the line puts it there, no wider than it needs, and
/// nothing of it stands over the box any more. The words go on into the box.
#[test]
fn a_press_puts_the_plan_at_the_right_side_of_its_talk() {
    let mut shop = own_list();
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{}", shop.home));
    shop.s.run(500.0);
    assert!(is_narrow(&mut shop), "{:?}", side(&mut shop));
    assert!(shop.there(".plan .plan-of-list") && !shop.there(".plan-glass"), "{}", shop.page());
    assert!(!shop.there(".step-now"), "it is said once: {}", shop.s.says(".talk-now"));
    assert!(shop.there(".talk-does"), "what it does this moment stays");
    assert_eq!(shop.s.window.ui.focused(), Some(shop.s.one(&format!("#{}", box_id(shop.home)))));
    nameless(&mut shop.s);
    // Of a plan of Nova's it is the same.
    let mut shop = Shop::unopened(json!({"title": "Two", "steps": [{"words": "sleep 60000"}, {"words": "say Good"}]}));
    at(&mut shop, 1440.0);
    shop.press(&format!("#start-{}", shop.home));
    shop.until("it begins", Plan::begun);
    shop.s.run(500.0);
    shop.press(&format!("#doing-{}", shop.home));
    shop.s.run(500.0);
    assert!(is_narrow(&mut shop) && !shop.there(".step-now"), "{:?}", side(&mut shop));
    assert!(shop.has("say Good"), "{}", shop.page());
}

/// It stays when the turn is over and in the next one, with a tick at what is done. Nobody is at a step then.
#[test]
fn at_the_side_the_list_stays_from_turn_to_turn() {
    let mut s = Screen::new();
    s.say("plan say Swept, say Mopped\nhold\nplan +say Swept, +say Mopped\nsay Clean.");
    let home = s.window.nova.here().unwrap();
    s.until("its list", |s| !s.all(&format!("#doing-{home}")).is_empty());
    let mut shop = Shop { s, home };
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{home}"));
    shop.press(&format!("#done-{home}"));
    let steps = |shop: &Shop, what: &str| shop.s.all(&format!(".plan .plan-list .plan-of-list{what}")).len();
    assert_eq!((steps(&shop, ""), steps(&shop, ".past"), steps(&shop, ".now .glyph")), (2, 1, 1));
    // Before each step is one sign, and no number of the list beside it.
    let [pane, _, ..] = shop.s.rect(shop.s.one(".plan"));
    let tick = shop.s.all(".plan .plan-tick")[0];
    let [x, ..] = shop.s.rect(tick);
    assert!(x - pane < 28.0, "{x} in {pane}");
    std::fs::write(shop.s.folder().join("go"), "").unwrap();
    shop.s.until("it is done", |s| s.says(".answer").contains("Clean.") && s.window.nova.desk.running().is_empty());
    shop.s.run(400.0);
    assert_eq!((steps(&shop, ""), steps(&shop, ".past"), steps(&shop, ".now")), (2, 2, 0));
    assert!(!shop.there(".plan #make-plan"), "nothing is left to do in it");
    shop.press(&format!("#{}", box_id(home)));
    shop.s.say("say Next.");
    shop.s.until("the next turn", |s| s.text().contains("Next.") && s.window.nova.desk.running().is_empty());
    shop.s.run(400.0);
    assert_eq!((is_narrow(&mut shop), steps(&shop, ".past")), (true, 2));
}

/// In the talk the card "The agent's list" still stood when the list was at the side (99, LEAD of 31 December). There it is said
/// once, and it stands in the talk again when the side is closed.
#[test]
fn a_list_at_the_side_is_no_card_in_its_talk() {
    let mut s = Screen::new();
    s.say("plan say Swept, say Mopped\nhold\nplan +say Swept, +say Mopped\nsay Clean.");
    let home = s.window.nova.here().unwrap();
    s.until("its list", |s| !s.all(&format!("#doing-{home}")).is_empty());
    let mut shop = Shop { s, home };
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{home}"));
    std::fs::write(shop.s.folder().join("go"), "").unwrap();
    shop.s.until("it is done", |s| s.says(".answer").contains("Clean.") && s.window.nova.desk.running().is_empty());
    shop.s.say("say Next.");
    shop.s.until("the next turn", |s| s.text().contains("Next.") && s.window.nova.desk.running().is_empty());
    shop.s.run(1_600.0);
    let cards = |shop: &mut Shop| {
        let all = shop.s.all(".row-plan .card");
        all.into_iter().filter(|it| shop.s.rect(*it)[3] > 0.0).count()
    };
    assert_eq!((is_narrow(&mut shop), cards(&mut shop)), (true, 0), "{}", shop.s.says(".talk"));
    shop.s.window.nova.act(|d| d.shut_tool(View::Plan(home)));
    shop.s.run(600.0);
    assert_eq!((side(&mut shop), cards(&mut shop)), (None, 1), "{}", shop.s.says(".talk"));
}

/// Nothing is asked and there is no setting: who has one there gets the next one there too, until one is closed. It never comes
/// while one reads, for it would push the words aside: it waits until one comes back to that session, and stands there in the
/// first picture.
#[test]
fn the_next_plan_comes_to_the_side_when_one_comes_back_until_one_closes_it() {
    let mut shop = own_list();
    at(&mut shop, 1440.0);
    let first = shop.home;
    let mut next = |shop: &mut Shop| {
        shop.s.press("#new-tab");
        shop.s.run(300.0);
        shop.s.say("plan say Baked, say Sold\nwait");
        shop.home = shop.s.window.nova.here().unwrap();
        let home = shop.home;
        shop.s.until("its list", |s| s.window.nova.desk.doing(home).is_some());
        shop.s.run(600.0);
        assert_eq!((side(shop), shop.there(".step-now")), (None, true), "nothing is pushed in the middle of a turn");
        shop.s.window.nova.act(|d| d.go(View::Thing(first)));
        shop.s.run(300.0);
        shop.s.window.nova.act(|d| d.go(View::Thing(home)));
        shop.s.run(20.0);
        let there = is_narrow(shop);
        assert!(!there || stands(shop), "in the first picture it stands, and nothing slides");
        (there, shop.there(".step-now"))
    };
    assert_eq!(next(&mut shop), (false, true), "nobody put one there yet");
    let home = shop.home;
    shop.press(&format!("#doing-{home}"));
    assert_eq!(next(&mut shop), (true, false));
    let home = shop.home;
    shop.s.window.nova.act(|d| d.shut_tool(View::Plan(home)));
    shop.s.run(600.0);
    assert_eq!((side(&mut shop), shop.there(".step-now")), (None, true), "closed, and it does not come back");
    assert_eq!(next(&mut shop), (false, true), "nor does the next one");
}

/// Each pane is seen where it ends.
fn stands(shop: &mut Shop) -> bool {
    let all = shop.s.all("#panes > .pane");
    let there = |it: NodeId| {
        let (seen, [x, _, wide, _]) = (glide::seen(&shop.s.window.ui, it), shop.s.rect(it));
        (seen.x, seen.w) == (x, wide)
    };
    all.len() == 2 && all.into_iter().all(there)
}

/// What one sends is the other moment for it: the words move then anyway.
#[test]
fn a_plan_that_came_in_a_turn_goes_to_the_side_with_the_next_message() {
    let mut shop = own_list();
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{}", shop.home));
    shop.s.press("#new-tab");
    shop.s.run(300.0);
    shop.s.say("plan +say Baked, say Sold\nsay One is left.");
    let home = shop.s.window.nova.here().unwrap();
    shop.home = home;
    shop.s.until("it rests", |s| s.says(".answer").contains("One is left.") && !s.window.nova.desk.paper(home).works);
    shop.s.run(600.0);
    assert_eq!(side(&mut shop), None);
    shop.s.say("sleep 60000");
    shop.s.run(20.0);
    assert!(is_narrow(&mut shop) && stands(&mut shop), "{:?}", side(&mut shop));
}

/// It takes no place that is taken. Behind a page it waits in its tab, and the line over the box says how far it is.
#[test]
fn a_plan_that_comes_by_itself_pushes_no_page_aside() {
    let mut shop = own_list();
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{}", shop.home));
    shop.s.press("#new-tab");
    shop.s.run(300.0);
    shop.s.say("say Hello");
    shop.s.until("it rests", |s| {
        s.says(".answer").contains("Hello") && !s.window.nova.desk.paper(s.window.nova.here().unwrap()).works
    });
    let home = shop.s.window.nova.here().unwrap();
    shop.home = home;
    let pane = shop.s.window.nova.desk.tab().unwrap().pane_of(View::Thing(home)).unwrap();
    shop.s.window.nova.act(|d| d.open_tool(pane, nova_desk::Opens::Page));
    shop.s.run(600.0);
    let shown = |shop: &Shop| shop.s.window.nova.desk.tab().unwrap().panes().last().unwrap().view;
    let page = shown(&shop);
    assert!(matches!(page, View::New(_)));
    shop.press(&format!("#{}", box_id(home)));
    shop.s.say("plan say Baked, say Sold\nwait");
    shop.s.until("its list", |s| s.window.nova.desk.doing(home).is_some());
    shop.s.run(600.0);
    shop.s.window.nova.act(|d| d.go(View::Control));
    shop.s.run(300.0);
    shop.s.window.nova.act(|d| d.go(View::Thing(home)));
    shop.s.run(300.0);
    assert_eq!((shown(&shop), shop.there(".step-now")), (page, true), "the page stays in front");
    let tools = |shop: &Shop| {
        let tab = shop.s.window.nova.desk.tab().unwrap();
        tab.panes().iter().flat_map(|it| tab.tools(it.id).to_vec()).collect::<Vec<_>>()
    };
    assert_eq!(tools(&shop), [page, View::Plan(home)]);
    // One press brings it to the front, with the room that a side has.
    shop.press(&format!("#doing-{home}"));
    shop.s.run(500.0);
    let wide = side(&mut shop).expect("in front");
    assert!(wide > 400.0 && !shop.there(".step-now"), "{wide}");
}

/// "A plan at the side while the window gets narrower must go behind its tab without the talk jumping, and come back when there
/// is room again" (LEAD, 8263637607).
#[test]
fn without_room_the_plan_goes_and_comes_back_and_the_talk_stays_where_it_is() {
    let mut s = Screen::new();
    // Long enough to break elsewhere at each width.
    let line =
        format!("The till {}\\n\\n", "takes the order once now and tells the kitchen of it, ".repeat(4)).repeat(16);
    s.say(&format!("plan say Swept, say Mopped\nsay {line}\nwait"));
    let home = s.window.nova.here().unwrap();
    s.until("the answer", |s| s.says(".answer").matches("The till").count() == 16);
    let mut shop = Shop { s, home };
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{home}"));
    shop.s.run(500.0);
    // One reads in the middle of it.
    shop.s.wheel(".talk-scroll", -500.0);
    shop.s.run(600.0);
    let first = |shop: &mut Shop| {
        let all: Vec<_> = shop.s.all(".answer p").into_iter().map(|it| shop.s.rect(it)[1]).collect();
        all.into_iter().enumerate().filter(|it| it.1 > 120.0).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
    };
    let was = first(&mut shop);
    for (wide, there) in [(1100.0, true), (905.0, true), (890.0, false), (860.0, false), (1100.0, true), (1440.0, true)]
    {
        at(&mut shop, wide);
        assert_eq!((side(&mut shop).is_some(), shop.there(".step-now")), (there, !there), "at {wide}");
        // What stands half over the upper edge can break into a line more or less.
        let now = first(&mut shop);
        assert!(was.0 == now.0 && (was.1 - now.1).abs() < 49.0, "at {wide} the talk jumped: {was:?}, now {now:?}");
    }
    let now = first(&mut shop);
    assert!(was.0 == now.0 && (was.1 - now.1).abs() < 1.0, "it is where it was: {was:?}, now {now:?}");
    assert!(is_narrow(&mut shop), "{:?}", side(&mut shop));
}

/// Before one starts a plan one can say something about a single step, as in Grok Build (148). The agent writes it anew.
#[test]
fn a_press_on_a_step_of_the_offer_lets_one_say_something_about_it() {
    let mut shop = Shop::unopened(sundays());
    let home = shop.home;
    let typed = |shop: &Shop| shop.s.window.ui.input_value(shop.s.one(&format!("#{}", box_id(home)))).to_owned();
    assert!(shop.s.says(".plan-comes").contains("People ask for it every week"), "why it is so");
    let hint = |shop: &Shop| {
        let field = shop.s.one(&format!("#{}", box_id(home)));
        shop.s.window.ui.attr(field, "placeholder").and_then(|it| it.text()).unwrap().trim().to_owned()
    };
    assert_eq!(hint(&shop), "Or describe what to change");
    nameless(&mut shop.s);
    shop.press(".plan-names li:nth-child(2) button");
    shop.types("Also in the app");
    assert_eq!(typed(&shop), "Step 2: Also in the app");
    // One that was pressed by mistake goes, and nothing that was written does.
    shop.press(".plan-names li:nth-child(3) button");
    shop.press(".plan-names li:nth-child(4) button");
    shop.types("Who looks?");
    assert_eq!(typed(&shop), "Step 2: Also in the app\nStep 4: Who looks?");
    shop.press(".plan-names li:nth-child(2) button");
    assert_eq!(typed(&shop), "Step 2: Also in the app\nStep 4: Who looks?", "it is there already");
    assert!(!shop.plan().begun(), "nothing starts by that");
    shop.s.key(Key::Enter, NONE);
    shop.s.until("it is said", |s| s.says(".said").contains("Step 4: Who looks?"));
    // The words are on the page before the engine has them, and the plan goes when it has.
    shop.s.until("the agent answers first", |s| s.all(".plan-comes").is_empty());
    shop.s.run(300.0);
    assert_ne!(hint(&shop), "Or describe what to change");
}

/// In other programs the signs of steps stay behind what is done. Here each picture says what the engine last said (148).
#[test]
fn the_sign_of_a_step_never_stays_behind_what_is_done() {
    let steps = ["sleep 300", "sleep 301", "sleep 302"].map(|it| json!({"words": it}));
    let mut shop = Shop::unopened(json!({"title": "Three", "steps": steps}));
    at(&mut shop, 1440.0);
    let home = shop.home;
    shop.press(&format!("#start-{home}"));
    shop.s.window.nova.act(|d| d.plan_beside(home));
    shop.s.window.nova.my::<Plans>().done.insert(home);
    shop.s.frame();
    let mut seen = vec![];
    while !shop.plan().over() {
        let done = shop.plan().steps.iter().filter(|it| it.state == State::Done).count();
        let drawn = [".plan .pl-step.past", ".plan .pl-step .pl-tick"].map(|it| shop.s.all(it).len());
        assert_eq!(drawn, [done, done], "{}", shop.page());
        seen.push(done);
        assert!(seen.len() < 4_000, "it never ends: {seen:?}");
        shop.s.frame();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(seen.contains(&0) && seen.iter().any(|it| *it > 0), "it was seen on the way: {seen:?}");
    shop.s.run(100.0);
    assert_eq!(shop.s.all(".plan .pl-step .pl-tick").len(), 3);
    assert!(!shop.there("#start-plan") && !shop.there(".plan-comes"), "nothing is left to start");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_plan_over_the_box_and_at_the_side() {
    let sizes = [(1440.0, 900.0), (860.0, 760.0)];
    let capture = |s: &mut Screen, name: &str| {
        for (wide, high) in sizes {
            s.still_at(&format!("{name}-{wide}"), wide, high);
        }
    };
    let steps = "Read how the till rounds, Round each line once, Tell the kitchen of it, Run the tests, Write it down";
    let done: String = steps.split(", ").map(|it| format!("+{it}")).collect::<Vec<_>>().join(", ");
    let words = "I look at how the till rounds first. Then I change it in one place, and the kitchen hears of it.";
    let mut s = Screen::new();
    s.say(&format!(
        "say {words}\nplan +{}\nread src/till.ts, src/tax.ts\nran npm test => 46 passed\nedit src/till.ts one\\ntwo\nrun npm run build\nhold\nplan {done}\nsay Each line is rounded once now.\nhold",
        steps.replacen(", ", ", +", 1)
    ));
    let home = s.window.nova.here().unwrap();
    s.until("its list", |s| !s.all(&format!("#doing-{home}")).is_empty() && s.says(".talk-now").contains("uild"));
    let mut shop = Shop { s, home };
    capture(&mut shop.s, "over");
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{home}"));
    shop.s.run(500.0);
    capture(&mut shop.s, "side");
    std::fs::write(shop.s.folder().join("go"), "").unwrap();
    shop.s.until("the end", |s| s.says(".answer").contains("once now"));
    shop.s.run(500.0);
    capture(&mut shop.s, "done");
    let steps: Vec<_> =
        ["sleep 60000", "say The page shows Sunday", "say Everybody knows"].map(|it| json!({"words": it})).into();
    let mut shop = Shop::unopened(json!({"title": "Open the shop on Sundays too", "steps": steps}));
    capture(&mut shop.s, "comes");
    at(&mut shop, 1440.0);
    shop.press(&format!("#start-{}", shop.home));
    shop.until("it begins", Plan::begun);
    capture(&mut shop.s, "novas");
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{}", shop.home));
    shop.s.run(500.0);
    capture(&mut shop.s, "novas-side");
    // The list becomes a plan at the same place, and two sessions have one each.
    let mut shop = own_list();
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{}", shop.home));
    shop.s.run(500.0);
    shop.press(".plan .pl-list #make-plan");
    shop.s.run(500.0);
    capture(&mut shop.s, "made");
    let mut shop = own_list();
    at(&mut shop, 1920.0);
    shop.press(&format!("#doing-{}", shop.home));
    let next = beside_another(&mut shop);
    shop.press(&format!("#doing-{next}"));
    shop.s.run(500.0);
    shop.s.still_at("two-1920", 1920.0, 1000.0);
}

fn plans_seen(s: &Screen, homes: &[ThingId]) -> Vec<bool> {
    homes.iter().map(|it| !s.all(&format!("#{}", super::view::page_id(*it))).is_empty()).collect()
}

/// A second session beside the first, each with a list of its own.
fn beside_another(shop: &mut Shop) -> ThingId {
    shop.s.key(Key::Char('d'), Modifiers { primary: true, ..NONE });
    shop.s.run(400.0);
    shop.s.say("plan say Baked, say Sold\nwait");
    let next = shop.s.window.nova.here().unwrap();
    shop.s.until("its list", |s| s.window.nova.desk.doing(next).is_some());
    shop.s.run(600.0);
    next
}

/// Of two sessions side by side the one whose line was pressed shows its plan, and not the other one.
#[test]
fn of_two_sessions_the_plan_that_was_pressed_is_seen() {
    let mut shop = own_list();
    at(&mut shop, 1440.0);
    let next = beside_another(&mut shop);
    shop.press(&format!("#doing-{next}"));
    shop.s.run(600.0);
    assert_eq!(plans_seen(&shop.s, &[shop.home, next]), [false, true], "the first and the pressed one");
    assert_eq!(shop.s.all(".pane .dock-in").len(), 2, "both talks are still there");
}

/// The one that stands there keeps its place when the other session begins a plan, and the line of that one still leads to it.
#[test]
fn of_two_sessions_the_line_of_the_one_without_room_leads_to_its_plan() {
    let mut shop = own_list();
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{}", shop.home));
    shop.s.run(500.0);
    let next = beside_another(&mut shop);
    assert_eq!(plans_seen(&shop.s, &[shop.home, next]), [true, false], "it takes no place that is taken");
    shop.press(&format!("#doing-{next}"));
    shop.s.run(600.0);
    assert!(plans_seen(&shop.s, &[next])[0] || shop.there(".plan-glass"), "a press that does nothing");
}

/// Two talks and two plans side by side: where they have room nobody has to go.
#[test]
fn two_sessions_with_a_plan_each_stand_together_as_soon_as_there_is_room() {
    for wide in [1720.0, 1920.0] {
        let mut shop = own_list();
        at(&mut shop, wide);
        shop.press(&format!("#doing-{}", shop.home));
        shop.s.run(500.0);
        let next = beside_another(&mut shop);
        shop.press(&format!("#doing-{next}"));
        shop.s.run(500.0);
        assert_eq!(plans_seen(&shop.s, &[shop.home, next]), [true, true], "at {wide}");
        let all: Vec<_> = shop.s.all("#panes > .pane").into_iter().map(|it| shop.s.rect(it)[2]).collect();
        assert!(all.len() == 4 && all.iter().all(|it| *it > 320.0), "at {wide}: {all:?}");
    }
}

/// Where both have room each is as narrow as a side gets.
#[test]
fn of_two_sessions_both_plans_are_narrow() {
    let mut shop = own_list();
    at(&mut shop, 2560.0);
    shop.press(&format!("#doing-{}", shop.home));
    shop.s.run(500.0);
    let next = beside_another(&mut shop);
    let first = shop.s.rect(shop.s.all(".pane")[0]);
    shop.press(&format!("#doing-{next}"));
    shop.s.run(500.0);
    assert_eq!(plans_seen(&shop.s, &[shop.home, next]), [true, true]);
    assert_eq!(shop.s.rect(shop.s.all(".pane")[0]), first, "it takes only from its own talk");
    let wide = [shop.home, next].map(|it| shop.s.rect(shop.s.one(&format!("#{}", super::view::page_id(it))))[2]);
    assert!(wide.iter().all(|it| *it < 335.0), "{wide:?}");
}

/// After a start only the newest of a talk is there, and its list can stand further back.
#[test]
fn after_a_start_the_list_of_a_long_talk_is_still_at_its_side() {
    let mut s = Screen::new();
    let more: String = (0..130).map(|i| format!("\nread f{i}.ts\nsay Line {i}.")).collect();
    s.say(&format!("plan +say Swept, say Mopped{more}\nsay Clean."));
    let home = s.window.nova.here().unwrap();
    s.until("it is done", |s| s.text().contains("Clean.") && s.window.nova.desk.running().is_empty());
    let mut shop = Shop { s, home };
    at(&mut shop, 1440.0);
    shop.s.window.nova.act(|d| d.plan_beside(home));
    shop.s.run(600.0);
    let there = |s: &Screen| (s.all(".plan .plan-of-list").len(), s.all(".plan textarea").len());
    assert_eq!(there(&shop.s), (2, 0));
    let mut s = shop.s.again();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("the talk", |s| s.text().contains("Clean."));
    s.run(1000.0);
    let pages: Vec<_> = s.all(".plan .pl-page").into_iter().map(|it| (name(&s, it), s.rect(it))).collect();
    assert_eq!(pages.len(), 1, "{pages:?}");
    assert_eq!(there(&s), (2, 0), "its steps, and no empty fields of a plan that nobody writes");
}

/// The line over the box is silent while the list stands at the side, so the step it is at has to be in sight there.
#[test]
fn of_forty_steps_the_one_it_is_at_is_in_sight() {
    let mut s = Screen::new();
    let steps: Vec<_> = (0..40).map(|i| format!("Look at till {i}")).collect();
    let until = |done: usize| steps.join(", ").replacen("Look", "+Look", done).replace("++", "+");
    s.say(&format!("plan {}\nhold a\nplan {}\nhold b\nplan {}\nwait", until(30), until(33), until(36)));
    let home = s.window.nova.here().unwrap();
    s.until("its list", |s| !s.all(&format!("#doing-{home}")).is_empty());
    let mut shop = Shop { s, home };
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{home}"));
    shop.s.run(500.0);
    assert!(!shop.there(".step-now"));
    let sees = |shop: &mut Shop| {
        let now = shop.s.rect(shop.s.one(".plan .plan-of-list.now"));
        let page = shop.s.rect(shop.s.one(".plan .pl-page"));
        now[1] >= page[1] && now[1] + now[3] <= page[1] + page[3]
    };
    assert!(sees(&mut shop), "when it opens");
    let is_at = |shop: &mut Shop, step: usize| {
        shop.s.until("the next step", |s| s.window.nova.desk.doing(home).is_some_and(|it| it.at == step));
        shop.s.run(200.0);
    };
    shop.s.goes_on("a");
    is_at(&mut shop, 33);
    assert!(sees(&mut shop), "it goes along");
    // Who reads what is done is left alone.
    shop.press(&format!("#done-{home}"));
    shop.s.run(400.0);
    shop.s.wheel(".plan .pl-page", -5000.0);
    shop.s.run(400.0);
    let down = |shop: &Shop| shop.s.window.ui.node(shop.s.one(".plan .pl-page")).scroll.y;
    assert!(down(&shop) < 1.0 && !sees(&mut shop), "{}", down(&shop));
    shop.s.goes_on("b");
    is_at(&mut shop, 36);
    assert!(down(&shop) < 1.0, "{}", down(&shop));
}

/// Who writes a plan of their own at the side sees nothing of the list there, so the line says how far it is.
#[test]
fn while_one_writes_a_plan_the_line_still_says_what_goes_on() {
    let mut shop = own_list();
    at(&mut shop, 1440.0);
    super::open(&mut shop.s.window.nova, shop.home);
    shop.s.run(500.0);
    assert_eq!((shop.s.all(".plan textarea").len(), shop.there(".plan .plan-of-list")), (3, false));
    assert!(shop.there(".step-now"), "{}", shop.page());
    shop.press(&format!("#doing-{}", shop.home));
    assert!(shop.s.says(".plan-glass").contains("say Mopped"), "and it shows the list: {}", shop.page());
}

/// The list and the fields never stand in one side at the same time.
#[test]
fn who_begins_a_plan_beside_the_list_has_the_fields_alone() {
    let mut shop = own_list();
    at(&mut shop, 1440.0);
    shop.press(&format!("#doing-{}", shop.home));
    shop.s.run(500.0);
    super::open(&mut shop.s.window.nova, shop.home);
    shop.s.run(500.0);
    let pages: Vec<_> =
        shop.s.all(".plan .pl-page").into_iter().map(|it| (name(&shop.s, it), shop.s.rect(it))).collect();
    assert_eq!(pages.len(), 1, "{pages:?}");
}

/// "Make it a plan" stands under the list, and what it makes is what one sees then.
#[test]
fn the_list_at_the_side_becomes_the_plan_that_one_makes_of_it() {
    let mut shop = own_list();
    at(&mut shop, 1440.0);
    let home = shop.home;
    shop.press(&format!("#doing-{home}"));
    shop.s.run(500.0);
    shop.press(".plan .pl-list #make-plan");
    shop.s.until("a plan of Nova's", |s| s.window.nova.desk.plan(home).is_some());
    shop.s.run(500.0);
    let pages: Vec<_> =
        shop.s.all(".plan .pl-page").into_iter().map(|it| (name(&shop.s, it), shop.s.rect(it))).collect();
    assert_eq!(pages.len(), 1, "{pages:?}");
    assert_eq!(focused(&shop.s), "Title", "the caret stands in its first field");
    assert!(shop.has("say Mopped") && shop.there("#start-plan"), "{}", shop.page());
}

/// A session went on at another computer, and its plan stayed. Here it can be read, and nothing offers to start it.
#[test]
fn the_plan_of_one_that_went_on_elsewhere_has_no_start() {
    use nova_model::{Down, Elsewhere, Host, HostId, Leaving, Row};
    let steps = json!({"title": "Sundays", "steps": [{"words": "say One"}, {"words": "say Two", "helper": true}]});
    let mut shop = Shop::unopened(steps);
    let home = shop.home;
    assert!(shop.there(".plan-comes"));
    shop.press(&format!("#{}", box_id(home)));
    shop.types("half a word");
    let mut row = shop.s.window.nova.desk.thing(home).unwrap().clone();
    let studio = Host {
        id: HostId::new(),
        name: "Studio".into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    row.elsewhere = Some(Box::new(Elsewhere { host: studio, nick: None, thing: ThingId::new(), way: Leaving::Went }));
    row.rev += 1_000;
    let rows = Down::Rows { rev: row.rev, rows: vec![Row::Thing(row)], anew: false };
    shop.s.window.nova.act(|d| d.hear(nova_desk::HERE, rows));
    shop.s.run(600.0);
    shop.s.shot("plan-went-elsewhere");
    assert!(shop.s.says(".talk-relay").contains("Continued on Studio"));
    let sent = shop.s.window.nova.asked.len();
    shop.key(Key::Enter);
    shop.s.run(300.0);
    let does = |up: &nova_model::Up| matches!(up, nova_model::Up::Do(_));
    println!("Enter: {:?}", shop.s.window.nova.asked[sent..].iter().filter(|it| does(it)).collect::<Vec<_>>());
    assert_eq!(shop.s.window.nova.desk.paper(home).text, "half a word", "they stand nowhere else");
    assert!(!shop.there(".plan-comes") && !shop.there(".plan-starts"), "it offers to start what stays");
    super::open(&mut shop.s.window.nova, home);
    shop.s.run(400.0);
    shop.s.shot("plan-went-elsewhere-page");
    assert!(shop.has("Sundays"), "one can still read it");
    assert!(!shop.there("#start-plan"), "{}", shop.page());
}
