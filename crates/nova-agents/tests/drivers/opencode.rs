//! A private copy of the fake runs with a free model or a provider connected.
//! As in drivers.rs, leave another thread to reap the child before Windows can remove its program.
use super::*;
use serde_json::{Value, json};

pub(super) const PROGRAM: &str = env!("CARGO_BIN_EXE_fake-opencode");

fn profile(which: &str) -> (Folder, Acp) {
    homes();
    let folder = Folder::new();
    let program = folder.0.join(format!("opencode{}", std::env::consts::EXE_SUFFIX));
    fs::copy(PROGRAM, &program).unwrap();
    fs::write(folder.0.join(which), "").unwrap();
    (folder, Acp { program, ..known("opencode") })
}

async fn first_question(prompt: &str) -> Talk {
    let mut talk = open("free", Rights::Auto).await;
    talk.say(prompt).await;
    assert!(matches!(talk.next().await, Some(Event::Ready { resume: Some(_), .. })));
    assert!(matches!(talk.next().await, Some(Event::Began(Some(_)))));
    talk
}

async fn open(which: &str, rights: Rights) -> Talk {
    let (folder, it) = profile(which);
    let session = it.start(Start { rights, ..plain("opencode", &folder.0) }).await;
    let mut talk = Talk::with("opencode", session, folder);
    let ready = talk.next().await;
    assert!(matches!(ready, Some(Event::Ready { .. })), "{ready:?}");
    talk
}

/// Up to the end of the turn, with the yes that the engine gives to each question in Bypass.
async fn freely(talk: &mut Talk) -> Vec<String> {
    let mut lines = vec![];
    while let Some(event) = talk.next().await {
        if let Event::Ask { key, .. } = &event {
            talk.tell(Tell::Answer { key: key.clone(), answer: Answer::Allow }).await;
        }
        lines.push(short(event));
        if lines.last().is_some_and(|line| line.starts_with("ended")) {
            break;
        }
    }
    lines
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn free_models_work_without_calling_anyone_signed_in() {
    let (folder, it) = profile("free");
    let info = it.look().await;
    assert_eq!(info.version.as_deref(), Some("2.7.0"));
    assert_eq!(info.is(), nova_model::health::Is::Good);
    assert!(info.can.pictures && info.can.steer && info.can.resume && info.can.ask);
    assert_eq!(info.signed_in, None);
    assert!(!info.says_who);
    assert!(info.works_without_sign_in);
    assert_eq!(info.models.len(), 1);
    assert_eq!(info.models[0].id, "opencode/free");
    assert!(folder.0.join("removed").exists(), "the unused session was closed");
    let opened = it.opens(folder.0.clone(), false).await.unwrap();
    assert_eq!(opened.signed_in, None);
    assert_eq!(opened.models.len(), 1);
    assert_eq!(opened.models[0].id, "opencode/free");
    let mut talk = open("free", Rights::Auto).await;
    talk.say("hello").await;
    assert!(talk.turn().await.iter().any(|line| line == "words opencode/free default"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missing_catalog_does_not_confirm_a_free_model() {
    let (_folder, it) = profile("offline");
    let info = it.look().await;
    assert_eq!(info.signed_in, None);
    assert!(info.models.is_empty());
    assert_eq!(info.is(), nova_model::health::Is::Wrong);
    assert!(!info.works_without_sign_in);
    assert!(!info.silent(), "a failed catalog check is a final answer");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_provider_can_be_connected_while_the_model_list_is_unavailable() {
    let (folder, it) = profile("offline");
    fs::write(folder.0.join("connected"), "").unwrap();
    let info = it.look().await;
    assert_eq!(info.signed_in, Some(true));
    assert_eq!(info.is(), nova_model::health::Is::Wrong);
    assert!(!info.silent() && info.models.is_empty());
    assert!(matches!(nova_model::health::first(&[info]), nova_model::health::First::Nobody));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_makers_confirmation_counts_for_login() {
    let (_folder, it) = profile("connected");
    let info = it.look().await;
    assert!(info.sign_in.ends_with(" auth login"), "{}", info.sign_in);
    assert_eq!(info.signed_in, Some(true));
    assert!(!info.works_without_sign_in);
    assert_eq!(info.models.len(), 401);
    let (_folder, failed) = profile("failed");
    assert_eq!(failed.look().await.signed_in, None);
    let (_folder, broken) = profile("broken");
    assert_eq!(broken.look().await.signed_in, None);
    let (folder, login) = profile("login");
    assert_eq!(login.look().await.signed_in, Some(false));
    let opened = login.opens(folder.0.clone(), false).await.unwrap();
    assert_eq!(opened.signed_in, Some(false));
    assert!(opened.models.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn own_default_first_among_hundreds_and_efforts_belong_to_one_model() {
    let (folder, it) = profile("connected");
    let models = it.opens(folder.0.clone(), false).await.unwrap().models;
    assert_eq!(models.len(), 401);
    assert_eq!(models[0].id, "partner/models/399");
    assert_eq!(models[0].efforts, ["high", "default"]);
    assert_eq!(models[0].usual.as_deref(), Some("high"));
    assert!(models.iter().skip(1).all(|model| model.efforts.is_empty() && model.usual.is_none()));
    assert_eq!(models.iter().filter(|model| model.id == "opencode/free").count(), 1);
    let mut talk = open("connected", Rights::Auto).await;
    let to = Pick { agent: "opencode".into(), model: Some("partner/models/398".into()), effort: Some("max".into()) };
    talk.say_to("hello", to).await;
    let lines = talk.turn().await;
    assert!(lines.iter().any(|line| line == "words partner/models/398 max"), "{lines:?}");
    let wrong = Pick { agent: "opencode".into(), model: Some("nobody/has/this".into()), effort: None };
    talk.say_to("hello", wrong).await;
    let why = talk.turn().await.pop().unwrap();
    assert!(why.contains("has no model with that name") && why.contains(", and 389 more."), "{why}");
}

#[test]
fn it_can_be_told_to_ask_and_never_works_unattended() {
    let (_folder, it) = profile("free");
    let can = nova_agents::can(&it, Can::default());
    assert!(it.holds(Rights::All) && it.holds(Rights::Auto) && it.holds(Rights::Asks) && !it.holds(Rights::Reads));
    assert!(!can.holds_auto && !can.holds_asks, "it has not shown yet that it takes them");
    assert!(!can.rooms && !can.alone && !it.hears_anew());
    assert!(!it.waits_to_be_added());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auto_passes_the_makers_permission_question_to_the_person() {
    let mut talk = open("free", Rights::Auto).await;
    for (answer, expect) in [(Answer::Allow, "once"), (Answer::Deny, "reject")] {
        talk.say("ask").await;
        if expect == "once" {
            // The first accepted prompt makes the new session resumable.
            assert!(matches!(talk.next().await, Some(Event::Ready { resume: Some(id), model: Some(model) })
                if id == "ses_here" && model == "opencode/free"));
        }
        assert!(matches!(talk.next().await, Some(Event::Began(Some(_)))));
        let key = match talk.next().await.unwrap() {
            Event::Ask { key, kind: AskKind::Permission { tool: Tool::Run, target, .. }, .. } => {
                assert_eq!(target, "cargo check");
                key
            }
            other => panic!("{other:?}"),
        };
        talk.tell(Tell::Answer { key, answer }).await;
        let lines = talk.turn().await;
        assert!(lines.iter().any(|line| line == &format!("words {expect}")), "{lines:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bypass_answers_once_without_granting_a_lasting_permission() {
    let mut talk = open("free", Rights::All).await;
    for _ in 0..2 {
        talk.say("ask").await;
        let lines = freely(&mut talk).await;
        assert!(lines.iter().any(|line| line == "words once"), "{lines:?}");
    }
}

async fn steer(text: &str) -> Vec<String> {
    let mut talk = open("free", Rights::All).await;
    talk.say("hold").await;
    talk.until(|line| line == "words working").await;
    talk.tell(Tell::Steer { key: "more".into(), text: text.into(), files: vec![] }).await;
    // On a lost process a mistaken rejection can arrive after the end of the turn.
    if text == "missing" { talk.until(|line| line.starts_with("gone ")).await } else { talk.turn().await }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn words_reach_a_running_turn_and_a_late_message_comes_back() {
    let lines = steer("continue").await;
    assert!(lines.iter().any(|line| line == "steered more true"), "{lines:?}");
    assert_eq!(lines.iter().filter(|line| *line == "words continue").count(), 1);
    assert!(steer("late").await.iter().any(|line| line == "steered more false"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_answer_is_neither_a_receipt_nor_permission_to_send_again() {
    for text in ["error", "unknown", "ambiguous", "missing"] {
        let lines = steer(text).await;
        assert!(lines.iter().any(|line| line.starts_with("ended ")), "{text}: {lines:?}");
        assert!(!lines.iter().any(|line| line.starts_with("steered ")), "{text}: {lines:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_helpers_steps_and_words_stay_in_the_helper_and_usage_counts_once() {
    let mut talk = open("free", Rights::All).await;
    talk.say("steps").await;
    let lines = talk.turn().await;
    for step in [
        "Run cargo check Done",
        "Write file.rs Done",
        "Search enum Done",
        "Web https://example.invalid Done",
        "Agent Review",
        "> Read details.rs Done",
        "> words Checked details",
        "words finished",
    ] {
        assert!(lines.iter().any(|line| line.contains(step)), "{step}: {lines:#?}");
    }
    assert!(!lines.iter().any(|line| line.starts_with("words ") && line.contains("Checked details")));
    assert_eq!(lines.iter().filter(|line| line.contains("Agent Review Done")).count(), 1, "{lines:?}");
    assert!(!lines.iter().any(|line| line.contains("Foreign") || line.contains("subagent")), "{lines:?}");
    let spent: Vec<_> = lines.iter().filter(|line| line.starts_with("spent ")).collect();
    assert_eq!(spent.len(), 1, "{lines:?}");
    for field in ["input: Some(100)", "output: Some(25)", "dollars: Some(0.012)"] {
        assert!(spent[0].contains(field), "{spent:?}");
    }
    let fill = talk.fill.unwrap();
    assert_eq!((fill.used, fill.all), (1250, 100000));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_takes_our_tools_and_a_picture() {
    let (folder, it) = profile("free");
    let file = folder.0.join("screenshot.png");
    fs::write(&file, b"\x89PNG\r\n\x1a\n").unwrap();
    let start = Start {
        resume: Some("ses_here".into()),
        tools: Some(Tools { program: "fake-mcp".into(), args: vec![], env: vec![] }),
        ..plain("opencode", &folder.0)
    };
    let mut talk = Talk::with("opencode", it.start(start).await, folder);
    assert!(matches!(talk.next().await, Some(Event::Ready { resume:Some(id), .. }) if id == "ses_here"));
    talk.said.store(1, SeqCst);
    talk.tell(Tell::Say { key: "1".into(), text: "resume".into(), files: vec![file], pick: pick("opencode") }).await;
    let lines = talk.turn().await;
    assert!(lines.iter().any(|line| line == "words resumed"), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quotas_waits_busy_providers_and_sign_in_are_different() {
    let mut talk = open("free", Rights::All).await;
    for (ask, ending) in [
        ("quota", "Limit { until: None"),
        ("reset", "Limit { until: Some("),
        ("limit", "Limit { until: Some("),
        ("no time", "Limit { until: None"),
        ("bad wait", "Limit { until: None"),
        ("busy", "busy"),
        ("login", "Your OpenCode sign-in expired."),
    ] {
        talk.say(ask).await;
        let lines = talk.turn().await;
        let end = lines.last().unwrap();
        assert!(end.starts_with("ended ") && end.to_lowercase().contains(&ending.to_lowercase()), "{ask}: {lines:?}");
        // A quota can be that of an account that pays by use. Too many at once, or the free one of a day, passes.
        let pays = lines.iter().any(|line| line == "pays");
        assert_eq!(pays, ["quota", "reset", "bad wait"].contains(&ask), "{ask}: {lines:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retrying_is_told_while_the_turn_still_runs() {
    let mut talk = open("free", Rights::All).await;
    talk.say("retry").await;
    let lines = talk.turn().await;
    assert_eq!(lines.iter().filter(|line| line.starts_with("again ")).count(), 1, "{lines:?}");
    assert!(lines.iter().any(|line| line.starts_with("again Too many requests after ")), "{lines:?}");
    assert!(lines.iter().any(|line| line == "words back"));
    let again = lines.iter().position(|line| line.starts_with("again ")).unwrap();
    assert_eq!(lines[again + 1], "thinks", "{lines:?}");
    assert_eq!(lines[again + 2], "words back", "{lines:?}");
    assert_eq!(lines.last().unwrap(), "ended Done");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changing_models_tells_the_picker_the_new_efforts_without_moving_the_default() {
    let mut talk = open("connected", Rights::Auto).await;
    let to = Pick { agent: "opencode".into(), model: Some("partner/models/398".into()), effort: None };
    talk.say_to("hello", to).await;
    let mut changed = false;
    loop {
        match timeout(Duration::from_secs(12), talk.session.events.recv()).await.unwrap().unwrap() {
            Event::Who { signed_in, models, selected } => {
                // A catalog can change without a sign-in.
                assert_eq!(signed_in, None);
                assert_eq!(models.len(), 401);
                assert_eq!(models[0].id, "partner/models/399");
                assert_eq!(models[0].efforts, ["high", "default"]);
                let other = models.iter().find(|it| it.id == "partner/models/398").unwrap();
                if other.efforts == ["max", "default"] {
                    assert_eq!(selected.as_deref(), Some(other.id.as_str()));
                    assert_eq!(other.usual.as_deref(), Some("default"));
                    changed = true;
                }
            }
            Event::Ended(_, Why::Done) => break,
            Event::Gone(why) | Event::Ended(_, why) => panic!("{why:?}"),
            _ => {}
        }
    }
    assert!(changed, "no effort update after changing model");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn projected_updates_stay_with_the_helper_too() {
    let mut talk = open("free", Rights::Auto).await;
    talk.say("projected").await;
    let lines = talk.turn().await;
    assert!(lines.iter().any(|line| line.contains("> words Checked details")), "{lines:?}");
    assert_eq!(lines.iter().filter(|line| line.contains("Agent Review Done")).count(), 1, "{lines:?}");
    assert!(!lines.iter().any(|line| line == "words Checked details" || line.contains("subagent")), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_helper_can_fail_or_be_interrupted_while_the_parent_finishes() {
    for (send, outcome) in [("failed child", "Agent Review Failed"), ("stopped child", "Agent Review CutOff")] {
        let mut talk = open("free", Rights::Auto).await;
        talk.say(send).await;
        let lines = talk.turn().await;
        assert!(lines.iter().any(|line| line.contains(outcome)), "{lines:?}");
        assert_eq!(lines.last().unwrap(), "ended Done");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_permission_names_the_helper_that_asked_for_it() {
    let mut talk = open("free", Rights::Auto).await;
    talk.say("helper asks").await;
    let mut child = None;
    let mut session = None;
    loop {
        match talk.next().await.unwrap() {
            Event::Call { part, call } if call.tool == Tool::Agent => child = Some(part),
            Event::Helper { part, event } if matches!(*event, Event::Began(None)) => session = Some(part),
            Event::Ask { key, helper: Some(part), .. } => {
                // The host needs the helper session before it can attach the question.
                assert_eq!(session, child);
                assert_eq!(Some(part), child);
                talk.tell(Tell::Answer { key, answer: Answer::Deny }).await;
                break;
            }
            Event::Ready { .. } | Event::Began(_) => {}
            other => panic!("{other:?}"),
        }
    }
    let lines = talk.turn().await;
    assert!(lines.iter().any(|line| line == "words reject"), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bypass_never_answers_yes_for_a_different_session() {
    let mut talk = open("free", Rights::All).await;
    talk.say("foreign asks").await;
    let lines = talk.turn().await;
    assert!(lines.iter().any(|line| line == "words cancelled"), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_background_helper_can_finish_after_the_parent() {
    let mut talk = open("free", Rights::Auto).await;
    talk.say("background").await;
    let lines = talk.turn().await;
    assert!(lines.iter().any(|line| line == "left 1"), "{lines:?}");
    let rest = talk.until(|line| line == "left 0").await;
    assert!(rest.iter().any(|line| line.contains("> words All clear")), "{rest:?}");
    assert!(rest.iter().any(|line| line.contains("Agent Review Done")), "{rest:?}");
    assert!(!rest.iter().any(|line| line.contains("began") || line.starts_with("words ")), "{rest:?}");
}

async fn spent(talk: &mut Talk, ask: &str) -> Spent {
    talk.say(ask).await;
    let mut used = None;
    loop {
        match talk.next().await.unwrap() {
            Event::Spent(count) => assert!(used.replace(count).is_none()),
            Event::Ended(_, why) => {
                assert_eq!(why, Why::Done);
                return used.unwrap();
            }
            Event::Ready { .. } | Event::Began(_) => {}
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn input_includes_both_cache_parts_and_output_includes_thought() {
    let mut talk = open("free", Rights::Auto).await;
    let all = spent(&mut talk, "count").await;
    assert_eq!(
        (all.input, all.output, all.cached, all.kept, all.thought),
        (Some(320), Some(18), Some(150), Some(50), Some(3))
    );
    assert_eq!(all.dollars, Some(0.012));
    assert_eq!(all.memory, Some((178, 100000)));
    let made = spent(&mut talk, "write only").await;
    assert_eq!((made.input, made.output, made.kept, made.cached), (Some(25), Some(4), Some(20), Some(0)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missing_cost_or_context_is_neither_zero_nor_a_previous_turn() {
    let mut talk = open("free", Rights::Auto).await;
    let _ = spent(&mut talk, "count").await;
    let missed = spent(&mut talk, "no snapshot").await;
    assert_eq!(missed.input, Some(12));
    assert_eq!((missed.dollars, missed.memory), (None, None));
    // The next session total spans two prompts. Only the one after it can be priced again.
    assert_eq!(spent(&mut talk, "later").await.dollars, None);
    let now = spent(&mut talk, "latest").await;
    assert!((now.dollars.unwrap() - 0.008).abs() < 1e-8);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_yes_for_this_talk_never_changes_the_projects_permissions() {
    let mut talk = first_question("ask").await;
    let Some(Event::Ask { key, kind: AskKind::Permission { always: true, .. }, .. }) = talk.next().await else {
        panic!()
    };
    talk.tell(Tell::Answer { key, answer: Answer::AllowAlways }).await;
    let lines = talk.turn().await;
    assert!(lines.iter().any(|s| s == "words once"), "{lines:?}");
    talk.say("title only").await;
    assert!(matches!(talk.next().await, Some(Event::Began(Some(_)))));
    assert!(matches!(talk.next().await, Some(Event::Ask { kind: AskKind::Permission { always: false, .. }, .. })));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_person_sees_why_a_permission_is_needed() {
    let mut talk = first_question("warning").await;
    let Some(Event::Ask { why, .. }) = talk.next().await else { panic!() };
    assert_eq!(why, "Flagged by policy");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_client_can_settle_the_questions_first() {
    let mut talk = first_question("withdraw").await;
    for key in ["7", "former/0", "former/1"] {
        assert!(matches!(talk.next().await,Some(Event::Ask{key:asked,..}) if asked==key));
        if key == "7" {
            assert!(matches!(talk.next().await,Some(Event::NotAsked(gone)) if gone=="7"));
        }
    }
    let mut gone = Vec::new();
    for _ in 0..2 {
        let Some(Event::NotAsked(key)) = talk.next().await else { panic!() };
        gone.push(key);
    }
    gone.sort();
    assert_eq!(gone, ["former/0", "former/1"]);
    let Some(Event::Ask { key, .. }) = talk.next().await else { panic!() };
    assert_eq!(key, "approval");
    for stale in ["7", "former/0", "former/1"] {
        talk.tell(Tell::Answer { key: stale.into(), answer: Answer::Deny }).await;
    }
    talk.tell(Tell::Answer { key, answer: Answer::Allow }).await;
    let lines = talk.turn().await;
    assert!(lines.iter().any(|s| s == "words once"), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_current_session_can_ask_for_answers_to_a_form() {
    let mut talk = first_question("question").await;
    for (many, picks) in [(false, vec![1]), (true, vec![0, 1])] {
        let Some(Event::Ask { key, kind: AskKind::Choice { many: several, options, .. }, .. }) = talk.next().await
        else {
            panic!()
        };
        assert_eq!(many, several);
        assert_eq!(options[1].label, if many { "TypeScript" } else { "Bun" });
        talk.tell(Tell::Answer { key, answer: Answer::Picked(picks) }).await;
    }
    let lines = talk.turn().await;
    assert!(lines.iter().any(|s| s == "words accept"), "{lines:?}");
    talk.say("foreign question").await;
    let lines = talk.until(|line| line.starts_with("ask ") || line.starts_with("ended")).await;
    assert!(lines.iter().any(|s| s == "words cancel"), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parts_of_the_same_message_keep_their_own_words() {
    let mut talk = open("free", Rights::Auto).await;
    for (prompt, helper) in [("parts", false), ("helper parts", true)] {
        talk.say(prompt).await;
        let lines = talk.turn().await;
        let words: Vec<_> =
            lines
                .iter()
                .filter_map(|line| {
                    if helper { line.split_once("> words ").map(|it| it.1) } else { line.strip_prefix("words ") }
                })
                .collect();
        assert_eq!(words, ["Checking the file. Still checking.", "Found it. Done."], "{lines:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resumed_talk_teaches_the_picker_efforts_without_replacing_its_default() {
    let (folder, it) = profile("connected");
    let start = Start { resume: Some("ses_here".into()), ..plain("opencode", &folder.0) };
    let mut talk = Talk::with("opencode", it.start(start).await, folder);
    assert!(matches!(talk.next().await, Some(Event::Ready { resume: Some(_), .. })));
    let pick = Pick { agent: "opencode".into(), model: Some("partner/models/398".into()), effort: None };
    talk.say_to("hello", pick).await;
    let mut learned = false;
    loop {
        match timeout(Duration::from_secs(12), talk.session.events.recv()).await.unwrap().unwrap() {
            Event::Who { models, .. } => assert!(models.is_empty(), "a resumed choice is not the default"),
            Event::Efforts { model, efforts } if model == "partner/models/398" => {
                assert_eq!(efforts, ["max", "default"]);
                learned = true;
            }
            Event::Ended(_, Why::Done) => break,
            Event::Gone(why) | Event::Ended(_, why) => panic!("{why:?}"),
            _ => {}
        }
    }
    assert!(learned);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_descendant_outlives_its_parent_and_can_start_after_the_prompt() {
    for ask in ["early parent", "late descendant"] {
        let mut talk = open("free", Rights::Auto).await;
        talk.say(ask).await;
        let first = talk.turn().await;
        assert!(first.iter().any(|line| line == "left 1"), "{first:?}");
        assert!(!first.iter().any(|line| line.contains("Review Done")), "{first:?}");
        let last = talk.until(|line| line == "left 0").await;
        assert!(!last.iter().any(|line| line == "own began"), "{last:?}");
        let at = |what: &str| {
            last.iter().position(|line| line.contains(what)).unwrap_or_else(|| panic!("{what} in {last:?}"))
        };
        assert!(
            !first.iter().chain(&last).any(|line| line.contains("subagent") || line.contains("ses_child:sub")),
            "{first:?} {last:?}"
        );
        assert_eq!(first.iter().chain(&last).filter(|line| line.contains("Agent Details Done")).count(), 1);
        assert!(at("> words Found it") < at("> Agent Details Done"));
        assert!(at("> Agent Details Done") < at("Agent Review Done"));
        assert_eq!(last.iter().filter(|line| line.contains("Review Done")).count(), 1);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failure_in_a_later_turn_does_not_cancel_a_running_helper() {
    let mut talk = open("free", Rights::Auto).await;
    talk.say("start helper").await;
    assert!(talk.turn().await.iter().any(|line| line == "left 1"));
    talk.say("fail while helper runs").await;
    let lines = talk.turn().await;
    assert!(lines.last().unwrap().starts_with("ended Limit"), "{lines:?}");
    assert!(!lines.iter().any(|line| line.contains("CutOff") || line == "left 0"), "{lines:?}");
    let last = talk.until(|line| line == "left 0").await;
    assert!(last.iter().any(|line| line.contains("> words Still here")), "{last:?}");
    assert!(last.iter().any(|line| line.contains("Agent Review Done")), "{last:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_helper_can_finish_after_a_failure_in_the_turn_that_started_it() {
    let mut talk = open("free", Rights::Auto).await;
    talk.say("fail with new helper").await;
    let lines = talk.turn().await;
    assert!(lines.last().unwrap().starts_with("ended Limit"), "{lines:?}");
    assert!(lines.iter().any(|line| line == "left 1"), "{lines:?}");
    assert!(!lines.iter().any(|line| line.contains("CutOff") || line == "left 0"), "{lines:?}");
    let last = talk.until(|line| line == "left 0").await;
    assert!(last.iter().any(|line| line.contains("> words Still here")), "{last:?}");
    assert!(last.iter().any(|line| line.contains("Agent Review Done")), "{last:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_helper_reopens_while_its_descendant_finishes() {
    let mut talk = open("free", Rights::All).await;
    talk.say("recheck parent").await;
    let lines = freely(&mut talk).await;
    assert!(lines.iter().any(|line| line == "words once"), "{lines:?}");
    assert!(lines.iter().any(|line| line.contains("> words Rechecked")), "{lines:?}");
    assert_eq!(lines.iter().filter(|line| line.contains("Agent Review Done")).count(), 1);
    assert_eq!(lines.iter().filter(|line| line.contains("Agent Details Done")).count(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queued_permission_can_arrive_after_its_helper_finishes() {
    let mut talk = open("free", Rights::Auto).await;
    talk.say("completed asks").await;
    loop {
        match talk.next().await.unwrap() {
            Event::Ask { key, helper, .. } => {
                assert!(helper.is_none(), "the helper session has already closed");
                talk.tell(Tell::Answer { key, answer: Answer::Deny }).await;
                break;
            }
            Event::Ended(_, _) | Event::Gone(_) => panic!("question was dropped"),
            _ => {}
        }
    }
    assert!(talk.turn().await.iter().any(|line| line == "words reject"));
    let mut talk = open("free", Rights::All).await;
    for (ask, word) in [("completed asks", "words once"), ("wrong parent asks", "words cancelled")] {
        talk.say(ask).await;
        let lines = freely(&mut talk).await;
        assert!(lines.iter().any(|line| line == word), "{lines:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_helper_can_ask_after_the_prompt_ends() {
    for (rights, ask, answer) in [
        (Rights::Auto, "late permission", "reject"),
        (Rights::All, "late permission", "once"),
        (Rights::All, "late foreign", "cancelled"),
        (Rights::Auto, "late form", "decline"),
    ] {
        let mut talk = open("free", rights).await;
        talk.say(ask).await;
        let lines = talk.turn().await;
        assert!(lines.iter().any(|s| s == "left 1"), "{lines:?}");
        let mut asked = 0;
        let (mut done, mut left) = (ask == "late foreign", false);
        let says = if rights == Rights::All { Answer::Allow } else { Answer::Deny };
        let mut words = vec![];
        while !done || !left {
            match talk.next().await.unwrap() {
                Event::Began(None) if !done => {}
                Event::Ask { key, helper, .. } if !done => {
                    if ask == "late permission" {
                        assert!(helper.is_some());
                    }
                    asked += 1;
                    talk.tell(Tell::Answer { key, answer: says.clone() }).await;
                }
                Event::Helper { event, .. } => {
                    if let Event::Words { more, .. } = *event {
                        words.push(more);
                    }
                }
                Event::Ended(None, Why::Done) if !done => done = true,
                Event::Left(0, _) => left = true,
                Event::Call { .. } => {}
                other => panic!("{ask} {other:?}"),
            }
        }
        assert_eq!(words, [answer], "{ask}");
        assert_eq!(
            asked,
            match ask {
                "late form" => 2,
                "late foreign" => 0,
                _ => 1,
            }
        );
        talk.say("hello").await;
        assert!(talk.turn().await.iter().any(|s| s == "words opencode/free default"));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_childs_open_question_survives_the_end_of_the_parent_prompt() {
    for ask in ["early permission", "early withdraw"] {
        let mut talk = open("free", Rights::Auto).await;
        talk.say(ask).await;
        let mut key = None;
        loop {
            match talk.next().await.unwrap() {
                Event::Ready { .. } | Event::Began(Some(_)) | Event::Call { .. } => {}
                Event::Ask { key: id, helper: Some(_), .. } => key = Some(id),
                Event::Helper { event, .. } => {
                    if matches!(*event, Event::Call { .. }) {
                        break;
                    }
                }
                other => panic!("{ask} {other:?}"),
            }
        }
        let key = key.unwrap();
        if ask == "early withdraw" {
            assert!(matches!(talk.next().await,Some(Event::NotAsked(id)) if id==key));
        } else {
            talk.tell(Tell::Answer { key, answer: Answer::Allow }).await;
        }
        let mut lines = talk.turn().await;
        assert_eq!(lines.last().unwrap(), "ended Done");
        if !lines.iter().any(|s| s == "left 0") {
            lines.extend(talk.until(|s| s == "left 0").await);
        }
        if ask == "early permission" {
            assert!(lines.iter().any(|s| s.contains("> words once")), "{lines:?}");
        }
        assert_eq!(lines.iter().filter(|s| s.starts_with("ended ")).count(), 1);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reply_while_choosing_a_model_precedes_the_new_prompt() {
    let mut talk = open("connected", Rights::Auto).await;
    talk.say("wake on change").await;
    assert!(talk.turn().await.iter().any(|line| line == "words ready"));
    let to = Pick { agent: "opencode".into(), model: Some("partner/models/398".into()), effort: Some("max".into()) };
    talk.say_to("hello", to).await;
    let lines = talk.turn().await;
    let at = |what: &str| lines.iter().position(|line| line == what).unwrap_or_else(|| panic!("{what} in {lines:?}"));
    assert!(at("own began") < at("words Before the prompt"));
    assert!(at("words Before the prompt") < at("own ended Done"));
    assert!(at("own ended Done") < at("words partner/models/398 max"));
    assert_eq!(lines.iter().filter(|line| line.starts_with("words ")).count(), 2);
    assert_eq!(lines.last().unwrap(), "ended Done");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wake_without_a_prompt_reports_the_result_and_releases_the_next_message() {
    for ask in ["wake", "restart child"] {
        let mut talk = open("free", Rights::Auto).await;
        talk.say(ask).await;
        let asked = talk.turn().await;
        assert_eq!(asked.last().unwrap(), "ended Done");
        assert!(matches!(talk.next().await, Some(Event::Began(None))));
        // The agent does not send a prompt response for a turn of its own.
        talk.say("hello").await;
        let burst = talk.until(|line| line.starts_with("own ended")).await;
        assert_eq!(burst.last().unwrap(), "own ended Done");
        if ask == "wake" {
            let words: Vec<_> = burst.iter().filter_map(|it| it.strip_prefix("words ")).collect();
            assert_eq!(words, ["Job finished", "Event delivered"]);
            assert!(burst.iter().any(|it| it.contains("Read summary.txt Done")), "{burst:?}");
        } else {
            assert!(burst.iter().any(|it| it.contains("> words Rechecked")), "{burst:?}");
            assert_eq!(burst.iter().filter(|it| it.contains("Agent Review Done")).count(), 1);
        }
        assert!(!burst.iter().any(|it| it.contains("Elsewhere") || it.starts_with("spent ")));
        let next = talk.turn().await;
        assert_eq!(next.iter().filter(|it| *it == "words opencode/free default").count(), 1, "{next:?}");
        assert!(!next.iter().any(|it| it.starts_with("own ")), "{next:?}");
    }
}

/// Only a pause of it says that a turn of its own is over, so its words never go past the driver there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_wake_is_one_turn_when_its_words_may_take_the_short_way() {
    let mut talk = open("free", Rights::Auto).await;
    talk.session.straight.wants();
    let words = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    talk.say("long wake").await;
    let mut own = vec![];
    while !own.contains(&"ended") {
        match talk.next().await.unwrap() {
            Event::Words { more, .. } => words.lock().unwrap().push_str(&more),
            Event::Straight(line) => {
                let words = words.clone();
                talk.session.straight.opens(line, move |more| {
                    words.lock().unwrap().push_str(more);
                    true
                });
            }
            Event::Began(None) => own.push("began"),
            Event::Ended(None, _) => own.push("ended"),
            _ => {}
        }
    }
    assert_eq!((&**words.lock().unwrap(), own), ("0 1 2 3 4 5 6 7 ", vec!["began", "ended"]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resuming_shows_the_message_to_an_existing_helper_even_without_a_new_child_session() {
    let (folder, it) = profile("free");
    let start = Start { resume: Some("ses_here".into()), ..plain("opencode", &folder.0) };
    let mut talk = Talk::with("opencode", it.start(start).await, folder);
    for (ask, outcome) in [
        ("follow helper", "send Agent Recheck Done Running in the background"),
        ("missing helper", "send Agent Recheck Failed Helper not found"),
    ] {
        talk.say(ask).await;
        let lines = talk.turn().await;
        assert_eq!(
            lines.iter().map(String::as_str).filter(|s| s.starts_with("send ")).collect::<Vec<_>>(),
            [outcome],
            "{lines:?}"
        );
        assert!(!lines.iter().any(|s| s.contains("> ") || s.starts_with("left ")), "{lines:?}");
        assert_eq!(lines.last().unwrap(), "ended Done");
    }
}

async fn must_confirm(profile: &str, model: &str, effort: Option<&str>, expected: &str) {
    let mut talk = open(profile, Rights::Auto).await;
    let choice = Pick { agent: "opencode".into(), model: Some(model.into()), effort: effort.map(Into::into) };
    talk.say_to("do not send", choice.clone()).await;
    let refused = talk.turn().await;
    assert!(refused.last().unwrap().starts_with("ended Failed"), "{refused:?}");
    assert!(!refused.iter().any(|l| l == "began" || l.starts_with("words ")), "{refused:?}");
    talk.say_to("try again", choice).await;
    let accepted = talk.turn().await;
    assert_eq!(accepted.last().unwrap(), "ended Done");
    assert!(accepted.iter().any(|l| l == expected), "{accepted:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_the_program_did_not_select_gets_no_prompt_and_can_be_tried_again() {
    for profile in ["unchanged", "unconfirmed", "empty-options"] {
        must_confirm(profile, "partner/models/398", None, "words partner/models/398 default").await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_program_must_confirm_a_change_of_effort_before_the_prompt() {
    for profile in ["unchanged", "unconfirmed", "empty-options", "switched"] {
        must_confirm(profile, "partner/models/399", Some("default"), "words partner/models/399 default").await;
    }
}

async fn projection_ends(prompt: &str, state: &str, end: &str) {
    let mut talk = open("free", Rights::Auto).await;
    talk.say(prompt).await;
    let lines = talk.turn().await;
    assert!(lines.last().unwrap().starts_with(end), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("> words Checked details")), "{lines:?}");
    talk.say("after").await;
    let next = talk.turn().await;
    assert_eq!(next.last().unwrap(), "ended Done");
    assert!(!lines.iter().chain(&next).any(|l| l == "left 1" || l.contains("(behind)")), "{lines:?} {next:?}");
    assert_eq!(lines.iter().filter(|l| l.contains(state)).count(), 1, "{lines:?}");
    assert!(!next.iter().any(|l| l.contains("Agent Review")), "{next:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_projection_leaves_no_background_work() {
    projection_ends("projected stopped", "Agent Review CutOff", "ended Stopped").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_projection_leaves_no_background_work() {
    projection_ends("projected failed", "Agent Review Failed", "ended Failed").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_effort_missing_after_a_change_of_model_never_sends_the_prompt() {
    let mut talk = open("connected", Rights::Auto).await;
    let pick = Pick { agent: "opencode".into(), model: Some("opencode/free".into()), effort: Some("max".into()) };
    talk.say_to("do not send", pick.clone()).await;
    let refused = talk.turn().await;
    assert!(refused.last().unwrap().starts_with("ended Failed"), "{refused:?}");
    assert!(!refused.iter().any(|line| line == "began" || line.starts_with("words ")), "{refused:?}");
    talk.say_to("without effort", Pick { effort: None, ..pick }).await;
    let accepted = talk.turn().await;
    assert!(accepted.iter().any(|line| line == "words opencode/free default"), "{accepted:?}");
    assert_eq!(accepted.last().unwrap(), "ended Done");
}

/// What comes of it when that agent of OpenCode wants to do something: "allow", "deny", or "asked".
async fn comes_of(talk: &mut Talk, wish: &str) -> String {
    talk.say(wish).await;
    let (mut asked, mut said) = (false, String::new());
    while let Some(event) = talk.next().await {
        match &event {
            Event::Ask { key, .. } => {
                asked = true;
                talk.tell(Tell::Answer { key: key.clone(), answer: Answer::Deny }).await;
            }
            Event::Words { more, .. } => said.push_str(more),
            Event::Ended(..) => break,
            _ => {}
        }
    }
    if asked { "asked".into() } else { said }
}

async fn with(files: &[(&str, Value)], start: impl FnOnce(&Path) -> Start) -> Talk {
    let (folder, it) = profile("free");
    for (name, rules) in files {
        fs::write(folder.0.join(name), rules.to_string()).unwrap();
    }
    let session = it.start(start(&folder.0)).await;
    let mut talk = Talk::with("opencode", session, folder);
    let ready = talk.next().await;
    assert!(matches!(ready, Some(Event::Ready { .. })), "{ready:?}");
    talk
}

const WISHES: [&str; 5] = [
    "build does shell git push",
    "build does external_directory /somewhere/else/*",
    "build does edit src/main.rs",
    "general does shell ls",
    "explore does shell ls",
];

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn it_asks_before_commands_and_outside_of_its_folder_also_in_an_old_talk() {
    for (rights, are) in [
        (Rights::Auto, ["asked", "asked", "allow", "asked", "asked"]),
        (Rights::Asks, ["asked", "asked", "asked", "asked", "asked"]),
        (Rights::All, ["allow"; 5]),
    ] {
        for resume in [None, Some("ses_here".into())] {
            let mut talk =
                with(&[], |folder| Start { rights, resume: resume.clone(), ..plain("opencode", folder) }).await;
            for (wish, is) in WISHES.into_iter().zip(are) {
                assert_eq!(comes_of(&mut talk, wish).await, is, "{rights:?} {resume:?}: {wish}");
            }
        }
    }
}

/// A rule of the person or of the project can make it ask more, and never less.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_somebody_wrote_stricter_stays_and_what_they_allowed_is_asked() {
    let rule =
        |action: &str, resource: &str, effect: &str| json!({"action": action, "resource": resource, "effect": effect});
    let strict = json!({
        "permissions": [rule("shell", "git push *", "deny"), rule("edit", "secret/*", "ask"), rule("webfetch", "*", "deny")],
        "policies": [rule("tool.use", "shell:sudo *", "deny")],
    });
    let loose = json!({
        "permissions": [rule("*", "*", "allow")],
        "agents": {
            "build": {"permissions": [rule("shell", "*", "allow")]},
            "theirs": {"mode": "primary", "permissions": [rule("*", "*", "allow")]},
        },
    });
    for rights in [Rights::Auto, Rights::Asks] {
        let files = [("person.json", strict.clone())];
        let mut talk = with(&files, |folder| Start { rights, ..plain("opencode", folder) }).await;
        for (wish, is) in [
            ("build does shell sudo ls", "deny"),
            ("build does webfetch https://example.com", "deny"),
            ("build does edit secret/key", "asked"),
            ("explore does edit src/main.rs", "deny"),
        ] {
            assert_eq!(comes_of(&mut talk, wish).await, is, "{rights:?}: {wish}");
        }
        assert_ne!(comes_of(&mut talk, "build does shell git push").await, "allow", "{rights:?}");

        for file in ["person.json", "project.json"] {
            // Also where somebody once said "always" to it.
            let files = [(file, loose.clone()), ("always", Value::Null)];
            let mut talk = with(&files, |folder| Start { rights, ..plain("opencode", folder) }).await;
            for wish in ["build does shell ls", "theirs does shell ls", "theirs does external_directory /else/*"] {
                assert_eq!(comes_of(&mut talk, wish).await, "asked", "{rights:?} {file}: {wish}");
            }
        }
    }
}

/// Its word alone is worth nothing: where it did not take the rules it hears no words at all, and nobody is told that it asks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_that_does_not_take_the_rules_works_only_in_bypass() {
    for what in ["ignores", "old"] {
        let (folder, it) = profile("free");
        fs::write(folder.0.join(what), "").unwrap();
        let can = nova_agents::can(&it, it.look().await.can);
        assert!(!can.holds_auto && !can.holds_asks && !can.holds_reads, "{what}");
        for rights in [Rights::Auto, Rights::Asks] {
            let mut session = it.start(Start { rights, ..plain("opencode", &folder.0) }).await;
            let event = timeout(Duration::from_secs(20), session.events.recv()).await.unwrap();
            let words = "OpenCode cannot be told what it may do. Bring it up to date.";
            assert!(
                matches!(&event, Some(Event::Gone(Why::Failed(it))) if it == words),
                "{what} {rights:?}: {event:?}"
            );
        }
        let session = it.start(plain("opencode", &folder.0)).await;
        let mut talk = Talk::with("opencode", session, folder);
        assert!(matches!(talk.next().await, Some(Event::Ready { .. })));
        assert_eq!(comes_of(&mut talk, "build does shell ls").await, "allow", "{what}");
    }
    let (_folder, it) = profile("free");
    let can = nova_agents::can(&it, it.look().await.can);
    assert!(can.holds_auto && can.holds_asks && !can.holds_reads);
}
