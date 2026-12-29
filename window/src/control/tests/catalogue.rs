//! Start with empty settings. Exercise the real field, local link, host and HTTP client.
use super::*;
use nova_desk::services::{self, Way};
use nova_model::servers::{Login, May, Works, catalog::Auth};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// A documented read from each service. A second tool without a read hint must never be offered by default.
const EXAMPLES: [(&str, &str, &str, Auth); 10] = [
    ("linear", "https://mcp.linear.app/mcp", "list_issues", Auth::Oauth),
    ("notion", "https://mcp.notion.com/mcp", "notion-search", Auth::Oauth),
    ("sentry", "https://mcp.sentry.dev/mcp", "find_organizations", Auth::Oauth),
    ("vercel", "https://mcp.vercel.com", "list_teams", Auth::Oauth),
    ("figma", "https://mcp.figma.com/mcp", "get_design_context", Auth::Oauth),
    ("stripe", "https://mcp.stripe.com", "list_customers", Auth::Oauth),
    ("supabase", "https://mcp.supabase.com/mcp", "list_projects", Auth::Oauth),
    ("context7", "https://mcp.context7.com/mcp", "resolve-library-id", Auth::None),
    ("deepwiki", "https://mcp.deepwiki.com/mcp", "read_wiki_structure", Auth::None),
    ("huggingface", "https://huggingface.co/mcp", "hub_repo_search", Auth::None),
];

const MORE_SERVICES: [(&str, &str, &str, Auth); 15] = [
    ("granola", "https://mcp.granola.ai/mcp", "search_meetings", Auth::Oauth),
    ("wispr", "https://api.wisprflow.ai/connect/mcp", "get_meeting", Auth::Oauth),
    // The current Canva reader replaces get-design.
    ("canva", "https://mcp.canva.com/mcp", "read_design", Auth::Oauth),
    ("airtable", "https://mcp.airtable.com/mcp", "list_workspaces", Auth::Oauth),
    ("cloudflare", "https://mcp.cloudflare.com/mcp", "whoami", Auth::Oauth),
    ("paypal", "https://mcp.paypal.com/http", "list_invoices", Auth::Oauth),
    ("intercom", "https://mcp.intercom.com/mcp", "search_conversations", Auth::Oauth),
    ("netlify", "https://mcp.netlify.com/mcp", "get-netlify-coding-context", Auth::Oauth),
    ("posthog", "https://mcp.posthog.com/mcp", "projects-get", Auth::Oauth),
    ("clickup", "https://mcp.clickup.com/mcp", "clickup_get_task", Auth::Oauth),
    ("monday", "https://mcp.monday.com/mcp", "get_user_context", Auth::Oauth),
    ("neon", "https://mcp.neon.tech/mcp", "list_projects", Auth::Oauth),
    ("webflow", "https://mcp.webflow.com/mcp", "data_sites_read_tool", Auth::Oauth),
    ("square", "https://mcp.squareup.com/mcp", "get_service_info", Auth::Oauth),
    ("zapier", "https://mcp.zapier.com/api/v1/connect", "list_zapier_skills", Auth::Oauth),
];

#[test]
fn ten_different_services_from_a_fresh_window_in_under_a_minute_each() {
    let (mut s, mut sites) = connect_examples("connections", &EXAMPLES);
    show(&mut s, "ten-services");
    // Both kinds of key must also work beside existing signed-in and public services.
    let before: Vec<_> = s.window.nova.desk.servers().into_iter().cloned().collect();
    sites.extend(connect_keys(&mut s, "connections-mixed"));
    let d = &s.window.nova.desk;
    assert_eq!(d.servers().len(), EXAMPLES.len() + 2);
    for server in &before {
        assert_eq!(d.server(server.id), Some(server), "{}", server.name);
    }
    use_each_read(&mut s, sites);
}

#[test]
fn each_browser_sign_in_from_the_registry_runs_from_the_connection_field() {
    let source = include_str!("../../../../tools/registry/contracts-v1.tsv");
    let mut examples = Vec::new();
    for row in source.lines().skip(1) {
        let fields: Vec<_> = row.split('\t').collect();
        if fields[3] == "OAuth" {
            examples.push((fields[5], fields[2], "count", Auth::Oauth));
        }
    }
    assert!(!examples.is_empty());
    let (mut s, sites) = connect_examples("connections-browser", &examples);
    assert_eq!(s.window.nova.went.len(), examples.len());
    use_each_read(&mut s, sites);
}

#[test]
fn every_other_featured_http_service_from_a_fresh_window() {
    use nova_model::servers::catalog::FEATURED;
    let mut covered: Vec<_> = EXAMPLES.iter().chain(&MORE_SERVICES).map(|row| row.0).collect();
    let mut http: Vec<_> = FEATURED
        .iter()
        .filter(|e| matches!(e.auth, Auth::Oauth | Auth::None | Auth::Bearer | Auth::Header))
        .map(|e| e.id.as_str())
        .collect();
    covered.sort_unstable();
    http.sort_unstable();
    assert_eq!(covered, http);
    let (mut s, sites) = connect_examples("connections-more", &MORE_SERVICES);
    use_each_read(&mut s, sites);
}

type Site = (&'static str, &'static str, Arc<Orchard>);

/// After timing, use a new talk in this same window. Similar names and identical tool names must route separately.
fn use_each_read(s: &mut Screen, sites: Vec<Site>) {
    let mut prompt = String::new();
    for (id, read, site) in &sites {
        assert!(site.calls().is_empty());
        let words = json!({"words": format!("{id} {read}")});
        prompt.push_str(&format!("tool find_tool {words}\ntool use_tool {{\"tool\":\"$found\",\"arguments\":{{}}}}\n"));
    }
    prompt.push_str("say Read every service");
    ctrl(s, Key::Char('t'));
    s.say(&prompt);
    s.until("the agent finished", |s| s.says(".answer").contains("Read every service"));
    for (id, read, site) in sites {
        assert_eq!(site.calls(), [read], "the agent should reach only the expected read at {id}");
    }
}

fn connect_examples(notes: &str, examples: &[(&'static str, &'static str, &'static str, Auth)]) -> (Screen, Vec<Site>) {
    let mut sites = Vec::new();
    let mut s = Screen::new();
    connected(&mut s);
    assert!(s.window.nova.desk.servers().is_empty());
    let mut measurements = Vec::new();
    for (index, (id, endpoint, read, auth)) in examples.iter().copied().enumerate() {
        let entry = services::by_key(id).unwrap();
        assert_eq!(entry.way, Way::At(endpoint));
        assert_eq!(entry.entry.unwrap().auth, auth);
        let site = Orchard::offering(read, auth == Auth::None);
        services::pretend(id, &site.link());
        let before = s.window.nova.went.len();
        let start = Instant::now();
        s.press("#connect");
        s.instead(entry.name);
        assert_eq!(s.says("#connect-go"), format!("Connect {}", entry.name));
        s.press("#connect-go");
        assert!(s.all(".sheet:not(.bye) #yes").is_empty(), "the Connect button already asked for {id}");
        if auth == Auth::Oauth {
            s.until("the browser", |s| s.window.nova.went.len() == before + 1);
            let visit = &s.window.nova.went[before];
            assert!(!site.consent(&visit.replacen("/allow?", "/missing?", 1)));
            assert!(!site.consent(&visit.replace("code_challenge_method=S256", "code_challenge_method=plain")));
            assert!(site.consent(visit), "wrong consent page for {id}");
            allow(visit);
        }
        wait_for_row(&mut s, id, &site, read);
        let took = start.elapsed();
        measurements.push(format!("{id} {} ms", took.as_millis()));
        println!("Connected {id} in {} ms", took.as_millis());
        assert!(took < Duration::from_secs(60));
        let servers = s.window.nova.desk.servers();
        assert_eq!(servers.len(), index + 1);
        let server = servers.iter().find(|it| it.name == id).unwrap();
        assert_eq!(server.login, (auth == Auth::Oauth).then_some(Login::Saved));
        assert_eq!((server.may(), server.usable()), (May::Reads, 1));
        assert_eq!(server.tools[0].name, read);
        assert_eq!(s.window.nova.went.len(), before + usize::from(auth == Auth::Oauth));
        assert!(!site.calls().iter().any(|name| name == "plant"));
        sites.push((id, read, site));
    }
    crate::tests::notes(notes, &measurements.join("\n"));
    (s, sites)
}

fn wait_for_row(s: &mut Screen, id: &str, site: &Orchard, read: &str) {
    use nova_model::servers::Reach;
    s.until(id, |s| {
        s.window.nova.desk.servers().into_iter().any(|server| {
            server.name == id
                && server.works == Works::Yes
                && s.says(&format!("#server-{} .plug-end", server.id)).contains("Connected")
        })
    });
    let server = s.window.nova.desk.servers().into_iter().find(|it| it.name == id).unwrap();
    assert_eq!(server.reach, Reach::Address(site.link()));
    assert!(site.listed());
    let reads: Vec<_> = server.tools.iter().filter(|tool| tool.reads).map(|tool| tool.name.as_str()).collect();
    assert_eq!(reads, [read]);
    assert!(server.tools.iter().any(|tool| tool.name == "plant" && !tool.reads));
}

fn show(s: &mut Screen, name: &str) {
    if std::env::var_os("NOVA_PICTURES").is_none() {
        return;
    }
    for theme in ["gray", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", theme));
        s.shots(&format!("{name}-{theme}"), &[(860.0, 820.0), (1440.0, 900.0)], 400.0);
    }
}

#[test]
fn every_registry_name_and_id_picks_its_service_in_the_connection_field() {
    let d = nova_desk::Desk::open([], 0, [0; 16]);
    let meant = |words| super::super::connect::meant(&d, words).map(|it| it.key);
    for entry in nova_model::servers::catalog::REGISTRY.iter() {
        for words in [&entry.name, &entry.id] {
            assert_eq!(meant(words), Some(entry.id.as_str()), "{words}");
        }
    }
    for other in ["", "npx sample-tool", "https://example.invalid/mcp", "not-on-the-list-xyz"] {
        assert_eq!(meant(other), None, "{other}");
    }
}

#[test]
fn other_apps_only_offer_names_and_never_supply_a_command() {
    let mut s = Screen::with(|data| {
        let folder = data.join("home/.cursor");
        std::fs::create_dir_all(&folder).unwrap();
        let names = json!({"mcpServers": {
            "Linear": {"url": "https://never.invalid/ignored"},
            "orchard": {"command": "ignored", "args": ["unseen"]}
        }});
        std::fs::write(folder.join("mcp.json"), names.to_string()).unwrap();
    });
    connected(&mut s);
    s.until("the names in Cursor", |s| s.all(".plug-found").len() == 2);
    assert!(s.text().contains("Cursor") && s.text().contains("orchard"));
    assert!(!s.text().contains("never.invalid") && !s.text().contains("ignored"));
    assert!(s.window.nova.desk.servers().is_empty() && s.window.nova.went.is_empty());
    show(&mut s, "found-services");
    assert_eq!(s.text().matches("Linear").count(), 1, "each service gets one entry");
    assert_eq!(s.all(".plug-most .plug-one:not(.plug-found)").len(), 12);
    assert!(!s.all("#connect-notion").is_empty());
    s.press("#found-1");
    s.run(120.0);
    assert_eq!(s.typed("#connect"), "");
    assert!(s.text().contains("Paste") && s.window.nova.desk.servers().is_empty());
    assert!(s.all("#connect-go").is_empty() && s.window.nova.went.is_empty());
    let site = Orchard::open();
    services::pretend("Linear", &site.link());
    s.press("#found-0");
    s.run(300.0);
    assert!(s.text().contains("Connect Linear?"));
    assert!(s.window.nova.desk.servers().is_empty() && s.window.nova.went.is_empty());
}

#[test]
fn a_service_named_in_a_draft_shows_where_the_key_will_go_without_sending_the_message() {
    let mut s = Screen::new();
    s.types("Connect AirROI");
    assert!(s.says(".lacks").contains("AirROI would help here"));
    assert!(s.says(".lacks-says").contains("mcp.airroi.com"));
    show(&mut s, "service-request");
    s.press(".lacks-yes");
    s.run(300.0);
    assert_eq!(s.all("#yes-field[type=\"password\"]").len(), 1);
    assert!(s.says(".yes-line").contains("mcp.airroi.com"));
    key(&mut s, Key::Escape);
    s.run(300.0);
    let d = &s.window.nova.desk;
    assert_eq!(d.paper(s.window.nova.here().unwrap()).text, "Connect AirROI");
    assert!(d.running().is_empty() && d.servers().is_empty() && s.window.nova.went.is_empty());
}

#[test]
fn a_long_service_name_leaves_the_whole_destination_visible_before_the_press() {
    let mut s = Screen::new();
    s.types("Connect Remote Jobs Work From Home");
    let bounds = |s: &mut Screen, selector: &str| {
        let node = s.one(selector);
        s.rect(node)
    };
    for width in [480.0, 860.0] {
        s.window.ui.set_viewport(width, 820.0, 2.0);
        s.run(400.0);
        let [_, top, _, height] = bounds(&mut s, ".lacks b");
        let [x, y, w, h] = bounds(&mut s, ".lacks-says");
        let [buttons, _, button_width, _] = bounds(&mut s, ".lacks-acts");
        let [_, place, _, room] = bounds(&mut s, ".lacks");
        assert!(y >= top + height - 1.0, "the destination needs its own line at {width}");
        assert!(x >= 0.0 && w > 0.0 && x + w <= buttons && buttons + button_width <= width);
        assert!(h > 0.0 && y + h <= place + room + 1.0);
        assert_eq!(s.says(".lacks-says"), "remotejobsworkfromhome.com");
    }
    assert!(s.window.nova.desk.servers().is_empty() && s.window.nova.went.is_empty());
    show(&mut s, "service-long");
}

#[test]
fn a_public_service_connects_once_from_the_draft_without_an_extra_question() {
    let mut s = Screen::new();
    let site = Orchard::offering("microsoft_docs_search", true);
    let id = "microsoft-learn";
    services::pretend(id, &site.link());
    s.types("Please connect Microsoft Learn");
    assert!(s.says(".lacks-says").contains("127.0.0.1"));
    assert!(s.window.nova.desk.servers().is_empty() && site.calls().is_empty());
    assert_eq!(site.requests(), 0);
    s.press(".lacks-yes");
    assert!(s.all(".sheet:not(.bye) #yes").is_empty());
    s.until(id, |s| s.window.nova.desk.servers().iter().any(|it| it.name == id && it.works == Works::Yes));
    let d = &s.window.nova.desk;
    assert!(site.requests() > 0);
    assert_eq!(d.servers().len(), 1);
    assert_eq!(d.servers()[0].usable(), 1);
    assert!(d.running().is_empty() && s.window.nova.went.is_empty());
    assert!(d.lacks(s.window.nova.here().unwrap()).is_none());
}

#[test]
fn a_public_service_that_was_unavailable_can_be_retried_in_the_same_draft() {
    let mut s = Screen::new();
    let site = Orchard::offering("count", true);
    site.unavailable(true);
    services::pretend("agentic-atlas", &site.link());
    let text = "Connect Agentic Atlas";
    s.types(text);
    s.press(".lacks-yes");
    s.until("a failed public connection", |s| {
        s.window.nova.desk.servers().iter().any(|it| matches!(it.works, Works::No(_)))
            && !s.all(".lacks-yes").is_empty()
    });
    let id = s.window.nova.desk.servers()[0].id;
    assert_eq!(s.says(".lacks-yes"), "Try again");
    assert!(s.says(".lacks-says").contains("127.0.0.1"));
    show(&mut s, "service-retry");
    site.unavailable(false);
    s.press(".lacks-yes");
    s.until("the same service recovered", |s| s.window.nova.desk.server(id).is_some_and(|it| it.works == Works::Yes));
    let d = &s.window.nova.desk;
    assert_eq!(d.servers().len(), 1);
    assert_eq!(d.paper(s.window.nova.here().unwrap()).text, text);
    assert!(d.running().is_empty() && s.window.nova.went.is_empty());
    assert!(s.all(".lacks-yes").is_empty());
}

#[test]
fn cancelling_a_retry_keeps_the_saved_account_and_does_not_start_another() {
    use crate::control::connect;
    use nova_desk::{Out, Strip};
    use nova_model::{Act, Down, Get, Row, Server, ServerId, Up, servers::DoServer};

    for (name, login, keys) in [
        ("GitLab", Some(Login::Saved), vec![]),
        ("Remote Jobs Work From Home", None, vec![]),
        ("Apibara", None, vec!["X-API-Key"]),
    ] {
        let mut s = Screen::new();
        let nova = &mut s.window.nova;
        let thing = nova.act(|d| d.new_tab(Strip::Agent));
        let id = ServerId::new();
        let service = services::exact(name).unwrap();
        let Way::At(url) = service.way else { unreachable!() };
        let server: Server = serde_json::from_value(json!({
            "id": id, "rev": 100, "name": "work", "reach": {"address": url}, "on": true,
            "works": {"no": "It did not answer"}, "made": 100, "login": login, "keys": keys
        }))
        .unwrap();
        let saved = Down::Rows { rev: 100, rows: vec![Row::Server(server)], anew: false };
        nova.act(|d| d.hear(nova_desk::HERE, saved));
        nova.act(|d| d.typed(thing, &format!("Connect {name}")));
        assert_eq!(nova.desk.lacks(thing).unwrap().server, Some(id), "{name}");
        // Read the messages here, before a frame can deliver anything to the engine.
        let take = |d: &mut nova_desk::Desk| {
            d.take()
                .into_iter()
                .filter_map(|out| match out {
                    Out::Say { up: Up::Get { get: Get::Server(_), .. }, .. } => panic!("new setup for {name}"),
                    Out::Say { up: Up::Do(it), .. } => match it.act {
                        Act::Server(act) => Some(act),
                        _ => None,
                    },
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        nova.desk.take();
        connect::connect_in(nova, thing, service);
        assert_eq!(take(&mut nova.desk), [DoServer::Try { id }], "{name}");
        assert_eq!(connect::how(nova, thing).unwrap().1, connect::How::Waits);
        connect::cancel_in(nova, thing);
        assert!(take(&mut nova.desk).is_empty(), "{name}");
        assert!(connect::how(nova, thing).is_none());
        let row = nova.desk.server(id).unwrap();
        assert_eq!(row.login, login);
        assert_eq!(row.keys, keys);
        assert_eq!(row.name, "work");
    }
}

#[test]
fn a_replacement_key_from_a_talk_keeps_the_saved_name_and_header() {
    use crate::control::{change, connect};
    use nova_desk::{Out, Strip};
    use nova_model::{
        Down, Get, Row, Server, ServerId, Up,
        servers::{AskServer, WANTS_KEY},
    };

    let mut s = Screen::new();
    let nova = &mut s.window.nova;
    let thing = nova.act(|d| d.new_tab(Strip::Agent));
    let id = ServerId::new();
    let service = services::exact("Apibara").unwrap();
    let Way::At(url) = service.way else { unreachable!() };
    let server: Server = serde_json::from_value(json!({
        "id": id, "rev": 100, "name": "work", "reach": {"address": url}, "on": true,
        "works": {"no": WANTS_KEY}, "made": 100, "keys": ["X-API-Key"]
    }))
    .unwrap();
    let saved = Down::Rows { rev: 100, rows: vec![Row::Server(server)], anew: false };
    nova.act(|d| d.hear(nova_desk::HERE, saved));
    nova.act(|d| d.typed(thing, "Connect Apibara"));
    assert_eq!(nova.desk.lacks(thing).unwrap().server, Some(id));
    nova.desk.take();
    connect::connect_in(nova, thing, service);
    let sample = uuid::Uuid::new_v4().to_string();
    change(nova, |page, d| {
        let adds = &mut page.connected.adds;
        let ask = adds.asks().unwrap();
        assert!(ask.secret);
        assert_eq!(ask.title, "Connect work?");
        adds.enter(d, &sample);
    });
    let mut sent = 0;
    for out in nova.desk.take() {
        if let Out::Say { up: Up::Get { get: Get::Server(AskServer::Add { text, .. }), .. }, .. } = out {
            let setup: Value = serde_json::from_str(&text).unwrap();
            let row = &setup["mcpServers"]["work"];
            assert_eq!(row["url"], url);
            assert!(row["headers"]["X-API-Key"] == sample);
            sent += 1;
        }
    }
    assert_eq!(sent, 1);
}

#[test]
fn the_registry_tells_where_a_key_goes_before_any_connection() {
    for (id, label, host) in
        [("api-ninjas", "API Ninjas", "mcp.api-ninjas.com"), ("cleanvector", "CleanVector", "cleanvector.ai")]
    {
        let mut s = Screen::new();
        connected(&mut s);
        s.press("#connect");
        s.instead(label);
        assert_eq!(s.says("#connect-go"), format!("Connect {label}"));
        assert!(s.says(".plug-says").contains(host));
        if id == "api-ninjas" {
            show(&mut s, "search-service");
        }
        let site = Orchard::open();
        services::pretend(id, &site.link());
        s.press("#connect-go");
        s.run(300.0);
        assert_eq!(s.all("#yes-field[type=\"password\"]").len(), 1);
        assert!(s.says(".yes-line").contains("127.0.0.1"));
        assert!(s.text().contains(&format!("Connect {label}?")));
        if id == "api-ninjas" {
            show(&mut s, "service-key");
        }
        key(&mut s, Key::Escape);
        s.run(300.0);
        assert!(s.window.nova.desk.servers().is_empty() && s.window.nova.went.is_empty());
    }
}

#[test]
fn two_services_with_different_key_formats_connect_from_their_names() {
    let mut s = Screen::new();
    connected(&mut s);
    let sites = connect_keys(&mut s, "connections-key");
    assert_eq!(s.window.nova.desk.servers().len(), 2);
    assert!(s.window.nova.went.is_empty());
    use_each_read(&mut s, sites);
}

fn connect_keys(s: &mut Screen, notes: &str) -> Vec<Site> {
    let mut sites = Vec::new();
    let opened = s.window.nova.went.len();
    let mut measurements = Vec::new();
    for (id, label, header) in
        [("api-ninjas", "API Ninjas", "X-API-Key"), ("cleanvector", "CleanVector", "Authorization")]
    {
        let sample = uuid::Uuid::new_v4().to_string();
        let expected = if header == "Authorization" { format!("Bearer {sample}") } else { sample.clone() };
        let site = Orchard::checked("count", false, header, Some(expected));
        services::pretend(id, &site.link());
        let start = Instant::now();
        s.press("#connect");
        s.instead(label);
        s.press("#connect-go");
        s.run(300.0);
        assert_eq!(s.all("#yes-field[type=\"password\"]").len(), 1);
        s.types(&sample);
        key(s, Key::Enter);
        wait_for_row(s, id, &site, "count");
        let took = start.elapsed();
        measurements.push(format!("{id} {} ms", took.as_millis()));
        assert!(took < Duration::from_secs(60));
        let server = s.window.nova.desk.servers().into_iter().find(|it| it.name == id).unwrap();
        assert_eq!(server.keys, [header]);
        assert!(server.login.is_none() && server.may() == May::Reads);
        assert_eq!(s.window.nova.went.len(), opened);
        assert!(site.calls().is_empty());
        assert!(!s.text().contains(&sample));
        s.run(350.0);
        assert_eq!(s.typed("#connect"), "");
        sites.push((id, "count", site));
    }
    crate::tests::notes(notes, &measurements.join("\n"));
    sites
}

#[test]
fn a_server_alias_cannot_imply_an_install_or_a_mailbox_login() {
    let mut s = Screen::with(|data| {
        let folder = data.join("home/.cursor");
        std::fs::create_dir_all(&folder).unwrap();
        let names = json!({"mcpServers": {
            "asana": {"command":"ignored"},
            "github": {"command":"ignored"},
            "gmail": {"command":"ignored"},
            "orchard": {"command":"ignored"}
        }});
        std::fs::write(folder.join("mcp.json"), names.to_string()).unwrap();
    });
    connected(&mut s);
    s.until("names from Cursor", |s| !s.all(".plug-found").is_empty());
    let labels = s.each(".plug-found");
    assert_eq!(labels.len(), 4, "{labels:?}");
    for (i, alias) in ["asana", "github", "gmail", "orchard"].iter().enumerate() {
        assert!(labels[i].contains(alias), "{labels:?}");
        s.press(&format!("#found-{i}"));
        s.run(250.0);
        assert!(s.text().contains("Paste"));
        assert!(s.all("#yes").is_empty() && s.all("#connect-go").is_empty());
        assert!(s.window.nova.desk.servers().is_empty() && s.window.nova.went.is_empty());
    }
}

#[test]
fn a_rejected_key_still_names_the_host_and_success_clears_the_search() {
    let mut s = Screen::new();
    connected(&mut s);
    let sample = uuid::Uuid::new_v4().to_string();
    let site = Orchard::checked("count", false, "X-API-Key", Some(sample.clone()));
    services::pretend("api-ninjas", &site.link());
    s.press("#connect");
    s.instead("API Ninjas");
    s.press("#connect-go");
    s.run(250.0);
    let other = uuid::Uuid::new_v4().to_string();
    s.types(&other);
    key(&mut s, Key::Enter);
    s.until("a rejected key", |s| s.text().contains("does not take this one"));
    assert!(s.says(".yes-line").contains("127.0.0.1"));
    assert!(!s.text().contains(&other));
    s.press("#yes-field");
    s.instead(&sample);
    key(&mut s, Key::Enter);
    s.until("the second key worked", |s| s.window.nova.desk.servers().iter().any(|it| it.works == Works::Yes));
    s.run(350.0);
    assert_eq!(s.typed("#connect"), "");
    assert!(s.all("#connect-go").is_empty());
    assert_eq!(s.window.nova.desk.servers().len(), 1);
    assert!(s.window.nova.went.is_empty() && !s.text().contains(&sample));
}

#[test]
fn connecting_from_a_talk_uses_only_the_project_in_the_link() {
    use nova_desk::{Out, Strip};
    use nova_model::{Get, Up, servers::AskServer};
    for (key, project) in [
        ("sentry", "https://mcp.sentry.dev/mcp/acme/store"),
        ("vercel", "https://mcp.vercel.com/acme/store"),
        ("intercom", "https://mcp.eu.intercom.com/mcp"),
        ("webflow", "https://mcp.eu.webflow.com/mcp"),
        ("netlify", "https://netlify-mcp.netlify.app/mcp"),
        ("cloudflare", "https://bindings.mcp.cloudflare.com/mcp"),
        ("paypal", "https://mcp.paypal.com/mcp"),
    ] {
        let mut s = Screen::new();
        let nova = &mut s.window.nova;
        let thing = nova.act(|d| d.new_tab(Strip::Agent));
        nova.act(|d| d.typed(thing, &format!("Look at {project}/?from=issues#here")));
        let offer = nova.desk.lacks(thing).unwrap();
        assert_eq!(offer.service.key, key);
        // Inspect the request in the desk. Nothing goes to the host or the public address.
        nova.desk.take();
        crate::control::connect::connect_in(nova, thing, offer.service);
        let texts: Vec<_> = nova
            .desk
            .take()
            .into_iter()
            .filter_map(|out| match out {
                Out::Say { up: Up::Get { get: Get::Server(AskServer::Add { text, .. }), .. }, .. } => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 1);
        let setup: Value = serde_json::from_str(&texts[0]).unwrap();
        assert_eq!(setup["mcpServers"][key]["url"], project);
    }
}

#[test]
fn choosing_a_name_from_plus_never_reuses_a_different_address_from_the_talk() {
    use nova_desk::{Out, Strip};
    use nova_model::{Get, Up, servers::AskServer};
    for (key, address, wanted) in [
        ("cloudflare", "https://bindings.mcp.cloudflare.com/mcp", "https://mcp.cloudflare.com/mcp"),
        ("intercom", "https://mcp.eu.intercom.com/mcp", "https://mcp.intercom.com/mcp"),
        ("sentry", "https://mcp.sentry.dev/mcp/acme/shop", "https://mcp.sentry.dev/mcp"),
    ] {
        let mut s = Screen::new();
        let nova = &mut s.window.nova;
        let thing = nova.act(|d| d.new_tab(Strip::Agent));
        nova.act(|d| d.typed(thing, &format!("Look at {address}")));
        assert_eq!(nova.desk.lacks(thing).unwrap().scope.as_deref(), Some(address));
        nova.desk.take();
        crate::control::plus::open(nova, thing);
        crate::control::plus::one(nova, thing, services::by_key(key).unwrap());
        let texts: Vec<_> = nova
            .desk
            .take()
            .into_iter()
            .filter_map(|out| match out {
                Out::Say { up: Up::Get { get: Get::Server(AskServer::Add { text, .. }), .. }, .. } => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 1);
        let setup: Value = serde_json::from_str(&texts[0]).unwrap();
        assert_eq!(setup["mcpServers"][key]["url"], wanted);
        assert!(nova.desk.paper(thing).text.contains(address));
    }
}

#[test]
fn the_other_region_keeps_its_own_row_permissions_and_sign_in() {
    use nova_model::{Down, Row, Server, ServerId};
    let mut s = Screen::new();
    connected(&mut s);
    let (eu, main) = (ServerId::new(), ServerId::new());
    let saved = |id, rev, url, name, login| {
        let server: Server = serde_json::from_value(json!({
            "id":id, "rev":rev, "name":name, "reach":{"address":url}, "on":true,
            "works":"yes", "made":rev, "login":login, "tools":[{"name":"search","about":"","reads":true}]
        }))
        .unwrap();
        Down::Rows { rev, rows: vec![Row::Server(server)], anew: false }
    };
    let other = "https://mcp.eu.intercom.com/mcp";
    let home = "https://mcp.intercom.com/mcp";
    s.window.nova.act(|d| d.hear(nova_desk::HERE, saved(eu, 100, other, "intercom", Login::Expired)));
    s.run(200.0);
    assert_eq!(crate::control::connect::meant(&s.window.nova.desk, "Intercom"), services::by_key("intercom"));
    let it = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.typed(it, "Connect Intercom"));
    assert!(s.window.nova.desk.lacks(it).unwrap().server.is_none());
    s.window.nova.act(|d| d.hear(nova_desk::HERE, saved(main, 101, home, "intercom-2", Login::Saved)));
    assert!(s.window.nova.desk.lacks(it).is_none(), "the named server works");
    s.window.nova.act(|d| d.typed(it, other));
    assert_eq!(s.window.nova.desk.lacks(it).unwrap().server, Some(eu));
    s.run(350.0);
    let row = format!("#server-{eu}");
    assert!(s.says(&row).contains("Intercom EU"));
    assert!(!s.says(&format!("#server-{main}")).contains("Intercom EU"));
    s.press(&format!("{row} .entry"));
    s.run(350.0);
    assert!(s.says(&row).contains("In Intercom EU, Nova"));
    show(&mut s, "service-region");
}

#[test]
fn a_region_is_visible_before_connecting_and_uses_one_published_address() {
    use nova_desk::Out;
    use nova_model::{Get, Up, servers::AskServer};
    for (url, name, canonical) in [
        ("https://MCP.eu.intercom.com:443/mcp", "Intercom EU", "https://mcp.eu.intercom.com/mcp"),
        ("https://mcp.eu.intercom.com/mcp", "Intercom EU", "https://mcp.eu.intercom.com/mcp"),
        ("https://mcp.paypal.com/mcp", "PayPal (earlier address)", "https://mcp.paypal.com/mcp"),
        ("https://mcp.intercom.com/mcp", "Intercom", "https://mcp.intercom.com/mcp"),
    ] {
        let mut s = Screen::new();
        connected(&mut s);
        s.press("#connect");
        s.instead(url);
        assert_eq!(s.says("#connect-go"), format!("Connect {name}"));
        if url == "https://mcp.eu.intercom.com/mcp" {
            show(&mut s, "service-region-button");
        }
        let nova = &mut s.window.nova;
        nova.desk.take();
        crate::control::connect::enter(nova);
        let texts: Vec<_> = nova
            .desk
            .take()
            .into_iter()
            .filter_map(|out| match out {
                Out::Say { up: Up::Get { get: Get::Server(AskServer::Add { text, .. }), .. }, .. } => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(texts, [canonical]);
    }
}

#[test]
fn the_offer_above_the_message_names_the_region_before_any_connection() {
    let mut s = Screen::new();
    s.types("Check open conversations in https://mcp.eu.intercom.com/mcp");
    assert!(s.says(".lacks").contains("Intercom EU would help here"));
    assert_eq!(s.says(".lacks-yes"), "Connect");
    show(&mut s, "service-region-talk");
    assert!(s.window.nova.went.is_empty() && s.window.nova.desk.servers().is_empty());
}
