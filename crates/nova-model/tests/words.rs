//! The words on the wire, as an older window or host would read them.
use nova_model::*;

#[test]
fn an_act_reads_the_same_on_both_sides() {
    let act = Do {
        id: ActId::new(),
        act: Act::Say {
            thing: ThingId::new(),
            item: ItemId::new(),
            text: "Buy something 20 times.".into(),
            files: vec![],
            pick: Some(Pick { agent: "claude".into(), model: None, effort: Some("high".into()) }),
            how: How::Now,
            chosen: vec![],
            by_hand: vec![],
        },
    };
    let json = serde_json::to_string(&Up::Do(act.clone())).unwrap();
    assert_eq!(serde_json::from_str::<Up>(&json).unwrap(), Up::Do(act));
    assert!(json.starts_with(r#"{"do":{"id":""#), "{json}");
    assert!(json.contains(r#""how":"now""#), "{json}");
}

/// Whoever chose it on a newer Nova gets less from an older one, never more.
#[test]
fn a_right_that_nobody_knows_is_to_ask_first() {
    for (word, is) in [
        ("all", Rights::All),
        ("auto", Rights::Auto),
        ("asks", Rights::Asks),
        ("reads", Rights::Reads),
        ("of_a_later_version", Rights::Asks),
    ] {
        assert_eq!(serde_json::from_value::<Rights>(word.into()).unwrap(), is, "{word}");
    }
    assert_eq!(serde_json::to_value(Rights::Auto).unwrap(), "auto");
    assert_eq!(
        serde_json::from_value::<Act>(serde_json::json!({"rights": "later"})).unwrap(),
        Act::Rights(Rights::Asks)
    );
}

#[test]
fn ids_sort_by_age_and_read_from_text() {
    let ids: Vec<ThingId> = (0..200).map(|_| ThingId::new()).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(ids[0].to_string().parse::<ThingId>().unwrap(), ids[0]);
}

const ID: &str = "01a29cd7-1f26-7188-892a-760ac164da6d";

#[test]
fn a_problem_with_one_skill_can_be_shown_in_its_own_row() {
    for notice in ["unreadable", "incomplete", "claude"] {
        let got =
            serde_json::json!({"skills":[{"id":{"home":"notes"},"name":"notes","description":"","notice":notice}]});
        let reply: Got = serde_json::from_value(got.clone()).unwrap();
        assert_eq!(serde_json::to_value(reply).unwrap(), got);
    }
}

#[test]
fn a_skill_preview_pins_a_folder_and_only_an_act_can_add_it() {
    use serde_json::json;
    let ask = json!({"skill_links":{"workspace":ID,"link":"https://github.com/example/recipes"}});
    let get: Get = serde_json::from_value(ask.clone()).unwrap();
    assert!(!matches!(get, Get::Unknown(_)), "no preview of a skill link");
    assert_eq!(serde_json::to_value(get).unwrap(), ask);
    let offer = json!({
        "repo":"example/recipes","folder":"writing/notes","tree":"1234567890abcdef1234567890abcdef12345678",
        "commit":"abcdef1234567890abcdef1234567890abcdef12",
        "name":"notes","description":"Keep notes.","files":2
    });
    let got = json!({"skill_links":[offer]});
    let reply: Got = serde_json::from_value(got.clone()).unwrap();
    assert_eq!(serde_json::to_value(reply).unwrap(), got);
    let talk = json!({"thing":ID,"items":[ID],"name":"notes","description":"Keep notes."});
    for source in [json!({"link":offer}), json!({"talk":talk})] {
        let add = json!({"add_skill":{"workspace":ID,"source":source}});
        let act: Act = serde_json::from_value(add.clone()).unwrap();
        assert!(!matches!(act, Act::Unknown(_)), "adding a skill has no receipt");
        assert_eq!(serde_json::to_value(act).unwrap(), add);
    }
}

#[test]
fn skills_are_asked_of_one_project_and_only_its_switch_is_kept() {
    let list = serde_json::json!({"skills": ID});
    let get: Get = serde_json::from_value(list.clone()).unwrap();
    assert!(!matches!(get, Get::Unknown(_)), "skills cannot be listed");
    assert_eq!(serde_json::to_value(&get).unwrap(), list);
    for source in ["home", "project"] {
        let key = serde_json::json!({(source): "writing/notes"});
        let switch = serde_json::json!({"switch_skill": {"workspace": ID, "skill": key, "on": false}});
        let act: Act = serde_json::from_value(switch.clone()).unwrap();
        assert!(!matches!(act, Act::Unknown(_)), "the switch has no receipt");
        assert_eq!(serde_json::to_value(act).unwrap(), switch);
        let row = serde_json::json!({"workspace": {
            "id":ID,"rev":3,"name":"Work","folder":null,"closed":false,"made":1,"skills_off":[key]
        }});
        let stored: Row = serde_json::from_value(row.clone()).unwrap();
        assert!(matches!(stored, Row::Workspace(_)));
        assert_eq!(serde_json::to_value(stored).unwrap(), row);
        let got = serde_json::json!({"skills":[{"id":key,"name":"notes","description":"Write the notes."}]});
        let answer: Got = serde_json::from_value(got.clone()).unwrap();
        assert_eq!(serde_json::to_value(answer).unwrap(), got);
    }
}

#[test]
fn a_skill_is_taken_away_and_brought_back_by_an_id_of_the_window() {
    use serde_json::json;
    for act in [
        json!({"remove_skill":{"id":ID,"workspace":ID,"skill":{"home":"writing/notes"}}}),
        json!({"remove_skill":{"id":ID,"workspace":ID,"skill":{"home":"writing/notes"},"is":ID}}),
        json!({"bring_skill":{"id":ID,"workspace":ID}}),
    ] {
        let it: Act = serde_json::from_value(act.clone()).unwrap();
        assert!(!matches!(it, Act::Unknown(_)), "it has no receipt: {act}");
        assert_eq!(serde_json::to_value(it).unwrap(), act);
    }
    let ask = json!({"skill_ways":ID});
    let get: Get = serde_json::from_value(ask.clone()).unwrap();
    assert!(!matches!(get, Get::Unknown(_)), "nobody says which can go");
    assert_eq!(serde_json::to_value(get).unwrap(), ask);
    let got = json!({"skill_ways":{
        "goes":[
            [{"home":"notes"},"alone"],
            [{"project":"hours"},"shared"],
            [{"home":"plugins/x/cup"},{"stays":"From the plugin Figma"}]
        ],
        "gone":[{"id":ID,"skill":{"project":"old"},"name":"old","until":9}]
    }});
    let reply: Got = serde_json::from_value(got.clone()).unwrap();
    assert_eq!(serde_json::to_value(reply).unwrap(), got);
}

/// Rows and items as they lie in files today. They must read and write the same in every later version: a new field
/// needs a default, a name never changes.
#[test]
fn what_is_in_a_file_today_can_always_be_read() {
    let rows = [
        r#"{"workspace":{"id":"ID","rev":3,"name":"Work","folder":"C:/work","closed":false,"made":1}}"#,
        r#"{"thing":{"id":"ID","rev":3,"workspace":"ID","kind":{"thread":{"pick":{"agent":"claude","model":"m","effort":null}}},"name":"One","line":"Done","mark":"fresh","settled":false,"made":1,"touched":2,"from":"ID"}}"#,
        r#"{"thing":{"id":"ID","rev":3,"workspace":"ID","kind":{"page":{"url":"https://example.com","profile":"agents"}},"name":"One","line":"","mark":{"working":{"work":"read"}},"settled":false,"made":1,"touched":2,"from":null}}"#,
        r#"{"thing":{"id":"ID","rev":3,"workspace":"ID","kind":{"terminal":{"shell":null}},"name":"One","line":"","mark":"asks","settled":true,"made":1,"touched":2,"from":null}}"#,
        r#"{"thing":{"id":"ID","rev":3,"workspace":"ID","kind":"room","name":"One","line":"","mark":"idle","settled":true,"made":1,"touched":2,"from":null}}"#,
        r#"{"decision":{"id":"ID","rev":3,"source":"nova","title":"t","why":"w","choices":["a"],"about":["ID",null],"made":1,"state":{"handled":{"how":"h","at":2,"undo":true}}}}"#,
        r#"{"decision":{"id":"ID","rev":3,"source":"github","from":"shop","title":"t","why":"w","choices":[{"label":"Merge","does":"final"},{"label":"Look first","speaks":"s","does":{"open":{"page":{"url":"https://example.com","profile":"mine"}}}},"Leave it"],"about":null,"url":"https://example.com","lines":[41,12],"until":5,"holds":true,"replies":true,"came":"c","busy":true,"made":1,"state":"open"}}"#,
        r#"{"rule":{"id":"ID","rev":3,"text":"Thursdays are fine for deliveries.","made":1}}"#,
        r#"{"room":{"id":"ID","rev":3,"thing":"ID","owner":{"id":"ID","name":"Kim"},"guests":[{"who":{"id":"ID","name":"Ada"},"may":"ask","see":"from_now","came":5}],"me":null}}"#,
        r#"{"server":{"id":"ID","rev":3,"name":"shop","reach":{"program":{"command":"npx","args":["-y","shop"]}},"keys":["TOKEN"],"on":true,"not_in":["ID"],"works":{"no":"w"},"tools":[{"name":"find","about":"a"}],"mail":true,"made":1}}"#,
        r#"{"server":{"id":"ID","rev":3,"name":"shop","reach":{"address":"https://example.com/mcp"},"on":false,"works":"yes","made":1}}"#,
        r#"{"server":{"id":"ID","rev":3,"name":"mail","reach":{"program":{"command":"nova","args":["mcp","mailbox","me@example.com","i","s"]}},"keys":["PASSWORD"],"on":true,"works":"yes","mail":true,"agents":true,"made":1}}"#,
        r#"{"server":{"id":"ID","rev":3,"name":"linear","reach":{"address":"https://example.com/mcp"},"login":"saved","on":true,"works":"yes","mail":true,"presses":true,"apart":true,"made":1}}"#,
        r#"{"decision":{"id":"ID","rev":3,"source":"linear","from":"Ada","title":"t","why":"w","choices":["Done"],"about":null,"replies":true,"whole":"t","same":"said 1","there":["ID","PAY-12"],"made":1,"state":"open"}}"#,
        r#"{"gone":{"thing":"ID"}}"#,
        r#"{"gone":{"server":"ID"}}"#,
        r#"{"plan":{"id":"ID","rev":3,"thing":"ID","title":"Open on Sundays","steps":[{"id":"ID","words":"a","by":"here","state":"todo"}],"at_once":3,"made":1}}"#,
        r#"{"plan":{"id":"ID","rev":3,"thing":"ID","title":"t","why":"w","steps":[{"id":"ID","words":"a","done_when":"d","needs":["ID"],"by":{"helper":{"agent":"codex","model":null,"effort":null}},"folder":"shop","state":{"stopped":"no"},"due":true,"then":"again","thing":"ID","came":"c","old":"o","yours":true,"wish":{"from":"ID","what":{"words":{"words":"b","done_when":"e"}}},"before":[{"thing":null,"words":"a","came":"c"}]},{"id":"ID","words":"b","by":{"helper":null},"state":"works","wish":{"what":"new"}}],"at_once":1,"together":true,"starts":2,"project":"ID","made":1}}"#,
        r#"{"plan":{"id":"ID","rev":3,"thing":"ID","title":"t","steps":[{"id":"ID","words":"a","by":"here","state":"todo","wish":[{"what":{"words":{"words":"b"}}},{"from":"ID","what":{"done_when":"e"}}]}],"at_once":3,"made":1}}"#,
        r#"{"gone":{"plan":"ID"}}"#,
        r#"{"draft":{"id":"ID","rev":3,"thing":"ID","on":"Laptop","text":"Half a","at":1}}"#,
        r#"{"gone":{"draft":"ID"}}"#,
    ];
    for json in rows.map(|r| r.replace("ID", ID)) {
        let row: Row = serde_json::from_str(&json).unwrap();
        let odd = matches!(&row, Row::Unknown(_) | Row::Thing(Thing { kind: Kind::Unknown(_), .. }));
        assert!(!odd && row.id() == Some(ID.parse().unwrap()), "{row:?}");
        assert_eq!(serde_json::to_string(&row).unwrap(), json);
    }
    // Removed fields in older files and frames are still accepted.
    assert!(matches!(
        serde_json::from_str::<Mark>(r#"{"working":{"work":"read","steps":[1,2]}}"#).unwrap(),
        Mark::Working { work: Work::Read }
    ));
    assert_eq!(
        serde_json::from_str::<terminal::Modes>(r#"{"arrows":true,"keypad":true}"#).unwrap(),
        terminal::Modes { arrows: true, ..Default::default() }
    );
    let bodies = [
        r#"{"said":{"by":"me","text":"hi","files":["C:/a"],"pick":null,"sent":"not_sent"}}"#,
        r#"{"said":{"by":{"person":{"id":"ID","name":"Kim"}},"text":"hi","files":[],"pick":null,"sent":"taken"}}"#,
        r#"{"said":{"by":{"person":"Kim"},"text":"hi","files":[],"pick":null,"sent":"taken"}}"#,
        r#"{"words":{"text":"hi","done":true}}"#,
        r#"{"thought":{"text":"hm","took":5}}"#,
        r#"{"call":{"tool":"run","target":"ls","result":"ok","state":"cut_off","took":null,"changes":{"files":1,"added":2,"removed":3}}}"#,
        r#"{"call":{"tool":{"other":"mcp"},"target":"","result":"","state":"done","took":1,"changes":null}}"#,
        r#"{"plan":{"phases":[{"name":"","steps":[{"text":"a","state":"now"}]}]}}"#,
        r#"{"ask":{"id":"ID","kind":{"permission":{"tool":"write","target":"a"}},"text":"t","why":"w","state":{"answered":"allow_always"}}}"#,
        r#"{"ask":{"id":"ID","kind":{"choice":{"options":[{"label":"l","note":"n"}],"many":true,"free":false}},"text":"t","why":"w","state":{"answered":{"picked":[0]}}}}"#,
        r#"{"ended":{"why":{"limit":{"until":9}},"took":4,"spent":{"input":1,"output":2,"cached":null,"dollars":0.5,"memory":[1,2]}}}"#,
        r#"{"note":"It was ended."}"#,
        r#"{"ended":{"why":{"failed":"no"},"took":4,"spent":null}}"#,
    ];
    for body in bodies {
        let json = item(body);
        let item: Item = serde_json::from_str(&json).unwrap();
        assert!(!matches!(item.body, Body::Unknown(_)), "{item:?}");
        assert_eq!(serde_json::to_string(&item).unwrap(), json);
    }
}

fn item(body: &str) -> String {
    format!(r#"{{"id":"ID","thing":"ID","n":7,"rev":3,"at":1,"run":"ID","body":{body}}}"#).replace("ID", ID)
}

/// What a later version adds is one odd line here, with its id and its place, and is written back as it was.
#[test]
fn what_a_later_version_adds_keeps_its_place_and_is_not_lost() {
    let row = format!(r#"{{"routine":{{"id":"{ID}","rev":9,"every":"day"}}}}"#);
    let kind = r#"{"thing":{"id":"ID","rev":3,"workspace":"ID","kind":{"sheet":{"rows":3}},"name":"One","line":"","mark":{"working":{"work":"dream","steps":null}},"settled":true,"made":1,"touched":2,"from":null}}"#;
    let (odd, thing): (Row, Row) =
        (serde_json::from_str(&row).unwrap(), serde_json::from_str(&kind.replace("ID", ID)).unwrap());
    assert!(matches!(odd, Row::Unknown(_)) && (odd.id(), odd.rev()) == (Some(ID.parse().unwrap()), 9), "{odd:?}");
    assert_eq!(serde_json::to_value(&odd).unwrap(), serde_json::from_str::<serde_json::Value>(&row).unwrap());
    let Row::Thing(thing) = thing else { panic!("{thing:?}") };
    assert_eq!((&*thing.name, thing.mark), ("One", Mark::Working { work: Work::Think }));
    assert_eq!(serde_json::to_string(&thing.kind).unwrap(), r#"{"sheet":{"rows":3}}"#);
    // A new kind of item, and a known one with a new word in it.
    for body in [
        r#"{"picture":{"file":"a.png"}}"#,
        r#"{"said":{"by":"me","text":"hi","files":[],"pick":null,"sent":"scheduled"}}"#,
    ] {
        let odd: Item = serde_json::from_str(&item(body)).unwrap();
        assert!(matches!(odd.body, Body::Unknown(_)) && odd.n == 7, "{odd:?}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&item(body)).unwrap(),
            serde_json::to_value(&odd).unwrap()
        );
    }
}

/// An older one reads the sentence and passes over what stands beside it. What it wrote itself reads as the same thing.
#[test]
fn a_memory_that_was_compacted_is_written_so_that_an_older_one_reads_it() {
    let note = format!(r#"{{"note":"{}"}}"#, nova_model::SHORTENED);
    let plain = item(&note);
    let more = plain.replace(&note, &format!(r#"{note},"compacted":{{"was":182000,"now":24000,"says":"One"}}"#));
    let of_grok =
        item(r#"{"note":"Earlier messages are summed up now. Grok Build gives the new size with its next answer."}"#);
    let read = |it: &str| serde_json::from_str::<Item>(it).unwrap();
    for it in [&plain, &more] {
        let value: serde_json::Value = serde_json::from_str(it).unwrap();
        assert_eq!(serde_json::to_value(read(it)).unwrap(), value);
    }
    assert_eq!(read(&of_grok), read(&plain), "one thing, whichever program it was");
    assert!(!matches!(read(&plain).body, Body::Note(_)), "nobody compares sentences to know it");
}

#[test]
fn only_a_real_answer_fits_a_question() {
    let choice = |many, free| {
        let option = |label: &str| Choice { label: label.into(), note: String::new() };
        AskKind::Choice { options: vec![option("red"), option("green")], many, free }
    };
    let words = |words: &str| Answer::Words(words.into());
    let press = AskKind::Permission { tool: Tool::Run, target: "ls".into(), always: true };
    let (one, many, free) = (choice(false, false), choice(true, false), choice(false, true));
    for (kind, answer, fits) in [
        (&press, Answer::Allow, true),
        (&press, words("Allow"), false),
        (&press, Answer::Picked(vec![0]), false),
        (&one, Answer::Allow, false),
        (&one, Answer::Picked(vec![1]), true),
        (&one, Answer::Picked(vec![]), false),
        (&one, Answer::Picked(vec![2]), false),
        (&one, Answer::Picked(vec![0, 1]), false),
        (&one, words("blue"), false),
        (&many, Answer::Picked(vec![1, 0]), true),
        (&many, Answer::Picked(vec![1, 1]), false),
        (&many, Answer::Picked(vec![]), false),
        (&free, words("blue"), true),
        (&free, words(" "), false),
    ] {
        assert_eq!(answer.fits(kind), fits, "{answer:?} to {kind:?}");
    }
    for kind in [&press, &one, &many, &free] {
        assert!(Answer::Deny.fits(kind));
    }
}

/// Window and host are not always of the same day, so these words stay as they are.
#[test]
fn changes_read_the_same_on_both_sides_and_what_an_older_host_does_not_say_is_nothing() {
    use nova_model::changes::*;
    let thing: ThingId = ID.parse().unwrap();
    let what = What { path: "a b.ts".into(), ids: vec!["p1".into()], lines: Some((2, 5)) };
    let act = Do { id: ActId::new(), act: Act::Changes(DoChanges::Drop { thing, span: Span::Last, what }) };
    let json = serde_json::to_string(&act).unwrap();
    let words = format!(
        r#""changes":{{"drop":{{"thing":"{ID}","span":"last","what":{{"path":"a b.ts","ids":["p1"],"lines":[2,5]}}}}}}"#
    );
    assert!(json.contains(&words), "{json}");
    assert_eq!(serde_json::from_str::<Do>(&json).unwrap(), act);
    let ask = Get::Changes(AskChanges::Look { thing, span: Span::Folder });
    let json = serde_json::to_string(&ask).unwrap();
    assert_eq!(json, format!(r#"{{"changes":{{"look":{{"thing":"{ID}","span":"folder"}}}}}}"#));
    let old = r#"{"id":"l1","files":[{"path":"a","parts":[{"id":"p1","runs":[["added",3]],"kept":"some"}]}],"new":7}"#;
    let look: Look = serde_json::from_str(old).unwrap();
    assert_eq!((look.span, look.last, look.files[0].parts[0].kept), (Span::Last, false, Kept::Some));
    assert_eq!(look.files[0].parts[0].runs, [(Is::Added, 3)]);
}

#[test]
fn a_thread_is_named_after_its_first_words_and_does_not_end_in_the_middle_of_a_thought() {
    let file = ["C:\\work\\plan.pdf".to_owned()];
    for (said, files, name) in [
        ("Fix the login on my phone please", &[][..], Some("Fix the login")),
        ("Write a file hello.txt with three lines", &[], Some("Write a file hello.txt")),
        ("do some deep research on OpenDive, how they search and what we can learn", &[], Some("OpenDive research")),
        ("do some deep research for me on opendive and what they do and how they work", &[], Some("Opendive research")),
        ("give me a review of the landing page please and thanks", &[], Some("Landing page review")),
        ("Can you please do a review of the last commit?", &[], Some("Last commit review")),
        // Was "Research on how they do", which is just the middle of a thought that this test is against.
        ("research on how they do it", &[], Some("Research on how they do it")),
        ("Can you please fix the login, it is broken on phones", &[], Some("Fix the login")),
        ("hey Nova, can you build me a small shop for me", &[], Some("Build me a small shop")),
        ("I need a dashboard that shows revenue per country", &[], Some("Dashboard that shows revenue")),
        ("I\u{2019}d like you to tidy the readme please", &[], Some("Tidy the readme")),
        (
            "kannst du mir bitte die Rechnung f\u{fc}r M\u{e4}rz machen?",
            &[],
            Some("Rechnung f\u{fc}r M\u{e4}rz machen"),
        ),
        ("Tell me a story about whales", &[], Some("Story about whales")),
        ("Hi", &[], None),
        ("hey, can you help me?", &[], None),
        ("can you help me", &file, Some("plan.pdf")),
        ("Look at it", &[], Some("Look at it")),
        ("What is this for", &[], Some("What is this for")),
        ("and the", &[], Some("And the")),
        ("the list is empty", &[], Some("The list is empty")),
        ("checkout.ts is wrong", &[], Some("checkout.ts is wrong")),
        ("Make it blue, now please, and", &[], Some("Make it blue")),
        ("\n\n## Fix  the\tlogin\nand more", &[], Some("Fix the login")),
        ("iPhone layout is wrong", &[], Some("iPhone layout is wrong")),
        ("checkout.ts fails", &[], Some("checkout.ts fails")),
        ("Add a line `butter 4` to `src/*.txt`", &[], Some("Add a line butter 4")),
        ("Tidy src/**/*.rs", &[], Some("Tidy src/**/*.rs")),
        ("> Orders fail\nFrom Linear: https://linear.app/PAY-12", &[], Some("Orders fail")),
        (" ", &file, Some("plan.pdf")),
        ("", &[], None),
    ] {
        assert_eq!(first_name(said, files).as_deref(), name, "{said:?}");
    }
    let long = first_name(&"Donaudampfschifffahrt ".repeat(5), &[]).unwrap();
    assert_eq!(long, "Donaudampfschifffahrt", "a word is not cut to fill the room");
}

/// As people really begin, in a hurry and with mistakes.
#[test]
fn what_people_say_first_becomes_what_it_is_about() {
    let mut wrong = vec![];
    let picture = ["/tmp/drop/Screenshot 4.png".to_owned()];
    for (said, name) in [
        ("hey can you have a look at the till, it charges twice when I press pay", "Till charges twice"),
        ("I would like you to have a look at why the build is so slow", "Build is so slow"),
        ("fix teh login on my phone plz", "Fix teh login"),
        ("pls add a dark mode to the settings page", "Add a dark mode"),
        ("cna you rename the project to Orchard", "Rename the project to Orchard"),
        ("there is a bug in checkout.ts where the total is wrong after a refund", "Bug in checkout.ts"),
        ("write tests for the parser", "Write tests for the parser"),
        ("What does this repo do?", "What does this repo do"),
        ("how do I deploy this to the server", "Deploy this to the server"),
        ("i think the invoices are sent twice, can you check?", "Invoices are sent twice"),
        (
            "TypeError: Cannot read properties of undefined (reading 'total') at cart.js:41",
            "TypeError Cannot read properties",
        ),
        ("Look into the memory leak in the image viewer and fix it", "Memory leak"),
        ("make the sidebar wider and remember its width", "Make the sidebar wider"),
        ("Please update the readme with the new install steps", "Update the readme"),
        ("refactor src/payments/gateway.rs so that retries are idempotent", "Refactor gateway.rs"),
        ("look at https://git.example.com/acme/shop/pull/412 and tell me if it is safe to merge", "Pull 412"),
        ("Build a landing page for a bakery in Lisbon", "Build a landing page"),
        ("I want to learn how transformers work", "How transformers work"),
        ("compare postgres and sqlite for our use case", "Compare postgres and sqlite"),
        ("can u check why my tests keep failing on ci", "Tests keep failing on ci"),
        ("I'd love a page that shows the weather", "Page that shows the weather"),
        ("# Task\n\nMigrate the orders table to the new schema", "Migrate the orders table"),
        ("\u{201c}Checkout\u{201d} button does nothing", "Checkout button does nothing"),
        ("/review the last commit", "Review the last commit"),
        ("the app crashes", "The app crashes"),
        ("kannst du dir mal die Kasse anschauen, sie bucht doppelt ab", "Kasse bucht doppelt ab"),
        ("Bitte den Login auf dem Handy reparieren", "Login auf dem Handy reparieren"),
        ("ich m\u{f6}chte dass die Seite schneller l\u{e4}dt", "Seite schneller l\u{e4}dt"),
        ("warum ist der Build so langsam?", "Build so langsam"),
        ("schreib mir bitte Tests f\u{fc}r den Parser", "Schreib Tests f\u{fc}r den Parser"),
        ("hi, kanst du mir helfen die Rechnungen zu sortiren", "Rechnungen zu sortiren"),
        ("es gibt einen Fehler in warenkorb.tsx wenn man zur\u{fc}ck geht", "Fehler in warenkorb.tsx"),
        ("mach die \u{dc}berschrift gr\u{f6}\u{df}er", "Mach die \u{dc}berschrift gr\u{f6}\u{df}er"),
        ("Wie funktioniert die Anmeldung?", "Wie funktioniert die Anmeldung"),
        ("Guten Morgen! Ich hab ein Problem mit dem Drucker", "Problem mit dem Drucker"),
        ("Zusammenfassung von dem Meeting gestern", "Zusammenfassung von dem Meeting"),
        ("\u{fc}bersetze die README ins Englische", "\u{dc}bersetze die README ins Englische"),
        ("fix this", "Fix this"),
        ("weiter", "Weiter"),
        ("mach das bitte", "Mach das"),
        // A question that is cut keeps a word that says what it is about.
        ("Who should get the money back when a gift is returned?", "Who should get the money"),
        ("What should we do about the login page on phones", "Login page on phones"),
        ("How can the till print two receipts for one order?", "How can the till print"),
        ("wer soll das Geld bekommen wenn ein Geschenk zur\u{fc}ck kommt?", "Wer soll das Geld bekommen"),
        ("where did all of the old invoices from last year go", "Old invoices"),
        // One word more than the most ends the sentence, and does not break it.
        ("Add where the stock comes from, and what happens after the parcel", "Add where the stock comes from"),
        ("", "Screenshot 4.png"),
    ] {
        let is = first_name(said, &picture).unwrap();
        assert!(is.chars().count() <= 36 && is.split(' ').count() <= 6, "{is}");
        wrong.extend((is != name).then(|| format!("{said:?} is {is:?} and not {name:?}")));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_name_never_ends_on_a_word_that_wants_another_one() {
    for (said, name) in [
        ("check my gmail for what is new", "Check my gmail"),
        ("fail The shop does not answer", "Fail The shop"),
        ("The till upstairs today doesn\u{2019}t print", "The till upstairs today"),
        ("ask the baker how many loaves we need", "Ask the baker"),
        // Nothing was cut here, and it ends as the person ended it.
        ("find out how", "Find out how"),
    ] {
        assert_eq!(first_name(said, &[]).as_deref(), Some(name), "{said:?}");
    }
}

/// Such a session is asked for its name once more, when there is an answer that says what it is about.
#[test]
fn words_that_say_nothing_are_known() {
    for said in [
        "",
        "?",
        "hi",
        "fix this",
        "Fix it please!",
        "continue",
        "go on",
        "ok do it",
        "can you help me",
        "look at it",
        "weiter",
        "mach das bitte",
    ] {
        assert!(says_nothing(said), "{said:?}");
    }
    for said in ["fix the login", "checkout.ts", "Weather", "fix this\n\nerror in cart.js", "behebe den Login"] {
        assert!(!says_nothing(said), "{said:?}");
    }
}

/// What a program or an agent calls it stands beside all the others, so it is no longer and no louder.
#[test]
fn a_name_that_is_given_goes_by_the_same_rule() {
    for (given, name) in [
        ("\"Fix the login bug.\"", Some("Fix the login bug")),
        ("Session: Till charges twice", Some("Till charges twice")),
        ("Task: The till charges twice", Some("Till charges twice")),
        ("Help with the tax return", Some("Tax return")),
        ("**Kasse bucht doppelt**", Some("Kasse bucht doppelt")),
        ("\u{1f680} Ship the release", Some("Ship the release")),
        (
            "Implementing the user authentication flow for the mobile application",
            Some("Implementing the user authentication"),
        ),
        ("Research on OpenDive", Some("OpenDive research")),
        ("New session", None),
        ("  ", None),
    ] {
        assert_eq!(given_name(given, WORDS).as_deref(), name, "{given:?}");
    }
    let short = given_name("Check all links of the front page", HELPER).unwrap();
    assert_eq!(short, "Check all links");
}

/// What a card cannot take back it says before the press. An answer of a later version is taken for one of those.
#[test]
fn an_answer_that_nobody_knows_counts_as_one_that_cannot_be_taken_back() {
    let way: Way = serde_json::from_str(r#"{"label":"Sell the shop","does":"sell"}"#).unwrap();
    assert_eq!(way.does, Does::Final);
    let way: Way = serde_json::from_str(r#""All right""#).unwrap();
    assert_eq!(way, Way::new("All right", Does::Back));
}

#[test]
fn a_server_sign_in_is_private_even_in_a_message_log() {
    use serde_json::json;
    let sent = json!({"server":{"sign_in":{"server":ServerId::new()}}});
    let get = serde_json::from_value::<Get>(sent.clone()).unwrap();
    assert!(matches!(get, Get::Server(_)));
    assert_eq!(serde_json::to_value(&get).unwrap(), sent);
    let mark = uuid::Uuid::now_v7().to_string();
    let sent = json!({"visit":format!("https://example.org/allow?state={mark}")});
    let got = serde_json::from_value::<Got>(sent.clone()).unwrap();
    assert_eq!(serde_json::to_value(&got).unwrap(), sent);
    assert!(!format!("{got:?}").contains(&mark));
}

/// Also not when somebody writes a whole message into a log.
#[test]
fn what_is_secret_in_a_server_is_never_printed() {
    use servers::{AskServer, Patience, Reach, Ready};
    let (secret, server) = ("hunter2".to_owned(), ServerId::new());
    let asks = [
        AskServer::Add { text: format!("TOKEN={secret} shop"), mail: false },
        AskServer::List { proof: secret.clone() },
    ];
    for ask in asks {
        let up = Up::Get { id: 1, get: Get::Server(ask) };
        assert!(serde_json::to_string(&up).unwrap().contains(&secret));
        assert!(!format!("{up:?}").contains(&secret), "{up:?}");
    }
    let ready = Ready {
        name: "shop".into(),
        reach: Reach::Address(format!("https://example.com/{secret}")),
        with: vec![("TOKEN".into(), secret.clone())],
        access: Some(servers::Access { grant: server.0, bearer: secret.clone() }),
        secrets: vec![secret.clone()],
        folder: "/".into(),
        tools: vec![],
        reads: false,
        patience: Patience { start: 1, silent: 1 },
    };
    assert!(!format!("{ready:?}").contains(&secret), "{ready:?}");
}

#[test]
fn a_line_of_a_list_has_no_marks_in_it() {
    let line = |text: &str| plain_line(text);
    assert_eq!(line("\n## All of it is **done** in `src/lib.rs`."), "All of it is done in src/lib.rs.");
    assert_eq!(
        line("**Done:** see [the notes](/tmp/n.md) and [`pay.ts`](src/pay.ts)"),
        "Done: see the notes and pay.ts"
    );
    // What stands in code is meant as it is, and what is no mark stays.
    assert_eq!(line("Reads `src/**/*.rs` and 2 * 3"), "Reads src/**/*.rs and 2 * 3");
    assert_eq!(line("An [open one and a(b)"), "An [open one and a(b)");
    assert_eq!(line("`pay.ts` is **done**, *really*"), "pay.ts is done, really");
    // A chart and cards are known by their name, not by how they are written.
    assert_eq!(line("```mermaid\nxychart-beta\n  title \"Orders\"\nbar [1]\n```\nMore."), "Orders");
    assert_eq!(line("```mermaid\npie title Bread\n\"Rye\" : 1\n```"), "Bread");
    assert_eq!(line("```mermaid\ngraph TD\nA-->B\n```\nSo."), "So.");
    assert_eq!(line(":::cards\n:::card Fly\n- **Price** 7\n:::\n:::"), "Fly");
}

/// A turn that ends with a form says in the list what it asks, and not how that is written.
#[test]
fn what_one_presses_is_known_by_its_name_in_a_list() {
    let line = |text: &str| plain_line(text);
    assert_eq!(line("```ask\ntitle Before I begin\nWhen? | a day, *2027-06-19 | A Saturday\n```"), "Before I begin");
    assert_eq!(line("```ask\nWhen? | a day, *2027-06-19 | A Saturday\nHow many?\n```"), "When?");
    assert_eq!(line("```choice\n*Loft \\| new | \u{20ac}320\nBarn | \u{20ac}180\n```"), "Loft | new");
    assert_eq!(line("```numbers\n\nOrders | 14 | 9, 12, 14\n```\nMore."), "Orders");
    assert_eq!(line("```steps\ndone Photos | 3.1 GB\nnow: Prices\n```"), "Photos");
    assert_eq!(line("```chart\ntitle Where the money goes\nFood | Guests * 45\n```"), "Where the money goes");
    assert_eq!(
        line("```numbers\nWith {guests | 10 to 60, *24} it is {Together | guests * 45}.\n```"),
        "With guests it is Together."
    );
    assert_eq!(line("```choice\ntitle Loft | Barn?\n*Loft\nBarn\n```"), "Loft | Barn?");
    let all =
        "Two things first.\n\n```ask\ntitle Before I begin\nWhen? | a day\nWho pays? | *We, You\n```\n\nThen I go on.";
    assert_eq!(nova_model::plain(all), "Two things first. Before I begin When? Who pays? Then I go on.");
}

#[test]
fn all_of_an_answer_reads_as_plain_words_on_one_line() {
    let says = "## Done\n\nCards are **charged once** now, see [the test](/tmp/t.rs):\n\n- `pay.ts` keeps the key\n\n```rust\nlet all = 2 ** 3; // **as it is**\n```\n\n| Part | Before |\n|---|---:|\n| reader | 4.2 ms |";
    let plain = "Done Cards are charged once now, see the test: pay.ts keeps the key let all = 2 ** 3; // **as it is** Part, Before reader, 4.2 ms";
    assert_eq!(nova_model::plain(says), plain);
}

/// What a window knows by its words comes from engines of every age, and goes to windows of every age: an update of Nova never
/// changes them. What a person reads for them is the matter of the window (`nova_desk::words::of_note`).
#[test]
fn what_is_known_by_its_words_keeps_them() {
    for (is, was) in [
        (
            STRANGE,
            "This window and Nova's engine are not the same version. The engine changes when nothing runs in it. If it does not, close Nova everywhere and open it again.",
        ),
        (CLOSED, "This room is not open to you. Ask its owner for a new invitation."),
        (NOT_BACK, "Could not take it back."),
        (NOT_ENDED, "Could not stop it"),
        (KEEPS_ACCOUNT, "A session works with this account. Stop it, or wait until it is done."),
        (HAD_ENDED_GOES_ON, "It had ended. What runs there now goes on."),
        (plans::AT_LIMIT, "The limit of its agent is reached."),
    ] {
        assert_eq!(is, was);
    }
    assert!(NOT_LET.starts_with("macOS has not allowed it yet. In System Settings, Privacy & Security, turn on "));
}

/// A window and a host of different versions: what the other does not say reads as nothing, what is new is passed over.
#[test]
fn a_job_reads_in_both_directions() {
    use serde_json::json;
    let least = json!({"id": JobId::new(), "thing": ThingId::new(), "kind": "container", "words": "docker run shop", "since": 5});
    let it: Job = serde_json::from_value(least).unwrap();
    assert_eq!((it.kind, it.state, it.settled, it.ports.len()), (JobKind::Command, JobState::Runs, false, 0));
    let more = json!({"id": it.id, "thing": it.thing, "kind": "server", "words": "npm run dev", "folder": "/shop", "since": 5,
        "ports": [{"port": 5173, "page": "Shop", "secure": true}], "state": "sleeps", "from_later": [1]});
    let it: Job = serde_json::from_value(more).unwrap();
    assert_eq!((it.kind, it.state), (JobKind::Server, JobState::Runs));
    assert_eq!((it.ports[0].address().as_str(), it.ports[0].page.as_deref()), ("http://localhost:5173", Some("Shop")));
    let down =
        serde_json::to_value(Down::Jobs(vec![Job { state: JobState::Stopped, settled: true, ..it.clone() }])).unwrap();
    assert_eq!((&down["jobs"][0]["state"], &down["jobs"][0]["settled"]), (&json!("stopped"), &json!(true)));
    let act = serde_json::to_value(Act::Job { thing: it.thing, job: it.id, on: true, since: None }).unwrap();
    assert_eq!(act, json!({"job": {"thing": it.thing, "job": it.id, "on": true}}));
}

/// A helper that waits its turn, for a window that knows of that and for one that does not.
#[test]
fn a_helper_that_waits_reads_in_both_directions() {
    let new = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "Till".into(), 5);
    let old = serde_json::to_value(&new).unwrap();
    assert!(
        ["waits", "part", "did"].iter().all(|it| old.get(it).is_none()),
        "nothing new is said when there is nothing"
    );
    assert_eq!(serde_json::from_value::<Thing>(old).unwrap(), new);
    let waits = Thing { waits: true, part: Some("Read the pages".into()), did: Some(7), ..new };
    let said = serde_json::to_value(&waits).unwrap();
    assert_eq!((&said["waits"], &said["part"], &said["did"]), (&true.into(), &"Read the pages".into(), &7.into()));
    assert_eq!(serde_json::from_value::<Thing>(said.clone()).unwrap(), waits);
    let lacks = |word: &str| {
        let mut said = said.clone();
        said["lacks"] = word.into();
        serde_json::from_value::<Thing>(said).unwrap().lacks
    };
    assert_eq!([lacks("memory"), lacks("processor")], [Some(Lacks::Memory), Some(Lacks::Processor)]);
    assert_eq!(lacks("something newer"), Some(Lacks::Room));
}
