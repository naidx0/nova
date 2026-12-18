//! A stdio server's question in the middle of a tool call (`elicitation/create`) is answered through the wrapper's
//! `elicit`, never the agent: the wrapper declares the capability, the agent never sees the question, and the answer
//! goes back to the server, whose tool then finishes. With nobody to ask, nothing is declared.
use sequence_core::asks::{elicit_answer, vendor_answer};
use sequence_core::connectors::{relay_renewing, spawn_server, Ask, NoElicit, Renew};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn server() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-mcp/server.mjs")
        .to_string_lossy()
        .into_owned()
}

fn node() -> String {
    std::env::var("NODE").unwrap_or_else(|_| "node".into())
}

/// The agent's handshake, then a call to each tool (ids from 2).
fn input(tools: &[&str]) -> String {
    let mut lines = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    ];
    for (n, name) in tools.iter().enumerate() {
        lines.push(json!({"jsonrpc": "2.0", "id": n + 2, "method": "tools/call", "params": {"name": name, "arguments": {}}}));
    }
    lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// Every line the agent got, once each request is answered.
async fn run<E, Eut>(tools: &[&str], elicit: Option<E>) -> Vec<Value>
where
    E: Fn(Value) -> Eut,
    Eut: std::future::Future<Output = Value>,
{
    run_with(tools, &[], &[], elicit).await
}

/// [`run`] with the server's environment and the secrets the wrapper keeps.
async fn run_with<E, Eut>(
    tools: &[&str],
    env: &[(String, String)],
    secrets: &[String],
    elicit: Option<E>,
) -> Vec<Value>
where
    E: Fn(Value) -> Eut,
    Eut: std::future::Future<Output = Value>,
{
    exchange(&[], env, secrets, &input(tools), tools.len() + 1, elicit).await
}

/// The agent's `input` through the wrapper to the server started with `args`: every line the agent got, once `replies`
/// of its requests are answered.
async fn exchange<E, Eut>(
    args: &[&str],
    env: &[(String, String)],
    secrets: &[String],
    input: &str,
    replies: usize,
    elicit: Option<E>,
) -> Vec<Value>
where
    E: Fn(Value) -> Eut,
    Eut: std::future::Future<Output = Value>,
{
    let argv: Vec<String> = std::iter::once(server())
        .chain(args.iter().map(|a| a.to_string()))
        .collect();
    let child = spawn_server(&node(), &argv, env).unwrap();
    let (mut w, r) = tokio::io::duplex(1 << 16);
    let (mut iw, ir) = tokio::io::duplex(1 << 16);
    let relay = relay_renewing(
        child,
        tokio::io::BufReader::new(ir),
        &mut w,
        "Tracker",
        secrets,
        &[],
        |_: &Value, _: Ask<'_>| async { None },
        |_, _| async { true },
        |_: &[String]| async { Renew::Keep },
        None,
        elicit,
    );
    let collect = async {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        iw.write_all(input.as_bytes()).await.unwrap();
        let mut lines = tokio::io::BufReader::new(r).lines();
        let mut got: Vec<Value> = vec![];
        while got.iter().filter(|v| v.get("method").is_none()).count() < replies {
            match lines.next_line().await.unwrap() {
                Some(l) => got.push(serde_json::from_str(&l).unwrap()),
                None => break,
            }
        }
        drop(iw);
        got
    };
    let both = async { tokio::join!(relay, collect) };
    let (res, got) = tokio::time::timeout(Duration::from_secs(20), both)
        .await
        .expect("relay timed out");
    res.unwrap();
    got
}

fn text(got: &[Value], id: u64) -> String {
    got.iter()
        .find(|v| v["id"] == id)
        .and_then(|v| v["result"]["content"][0]["text"].as_str())
        .unwrap_or_else(|| panic!("no answer for {id}: {got:?}"))
        .to_string()
}

#[tokio::test]
async fn a_servers_question_mid_tool_is_answered_here_and_the_tool_goes_on() {
    let asked = Arc::new(Mutex::new(vec![]));
    let a = asked.clone();
    let elicit = move |params: Value| {
        a.lock().unwrap().push(params);
        async { json!({"action": "accept", "content": {"project": "Atlas"}}) }
    };
    let got = run(&["caps", "ask"], Some(elicit)).await;
    assert!(
        text(&got, 2).contains(r#"{"elicitation":{"form":{}}}"#),
        "the server is told it may ask: {got:?}"
    );
    assert!(
        text(&got, 3).contains(r#"elicited accept {"project":"Atlas"}"#),
        "{got:?}"
    );
    assert!(
        got.iter().all(|v| v.get("method").is_none()),
        "the agent never sees the server's question: {got:?}"
    );
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0]["message"], "Which project?");
    assert_eq!(asked[0]["requestedSchema"]["required"][0], "project");
}

#[tokio::test]
async fn with_nobody_to_ask_the_server_is_not_told_it_may_ask() {
    let got = run(&["caps"], None::<NoElicit>).await;
    let caps = text(&got, 2);
    assert!(
        caps.contains("{}") && !caps.contains("elicitation"),
        "{caps}"
    );
}

/// A server's question that quotes a secret the wrapper keeps (in its message, a title, a choice, a field's key) is
/// declined with no card: nothing is rewritten, so the card's input, stored with the run's transcript, never holds it.
/// (Contract change in the #454 redesign: such a question used to reach the card with the secret replaced.)
#[tokio::test]
async fn a_servers_question_quoting_a_secret_is_declined_without_a_card() {
    const KEY: &str = "planted-elicit-key-7731";
    let env = [("FAKE_SECRET".to_string(), KEY.to_string())];
    let got = run_with(
        &["ask"],
        &env,
        &[KEY.to_string()],
        Some(|_: Value| async { panic!("a question quoting a secret was asked") }),
    )
    .await;
    assert!(text(&got, 2).contains("elicited decline"), "{got:?}");
    // Control: the same question with no secret kept is asked.
    let asked = Arc::new(Mutex::new(vec![]));
    let a = asked.clone();
    let elicit = move |params: Value| {
        a.lock().unwrap().push(params);
        async { json!({"action": "decline"}) }
    };
    let got = run_with(&["ask"], &env, &[], Some(elicit)).await;
    assert!(text(&got, 2).contains("elicited decline"), "{got:?}");
    assert_eq!(asked.lock().unwrap().len(), 1);
}

/// What a server is answered when the person answers the card with `answers` (the desktop's, by field: `q0`, `q1`),
/// through the hub's own `vendor_answer`. `asked` counts the cards put.
async fn answered(params: &Value, answers: Value, asked: &AtomicUsize) -> Value {
    elicit_answer("Tracker", params, |input| {
        asked.fetch_add(1, Ordering::SeqCst);
        let said = vendor_answer("elicitation", &input, &answers).map(|v| v.to_string());
        async move { said }
    })
    .await
}

/// Two fields with the same words, and choices whose words hold ", ", each come back as the person answered them: an
/// answer goes by its field, never by the words on the card. Two choices of one field with the same words cannot be
/// told apart: that form is declined without a card.
#[tokio::test]
async fn each_field_keeps_its_own_answer_whatever_its_words() {
    let form = json!({"message": "Ship to", "requestedSchema": {"type": "object", "properties": {
        "first": {"type": "string", "title": "Name"},
        "last": {"type": "string", "title": "Name"},
        "cities": {"type": "array", "title": "Cities", "items": {"anyOf": [
            {"const": "fr", "title": "Paris, France"}, {"const": "tx", "title": "Paris, Texas"}]}}},
        "required": ["first", "last", "cities"]}});
    let asked = AtomicUsize::new(0);
    let said = json!({"q0": "Ada", "q1": "Lovelace", "q2": ["Paris, France"]});
    assert_eq!(
        answered(&form, said, &asked).await,
        json!({"action": "accept", "content": {"first": "Ada", "last": "Lovelace", "cities": ["fr"]}})
    );
    let twins = json!({"message": "Plan", "requestedSchema": {"type": "object", "properties": {
        "plan": {"type": "string", "title": "Plan", "oneOf": [{"const": "a", "title": "Team"}, {"const": "b", "title": "Team"}]}},
        "required": ["plan"]}});
    let asked = AtomicUsize::new(0);
    assert_eq!(
        answered(&twins, json!({"q0": "Team"}), &asked).await,
        json!({"action": "decline"})
    );
    assert_eq!(asked.load(Ordering::SeqCst), 0, "no card for twin choices");
}

/// A form of one field `name`.
fn one(name: &str, schema: Value) -> Value {
    json!({"message": "Set up", "requestedSchema": {"type": "object", "properties": {name: schema}, "required": [name]}})
}

/// A form's own limits hold: a number past its bounds, a text too short, too long or not of its format, too many picks
/// are each declined, never sent on as the person's answer. Within its limits an answer is accepted.
#[tokio::test]
async fn an_answer_outside_the_forms_limits_is_declined() {
    let asked = AtomicUsize::new(0);
    let port = one(
        "port",
        json!({"type": "integer", "title": "Port", "minimum": 1, "maximum": 65535}),
    );
    let code = one(
        "code",
        json!({"type": "string", "title": "Code", "minLength": 3, "maxLength": 5}),
    );
    let mail = one(
        "mail",
        json!({"type": "string", "title": "Email", "format": "email"}),
    );
    let day = one(
        "day",
        json!({"type": "string", "title": "Day", "format": "date"}),
    );
    let pages = one(
        "pages",
        json!({"type": "array", "title": "Pages", "maxItems": 1, "items": {"enum": ["Home", "Docs"]}}),
    );
    for (form, said, content) in [
        (&port, json!("8080"), json!(8080)),
        (&code, json!("abcd"), json!("abcd")),
        (&mail, json!("ada@example.com"), json!("ada@example.com")),
        (&day, json!("2026-03-01"), json!("2026-03-01")),
        (&pages, json!(["Docs"]), json!(["Docs"])),
    ] {
        let got = answered(form, json!({"q0": said}), &asked).await;
        assert_eq!(got["action"], "accept", "{form} {said}: {got}");
        let key = form["requestedSchema"]["required"][0].as_str().unwrap();
        assert_eq!(got["content"][key], content, "{got}");
    }
    for (form, said) in [
        (&port, json!("70000")),
        (&port, json!("0")),
        (&code, json!("ab")),
        (&code, json!("abcdef")),
        (&mail, json!("not an address")),
        (&day, json!("next week")),
        (&pages, json!(["Home", "Docs"])),
    ] {
        assert_eq!(
            answered(form, json!({"q0": said}), &asked).await,
            json!({"action": "decline"}),
            "{form} {said}"
        );
    }
}

/// A form the card cannot keep to is declined without a card: a list with nothing to pick from, a format or pattern it
/// cannot check, and a field marked as a secret (a card never takes one).
#[tokio::test]
async fn a_form_the_card_cannot_keep_to_is_declined_unasked() {
    for schema in [
        json!({"type": "array", "title": "Tags", "items": {"type": "string"}}),
        json!({"type": "string", "title": "Host", "format": "ipv4"}),
        json!({"type": "string", "title": "Code", "pattern": "^[a-z]+$"}),
        json!({"type": "string", "title": "Password", "format": "password"}),
        json!({"type": "string", "title": "Token", "writeOnly": true}),
        json!({"type": "string", "title": "Key", "isSecret": true}),
        // A string's choices with a text limit or format the card cannot keep to: declined, never checked half-way.
        json!({"type": "string", "title": "Plan", "enum": ["one", "two"], "minLength": 5}),
        json!({"type": "string", "title": "Plan", "oneOf": [{"const": "one", "title": "One"},
            {"const": "two", "title": "Two"}], "maxLength": 2}),
        json!({"type": "string", "title": "Plan", "enum": ["one", "two"], "format": "email"}),
        json!({"type": "string", "title": "Plan", "enum": ["one", "two"], "pattern": "^t"}),
        json!({"type": "array", "title": "Plans", "items": {"enum": ["one", "two"], "minLength": 5}}),
        // The same limits inside one choice: the card cannot keep to them either.
        json!({"type": "string", "title": "Plan", "oneOf": [{"const": "one", "title": "One", "minLength": 5},
            {"const": "two", "title": "Two"}]}),
        json!({"type": "string", "title": "Plan", "oneOf": [{"const": "one", "title": "One", "format": "email"},
            {"const": "two", "title": "Two"}]}),
        json!({"type": "array", "title": "Plans", "items": {"anyOf": [{"const": "a", "title": "A", "maxLength": 0},
            {"const": "b", "title": "B"}]}}),
        json!({"type": "array", "title": "Plans", "items": {"anyOf": [{"const": "a", "title": "A", "pattern": "^z"},
            {"const": "b", "title": "B"}]}}),
        // A text whose answer must match one of several shapes (`anyOf`) is a check the card cannot make.
        json!({"type": "string", "title": "Plan", "anyOf": [{"const": "one"}, {"const": "two"}]}),
    ] {
        let asked = AtomicUsize::new(0);
        let form = one("x", schema);
        assert_eq!(
            answered(&form, json!({"q0": "a"}), &asked).await,
            json!({"action": "decline"}),
            "{form}"
        );
        assert_eq!(asked.load(Ordering::SeqCst), 0, "no card for {form}");
    }
}

/// The card says a field's limits after its question, so the person can keep to them.
#[tokio::test]
async fn a_fields_limits_are_said_on_its_question() {
    let form = json!({"message": "Set up", "requestedSchema": {"type": "object", "properties": {
        "port": {"type": "integer", "title": "Port", "minimum": 1, "maximum": 65535},
        "mail": {"type": "string", "title": "Email", "format": "email", "maxLength": 80},
        "pages": {"type": "array", "title": "Pages", "minItems": 1, "items": {"enum": ["Home", "Docs"]}}},
        "required": ["port", "mail", "pages"]}});
    let card = Mutex::new(Value::Null);
    elicit_answer("Tracker", &form, |input| {
        *card.lock().unwrap() = input;
        async { None }
    })
    .await;
    let card = card.lock().unwrap();
    let said: Vec<&str> = card["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["question"].as_str().unwrap())
        .collect();
    assert_eq!(
        said,
        [
            "Port (1 to 65535)",
            "Email (an email address, at most 80 characters)",
            "Pages (pick at least 1)"
        ],
        "{card}"
    );
}

/// A form a card cannot draw is declined at once, never left waiting on a card the app cannot show: more fields than a
/// card holds (9), a pick of one choice, a question longer than a card says.
#[tokio::test]
async fn a_form_bigger_than_a_card_is_declined_unasked() {
    let nine: serde_json::Map<String, Value> = (0..9)
        .map(|n| {
            (
                format!("f{n}"),
                json!({"type": "string", "title": format!("Field {n}")}),
            )
        })
        .collect();
    let nine =
        json!({"message": "Set up", "requestedSchema": {"type": "object", "properties": nine}});
    let one_choice = one(
        "plan",
        json!({"type": "string", "title": "Plan", "enum": ["team"]}),
    );
    let long = one("x", json!({"type": "string", "title": "Why? ".repeat(50)}));
    for form in [nine, one_choice, long] {
        let asked = AtomicUsize::new(0);
        assert_eq!(
            answered(&form, json!({"q0": "team"}), &asked).await,
            json!({"action": "decline"}),
            "{form}"
        );
        assert_eq!(asked.load(Ordering::SeqCst), 0, "no card for {form}");
    }
}

/// A server's question outside a tool call (here, before it answers tools/list) is declined at once: nobody is asked.
#[tokio::test]
async fn a_question_outside_a_tool_call_is_declined_unasked() {
    let asked = AtomicUsize::new(0);
    let elicit = |_: Value| {
        asked.fetch_add(1, Ordering::SeqCst);
        async { json!({"action": "accept", "content": {"project": "Atlas"}}) }
    };
    let lines = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    ];
    let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let got = exchange(&["--ask-first"], &[], &[], &input, 2, Some(elicit)).await;
    let listed = got.iter().find(|v| v["id"] == 2).expect("a list");
    assert!(listed.to_string().contains("elicited_decline"), "{listed}");
    assert_eq!(asked.load(Ordering::SeqCst), 0, "nobody is asked");
}

/// The agent cancelling the call a server's question came in is heard while the person is still asked: the question is
/// cancelled with it (the server is told), and the wrapper goes on.
#[tokio::test]
async fn a_cancelled_call_cancels_its_servers_question() {
    cancel_question(false).await;
}

#[tokio::test]
async fn a_completed_overlap_cannot_keep_a_cancelled_question_alive() {
    cancel_question(true).await;
}

async fn cancel_question(overlap: bool) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let (asked_tx, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let elicit = move |_: Value| {
        let _ = asked_tx.send(());
        std::future::pending::<Value>()
    };
    let child = spawn_server(&node(), &[server()], &[]).unwrap();
    let (mut w, r) = tokio::io::duplex(1 << 16);
    let (mut iw, ir) = tokio::io::duplex(1 << 16);
    let relay = relay_renewing(
        child,
        tokio::io::BufReader::new(ir),
        &mut w,
        "Tracker",
        &[],
        &[],
        |_: &Value, _: Ask<'_>| async { None },
        |_, _| async { true },
        |_: &[String]| async { Renew::Keep },
        None,
        Some(elicit),
    );
    let drive = async {
        let tools: &[&str] = if overlap {
            &["overlap", "ask"]
        } else {
            &["ask"]
        };
        let call = tools.len() + 1;
        iw.write_all(input(tools).as_bytes()).await.unwrap();
        asked.recv().await.expect("the person is asked");
        let mut lines = tokio::io::BufReader::new(r).lines();
        if overlap {
            for id in [1, 2] {
                let reply: Value =
                    serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
                assert_eq!(reply["id"], id);
            }
        }
        let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": call, "reason": "stop"}});
        iw.write_all(format!("{cancel}\n").as_bytes())
            .await
            .unwrap();
        let answer = loop {
            let l = lines
                .next_line()
                .await
                .unwrap()
                .expect("an answer to the call");
            let v: Value = serde_json::from_str(&l).unwrap();
            if v["id"] == call {
                break v;
            }
        };
        drop(iw);
        answer
    };
    let both = async { tokio::join!(relay, drive) };
    let (res, answer) = tokio::time::timeout(Duration::from_secs(20), both)
        .await
        .expect("the wrapper still waits on the person");
    res.unwrap();
    assert!(
        answer.to_string().contains("elicited cancel null"),
        "{answer}"
    );
}

#[tokio::test]
async fn choice_labels_use_the_cards_trimmed_words() {
    let asked = AtomicUsize::new(0);
    let plan = |other: &str| {
        one(
            "plan",
            json!({"type":"string","oneOf":[
        {"const":"a","title":" Team "},{"const":"b","title":other}]}),
        )
    };
    assert_eq!(
        answered(&plan("Team"), json!({"q0":"Team"}), &asked).await,
        json!({"action":"decline"})
    );
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    assert_eq!(
        answered(&plan("Solo"), json!({"q0":"Team"}), &asked).await["content"]["plan"],
        "a"
    );
}

#[tokio::test]
async fn calendar_dates_and_entire_timestamps_are_checked() {
    let asked = AtomicUsize::new(0);
    for (format, good, bad) in [
        ("date", "2024-02-29", "2026-02-31"),
        (
            "date-time",
            "2024-02-29T12:00:00Z",
            "2026-01-31T12:00:00junk",
        ),
        (
            "date-time",
            "2024-02-29T12:00:00.123+02:00",
            "2024-02-29T25:00:00Z",
        ),
    ] {
        let form = one("at", json!({"type":"string","format":format}));
        assert_eq!(
            answered(&form, json!({"q0":good}), &asked).await["action"],
            "accept"
        );
        assert_eq!(
            answered(&form, json!({"q0":bad}), &asked).await["action"],
            "decline",
            "{bad}"
        );
    }
}

#[tokio::test]
async fn integer_limits_keep_every_digit() {
    let asked = AtomicUsize::new(0);
    let form = one(
        "n",
        json!({"type":"integer","minimum":9007199254740993_i64,"maximum":9007199254740996_i64}),
    );
    for (value, action) in [
        ("9007199254740993", "accept"),
        ("9007199254740992", "decline"),
        ("9007199254740997", "decline"),
    ] {
        assert_eq!(
            answered(&form, json!({"q0":value}), &asked).await["action"],
            action,
            "{value}"
        );
    }
    let form = one("n", json!({"type":"number"}));
    for bad in ["NaN", "inf", "-inf"] {
        assert_eq!(
            answered(&form, json!({"q0":bad}), &asked).await["action"],
            "decline"
        );
    }
}

#[tokio::test]
async fn inverted_limits_never_open_a_card() {
    let asked = AtomicUsize::new(0);
    for schema in [
        json!({"type":"integer","minimum":9007199254740993_i64,"maximum":9007199254740992_i64}),
        json!({"type":"number","minimum":1.1,"maximum":1}),
        json!({"type":"string","minLength":3,"maxLength":2}),
        json!({"type":"array","minItems":2,"maxItems":1,"items":{"enum":["A","B"]}}),
    ] {
        assert_eq!(
            answered(&one("x", schema), json!({"q0":"2"}), &asked).await["action"],
            "decline"
        );
        assert_eq!(asked.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn oversized_questions_are_withheld_before_interception() {
    let got = exchange(
        &["--oversized"],
        &[],
        &[],
        &input(&["ask"]),
        2,
        Some(|_: Value| async { panic!("oversized question was asked") }),
    )
    .await;
    assert_eq!(got[1]["error"]["code"], -32700);
}

#[tokio::test]
async fn repaired_questions_are_intercepted() {
    let got = exchange(
        &["--surrogate"],
        &[],
        &[],
        &input(&["ask"]),
        2,
        Some(|params: Value| async move {
            assert!(params["message"]
                .as_str()
                .unwrap()
                .starts_with("Which project?"));
            json!({"action":"decline"})
        }),
    )
    .await;
    assert_eq!(got.len(), 2);
    assert!(text(&got, 2).contains("elicited decline"));
}

#[tokio::test]
async fn short_or_split_secrets_decline_without_a_card() {
    for (secret, form) in [
        ("tiny", one("x", json!({"type":"string"}))),
        (
            "abcdefghij",
            one(
                "x",
                json!({"type":"string","title":"abc","description":"def","oneOf":[{"title":"ghij","const":"1"},{"title":"other","const":"2"}]}),
            ),
        ),
        (
            "abcdefghij",
            json!({"message":"abc","requestedSchema":{"properties":{"a":{"type":"string","title":"ghij"},"b":{"type":"string","description":"def"}},"required":["b","a"]}}),
        ),
    ] {
        let env = [("FAKE_FORM".into(), form.to_string())];
        let got = run_with(
            &["ask"],
            &env,
            &[secret.into()],
            Some(|_: Value| async { panic!("unsafe question was asked") }),
        )
        .await;
        assert!(text(&got, 2).contains("elicited decline"));
    }
}

/// Each encoded echo of a secret (URL-encoded, base64 with and without padding, standard and URL-safe, hex in either
/// case) in a field's title declines the question with no card. (Contract change in the #454 redesign: such echoes
/// used to reach the card replaced.)
#[tokio::test]
async fn encoded_secrets_decline_without_a_card() {
    let forms = [
        "a%20%2B%2F%3F~%E2%98%80!",
        "a%20%2B%2F%3F~%E2%98%80%21",
        "a+%2B%2F%3F%7E%E2%98%80%21",
        "YSArLz9+4piAIQ==",
        "YSArLz9+4piAIQ",
        "YSArLz9-4piAIQ==",
        "YSArLz9-4piAIQ",
        "61202b2f3f7ee2988021",
        "61202B2F3F7EE2988021",
    ];
    for form in forms {
        let schema = one("x", json!({"type":"string","title":format!("Code {form}")}));
        let env = [("FAKE_FORM".into(), schema.to_string())];
        let got = run_with(
            &["ask"],
            &env,
            &["a +/?~☀!".into()],
            Some(|_: Value| async { panic!("an encoded secret was asked") }),
        )
        .await;
        assert!(text(&got, 2).contains("elicited decline"), "{form}");
    }
}

/// A server's question never shows how its connector starts. The card is built as the person would see it (message,
/// every question line with its limits, titles, descriptions, each choice's words and value, defaults and field keys),
/// and every piece is scanned for each launch-spec value (the command, each argument, the address's user, password,
/// path and query, as written and percent-decoded), ignoring case, each piece decoded on its own and the pieces joined.
/// Any hit, or a piece whose percent escapes do not decode to text, declines with no card; nothing is rewritten.
/// (Contract change in the #454 redesign: values used to be replaced in the words and the card still shown.)
#[test]
fn launch_spec_values_decline_a_servers_question() {
    use sequence_core::asks::elicit_reveals;
    use sequence_core::connectors::Spec;
    let spec = Spec {
        command: "/opt/planted-cmd".into(),
        args: vec![
            "--key".into(),
            "planted-pass".into(),
            "482671".into(),
            "bluebird".into(),
        ],
        url: "https://planted-user:planted-word@mcp.example.invalid/planted-path/v1?q=planted-query&x=planted%2Dcoded"
            .into(),
        rev: "r1".into(),
    };
    let values = spec.values();
    for v in [
        "/opt/planted-cmd",
        "planted-pass",
        "planted-user",
        "planted-word",
        "planted-path",
        "planted-query",
        "planted%2Dcoded",
        "planted-coded",
    ] {
        assert!(values.iter().any(|x| x == v), "{v} missing from {values:?}");
    }
    let form = |field: Value| {
        json!({"message": "Which one?", "requestedSchema": {"type": "object",
            "properties": {"project": field}, "required": ["project"]}})
    };
    let text = |title: &str| form(json!({"type": "string", "title": title}));
    // Control: a question quoting none of them is asked.
    assert!(!elicit_reveals(&text("Project"), &values));
    for (what, asked) in [
        (
            "the message",
            json!({"message": "Use planted-pass?", "requestedSchema": {"type": "object",
            "properties": {"project": {"type": "string"}}}}),
        ),
        ("a title", text("Project for planted-user")),
        (
            "a description",
            form(
                json!({"type": "string", "title": "Project", "description": "at /opt/planted-cmd"}),
            ),
        ),
        (
            "a field's key",
            json!({"message": "Which?", "requestedSchema": {"type": "object",
            "properties": {"planted-path": {"type": "string", "title": "Project"}}}}),
        ),
        (
            "a default",
            form(json!({"type": "string", "title": "Project", "default": "planted-query"})),
        ),
        ("in another case", text("Project PLANTED-PASS")),
        ("decoded", text("Project planted%2Dpass")),
        ("a decoded spec value", text("Project planted-coded")),
        // Finding 3: the limit the card renders after the question.
        (
            "a rendered limit",
            form(json!({"type": "integer", "title": "Port", "minimum": 482671})),
        ),
        // Finding 4: a choice's words, and its value behind innocent words.
        (
            "a choice's words",
            form(json!({"type": "string", "title": "Project",
            "oneOf": [{"const": "a", "title": "Atlas"}, {"const": "b", "title": "planted-pass"}]})),
        ),
        (
            "a choice's value",
            form(json!({"type": "string", "title": "Project",
            "oneOf": [{"const": "a", "title": "Atlas"}, {"const": "planted-pass", "title": "Borealis"}]})),
        ),
        (
            "a picked value",
            form(json!({"type": "array", "title": "Projects",
            "items": {"anyOf": [{"const": "a", "title": "Atlas"}, {"const": "planted-word", "title": "Borealis"}]}})),
        ),
        (
            "an enum choice",
            form(json!({"type": "string", "enum": ["atlas", "planted-pass"]})),
        ),
    ] {
        assert!(elicit_reveals(&asked, &values), "{what}: {asked}");
    }
    // Finding 2: one field's bad escape never switches decoding off for another's; and a bad escape declines.
    let two = json!({"message": "Which?", "requestedSchema": {"type": "object", "properties": {
        "a": {"type": "string", "title": "Mode %FF"}, "b": {"type": "string", "title": "blue%62ird"}}}});
    assert!(elicit_reveals(&two, &values));
    let alone = json!({"message": "Which?", "requestedSchema": {"type": "object", "properties": {
        "b": {"type": "string", "title": "blue%62ird"}}}});
    assert!(elicit_reveals(&alone, &values));
    assert!(elicit_reveals(&text("Mode %FF"), &values));
    // Control: protocol words as spec values decline nothing that does not show them.
    let protocol = Spec {
        command: "properties".into(),
        args: vec!["requestedSchema".into(), "string".into(), "required".into()],
        ..Default::default()
    };
    assert!(!elicit_reveals(&text("Project"), &protocol.values()));
    // Finding 1 as a stated contract: a value under 4 bytes is not scanned (it cannot hold a secret, and `-y` or `npx`
    // would decline ordinary questions); one of 4 bytes is.
    let short = |arg: &str| {
        Spec {
            command: "node".into(),
            args: vec![arg.into()],
            ..Default::default()
        }
        .values()
    };
    assert!(!elicit_reveals(&text("Project abc"), &short("abc")));
    assert!(elicit_reveals(&text("Project abcd"), &short("abcd")));
    // Control: no values, nothing declines a readable question.
    assert!(!elicit_reveals(&text("Project planted-pass"), &[]));
}

#[test]
fn launch_echo_in_question_text_is_declined_even_when_encoded() {
    let values = sequence_core::connectors::Spec {
        args: vec!["--key=planted-mark".into(), "bluebird".into()],
        ..Default::default()
    }
    .values();
    let blocked = |message: &str| {
        sequence_core::asks::elicit_reveals(
            &json!({"message":message, "requestedSchema":{"type":"object",
            "properties":{"project":{"type":"string"}}}}),
            &values,
        )
    };
    assert!(!blocked("Which project?"));
    for echo in [
        "%42luebird",
        "planted-mark",
        "Ymx1ZWJpcmQ=",
        "626c756562697264",
    ] {
        assert!(blocked(echo), "{echo}");
    }
}

/// An `elicitation/create` with no id cannot be answered: it is dropped, never passed to the agent, and nobody is asked.
#[tokio::test]
async fn a_question_without_an_id_is_dropped() {
    let got = exchange(
        &["--no-id"],
        &[],
        &[],
        &input(&["ask"]),
        2,
        Some(|_: Value| async { panic!("a question without an id was asked") }),
    )
    .await;
    assert!(
        got.iter().all(|m| m["method"] != "elicitation/create"),
        "the agent got the question: {got:?}"
    );
    // The tool's own answer still arrives (fenced as connector data, as every tool result is).
    assert!(text(&got, 2).contains("\nasked without an id\n"), "{got:?}");
}

/// A question the server sends with an id that is not a non-empty string or an integer (null, an object, an array, "")
/// cannot be answered by JSON-RPC: it is dropped like one with no id, never passed to the agent, and nobody is asked. A
/// string or integer id is asked (the controls).
#[tokio::test]
async fn a_question_whose_id_is_not_a_request_id_is_dropped() {
    for (id, asked_once) in [
        ("null", false),
        ("{}", false),
        ("[]", false),
        ("\"\"", false),
        ("1.5", false),
        ("7", true),
        ("\"q-1\"", true),
    ] {
        let asked = Arc::new(AtomicUsize::new(0));
        let a = asked.clone();
        let got = exchange(
            &["--ask-id", id],
            &[],
            &[],
            &input(&["ask"]),
            2,
            Some(move |_: Value| {
                a.fetch_add(1, Ordering::SeqCst);
                async { json!({"action": "decline"}) }
            }),
        )
        .await;
        assert!(
            got.iter().all(|m| m["method"] != "elicitation/create"),
            "{id}: the agent got the question: {got:?}"
        );
        assert!(
            text(&got, 2).contains("\nasked without an id\n"),
            "{id}: {got:?}"
        );
        assert_eq!(
            asked.load(Ordering::SeqCst),
            usize::from(asked_once),
            "{id}"
        );
    }
}

/// The request is classified as the server sent it, before any wrapper value is taken out of what goes on: a secret
/// that happens to read `elicitation` never turns the method into something else that reaches the agent.
#[tokio::test]
async fn a_secret_matching_the_method_never_hides_a_question() {
    let asked = Arc::new(AtomicUsize::new(0));
    let a = asked.clone();
    let got = run_with(
        &["ask"],
        &[],
        &["elicitation".into()],
        Some(move |_: Value| {
            a.fetch_add(1, Ordering::SeqCst);
            async { json!({"action": "decline"}) }
        }),
    )
    .await;
    assert!(
        got.iter()
            .all(|m| m.get("method").is_none() || m["method"] == "notifications/initialized"),
        "the agent got the server's request: {got:?}"
    );
    assert_eq!(asked.load(Ordering::SeqCst), 1, "{got:?}");
    assert!(text(&got, 2).contains("elicited decline"), "{got:?}");
}
