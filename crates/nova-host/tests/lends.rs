//! A window of another program that a person lends to an agent: asked for, read, worked in and gone. The window of Nova
//! that lends it is a pretend one here; what really happens in a window is tested in nova-windows.
#![allow(clippy::unwrap_used)]

use crate::desk;
use crate::house;

use desk::{Engine, Window, pick, told};
use house::House;
use nova_model::{
    rooms::{May, See},
    tools::{What, short},
    *,
};
use serde_json::json;

struct Place {
    _host: Engine,
    w: Window,
    space: WorkspaceId,
    /// Goes last: what still runs writes into it.
    folder: tempfile::TempDir,
}

impl Place {
    async fn new(start: fn(&std::path::Path) -> Engine) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let host = start(folder.path());
        let mut w = Window::open(folder.path());
        let (space, work) = (WorkspaceId::new(), folder.path().join("shop"));
        std::fs::create_dir_all(&work).unwrap();
        w.ok(Act::MakeWorkspace { id: space, name: "shop".into(), folder: Some(work.display().to_string()) }).await;
        Self { folder, _host: host, w, space }
    }

    async fn thread(&mut self, name: &str) -> ThingId {
        let (id, workspace) = (ThingId::new(), self.space);
        let kind = Kind::Thread { pick: Some(pick("fine")) };
        self.w.ok(Act::Make { id, workspace, kind, name: Some(name.into()) }).await;
        self.w.look_at(id).await;
        id
    }

    async fn does(&mut self, thing: ThingId, script: &str) -> Vec<String> {
        let (words, ends) = (self.w.words(thing).len(), self.w.ends(thing).len());
        self.w.say(thing, script).await;
        self.w.until("the end of the turn", |w| w.ends(thing).len() > ends).await;
        self.w.words(thing)[words..].iter().map(|w| w.to_string()).collect()
    }
}

fn tool(name: &str, given: serde_json::Value) -> String {
    format!("tool {name} {given}")
}

fn lent(to: ThingId, name: &str) -> Lent {
    Lent { id: LentId::new(), to, name: name.into(), program: "Ledger".into(), tab: false, whole: false, needs: None }
}

fn answer(text: &str) -> PageAnswer {
    PageAnswer { ok: true, text: text.into(), pictures: vec![], ..Default::default() }
}

async fn with_tab() -> (Place, String) {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    p.w.send(Up::Lent(vec![Lent { tab: true, ..lent(one, "Till") }]));
    p.w.say(one, "proof\nwait").await;
    p.w.until("the pass", |w| !w.words(one).is_empty()).await;
    let proof = p.w.words(one)[0].to_owned();
    (p, proof)
}

#[tokio::test]
async fn a_lent_tab_never_gets_a_program_already_given_up() {
    let (mut p, proof) = with_tab().await;
    let call = |n, id, want| Up::Get { id: n, get: Get::Use(Use { proof: proof.clone(), id, want }) };
    let run = || Want::Run { page: "Till".into(), program: "press(1)".into(), ask: None };
    let (a, b) = (uuid::Uuid::now_v7(), uuid::Uuid::now_v7());
    p.w.send(call(1, a, Want::GaveUp));
    p.w.until("cancellation receipt", |w| !w.got.is_empty()).await;
    p.w.send(call(2, a, run()));
    p.w.until("the refusal", |w| !w.no.is_empty()).await;
    p.w.send(call(3, b, run()));
    p.w.until("the other call", |w| w.windows.iter().any(|ask| ask.id == b)).await;
    p.w.send(Up::Paged { id: b, answer: answer("Done") });
    p.w.until("the result", |w| w.got.len() == 2).await;
    assert_eq!(p.w.windows.iter().map(|ask| ask.id).collect::<Vec<_>>(), [b]);
    assert!(p.w.cuts.is_empty());
}

#[tokio::test]
async fn refusing_a_waiting_program_preserves_the_other_programs_success() {
    use desk::puppet;
    use nova_agents::Tell;

    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = puppet::Puppet::new("a", std::time::Duration::ZERO);
    let _host = puppet::Here::tools(folder.path(), &[&agent]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(puppet::pick_of("a")).await;
    w.send(Up::Lent(vec![Lent { tab: true, ..lent(thing, "Till") }]));
    w.say(thing, "Check the till").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let proof = p.proof.clone();
    let run = |n, id, program: &str, ask| {
        let want = Want::Run { page: "Till".into(), program: program.into(), ask };
        Up::Get { id: n, get: Get::Use(Use { proof: proof.clone(), id, want }) }
    };
    let (a, b) = (uuid::Uuid::now_v7(), uuid::Uuid::now_v7());
    w.send(run(1, a, "press(1)", Some("Pay?".into())));
    w.until("the question", |w| !w.asks(thing).is_empty()).await;
    let ask = w.asks(thing)[0].id;
    w.send(run(2, b, "press(2)", None));
    w.until("the second program", |w| w.windows.iter().any(|it| it.id == b)).await;
    w.send(Up::Paged { id: b, answer: answer("Done") });
    w.until("the successful receipt", |w| matches!(&w.got[..], [Got::Used { text, .. }] if text.contains("Done")))
        .await;

    // Keep the turn alive until the waiting call has heard the answer.
    w.ok(Act::Stop { thing }).await;
    assert_eq!(p.hear().await, Tell::Stop);
    w.ok(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await;
    w.until("the refusal and its step", |w| {
        !w.no.is_empty()
            && w.all(thing).any(|i| matches!(&i.body, Body::Did(d) if d.what == What::Ran && d.no.is_some()))
    })
    .await;
    assert_eq!(w.no[0].words, "Your turn has ended.");
    assert_eq!(w.windows.iter().map(|it| it.id).collect::<Vec<_>>(), [b]);
    let item = w.all(thing).find(|i| i.id == ItemId(b)).unwrap();
    let Body::Did(did) = &item.body else { panic!() };
    assert_eq!(did.what, What::Ran);
    assert_eq!(did.no, None);
    p.end(key, Why::Stopped).await;
}

#[tokio::test]
async fn giving_up_borrow_cuts_its_first_look() {
    let (mut p, proof) = with_tab().await;
    let id = uuid::Uuid::now_v7();
    let call = |n, want| Up::Get { id: n, get: Get::Use(Use { proof: proof.clone(), id, want }) };
    p.w.send(call(1, Want::Borrow { window: "Till".into(), why: String::new() }));
    p.w.until("the first look", |w| !w.windows.is_empty()).await;
    let look = p.w.windows[0].id;
    assert_eq!(p.w.windows[0].want, WindowWant::Look);
    p.w.send(call(2, Want::GaveUp));
    p.w.until("cancellation receipt", |w| !w.got.is_empty()).await;
    p.w.send(Up::Paged { id: look, answer: answer("Late answer") });
    p.w.until("both replies", |w| w.got.len() + w.no.len() == 2).await;
    assert_eq!(p.w.cuts, [look]);
    assert!(!p.w.got.iter().any(|g| matches!(g, Got::Used { text, .. } if text.contains("Late answer"))));
}

/// It is worked on like a page of Nova's own, so the agent is told how that is done.
#[tokio::test]
async fn a_tab_of_their_browser_is_worked_on_as_a_page() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    let it = Lent { program: "Chrome".into(), tab: true, ..lent(one, "Till") };
    p.w.send(Up::Lent(vec![it.clone()]));
    p.w.say(one, &tool("read", json!({"what": "Till"}))).await;
    p.w.until("a call", |w| w.windows.len() == 1).await;
    let id = p.w.windows[0].id;
    p.w.send(Up::Paged { id, answer: answer("[1] button \"Pay\"") });
    p.w.until("the end of the turn", |w| w.ends(one).len() == 1).await;
    let said = p.w.words(one).last().unwrap().to_string();
    assert!(said.contains("from=\"tab 'Till'\"") && said.contains("[1] button"), "{said}");
    assert!(said.contains("goto(") && !said.contains("mouse(what)"), "{said}");
    let line = format!("{} tab \"Till\" of Chrome", short(it.id.0));
    let log = told(p.folder.path()).join("\n");
    assert!(log.contains(&line), "{line} in {log}");
}

/// The whole way: it asks, the person picks the window, it reads it, works in it, and then it is taken away.
#[tokio::test]
async fn an_agent_gets_the_window_that_the_person_picks_and_only_that() {
    let mut p = Place::new(Engine::start).await;
    let (one, other) = (p.thread("Clerk").await, p.thread("Cook").await);
    let ask = tool("borrow", json!({"window": "Invoices", "why": "The numbers are only there."}));
    p.w.say(one, &ask).await;
    p.w.until("the question", |w| w.asks(one).len() == 1).await;
    let question = p.w.asks(one)[0].clone();
    assert_eq!(
        (question.text.as_str(), question.window.as_deref()),
        ("May I use the window \"Invoices\"?", Some("Invoices"))
    );
    assert!(p.w.windows.is_empty(), "nothing is lent by asking");
    let it = lent(one, "Invoices 2026");
    p.w.send(Up::Lent(vec![it.clone()]));
    p.w.ok(Act::Answer { ask: question.id, answer: Answer::Picked(vec![0]) }).await;
    // What stands in it comes with the yes, and how to work there.
    p.w.until("a look", |w| w.windows.len() == 1).await;
    let ask = p.w.windows.remove(0);
    assert_eq!((ask.lent, &ask.want), (it.id, &WindowWant::Look));
    p.w.send(Up::Paged { id: ask.id, answer: answer("7 button \"New invoice\"") });
    p.w.until("the end of the turn", |w| w.ends(one).len() == 1).await;
    let said = p.w.words(one).last().unwrap().to_string();
    assert!(
        said.contains("lends it to you") && said.contains(&short(it.id.0)) && said.contains("Invoices 2026"),
        "{said}"
    );
    assert!(
        said.contains("7 button") && said.rsplit("</data").next().unwrap().contains("mouse(what)"),
        "how to work in it: {said}"
    );

    // Reading and working, by its id or by its name.
    let (read, run) = (
        tool("read", json!({"what": short(it.id.0)})),
        tool("run", json!({"page": "invoices 2026", "program": "press('Pay')"})),
    );
    p.w.say(one, &format!("{read}\n{read}\n{run}")).await;
    for (n, words) in ["1 button \"Pay\"", "1 button \"Pay\" off", "There is no Pay"].into_iter().enumerate() {
        p.w.until("a call", |w| w.windows.len() == n + 1).await;
        let ask = p.w.windows[n].clone();
        assert_eq!(ask.lent, it.id);
        let want = if n < 2 { WindowWant::Look } else { WindowWant::Run { program: "press('Pay')".into() } };
        assert_eq!(ask.want, want);
        p.w.send(Up::Paged { id: ask.id, answer: PageAnswer { ok: n < 2, ..answer(words) } });
    }
    p.w.until("the end of the turn", |w| w.ends(one).len() == 2).await;
    let said: Vec<_> = p.w.words(one).iter().map(|w| w.to_string()).collect();
    let [.., first, second, third] = &said[..] else { panic!("{said:?}") };
    assert!(first.starts_with("<data ") && first.contains("1 button"), "{first}");
    assert!(!first.contains("mouse(what)"), "how to work in it is said once: {first}");
    assert!(second.contains("off") && !second.contains("mouse(what)"), "{second}");
    assert!(third.starts_with("This did not go to its end.\n<data "), "{third}");
    let did = |i: &Item| if let Body::Did(d) = &i.body { Some((d.what, d.name.clone())) } else { None };
    let did: Vec<_> = p.w.all(one).filter_map(did).collect();
    assert_eq!(did.last(), Some(&(What::Ran, "Invoices 2026".into())));

    // Each message says what is lent now, and to nobody else.
    let log = told(p.folder.path());
    let line = |of: &str| log.iter().rev().find(|l| l.contains(of)).cloned().unwrap_or_default();
    assert!(log.join("\n").contains("The person lends you now"), "{}", line("read"));
    let said = p.does(other, &format!("{read}\n{run}\nsay so")).await;
    assert!(said[1].contains("There is no such page"), "{said:?}");
    assert_eq!(p.w.windows.len(), 3, "the other session reached it");

    // Taken away: at once, and it is told so.
    p.w.send(Up::Lent(vec![]));
    let said = p.does(one, &run).await;
    assert!(said[0].contains("There is no such page"), "{said:?}");
    assert_eq!(p.w.windows.len(), 3);
}

/// A tab that hangs, a program that is busy: the yes does not wait for them, and nothing of that look goes on.
#[tokio::test]
async fn a_window_that_never_answers_is_lent_all_the_same() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    p.w.say(one, &tool("borrow", json!({"window": "Invoices"}))).await;
    p.w.until("the question", |w| w.asks(one).len() == 1).await;
    let (ask, it) = (p.w.asks(one)[0].id, lent(one, "Invoices"));
    p.w.send(Up::Lent(vec![it.clone()]));
    p.w.ok(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await;
    p.w.until("a look", |w| w.windows.len() == 1).await;
    let (look, began) = (p.w.windows[0].id, std::time::Instant::now());
    p.w.until("the end of the turn", |w| w.ends(one).len() == 1).await;
    assert!(began.elapsed().as_secs() < 6, "{:?}", began.elapsed());
    let said = p.w.words(one).last().unwrap().to_string();
    assert!(said.contains("lends it to you") && said.contains(&short(it.id.0)), "{said}");
    assert!(said.contains("did not answer in time") && said.contains("Read it"), "{said}");
    assert_eq!(p.w.cuts, [look], "the window hears that nobody waits any more");
    let step =
        |w: &Window| w.all(one).find_map(|i| if let Body::Did(d) = &i.body { Some(d.clone()) } else { None }).unwrap();
    let is = step(&p.w);
    assert!(is.no.is_some() && is.picture.is_none(), "it neither goes on nor says that it was read: {is:?}");

    // What comes after all is nobody's answer, and the next look is one of its own.
    p.w.send(Up::Paged { id: look, answer: answer("too late") });
    p.w.say(one, &tool("read", json!({"what": "Invoices"}))).await;
    p.w.until("another look", |w| w.windows.len() == 2).await;
    let id = p.w.windows[1].id;
    p.w.send(Up::Paged { id, answer: answer("7 button \"New invoice\"") });
    p.w.until("the end of the turn", |w| w.ends(one).len() == 2).await;
    let said = p.w.words(one).last().unwrap().to_string();
    assert!(said.contains("7 button") && said.contains("mouse(what)"), "{said}");
    assert!(!p.w.words(one).iter().any(|it| it.contains("too late")));
    assert_eq!(step(&p.w), is);
}

#[tokio::test]
async fn no_is_no_and_a_yes_from_somewhere_else_lends_nothing() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    for (picked, words) in [(1, "Do without that window."), (0, "not at the computer where the window is")] {
        let asks = p.w.asks(one).len();
        p.w.say(one, &tool("borrow", json!({"window": "Invoices"}))).await;
        p.w.until("the question", |w| w.asks(one).len() > asks).await;
        let ask = p.w.asks(one).last().unwrap().id;
        p.w.ok(Act::Answer { ask, answer: Answer::Picked(vec![picked]) }).await;
        p.w.until("the end of the turn", |w| w.ends(one).len() == asks + 1).await;
        assert!(p.w.words(one).last().unwrap().contains(words), "{:?}", p.w.words(one));
    }
    assert!(p.w.windows.is_empty());
    let said = p.does(one, &tool("borrow", json!({"window": " "}))).await;
    assert!(said[0].contains("Say which window"), "{said:?}");
}

/// The talk says of the answer what was lent, not less.
#[tokio::test]
async fn the_answered_question_says_whether_one_window_or_the_whole_program_was_lent() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    let mut all = vec![];
    for (n, (whole, says)) in
        [(false, "Lend this window"), (true, "Lend Ledger for this session")].into_iter().enumerate()
    {
        let name = ["Invoices", "Budget"][n];
        p.w.say(one, &tool("borrow", json!({"window": name}))).await;
        p.w.until("the question", |w| w.asks(one).iter().any(|it| it.state == AskState::Open)).await;
        let ask = p.w.asks(one).last().unwrap().id;
        all.push(Lent { whole, ..lent(one, name) });
        p.w.send(Up::Lent(all.clone()));
        p.w.ok(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await;
        p.w.until("a look", |w| w.windows.len() == n + 1).await;
        let id = p.w.windows[n].id;
        p.w.send(Up::Paged { id, answer: answer("1 field \"Sum\"") });
        p.w.until("the end of the turn", |w| w.ends(one).len() == n + 1).await;
        let AskKind::Choice { options, .. } = &p.w.asks(one)[n].kind else { panic!() };
        assert_eq!(options[0].label, says);
    }
}

/// The person lends its whole program, so another window of it comes with a line in the talk and no question.
#[tokio::test]
async fn another_window_of_a_program_that_is_lent_whole_comes_without_a_question() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    let first = Lent { whole: true, ..lent(one, "Invoices") };
    p.w.send(Up::Lent(vec![first.clone()]));
    p.w.say(one, &tool("borrow", json!({"window": "Budget"}))).await;
    p.w.until("the wish", |w| w.others.len() == 1).await;
    let wish = p.w.others[0].clone();
    assert_eq!((wish.to, &*wish.name), (one, "Budget"));
    p.w.send(Up::Lent(vec![first.clone(), Lent { whole: true, ..lent(one, "Budget") }]));
    p.w.send(Up::Paged { id: wish.id, answer: answer("") });
    p.w.until("a look", |w| w.windows.len() == 1).await;
    let id = p.w.windows[0].id;
    p.w.send(Up::Paged { id, answer: answer("1 field \"Sum\"") });
    p.w.until("the end of the turn", |w| w.ends(one).len() == 1).await;
    assert!(p.w.asks(one).is_empty(), "nobody was asked");
    assert!(p.w.words(one).last().unwrap().contains("1 field"), "{:?}", p.w.words(one));
    let lines: Vec<_> =
        p.w.all(one).filter_map(|i| if let Body::Did(d) = &i.body { Some((d.what, d.line())) } else { None }).collect();
    assert_eq!(lines[0], (What::Took, "Took \"Budget\" of Ledger".into()), "{lines:?}");

    // One that is not of that program: the person is asked as ever.
    p.w.say(one, &tool("borrow", json!({"window": "Letters"}))).await;
    p.w.until("the wish", |w| w.others.len() == 2).await;
    let id = p.w.others[1].id;
    p.w.send(Up::Paged { id, answer: PageAnswer { ok: false, ..answer("") } });
    p.w.until("the question", |w| w.asks(one).len() == 1).await;
    let labels = |ask: &Ask| {
        let AskKind::Choice { options, .. } = &ask.kind else { panic!() };
        options.iter().map(|it| it.label.clone()).collect::<Vec<_>>()
    };
    assert_eq!(
        labels(p.w.asks(one)[0]),
        ["Lend this window", "Not now"],
        "what is more is offered at the computer alone"
    );
}

/// What a program opens of its own while an agent works in it comes along, and the agent and the talk hear of it.
#[tokio::test]
async fn a_new_window_of_a_program_that_is_lent_whole_comes_along_and_is_said() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    let first = Lent { whole: true, ..lent(one, "Invoices") };
    let new = Lent { whole: true, ..lent(one, "Save changes?") };
    p.w.send(Up::Lent(vec![first.clone()]));
    p.w.say(one, &tool("run", json!({"page": "Invoices", "program": "press('Close')"}))).await;
    p.w.until("the call", |w| w.windows.len() == 1).await;
    p.w.send(Up::Lent(vec![first, new.clone()]));
    let id = p.w.windows[0].id;
    p.w.send(Up::Paged { id, answer: answer("It is pressed") });
    p.w.until("the end of the turn", |w| w.ends(one).len() == 1).await;
    let said = p.w.words(one).last().unwrap().to_string();
    assert!(said.contains("It is pressed") && said.contains("opened while you worked"), "{said}");
    assert!(said.contains(&format!("{} window \"Save changes?\" of Ledger", short(new.id.0))), "{said}");
    let lines: Vec<_> =
        p.w.all(one).filter_map(|i| if let Body::Did(d) = &i.body { Some(d.line()) } else { None }).collect();
    assert!(lines.contains(&"Took \"Save changes?\" of Ledger".into()), "{lines:?}");
}

/// Nobody is there: the question stays, and the yes comes as the next message, with what is lent.
#[tokio::test]
async fn a_late_yes_comes_as_the_next_message() {
    let mut p = Place::new(Engine::quick).await;
    let one = p.thread("Clerk").await;
    let said = p.does(one, &tool("borrow", json!({"window": "Invoices"}))).await;
    assert!(said[0].contains("has not answered yet"), "{said:?}");
    let it = lent(one, "Invoices");
    p.w.send(Up::Lent(vec![it.clone()]));
    let ask = p.w.asks(one)[0].id;
    p.w.ok(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await;
    p.w.until("its next turn", |w| w.ends(one).len() == 2).await;
    let log = told(p.folder.path()).join("\n");
    assert!(log.contains("My answer: Lend this window"), "{log}");
    assert!(log.contains(&format!("{} window \"Invoices\" of Ledger", short(it.id.0))), "{log}");
    // It asks for what it has.
    let said = p.does(one, &tool("borrow", json!({"window": "invoices"}))).await;
    assert!(said[0].contains("You have it already"), "{said:?}");
    assert_eq!(p.w.asks(one).len(), 1);
}

#[tokio::test]
async fn a_call_for_a_window_ends_whatever_goes_away() {
    let mut p = Place::new(Engine::quick).await;
    let one = p.thread("Clerk").await;
    let it = lent(one, "Invoices");
    let run = tool("run", json!({"page": "Invoices", "program": "pause(100)"}));
    p.w.send(Up::Lent(vec![it.clone()]));
    // The window of Nova says nothing.
    let said = p.does(one, &run).await;
    assert!(said[0].contains("did not answer in time"), "{said:?}");
    assert_eq!(p.w.cuts, [p.w.windows[0].id]);
    // The person stops the turn.
    p.w.say(one, &run).await;
    p.w.until("the call", |w| w.windows.len() == 2).await;
    p.w.ok(Act::Stop { thing: one }).await;
    p.w.until("the end of the call", |w| w.cuts.len() == 2).await;
    // The window of Nova closes in the middle: what it lent is lent no more.
    p.w.send(Up::Lent(vec![]));
    let mut other = Window::open(p.folder.path());
    other.until("the list", |w| w.nova.is_some()).await;
    other.send(Up::Lent(vec![it]));
    p.w.say(one, &format!("{run}\n{run}")).await;
    other.until("the call", |w| w.windows.len() == 1).await;
    drop(other);
    p.w.until("the end", |w| w.words(one).last().is_some_and(|t| t.contains("There is no such page"))).await;
    assert!(p.w.words(one).iter().any(|t| t.contains("was closed in the middle")));
    assert_eq!(p.w.windows.len(), 2);
    assert!(p.w.asks(one).iter().all(|a| a.state != AskState::Open));
}

/// Words of a guest reach the agent of a room, so what the owner lent does not.
#[tokio::test]
async fn in_a_room_nothing_is_lent() {
    let (house, mut owner) = House::new().await;
    let one = house.thread;
    let calls = [
        tool("borrow", json!({"window": "Other"})),
        tool("read", json!({"what": "Invoices"})),
        tool("run", json!({"page": "Invoices", "program": "look()"})),
    ];
    owner.up(&Up::Lent(vec![lent(one, "Invoices")]));
    let (_, mut guest) = house.guest(&mut owner, May::Ask, See::All, "Ada").await;
    assert_eq!(guest.says(one, &format!("@agent\n{}\nsay done", calls.join("\n"))).await, Outcome::Ok);
    owner.until_said("done").await;
    let said: Vec<_> = owner.talk().into_iter().map(|(_, text)| text).collect();
    let refused = said.iter().filter(|text| text.contains("Others are in this room")).count();
    assert_eq!(refused, 2, "{said:?}");
    assert!(!said.iter().any(|text| text.contains("window \"")), "{said:?}");
    assert!(!owner.heard.iter().any(|down| matches!(down, Down::Window(_))));
    assert!(!told(house.folder.path()).join("\n").contains("The person lends you now"));
}

fn needs(what: Needs) -> LentNeeds {
    let text = match what {
        Needs::Mouse => "May I use your mouse to press \"Save\"?",
        Needs::Turn => "Type your name, then I go on.",
    };
    LentNeeds { id: AskId::new(), what, text: text.into(), why: "In \"Invoices\", on the computer Till.".into() }
}

/// The person may sit at another computer: what a window waits for is a question like any other, in each list.
#[tokio::test]
async fn what_a_window_needs_the_person_for_is_a_question_of_its_thread() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    let it = lent(one, "Invoices");
    let with = |what| Up::Lent(vec![Lent { needs: Some(what), ..it.clone() }]);
    let state = |w: &Window, id: AskId| w.asks(one).iter().find(|a| a.id == id).map(|a| a.state.clone());
    p.w.send(Up::Lent(vec![it.clone()]));
    p.w.say(one, "hold").await;
    p.w.until("it works", |w| matches!(w.thing(one).mark, Mark::Working { .. })).await;

    // Its mouse, and a yes from anywhere.
    let mouse = needs(Needs::Mouse);
    p.w.send(with(mouse.clone()));
    p.w.until("the question", |w| w.asks(one).len() == 1 && w.thing(one).mark == Mark::Asks).await;
    let ask = p.w.asks(one)[0].clone();
    assert_eq!((ask.id, &ask.text, &ask.why, ask.needs), (mouse.id, &mouse.text, &mouse.why, Some(Needs::Mouse)));
    let AskKind::Choice { options, free: false, .. } = &ask.kind else { panic!("{ask:?}") };
    assert_eq!(options.iter().map(|it| &*it.label).collect::<Vec<_>>(), ["Let it press", "Not now"]);
    let mut other = Window::open(p.folder.path());
    other.until("the list", |w| w.things.get(&one).is_some_and(|t| t.mark == Mark::Asks)).await;
    other.ok(Act::Answer { ask: mouse.id, answer: Answer::Picked(vec![0]) }).await;
    p.w.until("the answer", |w| state(w, mouse.id) == Some(AskState::Answered(Answer::Picked(vec![0])))).await;
    p.w.until("it goes on", |w| matches!(w.thing(one).mark, Mark::Working { .. })).await;
    // It is not asked again only because the window has another name before it heard the answer.
    p.w.send(Up::Lent(vec![Lent { name: "Invoices 2".into(), needs: Some(mouse.clone()), ..it.clone() }]));

    // Answered at the window itself, or it is not needed any more.
    let next = needs(Needs::Mouse);
    p.w.send(with(next.clone()));
    p.w.until("the next one", |w| w.asks(one).len() == 2 && w.thing(one).mark == Mark::Asks).await;
    assert_eq!(state(&p.w, mouse.id), Some(AskState::Answered(Answer::Picked(vec![0]))));
    p.w.send(Up::Lent(vec![it.clone()]));
    p.w.until("it is over", |w| state(w, next.id) == Some(AskState::Over)).await;
    p.w.until("it goes on", |w| matches!(w.thing(one).mark, Mark::Working { .. })).await;
    let late = p.w.act(Act::Answer { ask: next.id, answer: Answer::Picked(vec![0]) }).await;
    assert!(matches!(late, Outcome::No(No { code: NoCode::Late, .. })), "{late:?}");
    p.w.ok(Act::Stop { thing: one }).await;
    p.w.until("the end", |w| w.ends(one).len() == 1).await;

    // My turn, while nothing works. It goes when I say something else instead.
    let turn = needs(Needs::Turn);
    p.w.send(with(turn.clone()));
    p.w.until("my turn", |w| w.thing(one).mark == Mark::Asks && w.thing(one).line.starts_with("Type your name")).await;
    p.w.say(one, "hold").await;
    p.w.until("another turn", |w| matches!(w.thing(one).mark, Mark::Working { .. })).await;
    assert_eq!(state(&p.w, turn.id), Some(AskState::Over));
    p.w.ok(Act::Stop { thing: one }).await;
    p.w.until("the end", |w| w.ends(one).len() == 2).await;
    p.w.send(Up::Lent(vec![]));

    // The window of Nova that lends it is away for a moment, and waits still when it comes back.
    let turn = needs(Needs::Turn);
    let mut lends = Window::open(p.folder.path());
    lends.until("the list", |w| w.nova.is_some()).await;
    lends.send(with(turn.clone()));
    p.w.until("my turn", |w| w.thing(one).mark == Mark::Asks).await;
    drop(lends);
    p.w.until("nobody lends it", |w| w.thing(one).mark == Mark::Seen).await;
    assert_eq!((state(&p.w, turn.id), &*p.w.thing(one).line), (Some(AskState::Over), "Stopped"));
    p.w.send(with(turn.clone()));
    p.w.until("it waits still", |w| state(w, turn.id) == Some(AskState::Open)).await;
    p.w.ok(Act::Answer { ask: turn.id, answer: Answer::Picked(vec![0]) }).await;
    p.w.until("it rests", |w| w.thing(one).mark == Mark::Seen).await;
    let log = told(p.folder.path()).join("\n");
    assert!(
        !log.contains("You asked") && !log.contains("The person answers"),
        "the agent hears it from its window: {log}"
    );
}

/// A reconnect can replay a native window before the old connection gives it up.
#[tokio::test]
async fn overlapping_connections_keep_a_native_question_until_the_last_release() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    let other = p.thread("Cook").await;
    let mut second = Window::open(p.folder.path());
    second.look_at(one).await;
    second.look_at(other).await;

    let turn = |to| {
        let need = needs(Needs::Turn);
        (need.id, Lent { needs: Some(need), ..lent(to, "Invoices") })
    };
    let (answered, a) = turn(one);
    let (unanswered, b) = turn(one);
    let (only_first, c) = turn(one);
    let (unrelated, d) = turn(other);
    let state = |w: &Window, id: AskId| w.asks(one).into_iter().find(|ask| ask.id == id).unwrap().state.clone();
    let fence = || Act::Seen { id: one };

    p.w.send(Up::Lent(vec![a.clone(), b.clone(), c]));
    p.w.ok(fence()).await;
    for id in [answered, unanswered, only_first] {
        assert_eq!(state(&p.w, id), AskState::Open);
    }
    second.send(Up::Lent(vec![a, b, d.clone()]));
    second.ok(fence()).await;
    assert_eq!(second.asks(one).len(), 3);
    let control = second.asks(other)[0].clone();
    assert_eq!((control.id, &control.state), (unrelated, &AskState::Open));

    // The old connection leaves. Drain the survivor through its own receipt before reading its copy.
    p.w.send(Up::Lent(vec![]));
    p.w.ok(fence()).await;
    second.ok(fence()).await;
    assert_eq!(state(&second, only_first), AskState::Over);
    assert_eq!(state(&second, answered), AskState::Open);
    assert_eq!(state(&second, unanswered), AskState::Open);
    assert_eq!(second.thing(one).mark, Mark::Asks);
    assert_eq!(second.asks(other), [&control]);

    let answer = Answer::Picked(vec![0]);
    second.ok(Act::Answer { ask: answered, answer: answer.clone() }).await;
    assert_eq!(state(&second, answered), AskState::Answered(answer.clone()));
    assert_eq!(state(&second, unanswered), AskState::Open);

    second.send(Up::Lent(vec![d]));
    second.ok(fence()).await;
    assert_eq!(state(&second, answered), AskState::Answered(answer.clone()));
    assert_eq!(state(&second, unanswered), AskState::Over);
    assert_eq!(second.no(Act::Answer { ask: unanswered, answer }).await, NoCode::Late);
    assert_eq!(second.asks(other), [&control]);
    assert_eq!(second.thing(other).mark, Mark::Asks);
}

/// A tab's turn ends with its connection, even if the host has yet to notice the break.
#[tokio::test]
async fn a_replayed_tab_retires_its_old_question_before_the_old_window_leaves() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    let other = p.thread("Cook").await;
    let fence = || Act::Seen { id: one };
    let state = |w: &Window, id: AskId| w.asks(one).into_iter().find(|ask| ask.id == id).unwrap().state.clone();
    let tab = Lent { tab: true, ..lent(one, "Till") };
    let (first, late, fresh) = (needs(Needs::Turn), needs(Needs::Turn), needs(Needs::Turn));
    let (shared, separate, unrelated) = (needs(Needs::Turn), needs(Needs::Turn), needs(Needs::Turn));
    let native = Lent { needs: Some(shared.clone()), ..lent(one, "Invoices") };
    let sibling = Lent { tab: true, needs: Some(separate.clone()), ..lent(one, "Till") };
    let report = |need| Lent { needs: need, ..tab.clone() };

    // Another window on another thread. Even a matching loan id there must not count.
    p.w.send(Up::Lent(vec![Lent { to: other, ..report(Some(unrelated.clone())) }]));
    p.w.ok(fence()).await;
    let control = p.w.asks(other)[0].clone();
    assert_eq!((control.id, &control.state), (unrelated.id, &AskState::Open));

    let mut old = Window::open(p.folder.path());
    old.look_at(one).await;
    let before = |need| Up::Lent(vec![report(Some(need)), native.clone(), sibling.clone()]);
    old.send(before(first.clone()));
    old.ok(fence()).await;
    for id in [first.id, shared.id, separate.id] {
        assert_eq!(state(&old, id), AskState::Open);
    }

    let mut new = Window::open(p.folder.path());
    new.look_at(one).await;
    new.look_at(other).await;
    let now = |need| Up::Lent(vec![report(need), native.clone()]);
    new.send(now(None));
    new.ok(fence()).await;
    assert_eq!(state(&new, first.id), AskState::Over, "the clean replay must end the old turn");
    assert_eq!(state(&new, shared.id), AskState::Open);
    assert_eq!(state(&new, separate.id), AskState::Open);
    assert_eq!(new.asks(other), [&control]);

    // The old window can still send both its original question and a previously unseen one.
    old.send(before(first.clone()));
    old.ok(fence()).await;
    assert_eq!(state(&old, first.id), AskState::Over);
    new.send(now(Some(fresh.clone())));
    new.ok(fence()).await;
    assert_eq!(state(&new, fresh.id), AskState::Open);
    old.send(before(late.clone()));
    old.ok(fence()).await;
    new.ok(fence()).await;
    assert_eq!(state(&new, first.id), AskState::Over);
    assert!(!new.asks(one).iter().any(|ask| ask.id == late.id));
    assert_eq!(state(&new, fresh.id), AskState::Open);
    assert_eq!(state(&new, separate.id), AskState::Open);
    assert_eq!(new.asks(other), [&control]);

    new.send(now(None));
    new.ok(fence()).await;
    assert_eq!(state(&new, fresh.id), AskState::Over);
    assert_eq!(state(&new, shared.id), AskState::Open);
    assert_eq!(new.no(Act::Answer { ask: first.id, answer: Answer::Picked(vec![0]) }).await, NoCode::Late);

    // Only the old window lends the sibling. Its withdrawal proves cleanup reached the host.
    let next = needs(Needs::Turn);
    new.send(now(Some(next.clone())));
    new.ok(fence()).await;
    assert_eq!(state(&new, next.id), AskState::Open);
    assert_eq!(state(&new, separate.id), AskState::Open);
    drop(old);
    new.until("the old window left", |w| state(w, separate.id) == AskState::Over).await;
    new.ok(fence()).await;
    assert_eq!(state(&new, next.id), AskState::Open);
    assert_eq!(state(&new, shared.id), AskState::Open);
    new.send(Up::Lent(vec![]));
    new.ok(fence()).await;
    assert_eq!(state(&new, next.id), AskState::Over);
    assert_eq!(state(&new, shared.id), AskState::Over);
    assert_eq!(new.thing(one).mark, Mark::Idle);
    assert_eq!(new.asks(other), [&control]);
    assert_eq!(new.thing(other).mark, Mark::Asks);
}

#[tokio::test]
async fn a_retired_tab_stays_retired_after_empty_reports_and_disconnect() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    let fence = || Act::Seen { id: one };
    let state = |w: &Window, id: AskId| w.asks(one).into_iter().find(|a| a.id == id).map(|a| a.state.clone());
    let tab = Lent { tab: true, ..lent(one, "Till") };
    let report = |need| Lent { needs: Some(need), ..tab.clone() };
    let (first, late) = (needs(Needs::Turn), needs(Needs::Turn));
    p.w.send(Up::Lent(vec![report(first.clone())]));
    p.w.ok(fence()).await;
    assert_eq!(state(&p.w, first.id), Some(AskState::Open));

    let mut winner = Window::open(p.folder.path());
    winner.look_at(one).await;
    winner.send(Up::Lent(vec![tab.clone()]));
    winner.ok(fence()).await;
    assert_eq!(state(&winner, first.id), Some(AskState::Over));
    p.w.send(Up::Lent(vec![]));
    p.w.ok(fence()).await;
    winner.send(Up::Lent(vec![]));
    winner.ok(fence()).await;
    p.w.send(Up::Lent(vec![report(first.clone())]));
    p.w.ok(fence()).await;
    assert_eq!(state(&p.w, first.id), Some(AskState::Over));

    // Only the winner lends this other tab. Its withdrawal proves the host saw the disconnect.
    let witness = needs(Needs::Turn);
    winner.send(Up::Lent(vec![Lent { tab: true, needs: Some(witness.clone()), ..lent(one, "Orders") }]));
    winner.ok(fence()).await;
    p.w.ok(fence()).await;
    assert_eq!(state(&p.w, witness.id), Some(AskState::Open));
    drop(winner);
    p.w.until("the winner left", |w| state(w, witness.id) == Some(AskState::Over)).await;
    p.w.send(Up::Lent(vec![report(first.clone())]));
    p.w.ok(fence()).await;
    assert_eq!(state(&p.w, first.id), Some(AskState::Over));

    let separate = needs(Needs::Turn);
    let sibling = Lent { tab: true, needs: Some(separate.clone()), ..lent(one, "Till") };
    p.w.send(Up::Lent(vec![report(late.clone()), sibling]));
    p.w.ok(fence()).await;
    assert_eq!(state(&p.w, late.id), None);
    assert_eq!(state(&p.w, separate.id), Some(AskState::Open));

    let mut next = Window::open(p.folder.path());
    next.look_at(one).await;
    next.send(Up::Lent(vec![report(late.clone())]));
    next.ok(fence()).await;
    assert_eq!(state(&next, late.id), Some(AskState::Open));
    assert_eq!(state(&next, first.id), Some(AskState::Over));
    assert_eq!(state(&next, separate.id), Some(AskState::Open));
}

/// It is the mouse of the owner.
#[tokio::test]
async fn a_guest_does_not_lend_the_mouse() {
    let (house, mut owner) = House::new().await;
    let one = house.thread;
    let (_, mut guest) = house.guest(&mut owner, May::Ask, See::All, "Ada").await;
    let mouse = needs(Needs::Mouse);
    owner.up(&Up::Lent(vec![Lent { needs: Some(mouse.clone()), ..lent(one, "Invoices") }]));
    owner.until("the question", |it| it.items().iter().any(|i| i.id.0 == mouse.id.0)).await;
    let said = guest.act(Act::Answer { ask: mouse.id, answer: Answer::Picked(vec![0]) }).await;
    assert!(matches!(said, Outcome::No(_)), "{said:?}");
    let said = owner.act(Act::Answer { ask: mouse.id, answer: Answer::Picked(vec![1]) }).await;
    assert_eq!(said, Outcome::Ok, "the refusal did not answer it");
}

/// Nova asks for a right of the owner there, as it does for their sign-in on a site. A guest neither reads nor answers it.
#[tokio::test]
async fn a_guest_does_not_say_yes_to_what_only_the_owner_can_give() {
    let (house, mut owner) = House::new().await;
    let one = house.thread;
    let text = tool("borrow", json!({"window": "Ledger", "why": "It is there."}));
    assert_eq!(owner.says(one, &text).await, Outcome::Ok);
    let asked = |it: &Item| if let Body::Ask(ask) = &it.body { Some(ask.clone()) } else { None };
    owner.until("the question", |it| it.items().iter().any(|i| asked(i).is_some())).await;
    let ask = owner.items().iter().find_map(asked).unwrap();
    assert_eq!((ask.wants, ask.window.as_deref()), (Wants::Leave, Some("Ledger")));
    // In a room its agent asks for no such thing any more, but this question stood there before.
    let (_, mut guest) = house.guest(&mut owner, May::Ask, See::All, "Ada").await;
    let said = guest.act(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![0]) }).await;
    assert!(matches!(&said, Outcome::No(no) if no.code == NoCode::Forbidden), "{said:?}");
    assert!(!guest.all().contains("May I use the window"), "{}", guest.all());
    let said = owner.act(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![1]) }).await;
    assert_eq!(said, Outcome::Ok, "the refusal did not answer it");
}

/// Looking at a lent window keeps its picture on the step in the talk, and never sends it to the model.
#[tokio::test]
async fn a_look_at_a_lent_window_keeps_its_picture() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    let it = lent(one, "Invoices 2026");
    p.w.send(Up::Lent(vec![it.clone()]));
    let read = tool("read", json!({"what": short(it.id.0)}));
    p.w.say(one, &read).await;
    p.w.until("the look", |w| w.windows.len() == 1).await;
    let ask = p.w.windows[0].clone();
    p.w.send(Up::Paged {
        id: ask.id,
        answer: PageAnswer {
            ok: true,
            text: "1 button \"Pay\"".into(),
            seen: Some("d2luZG93".into()),
            ..Default::default()
        },
    });
    p.w.until("the end", |w| !w.busy(one)).await;
    let pictures: Vec<String> =
        p.w.all(one)
            .filter_map(|i| if let Body::Did(d) = &i.body { d.picture.clone() } else { None })
            .filter(|p| !p.is_empty())
            .collect();
    assert_eq!(pictures.len(), 1, "{pictures:?}");
    assert_eq!(std::fs::read(&pictures[0]).unwrap(), b"window");
    // One that ends without a picture does not go on for ever.
    p.w.say(one, &read).await;
    p.w.until("the next look", |w| w.windows.len() == 2).await;
    let ask = p.w.windows[1].clone();
    p.w.send(Up::Paged {
        id: ask.id,
        answer: PageAnswer { ok: false, text: "It is gone.".into(), ..Default::default() },
    });
    p.w.until("the end", |w| !w.busy(one)).await;
    assert!(
        !p.w.all(one).any(|i| matches!(&i.body, Body::Did(d) if d.picture.as_deref() == Some(""))),
        "it still looks"
    );
}

#[tokio::test]
async fn matching_forms_get_only_the_press_for_the_chosen_id() {
    let mut p = Place::new(Engine::start).await;
    let by = p.thread("Clerk").await;
    let other = p.thread("Other").await;
    let pages = [ThingId::new(), ThingId::new()];
    for id in pages {
        let kind = Kind::Page { url: "https://example.test/form".into(), profile: Profile::Agents };
        p.w.ok(Act::Make { id, workspace: p.space, kind, name: Some("Order".into()) }).await;
    }
    let windows = [lent(by, "Order"), lent(other, "Order")];
    let press = |id| tool("run", json!({"page": short(id), "program": "press('Save')"}));
    let mut turns = 0;
    for i in [1, 0] {
        let (chosen, twin) = (&windows[i], &windows[1 - i]);
        let mut targets = [chosen.clone(), twin.clone()];
        (targets[0].to, targets[1].to) = (by, other);
        p.w.send(Up::Lent(targets.to_vec()));
        p.w.send(Up::Pages(pages.to_vec()));
        let (page, window) = (press(pages[i].0), press(chosen.id.0));
        let before = (p.w.pages.len(), p.w.windows.len());
        p.w.say(by, &format!("{page}\n{window}")).await;
        p.w.until("Save on the page", |w| w.pages.len() > before.0 || w.ends(by).len() > turns).await;
        let ask = &p.w.pages[before.0];
        assert_eq!((ask.page, ask.by), (pages[i], by));
        assert!(matches!(&ask.want, PageWant::Run { program, .. } if program == "press('Save')"));
        p.w.send(Up::Paged { id: ask.id, answer: answer("saved") });
        p.w.until("Save in the window", |w| w.windows.len() > before.1 || w.ends(by).len() > turns).await;
        let ask = &p.w.windows[before.1];
        assert_eq!(ask.lent, chosen.id);
        assert_eq!(ask.want, WindowWant::Run { program: "press('Save')".into() });
        p.w.send(Up::Paged { id: ask.id, answer: answer("saved") });
        turns += 1;
        p.w.ended(by, turns).await;
        p.w.send(Up::Lent(vec![targets[1].clone()]));
        p.w.send(Up::Pages(vec![pages[1 - i]]));
        let replies = p.does(by, &format!("{page}\n{window}")).await;
        assert!(replies.iter().any(|r| r.contains("No window of Nova shows this page")), "{replies:?}");
        assert!(replies.iter().any(|r| r.contains("There is no such page")), "{replies:?}");
        turns += 1;
        assert_eq!((p.w.pages.len(), p.w.windows.len()), (before.0 + 1, before.1 + 1));
    }
}

/// What came of it: where it is in front now, or why it is not.
async fn shows(w: &mut Window, id: u64, thing: ThingId, what: InFront) {
    w.got.clear();
    w.no.clear();
    w.send(Up::Get { id, get: Get::Show { thing, what } });
}

/// A step in a lent window leads to that window, on the computer that has it. Only that: nobody works in it, no picture of
/// it comes, and what was taken back or never was this session's says so.
#[tokio::test]
async fn a_press_on_a_step_shows_the_lent_window_where_it_is() {
    let mut p = Place::new(Engine::start).await;
    let (one, other) = (p.thread("Clerk").await, p.thread("Baker").await);
    let it = lent(one, "Invoices");
    let mut there = Window::open(p.folder.path());
    there.until("the list", |w| w.nova.is_some()).await;
    there.send(Up::Lent(vec![it.clone()]));
    p.w.say(one, &tool("read", json!({"what": "Invoices"}))).await;
    there.until("a look", |w| w.windows.len() == 1).await;
    there.send(Up::Paged { id: there.windows[0].id, answer: answer("7 button \"New invoice\"") });
    p.w.until("the end of the turn", |w| w.ends(one).len() == 1).await;
    let step = p.w.all(one).find_map(|i| if let Body::Did(d) = &i.body { Some(d.clone()) } else { None }).unwrap();
    assert_eq!((step.lent(), step.thing), (Some(it.id), None), "the step says in which window it was: {step:?}");

    shows(&mut p.w, 1, one, InFront::Lent(it.id)).await;
    there.until("it is to come in front", |w| w.shows.len() == 1).await;
    let (id, which) = there.shows[0];
    assert_eq!(which, it.id);
    there.send(Up::Paged { id, answer: answer("") });
    p.w.until("where it is", |w| !w.got.is_empty()).await;
    assert_eq!(p.w.got, [Got::Shown(None)]);
    assert_eq!((there.windows.len(), p.w.shows.len()), (1, 0), "nobody works in it, and no other window is asked");

    // The window of Nova there cannot, and says why.
    shows(&mut p.w, 2, one, InFront::Lent(it.id)).await;
    there.until("again", |w| w.shows.len() == 2).await;
    there.send(Up::Paged { id: there.shows[1].0, answer: PageAnswer { ok: false, ..answer("It was closed.") } });
    p.w.until("why", |w| !w.no.is_empty()).await;
    assert_eq!(p.w.no[0].words, "It was closed.");

    // Not this session's, and one that was taken back meanwhile.
    for (n, thing) in [other, one].into_iter().enumerate() {
        if thing == one {
            there.send(Up::Lent(vec![]));
            there.wait(200).await;
        }
        shows(&mut p.w, 3 + n as u64, thing, InFront::Lent(it.id)).await;
        p.w.until("why", |w| !w.no.is_empty()).await;
        assert_eq!((p.w.no[0].code, &*p.w.no[0].words), (NoCode::Missing, "It is not lent any more."));
    }
    assert_eq!(there.shows.len(), 2, "it hears nothing of that");
}

/// Where one has to sign in is a page of that computer: it comes in front there. Nothing of the sign-in is asked for or said.
#[tokio::test]
async fn a_page_comes_in_front_on_its_own_computer() {
    let mut p = Place::new(Engine::start).await;
    let one = p.thread("Clerk").await;
    let page = Kind::Page { url: "https://bank.example/".into(), profile: Profile::Mine };
    let page = p.w.make(page).await;
    shows(&mut p.w, 1, one, InFront::Page(page)).await;
    p.w.until("it is to come in front", |w| w.heres.len() == 1).await;
    let here = p.w.heres[0].clone();
    assert_eq!((here.deed, here.what, here.to), (tools::Deed::Show, Some(page), None));
    p.w.send(Up::Paged { id: here.id, answer: answer("") });
    p.w.until("where it is", |w| !w.got.is_empty()).await;
    assert_eq!(p.w.got, [Got::Shown(None)]);
    shows(&mut p.w, 2, one, InFront::Page(ThingId::new())).await;
    p.w.until("why", |w| !w.no.is_empty()).await;
    assert_eq!(p.w.no[0].words, "This is not there any more.");
}

/// Neither where it stands nor that it is there.
#[tokio::test]
async fn a_guest_brings_no_window_in_front() {
    let (house, mut owner) = House::new().await;
    let it = lent(house.thread, "Invoices");
    owner.up(&Up::Lent(vec![it.clone()]));
    let (_, mut guest) = house.guest(&mut owner, May::Ask, See::All, "Ada").await;
    guest.up(&Up::Get { id: 7, get: Get::Show { thing: house.thread, what: InFront::Lent(it.id) } });
    loop {
        if let Down::Got { id: 7, got } = guest.hear().await.unwrap() {
            assert_eq!(got.unwrap_err().code, NoCode::Forbidden);
            break;
        }
    }
    assert!(!owner.heard.iter().any(|down| matches!(down, Down::ShowLent { .. })));
}
