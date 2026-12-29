use super::*;
use tokio::net::TcpStream;

#[allow(dead_code)]
#[path = "../../src/inbox.rs"]
mod projected;

async fn call(base: &str, req: &str) -> Value {
    let mut stream = TcpStream::connect(base).await.expect("control connection");
    stream.write_all(format!("{req} HTTP/1.1\r\nHost: {base}\r\n\r\n").as_bytes()).await.expect("request");
    let mut buf = String::new();
    stream.read_to_string(&mut buf).await.expect("response");
    assert!(buf.starts_with("HTTP/1.1 200 "));
    assert!(buf.contains("Cache-Control: no-store\r\n"));
    serde_json::from_str(buf.split_once("\r\n\r\n").expect("body").1).expect("JSON")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_answer_crosses_the_private_relay_and_the_witness_counts_it_once() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.expect("control socket");
    let addr = listener.local_addr().expect("port").to_string();
    let host = serve(listener);
    let walk = async {
        let first = call(&addr, "GET /proof").await;
        assert_eq!(first["paired"], 0);
        assert_eq!(first["sent"], 0);
        let invite = call(&addr, "GET /invite").await;
        let client = online(invite["relay"].as_str().expect("relay")).await.expect("phone");
        let road = client.pair(invite["link"].as_str().expect("link"), invite["digits"].as_str().expect("digits"))
            .await.expect("pair");
        let mut phone = Window::new(road, Saved::new(), 63);
        phone.until(|w| w.here() && w.agents && w.listed).await.expect("list");
        assert_eq!(phone.desk.computers()[0].name, "Studio");
        assert!(!phone.desk.computers()[0].laptop, "the Studio is a desktop");
        let thread = *phone.desk.threads().iter().find(|id| phone.desk.thing(**id).is_some_and(|t| t.name == "Harbour lights")).expect("session");
        phone.open(thread).await.expect("read session");
        phone.say(thread, "say Back at the gate").expect("send");
        phone.until(|w| w.has(thread, "Back at the gate")).await.expect("agent answer");
        assert_eq!(phone.desk.pick_words(thread), ("GPT-6.3 Astra".into(), "High".into()));
        phone.desk.choose_model(thread);
        let models = phone.desk.choosing().expect("model picker");
        assert_eq!(models.chosen, Some(0));
        assert_eq!(models.all[0].name, "GPT-6.3 Astra");
        assert_eq!(models.all[1].name, "Opus 5.6");
        assert_eq!(models.efforts(), ["low", "high"]);
        phone.desk.take_effort(0);
        assert_eq!(phone.desk.pick_words(thread), ("GPT-6.3 Astra".into(), "Low".into()));
        let proof = call(&addr, "GET /proof").await;
        assert_eq!(proof["paired"], 1);
        assert_eq!(proof["relay"], true);
        assert_eq!(proof["sent"], 1);
        assert!(proof["up"].as_u64().is_some_and(|n| n > 0));
        assert!(proof["down"].as_u64().is_some_and(|n| n > 0));
        assert!(proof.get("link").is_none() && proof.get("digits").is_none());
        call(&addr, "POST /quit").await;
        client.close().await;
    };
    timeout(Duration::from_secs(45), async {
        let (result, _) = tokio::join!(host, walk);
        result.expect("host");
    }).await.expect("walk completed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_open_archive_receives_two_thousand_distinct_messages_over_the_relay() {
    use nova_desk::Is;
    use nova_model::Mark;

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.expect("control socket");
    let addr = listener.local_addr().expect("port").to_string();
    let walk = async {
        let invite = call(&addr, "GET /invite").await;
        let client = online(invite["relay"].as_str().expect("relay")).await.expect("phone");
        let road = client.pair(invite["link"].as_str().expect("link"), invite["digits"].as_str().expect("digits"))
            .await.expect("pair");
        let mut phone = Window::new(road, Saved::new(), 65);
        phone.until(|w| w.here() && w.agents && w.listed).await.expect("list");
        let thread = phone.desk.threads()[0];
        assert_eq!(phone.desk.thing(thread).expect("session").name, "Harbour lights");
        phone.open(thread).await.expect("open before the first item");
        let start = std::time::Instant::now();
        phone.say(thread, "Read the archive").expect("send");
        // The list may already say the turn ended while the final item is still on its way.
        phone.until(|w| {
            w.desk.rows(thread) >= 2_000
                && w.desk.thing(thread).is_some_and(|t| matches!(t.mark, Mark::Seen | Mark::Fresh))
                && w.has(thread, "End of archive.")
        }).await.expect("archive complete");
        let mut ids = std::collections::HashSet::new();
        let mut messages = phone.desk.talk(thread).filter_map(|row| {
            let text = match row.is {
                Is::Said(m) => m.text,
                Is::Words { text, live: false } => text,
                _ => return None,
            };
            assert!(ids.insert(row.id.item), "each message has its own item");
            Some(text)
        });
        assert_eq!(messages.next(), Some("Read the archive"));
        for n in 1..=1_998 {
            assert!(messages.next().is_some_and(|text| text.starts_with(&format!("Entry {n}. "))));
        }
        assert_eq!(messages.next(), Some("End of archive."));
        assert_eq!(messages.next(), None);
        assert_eq!(ids.len(), 2_000);
        assert!(!phone.desk.around(thread).older);
        println!("2,000 messages in one window over the relay in {:?}", start.elapsed());
        let proof = call(&addr, "GET /proof").await;
        assert_eq!(proof["relay"], true);
        assert_eq!(proof["sent"], 1);
        call(&addr, "POST /quit").await;
        client.close().await;
    };
    timeout(Duration::from_secs(120), async {
        let (result, _) = tokio::join!(serve(listener), walk);
        result.expect("host");
    }).await.expect("archive walk completed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queued_turn_uses_the_restarted_relay_once_while_the_home_route_recovers() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.expect("control socket");
    let addr = listener.local_addr().expect("port").to_string();
    let walk = async {
        let invite = call(&addr, "GET /invite").await;
        let client = online(invite["relay"].as_str().expect("relay")).await.expect("phone");
        let road = client.pair(invite["link"].as_str().expect("link"), invite["digits"].as_str().expect("digits"))
            .await.expect("pair");
        let mut phone = Window::new(road, Saved::new(), 64);
        phone.until(|w| w.here() && w.agents && w.listed).await.expect("list");
        let thread = phone.desk.threads()[0];
        phone.open(thread).await.expect("session");
        assert_eq!(call(&addr, "GET /proof").await["relay"], true);
        call(&addr, "POST /pause").await;
        phone.until(|w| !w.here()).await.expect("offline");
        phone.say(thread, "Check again").expect("queue once");
        // Reading, typing and saving the offline screenshot let the normal relay dial back off.
        tokio::time::sleep(Duration::from_secs(12)).await;
        assert_eq!(call(&addr, "GET /proof").await["sent"], 0);
        timeout(Duration::from_secs(3), call(&addr, "POST /resume")).await.expect("listener restarted");
        timeout(Duration::from_secs(40), phone.until(|w| w.here() && w.has(thread, "The light is back.")))
            .await.expect("reconnect").expect("reply");
        let proof = call(&addr, "GET /proof").await;
        assert_eq!(proof["paired"], 1);
        assert_eq!(proof["sent"], 1);
        assert_eq!(proof["relay"], true);
        assert!(proof["up"].as_u64().is_some_and(|n| n > 0));
        assert!(proof["down"].as_u64().is_some_and(|n| n > 0));
        call(&addr, "POST /quit").await;
        client.close().await;
    };
    timeout(Duration::from_secs(120), async {
        let (result, _) = tokio::join!(serve(listener), walk);
        result.expect("host");
    }).await.expect("walk completed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_window_requests_permission_and_reports_failure_after_allow() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.expect("control socket");
    let addr = listener.local_addr().expect("port").to_string();
    let walk = async {
        let invite = call(&addr, "GET /invite").await;
        let client = online(invite["relay"].as_str().expect("relay")).await.expect("phone");
        let road = client.pair(invite["link"].as_str().expect("link"), invite["digits"].as_str().expect("digits"))
            .await.expect("pair");
        let mut phone = Window::new(road, Saved::new(), 47);
        phone.until(|w| w.here() && w.agents && w.listed).await.expect("list");
        let thread = *phone.desk.threads().iter().find(|id| phone.desk.thing(**id).is_some_and(|t| t.name == "Harbour lights")).expect("session");
        call(&addr, "POST /permission").await;
        phone.until(|w| !w.desk.questions(thread).is_empty()).await.expect("home notice");
        let ask = phone.desk.questions(thread).into_iter().find(|q| q.open && q.wants.is_some()).expect("permission").id;
        phone.desk.answer(thread, ask, nova_model::Answer::Allow);
        phone.until(|w| w.desk.needs().iter().any(|need| matches!(need, nova_desk::Need::Decision(_))))
            .await.expect("failure waiting in inbox");
        let proof = call(&addr, "GET /proof").await;
        assert_eq!(proof["allowed"], 1);
        call(&addr, "POST /day").await;
        phone.until(|w| w.desk.threads().len() == 5 && w.desk.threads().iter().any(|id|
            w.desk.thing(*id).is_some_and(|t| t.name == "Harbour map") && !w.desk.questions(*id).is_empty()))
            .await.expect("day loaded");
        let dock = *phone.desk.threads().iter().find(|id| phone.desk.thing(**id).is_some_and(|t| t.name == "Dock colours")).expect("dock");
        phone.open(dock).await.expect("dock loaded");
        assert!(phone.view(dock).iter().any(|(own, text)| !own && text.contains("~~~diff")));
        assert!(phone.view(dock).iter().any(|(own, text)| {
            !own && text.contains("+++ b/Views/Pier.swift\n@@ -17 +17 @@\n-let opacity = 0.4\n+let opacity = 1.0")
                && text.contains("+++ b/Tests/PierTests.swift\n@@ -23 +23 @@\n-#expect(opacity == 0.4)\n+#expect(opacity == 1.0)")
        }), "both hunks keep their file names and line ranges");
        call(&addr, "POST /quit").await;
        client.close().await;
    };
    timeout(Duration::from_secs(60), async {
        let (result, _) = tokio::join!(serve(listener), walk);
        result.expect("host");
    }).await.expect("completed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelling_an_invitation_does_not_end_the_walk() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.expect("control socket");
    let addr = listener.local_addr().expect("port").to_string();
    // Queue a complete request, then reset the connection before serve can write a response.
    let mut cancelled = TcpStream::connect(&addr).await.expect("connect");
    cancelled.write_all(format!("GET /invite HTTP/1.1\r\nHost: {addr}\r\n\r\n").as_bytes()).await.expect("request");
    #[allow(deprecated)]
    cancelled.set_linger(Some(Duration::ZERO)).expect("reset");
    drop(cancelled);
    let walk = async {
        let proof = call(&addr, "GET /proof").await;
        assert_eq!(proof["paired"], 0);
        call(&addr, "POST /quit").await;
    };
    timeout(Duration::from_secs(45), async {
        let (result, _) = tokio::join!(serve(listener), walk);
        result.expect("host");
    }).await.expect("walk completed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_inbox_walk_brings_questions_trouble_letters_and_issues_across_the_road() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.expect("control socket");
    let addr = listener.local_addr().expect("port").to_string();
    let walk = async {
        let invite = call(&addr, "GET /invite").await;
        let client = online(invite["relay"].as_str().expect("relay")).await.expect("phone");
        let road = client.pair(invite["link"].as_str().expect("link"), invite["digits"].as_str().expect("digits"))
            .await.expect("pair");
        let mut phone = Window::new(road, Saved::new(), 49);
        phone.until(|w| w.here() && w.agents && w.listed).await.expect("list");
        assert!(phone.desk.inbox(&[]).is_empty());
        call(&addr, "POST /inbox").await;
        phone.until(|w| w.desk.inbox(&[]).len() == 12 && w.desk.decisions().filter(|it| {
            it.source == "mail" && matches!(it.state, nova_model::Decided::Chosen { .. })
        }).count() == 2).await.expect("a dozen cards and two acknowledged letters");
        assert_eq!(phone.desk.came_in().len(), 8);
        // The home list can arrive before the conversations that carry the actual questions.
        phone.until(|w| w.desk.needs().iter().filter(|need| matches!(need, nova_desk::Need::Asks(id)
            if !w.desk.questions(*id).is_empty())).count() == 2).await.expect("both questions");
        assert!(phone.desk.needs().iter().any(|need| matches!(need, nova_desk::Need::Asks(id)
            if phone.desk.questions(*id).iter().any(|q| q.wants.is_some()))));
        for source in ["trouble", "mail", "linear"] {
            assert!(phone.desk.decisions().any(|it| it.source == source), "missing {source}");
        }
        let mut through = nova_desk::through::Through::default();
        through.turn(&phone.desk);
        let cards = through.each(&phone.desk).into_iter().filter_map(|at| through.card(&phone.desk, at));
        assert_eq!(cards.count(), 12);

        let mut web = projected::Inbox::default();
        web.turn(&phone.desk);
        let original = web.view(&phone.desk).expect("web inbox");
        let mut inbox = projected::Inbox::for_phone();
        inbox.turn(&phone.desk);
        let page = inbox.view(&phone.desk).expect("phone inbox");
        let rows = page["rows"].as_array().expect("rows");
        assert_eq!(page["count"], original["count"]);
        assert_eq!(page["count"][0], 4);
        let head = rows.iter().find(|row| row["kind"] == "Needs you").expect("shared heading");
        assert_eq!(head["count"], 4);
        assert_eq!(rows.iter().filter(|row| row["questionThread"].is_string()).count(), 4);
        assert!(!rows.iter().any(|row| row["kind"] == "Questions of agents" || row["kind"] == "Other things"));

        // A stopped session uses the same card as a question, with its own answers and address.
        let stopped = rows.iter().find(|row| row["notice"]["sign"] == "stopped").expect("stopped session");
        let thread = serde_json::from_value(stopped["questionThread"].clone()).expect("session id");
        assert_eq!(stopped["notice"]["who"], phone.desk.thing(thread).expect("session").name);
        let before = original["rows"].as_array().expect("web rows").iter()
            .find(|row| row["at"] == stopped["at"]).expect("same address");
        assert!(before["questionThread"].is_null());
        assert_eq!(stopped["seen"], before["seen"]);
        assert_eq!(stopped["notice"], before["notice"]);
        let go = stopped["notice"]["answers"].as_array().expect("answers").iter()
            .find(|button| button["words"] == "Go on").expect("retry");
        let turn = json!({"action":"turn", "at":stopped["at"]});
        inbox.act(&mut phone.desk, &turn.to_string()).expect("expand");
        inbox.turn(&phone.desk);
        let opened = inbox.view(&phone.desk).expect("after expanding");
        let same = opened["rows"].as_array().expect("rows").iter()
            .find(|row| row["at"] == stopped["at"]).expect("expanded card");
        assert_eq!(same["seen"], stopped["seen"]);
        assert_eq!(same["questionThread"], stopped["questionThread"]);
        let n = go["n"].as_u64().expect("button index") as usize;
        assert_eq!(same["card"]["buttons"][n]["words"], "Go on");

        for (key, name) in [("mail", "Mail"), ("linear", "Linear")] {
            let marked = rows.iter().filter(|row| {
                row["service"]["key"] == key && row["service"]["name"] == name
                    && row["then"].as_i64().is_some_and(|stamp| stamp > 0)
                    && row["who"].as_str().is_some_and(|who| !who.is_empty())
                    && row["what"].as_str().is_some_and(|what| !what.is_empty())
            });
            assert_eq!(marked.count(), 4, "who, what and when for {name}");
        }
        call(&addr, "POST /quit").await;
        client.close().await;
    };
    timeout(Duration::from_secs(60), async {
        let (result, _) = tokio::join!(serve(listener), walk);
        result.expect("host");
    }).await.expect("completed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_phone_pairs_two_computers_with_twelve_sessions_in_three_projects() {
    use nova_model::Mark;

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.expect("control socket");
    let addr = listener.local_addr().expect("port").to_string();
    let walk = async {
        let first = call(&addr, "GET /invite").await;
        let client = online(first["relay"].as_str().expect("relay")).await.expect("phone");
        let mut windows = Vec::new();
        for invite in [first, call(&addr, "GET /invite2").await] {
            let road = client.pair(invite["link"].as_str().expect("link"), invite["digits"].as_str().expect("digits"))
                .await.expect("pair");
            let mut phone = Window::new(road, Saved::new(), 72 + windows.len() as u128);
            phone.until(|w| w.here() && w.agents && w.listed).await.expect("list");
            windows.push(phone);
        }
        let proof = call(&addr, "GET /proof").await;
        assert_eq!(proof["paired"], 1);
        assert_eq!(proof["secondPaired"], 1);
        call(&addr, "POST /projects").await;
        let mut counts = std::collections::BTreeMap::new();
        let mut states = [0_usize; 4];
        for (w, (computer, n, laptop)) in windows.iter_mut().zip([("Studio", 8, false), ("Laptop", 4, true)]) {
            w.until(|w| {
                w.desk.threads().len() == n && w.desk.threads().iter().all(|id| {
                    w.desk.project_at(*id).is_some_and(|p| p.folder.is_some())
                        && w.desk.thing(*id).is_some_and(|it| match it.name.as_str() {
                            "Harbour map" => it.mark == Mark::Asks && w.desk.questions(*id).iter().any(|q| q.wants.is_some()),
                            "Offline tile cache" | "Retry delays" => it.mark == Mark::Stopped,
                            "Delivery receipts" | "Departure board" | "Footpath routing" => matches!(it.mark, Mark::Working { .. }),
                            _ => matches!(it.mark, Mark::Seen | Mark::Fresh),
                        })
                })
            }).await.expect("all projects");
            assert_eq!(w.desk.computers()[0].name, computer);
            assert_eq!(w.desk.computers()[0].laptop, laptop);
            for id in w.desk.threads() {
                let model = if laptop { "Opus 5.6" } else { "GPT-6.3 Astra" };
                assert_eq!(w.desk.pick_words(*id), (model.into(), "High".into()));
                *counts.entry(w.desk.project_at(*id).expect("project").name.to_string()).or_insert(0) += 1;
                let it = w.desk.thing(*id).expect("thread");
                match it.mark {
                    Mark::Working { .. } => states[0] += 1,
                    Mark::Stopped => states[1] += 1,
                    Mark::Seen | Mark::Fresh => states[2] += 1,
                    Mark::Asks => { assert_eq!(it.name, "Harbour map"); states[3] += 1; }
                    Mark::Idle => panic!("idle"),
                }
            }
        }
        assert_eq!(counts.len(), 3);
        for name in ["Harbour", "Atlas", "Signal"] {
            assert_eq!(counts.get(name), Some(&4));
        }
        assert!(states[..3].iter().all(|n| *n > 0));
        assert_eq!(states[3], 1);
        assert_eq!(states, [3, 2, 6, 1]);
        let studio = &mut windows[0];
        let ferry = studio.desk.threads().iter().copied()
            .find(|id| studio.desk.thing(*id).is_some_and(|it| it.name == report::TITLE)).expect("last ferry");
        studio.open(ferry).await.expect("ferry report");
        assert!(studio.view(ferry).iter().any(|(own, text)| !own && text.contains("\n~~~swift\n")
            && text.contains("\n| --- | --- | --- |\n") && text.ends_with("All three checks passed.")));
        let lights = studio.desk.threads().iter().copied()
            .find(|id| studio.desk.thing(*id).is_some_and(|it| it.name == "Harbour lights")).expect("lights");
        studio.open(lights).await.expect("read original session");
        studio.say(lights, "Check the beacon").expect("resume original session");
        studio.until(|w| w.view(lights).iter().any(|(own, text)| !own && text == "The beacon"))
            .await.expect("partial answer");
        call(&addr, "POST /continue").await;
        studio.until(|w| w.desk.questions(lights).iter().any(|q| q.wants.is_some())).await.expect("second permission");
        check_usage(&windows);
        call(&addr, "POST /quit").await;
        client.close().await;
    };
    timeout(Duration::from_secs(90), async {
        let (result, _) = tokio::join!(serve(listener), walk);
        result.expect("host");
    }).await.expect("completed");
}

// The walk drives a separate window for each road. The phone combines the plans from both.
fn check_usage(windows: &[Window]) {
    use nova_model::{Down, Host, HostId, PROTOCOL, StartId, ThingId};

    let mut desk = nova_desk::Desk::open([], windows[0].desk.now(), [9; 16]);
    for w in windows {
        let computer = &w.desk.computers()[0];
        let road = computer.name;
        let host = Host {
            id: HostId::new(),
            name: road.into(),
            system: "test".into(),
            laptop: computer.laptop,
            version: "1".into(),
        };
        desk.link(road);
        desk.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        desk.hear(road, Down::Plans(w.desk.plans_at(0)));
    }
    let plans = desk.plan_limits();
    assert_eq!(plans.len(), 2, "each computer has a distinct plan");
    for (computer, percent, nearly) in [("Studio", 94, true), ("Laptop", 39, false)] {
        let plan = plans.iter().find(|p| p.computer.as_deref() == Some(computer)).expect("computer plan");
        assert_eq!(plan.limits.len(), 1);
        let week = &plan.limits[0];
        assert_eq!((week.name.as_str(), week.percent, week.nearly), ("Week", percent, nearly));
        assert!(!week.until.is_empty());
    }
}
