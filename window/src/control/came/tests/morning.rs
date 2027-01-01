//! A morning after a free day: 120 letters, tickets, and questions of agents. `NOVA_PICTURES=<folder>`, run with `--ignored`:
//! it goes through `morning.txt` line by line, leaves a picture at each step and counts the presses.
//! `NOVA_STEPS=<file>` plays another file, without building anew.

use super::*;
use nova_mcp::pretend_post::PostOffice;
use nova_model::servers::Reach;
use std::{fmt::Write as _, fs, path::PathBuf};
use stencil_ui::{NodeId, ScrollBehavior};

const PASSWORD: &str = "abcdefghijklmnop";

/// How Gmail has it: among what is important, or in one of its other places.
#[derive(Clone, Copy, PartialEq)]
enum Sort {
    /// Somebody who writes by themselves.
    Person,
    /// A program, about something of the person.
    Machine,
    /// To many at once.
    Many(&'static str),
}

struct Letter {
    who: String,
    at: String,
    title: String,
    /// Minutes before now.
    ago: i64,
    from: Sort,
    text: String,
    /// The n-th of its conversation.
    n: usize,
    files: Vec<(&'static str, &'static str, usize)>,
}

fn letter(who: &str, title: &str, ago: i64, from: Sort, text: &str) -> Letter {
    let name = who.to_lowercase().replace(|it: char| !it.is_ascii_alphanumeric(), "");
    // Programs write from where nobody reads an answer.
    let at = if from == Sort::Machine { format!("no-reply@{name}.example.com") } else { name + "@example.com" };
    Letter { who: who.into(), at, title: title.into(), ago, from, text: text.into(), n: 0, files: vec![] }
}

impl Letter {
    /// `talk`: what its conversation is called.
    fn written(&self) -> String {
        use base64::Engine as _;
        let at = chrono::Utc::now() - chrono::Duration::minutes(self.ago);
        let key: String = self.title.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
        let key = format!("{key}.{}", self.at.split('@').next().unwrap());
        // The same words every week are a letter of their own each time.
        let key = if self.from == Sort::Person { key } else { format!("{key}.{}", self.ago) };
        let before: Vec<_> = (0..self.n).map(|it| format!("<{it}.{key}@example.com>")).collect();
        let mut it = format!(
            "From: {} <{}>\nTo: me@example.com\nSubject: {}{}\nDate: {}\nMessage-ID: <{}.{key}@example.com>\n",
            self.who,
            self.at,
            if self.n > 0 { "Re: " } else { "" },
            self.title,
            at.format("%a, %d %b %Y %H:%M:%S +0000"),
            self.n
        );
        if self.n > 0 {
            _ = writeln!(it, "References: {}", before.join(" "));
        }
        if let Sort::Many(_) = self.from {
            it += "List-Unsubscribe: <https://example.com/off>\n";
        }
        if self.files.is_empty() {
            return it + "\n" + &self.text + "\n";
        }
        it +=
            "MIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"cut\"\n\n--cut\nContent-Type: text/plain\n\n";
        it += &self.text;
        for (name, kind, size) in &self.files {
            let bytes = base64::engine::general_purpose::STANDARD.encode(vec![b' '; *size]);
            let lines: Vec<_> = bytes.as_bytes().chunks(76).map(|it| std::str::from_utf8(it).unwrap()).collect();
            _ = write!(
                it,
                "\n--cut\nContent-Type: {kind}; name=\"{name}\"\nContent-Transfer-Encoding: base64\nContent-Disposition: attachment; filename=\"{name}\"\n\n{}",
                lines.join("\n")
            );
        }
        it + "\n--cut--\n"
    }
}

const HOURS: i64 = 60;

/// 120, the oldest first, as they came between the evening before the free day and this morning.
fn all() -> Vec<Letter> {
    use Sort::{Machine, Many, Person};
    let again = |mut it: Letter, n| {
        it.n = n;
        it
    };
    let mut lease = letter(
        "Bo Ek",
        "The lease for the barn",
        19 * HOURS,
        Person,
        "Hello,\n\nhere is the lease, and the plan of the barn with the new door. The owner signed yesterday. Page two has the date, \
         and on page five stands who pays for the roof.\n\nCan you sign it before Friday?\n\nBo",
    );
    lease.files = vec![("Lease barn.pdf", "application/pdf", 184_000), ("Plan with door.png", "image/png", 92_000)];
    let mut meeting = letter(
        "Greta Lind",
        "Invitation: Spring list, Thursday at ten",
        15 * HOURS,
        Person,
        "Greta Lind invites you: Spring list, Thursday 10:00 to 10:45, in the small room.\n\nDoes ten suit you, or would eleven be \
         better?",
    );
    meeting.files = vec![("invite.ics", "text/calendar", 900)];
    let mut all = vec![
        letter("Mira Holm", "Opening day", 90 * HOURS, Person, "We would like to open the shop on 12 January."),
        again(
            letter("Mira Holm", "Opening day", 50 * HOURS, Person, "Four short pages, please. Then all is there."),
            1,
        ),
        again(
            letter(
                "Mira Holm",
                "Opening day",
                31 * HOURS,
                Person,
                "The four pages are good, thank you. The photographer comes on Monday, and the sign is painted.\n\nOne thing is open, \
                 and the printer waits for it: do we show prices on the first page, or only in the shop?\n\nMira",
            ),
            2,
        ),
        letter(
            "Dan Oduya",
            "Lunch on Friday",
            26 * HOURS,
            Person,
            "I am in town on Friday. At noon by the river? I bring the bread.",
        ),
        lease,
        letter(
            "Cleo Marsh",
            "Paper for the spring list",
            17 * HOURS,
            Person,
            "The mill has the old paper again. Is 300 g right? We print on Thursday.",
        ),
        letter(
            "Elif Kaplan",
            "Three offers for the new press",
            22 * HOURS,
            Person,
            "Hello,\n\nhere are the three offers.\n\nA: 14 200, in six weeks, two years of service.\nB: 12 900, in ten weeks, no \
             service.\nC: 15 800, in three weeks, five years of service, and they take the old one back for 900.\n\nCan you tell me \
             by Monday which one we take, and why?\n\nElif",
        ),
        meeting,
        letter(
            "Ines Prado",
            "Receipts for November",
            12 * HOURS,
            Person,
            "Good morning,\n\nfor November I miss three receipts: the train on the 4th, the hotel on the 5th and the paint. Please \
             send them until Wednesday.\n\nInes",
        ),
        letter(
            "Pavel Weiss",
            "My order has not come",
            9 * HOURS,
            Person,
            "Hello,\n\nI ordered two jars of plum jam on 18 December, number 2041, as a present. They have not come. Where are \
             they?\n\nPavel",
        ),
        letter(
            "Hugo Varga",
            "Thank you",
            29 * HOURS,
            Person,
            "The box arrived, and everybody was glad. Happy new year!",
        ),
        letter(
            "Kaya Tran",
            "Photos from the harvest",
            34 * HOURS,
            Person,
            "The best forty are in the folder. Take what you like.",
        ),
        letter(
            "Lars Moss",
            "Minutes of Tuesday",
            38 * HOURS,
            Person,
            "Three points are open, the rest is agreed. Nothing for you this time.",
        ),
        letter(
            "Harbour Bank",
            "Your sign-in code",
            33 * HOURS,
            Machine,
            "Your sign-in code is 204 118. It is good for ten minutes.",
        ),
        letter(
            "Harbour Bank",
            "A new device signed in",
            32 * HOURS,
            Machine,
            "Somebody signed in from a new computer. If that was you, there is nothing to do.",
        ),
    ];
    // Programs that write about something of the person.
    let machines = [
        ("Parcel Post", "Your parcel comes today", "Between nine and noon. Somebody has to be at home."),
        ("Parcel Post", "Your parcel was left at the neighbour's", "It is at number 14."),
        ("Code House", "[shop] The nightly build failed", "checkout.test.ts: 2 of 212 failed."),
        ("Code House", "[shop] Ines asked for your review", "Refunds twice as fast, 4 files."),
        ("Code House", "[shop] A new comment on #118", "Looks good to me, one small thing in till.ts."),
        ("Train Tickets", "Your receipt", "Two tickets, 48.00. Thank you."),
        ("Cloud Desk", "Invoice for December", "12.00 were taken from your card."),
        ("Table & Chair", "Your table on Saturday", "Four people at half past seven. We look forward to it."),
    ];
    for n in 0..41 {
        let (who, title, text) = machines[n % machines.len()];
        let title = if n < machines.len() { title.to_owned() } else { format!("{title} ({})", n / machines.len() + 1) };
        all.push(letter(who, &title, 2 * HOURS + n as i64 * 47, Machine, text));
    }
    // And to many at once.
    let many = [
        ("Orchard News", "What is new in the orchard", "Pears, quinces and a new press.", "updates"),
        ("The Long Read", "Why bridges hum", "A story for a free day.", "updates"),
        ("Shoe Barn", "Last day: 30 % off everything", "Today only. Boots, sandals and laces.", "promotions"),
        ("Garden Club", "Seeds for the new year", "Order by Sunday.", "promotions"),
        ("Walkers", "Anna and 12 others posted", "See what they wrote.", "social"),
        ("Travel Now", "Lisbon from 39", "Only until midnight.", "promotions"),
        ("Developer Weekly", "Ten ideas for a quiet week", "Read it in six minutes.", "updates"),
        ("Coffee Box", "Your beans miss you", "Come back and get one bag free.", "promotions"),
        ("Neighbours", "New in your street", "Somebody gives away a table.", "forums"),
    ];
    for n in all.len()..120 {
        let (who, title, text, place) = many[n % many.len()];
        all.push(letter(who, title, HOURS + (n as i64 * 31) % (42 * HOURS), Many(place), text));
    }
    all.sort_by_key(|it| -it.ago);
    all
}

/// Nine tickets, and what agents did and ask.
fn tickets(data: &Path) {
    let mut it = Brain::open(&data.join("brain.db")).unwrap();
    let now = crate::nova::now();
    it.feed("linear", Kind::Service, "Linear", "").unwrap();
    it.looked("linear", now, "").unwrap();
    let all = [
        (
            "SHOP-7",
            "Search finds nothing after a restart",
            "Ines gave this to you. It happens with an empty list.",
            true,
        ),
        ("SHOP-12", "The till rounds down", "Lars: Can this go into the next release?", true),
        ("SHOP-3", "Export leaves out the last line", "Moved to Done.", false),
        ("SHOP-9", "Refunds twice as fast", "Ready for review.", false),
        ("SHOP-15", "Photos load too late", "Moved to In progress.", false),
        ("SHOP-16", "A page for gift cards", "Kaya added a picture.", false),
        ("SHOP-18", "Opening hours in January", "Moved to Done.", false),
        ("SHOP-20", "Print the labels in two sizes", "Hugo follows this.", false),
        ("SHOP-21", "The map hides the button", "Moved to Backlog.", false),
    ];
    let one = |(n, (key, title, text, asks)): (usize, &(&str, &str, &str, bool))| Came {
        ext: (*key).into(),
        talk: (*key).into(),
        title: format!("{key} {title}"),
        handle: format!("ticket{n}@example.com"),
        name: "Linear".into(),
        at: now - (n as i64 * 173 + 95) * 60_000,
        text: (*text).into(),
        asks: Some(*asks),
        url: Some(format!("https://linear.app/shop/issue/{key}")),
        ..Came::default()
    };
    it.put("linear", &all.iter().enumerate().map(one).collect::<Vec<_>>(), None, now).unwrap();
}

/// The newest of a talk that came while one works.
fn later(name: &str) -> Letter {
    match name {
        "code" => letter(
            "Harbour Bank",
            "Your sign-in code",
            0,
            Sort::Machine,
            "Your sign-in code is 481 920. It is good for ten minutes. Nobody from the bank asks for it.",
        ),
        "mira" => {
            let mut it = letter(
                "Mira Holm",
                "Opening day",
                0,
                Sort::Person,
                "Wonderful. Then I tell the printer today.\n\nMira",
            );
            it.n = 4;
            it
        }
        _ => letter(
            "Dan Oduya",
            "Lunch on Friday, where?",
            0,
            Sort::Person,
            "The place by the river is closed. Do you know another one?",
        ),
    }
}

fn marked(post: &PostOffice, n: usize, it: &Letter) {
    let (important, place) = match it.from {
        Sort::Person => (true, ""),
        Sort::Machine => (it.who.contains("Bank") || it.title.contains("review"), "updates"),
        Sort::Many(place) => (false, place),
    };
    post.marks(n, important, place);
}

fn morning() -> (Screen, PostOffice) {
    let all = all();
    assert_eq!(all.len(), 120);
    let written: Vec<_> = all.iter().map(Letter::written).collect();
    let post = PostOffice::open(PASSWORD, &written.iter().map(|it| &**it).collect::<Vec<_>>()).unwrap();
    for (n, it) in all.iter().enumerate() {
        marked(&post, n + 1, it);
    }
    for (n, title) in ["Opening day", "The lease for the barn", "Paper for the spring list"].into_iter().enumerate() {
        post.thread(title, 7_000 + n as u64);
    }
    for who in ["miraholm", "danoduya", "boek", "cleomarsh", "elifkaplan", "gretalind", "inesprado", "larsmoss"] {
        post.writes(&format!("From: me@example.com\nTo: {who}@example.com\nSubject: Before\n\nGladly.\n"));
    }
    post.archives(
        "From: Nils Lind <nilslind@example.com>\nTo: me@example.com\nSubject: The boiler in the barn\nDate: Tue, 8 Dec 2026 10:00:00 +0000\n\
         Message-ID: <boiler@example.com>\n\nThe boiler wants 1.5 bar. The key is under the third pot.\n\nNils\n",
    );
    let mut s = Screen::with(tickets);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.asks_first();
    s.until("agents", |s| s.all(".agents-come").is_empty());
    for (project, name, words) in [
        (
            "Shop",
            "Mend the checkout",
            "say The form waited for the map.\nedit pay.ts export const map = 'later'\nsay It is mended, and the tests pass.",
        ),
        ("Shop", "Write the news for January", "say Two lines are ready."),
        ("Till", "Print the labels again", "say The old ones are in the way.\nask rm -r old-labels"),
        ("Books", "Sort the archive by year", "choose By which year? When it was written, When it came in, Neither"),
        ("Books", "Send the invoices", "ran npm run send => 401\nfail The key for the mail was refused"),
        ("Shop", "Look for dead links", "say I go through all pages.\nrun npm run links\nwait"),
    ] {
        crate::crowd::begin(&mut s, project, Some(name), words);
    }
    s.until("two ask", |s| s.window.nova.desk.needs().len() >= 2);
    let Reach::Program { command, args } = Reach::to_mailbox("me@example.com", &post.imap, &post.smtp) else {
        panic!("a mailbox is a program")
    };
    let server = serde_json::json!({"command": command, "args": args, "env": {"PASSWORD": PASSWORD}}).to_string();
    s.window.nova.act(|d| d.add_server(&server, true));
    (s, post)
}

struct Plays {
    s: Screen,
    post: PostOffice,
    came: usize,
    folder: Option<PathBuf>,
    log: String,
    n: usize,
    presses: usize,
    keys: usize,
    looks: usize,
    all: [usize; 3],
}

impl Plays {
    /// `.css` or `.css @ words`: the first of them that has a place and says this.
    fn node(&mut self, what: &str) -> Option<NodeId> {
        let (css, says) = what.split_once(" @ ").unwrap_or((what, ""));
        let all = self.s.all(css.trim());
        all.into_iter().find(|it| {
            let r = self.s.window.ui.rect(*it).raw();
            r.w > 0.0 && r.h > 0.0 && self.s.window.ui.text_content(*it).contains(says.trim())
        })
    }

    fn shot(&mut self, name: &str) {
        self.s.run(500.0);
        self.n += 1;
        if let Some(folder) = &self.folder {
            let wide = self.s.window.ui.viewport.w;
            self.s.picture(&folder.join(format!("{:02}-{name}-{wide}.png", self.n)));
        }
        _ = writeln!(self.log, "== {:02} {name}", self.n);
    }

    fn step(&mut self, line: &str) {
        let (does, what) = line.split_once(' ').unwrap_or((line, ""));
        let what = what.trim();
        match does {
            "#" => _ = writeln!(self.log, "{line}"),
            // What the person wants, and what it took.
            "wants" => {
                self.counts();
                _ = writeln!(self.log, "\n?? {what}");
            }
            "look" => self.looks += 1,
            "press" | "right" | "over" => {
                let Some(node) = self.node(what) else {
                    _ = writeln!(self.log, "!! not there: {line}");
                    return;
                };
                self.s.over(node);
                self.s.run(350.0);
                if does != "over" {
                    self.presses += 1;
                    let button = if does == "press" { PointerButton::Primary } else { PointerButton::Secondary };
                    // It can be another node by now: what is under the pointer shows its buttons.
                    let node = self.node(what).unwrap_or(node);
                    self.s.press_with(node, button);
                }
                self.s.run(350.0);
            }
            "pull" => {
                let (from, to) = what.split_once(" -> ").unwrap();
                if let (Some(from), Some(to)) = (self.node(from), self.node(to)) {
                    let (from, to) = (self.s.middle(from), self.s.middle(to));
                    self.s.pulls(from, to);
                    self.presses += 1;
                } else {
                    _ = writeln!(self.log, "!! not there: {line}");
                }
                self.s.run(350.0);
            }
            "key" => {
                self.keys += 1;
                let mut mods = Modifiers::default();
                let mut name = what;
                while let Some((held, rest)) = name.split_once('+').filter(|it| !it.1.is_empty()) {
                    match held {
                        "ctrl" => mods.primary = true,
                        "shift" => mods.shift = true,
                        _ => mods.alt = true,
                    }
                    name = rest;
                }
                let key = match name {
                    "enter" => Key::Enter,
                    "escape" => Key::Escape,
                    "down" => Key::Down,
                    "up" => Key::Up,
                    "tab" => Key::Tab,
                    "space" => Key::Space,
                    it => Key::Char(it.chars().next().unwrap()),
                };
                self.s.key(key, mods);
                self.s.run(300.0);
            }
            "type" => {
                self.s.types(what);
                self.s.run(300.0);
            }
            "size" => {
                // Twice as sharp with a third number, for a picture that somebody looks at.
                let all: Vec<f32> = what.split(' ').map(|it| it.parse().unwrap()).collect();
                self.s.window.ui.set_viewport(all[0], all[1], all.get(2).copied().unwrap_or(1.0));
                self.s.run(400.0);
            }
            "set" => {
                let (key, to) = what.split_once(' ').unwrap();
                self.s.window.nova.act(|d| _ = d.set(key, to));
                self.s.run(200.0);
            }
            // Where nothing is that says something about where the pointer rests.
            "nothing" => {
                let (x, y) = (self.s.window.ui.viewport.w / 2.0, 2.0);
                self.s.does(stencil_ui::InputEvent::PointerMove {
                    x,
                    y,
                    pointer: stencil_ui::Pointer::default(),
                    mods: Modifiers::default(),
                });
                self.s.run(400.0);
            }
            "live" => self.s.live(what.parse().unwrap(), |_, _| ()),
            "run" => self.s.run(what.parse().unwrap()),
            "until" => {
                let from = std::time::Instant::now();
                while self.node(what).is_none() {
                    if from.elapsed().as_secs() > 20 {
                        _ = writeln!(self.log, "!! never: {what}");
                        break;
                    }
                    self.s.frame();
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                _ = writeln!(self.log, "   after {:.1} s: {what}", from.elapsed().as_secs_f32());
            }
            "says" => {
                let (css, with) = what.split_once(" @ ").unwrap_or((what, ""));
                let mut says = self.s.sees(css);
                says.retain(|it| it.contains(with));
                _ = writeln!(self.log, "   {what}: {} {says:#?}", says.len());
            }
            "count" => {
                let n = self.s.all(what).len();
                _ = writeln!(self.log, "   {what}: {n}");
            }
            // So many lie there, those that the list has, and those that wait.
            "many" => {
                let d = &self.s.window.nova.desk;
                let (all, here) = (d.came().feeds().iter().map(|it| it.open).sum::<u32>(), d.came().many());
                let waits = (d.needs_me(), d.came().look.count);
                _ = writeln!(self.log, "   {all} open, {here} in the list, {waits:?} wait and are asked for");
            }
            "where" => {
                let at = self.node(what).map(|it| self.s.rect(it));
                _ = writeln!(self.log, "   {what}: {at:?}");
            }
            // Where the keys are, and what stands in the box of a letter.
            "keys" => {
                let doc = &self.s.window.ui;
                let at = doc.focused().map(|it| {
                    let name = |what| doc.attr(it, what).and_then(|it| Some(it.text()?.to_string()));
                    (name("id"), name("class"))
                });
                let words = self.s.all("#letter-text").first().map(|it| doc.input_value(*it).to_owned());
                _ = writeln!(self.log, "   the keys are at {at:?}, the letter says {words:?}");
            }
            "title" => {
                let all = self.s.all(what);
                let all: Vec<_> = all
                    .into_iter()
                    .filter_map(|it| self.s.window.ui.attr(it, "title").and_then(|it| Some(it.text()?.to_string())))
                    .collect();
                _ = writeln!(self.log, "   {what}: {all:?}");
            }
            "down" => {
                let (css, by) = what.rsplit_once(' ').unwrap();
                if let Some(node) = self.node(css) {
                    self.s.window.ui.scroll_to(node, 0.0, by.parse().unwrap(), ScrollBehavior::Auto);
                }
                self.s.run(300.0);
            }
            "comes" => {
                let it = later(what);
                self.came += 1;
                marked(&self.post, self.came, &it);
                self.post.comes(&it.written());
            }
            "sent" => {
                let all = self.post.sent();
                let head = |it: &String| {
                    it.lines()
                        .filter(|it| it.starts_with("To:") || it.starts_with("Subject:"))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                _ = writeln!(self.log, "   sent: {:?}", all.iter().map(head).collect::<Vec<_>>());
            }
            "session" => {
                let (project, words) = what.split_once('|').unwrap();
                crate::crowd::begin(&mut self.s, project.trim(), None, &words.trim().replace("\\n", "\n"));
            }
            "meeting" => {
                let folder = self.s.folder().join("notes");
                fs::create_dir_all(&folder).unwrap();
                let words = "WEBVTT\n\n00:00:00.000 --> 00:00:06.000\n<v Ada Byron>Shall we begin with the plums? They are ripe on Thursday.</v>\n\n\
                             00:12:10.000 --> 00:12:16.000\n<v Bo Ek>The press is free all morning, and I have the key.</v>\n\n\
                             00:40:54.000 --> 00:41:00.000\n<v Cleo Marsh>Then I order forty boxes today.</v>\n";
                fs::write(folder.join("The_harvest.vtt"), words).unwrap();
                self.s.window.nova.act(|d| {
                    d.do_feed("meetings", nova_model::brain::DoFeed::Meetings(folder.to_string_lossy().into()))
                });
            }
            "shot" => self.shot(what),
            it => panic!("no step is called {it}"),
        }
    }

    /// 1.3 s to point and press, 0.2 s for a key, as in `crowd`. A look for where something is: 1.2 s.
    fn counts(&mut self) {
        let now = [self.presses, self.keys, self.looks];
        let hand = now[0] as f64 * 1.3 + now[1] as f64 * 0.2 + now[2] as f64 * 1.2;
        _ = writeln!(self.log, "=> {} presses, {} keys, {} looks, {hand:.1} s", now[0], now[1], now[2]);
        for (all, now) in self.all.iter_mut().zip(now) {
            *all += now;
        }
        (self.presses, self.keys, self.looks) = (0, 0, 0);
    }
}

#[test]
#[ignore = "pictures to look at"]
fn a_morning_with_a_hundred_and_twenty_letters() {
    let steps = std::env::var("NOVA_STEPS")
        .map_or_else(|_| include_str!("morning.txt").into(), |it| fs::read_to_string(it).unwrap());
    let folder = std::env::var_os("NOVA_PICTURES").map(PathBuf::from);
    if let Some(it) = &folder {
        fs::create_dir_all(it).unwrap();
    }
    let (s, post) = morning();
    let mut plays =
        Plays { s, post, came: 120, folder, log: String::new(), n: 0, presses: 0, keys: 0, looks: 0, all: [0; 3] };
    for line in steps.lines().map(str::trim).filter(|it| !it.is_empty()) {
        plays.step(line);
    }
    plays.counts();
    _ = writeln!(plays.log, "\nall: {} presses, {} keys, {} looks", plays.all[0], plays.all[1], plays.all[2]);
    println!("{}", plays.log);
    if let Some(it) = &plays.folder {
        fs::write(it.join("log.txt"), &plays.log).unwrap();
    }
}
