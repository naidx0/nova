//! The agent runs on the first computer. The service and its program exist only on the second.
use super::*;
use crate::{tab, world::PHONE};
use nova_link::{Out, Road};
use nova_model::{
    ActId, Do, No, RoutineId, Up, What,
    routines::DoRoutine,
    servers::{Across, FromService, ServiceCall},
};
use serde_json::Value;
use std::time::Duration;
use uuid::Uuid;

pub(super) fn label() -> String {
    ["peach", "apple", "cream"].join(".")
}

fn stays_there(world: &World, case: &str) -> Result<()> {
    let word = label();
    for (n, host) in world.hosts.iter().enumerate() {
        let mut memory = host.keys.all.lock().map_err(|_| issue("setup", "no key store"))?;
        if case == "copied" && n == 0 {
            memory.insert("copy".into(), word.clone());
        }
        let book = Book::read(host)?;
        if memory.values().filter(|v| **v == word).count() != usize::from(n == 1)
            || serde_json::to_string(&(&book.rows, &book.items)).map_err(setup)?.contains(&word)
            || (n != 1 && server(&book)?.is_some())
        {
            return Err(issue("route", "a service or its sign-in is in the wrong place"));
        }
    }
    if world
        .players
        .iter()
        .flat_map(|p| p.saved.values())
        .any(|bytes| bytes.windows(word.len()).any(|b| b == word.as_bytes()))
    {
        return Err(issue("route", "a window saved the sign-in"));
    }
    world.guest_seen.check()
}

fn ends(book: &Book, t: ThingId) -> usize {
    book.items.iter().filter(|i| i.thing == t && matches!(i.body, Body::Ended(_))).count()
}

async fn send(world: &mut World, t: ThingId, who: usize, words: &str) -> Result<String> {
    let book = Book::read(&world.hosts[0])?;
    let before = ends(&book, t);
    let lines = book.talk(t).len();
    pocket::write(&mut world.players[who], t, words)?;
    // Check the file when this screen has an answer, not on every frame of every window.
    crate::real_time(true);
    let finished = world
        .prepare(10_000, &format!("the agent did not finish answer {} on screen {who}", before + 1), |w| {
            check::view(&w.players[who].desk, t).len() >= lines + 2
                && Book::read(&w.hosts[0]).is_ok_and(|b| ends(&b, t) > before)
        })
        .await;
    crate::real_time(false);
    finished?;
    let saved = Book::read(&world.hosts[0])?;
    let talk = saved.talk(t);
    let Some((false, answer)) = talk.last() else { return Err(issue("server", "no answer was saved")) };
    if ends(&saved, t) != before + 1 || talk.len() != lines + 2 || check::view(&world.players[who].desk, t) != talk {
        return Err(issue("lost", "the saved answer did not reach the screen"));
    }
    Ok(answer.clone())
}

fn use_it(tool: &Value, what: &str) -> String {
    format!("tool use_tool {}", json!({"tool":tool["tool"],"arguments":{"what":what}}))
}

fn purchases(folder: &Path) -> Result<usize> {
    let log = std::fs::read_to_string(folder.join("log")).map_err(setup)?;
    Ok(log.lines().filter(|s| s.starts_with("call buy ")).count())
}

// Check what actually crosses the line, including a delivery the normal caller never repeats.
async fn deliver(world: &World, call: Across) -> Result<std::result::Result<FromService, No>> {
    let stream = world.road(0, 1)?.dial().await.map_err(setup)?;
    let (mut ear, line, send) = nova_link::open(stream);
    line.send(Out::words(&call).map_err(setup)?);
    tokio::select! {
        _ = send => Err(issue("lost","the call ended without an answer")),
        reply = ear.next() => reply.map_err(setup),
    }
}

async fn hold(world: &mut World, t: ThingId, folder: &Path, tool: &Value, what: &str) -> Result<()> {
    started(world, t, folder, tool, what, &use_it(tool, what)).await
}

async fn started(world: &mut World, t: ThingId, folder: &Path, tool: &Value, what: &str, ask: &str) -> Result<()> {
    let line = format!("call {} {}", tool["name"].as_str().unwrap_or_default(), json!({"what":what}));
    std::fs::write(folder.join("behave"), "basket\nhang-call").map_err(setup)?;
    pocket::write(&mut world.players[0], t, ask)?;
    crate::real_time(true);
    let sent = tokio::time::timeout(Duration::from_secs(10), async {
        while !std::fs::read_to_string(folder.join("log")).map_err(setup)?.lines().any(|s| s == line) {
            world.pass(10).await?;
        }
        Ok(())
    })
    .await;
    crate::real_time(false);
    sent.map_err(|_| issue("lost", "the call never arrived"))?
}

async fn queue(world: &mut World, t: ThingId, folder: &Path, tool: &Value) -> Result<()> {
    let before = ends(&Book::read(&world.hosts[0])?, t);
    let one = use_it(tool, "oranges").replacen("tool ", "alongside ", 1);
    let ask = format!("{one}\nhold\n{}", use_it(tool, "pears"));
    started(world, t, folder, tool, "oranges", &ask).await?;
    std::fs::write(world.hosts[0].dir.path().join("go"), "").map_err(setup)?;
    crate::real_time(true);
    let waited = world.pass(2400).await;
    crate::real_time(false);
    waited?;
    world.hosts[1].restart(1).await?;
    std::fs::write(folder.join("behave"), "basket").map_err(setup)?;
    wait(world, "the next lookup did not finish", |b| ends(b, t) > before).await?;
    let talk = Book::read(&world.hosts[0])?.talk(t);
    let log = std::fs::read_to_string(folder.join("log")).map_err(setup)?;
    let calls: Vec<_> = log.lines().filter(|s| s.starts_with("call ")).collect();
    if !matches!(talk.last(),Some((false,s)) if s=="find: pears")
        || check::view(&world.players[0].desk, t) != talk
        || calls != [r#"call find {"what":"oranges"}"#, r#"call find {"what":"pears"}"#]
    {
        return Err(issue("lost", format!("the second lookup after a slow failure: {:?}", talk.last())));
    }
    Ok(())
}

async fn interrupted(world: &mut World, t: ThingId, folder: &Path, buy: &Value, case: &str, tell: bool) -> Result<()> {
    world.net.cut();
    let mut times = [0; 2];
    for elapsed in &mut times {
        let started = std::time::Instant::now();
        let answer = send(world, t, 0, FIND).await?;
        *elapsed = started.elapsed().as_millis();
        if !answer.contains("Another computer is away") {
            return Err(issue("stale", "the search did not say the other computer was away"));
        }
    }
    if tell {
        println!("Two searches with the other computer asleep took {} and {} ms", times[0], times[1]);
    }
    if times[1] >= 1000 {
        return Err(issue("slow", "the second search waited for the same sleeping computer"));
    }
    world.pass(5_000).await?;
    world.restore();
    world.pass(5_000).await?;
    let awake = send(world, t, 0, FIND).await?;
    if choice(&choices(&awake)?, "buy")?["tool"] != buy["tool"] {
        return Err(issue("stale", "the shop stayed away when the other computer was back"));
    }
    let book = Book::read(&world.hosts[0])?;
    let before = ends(&book, t);
    hold(world, t, folder, buy, "plums").await?;
    world.net.cut();
    world.hosts[1].restart(1).await?;
    world.pass(5_000).await?;
    std::fs::write(folder.join("behave"), "basket").map_err(setup)?;
    world.restore();
    world.pass(5_000).await?;
    let after = Book::read(&world.hosts[0])?;
    let talk = after.talk(t);
    if ends(&after, t) != before + 1
        || !matches!(talk.last(),Some((false,s)) if s.contains("Check what happened"))
        || check::view(&world.players[PHONE].desk, t) != talk
    {
        return Err(issue("lost", "an interrupted purchase has no warning on the phone"));
    }
    let mut ids = after
        .items
        .iter()
        .skip(book.items.len())
        .filter(|i| i.thing == t && matches!(&i.body,Body::Did(d) if d.what==What::Asked && d.no.is_none()));
    let Some(receipt) = ids.next().filter(|_| ids.next().is_none()) else {
        return Err(issue("lost", "the thread must have exactly one receipt for the call"));
    };
    let choice = buy["tool"]
        .as_str()
        .and_then(|s| s.strip_prefix("shelf/")?.split_once('@'))
        .ok_or_else(|| issue("server", "no remote choice"))?
        .0;
    let id = if case == "charged" { Uuid::now_v7() } else { receipt.id.0 };
    let purchase = |id| {
        Across::ServiceCall(ServiceCall {
            id,
            workspace: world.work[0].project,
            reads: false,
            server: "shelf".into(),
            choice: choice.into(),
            arguments: json!({"what":"plums"}),
        })
    };
    crate::real_time(true);
    let again = tokio::time::timeout(Duration::from_secs(10), deliver(world, purchase(id))).await;
    crate::real_time(false);
    let answer = again.map_err(|_| issue("lost", "the other computer did not answer after restart"))??;
    if purchases(folder)? != 1 {
        return Err(issue("doubled", "the same purchase arrived twice"));
    }
    if !matches!(answer,Err(no) if no.words.contains("already sent")) {
        return Err(issue("lost", "the other computer forgot the purchase at restart"));
    }
    let old = Uuid::from_u128(id.as_u128() - ((8u128 * 86_400_000) << 80));
    crate::real_time(true);
    let late = tokio::time::timeout(Duration::from_secs(10), deliver(world, purchase(old))).await;
    crate::real_time(false);
    let answer = late.map_err(|_| issue("lost", "the old purchase had no answer"))??;
    if purchases(folder)? != 1 || !matches!(answer, Err(no) if no.words.contains("too old")) {
        return Err(issue("doubled", "the shop accepted an eight-day-old purchase without a receipt"));
    }
    Ok(())
}

fn choices(answer: &str) -> Result<Vec<Value>> {
    answer
        .lines()
        .nth(1)
        .and_then(|line| serde_json::from_str(line).ok())
        .ok_or_else(|| issue("server", "no list of choices"))
}

fn choice<'a>(list: &'a [Value], name: &str) -> Result<&'a Value> {
    list.iter().find(|t| t["name"] == name).ok_or_else(|| issue("server", format!("cannot find {name}")))
}

const FIND: &str = r#"tool find_tool {"words":"shelf"}"#;

async fn routine(world: &mut World, list: &[Value]) -> Result<()> {
    let id = RoutineId::new();
    let text = format!(
        "Every day at 8 {FIND}\n{}\n{}",
        use_it(choice(list, "buy")?, "pears"),
        use_it(choice(list, "find")?, "oranges")
    );
    let project = Some(world.work[0].project);
    for act in [DoRoutine::Put { id, text, project, name: None }, DoRoutine::Now { id }] {
        world.players[0].send(0, Up::Do(Do { id: ActId::new(), act: Act::Routine(act) }), "")?;
    }
    let run = |book: &Book| {
        book.rows.values().find_map(|r| match r {
            Row::Thing(t) if t.routine == Some(id) => Some(t.id),
            _ => None,
        })
    };
    wait(world, "the routine did not finish", |b| run(b).is_some_and(|t| ends(b, t) > 0)).await?;
    let book = Book::read(&world.hosts[0])?;
    let talk = book.talk(run(&book).ok_or_else(|| issue("lost", "the routine disappeared"))?);
    let answers: Vec<_> = talk.iter().filter_map(|(me, s)| (!me).then_some(s)).collect();
    let [found, no, read] = answers.as_slice() else { return Err(issue("server", "the routine missed a step")) };
    let shown = choices(found)?;
    if !shown.iter().any(|t| t["name"] == "find")
        || shown.iter().any(|t| t["name"] == "buy")
        || !no.starts_with("No: ")
        || !read.contains("find: oranges")
    {
        return Err(issue("server", "only read did not hold on the other computer"));
    }
    Ok(())
}

async fn long_names(world: &mut World, t: ThingId) -> Result<()> {
    // Two names that are identical at the limit. The second gets a number.
    let name = "marketplace".repeat(3);
    let short = &name[..32];
    let dir = tempfile::tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target")).map_err(setup)?;
    let folder = dir.path().join(guest::PRIVATE);
    std::fs::create_dir(&folder).map_err(setup)?;
    let shop = json!({"command":std::env::current_exe().map_err(setup)?,"args":["pretend-server",folder]});
    let config = json!({"mcpServers":{format!("{name}a"):shop,format!("{name}b"):shop}});
    let there = &mut world.players[1];
    there.desk.add_server(&config.to_string(), false);
    there.flush("")?;
    crate::real_time(true);
    let started = world
        .prepare(10_000, "the two markets did not open", |w| {
            w.players[1].desk.servers().iter().filter(|s| s.name.starts_with(short) && s.works == Works::Yes).count()
                == 2
        })
        .await;
    crate::real_time(false);
    started?;
    super::writes(world, 1).await?;
    let list = choices(&send(world, t, 0, r#"tool find_tool {"words":"find"}"#).await?)?;
    let second = list
        .iter()
        .find(|hit| hit["server"] == format!("{short}-2") && hit["name"] == "find")
        .ok_or_else(|| issue("lost", "the second market disappeared from the list"))?;
    if send(world, t, 0, &use_it(second, "pears")).await? != "find: pears" {
        return Err(issue("server", "the numbered market could be found but not called"));
    }
    let direct = format!(r#"tool {short}-2__find {{"what":"ripe pears"}}"#);
    if send(world, t, 0, &direct).await? != "find: ripe pears" {
        return Err(issue("server", "the numbered market did not answer from the short list"));
    }
    Ok(())
}

async fn permissions(world: &mut World, t: ThingId, list: &[Value], folder: &Path) -> Result<()> {
    let answer = send(world, t, 0, r#"tool find_tool {"words":"diagram"}"#).await?;
    if answer.len() > 8192 {
        return Err(issue("server", format!("five remote choices took {} bytes", answer.len())));
    }
    let five = choices(&answer)?;
    if five.len() != 5 || five.iter().any(|it| it["computer"] != "second") {
        return Err(issue("server", "a remote choice or its computer was cut off"));
    }
    for entry in five {
        let next = entry["next"].as_str().ok_or_else(|| issue("server", "no way to read the rest"))?;
        let page = send(world, t, 0, &format!("tool find_tool {}", json!({"words":next}))).await?;
        let part = choices(&page)?;
        let whole = part.first().and_then(|p| serde_json::from_str::<Value>(p["part"].as_str()?).ok());
        if !whole.is_some_and(|w| {
            w["tool"] == entry["tool"]
                && w["description"] == "a".repeat(1477)
                && w["inputSchema"] == json!({"type":"object"})
        }) {
            return Err(issue("server", "the rest of the remote definition is missing"));
        }
    }
    let before = purchases(folder)?;
    routine(world, list).await?;
    let id = server(&Book::read(&world.hosts[1])?)?.ok_or_else(|| issue("lost", "no shop"))?.id;
    let workspace = world.work[0].project;
    let put = choice(list, "put")?;
    let read = use_it(choice(list, "last")?, "");
    if send(world, t, 0, &use_it(put, "plums")).await? != "Done" || send(world, t, 0, &read).await? != "Basket: plums" {
        return Err(issue("lost", "the first thread lost its basket"));
    }
    let other = thread(world, world.work[0].other).await?;
    if send(world, other, 0, &use_it(put, "apples")).await? != "Done"
        || send(world, t, PHONE, &read).await? != "Basket: plums"
    {
        return Err(issue("route", "two threads shared a basket"));
    }
    world.players[0].desk.do_server(DoServer::SwitchIn { id, workspace, on: false });
    world.players[0].flush("")?;
    world.pass(1000).await?;
    if !send(world, t, PHONE, &read).await?.starts_with("No: ")
        || !choices(&send(world, t, PHONE, FIND).await?)?.is_empty()
    {
        return Err(issue("server", "the first project still has the shop"));
    }
    if send(world, other, 0, &read).await? != "Basket: apples" {
        return Err(issue("lost", "switching off one project lost the other basket"));
    }
    let turns = ends(&Book::read(&world.hosts[0])?, other);
    hold(world, other, folder, choice(list, "find")?, "turnips").await?;
    world.players[0].desk.do_server(DoServer::Switch { id, on: false });
    world.players[0].flush("")?;
    wait(world, "switching off the shop left the search hanging", |b| ends(b, other) > turns).await?;
    let talk = Book::read(&world.hosts[0])?.talk(other);
    if !matches!(talk.last(),Some((false,s)) if s.contains("switched off") && s.contains("Check what happened"))
        || talk != check::view(&world.players[0].desk, other)
    {
        return Err(issue("lost", "the reason for stopping a call was not on the screen"));
    }
    std::fs::write(folder.join("behave"), "basket").map_err(setup)?;
    let stale = use_it(choice(list, "buy")?, "pears");
    if !send(world, other, 0, &stale).await?.starts_with("No: ")
        || !choices(&send(world, other, 0, FIND).await?)?.is_empty()
        || purchases(folder)? != before
    {
        return Err(issue("server", "the shop accepted a purchase without permission"));
    }
    long_names(world, other).await
}

pub(super) async fn visit(world: &mut World, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    let room = company::room(world, "clean").await?;
    world.fresh_window(1, 1).await?;
    let folder = world.hosts[1].dir.path().join(guest::PRIVATE);
    std::fs::create_dir(&folder).map_err(setup)?;
    let command = std::env::current_exe().map_err(setup)?;
    std::fs::write(folder.join("members"), "").map_err(setup)?;
    std::fs::write(folder.join("behave"), "basket").map_err(setup)?;
    let config = json!({"mcpServers":{"shelf":{"command":command,"args":["pretend-server",folder],"env":{"NOVA_SHOP_KEY":label()}}}});
    if actions.contains(&2) {
        // Each fits in a fifth of the answer until the computer name goes in.
        let wide:Vec<_>=(0..5).map(|n|json!({"name":format!("diagram_{n}"),"description":"a".repeat(1477),"inputSchema":{"type":"object"}})).collect();
        std::fs::write(folder.join("tools.json"), serde_json::to_vec(&wide).map_err(setup)?).map_err(setup)?;
    }
    let there = &mut world.players[1];
    there.desk.add_server(&config.to_string(), false);
    there.flush("")?;
    crate::real_time(true);
    let started = world
        .prepare(10_000, "the other computer has no working shop", |w| {
            w.players[1].desk.servers().iter().any(|s| s.name == "shelf" && s.works == Works::Yes)
        })
        .await;
    crate::real_time(false);
    started?;
    super::writes(world, 1).await?;
    if actions.contains(&2) {
        send(world, room, 0, "@pretend\nsay ready").await?;
        let answer = send(world, room, GUEST, &format!("@pretend\n{FIND}")).await?;
        if !answer.contains("Others are in this room") || answer.contains("second") {
            return Err(issue("guest", "the guest could ask about the owner's services"));
        }
    }
    let workspace = world.work[0].project;
    let t = thread(world, workspace).await?;
    let phone = &mut world.players[PHONE];
    if !tab::act(&mut phone.desk, &json!({"action":"open","thread":t}).to_string()) {
        return Err(issue("pocket", "the phone could not open the thread"));
    }
    phone.flush("")?;
    world.pass(1000).await?;
    let answer = send(world, t, 0, r#"tool find_tool {"words":"shelf find"}"#).await?;
    let list = choices(&answer)?;
    let Some(first) = list.first() else {
        return Err(issue("server", "the agent could not find the shop on the other computer"));
    };
    if first["server"] != "shelf"
        || first["computer"] != "second"
        || first["name"] != "find"
        || answer.contains(&label())
        || answer.contains("NOVA_SHOP_KEY")
        || answer.contains(guest::PRIVATE)
        || answer.contains("pretend-server")
    {
        return Err(issue("route", "the list was wrong or carried the other computer's private settings"));
    }
    if tell {
        println!("Found the shop on the second computer");
    }
    stays_there(world, case)?;
    if case == "queue" {
        queue(world, t, &folder, first).await?;
        if tell {
            println!("Two calls together, the second reached the shop after the first failed");
        }
        return stays_there(world, case);
    }
    if actions.contains(&1) {
        let request = Across::ServiceList { workspace, reads: false };
        let reply = tokio::time::timeout(Duration::from_secs(2), deliver(world, request))
            .await
            .map_err(|_| issue("lost", "no list on the line"))??;
        let wire = serde_json::to_string(&reply).map_err(setup)?;
        if !wire.contains("shelf")
            || [guest::PRIVATE, "pretend-server", "NOVA_SHOP_KEY", &label()].iter().any(|s| wire.contains(*s))
        {
            return Err(issue("route", "the engine sent settings instead of just the list"));
        }
        let ask = use_it(first, "tea");
        if send(world, t, PHONE, &ask).await? != "find: tea" {
            return Err(issue("server", "the call from the phone did not reach the service"));
        }
        let (screen, _) = tab::whole_with_saved(&world.players[PHONE].desk, &mut vec![]);
        if !pocket::lines(&screen)?.contains(&"find: tea") {
            return Err(issue("pocket", "the phone has no answer in the thread"));
        }
        once(&folder)?;
        if tell {
            println!("One lookup from the phone, answered in the thread");
        }
    }
    if actions.contains(&3) {
        let buy = choice(&list, "buy")?;
        interrupted(world, t, &folder, buy, case, tell).await?;
        if tell {
            println!("Away while asleep, one purchase and a warning after a cut, the same call refused after restart");
        }
    }
    if actions.contains(&2) {
        permissions(world, t, &list, &folder).await?;
        if tell {
            println!("No guest, reads only in a routine, two baskets, one project off and then the whole shop off");
            println!("The second market still works when both names reach the limit");
        }
    }
    stays_there(world, case)?;
    if tell {
        println!("The service and sign-in stayed on the second computer");
    }
    Ok(())
}
