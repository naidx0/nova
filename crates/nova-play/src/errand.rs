//! A pretend assistant uses Nova's own tool process. A second computer answers
//! it. Closing one window is never the same as ending the job.
use crate::{
    Result,
    check::{self, Book},
    clock, company, finger, guest, issue, play, tab,
    world::{GUEST, PHONE, Paired, World},
};
use nova_desk::{Need, View};
use nova_model::{Errand, How, Mark, Row, Stands, ThingId};
use serde_json::json;

const QUESTION: &str = "Does the shop close at six on Sunday?";
const DONE: &str = "The Sunday hours are ready.";

async fn tell_nova(world: &mut World, who: usize, nova: ThingId, words: &str, state: &Stands) -> Result<()> {
    let writer = &mut world.players[who];
    writer.desk.go(View::Thing(nova));
    writer.desk.typed(nova, words);
    writer.desk.send(nova, Some(How::Next));
    writer.flush("")?;
    wait_for(world, nova, state).await
}

async fn wait_for(world: &mut World, nova: ThingId, state: &Stands) -> Result<()> {
    // The tool is a separate process. Do not let a virtual timeout race its startup.
    tokio::time::resume();
    let result = world
        .prepare(10_000, "the pretend assistant did not finish its tool call", |world| {
            let owner = &world.players[0].desk;
            owner.errands().iter().any(|e| &e.state == state)
                && owner.thing(nova).is_some_and(|t| matches!(t.mark, Mark::Seen | Mark::Fresh))
        })
        .await;
    tokio::time::pause();
    result?;
    world.pass(5_000).await
}

fn check_state(world: &World, expected: &Stands) -> Result<Errand> {
    let book = Book::read(&world.hosts[0])?;
    let rows: Vec<_> = book.rows.values().filter_map(|r| if let Row::Errand(e) = r { Some(e) } else { None }).collect();
    let Some(it) = rows.first().filter(|it| rows.len() == 1 && it.state == *expected) else {
        return Err(issue("errand", "the saved errand has the wrong state"));
    };
    for p in &world.players[..GUEST] {
        let shown = p.desk.errands();
        if shown != rows || shown.iter().any(|e| p.desk.errand_waits(e) != matches!(e.state, Stands::Waits(_))) {
            return Err(issue("errand", format!("errand differs on window {}", p.who)));
        }
    }
    if !world.players[GUEST].desk.errands().is_empty() {
        return Err(issue("guest", "the assistant shared a private errand"));
    }
    world.guest_seen.check()?;
    Ok((*it).clone())
}

fn inbox(world: &mut World, it: &Errand, nova: ThingId) -> Result<()> {
    for player in &world.players[..GUEST] {
        if player.desk.needs() != [Need::Errand(it.id)] {
            return Err(issue("inbox", format!("window {} misses the waiting errand", player.who)));
        }
    }
    let phone = &mut world.players[PHONE];
    let cards = finger::cards(phone)?;
    if !matches!(cards.as_slice(), [card] if card["at"] == finger::at(Need::Errand(it.id)) && card["what"] == QUESTION
       && card["card"]["why"].as_array().is_some_and(|all| all.iter().filter_map(|it| it.as_str()).collect::<String>() == it.what))
        || phone.desk.nova() != Some(nova)
    {
        return Err(issue("inbox", "no single phone card with the question, source and original talk"));
    }
    Ok(())
}

fn cleared(world: &mut World) -> Result<()> {
    if world.players.iter().any(|p| !p.desk.needs().is_empty()) || !finger::cards(&mut world.players[PHONE])?.is_empty()
    {
        return Err(issue("inbox", "the wait outlived the errand"));
    }
    Ok(())
}

// The shop is offline. The office computer still has its own Nova. Use the
// ordinary key there, then reopen Inbox after the other computer is back.
async fn second_talk(world: &mut World, original: ThingId, tell: bool) -> Result<()> {
    world.net.cut();
    world.pass(90_000).await?;
    let reader = &mut world.players[2];
    reader.desk.run(nova_desk::Command::Nova);
    let other = reader
        .desk
        .front()
        .thing()
        .filter(|id| *id != original)
        .ok_or_else(|| issue("setup", "there was no local conversation while the shop was away"))?;
    let new = "say The delivery arrived";
    reader.desk.typed(other, new);
    reader.desk.send(other, Some(How::Next));
    reader.flush("")?;
    world.pass(5_000).await?;
    let office = Book::read(&world.hosts[2])?;
    if office.talk(other) != [(true, new.into()), (false, "The delivery arrived".into())] {
        return Err(issue("setup", "the local assistant did not finish the second talk"));
    }
    world.players[2].desk.go(View::Control);
    world.players[2].flush("")?;
    world.net.restore();
    world.pass(5_000).await?;
    let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
    for player in &world.players {
        check::received(player, &books)?;
    }
    let reader = &world.players[2].desk;
    if reader.thing(original).is_none() || reader.thing(other).is_none() || reader.front() != View::Control {
        return Err(issue("setup", "the office is missing a talk or its Inbox"));
    }
    if tell {
        println!("2 talks present, 1 waiting errand, all computers Here");
    }
    Ok(())
}

async fn answer(
    world: &mut World,
    case: &str,
    nova: ThingId,
    errand: &Errand,
    actions: &[usize],
    tell: bool,
) -> Result<()> {
    if actions.contains(&1) && case == "second" {
        second_talk(world, nova, tell).await?;
    } else if actions.contains(&1) {
        world.hosts[0].restart(0).await?;
        world.pass(5_000).await?;
        check_state(world, &errand.state)?;
    }
    if case == "away" {
        world.fresh_window(2, 2).await?;
    }
    world.pass(5_000).await?;
    inbox(world, errand, nova)?;
    // Use the destination that the desktop Inbox gets in control::to_nova.
    let reader = &mut world.players[2];
    let to = if case == "wrong" { Some(world.work[2].thread) } else { reader.desk.nova_of(errand.id) };
    let to = to.ok_or_else(|| issue("inbox", "no talk for Answer"))?;
    reader.desk.go(View::Thing(to));
    reader.flush("")?;
    world.pass(5_000).await?;
    let reader = &world.players[2].desk;
    let lines = check::view(reader, to);
    if tell {
        println!("question in Inbox=true, Answer reaches original talk={}, lines={}", to == nova, lines.len());
    }
    if to != nova {
        return Err(issue("inbox", "Answer opens the wrong talk"));
    }
    if !lines.contains(&(false, QUESTION.into())) {
        return Err(issue("inbox", "the original question is missing from its talk"));
    }
    if !actions.contains(&2) {
        return Ok(());
    }
    let phone = &mut world.players[PHONE];
    let card = finger::cards(phone)?.remove(0);
    finger::press(phone, &finger::command(&card, "Answer")?).ok_or_else(|| issue("inbox", "Answer does nothing"))?;
    if phone.desk.front().thing() != Some(nova) {
        return Err(issue("inbox", "Answer on the phone opens another talk"));
    }
    let change = json!({"state":"done","say":DONE});
    let text = format!("tool errand {change}\nsay {DONE}");
    for act in [json!({"action":"edit","thread":nova,"text":text}), json!({"action":"send","thread":nova,"text":text})]
    {
        if !tab::act(&mut phone.desk, &act.to_string()) {
            return Err(issue("inbox", "the phone refused the answer"));
        }
        phone.flush("")?;
    }
    wait_for(world, nova, &Stands::Done(DONE.into())).await?;
    let updated = check_state(world, &Stands::Done(DONE.into()))?;
    let book = Book::read(&world.hosts[0])?;
    if updated.id != errand.id || book.talk(nova).iter().filter(|(mine, s)| *mine && *s == text).count() != 1 {
        return Err(issue("errand", "the phone did not finish the original errand exactly once"));
    }
    cleared(world)?;
    if !actions.contains(&3) {
        return Ok(());
    }
    world.hosts[0].restart(0).await?;
    world.pass(5_000).await?;
    check_state(world, &Stands::Done(DONE.into()))?;
    cleared(world)?;
    if tell {
        println!("1 answer to the original talk, 0 waits after restart");
    }
    Ok(())
}

async fn play(world: &mut World, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    if !actions.contains(&0) {
        return Ok(());
    }
    company::room(world, "clean").await?;
    if case == "stale" {
        world.fault = "errand".into();
    }
    // Only the phone's engine runs the tool fixture. Three unused assistants
    // on the desktop can have different creation times and any one can win.
    let nova = world.players[PHONE].desk.nova().ok_or_else(|| issue("setup", "no main assistant on phone"))?;
    let command = json!({"what": format!("Check the hours {}",guest::PRIVATE), "state":"waits", "say":QUESTION});
    let mut state = Stands::Waits(QUESTION.into());
    tell_nova(world, 0, nova, &format!("tool errand {command}\nsay {QUESTION}"), &state).await?;
    let errand = check_state(world, &state)?;
    let cards = finger::cards(&mut world.players[PHONE])?;
    if tell {
        println!(
            "Nova waits for an answer, desktop needs={}, phone cards={}",
            world.players[1].desk.needs().len(),
            cards.len()
        );
    }
    if case == "inbox" && !cards.iter().any(|c| c["what"] == QUESTION) {
        return Err(issue("inbox", "an errand needs my answer but the phone offers no question"));
    }
    inbox(world, &errand, nova)?;
    if matches!(case, "away" | "phone" | "wrong" | "second") {
        answer(world, case, nova, &errand, actions, tell).await?;
        let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
        for p in &world.players {
            check::received(p, &books)?;
        }
        return Ok(());
    }
    if actions.contains(&1) {
        state = Stands::Done(DONE.into());
        let change = json!({"state":"done","say":DONE});
        tell_nova(world, 1, nova, &format!("tool errand {change}\nsay {DONE}"), &state).await?;
        cleared(world)?;
        let changed = check_state(world, &state)?;
        if changed.id != errand.id || changed.what != errand.what {
            return Err(issue("errand", "a different job changed"));
        }
    }
    if actions.contains(&3) {
        world.hosts[0].restart(0).await?;
        world.pass(5_000).await?;
        check_state(world, &state)?;
    }
    let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
    for p in &world.players {
        check::received(p, &books)?;
    }
    if tell && actions.len() == 4 {
        println!("1 waiting, 1 finished from another computer, the same after a restart");
    }
    Ok(())
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    clock(async {
        let mut world = World::open(paired, seed, play::clear(), true).await?;
        let result = play(&mut world, case, actions, tell).await;
        world.close().await;
        result
    })
}
