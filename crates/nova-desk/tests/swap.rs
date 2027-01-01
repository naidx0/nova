//! Another model is chosen while one works: what the box and the talk know of it.
#![allow(clippy::unwrap_used)]

use crate::world::*;
use nova_desk::*;
use nova_model::*;

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
    talk: ThingId,
}

fn of(agent: &str, model: &str, effort: &str) -> Pick {
    Pick { agent: agent.into(), model: Some(model.into()), effort: Some(effort.into()) }
}

fn said(by: Who, text: &str, pick: Pick, sent: Sent) -> Body {
    Body::Said(Said {
        by,
        text: text.into(),
        files: vec![],
        pick: Some(pick),
        sent,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

impl World {
    /// Opus is at work in it.
    fn new() -> Self {
        let mut c = Engine::new("here", 1);
        (c.calm, c.part) = (true, 1000);
        let shop = c.space("Shop");
        let talk = c.thread(shop, "Pay twice");
        c.change(talk, |it| {
            (it.kind, it.at_it) =
                (Kind::Thread { pick: Some(of("claude", "opus", "high")) }, Some(of("claude", "opus", "high")));
            it.mark = Mark::Working { work: Work::Think };
        });
        c.add(talk, said(Who::Me, "Mend it", of("claude", "opus", "high"), Sent::Taken));
        let mut it = Self { app: App::new(1, 1), all: vec![c], rng: Rng(1), talk };
        it.rest();
        it.app.desk.go(View::Thing(talk));
        it.rest();
        it
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn swap(&self) -> Option<(String, String, bool, bool)> {
        self.app.desk.swap(self.talk).map(|it| (it.now.agent, it.next.agent, it.same, it.goes))
    }

    fn says(&self) -> Vec<String> {
        let row = |row: nova_desk::Row| match row.is {
            Is::Said(it) => format!("said {} {}", it.text, it.note.unwrap_or_default()),
            Is::Speaks(who) => format!("speaks {}", who.agent),
            Is::Words { text, .. } => text.to_owned(),
            Is::End(it) => format!("end {it}"),
            _ => "else".into(),
        };
        // What waits stands under it, at the box.
        let waits = self.app.desk.said_waiting(self.talk);
        let waits = waits.into_iter().map(|it| format!("said {} {}", it.text, it.note.unwrap_or_default()));
        self.app.desk.talk(self.talk).map(row).chain(waits).collect()
    }
}

#[test]
fn the_box_knows_who_works_and_who_is_next_and_forgets_it_again() {
    let mut w = World::new();
    assert_eq!(w.swap(), None);
    w.app.desk.pick(w.talk, of("claude", "opus", "low"));
    assert_eq!(w.swap(), Some(("claude".into(), "claude".into(), true, false)), "the same one, thinking less");
    w.app.desk.pick(w.talk, of("codex", "sol", "high"));
    assert_eq!(w.swap(), Some(("claude".into(), "codex".into(), false, false)));
    w.app.desk.stay(w.talk);
    assert_eq!(w.swap(), None);
    w.app.desk.pick(w.talk, of("codex", "sol", "high"));
    w.all[0].change(w.talk, |it| (it.at_it, it.mark) = (None, Mark::Fresh));
    w.rest();
    assert_eq!(w.swap(), None, "nobody works any more");
}

#[test]
fn switch_now_is_sent_once_with_the_one_that_is_chosen() {
    let mut w = World::new();
    w.app.desk.switch_now(w.talk);
    w.app.desk.pick(w.talk, of("codex", "sol", "high"));
    w.app.desk.switch_now(w.talk);
    assert!(w.swap().is_some_and(|it| it.3), "it goes on its way");
    w.app.desk.switch_now(w.talk);
    w.app.act(&mut w.all);
    let sent: Vec<_> = w
        .app
        .ups
        .iter()
        .filter_map(
            |up| if let Up::Do(Do { act: Act::Switch { pick, .. }, .. }) = up { Some(pick.clone()) } else { None },
        )
        .collect();
    assert_eq!(sent, [of("codex", "sol", "high")]);
}

fn resend(sent: Sent, failed: Pick, chosen: Option<Pick>) {
    use serde_json::{from_value, json, to_value};

    let mut w = World::new();
    let talk = w.talk;
    // The host kept P but fell back to the one who answered before it.
    w.all[0].change(talk, |it| {
        it.answers = it.at_it.take();
        it.mark = Mark::Stopped;
    });
    let item = w.all[0].add(talk, said(Who::Me, "P", failed, sent));
    w.rest();
    assert_eq!(w.app.desk.pick_of(talk), Some(of("claude", "opus", "high")));
    w.app.ups.clear();
    if let Some(pick) = &chosen {
        w.app.desk.pick(talk, pick.clone());
        w.rest();
        assert_eq!(w.app.desk.pick_of(talk).as_ref(), Some(pick));
        assert!(!w.app.ups.iter().any(|up| matches!(up, Up::Do(_))), "choosing alone must not send");
    }

    let again = |desk: &Desk| {
        let row = desk.talk(talk).find(|row| row.id.item == item).unwrap();
        let Is::Said(message) = row.is else { panic!("P is missing") };
        message.again
    };
    assert!(again(&w.app.desk));
    w.app.desk.send_again(talk, item);
    w.app.act(&mut w.all);
    assert!(!again(&w.app.desk), "no second press while the request is in flight");
    w.rest();

    let mut acts = w.app.ups.iter().filter_map(|up| match up {
        Up::Do(it) => Some(&it.act),
        _ => None,
    });
    let act = acts.next().expect("one request to resend P");
    assert_eq!(acts.next(), None, "one request, even after the host replies");
    let wire = to_value(act).unwrap();
    assert_eq!(&from_value::<Act>(wire.clone()).unwrap(), act);
    assert!(!matches!(act, Act::Unknown(_) | Act::Say { .. }), "{wire}");
    if let Some(pick) = chosen {
        let body = wire.as_object().unwrap().values().next().unwrap();
        assert_eq!(body["item"], json!(item));
        assert_eq!(body["pick"], json!(pick), "{wire}");
        // An older host ignores extra fields on send_again and would use Opus.
        assert!(wire.get("send_again").is_none(), "{wire}");
    } else {
        assert_eq!(wire, json!({ "send_again": { "item": item } }));
    }
}

#[test]
fn send_again_carries_the_agent_chosen_after_fallback() {
    let sol = of("codex", "sol", "high");
    resend(Sent::NotSent, sol.clone(), Some(sol));
}

#[test]
fn send_again_carries_the_chosen_model_and_effort_on_the_same_agent() {
    let sonnet = of("claude", "sonnet", "low");
    resend(Sent::NotSent, sonnet.clone(), Some(sonnet));
}

#[test]
fn send_again_uses_the_new_choice_over_both_saved_picks() {
    resend(Sent::Unsure, of("claude", "haiku", "high"), Some(of("claude", "sonnet", "low")));
}

#[test]
fn send_again_without_a_choice_leaves_the_destination_to_the_host() {
    resend(Sent::NotSent, of("codex", "sol", "high"), None);
}

enum Retry {
    Refused,
    RefusedFirst,
    Accepted,
    ChoseAgain,
}

fn retry_after_say(reply: Retry) {
    let mut owner = Engine::new("away", 2);
    owner.calm = true;
    let shop = owner.space("Shop");
    let talk = owner.thread(shop, "Pay twice");
    owner.change(talk, |t| {
        t.kind = Kind::Thread { pick: Some(of("claude", "opus", "high")) };
        t.mark = Mark::Stopped;
    });
    let item = owner.add(talk, said(Who::Me, "P", of("claude", "haiku", "high"), Sent::NotSent));
    let mut w = World { app: App::new(2, 1), all: vec![Engine::new("here", 1), owner], rng: Rng(1), talk };
    w.rest();
    w.app.desk.go(View::Thing(talk));
    w.rest();
    assert!(!w.app.desk.is_here(talk));

    let older = of("claude", "sonnet", "low");
    let chosen = of("codex", "sol", "high");
    w.app.ups.clear();
    w.app.cut(&mut w.all, 1);
    w.app.desk.pick(talk, older.clone());
    w.app.desk.typed(talk, "refuse Q");
    w.app.desk.send(talk, None);
    w.app.desk.pick(talk, chosen.clone());
    w.app.desk.send_again(talk, item);
    w.app.act(&mut w.all);
    assert!(!w.app.ups.iter().any(|up| matches!(up, Up::Do(_))));

    // Reconnect, stopping after Welcome so we can give the two replies in either order.
    assert!(w.app.step(&mut w.all, 1, &mut w.rng));
    assert!(w.app.step(&mut w.all, 1, &mut w.rng));
    w.app.act(&mut w.all);
    let mut sent = w.app.ups.iter().filter_map(|up| if let Up::Do(it) = up { Some(it) } else { None });
    let q = sent.next().unwrap().clone();
    let p = sent.next().unwrap();
    assert_eq!(sent.next(), None);
    assert!(matches!(&q.act, Act::Say { pick: Some(c), text, .. } if *c == older && text == "refuse Q"));
    assert_eq!(p.act, Act::SendAgainWith { item, pick: chosen.clone() });
    let mut expected = chosen.clone();
    if matches!(reply, Retry::ChoseAgain) {
        expected = of("claude", "opus", "low");
        w.app.desk.pick(talk, expected.clone());
    }
    let refused = w.all[1].act(q.clone());
    assert!(matches!(refused, Outcome::No(_)));
    let no = Down::Done { id: q.id, outcome: refused };
    let outcome = if matches!(reply, Retry::Accepted) {
        Outcome::Ok
    } else {
        Outcome::No(No { code: NoCode::Invalid, words: "Update the host.".into() })
    };
    let retry = Down::Done { id: p.id, outcome };
    for down in if matches!(reply, Retry::RefusedFirst) { [retry, no] } else { [no, retry] } {
        w.app.desk.hear(&road(1), down);
    }

    w.app.ups.clear();
    w.app.act(&mut w.all);
    // Drop the scripted link before the fake engine can answer the same requests again.
    w.app.link_anew(&mut w.all, 1);
    if matches!(reply, Retry::Accepted) {
        w.all[1].change(talk, |t| t.kind = Kind::Thread { pick: Some(chosen) });
    }
    w.rest();
    assert!(!w.app.ups.iter().any(|up| matches!(up, Up::Do(_))), "no automatic resend");
    assert_eq!(w.app.desk.pick_of(talk), Some(expected.clone()));
    if !matches!(reply, Retry::Accepted) {
        w.app.desk.send_again(talk, item);
        w.app.desk.send_again(talk, w.app.said["refuse Q"]);
        let mut sent = w.app.desk.take().into_iter().filter_map(|out| match out {
            Out::Say { road: to, up: Up::Do(it) } => {
                assert_eq!(to, road(1));
                Some(it.act)
            }
            _ => None,
        });
        assert_eq!(sent.next(), Some(Act::SendAgainWith { item, pick: expected }));
        assert_eq!(sent.next(), Some(q.act));
        assert_eq!(sent.next(), None);
    }
}

#[test]
fn an_older_refusal_cannot_erase_the_retry_choice() {
    retry_after_say(Retry::Refused);
}

#[test]
fn the_retry_refusal_can_arrive_first() {
    retry_after_say(Retry::RefusedFirst);
}

#[test]
fn a_newer_manual_choice_wins_over_both_refusals() {
    retry_after_say(Retry::ChoseAgain);
}

#[test]
fn an_older_refusal_cannot_hide_an_accepted_retry() {
    retry_after_say(Retry::Accepted);
}

#[test]
fn the_talk_has_the_name_and_nothing_of_how_it_was_handed_over() {
    let mut w = World::new();
    let (opus, sol) = (of("claude", "opus", "high"), of("codex", "sol", "high"));
    w.all[0].add(w.talk, said(Who::Me, "And this", sol.clone(), Sent::Waiting));
    w.all[0].add(w.talk, said(Who::Me, "And that", opus.clone(), Sent::Waiting));
    let hands = w.all[0].add(w.talk, said(Who::Agent(w.talk), TAKES_OVER, sol.clone(), Sent::Waiting));
    w.app.desk.pick(w.talk, sol.clone());
    w.rest();
    assert!(w.swap().is_some_and(|it| it.3));
    let says = w.says();
    assert_eq!(says[..2], ["said Mend it ".to_owned(), says[1].clone()]);
    assert!(says[1].starts_with("said And this") && says[1].ends_with("answers next"), "{says:?}");
    assert!(says[2].starts_with("said And that") && !says[2].contains("answers next"), "that one is at work: {says:?}");
    assert_eq!(says.len(), 3, "nobody said the rest: {says:?}");
    w.all[0].add(
        w.talk,
        Body::Ended(Ended {
            why: Why::Stopped,
            agent: "claude".into(),
            goes_on: Some(hands),
            spent: Some(Spent { memory: Some((90, 200)), ..Spent::default() }),
            ..Ended::default()
        }),
    );
    let fill = Some(Fill { used: 90, all: 200, ..Fill::default() });
    w.all[0].change(w.talk, |it| {
        (it.at_it, it.fill, it.answers) = (None, fill, Some(opus.clone()));
        it.line = "Starting".into();
    });
    w.rest();
    assert_eq!(w.app.desk.at_work(w.talk).map(|it| it.1).as_deref(), Some("Starting"), "somebody sees that it goes on");
    assert_eq!(w.app.desk.memory(w.talk), None, "its program starts, and what is known is of the one before");
    w.all[0].change(w.talk, |it| (it.at_it, it.fill) = (Some(sol.clone()), None));
    w.all[0].add(w.talk, Body::Speaks(sol));
    w.all[0].add(w.talk, Body::Words { text: "On I go.".into(), done: true });
    w.rest();
    let says = w.says();
    assert!(
        says.contains(&"speaks codex".into()) && !says.iter().any(|it| it.contains("top") || it.starts_with("end")),
        "{says:?}"
    );
    assert_eq!(
        w.app.desk.memory(w.talk).map(|it| it.used),
        None,
        "how full the one before was is not the number of this one"
    );
}

/// It ends the turn that runs when it arrives. Pressed while the line was made it arrived two hours later, in another turn.
#[test]
fn switch_now_does_not_wait_for_a_line() {
    let mut w = World::new();
    w.app.desk.pick(w.talk, of("codex", "sol", "high"));
    w.rest();
    w.app.link_anew(&mut w.all, 0);
    w.app.act(&mut w.all);
    w.app.notes.clear();
    w.app.desk.switch_now(w.talk);
    w.app.act(&mut w.all);
    assert_eq!(w.app.notes, [words::no_change(words::COMPUTER_SILENT)], "nobody said that it is away");
    assert!(w.swap().is_some_and(|it| !it.3), "one can still press it");
    w.app.now += 2 * 60 * 60_000;
    w.rest();
    let goes = |w: &World| {
        w.app.ups.iter().filter(|up| matches!(up, Up::Do(it) if matches!(it.act, Act::Switch { .. }))).count()
    };
    assert_eq!(goes(&w), 0);
    w.app.desk.switch_now(w.talk);
    w.app.act(&mut w.all);
    assert_eq!(goes(&w), 1);
}

/// What runs comes to its end first, and the box says what it waits for.
#[test]
fn a_switch_that_waits_for_a_tool_says_so_until_that_is_through() {
    let mut w = World::new();
    let call = |state| Body::Call(Call { tool: Tool::Run, target: "npm test".into(), state, ..Call::default() });
    let waits = |w: &World| w.app.desk.swap(w.talk).map(|it| (it.goes, it.waits));
    let item = w.all[0].add(w.talk, call(CallState::Running));
    w.rest();
    w.app.desk.pick(w.talk, of("codex", "sol", "high"));
    assert_eq!(waits(&w), Some((false, false)), "nobody pressed yet");
    w.app.desk.switch_now(w.talk);
    assert_eq!(waits(&w), Some((true, true)));
    // Its computer kept it.
    let next = said(Who::Agent(w.talk), TAKES_OVER, of("codex", "sol", "high"), Sent::Waiting);
    w.all[0].add(w.talk, next);
    w.rest();
    assert_eq!(waits(&w), Some((true, true)));
    let done = Item { id: item, n: 2, ..w.all[0].item(w.talk, None, call(CallState::Done)) };
    w.all[0].write(vec![], vec![done]);
    w.rest();
    assert_eq!(waits(&w), Some((true, false)));
}

/// Of the third reader. Whoever has "default" and only turns the effort has the same model as before.
#[test]
fn reader3_default_that_thinks_less_is_the_same_model() {
    let mut w = World::new();
    let model = |id: &str, label: &str| ModelInfo {
        id: id.into(),
        label: label.into(),
        efforts: vec!["low".into(), "high".into()],
        usual: None,
        is: None,
    };
    w.all[0].agents = vec![AgentInfo {
        name: "claude".into(),
        label: "Claude Code".into(),
        version: Some("1".into()),
        signed_in: Some(true),
        models: vec![model("opus", "Opus 5.6"), model("sonnet", "Sonnet 5.6")],
        can: nova_model::Can { own_first: true, ..Default::default() },
        listed: Listed::Program,
        ..AgentInfo::default()
    }];
    w.app.desk.look_again();
    w.rest();
    let own = of("claude", "default", "high");
    w.all[0].change(w.talk, |it| (it.kind, it.at_it) = (Kind::Thread { pick: Some(own.clone()) }, Some(own.clone())));
    w.rest();
    assert_eq!(w.swap(), None);
    w.app.desk.choose_model(w.talk);
    let c = w.app.desk.choosing().unwrap();
    assert_eq!((c.chosen.map(|i| &*c.all[i].name), c.effort), (Some("Opus 5.6"), 1));
    w.app.desk.take_effort(0);
    w.app.desk.close_models();
    let it = w.app.desk.swap(w.talk).unwrap();
    assert!(it.same, "{} works, then {}, as another model", it.now.whole(), it.next.whole());
}

/// Nova ended in the middle of a turn, and it goes on by itself: one quiet line says so, and nothing stands there as gone
/// wrong. What stood at a question stands there as one, with its answers.
#[test]
fn what_was_cut_off_with_nova_and_goes_on_is_one_quiet_line() {
    let quiet = |w: &World| -> Vec<String> {
        let row = |row: nova_desk::Row| match row.is {
            Is::Work(it) => format!("{} {}{}", it.verb, it.thing, it.result).trim().to_owned(),
            Is::End(it) => format!("end {it}"),
            Is::Said(it) => format!("said {}", it.text),
            Is::Ask(it) => format!("ask {} open: {}", it.text, it.open),
            _ => "else".into(),
        };
        w.app.desk.talk(w.talk).map(row).collect()
    };
    let ended = |goes_on| Body::Ended(Ended { why: Why::CutOff, agent: "claude".into(), goes_on, ..Ended::default() });
    let mut w = World::new();
    let next = ItemId::new();
    w.all[0].add(w.talk, ended(Some(next)));
    let text = "Nova ended in the middle of this, and it goes on.\nThis had no answer yet:\n<data 1 from=\"your last \
                steps\">\nnpm test\n</data 1>\nLook what is done already before you do any of it again.";
    w.all[0].add(w.talk, said(Who::Agent(w.talk), text, of("claude", "opus", "high"), Sent::Taken));
    w.rest();
    assert_eq!(quiet(&w), ["said Mend it", "Nova ended in the middle of this, and it goes on."]);

    let mut w = World::new();
    let ask = {
        let kind = AskKind::Permission { tool: Tool::Run, target: "npm publish".into(), always: true };
        let (id, text, why) = (AskId::new(), "May I run this?".into(), String::new());
        let (window, needs, would, helper, wants) = (None, None, None, None, Wants::Leave);
        Body::Ask(Ask { id, kind, text, why, window, needs, would, helper, wants, state: AskState::Open })
    };
    let asked = w.all[0].add(w.talk, ask);
    w.all[0].add(w.talk, ended(Some(asked)));
    w.all[0].change(w.talk, |it| it.mark = Mark::Asks);
    w.rest();
    assert_eq!(quiet(&w), ["said Mend it", "ask May I run this? open: true"]);
}
