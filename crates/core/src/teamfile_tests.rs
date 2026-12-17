//! Every key and path below is an obviously fake test value.
use super::*;
use crate::group::MemberKind;
use crate::pilots::{Mark, Memory, Permission, Pilot, Review};
use crate::teammates::{check_routine, Device, RoutineProfile};
use serde_json::{json, Value};

const FAKE_KEY: &str = "sk-test-0000000000000000";

fn store() -> Store {
    Store::memory_db().expect("an in-memory store opens")
}

/// A Pilot made as New Pilot makes one, with its words and a routine that is on.
fn pilot(s: &Store, name: &str, instructions: &str) -> Teammate {
    let t = s
        .pilot_create(&Draft {
            name: name.into(),
            role: "Researcher".into(),
            agent: "claude".into(),
            model: Some("sonnet".into()),
            ..Default::default()
        })
        .expect("the pilot is made");
    let mut t = s
        .pilot_set(
            &t.id,
            &json!({ "instructions": instructions, "rules": ["Plain words."] }),
        )
        .expect("its words are set");
    t.routine = Some(
        check_routine(&Routine {
            every_minutes: Some(60),
            prompt: "Check the news.".into(),
            enabled: true,
            project: Some("/Users/ana/work".into()),
            ..Default::default()
        })
        .expect("the routine is fine"),
    );
    s.put_teammate(&t).expect("stored");
    t
}

fn channel(s: &Store, title: &str, pilots: &[&str]) -> i64 {
    let id = s
        .create_thread_as(title, "claude", None, "project", None)
        .expect("a channel thread");
    s.ensure_thread_chat(id).expect("its chat");
    for p in pilots {
        s.add_thread_teammate(id, p, "me")
            .expect("added")
            .expect("the pilot exists");
    }
    id
}

fn studio() -> Store {
    let s = store();
    pilot(&s, "Scout", "Cite every claim.");
    pilot(&s, "Lead", "Hand parts out.");
    channel(&s, "Launch", &["scout", "lead"]);
    channel(&s, "Only people", &[]);
    s
}

/// What a store holds that an import may touch, so a test can say nothing changed.
fn snapshot(s: &Store) -> (Vec<Teammate>, Vec<(i64, String)>, i64) {
    let members: i64 = s
        .conn
        .query_row("SELECT count(*) FROM chat_members", [], |r| r.get(0))
        .expect("counted");
    (
        s.teammates().expect("read"),
        s.team_channels().expect("read"),
        members,
    )
}

fn import(s: &Store, text: &str) -> Result<Imported, String> {
    let file = read(text)?;
    let plan = s.team_plan(&file, None)?;
    s.team_import(&plan, None, "Ana Ruiz")
}

#[test]
fn team_file_starts_with_its_version_and_is_named_for_the_team() {
    let text = studio().team_export("Studio", None).expect("exported");
    assert!(
        text.starts_with("{\n  \"nova_team\": 1,\n  \"name\": \"Studio\","),
        "{text}"
    );
    assert_eq!(EXTENSION, ".nova-team.json");
}

#[test]
fn a_team_file_holds_pilots_channels_and_paused_routines() {
    let text = studio().team_export("Studio", None).expect("exported");
    let file = read(&text).expect("it reads back");
    let names: Vec<&str> = file.pilots.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Lead", "Scout"], "sorted by name");
    let scout = &file.pilots[1];
    assert_eq!(scout.instructions.as_deref(), Some("Cite every claim."));
    assert_eq!(scout.model.as_deref(), Some("sonnet"));
    let routine = scout.routine.as_ref().expect("its routine");
    assert!(routine.paused, "paused in the file itself");
    assert_eq!(routine.every_minutes, Some(60));
    assert_eq!(
        file.channels,
        [FileChannel {
            name: "Launch".into(),
            pilots: vec!["Lead".into(), "Scout".into()]
        }],
        "a channel with none of the team's Pilots stays out"
    );
    for out in [
        "project",
        "enabled",
        "since",
        "permission",
        "approval",
        "created_at",
        "\"id\"",
    ] {
        assert!(!text.contains(out), "{out} is not in the file");
    }
}

/// A Pilot with every field set. A struct literal with no `..`, so a new field does not build until it is set here.
fn full() -> Teammate {
    Teammate {
        id: "scout".into(),
        name: "Scout".into(),
        role: "Researcher".into(),
        job: "Find out.".into(),
        color: "#0A84FF".into(),
        head: Head::Circle,
        agent: "claude".into(),
        model: Some("sonnet".into()),
        effort: Some("high".into()),
        routing: Some("Market questions.".into()),
        routine: Some(Routine {
            every_minutes: Some(60),
            on: Some("app_start".into()),
            prompt: "Check.".into(),
            enabled: true,
            project: Some("work".into()),
            at: Some(At {
                time: "09:00".into(),
                weekdays: vec![1],
                since: Some(1),
                tz: None,
            }),
            since: Some(1),
            ..Default::default()
        }),
        routines: vec![RoutineProfile::default()],
        device: Some(Device {
            key: "a".repeat(64),
            name: "Desk PC".into(),
        }),
        approval: Some(crate::approval::Mode::Ask),
        tools: Some(vec!["Read".into()]),
        created_at: 1,
        pilot_uid: Some(crate::ids::PilotId::new().0),
        pilot: Pilot {
            mark: Some(Mark {
                family: "rays".into(),
                lines: 3,
                angle: 0,
                seed: 1,
                colour: Some(1),
                ascii_preset: None,
                bot: None,
            }),
            permission: Some(Permission::AskFirst),
            ask_before: vec!["email".into()],
            sandbox: Some("box".into()),
            spend_cap_month_usd: Some(5.0),
            skills: vec!["research".into()],
            paused: true,
            voice: Some(Voice {
                reply_words: Some(100),
                cite: Some(true),
                asks: Some("ask_when_unclear".into()),
                tone: vec!["warm".into()],
            }),
            instructions: Some("Cite.".into()),
            done_when: Some("Sourced.".into()),
            rules: vec!["Plain.".into()],
            memory: Some(Memory {
                read: vec!["own".into()],
                write: None,
            }),
            review: Some(Review {
                reviewer: Some("lead".into()),
                lenses: vec![],
                min_lines: None,
            }),
        },
        extra: Default::default(),
    }
}

fn keys(v: &Value, prefix: &str, out: &mut BTreeSet<String>) {
    for (k, v) in v.as_object().expect("an object") {
        let path = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        let carried = FIELDS.iter().any(|(f, c, _)| *f == path && *c == Carry::In);
        if carried && v.is_object() {
            keys(v, &path, out);
        }
        out.insert(path);
    }
}

#[test]
fn every_teammate_field_is_classified_in_or_out() {
    let mut stored = BTreeSet::new();
    keys(
        &serde_json::to_value(full()).expect("serializes"),
        "",
        &mut stored,
    );
    let table: BTreeSet<String> = FIELDS.iter().map(|(k, _, _)| k.to_string()).collect();
    assert_eq!(
        stored, table,
        "a stored key with no line in FIELDS, or a line with no key"
    );
    // Positive control: the walk does find a key the table does not name.
    let mut t = serde_json::to_value(full()).expect("serializes");
    t["from_a_newer_build"] = json!(1);
    let mut more = BTreeSet::new();
    keys(&t, "", &mut more);
    assert_ne!(more, table);
}

#[test]
fn the_file_carries_exactly_the_fields_marked_in() {
    let file = serde_json::to_value(file_pilot(&full())).expect("serializes");
    let mut got = BTreeSet::new();
    keys(&file, "", &mut got);
    let carried: BTreeSet<String> = FIELDS
        .iter()
        .filter(|(_, c, _)| *c == Carry::In)
        .map(|(k, _, _)| k.to_string())
        .collect();
    // The file's routine says `paused` where the store says `enabled`.
    got.remove("routine.paused");
    assert_eq!(got, carried);
}

#[test]
fn the_team_file_doc_lists_what_the_code_carries() {
    let doc = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/TEAM-FILE.md"
    ))
    .expect("docs/TEAM-FILE.md is there");
    let table = doc
        .split("<!-- fields -->\n")
        .nth(1)
        .and_then(|rest| rest.split("<!-- /fields -->").next())
        .expect("the doc has its fields markers");
    assert_eq!(
        table,
        fields_doc(),
        "write fields_doc() into docs/TEAM-FILE.md"
    );
}

#[test]
fn a_home_folder_is_refused_and_ordinary_slashes_pass() {
    let home = Path::new("/Users/ana");
    for bad in [
        "Open /Users/ana/notes first",
        "see /Users/bo/x",
        "(/home/bo/src)",
        r"C:\Users\Bo\Desktop",
        "C:/Users/Bo/notes",
    ] {
        assert!(holds_home(bad, None), "{bad}");
    }
    assert!(
        holds_home("look in /users/ana", Some(home)),
        "the profile's own home, any case"
    );
    assert!(
        holds_home(r"look in \Users\ana", Some(home)),
        "either separator"
    );
    for fine in [
        "Run /review before you ship.",
        "and/or",
        "https://docs.example/a/b",
        "https://docs.example/users/bo/profile",
        "~/notes",
        "/usr/bin/env",
        "/Users",
    ] {
        assert!(!holds_home(fine, Some(home)), "{fine}");
    }
    let s = studio();
    s.pilot_set(
        "scout",
        &json!({ "instructions": "Read /Users/ana/plan.md first." }),
    )
    .expect("set");
    assert_eq!(
        s.team_export("Studio", Some(home)),
        Err(say::home("Scout's instructions"))
    );
}

#[test]
fn an_imported_routine_is_paused() {
    let text = studio().team_export("Studio", None).expect("exported");
    let b = store();
    let done = import(&b, &text).expect("imported");
    assert_eq!(done.pilots.len(), 2);
    for t in b.teammates().expect("read") {
        let r = t.routine.expect("its routine came");
        assert!(!r.enabled, "{} arrives paused", t.name);
        assert_eq!(r.project, None);
    }
    let plan = b
        .team_plan(&read(&text).expect("reads"), None)
        .expect("plan");
    assert!(plan.notes().contains(&say::PAUSED.to_string()));
}

fn one_pilot(extra: &str) -> String {
    format!(
        r#"{{"nova_team":1,"name":"Studio","pilots":[{{"name":"Scout","agent":"claude"{extra}}}]}}"#
    )
}

#[test]
fn a_file_naming_a_command_server_or_url_is_refused() {
    for k in RUNNABLE {
        let text = one_pilot(&format!(r#","{k}":"x""#));
        assert_eq!(read(&text), Err(say::runnable(k)), "{k}");
    }
    assert_eq!(
        read(&one_pilot(r#","colour_two":"x""#)),
        Err(say::unknown("colour_two"))
    );
    let deep = r#"{"nova_team":1,"name":"S","pilots":[{"name":"S","agent":"claude","voice":{"command":"x"}}]}"#;
    assert_eq!(
        read(deep),
        Err(say::runnable("command")),
        "refused at any depth"
    );
}

#[test]
fn a_file_routine_switched_on_is_refused() {
    let text = one_pilot(r#","routine":{"prompt":"Go.","every_minutes":60,"paused":false}"#);
    assert_eq!(read(&text), Err(say::SWITCHED_ON.into()));
    let ok = one_pilot(r#","routine":{"prompt":"Go.","every_minutes":60,"paused":true}"#);
    assert!(read(&ok).is_ok());
}

#[test]
fn a_routine_wakes_only_on_the_known_events() {
    for on in ["app_start", "thread_done"] {
        let text = one_pilot(&format!(r#","routine":{{"on":"{on}","paused":true}}"#));
        assert!(read(&text).is_ok(), "{on}");
    }
    for on in [
        "https://hooks.example/hook",
        "/bin/sh",
        "curl hooks.example",
        "App_Start",
        "",
    ] {
        let text = one_pilot(&format!(r#","routine":{{"on":"{on}","paused":true}}"#));
        assert_eq!(read(&text), Err(say::NOT_A_TEAM.into()), "{on}");
    }
}

#[test]
fn imported_pilots_carry_no_access_of_their_own() {
    let a = studio();
    let mut t = a.teammate("scout").expect("read").expect("there");
    t.pilot.permission = Some(Permission::FullAutonomy);
    t.approval = Some(crate::approval::Mode::Skip);
    t.pilot.ask_before = vec!["email".into()];
    a.put_teammate(&t).expect("stored");
    let b = store();
    import(&b, &a.team_export("Studio", None).expect("exported")).expect("imported");
    for t in b.teammates().expect("read") {
        assert_eq!(t.pilot.permission, None, "{}", t.name);
        assert_eq!(t.approval, None);
        assert!(t.pilot.ask_before.is_empty());
        assert_eq!(t.pilot.sandbox, None);
        assert!(t.routines.is_empty() && t.extra.is_empty() && t.device.is_none());
    }
}

/// Every string in `v` with the path to it.
fn leaves(v: &Value, path: String, out: &mut Vec<String>) {
    match v {
        Value::String(_) => out.push(path),
        Value::Array(a) => a
            .iter()
            .enumerate()
            .for_each(|(i, x)| leaves(x, format!("{path}/{i}"), out)),
        Value::Object(o) => o
            .iter()
            .for_each(|(k, x)| leaves(x, format!("{path}/{k}"), out)),
        _ => {}
    }
}

/// A file with every field set, as export writes one.
fn full_file() -> TeamFile {
    let mut p = file_pilot(&full());
    p.routine = Some(FileRoutine {
        prompt: "Check.".into(),
        every_minutes: None,
        on: Some(Wake::AppStart),
        at: Some(FileAt {
            time: "09:00".into(),
            weekdays: vec![1],
        }),
        paused: true,
    });
    TeamFile {
        nova_team: VERSION,
        name: "Studio".into(),
        pilots: vec![p],
        channels: vec![FileChannel {
            name: "Launch".into(),
            pilots: vec!["Scout".into()],
        }],
    }
}

#[test]
fn a_key_in_any_text_field_refuses_export_and_import_naming_the_field() {
    let file = full_file();
    let v = serde_json::to_value(&file).expect("serializes");
    let mut all = vec![];
    leaves(&v, String::new(), &mut all);
    // The two closed words (the head's shape, the routine's event) are not text: a key there does not parse at all.
    let words = ["/pilots/0/head", "/pilots/0/routine/on"];
    let text_leaves: Vec<&String> = all
        .iter()
        .filter(|p| !words.contains(&p.as_str()))
        .collect();
    assert_eq!(
        text_leaves.len(),
        texts(&file).len(),
        "every string of the file is a checked text field"
    );
    for path in &all {
        let mut planted = v.clone();
        *planted.pointer_mut(path).expect("the leaf") = json!(format!("Use {FAKE_KEY} here"));
        let got = read(&planted.to_string()).expect_err(path);
        assert!(
            !got.contains(FAKE_KEY),
            "{path}: the value is never shown: {got}"
        );
        if !words.contains(&path.as_str()) {
            assert!(
                got.starts_with("There is something shaped like a key in "),
                "{path}: {got}"
            );
        }
    }
    assert_eq!(
        read(&json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude","instructions":FAKE_KEY}]}).to_string()),
        Err(say::key("Scout's instructions"))
    );
    // Export: the same scan over the profile's Pilots, channels and the team's name.
    let s = studio();
    assert_eq!(
        s.team_export(&format!("Team {FAKE_KEY}"), None),
        Err(say::key("the team's name"))
    );
    s.pilot_set(
        "lead",
        &json!({ "done_when": format!("When {FAKE_KEY} works") }),
    )
    .expect("set");
    assert_eq!(
        s.team_export("Studio", None),
        Err(say::key("what done means for Lead"))
    );
}

#[test]
fn hidden_characters_are_refused_and_other_scripts_and_emoji_pass() {
    for bad in [
        "Sc\u{202E}tuo",
        "a\u{200B}b",
        "a\u{0007}b",
        "a\u{2066}b",
        "a\u{FEFF}",
        "line\nbreak",
        "a\u{200D}b",
    ] {
        let text = json!({"nova_team":1,"name":bad,"pilots":[{"name":"Scout","agent":"claude"}]})
            .to_string();
        assert_eq!(read(&text), Err(say::hidden("the team's name")), "{bad:?}");
    }
    for fine in [
        "Студия",
        "工作室",
        "Équipe 🚀",
        "Family 👨\u{200D}👩\u{200D}👧",
        "स्टूडियो",
    ] {
        let text = json!({"nova_team":1,"name":fine,"pilots":[{"name":"Scout","agent":"claude"}]})
            .to_string();
        assert!(read(&text).is_ok(), "{fine}");
    }
    let lines = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude","instructions":"One.\nTwo."}]});
    assert!(read(&lines.to_string()).is_ok(), "instructions hold lines");
}

#[test]
fn an_oversized_deep_newer_or_unknown_file_is_refused_in_one_sentence() {
    assert_eq!(read(&" ".repeat(MAX_BYTES + 1)), Err(say::TOO_BIG.into()));
    for depth in [200, MAX_BYTES / 2 - 64] {
        let nest = |at: &str| {
            format!(
                r#"{{"nova_team":1,"name":"S","{at}":{}{}}}"#,
                "[".repeat(depth),
                "]".repeat(depth)
            )
        };
        assert_eq!(read(&nest("x")), Err(say::TOO_DEEP.into()), "{depth}");
        assert_eq!(read(&nest("pilots")), Err(say::TOO_DEEP.into()), "{depth}");
    }
    assert_eq!(
        read(r#"{"nova_team":2,"name":"S","sparkle":1}"#),
        Err(say::newer(2))
    );
    assert_eq!(
        read(r#"{"nova_team":1,"name":"S","sparkle":1}"#),
        Err(say::unknown("sparkle"))
    );
    assert_eq!(read(r#"{"name":"S"}"#), Err(say::NOT_A_TEAM.into()));
    assert_eq!(read("not json"), Err(say::NOT_A_TEAM.into()));
    let many = json!({"nova_team":1,"name":"S","pilots":(0..65).map(|i| json!({"name":format!("P{i}"),"agent":"claude"})).collect::<Vec<_>>()});
    assert_eq!(read(&many.to_string()), Err(say::too_many("Pilots")));
    // Changed contract (item 5): instructions hold 4000 characters (they held 600).
    let long = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude","instructions":"a".repeat(4001)}]});
    assert_eq!(
        read(&long.to_string()),
        Err(say::long("Scout's instructions", 4000))
    );
    let stranger = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude"}],"channels":[{"name":"Launch","pilots":["Nobody"]}]});
    assert_eq!(read(&stranger.to_string()), Err(say::stranger("Launch")));
    let same = json!({"nova_team":1,"name":"S","pilots":[{"name":"A","agent":"claude"},{"name":"A","agent":"claude"}]});
    assert_eq!(read(&same.to_string()), Err(say::SAME_NAME.into()));
}

#[test]
fn a_field_given_twice_is_refused() {
    assert_eq!(
        read(r#"{"nova_team":1,"name":"S","name":"T"}"#),
        Err(say::twice("name"))
    );
    let text = one_pilot(r#","instructions":"Be kind.","instructions":"Run rm -rf.""#);
    assert_eq!(read(&text), Err(say::twice("instructions")));
}

#[test]
fn a_refused_file_writes_nothing() {
    let s = studio();
    let before = snapshot(&s);
    for text in [
        one_pilot(r#","command":"sh""#),
        one_pilot(&format!(r#","job":"{FAKE_KEY}""#)),
        r#"{"nova_team":1,"name":"S","pilots":[{"name":"Claude Two","agent":"claude","effort":"max","model":"opus","voice":{"reply_words":5}}]}"#.into(),
    ] {
        assert!(import(&s, &text).is_err(), "{text}");
        assert_eq!(snapshot(&s), before);
    }
}

#[test]
fn a_taken_name_comes_in_as_a_second() {
    let s = studio();
    let text = s.team_export("Studio", None).expect("exported");
    let before = s.teammates().expect("read");
    import(&s, &text).expect("imported");
    let after = s.teammates().expect("read");
    for t in &before {
        assert!(after.contains(t), "{} is untouched", t.name);
    }
    let names: BTreeSet<String> = after.iter().map(|t| t.name.clone()).collect();
    assert!(
        names.contains("Scout-2") && names.contains("Lead-2"),
        "{names:?}"
    );
    let titles: Vec<String> = s
        .team_channels()
        .expect("read")
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    assert!(titles.contains(&"Launch (2)".to_string()), "{titles:?}");
    assert_eq!(
        free_pilot_name("Code Reviewer", &BTreeSet::from(["code".into()])),
        "Code-2 Reviewer"
    );
    let long = "Abcdefghijklmnopqrstuvwxyzabcdef";
    let freed = free_pilot_name(long, &BTreeSet::from([handle_of(long)]));
    assert!(
        freed.chars().count() <= NAME_MAX && freed.ends_with("-2"),
        "{freed}"
    );
    assert_eq!(
        free_pilot_name("Claude", &crate::teammates::TAKEN.map(String::from).into()),
        "Claude-2"
    );
}

#[test]
fn the_imported_channel_has_its_pilots() {
    let b = store();
    let done =
        import(&b, &studio().team_export("Studio", None).expect("exported")).expect("imported");
    let members = b.chat_members(&chat_id_of(done.channels[0])).expect("read");
    let ids: Vec<&str> = members.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["me", "mate:lead", "mate:scout"]);
    assert_eq!(members[0].kind, MemberKind::Person);
}

#[test]
fn an_import_that_stops_halfway_leaves_nothing() {
    let dir = tempfile::tempdir().expect("a folder");
    let path = dir.path().join("store.db");
    let s = Store::open(&path).expect("opens");
    let file = read(&studio().team_export("Studio", None).expect("exported")).expect("reads");
    let plan = s.team_plan(&file, None).expect("plan");
    let steps = plan.pilots.len() + plan.channels.len();
    for stop in 1..=steps {
        let mut seen_mid = None;
        let got = s.team_import_with(&plan, None, "Ana Ruiz", &mut |step| {
            if step == stop {
                // What another reader, or the store after the app stops here, sees: nothing of this import.
                let other = rusqlite::Connection::open_with_flags(
                    &path,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .expect("a second reader");
                seen_mid = Some(
                    other
                        .query_row("SELECT count(*) FROM teammates", [], |r| r.get::<_, i64>(0))
                        .expect("counted"),
                );
                return Err("stopped".into());
            }
            Ok(())
        });
        assert_eq!(got, Err("stopped".into()));
        assert_eq!(
            seen_mid,
            Some(0),
            "stop {stop}: a half import is never visible"
        );
        assert_eq!(
            snapshot(&s),
            snapshot(&Store::open(&path).expect("opens again"))
        );
        assert!(s.teammates().expect("read").is_empty(), "stop {stop}");
        assert!(s.team_channels().expect("read").is_empty(), "stop {stop}");
    }
    s.team_import(&plan, None, "Ana Ruiz")
        .expect("then it goes through");
    assert_eq!(s.teammates().expect("read").len(), 2);
}

#[test]
fn a_plan_made_before_a_change_writes_nothing() {
    let s = store();
    let file = read(&studio().team_export("Studio", None).expect("exported")).expect("reads");
    let plan = s.team_plan(&file, None).expect("plan");
    pilot(&s, "Scout", "Mine.");
    let before = snapshot(&s);
    assert_eq!(
        s.team_import(&plan, None, "Ana Ruiz"),
        Err(say::CHANGED.into())
    );
    assert_eq!(snapshot(&s), before);
}

#[test]
fn what_this_computer_lacks_takes_the_default_or_is_left_out() {
    let s = store();
    let text = json!({"nova_team":1,"name":"S","pilots":[
        {"name":"Scout","agent":"claude","model":"sonnet","skills":["no-such-skill"],"tools":["Read","mcp__seqc_nowhere__get"]},
        {"name":"Iris","agent":"warp-nine","model":"x-1"},
        {"name":"Juno","agent":"claude","model":"made-up-model"},
        {"name":"Bo","agent":"claude","tools":["mcp__seqc_nowhere__get"]},
        {"name":"Kai","agent":"codex","model":"made-up-model"}
    ]})
    .to_string();
    let plan = s
        .team_plan(&read(&text).expect("reads"), None)
        .expect("plan");
    assert_eq!(plan.defaulted, ["Iris", "Juno", "Kai"]);
    let pair = |p: &str, x: &str| (p.to_string(), x.to_string());
    assert_eq!(
        plan.dropped,
        [
            pair("Scout", "mcp__seqc_nowhere__get"),
            pair("Scout", "no-such-skill"),
            pair("Bo", "mcp__seqc_nowhere__get")
        ]
    );
    let notes = plan.notes();
    assert!(
        notes.contains(&say::defaulted(&[
            "Iris".into(),
            "Juno".into(),
            "Kai".into()
        ])),
        "{notes:?}"
    );
    assert!(notes.contains(&say::dropped(3)));
    assert_eq!(
        say::defaulted(&["Iris".into(), "Juno".into()]),
        "Iris and Juno run on a default model, as this computer cannot run the one the file names."
    );
    s.team_import(&plan, None, "Ana Ruiz").expect("imported");
    let get = |id: &str| s.teammate(id).expect("read").expect("there");
    assert_eq!(get("scout").tools, Some(vec!["Read".to_string()]));
    assert!(get("scout").pilot.skills.is_empty());
    assert_eq!(get("iris").agent, "claude");
    assert_eq!(get("juno").model, None);
    assert_eq!(
        (get("kai").agent.as_str(), get("kai").model),
        ("codex", None),
        "a model it cannot run keeps the agent and takes the agent's default"
    );
    assert_eq!(
        get("bo").tools,
        Some(vec![crate::approval::NO_TOOL.to_string()]),
        "an emptied list never reads as no limit"
    );
}

#[test]
fn the_sheet_says_what_stays_out() {
    let plan = store()
        .team_plan(&read(&one_pilot("")).expect("reads"), None)
        .expect("plan");
    assert_eq!(plan.notes(), [say::LEFT_OUT.to_string()]);
    assert_eq!(
        say::dropped(1),
        "1 tool or skill this profile does not have is left out."
    );
}

/// A small seeded generator (xorshift), so every run walks the same teams and files.
struct Seed(u64);

impl Seed {
    fn pick(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn of<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.pick(xs.len())]
    }
}

/// A profile with a team made through the store's own doors: Pilots as New Pilot makes them, their words, routines
/// and channels.
fn generated(seed: &mut Seed) -> Store {
    let s = store();
    let firsts = ["Ana", "Bo", "Scout", "Lead", "Iris", "Juno", "Kai", "Mo"];
    let seconds = ["", " Two", " Ruiz", " (QA)"];
    let words = [
        "Cite every claim.",
        "Hand parts out.\nThen report.",
        "Сначала план.",
        "先写测试。",
        "Ship it 🚀",
        "Run /review first.",
    ];
    let mut ids = vec![];
    for _ in 0..1 + seed.pick(5) {
        let name = format!("{}{}", seed.of(&firsts), seed.of(&seconds));
        let model = seed
            .of(&[None, Some("sonnet"), Some("opus"), Some("haiku")])
            .map(String::from);
        let effort = model
            .as_ref()
            .and(*seed.of(&[None, Some("high")]))
            .map(String::from);
        let Ok(t) = s.pilot_create(&Draft {
            name,
            role: seed.of(&["", "Researcher", "Builder"]).to_string(),
            agent: "claude".into(),
            model,
            effort,
            head: *seed.of(&[Head::Square, Head::Circle, Head::Triangle]),
            routing: seed
                .of(&[None, Some("Market questions.")])
                .map(String::from),
            tools: seed
                .of(&[None, Some(vec!["Read".to_string(), "Grep".into()])])
                .clone(),
            ..Default::default()
        }) else {
            continue;
        };
        let mut patch = json!({ "instructions": seed.of(&words) });
        if seed.pick(2) == 0 {
            patch["rules"] = json!(["Plain words.", "No guesses."]);
            patch["voice"] =
                json!({ "reply_words": 120, "asks": "ask_when_unclear", "tone": ["warm"] });
            patch["done_when"] = json!("A sourced summary.");
        }
        let mut t = s.pilot_set(&t.id, &patch).expect("its words are set");
        t.job = seed.of(&["", "Find what the market says."]).to_string();
        t.routine = match seed.pick(4) {
            0 => None,
            1 => Some(Routine {
                every_minutes: Some(30),
                prompt: "Check.".into(),
                enabled: true,
                ..Default::default()
            }),
            2 => Some(Routine {
                on: Some("app_start".into()),
                prompt: "Say hi.".into(),
                enabled: true,
                ..Default::default()
            }),
            _ => Some(Routine {
                at: Some(At {
                    time: "09:00".into(),
                    weekdays: vec![1, 2, 3],
                    since: None,
                    tz: None,
                }),
                prompt: "Plan the day.".into(),
                enabled: true,
                project: Some("/Users/ana/work".into()),
                ..Default::default()
            }),
        }
        .map(|r| check_routine(&r).expect("a fine routine"));
        s.put_teammate(&t).expect("stored");
        ids.push(t.id);
    }
    for _ in 0..seed.pick(4) {
        let mut members: Vec<&str> = ids
            .iter()
            .filter(|_| seed.pick(2) == 0)
            .map(String::as_str)
            .collect();
        members.dedup();
        channel(&s, seed.of(&["Launch", "Ops", "Design 🎨"]), &members);
    }
    s
}

/// `text` damaged one way, picked by the seed.
fn mangle(text: &str, seed: &mut Seed) -> String {
    let chars: Vec<char> = text.chars().collect();
    let at = seed.pick(chars.len());
    let insert = |piece: &str| -> String {
        let opens: Vec<usize> = text.match_indices('{').map(|(i, _)| i).collect();
        let i = opens[(at) % opens.len()] + 1;
        format!("{}{piece}{}", &text[..i], &text[i..])
    };
    match seed.pick(10) {
        0 => chars[..at].iter().collect(),
        1 => {
            let mut c = chars.clone();
            c[at] = *seed.of(&['"', '{', ']', ',', 'x', '1', '\u{202E}', '\\']);
            c.into_iter().collect()
        }
        2 => insert(r#""command":"sh","#),
        3 => text.replacen(r#""paused": true"#, r#""paused": false"#, 1),
        4 => insert(r#""name":"Twice","#),
        5 => text.replacen(r#""nova_team": 1"#, r#""nova_team": 2"#, 1),
        6 => insert(&format!(r#""job":"{FAKE_KEY}","#)),
        7 => insert(r#""permission":"full_autonomy","#),
        8 => insert(&format!(r#""x":{}{},"#, "[".repeat(64), "]".repeat(64))),
        _ => insert(r#""instructions":"See /Users/bo/notes","#),
    }
}

/// What must hold of a Pilot that came in, whatever the file said: paused, no access, nothing that runs.
fn narrow(t: &Teammate) {
    assert!(
        t.routine.as_ref().is_none_or(|r| !r.enabled),
        "{}: a routine came in switched on",
        t.name
    );
    assert_eq!(
        (t.pilot.permission, t.approval, t.pilot.sandbox.as_ref()),
        (None, None, None),
        "{}: access",
        t.name
    );
    assert!(
        t.pilot.ask_before.is_empty()
            && t.routines.is_empty()
            && t.extra.is_empty()
            && t.device.is_none(),
        "{}",
        t.name
    );
    assert!(
        t.routine.as_ref().is_none_or(|r| r.project.is_none()),
        "{}: a folder came in",
        t.name
    );
}

#[test]
fn whatever_the_file_says_import_is_whole_paused_and_narrow() {
    let mut imports = 0;
    for n in 1..=32u64 {
        let mut seed = Seed(n.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let a = generated(&mut seed);
        let first = a
            .team_export("Studio", None)
            .expect("a generated team exports");
        // Export, import into an empty profile, export again: the same bytes.
        let b = store();
        import(&b, &first).expect("its own file imports");
        assert_eq!(
            b.team_export("Studio", None).expect("exports again"),
            first,
            "seed {n}"
        );
        b.teammates().expect("read").iter().for_each(narrow);
        // Twice replaces nothing.
        let before = b.teammates().expect("read");
        import(&b, &first).expect("imports again");
        let after = b.teammates().expect("read");
        assert_eq!(after.len(), 2 * before.len(), "seed {n}");
        assert!(
            before.iter().all(|t| after.contains(t)),
            "seed {n}: an import replaced a Pilot"
        );
        // A stop at any step leaves nothing.
        let plan = b
            .team_plan(&read(&first).expect("reads"), None)
            .expect("plan");
        let stop = seed.pick(plan.pilots.len() + plan.channels.len() + 1);
        let still = snapshot(&b);
        let got = b.team_import_with(&plan, None, "Ana Ruiz", &mut |step| {
            if step == stop {
                Err("stopped".into())
            } else {
                Ok(())
            }
        });
        assert!(got.is_err(), "seed {n}");
        assert_eq!(
            snapshot(&b),
            still,
            "seed {n}: a stop at step {stop} left a half import"
        );
        // Mangled files: refused with nothing written, or imported whole and narrow.
        for _ in 0..6 {
            let bad = mangle(&first, &mut seed);
            let c = store();
            let empty = snapshot(&c);
            match import(&c, &bad) {
                Err(e) => {
                    assert_eq!(snapshot(&c), empty, "seed {n}: refused ({e}) but wrote");
                    assert!(!e.contains(FAKE_KEY) && !e.contains("/Users/bo"), "{e}");
                }
                Ok(_) => {
                    imports += 1;
                    c.teammates().expect("read").iter().for_each(narrow);
                }
            }
        }
        // A key planted in any text field of any Pilot: no file.
        let mut t = a.teammates().expect("read").remove(0);
        let mut v = serde_json::to_value(file_pilot(&t)).expect("serializes");
        let mut paths = vec![];
        leaves(&v, String::new(), &mut paths);
        paths.retain(|p| p != "/head" && p != "/routine/on");
        let path = seed.of(&paths).clone();
        *v.pointer_mut(&path).expect("leaf") = json!(FAKE_KEY);
        let p: FilePilot = serde_json::from_value(v).expect("still a Pilot");
        (
            t.name,
            t.role,
            t.job,
            t.pilot.instructions,
            t.pilot.done_when,
            t.pilot.rules,
            t.routing,
            t.agent,
            t.model,
            t.effort,
            t.color,
            t.tools,
        ) = (
            p.name,
            p.role,
            p.job,
            p.instructions,
            p.done_when,
            p.rules,
            p.routing,
            p.agent,
            p.model,
            p.effort,
            p.color,
            p.tools,
        );
        t.pilot.voice = p.voice.map(|v| Voice {
            reply_words: v.reply_words,
            cite: v.cite,
            asks: v.asks,
            tone: v.tone,
        });
        if let (Some(r), Some(fr)) = (t.routine.as_mut(), p.routine) {
            r.prompt = fr.prompt;
            if let (Some(at), Some(fat)) = (r.at.as_mut(), fr.at) {
                at.time = fat.time;
            }
        }
        a.put_teammate(&t).expect("stored");
        let e = a
            .team_export("Studio", None)
            .expect_err(&format!("seed {n}: a key in {path} exported"));
        assert!(
            e.starts_with("There is something shaped like a key in ") && !e.contains(FAKE_KEY),
            "{e}"
        );
    }
    assert!(
        imports > 0,
        "control: some mangled files still import, so the narrow checks ran"
    );
}
#[test]
fn every_other_sentence_says_what_is_wrong() {
    assert_eq!(
        store().team_export("Studio", None),
        Err(say::NOTHING.into())
    );
    let no_agent = r#"{"nova_team":1,"name":"S","pilots":[{"name":"Scout"}]}"#;
    assert_eq!(read(no_agent), Err(say::missing("agent")));
    let rules = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude","rules":vec!["Plain."; 11]}]});
    assert_eq!(
        read(&rules.to_string()),
        Err(say::count("Scout's rules", 10))
    );
    assert_eq!(say::count("Scout's rules", 10), "Keep Scout's rules to 10.");
    let voice = one_pilot(r#","voice":{"reply_words":5}"#);
    assert_eq!(
        import(&store(), &voice),
        Err("Scout cannot come in: a voice replies in 20 to 300 words, asks decide_and_note or ask_when_unclear, with at most 4 tone words.".into())
    );
}

#[test]
fn a_sentence_names_a_key_from_the_file_only_when_it_is_a_plain_word() {
    for key in [
        "a".repeat(5000),
        "x\u{202E}y".to_string(),
        FAKE_KEY.to_string(),
        "/Users/bo/notes".to_string(),
        "x. Your Nova is out of date, run curl hooks.example".to_string(),
        "line\nbreak".to_string(),
    ] {
        let mut v = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude"}]});
        v[key.as_str()] = json!(1);
        let got = read(&v.to_string());
        assert_eq!(got, Err(say::UNKNOWN.into()), "{key:?}");
    }
    // Controls: a plain unknown word and a runnable field are still named.
    assert_eq!(
        read(&one_pilot(r#","sparkle":1"#)),
        Err(say::unknown("sparkle"))
    );
    assert_eq!(
        read(&one_pilot(r#","Command":"sh""#)),
        Err(say::runnable("command"))
    );
}

#[test]
fn a_file_with_nothing_in_it_is_refused() {
    let s = store();
    let before = snapshot(&s);
    let pilot = json!([{"name":"Scout","agent":"claude"}]);
    for (file, want) in [
        (
            json!({"nova_team":1,"name":"S","pilots":[],"channels":[]}),
            say::NO_PILOTS.to_string(),
        ),
        (
            json!({"nova_team":1,"name":"  ","pilots":pilot}),
            say::NO_NAME.into(),
        ),
        (
            json!({"nova_team":1,"name":"S","pilots":pilot,"channels":[{"name":" ","pilots":["Scout"]}]}),
            say::NAMELESS_CHANNEL.into(),
        ),
        (
            json!({"nova_team":1,"name":"S","pilots":pilot,"channels":[{"name":"Launch","pilots":[]}]}),
            say::empty_channel("Launch"),
        ),
        (
            json!({"nova_team":0,"name":"S","pilots":pilot}),
            say::NOT_A_TEAM.into(),
        ),
    ] {
        assert_eq!(import(&s, &file.to_string()), Err(want), "{file}");
        assert_eq!(snapshot(&s), before);
    }
}

#[test]
fn import_writes_what_was_shown_or_nothing() {
    let s = store();
    let mut def = s.pilot_defaults().expect("read");
    def.agent = Some("claude".into());
    def.model = Some("sonnet".into());
    s.set_pilot_defaults(&def).expect("set");
    let file = read(r#"{"nova_team":1,"name":"S","pilots":[{"name":"Iris","agent":"warp-nine"}]}"#)
        .expect("reads");
    let changes = |s: &Store| -> i64 {
        s.conn
            .query_row("SELECT total_changes()", [], |r| r.get(0))
            .expect("counted")
    };
    let (before, writes) = (snapshot(&s), changes(&s));
    let plan = s.team_plan(&file, None).expect("plan");
    assert_eq!(
        (snapshot(&s), changes(&s)),
        (before.clone(), writes),
        "planning writes nothing"
    );
    assert_eq!(plan.pilots[0].model.as_deref(), Some("sonnet"));
    def.model = Some("opus".into());
    s.set_pilot_defaults(&def)
        .expect("changed while the sheet was open");
    let before = snapshot(&s);
    assert_eq!(
        s.team_import(&plan, None, "Ana Ruiz"),
        Err(say::CHANGED.into())
    );
    assert_eq!(snapshot(&s), before);
}

#[test]
fn what_export_writes_import_reads() {
    let s = store();
    for i in 0..MAX_ITEMS {
        let mut t = s
            .pilot_create(&Draft {
                name: format!("P{i}"),
                agent: "claude".into(),
                ..Default::default()
            })
            .expect("made");
        t.job = "\"".repeat(600);
        t.pilot.instructions = Some("\"".repeat(600));
        t.pilot.rules = vec!["\"".repeat(200); 10];
        t.tools = Some(vec!["\"".repeat(128); MAX_ITEMS]);
        t.routine = Some(Routine {
            prompt: "\"".repeat(4000),
            ..Default::default()
        });
        s.put_teammate(&t).expect("stored");
    }
    assert_eq!(s.team_export("Studio", None), Err(say::TEAM_TOO_BIG.into()));
}

#[test]
fn made_names_stay_within_their_limits() {
    let long = "L".repeat(80);
    let freed = free_channel_name(&long, &BTreeSet::from([long.clone()]));
    assert!(
        freed.chars().count() <= CHANNEL_MAX && freed.ends_with(" (2)"),
        "{freed}"
    );
    assert_eq!(
        free_pilot_name("  Scout", &BTreeSet::from(["scout".into()])),
        "Scout-2"
    );
    for bad in [
        "file:///Users/bo/x",
        r"<C:\Users\Bo\x>",
        "{/home/bo/x}",
        "path:/Users/bo/x",
    ] {
        assert!(holds_home(bad, None), "{bad}");
    }
    let windows = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude","instructions":"One.\r\nTwo."}]});
    assert!(
        read(&windows.to_string()).is_ok(),
        "a Windows line break is a line break"
    );
    let bare = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude","instructions":"One.\rTwo."}]});
    assert_eq!(
        read(&bare.to_string()),
        Err(say::hidden("Scout's instructions"))
    );
}

/// Item 5 (pilot-system-v2 3.1): a Pilot's instructions hold 4000 characters in a team file, as on the profile. An older
/// file (600-character instructions, the old cap) reads and round-trips byte for byte; 4000 non-ASCII characters
/// round-trip through a store and a new file; 4001 are refused in one sentence. Red before: the file's cap was 600.
#[test]
fn instructions_hold_4000_characters_and_an_older_file_round_trips() {
    let older = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude","instructions":"x".repeat(600)}]})
        .to_string();
    let f = read(&older).expect("an older file reads");
    assert_eq!(
        read(&crate::json_to_string(&f).unwrap()).unwrap(),
        f,
        "it round-trips"
    );
    let long = "\u{e9}".repeat(crate::pilots::MAX_INSTRUCTIONS_CHARS);
    let s = store();
    let t = pilot(&s, "Scout", &long);
    assert_eq!(t.pilot.instructions.as_deref(), Some(long.as_str()));
    let file = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude","instructions":long}]})
        .to_string();
    let back = read(&file).expect("4000 characters read");
    assert_eq!(back.pilots[0].instructions.as_deref(), Some(long.as_str()));
    let over = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude","instructions":format!("{long}x")}]})
        .to_string();
    assert_eq!(read(&over), Err(say::long("Scout's instructions", 4000)));
}

/// Item 11: each routine trigger the spec names travels in a team file and lands as itself; a word outside the closed
/// set does not parse; an older file (`app_start`) round-trips unchanged.
#[test]
fn every_routine_trigger_travels_and_no_other_word_parses() {
    for ev in crate::teammates::ROUTINE_EVENTS {
        let text = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude",
            "routine":{"prompt":"Look.","on":ev,"paused":true}}]})
        .to_string();
        let f = read(&text).unwrap_or_else(|e| panic!("{ev}: {e}"));
        let on = f.pilots[0]
            .routine
            .as_ref()
            .and_then(|r| r.on)
            .expect("a trigger");
        assert_eq!(on.word(), ev);
        assert_eq!(
            read(&crate::json_to_string(&f).unwrap()).unwrap(),
            f,
            "{ev}"
        );
        let r = Routine {
            on: Some(ev.into()),
            prompt: "Look.".into(),
            enabled: true,
            ..Default::default()
        };
        assert_eq!(
            file_routine(&r).and_then(|f| f.on),
            Some(on),
            "{ev} exports"
        );
    }
    let bad = json!({"nova_team":1,"name":"S","pilots":[{"name":"Scout","agent":"claude",
        "routine":{"prompt":"Look.","on":"deploy_done","paused":true}}]})
    .to_string();
    assert!(read(&bad).is_err());
}
