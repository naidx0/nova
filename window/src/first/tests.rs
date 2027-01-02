//! The first minute, from a computer without an agent to the first answer.

use std::path::Path;

use serde_json::{Value, json};
use stencil_window::Doc;

use crate::tests::Screen;

/// Which agents are on this computer from now on, besides the pretend one.
fn agents(data: &Path, all: &Value) {
    std::fs::write(data.join("agents.new"), all.to_string()).unwrap();
    std::fs::rename(data.join("agents.new"), data.join("agents.json")).unwrap();
}

fn codex(signed_in: bool) -> Value {
    json!([{"name": "codex", "label": "Codex", "version": "0.179.0", "signed_in": signed_in, "tried": "0.179.0"}])
}

/// OMP, and whose models it has. Without any nobody is signed in.
fn omp(version: Option<&str>, models: &[&str]) -> Value {
    let signed_in = version.map(|_| !models.is_empty());
    json!([{"name": "omp", "label": "OMP", "version": version, "signed_in": signed_in, "no_model": true, "models": models}])
}

/// The first question with its answers, and what OMP asks.
const PLANS: [&str; 8] = [
    "Which plan do you have?",
    "OMPUse any of your plans, or a free modelRecommended",
    "Claude CodeClaude",
    "CodexChatGPT",
    "AntigravityGoogle AI",
    "Grok BuildSuperGrok",
    "OpenCodeFree models",
    "I already use Nova on another computer",
];
const USES: [&str; 8] = [
    "What should OMP use?",
    "ChatGPTYour plan",
    "ClaudeNot allowed by Anthropic",
    "SuperGrokYour plan",
    "GitHub CopilotYour plan",
    "OpenRouterPay as you go",
    "StencilOne free model",
    "Back",
];

/// What stands on the empty page, the question first.
fn minute(s: &Screen) -> Vec<String> {
    let all = [".minute .fresh-asks", ".minute-plan", ".minute-press", ".minute-other"];
    all.iter().flat_map(|which| s.all(which)).map(|it| words(s, it)).collect()
}

/// What an answer says, without the key that takes it.
fn words(s: &Screen, it: stencil_ui::NodeId) -> String {
    let ui = &s.window.ui;
    let keys = ui.query_all_in(it, ".minute-key").unwrap();
    keys.into_iter().fold(ui.text_content(it), |says, key| says.replacen(&ui.text_content(key), "", 1))
}

/// The words of the only terminal, once it has come.
fn typed(s: &Screen) -> String {
    let all = s.window.nova.desk.things().filter(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
    all.map(|it| crate::terminal::tests::screen(s, it.id)).collect()
}

fn is_here(s: &Screen, agent: &str) -> bool {
    let all = s.window.nova.desk.agents_at(0).unwrap_or_default();
    all.iter().any(|it| it.name == agent && it.is() == nova_model::health::Is::SignedOut)
}

#[test]
fn one_press_brings_the_agent_and_its_sign_in_and_then_the_box_is_there() {
    // A shell and an installer that has an end: what Nova types waits for that.
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let place = tempfile::tempdir().unwrap();
    let go = place.path().join("go");
    let command = nova_desk::known::known("codex").unwrap().installs();
    assert!(command.contains("https://chatgpt.com/codex/"), "{command}");
    nova_desk::known::pretend(&format!(
        "echo wizard of {{agent}}; until [ -f '{}' ]; do sleep 0.1; done",
        go.display()
    ));
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        // Nova knows it, and its program is not here.
        agents(data, &json!([{"name": "codex", "label": "Codex"}]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    assert_eq!(minute(&s), PLANS, "one question, and an answer for each plan");
    assert!(s.all("#settled").is_empty());
    assert_eq!(words(&s, s.one(".minute-else")), "Something else");
    let line = s.rect(s.one(".fresh-asks"))[1];
    assert!(s.all(".box").iter().all(|it| s.window.ui.rect(*it).raw().h == 0.0), "nobody would answer what one types");
    s.press("#could-codex");
    s.until("it runs beside", |s| typed(s).contains("\nwizard of codex\n"));
    assert_eq!(minute(&s), ["Installing Codex", "Choose another plan"]);
    assert_eq!(s.all(".pane.install-output .term").len(), 1);
    assert_eq!(s.rect(s.one(".fresh-asks"))[1], line);
    assert_eq!(s.says(".minute-details"), "Show details");
    s.press(".minute-details");
    assert_eq!(s.says(".minute-details"), "Hide details");
    assert!(s.all(".pane.install-output").is_empty());
    assert_eq!(s.all(".term").len(), 1);
    s.press(".minute-details");
    assert_eq!(s.all(".pane.install-output .term").len(), 1);

    // It was brought here in that terminal, and nobody left the window: the sign-in begins without a press.
    let folder = s.folder().to_owned();
    agents(&folder, &codex(false));
    s.jump(super::AGAIN);
    s.until("it is seen", |s| is_here(s, "codex"));
    s.jump(60.0);
    s.run(500.0);
    assert!(!typed(&s).contains("echo Welcome"), "what brings it is still at work");
    std::fs::write(&go, "").unwrap();
    s.until("its sign-in", |s| typed(s).contains("echo Welcome"));
    assert_eq!(minute(&s), ["Sign in to Codex in your browser", "Choose another plan"]);

    agents(&folder, &codex(true));
    s.window.window_focus(true);
    s.until("it can begin", |s| s.all(".minute").is_empty());
    s.until("the terminal has done its work", |s| typed(s).is_empty() && s.all(".term").is_empty());
    let field = s.one(&format!("#{}", crate::nova::box_id(s.window.nova.here().unwrap())));
    assert_eq!(s.window.ui.focused(), Some(field), "one can say what to do");
    assert_eq!(s.says(".now-ready"), "Codex is ready");
    // The whole page changes in this moment: the box comes to the middle, and the words stand right over it.
    let ([_, ry, _, rh], [_, by, _, bh]) = (s.rect(s.one(".now-ready")), s.rect(s.one(".box")));
    let [_, py, _, ph] = s.rect(s.one(".pane.on"));
    assert!((0.0..=32.0).contains(&(by - ry - rh)), "{ry} {rh} over {by}");
    assert!((by + bh / 2.0 - py - ph / 2.0).abs() < 24.0, "the box is in the middle: {by} {bh} in {py} {ph}");
    assert_eq!(s.all("#adds-plan").len(), 1, "one can have another one, in OMP or beside it");
    assert!(s.rect(s.one(".now-ready"))[1] < s.rect(s.one(".box"))[1]);
    s.say("say One");
    s.until("an answer", |s| s.says(".answer").contains("One"));
}

/// Who has no plan yet had a sign-in there and nothing else, as if Nova was for nobody but them. A page, a terminal and a
/// drawing need no agent, and a page did not even have its box.
#[test]
fn without_an_agent_a_new_tab_is_still_a_page_a_terminal_and_a_drawing() {
    use nova_model::Kind;
    let nobody = |all: Value| {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &all);
        });
        s.until("what to do about it", |s| !s.all(".minute").is_empty());
        s
    };
    let kind = |s: &Screen| s.window.nova.desk.thing(s.window.nova.here().unwrap()).map(|it| it.kind.clone());
    for all in [json!([]), codex(false)] {
        let mut s = nobody(all.clone());
        assert_eq!(s.each(".kind"), ["Page", "Agent", "Terminal", "Canvas", "Project"]);
        let (sign_in, line) = (s.rect(s.one(".minute")), s.rect(s.one(".kinds")));
        assert!(sign_in[1] + sign_in[3] < line[1] && line[3] > 20.0, "the sign-in is first: {sign_in:?} {line:?}");
        s.press("#new-page");
        s.run(200.0);
        assert!(s.all(".minute, .cannot").is_empty() && s.rect(s.one(".box"))[3] > 20.0, "{}", s.text());
        // The way back, with nothing over it.
        s.press("#new-agent");
        s.run(200.0);
        assert_eq!((s.all(".minute").len(), s.all(".sheet:not(.bye)").len()), (1, 0));
        s.press("#new-page");
        s.run(200.0);
        s.types("example.test");
        s.key(stencil_ui::Key::Enter, Default::default());
        s.run(200.0);
        assert!(matches!(kind(&s), Some(Kind::Page { url, .. }) if url.contains("example.test")), "{}", s.text());
        let mut s = nobody(all.clone());
        s.press("#new-terminal");
        s.until("its shell", |s| !s.all(".term").is_empty());
        assert!(matches!(kind(&s), Some(Kind::Terminal { .. })));
        let mut s = nobody(all);
        s.press("#new-canvas");
        s.run(200.0);
        assert!(kind(&s).and_then(|it| it.file()).is_some_and(|it| it.contains("Drawing")), "{}", s.text());
        // It lies in a folder of Nova's own, and its head said the path of that.
        s.until("its head", |s| !s.all(".file-line b").is_empty());
        assert_eq!(s.says(".file-line b"), "Drawing");
    }
    // A project is chosen there as well, and without a box the word itself says which.
    let mut s = nobody(json!([]));
    let folder = tempfile::tempdir().unwrap();
    let here = s.window.nova.here().unwrap();
    crate::talk::projects::begin(&mut s.window.nova, here, folder.path());
    s.run(200.0);
    assert_eq!(s.says("#new-project"), folder.path().file_name().unwrap().to_string_lossy());
    s.press("#new-agent");
    s.until("the list of agents", |s| !s.all(".shop").is_empty());
}

/// In the least window there is, what one presses is in sight.
#[test]
fn all_of_the_first_minute_is_there_in_the_least_window() {
    for all in [json!([]), codex(false), omp(Some("19.9.0"), &[])] {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &all);
        });
        s.window.ui.set_viewport(480.0, 400.0, 1.0);
        s.until("what to do about it", |s| !s.all(".minute").is_empty());
        s.run(400.0);
        let [_, top, _, high] = s.rect(s.one(".pane.on"));
        for it in s.all(".minute-mark, .minute button, .kind") {
            let [_, y, _, h] = s.rect(it);
            assert!(y >= top && y + h <= top + high, "{} at {y} in {top} {high}", s.window.ui.text_content(it));
        }
    }
}

/// The question about the bookmarks too, with the one that comes under it.
#[test]
fn all_of_the_next_question_is_there_in_a_small_window() {
    let (mut s, go) = while_it_downloads();
    is_through(&mut s, &go);
    for (wide, high) in [(480.0, 700.0), (480.0, 400.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let pane = s.window.ui.closest(s.one(".minute"), ".pane").unwrap();
        let [left, top, wide, high] = s.rect(pane);
        for it in s.all(".minute .fresh-asks, .minute button, .minute-line, .kind") {
            let [x, y, w, h] = s.rect(it);
            let says = s.window.ui.text_content(it);
            assert!(y >= top && y + h <= top + high, "{says} at {y} in {top} {high}");
            assert!(x >= left && x + w <= left + wide, "{says} at {x} in {left} {wide}");
        }
    }
}

/// Nova's own talk is the first line of the list, so somebody new presses it before anybody can answer. It says so there, and
/// what to press.
#[test]
fn novas_own_talk_says_that_nobody_can_answer_yet() {
    for (all, says, press) in [
        (json!([]), "No agents on this computer yet", "Choose agent"),
        (codex(false), "Codex isn't signed in", "Sign in"),
        (omp(Some("19.9.0"), &[]), "OMP needs an account or model", "Choose"),
    ] {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &all);
        });
        s.until("what to do about it", |s| !s.all(".minute").is_empty());
        s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        let nova = s.window.nova.desk.nova().unwrap();
        s.window.nova.act(|d| d.go(nova_desk::View::Thing(nova)));
        s.run(400.0);
        assert_eq!((s.says(".cannot-says"), s.says(".cannot-press")), (says.into(), press.into()));
        if press == "Choose agent" {
            s.press(".cannot-press");
            s.until("the list of agents", |s| !s.all(".shop").is_empty());
        }
        if press == "Choose" {
            s.press(".cannot-press");
            s.run(300.0);
            let menu = s.each(".pop:not(.closing) .mi");
            assert_eq!(menu, [&USES[1..7], &["Other", "Use its own app"]].concat());
            let grok = s.all(".pop:not(.closing) .mi")[2];
            s.press_with(grok, stencil_ui::PointerButton::Primary);
            s.until("its sign-in", |s| typed(s).contains("echo Welcome xai-oauth"));
        }
    }
}

/// Two presses at the most: the plan that is here is offered at once, and another one is one press away.
#[test]
fn an_agent_that_is_here_and_signed_out_is_the_only_question() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &codex(false));
    });
    s.until("the question", |s| !s.all(".minute-press").is_empty());
    assert_eq!(minute(&s), ["Sign in to Codex", "Sign in", "Choose another plan"]);
    s.press(".minute-other");
    assert_eq!(minute(&s), PLANS);
    s.press(".minute-else");
    s.until("the list of agents", |s| !s.all(".shop").is_empty());
    s.leaves();
    s.press("#could-codex");
    s.until("its sign-in, not its installer", |s| typed(s).contains("echo Welcome"));
    assert!(!typed(&s).contains("chatgpt.com"));
    s.press(".minute-other");
    s.until("its terminal is out of the way", |s| s.all(".term").is_empty());
    assert_eq!(minute(&s)[0], "Which plan do you have?");
}

fn devin(version: Option<&str>, signed_in: Option<bool>) -> Value {
    json!([{"name": "devin", "label": "Devin", "version": version, "signed_in": signed_in}])
}

/// The one that takes every plan stands over the makers' own programs, as wide as three of them, and of these none is larger.
/// OpenCode is the sixth, so they are two full rows.
#[test]
fn omp_stands_over_the_six_and_none_of_these_is_larger() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &devin(None, None));
    });
    for (wide, high) in [(1440.0, 900.0), (860.0, 800.0), (480.0, 800.0), (480.0, 400.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.until("the question", |s| s.all(".minute-plan").len() == 8);
        s.run(400.0);
        let all: Vec<_> = s.all(".minute-plan").into_iter().map(|it| s.rect(it)).collect();
        let (omp, six, other) = (all[0], &all[1..7], all[7]);
        assert!(six.iter().all(|it| it[2..] == six[0][2..]), "{all:?}");
        assert!(six.chunks(3).all(|row| row.iter().all(|it| it[1] == row[0][1])), "{all:?}");
        assert!(omp[1] < six[0][1] && six[0][1] < six[3][1], "at {wide}: {all:?}");
        let (left, right) = (six[0][0], six[2][0] + six[2][2]);
        assert!((omp[0] - left).abs() < 1.0 && (omp[0] + omp[2] - right).abs() < 1.0, "at {wide}: {all:?}");
        // Whoever has Nova already finds that under the plans, as wide as they are, and nothing is under the edge.
        assert!((other[0] - left).abs() < 1.0 && (other[0] + other[2] - right).abs() < 1.0, "at {wide}: {all:?}");
        assert!(other[1] >= six[5][1] + six[5][3], "at {wide}: {all:?}");
        let (first, last) = (s.rect(s.one(".fresh-asks")), s.rect(s.one(".minute-else")));
        assert!(first[1] >= 0.0 && last[1] + last[3] <= high, "{wide} x {high}: {first:?} {last:?}");
        // What each says is in it, also in the least window.
        for it in s.all(".minute-plan span") {
            let (says, its) = (s.rect(it), s.rect(s.window.ui.closest(it, ".minute-plan").unwrap()));
            let words = s.window.ui.text_content(it);
            assert!(says[1] >= its[1] && says[1] + says[3] <= its[1] + its[3], "{words} at {wide}: {says:?} {its:?}");
        }
    }
    // Two had nothing under their name, and looked unfinished beside the others.
    let says: Vec<_> = s.all(".minute-plan").into_iter().map(|it| words(&s, it)).collect();
    assert_eq!(says, [&PLANS[1..6], &["DevinCognition"], &PLANS[6..]].concat());
    let mut under = nova_desk::known::first_seven().map(|it| (it.agent, it.label, nova_desk::known::under(it.agent)));
    assert!(
        under.all(|(agent, name, pays)| pays != name && pays.is_empty() == (agent == "omp")),
        "each says something else than its name"
    );
    // Whose program each of the seven is, and no promise about what a maker allows.
    assert_eq!(s.says(".minute-own"), "Or use an agent directly");
}

/// Each answer has a number that one sees, and pressing it is the answer. With Command or Ctrl it is a tab, as everywhere.
#[test]
fn an_answer_is_taken_with_its_number() {
    use stencil_ui::{Key, Modifiers};
    let nobody = || {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &devin(None, None));
        });
        s.until("the question", |s| s.all(".minute-plan").len() == 8);
        s
    };
    let mut s = nobody();
    assert_eq!(s.each(".minute-plan .minute-key"), ["1", "2", "3", "4", "5", "6", "7", "8"], "as one reads them");
    assert_eq!(s.says(".minute-else .minute-key"), "9");
    s.key(Key::Char('2'), Modifiers { primary: true, ..Default::default() });
    s.run(300.0);
    assert_eq!(minute(&s)[0], PLANS[0], "that is the second tab");
    s.key(Key::Enter, Default::default());
    s.run(300.0);
    assert_eq!(minute(&s)[0], PLANS[0], "Nova takes none by itself");
    s.key(Key::Char('2'), Default::default());
    s.run(300.0);
    assert_eq!(minute(&s), ["Installing Claude Code", "Choose another plan"]);
    let field = s.one(&format!("#{}", crate::nova::box_id(s.window.nova.here().unwrap())));
    s.types("3 dinners");
    assert_eq!(s.window.ui.input_value(field), "3 dinners", "in the box a number is a number");
    assert_eq!(minute(&s)[0], "Installing Claude Code");

    let mut s = nobody();
    s.key(Key::Char('9'), Default::default());
    s.until("the list of agents", |s| !s.all(".shop").is_empty());
    s.key(Key::Char('2'), Default::default());
    s.run(300.0);
    assert!(s.window.nova.see::<super::Minute>().brings.is_none(), "what lies over the question has the keys");
}

/// Who has Nova already wants to go on with that and not to choose a plan again: one answer, and then the field for the link.
#[test]
fn who_has_nova_on_another_computer_is_led_straight_to_the_field_for_its_link() {
    use stencil_ui::Key;
    for by_key in [true, false] {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &devin(None, None));
        });
        s.until("the question", |s| !s.all("#has-nova").is_empty());
        if by_key {
            s.key(Key::Char('8'), Default::default())
        } else {
            s.press("#has-nova")
        }
        s.until("the field", |s| !s.all("#join-link").is_empty());
        s.run(300.0);
        assert_eq!(s.window.ui.focused(), Some(s.one("#join-link")), "one pastes at once");
        s.types("nova");
        assert_eq!(s.window.ui.input_value(s.one("#join-link")), "nova");
    }
}

/// What OMP is to use is asked in the same way. The quiet button there leads back, and Escape leaves.
#[test]
fn enter_takes_the_one_button_and_the_quiet_one_goes_back() {
    use stencil_ui::Key;
    let with = |all: Value| {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &all);
        });
        s.until("what to do about it", |s| !s.all(".minute").is_empty());
        s
    };
    let mut s = with(omp(Some("19.9.0"), &[]));
    assert_eq!(minute(&s), USES);
    assert_eq!(s.each(".minute-plan .minute-key"), ["1", "2", "3", "4", "5", "6"]);
    s.key(Key::Char('9'), Default::default());
    s.run(300.0);
    assert_eq!(minute(&s), USES, "nothing has that number");
    s.press(".minute-other");
    s.run(300.0);
    assert_eq!(minute(&s), PLANS);
    s.key(Key::Char('1'), Default::default());
    s.run(300.0);
    assert_eq!(minute(&s), USES);

    let mut s = with(codex(false));
    s.press(".minute-other");
    s.run(300.0);
    assert_eq!(minute(&s), PLANS);
    let mut s = with(codex(false));
    s.key(Key::Enter, Default::default());
    s.until("its sign-in", |s| typed(s).contains("echo Welcome"));
}

/// What stands under Claude takes two lines. It stays in its tile, the marks stay in one row, and in the least window all of
/// it is there without scrolling.
#[test]
fn what_stands_under_each_stays_in_its_tile() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &omp(Some("19.9.0"), &[]));
    });
    for (wide, high) in [(1440.0, 900.0), (860.0, 800.0), (480.0, 800.0), (480.0, 400.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.until("all of them", |s| s.all(".minute-plan").len() == 6);
        s.run(400.0);
        let mut all = |which: &str| s.all(which).into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
        let (tiles, names, marks) = (all(".minute-plan"), all(".minute-name"), all(".minute-plan .minute-mark"));
        for (tile, it) in tiles.iter().zip(&names).chain(tiles.iter().zip(&marks)) {
            let inside =
                |at: usize, air: f32| it[at] >= tile[at] + air && it[at] + it[at + 2] <= tile[at] + tile[at + 2] - air;
            assert!(inside(0, 6.0) && inside(1, 0.0), "{wide} x {high}: {it:?} in {tile:?}");
        }
        for row in [&marks[..3], &marks[3..]] {
            assert!(row.iter().all(|it| it[1] == row[0][1]), "{wide} x {high}: {marks:?}");
        }
        let last = s.rect(s.one("#uses-else"));
        assert!(tiles[0][1] >= 0.0 && last[1] + last[3] <= high, "{wide} x {high}: {last:?}");
    }
}

/// In the least window a tile is one line, and its number stood on "OpenCode" and on most of the other names.
#[test]
fn no_number_stands_on_a_name_in_any_window() {
    for all in [json!([]), omp(Some("19.9.0"), &[])] {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &all);
        });
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0), (480.0, 400.0)] {
            s.window.ui.set_viewport(wide, high, 1.0);
            s.until("the answers", |s| !s.all(".minute-plan").is_empty());
            s.run(400.0);
            let which = if all == json!([]) { "first" } else { "uses" };
            s.shots(&format!("numbers-{which}-{high}"), &[(wide, high)], 400.0);
            for tile in s.all(".minute-plan") {
                let ui = &mut s.window.ui;
                let keys = ui.query_all_in(tile, ".minute-key").unwrap();
                assert_eq!(keys.len(), 1);
                let key = ui.rect(keys[0]).raw();
                let words =
                    ui.query_all_in(tile, "span").unwrap().into_iter().filter(|it| !ui.matches(*it, ".minute-key"));
                for text in words.flat_map(|it| ui.children(it).to_vec()).filter(|it| ui.node(*it).is_text()) {
                    let says = ui.text_content(text);
                    let [from, to] = [0, says.len()].map(|at| stencil_ui::TextPos::new(ui, text, at));
                    for it in ui.text_rects(from, to) {
                        let beside = key.x >= it.x + it.w + 3.0 || it.x >= key.x + key.w + 3.0;
                        let over = key.y >= it.y + it.h || it.y >= key.y + key.h;
                        assert!(beside || over, "{wide} x {high}, {says}: {key:?} on {it:?}");
                    }
                }
            }
        }
    }
}

/// It has free models, so nobody has to sign in: one press on its tile, and the first of its models answers.
#[test]
fn opencode_comes_with_one_press_and_answers_with_a_free_model_before_any_sign_in() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let place = tempfile::tempdir().unwrap();
    let go = place.path().join("go");
    nova_desk::known::pretend(&format!(
        "echo wizard of {{agent}}; until [ -f '{}' ]; do sleep 0.1; done",
        go.display()
    ));
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([{"name": "opencode", "label": "OpenCode"}]));
    });
    s.until("the question", |s| !s.all("#could-opencode").is_empty());
    assert_eq!(minute(&s), PLANS);
    s.shots("opencode-first", &[(1440.0, 900.0), (860.0, 800.0), (480.0, 800.0)], 400.0);
    s.shots("opencode-first-least", &[(480.0, 400.0)], 400.0);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    s.press("#could-opencode");
    s.until("it runs beside", |s| typed(s).contains("\nwizard of opencode\n"));
    assert_eq!(minute(&s), ["Installing OpenCode", "Choose another plan"]);
    assert_eq!(s.each(".minute-why"), ["Some free models may train on what you send"]);
    s.shot("opencode-comes");
    let models = json!([{"name": "opencode/first", "label": "OpenCode Zen / First Free"},
        {"name": "opencode/second", "label": "OpenCode Zen / Second Free"}]);
    let here = json!([{"name": "opencode", "label": "OpenCode", "version": "2.7.0", "says_who": false,
        "works_without_sign_in": true, "sign_in": "echo Welcome", "models": models}]);
    agents(&s.folder().to_owned(), &here);
    std::fs::write(&go, "").unwrap();
    s.jump(super::AGAIN);
    s.window.window_focus(true);
    s.until("it can begin", |s| s.all(".minute").is_empty());
    s.until("the terminal has done its work", |s| s.all(".term").is_empty());
    assert_eq!(s.says(".now-ready"), "OpenCode is ready");
    assert_eq!(s.window.nova.notes, ["Some free models may train on what you send"], "once, before the first word");
    s.shot("opencode-ready");
    let tab = s.window.nova.here().unwrap();
    let model = |s: &Screen| s.window.nova.desk.pick_of(tab).and_then(|it| it.model);
    assert_eq!(model(&s).as_deref(), Some("opencode/first"));
    s.say("say One");
    s.until("an answer", |s| s.says(".answer").contains("One"));
    s.shot("opencode-answers");
}

/// Its own sign-in is a list of 108 rows in a terminal. One says here what it is to use, also while it still comes, and only
/// that sign-in opens.
#[test]
fn omp_comes_while_one_chooses_what_it_is_to_use() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let place = tempfile::tempdir().unwrap();
    let go = place.path().join("go");
    let line = format!("echo wizard of {{agent}}; until [ -f '{}' ]; do sleep 0.1; done", go.display());
    nova_desk::known::pretend(&line);
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &omp(None, &[]));
    });
    s.until("the question", |s| !s.all("#could-omp").is_empty());
    let line = s.rect(s.one(".fresh-asks"))[1];
    s.press("#could-omp");
    s.until("it runs beside", |s| typed(s).contains("\nwizard of omp\n"));
    assert_eq!(minute(&s), USES);
    assert_eq!((s.rect(s.one(".fresh-asks"))[1], s.all(".pane.install-output .term").len()), (line, 1));
    assert!(s.says(".minute-does").starts_with("Installing OMP"), "{}", s.says(".minute"));
    s.press("#uses-xai-oauth");
    assert_eq!(minute(&s), ["Installing OMP", "Choose another plan"]);
    assert_eq!(s.says(".minute-why"), "About 400 MB", "why that takes its time");
    // It is taken back, and OMP comes all the same.
    s.press(".minute-other");
    assert_eq!((minute(&s).len(), s.all(".pane.install-output .term").len()), (USES.len(), 1));
    s.press("#uses-anthropic");

    let folder = s.folder().to_owned();
    agents(&folder, &omp(Some("19.9.0"), &[]));
    s.jump(super::AGAIN);
    s.until("it is seen", |s| is_here(s, "omp"));
    std::fs::write(&go, "").unwrap();
    s.until("the sign-in", |s| typed(s).contains("\nWelcome anthropic\n"));
    assert_eq!(minute(&s), ["Sign in to Claude in your browser", "Choose another plan"]);
    assert!(s.says(".minute-why").contains("Anthropic"), "what its maker says about that: {}", s.says(".minute"));

    agents(&folder, &omp(Some("19.9.0"), &["anthropic/claude-opus-5-6"]));
    s.window.window_focus(true);
    s.until("it can begin", |s| s.all(".minute").is_empty());
    s.until("the terminal has done its work", |s| s.all(".term").is_empty());
    assert_eq!(s.says(".now-ready"), "OMP is ready");
    s.say("say One");
    s.until("an answer", |s| s.says(".answer").contains("One"));
}

/// It takes all plans, and the first minute brings one. The next one was three presses away, behind Connections.
#[test]
fn the_next_plan_of_omp_is_under_the_box_until_the_first_session() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let (gpt, opus) = ("openai-codex/gpt-6.2-sol", "anthropic/claude-opus-5-6");
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &omp(Some("19.9.0"), &[gpt]));
    });
    s.until("who can answer", |s| s.says(".now-ready") == "OMP is ready");
    s.press("#adds-plan");
    s.run(300.0);
    let menu = s.all(".pop:not(.closing) .mi");
    let says = menu[..2].iter().map(|it| s.window.ui.text_content(*it)).collect::<Vec<_>>();
    assert_eq!(says, ["ChatGPTSigned in", USES[2]]);
    s.press_with(menu[1], stencil_ui::PointerButton::Primary);
    s.until("the sign-in", |s| typed(s).contains("\nWelcome anthropic\n"));
    let folder = s.folder().to_owned();
    agents(&folder, &omp(Some("19.9.0"), &[gpt, opus]));
    s.window.window_focus(true);
    s.until("its terminal goes", |s| s.all(".term").is_empty());
    assert_eq!(s.all("#adds-plan").len(), 1, "there may be a third one");
    s.say("say One");
    s.until("an answer", |s| s.says(".answer").contains("One"));
    s.press("#new-tab");
    s.run(300.0);
    assert!(!s.all(".kinds").is_empty() && s.all("#adds-plan").is_empty(), "one knows the way by now");
}

/// Whoever had Codex already saw nothing of OMP on the first tab, and whoever took OMP no way to a maker's own program.
#[test]
fn the_first_tab_leads_from_codex_to_omp_and_from_omp_to_codex() {
    let not_here = |name: &str, label: &str| json!({"name": name, "label": label, "version": null});
    let gpt = &["openai-codex/gpt-6.2-sol"];
    for (here, other, ready, offered) in [
        (codex(true), not_here("omp", "OMP"), "Codex is ready", "OMP, not installed, works with all your plans"),
        (
            omp(Some("19.9.0"), gpt),
            not_here("codex", "Codex"),
            "OMP is ready",
            "Codex, not installed, works with a ChatGPT plan",
        ),
    ] {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &json!([here[0], other]));
        });
        s.until("who can answer", |s| s.says(".now-ready") == ready);
        s.press("#adds-plan");
        if ready == "OMP is ready" {
            s.run(300.0);
            s.choose("Use its own app");
        }
        s.until("the other one can be had", |s| crate::control::tests::hears(s, offered));
        assert!(s.each("[data-does=\"does\"]").iter().any(|it| it == "Install"), "{}", s.says(".shop"));
    }
}

/// Its installer may be done before anybody said it. Then nothing is typed and nothing went wrong.
#[test]
fn what_omp_is_to_use_is_asked_until_somebody_says_it() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    nova_desk::known::pretend("echo wizard of {agent}");
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &omp(None, &[]));
    });
    s.until("the question", |s| !s.all("#could-omp").is_empty());
    s.press("#could-omp");
    s.until("it was brought", |s| typed(s).contains("\nwizard of omp\n"));
    let folder = s.folder().to_owned();
    agents(&folder, &omp(Some("19.9.0"), &[]));
    s.jump(super::AGAIN);
    s.until("it is seen", |s| is_here(s, "omp"));
    s.jump(60.0);
    s.run(500.0);
    assert_eq!(minute(&s), USES);
    assert!(s.all(".minute-does").is_empty() && !typed(&s).contains("Welcome"), "{}", s.says(".minute"));
    // One goes back to the first question, and from there to this one again.
    s.press(".minute-other");
    assert_eq!(minute(&s), PLANS);
    s.press("#could-omp");
    assert_eq!(minute(&s), USES);
    s.press("#uses-else");
    s.until("its own list", |s| typed(s).contains("\nWelcome\n"));
    assert_eq!(minute(&s), ["Sign in to OMP next to this", "Choose another plan"]);
    s.press(".minute-other");
    assert_eq!(minute(&s), USES, "another one of those that it takes");
}

/// Its installer signs in by itself at its end and asks more after that. Nova would have typed the sign-in into its questions.
#[test]
fn nothing_is_typed_into_the_questions_of_an_installer_that_signs_in_itself() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let place = tempfile::tempdir().unwrap();
    let go = place.path().join("go");
    let line = format!("echo wizard of {{agent}}; until [ -f '{}' ]; do sleep 0.1; done", go.display());
    nova_desk::known::pretend(&line);
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &devin(None, None));
    });
    s.until("the question", |s| !s.all("#could-devin").is_empty());
    s.press("#could-devin");
    s.until("it asks", |s| typed(s).contains("\nwizard of devin\n"));
    assert!(s.all(".pane.install-output").is_empty(), "one sees what it asks");
    let folder = s.folder().to_owned();
    agents(&folder, &devin(Some("3"), Some(false)));
    s.window.nova.act(nova_desk::Desk::look_again);
    s.until("it is here", |s| is_here(s, "devin"));
    s.jump(60.0);
    s.run(200.0);
    assert!(!typed(&s).contains("echo Welcome"), "{}", typed(&s));
    // Somebody has signed in there, and it asks on.
    agents(&folder, &devin(Some("3"), Some(true)));
    s.window.nova.act(nova_desk::Desk::look_again);
    s.until("one can write", |s| s.all(".minute").is_empty());
    s.run(300.0);
    assert_eq!(s.all(".term").len(), 1, "it is not cut off in the middle");
    std::fs::write(&go, "").unwrap();
    for _ in 0..100 {
        if s.all(".term").is_empty() {
            break;
        }
        s.jump(super::AGAIN);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(s.all(".term").is_empty(), "it is done, so it goes");
}

/// Folded away nobody could answer it, and one waited for a browser that never came.
#[test]
fn a_sign_in_that_asks_in_its_terminal_is_seen_there() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &omp(Some("19.9.0"), &[]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    assert_eq!(minute(&s), USES);
    s.press("#uses-github-copilot");
    s.until("its sign-in", |s| typed(s).contains("echo Welcome github-copilot"));
    assert_eq!(minute(&s), ["Sign in to GitHub Copilot next to this", "Choose another plan"]);
    assert!(s.all(".pane.install-output").is_empty() && s.says(".minute-details") == "Hide details");
    let active = s.window.nova.here().unwrap();
    assert!(crate::terminal::of(&s.window.nova, nova_desk::View::Thing(active)).is_some(), "one types there at once");
}

/// To install takes a minute or two, and one sat before an empty page. What one writes meanwhile goes by itself.
#[test]
fn what_one_writes_while_the_agent_comes_goes_as_soon_as_it_is_there() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([{"name": "codex", "label": "Codex"}]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    s.press("#could-codex");
    s.until("it runs", |s| minute(s)[0] == "Installing Codex");
    s.run(200.0);
    assert!(s.rect(s.one(".box"))[3] > 20.0 && s.all(".box .model").is_empty(), "one can write, and no other is named");
    s.say("say One");
    s.run(200.0);
    assert_eq!(s.says(".box .agents-come"), "Sends when Codex is ready");
    let field = s.one(&format!("#{}", crate::nova::box_id(s.window.nova.here().unwrap())));
    assert_eq!(s.window.ui.input_value(field), "say One", "one can still change it");
    let folder = s.folder().to_owned();
    agents(&folder, &codex(true));
    s.window.window_focus(true);
    s.until("the first answer, without another press", |s| s.says(".answer").contains("One"));
}

/// The same for an idea that one presses. It goes once, and as it stands there.
#[test]
fn an_idea_that_one_presses_while_the_agent_comes_goes_as_soon_as_it_is_there() {
    let words = "Make a page with a tea timer";
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([{"name": "codex", "label": "Codex"}]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    assert!(s.all(".idea").is_empty(), "nobody is on the way who could do it");
    s.press("#could-codex");
    s.until("it comes", |s| s.all(".idea").len() == 4);
    s.press("#idea-1");
    s.run(200.0);
    assert_eq!(s.says(".box .agents-come"), "Sends when Codex is ready");
    assert!(!s.log().contains(words));
    let folder = s.folder().to_owned();
    agents(&folder, &codex(true));
    s.window.window_focus(true);
    s.until("it goes", |s| s.says(".said") == words);
    s.run(1000.0);
    assert_eq!(s.all(".said").len(), 1, "once");
}

/// A link of Nova needs no agent, so it does not wait for one.
#[test]
fn a_link_of_nova_does_not_wait_for_the_agent_that_comes() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([{"name": "codex", "label": "Codex"}]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    s.press("#could-codex");
    s.until("it runs", |s| minute(s)[0] == "Installing Codex");
    s.run(200.0);
    s.say("nova://abcdef");
    s.run(200.0);
    assert_eq!(s.window.nova.note(), Some(nova_desk::words::GONE_LINK));
    assert!(!s.text().contains("Sends when"), "{}", s.text());
}

/// "Claude Code is ready", and not a word that a newer one is there. Only Connections said it. That Nova was tried with a later
/// one, which an engine of before still says, makes none old. The engine brings the newer one, so nobody has to see a terminal.
#[test]
fn a_newer_program_that_is_there_comes_with_one_press_from_the_first_page() {
    let claude = |newer: &str| {
        json!([{"name": "claude", "label": "Claude Code", "version": "0.1.0", "newer": newer, "tried": "1.0.0",
        "signed_in": true, "sign_in": "echo auth login", "models": ["Claude Code One"]}])
    };
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &claude(""));
    });
    s.until("who answers", |s| s.says(".now-ready") == "Claude Code is ready");
    s.run(300.0);
    assert!(s.all(".talk-newer").is_empty(), "nobody knows of a newer one");
    let folder = s.folder().to_owned();
    agents(&folder, &claude("1.0.0"));
    s.window.nova.act(nova_desk::Desk::look_again);
    s.until("that it is there", |s| s.says(".talk-newer .lacks-says") == "Claude Code 0.1.0, 1.0.0 is available");
    s.shots("newer-first", &[(480.0, 800.0), (1440.0, 900.0)], 400.0);
    s.press(".talk-newer [data-does=update]");
    s.run(300.0);
    let asked = |up: &nova_model::Up| matches!(up, nova_model::Up::Get { get: nova_model::Get::Renew(it), .. } if it == "claude");
    assert_eq!((s.window.nova.asked.iter().filter(|it| asked(it)).count(), typed(&s)), (1, String::new()));
    let mut hears = |renewing: bool, version: &str, newer: &str| {
        let (agent, version, newer) = ("claude".into(), version.into(), newer.into());
        let it = nova_model::Renewal { agent, version, newer, renewing, ..Default::default() };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Renewal(it)));
        s.run(300.0);
        (s.each(".talk-newer .lacks-says"), s.all(".talk-newer button").len())
    };
    assert_eq!(hears(true, "0.1.0", "1.0.0"), (vec!["Claude Code, updating to 1.0.0".into()], 0));
    assert_eq!(hears(false, "1.0.0", ""), (vec![], 0));
}

/// Pressed again and again, and nobody said that there is no net.
#[test]
fn what_did_not_come_says_why_and_at_once_when_there_is_no_net() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    nova_desk::known::pretend("echo 'curl: (6) Could not resolve host: example.test' for {agent}");
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    s.press("#could-claude");
    let clock = s.window.nova.clock;
    s.until("it says so", |s| !s.all(".minute-why").is_empty());
    assert!(s.window.nova.clock < clock + 2.0 * super::AGAIN);
    assert_eq!(minute(&s), ["Couldn't install Claude Code", "Try again", "Choose another plan"]);
    assert!(s.all(".idea").is_empty(), "nobody is on the way");
    assert_eq!(s.says(".minute-why"), "You're offline");
    // Its shell writes the prompt anew for each size, and the page said "Installing" once more, for ever.
    for wide in [480.0, 860.0, 1440.0] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(400.0);
        std::thread::sleep(std::time::Duration::from_millis(100));
        s.run(400.0);
        assert_eq!(minute(&s)[0], "Couldn't install Claude Code", "at {wide}");
    }
}

/// Nobody knows why, so its own last words are one press away and stand in no headline.
#[test]
fn what_stopped_for_no_known_reason_shows_its_last_lines_with_one_press() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    nova_desk::known::pretend("echo 'The sums of the files differ' for {agent}");
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    s.press("#could-claude");
    for _ in 0..200 {
        if !s.all(".minute-why").is_empty() {
            break;
        }
        s.jump(super::AGAIN);
        s.run(50.0);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(minute(&s), ["Couldn't install Claude Code", "Try again", "Choose another plan"]);
    assert_eq!(s.says(".minute-why"), "The Claude Code installer stopped");
    assert_eq!(s.says(".minute-details"), "Show details");
    s.press(".minute-details");
    s.until("its last lines", |s| {
        s.all(".pane.install-output").is_empty() && typed(s).contains("The sums of the files differ")
    });
}

/// Somebody pressed "Install" and went to another tab. The installer failed there, and nobody said a word.
#[test]
fn who_went_to_another_tab_hears_that_the_install_failed() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let place = tempfile::tempdir().unwrap();
    let go = place.path().join("go");
    let wait = format!("until [ -f '{}' ]; do sleep 0.1; done", go.display());
    nova_desk::known::pretend(&format!("{wait}; echo 'tar: No space left on device' for {{agent}}"));
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    s.press("#could-claude");
    s.until("it runs", |s| typed(s).contains("until"));
    s.press("#new-tab");
    s.run(300.0);
    assert!(s.all(".term").is_empty(), "it is in the other tab");
    std::fs::write(&go, "").unwrap();
    hears(&mut s, "Couldn't install Claude Code. The disk is full. Free up space");
    s.press(".note button");
    s.until("one press shows it", |s| typed(s).contains("No space left"));
}

/// The same for one from the list of Connections, whose row says why as well.
#[test]
fn an_agent_from_the_connections_that_did_not_install_says_so_elsewhere_and_in_its_row() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let place = tempfile::tempdir().unwrap();
    let go = place.path().join("go");
    let wait = format!("until [ -f '{}' ]; do sleep 0.1; done", go.display());
    nova_desk::known::pretend(&format!("{wait}; echo 'tar: No space left on device' for {{agent}}"));
    let mut s = Screen::with(|data| agents(data, &json!([{"name": "codex", "label": "Codex"}])));
    s.press("#connections");
    s.until("the agents", |s| !s.all("#shop-add").is_empty());
    s.adds("#add-agent");
    let row = |s: &Screen| {
        codex_row(s)
            .map(|it| {
                let whole = s.window.ui.closest(it, ".roster-row").unwrap_or(it);
                s.window.ui.text_content(whole)
            })
            .unwrap_or_default()
    };
    s.until("its row", |s| row(s).contains("Install"));
    let id = s.window.ui.attr(codex_row(&s).unwrap(), "id").and_then(|it| Some(it.text()?.into_owned())).unwrap();
    s.acts(&format!("#{id}"));
    s.until("it runs", |s| typed(s).contains("until"));
    s.press("#new-tab");
    s.run(300.0);
    std::fs::write(&go, "").unwrap();
    hears(&mut s, "Couldn't install Codex. The disk is full. Free up space");
    s.press("#connections");
    // Back to what one could add, from where one came, and then to the list.
    s.press("#shop-shut");
    s.run(300.0);
    s.press("#shop-shut");
    s.until("why, in its row", |s| row(s).contains("The disk is full"));
    assert!(s.act_says(&format!("#{id}")).contains("Install"), "one can try it again: {}", s.says(".shop"));
    s.run(300.0);
    assert_eq!(s.says(".note"), "", "the row says it now, and nothing lies over the list");

    std::fs::remove_file(&go).unwrap();
    let id = s.window.ui.attr(codex_row(&s).unwrap(), "id").and_then(|it| Some(it.text()?.into_owned())).unwrap();
    s.acts(&format!("#{id}"));
    s.until("it runs again", |s| typed(s).contains("until"));
    s.press("#connections");
    s.run(300.0);
    s.home();
    s.every();
    let more = s.one("#add-agent");
    s.window.ui.scroll_into_view(more, stencil_ui::ScrollBlock::Nearest);
    s.run(64.0);
    s.adds("#add-agent");
    s.until("the list", |s| codex_row(s).is_some());
    assert!(!row(&s).contains("The disk is full"), "that was the time before: {}", row(&s));
    std::fs::write(&go, "").unwrap();
    for _ in 0..200 {
        if row(&s).contains("The disk is full") {
            break;
        }
        s.jump(super::AGAIN);
        s.run(50.0);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(row(&s).contains("The disk is full"), "{}", row(&s));
    assert_eq!(s.says(".note"), "", "who looks at the list reads it there");
    assert!(
        row(&s).contains("Installation failed. The disk is full"),
        "what it is about, then one sentence: {}",
        row(&s)
    );

    // Opened it has the reason too, and the press that tries it once more.
    let id = s.window.ui.attr(codex_row(&s).unwrap(), "id").and_then(|it| Some(it.text()?.into_owned())).unwrap();
    let open = s.opens(&format!("#{id}"));
    assert!(s.says(&open).contains("The disk is full") && s.says(&open).contains("Install"), "{}", s.says(&open));
}

/// Its row among the connections, wherever that stands now.
fn codex_row(s: &Screen) -> Option<stencil_ui::NodeId> {
    s.all("[id^=\"program-\"]").into_iter().find(|it| s.window.ui.text_content(*it).starts_with("Codex"))
}

/// The note for who is elsewhere, and the row with its reason, closed and open. In both looks, with a reason that is known and with one that is not.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_one_that_did_not_install() {
    not_installed("tar: No space left on device", "The disk is full. Free up space", "known");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_one_that_did_not_install_and_nobody_knows_why() {
    not_installed("The sums of the files differ", "The Codex installer stopped", "unknown");
}

fn not_installed(reason: &str, says: &str, name: &str) {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    for (ground, look) in [("night", "night"), ("ultra", "ultra")] {
        nova_desk::known::pretend(&format!("echo '{reason}'; echo bye {{agent}}"));
        let mut s = Screen::with(|data| agents(data, &json!([{"name": "codex", "label": "Codex"}])));
        s.window.nova.act(|d| _ = d.set("frame", ground));
        s.press("#connections");
        s.until("the agents", |s| !s.all("#shop-add").is_empty());
        s.adds("#add-agent");
        s.until("its row", |s| codex_row(s).is_some());
        let does = s.part(codex_row(&s).unwrap(), "[data-does=\"does\"]");
        s.press_with(does, stencil_ui::PointerButton::Primary);
        s.until("it runs", |s| !s.all(".term").is_empty());
        s.press("#new-tab");
        hears(&mut s, "Couldn't install Codex");
        assert!(s.says(".note").contains(says) && !s.says(".note").contains(reason), "{}", s.says(".note"));
        s.shots(
            &format!("not-installed-note-{name}-{look}"),
            &[(480.0, 800.0), (860.0, 700.0), (1440.0, 900.0)],
            300.0,
        );
        s.press("#connections");
        s.until("why, in its row", |s| codex_row(s).is_some_and(|it| s.window.ui.text_content(it).contains(says)));
        s.shots(&format!("not-installed-row-{name}-{look}"), &[(480.0, 800.0), (860.0, 700.0), (1440.0, 900.0)], 400.0);
        let entry = s.part(codex_row(&s).unwrap(), ".entry");
        s.press_with(entry, stencil_ui::PointerButton::Primary);
        s.shots(
            &format!("not-installed-open-{name}-{look}"),
            &[(480.0, 800.0), (860.0, 700.0), (1440.0, 900.0)],
            400.0,
        );
    }
}

fn hears(s: &mut Screen, words: &str) {
    for _ in 0..200 {
        if s.says(".note").contains(words) {
            return;
        }
        s.jump(super::AGAIN);
        s.run(50.0);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("nobody said it: {:?}, {}", s.says(".note"), typed(s));
}

/// It waited for a yes in a terminal that nobody saw.
#[test]
fn an_installer_that_asks_something_is_seen() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    nova_desk::known::pretend("printf 'Add it to your path [y/N]'; read it; echo {agent}");
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    s.press("#could-claude");
    s.until("it asks", |s| typed(s).lines().any(|it| it.trim_end() == "Add it to your path [y/N]"));
    s.run(100.0);
    assert!(!s.all(".pane.install-output").is_empty(), "a line on its way may look like that for a moment");
    s.jump(super::ASKS);
    s.until("one sees it", |s| s.all(".pane.install-output").is_empty() && !s.all(".term").is_empty());
    assert_eq!(s.says(".minute-details"), "Hide details");
}

/// The sign-in is over, and one looked at "Sign in" for four more seconds.
#[test]
fn who_has_signed_in_can_write_at_once() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let fig = |signed_in, sign_in: String| json!([{"name": "fig", "label": "Fig", "version": "1", "signed_in": signed_in, "sign_in": sign_in}]);
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.later"), fig(true, String::new()).to_string()).unwrap();
        agents(data, &fig(false, format!("(cd '{}' && mv agents.later agents.json)", data.display())));
    });
    s.until("the question", |s| !s.all(".minute-press").is_empty());
    s.press(".minute-press");
    // A slow shell may take longer than the time to the next look. So that one is far away, and only the end of the command
    // can bring it.
    let far = s.window.nova.clock + 1_000.0;
    s.window.nova.my::<super::Looks>().0 = Some((far, far + 1_000.0));
    s.until("one can write", |s| s.all(".minute").is_empty());
}

/// The installer ends and nothing came: that is said, and one press tries it again in the same place.
#[test]
fn what_did_not_install_says_so() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(
            data,
            &json!([{"name": "fig", "label": "Fig", "version": "1", "signed_in": false, "sign_in": "echo Fig"}]),
        );
    });
    s.until("the question", |s| !s.all(".minute-press").is_empty());
    assert_eq!(minute(&s)[0], "Sign in to Fig", "one that Nova cannot bring is here too");
    s.press(".minute-press");
    s.until("its command", |s| typed(s).contains("\nFig\n"));
    assert_eq!(minute(&s)[0], "Sign in to Fig in your browser");
    s.jump(super::AGAIN);
    s.jump(2.0 * super::AGAIN);
    s.until("it says so", |s| s.all(".minute-press").len() == 1);
    assert_eq!(minute(&s), ["Sign in to Fig", "Sign in", "Choose another plan"]);
    assert_eq!(s.says(".minute-why"), "The sign-in wasn't completed");
    s.press(".minute-press");
    s.until("again in the same place", |s| typed(s).matches("\nFig\n").count() == 2);
    assert_eq!(s.all(".term").len(), 1);
}

/// The first program of the list is slow to say how it is, and it is waited for. Who opens Nova for the first time is told
/// so in the place of the model, and the box is there as ever. One that stands behind it holds up nobody.
#[test]
fn until_the_agents_are_known_the_box_says_that_it_looks_for_them() {
    let mut s = Screen::with(|data| std::fs::write(data.join("silent"), "").unwrap());
    s.run(200.0);
    assert_eq!(s.says(".box .agents-come"), "Finding your agents");
    assert!(s.all(".box .model").is_empty());
    let mut places = |s: &mut Screen| [".box", ".box textarea", ".kinds"].map(|it| s.rect(s.one(it)));
    let before = places(&mut s);
    assert!(before.iter().all(|it| it[3] > 20.0), "{before:?}");
    // Nobody is told that they have no program, for that is not known.
    let here = s.window.nova.here().unwrap();
    crate::talk::choose_model(&mut s.window.nova, here);
    s.run(400.0);
    assert_eq!(s.says(".models-none"), "Finding your agents");
    s.key(stencil_ui::Key::Escape, Default::default());
    s.run(400.0);
    std::fs::remove_file(s.folder().join("silent")).unwrap();
    s.until("who answers", |s| !s.all(".box .model").is_empty() && !s.says(".now-ready").is_empty());
    s.run(400.0);
    assert!(s.all(".agents-come").is_empty());
    assert_eq!(places(&mut s), before, "nothing moves under a hand");
    let mut s = Screen::with(|data| agents(data, &json!([{"name": "fig", "label": "Fig", "hangs": true}])));
    s.until("who answers, although another one hangs", |s| !s.all(".box .model").is_empty());
}

/// Who began to type at once at the first start lost all of it. Each letter comes with a picture of its own, from the very
/// first one on.
#[test]
fn what_one_types_before_the_agents_are_known_is_answered() {
    let mut s = Screen::with(|data| std::fs::write(data.join("silent"), "").unwrap()).again();
    let thing = s.window.nova.here().unwrap();
    let field = format!("#{}", crate::nova::box_id(thing));
    for (i, letter) in "say One".chars().enumerate() {
        assert!(s.rect(s.one(&field))[3] > 20.0, "one sees it before letter {i}");
        s.types(&letter.to_string());
        if i == 3 {
            std::fs::remove_file(s.folder().join("silent")).unwrap();
            s.until("who answers", |s| !s.all(".box .model").is_empty());
        }
    }
    let node = s.one(&field);
    assert_eq!(s.window.ui.input_value(node), "say One");
    s.for_an_agent();
    s.key(stencil_ui::Key::Enter, Default::default());
    s.until("an answer", |s| s.says(".answer").contains("One"));
}

/// Only what is known takes the place of the box, and what was typed there is in it afterwards. What was sent has not gone
/// away either: it waits, and beside it stands what to do.
#[test]
fn what_one_typed_is_still_there_when_nobody_could_answer() {
    for sends in [false, true] {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("silent"), "").unwrap();
            agents(data, &codex(false));
        });
        s.types("say One");
        if sends {
            s.for_an_agent();
            s.key(stencil_ui::Key::Enter, Default::default());
        }
        let folder = s.folder().to_owned();
        std::fs::write(folder.join("absent"), "").unwrap();
        std::fs::remove_file(folder.join("silent")).unwrap();
        if sends {
            s.until("what to do", |s| s.says(".cannot-press") == "Sign in");
            assert_eq!(s.says(".cannot-says"), "Codex isn't signed in");
            assert!(s.says(".pane.on").contains("say One"), "{}", s.text());
            continue;
        }
        s.until("the question", |s| !s.all(".minute").is_empty());
        assert_eq!(s.rect(s.one(".box"))[3], 0.0);
        agents(&folder, &codex(true));
        s.window.window_focus(true);
        s.until("one can write", |s| s.all(".minute").is_empty());
        s.run(100.0);
        let field = s.one(&format!("#{}", crate::nova::box_id(s.window.nova.here().unwrap())));
        assert_eq!(s.window.ui.input_value(field), "say One");
        assert_eq!(s.window.ui.focused(), Some(field), "and one goes on typing there");
    }
}

/// Two messages of a new Nova went to an account that nobody chose, because its program was quicker.
#[test]
fn when_the_first_agent_says_nothing_the_list_asks_who_should_and_a_press_there_sends_it() {
    for answers in [false, true] {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("silent"), "").unwrap();
            agents(data, &json!([{"name": "fig", "label": "Fig", "version": "1", "signed_in": true}]));
        });
        s.say("say One");
        s.run(200.0);
        assert!(s.all(".models").is_empty());
        s.window.nova.desk.time(crate::nova::now() + 10_000);
        s.until("the list", |s| !s.all(".model-row").is_empty());
        assert_eq!(s.says(".models-asks"), "pretend isn't responding. Choose another agent.");
        assert_eq!((s.says(".box .model-name"), s.all(".answer").len()), ("Choose a model".into(), 0));
        if answers {
            std::fs::remove_file(s.folder().join("silent")).unwrap();
        } else {
            let one = *s.all(".model-one").iter().find(|it| s.window.ui.text_content(**it) == "fine").unwrap();
            s.press_with(one, stencil_ui::PointerButton::Primary);
        }
        s.until("an answer", |s| s.says(".answer").contains("One"));
        // The list needs a moment to go.
        s.run(400.0);
        assert!(s.all(".models").is_empty(), "nothing is asked any more");
        let who = s.window.nova.desk.pick_of(s.window.nova.here().unwrap()).unwrap().agent;
        assert_eq!(who, if answers { "pretend" } else { "fig" });
    }
}

#[test]
fn the_box_says_that_its_agent_is_not_signed_in_and_what_to_press() {
    let mut s = Screen::new();
    s.say("say One");
    s.until("an answer", |s| s.says(".answer").contains("One"));
    assert!(s.all(".cannot").is_empty());
    let folder = s.folder().to_owned();
    std::fs::write(folder.join("signed-out"), "").unwrap();
    s.window.nova.act(nova_desk::Desk::look_again);
    s.until("why it cannot", |s| !s.all(".cannot").is_empty());
    assert_eq!(s.says(".cannot-says"), "Pretend isn't signed in");
    s.press(".cannot-press");
    assert_eq!(crate::terminal::tests::first(&s).len(), 1);
    assert_eq!((s.all(".cannot").len(), s.all(".term").len()), (1, 1), "the talk stays beside it");
    std::fs::remove_file(folder.join("signed-out")).unwrap();
    s.window.window_focus(true);
    s.until("it can again", |s| s.all(".cannot").is_empty());
}

/// A second agent from the list: its installer ended, the row went on saying "Install", and nobody signed in to it.
#[test]
fn an_agent_from_the_connections_comes_and_is_signed_in_to_with_one_press() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = Screen::with(|data| {
        let fig = |version: Option<&str>, signed_in: Option<bool>, sign_in: String| json!([{"name": "codex", "label": "Codex", "version": version, "signed_in": signed_in, "sign_in": sign_in}]);
        let file = |name: &str| data.join(name).display().to_string();
        // Each command does what the real one does: from then on the agent is here, and then somebody is signed in.
        let signs = format!("mv '{}' '{}'", file("agents.in"), file("agents.json"));
        std::fs::write(data.join("agents.in"), fig(Some("1"), Some(true), signs.clone()).to_string()).unwrap();
        std::fs::write(data.join("agents.out"), fig(Some("1"), Some(false), signs).to_string()).unwrap();
        nova_desk::known::pretend(&format!("mv '{}' '{}' && echo {{agent}}", file("agents.out"), file("agents.json")));
        agents(data, &fig(None, None, String::new()));
    });
    s.press("#connections");
    s.until("the agents", |s| !s.all("#shop-add").is_empty());
    s.adds("#add-agent");
    s.until("its row", |s| s.told("#program-1").contains("Codex"));
    s.acts("#program-1");
    let done = |s: &Screen| {
        let all = s.window.nova.desk.agents_at(0).unwrap_or_default();
        all.iter().any(|it| it.name == "codex" && it.signed_in == Some(true)) && s.all(".term").is_empty()
    };
    for _ in 0..200 {
        if done(&s) {
            break;
        }
        s.jump(super::AGAIN);
        s.run(100.0);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(done(&s), "nothing more was pressed: {}", s.text());
}

/// There too it is asked which plan OMP is to use, in its row, and not in a list of 108 rows. Who went on hears of it.
#[test]
fn omp_from_the_connections_asks_in_its_row_what_it_is_to_use() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    nova_desk::known::pretend("echo wizard of {agent}");
    for goes_on in [false, true] {
        let mut s = Screen::with(|data| agents(data, &omp(None, &[])));
        s.press("#connections");
        s.until("the agents", |s| !s.all("#shop-add").is_empty());
        s.adds("#add-agent");
        s.until("its row", |s| s.told("#program-1").contains("OMP"));
        s.acts("#program-1");
        s.until("it was brought", |s| typed(s).contains("\nwizard of omp\n"));
        if goes_on {
            _ = s.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
        }
        let folder = s.folder().to_owned();
        agents(&folder, &omp(Some("19.9.0"), &[]));
        s.window.nova.act(nova_desk::Desk::look_again);
        if goes_on {
            s.until("a word about it", |s| s.window.nova.note() == Some("OMP needs an account or model"));
            assert!(s.all(".pop").is_empty(), "nothing opens where one works");
            let (says, does) = s.window.nova.way().unwrap();
            assert_eq!(says, "Choose");
            does(&mut s.window.nova);
        }
        s.until("the question", |s| s.each(".pop:not(.closing) .mi").len() == 8);
        assert!(!typed(&s).contains("Welcome"));
        let gpt = s.all(".pop:not(.closing) .mi")[0];
        s.press_with(gpt, stencil_ui::PointerButton::Primary);
        s.until("its sign-in", |s| typed(s).contains("echo Welcome openai-codex"));
    }
}

/// The same from the list of connections, where no page waits for it.
#[test]
fn the_terminal_of_a_sign_in_from_the_connections_goes_too() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let fig = |signed_in: bool| json!([{"name": "fig", "label": "Fig", "version": "1", "signed_in": signed_in, "sign_in": "echo Welcome"}]);
    let mut s = Screen::with(|data| agents(data, &fig(false)));
    s.press("#connections");
    s.until("its row", |s| !s.all("[id^=\"need-program-\"] [data-does=\"does\"]").is_empty());
    s.press("[id^=\"need-program-\"] [data-does=\"does\"]");
    s.until("the sign-in is over", |s| typed(s).contains("\nWelcome\n"));
    let it = s.window.nova.desk.things().find(|it| matches!(it.kind, nova_model::Kind::Terminal { .. })).unwrap().id;
    s.until("its shell asks for more", |s| crate::terminal::rests(&s.window.nova, it));
    s.run(500.0);
    assert_eq!(s.all(".term").len(), 1, "nobody is signed in yet");
    let folder = s.folder().to_owned();
    agents(&folder, &fig(true));
    s.window.nova.act(nova_desk::Desk::look_again);
    s.until("it has gone", |s| s.all(".term").is_empty());
}

/// The terminal of a sign-in stood beside the talk and said that it was over. It stays for whoever still has something in it.
#[test]
fn the_terminal_of_a_sign_in_goes_when_the_agent_is_signed_in_unless_somebody_uses_it() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let fig = |signed_in: bool| json!([{"name": "fig", "label": "Fig", "version": "1", "signed_in": signed_in, "sign_in": "echo Welcome"}]);
    for uses in [false, true] {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &fig(true));
        });
        s.until("who answers", |s| !s.all(".box .model").is_empty());
        s.say("say One");
        s.until("an answer", |s| s.says(".answer").contains("One"));
        let folder = s.folder().to_owned();
        agents(&folder, &fig(false));
        s.window.nova.act(nova_desk::Desk::look_again);
        s.until("why it cannot", |s| !s.all(".cannot").is_empty());
        s.press(".cannot-press");
        s.until("the sign-in is over", |s| typed(s).contains("\nWelcome\n"));
        let it =
            s.window.nova.desk.things().find(|it| matches!(it.kind, nova_model::Kind::Terminal { .. })).unwrap().id;
        s.until("its shell asks for more", |s| crate::terminal::rests(&s.window.nova, it));
        s.run(500.0);
        assert_eq!(s.all(".term").len(), 1, "nobody is signed in yet");
        if uses {
            let term = s.one(".term");
            s.press_with(term, stencil_ui::PointerButton::Primary);
            s.types("ls");
        }
        s.shots(&format!("signs-in-{uses}"), &[(900.0, 700.0), (1440.0, 900.0)], 400.0);
        agents(&folder, &fig(true));
        s.window.window_focus(true);
        s.until("it can again", |s| s.all(".cannot").is_empty());
        s.shots(&format!("signed-in-{uses}"), &[(900.0, 700.0), (1440.0, 900.0)], 400.0);
        if uses {
            s.run(1000.0);
            assert_eq!(s.all(".term").len(), 1, "it is in use");
        } else {
            s.until("it has gone", |s| s.all(".term").is_empty());
        }
    }
}

/// What one gave it already is not out of sight while Nova looks for agents, nor is the way to give it more.
#[test]
fn a_file_that_is_given_while_the_agents_are_looked_for_stands_in_the_box() {
    let mut s = Screen::with(|data| std::fs::write(data.join("silent"), "").unwrap());
    s.until("the look", |s| !s.all(".agents-come").is_empty());
    let thing = s.window.nova.here().unwrap();
    let plus = s.one(&format!("#plus-{thing}"));
    s.window.nova.act(|d| d.attach(thing, vec!["/shop/hours.txt".into()]));
    s.run(100.0);
    assert!(s.rect(plus)[3] > 0.0 && s.sees(".box").join("").contains("hours.txt"), "{}", s.says(".box"));
    std::fs::remove_file(s.folder().join("silent")).unwrap();
}

#[test]
#[ignore = "pictures to look at"]
fn pictures() {
    let nobody = |data: &Path| std::fs::write(data.join("absent"), "").unwrap();
    let signed_out = |data: &Path| {
        nobody(data);
        agents(data, &codex(false));
    };
    let shows = |s: &mut Screen, name: &str| {
        for dark in ["night", "ultra"] {
            s.window.nova.act(|d| d.set("frame", dark));
            s.shots(&format!("first-{name}-{dark}"), &[(480.0, 800.0), (860.0, 800.0), (1440.0, 800.0)], 400.0);
            s.shots(&format!("first-{name}-least-{dark}"), &[(480.0, 400.0)], 400.0);
        }
        s.window.nova.act(|d| d.set("frame", "night"));
    };
    let mut s = Screen::with(|data| {
        nobody(data);
        agents(data, &devin(None, None));
    });
    s.until("the ways to one", |s| !s.all(".minute").is_empty());
    shows(&mut s, "nobody");
    let mut s = Screen::with(|data| {
        nobody(data);
        agents(data, &omp(Some("19.9.0"), &[]));
    });
    s.until("what it can use", |s| !s.all(".minute").is_empty());
    shows(&mut s, "uses");
    s.press("#uses-anthropic");
    s.until("its sign-in", |s| typed(s).contains("Welcome anthropic"));
    shows(&mut s, "uses-claude");
    let mut s = Screen::with(signed_out);
    s.until("the one that is here", |s| !s.all(".minute").is_empty());
    shows(&mut s, "signed-out");
    let mut s = Screen::with(|data| agents(data, &codex(true)));
    s.until("who can answer", |s| !s.says(".now-ready").is_empty());
    shows(&mut s, "ready");
    let mut s = Screen::with(|data| {
        nobody(data);
        agents(data, &omp(Some("19.9.0"), &["openai-codex/gpt-6.2-sol"]));
    });
    s.until("who can answer", |s| !s.all("#adds-plan").is_empty());
    shows(&mut s, "ready-omp");
    let mut s = Screen::with(|data| agents(data, &codex(true)));
    s.until("who can answer", |s| !s.says(".now-ready").is_empty());
    s.say("say One");
    s.until("an answer", |s| s.says(".answer").contains("One"));
    std::fs::write(s.folder().join("signed-out"), "").unwrap();
    s.window.nova.act(nova_desk::Desk::look_again);
    s.until("why it cannot", |s| !s.all(".cannot").is_empty());
    shows(&mut s, "wrong");
    s.window.ui.set_viewport(1440.0, 800.0, 2.0);
    s.run(100.0);
    s.press(".cannot-press");
    s.until("the terminal beside", |s| !s.all(".term").is_empty());
    s.jump(6.0);
    std::thread::sleep(std::time::Duration::from_millis(500));
    shows(&mut s, "beside");
}

/// While one comes: nothing written, something sent, and what it says when it did not come.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_one_on_its_way() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let place = tempfile::tempdir().unwrap();
    let go = place.path().join("go");
    let line = "echo 'curl: (6) Could not resolve host: example.test' for {agent}";
    nova_desk::known::pretend(&format!("{line}; until [ -f '{}' ]; do sleep 0.1; done", go.display()));
    let shows = |s: &mut Screen, name: &str| {
        for dark in ["night", "ultra"] {
            s.window.nova.act(|d| d.set("frame", dark));
            s.shots(&format!("way-{name}-{dark}"), &[(480.0, 800.0), (860.0, 800.0), (1440.0, 900.0)], 400.0);
        }
    };
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([{"name": "codex", "label": "Codex"}]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    s.press("#could-codex");
    s.until("it runs", |s| typed(s).contains("resolve host"));
    shows(&mut s, "comes");
    let mut omps = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &omp(None, &[]));
    });
    omps.until("the question", |s| !s.all("#could-omp").is_empty());
    omps.press("#could-omp");
    omps.until("it runs", |s| typed(s).contains("resolve host"));
    shows(&mut omps, "comes-omp");
    s.say("Make the opening hours of the shop easy to find");
    shows(&mut s, "sent");
    std::fs::write(&go, "").unwrap();
    s.until("it says so", |s| !s.all(".minute-why").is_empty());
    shows(&mut s, "failed");
}

/// The first start as it is decided (85, 86), each in Night and in Ultra black.
#[test]
#[ignore = "makes pictures"]
fn pictures_of_one_thing_at_a_time() {
    let shows = |s: &mut Screen, name: &str| {
        for (look, says) in [("night", "night"), ("black", "ultra-black")] {
            s.window.nova.act(|d| d.set("frame", look));
            s.shots(&format!("{name}-{says}"), &[(480.0, 800.0), (1440.0, 900.0)], 500.0);
        }
    };
    let mut s = Screen::new();
    s.until("who can answer", |s| !s.says(".now-ready").is_empty());
    shows(&mut s, "ideas");
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([{"name": "codex", "label": "Codex"}]));
    });
    s.until("the question", |s| !s.all(".minute-plan").is_empty());
    shows(&mut s, "plan");
    s.press("#could-codex");
    s.run(500.0);
    shows(&mut s, "comes");
    let (mut s, go) = while_it_downloads();
    shows(&mut s, "next");
    is_through(&mut s, &go);
    shows(&mut s, "next-waits");
    s.press("#next-all");
    s.until("they came", |s| crate::pages::set_up_tests::marked(s, "https://work.example/"));
    shows(&mut s, "next-after");
    let (mut s, go) = while_it_downloads();
    ends(&go, "curl: (6) Could not resolve host: maker.example\n");
    s.until("why", |s| s.says(".minute-line .minute-line-says") == "You're offline");
    shows(&mut s, "next-failed");
    let mut s = nobody();
    s.key(stencil_ui::Key::Escape, Default::default());
    s.run(400.0);
    shows(&mut s, "left");
    takes_an_idea(&mut s);
    s.press("#could-codex");
    s.run(500.0);
    shows(&mut s, "idea-waits");
}

/// Each first thing of somebody who has never seen Nova, in the order in which it comes.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_first_ten_minutes() {
    let shows = |s: &mut Screen, name: &str| {
        for dark in ["night", "ultra"] {
            s.window.nova.act(|d| d.set("frame", dark));
            s.shots(&format!("ten-{name}-{dark}"), &[(480.0, 800.0), (860.0, 800.0), (1440.0, 900.0)], 500.0);
        }
        s.window.nova.act(|d| d.set("frame", "night"));
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
    };
    let closes = |s: &mut Screen| {
        s.key(stencil_ui::Key::Escape, Default::default());
        s.run(400.0);
    };
    // Nobody can answer yet, and one looks round.
    let mut s = Screen::with(|data| std::fs::write(data.join("absent"), "").unwrap());
    s.until("what to do about it", |s| !s.all(".minute").is_empty());
    for (name, what) in [("a-inbox", "#control"), ("a-usage", "#usage")] {
        s.press(what);
        shows(&mut s, name);
    }
    for (name, what) in [("a-find", "#find"), ("a-connections", "#connections"), ("a-settings", "#settings")] {
        s.press(what);
        shows(&mut s, name);
        closes(&mut s);
    }
    let nova = s.window.nova.desk.nova();
    s.window.nova.act(|d| nova.into_iter().for_each(|it| d.go(nova_desk::View::Thing(it))));
    shows(&mut s, "a-nova");
    s.press("#new-tab");
    s.press("#new-page");
    shows(&mut s, "b-page");
    s.press("#new-tab");
    s.press("#new-terminal");
    s.until("its shell", |s| !s.all(".term").is_empty());
    s.run(1000.0);
    shows(&mut s, "b-terminal");
    s.press("#new-tab");
    s.press("#new-canvas");
    s.until("a drawing", |s| !s.all(".canvas-bar").is_empty());
    shows(&mut s, "b-canvas");
    // One is signed in.
    let mut s = Screen::new();
    s.until("who can answer", |s| !s.says(".now-ready").is_empty());
    shows(&mut s, "c-ready");
    let here = s.window.nova.here().unwrap();
    for (name, what) in [
        ("c-models", format!("#model-{here}")),
        ("c-plus", format!("#plus-{here}")),
        ("c-project", "#new-project".into()),
    ] {
        s.press(&what);
        shows(&mut s, name);
        closes(&mut s);
    }
    let work = crate::changes::tests::shop(s.folder());
    crate::talk::projects::begin(&mut s.window.nova, here, &work);
    s.run(200.0);
    s.say("choose Which colour shall the button have? Red, Green\nwait");
    s.run(200.0);
    shows(&mut s, "d-asks");
    s.press("#new-tab");
    let here = s.window.nova.here().unwrap();
    crate::talk::projects::begin(&mut s.window.nova, here, &work);
    s.run(200.0);
    s.say("run npm test\nwait");
    s.run(1500.0);
    shows(&mut s, "d-works");
    s.press("#new-tab");
    let here = s.window.nova.here().unwrap();
    crate::talk::projects::begin(&mut s.window.nova, here, &work);
    s.run(200.0);
    s.say("edit src/pay.ts return cart.count() => return cart.count() ?? 0\nsay An empty cart counts as none now.");
    s.until("what changed", |s| s.says(".answer").contains("counts as none"));
    s.run(600.0);
    shows(&mut s, "e-changed");
    s.window.nova.act(|d| {
        let at = d.tab().unwrap().at;
        d.open_tool(at, nova_desk::Opens::Changes);
    });
    s.until("the lines", |s| s.says(".pane.on").contains("?? 0"));
    shows(&mut s, "e-changes");
    s.press("#control");
    shows(&mut s, "f-inbox");
    let nova = s.window.nova.desk.nova();
    s.window.nova.act(|d| nova.into_iter().for_each(|it| d.go(nova_desk::View::Thing(it))));
    shows(&mut s, "f-nova");
}

#[test]
fn setup_here_does_not_need_a_local_agent_or_sign_in() {
    for (look, all) in [("dusk", json!([])), ("night", codex(false))] {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &all);
        });
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.window.ui.set_viewport(480., 400., 1.);
        s.until("the plan question", |s| !s.all(".minute").is_empty());
        s.run(400.);
        s.shot(&format!("setup-first-{look}"));
        s.press(".minute [id^='setup-start-']");
        s.run(300.);
        s.press("#set-computer");
        s.until("the link field", |s| !s.all("#join-link").is_empty());
        assert!(s.window.nova.desk.servers().is_empty());
    }
}

#[test]
fn setup_here_anchors_the_menu_to_its_own_pane() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([]));
    });
    s.until("first choice", |s| !s.all(".minute").is_empty());
    s.window.nova.act(|d| d.split(nova_desk::Side::Right)).expect("split");
    s.run(400.);
    let both = s.all(".minute [id^='setup-start']");
    assert_eq!(both.len(), 2);
    let id = |at| s.window.ui.attr(at, "id").unwrap().text().unwrap().into_owned();
    assert_ne!(id(both[0]), id(both[1]));
}

#[test]
fn a_failed_opencode_list_on_the_first_page_can_be_tried_again_without_a_terminal() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(
            data,
            &json!([{"name":"opencode", "label":"OpenCode", "version":"2.7.0",
            "catalog_failed":true, "models":[]}]),
        );
    });
    s.until("the first question", |s| !minute(s).is_empty());
    assert_eq!(minute(&s), ["OpenCode has no models yet", "Sign in", "Try again", "Choose another plan"]);
    s.shot("opencode-first-no-model");
    let no_terminal =
        |s: &Screen| !s.window.nova.desk.things().any(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
    agents(
        s.folder(),
        &json!([{"name":"opencode", "label":"OpenCode", "version":"2.7.0",
        "says_who":false, "models":["opencode/free"]}]),
    );
    s.press(".minute-press.minute-again");
    assert!(no_terminal(&s));
    s.until("the available model", |s| {
        s.window
            .nova
            .desk
            .agents_at(0)
            .unwrap_or_default()
            .iter()
            .any(|it| it.name == "opencode" && it.models.iter().any(|model| model.id == "opencode/free"))
    });
    assert!(minute(&s).is_empty());
    assert!(no_terminal(&s));
}

/// "Sign in" leads to its own sign-in, and one that came to nothing leaves both presses there.
#[test]
fn opencode_without_a_model_can_be_signed_in_to_from_the_first_page() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(
            data,
            &json!([{"name":"opencode", "label":"OpenCode", "version":"2.7.0", "sign_in":"echo opencode auth login",
            "catalog_failed":true, "models":[]}]),
        );
    });
    s.until("the first question", |s| !minute(s).is_empty());
    s.press("#could-opencode");
    s.until("its sign-in", |s| typed(s).contains("\nopencode auth login\n"));
    assert!(minute(&s)[0].starts_with("Sign in to OpenCode"), "{:?}", minute(&s));
    s.jump(super::AGAIN);
    s.jump(2.0 * super::AGAIN);
    s.until("both presses", |s| minute(s).iter().any(|it| it == "Try again"));
    assert_eq!(minute(&s), ["OpenCode has no models yet", "Sign in", "Try again", "Choose another plan"]);
    assert_eq!(s.says(".minute-why"), "The sign-in wasn't completed");
}

#[test]
fn an_unchanged_retry_does_not_draw_the_panes_again() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(
            data,
            &json!([{"name":"opencode","label":"OpenCode","version":"2.7.0","signed_in":true,"catalog_failed":true,"models":[]}]),
        );
    });
    s.until("the retry", |s| minute(s).iter().any(|text| text == "Try again"));
    let n = &mut s.window.nova;
    let page = n.act(|d| d.new_tab(nova_desk::Strip::Agent));
    let terminal = nova_model::ThingId::new();
    n.my::<super::Minute>().brings = Some(super::Brings {
        agent: "opencode".into(),
        page,
        terminal,
        since: 0,
        signs: false,
        over: Some(1.0),
        failed: Some("still waiting".into()),
        asks: None,
        uses: None,
        wants: false,
        details: false,
    });
    assert!(n.desk.brings(page, "opencode").is_some());
    assert!(super::changed(&n.take_news()));
    super::goes_on(n);
    assert!(!super::changed(&n.take_news()));
    assert_eq!(n.see::<super::Minute>().brings.as_ref().unwrap().over, Some(1.0));
}

fn the_model_stays(pending: bool) {
    for (agent, model) in [("claude", "opus"), ("codex", "sol"), ("opencode", "opencode/free")] {
        let mut s = Screen::with(|data| {
            // A suspended look, or the answer of Host::says_nothing once its time ran out.
            if !pending {
                // With one that is ready the engine does not wait for this one, and what it says of it is not from its look.
                std::fs::write(data.join("signed-out"), "").unwrap();
            }
            agents(
                data,
                &json!([{"name":agent,"hangs":pending,"version":"","says_who":true,
                "models":[], "sign_in":"echo checked"}]),
            );
        });
        let clear = |s: &Screen| {
            assert!(!s.text().contains("didn't respond"), "{agent}: {}", s.text());
            assert!(s.all(".cannot").is_empty() && minute(s).is_empty(), "{agent}");
        };
        s.until("the silent agent", |s| {
            clear(s);
            s.window
                .nova
                .desk
                .agents_at(0)
                .unwrap_or_default()
                .iter()
                .any(|a| a.name == agent && a.silent() && (a.sign_in == "echo checked") != pending)
        });
        let tab = s.window.nova.here().unwrap();
        let pick = nova_model::Pick { agent: agent.into(), model: Some(model.into()), effort: None };
        s.window.nova.act(|d| {
            d.pick(tab, pick.clone());
            d.typed(tab, "say First");
        });
        for words in ["First", "Second"] {
            if words == "Second" {
                s.window.nova.act(|d| d.typed(tab, "say Second"));
            }
            s.frame();
            clear(&s);
            assert_eq!(s.says(".box .model-name"), model, "{agent}");
            crate::talk::send(&mut s.window.nova, tab, None);
            s.until("the model answers", |s| {
                clear(s);
                assert_eq!(s.says(".box .model-name"), model, "{agent}");
                s.says(".answer").contains(words) && !s.window.nova.desk.paper(tab).works
            });
            assert_eq!(s.window.nova.desk.pick_of(tab).as_ref(), Some(&pick));
        }
    }
}

#[test]
fn a_chosen_model_answers_while_the_first_check_is_still_running() {
    the_model_stays(true);
}

#[test]
fn a_chosen_model_answers_after_its_check_times_out() {
    the_model_stays(false);
}

/// Nobody is here, and Nova knows how one comes.
fn nobody() -> Screen {
    without("codex", "Codex")
}

fn without(agent: &str, label: &str) -> Screen {
    let s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &json!([{"name": agent, "label": label}]));
    });
    waits_for_the_question(s)
}

fn waits_for_the_question(mut s: Screen) -> Screen {
    s.until("the question", |s| !s.all(".minute-plan, .minute-press").is_empty());
    s
}

const TIMER: &str = "Make a page with a tea timer";

/// It was pressed while somebody was on the way who then did not come.
fn takes_an_idea(s: &mut Screen) {
    crate::fresh::ideas::takes(&mut s.window.nova, TIMER);
    s.run(400.0);
}

fn begins_with(s: &Screen) -> Option<&str> {
    s.window.nova.desk.begins_with(0)
}

/// It went to the first of the list, whoever that was, and that one was the usual one from then on.
#[test]
fn an_idea_waits_for_somebody_who_can_do_it() {
    let mut s = nobody();
    takes_an_idea(&mut s);
    assert_eq!(minute(&s)[0], PLANS[0], "{}", s.text());
    assert!(!s.log().contains(TIMER));
    assert_eq!(begins_with(&s), None, "who cannot answer is nobody's usual one");
    s.press("#could-codex");
    s.until("it says that it waits", |s| s.says(".box .agents-come") == "Sends when Codex is ready");
    let folder = s.folder().to_owned();
    agents(&folder, &codex(true));
    s.window.window_focus(true);
    s.until("it goes", |s| s.says(".said").starts_with(TIMER));
    s.run(1000.0);
    assert_eq!(s.all(".said").len(), 1, "once");
}

/// One presses the idea here, and the plan in the next tab.
#[test]
fn an_idea_goes_from_the_tab_in_which_it_was_pressed() {
    let mut s = nobody();
    takes_an_idea(&mut s);
    let first = s.window.nova.desk.tab().unwrap().id;
    s.press("#new-tab");
    s.run(400.0);
    let second = s.window.nova.here().unwrap();
    assert!(!s.log().contains(TIMER));
    assert_ne!(s.window.nova.desk.tab().unwrap().id, first, "one with words in it is not empty");
    s.press("#could-codex");
    s.run(400.0);
    let folder = s.folder().to_owned();
    agents(&folder, &codex(true));
    s.window.window_focus(true);
    s.until("a session", |s| s.log().contains(TIMER));
    s.run(1000.0);
    assert_eq!(s.window.nova.desk.front(), nova_desk::View::New(second), "this one is as it was");
    assert!(s.window.nova.desk.paper(second).text.is_empty());
    s.window.nova.act(|d| d.go_tab(first));
    s.run(400.0);
    assert!(s.says(".said").starts_with(TIMER), "{}", s.text());
}

/// Another one could answer, but the one that the person chose is signed out. It waits for that one, and says so.
#[test]
fn an_idea_does_not_go_to_one_that_is_signed_out() {
    let mut s = Screen::with(|data| agents(data, &codex(false)));
    s.until("somebody can answer", |s| s.all(".idea").len() == 4);
    s.window.nova.act(|d| d.begin_with(0, "codex"));
    s.run(300.0);
    s.press("#idea-1");
    s.run(600.0);
    assert!(!s.log().contains(TIMER));
    assert_eq!(s.says(".cannot-says"), "Codex isn't signed in");
    assert_eq!(s.says(".box .agents-come"), "Sends when Codex is ready");
    let folder = s.folder().to_owned();
    agents(&folder, &codex(true));
    s.window.window_focus(true);
    s.until("it goes", |s| s.says(".said").starts_with(TIMER));
}

/// "You can put Escape in the one at a time." Whoever leaves has the box, and what leads back stands over it.
#[test]
fn escape_leaves_the_first_questions_at_any_moment() {
    use stencil_ui::Key;
    for all in [json!([{"name": "codex", "label": "Codex"}]), codex(false), omp(Some("19.9.0"), &[])] {
        let mut s = waits_for_the_question(Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            agents(data, &all);
        }));
        assert_eq!(s.says(".minute-later"), "LaterEsc");
        s.key(Key::Escape, Default::default());
        s.run(400.0);
        assert!(s.all(".minute").is_empty(), "{}", s.text());
        assert!(s.rect(s.one(".box"))[3] > 20.0, "the box is there");
        assert!(!s.all(".cannot-press").is_empty(), "{}", s.text());
        // A new tab does not begin with it again, nor does the next start.
        s.types("say One");
        s.press("#new-tab");
        s.run(400.0);
        assert!(s.all(".minute").is_empty());
        let file = s.window.nova.data.join("window/taste");
        s.until("it is written down", |_| std::fs::read_to_string(&file).unwrap_or_default().contains("start"));
        let mut s = s.again();
        s.until("why nobody answers", |s| !s.all(".cannot-press").is_empty());
        assert!(s.all(".minute").is_empty());
        assert_eq!(s.all("#settings .step-mark").len(), 1, "what is open stands in the settings");
    }
}

/// What one writes then asks for the plan, and waits for the answer.
#[test]
fn who_left_is_asked_again_when_something_is_to_go() {
    let mut s = nobody();
    s.key(stencil_ui::Key::Escape, Default::default());
    s.run(400.0);
    assert_eq!(
        (s.says(".cannot-says"), s.says(".cannot-press")),
        ("No agents on this computer yet".into(), "Choose agent".into())
    );
    s.press(".cannot-press");
    s.run(400.0);
    assert_eq!(minute(&s)[0], PLANS[0]);
    s.key(stencil_ui::Key::Escape, Default::default());
    s.run(400.0);
    s.press(".pane.on .box");
    s.types("say One");
    s.for_an_agent();
    s.key(stencil_ui::Key::Enter, Default::default());
    s.run(400.0);
    assert_eq!(minute(&s)[0], PLANS[0], "{}", s.text());
    s.press("#could-codex");
    let folder = s.folder().to_owned();
    agents(&folder, &codex(true));
    s.window.window_focus(true);
    s.until("the first answer, without another press", |s| s.says(".answer").contains("One"));
}

/// With Chrome and Edge, an installer that has an end, and nobody here. Gives the file that ends it.
fn while_it_downloads() -> (Screen, std::path::PathBuf) {
    while_one_downloads("codex", "Codex")
}

fn while_one_downloads(agent: &str, label: &str) -> (Screen, std::path::PathBuf) {
    use crate::pages::set_up_tests::{at_home, browser};
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    // An installer is pretended once for a whole program.
    static PLACE: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let go = PLACE.get_or_init(|| tempfile::tempdir().unwrap()).path().join("go");
    _ = std::fs::remove_file(&go);
    let mut s = without(agent, label);
    nova_desk::known::pretend(&format!("until [ -f '{}' ]; do sleep 0.1; done; cat '{}'", go.display(), go.display()));
    at_home(&mut s, |home| {
        browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]);
        browser(home, "Edge", &["Default"], &["https://work.example/"], &[]);
    });
    s.run(3000.0);
    s.press(&format!("#could-{agent}"));
    s.run(400.0);
    assert_eq!(s.says(".minute .fresh-asks"), "Import your bookmarks and browsing history?", "{}", s.text());
    (s, go)
}

/// The last words of the installer, whole at once.
fn ends(go: &Path, says: &str) {
    std::fs::write(go.with_extension("new"), says).unwrap();
    std::fs::rename(go.with_extension("new"), go).unwrap();
}

/// Its installer is through and nobody is signed in. Whatever Nova would do then, it has done.
fn is_through(s: &mut Screen, go: &Path) {
    is_through_as(s, go, &codex(false), |s| is_here(s, "codex"));
}

fn is_through_as(s: &mut Screen, go: &Path, now: &Value, seen: impl Fn(&Screen) -> bool) {
    agents(s.folder(), now);
    std::fs::write(go, "").unwrap();
    s.jump(super::AGAIN);
    s.until("it is seen", seen);
    let through = |s: &Screen| {
        let mut all = s.window.nova.desk.things().filter(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
        all.all(|it| it.settled || crate::terminal::rests(&s.window.nova, it.id))
    };
    s.until("its installer is through", through);
    s.jump(20.0);
    s.run(500.0);
}

#[test]
fn opencode_that_came_without_a_model_says_so_under_the_question() {
    for signed_in in [Value::Null, json!(true)] {
        let (mut s, go) = while_one_downloads("opencode", "OpenCode");
        let now = json!([{"name": "opencode", "label": "OpenCode", "version": "2.7.0", "signed_in": signed_in,
            "catalog_failed": true, "sign_in": "echo Welcome", "models": []}]);
        let seen = |s: &Screen| {
            let all = s.window.nova.desk.agents_at(0).unwrap_or_default();
            all.iter().any(|it| it.name == "opencode" && it.catalog_failed)
        };
        is_through_as(&mut s, &go, &now, seen);
        assert_eq!(s.says(".minute .fresh-asks"), "Import your bookmarks and browsing history?");
        let line = (s.says(".minute-line .minute-line-says"), s.says("#minute-signs"));
        if signed_in.is_null() {
            assert_eq!(line, ("OpenCode has no models yet".into(), "Sign in".into()));
            s.press("#minute-signs");
            s.until("its sign-in", |s| typed(s).contains("echo Welcome"));
        } else {
            assert_eq!(line, ("OpenCode couldn't load models".into(), "Try again".into()));
            let free = json!([{"name": "opencode", "label": "OpenCode", "version": "2.7.0", "signed_in": true,
                "says_who": true, "models": ["opencode/free"]}]);
            agents(s.folder(), &free);
            s.press("#minute-signs");
            s.until("it is ready", |s| s.says(".minute-line .minute-line-says") == "OpenCode");
        }
    }
}

/// The next question comes while the agent does, and nothing takes it away from who reads it. The sign-in waits for the
/// answer, and one can have it at once.
#[test]
fn a_question_stays_until_it_is_answered_and_the_sign_in_opens_after_it() {
    let marked = crate::pages::set_up_tests::marked;
    let (mut s, go) = while_it_downloads();
    assert_eq!(s.each(".minute-row"), ["Import both1", "Only Chrome2", "Only Edge3", "Not now4"]);
    assert_eq!(s.says(".minute-line .minute-line-says"), "Installing Codex");
    is_through(&mut s, &go);
    assert_eq!(s.says(".minute .fresh-asks"), "Import your bookmarks and browsing history?");
    assert!(!typed(&s).contains("echo Welcome"), "it waits for the answer");
    assert_eq!((s.says(".minute-line .minute-line-says"), s.says("#minute-signs")), ("Codex".into(), "Sign in".into()));
    s.key(stencil_ui::Key::Enter, Default::default());
    s.until("the sign-in opens by itself", |s| typed(s).contains("echo Welcome"));
    assert_eq!(minute(&s)[0], "Sign in to Codex in your browser");
    s.until("they came", |s| marked(s, "https://bread.example/") && marked(s, "https://work.example/"));
}

#[test]
fn who_wants_the_sign_in_at_once_has_it_under_the_question() {
    let marked = crate::pages::set_up_tests::marked;
    let (mut s, go) = while_it_downloads();
    is_through(&mut s, &go);
    s.press("#minute-signs");
    s.until("the sign-in", |s| typed(s).contains("echo Welcome"));
    assert_eq!(s.says(".minute .fresh-asks"), "Import your bookmarks and browsing history?");
    let folder = s.folder().to_owned();
    agents(&folder, &codex(true));
    s.window.window_focus(true);
    s.until("who is in has a tick", |s| !s.all(".minute-line .minute-tick").is_empty());
    s.run(500.0);
    assert_eq!(s.says(".minute .fresh-asks"), "Import your bookmarks and browsing history?", "also now");
    s.key(stencil_ui::Key::Char('2'), Default::default());
    s.until("the box", |s| s.all(".minute").is_empty());
    s.until("it came", |s| marked(s, "https://bread.example/"));
    assert!(!marked(&s, "https://work.example/"), "only that one");
}

/// Not now puts that one off. Later puts nothing off, and after it nothing opens by itself.
#[test]
fn not_now_goes_on_and_later_leaves() {
    let (mut s, go) = while_it_downloads();
    s.key(stencil_ui::Key::Char('4'), Default::default());
    s.run(400.0);
    assert_eq!(minute(&s)[0], "Installing Codex");
    assert_eq!(s.all(".idea").len(), 4, "the last question");
    is_through(&mut s, &go);
    s.until("the sign-in opens by itself", |s| typed(s).contains("echo Welcome"));

    let (mut s, go) = while_it_downloads();
    s.key(stencil_ui::Key::Escape, Default::default());
    s.run(400.0);
    assert_eq!(minute(&s)[0], "Installing Codex");
    is_through(&mut s, &go);
    assert!(!typed(&s).contains("echo Welcome"), "after it nothing opens by itself");
    assert_eq!((s.says(".cannot-says"), s.says(".cannot-press")), ("Codex isn't signed in".into(), "Sign in".into()));
    s.press("#settings");
    s.run(400.0);
    let all = s.each(".card-title");
    assert!(all.contains(&"Bookmarks and history".into()), "{all:?}");
    s.window.nova.shut();
    s.run(400.0);
    s.press(".cannot-press");
    s.until("one press, and it is there", |s| typed(s).contains("echo Welcome"));
}

/// Nothing came of it: that stands under the question, and becomes the question after the answer.
#[test]
fn what_went_wrong_waits_under_the_question_too() {
    let (mut s, go) = while_it_downloads();
    ends(&go, "curl: (6) Could not resolve host: maker.example\n");
    s.until("why", |s| s.says(".minute-line .minute-line-says") == "You're offline");
    assert_eq!(s.says("#minute-signs"), "Try again");
    assert_eq!(s.says(".minute .fresh-asks"), "Import your bookmarks and browsing history?");
    s.key(stencil_ui::Key::Char('4'), Default::default());
    s.run(400.0);
    assert_eq!(minute(&s)[0], "Couldn't install Codex");
}
