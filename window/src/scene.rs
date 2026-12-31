//! The scenes of `docs/ideas/match/nova.html` in the real window, for `scripts/match.py`: two computers that nobody has, what they said, and a clock that stands. Only in a window that a program drives, never in what people get.

use std::path::PathBuf;
use std::sync::OnceLock;

use nova_desk::{Command, Desk, HERE, Hold, LineNote, Onto, Opens, Out, Side, Strip, View};
use nova_model::changes::{AskChanges, By, CanCommit, FileChange, GoesOut, GotChanges, Is, Line, Look, Needs, Part};
use nova_model::{
    AgentInfo, Ask, AskId, AskKind, AskState, Body, Call, CallState, Can, Changes, Choice, Down, Ended, Fill, Get, Got,
    Host, HostId, Item, ItemId, Kind, Mark, ModelInfo, Ms, PROTOCOL, Phase, Pick, Plan, Profile, Row, Said, Sent,
    Server, ServerId, StartId, Step, StepState, Thing, ThingId, Tool, Up, Who, Why, Work, Workspace, WorkspaceId,
    health::{Load, Span, Used},
    servers::{Login, Reach, Works},
    times::Stretch,
};
use uuid::Uuid;

use crate::foot::Busy;
use crate::nova::Nova;

/// 21 September 2026, 12:00 UTC: late enough that what is hours old is of the same day.
const NOW: Ms = 1_789_992_000_000;
const MINUTE: Ms = 60_000;
const HOUR: Ms = 60 * MINUTE;
const TOWER: &str = "tower";

static STILL: OnceLock<Ms> = OnceLock::new();

/// What time it is in the scene, while there is one.
pub fn still() -> Option<Ms> {
    STILL.get().copied().or_else(crate::replay::now)
}

fn id(n: u128) -> Uuid {
    Uuid::from_u128((NOW as u128) << 80 | 7 << 76 | 2 << 62 | n)
}

fn thing(n: u128, space: u128, name: &str, line: &str, mark: Mark, ago: Ms) -> Thing {
    let pick = Pick { agent: "claude".into(), model: Some("sonnet".into()), effort: Some("high".into()) };
    Thing {
        rev: n as u64,
        line: line.into(),
        mark,
        touched: NOW - ago,
        ..Thing::new(
            ThingId(id(n)),
            WorkspaceId(id(space)),
            Kind::Thread { pick: Some(pick) },
            name.into(),
            NOW - 100 * HOUR,
        )
    }
}

/// It works for so long now.
fn works(mut it: Thing, work: Work, long: Ms) -> Thing {
    it.mark = Mark::Working { work };
    it.times.last = vec![Stretch { from: NOW - long, until: None, waits: false }];
    it.times.heard = NOW;
    it
}

fn space(n: u128, name: &str) -> Row {
    let folder = Some(format!("C:/work/{}", name.replace(' ', "-")));
    Row::Workspace(Workspace {
        id: WorkspaceId(id(n)),
        rev: n as u64,
        name: name.into(),
        folder,
        closed: false,
        made: NOW - 100 * HOUR,
        skills_off: vec![],
        own_accounts: Default::default(),
    })
}

/// One that wants the person back, for `docs/ideas/match/connect.html`.
fn service() -> Row {
    Row::Server(Server {
        id: ServerId(id(400)),
        rev: 400,
        name: "sentry".into(),
        reach: Reach::Address("https://mcp.sentry.dev/mcp".into()),
        keys: vec![],
        login: Some(Login::Expired),
        on: true,
        not_in: vec![],
        works: Works::No("Sign in to use this service.".into()),
        tools: vec![],
        mail: None,
        agents: false,
        inbox: false,
        thinks: false,
        writes: false,
        presses: false,
        apart: false,
        brings: vec![],
        trying: None,
        loading: false,
        made: NOW - 50 * HOUR,
    })
}

const ASKS: u128 = 200;
const PAY: u128 = 201;
const TRY: u128 = 209;
const STRIPE: u128 = 207;
const SHOP: u128 = 210;
/// What the two that wait would like to know.
const BUILDS: &str = "May I delete 14 old builds?";
const THANKS: &str = "How shall the letter begin?";

/// Thirty more, as after a month of work. `many`: with twelve of them in tabs.
const MORE: u128 = 600;

fn more() -> impl Iterator<Item = Thing> {
    let names = [
        "Rules for a refund",
        "Tax for Norway",
        "A quieter start page",
        "Pictures load too late",
        "Say thanks after paying",
        "Sort the letters",
        "Why the test is red",
        "Move to the new bank",
        "Search finds nothing",
        "Opening hours",
        "A dark front door",
        "Count visitors once",
        "Letters in German",
        "Speed of the cart",
        "Smaller pictures",
    ];
    (0..30u128).map(move |n| {
        let (name, ago) = (names[n as usize % 15], n as Ms * 47 * MINUTE + 20 * MINUTE);
        let it = thing(MORE + n, 100 + n % 3, name, "", Mark::Seen, ago);
        match n {
            1 | 8 | 17 => works(it, Work::Write, ago),
            3 | 11 => Thing { mark: Mark::Fresh, ..it },
            5 => Thing { mark: Mark::Asks, ..it },
            _ => it,
        }
    })
}

fn rows(road: &str, which: &str) -> Vec<Row> {
    match road {
        HERE => {
            let mut nova = thing(3, 104, "Nova", "", Mark::Idle, HOUR);
            nova.made = NOW;
            let mut pinned = thing(206, 101, "Weekly prices", "Opened 2 h ago", Mark::Seen, 2 * HOUR);
            pinned.pinned = true;
            // Four in a group of the person's own.
            let launch = [
                (208, "A shorter headline"),
                (211, "Pictures for the shop"),
                (212, "Who to write to"),
                (213, "The day itself"),
            ];
            let launch = launch.map(|(n, name)| Thing {
                group: Some("Launch".into()),
                ..thing(n, 101, name, "", Mark::Seen, 5 * HOUR)
            });
            let page = |n, name, url: &str| Thing {
                kind: Kind::Page { url: url.into(), profile: Profile::Mine },
                ..thing(n, 100, name, "", Mark::Idle, HOUR)
            };
            let mut pay = thing(PAY, 102, "Never charge twice", "Running npm run pay", Mark::Idle, 0);
            pay.fill = Some(Fill { used: 340_000, all: 1_000_000, ..Fill::default() });
            let shop = thing(TRY, 100, "Try the shop", "Pressing Pay", Mark::Idle, MINUTE);
            let mut things = vec![
                nova,
                pinned,
                page(STRIPE, "Stripe docs", "https://example.com/docs"),
                page(SHOP, "shop.local", "https://example.com/shop"),
                works(pay, Work::Run, 735_000),
                works(shop, Work::Run, 48_000),
                thing(ASKS, 100, "Clear out old builds", BUILDS, Mark::Asks, 4 * MINUTE),
                thing(202, 100, "Refund rules", "Refunds follow the new rule.", Mark::Fresh, 6 * MINUTE),
                thing(203, 101, "Launch page", "npm is not installed", Mark::Stopped, 9 * MINUTE),
                thing(205, 101, "Dark mode", "", Mark::Seen, 74 * HOUR),
            ];
            things.extend(launch);
            things.extend([(214, "A faster start page"), (215, "Old prices")].map(|(n, name)| Thing {
                group: Some("shop".into()),
                ..thing(n, 100, name, "", Mark::Seen, 50 * HOUR)
            }));
            things.extend(more().filter(|_| which == "many"));
            // What the person is done with.
            things.extend(
                (0..14).map(|n| Thing {
                    settled: true,
                    ..thing(500 + n, 100, "Done long ago", "", Mark::Seen, 90 * HOUR)
                }),
            );
            let spaces = [space(100, "shop"), space(101, "website"), space(102, "payments"), service()];
            spaces.into_iter().chain(things.into_iter().map(Row::Thing)).collect()
        }
        _ => {
            let train = thing(204, 103, "Train the ranker", "Reading eval.py", Mark::Idle, 8 * MINUTE);
            vec![space(103, "search lab"), Row::Thing(works(train, Work::Read, 11_280_000))]
        }
    }
}

/// `NOVA_TURNS`: so many turns stand before the talk of the drawing, to measure how a long one moves. One half of them went
/// well and is put away, the other was stopped and shows its steps.
fn before() -> Vec<(Ms, Body)> {
    let turns: Ms = std::env::var("NOVA_TURNS").ok().and_then(|it| it.parse().ok()).unwrap_or(0);
    let call = |tool, target: String, lines: Option<[u32; 2]>| {
        let changes = lines.map(|[added, removed]| Changes { files: 1, added, removed });
        Body::Call(Call {
            tool,
            target,
            result: "12 passed".into(),
            out: String::new(),
            state: CallState::Done,
            took: Some(400),
            changes,
            ..Call::default()
        })
    };
    let shapes = [
        "```rust\nfn main() -> Result<(), Error> {\n    for line in read()?.lines() {\n        println!(\"{line}\");\n    }\n    Ok(())\n}\n```",
        "| Part | Before | After |\n|---|---:|---:|\n| reader | 4.2 ms | 0.3 ms |\n| row | 1.1 ms | 0.1 ms |",
        "- the key is made **once**\n- it goes with *every* press\n- `pay.ts` says so",
    ];
    let turn = |n: Ms| {
        let why = if n % 2 == 0 { Why::Done } else { Why::Stopped };
        let text = format!(
            "{n}. The reader takes a piece as soon as it is there and never waits for a second one, so that nothing stands \
             still while the next one is on its way.\n\n{}\n\nTwo things had to change for that.",
            shapes[n as usize % 3]
        );
        [
            Body::Said(Said {
                by: Who::Me,
                text: format!("And number {n}, please."),
                files: vec![],
                pick: None,
                sent: Sent::Taken,
                answers: vec![],
                left_out: false,
                chosen: vec![],
            }),
            call(Tool::Read, format!("src/part_{n}.rs"), None),
            call(Tool::Write, format!("src/part_{n}.rs"), Some([7, 1])),
            call(Tool::Run, format!("cargo test part_{n}"), None),
            words(&text),
            Body::Ended(Ended { why, took: 42_000, ..Ended::default() }),
        ]
        .map(|body| (HOUR + (turns - n) * MINUTE, body))
    };
    (0..turns).flat_map(turn).collect()
}

/// The talk in front.
fn talk() -> Vec<Item> {
    let said = |text: &str| {
        Body::Said(Said {
            by: Who::Me,
            text: text.into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let call = |tool, target: &str, result: &str, lines: Option<[u32; 2]>| {
        let changes = lines.map(|[added, removed]| Changes { files: 1, added, removed });
        let (target, result, out) = (target.into(), result.into(), String::new());
        Body::Call(Call {
            tool,
            target,
            result,
            out,
            state: CallState::Done,
            took: Some(400),
            changes,
            ..Call::default()
        })
    };
    let run = Call {
        tool: Tool::Run,
        target: "npm run pay".into(),
        result: String::new(),
        out: String::new(),
        state: CallState::Running,
        took: None,
        ..Call::default()
    };
    let step = |text: &str, state| Step { text: text.into(), state };
    let steps = vec![
        step("Press Pay twenty times", StepState::Done),
        step("See it on the page", StepState::Now),
        step("Turn the button off while it waits", StepState::Todo),
    ];
    let all = [
        (735_000, said("A customer pressed Pay twice and paid twice. Find out why, then fix it.")),
        (720_000, call(Tool::Write, "src/pay.ts", "", Some([3, 1]))),
        (700_000, call(Tool::Write, "src/pay.test.ts", "", Some([4, 0]))),
        (
            693_000,
            words(
                "Both presses made a new payment, because each one asked for its own key. I now make the key once, when the \
             page opens, and send it with every press. The bank then sees one payment, however often somebody presses.",
            ),
        ),
        (690_000, Body::Ended(Ended { why: Why::Done, took: 45_000, ..Ended::default() })),
        (90_000, said("Good. Now press it like an impatient customer.")),
        (80_000, Body::Plan(Plan { phases: vec![Phase { name: String::new(), steps }] })),
        (70_000, call(Tool::Read, "src/pay.test.ts", "", None)),
        (60_000, call(Tool::Write, "src/pay.test.ts", "", Some([4, 0]))),
        (50_000, call(Tool::Run, "npm test", "12 passed", None)),
        (
            40_000,
            words(
                "The test presses Pay twenty times in one second. All twenty carry the same key, so there is one payment and \
             nineteen answers that say it was already made. I am running the real page now to see the same thing with a mouse.",
            ),
        ),
        (
            30_000,
            words(
                "One thing beside it: the button stays lit while the bank answers. That is what makes people press again, so I \
             would turn it off for that moment.",
            ),
        ),
        (14_000, Body::Call(run)),
    ];
    let one = |(n, (ago, body)): (usize, (Ms, Body))| {
        let n = n as u64 + 1;
        Item {
            id: ItemId(id(1_000 + u128::from(n))),
            thing: ThingId(id(PAY)),
            n,
            rev: n,
            at: NOW - ago,
            run: None,
            stands: None,
            body,
        }
    };
    before().into_iter().chain(all).enumerate().map(one).collect()
}

/// A question that waits, as its engine has it.
fn asks(thing: ThingId) -> Vec<Item> {
    let choice = |label: &str, note: &str| Choice { label: label.into(), note: note.into() };
    let (text, why, kind, ago) = if thing == ThingId(id(ASKS)) {
        let target = "rm -r builds/2026-0*".into();
        (
            BUILDS,
            "They take 31 GB, and none is newer than August.",
            AskKind::Permission { tool: Tool::Run, target, always: true },
            4 * MINUTE,
        )
    } else if thing == ThingId(id(MORE + 5)) {
        let options = vec![
            choice("Thank you", "As the shop does now"),
            choice("It is on its way", "Says at once what happens next"),
        ];
        (
            THANKS,
            "Both fit on the first line of a telephone.",
            AskKind::Choice { options, many: false, free: true },
            255 * MINUTE,
        )
    } else {
        return vec![];
    };
    let ask = Ask {
        id: AskId(id(2_000)),
        kind,
        text: text.into(),
        why: why.into(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Word,
        state: AskState::Open,
    };
    vec![Item {
        id: ItemId(ask.id.0),
        thing,
        n: 1,
        rev: 1,
        at: NOW - ago,
        run: None,
        stands: None,
        body: Body::Ask(ask),
    }]
}

fn words(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

/// What the talk in front changed: the two files of the drawing, a line of each as it is, its number and what it says.
fn files() -> [(&'static str, &'static str, Vec<Line>); 2] {
    let line = |(is, n, text): (Is, u32, &str)| Line { is, n, text: text.into(), ..Line::default() };
    let pay = [
        (Is::Same, 17, "export async function press(id: string) {"),
        (Is::Same, 18, "  const cart = await open(id);"),
        (Is::Removed, 19, "  await pay(cart, uuid());"),
        (Is::Added, 19, "  // One key for one page, however often one presses."),
        (Is::Added, 20, "  const key = keyOf(cart);"),
        (Is::Added, 21, "  await pay(cart, key);"),
        (Is::Same, 22, "  return receipt(cart);"),
        (Is::Same, 23, "}"),
    ];
    let test = [
        (Is::Added, 4, "test(\"two presses, one payment\", async () => {"),
        (Is::Added, 5, "  await Promise.all([press(), press()]);"),
        (Is::Added, 6, "  expect(paid()).toBe(1);"),
        (Is::Added, 7, "});"),
    ];
    [("src/pay.ts", "pay", pay.map(line).into()), ("src/pay.test.ts", "test", test.map(line).into())]
}

fn look() -> Look {
    let count = |lines: &[Line], is| lines.iter().filter(|it| it.is == is).count() as u32;
    let file = |(path, id, lines): (&str, &str, Vec<Line>)| {
        let (added, removed) = (count(&lines, Is::Added), count(&lines, Is::Removed));
        let runs = lines.chunk_by(|a, b| a.is == b.is).map(|run| (run[0].is, run.len() as u32)).collect();
        let (from, lines) = (lines[0].n, lines.len() as u32);
        let part =
            Part { id: id.into(), old: from, new: from, lines, added, removed, runs, by: By::Agent, ..Part::default() };
        FileChange {
            id: id.into(),
            path: path.into(),
            added,
            removed,
            lines,
            parts: vec![part],
            ..FileChange::default()
        }
    };
    let files: Vec<_> = files().into_iter().map(file).collect();
    let out = GoesOut { remote: "origin".into(), into: "main".into(), push: Some(vec![]), ..GoesOut::default() };
    Look {
        id: "look".into(),
        last: true,
        folder: "payments".into(),
        branch: Some("fix/pay-once".into()),
        count: files.len() as u32,
        added: files.iter().map(|it| it.added).sum(),
        removed: files.iter().map(|it| it.removed).sum(),
        parts: files.len() as u32,
        commit: CanCommit {
            message: "Make one payment key per page".into(),
            no: Some("You have not kept anything yet.".into()),
            all: true,
            needs: Needs::Nothing,
        },
        out: Some(out),
        files,
        ..Look::default()
    }
}

/// Answers what the page of the changes asks, until it asks nothing more.
fn changes(nova: &mut Nova) {
    crate::changes::turn(nova);
    loop {
        let asked: Vec<_> = nova
            .asked()
            .into_iter()
            .filter_map(|up| if let Up::Get { id, get: Get::Changes(ask) } = up { Some((id, ask)) } else { None })
            .collect();
        if asked.is_empty() {
            return;
        }
        for (id, ask) in asked {
            let got = match ask {
                AskChanges::Look { .. } => GotChanges::Look(Box::new(look())),
                AskChanges::Lines { file, from, count, .. } => {
                    let lines = files().into_iter().nth(file as usize).map_or(vec![], |(.., lines)| lines);
                    GotChanges::Lines(lines.into_iter().skip(from as usize).take(count as usize).collect())
                }
                _ => GotChanges::Pull(None),
            };
            crate::changes::got(nova, id, Ok(Got::Changes(got)));
        }
    }
}

fn agents() -> Vec<AgentInfo> {
    let one = |name: &str, label: &str, model: &str, says: &str| AgentInfo {
        name: name.into(),
        label: label.into(),
        version: Some("2.1".into()),
        signed_in: Some(true),
        models: vec![ModelInfo {
            id: model.into(),
            label: says.into(),
            efforts: ["low", "medium", "high"].map(Into::into).into(),
            usual: None,
            is: None,
        }],
        can: Can { ends_helper: name == "claude", signs_out: ["claude", "codex"].contains(&name), ..Can::default() },
        says_who: false,
        sign_in: String::new(),
        ..AgentInfo::default()
    };
    vec![one("claude", "Claude Code", "sonnet", "Opus 5.6"), one("codex", "Codex", "sol", "Sol")]
}

/// Answers what the desk asks of the three, until it asks nothing more.
fn answer(desk: &mut Desk) {
    loop {
        let said: Vec<_> = desk
            .take()
            .into_iter()
            .filter_map(|out| if let Out::Say { road, up } = out { Some((road, up)) } else { None })
            .collect();
        if said.is_empty() {
            return;
        }
        for (road, up) in said {
            let down = match up {
                Up::Get { id, get: Get::Older { .. } } => {
                    Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) }
                }
                Up::Get { id, get: Get::Agents } => Down::Got { id, got: Ok(Got::Agents(agents())) },
                Up::Open { thing, .. } => {
                    let items = if thing == ThingId(id(PAY)) { talk() } else { asks(thing) };
                    Down::Items { thing, rev: 900.max(items.len() as u64), items, older: Some(false), anew: true }
                }
                _ => continue,
            };
            desk.hear(&road, down);
        }
    }
}

/// The window before its first picture, with everything in it.
pub fn nova(data: PathBuf, which: &str) -> Result<Nova, String> {
    STILL.get_or_init(|| NOW);
    let mut nova = Nova::alone(data, false)?;
    // The same picture on every computer.
    nova.desk.wall(0);
    for (n, (road, name, system)) in [(HERE, "MacBook", "macos"), (TOWER, "Desktop", "linux")].into_iter().enumerate() {
        let n = n as u128;
        let host = Host {
            id: HostId(id(10 + n)),
            name: name.into(),
            system: system.into(),
            laptop: n == 0,
            made: None,
            version: "1".into(),
        };
        // Only the first one's Nova is in the list of things: the others' would be theirs.
        let own = ThingId(id(if n == 0 { 3 } else { 30 + n }));
        nova.desk.link(road);
        nova.desk.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(20 + n)), nova: own });
        nova.desk.hear(road, Down::Rows { rev: 900, rows: rows(road, which), anew: true });
        answer(&mut nova.desk);
    }
    let plan = |agent: &str, name: &str, five: (u8, Ms), week: (u8, Ms)| {
        let one = |minutes, (percent, left): (u8, Ms)| Span {
            minutes: Some(minutes),
            model: String::new(),
            percent,
            until: Some(NOW + left * MINUTE),
        };
        Used {
            agent: agent.into(),
            at: NOW,
            spans: vec![one(300, five), one(10_080, week)],
            plan: name.into(),
            ..Used::default()
        }
    };
    let day = 24 * 60;
    let plans =
        vec![plan("claude", "max", (34, 108), (38, 7 * day - 60)), plan("codex", "plus", (4, 190), (12, 6 * day))];
    nova.desk.hear(HERE, Down::Plans(plans));
    let busy = Load { busy: 0.23, cores: 10, used: 11.2, all: 24.0, net: [0.0; 2], disk: None };
    nova.my::<Busy>().all.insert(HERE.into(), (0.0, busy));
    // The tabs of that scene, and the last one is in front.
    let tabs: &[u128] = match which {
        "browser" => &[PAY, TRY, STRIPE, SHOP, TRY],
        "new" | "usage" => &[PAY, STRIPE, SHOP, PAY],
        "many" => &[600, 601, 602, 603, 604, 605, 606, 607, ASKS, STRIPE, SHOP, PAY],
        _ => &[PAY, ASKS, STRIPE, SHOP, PAY],
    };
    for it in tabs {
        nova.act(|d| d.go(View::Thing(ThingId(id(*it)))));
        answer(&mut nova.desk);
    }
    if which == "usage" {
        crate::usage::refresh(&mut nova);
    }
    nova.act(|d| match which {
        "usage" => d.run(Command::Usage),
        "new" => _ = d.new_tab(Strip::Agent),
        "review" => {
            let words = "What if the page is opened twice?".into();
            let note = LineNote {
                path: "src/pay.ts".into(),
                part: "pay".into(),
                from: 5,
                to: 5,
                words,
                ..LineNote::default()
            };
            d.write_on(ThingId(id(PAY)), vec![note]);
            d.go(View::Changes(ThingId(id(PAY))));
        }
        "browser" => {
            let pane = d.tab().and_then(|tab| tab.pane_of(View::Thing(ThingId(id(TRY)))));
            pane.into_iter().for_each(|pane| d.open_tool(pane, Opens::Page));
        }
        "panes" => {
            for (it, side) in [(TRY, Side::Right), (202, Side::Down)] {
                let pane = d.tab().map_or(0, |tab| tab.at);
                d.put_down(Hold::Thing(ThingId(id(it))), Onto::Pane(pane, side));
            }
        }
        _ => d.typed(ThingId(id(PAY)), "then turn the button off"),
    });
    answer(&mut nova.desk);
    changes(&mut nova);
    nova.focus_box();
    Ok(nova)
}
