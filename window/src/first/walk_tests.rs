//! A stranger on a computer that has nothing walks from the first window to the first answer, with made-up installers. Each
//! way that it can go wrong says in one sentence what to do next, with one button.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use stencil_ui::Key;

use crate::terminal::tests::{SH, SHELL};
use crate::tests::Screen;

const SIX: [(&str, &str); 6] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("antigravity", "Antigravity"),
    ("grok", "Grok Build"),
    ("devin", "Devin"),
    ("omp", "OMP"),
];

/// What the installers and sign-ins of makers print when that happens. None of them is run here.
const INSTALLS: [(&str, &str); 9] = [
    ("no internet", "echo 'curl: (6) Could not resolve host: example.test'"),
    ("the page is down", "echo 'curl: (22) The requested URL returned error: 503'"),
    ("a company looks into it", "echo 'curl: (60) SSL certificate problem: unable to get local issuer certificate'"),
    ("not in this country", "echo \"bash: line 1: syntax error near unexpected token \\`<'\""),
    ("no git", "echo 'Error: git is required but was not found. Install git and try again.'"),
    ("the tools of Apple", "echo 'xcode-select: note: No developer tools were found, requesting install.'"),
    ("the folder is not theirs", "echo 'mkdir: /usr/local/bin/x: Permission denied'"),
    ("the disk is full", "echo 'tar: write error: No space left on device'"),
    ("it says nothing", "true"),
];
const SIGN_INS: [(&str, &str); 4] = [
    ("left half way", "true"),
    ("said no", "echo 'Login cancelled.'"),
    ("no plan", "echo 'Error: This account has no plan that includes it.'"),
    ("no internet", "echo 'Error: getaddrinfo ENOTFOUND example.test'"),
];

struct Place(tempfile::TempDir);

impl Place {
    /// Its installers and sign-ins do from now on what stands in these two files.
    fn new() -> Self {
        SHELL.set(SH);
        let it = Self(tempfile::tempdir().unwrap());
        nova_desk::known::pretend(&format!("sh '{}' {{agent}}", it.file("installs").display()));
        it.does("installs", "true");
        it.does("signs", "true");
        it
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn does(&self, what: &str, line: &str) {
        std::fs::write(self.file(what), format!("{line}\n")).unwrap();
    }

    fn one(&self, agent: &str, version: Option<&str>, signed_in: Option<bool>) -> Value {
        let label = SIX.iter().find(|it| it.0 == agent).map_or(agent, |it| it.1);
        json!({"name": agent, "label": label, "version": version, "signed_in": signed_in, "tried": "1.0.0",
            "sign_in": format!("sh '{}' {agent}", self.file("signs").display()), "models": [format!("{label} One")]})
    }

    /// The six as they are now. `is`: this one is here, and signed in or not.
    fn write(&self, to: &Path, is: &[(&str, bool)]) {
        let one = |(agent, _): (&str, &str)| match is.iter().find(|it| it.0 == agent) {
            Some((_, signed_in)) => self.one(agent, Some("1.0.0"), Some(*signed_in)),
            None => self.one(agent, None, None),
        };
        let new = to.with_extension("new");
        std::fs::write(&new, json!(SIX.map(one)).to_string()).unwrap();
        std::fs::rename(new, to).unwrap();
    }

    fn screen(&self, is: &[(&str, bool)]) -> Screen {
        let mut s = Screen::with(|data| {
            std::fs::write(data.join("absent"), "").unwrap();
            self.write(&data.join("agents.json"), is);
        });
        s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 5));
        s.run(500.0);
        s
    }

    /// Both work: each puts there what is so after it.
    fn works(&self, s: &Screen, agent: &str) {
        let to = s.folder().join("agents.json");
        for (what, name, is) in [("installs", "here.json", false), ("signs", "in.json", true)] {
            let from = self.file(name);
            self.write(&from, &[(agent, is)]);
            self.does(what, &format!("echo 'It works on it'; sleep 0.4; cp '{}' '{}'", from.display(), to.display()));
        }
    }
}

/// All that one reads there now, a line for each thing.
fn stands(s: &mut Screen) -> String {
    let all = [".fresh-asks", ".minute-why", ".minute-press", ".minute-ways button", ".cannot-says", ".cannot-press"];
    let mut all: Vec<_> = all.iter().flat_map(|which| s.all(which)).collect();
    all.retain(|it| s.window.ui.rect(*it).raw().h > 0.0);
    all.into_iter().map(|it| s.window.ui.text_content(it)).collect::<Vec<_>>().join(" / ")
}

fn shows(s: &mut Screen, name: &str) {
    s.shots(&format!("start-{name}"), &[(480.0, 800.0), (1440.0, 900.0)], 400.0);
}

fn fails(s: &mut Screen) {
    for _ in 0..200 {
        if !s.all(".minute-why").is_empty() {
            return s.run(300.0);
        }
        s.jump(1.0);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn keeps(name: &str, told: &str) {
    eprintln!("{told}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        std::fs::write(Path::new(&folder).join(name), told).unwrap();
    }
}

#[test]
#[ignore = "a walk with pictures"]
fn walk_of_a_stranger_with_each_of_the_six() {
    let place = Place::new();
    let mut told = String::new();
    for (agent, label) in SIX {
        let mut s = place.screen(&[]);
        if agent == "claude" {
            shows(&mut s, "1-nothing");
        }
        place.works(&s, agent);
        let began = (std::time::Instant::now(), s.now);
        s.press(&format!("#could-{agent}"));
        s.run(200.0);
        told += &format!("{label}: 1 press / {}\n", stands(&mut s));
        let (mut presses, mut last) = (1, String::new());
        for _ in 0..400 {
            if s.all(".minute").is_empty() {
                break;
            }
            let now = stands(&mut s);
            if now != last {
                told += &format!("    {:.1} s  {now}\n", (s.now - began.1) / 1000.0);
                if agent == "claude" || agent == "omp" {
                    shows(&mut s, &format!("2-{agent}-{}", now.split(' ').next().unwrap_or_default().to_lowercase()));
                    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
                }
                last = now;
            }
            for press in [".minute-press", "#uses-openai-codex"] {
                if !s.all(press).is_empty() {
                    s.press(press);
                    presses += 1;
                }
            }
            s.run(100.0);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let ready = s.says(".now-ready");
        let there = s.all(".term").len();
        s.run(400.0);
        let focus = s.window.ui.focused().is_some_and(|it| s.window.ui.closest(it, ".box").is_some());
        let took = began.0.elapsed().as_secs_f64();
        told += &format!(
            "    {:.1} s on the clock of Nova, {took:.1} s in all: {ready:?}, {presses} presses, {there} terminals, the keyboard is in the box: {focus}\n",
            (s.now - began.1) / 1000.0
        );
        if s.all(".minute").is_empty() {
            s.say("say Hello");
            s.until("the first answer", |s| s.says(".row-answer").contains("Hello"));
            told += "    the first message without a project is answered\n";
            if agent == "claude" {
                shows(&mut s, "3-first-answer");
            }
        }
    }
    keeps("walk-six.txt", &told);
}

#[test]
#[ignore = "a walk with pictures"]
fn walk_of_all_that_can_go_wrong_before_the_first_answer() {
    let place = Place::new();
    let mut told = String::new();
    for (n, (what, line)) in INSTALLS.into_iter().enumerate() {
        place.does("installs", line);
        let mut s = place.screen(&[]);
        s.press("#could-claude");
        fails(&mut s);
        told += &format!("install, {what}: {}\n", stands(&mut s));
        shows(&mut s, &format!("4-install-{n}"));
    }
    // It asks for the password of the computer, and waits.
    place.does("installs", "printf 'Password:'; read it");
    let mut s = place.screen(&[]);
    s.press("#could-claude");
    s.until("it asks", |s| !s.all(".term").is_empty());
    for _ in 0..80 {
        s.jump(0.5);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    told += &format!(
        "install, a password: {} / its terminal is seen: {}\n",
        stands(&mut s),
        s.all(".pane.install-output").is_empty()
    );
    shows(&mut s, "4-install-password");
    for (n, (what, line)) in SIGN_INS.into_iter().enumerate() {
        place.does("signs", line);
        let mut s = place.screen(&[("codex", false)]);
        s.press(".minute-press");
        fails(&mut s);
        told += &format!("sign-in, {what}: {}\n", stands(&mut s));
        shows(&mut s, &format!("5-sign-in-{n}"));
    }
    // The browser was closed, and its program waits on.
    place.does("signs", "echo 'If your browser did not open: https://example.test/login?code=1'; sleep 600");
    let mut s = place.screen(&[("codex", false)]);
    s.press(".minute-press");
    for _ in 0..60 {
        s.jump(2.0);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    told += &format!("sign-in, two minutes and nothing: {}\n", stands(&mut s));
    shows(&mut s, "5-sign-in-waits");
    keeps("walk-wrong.txt", &told);
}

#[test]
#[ignore = "a walk with pictures"]
fn walk_of_those_who_have_an_agent_already() {
    let place = Place::new();
    let mut told = String::new();
    for (n, is) in [
        &[("claude", true)][..],
        &[("codex", true), ("grok", true)],
        &[("claude", true), ("codex", true), ("omp", true)],
        &[("claude", false), ("codex", true)],
        &[("claude", false), ("codex", false)],
        &SIX.map(|it| (it.0, true)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut s = place.screen(is);
        s.run(1000.0);
        told +=
            &format!("{is:?}: {:?} / {} / model {:?}\n", s.says(".now-ready"), stands(&mut s), s.says(".box .model"));
        shows(&mut s, &format!("6-there-{n}"));
    }
    // Too old for Nova.
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), json!([place.one("claude", Some("0.1.0"), Some(true))]).to_string())
            .unwrap();
    });
    s.run(2000.0);
    told += &format!("too old: {:?} / {} / model {:?}\n", s.says(".now-ready"), stands(&mut s), s.says(".box .model"));
    shows(&mut s, "6-too-old");
    // It is signed in, and the account has no plan: only the first message tells.
    let mut s = place.screen(&[("claude", true)]);
    s.say("fail Your account does not have access to Claude Code. Subscribe at https://example.test/upgrade.");
    s.run(1500.0);
    std::thread::sleep(std::time::Duration::from_millis(500));
    s.run(500.0);
    told += &format!("no plan: {}\n", s.says(".pane.on .talk-scroll").replace('\n', " / "));
    shows(&mut s, "6-no-plan");
    // Something else.
    let mut s = place.screen(&[]);
    s.press(".minute-else");
    s.until("the list of agents", |s| !s.all(".plugs").is_empty());
    s.run(500.0);
    told += &format!("something else: {}\n", s.says(".plugs").replace('\n', " / "));
    shows(&mut s, "7-something-else");
    s.key(Key::Escape, Default::default());
    keeps("walk-there.txt", &told);
}
