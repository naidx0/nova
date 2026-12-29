//! A developer has four agents open. Leave the laptop asleep, answer on the
//! phone without opening the conversation, and come back to the other wait.
use crate::{
    Result,
    check::{self, Book},
    clock, company, finger, issue,
    play::make,
    world::{GUEST, PHONE, Paired, World},
};
use nova_desk::Need;
use nova_model::{Act, Answer, AskId, AskState, Body, How, Kind, Mark, ThingId};
use serde_json::{Value, json};

const JOBS: [(&str, &str); 4] = [
    ("Sunday hours", "plan Read hours, Confirm closing time, Fix the page\nchoose Five, Six\nsay Closed at six"),
    ("Receipt layout", "choose Short, Detailed\nsay Caption chosen"),
    ("Stock labels", "say Labels ready"),
    ("Checkout tests", "plan Read prices, Check totals\nsay Checking\nwait"),
];

fn questions(book: &Book) -> Vec<(ThingId, AskId)> {
    let mut rows: Vec<_> = book
        .items
        .iter()
        .filter_map(|item| match &item.body {
            Body::Ask(q) if q.state == AskState::Open => Some((item.at, item.thing, q.id)),
            _ => None,
        })
        .collect();
    rows.sort_unstable();
    rows.into_iter().map(|(_, t, q)| (t, q)).collect()
}

fn check_waits(world: &World, book: &Book, cards: &[Value], old: Option<&Value>) -> Result<()> {
    let open = questions(book);
    let expected: Vec<_> = open.iter().map(|(t, _)| Need::Asks(*t)).collect();
    for player in &world.players[..GUEST] {
        if player.desk.needs() != expected {
            return Err(issue(
                "inbox",
                format!("window {} disagrees about the waiting threads or their order", player.who),
            ));
        }
    }
    if !world.players[GUEST].desk.needs().is_empty() {
        return Err(issue("guest", "the guest was asked a private question"));
    }
    if old.is_some_and(|old| cards.iter().any(|card| card["at"] == old["at"])) {
        return Err(issue("inbox", "answered question came back"));
    }
    if cards.len() != expected.len() {
        return Err(issue("inbox", "missing question or unexpected card on phone"));
    }
    for (card, (thread, id)) in cards.iter().zip(open) {
        if card["at"] != finger::at(Need::Asks(thread)) {
            return Err(issue("inbox", "the phone offers a different question"));
        }
        let Some(ask) = book.items.iter().find_map(|item| match &item.body {
            Body::Ask(q) if q.id == id => Some(q),
            _ => None,
        }) else {
            return Err(issue("setup", "question missing from its book"));
        };
        let nova_model::AskKind::Choice { options, .. } = &ask.kind else {
            return Err(issue("setup", "expected choices"));
        };
        for p in &world.players[..GUEST] {
            let questions = p.desk.questions(thread);
            let choice = questions.iter().find(|q| q.id == id);
            if choice.is_none_or(|q| !q.open || q.choices != options) {
                return Err(issue("inbox", format!("window {} lost part of the question", p.who)));
            }
        }
        let labels: Vec<_> = options.iter().map(|c| &*c.label).collect();
        if card["card"]["title"] != ask.text || finger::answers(card, false) != labels {
            return Err(issue("inbox", "question or choices changed on the way to the phone"));
        }
        // Each explanation belongs to one answer, even if two buttons have the same label.
        for (index, choice) in options.iter().enumerate() {
            if !choice.note.is_empty() && card["card"]["buttons"][index]["note"] != choice.note {
                return Err(issue(
                    "inbox",
                    format!(
                        "desk choice {} includes {:?}, phone offers {:?} without its explanation",
                        index + 1,
                        choice.note,
                        finger::answers(card, false)
                    ),
                ));
            }
        }
    }
    Ok(())
}

async fn play(world: &mut World, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    company::room(world, "clean").await?;
    let mut jobs = [None; JOBS.len()];
    for (n, (name, script)) in JOBS.iter().enumerate() {
        if !actions.contains(&n) {
            continue;
        }
        let owner = &mut world.players[0];
        let t = make(&mut owner.desk, world.work[0].project, Kind::Thread { pick: None }, name);
        let script = match (n, case) {
            (0, "details") => "choose Sunday: Closes at five, Sunday: Closes at six",
            (0, "stated" | "flatten") => "choose Closes at five, Closes at six",
            _ => script,
        };
        owner.desk.typed(t, script);
        owner.desk.send(t, Some(How::Next));
        owner.flush("")?;
        jobs[n] = Some(t);
        world.pass(150).await?;
    }
    world.pass(5_000).await?;
    let first = Book::read(&world.hosts[0])?;
    let expected: Vec<_> = jobs[..2].iter().flatten().copied().collect();
    let open = questions(&first);
    if !open.iter().map(|q| q.0).eq(expected.iter().copied()) {
        return Err(issue("inbox", "the host did not keep the two independent questions in order"));
    }
    for player in &world.players[..GUEST] {
        if !player.desk.running().iter().copied().eq(jobs[3]) {
            return Err(issue("inbox", format!("window {} has the wrong agents running", player.who)));
        }
        if let Some(t) = jobs[2]
            && !player.desk.thing(t).is_some_and(|t| matches!(t.mark, Mark::Fresh | Mark::Seen))
        {
            return Err(issue("inbox", "the finished job is missing"));
        }
    }
    let mut before = finger::cards(&mut world.players[PHONE])?;
    if case == "hide" {
        before.pop();
    }
    if case == "flatten"
        && let Some(card) = before.first_mut()
    {
        for button in card["card"]["buttons"].as_array_mut().into_iter().flatten().filter(|it| it["quiet"] == false) {
            (button["words"], button["note"]) = (json!("Sunday"), json!(""));
        }
    }
    check_waits(world, &first, &before, None)?;
    if tell {
        println!(
            "{} agents, {} questions, {} running, {} finished",
            jobs.iter().flatten().count(),
            open.len(),
            usize::from(jobs[3].is_some()),
            usize::from(jobs[2].is_some())
        );
        for card in &before {
            println!(
                "phone {} {} {}",
                card["card"]["from"],
                card["card"]["title"],
                json!(finger::answers(card, false))
            );
        }
    }
    if actions.contains(&4)
        && let Some(t) = jobs[0]
    {
        let first = before.iter().find(|item| item["at"] == finger::at(Need::Asks(t)));
        let first = first.ok_or_else(|| issue("setup", "no hours question"))?;
        let mut cmd = finger::command(first, finger::answers(first, false)[1])?;
        cmd["button"] = json!(u32::from(case != "wrong"));
        world.asleep = Some(1);
        let phone = &mut world.players[PHONE];
        finger::press(phone, &cmd)
            .ok_or_else(|| issue("inbox", "the phone could not answer without opening the thread"))?;
        phone.flush("")?;
        let mut said = finger::chose(phone);
        if case == "swapped"
            && let Some(it) = said.first_mut()
        {
            it["chose"] = first["card"]["buttons"][0]["words"].clone();
        }
        // Two answers with the same name are told apart by what stands under them.
        let [other, mine] = [0, 1].map(|n| &first["card"]["buttons"][n]);
        let mut words = mine["words"].as_str().unwrap_or_default().to_owned();
        if other["words"] == mine["words"] {
            words = format!("{words} ({})", mine["note"].as_str().unwrap_or_default());
        }
        let right = |it: &Value| it["title"] == first["card"]["title"] && it["chose"] == words;
        if case != "wrong" && !matches!(&*said, [it] if right(it)) {
            return Err(issue("inbox", "phone receipt disagrees with the question or choice"));
        }
        world.pass(90_000).await?;
        world.asleep = None;
        world.pass(5_000).await?;
        let mut after = finger::cards(&mut world.players[PHONE])?;
        if case == "return" {
            after.push(first.clone());
        }
        let saved = Book::read(&world.hosts[0])?;
        check_waits(world, &saved, &after, Some(first))?;
        let state = saved.items.iter().find_map(|i| match &i.body {
            Body::Ask(q) if Some(q.id) == open.first().map(|q| q.1) => Some(&q.state),
            _ => None,
        });
        if state != Some(&AskState::Answered(Answer::Picked(vec![1]))) {
            return Err(issue("inbox", "wrong answer stored for the hours"));
        }
        if !questions(&saved).iter().eq(open.iter().skip(1)) {
            return Err(issue("inbox", "one answer changed a different question"));
        }
        let phone = &mut world.players[PHONE];
        if finger::press(phone, &cmd).is_some() {
            return Err(issue("doubled", "an old answer still works"));
        }
        phone.flush("")?;
        let answers = phone.sent.values().filter(|(_, a)| matches!(a, Act::Answer { .. })).count();
        let replies = saved.talk(t).iter().filter(|(mine, text)| !mine && text.contains("Heard Picked([1])")).count();
        if answers != 1 || replies != 1 {
            return Err(issue("doubled", format!("{answers} answer presses and {replies} replies")));
        }
        if tell {
            println!("phone receipt matches the question and choice");
            println!("1 answer saved, {} question left, 0 duplicate answers", after.len());
        }
    }
    world.guest_seen.check()?;
    let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
    for p in &mut world.players {
        check::received(p, &books)?;
        if p.who != GUEST {
            let mine = if p.who == PHONE { &books[..1] } else { &books };
            check::rooms_match(p, mine, world.work[0].page)?;
        }
    }
    Ok(())
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    clock(async {
        let mut line = crate::play::clear();
        if case == "distant" {
            line.delay = 260;
        }
        let mut world = World::with_day(paired, seed, line).await?;
        let result = play(&mut world, case, actions, tell).await;
        world.close().await;
        result
    })
}
