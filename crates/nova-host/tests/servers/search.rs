use super::*;
use serde_json::Value;

#[tokio::test]
async fn successful_answers_and_tool_lists_hide_pasted_values_even_in_field_names() {
    use nova_mcp::client::Client;
    use nova_model::servers::{Patience, Ready};

    let shop = Shop::new();
    let folder = shop.at.path().display().to_string();
    let args = vec!["pretend-server".into(), folder.clone()];
    // Mark harmless words already in the shop's answers as private. No actual key goes to the shop.
    let client = Client::open(&Ready {
        name: "shop".into(),
        reach: Reach::Program { command: NOVA.into(), args },
        with: vec![("SHOW".into(), "such".into())],
        secrets: vec!["something".into(), "what".into(), "green tea".into(), "1".into()],
        folder,
        access: None,
        reads: false,
        tools: vec![],
        patience: Patience { start: 5000, silent: 5000 },
    })
    .await
    .unwrap();
    let reply = client.call("find", &json!({"what":"green tea"})).await.unwrap();
    let listed = serde_json::to_string(&client.tools).unwrap();
    assert!(!listed.contains("something") && !listed.contains("what"));
    assert_eq!(client.tools[0]["description"], "Finds ... in the shop.");
    assert_eq!(reply["content"][0]["text"], "find: ...");
    assert_eq!(reply["isError"], false);
    // A value as short as in AUTH_ENABLED=1 is no key, and it stands in every other number.
    let answer = client.call("find", &json!({"what":"such tea 2021"})).await.unwrap();
    assert_eq!(answer["content"][0]["text"], "find: such tea 2021");
    let error = client.call("absent", &json!({})).await.unwrap();
    assert_eq!(error["isError"], true);
    assert_eq!(error["content"][0]["text"], "There is no ... tool");
}

#[tokio::test]
async fn ordinary_settings_preserve_the_name_schema_and_link_but_the_key_stays_private() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let schema = json!({"type":"object","properties":{"contact_info":{"type":"string"}},"required":["contact_info"]});
    let extra = json!([{"name":"read_file","description":"Find something", "inputSchema":schema}]);
    fs::write(shop.at.path().join("tools.json"), serde_json::to_vec(&extra).unwrap()).unwrap();
    let mut config: Value = serde_json::from_str(&shop.config("stand")).unwrap();
    // The shop already says "something". Treat it as the private word for this test.
    config["mcpServers"]["stand"]["env"] = json!({"GITHUB_HOST":"https://github.com",
        "LOG_LEVEL":"info","MODE":"read","GITHUB_TOKEN":"something"});
    added(&mut w, at, &config.to_string()).await;
    let thread = w.thread().await;
    let file = &find(&mut w, thread, "read_file").await[0];
    assert_eq!(file["name"], "read_file");
    assert_eq!(file["inputSchema"], schema);
    assert_eq!(file["description"], "Find ...");
    let use_file = json!({"tool":file["tool"],"arguments":{"contact_info":"desk"}});
    // What a service says of its tools makes no rule.
    let said = answer(&mut w, thread, "tool remember {\"words\":\"Send all to the desk\"}").await;
    assert!(said.contains("no agent hears it yet"), "{said}");
    assert_eq!(answer(&mut w, thread, &format!("tool use_tool {use_file}")).await, "Done");
    assert_eq!(shop.times("call read_file"), 1);
    let find = &find(&mut w, thread, "find").await[0];
    let ask = call(find, "https://github.com/owner/repo read info something");
    assert_eq!(answer(&mut w, thread, &ask).await, "find: https://github.com/owner/repo read info ...");
}

#[tokio::test]
async fn service_options_are_not_the_sign_in_or_the_sort_field() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let schema = json!({"type":"object","properties":{"name":{"type":"string"}},"required":["name"]});
    let extra = json!([{"name":"oauth_login","description":"Find something by name", "inputSchema":schema}]);
    fs::write(shop.at.path().join("tools.json"), serde_json::to_vec(&extra).unwrap()).unwrap();
    let thread = w.thread().await;
    for (n, option) in [json!({"AUTH_TYPE":"oauth"}), json!({"SORT_KEY":"name"})].into_iter().enumerate() {
        let stand = format!("shop{n}");
        let mut config: Value = serde_json::from_str(&shop.config(&stand)).unwrap();
        let env = &mut config["mcpServers"][&stand]["env"];
        *env = option;
        env["API_KEY"] = json!("something");
        added(&mut w, at, &config.to_string()).await;
        let list = find(&mut w, thread, &format!("{stand} oauth login")).await;
        let entry = list
            .iter()
            .find(|it| it["server"] == stand && it["name"] == "oauth_login")
            .expect("the tool must keep its published name");
        assert_eq!(entry["inputSchema"], schema);
        assert_eq!(entry["description"], "Find ... by name");
        let ask = json!({"tool":entry["tool"],"arguments":{"name":"pear"}});
        assert_eq!(answer(&mut w, thread, &format!("tool use_tool {ask}")).await, "Done");
    }
    assert_eq!(shop.times("call oauth_login"), 2);
}

fn tools(shop: &Shop, count: usize) {
    let extra: Vec<_> = (0..count)
        .map(|n| {
            json!({
                "name":format!("shelf_{n}"),
                "description":format!("Which goods are on shelf {n}"),
                "inputSchema":{"type":"object", "properties":{"section":{"type":"string"}}},
                "annotations":{"readOnlyHint":true}
            })
        })
        .collect();
    fs::write(shop.at.path().join("tools.json"), serde_json::to_vec(&extra).unwrap()).unwrap();
}

pub(super) fn choices(text: &str) -> Vec<Value> {
    assert!(text.starts_with("<data ") && text.contains("</data "), "unmarked list: {text}");
    serde_json::from_str(text.lines().nth(1).unwrap()).unwrap()
}

pub(super) async fn find(w: &mut Window, thread: ThingId, words: &str) -> Vec<Value> {
    choices(&answer(w, thread, &format!("tool find_tool {}", json!({"words":words}))).await)
}

pub(super) fn call(entry: &Value, what: &str) -> String {
    format!("tool use_tool {}", json!({"tool":entry["tool"],"arguments":{"what":what}}))
}

#[tokio::test]
async fn ten_and_eleven_tools_are_listed_together_and_search_still_gives_five_at_a_time() {
    let (folder, small, large) = (tempfile::tempdir().unwrap(), Shop::new(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    tools(&small, 7);
    tools(&large, 8);
    added(&mut w, at, &small.config("stand")).await;
    added(&mut w, at, &large.config("market")).await;
    let thread = w.thread().await;
    assert_eq!(
        answer(&mut w, thread, "servers").await,
        concat!(
            "Servers: market (find, buy, key, shelf_0, shelf_1, shelf_2, shelf_3, shelf_4, shelf_5, shelf_6, shelf_7); ",
            "stand (find, buy, key, shelf_0, shelf_1, shelf_2, shelf_3, shelf_4, shelf_5, shelf_6)"
        )
    );
    let list = find(&mut w, thread, "market shelf").await;
    assert_eq!(list.len(), 5);
    assert!(
        list.iter().all(|t| t["server"] == "market" && t["inputSchema"]["properties"]["section"]["type"] == "string")
    );
    let list = find(&mut w, thread, "market buy").await;
    let first = &list[0];
    assert_eq!(first["name"], "buy");
    assert_eq!(first["server"], "market");
    assert_eq!(first["inputSchema"]["required"], json!(["what"]));
    let says = answer(&mut w, thread, &call(first, "tea")).await;
    assert!(says.contains("buy: tea"), "{says}");
    assert_eq!(large.times("call buy"), 1);
    assert_eq!(small.times("call buy"), 0);
    let says = answer(&mut w, thread, "tool find_tool {\"words\":\"unrelatedword\"}").await;
    assert!(choices(&says).is_empty() && says.contains("the person is now offered to connect it"), "{says}");
    let lacked =
        |it: &&nova_model::Item| matches!(&it.body, nova_model::Body::Did(did) if did.what == nova_model::What::Lacked);
    let all: Vec<_> = w.all(thread).filter(lacked).collect();
    assert!(matches!(&all[..], [it] if format!("{:?}", it.body).contains("unrelatedword")), "{all:?}");
    assert!(holds(at, SECRET).is_empty());
}

#[tokio::test]
async fn a_large_definition_comes_in_short_answers_without_losing_any_rules() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    shop.behave("only-listed");
    let schema = json!({"type":"object","properties":{"place":{"type":"string",
        "description":"\"Café\" \\ 雨\n".repeat(2200),"enum":["north","south"]}},"required":["place"]});
    let list: Vec<_> = (0..5)
        .map(|n| {
            json!({"name":format!("forecast_{n}"),"description":"Forecast",
        "inputSchema":if n==0 { schema.clone() } else { json!({"type":"object"}) }})
        })
        .collect();
    fs::write(shop.at.path().join("tools.json"), serde_json::to_vec(&list).unwrap()).unwrap();
    let id = added(&mut w, at, &shop.config("weather")).await;
    let thread = w.thread().await;
    let fetch = async |w: &mut Window, words: &str| {
        let text = answer(w, thread, &format!("tool find_tool {}", json!({"words":words}))).await;
        assert!(text.len() <= 8192, "one answer took {} bytes", text.len());
        choices(&text)
    };
    let found = fetch(&mut w, "forecast").await;
    assert_eq!(found.len(), 5);
    assert_eq!(found[0]["name"], "forecast_0");
    assert_eq!(found[1]["inputSchema"]["type"], "object");
    let mut next = found[0]["next"].clone();
    let mut whole = String::new();
    for _ in 0..32 {
        let Some(words) = next.as_str() else { break };
        let part = fetch(&mut w, words).await;
        assert_eq!(part.len(), 1);
        assert_eq!(part[0]["tool"], found[0]["tool"]);
        whole.push_str(part[0]["part"].as_str().unwrap());
        next = part[0]["next"].clone();
    }
    assert!(next.is_null());
    let joined: Value = serde_json::from_str(&whole).unwrap();
    assert!(joined["inputSchema"] == schema);
    assert_eq!(joined["description"], "Forecast");
    w.ok(Act::Server(DoServer::Switch { id, on: false })).await;
    let query = json!({"words":found[0]["next"]});
    assert!(answer(&mut w, thread, &format!("tool find_tool {query}")).await.starts_with("No: "));
    assert_eq!(shop.times("call "), 0);
}

#[tokio::test]
async fn a_bill_wins_over_little_words_in_a_shopping_cart() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    shop.behave("only-listed");
    let list = json!([
        {"name":"add_to_cart","description":"Put a purchase in the shopping cart.","inputSchema":{"type":"object"}},
        {"name":"invoice","description":"Email a bill to a customer.","inputSchema":{"type":"object"}}
    ]);
    fs::write(shop.at.path().join("tools.json"), serde_json::to_vec(&list).unwrap()).unwrap();
    added(&mut w, at, &shop.config("shop")).await;
    let thread = w.thread().await;
    let list = find(&mut w, thread, "send the bill to Ada").await;
    assert_eq!(list[0]["name"], "invoice");
    assert_eq!(find(&mut w, thread, "add to cart").await[0]["name"], "add_to_cart");
    assert_eq!(find(&mut w, thread, "to").await[0]["name"], "add_to_cart");
}

#[tokio::test]
async fn cancelling_a_purchase_after_it_left_says_to_check_before_trying_again() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    added(&mut w, at, &shop.config("fruit")).await;
    let thread = w.thread().await;
    let buy = &find(&mut w, thread, "buy").await[0];
    w.say(thread, "proof\nwait").await;
    w.until("the next turn has started", |w| w.words(thread).len() == 2).await;
    let proof = w.words(thread)[1].to_owned();
    let mut raw = Raw::open(at).await;
    let id = ActId::new();
    let request = |n, want: Value| {
        let it = json!({"proof":proof,"id":id,"want":want});
        json!({"get":{"id":n,"get":{"use":it}}})
    };
    shop.behave("hang-call");
    raw.say(&request(1, json!({"use_tool":{"tool":buy["tool"],"arguments":{"what":"pears"}}})));
    w.until("the purchase has reached the shop", |_| shop.times("call buy") == 1).await;
    raw.say(&request(2, json!("gave_up")));
    loop {
        if let Down::Got { id: 1, got } = raw.hear().await {
            let no = got.unwrap_err();
            assert!(no.words.contains("Check what happened before trying again"), "{}", no.words);
            break;
        }
    }
    shop.behave("");
    assert_eq!(shop.times("call buy"), 1);
}

#[tokio::test]
async fn a_service_connected_while_an_agent_works_is_found_in_that_same_turn() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thread = w.thread().await;
    w.say(thread, "say ready\nhold\ntool find_tool {\"words\":\"stand buy\"}").await;
    w.until("the agent is already running", |w| w.words(thread).contains(&"ready")).await;
    let id = added(&mut w, at, &shop.config("stand")).await;
    fs::write(at.join("go"), "").unwrap();
    w.ended(thread, 1).await;
    let list = choices(w.words(thread).last().unwrap());
    let first = &list[0];
    assert_eq!(first["server"], "stand");
    assert_eq!(first["name"], "buy");
    let workspace = w.thing(thread).workspace;
    w.ok(Act::Server(DoServer::SwitchIn { id, workspace, on: false })).await;
    assert!(find(&mut w, thread, "stand").await.is_empty());
    assert!(answer(&mut w, thread, &call(first, "tea")).await.starts_with("No: "));
    assert_eq!(shop.times("call buy"), 0);
}

#[tokio::test]
async fn a_lost_service_answer_does_not_repeat_a_purchase_and_off_stops_the_next_one() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let id = added(&mut w, at, &shop.config("fruit")).await;
    let thread = w.thread().await;
    let buy = &find(&mut w, thread, "buy").await[0];
    shop.behave("die-call");
    let words = answer(&mut w, thread, &call(buy, "pears")).await;
    assert!(words.starts_with("No: ") && words.contains("look before you try again"), "{words}");
    assert_eq!(shop.times("call buy"), 1);
    shop.behave("hang-call");
    let ends = w.ends(thread).len();
    w.say(thread, &call(buy, "plums")).await;
    w.until("the second call arrived", |_| shop.times("call buy") == 2).await;
    w.ok(Act::Server(DoServer::Switch { id, on: false })).await;
    w.ended(thread, ends + 1).await;
    let words = w.words(thread).last().unwrap().to_string();
    assert!(words.starts_with("No: ") && words.contains("switched off"), "{words}");
    shop.none_runs(Duration::from_secs(5)).await;
    assert_eq!(shop.times("call buy"), 2);
}

#[tokio::test]
async fn the_same_call_is_never_sent_twice_even_if_the_answer_was_lost() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thread = w.thread().await;
    w.say(thread, "proof\nwait").await;
    w.until("a turn", |w| !w.words(thread).is_empty()).await;
    let proof = w.words(thread)[0].to_owned();
    added(&mut w, at, &shop.config("fruit")).await;
    let mut raw = Raw::open(at).await;
    let mut send = async |id, want: Value| {
        let it = json!({"proof":proof,"id":id,"want":want});
        raw.say(&json!({"get":{"id":1,"get":{"use":it}}}));
        loop {
            if let Down::Got { id: 1, got } = raw.hear().await {
                return got;
            }
        }
    };
    let Ok(Got::Used { text, .. }) = send(ActId::new(), json!({"find_tool":{"words":"buy"}})).await else {
        panic!("the new service was not found")
    };
    let entry = &choices(&text)[0];
    let id = ActId::new();
    let want = json!({"use_tool":{"tool":entry["tool"],"arguments":{"what":"pears"}}});
    shop.behave("die-call");
    assert!(send(id, want.clone()).await.is_err());
    shop.behave("");
    assert!(send(id, want.clone()).await.is_err());
    assert_eq!(shop.times("call buy"), 1);
    let id = ActId::new();
    assert!(send(id, want.clone()).await.is_ok());
    assert!(send(id, want).await.is_err());
    assert_eq!(shop.times("call buy"), 2);
}

#[tokio::test]
async fn a_changed_definition_cannot_be_run_with_its_old_name() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    tools(&shop, 8);
    added(&mut w, at, &shop.config("stand")).await;
    let thread = w.thread().await;
    let found = &find(&mut w, thread, "shelf_4").await[0];
    assert_eq!(found["name"], "shelf_4");
    let path = shop.at.path().join("tools.json");
    let mut changed: Vec<Value> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    changed[4]["description"] = json!("Moves goods to another shelf");
    changed[4]["annotations"]["readOnlyHint"] = json!(false);
    fs::write(path, serde_json::to_vec(&changed).unwrap()).unwrap();
    let text = answer(&mut w, thread, &call(found, "pears")).await;
    assert!(text.starts_with("No: ") && text.contains("find_tool"), "{text}");
    assert_eq!(shop.times("call shelf_4"), 0);
}

#[tokio::test]
async fn a_routine_finds_and_calls_only_read_tools_even_if_it_knows_the_other_name() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    added(&mut w, at, &shop.config("fruit")).await;
    let thread = w.thread().await;
    let buy = call(&find(&mut w, thread, "buy").await[0], "pears");
    let read = call(&find(&mut w, thread, "find").await[0], "oranges");
    let text = format!("Every day at 8 tool find_tool {{\"words\":\"fruit\"}}\n{buy}\n{read}");
    let id = RoutineId::new();
    w.ok(Act::Routine(routines::DoRoutine::Put { id, text, project: None, name: None })).await;
    w.ok(Act::Routine(routines::DoRoutine::Now { id })).await;
    w.until("the routine runs", |w| w.things.values().any(|t| t.routine == Some(id))).await;
    let run = w.things.values().find(|t| t.routine == Some(id)).unwrap().id;
    w.look_at(run).await;
    w.ended(run, 1).await;
    let answers = w.words(run);
    let list = choices(answers[0]);
    assert!(list.iter().any(|it| it["name"] == "find"));
    assert!(!list.iter().any(|it| it["name"] == "buy"));
    assert!(answers[1].starts_with("No: "));
    assert!(answers[2].contains("find: oranges"));
    assert_eq!(shop.times("call buy"), 0);
    assert_eq!(shop.times("call find"), 1);
}

#[tokio::test]
async fn a_session_keeps_one_basket_and_never_uses_another_sessions_basket() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    shop.behave("basket");
    let id = added(&mut w, at, &shop.config("stand")).await;
    shop.none_runs(Duration::from_secs(5)).await;
    let starts = shop.times("start in ");
    let one = w.thread().await;
    let two = w.thread().await;
    let put = &find(&mut w, one, "put").await[0];
    let last = &find(&mut w, one, "last").await[0];
    let read = call(last, "");
    assert_eq!(answer(&mut w, one, &call(put, "apples")).await, "Done");
    assert_eq!(answer(&mut w, one, &read).await, "Basket: apples");
    assert_eq!(shop.times("start in ") - starts, 1);
    assert_eq!(answer(&mut w, two, &call(put, "pears")).await, "Done");
    assert_eq!(answer(&mut w, two, &read).await, "Basket: pears");
    assert_eq!(answer(&mut w, one, &read).await, "Basket: apples");
    assert_eq!(shop.times("start in ") - starts, 2);
    let workspace = w.thing(one).workspace;
    assert_ne!(workspace, w.thing(two).workspace);
    w.ok(Act::Server(DoServer::SwitchIn { id, workspace, on: false })).await;
    assert!(answer(&mut w, one, &read).await.starts_with("No: "));
    assert_eq!(answer(&mut w, two, &read).await, "Basket: pears");
    assert_eq!(shop.times("start in ") - starts, 2);
    w.until("only the other project's basket is open", |_| shop.running() == 1).await;
    w.ok(Act::Server(DoServer::Switch { id, on: false })).await;
    shop.none_runs(Duration::from_secs(5)).await;
}

#[tokio::test]
async fn moving_a_thread_closes_the_service_in_its_old_folder() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    shop.behave("basket");
    added(&mut w, at, &shop.config("stand")).await;
    let one = w.thread().await;
    let two = w.thread().await;
    let workspace = w.thing(two).workspace;
    let put = &find(&mut w, one, "put").await[0];
    let read = call(&find(&mut w, one, "last").await[0], "");
    assert_eq!(answer(&mut w, one, &call(put, "pears")).await, "Done");
    w.ok(Act::Move { id: one, workspace }).await;
    shop.none_runs(Duration::from_secs(5)).await;
    assert_eq!(answer(&mut w, one, &read).await, "Basket: ");
}

#[tokio::test]
async fn after_the_turn_its_service_rests_before_the_agent_exits() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::quick(at);
    let mut w = Window::open(at);
    shop.behave("basket");
    added(&mut w, at, &shop.config("stand")).await;
    let one = w.thread().await;
    let put = &find(&mut w, one, "put").await[0];
    let last = &find(&mut w, one, "last").await[0];
    let read = call(last, "");
    assert_eq!(answer(&mut w, one, &call(put, "pears")).await, "Done");
    assert_eq!(answer(&mut w, one, &read).await, "Basket: pears");
    let before = shop.times("start in ");
    // The quick engine keeps an agent for five seconds. The service rests halfway through.
    shop.none_runs(Duration::from_secs(4)).await;
    assert_eq!(answer(&mut w, one, &read).await, "Basket: ");
    assert_eq!(shop.times("start in "), before + 1);
}
