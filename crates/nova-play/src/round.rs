//! One round walks an ordered ring of inputs. Only validated, executed presses
//! produce a line for the pair counter. A replay preserves the original indices.
use crate::{
    Result,
    catalog::Verb,
    check::{self, Book},
    clock, clock_beside, inputs, issue,
    play::Step,
    repeat,
    storefront::Shop,
    weather::Weather,
    wire::{Receipt, Wire},
    world::{GUEST, PHONE, Paired, World},
};
use nova_desk::View;
use nova_model::{Act, ActId, Body, Do, Outcome, Row, Up};
use std::{
    collections::{BTreeMap, BTreeSet},
    process::ExitCode,
};

fn compare(world: &mut World, store: &Shop, steps: &[Step], books: &[Book], day: Weather) -> Result<()> {
    world.guest_seen.check()?;
    let room = store.shared;
    let words = books[0].talk(room);
    let mut actual: Vec<_> = words.iter().filter(|p| p.0).map(|p| p.1.clone()).collect();
    let mut expected: Vec<_> =
        steps.iter().filter(|s| matches!(s.verb, Verb::Say | Verb::PhoneSend)).map(|s| s.words()).collect();
    actual.sort();
    expected.sort();
    if actual != expected {
        let why = if actual.len() > expected.len() { "doubled" } else { "lost" };
        return Err(issue(why, format!("room expected {expected:?}, read {actual:?}")));
    }
    let rows: BTreeMap<_, _> = books.iter().flat_map(|b| b.rows.clone()).collect();
    let live = books[0].rows.get(&nova_model::RoomId::of(room).0);
    let Some(Row::Room(members)) = live else { return Err(issue("room", "the room is missing")) };
    for step in steps {
        let slot = &store.ready[&step.index];
        match step.verb {
            Verb::PhoneRead => {
                if !world.players[step.who].copies.seen.contains(&step.index) {
                    return Err(issue("copy", "the phone still lacks the requested shared words after five seconds"));
                }
            }
            Verb::PhoneLeave => {
                let phone = &world.players[slot.phone.expect("guest phone")];
                if phone.presses != [(0, Verb::RoomLeave)]
                    || phone.here()
                    || members.guests.iter().any(|g| Some(g.who.id) == slot.guest)
                {
                    return Err(issue("leave", "the departing guest still has a visit or lost its press"));
                }
                check::receipts(phone, books)?;
            }
            _ => {}
        }
    }
    if let Some(last) = steps.iter().rev().find(|s| s.verb == Verb::PhoneName) {
        let person = if last.who == GUEST {
            members.guests.iter().find(|g| g.who.id == crate::guest::VISITOR).map(|g| &g.who)
        } else {
            Some(&members.owner)
        };
        if !person.is_some_and(|p| p.name == format!("Order {}", last.index)) {
            return Err(issue("name", "the new name is missing from the phone's own person"));
        }
    }
    for player in &world.players[..=GUEST] {
        check::received(player, books)?;
    }
    for player in &mut world.players[..=GUEST] {
        let who = player.who;
        if !player.desk.around(room).loaded || check::view(&player.desk, room) != words {
            return Err(issue("hole", format!("window {who} differs from the stored room")));
        }
        if who == GUEST {
            continue;
        }
        let mine = if who == PHONE { &books[..1] } else { books };
        for row in mine.iter().flat_map(|b| b.rows.values()) {
            match row {
                Row::Decision(d) if player.desk.decision(d.id) != Some(d) => {
                    return Err(issue("stale", format!("window {who} differs on a decision")));
                }
                Row::Rule(r) if !player.desk.rules().contains(&r) => {
                    return Err(issue("stale", format!("window {who} differs on a rule")));
                }
                _ => {}
            }
        }
        check::rooms_match(player, mine, world.work[0].page)?;
    }
    check::reminders(&world.players, books)?;
    for step in steps {
        let slot = &store.ready[&step.index];
        if let Some(press) = &slot.plan {
            crate::planning::check(press, &books[0])?;
        }
        let t = slot.thread;
        if matches!(
            step.verb,
            Verb::Pin | Verb::Group | Verb::PhonePin | Verb::PhoneRename | Verb::PhoneGroup | Verb::PhoneSettle
        ) {
            let name = format!("Order {}", step.index);
            let Some(Row::Thing(saved)) = books[step.home].rows.get(&t.expect("session").0) else {
                return Err(issue("lost", "the session is missing"));
            };
            let right = match step.verb {
                Verb::Pin | Verb::PhonePin => saved.pinned,
                Verb::Group | Verb::PhoneGroup => saved.group.as_ref() == Some(&name),
                Verb::PhoneRename => saved.name == name,
                Verb::PhoneSettle => saved.settled,
                _ => unreachable!(),
            };
            if !right {
                return Err(issue("lost", format!("the saved session differs after {:?}", step.verb)));
            }
        }
        if matches!(step.verb, Verb::Draft | Verb::PhoneDraft) {
            let mut words = format!("Order {}", step.index);
            if step.verb == Verb::PhoneDraft {
                words.push_str("\n\nFrom the counter");
            }
            let drafts: Vec<_> = books[0]
                .rows
                .values()
                .filter_map(|r| match r {
                    Row::Draft(d) if Some(d.thing) == t => Some(d.text.as_str()),
                    _ => None,
                })
                .collect();
            if drafts != [words.as_str()]
                || world.players[..GUEST].iter().any(|p| p.desk.paper(t.expect("draft thread")).text != words)
            {
                return Err(issue("draft", format!("the page differs after {:?}", step.verb)));
            }
        }
        if step.verb == Verb::Forget {
            let id = slot.note.expect("note");
            if !books
                .iter()
                .all(|b| matches!(b.rows.get(&id.0), Some(Row::Memory(m)) if m.gone() && m.folder.is_none()))
                || world.players[..GUEST].iter().any(|p| p.desk.memories().iter().any(|s| s.id == id))
            {
                return Err(issue("returned", "the forgotten memory remains or missed a computer"));
            }
        }
        let gone = match step.verb {
            Verb::Delete => t.map(|t| t.0),
            Verb::ControlDropRule => slot.rule.map(|r| r.0),
            Verb::RoutineDrop => slot.routine.map(|r| r.0),
            _ => None,
        };
        if gone.is_some_and(|id| rows.contains_key(&id)) {
            return Err(issue("returned", format!("the subject of {:?} remains", step.verb)));
        }
        if matches!(step.verb, Verb::PhonePause | Verb::RoutinePause) {
            let id = slot.routine.expect("one pause switch");
            if !matches!(books[0].rows.get(&id.0), Some(Row::Routine(r)) if r.paused.is_some() && r.next.is_none()) {
                return Err(issue("routine", "a paused routine is still scheduled"));
            }
        }
        if matches!(step.verb, Verb::PhoneRoutine | Verb::RoutinePut) {
            let what = format!("Say Order {}", step.index);
            if books[0].rows.values().filter(|r| matches!(r, Row::Routine(it) if it.what == what)).count() != 1 {
                return Err(issue("routine", "did not save the new routine exactly once"));
            }
        }
        if step.verb == Verb::Shorten {
            let of = |id: nova_model::ThingId| match books[0].rows.get(&id.0) {
                Some(Row::Thing(t)) => t.fill.map(|fill| fill.shortened),
                _ => None,
            };
            let times = slot.thread.and_then(of);
            // A shortening that is cut off leaves nothing behind.
            if times != Some(1) && !(day == Weather::Host && times == Some(0)) {
                return Err(issue("memory", format!("one press shortened it {times:?} times")));
            }
        }
        if matches!(
            step.verb,
            Verb::PhoneChoose
                | Verb::PhonePicks
                | Verb::PhoneAside
                | Verb::InboxPress
                | Verb::InboxReply
                | Verb::Answer
                | Verb::Later
                | Verb::InboxUndo
        ) {
            let asked = books[0].items.iter().find_map(|i| match &i.body {
                Body::Ask(q) if Some(q.id) == slot.ask => Some(&q.state),
                _ => None,
            });
            let choice = u32::from(step.verb != Verb::PhoneChoose);
            let expected = if matches!(step.verb, Verb::Later | Verb::InboxUndo | Verb::PhoneAside) {
                nova_model::AskState::Open
            } else if step.verb == Verb::InboxReply {
                nova_model::AskState::Answered(nova_model::Answer::Words(step.words()))
            } else {
                nova_model::AskState::Answered(nova_model::Answer::Picked(vec![choice]))
            };
            if asked != Some(&expected) {
                return Err(issue("answer", format!("the answer to {:?} did not hold", step.verb)));
            }
        }
    }
    Ok(())
}

/// The longest that a row is on its way to the slowest window.
const LINE: u64 = 250;

/// An agent can end its work just before the verdict. Whether all that a window lacks are rows that another one first
/// had less than a line ago. Whatever is older should have been there.
fn on_its_way(world: &World, books: &[Book]) -> bool {
    let mut some = false;
    for (home, book) in books.iter().enumerate() {
        let owners = &world.players[..if home == 0 { GUEST } else { PHONE }];
        for row in book.rows.values() {
            let Row::Thing(t) = row else { continue };
            if owners.iter().all(|p| p.desk.thing(t.id) == Some(t)) {
                continue;
            }
            let heard = owners.iter().filter_map(|p| p.arrivals.row(t.id)).filter(|it| it.1 == t.rev);
            if heard.map(|it| it.0).min().is_none_or(|at| at < 5_000 - LINE) {
                return false;
            }
            some = true;
        }
    }
    some
}

/// A computer that did something else with what was on its way than it says.
fn unlike(book: &mut Book, plant: &str) {
    let all = book.items.iter_mut().map(|it| &mut it.body);
    match plant {
        // Its question went with the engine.
        "over" => all.for_each(|it| {
            if let Body::Ask(ask) = it {
                ask.state = nova_model::AskState::Over;
            }
        }),
        // A Stop did not reach what went on.
        "runs" => all.for_each(|it| {
            if let Body::Ended(end) = it
                && end.why == nova_model::Why::Stopped
            {
                end.why = nova_model::Why::Done;
            }
        }),
        "unheard" => book.heard.clear(),
        // Each message once more than it was told, and so also one that was taken back.
        "twice" => {
            let said =
                all.filter_map(|it| if let Body::Said(it) = it { Some(it.text.replace('\n', " / ")) } else { None });
            let more: Vec<_> = said.chain(book.heard.iter().filter(|it| it.contains("You asked: ")).cloned()).collect();
            book.heard.extend(more);
        }
        _ => {}
    }
}

async fn play(world: &mut World, steps: &[Step], day: Weather, plant: &str) -> Result<String> {
    let store = Shop::new(world, steps).await?;
    if day == Weather::Host && plant != "quick" {
        // What goes on after the new start is still at work when the presses arrive.
        let goes_on = world.hosts[0].dir.path().join("goes-on");
        std::fs::write(goes_on, "say I went on\nwait").map_err(crate::setup)?;
    }
    let mut wire = Wire::new(world)?;
    world.pass(500).await?;
    if matches!(plant, "mute" | "early" | "misread" | "misname" | "stay" | "tombstone" | "older" | "untold") {
        world.fault = plant.into();
    }
    if plant == "travels" {
        let (id, about) = store.note.clone();
        let act = Act::Remember { id, text: "Flour stands on the third shelf".into(), folder: Some(about), at: None };
        world.players[0].send(1, Up::Do(Do { id: ActId::new(), act }), "")?;
    }
    day.start(world);
    let mut receipts: Vec<(Verb, Receipt, Vec<ActId>)> = Vec::new();
    for step in steps {
        inputs::sees(world, &store, *step).await?;
        let before: BTreeSet<_> = world.players[step.who].sent.keys().copied().collect();
        let receipt = inputs::press(world, &store, &mut wire, *step)?;
        let sent = world.players[step.who].sent.keys().copied().filter(|id| !before.contains(id)).collect();
        receipts.push((step.verb, receipt, sent));
        world.pass(10).await?;
        wire.read()?;
    }
    for player in &mut world.players[..=GUEST] {
        player.desk.go(View::Thing(store.shared));
        player.flush("")?;
    }
    day.settle(world).await?;
    if matches!(plant, "late" | "stuck") {
        let thread = world.work[0].thread;
        let name = "At the last moment";
        world.players[0].desk.rename(thread, name);
        world.players[0].flush("")?;
        // The control needs a committed rename while the other windows can still be waiting for it.
        world
            .prepare(LINE, "the last rename was not acknowledged", |w| {
                let owner = &w.players[0];
                owner.desk.thing(thread).is_some_and(|t| t.name == name)
                    && owner.sent.iter().any(|(id, (_, act))| {
                        matches!(act, Act::Rename { id: t, name: n } if *t == thread && n == name)
                            && owner.done.contains_key(id)
                    })
            })
            .await?;
        if plant == "stuck"
            && let Some(t) = world.players[0].desk.thing(thread).cloned()
        {
            world.players[1].stick(0, &t)?;
        }
    }
    let read = |world: &World| world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>();
    let mut books = read(world)?;
    // The pretended clock can run ahead of the agents that go on. What never comes is red after that, too.
    for _ in 0..30 {
        if world.players.iter().all(|it| check::over_a_new_start(it, &books).is_ok()) {
            break;
        }
        world.pass(500).await?;
        books = read(world)?;
    }
    if on_its_way(world, &books) {
        for player in &world.players[..=GUEST] {
            check::received(player, &books)?;
        }
        world.pass(LINE).await?;
        books = read(world)?;
    }
    wire.read()?;
    if plant == "alive" {
        for item in &mut books[0].items {
            if let Body::Call(call) = &mut item.body {
                call.state = nova_model::CallState::Running;
            }
        }
    }
    unlike(&mut books[0], plant);
    if plant == "shadow"
        && let Some(step) = steps.iter().find(|s| s.verb == Verb::PlanTell)
        && let Some(thread) = store.ready[&step.index].thread
        && let Some(Row::Thing(t)) = books[0].rows.get(&thread.0)
    {
        world.players[1].stick(0, t)?;
    }
    compare(world, &store, steps, &books, day)?;
    let mut marks = vec![];
    for (step, (verb, receipt, sent)) in steps.iter().zip(receipts) {
        let checked = wire.check(verb, receipt, &books[0])?;
        // It came too late, and the window said so.
        let who = &world.players[step.who];
        let late = |id: &ActId| who.cut_off.contains(id) && who.done.get(id).is_some_and(|it| *it != Outcome::Ok);
        let ended = sent.iter().any(late);
        let tag = if ended {
            '!'
        } else if verb == Verb::PhoneRead && world.players[step.who].copies.reopened.contains(&step.index) {
            '?'
        } else {
            checked
        };
        marks.push(format!("{tag}{verb:?}").trim_start().to_string());
    }
    let cold = world.hosts[0].cold(store.shared).await?;
    if cold.view(store.shared) != books[0].talk(store.shared) {
        return Err(issue("hole", "new window missing part of the room"));
    }
    Ok(marks.join(" "))
}

fn one(paired: &Paired, seed: u64, day: Weather, steps: &[Step], plant: &str, explain: bool) -> Result<String> {
    // Only through Nova's own tools does one agent say something to another.
    let tools = steps.iter().any(|s| matches!(s.verb, Verb::PhoneLetter | Verb::PhoneOlderLetters));
    clock_beside(async {
        let mut world = World::open(paired, seed, day.line(), tools).await?;
        let result = play(&mut world, steps, day, plant).await;
        if explain
            && result.as_ref().is_err_and(|why| why.kind == "stale")
            && let Err(why) = locations(&mut world).await
        {
            eprintln!("later: {}", why.detail);
        }
        world.close().await;
        result
    })
}

fn walk(paired: &Paired, seed: u64, name: &str, day: Weather, shift: usize, keep: Option<&str>) -> Result<()> {
    let mut steps = inputs::deck(seed, shift);
    if let Some(keep) = keep {
        let ids: Option<BTreeSet<_>> = keep.split(',').filter(|n| *n != "-").map(|s| s.parse::<usize>().ok()).collect();
        let ids = ids
            .filter(|set| set.iter().all(|&i| i < steps.len()))
            .ok_or_else(|| issue("setup", "invalid press index"))?;
        steps.retain(|s| ids.contains(&s.index));
    }
    println!("round seed={seed} day={name} shift={shift} presses={}", steps.len());
    attempt(paired, seed, name, day, steps, "")
}

fn trace(steps: &[Step]) -> String {
    if steps.is_empty() {
        return "-".into();
    }
    steps.iter().map(|s| format!("{}:{}:{}:{:?}", s.index, s.who, s.home, s.verb)).collect::<Vec<_>>().join(",")
}

fn parse(line: &str) -> Result<Vec<Step>> {
    if line == "-" {
        return Ok(vec![]);
    }
    let bad = || issue("setup", "expected INDEX:WINDOW:HOST:VERB separated by commas");
    let mut used = BTreeSet::new();
    line.split(',')
        .map(|entry| {
            let parts: Vec<_> = entry.split(':').collect();
            let [index, who, home, word] = parts[..] else { return Err(bad()) };
            let index = index.parse::<usize>().map_err(|_| bad())?;
            let who = who.parse::<usize>().map_err(|_| bad())?;
            let home = home.parse::<usize>().map_err(|_| bad())?;
            if who > GUEST || home >= PHONE || (who >= PHONE && home != 0) || !used.insert(index) || index > 100000 {
                return Err(bad());
            }
            let verb = *Verb::ALL.iter().find(|v| format!("{v:?}") == word).ok_or_else(bad)?;
            Ok(Step { index, who, home, verb })
        })
        .collect()
}

fn attempt(paired: &Paired, seed: u64, name: &str, day: Weather, steps: Vec<Step>, plant: &str) -> Result<()> {
    let mut count = 0;
    let mut first_single = true;
    let mut play = |trial: &[Step]| {
        count += 1;
        let fault = match plant {
            "mute-once" if count == 1 => "mute",
            "mute-twice" if count <= 2 => "mute",
            "flicker"
                if trial.len() > 1
                    || (matches!(trial,[s] if s.verb==Verb::StopCall) && std::mem::take(&mut first_single)) =>
            {
                "mute"
            }
            _ => plant,
        };
        one(paired, seed, day, trial, fault, count == 1)
    };
    match play(&steps) {
        Ok(marks) => {
            if steps.iter().any(|s| s.verb == Verb::PhoneDraft) {
                println!("Both joined the phone edit and the displayed counter draft");
            }
            if !marks.is_empty() {
                println!("tried {name} {marks}");
            }
            println!("PASS");
            Ok(())
        }
        Err(why) => {
            eprintln!("FAIL {} {}", why.kind, why.detail);
            if why.kind == "setup" || crate::probe() {
                return Err(why);
            }
            let replay = |sample: &[Step]| {
                let tail = if plant.is_empty() { String::new() } else { format!(" {plant}") };
                format!("nova-play trace {seed} {name} {}{tail}", trace(sample))
            };
            let short = repeat(steps, &why, |trial| play(trial).map(|_| ()), replay)?;
            println!("minimal={} replay {}", short.len(), replay(&short));
            Err(why)
        }
    }
}

// Field names only. A row can contain a project path or a tool command.
// Keep every disagreement, including rows unrelated to the demo project.
fn different(expected: &nova_model::Thing, shown: Option<&nova_model::Thing>) -> Result<String> {
    let Some(shown) = shown else { return Ok("absent".into()) };
    let want = serde_json::to_value(expected).map_err(crate::setup)?;
    let saw = serde_json::to_value(shown).map_err(crate::setup)?;
    let keys =
        |v: &serde_json::Value| v.as_object().expect("serialized thing").keys().cloned().collect::<BTreeSet<_>>();
    Ok(keys(&want).union(&keys(&saw)).filter(|f| want.get(*f) != saw.get(*f)).cloned().collect::<Vec<_>>().join(","))
}

async fn locations(world: &mut World) -> Result<()> {
    // A later refresh never turns the five-second failure into a pass.
    let mut tracked = BTreeMap::new();
    let mut at = 5;
    for now in [5, 6, 8, 10, 15, 20, 30, 60] {
        if now > at {
            world.pass(1000 * (now - at)).await?;
        }
        at = now;
        let mut gaps = Vec::new();
        for (home, work) in world.work.iter().enumerate() {
            let book = Book::read(&world.hosts[home])?;
            for row in book.rows.values() {
                let Row::Thing(t) = row else { continue };
                let owners = if home == 0 { GUEST } else { PHONE };
                for p in &world.players[..owners] {
                    let seen = p.desk.thing(t.id);
                    if seen == Some(t) {
                        continue;
                    }
                    let reach = p
                        .desk
                        .computers()
                        .iter()
                        .find(|c| c.road == Some(crate::world::road(p.who, home)))
                        .map(|c| c.reach);
                    let project = |w| {
                        if w == work.project {
                            "Shop"
                        } else if w == work.other {
                            "Notes"
                        } else {
                            "other"
                        }
                    };
                    let what = if t.id == work.thread {
                        "project"
                    } else if t.name.strip_prefix("Basket ").is_some_and(|n| n.parse::<usize>().is_ok()) {
                        t.name.as_str()
                    } else {
                        "other"
                    };
                    tracked.insert(t.id, what.to_owned());
                    gaps.push(format!(
                        "+{now}s host={home} project={} rev={} window={} reach={reach:?} project={} rev={} row={what} fields={}",
                        project(t.workspace), t.rev, p.who, seen.map_or("absent", |row| project(row.workspace)),
                        seen.map_or(0, |row| row.rev), different(t, seen)?
                    ));
                }
            }
        }
        if !tracked.is_empty() && (now == 5 || gaps.is_empty() || now == 60) {
            for (t, name) in &tracked {
                for p in &world.players[..GUEST] {
                    println!("+{now}s row={name} window={} {}", p.who, p.arrivals.times(*t));
                }
            }
        }
        if gaps.is_empty() {
            println!("+{now}s all thread rows match");
            break;
        }
        gaps.sort();
        for row in gaps {
            println!("{row}");
        }
    }
    Ok(())
}

fn series(args: &[String]) -> Result<()> {
    let bad =
        || issue("setup", "Usage: nova-play round SEED WEATHER SHIFT [PRESS,...] | tour SEED WEATHER SHIFT COUNT");
    if !(4..=5).contains(&args.len()) {
        return Err(bad());
    }
    let seed = args[1].parse().map_err(|_| bad())?;
    let day = Weather::named(&args[2]).ok_or_else(bad)?;
    if args[0] == "trace" {
        let plant = args.get(4).map_or("", String::as_str);
        if !matches!(
            plant,
            "" | "mute"
                | "mute-once"
                | "mute-twice"
                | "flicker"
                | "shadow"
                | "early"
                | "misread"
                | "misname"
                | "stay"
                | "alive"
                | "tombstone"
                | "older"
                | "untold"
                | "travels"
                | "late"
                | "stuck"
                | "quick"
                | "over"
                | "runs"
                | "unheard"
                | "twice"
        ) {
            return Err(bad());
        }
        let steps = parse(&args[3])?;
        let paired = clock(Paired::new(true))?;
        return attempt(&paired, seed, &args[2], day, steps, plant);
    }
    let shift: usize = args[3].parse().map_err(|_| bad())?;
    let (count, keep) = if args[0] == "tour" {
        (args.get(4).ok_or_else(bad)?.parse::<usize>().map_err(|_| bad())?, None)
    } else {
        (1, args.get(4).map(String::as_str))
    };
    if count == 0 || shift.saturating_add(count) > Verb::ALL.len() {
        return Err(bad());
    }
    let paired = clock(Paired::new(true))?;
    let base = crate::budget::heap();
    for at in shift..shift + count {
        let began = std::time::Instant::now();
        let outcome = walk(&paired, seed, &args[2], day, at, keep);
        let millis = began.elapsed().as_millis();
        let kept = crate::budget::after(base);
        println!("spent seed={seed} day={} shift={at} ms={millis} heap_extra={kept}", args[2]);
        let memory = crate::budget::at_close(base, kept);
        if memory.is_err() {
            eprintln!("check nova-play {}", args.join(" "));
        }
        outcome?;
        memory?;
    }
    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    match series(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{} {}", why.kind, why.detail);
            ExitCode::from(if matches!(why.kind, "player" | "setup") { 2 } else { 1 })
        }
    }
}
