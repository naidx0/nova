use crate::{
    Result,
    catalog::Verb,
    issue,
    play::Step,
    setup,
    world::{Host, Player, World, home},
};
use nova_desk::{Desk, Is};
use nova_model::{Act, ActId, Body, Item, Memory, Outcome, Row, ThingId};
use rusqlite::{Connection, OpenFlags};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub struct Book {
    pub rows: BTreeMap<Uuid, Row>,
    pub items: Vec<Item>,
    pub receipts: BTreeMap<ActId, Outcome>,
    /// When each act was done.
    at: BTreeMap<ActId, i64>,
    calls: Vec<String>,
    /// What its agents were told, also into a turn, in their own words and on one line each.
    pub heard: Vec<String>,
}

impl Book {
    pub fn read(host: &Host) -> Result<Self> {
        let db = Connection::open_with_flags(host.dir.path().join("nova.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(setup)?;
        let mut rows = BTreeMap::new();
        let mut items = vec![];
        let mut receipts = BTreeMap::new();
        let mut list = db.prepare("SELECT json FROM rows").map_err(setup)?;
        for row in list.query_map([], |r| r.get::<_, String>(0)).map_err(setup)? {
            let row: Row = serde_json::from_str(&row.map_err(setup)?).map_err(setup)?;
            if !matches!(row, Row::Gone(_)) {
                rows.insert(row.id().ok_or_else(|| issue("setup", "row without id"))?, row);
            }
        }
        let mut talk = db.prepare("SELECT json FROM items ORDER BY key").map_err(setup)?;
        for row in talk.query_map([], |r| r.get::<_, String>(0)).map_err(setup)? {
            items.push(serde_json::from_str(&row.map_err(setup)?).map_err(setup)?);
        }
        let mut at = BTreeMap::new();
        let mut acts = db.prepare("SELECT id, outcome, at FROM acts").map_err(setup)?;
        for row in acts.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?))).map_err(setup)? {
            let (id, outcome, when) = row.map_err(setup)?;
            at.insert(ActId(id), when);
            receipts.insert(ActId(id), serde_json::from_str(&outcome).map_err(setup)?);
        }
        let file = host.dir.path().join("turns");
        let log = if file.exists() { std::fs::read_to_string(file).map_err(setup)? } else { String::new() };
        let calls = log.lines().filter_map(|l| l.strip_prefix("say ").map(String::from)).collect();
        let told = |l: &str| l.strip_prefix("say ").or_else(|| l.strip_prefix("steer ")).map(String::from);
        let heard = log.lines().filter_map(told).collect();
        Ok(Self { rows, items, calls, heard, receipts, at })
    }

    pub fn talk(&self, thread: ThingId) -> Vec<(bool, String)> {
        self.items
            .iter()
            .filter(|i| i.thing == thread)
            .filter_map(|i| match &i.body {
                Body::Said(s) => Some((true, s.text.clone())),
                Body::Words { text, .. } => Some((false, text.clone())),
                _ => None,
            })
            .collect()
    }

    fn intents(&self, home: usize, steps: &[Step], thread: ThingId) -> Result<()> {
        let expected: Vec<_> =
            steps.iter().filter(|s| s.verb == Verb::Say && s.home == home).map(|s| s.words()).collect();
        let calls = &self.calls;
        if *calls != expected {
            let kind = if calls.len() > expected.len() { "doubled" } else { "lost" };
            return Err(issue(kind, format!("host {home} expected {expected:?}, agent got {calls:?}")));
        }
        let talk = self.talk(thread);
        let typed: Vec<_> = talk.iter().filter(|(user, _)| *user).map(|(_, t)| t.clone()).collect();
        let words: Vec<_> = talk.iter().filter(|(user, _)| !*user).map(|(_, t)| format!("say {t}")).collect();
        if typed != self.calls {
            return Err(issue("order", "calls did not follow the stored words"));
        }
        if words != self.calls {
            return Err(issue("reply", "the stored replies do not follow their prompts"));
        }
        Ok(())
    }
}

pub fn view(desk: &Desk, thread: ThingId) -> Vec<(bool, String)> {
    (0..desk.rows(thread))
        .filter_map(|at| match desk.row(thread, at)?.is {
            Is::Said(m) => Some((true, m.text.into())),
            Is::Words { text, .. } => Some((false, text.into())),
            _ => None,
        })
        .collect()
}

fn shared_memory(row: &Row) -> Option<&Memory> {
    match row {
        Row::Memory(m) if m.folder.is_none() && m.counts() => Some(m),
        _ => None,
    }
}

fn same_word(a: &Memory, b: &Memory) -> bool {
    a.folder == b.folder
        && a.text == b.text
        && a.changed == b.changed
        && a.made == b.made
        && a.came == b.came
        && a.learned == b.learned
}

/// Every non-shared row belongs to at most one host; every shared personal memory (including tombstones)
/// must exist on every owned host with the same last word (M5).
pub fn shared_memories(books: &[Book]) -> Result<()> {
    let mut owned = BTreeSet::new();
    let mut shared = BTreeSet::new();
    for book in books {
        for (&id, row) in &book.rows {
            if shared_memory(row).is_some() {
                shared.insert(id);
            } else if !owned.insert(id) {
                return Err(issue("route", "one row on two computers"));
            }
        }
    }
    for id in shared {
        let Some(first) = books[0].rows.get(&id).and_then(shared_memory) else {
            return Err(issue("stale", "host 0 is missing a shared personal memory"));
        };
        for (home, book) in books.iter().enumerate().skip(1) {
            let Some(other) = book.rows.get(&id).and_then(shared_memory) else {
                return Err(issue("stale", format!("host {home} is missing a shared personal memory")));
            };
            if !same_word(first, other) {
                return Err(issue("stale", format!("host {home} disagrees on a shared personal memory")));
            }
        }
    }
    Ok(())
}

fn presses_match(player: &Player, intended: &[(usize, Verb)], books: &[Book]) -> Result<()> {
    let pressed: Vec<_> = player.presses.iter().copied().filter(|(_, v)| *v != Verb::Know).collect();
    if pressed != intended {
        return Err(issue("press", format!("window {} expected {intended:?}, sent {:?}", player.who, player.presses)));
    }
    let has_shared = books.iter().any(|b| b.rows.values().any(|r| shared_memory(r).is_some()));
    for (_, act) in player.sent.values() {
        let Act::Know(it) = act else { continue };
        if player.who >= books.len() {
            return Err(issue("press", format!("window {} must not send Know", player.who)));
        }
        if !has_shared {
            return Err(issue("press", format!("window {} sent Know with no shared memory", player.who)));
        }
        if it.folder.is_some() || !it.counts() {
            return Err(issue("route", format!("window {} carried a non-personal memory", player.who)));
        }
    }
    Ok(())
}

fn saved_by_host(player: &mut Player) -> Result<BTreeMap<usize, BTreeMap<Uuid, Row>>> {
    player.desk.leave();
    player.flush("")?;
    let mut by_host = BTreeMap::new();
    let mut non_shared = BTreeSet::new();
    for (_, bytes) in player.saved.iter().filter(|(name, _)| name.starts_with("host-")) {
        let mut lines = bytes.split(|&b| b == b'\n');
        let first = lines.next().ok_or_else(|| issue("setup", "empty saved host snapshot"))?;
        let header: serde_json::Value = serde_json::from_slice(first).map_err(setup)?;
        let road = header["road"].as_str().ok_or_else(|| issue("setup", "saved host missing road"))?;
        let home = home(player.who, road).ok_or_else(|| issue("route", "unknown saved host"))?;
        let mut rows = BTreeMap::new();
        for line in lines {
            let row: Row = serde_json::from_slice(line).map_err(setup)?;
            let key = row.id().ok_or_else(|| issue("setup", "saved row without id"))?;
            if shared_memory(&row).is_none() && !non_shared.insert(key) {
                return Err(issue("route", "one row on two computers"));
            }
            if rows.insert(key, row).is_some() {
                return Err(issue("route", "duplicate row on one computer"));
            }
        }
        if by_host.insert(home, rows).is_some() {
            return Err(issue("route", "duplicate saved snapshot for one host"));
        }
    }
    Ok(by_host)
}

pub fn saved(player: &mut Player) -> Result<BTreeMap<Uuid, Row>> {
    let mut rows = BTreeMap::new();
    for (_, host_rows) in saved_by_host(player)? {
        for (key, row) in host_rows {
            rows.entry(key).or_insert(row);
        }
    }
    Ok(rows)
}

fn saved_matches(player: &mut Player, books: &[Book]) -> Result<()> {
    let by_host = saved_by_host(player)?;
    if by_host.len() != books.len()
        || books.iter().enumerate().any(|(home, book)| by_host.get(&home) != Some(&book.rows))
    {
        return Err(issue("stale", format!("window {} would reopen with different rows", player.who)));
    }
    Ok(())
}

fn memories_match(player: &Player, books: &[Book]) -> Result<()> {
    let who = player.who;
    let shown = player.desk.memories();
    for book in books {
        for row in book.rows.values() {
            let Row::Memory(m) = row else { continue };
            if m.gone() {
                if m.folder.is_some() {
                    return Err(issue("stale", format!("window {who} saw a tombstone for a project memory")));
                }
                if shown.iter().any(|s| s.id == m.id) {
                    return Err(issue("returned", format!("window {who} still shows a forgotten memory")));
                }
            } else if !shown.iter().any(|s| s.id == m.id && s.text == m.text) {
                return Err(issue("stale", format!("window {who} differs on what Nova remembers")));
            }
        }
    }
    for s in &shown {
        let live =
            books.iter().any(|b| matches!(b.rows.get(&s.id.0), Some(Row::Memory(m)) if !m.gone() && m.text == s.text));
        if !live {
            return Err(issue("returned", format!("window {who} shows a memory that is not live on any host")));
        }
    }
    Ok(())
}

pub async fn after(world: &mut World, steps: &[Step]) -> Result<()> {
    let books: Vec<Book> = world.hosts.iter().map(Book::read).collect::<Result<_>>()?;
    for (home, book) in books.iter().enumerate() {
        book.intents(home, steps, world.work[home].thread)?;
    }
    shared_memories(&books)?;
    for (who, player) in world.players.iter_mut().enumerate() {
        received(player, &books)?;
        let intended: Vec<_> = steps.iter().filter(|s| s.who == who).map(|s| (s.home, s.verb)).collect();
        presses_match(player, &intended, &books)?;
        for row in books.iter().flat_map(|b| b.rows.values()) {
            if let Row::Thing(t) = row
                && player.desk.thing(t.id) != Some(t)
            {
                return Err(issue("stale", format!("window {who} differs from the saved thread {}", t.name)));
            }
        }
        memories_match(player, &books)?;
        let home = 1 - who;
        let thread = world.work[home].thread;
        if !player.desk.around(thread).loaded || view(&player.desk, thread) != books[home].talk(thread) {
            return Err(issue("hole", format!("window {who} differs from the talk on host {home}")));
        }
        saved_matches(player, &books)?;
    }
    reminders(&world.players, &books)?;
    for (home, host) in world.hosts.iter().enumerate() {
        let thread = world.work[home].thread;
        let cold = host.cold(thread).await?;
        if cold.view(thread) != books[home].talk(thread) {
            return Err(issue("hole", format!("a fresh window differs from the talk on host {home}")));
        }
    }
    Ok(())
}

pub fn saved_reply(host: &Host, id: ActId, outcome: &Outcome) -> Result<()> {
    let db = Connection::open_with_flags(host.dir.path().join("nova.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(setup)?;
    let json: String = db
        .query_row("SELECT outcome FROM acts WHERE id = ?1", [id.0], |r| r.get(0))
        .map_err(|_| issue("lost", "draft reply has no receipt in the store"))?;
    if serde_json::from_str::<Outcome>(&json).map_err(setup)? != *outcome {
        return Err(issue("lost", "draft reply differs from the stored receipt"));
    }
    Ok(())
}

pub fn received(player: &Player, books: &[Book]) -> Result<()> {
    let who = player.who;
    if !player.here() {
        return Err(issue("wait", format!("window {who} still away after five seconds")));
    }
    receipts(player, books)
}

/// Each press that was on its way when the engine ended, and what came of it.
pub fn over_a_new_start(player: &Player, books: &[Book]) -> Result<()> {
    for (id, (home, act)) in player.sent.iter().filter(|it| player.cut_off.contains(it.0)) {
        let (verb, outcome) = (Verb::act(act), player.done.get(id));
        if outcome.is_none() || outcome != books[*home].receipts.get(id) {
            return Err(issue("answer", format!("no receipt after the new start for {verb:?}")));
        }
        let late = outcome != Some(&Outcome::Ok);
        after_start(&books[*home], act, late).map_err(|why| issue("answer", format!("{verb:?}: {why}")))?;
    }
    Ok(())
}

pub fn receipts(player: &Player, books: &[Book]) -> Result<()> {
    over_a_new_start(player, books)?;
    let who = player.who;
    for (id, (home, act)) in &player.sent {
        if player.cut_off.contains(id) {
            continue;
        }
        if let Act::Know(it) = act {
            let book = &books[*home];
            // Said yes to or not: it has this word there, or a later one.
            if !matches!(book.rows.get(&it.id.0), Some(Row::Memory(stored)) if !it.after(stored)) {
                return Err(issue("stale", format!("host {home} fell behind a memory carried by window {who}")));
            }
            // The next window carries it under another id: `Desk::carry` sees what is lacking, no save does.
            let refused = matches!(book.receipts.get(id), Some(Outcome::No(_)));
            if player.at_close.contains(id) && !player.done.contains_key(id) && !refused {
                continue;
            }
        }
        // Reopened without a line there, the window gives it to a computer it reaches and carries it on from there.
        if let Act::Remember { id: note, text, folder: None, .. } = act
            && player.at_close.contains(id)
            && !player.done.contains_key(id)
            && !books[*home].receipts.contains_key(id)
        {
            let carried = player.sent.iter().any(|(next, (_, act))| {
                matches!(act, Act::Know(it) if it.id == *note && it.text == *text)
                    && player.done.get(next) == Some(&Outcome::Ok)
            });
            if carried && matches!(books[*home].rows.get(&note.0), Some(Row::Memory(it)) if it.text == *text) {
                continue;
            }
            return Err(issue("lost", format!("what window {who} learned before it closed is not on host {home}")));
        }
        if let Act::Draft(d) = act {
            let book = &books[*home];
            let stored = book.receipts.get(id);
            if player.retired.contains(id) && stored.is_none() && player.done.get(id) == Some(&Outcome::Ok) {
                continue;
            }
            if player.at_close.contains(id) && !player.done.contains_key(id) {
                // A replacement is a different save of the same words, never a different press.
                let replaced = || {
                    player.sent.iter().any(|(next, (h, a))| {
                        h == home
                            && player.done.get(next) == Some(&Outcome::Ok)
                            && book.receipts.get(next) == Some(&Outcome::Ok)
                            && matches!(a, Act::Draft(n) if n.thing==d.thing && n.draft==d.draft && n.text==d.text)
                    })
                };
                if matches!(book.rows.get(&d.draft.0),Some(Row::Draft(r)) if r.thing==d.thing && r.text==d.text)
                    && player.desk.paper(d.thing).text == d.text
                    && (stored == Some(&Outcome::Ok) || (stored.is_none() && replaced()))
                {
                    continue;
                }
                return Err(issue("draft", format!("window {who} cannot prove the save made at close")));
            }
        }
        if books[*home].receipts.get(id) != Some(&Outcome::Ok) {
            return Err(issue("lost", format!("no receipt on host {home} for {:?} of window {who}", Verb::act(act))));
        }
        if player.done.get(id) != Some(&Outcome::Ok) {
            return Err(issue("wait", format!("window {who} has no answer after five seconds")));
        }
    }
    Ok(())
}

/// A question is put off to a time, and only who did that takes it back. On the host stands what was pressed last.
pub fn reminders(players: &[Player], books: &[Book]) -> Result<()> {
    let mut last = BTreeMap::new();
    for player in players {
        let mut put_off = std::collections::BTreeSet::new();
        let mut all = vec![];
        for (id, (home, act)) in &player.sent {
            if let Act::Later { thing, until } = act {
                all.push((id, home, thing, until));
            }
        }
        // Two names of one millisecond are in no order, and nothing is taken back before it is there.
        all.sort_by_key(|(id, .., until)| (id.0.as_u128() >> 80, until.is_none()));
        for (id, home, thing, until) in all {
            if until.is_some() {
                put_off.insert(thing.0);
            } else if !put_off.contains(&thing.0) {
                return Err(issue("answer", "a question was put off without a time"));
            }
            let at = books[*home].at.get(id).ok_or_else(|| issue("lost", "a reminder has no receipt"))?;
            let one = last.entry((*home, thing.0)).or_insert((*at, until.is_none(), *until));
            *one = (*one).max((*at, until.is_none(), *until));
        }
    }
    for ((home, thing), (.., until)) in last {
        if !matches!(books[home].rows.get(&thing), Some(Row::Thing(t)) if t.times.later == until) {
            return Err(issue("answer", "the host did not keep the requested reminder time"));
        }
    }
    Ok(())
}

pub fn rooms_match(player: &mut Player, books: &[Book], page: ThingId) -> Result<()> {
    let who = player.who;
    shared_memories(books)?;
    if !books.iter().any(|b| b.rows.contains_key(&page.0)) && player.desk.thing(page).is_some() {
        return Err(issue("returned", format!("window {who} shows the deleted page")));
    }
    for row in books.iter().flat_map(|b| b.rows.values()) {
        match row {
            Row::Thing(t) if player.desk.thing(t.id) != Some(t) => {
                let reason = if t.name.starts_with("Writer ") { "writers" } else { "stale" };
                return Err(issue(reason, format!("window {who} disagrees with the host on {}", t.name)));
            }
            Row::Plan(p) if player.desk.plan(p.thing) != (!p.blank()).then_some(p) => {
                return Err(issue("stale", format!("window {who} differs on the plan")));
            }
            Row::Errand(e) if player.desk.errand(e.id) != Some(e) => {
                return Err(issue("stale", format!("window {who} differs on the errand")));
            }
            Row::Routine(r) if player.desk.routine(r.id) != Some(r) => {
                return Err(issue("stale", format!("window {who} differs on the routine {}", r.what)));
            }
            Row::Room(r) if player.desk.room(r.thing) != Some(r) => {
                return Err(issue("stale", format!("window {who} differs on who is in the room")));
            }
            _ => {}
        }
    }
    memories_match(player, books)?;
    saved_matches(player, books)
}

pub async fn company(world: &mut World, steps: &[Step], room: ThingId) -> Result<()> {
    use crate::{
        tab,
        world::{GUEST, PHONE},
    };
    world.guest_seen.check()?;
    if steps.iter().any(|s| s.verb == Verb::RoomName)
        && world.guest_seen.public.load(std::sync::atomic::Ordering::Relaxed) == 0
    {
        return Err(issue("lost", "the guest did not get the shared name"));
    }
    let books: Vec<Book> = world.hosts.iter().map(Book::read).collect::<Result<_>>()?;
    let talk = books[0].talk(room);
    let mut typed: Vec<_> = talk.iter().filter(|(user, _)| *user).map(|(_, t)| t.clone()).collect();
    let mut wanted: Vec<_> =
        steps.iter().filter(|s| matches!(s.verb, Verb::Say | Verb::PhoneSend)).map(|s| s.words()).collect();
    // Different people write concurrently. The engine orders their messages. Each press has a unique word.
    typed.sort();
    wanted.sort();
    if typed != wanted {
        let reason = if typed.len() > wanted.len() { "doubled" } else { "lost" };
        return Err(issue(reason, format!("room expected {wanted:?}, got {typed:?}")));
    }
    shared_memories(&books)?;
    for (who, player) in world.players.iter_mut().enumerate() {
        received(player, &books)?;
        let intended: Vec<_> = steps
            .iter()
            .filter(|s| s.who == who)
            .map(|s| (s.home, if s.verb == Verb::PhoneSend { Verb::Say } else { s.verb }))
            .collect();
        presses_match(player, &intended, &books)?;
        if !player.desk.around(room).loaded || view(&player.desk, room) != talk {
            return Err(issue("hole", format!("window {who} differs from the room on host 0")));
        }
        if who == PHONE {
            let (screen, _) = tab::whole_with_saved(&player.desk, &mut vec![]);
            let lines: Vec<_> = screen["rows"]
                .as_array()
                .ok_or_else(|| issue("hole", "phone has no rows"))?
                .iter()
                .filter_map(|row| row["text"].as_str())
                .collect();
            if screen["current"] != serde_json::json!(room)
                || screen["reach"] != "Here"
                || !lines.iter().copied().eq(talk.iter().map(|(_, t)| t.as_str()))
            {
                return Err(issue("hole", "the phone page differs from the room on host 0"));
            }
            rooms_match(player, &books[..1], world.work[0].page)?;
        } else if who != GUEST {
            rooms_match(player, &books, world.work[0].page)?;
        }
    }
    let cold = world.hosts[0].cold(room).await?;
    if cold.view(room) != talk {
        return Err(issue("hole", "the new window differs from the room on host 0"));
    }
    Ok(())
}

pub fn authors(world: &World, steps: &[Step], room: ThingId) -> Result<()> {
    use crate::world::{GUEST, PHONE};
    let desk = &world.players[PHONE].desk;
    let mut page = crate::tab::view(desk);
    let rows = page["rows"].as_array_mut().ok_or_else(|| issue("hole", "no messages on the phone"))?;
    for step in steps.iter().filter(|s| matches!(s.verb, Verb::Say | Verb::PhoneSend)) {
        let words = step.words();
        let mine = step.who != GUEST;
        let by = (0..desk.rows(room)).find_map(|n| match desk.row(room, n)?.is {
            Is::Said(m) if m.text == words => Some(m.by),
            _ => None,
        });
        match by {
            Some(nova_model::Who::Me) if mine => {}
            Some(nova_model::Who::Person(person)) if !mine && person.id == crate::guest::VISITOR => {}
            _ => return Err(issue("speaker", format!("the desk disagrees about who said {words}"))),
        }
        let line = rows.iter_mut().find(|row| row["text"] == words).ok_or_else(|| issue("hole", "missing on phone"))?;
        if world.fault == "author" {
            line["by"] = serde_json::json!("another");
        }
        if (line["by"] == "you") != mine {
            let who = if mine { "owner" } else { "guest" };
            return Err(issue("author", format!("desk says {who}, phone says {} for {words}", line["by"])));
        }
    }
    Ok(())
}

/// What a person wants of a press that was on its way when the engine ended. All that was at work there goes on by itself, so
/// the press is still for it: it holds once, or it came too late and then nothing of it happened. `late`: it was refused.
/// That a refusal was shown is seen where it comes in.
fn after_start(book: &Book, act: &Act, late: bool) -> std::result::Result<(), &'static str> {
    use nova_model::{Answer, AskKind, AskState, CallState, Mark, Sent, Why};
    let is = |it: bool, why| if it { Ok(()) } else { Err(why) };
    let ends = |thing: ThingId| -> Vec<&Why> {
        let of = |i: &'_ &Item| i.thing == thing;
        book.items
            .iter()
            .filter(of)
            .filter_map(|i| if let Body::Ended(it) = &i.body { Some(&it.why) } else { None })
            .collect()
    };
    let mark = |thing: ThingId| match book.rows.get(&thing.0) {
        Some(Row::Thing(t)) => Some(t.mark),
        _ => None,
    };
    let said = |item: nova_model::ItemId| {
        book.items.iter().find_map(|i| match &i.body {
            Body::Said(it) if i.id == item => {
                // Nova may write a line of its own below it. "Later 8" is not "Later 80".
                let whole = |rest: &str| !rest.starts_with(|c: char| c.is_ascii_digit());
                let has = |l: &&String| l.split(&it.text).skip(1).any(whole);
                Some((it.sent, book.heard.iter().filter(has).count()))
            }
            _ => None,
        })
    };
    match act {
        // The question stands there again, and its agent hears the answer once, with what it was at.
        Act::Answer { ask, answer } => {
            is(!late, "the question stood there again and its answer was refused")?;
            let asked = book.items.iter().find_map(|i| match &i.body {
                Body::Ask(it) if it.id == *ask => Some((i.thing, it)),
                _ => None,
            });
            let Some((thing, asked)) = asked else { return Err("the question is gone") };
            is(asked.state == AskState::Answered(answer.clone()), "the answer does not stand at its question")?;
            let words = match (answer, &asked.kind) {
                (Answer::Words(words), _) => words.clone(),
                (Answer::Picked(picked), AskKind::Choice { options, .. }) => {
                    let label = |at: &u32| options.get(*at as usize).map(|it| it.label.clone());
                    picked.iter().filter_map(label).collect::<Vec<_>>().join(", ")
                }
                _ => return Err("an answer of another kind"),
            };
            let (question, line) = (format!("You asked: {} /", asked.text), format!(" My answer: {words}"));
            let heard: Vec<_> = book.heard.iter().filter(|it| it.contains(&question)).collect();
            is(heard.len() == 1 && heard[0].contains(&format!("{question}{line}")), "its agent did not hear it once")?;
            is(heard[0].contains("Nova ended in the middle of this, and it goes on."), "nobody told it to go on")?;
            is(ends(thing) == [&Why::CutOff, &Why::Done], "its session did not go on once, and to its end")
        }
        // The question waits as it did, and nobody begins anything for it.
        Act::Later { thing, .. } => {
            let open = book.items.iter().filter(|i| i.thing == *thing);
            let open = open.filter(|i| matches!(&i.body, Body::Ask(it) if it.state == AskState::Open)).count();
            is(!late && open == 1, "the question does not wait any more")?;
            is(mark(*thing) == Some(Mark::Asks) && ends(*thing) == [&Why::CutOff], "its session does not wait for it")
        }
        // For the work that went on. When that was over before, nothing is there to be stopped.
        act if let Some((thing, false)) = act.halts() => match &ends(thing)[..] {
            [Why::CutOff, Why::Stopped] => {
                is(!late, "it is stopped, and the press was refused")?;
                is(mark(thing) == Some(Mark::Seen), "it is stopped, and its row still asks for the person")
            }
            [Why::CutOff, Why::Done] => is(late, "it was through, and the press went through too"),
            _ => Err("what went on is not stopped"),
        },
        // No command outlives the engine.
        Act::StopCall { thing, call } => {
            let over = |i: &Item| matches!(&i.body, Body::Call(c) if c.behind && c.state == CallState::CutOff);
            let over = book.items.iter().any(|i| i.thing == *thing && i.id == *call && over(i));
            is(late && over, "no proof of a command that is over")
        }
        // Either it is back and nobody ever hears it, or its agent has it.
        Act::TakeBack { item } => match said(*item) {
            Some((Sent::TakenBack, 0)) => is(!late, "it is back, and the press was refused"),
            Some((Sent::Taken, 1)) => is(late, "its agent has it, and the press went through"),
            _ => Err("it is neither taken back nor heard once"),
        },
        // Sooner or not, its agent hears it once.
        Act::SendNow { item } => is(said(*item) == Some((Sent::Taken, 1)), "its agent did not hear it once"),
        _ => Err("not one of those that may be on their way"),
    }
}
