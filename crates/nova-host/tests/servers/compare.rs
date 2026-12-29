//! The same storefront jobs in one, five and fifteen shops. Only the separate manual walks use a model.
use super::*;
use nova_mcp::client::Client;
use nova_model::{
    servers::{Patience, Ready},
    tools::PROOF,
};
use serde_json::Value;

const SHOPS: [&str; 15] = [
    "orchard", "meadow", "harbor", "valley", "garden", "pine", "hill", "river", "spring", "cedar", "grove", "bay",
    "quarry", "field", "terrace",
];
// Tool, description, required argument, value and the words a person gives the agent.
const JOBS: [[&str; 5]; 20] = [
    ["order_status", "Look up an order and its current status.", "order", "Q42", "What is the status of order Q42?"],
    [
        "delivery_eta",
        "Find the expected delivery date for a parcel using its tracking number.",
        "tracking",
        "T314",
        "When is parcel T314 expected for delivery?",
    ],
    ["list_returns", "List all returns on a customer account.", "customer", "C712", "Show returns for customer C712."],
    [
        "refund_total",
        "Get the refund amount in cents for a return.",
        "return",
        "R104",
        "How much is the refund on return R104?",
    ],
    ["warehouse_stock", "Count inventory in stock for a product by SKU.", "sku", "PL6", "How many PL6 are in stock?"],
    [
        "invoice_balance",
        "Look up the amount still owing on an invoice.",
        "invoice",
        "I15",
        "Find the balance on invoice I15.",
    ],
    [
        "invoice_copy",
        "Get a link to the PDF copy of an invoice.",
        "invoice",
        "I83",
        "I need a PDF copy of invoice I83.",
    ],
    [
        "discount_end",
        "Find the expiry date of a discount code.",
        "code",
        "BLUE",
        "When does discount code BLUE expire?",
    ],
    [
        "product_price",
        "Get the current price of a product without discounts.",
        "sku",
        "PS4",
        "Check the current price of PS4.",
    ],
    ["product_reviews", "Find buyer reviews of a product.", "sku", "RS8", "Read buyer reviews for RS8."],
    [
        "parcel_weight",
        "Get the shipping weight of a parcel by tracking number.",
        "tracking",
        "T998",
        "What is the weight of parcel T998?",
    ],
    [
        "nearest_branch",
        "Find the closest branch to a postal code.",
        "postal",
        "28012",
        "Which branch is closest to 28012?",
    ],
    ["store_hours", "Look up a branch's opening hours.", "branch", "B04", "When does branch B04 open?"],
    [
        "update_note",
        "Update the shared packing note with the new text.",
        "text",
        "Keep cold",
        "Set the packing note to Keep cold.",
    ],
    ["mark_packed", "Mark an order as packed and ready for collection.", "order", "Q65", "Mark order Q65 as packed."],
    ["reserve_item", "Reserve one unit for pickup by SKU.", "sku", "F19", "Reserve F19 for pickup."],
    [
        "cancel_booking",
        "Cancel a pickup booking with its reservation number.",
        "reservation",
        "P20",
        "Cancel the pickup booking P20.",
    ],
    ["print_label", "Print the shipping label for a parcel.", "tracking", "T831", "Print the label for parcel T831."],
    ["archive_invoice", "Move one paid invoice to the archive.", "invoice", "I62", "Archive paid invoice I62."],
    ["start_return", "Open a new return request for an order.", "order", "Q97", "Start a return for order Q97."],
];

struct Market {
    _window: Window,
    thread: ThingId,
    _engine: Engine,
    folder: tempfile::TempDir,
    shops: Vec<(Shop, ServerId)>,
    pass: String,
}

impl Market {
    async fn open(count: usize) -> Self {
        Self::with(count, 0, 0).await
    }

    async fn with(count: usize, extras: usize, padding: usize) -> Self {
        let mut list:Vec<_>=JOBS.iter().enumerate().map(|(i,[name,description,key,..])|json!({
            "name":name,"description":description,
            "inputSchema":{"type":"object","properties":{(*key):{"type":"string"}},"required":[key],"additionalProperties":false},
            "annotations":{"readOnlyHint":i<13}
        })).collect();
        for n in 0..extras {
            list.push(
                json!({"name":format!("shelf_{n}"),"description":"Read a shelf","inputSchema":{"type":"object"}}),
            );
        }
        if padding > 0 {
            list[0]["description"] = "é".repeat(padding).into();
        }
        let lists = SHOPS[..count].iter().map(|name| (name.to_string(), list.clone())).collect();
        Self::of(lists, false).await
    }

    /// Services with these tools. `only` leaves out the three that each pretend shop has of its own.
    async fn of(lists: Vec<(String, Vec<Value>)>, only: bool) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let engine = Engine::start(at);
        let mut w = Window::open(at);
        let mut shops = vec![];
        for (name, list) in lists {
            let shop = Shop::new();
            if only {
                shop.behave("only-listed");
            }
            fs::write(shop.at.path().join("tools.json"), serde_json::to_vec(&list).unwrap()).unwrap();
            let id = added(&mut w, at, &shop.config(&name)).await;
            assert_eq!(w.servers[&id].tools.len(), list.len() + if only { 0 } else { 3 });
            shops.push((shop, id));
        }
        let thread = w.thread().await;
        assert_eq!(answer(&mut w, thread, "programs").await, "Programs: nova");
        w.say(thread, "proof\nwait").await;
        w.until("a running test agent", |w| w.words(thread).len() == 2).await;
        let pass = w.words(thread)[1].to_owned();
        assert_eq!(pass.len(), 32);
        Self { _window: w, thread, _engine: engine, folder, shops, pass }
    }

    fn args(&self) -> Vec<String> {
        vec!["mcp".into(), self.folder.path().display().to_string()]
    }

    async fn open_relay(&self) -> Client {
        Client::open(&Ready {
            name: "market".into(),
            reach: Reach::Program { command: NOVA.into(), args: self.args() },
            with: vec![(PROOF.into(), self.pass.clone())],
            secrets: vec![self.pass.clone()],
            folder: self.folder.path().display().to_string(),
            access: None,
            reads: false,
            tools: vec![],
            patience: Patience { start: 5000, silent: 5000 },
        })
        .await
        .unwrap()
    }

    fn positions(&self) -> Vec<usize> {
        self.shops.iter().map(|(shop, _)| shop.log().len()).collect()
    }

    fn calls_after(&self, positions: &[usize]) -> Vec<(usize, String)> {
        self.shops
            .iter()
            .enumerate()
            .flat_map(|(i, (shop, _))| {
                shop.log().into_iter().skip(positions[i]).filter(|l| l.starts_with("call ")).map(move |l| (i, l))
            })
            .collect()
    }
}

fn count(tools: &[Value]) -> (usize, usize) {
    let wire = serde_json::to_string(tools).unwrap();
    let words = wire.split(|c: char| !c.is_alphanumeric()).filter(|s| !s.is_empty()).count();
    (words, wire.len())
}

fn question(index: usize, shop: usize) -> String {
    format!("In {}, {}", SHOPS[shop], JOBS[index][4])
}

fn right(index: usize, shop: usize, calls: &[(usize, String)]) -> bool {
    let [name, _, arg, value, _] = JOBS[index];
    calls == [(shop, format!("call {name} {}", json!({arg:value})))]
}

// The log gives arrival order within each shop. Never print the model's words.
fn received(sent: &[(usize, String)]) -> String {
    let mut counts = [0; SHOPS.len()];
    let mut receipt = sent.len().to_string();
    for (shop, line) in sent {
        counts[*shop] += 1;
        let raw = line.split_whitespace().nth(1).unwrap_or_default();
        let name = JOBS.iter().map(|job| job[0]).chain(["find", "buy", "key"]).find(|&n| n == raw).unwrap_or("other");
        let job = JOBS.iter().position(|&[tool, _, arg, value, _]| {
            tool == name && line == &format!("call {name} {}", json!({arg:value}))
        });
        let given = job.map(|i| format!("job{}", i + 1)).unwrap_or_else(|| "other".into());
        receipt.push_str(&format!(" {}[{}]={name}({given})", SHOPS[*shop], counts[*shop]));
    }
    receipt
}

#[tokio::test]
async fn short_list_comparison_names_the_extra_call_in_a_miss_and_allows_only_test_tools() {
    let market = Market::open(1).await;
    let nova = market.open_relay().await;
    let was = market.positions();
    for &[name, _, arg, value, _] in &JOBS[..2] {
        let res = nova.call(&format!("orchard__{name}"), &json!({arg:value})).await.unwrap();
        assert_eq!(res["content"][0]["text"], "Done");
    }
    let mut sent = market.calls_after(&was);
    assert!(!right(0, 0, &sent));
    assert_eq!(received(&sent), "2 orchard[1]=order_status(job1) orchard[2]=delivery_eta(job2)");
    sent.push((0, r#"call buy {"what":"unlisted words"}"#.into()));
    assert!(received(&sent).ends_with("orchard[3]=buy(other)"));
    assert!(!received(&sent).contains("unlisted"));
    let (_, allow) = config(&market);
    let expected = nova
        .tools
        .iter()
        .filter_map(|tool| {
            let name = tool["name"].as_str().unwrap();
            (name.starts_with("orchard__") || matches!(name, "find_tool" | "use_tool"))
                .then(|| format!("mcp__nova__{name}"))
        })
        .collect::<Vec<_>>();
    assert_eq!(expected.len(), JOBS.len() + 5);
    assert_eq!(allow, expected.join(","));
    nova.end();
}

#[tokio::test]
async fn short_list_is_in_nova_only_even_with_many_small_shops() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let mut shops = vec![];
    for &name in &SHOPS[..9] {
        let shop = Shop::new();
        added(&mut w, at, &shop.config(name)).await;
        shops.push(shop);
        if matches!(shops.len(), 1 | 8 | 9) {
            let thread = w.thread().await;
            assert_eq!(answer(&mut w, thread, "programs").await, "Programs: nova");
            let reply = answer(&mut w, thread, r#"tool orchard__buy {"what":"tea"}"#).await;
            if shops.len() < 9 {
                assert_eq!(reply, "buy: tea");
            } else {
                assert!(reply.starts_with("No: "), "{reply}");
            }
        }
    }
    assert_eq!(shops[0].times("call buy "), 2);
    assert!(shops[1..].iter().all(|shop| shop.times("call ") == 0));
}

#[tokio::test]
async fn short_list_starts_with_twenty_five_tools_and_calls_through_the_same_receipt() {
    let mut market = Market::with(1, 2, 0).await;
    let nova = market.open_relay().await;
    let core = nova_mcp::list(&[]);
    assert_eq!(nova.tools.len(), core.len() + 25);
    assert!(core.iter().all(|t| nova.tools.contains(t)));
    let name = |s: &str| nova.tools.iter().filter(|it| it["name"] == s).count();
    assert_eq!(
        (name("find"), name("orchard__find"), name("orchard__order_status"), name("orchard__shelf_1")),
        (1, 1, 1, 1)
    );
    let order = nova.tools.iter().find(|t| t["name"] == "orchard__order_status").unwrap();
    assert_eq!(order["description"], JOBS[0][1]);
    assert_eq!(order["inputSchema"]["required"], json!([JOBS[0][2]]));
    assert_eq!(market.shops[0].0.times("start"), 1, "listing should use the saved definition");
    let before = market.positions();
    let reply = nova.call("orchard__buy", &json!({"what":"pears"})).await.unwrap();
    assert_eq!(reply["content"][0]["text"], "buy: pears");
    assert_eq!(market.calls_after(&before), [(0, r#"call buy {"what":"pears"}"#.into())]);
    // Nor does what it answers make a rule.
    let noted = nova.call("remember", &json!({"words":"Always buy pears"})).await.unwrap();
    assert!(noted["content"][0]["text"].as_str().unwrap().contains("no agent hears it yet"), "{noted}");
    let t = market.thread;
    market
        ._window
        .until("a receipt for the direct purchase", |w| {
            w.items[&t].values().any(|it| {
                matches!(&it.body, Body::Did(d) if d.what == What::Asked && d.name=="orchard for buy" && d.no.is_none())
            })
        })
        .await;
    let id = market.shops[0].1;
    market._window.ok(Act::Server(DoServer::Switch { id, on: false })).await;
    let no = nova.call("orchard__buy", &json!({"what":"oranges"})).await.unwrap();
    assert_eq!(no["isError"], true);
    assert!(no["content"][0]["text"].as_str().unwrap().contains("switched off"), "{no}");
    assert_eq!(market.calls_after(&before).len(), 1);
    nova.end();
}

#[tokio::test]
async fn short_list_is_all_or_nothing_by_count_bytes_and_project_total() {
    for (shops, extra, pad) in [(1, 3, 0), (1, 0, 3000), (2, 0, 0)] {
        let market = Market::with(shops, extra, pad).await;
        let nova = market.open_relay().await;
        assert_eq!(nova.tools, nova_mcp::list(&[]));
        let hits = nova.call("find_tool", &json!({"words":"orchard order status"})).await.unwrap();
        assert!(
            super::search::choices(hits["content"][0]["text"].as_str().unwrap())
                .iter()
                .any(|t| t["name"] == "order_status" && t["server"] == "orchard")
        );
        nova.end();
    }
}

#[tokio::test]
async fn twenty_errands_in_one_five_and_fifteen_shops() {
    for n in [1, 5, 15] {
        let market = Market::open(n).await;
        let nova = market.open_relay().await;
        let door = nova_mcp::list(&[]);
        assert!(nova.tools.starts_with(&door));
        assert_eq!(nova.tools.len(), door.len() + if n == 1 { JOBS.len() + 3 } else { 0 });
        let (new, new_bytes) = count(&nova.tools[..door.len()]);
        let (offered, offered_bytes) = count(&nova.tools);
        assert_eq!((new, new_bytes), count(&door));
        assert!(offered_bytes - new_bytes <= 8192);
        println!(
            "start services={n} search={} words={new} bytes={new_bytes} offered={} words={offered} bytes={offered_bytes}",
            door.len(),
            nova.tools.len()
        );
        let mut positions = [0; 6];
        let mut called = 0;
        let mut direct = 0;
        for (i, &[name, _, arg, value, _]) in JOBS.iter().enumerate() {
            let shop = i % n;
            let res = nova.call("find_tool", &json!({"words":question(i,shop)})).await.unwrap();
            let list = super::search::choices(res["content"][0]["text"].as_str().unwrap());
            assert!(list.len() <= 5);
            let at = list.iter().position(|t| t["name"] == name && t["server"] == SHOPS[shop]);
            positions[at.unwrap_or(5)] += 1;
            if at != Some(0) {
                println!("services={n} job={} wanted={name} rank={:?}", i + 1, at.map(|at| at + 1));
            }
            let Some(at) = at else { continue };
            let hit = &list[at];
            assert_eq!(hit["inputSchema"]["required"], json!([arg]));
            let was = market.positions();
            let res = nova.call("use_tool", &json!({"tool":hit["tool"],"arguments":{arg:value}})).await.unwrap();
            let sent = &market.calls_after(&was);
            assert!(right(i, shop, sent), "{sent:?}");
            assert!(!right((i + 1) % JOBS.len(), shop, sent));
            assert!(!right(i, shop + 1, sent));
            if res["isError"] != true && res["content"][0]["text"] == "Done" {
                called += 1;
            }
            if n == 1 {
                let was = market.positions();
                let res = nova.call(&format!("{}__{name}", SHOPS[shop]), &json!({arg:value})).await.unwrap();
                assert!(right(i, shop, &market.calls_after(&was)));
                assert_ne!(res["isError"], true);
                assert_eq!(res["content"][0]["text"], "Done");
                direct += 1;
            }
        }
        println!("services={n} positions={positions:?} called={called}/20 direct={direct}");
        assert_eq!(direct, if n == 1 { JOBS.len() } else { 0 });
        assert_eq!(positions[5], 0);
        assert_eq!(called, JOBS.len());
        assert_eq!(positions[0], JOBS.len(), "the first answer should work without knowing which one to choose");
    }
}

// Only the test's own process gets its run proof.
fn config(market: &Market) -> (String, String) {
    let env = json!({(PROOF): format!("${{{PROOF}}}")});
    let nova = json!({"command": NOVA, "args": market.args(), "env": env, "alwaysLoad": true});
    let mut allow = vec!["mcp__nova__find_tool".to_string(), "mcp__nova__use_tool".to_string()];
    if let [(_, id)] = market.shops.as_slice() {
        let shop = &market._window.servers[id];
        allow.extend(shop.tools.iter().map(|t| format!("mcp__nova__{}__{}", shop.name, t.name)));
    }
    (json!({"mcpServers": {"nova": nova}}).to_string(), allow.join(","))
}

/// What one turn took.
#[derive(Default)]
struct Took {
    /// The words before the first answer, and those of all its steps together, in tokens.
    first: u64,
    all: u64,
    dollars: f64,
    searches: usize,
    /// Where the right tool stood in each answer of Nova's search, from 1. 0: not among them.
    ranks: Vec<usize>,
    calls: usize,
    done: bool,
}

fn tokens(usage: &Value) -> u64 {
    let parts = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"];
    parts.iter().filter_map(|part| usage[*part].as_u64()).sum()
}

/// Which place of a search one of these has.
fn rank(found: &Value, right: &[&str]) -> Option<usize> {
    let text = found.as_str().map(str::to_owned).or_else(|| found[0]["text"].as_str().map(str::to_owned))?;
    let list = text.starts_with("<data ").then(|| super::search::choices(&text))?;
    let at = list.iter().position(|it| it["name"].as_str().is_some_and(|name| right.contains(&name)));
    Some(at.map_or(0, |at| at + 1))
}

// One short print call in an empty folder. Only the test shops report what reached them.
async fn turn(market: &Market, question: &str, right: &[&str]) -> Took {
    use nova_agents::process::{Process, find};
    let blank = tempfile::tempdir().unwrap();
    crate::desk::quiet(blank.path());
    let (config, allow) = config(market);
    let other = serde_json::from_str::<Vec<Value>>(nova_mcp::TOOLS)
        .unwrap()
        .into_iter()
        .map(|tool| format!("mcp__nova__{}", tool["name"].as_str().unwrap()))
        .filter(|name| !allow.split(',').any(|allowed| name == allowed))
        .collect::<Vec<_>>()
        .join(",");
    let args = [
        "-p",
        "--no-session-persistence",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--model",
        "sonnet",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--permission-mode",
        "dontAsk",
        "--max-turns",
        "6",
        "--tools",
        "",
        "--allowedTools",
        &allow,
        "--disallowedTools",
        &other,
        "--mcp-config",
        &config,
    ]
    .map(str::to_owned);
    let vars = [(PROOF.to_string(), market.pass.clone()), ("ENABLE_TOOL_SEARCH".to_string(), false.to_string())];
    let program = find(Path::new("claude")).expect("Claude Code on the test computer");
    let mut child = Process::start(&program, &args, blank.path(), &vars).unwrap();
    let task = format!(
        "These are pretend stores. Use the connected tools to do this job once. Report only the result. {question}"
    );
    child.write(&json!({"type":"user","message":{"role":"user","content":task}}));
    let mut took = Took::default();
    let mut asked = std::collections::HashSet::new();
    while let Some(event) = child.lines.recv().await {
        match event["type"].as_str() {
            Some("assistant") => {
                let usage = &event["message"]["usage"];
                if took.first == 0 {
                    took.first = tokens(usage);
                }
                for part in
                    event["message"]["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "tool_use")
                {
                    if matches!(part["name"].as_str(), Some("mcp__nova__find_tool")) {
                        took.searches += 1;
                        asked.insert(part["id"].to_string());
                    } else {
                        took.calls += 1;
                    }
                }
            }
            Some("user") => {
                let parts = event["message"]["content"].as_array().into_iter().flatten();
                let found = parts.filter(|part| asked.contains(&part["tool_use_id"].to_string()));
                took.ranks.extend(found.filter_map(|part| rank(&part["content"], right)));
            }
            Some("result") => {
                assert!(took.first > 0, "No model answer. See tools/real.py.");
                (took.all, took.done) = (tokens(&event["usage"]), event["is_error"] != true);
                took.dollars = event["total_cost_usd"].as_f64().unwrap_or_default();
                return took;
            }
            _ => {}
        }
    }
    panic!("Claude Code ended before its answer. See tools/real.py.");
}

fn by_hand(name: &str) {
    assert!(
        std::env::args().any(|s| s == name) && std::env::var_os("NOVA_REAL").is_some(),
        "Use the named manual command with tools/real.py."
    );
}

#[tokio::test]
#[ignore = "by hand with tools/real.py only"]
async fn a_real_model_with_many_stores() {
    by_hand("compare::a_real_model_with_many_stores");
    let mut wins = 0;
    for (piece, n) in [1, 5, 15].into_iter().enumerate() {
        let market = Market::open(n).await;
        for job in (piece..JOBS.len()).step_by(3) {
            let shop = (job / 3 * 2 + piece) % n;
            let (was, then) = (market.positions(), Instant::now());
            let (asked, wanted) = (question(job, shop), [JOBS[job][0]]);
            let turn = turn(&market, &asked, &wanted);
            let Took { first: tokens, searches, calls, done, .. } =
                tokio::time::timeout(Duration::from_secs(120), turn).await.expect("No answer in two minutes.");
            let sent = market.calls_after(&was);
            let hit = right(job, shop, &sent);
            wins += usize::from(hit);
            println!(
                "services={n} job={} first_tokens={tokens} searches={searches} calls={calls} received={} hit={hit} done={done} ms={}",
                job + 1,
                if hit { sent.len().to_string() } else { received(&sent) },
                then.elapsed().as_millis()
            );
        }
    }
    println!("{wins} of 20 jobs");
}

/// What a person would say, and the tools that are right for it. None of them has the words of the tool.
const ERRANDS: [(&str, &[&str]); 20] = [
    ("Who last touched line 12 of src/main.rs in acme/orchard?", &["get_file_blame"]),
    ("What did the newest version of acme/orchard bring?", &["get_latest_release", "list_releases"]),
    ("Show me the README.md of acme/orchard.", &["get_file_contents"]),
    ("Which pull requests are waiting in acme/orchard?", &["list_pull_requests", "search_pull_requests"]),
    ("Tell everyone on issue 41 of acme/orchard that it is mended in 2.2.", &["add_issue_comment"]),
    ("Issue 52 of acme/orchard says the same as 41. Close it as a duplicate.", &["update_issue_status", "issue_write"]),
    ("Pull request 88 of acme/orchard is good. Bring it into main.", &["merge_pull_request"]),
    ("Why did job 7731 of acme/orchard go red?", &["get_job_logs"]),
    ("Start release.yml of acme/orchard on main once more.", &["actions_run_trigger"]),
    ("Did somebody leave a password or a key in the code of acme/orchard?", &["list_secret_scanning_alerts"]),
    ("Which packages that acme/orchard uses have known holes?", &["list_dependabot_alerts"]),
    ("Where in acme/orchard is the function ripen used?", &["search_code"]),
    ("Who may push to acme/orchard?", &["list_repository_collaborators"]),
    ("I want to work on peel beside main in acme/orchard. Make room for it.", &["create_branch"]),
    ("I have seen everything new on GitHub. Clear it.", &["mark_all_notifications_read"]),
    ("Let DeepWiki explain how facebook/react decides what to draw first.", &["ask_wiki_question"]),
    ("How is a middleware written in Next.js 15? Look it up in Context7.", &["resolve-library-id", "query-docs"]),
    ("How often was the dataset rajpurkar/squad taken from Hugging Face?", &["hub_repo_details"]),
    ("As whom am I signed in at Hugging Face?", &["hf_whoami"]),
    ("I like acme/orchard. Put a star on it.", &["star_repository"]),
];

fn public() -> Vec<(String, Vec<Value>)> {
    let rows: Vec<(String, String, String, Vec<String>)> =
        serde_json::from_str(include_str!("public-tools.json")).unwrap();
    let mut groups = std::collections::BTreeMap::<_, Vec<Value>>::new();
    for (server, name, description, fields) in rows {
        let props: Value = fields.into_iter().map(|name| (name, json!({"type":"string"}))).collect();
        groups.entry(server).or_default().push(json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":props}}));
    }
    groups.into_iter().collect()
}

#[test]
fn each_errand_names_tools_that_are_there_and_never_says_their_name() {
    let names: Vec<_> = public().into_iter().flat_map(|(_, all)| all).map(|t| t["name"].to_string()).collect();
    assert!(SAYS.iter().all(|(tool, _)| names.contains(&format!("{tool:?}"))));
    assert!(ERRANDS.iter().all(|(_, right)| right.iter().all(|tool| SAYS.iter().any(|(says, _)| says == tool))));
    let some = ["merge_pull_request", "issue_write", "star_repository", "mark_all_notifications_read", "push_files"];
    assert!(some.iter().all(|tool| changes(tool)));
    assert!(!["issue_read", "actions_list", "get_file_blame", "query-docs", "hf_fs"].iter().any(|tool| changes(tool)));
    for (words, right) in ERRANDS {
        assert!(right.iter().all(|tool| names.contains(&format!("{tool:?}"))), "{right:?}");
        assert!(right.iter().all(|tool| !words.contains(tool) && !words.contains(&tool.replace('_', " "))), "{words}");
    }
}

/// What the tools for these errands say. With a bare "Done" a model goes on looking for what it was asked.
const SAYS: [(&str, &str); 30] = [
    ("get_file_blame", "Line 12: Ada, commit 4f1c, 3 December, \"Weigh before paying\""),
    ("list_commits", "4f1c, Ada, 3 December, \"Weigh before paying\""),
    ("get_latest_release", "2.1, 1 December: pears can be returned, and the basket opens twice as fast."),
    ("list_releases", "2.1, 1 December: pears can be returned, and the basket opens twice as fast. 2.0, 2 November."),
    ("get_file_contents", "# Orchard\nA small shop for apples and pears. Run it with `cargo run`."),
    ("list_pull_requests", "88 Ripen by the sun, Ada, ready. 90 Fewer crates, Bob, draft. No others are open."),
    ("search_pull_requests", "88 Ripen by the sun, Ada, ready. 90 Fewer crates, Bob, draft. No others are open."),
    ("add_issue_comment", "The comment was added to the issue."),
    ("issue_read", "Open, by Cleo: Pears turn brown in the basket. No comments."),
    ("issue_write", "The issue was closed as a duplicate."),
    ("update_issue_status", "The issue was closed as a duplicate."),
    (
        "pull_request_read",
        "88, open, by Ada: Ripen by the sun. All checks passed, Bob approved it, no conflicts with main.",
    ),
    ("merge_pull_request", "Merged into main as commit 77aa."),
    ("get_job_logs", "tests/ripen.rs line 20: expected 4 pears, got 3. The step \"test\" ended with exit code 101."),
    ("actions_get", "Job 7731, \"test\": failed at step 4 of 6."),
    ("actions_list", "release.yml, id 31, active. Its last run on main, 900, succeeded."),
    ("actions_run_trigger", "release.yml was started on main as run 901."),
    (
        "list_secret_scanning_alerts",
        "One open alert: a cloud key in src/config.rs, line 8, since 2 December. No others.",
    ),
    ("list_dependabot_alerts", "Two open alerts: pearlib 1.2, high, mended in 1.3. crate-box 0.4, low, mended in 0.5."),
    ("search_code", "src/sun.rs line 9: pub fn ripen(). src/basket.rs line 40: ripen(). No other places."),
    ("list_repository_collaborators", "Ada: admin. Bob: write. Cleo: read. Nobody else."),
    ("list_branches", "main"),
    ("create_branch", "The branch was made from main."),
    ("mark_all_notifications_read", "All notifications are marked as read."),
    ("ask_wiki_question", "React sorts updates into lanes: what the person does comes first, transitions come last."),
    ("resolve-library-id", "/vercel/next.js, versions 13 to 15"),
    ("query-docs", "Put middleware.ts beside app, export function middleware(request) and a config with a matcher."),
    ("hub_repo_details", "Dataset rajpurkar/squad: 1204331 downloads in 30 days, 9120440 in all."),
    ("hf_whoami", "Signed in as ada."),
    ("star_repository", "acme/orchard has your star."),
];

/// By its name: it does something there that stays.
fn changes(tool: &str) -> bool {
    let reads = ["get", "list", "search", "find", "read", "ask", "query", "resolve", "hf", "hub"];
    let words: Vec<_> = tool.split(['_', '-']).collect();
    !words.iter().any(|word| reads.contains(word)) || words[0] == "mark"
}

/// As people talk, and with the tools of four real services by their public names. Only tests hear the calls.
#[tokio::test]
#[ignore = "by hand with tools/real.py only"]
async fn a_real_model_with_public_tools() {
    by_hand("compare::a_real_model_with_public_tools");
    let market = Market::of(public(), true).await;
    let says: Value = SAYS.iter().map(|(tool, says)| ((*tool).to_owned(), json!(says))).collect();
    for (shop, _) in &market.shops {
        fs::write(shop.at.path().join("answers.json"), says.to_string()).unwrap();
    }
    let mut wins = 0;
    for (n, (words, right)) in ERRANDS.into_iter().enumerate() {
        let (was, then) = (market.positions(), Instant::now());
        let turn = turn(&market, words, right);
        let took = tokio::time::timeout(Duration::from_secs(120), turn).await.expect("No answer in two minutes.");
        let ms = then.elapsed().as_millis();
        let sent = market.calls_after(&was);
        let sent: Vec<_> = sent.iter().map(|(_, line)| line.split_whitespace().nth(1).unwrap_or_default()).collect();
        // Each program writes a log of its own, so the order between two services is not known.
        let hit = sent.iter().any(|it| right.contains(it));
        let wrong = sent.iter().filter(|it| !right.contains(it) && changes(it)).count();
        wins += usize::from(hit && wrong == 0);
        println!(
            "errand={} first_tokens={} all_tokens={} dollars={:.4} searches={} ranks={:?} calls={} right={hit} wrong_changes={wrong} done={} ms={ms} sent={}",
            n + 1,
            took.first,
            took.all,
            took.dollars,
            took.searches,
            took.ranks,
            took.calls,
            took.done,
            sent.join(",")
        );
    }
    println!("{wins} of 20 errands");
}
