//! The count of `examples/fits`, with the pretended agent: does it see what a person sees, and does it call right what is right?
#![allow(clippy::unwrap_used)]

#[path = "../examples/fits/count.rs"]
mod count;

use crate::desk::*;
use count::{Request, Stood, drawn, given};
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
        other => panic!("nobody plays {other}"),
    }
}

async fn counted(asks: &[Request], plays: impl Fn(&Request) -> String) -> Vec<Stood> {
    let folder = tempfile::tempdir().unwrap();
    let all: serde_json::Map<_, _> = asks.iter().map(|it| (it.says.clone(), plays(it).into())).collect();
    std::fs::write(folder.path().join("plays.json"), serde_json::Value::from(all).to_string()).unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let mut all = vec![Stood::default(); asks.len()];
    let pick = Pick { agent: "pretend".into(), model: None, effort: None };
    let keeps = |n: usize, it| {
        all[n] = it;
        true
    };
    count::count(&mut w, &folder.path().join("work"), &pick, &given(), asks, keeps).await;
    all
}

#[tokio::test]
async fn an_answer_that_fits_is_counted_for_each_request() {
    let asks = given().asks;
    assert_eq!(asks.len(), 24);
    let all = counted(&asks, |it| plays(&it.good[0])).await;
    for (ask, it) in asks.iter().zip(&all) {
        assert!(it.shown.contains(&&*ask.good[0]), "{}: {it:?}", ask.says);
        assert!(ask.is_met(it), "{} wants {}: {it:?}", ask.says, ask.why);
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

/// It is not signed in, or its plan is used up. That says nothing of how it chooses, so it counts neither way.
#[tokio::test]
async fn no_answer_is_never_one_that_fits() {
    let asks = given().asks;
    let all = counted(&asks[19..], |_| "fail It is not signed in.".into()).await;
    for (ask, it) in asks[19..].iter().zip(&all) {
        assert_eq!((&*it.shown, it.no.as_deref()), (&[][..], Some("It is not signed in.")), "{}", ask.says);
        assert!(!ask.is_met(it), "{}: {it:?}", ask.says);
    }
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
