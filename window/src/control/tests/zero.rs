//! From nothing to a mailbox, GitHub and services: how many presses that takes, what one has to write, and where one is left
//! alone. It presses only what stands there, and writes down each press itself.

use std::net::TcpListener;

use super::super::orchard;
use super::*;

/// One way from an empty Connections to something that works.
struct Walk {
    s: Screen,
    name: &'static str,
    told: Vec<String>,
    presses: usize,
}

impl Walk {
    fn new(name: &'static str, s: Screen) -> Self {
        let mut it = Self { s, name, told: vec![], presses: 0 };
        it.s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        it.s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        it.press("#connections");
        it.s.until("the services", |s| !s.all("#shop-add").is_empty());
        it.sees("begins");
        it
    }

    fn press(&mut self, what: &str) {
        let node = self.s.one(what);
        self.s.window.ui.scroll_into_view(node, stencil_ui::ScrollBlock::Nearest);
        self.s.run(200.0);
        let says = self.s.says(what);
        self.s.press(what);
        self.presses += 1;
        self.told.push(format!("press {}: {what} \"{says}\"", self.presses));
    }

    /// To what one could add, which is one press more.
    fn every(&mut self) {
        if self.s.all("#open-add").is_empty() {
            self.s.home();
            self.press("#shop-add");
        }
    }

    fn types(&mut self, words: &str, what: &str) {
        self.s.types(words);
        key(&mut self.s, Key::Enter);
        self.told.push(format!("writes {what}, Enter"));
    }

    fn tells(&mut self, words: impl Into<String>) {
        self.told.push(words.into());
    }

    fn sees(&mut self, moment: &str) {
        self.s.shots(&format!("zero-{}-{moment}", self.name), &[(1440.0, 900.0)], 500.0);
    }

    /// Whether that comes, for somebody who waits for it.
    fn comes(&mut self, so: impl Fn(&Screen) -> bool) -> bool {
        for _ in 0..150 {
            if so(&self.s) {
                return true;
            }
            self.s.jump(1.0);
            self.s.run(50.0);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        false
    }

    fn ends(mut self) {
        self.sees("works");
        self.told.push(format!("works after {} presses", self.presses));
        let told = format!("{}\n{}\n", self.name, self.told.join("\n"));
        println!("{told}");
        if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
            std::fs::write(Path::new(&folder).join(format!("zero-{}.txt", self.name)), told).unwrap();
        }
    }
}

#[test]
#[ignore = "a walk to count and to look at"]
fn walk_from_nothing_to_a_mailbox() {
    use nova_pages::{Making, News, Secret};
    const PRINTER: &str = "From: The printer <p@example.com>\nSubject: Is the paper 300 g?\nMessage-ID: <1@example.com>\n\nWe print at noon.\n";
    let post = PostOffice::open("abcdefghijklmnop", &[PRINTER]).unwrap();
    let mut w = Walk::new("mailbox", Screen::new());
    super::super::links(&mut w.s.window.nova, |page, _| {
        page.connected.adds.pretend = Some((post.imap.clone(), post.smtp.clone()))
    });
    w.every();
    w.press("#connect-gmail");
    w.s.run(200.0);
    let page = crate::pages::tests::has_page(&mut w.s, nova_desk::adds::GOOGLE);
    w.sees("page");
    w.tells("signs in at Google and makes the password there");
    crate::pages::tests::says_of(&mut w.s, page, News::Makes(Some(Making::Made)));
    crate::pages::tests::gives(&mut w.s, Secret::new("abcdefghijklmnop".into()));
    w.press("#makes-use");
    w.types("me@gmail.com", "the address");
    w.s.until("the letter", |s| s.says(".centre").contains("Is the paper 300 g?"));
    w.ends();
}

fn to_github(name: &'static str, installs: Option<&str>) {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut w = Walk::new(name, Screen::new());
    let folder = w.s.folder().to_owned();
    let (part, file) = (folder.join("gh.new"), folder.join("gh.json"));
    std::fs::write(&part, json!({"does": "well", "data": {}}).to_string()).unwrap();
    let brings = format!("mv '{}' '{}' && echo {{agent}} is here", part.display(), file.display());
    nova_desk::known::pretend(installs.map_or("", |_| &brings));
    w.every();
    w.press("#connect");
    w.s.types("github");
    w.tells("writes \"github\"");
    w.press("#connect-go");
    w.s.run(400.0);
    w.sees("pressed");
    if !w.comes(|s| s.folder().join("gh.json").is_file()) {
        w.tells(format!("is left with a page to install gh by hand: {}", w.s.text().contains("come back")));
        tells(&folder, "gh.json", &json!({"does": "out", "data": {}}));
        w.press("#settings");
        w.press("#to-connections");
        let row = w.comes(|s| hears(s, "GitHub, not signed in, needs you"));
        w.sees("back");
        w.tells(format!("the row sees by itself that gh has come: {row}"));
        if !row {
            // The person has to look for it once more.
            w.every();
            w.press("#connect");
            w.s.types("github");
            w.tells("writes \"github\"");
            w.press("#connect-go");
        } else {
            let act = w.s.act_of("#github");
            w.press(&act);
        }
        w.s.run(300.0);
        w.tells(format!("in the terminal: {:?}", crate::terminal::tests::first(&w.s).last()));
        w.sees("terminal");
        tells(&folder, "gh.json", &json!({"does": "well", "data": {}}));
    }
    w.comes(|s| s.all(".term").is_empty());
    connected(&mut w.s);
    let works = w.comes(|s| rows(s).iter().any(|it| it.starts_with("GitHub, ") && !it.contains("needs you")));
    assert!(works, "{:?}", rows(&w.s));
    w.ends();
}

#[test]
#[ignore = "a walk to count and to look at"]
fn walk_from_nothing_to_github_where_homebrew_is() {
    to_github("github", Some("brew"));
}

#[test]
#[ignore = "a walk to count and to look at"]
fn walk_from_nothing_to_github_without_homebrew() {
    to_github("github-alone", None);
}

#[test]
#[ignore = "a walk to count and to look at"]
fn walk_from_nothing_to_a_service_that_signs_in() {
    let site = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    let mut w = Walk::new("browser", Screen::new());
    w.every();
    w.press("#connect-linear");
    w.press("#yes");
    w.s.until("the browser", |s| s.window.nova.went.len() == 1);
    w.sees("pressed");
    w.tells("presses Allow in the browser");
    allow(&w.s.window.nova.went[0]);
    w.s.until("it works", |s| {
        rows(s).iter().any(|it| it.contains("for all agents, updates in the Inbox") || it.contains("1 tool"))
    });
    w.ends();
}

/// It lets in whoever has the key, and has no page to sign in at.
pub fn wants_a_key() -> String {
    wants_a_key_after(|| ())
}

/// `looks`: somebody looks there for a page to sign in at.
fn wants_a_key_after(looks: impl Fn() + Send + Sync + 'static) -> String {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let link = format!("http://{}/mcp", door.local_addr().unwrap());
    orchard::serve(door, move |path, bearer, body| {
        let says = |status, it: Value| Some((status, String::new(), it.to_string()));
        if path != "/mcp" {
            looks();
            return says(404, Value::Null);
        }
        if bearer != "Bearer good-key" {
            return says(401, Value::Null);
        }
        let asked: Value = serde_json::from_slice(body).ok()?;
        let result = match asked["method"].as_str()? {
            "initialize" => {
                json!({"protocolVersion": asked["params"]["protocolVersion"], "capabilities": {"tools": {}}})
            }
            "tools/list" => json!({"tools": [{"name": "count", "description": "Count the apples",
                "inputSchema": {"type": "object"}, "annotations": {"readOnlyHint": true}}]}),
            _ => return says(202, Value::Null),
        };
        says(200, json!({"jsonrpc": "2.0", "id": asked["id"], "result": result}))
    });
    link
}

#[test]
#[ignore = "a walk to count and to look at"]
fn walk_from_nothing_to_a_service_with_a_key() {
    let link = wants_a_key();
    let mut w = Walk::new("key", Screen::new());
    w.every();
    w.press("#connect");
    w.types(&link, "its link");
    w.s.until("something is missing", |s| rows(s).iter().any(|it| it.starts_with("127") && it.ends_with("needs you")));
    let says = rows(&w.s).into_iter().find(|it| it.starts_with("127")).unwrap();
    w.tells(format!("its row: {says}"));
    w.sees("wants");
    let act = w.s.act_of("[id^=\"server-\"]");
    w.press(&act);
    w.s.run(1_500.0);
    w.sees("pressed");
    if w.s.all("#yes-field[type=\"password\"]").is_empty() {
        w.tells(format!("the button gave the same again: {}", rows(&w.s).contains(&says)));
        w.every();
        w.press("#connect");
        let whole = json!({"mcpServers": {"orchard": {"url": link, "headers": {"Authorization": "Bearer good-key"}}}});
        w.types(&whole.to_string(), "a config in JSON with the key in its head");
        if !w.s.all("#yes").is_empty() {
            w.press("#yes");
        }
    } else {
        w.types("good-key", "the key");
    }
    let works = w.comes(|s| {
        rows(s).iter().any(|it| it.contains("for all agents, updates in the Inbox") || it.contains("1 tool"))
    });
    assert!(works, "{:?}", rows(&w.s));
    let wrong = rows(&w.s).iter().filter(|it| it.ends_with("needs you")).count();
    w.tells(format!("rows that still say something is wrong: {wrong}"));
    w.ends();
}

/// Its row said "Sign in", where nothing was to sign in to, and the button gave the same words again for ever.
#[test]
fn a_service_that_takes_a_key_asks_for_it_when_only_its_link_was_pasted() {
    let link = wants_a_key();
    let mut s = Screen::new();
    connected(&mut s);
    connects(&mut s, &link);
    let does = "[id^=\"need-server-\"] [data-does=\"does\"]";
    s.until("what it needs", |s| rows(s).iter().any(|it| it.contains("Add an API key")));
    assert_eq!(s.says(does), "Add key");
    s.press(does);
    s.run(300.0);
    for (words, works) in [("bad-key", false), ("good-key", true)] {
        s.types(words);
        assert_eq!(s.all("#yes-field[type=\"password\"]").len(), 1, "nobody reads it from the screen");
        key(&mut s, Key::Enter);
        s.until(words, |s| {
            rows(s).iter().any(|it| it.contains(if works { "1 tool for all agents" } else { "wasn't accepted" }))
        });
        if !works {
            // The popup says it, too, and has the keyboard in an empty field.
            s.until("it asks again", |s| s.says(".yes-line").contains("wasn't accepted"));
            s.run(64.0);
            assert_eq!((s.typed("#yes-field"), s.window.ui.focused()), ("", Some(s.one("#yes-field"))));
        }
    }
    assert_eq!(s.window.nova.desk.servers().len(), 1, "it is the same one, and not a second");
}

/// A key goes the one way that everything goes: one question in the middle, with one button that ends it.
#[test]
fn a_key_is_written_in_the_one_popup() {
    let link = wants_a_key();
    let mut s = Screen::new();
    connected(&mut s);
    connects(&mut s, &link);
    s.until("what it needs", |s| rows(s).iter().any(|it| it.contains("Add an API key")));
    s.run(100.0);
    assert_eq!(s.window.nova.note(), None, "its row says it");
    let does = "[id^=\"need-server-\"] [data-does=\"does\"]";
    s.press(does);
    s.run(400.0);
    s.still("key-field");
    let off = |s: &Screen| s.all("#yes[disabled]").len();
    assert_eq!((s.says("#yes"), off(&s)), ("Connect".into(), 1));
    s.types("good-key");
    s.run(200.0);
    s.still("key-typed");
    assert_eq!(off(&s), 0);
    s.press("#yes");
    s.until("it works", |s| rows(s).iter().any(|it| it.contains("1 tool for all agents")));
    s.until("the tick", |s| s.says(".yes-done") == "Done");
    s.run(1_500.0);
    assert!(s.all("#yes-field").is_empty() && s.all(does).is_empty());
}

/// No browser was open yet, and one was sent there to press Allow.
#[test]
fn allow_is_asked_for_only_once_there_is_a_page_for_it() {
    let (go, held) = std::sync::mpsc::channel::<()>();
    let held = std::sync::Mutex::new(held);
    // Until it is let go nobody hears whether there is a page.
    let link = wants_a_key_after(move || _ = held.lock().unwrap().recv());
    let mut s = Screen::new();
    connected(&mut s);
    connects(&mut s, &link);
    s.until("somebody looks", |s| {
        s.window.nova.desk.servers().iter().any(|it| it.login == Some(nova_model::servers::Login::Waiting))
    });
    s.run(100.0);
    s.still("looks-for-sign-in");
    assert!(rows(&s)[0].contains("Getting the sign-in page"), "{:?}", rows(&s));
    drop(go);
    s.until("what it needs", |s| rows(s)[0].contains("Add an API key"));
}

/// A Mac that has a lot to do: the engine asks for GitHub, and has no answer yet.
#[test]
fn of_github_nothing_is_said_before_it_is_known() {
    let mut s = Screen::with(|data| tells(data, "gh.json", &json!({"does": "hangs", "data": {}})));
    connected(&mut s);
    s.every();
    s.press("#connect");
    s.types("github");
    s.run(200.0);
    let row = nova_desk::connected::Row::GitHub;
    assert!(nova_desk::connected::asked(&s.window.nova.desk, row).is_none(), "nobody knows");
    assert!(!s.text().contains("GitHub is connected already"), "{}", s.text());
    assert!(s.text().contains("Checking GitHub"), "{}", s.text());
}

/// One stood before an empty tab called "mv gh.new" and did not see that anything happened.
#[test]
fn github_comes_behind_the_list_and_its_terminal_only_when_one_has_to_sign_in() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = Screen::new();
    let folder = s.folder().to_owned();
    let file = |name: &str| folder.join(name).display().to_string();
    tells(&folder, "gh.out", &json!({"does": "out", "data": {}}));
    // It takes its time, then its sign-in waits for the person.
    let waits = |name: &str| format!("until [ -f '{}' ]; do sleep 0.05; done", file(name));
    let brings = format!(
        "{}; mv '{}' '{}'; echo Press Enter; {}",
        waits("go"),
        file("gh.out"),
        file("gh.json"),
        waits("signed")
    );
    nova_desk::known::pretend(&brings);
    connected(&mut s);
    s.every();
    s.press("#connect");
    s.types("github");
    s.until("it is known not to be here", |s| !s.all("#connect-go").is_empty());
    s.press("#connect-go");
    s.run(600.0);
    s.still("github-installing");
    assert!(!s.all(".shop").is_empty(), "one stays where one is");
    assert!(hears(&s, "GitHub, Installing"), "{:?}", rows(&s));
    assert!(s.all("#connect-go").is_empty(), "it is not offered a second time");
    std::fs::write(folder.join("go"), "").unwrap();
    let looks = |s: &mut Screen, what: &str, so: &dyn Fn(&Screen) -> bool| {
        for _ in 0..200 {
            if so(s) {
                return;
            }
            s.jump(5.0);
            s.run(100.0);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("never: {what}\n{}", s.text());
    };
    looks(&mut s, "its terminal", &|s| s.all(".shop").is_empty() && !s.all(".term").is_empty());
    s.run(600.0);
    s.still("github-terminal");
    assert_eq!(
        s.window.nova.desk.front().thing().and_then(|it| Some(s.window.nova.desk.thing(it)?.name.clone())).as_deref(),
        Some("GitHub")
    );
    connected(&mut s);
    s.run(300.0);
    // Whoever opens the list has it looked at once more, and until that is over it says so.
    s.until("it was looked at", |s| hears(s, "GitHub, Sign in using the terminal"));
    s.still("github-signs-in");
    tells(&folder, "gh.json", &json!({"does": "well", "data": {}}));
    std::fs::write(folder.join("signed"), "").unwrap();
    looks(&mut s, "its tick", &|s| hears(s, "GitHub, Code and reviews") && s.all(".term").is_empty());
    assert!(!s.all(".shop").is_empty(), "the page stays when the terminal goes");
}

/// None of the six is here. What each row says, and what its button does.
#[test]
#[ignore = "a walk to count and to look at"]
fn walk_from_nothing_to_the_six() {
    let one = |name: &str, label: &str| json!({"name": name, "label": label});
    let six = json!([
        one("claude", "Claude Code"),
        one("codex", "Codex"),
        one("antigravity", "Antigravity"),
        one("grok", "Grok Build"),
        one("omp", "OMP"),
        one("devin", "Devin")
    ]);
    let s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        tells(data, "agents.json", &six);
    });
    let mut w = Walk::new("six", s);
    w.s.until("they were looked for", |s| rows(s).iter().any(|it| it.starts_with("Claude Code, not installed")));
    for name in ["Claude Code", "Codex", "Antigravity", "Grok Build", "OMP", "Devin"] {
        let row = w.s.all(".row-of").into_iter().find(|it| {
            let label = w.s.window.ui.attr(*it, "aria-label").and_then(|it| Some(it.text()?.into_owned()));
            label.is_some_and(|it| it.starts_with(name))
        });
        let says = row.map_or("no row".into(), |it| w.s.window.ui.text_content(it));
        w.tells(format!("{name}: {says}"));
    }
    w.ends();
}
