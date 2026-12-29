//! A tool on one computer, used from a second and turned off from a third.
//! The only server is the host's local stdio fixture in the temporary world.
mod away;
use crate::{
    Result,
    check::{self, Book},
    clock_beside, company, guest, issue, play, pocket, setup,
    world::{GUEST, Paired, World},
};
use nova_desk::{Added, View};
use nova_model::{
    Act, Body, Kind, Pick, Row, Server, ServerId, ThingId, WorkspaceId,
    servers::{DoServer, May, Works},
};
use serde_json::json;
use std::{path::Path, process::ExitCode};

pub fn fixture(args: Vec<String>) -> ExitCode {
    // The built-in fixture also has mail and HTTP modes. Only allow a scratch
    // path, no options or TOKEN, even if run on its own from a terminal.
    let [_, folder] = args.as_slice() else { return ExitCode::from(2) };
    let Ok(folder) = nova_model::files::real(folder) else { return ExitCode::from(2) };
    let Ok(root) = nova_model::files::real(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target")) else {
        return ExitCode::from(2);
    };
    if folder.parent().and_then(Path::parent) != Some(&root)
        || !folder.ends_with(guest::PRIVATE)
        || std::env::var_os("TOKEN").is_some()
        || (folder.join("members").exists() && std::env::var("NOVA_SHOP_KEY").ok().as_ref() != Some(&away::label()))
    {
        return ExitCode::from(2);
    }
    nova_host::program(args.into_iter())
}

fn server(book: &Book) -> Result<Option<&Server>> {
    let mut rows = book.rows.values().filter_map(|r| if let Row::Server(s) = r { Some(s) } else { None });
    let found = rows.next();
    if rows.next().is_some() {
        return Err(issue("doubled", "one paste made two servers"));
    }
    Ok(found)
}

#[derive(Copy, Clone, Default)]
struct Setting {
    off_here: bool,
    off_all: bool,
    more: bool,
    removed: bool,
}

impl Setting {
    fn check(self, world: &mut World, id: ServerId) -> Result<()> {
        world.guest_seen.check()?;
        let books = world.hosts.iter().map(Book::read).collect::<Result<Vec<_>>>()?;
        let setting = server(&books[0])?;
        for b in &books[1..] {
            if server(b)?.is_some() {
                return Err(issue("route", "a tool moved to a different engine"));
            }
        }
        for p in &mut world.players {
            check::received(p, &books)?;
            let saved = check::saved(p)?;
            let expected = if p.who == GUEST { None } else { setting };
            let from_disk = saved.values().filter_map(|row| if let Row::Server(s) = row { Some(s) } else { None });
            if p.desk.server(id) != expected || !p.desk.servers().into_iter().eq(expected) || !from_disk.eq(expected) {
                return Err(issue("stale", format!("window {} has different tools live or saved", p.who)));
            }
        }
        if self.removed {
            if setting.is_some() {
                return Err(issue("returned", "the tool came back after removal"));
            }
            return Ok(());
        }
        let s = setting.ok_or_else(|| issue("lost", "the tool disappeared"))?;
        let expected: Vec<_> = self.off_here.then_some(world.work[0].project).into_iter().collect();
        if s.id != id
            || s.name != "shelf"
            || s.on == self.off_all
            || !s.keys.is_empty()
            || s.mail.is_some()
            || s.works != Works::Yes
        {
            return Err(issue("server", "the stored tool is no longer the one that was added"));
        }
        if s.not_in != expected {
            return Err(issue("server", "project switch differs from the press"));
        }
        let mut tools = vec!["find", "buy", "key"];
        if self.more {
            tools.push("gift");
        }
        if !s.tools.iter().map(|t| t.name.as_str()).eq(tools) {
            return Err(issue(
                "server",
                if self.more { "the new tool is missing after refresh" } else { "wrong initial tools" },
            ));
        }
        Ok(())
    }
}

// A separate process takes real time. Return to the private clock before
// cutting the road or starting the five-second comparison.
async fn wait(world: &mut World, why: &str, ready: impl Fn(&Book) -> bool) -> Result<()> {
    crate::real_time(true);
    let result = world.prepare(10_000, why, |w| Book::read(&w.hosts[0]).is_ok_and(|b| ready(&b))).await;
    crate::real_time(false);
    result?;
    world.pass(5_000).await
}

async fn add(world: &mut World, at: &Path) -> Result<ServerId> {
    let command = std::env::current_exe().map_err(setup)?;
    let text = json!({"mcpServers":{"shelf":{"command":command,"args":["pretend-server",at]}}}).to_string();
    let owner = &mut world.players[0];
    owner.desk.add_server(&text, false);
    owner.flush("")?;
    wait(
        world,
        "the local server did not finish listing tools",
        |b| matches!(server(b),Ok(Some(s)) if s.works!=Works::Trying),
    )
    .await?;
    let Some(Added::There(ids)) = &world.players[0].desk.added else {
        return Err(issue("server", "the desk did not get its add reply"));
    };
    let [id] = ids.as_slice() else { return Err(issue("server", "one paste did not identify one server")) };
    let id = *id;
    writes(world, 0).await?;
    Ok(id)
}

/// Agents may buy there. Before that they only look.
async fn writes(world: &mut World, player: usize) -> Result<()> {
    let desk = &mut world.players[player].desk;
    let all: Vec<_> = desk.servers().iter().filter(|it| !it.writes).map(|it| it.id).collect();
    all.into_iter().for_each(|id| desk.do_server(DoServer::May { id, may: May::Agents }));
    world.players[player].flush("")?;
    world.pass(1000).await
}

async fn change(world: &mut World, action: DoServer) -> Result<()> {
    let refresh = matches!(action, DoServer::Try { .. } | DoServer::Switch { on: true, .. });
    let p = &mut world.players[2];
    let before = p.desk.server(action.id()).ok_or_else(|| issue("lost", "no tool to change"))?.rev;
    let sent = p.sent.len();
    if !refresh {
        world.net.cut();
    }
    p.desk.do_server(action.clone());
    p.flush("")?;
    if p.sent.len() != sent + 1 || !p.sent.values().any(|(h, a)| *h == 0 && matches!(a,Act::Server(x) if *x==action)) {
        return Err(issue("press", "the remote change did not reach the right engine exactly once"));
    }
    if refresh {
        wait(
            world,
            "the refresh did not finish",
            |b| matches!(server(b),Ok(Some(s)) if s.rev>before && s.works!=Works::Trying),
        )
        .await
    } else {
        world.pass(80).await?;
        world.restore();
        world.pass(5_000).await
    }
}

async fn ask(world: &mut World, t: ThingId, words: &str, answer: &str) -> Result<()> {
    let old = Book::read(&world.hosts[0])?;
    let mut talk = old.talk(t);
    let ends = |book: &Book| book.items.iter().filter(|i| i.thing == t && matches!(i.body, Body::Ended(_))).count();
    let count = ends(&old);
    let p = &mut world.players[1];
    p.desk.go(View::Thing(t));
    pocket::write(p, t, words)?;
    wait(world, "the tool turn did not end", |b| ends(b) > count).await?;
    talk.extend([(true, words.into()), (false, answer.into())]);
    if Book::read(&world.hosts[0])?.talk(t) != talk || check::view(&world.players[1].desk, t) != talk {
        return Err(issue("server", "the remote answer differs from the tools allowed here"));
    }
    Ok(())
}

async fn thread(world: &mut World, workspace: WorkspaceId) -> Result<ThingId> {
    let owner = &mut world.players[0];
    let pick = Some(Pick { agent: "pretend".into(), model: Some("fine".into()), effort: None });
    let t = play::make(&mut owner.desk, workspace, Kind::Thread { pick }, "Check stock");
    owner.flush("")?;
    world.pass(1_000).await?;
    Ok(t)
}

async fn list(world: &mut World, state: Setting) -> Result<()> {
    let work = world.work[0];
    for workspace in [work.project, work.other] {
        let t = thread(world, workspace).await?;
        let answer = if state.removed || state.off_all || (state.off_here && workspace == work.project) {
            "Servers: "
        } else if state.more {
            "Servers: shelf (find, buy, key, gift)"
        } else {
            "Servers: shelf (find, buy, key)"
        };
        ask(world, t, "servers", answer).await?;
    }
    Ok(())
}

fn once(folder: &Path) -> Result<()> {
    let log = std::fs::read_to_string(folder.join("log")).map_err(setup)?;
    let calls = log.lines().filter(|s| s.starts_with("call ")).collect::<Vec<_>>();
    if calls != [r#"call find {"what":"tea"}"#] {
        return Err(issue("doubled", format!("expected one lookup, saw {}", calls.len())));
    }
    Ok(())
}

async fn visit(world: &mut World, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    if matches!(case, "remote" | "copied" | "charged" | "queue") {
        return away::visit(world, case, actions, tell).await;
    }
    company::room(world, "clean").await?;
    let folder = world.hosts[0].dir.path().join(guest::PRIVATE);
    std::fs::create_dir(&folder).map_err(setup)?;
    let id = add(world, &folder).await?;
    let mut state = Setting::default();
    state.check(world, id)?;
    let project = world.work[0].project;
    let t = thread(world, project).await?;
    for _ in 0..if case == "twice" { 2 } else { 1 } {
        ask(world, t, r#"use shelf find {"what":"tea"}"#, "find: tea").await?;
    }
    once(&folder)?;
    let refresh = matches!(case, "restock" | "old");
    if actions.contains(&1) {
        if refresh {
            if case != "old" {
                std::fs::write(folder.join("behave"), "more").map_err(setup)?;
            }
            change(world, DoServer::Try { id }).await?;
            state.more = true;
        } else {
            change(world, DoServer::SwitchIn { id, workspace: project, on: case == "lefton" }).await?;
            state.off_here = true;
        }
        state.check(world, id)?;
    }
    if actions.contains(&2) {
        if refresh {
            change(world, DoServer::Switch { id, on: false }).await?;
            state.off_all = true;
            state.check(world, id)?;
            list(world, state).await?;
        }
        world.hosts[0].restart(0).await?;
        world.pass(5_000).await?;
        state.check(world, id)?;
    }
    list(world, state).await?;
    if actions.contains(&3) {
        if refresh {
            change(world, DoServer::Switch { id, on: true }).await?;
            state.off_all = false;
        } else {
            change(world, DoServer::Drop { id }).await?;
            state.removed = true;
            state.check(world, id)?;
            world.hosts[0].restart(0).await?;
            world.pass(5_000).await?;
        }
        state.check(world, id)?;
        list(world, state).await?;
    }
    once(&folder)?;
    state.check(world, id)?;
    if tell && actions.len() == 4 {
        if refresh {
            println!("3 tools became 4, none while off, 4 in the other project after restart");
        } else {
            println!("1 lookup, 1 project off, 1 still on, 0 servers after removal");
        }
    }
    Ok(())
}

pub fn run(paired: &Paired, seed: u64, case: &str, actions: &[usize], tell: bool) -> Result<()> {
    if !actions.contains(&0) {
        return Ok(());
    }
    clock_beside(async {
        let mut world = World::open(paired, seed, play::clear(), true).await?;
        let result = visit(&mut world, case, actions, tell).await;
        world.close().await;
        result
    })
}
