//! What an agent did stands there in one form, whichever tool it was and whoever wrote its name.

use nova_model::tools::{Did, What};
use nova_model::{Body, Call, CallState, Changes, Tool};

use super::tests::{hears, hears_in, thing};
use crate::tests::Screen;

fn call(tool: Tool, target: &str, state: CallState) -> Body {
    let changes = (tool == Tool::Write).then_some(Changes { files: 1, added: 24, removed: 9 });
    Body::Call(Call { tool, target: target.into(), state, took: Some(1_200), changes, ..Call::default() })
}

fn did(what: What, name: &str) -> Body {
    let name = name.into();
    Body::Did(Did {
        what,
        thing: None,
        name,
        no: None,
        picture: None,
        sign_in: None,
        set: None,
        drew: None,
        said: None,
        sorted: None,
        leads: None,
        shown: false,
    })
}

/// One of each kind, as they come one after the other. Gmail as Claude Code has it and as Codex has it.
fn all_kinds() -> Vec<Body> {
    let of = |name: &str, state| call(Tool::Other(name.into()), "", state);
    let done = CallState::Done;
    vec![
        of("claude_ai_Gmail search_threads", done),
        of("claude_ai_Gmail get_thread", done),
        of("claude_ai_Gmail get_thread", done),
        of("codex_apps gmail_search_threads", done),
        of("linear get_issue", done),
        of("notion notion-create-pages", CallState::Failed),
        of("claude_ai_Docusign createEnvelope", done),
        of("frobnicate", done),
        call(Tool::Read, "src/pay.ts", done),
        call(Tool::Write, "src/pay.ts", done),
        call(Tool::Run, "npm test", done),
        call(Tool::Search, "sendOrder", done),
        call(Tool::Web, "https://trysequence.app/prices", done),
        did(What::Opened, "https://trysequence.app"),
        did(What::Started, "Recent Gmail"),
        did(What::Found, "orders"),
    ]
}

/// Every step stands in a line of its own while `works`. After words it is folded, and `opens` opens all of it.
fn shows(bodies: Vec<Body>, words: bool) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let end = words.then(|| Body::Words { text: "Two people paid twice.".into(), done: true });
    hears(&mut s, bodies.into_iter().chain(end));
    s.run(600.0);
    s
}

/// The same in Nova's own talk, with what it did by itself.
fn shows_nova(bodies: Vec<Body>) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.say("say Good");
    s.until("Nova", |s| s.says(".answer").contains("Good") && s.window.nova.desk.nova().is_some());
    crate::reach::come(&mut s.window.nova);
    s.run(400.0);
    let nova = s.window.nova.desk.nova().unwrap();
    let more = [
        did(What::Routine, "Recent Gmail, 17:58, Mondays, Tuesdays and Fridays at 9:30"),
        did(What::Routine, "Made, every day at 8: Say 14 orders came in"),
        did(What::Routine, "Removed, 8:00, every day at 8:00"),
        did(What::Told, "Till"),
        did(What::Settled, "Count"),
    ];
    let end = Body::Words { text: "Two people paid twice.".into(), done: true };
    hears_in(&mut s, nova, bodies.into_iter().chain(more).chain([end]));
    s.run(600.0);
    s
}

#[test]
fn what_nova_does_by_itself_is_a_line_as_the_others() {
    let mut s = shows_nova(all_kinds());
    let own = s.each(".itself-line");
    assert_eq!(
        own,
        [
            "RanRecent Gmail, 17:58, Mondays, Tuesdays and Fridays at 9:30",
            "CreatedSay 14 orders came in, every day at 8",
            "RanRemoved, 8:00, every day at 8:00"
        ]
    );
    for it in s.all(".took") {
        s.window.ui.click(it);
        s.run(400.0);
    }
    let lines = s.all(".from-nova .work-line");
    assert!(lines.len() > own.len(), "{:?}", s.each(".work-line"));
    let first = s.rect(lines[0]);
    for it in lines {
        let [x, _, _, high] = s.rect(it);
        assert_eq!([x, high], [first[0], first[3]], "{}", s.window.ui.text_content(it));
    }
}

#[test]
fn no_line_has_the_name_of_a_tool_in_it() {
    let end = [
        Body::Words { text: "Two people paid twice.".into(), done: true },
        Body::Ended(nova_model::Ended { why: nova_model::Why::Done, took: 9_000, ..Default::default() }),
    ];
    let mut s = shows([all_kinds(), end.to_vec()].concat(), false);
    // While it works, and in a turn that one comes back to and opens.
    let live = s.each(".told-now").join("\n");
    super::tests::later(&mut s);
    super::tests::opens_work(&mut s);
    for _ in 0..4 {
        for it in s.all(".work-line[aria-expanded=\"false\"]") {
            s.window.ui.click(it);
            s.run(300.0);
        }
    }
    let says = s.each(".work-line, .told-does, .told-quiet").join("\n") + &live;
    for no in ["_", "claude ai", "codex", "mcp"] {
        assert!(!says.to_lowercase().contains(no), "{no}: {says}");
    }
    for line in
        // The name of the service stands before what was done there.
        ["GmailSearch", "GmailRead a conversation", "LinearRead an issue", "DocusignCreate an envelope"]
    {
        assert!(says.contains(line), "{line}: {says}");
    }
    let (first, all) = (s.all(".work-line .ico").len(), s.all(".work-line").len());
    assert!(first >= all, "each has a sign: {first} for {all}");
}

/// "subagent sometimes too long, fix, it goes beyond boundaries" (the owner, 1 January, #753). A line for several steps says the name of a
/// site and of a file and no address, and ends where the words of the talk end, also in a narrow window.
#[test]
fn no_line_of_steps_is_longer_than_the_talk_or_says_a_whole_address() {
    use super::stream_tests::{Told, read};
    let far = "https://vercel.com/docs/deployments/environments/preview-environment-pre-production/with-a-very-long-name?from=search";
    let other =
        "https://docs.railway.com/guides/deployments/healthchecks-and-restarts/and-all-that-belongs-to-it/in-one-page";
    for wide in [480.0, 860.0] {
        let mut t = Told::new();
        t.s.window.ui.set_viewport(wide, 900.0, 1.0);
        t.puts(did(What::Opened, far), 0);
        t.puts(did(What::Opened, other), 0);
        for n in 0..4 {
            t.does(read(&format!("/home/a/shop/src/in/a/folder/that/lies/very/deep/part-{n}.ts")));
        }
        let end = {
            let [x, _, w, _] = t.s.rect(t.s.one(".row-quiet"));
            x + w - 28.0
        };
        let says = t.s.says(".told-quiet");
        assert!(says.contains("vercel.com") || says.contains("2 pages"), "{says}");
        for short in ["/docs", "/guides", "https:", "/home"] {
            assert!(!says.contains(short), "{says}");
        }
        for it in [t.s.all(".told-quiet > *"), t.s.all(".told-now .told-does")].concat() {
            let [x, _, w, _] = t.s.rect(it);
            assert!(
                x + w <= end + 0.5,
                "{wide}: {} ends at {} and the talk at {end}",
                t.s.window.ui.text_content(it),
                x + w
            );
        }
    }
}

/// Steps with a sentence of their agent, and one without.
fn with_why() -> Vec<Body> {
    let of = |tool: Tool, target: &str, why: &str, state| {
        let Body::Call(call) = call(tool, target, state) else { unreachable!() };
        Body::Call(Call { why: why.into(), ..call })
    };
    let done = CallState::Done;
    vec![
        of(Tool::Run, "npm test -- till", "Run the tests of the till", done),
        of(Tool::Run, "rg -n 'round' src | sort | uniq -c", "Find everybody who rounds", done),
        of(Tool::Read, "src/receipt.ts", "", done),
        of(Tool::Run, "npm test", "Run all tests once more", CallState::Failed),
    ]
}

#[test]
fn a_step_says_what_it_is_for() {
    let ended = nova_model::Ended { why: nova_model::Why::Done, took: 9_000, ..Default::default() };
    let whole = [with_why(), vec![Body::Words { text: "Done.".into(), done: true }, Body::Ended(ended)]].concat();
    let mut s = shows(whole, false);
    super::tests::later(&mut s);
    super::tests::opens_work(&mut s);
    // In the same words as while it worked, and the command stands in what a press opens.
    let says = ["Run the tests of the till", "Find everybody who rounds", "Read receipt.ts", "Run all tests once more"];
    assert_eq!(s.each(".told-what"), says);
    let sizes = [(1440.0, 900.0), (480.0, 900.0)];
    s.shots("why-opened", &sizes, 400.0);
    shows(with_why(), false).shots("why-at-work", &sizes, 400.0);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_an_agent_did() {
    let sizes = [(1440.0, 900.0), (860.0, 900.0), (480.0, 900.0)];
    for look in ["night", "ultra"] {
        let mut works = shows(all_kinds(), false);
        works.window.nova.act(|d| d.set("frame", look));
        works.shots(&format!("did-{look}-at-work"), &sizes, 400.0);
        let mut s = shows(all_kinds(), true);
        s.window.nova.act(|d| d.set("frame", look));
        s.shots(&format!("did-{look}-folded"), &sizes, 400.0);
        for what in [".took", ".told-quiet"] {
            for it in s.all(what) {
                s.window.ui.click(it);
                s.run(400.0);
            }
        }
        s.shots(&format!("did-{look}-opened"), &sizes, 400.0);

        let mut s = shows_nova(all_kinds());
        s.window.nova.act(|d| d.set("frame", look));
        s.shots(&format!("did-{look}-nova"), &sizes, 400.0);
        for it in s.all(".took, .told-quiet, .steps-more") {
            s.window.ui.click(it);
            s.run(400.0);
        }
        s.shots(&format!("did-{look}-nova-opened"), &sizes, 400.0);
    }
}
