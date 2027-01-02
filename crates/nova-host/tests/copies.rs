//! Helpers that have the project for themselves: the real engine, real git, and an agent that really writes files.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::{
    changes::{AskChanges, Became, GotChanges, Span},
    *,
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

const PAY: &str = "export function pay(cart) {\n  return charge(cart.total)\n}\n";

struct Shop {
    host: Engine,
    w: Window,
    home: ThingId,
    room: tempfile::TempDir,
}

impl Shop {
    /// A project with one commit, something that is in none, and something that git leaves out.
    async fn open() -> Self {
        Self::on(tempfile::tempdir().unwrap()).await
    }

    async fn on(room: tempfile::TempDir) -> Self {
        let host = Engine::start(&room.path().join("nova"));
        let w = Window::open(&room.path().join("nova"));
        let mut it = Self { host, w, home: ThingId::new(), room };
        fs::create_dir(it.at("")).unwrap();
        it.git(&["init", "-q", "-b", "main"]);
        it.git(&["config", "user.name", "Kim"]);
        it.git(&["config", "user.email", "kim@example.com"]);
        fs::write(it.at("pay.ts"), PAY).unwrap();
        fs::write(it.at(".gitignore"), ".env\nbuilt/\n").unwrap();
        it.git(&["add", "-A"]);
        it.git(&["commit", "-qm", "First"]);
        fs::write(it.at("half.md"), "a thought\n").unwrap();
        fs::write(it.at(".env"), "KEY=1\n").unwrap();
        let (workspace, folder) = (WorkspaceId::new(), Some(it.at("").display().to_string()));
        it.w.ok(Act::MakeWorkspace { id: workspace, name: "Shop".into(), folder }).await;
        let kind = Kind::Thread { pick: Some(pick("fine")) };
        it.w.ok(Act::Make { id: it.home, workspace, kind, name: Some("Home".into()) }).await;
        it.w.look_at(it.home).await;
        it
    }

    fn at(&self, path: &str) -> PathBuf {
        self.room.path().join("shop").join(path)
    }

    /// Where the copy of a thread lies.
    fn copy(&self, of: ThingId) -> PathBuf {
        self.room.path().join("nova/copies").join(of.to_string())
    }

    fn pay(&self) -> String {
        fs::read_to_string(self.at("pay.ts")).unwrap()
    }

    fn git(&self, args: &[&str]) -> String {
        let said = Command::new("git").args(args).current_dir(self.at("")).output().unwrap();
        assert!(said.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&said.stderr));
        String::from_utf8_lossy(&said.stdout).into_owned()
    }

    async fn named(&mut self, name: &str) -> ThingId {
        self.w.until("a helper", |w| w.things.values().any(|it| it.name == name)).await;
        let id = self.w.things.values().find(|it| it.name == name).unwrap().id;
        self.w.look_at(id).await;
        id
    }
}

fn tool(name: &str, given: Value) -> String {
    format!("tool {name} {given}")
}

fn helper(name: &str, words: &str) -> String {
    tool("start", json!({"name": name, "words": words, "copy": true}))
}

/// What the project calls now, for the one line that everybody wants.
fn charges(what: &str) -> String {
    PAY.replace("charge(cart.total)", what)
}

#[tokio::test]
async fn three_helpers_write_the_same_line_at_once_and_each_result_is_whole() {
    let mut shop = Shop::open().await;
    let all = ["One", "Two", "Three"];
    let start = all.map(|name| helper(name, &format!("sleep 200\nedit pay.ts charge(cart.total) => {name}(cart)")));
    shop.w.say(shop.home, &start.join("\n")).await;
    for name in all {
        let id = shop.named(name).await;
        shop.w.ended(id, 1).await;
        let there = fs::read_to_string(shop.copy(id).join("pay.ts")).unwrap_or_default();
        assert_eq!(there, charges(&format!("{name}(cart)")), "{name}");
        assert_eq!(
            fs::read_to_string(shop.copy(id).join("half.md")).unwrap(),
            "a thought\n",
            "in no commit, and there"
        );
        assert!(!shop.copy(id).join(".env").exists());
    }
    assert_eq!(shop.pay(), PAY, "nobody took anything yet");
    assert_eq!(shop.git(&["branch", "--list"]).lines().count(), 1, "nothing new among the branches");
}

/// Where each really ran, also when its copy is long gone and after the engine was killed.
#[tokio::test]
async fn one_in_a_copy_and_one_in_the_project_each_say_in_which_folder_they_ran() {
    let mut shop = Shop::open().await;
    let start = [helper("One", "say ready"), tool("start", json!({"name": "Two", "words": "say ready"}))];
    shop.w.say(shop.home, &start.join("\n")).await;
    let ids = [shop.named("One").await, shop.named("Two").await];
    for id in ids {
        shop.w.ended(id, 1).await;
    }
    shop.only(0).await;
    shop.kill().await;
    for (id, folder) in ids.into_iter().zip([shop.copy(ids[0]), shop.at("")]) {
        let ran = &shop.w.thing(id).ran;
        assert_eq!(ran.len(), 1, "{ran:?}");
        let lies = if id == ids[0] { Lies::Copy } else { Lies::Project };
        assert_eq!((ran[0].lies, ran[0].rights), (Some(lies), Some(Rights::All)));
        assert_eq!(
            PathBuf::from(&ran[0].folder).components().collect::<PathBuf>(),
            folder.components().collect::<PathBuf>()
        );
    }
}

impl Shop {
    fn copied(&self, of: ThingId) -> &Copied {
        self.w.thing(of).copy.as_ref().unwrap()
    }

    async fn until(&mut self, of: ThingId, what: &str, is: impl Fn(&Copied) -> bool) {
        self.w.until(what, |w| w.things.get(&of).and_then(|it| it.copy.as_deref()).is_some_and(&is)).await;
    }

    /// A helper that changes the line to this, and has come to rest with something to take over.
    async fn helps(&mut self, name: &str, words: &str) -> ThingId {
        self.w.say(self.home, &helper(name, words)).await;
        let id = self.named(name).await;
        self.w.ended(id, 1).await;
        self.until(id, "what it changed", |it| it.counted > 0).await;
        id
    }

    async fn presses(&mut self, thing: ThingId, take: bool) {
        self.w.ok(Act::Copy { thing, take }).await;
    }

    /// The disk has no more copies than these, and git knows no others.
    async fn only(&mut self, left: usize) {
        for _ in 0..200 {
            let folders = fs::read_dir(self.room.path().join("nova/copies")).map_or(0, Iterator::count);
            if folders == left && self.git(&["worktree", "list"]).lines().count() == left + 1 {
                return;
            }
            self.w.wait(25).await;
        }
        panic!("{:?}\n{}", fs::read_dir(self.room.path().join("nova/copies")), self.git(&["worktree", "list"]));
    }

    /// What its agent does when it hears of a clash.
    fn settles(&self, result: &str) {
        let file = self.room.path().join("settled");
        fs::write(&file, result).unwrap();
        fs::write(self.room.path().join("nova/settles"), format!("sleep 400\nedit pay.ts <= {}", file.display()))
            .unwrap();
    }

    async fn kill(&mut self) {
        let starts = self.w.starts.len();
        self.host.kill_and_start();
        self.w.until("the engine again", |w| w.starts.len() > starts).await;
    }
}

/// Another agent can check how a session ran. It is what the engine wrote down, also after the person let agents do less.
#[tokio::test]
async fn an_agent_finds_out_how_one_ran() {
    let mut shop = Shop::open().await;
    shop.w.say(shop.home, &helper("Prices", "say ready")).await;
    let id = shop.named("Prices").await;
    shop.w.ended(id, 1).await;
    // What came of it is told to who started it, in a turn of its own.
    shop.w.ended(shop.home, 2).await;
    shop.only(0).await;
    let (copy, host) = (shop.copy(id), shop.w.thing(id).ran[0].host.name.clone());
    shop.w.ok(Act::Rights(Rights::Reads)).await;
    let mut asks = async |words: &str| {
        let ends = shop.w.ends(shop.home).len();
        shop.w.say(shop.home, &tool("find", json!({"words": words}))).await;
        shop.w.ended(shop.home, ends + 1).await;
        shop.w.words(shop.home).last().unwrap().to_string()
    };
    let said = asks("Prices").await;
    let part = said.split("\n\n").find(|it| it.starts_with("How ")).unwrap_or_else(|| panic!("{said}"));
    for is in [
        &*host,
        std::env::consts::OS,
        "pretend fine",
        "in a separate copy",
        &copy.display().to_string(),
        "runs without asking",
    ] {
        // Windows takes both strokes in a path, and the one of this test is put together with both.
        assert!(part.replace('\\', "/").contains(&is.replace('\\', "/")), "{is}: {part}");
    }
    assert!(!asks("ready").await.contains("How "), "only when one is meant");

    // Another one here, that only watches.
    let start = json!({"name": "Watch", "words": "say seen", "follows": "DESKTOP"});
    shop.w.say(shop.home, &tool("start", start)).await;
    let id = shop.named("Watch").await;
    shop.w.ended(id, 1).await;
    assert_eq!(shop.w.thing(id).follows.as_deref(), Some("DESKTOP"));
}

fn one(name: &str) -> String {
    format!("edit pay.ts charge(cart.total) => {name}(cart)")
}

#[tokio::test]
#[cfg(unix)]
async fn handover_waits_while_git_merges_a_helpers_copy() {
    use std::os::unix::fs::PermissionsExt;
    let mut shop = Shop::open().await;
    let one = shop.helps("One", "edit pay.ts charge(cart.total) => once(cart)").await;
    // Start just with the saved copy, so there is no worker for either thread. The main session has heard of it by then: cut
    // off in that turn it would go on after the start, and its end waits for the same git.
    shop.w.ended(shop.home, 2).await;
    shop.host.kill();
    let home = shop.room.path().join("nova");
    let git = shop.room.path().join("git");
    // Stop inside the merge, after the worker has gone. Only this engine uses the wrapper.
    fs::write(
        &git,
        r#"#!/bin/sh
case " $* " in
  *" merge-tree "*)
    touch "$0.merging"
    while [ -f "$0.merging" ]; do sleep 0.02; done ;;
esac
exec "$REAL_GIT" "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_nova-host"));
    cmd.env("REAL_GIT", nova_changes::Tools::find().unwrap().git).env(
        "PATH",
        std::env::join_paths([shop.room.path().to_owned()].into_iter().chain(std::env::split_paths(&path))).unwrap(),
    );
    shop.host = Engine::launch(cmd, &home, &["--pretend"]);
    shop.w = Window::open(&home);
    shop.w.look_at(one).await;
    fs::write(shop.at("pay.ts"), format!("// kept\n{PAY}")).unwrap();
    shop.presses(one, true).await;
    let merging = git.with_extension("merging");
    tokio::time::timeout(LONG_ENOUGH, async {
        while !merging.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await
        }
    })
    .await
    .unwrap();
    let mut asks = crate::leave::Asks::of(&home, &git).await;
    // Two when its look at the start is not over yet: that one merges then, and the look that the press began waits behind it.
    let answer = asks.hears().await;
    assert!(matches!(answer, Stays::Until { threads: 1 | 2, terminals: 0 }), "{answer:?}");
    let goes = tokio::time::timeout(std::time::Duration::from_secs(1), asks.until(Stays::Leaves)).await;
    assert!(goes.is_err(), "it went while git worked");
    assert_eq!(shop.pay(), format!("// kept\n{PAY}"));
    fs::remove_file(merging).unwrap();
    asks.until(Stays::Leaves).await;
    assert!(shop.host.over().success());
    assert_eq!(shop.pay(), format!("// kept\n{}", charges("once(cart)")));
}

#[tokio::test]
async fn a_person_takes_over_and_a_clash_goes_back_to_its_helper_first() {
    let mut shop = Shop::open().await;
    let (first, second) = (shop.helps("One", &one("one")).await, shop.helps("Two", &one("two")).await);
    let it = shop.copied(first).clone();
    assert_eq!((it.is.clone(), it.changed, it.no_env, it.waits()), (Copying::There, 1, true, true));
    assert!(it.size > PAY.len() as u64, "{it:?}");
    let told = told(&shop.room.path().join("nova")).join("\n");
    assert!(told.contains("You work in a copy of the project") && told.contains("The project has a .env"), "{told}");

    shop.presses(first, true).await;
    shop.until(first, "it is taken", |it| it.is == Copying::Taken).await;
    assert_eq!(shop.pay(), charges("one(cart)"));
    shop.only(1).await;

    let both = charges("two(one(cart))");
    shop.settles(&both);
    shop.presses(second, true).await;
    shop.until(second, "it is asked to settle that", |it| it.back == Some(Who::Me)).await;
    assert_eq!(shop.pay(), charges("one(cart)"), "nothing changed in the project");
    // They pressed once. It goes in as soon as it is settled.
    shop.until(second, "it is taken too", |it| it.is == Copying::Taken).await;
    assert_eq!(shop.pay(), both);
    shop.only(0).await;
    assert_eq!(shop.w.no(Act::Copy { thing: second, take: true }).await, NoCode::Late, "once is enough");
    // Once more: out of the project, and there again to be taken.
    shop.presses(second, false).await;
    shop.until(second, "it waits as before", |it| it.waits() && it.counted > 0).await;
    assert_eq!((shop.pay(), shop.copied(second).changed), (charges("one(cart)"), 1));
    shop.presses(second, true).await;
    shop.until(second, "it is taken again", |it| it.is == Copying::Taken).await;
    assert_eq!(shop.pay(), both);
    shop.only(0).await;
    assert_eq!(shop.git(&["log", "--format=%s"]), "First\n", "in no commit");
    crate::drafts::check_generated(&mut shop.w, second, "Others changed the same lines").await;
}

#[tokio::test]
async fn a_clash_that_its_helper_leaves_waits_for_the_person_and_changes_nothing() {
    let mut shop = Shop::open().await;
    let (first, second) = (shop.helps("One", &one("one")).await, shop.helps("Two", &one("two")).await);
    shop.presses(first, true).await;
    shop.until(first, "it is taken", |it| it.is == Copying::Taken).await;
    shop.presses(second, true).await;
    shop.w.ended(second, 2).await;
    shop.until(second, "it says why", |it| it.stuck.is_some()).await;
    let clash = "Its changes conflict with the project in pay.ts";
    assert_eq!((shop.copied(second).stuck.as_deref(), &*shop.w.thing(second).line), (Some(clash), clash));
    assert_eq!(shop.pay(), charges("one(cart)"));
    shop.w.until("the person is asked", |w| w.decisions.iter().any(|it| it.title == clash)).await;
    // They throw it away right there.
    let decision = shop.w.decisions.iter().find(|it| it.title == clash).unwrap().id;
    shop.w.ok(shop.w.press(decision, 1)).await;
    shop.until(second, "it is thrown away", |it| it.is == Copying::Thrown).await;
    shop.only(0).await;
    assert_eq!(shop.pay(), charges("one(cart)"));
}

/// Its helper, or the engine, dies while it settles a clash. Both versions stand in its file then, and that never gets into
/// the project: its row says that it was cut off, and what it had changed is still there.
#[tokio::test]
async fn who_dies_while_it_settles_a_clash_puts_nothing_half_into_the_project() {
    for engine in [false, true] {
        let mut shop = Shop::open().await;
        let (first, second) = (shop.helps("One", &one("one")).await, shop.helps("Two", &one("two")).await);
        shop.presses(first, true).await;
        shop.until(first, "it is taken", |it| it.is == Copying::Taken).await;
        fs::write(shop.room.path().join("nova/settles"), if engine { "say I look at it\nwait" } else { "die" })
            .unwrap();
        shop.presses(second, true).await;
        if engine {
            shop.w.until("it is at it", |w| w.words(second).last() == Some(&"I look at it")).await;
            let starts = shop.w.starts.len();
            shop.host.kill_and_start();
            shop.w.until("the engine again", |w| w.starts.len() > starts).await;
        }
        // With its engine it goes on by itself, and what it left unsettled is said without a press.
        shop.w.ended(second, if engine { 3 } else { 2 }).await;
        shop.until(second, "it is counted", |it| it.there() && it.counted > 0).await;
        shop.w.until("it rests", |w| w.thing(second).mark == Mark::Stopped).await;
        assert_eq!(
            (shop.pay(), &shop.w.thing(second).mark),
            (charges("one(cart)"), &Mark::Stopped),
            "engine: {engine}"
        );
        // They press once more, and still nothing half goes in.
        if !engine {
            shop.presses(second, true).await;
        }
        let clash = "Its changes conflict with the project in pay.ts";
        shop.until(second, "it says why", |it| it.stuck.as_deref() == Some(clash)).await;
        assert_eq!((shop.pay(), &shop.copied(second).is), (charges("one(cart)"), &Copying::There), "engine: {engine}");
        let lies: String = walk(&shop.copy(second))
            .into_iter()
            .filter(|it| it.ends_with("pay.ts"))
            .map(|it| fs::read_to_string(it).unwrap())
            .collect();
        assert!(lies.contains("two(cart)"), "its own work is still there: {lies}");
    }
}

/// The disk gets full at some point of taking over. The project has all of it or nothing, the person is not left with one
/// that is on its way for ever, and with room again it goes in once.
#[tokio::test]
#[ignore = "needs a small disk of its own"]
async fn a_disk_that_fills_up_while_a_copy_is_taken_over_leaves_nothing_half() {
    // So much is left when they press, in KB.
    for left in [0, 8, 32, 64, 128, 256, 400, 700] {
        let mut shop = Shop::on(crate::disk::small()).await;
        let (big, pad) = ("a line of a new file\n".repeat(12_000), shop.room.path().join("padding"));
        fs::write(shop.room.path().join("big"), &big).unwrap();
        let file = shop.room.path().join("big").display().to_string();
        let words = format!("{}\nedit new.txt <= {file}", one("one"));
        let first = shop.helps("One", &words).await;
        shop.w.wait(300).await;
        crate::disk::fill(&pad);
        let all = fs::metadata(&pad).unwrap().len();
        fs::OpenOptions::new().write(true).open(&pad).unwrap().set_len(all.saturating_sub(left << 10)).unwrap();
        let pressed = shop.w.act(Act::Copy { thing: first, take: true }).await;
        shop.w.wait(2_500).await;
        let lies = |shop: &Shop| (shop.pay(), fs::read_to_string(shop.at("new.txt")).ok());
        let (before, after) = ((PAY.to_owned(), None), (charges("one(cart)"), Some(big.clone())));
        let now = lies(&shop);
        assert!(now == before || now == after, "{left} KB: half of it is in the project, {pressed:?}");
        fs::remove_file(&pad).unwrap();
        shop.w.wait(3_000).await;
        let is = shop.copied(first).is.clone();
        assert!(matches!(is, Copying::There | Copying::Taken), "{left} KB: still on its way: {is:?}");
        if is == Copying::There {
            shop.presses(first, true).await;
        }
        shop.until(first, "it is taken", |it| it.is == Copying::Taken).await;
        assert!(lies(&shop) == after, "{left} KB");
        // One step back takes all of it out again.
        shop.presses(first, false).await;
        shop.until(first, "it waits as before", |it| it.waits() && it.counted > 0).await;
        assert!(lies(&shop) == before, "{left} KB: undo");
    }
}

fn walk(folder: &std::path::Path) -> Vec<PathBuf> {
    let all = fs::read_dir(folder).unwrap().flatten().map(|it| it.path());
    all.flat_map(|it| if it.is_dir() { walk(&it) } else { vec![it] }).collect()
}

/// The limit of its plan stood in its row. What went wrong after that is another thing, and does not look like a limit.
#[tokio::test]
async fn a_clash_after_a_limit_is_no_limit() {
    let mut shop = Shop::open().await;
    let (first, second) = (shop.helps("One", &one("one")).await, shop.helps("Two", &one("two")).await);
    fs::write(shop.room.path().join("nova/settles"), "say I look at it\nlimit 95").unwrap();
    shop.presses(first, true).await;
    shop.until(first, "it is taken", |it| it.is == Copying::Taken).await;
    shop.presses(second, true).await;
    shop.w.until("the limit", |w| w.thing(second).limit.is_some()).await;
    shop.w.until("it rests", |w| !w.busy(second)).await;
    shop.presses(second, true).await;
    shop.until(second, "it says why", |it| it.stuck.is_some()).await;
    let it = shop.w.thing(second);
    assert_eq!(
        (it.mark, &*it.line, it.limit),
        (Mark::Stopped, "Its changes conflict with the project in pay.ts", None)
    );
}

/// Its next message waits for its plan, which can take days. Nothing runs there, so the person need not wait for that. When it
/// goes on it has a copy again.
#[tokio::test]
async fn while_a_message_waits_for_its_plan_a_copy_is_taken_over_or_thrown_away() {
    let mut shop = Shop::open().await;
    let (first, second) = (shop.helps("One", &one("one")).await, shop.helps("Two", &one("two")).await);
    for id in [first, second] {
        shop.w.say(id, "limit 300").await;
        shop.w.until("it waits for its plan", |w| w.busy(id) && w.thing(id).waits && w.thing(id).limit.is_some()).await;
    }
    shop.presses(first, true).await;
    shop.until(first, "it is taken", |it| it.is == Copying::Taken).await;
    assert_eq!(shop.pay(), charges("one(cart)"));
    shop.presses(second, false).await;
    shop.until(second, "it is thrown away", |it| !it.there()).await;
    assert_eq!(shop.pay(), charges("one(cart)"));
    shop.only(0).await;
    for id in [first, second] {
        let it = shop.w.thing(id);
        assert!(it.waits && it.limit.is_some() && shop.w.busy(id), "it waits on: {it:?}");
    }
    let item = shop.w.say(first, "edit pay.ts new").await;
    shop.w.ok(Act::SendNow { item }).await;
    shop.until(first, "a copy of its own again", |it| it.is == Copying::There).await;
    shop.w.until("it is in there", |w| w.sent(item) == Some(Sent::Taken)).await;
    assert_eq!(shop.pay(), charges("one(cart)"), "nothing of it is in the project");
}

#[tokio::test]
async fn an_agent_takes_over_from_its_own_helper_and_from_nobody_else() {
    let mut shop = Shop::open().await;
    let first = shop.helps("One", &one("one")).await;
    let other = ThingId::new();
    let (workspace, kind) = (shop.w.thing(shop.home).workspace, Kind::Thread { pick: Some(pick("fine")) });
    shop.w.ok(Act::Make { id: other, workspace, kind, name: Some("Other".into()) }).await;
    shop.w.look_at(other).await;
    let take = tool("say", json!({"to": "One", "take": true}));
    shop.w.say(other, &take).await;
    shop.w.ended(other, 1).await;
    assert!(shop.w.words(other)[0].starts_with("No: This is no helper of yours"), "{:?}", shop.w.words(other));
    // The same line was changed in the project meanwhile, so its helper has to settle it, and the agent hears of that.
    fs::write(shop.at("pay.ts"), charges("mine(cart)")).unwrap();
    shop.settles(&charges("one(mine(cart))"));
    shop.w.say(shop.home, &take).await;
    let home = shop.home;
    let says = |w: &Window, what: &str| w.words(home).iter().any(|it| it.contains(what));
    shop.w.until("it hears of the clash", |w| says(w, "settles that in its copy now")).await;
    assert_eq!(shop.pay(), charges("mine(cart)"));
    shop.w.ended(first, 2).await;
    shop.w.until("what came of it", |w| !w.busy(first) && !w.busy(home)).await;
    shop.w.say(home, &take).await;
    shop.w.until("it is in", |w| says(w, "is in the project now")).await;
    assert_eq!(shop.pay(), charges("one(mine(cart))"));
    shop.only(0).await;
}

/// Three steps in one folder that could all begin: nobody waits, and all of it is there at the end.
#[tokio::test]
async fn steps_of_a_plan_in_one_folder_run_side_by_side_and_come_back_by_themselves() {
    let mut shop = Shop::open().await;
    let step = |words: &str| json!({"words": format!("sleep 600\n{words}\nsay Done"), "helper": true, "needs": []});
    let last = "edit pay.ts charge(cart.total) => all(cart)\nsay Checked";
    let steps = json!([step("edit a.md one"), step("edit b.md two"), step("edit c.md three"),
        {"words": last, "helper": true, "needs": [1, 2, 3]}]);
    shop.w.say(shop.home, &tool("plan", json!({"steps": steps}))).await;
    shop.w.ended(shop.home, 1).await;
    let id = PlanId::of(shop.home);
    shop.w.ok(Act::Plan(shop.w.plans[&id].start())).await;
    let works = |it: &plans::Step| it.state == plans::State::Works;
    shop.w.until("all three", |w| w.plans[&id].steps[..3].iter().all(works)).await;
    let copies: Vec<bool> = shop.w.plans[&id].steps.iter().map(|it| it.copy).collect();
    assert_eq!(copies, [false, true, true, false], "the first one works in the project, as one helper always does");
    shop.w.until("all of it", |w| w.plans[&id].over()).await;
    for (name, text) in [("a.md", "one"), ("b.md", "two"), ("c.md", "three")] {
        assert_eq!(fs::read_to_string(shop.at(name)).unwrap(), text);
    }
    assert_eq!(shop.pay(), charges("all(cart)"));
    shop.only(0).await;
}

/// The one that clashes is settled by its helper, the step goes on by itself, and one that cannot be settled waits.
#[tokio::test]
async fn a_step_that_clashes_is_settled_before_it_is_done() {
    let mut shop = Shop::open().await;
    let step =
        |name: &str, ms| json!({"words": format!("sleep {ms}\n{}\nsay Done", one(name)), "helper": true, "needs": []});
    shop.w.say(shop.home, &tool("plan", json!({"steps": [step("one", 200), step("two", 900)]}))).await;
    shop.w.ended(shop.home, 1).await;
    let id = PlanId::of(shop.home);
    shop.w.ok(Act::Plan(shop.w.plans[&id].start())).await;
    shop.w.until("the second waits", |w| w.plans[&id].steps[1].state == plans::State::Waits).await;
    let second = shop.w.plans[&id].steps[1].thing.unwrap();
    assert!(shop.copied(second).stuck.is_some());
    assert_eq!(shop.pay(), charges("one(cart)"));
    // The person says there how it is meant, and it goes on without another press.
    shop.settles(&charges("two(one(cart))"));
    let settles = fs::read_to_string(shop.room.path().join("nova/settles")).unwrap();
    shop.w.look_at(second).await;
    shop.w.say(second, &settles).await;
    shop.w.until("both", |w| w.plans[&id].over()).await;
    assert_eq!(shop.pay(), charges("two(one(cart))"));
    shop.only(0).await;
}

#[tokio::test]
async fn what_changed_nothing_goes_by_itself_and_what_nobody_took_is_asked_after_a_day() {
    let mut shop = Shop::open().await;
    // Git does not leave the `.env` out here, so the copy has it.
    fs::write(shop.at(".gitignore"), "built/\n").unwrap();
    let reads = shop.helps("Reads", "say I only looked").await;
    shop.until(reads, "it is cleared away", |it| it.is == Copying::Taken && !it.no_env).await;
    shop.only(0).await;
    let first = shop.helps("One", &one("one")).await;
    let of = |w: &Window, id| w.decisions.iter().find(|it| it.about == Some((id, None))).cloned();
    shop.w.until("the Inbox", |w| of(w, first).is_some()).await;
    let card = of(&shop.w, first).unwrap();
    assert_eq!((&*card.title, &*card.from), ("Apply its changes?", "One"));
    let hours = (card.later.unwrap() - shop.w.thing(first).touched) / 3_600_000;
    assert_eq!(hours, 24, "until then nobody is asked");
    shop.w.ok(card.press(0).unwrap()).await;
    shop.until(first, "it is taken", |it| it.is == Copying::Taken).await;
    assert_eq!(shop.pay(), charges("one(cart)"));
    // Whoever deletes the thread deletes its copy, and nobody is asked about it.
    let second = shop.helps("Two", "edit b.md two").await;
    shop.only(1).await;
    shop.w.ok(Act::Delete { id: second }).await;
    shop.only(0).await;
    shop.w.until("nobody is asked", |w| of(w, second).is_none_or(|it| it.state != Decided::Open)).await;
}

/// Its turn is over and nothing is different yet, but what it started still writes there.
#[tokio::test]
async fn while_something_of_it_runs_a_copy_stays_and_is_not_taken_over() {
    let mut shop = Shop::open().await;
    shop.w.say(shop.home, &helper("Tests", "behind npm install => adds")).await;
    let id = shop.named("Tests").await;
    shop.w.ended(id, 1).await;
    shop.w.until("it runs", |w| w.thing(id).background.is_some()).await;
    shop.w.wait(600).await;
    assert!(shop.copy(id).join(".git").exists() && shop.copied(id).is == Copying::There, "{:?}", shop.copied(id));
    fs::write(shop.copy(id).join("pay.ts"), "half").unwrap();
    assert_eq!(shop.w.no(Act::Copy { thing: id, take: true }).await, NoCode::Late);
    assert_eq!(shop.pay(), PAY);
    let call = shop.w.all(id).find(|it| matches!(&it.body, Body::Call(call) if call.behind)).unwrap().id;
    fs::write(shop.copy(id).join("pay.ts"), charges("one(cart)")).unwrap();
    shop.w.ok(Act::StopCall { thing: id, call }).await;
    shop.until(id, "it is counted once that is over", |it| it.changed == 1).await;
    shop.presses(id, true).await;
    shop.until(id, "it is taken", |it| it.is == Copying::Taken).await;
    assert_eq!(shop.pay(), charges("one(cart)"));
}

/// A report where git does not look, and a repository that it cloned: the only one of each lies in the copy.
#[tokio::test]
async fn what_cannot_go_along_keeps_its_copy_until_the_person_throws_it_away() {
    let mut shop = Shop::open().await;
    fs::write(shop.at(".gitignore"), ".env\nout/\nnode_modules/\ntarget/\n").unwrap();
    let only = shop.helps("Reports", "edit out/report.md found\nedit node_modules/a.js built").await;
    let both = shop.helps("Both", &format!("{}\nedit out/report.md found\nedit target/a.o built", one("one"))).await;
    shop.presses(both, true).await;
    // The project has it before the row says so.
    shop.until(both, "it is taken over", |it| it.taken.is_some()).await;
    assert_eq!(shop.pay(), charges("one(cart)"));
    shop.w.wait(600).await;
    for id in [only, both] {
        shop.until(id, "only the report is left", |it| it.left == ["out/"] && it.changed == 0).await;
        assert!(shop.copy(id).join("out/report.md").exists(), "{:?}", shop.copied(id));
    }
    assert!(shop.copied(both).taken.is_some() && shop.copied(only).taken.is_none());
    // Only what was built is nothing to keep.
    let built = shop.helps("Builds", "edit node_modules/a.js built").await;
    shop.until(built, "it goes by itself", |it| it.is == Copying::Taken).await;
    shop.presses(only, false).await;
    shop.presses(both, false).await;
    shop.only(0).await;
}

#[tokio::test]
async fn a_fourth_copy_none_without_room_and_none_without_git() {
    let mut shop = Shop::open().await;
    for name in ["One", "Two", "Three", "Fourth"] {
        shop.helps(name, &one(name)).await;
    }
    let says = async |shop: &mut Shop| {
        let (home, no) =
            (shop.home, |w: &Window, home| w.words(home).iter().filter(|it| it.starts_with("No: ")).count());
        let before = no(&shop.w, home);
        shop.w.say(home, &helper("Four", "say Four")).await;
        shop.w.until("the answer", |w| no(w, home) > before).await;
        shop.w.words(home).iter().rfind(|it| it.starts_with("No: ")).unwrap().to_string()
    };
    shop.only(4).await;
    fs::write(shop.room.path().join("nova/tight"), "").unwrap();
    shop.kill().await;
    assert!(says(&mut shop).await.starts_with("No: Not enough disk space"));
    fs::remove_dir_all(shop.at(".git")).unwrap();
    assert!(says(&mut shop).await.starts_with("No: Couldn't create a copy of this project"));
    assert!(!shop.w.things.values().any(|it| it.name == "Four"));
}

/// The engine dies as soon as a copy is to be made or taken over, and in the middle of both.
#[tokio::test]
async fn after_a_kill_each_copy_goes_to_its_end_once() {
    const PAGES: usize = 160;
    let mut shop = Shop::open().await;
    let page = |shop: &Shop, n: usize| shop.at(&format!("page-{n}.md"));
    for n in 0..PAGES {
        fs::write(page(&shop, n), "as it was").unwrap();
    }
    for middle in [false, true] {
        let name = format!("Middle {middle}");
        let edits: Vec<_> = (0..PAGES).map(|n| format!("quiet page-{n}.md {name}")).collect();
        let holds = shop.room.path().join("nova/holds");
        fs::write(&holds, if middle { "half a copy" } else { "a copy" }).unwrap();
        shop.w.say(shop.home, &helper(&name, &edits.join("\n"))).await;
        let id = shop.named(&name).await;
        while middle && !shop.copy(id).join(".git").exists() {
            tokio::task::yield_now().await;
        }
        shop.host.kill();
        assert_eq!(shop.copy(id).join(".git").exists(), middle);
        assert_eq!(shop.copied(id).is, Copying::ToCome, "it says so before it is done");
        fs::remove_file(&holds).unwrap();
        shop.host.start_again();
        shop.until(id, "what it changed", |it| it.changed as usize == PAGES).await;
        assert_eq!(shop.w.all(id).filter(|it| matches!(it.body, Body::Said(_))).count(), 1, "it was told once");

        let new = |shop: &Shop| (0..PAGES).filter(|n| fs::read_to_string(page(shop, *n)).unwrap() == name).count();
        let half = if middle { PAGES / 2 } else { 0 };
        fs::write(&holds, format!("file {half}")).unwrap();
        shop.presses(id, true).await;
        while new(&shop) < half {
            tokio::task::yield_now().await;
        }
        shop.host.kill();
        assert_eq!(new(&shop), half);
        fs::remove_file(&holds).unwrap();
        // In the meantime the person goes on with something else.
        fs::write(shop.at("half.md"), &name).unwrap();
        shop.host.start_again();
        shop.until(id, "it is taken", |it| it.is == Copying::Taken).await;
        assert_eq!(new(&shop), PAGES);
        assert_eq!(fs::read_to_string(shop.at("half.md")).unwrap(), name);
        shop.only(0).await;
    }
}

fn worktree(shop: &Shop) -> PathBuf {
    let folder = shop.room.path().join("other checkout");
    shop.git(&["worktree", "add", "-q", "--detach", folder.to_str().unwrap(), "HEAD"]);
    folder
}

#[tokio::test]
async fn an_existing_worktree_only_warns_the_second_helper_in_that_folder() {
    let mut shop = Shop::open().await;
    let folder = worktree(&shop);
    let home = shop.home;
    let nova = shop.room.path().join("nova");
    let starts = [
        tool("start", json!({"name":"Main", "words":"hold"})),
        tool("start", json!({"name":"Writer", "folder":folder, "words":"edit first.txt in-worktree\nhold"})),
        tool("start", json!({"name":"Reader", "folder":folder.join("."), "words":"say shared-folder"})),
    ];
    shop.w.say(home, &starts.join("\n")).await;
    let writer = shop.named("Writer").await;
    let reader = shop.named("Reader").await;
    shop.w.ended(reader, 1).await;
    let main = shop.at("first.txt");
    shop.w.until("the writer ran", |_| folder.join("first.txt").exists() || main.exists()).await;
    let warned = |what: &str| {
        let log = told(&nova);
        let line = log
            .iter()
            .find(|line| line.starts_with("say ") && line.contains("<message ") && line.contains(what))
            .unwrap_or_else(|| panic!("missing {what}: {log:?}"));
        line.contains("Others work in this project")
    };
    assert!(warned("say shared-folder"));
    assert!(!warned("edit first.txt"));
    assert!(!shop.at("first.txt").exists());
    assert_eq!(fs::read_to_string(folder.join("first.txt")).unwrap(), "in-worktree");
    assert!(shop.w.thing(writer).copy.is_none(), "Nova must not take or throw away an existing worktree");
    fs::write(nova.join("go"), "").unwrap();
    shop.w.ended(writer, 1).await;
    shop.w.until("the parent heard both", |w| !w.busy(home)).await;
    shop.kill().await;
    shop.w.look_at(reader).await;
    shop.w.say(home, &tool("say", json!({"to":"Reader", "words":"edit later.txt after-restart"}))).await;
    shop.w.ended(reader, 2).await;
    assert!(!warned("edit later.txt"));
    assert!(!shop.at("later.txt").exists());
    assert_eq!(fs::read_to_string(folder.join("later.txt")).unwrap(), "after-restart");
}

#[tokio::test]
async fn an_existing_worktree_must_be_registered_to_this_project() {
    let mut shop = Shop::open().await;
    let folder = worktree(&shop);
    let other = shop.room.path().join("different");
    shop.git(&["init", "-q", other.to_str().unwrap()]);
    let below = folder.join("below");
    fs::create_dir(&below).unwrap();
    let home = shop.home;
    let mut requests = vec![];
    for (name, path, copy) in
        [("Unrelated", &other, false), ("Subfolder", &below, false), ("Both", &folder, true), ("Valid", &folder, false)]
    {
        requests.push(tool("start", json!({"name":name, "folder":path, "copy":copy, "words":"say ready"})));
    }
    shop.w.say(home, &requests.join("\n")).await;
    let valid = shop.named("Valid").await;
    shop.w.ended(valid, 1).await;
    let log = told(&shop.room.path().join("nova"));
    let answers: Vec<_> = log.iter().filter(|line| line.starts_with("tool start ")).collect();
    assert_eq!(answers.len(), 4, "{answers:?}");
    assert!(answers[3].starts_with("tool start Started"), "{answers:?}");
    assert!(answers[..3].iter().all(|line| line.starts_with("tool start refused")), "{answers:?}");
    assert!(!shop.w.things.values().any(|it| matches!(it.name.as_str(), "Unrelated" | "Subfolder" | "Both")));
}

/// Undo makes the copy of a helper anew, and a window that has its changes in front asks for them in just that moment. What was
/// opened then kept its files elsewhere: the copy never came to its end, and Undo failed with words of git.
#[tokio::test]
async fn who_looks_at_a_copy_that_comes_back_sees_all_of_it_and_harms_nothing() {
    let mut shop = Shop::open().await;
    let id = shop.helps("One", &one("once")).await;
    shop.presses(id, true).await;
    shop.until(id, "it is taken", |it| it.is == Copying::Taken).await;
    assert_eq!(shop.pay(), charges("once(cart)"));
    shop.only(0).await;

    let holds = shop.room.path().join("nova/holds");
    fs::write(&holds, "half a copy").unwrap();
    shop.presses(id, false).await;
    while !shop.copy(id).join(".git").exists() {
        shop.w.wait(5).await;
    }
    let ask = AskChanges::Look { thing: id, span: Span::Folder };
    shop.w.send(Up::Get { id: 1 << 40, get: Get::Changes(ask) });
    shop.w.wait(400).await;
    fs::remove_file(&holds).unwrap();
    shop.until(id, "it is there again", |it| it.is != Copying::Returns).await;
    let copy = shop.copied(id);
    assert_eq!((&copy.is, &copy.stuck, &*shop.pay()), (&Copying::There, &None, PAY));
    shop.w.until("what the window asked for", |w| !w.got.is_empty() || !w.no.is_empty()).await;
    let Some(Got::Changes(GotChanges::Look(look))) = shop.w.got.last() else { panic!("{:?}", shop.w.no) };
    let paths: Vec<_> = look.files.iter().map(|it| (&*it.path, it.became)).collect();
    assert_eq!(paths, [("pay.ts", Became::Changed)], "what this one changed, as it is once all of it is there again");
}

/// Each that writes has a copy, one that only reads needs none, and its session brings all of it in with one call.
#[tokio::test]
async fn many_write_in_one_project_and_their_session_takes_all_of_it_at_once() {
    let mut shop = Shop::open().await;
    let home = shop.home;
    let mut all: Vec<_> = (0..4).map(|n| helper(&format!("W{n}"), &format!("sleep 300\nedit new{n}.ts {n}"))).collect();
    all.push(helper("Same", &one("same")));
    all.push(helper("Other", &one("other")));
    let reads = |name: &str| tool("start", json!({"name": name, "words": "say I looked"}));
    all.extend([reads("R0"), reads("R1")]);
    shop.w.say(home, &all.join("\n")).await;
    for name in ["W0", "W1", "W2", "W3", "Same", "Other"] {
        let id = shop.named(name).await;
        shop.until(id, "what it changed", |it| it.counted > 0 && it.changed == 1).await;
    }
    assert!(!shop.at("new0.ts").exists() && shop.pay() == PAY, "nobody writes in the project");
    let reader = shop.named("R1").await;
    shop.w.ended(reader, 1).await;
    assert!(shop.w.thing(reader).copy.is_none());
    let log = told(&shop.room.path().join("nova")).join("\n");
    assert!(log.contains("Others work in this project and you have no copy of it, so change nothing in it."), "{log}");
    let says = |w: &Window, what: &str| w.words(home).iter().any(|it| it.contains(what));
    assert!(says(&shop.w, "It only reads: others work there."), "{:?}", shop.w.words(home));
    shop.w.until("it hears how to take them", |w| says(w, "take: true, to: all") && !w.busy(home)).await;

    // One clash is settled by its helper and holds up none of the others.
    shop.settles(&charges("other(same(cart))"));
    shop.w.say(home, &tool("say", json!({"to": "all", "take": true}))).await;
    shop.w.until("an answer", |w| says(w, "settles that in its copy now")).await;
    let said = shop.w.words(home).iter().find(|it| it.contains("settles that")).unwrap().to_string();
    assert_eq!(said.matches("is in the project now").count(), 5, "{said}");
    assert!((0..4).all(|n| shop.at(&format!("new{n}.ts")).exists()));
    shop.w.until("the last goes in by itself", |w| !w.busy(home) && says(w, "Other")).await;
    shop.w.say(home, &tool("say", json!({"to": "all", "take": true}))).await;
    shop.w
        .until("nothing is left", |w| {
            says(w, "There is nothing to take over")
                || w.words(home).last().is_some_and(|it| it.contains("is in the project now"))
        })
        .await;
    assert!(shop.pay().contains("same(cart)") && shop.pay().contains("other("), "{}", shop.pay());
}

#[tokio::test]
async fn an_existing_worktree_that_disappeared_says_so() {
    let mut shop = Shop::open().await;
    let folder = worktree(&shop);
    shop.git(&["worktree", "remove", folder.to_str().unwrap()]);
    let ask = tool("start", json!({"name":"Gone", "words":"say ready", "folder":folder}));
    let home = shop.home;
    shop.w.say(home, &ask).await;
    shop.w.ended(home, 1).await;
    let log = told(&shop.room.path().join("nova"));
    assert!(log.iter().any(|line| line.starts_with("tool start refused") && line.contains("gone")), "{log:?}");
}

#[tokio::test]
async fn gate_a_worktree_that_goes_later_says_so_to_whoever_writes_there() {
    let mut shop = Shop::open().await;
    let folder = worktree(&shop);
    let home = shop.home;
    shop.w.say(home, &tool("start", json!({"name":"Writer", "words":"say ready", "folder":folder}))).await;
    let writer = shop.named("Writer").await;
    shop.w.ended(writer, 1).await;
    shop.w.until("home rests", |w| !w.busy(home)).await;
    shop.git(&["worktree", "remove", "--force", folder.to_str().unwrap()]);
    shop.w.look_at(writer).await;
    shop.w.say(writer, "say again").await;
    shop.w.until("it says so", |w| !w.busy(writer) && w.thing(writer).mark == Mark::Stopped).await;
    assert_eq!(shop.w.thing(writer).line, "The worktree folder is gone.");
    let again = |w: &Window| {
        w.all(writer).find_map(|it| match &it.body {
            Body::Said(said) if said.text == "say again" => Some(said.sent),
            _ => None,
        })
    };
    assert_eq!(again(&shop.w), Some(Sent::Waiting), "the words are lost");
}

impl Shop {
    /// Another session with all that was said in this one, once its folder lies there.
    async fn forks(&mut self, from: ThingId, in_copy: bool) -> ThingId {
        let id = ThingId::new();
        self.w.ok(Act::Fork { id, from }).await;
        self.w.look_at(id).await;
        if in_copy {
            self.w.until("its copy", |w| w.thing(id).copy.as_ref().is_some_and(|it| it.there())).await;
        }
        id
    }

    fn line(&self, of: ThingId) -> &str {
        self.w.notes(of).into_iter().find(|it| it.starts_with("Forked")).unwrap()
    }
}

/// Two sessions in one folder would write over each other. What is in no commit comes along, and it is the project as it was
/// when the person pressed.
#[tokio::test]
async fn a_fork_works_in_a_copy_of_the_project_as_it_lay_there_at_the_press() {
    let mut shop = Shop::open().await;
    shop.w.say(shop.home, "say I know it").await;
    shop.w.ended(shop.home, 1).await;
    let new = shop.forks(shop.home, true).await;
    assert!(!shop.line(new).contains("folder"), "{}", shop.line(new));
    fs::write(shop.at("half.md"), "another thought\n").unwrap();
    // Nothing changed in it yet, and nobody looked: it stays all the same, also after an answer without a change.
    shop.w.wait(500).await;
    shop.w.say(new, "say Good").await;
    shop.w.ended(new, 2).await;
    shop.w.wait(500).await;
    assert_eq!(fs::read_to_string(shop.copy(new).join("half.md")).unwrap(), "a thought\n");
    shop.w.say(new, "edit pay.ts charge(cart.total) => stripe(cart)").await;
    shop.w.ended(new, 3).await;
    assert_eq!(fs::read_to_string(shop.copy(new).join("pay.ts")).unwrap(), charges("stripe(cart)"));
    assert_eq!(shop.pay(), PAY, "the first one sees nothing of it");
    shop.w.until("what it changed", |w| w.thing(new).copy.as_ref().is_some_and(|it| it.changed == 1)).await;
    // The person wants it in the project.
    shop.w.ok(Act::Copy { thing: new, take: true }).await;
    shop.w.until("it is there", |w| w.thing(new).copy.as_ref().is_some_and(|it| !it.there())).await;
    assert_eq!(shop.pay(), charges("stripe(cart)"));
    assert_eq!(fs::read_to_string(shop.at("half.md")).unwrap(), "another thought\n");
}

#[tokio::test]
async fn until_its_first_message_a_fork_can_work_in_the_same_folder_instead() {
    let mut shop = Shop::open().await;
    shop.w.say(shop.home, "say I know it").await;
    shop.w.ended(shop.home, 1).await;
    let new = shop.forks(shop.home, true).await;
    shop.w.ok(Act::InCopy { thing: new, on: false }).await;
    let at = shop.copy(new);
    shop.w.until("the same folder", |w| w.thing(new).copy.is_none() && !at.exists()).await;
    assert!(shop.line(new).starts_with("Forked from Home, in the same folder"), "{}", shop.line(new));
    // And back again.
    shop.w.ok(Act::InCopy { thing: new, on: true }).await;
    shop.w.until("its copy", |w| w.thing(new).copy.as_ref().is_some_and(|it| it.there())).await;
    assert!(!shop.line(new).contains("folder"), "{}", shop.line(new));
    shop.w.ok(Act::InCopy { thing: new, on: false }).await;
    shop.w.say(new, "edit pay.ts charge(cart.total) => stripe(cart)").await;
    shop.w.ended(new, 2).await;
    assert_eq!(shop.pay(), charges("stripe(cart)"));
    assert_eq!(shop.w.no(Act::InCopy { thing: new, on: true }).await, NoCode::Late);
    assert_eq!(shop.w.no(Act::InCopy { thing: shop.home, on: true }).await, NoCode::Invalid, "it is no fork");
}

#[tokio::test]
async fn without_git_or_without_room_a_fork_works_in_the_same_folder_and_says_so() {
    let mut shop = Shop::open().await;
    shop.w.say(shop.home, "say I know it").await;
    shop.w.ended(shop.home, 1).await;
    fs::rename(shop.at(".git"), shop.room.path().join("away")).unwrap();
    let new = shop.forks(shop.home, false).await;
    assert!(shop.w.thing(new).copy.is_none());
    assert!(shop.line(new).starts_with("Forked from Home, in the same folder"), "{}", shop.line(new));
    let left = |shop: &Shop, id| shop.w.thing(id).forked.as_ref().unwrap().left.clone();
    assert!(left(&shop, new).contains("needs Git and a first commit"), "{}", left(&shop, new));
    let no = shop.w.act(Act::InCopy { thing: new, on: true }).await;
    assert!(matches!(&no, Outcome::No(no) if no.words.contains("needs Git")), "{no:?}");
    fs::rename(shop.room.path().join("away"), shop.at(".git")).unwrap();
    fs::write(shop.room.path().join("nova/tight"), "").unwrap();
    shop.kill().await;
    let new = shop.forks(shop.home, false).await;
    assert!(
        shop.w.thing(new).copy.is_none() && left(&shop, new).contains("Not enough disk space"),
        "{}",
        left(&shop, new)
    );
}

/// What the first one changed in its own copy is in no project yet. The fork has it, and brings it there by itself.
#[tokio::test]
async fn a_fork_of_one_in_a_copy_begins_with_what_that_one_changed() {
    let mut shop = Shop::open().await;
    shop.w.say(shop.home, &helper("One", "edit pay.ts charge(cart.total) => stripe(cart)")).await;
    let one = shop.named("One").await;
    shop.w.ended(one, 1).await;
    let new = shop.forks(one, true).await;
    assert_eq!(fs::read_to_string(shop.copy(new).join("pay.ts")).unwrap(), charges("stripe(cart)"));
    let it = shop.w.thing(new);
    assert!(it.from.is_none() && it.batch.is_none(), "it helps nobody");
    assert_eq!(it.copy.as_ref().unwrap().changed, 1, "that is in no project yet, and it says so");
    shop.w.ok(Act::Delete { id: one }).await;
    let gone = shop.copy(one);
    shop.w.until("the first copy goes", |_| !gone.exists()).await;
    shop.w.say(new, "edit half.md a second thought").await;
    shop.w.ended(new, 2).await;
    shop.w.until("what it changed", |w| w.thing(new).copy.as_ref().is_some_and(|it| it.changed == 2)).await;
    shop.w.ok(Act::Copy { thing: new, take: true }).await;
    shop.w.until("it is there", |w| w.thing(new).copy.as_ref().is_some_and(|it| !it.there())).await;
    assert_eq!(shop.pay(), charges("stripe(cart)"));
}

/// The copy is made from the press on, and who is quick chooses while that goes on. What they chose counts.
#[tokio::test]
async fn who_chooses_the_same_folder_while_the_copy_is_made_gets_it() {
    let mut shop = Shop::open().await;
    (0..3_000).for_each(|n| fs::write(shop.at(&format!("{n}.md")), "more\n").unwrap());
    shop.w.say(shop.home, "say I know it").await;
    shop.w.ended(shop.home, 1).await;
    let new = shop.forks(shop.home, false).await;
    // It is on its way.
    let at = shop.copy(new);
    shop.w.until("it is being made", |_| at.exists()).await;
    shop.w.ok(Act::InCopy { thing: new, on: false }).await;
    shop.w.until("it goes", |_| !at.exists()).await;
    shop.w.wait(300).await;
    assert!(shop.w.thing(new).copy.is_none() && !at.exists());
    assert!(shop.line(new).contains("in the same folder"), "{}", shop.line(new));
}

/// The project is not where the first one works when that has a copy. And what lies in this one alone is not thrown away.
#[tokio::test]
async fn the_same_folder_is_a_choice_only_where_the_first_one_works_in_it_and_nothing_gets_lost() {
    let mut shop = Shop::open().await;
    shop.w.say(shop.home, &helper("One", "edit pay.ts charge(cart.total) => stripe(cart)")).await;
    let one = shop.named("One").await;
    shop.w.ended(one, 1).await;
    shop.w.ended(shop.home, 2).await;
    let new = shop.forks(one, true).await;
    assert!(shop.w.thing(new).forked.as_ref().unwrap().apart);
    assert_eq!(shop.w.no(Act::InCopy { thing: new, on: false }).await, NoCode::Invalid);
    let too = shop.forks(new, true).await;
    assert!(shop.w.thing(too).forked.as_ref().unwrap().apart, "of one that has said nothing itself");
    let other = shop.forks(shop.home, true).await;
    assert!(!shop.w.thing(other).forked.as_ref().unwrap().apart);
    fs::write(shop.copy(other).join("mine.md"), "by hand\n").unwrap();
    assert_eq!(shop.w.no(Act::InCopy { thing: other, on: false }).await, NoCode::Late);
    shop.w.wait(300).await;
    assert_eq!(fs::read_to_string(shop.copy(other).join("mine.md")).unwrap(), "by hand\n");
    fs::remove_file(shop.copy(other).join("mine.md")).unwrap();
    shop.w.ok(Act::InCopy { thing: other, on: false }).await;
}

/// Else what it changed of the one would be applied to the other.
#[tokio::test]
async fn a_session_goes_into_another_project_only_with_an_empty_copy_and_gets_a_new_one_there() {
    let mut shop = Shop::open().await;
    shop.w.say(shop.home, "say I know it").await;
    shop.w.ended(shop.home, 1).await;
    let new = shop.forks(shop.home, true).await;
    let (till, at) = (WorkspaceId::new(), shop.room.path().join("till"));
    fs::create_dir(&at).unwrap();
    let own = ["-c", "user.name=Kim", "-c", "user.email=kim@example.com"];
    fs::write(at.join("till.ts"), "open()\n").unwrap();
    for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "First"]] {
        assert!(Command::new("git").args(own).args(args).current_dir(&at).status().unwrap().success());
    }
    let folder = Some(at.display().to_string());
    shop.w.ok(Act::MakeWorkspace { id: till, name: "Till".into(), folder }).await;
    shop.w.say(new, "edit pay.ts charge(cart.total) => stripe(cart)").await;
    shop.w.ended(new, 2).await;
    shop.w.until("what it changed", |w| w.thing(new).copy.as_ref().is_some_and(|it| it.changed == 1)).await;
    let no = shop.w.act(Act::Move { id: new, workspace: till }).await;
    assert!(matches!(&no, Outcome::No(no) if no.words == "Apply or discard its changes first."), "{no:?}");
    shop.w.ok(Act::Copy { thing: new, take: true }).await;
    shop.w.until("it is applied", |w| w.thing(new).copy.as_ref().is_some_and(|it| !it.there())).await;
    shop.w.ok(Act::Move { id: new, workspace: till }).await;
    assert!(shop.w.thing(new).copy.as_ref().unwrap().taken.is_none(), "nothing there can be undone here");
    shop.w.say(new, "edit till.ts open() => shut()").await;
    shop.w.ended(new, 3).await;
    assert_eq!(fs::read_to_string(shop.copy(new).join("till.ts")).unwrap(), "shut()\n");
    shop.w.until("what it changed", |w| w.thing(new).copy.as_ref().is_some_and(|it| it.changed == 1)).await;
    shop.w.ok(Act::Copy { thing: new, take: true }).await;
    shop.w.until("it is applied", |w| w.thing(new).copy.as_ref().is_some_and(|it| !it.there())).await;
    assert_eq!(fs::read_to_string(at.join("till.ts")).unwrap(), "shut()\n");
    // One that changed nothing takes nothing of the other project along.
    let idle = shop.forks(shop.home, true).await;
    shop.w.ok(Act::Move { id: idle, workspace: till }).await;
    let its = shop.copy(idle);
    shop.w.until("its copy is of that one", |_| its.join("till.ts").exists() && !its.join("pay.ts").exists()).await;
}

/// Its copy is that of the moment at which the person pressed, or as near to it as can be.
#[tokio::test]
async fn a_copy_that_was_not_made_when_nova_ended_is_made_at_the_next_start() {
    let mut shop = Shop::open().await;
    shop.w.say(shop.home, "say I know it").await;
    shop.w.ended(shop.home, 1).await;
    fs::write(shop.room.path().join("nova/holds"), "a copy").unwrap();
    let new = shop.forks(shop.home, false).await;
    shop.w.wait(200).await;
    assert!(!shop.copy(new).exists());
    shop.kill().await;
    fs::remove_file(shop.room.path().join("nova/holds")).unwrap();
    shop.w.until("its copy", |w| w.thing(new).copy.as_ref().is_some_and(|it| it.there())).await;
    assert_eq!(fs::read_to_string(shop.copy(new).join("half.md")).unwrap(), "a thought\n");
}
