//! A made-up day for the walks of the phone page: twenty things wait, three agents work, and one talk is long. Nothing in
//! it is anybody's. The engine is reached over a relay that ends with this program.
//!
//! It says in a line how to get in, and then does what it reads, a line each: `say <thread>\t<words>`,
//! `do <thread>\t<words>\t<what its agent does>`, `rename`, `answer`
//! (the first one of a question), `invite`, `look` (all threads as another window sees them). It ends with its input.
#![forbid(unsafe_code)]
#[path = "../tests/support/mod.rs"]
mod support;
#[path = "../tests/simulated/window.rs"]
#[allow(dead_code)]
mod window;

use iroh::{Endpoint, RelayMode, RelayUrl, endpoint::presets};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use nova_desk::{Need, Strip};
use nova_model::{Answer, Kind, ThingId, WorkspaceId};
use nova_road::{Control, Identity};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    error::Error,
    fs,
    io::Write,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::sleep;
use window::{Gate, Saved, Window};

type Trial<T> = Result<T, Box<dyn Error>>;

const HOUR: i64 = 3_600_000;
const ANSWERS: &str = include_str!("../../../window/src/talk/day.md");

fn harm(gate: Gate) -> Box<dyn Error> {
    format!("{gate:?}").into()
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |it| it.as_millis() as i64)
}

/// Pull requests as GitHub tells them: eight to look at, and of mine three that failed and three that are ready.
fn pulls(folder: &Path) -> Trial<()> {
    let all = |kind: &str, titles: &[&str]| -> Vec<Value> {
        let state = if kind == "failed" { "FAILURE" } else { "SUCCESS" };
        let one = |(n, title): (usize, &&str)| {
            let (repo, who, more, less) =
                [("shop", "kim", 41, 12), ("road", "noor", 5, 0), ("helper", "sam", 312, 96)][n % 3];
            json!({"id": format!("{kind} {n}"), "url": format!("https://example.com/{repo}/pull/{kind}{n}"), "title": title,
                "isDraft": false, "additions": more, "deletions": less, "headRefOid": "abc", "author": {"login": who},
                "mergeStateStatus": if kind == "ready" { "CLEAN" } else { "BLOCKED" },
                "repository": {"name": repo, "nameWithOwner": format!("small/{repo}"), "viewerPermission": "ADMIN",
                    "viewerDefaultMergeMethod": "SQUASH"},
                "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": state,
                    "contexts": {"nodes": [{"name": "window tests", "conclusion": state}]}}}}]}})
        };
        titles.iter().enumerate().map(one).collect()
    };
    let asked = [
        "Prices by country",
        "Search finds what was typed with a slip",
        "A shelf of its own for what is sold out",
        "Orders keep their place when the page is left",
        "Say why a card was declined",
        "Receipts as one file",
        "Smaller pictures on the front page",
        "The basket is there again after a restart, on every device that one is signed in with, and says what changed since",
    ];
    let mine = [
        all("failed", &["Faster start", "New icons", "Count twice"]),
        all("ready", &["Search fix", "New shelf", "Dark receipts"]),
    ];
    let all = json!({"data": {"asked": {"nodes": all("review", &asked)}, "mine": {"nodes": mine.concat()}}});
    let part = folder.join("gh.json.part");
    fs::write(&part, all.to_string())?;
    Ok(fs::rename(part, folder.join("gh.json"))?)
}

struct Day {
    folder: PathBuf,
    owner: Window,
    projects: BTreeMap<&'static str, WorkspaceId>,
    named: BTreeMap<String, ThingId>,
}

impl Day {
    /// So long ago, for the engine and for this window.
    fn clock(&mut self, ago: i64) -> Trial<()> {
        fs::write(self.folder.join("clock"), (-ago).to_string())?;
        self.owner.desk.time(now() - ago);
        std::thread::sleep(Duration::from_millis(40));
        Ok(())
    }

    fn at(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    async fn project(&mut self, name: &'static str) -> Trial<()> {
        let folder = self.at(name);
        fs::create_dir_all(&folder)?;
        let id = self.owner.desk.make_project(0, name, Some(folder.display().to_string()));
        self.owner.until(|w| w.desk.projects().iter().any(|p| p.id == id)).await.map_err(harm)?;
        self.projects.insert(name, id);
        Ok(())
    }

    /// A thread about this. The person says something, and the agent does what `does` says.
    async fn thread(&mut self, project: &str, name: &str, said: &str, does: &str) -> Trial<ThingId> {
        let id = self.owner.desk.new_tab(Strip::Agent);
        self.owner.desk.choose_project(id, self.projects[project]);
        let pick = self.owner.desk.pick_of(id);
        self.owner.desk.start(id, Kind::Thread { pick }, name);
        self.named.insert(name.into(), id);
        self.owner.until(|w| w.desk.thing(id).is_some()).await.map_err(harm)?;
        self.goes(id, said, does).await?;
        Ok(id)
    }

    /// What is said begins with "Next": then the agent takes what it does from a file, and the talk reads like one.
    async fn goes(&mut self, id: ThingId, said: &str, does: &str) -> Trial<()> {
        let left = self.at("left");
        fs::write(&left, does.replace('\n', " ;; ") + "\n")?;
        self.owner.say(id, &format!("Next {said}")).map_err(harm)?;
        while fs::metadata(&left)?.len() > 0 {
            tokio::select! {
                step = self.owner.step() => step.map_err(harm)?,
                () = sleep(Duration::from_millis(10)) => {}
            }
        }
        let still = does.contains("wait") || does.contains("choose") || does.contains("free") || does.contains("ask ");
        self.owner
            .until(|w| {
                let thing = w.desk.thing(id);
                let works = thing.is_some_and(|it| matches!(it.mark, nova_model::Mark::Working { .. }));
                if still { w.desk.needs().contains(&Need::Asks(id)) || works && does.contains("wait") } else { !works }
            })
            .await
            .map_err(harm)
    }

    async fn settled(&mut self, project: &str, name: &str) -> Trial<()> {
        let id = self.thread(project, name, "do this", "say It is done.").await?;
        self.owner.desk.settle(id, true);
        self.owner.until(|w| w.desk.thing(id).is_some_and(|it| it.settled)).await.map_err(harm)
    }

    /// The first words of an answer of `day.md` that have this in them.
    fn answer(&self, has: &str) -> String {
        let all = ANSWERS.split("=====\n").find(|it| it.contains(has)).unwrap_or_default();
        all.trim().replace('\n', "\\n")
    }

    async fn fill(&mut self) -> Trial<()> {
        for name in ["Shop", "Website", "Print"] {
            self.project(name).await?;
        }
        self.clock(27 * HOUR)?;
        for (project, name) in [
            ("Shop", "Old invoices"),
            ("Website", "Logo sizes"),
            ("Print", "Paper for the cards"),
            ("Shop", "Test data"),
            ("Website", "Old banners"),
            ("Print", "Flyers for March"),
            ("Shop", "Tax rates"),
            ("Website", "Cookie note"),
        ] {
            self.settled(project, name).await?;
        }
        self.clock(6 * HOUR)?;
        let compare = self.answer("Neon");
        self.thread(
            "Shop",
            "Compare the databases",
            "say which database I should take for the shop",
            &format!("say {compare}"),
        )
        .await?;
        self.thread(
            "Website",
            "Words for the front page",
            "write three first lines for the page",
            "say Three of them are in `words.md`.",
        )
        .await?;
        self.clock(3 * HOUR)?;
        let pay = self.pay().await?;
        self.clock(2 * HOUR)?;
        self.thread(
            "Print",
            "Print the signs",
            "send the signs to the printer",
            "ran lp signs.pdf => 1 failed\nfail The printer is offline.",
        )
        .await?;
        self.clock(70 * 60_000)?;
        for (project, name, said, does) in [
            ("Shop", "Clear out old builds", "make room on the disk", "ask rm -r builds/2026-0[1-9]*\nwait"),
            (
                "Website",
                "Launch page",
                "make a page for the launch",
                "choose Which of the two goes to the front? The quiet one: black and one picture, The loud one: three colours and a film\nwait",
            ),
            (
                "Shop",
                "Refund rules",
                "write down how long somebody can send things back",
                "free How many days does somebody have? Seven days, Thirty days\nwait",
            ),
            (
                "Print",
                "Sunday hours",
                "put the hours on the door",
                "choose When do we close on Sunday? Sunday: at five, Sunday: at six\nwait",
            ),
            (
                "Shop",
                "Copies at night",
                "set up a copy every night",
                "choose Where do the copies of the shop go so that they are there when this server is not? The same server, A second one at the same place: 4 euros a month, Another country: 9 euros a month and an hour more\nwait",
            ),
        ] {
            self.thread(project, name, said, does).await?;
        }
        let page = self.named["Launch page"];
        self.owner.desk.put_in_group(page, Some("Launch"));
        pulls(&self.folder)?;
        self.owner.until(|w| w.desk.needs().len() >= 20).await.map_err(harm)?;
        self.clock(11 * 60_000)?;
        for (project, name, said, does) in [
            (
                "Website",
                "Checks the refunds",
                "press through every refund",
                "say I go through every refund once.\nran npm run refunds => 7 passed\nrun npm run refunds -- --slow\nwait",
            ),
            (
                "Print",
                "Count the stock",
                "count what is on the shelves",
                "think Shelf by shelf.\nread shelves.csv\nwait",
            ),
        ] {
            self.thread(project, name, said, does).await?;
        }
        self.clock(4 * 60_000)?;
        self.goes(pay, "give the money back to all 13, and say when it is done", "say I start with Monday.\nran npm run refund -- --day monday => 2 passed\nran npm run refund -- --day wednesday => 9 passed, 2 failed\nthink The card of two of them is gone.\nrun npm run refund -- --day wednesday --by-post\nwait").await?;
        self.owner.desk.pin(pay, true);
        self.clock(0)?;
        self.thread("Shop", "Receipts by mail", "send each receipt as a mail", "say Each order sends its receipt now.")
            .await?;
        self.owner.flush().map_err(harm)
    }

    /// The long one: a table, code, a picture, steps that repeat and one that failed, a question that was answered.
    async fn pay(&mut self) -> Trial<ThingId> {
        let shop = self.at("Shop");
        fs::create_dir_all(shop.join("reports"))?;
        fs::write(shop.join("reports/receipt.png"), include_bytes!("../../../assets/nova.png"))?;
        fs::create_dir_all(shop.join("src/checkout"))?;
        let body: String = (1..60)
            .map(|n| {
                if n == 41 {
                    "const key = crypto.randomUUID()\n".into()
                } else {
                    format!("// step {n} of the way from the basket to the bank\n")
                }
            })
            .collect();
        fs::write(shop.join("src/checkout/pay.ts"), body)?;
        fs::write(
            shop.join("reports/paid-twice.md"),
            "# Who paid twice\n\n| Day | Orders |\n|---|---:|\n| Monday | 2 |\n| Wednesday | 11 |\n",
        )?;
        let (fixed, review, code) = (self.answer("charged once"), self.answer("lose data"), self.answer("Ask once"));
        let does = format!(
            "think The tests call it again.\nread src/pay.test.ts, src/pay.ts, src/checkout/button.tsx\nran npm test => 2 failed\n\
             edit src/pay.ts export function pay() {{\\n  charge(key)\\n}}\nran npm test => 2 failed\nthink It is the reader.\n\
             edit src/pay.ts export function pay() {{\\n  chargeOnce(key)\\n}}\nran npm test => 12 passed\n\
             say {fixed}\\n\\nIt looks like `reports/receipt.png` now, and all of them are in `reports/paid-twice.md`."
        );
        let id = self
            .thread("Shop", "Never charge twice", "find out why some people paid twice, and mend it", &does)
            .await?;
        self.goes(id, "look at the new import before I merge it", &format!("read src/import/run.ts\nsay {review}"))
            .await?;
        self.goes(
            id,
            "say why the page with all products takes so long",
            &format!("ran npm run bench => 1 failed\nbehind npm run dev => Ready on port 3000\nsay {code}"),
        )
        .await?;
        Ok(id)
    }

    fn look(&self) -> Value {
        let desk = &self.owner.desk;
        let one = |id: &ThingId| {
            let it = desk.thing(*id)?;
            Some(
                json!({"name": it.name, "pinned": it.pinned, "settled": it.settled, "group": it.group, "line": desk.entry(*id).map(|it| it.line),
                "draft": desk.also(*id).map(|it| it.text.clone())}),
            )
        };
        let ids: std::collections::BTreeSet<_> =
            desk.threads().iter().chain(desk.settled()).chain(self.named.values()).collect();
        let all: Vec<_> = ids.into_iter().filter_map(one).collect();
        json!({"threads": all, "needs": desk.needs().len()})
    }

    async fn does(&mut self, line: &str, control: &Control, url: &str) -> Trial<Value> {
        let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
        let (name, words) = rest.split_once('\t').unwrap_or((rest, ""));
        let id = self.named.get(name).copied().ok_or("no such thread");
        self.owner.desk.time(now());
        match verb {
            "say" => self.owner.say(id?, &words.replace(" ;; ", "\n")).map_err(harm)?,
            "do" => {
                let (said, does) = words.split_once('\t').ok_or("what does it do?")?;
                let id = id?;
                self.goes(id, said, &does.replace(" ;; ", "\n")).await?;
            }
            "rename" => self.owner.desk.rename(id?, words),
            "answer" => {
                let ask = self.owner.desk.questions(id?).first().map(|it| it.id).ok_or("no question")?;
                self.owner.desk.answer(id?, ask, Answer::Picked(vec![0]));
            }
            "invite" => return invite(control, url, &self.folder).await,
            "look" => return Ok(self.look()),
            _ => return Err("what?".into()),
        }
        self.owner.flush().map_err(harm)?;
        Ok(json!(true))
    }
}

async fn invite(control: &Control, url: &str, folder: &Path) -> Trial<Value> {
    let it = control.invite().await?;
    Ok(json!({"relay": url, "link": it.link(), "digits": it.digits(), "folder": folder}))
}

fn tell(what: &Value) -> Trial<()> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{what}")?;
    Ok(out.flush()?)
}

async fn day() -> Trial<()> {
    let mut settings = ServerConfig::default();
    settings.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(settings).await?;
    // A second computer comes in by the relay of the first.
    let own = format!("http://{}", relay.http_addr().ok_or("no listener")?);
    let url = std::env::var("NOVA_DAY_RELAY").unwrap_or(own);
    let mode = RelayMode::Custom(url.parse::<RelayUrl>()?.into());
    let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
    let device = Identity::open(support::Memory::new())?.bind(builder, mode).await?;
    device.wait_online().await;
    let room = tempfile::tempdir()?;
    let folder = nova_model::files::real(room.path())?;
    let (args, door) = ([folder.display().to_string(), "--pretend".into()], device.clone());
    std::thread::spawn(move || nova_host::program_with_door(args.into_iter(), |path, _| Some(door.managed(path))));
    let control = Control::of(&folder)?;
    while control.devices().await.is_err() {
        sleep(Duration::from_millis(15)).await;
    }
    let owner = Window::new(nova_link::Local::of(&folder)?, Saved::new(), 7);
    let mut day = Day { folder: folder.clone(), owner, projects: BTreeMap::new(), named: BTreeMap::new() };
    day.owner.until(|w| w.here() && w.listed && w.agents && w.desk.nova().is_some()).await.map_err(harm)?;
    day.fill().await?;
    tell(&invite(&control, &url, &folder).await?)?;
    let (send, mut lines) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || std::io::stdin().lines().map_while(Result::ok).all(|line| send.send(line).is_ok()));
    loop {
        tokio::select! {
            step = day.owner.step() => step.map_err(harm)?,
            line = lines.recv() => {
                let Some(line) = line else { return Ok(()) };
                let answer = day.does(&line, &control, &url).await;
                tell(&answer.unwrap_or_else(|e| json!({"no": e.to_string()})))?;
            }
        }
    }
}

fn main() -> ExitCode {
    // The engine starts this very program again for the tools of an agent.
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("mcp") {
        return nova_mcp::program(args);
    }
    let Ok(runtime) = tokio::runtime::Runtime::new() else { return ExitCode::FAILURE };
    match runtime.block_on(day()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
