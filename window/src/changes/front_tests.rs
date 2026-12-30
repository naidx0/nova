//! The picture on the first page of the repository, `docs/nova.png`: sessions with several agents, helpers at work and what
//! one of them changed. Whoever and whatever is in it is made up. `NOVA_PICTURES=<folder>`, run with `--ignored`.

use nova_desk::{HERE, View};
use nova_model::{Down, Kind, Mark, Pick, Row, Thing, ThingId, Work, Workspace, WorkspaceId};
use serde_json::json;

use super::tests::shop;
use crate::tests::Screen;

const ASKED: &str = "Somebody pressed Pay twice and paid twice. Can you make sure that never happens again?";

fn agents() -> serde_json::Value {
    let one = |(name, label, model): (&str, &str, &str)| {
        json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true,
            "models": [{"name": model, "efforts": ["low", "medium", "high"]}]})
    };
    json!([
        one(("claude", "Claude Code", "Opus 5.6")),
        one(("codex", "Codex", "GPT-6.2 Sol")),
        one(("antigravity", "Antigravity", "Gemini 4 Neon")),
        one(("grok", "Grok Build", "Grok 4.7")),
        one(("devin", "Devin", "SWE-2")),
    ])
}

fn plays() -> serde_json::Value {
    let ask = "say I'll give each payment an id of its own, so the bank knows it again.\n\
        edit src/pay.ts charge(cart.total) => charge(cart.total, { id: paymentId(cart) })\n\
        edit src/payment.ts // One id for one cart, however often somebody presses.\\nexport function paymentId(cart) {\\n  cart.payment ??= crypto.randomUUID()\\n  return cart.payment\\n}\\n\n\
        say **Paying twice is not possible any more.** Each cart gets one id when somebody pays, and a second press sends the same one. The bank then answers with the first receipt and charges nothing.\\n\\nThree helpers look at what else could go wrong.\n\
        help a asks Explore | Slow connection | x\nhelp b asks Explore | Refunds | x\nhelp c asks Explore | Old carts | x\n\
        help a run npm test -- slow\nhelp b read src/refund.ts\nhelp c done Fine: a cart from before gets its id when it is opened.\nwait";
    json!({ ASKED: ask })
}

#[test]
#[ignore = "makes the picture of the first page"]
fn the_first_page_has_a_picture_of_a_day_with_several_agents() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("agents.json"), agents().to_string()).unwrap();
        std::fs::write(data.join("plays.json"), plays().to_string()).unwrap();
    });
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 4));
    let folder = shop(s.folder()).to_string_lossy().into_owned();
    let mine = s.window.nova.here().unwrap();
    let pick =
        |agent: &str, model: &str| Pick { agent: agent.into(), model: Some(model.into()), effort: Some("high".into()) };
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(folder));
        d.choose_project(mine, project);
        d.pick(mine, pick("claude", "Opus 5.6"));
    });
    s.run(48.0);
    let now = s.window.nova.desk.now();
    let mut spaces = vec![];
    let mut rows = vec![];
    for (n, (project, name, agent, model, line, mark)) in [
        ("Website", "A page for the winter sale", "codex", "GPT-6.2 Sol", "", Mark::Working { work: Work::Write }),
        ("Shop", "Which orders are late", "antigravity", "Gemini 4 Neon", "", Mark::Asks),
        ("Website", "Pictures load too slowly", "grok", "Grok 4.7", "", Mark::Fresh),
        ("Books", "Sort the receipts of November", "claude", "Opus 5.6", "", Mark::Seen),
        ("Books", "Compare the hosting bills", "devin", "SWE-2", "", Mark::Seen),
    ]
    .into_iter()
    .enumerate()
    {
        let space = spaces.iter().find(|it: &&Workspace| it.name == project).cloned().unwrap_or_else(|| {
            let mut new = Workspace::new(WorkspaceId::new(), project.into(), None, now);
            new.rev = 1;
            rows.push(Row::Workspace(new.clone()));
            spaces.push(new.clone());
            new
        });
        let kind = Kind::Thread { pick: Some(pick(agent, model)) };
        let mut it = Thing::new(ThingId::new(), space.id, kind, name.into(), now - 420_000 * (n as i64 + 1));
        (it.rev, it.mark, it.line) = (1, mark, line.into());
        rows.push(Row::Thing(it));
    }
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
    s.say(ASKED);
    s.until("the helpers are at it", |s| s.says(".crew-switch").contains("2 helpers"));
    s.press(".crew-switch");
    s.window.nova.act(|d| d.view_beside(mine, View::Changes(mine)));
    s.until("what changed", |s| s.all(".ch-page .ch-file").len() == 2 && s.all(".crew-list .helper").len() > 1);
    s.window.nova.act(|d| {
        if let Some(it) = d.thing(mine).cloned() {
            let it = Thing { name: "Nobody pays twice".into(), rev: it.rev + 1, ..it };
            d.hear(HERE, Down::Rows { rev: 0, rows: vec![Row::Thing(it)], anew: false });
        }
    });
    s.over_nothing();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(1_200.0);
    s.shot("front");
}
