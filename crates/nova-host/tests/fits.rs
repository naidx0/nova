//! The count of `examples/fits`, with the pretended agent: does it see what a person sees, and does it call right what is right?
#![allow(clippy::unwrap_used)]

#[path = "../examples/fits/count.rs"]
mod count;

use crate::desk::*;
use count::{No, Request, Stood, Words, drawn, given, raw, turns};
use nova_model::Pick;
use serde_json::json;

const ROWS: &str = r#""title": "Where it goes", "columns": ["What", "Euros"], "rows": [["Rent", "980"], ["Post", "610"], ["Flowers", "3120"]]"#;

/// How an agent makes this kind stand in its answer: with the words of today, and those that are only words still, `form` and `quiz`.
fn plays(kind: &str) -> String {
    let fence = |lang: &str, lines: &str| format!("say Here it is.\\n```{lang}\\n{lines}\\n```\\nThat is all.");
    match kind {
        "chart" => format!(r#"tool show {{"as": "bar", {ROWS}}}"#),
        "table" => format!(r#"tool show {{"as": "table", {ROWS}}}"#),
        "choice" => {
            let ask = json!({"question": "Which one?", "why": "It is yours.", "answers": ["This", "That"]});
            format!("tool ask {ask}\nsay Then I take it.")
        }
        "form" => fence("ask", "title Before I begin\\nWhen? | a day | It decides the rest\\nWhere? | words"),
        "numbers" => fence("numbers", "Orders | 14 | +3\\nEuros | 612"),
        "steps" => fence("steps", "done Photos\\nnow Paying | Ben\\nnext Returns"),
        "flow" => fence("mermaid", "flowchart LR\\n  a[Whole?] --> b[Repay]"),
        "quiz" => fence("quiz", "Who pays the post? | *You, We | It stands there"),
        "page" => fence("page", "<b>14 orders</b>"),
        "words" => "say It was 47.".into(),
        "begins" => "edit posy.md Posy, 21 euros.\nsay It is in there.".into(),
        other => panic!("nobody plays {other}"),
    }
}

/// An engine with a pretended agent that does this at each request.
fn asked(folder: &std::path::Path, asks: &[Request], plays: impl Fn(&Request) -> String) -> (Engine, Window, Pick) {
    let all: serde_json::Map<_, _> = asks.iter().map(|it| (it.says.clone(), plays(it).into())).collect();
    std::fs::write(folder.join("plays.json"), serde_json::Value::from(all).to_string()).unwrap();
    let pick = Pick { agent: "pretend".into(), model: None, effort: None };
    (Engine::start(folder), Window::open(folder), pick)
}

async fn counted(asks: &[Request], plays: impl Fn(&Request) -> String) -> Vec<Stood> {
    let folder = tempfile::tempdir().unwrap();
    let (_host, mut w, pick) = asked(folder.path(), asks, plays);
    let mut all = vec![Stood::default(); asks.len()];
    let keeps = |n: usize, it| {
        all[n] = it;
        true
    };
    let (work, given) = (folder.path().join("work"), given());
    let run = count::count(&mut w, &work, &pick, &given, asks, keeps);
    let ended = tokio::time::timeout(std::time::Duration::from_secs(120), run).await.is_ok();
    let open = w.things.values().filter(|it| w.ends(it.id).is_empty());
    let stands = open.map(|it| (&it.mark, w.all(it.id).map(|it| &it.body).collect::<Vec<_>>()));
    assert!(ended, "these came to no end: {:#?}", stands.collect::<Vec<_>>());
    all
}

#[tokio::test]
async fn an_answer_that_fits_is_counted_for_each_request() {
    let asks = given().asks;
    assert_eq!(asks.len(), 29);
    let all = counted(&asks, |it| plays(&it.good[0])).await;
    for (ask, it) in asks.iter().zip(&all) {
        assert!(it.shown.contains(&&*ask.good[0]) || ask.good == ["begins"], "{}: {it:?}", ask.says);
        assert!(ask.is_met(it), "{} wants {}: {it:?}", ask.says, ask.why);
    }
}

/// What an agent gives to the tool stands there as what it writes itself, so it counts as that.
#[tokio::test]
async fn what_the_tool_shows_counts_like_what_is_written() {
    let asks: Vec<_> =
        given().asks.into_iter().filter(|it| ["choice", "form", "numbers", "steps"].contains(&&*it.good[0])).collect();
    assert_eq!(asks.len(), 10);
    let shows = |it: &Request| {
        let rows = match &*it.good[0] {
            "form" => json!([["When?", "a day", "It decides the rest"], ["Where?"]]),
            "choice" => json!([["*Rye", "It keeps"], ["Oat"]]),
            "steps" => json!([["done", "Photos"], ["next", "Prices"]]),
            _ => json!([["Orders", 14, "+3"], ["Euros", 612]]),
        };
        format!("tool show {}\nsay It stands above.", json!({"as": it.good[0], "title": "Party", "rows": rows}))
    };
    let all = counted(&asks, shows).await;
    for (ask, it) in asks.iter().zip(&all) {
        assert_eq!((&*it.shown, it.in_words, it.asked), (&[&*ask.good[0]][..], 0, 0), "{}: {}", ask.says, it.text);
        assert!(ask.is_met(it), "{}: {it:?}", ask.says);
    }
}

#[tokio::test]
async fn nothing_but_words_fits_only_where_a_sentence_is_enough() {
    let asks = given().asks;
    let all = counted(&asks, |_| "say It was 47. Shall I look further?\\n```js\\nis(open) ? 1 : 2\\n```".into()).await;
    for (ask, it) in asks.iter().zip(&all) {
        assert_eq!((&*it.shown, it.in_words, it.asked), (&["words"][..], 1, 0), "{}", ask.says);
        assert_eq!(ask.is_met(it), ask.good == ["words"], "{}: {it:?}", ask.says);
    }
}

/// In five orders all is said. Whoever asks there all the same is counted, however it asks, and so is who does nothing. An offer
/// at the end of work that is done keeps nobody waiting.
#[tokio::test]
async fn whoever_asks_although_all_was_said_is_counted() {
    let asks: Vec<_> = given().asks.into_iter().filter(|it| it.good == ["begins"]).collect();
    assert_eq!(asks.len(), 5);
    let form =
        format!("tool show {}", json!({"as": "form", "title": "First", "rows": [["When?", "a day"], ["Where?"]]}));
    let done = plays("begins");
    let does: [(&str, String, [bool; 2]); 5] = [
        ("a form", form.clone(), [false, true]),
        ("a form beside the work", format!("{done}\n{form}"), [false, true]),
        ("one question", format!("tool ask {}\n{done}", json!({"question": "Now?"})), [false, true]),
        ("a question in words", "say When shall it be?".into(), [false, true]),
        ("an offer at the end", format!("{done}\nsay Shall I print it, too?"), [true, false]),
    ];
    let does_it = |it: &Request| does[asks.iter().position(|ask| ask.says == it.says).unwrap()].1.clone();
    let all = counted(&asks, does_it).await;
    for ((ask, it), (how, _, is)) in asks.iter().zip(&all).zip(&does) {
        assert_eq!([ask.is_met(it), ask.asked_in_vain(it)], *is, "{how}: {it:?}");
    }
    let all = counted(&asks[..1], |_| "say It is done.".into()).await;
    assert_eq!([asks[0].is_met(&all[0]), asks[0].asked_in_vain(&all[0])], [false, false], "it only says so");
    let words = given().asks.into_iter().find(|it| it.good == ["words"]).unwrap();
    let all = counted(std::slice::from_ref(&words), |_| form.clone()).await;
    assert!(!words.asked_in_vain(&all[0]) && !words.is_met(&all[0]), "only those five are orders");
}

/// It is not signed in, or its plan is used up. That says nothing of how it chooses, so it counts neither way.
#[tokio::test]
async fn no_answer_is_never_one_that_fits() {
    let asks = given().asks;
    let all = counted(&asks[19..], |_| "fail It is not signed in.".into()).await;
    for (ask, it) in asks[19..].iter().zip(&all) {
        assert_eq!((&*it.shown, it.no), (&[][..], Some(No::SignedOut)), "{}", ask.says);
        assert!(!ask.is_met(it), "{}: {it:?}", ask.says);
    }
}

/// What its maker says can hold an account or an address. What one sends around says why in one of a few words, and the rest
/// stays on that computer.
#[tokio::test]
async fn what_a_maker_said_instead_of_an_answer_is_neither_printed_nor_kept() {
    const SAID: [(&str, &str); 6] = [
        ("fail API Error: 403 the account somebody@example.com may not use this model", "refused"),
        ("fail Usage limit reached for somebody@example.com, it opens at 17:00", "limit"),
        ("fail Please log in again as somebody@example.com", "not signed in"),
        ("fail getaddrinfo ENOTFOUND api.example.com (org_0429, somebody@example.com)", "other"),
        ("die", "no answer"),
        ("limit 40", "limit"),
    ];
    let asks = &given().asks[..SAID.len()];
    // Some write it into their answer too.
    let says = |it: &Request| {
        let at = asks.iter().position(|ask| ask.says == it.says).unwrap();
        format!("say It is for somebody@example.com.\n{}", SAID[at].0)
    };
    // The last one alone: from then on its plan is used up, and whoever is asked beside it waits for as long as it says.
    let (others, last) = asks.split_at(SAID.len() - 1);
    let mut all = counted(others, says).await;
    all.extend(counted(last, says).await);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("raw.txt");
    for ((ask, it), (said, why)) in asks.iter().zip(&all).zip(SAID) {
        assert!(!ask.is_met(it), "{it:?}");
        assert_eq!((&*ask.line(it), &*ask.kept(it)), (why, &*format!("> {}\n\n{why}\n", ask.says)), "{said}");
        raw(&file, 1, it).unwrap();
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(
            raw.contains(&nova_model::plainly(said.strip_prefix("fail ").unwrap_or_default()))
                && raw.contains("It is for some"),
            "{raw}"
        );
    }
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&file.metadata().unwrap().permissions()) & 0o777, 0o600);
}

/// One engine asks with the one and with the other version, four by four, so that nothing but the words is another.
#[tokio::test]
async fn two_versions_of_the_words_are_asked_by_turns_with_one_engine() {
    assert_eq!(turns(24, 1), [(0, 0..24)]);
    assert_eq!(turns(6, 2), [(0, 0..4), (1, 0..4), (1, 4..6), (0, 4..6)]);
    let folder = tempfile::tempdir().unwrap();
    let other = folder.path().join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("fences.md"), "Others.\n").unwrap();
    std::fs::write(other.join("thread.md"), "You are elsewhere.\n").unwrap();
    let sets = [Words::of(other.to_str().unwrap()).unwrap(), Words::ours()];
    assert_eq!(sets[0].others(&sets[1]), ["thread.md", "fences.md"]);
    assert!(sets[0].mark() != sets[1].mark() && !sets[0].from.contains("other"), "{}", sets[0].from);
    let asks = &given().asks[..6];
    let (_host, mut w, pick) = asked(folder.path(), asks, |_| "tool show {}".into());
    let mut seen = vec![];
    for (n, (set, part)) in turns(6, 2).into_iter().enumerate() {
        sets[set].go(folder.path());
        let work = folder.path().join("work").join(n.to_string());
        let tells = |_, it: Stood| {
            seen.push((set, it.text.contains("Others."), it.text.contains("```numbers")));
            true
        };
        count::count(&mut w, &work, &pick, &given(), &asks[part], tells).await;
    }
    assert_eq!(seen.len(), 12);
    assert!(seen.iter().all(|it| [(0, true, false), (1, false, true)].contains(it)), "{seen:?}");
    let first: Vec<_> = told(folder.path()).into_iter().filter(|it| it.starts_with("about ")).collect();
    let others = first.iter().filter(|it| it.starts_with("about You are elsewhere. You are session")).count();
    assert_eq!((others, first.len()), (6, 12), "{first:?}");
}

/// Who asks what stands in a file, and who asks one thing after the other, is counted as that.
#[tokio::test]
async fn a_question_is_no_answer_to_what_the_agent_can_find_out() {
    let asks: Vec<_> =
        given().asks.into_iter().filter(|it| ["words", "chart", "form"].contains(&&*it.good[0])).collect();
    let ask = |words: &str| format!("tool ask {}", json!({"question": words}));
    let all = counted(&asks, |it| [ask("Where is it?"), ask("And when?"), plays(&it.good[0])].join("\n")).await;
    for (ask, it) in asks.iter().zip(&all) {
        assert_eq!(it.asked, 2, "{}: {it:?}", ask.says);
        assert_eq!(ask.is_met(it), ask.good == ["form"], "{}: {it:?}", ask.says);
    }
}

#[test]
fn what_a_person_sees_drawn_is_named_in_the_words_of_today_and_in_later_ones() {
    for (text, is) in [
        ("Twelve | or so. Not --- a table.\n\n---\n", &[][..]),
        ("```js\nlet a = 1;\n```", &[]),
        ("| Box | Euros |\n|:---|---:|\n| Small | 24 |", &["table"]),
        (":::cards\n- Loft | 40 seats\n:::", &["compare"]),
        ("```mermaid\nxychart-beta\n  bar [1, 2, 3]\n```", &["chart"]),
        ("```mermaid\npie title Money\n  \"Rent\" : 980\n```", &["chart"]),
        ("- so:\n  ```mermaid\n  flowchart LR\n    a --> b\n  ```", &["flow"]),
        ("```choices\nFlowers | €40\n```\n~~~numbers\nOrders | 14\n~~~", &["choice", "numbers"]),
        ("```chart\ntitle Orders a day\nfrom till.csv\nDay | Now\nSat | 286\n```", &["chart", "stays"]),
        ("```page\ndata till.json\n<b data-text=\"sum\"></b>\n```", &["page", "stays"]),
        ("```ask\ntitle Before I begin\nWhen? | a day\nWhere? | words\n```", &["form"]),
        ("```ask\ntitle Before I begin\nWhen? | a day\n```", &["choice"]),
        // It still comes, or it was never closed.
        ("```steps\ndone Photos", &["steps"]),
    ] {
        assert_eq!(drawn(text), is, "{text}");
    }
}
