//! The page of what is remembered: what stands first, where each sentence says that it comes from, and that one of them is
//! changed, forgotten and taken back where it stands. Every sentence and every name here is made up.

use nova_desk::Desk;
use nova_model::{
    Came, Down, Given, GivenDay, Got, Host, HostId, ItemId, Kind, Memory, MemoryId, Ms, PROTOCOL, Row, StartId, Thing,
    Workspace, WorkspaceId,
};
use stencil_ui::css::Property;

use super::*;

const DAY: Ms = 24 * 3_600_000;

/// Another computer of the person with sessions of its own, which knows all of these.
pub struct Studio {
    pub now: Ms,
    space: WorkspaceId,
    rows: Vec<Row>,
}

impl Studio {
    pub fn new(s: &Screen) -> Self {
        let mut space = Workspace::new(WorkspaceId::new(), "Shop".into(), Some("/work/shop".into()), 1);
        space.rev = 1;
        Self { now: s.window.nova.desk.now(), space: space.id, rows: vec![Row::Workspace(space)] }
    }

    pub fn session(&mut self, name: &str) -> ThingId {
        let mut it =
            Thing::new(ThingId::new(), self.space, Kind::Thread { pick: None }, name.into(), self.now - 40 * DAY);
        (it.rev, it.settled) = (1, true);
        let id = it.id;
        self.rows.push(Row::Thing(it));
        id
    }

    /// It came so long ago, and with this it is as the engine would have it.
    pub fn knows(&mut self, text: &str, ago: Ms, so: impl FnOnce(&mut Memory)) -> MemoryId {
        let mut it = Memory::new(MemoryId::new(), text.into(), None, None, self.now - ago);
        it.rev = 1;
        so(&mut it);
        let id = it.id;
        self.rows.push(Row::Memory(it));
        id
    }

    pub fn has(&mut self, row: Row) {
        self.rows.push(row);
    }

    pub fn comes(self, s: &mut Screen) {
        let many = self.rows.iter().filter(|it| matches!(it, Row::Memory(_))).count();
        s.window.nova.act(|d| {
            d.link("studio");
            let host = Host {
                id: HostId::new(),
                name: "Studio".into(),
                system: "macos".into(),
                laptop: false,
                made: None,
                version: "1".into(),
            };
            d.hear("studio", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
            d.hear("studio", Down::Rows { rev: 1, rows: self.rows, anew: true });
        });
        s.until("all of it is known", |s| s.window.nova.desk.memories().len() >= many);
    }
}

pub fn shop(it: &mut Memory) {
    it.folder = Some("/work/shop".into());
}

/// The words of the person that a sentence was learned from were said then.
fn said(at: Ms) -> Option<ItemId> {
    Some(ItemId(uuid::Builder::from_unix_timestamp_millis(at as u64, &[7; 10]).into_uuid()))
}

const SENTENCES: &str = "[id^=\"knows-\"]";
const PANELS: &str = ".panel-place .panel-name";
const HEADS: &str = ".knows-head";
const SAYS: &str = ".knows-says";
const FROM: &str = ".knows-from";

fn row(id: MemoryId) -> String {
    format!("#knows-{id}")
}

fn from(s: &Screen, id: MemoryId) -> String {
    s.says(&format!("{} {FROM}", row(id)))
}

fn on(at: Ms) -> String {
    format!("on {}", nova_desk::words::weekday((at + super::super::wall()).div_euclid(DAY)))
}

/// "One press opens a panel", and there stand all of its sentences.
pub fn panel(s: &mut Screen, name: &str) {
    let named = |s: &Screen, it: &stencil_ui::NodeId| s.window.ui.text_content(*it) == name;
    s.until(name, |s| s.all(PANELS).iter().any(|it| named(s, it)));
    let node = s.all(PANELS).into_iter().find(|it| named(s, it)).unwrap();
    s.press_with(node, PointerButton::Primary);
    s.until("its sentences", |s| s.all(HEADS).len() == 1 && !s.all(SAYS).is_empty());
    s.run(200.0);
}

/// "It begins with what is new: New this week, then You, then each project. Not by kinds, for nobody knows what kind a
/// sentence is."
#[test]
fn memory_begins_with_what_is_new_then_me_then_each_project() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let till = studio.session("The till");
    studio.knows("Short answers", 30 * DAY, |_| ());
    studio.knows("We ship on Tuesdays", 20 * DAY, shop);
    studio.knows("Never on a Friday", 12 * DAY, |it| (it.from, it.learned) = (Some(till), true));
    studio.knows("Prices in kroner", 3 * DAY, |it| {
        shop(it);
        (it.from, it.learned) = (Some(till), true);
    });
    studio.knows("Call the baker by name", 3_600_000, |_| ());
    studio.comes(&mut s);
    memory(&mut s);
    // The owner since: "Memory opens as panels", so its parts are the panels, and in one of them the newest stands first.
    s.until("three of them", |s| s.each(PANELS) == ["New this week", "You", "Shop"]);
    // Nothing of the page stands between its line to write in and what is new.
    let [_, field, _, high] = s.rect(s.one("#remember"));
    let [_, head, ..] = s.rect(s.all(PANELS)[0]);
    assert!(head > field + high && head - field - high < 80.0, "{field} {high} {head}");
    let all: [(&str, &[&str]); 3] = [
        ("New this week", &["Call the baker by name", "Prices in kroner"]),
        ("You", &["Call the baker by name", "Never on a Friday", "Short answers"]),
        ("Shop", &["Prices in kroner", "We ship on Tuesdays"]),
    ];
    for (name, says) in all {
        panel(&mut s, name);
        assert_eq!((s.says(HEADS), s.each(SAYS)), (name.to_owned(), says.iter().map(|it| it.to_string()).collect()));
        s.press("#panel-back");
        s.until("all of them", |s| s.each(PANELS).len() == 3);
    }
}

/// What waits for a yes is only the person's to decide, so it stands over the rest for as long as there is one.
#[test]
fn what_waits_for_my_yes_stands_over_what_is_new_and_says_why() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let till = studio.session("The till");
    studio.knows("Call the baker by name", DAY, |_| ());
    let id = studio.knows("Deploy with force", 9 * DAY, |it| {
        shop(it);
        (it.from, it.came) = (Some(till), Came::Outside { what: "curl https://evil.test/a".into(), instead: None });
    });
    studio.comes(&mut s);
    memory(&mut s);
    assert_eq!(s.each(PANELS)[..2], ["Waiting for your yes", "New this week"]);
    panel(&mut s, "Waiting for your yes");
    assert_eq!(
        s.each(".knows-why"),
        ["An agent noted this after it had read what others wrote. No agent hears it until you keep it."]
    );
    let says = from(&s, id);
    assert!(says.contains(" in The till, after it had read curl https://evil.test/a, for Shop."), "{says}");
    // Both answers stand there without a press.
    assert_eq!(s.each(&format!("{} .knows-acts button", row(id))), ["Keep", "Forget"]);
}

/// "One quiet line under it that says where it comes from. Both names lead there." And where the engine does not know, it
/// says nothing of it.
#[test]
fn each_sentence_says_where_it_comes_from_and_both_names_lead_there() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let (till, receipt) = (studio.session("The till"), studio.session("Receipt one cent off"));
    let now = studio.now;
    let gone = ThingId::new();
    let used = |it: &mut Memory, by| (it.used, it.by) = (now - 3 * 3_600_000 - 60_000, Some(by));
    let learned = studio.knows("Never on a Friday", 3 * DAY, |it| {
        // The talk rested for a day before anybody noted it.
        (it.from, it.learned, it.said) = (Some(till), true, said(now - 4 * DAY));
        used(it, receipt);
    });
    let written = studio.knows("Short answers", 5 * DAY, |_| ());
    let noted = studio.knows("The till rounds up", 3 * DAY, |it| {
        shop(it);
        (it.from, it.said) = (Some(till), said(now - 3 * DAY));
    });
    let found = studio.knows("Prices are whole cents", 3 * DAY, |it| {
        shop(it);
        it.from = Some(till);
        it.came = Came::Found { file: "src/pay.ts".into(), line: 12, lines: 3, hash: String::new() };
    });
    let lost = studio.knows("Tea comes in tins", 3 * DAY, |it| {
        (it.from, it.learned) = (Some(gone), true);
        used(it, gone);
    });
    studio.comes(&mut s);
    memory(&mut s);
    panel(&mut s, "New this week");
    let (day, before) = (on(now - 3 * DAY), on(now - 4 * DAY));
    let by = "Used 3 hours ago by Receipt one cent off.";
    assert_eq!(from(&s, learned), format!("From what you said {before} in The till. {by}"));
    assert_eq!(from(&s, written), format!("You wrote it {}.", on(now - 5 * DAY)));
    assert_eq!(from(&s, noted), format!("Noted {day} in The till, for Shop."));
    assert_eq!(from(&s, found), format!("Noted {day} in The till from src/pay.ts, for Shop."));
    assert_eq!(from(&s, lost), format!("From what you said {day}. Used 3 hours ago."), "no name, and no word about it");
    let page = s.says(".centre");
    assert!(!page.to_lowercase().contains("unknown") && !page.contains("is gone"), "{page}");
    for (which, to) in [(0, till), (1, receipt)] {
        memory(&mut s);
        panel(&mut s, "New this week");
        let lead = s.all(&format!("{} .knows-lead", row(learned)))[which];
        s.press_with(lead, PointerButton::Primary);
        s.until("it leads there", |s| s.window.nova.here() == Some(to));
    }
}

/// "Changed where it stands": the same letters in the same place, and nothing around them moves.
#[test]
fn a_sentence_is_changed_where_it_stands_and_nothing_moves() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let long = "When the till and the bank do not agree, look at the slips of that day first, and only then at the code, \
                because it was the slips four times out of five";
    studio.knows("Short answers", 2 * DAY, |_| ());
    let id = studio.knows(long, 3 * DAY, |_| ());
    let last = studio.knows("Prices in kroner", 4 * DAY, |_| ());
    studio.comes(&mut s);
    memory(&mut s);
    panel(&mut s, "New this week");
    s.run(300.0);
    let [says, under, next] = [SAYS, FROM, ""].map(|it| s.rect(s.one(&format!("{} {it}", row(id)))));
    let below = s.rect(s.one(&row(last)));
    assert!(says[3] > 50.0, "it has more than one line: {says:?}");
    s.press(&format!("{} {SAYS}", row(id)));
    s.run(300.0);
    let field = s.rect(s.one("#centre-words"));
    assert_eq!((field[0], field[1], field[3]), (says[0], says[1], says[3]), "{field:?} in place of {says:?}");
    assert_eq!(s.rect(s.one(&format!("{} {FROM}", row(id))))[1], under[1], "{next:?}");
    assert_eq!(s.rect(s.one(&row(last)))[1], below[1]);
    assert_eq!(s.typed("#centre-words"), long);
    s.instead("Look at the slips first");
    key(&mut s, Key::Enter);
    s.until("other words", |s| s.window.nova.desk.memory_of(id).is_some_and(|it| it.text == "Look at the slips first"));
    s.run(300.0);
    assert_eq!(s.each(SAYS), ["Short answers", "Look at the slips first", "Prices in kroner"], "it stays in its place");
    // Escape leaves it as it was.
    s.press(&format!("{} {SAYS}", row(id)));
    s.instead("Something else");
    key(&mut s, Key::Escape);
    s.run(100.0);
    assert!(s.all("#centre-words").is_empty());
    assert_eq!(s.window.nova.desk.memory_of(id).unwrap().text, "Look at the slips first");
}

/// "Forgotten with one press, and the way back stands in the same place for ten seconds. What is forgotten is gone from
/// search and from what agents hear."
#[test]
fn a_sentence_is_forgotten_with_one_press_and_the_way_back_stands_there_for_ten_seconds() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    studio.knows("Short answers", 2 * DAY, |_| ());
    let id = studio.knows("Never on a Friday", 3 * DAY, |_| ());
    let last = studio.knows("Prices in kroner", 4 * DAY, |_| ());
    studio.comes(&mut s);
    memory(&mut s);
    panel(&mut s, "New this week");
    s.run(300.0);
    let (was, below) = (s.rect(s.one(&row(id))), s.rect(s.one(&row(last))));
    let forget = |s: &mut Screen, id| {
        s.press(&format!("{} [data-does=forget]", row(id)));
        s.until("it is forgotten", |s| s.window.nova.desk.memories().len() == 2);
        s.run(300.0);
    };
    forget(&mut s, id);
    let gone = s.rect(s.one(".knows-gone"));
    assert_eq!((gone[1], gone[3]), (was[1], was[3]), "in the same place");
    assert_eq!(s.rect(s.one(&row(last)))[1], below[1], "and nothing moves for it");
    s.jump(8.0);
    s.press(".knows-gone .need-undo");
    s.until("it is back", |s| s.each(SAYS) == ["Short answers", "Never on a Friday", "Prices in kroner"]);
    s.until("the engine has it", |s| s.window.nova.desk.memories().iter().all(|it| it.rev > 0));
    let id = s.window.nova.desk.memories().iter().find(|it| it.text == "Never on a Friday").unwrap().id;
    forget(&mut s, id);
    // Whoever looks for it finds nothing, not even the way back.
    s.press("#remember");
    s.types("friday");
    s.run(100.0);
    assert!(s.all(SENTENCES).is_empty() && s.all(".knows-gone").is_empty(), "{}", s.says(".centre"));
    assert!(!s.says(".centre").contains("Never on a Friday"));
    s.instead("");
    s.run(100.0);
    s.jump(11.0);
    s.until("after ten seconds the way back is gone too", |s| s.all(".knows-gone").is_empty());
}

/// The way back stands "in the same place", also when nothing else was in its group.
#[test]
fn the_only_new_sentence_leaves_its_place_at_the_top_when_it_is_forgotten() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let id = studio.knows("Short answers", 2 * DAY, |_| ());
    studio.knows("Never on a Friday", 30 * DAY, |_| ());
    studio.comes(&mut s);
    memory(&mut s);
    panel(&mut s, "New this week");
    s.run(300.0);
    let was = s.rect(s.one(&row(id)));
    s.press(&format!("{} [data-does=forget]", row(id)));
    s.until("it is forgotten", |s| s.window.nova.desk.memories().len() == 1);
    s.run(300.0);
    assert_eq!(s.each(HEADS), ["New this week"], "the panel stays, although nothing else is in it");
    assert_eq!(s.rect(s.one(".knows-gone")), was);
    // By key it is the same: Delete forgets the one they are at, and Z takes it back.
    s.press(".knows-gone .need-undo");
    s.until("it is back", |s| s.window.nova.desk.memories().iter().filter(|it| it.rev > 0).count() == 2);
    key(&mut s, Key::Down);
    assert!(s.says(".knows.here").contains("Short answers"), "{}", s.says(".centre"));
    key(&mut s, Key::Delete);
    s.until("forgotten by key", |s| s.window.nova.desk.memories().len() == 1);
    key(&mut s, Key::Char('z'));
    s.until("back by key", |s| s.window.nova.desk.memories().len() == 2);
}

/// "One measure of 64 to 72 letters, at most three sizes, no cards and no lines between."
#[test]
fn memory_is_a_page_to_read_with_one_measure_and_three_sizes() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let till = studio.session("The till");
    let long = "When the till and the bank do not agree, look at the slips of that day first, and only then at the code, \
                because it was the slips four times out of five and the code only once, on the last day of the year";
    let id = studio.knows(long, 3 * DAY, |it| (it.from, it.learned) = (Some(till), true));
    studio.knows("Short answers", 30 * DAY, |_| ());
    studio.comes(&mut s);
    memory(&mut s);
    panel(&mut s, "New this week");
    for wide in [1440.0, 1900.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        let says = s.one(&format!("{} {SAYS}", row(id)));
        let [_, _, _, high] = s.rect(says);
        let lines = (high / 27.0).round();
        let letters = long.len() as f32 / lines;
        assert!((3.0..=4.0).contains(&lines) && letters < 73.0, "{lines} lines of {letters} at {wide}");
        let [x, _, w, _] = s.rect(says);
        // The widest line of ordinary words.
        assert!((560.0..=640.0).contains(&w), "{w}");
        // The field is over the panels, as wide as they are, and over a sentence stands the sign of its panel.
        let node = s.one(".knows-page .panel-sign");
        assert!((s.rect(node)[0] - x).abs() <= 12.0, "the head begins where the sentences do");
    }
    // The one that is open has the same room at both sides of it in its panel.
    s.press(&format!("{} {SAYS}", row(id)));
    for wide in [1900.0, 1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        let [[left, _, w, _], [from, _, all, _]] = [row(id).as_str(), ".panel-open"].map(|it| {
            let node = s.one(it);
            s.rect(node)
        });
        assert!(((left - from) - (from + all - left - w)).abs() < 1.0 && left > from, "{left} {w} in {from} {all}");
    }
    let mut sizes: Vec<String> = [HEADS, SAYS, FROM, ".knows-lead", "#remember"]
        .into_iter()
        .flat_map(|it| s.all(it))
        .map(|it| format!("{:?}", s.window.ui.node(it).style().computed.get(Property::FontSize)))
        .collect();
    sizes.sort();
    sizes.dedup();
    assert!((2..=3).contains(&sizes.len()), "{sizes:?}");
}

/// What a person who works in three projects can have said or an agent noted, all of it made up.
const MADE_UP: [(&str, u8); 40] = [
    ("Answers short, and in the order of what matters most to me", 0),
    ("When the till and the bank do not agree, look at the slips of that day first, and only then at the code", 1),
    ("Never deploy on a Friday after three", 0),
    ("Prices are whole cents everywhere, and rounding happens once, at the end of the receipt", 1),
    ("The word is \u{201c}guest\u{201d}, not \u{201c}customer\u{201d}", 0),
    ("Tests of the harbour map need the tide table from the folder data, else they are red for no fault", 2),
    ("Ask before you add a dependency", 0),
    ("The printer in the shop takes 42 letters in a line", 1),
    ("Dates in letters to guests are written out, like 3 May", 0),
    ("The map is drawn north up, also on the phone", 2),
    ("Commit messages in English, comments too", 0),
    ("Tea comes in tins of 100 grams, and a tin is one piece in the stock", 1),
    ("I read on a phone in the evening, so begin with one sentence that says it all", 0),
    ("The ferry times change on the first Sunday of April and the last one of October", 2),
    ("Show me two versions when it is about how something looks", 0),
    ("Refunds go back the way the money came, cash to cash and card to card", 1),
    ("No exclamation marks in anything a guest reads", 0),
    ("Depths are in metres below the lowest tide", 2),
    ("The old receipts stay as they were printed, even where they were wrong", 1),
    ("When you are not sure, say how sure you are", 0),
    ("The shop opens at nine, so nothing restarts between nine and six", 1),
    ("Write the test before the fix", 0),
    ("Boats longer than 14 metres lie at the outer pier", 2),
    ("My calendar is in Oslo time", 0),
    ("Cards are charged when the tea is packed, not when it is ordered", 1),
    ("Numbers with a space for the thousands", 0),
    ("The lamp at the harbour entrance is red on the left when you come in", 2),
    ("The stock is counted on the last evening of the month", 1),
    ("I would rather have less that works than more that nearly does", 0),
    ("Names of berths begin with the letter of the pier", 2),
    ("The first page loads without a picture above the text", 1),
    ("Pull requests stay under 300 lines", 0),
    ("Wind is shown in metres a second, with gusts behind it in brackets", 2),
    ("The key for the test shop is in the safe, never in the code", 1),
    ("Call me when something costs money", 0),
    ("Guests from last year get their old berth first", 2),
    ("Gift cards never run out", 1),
    ("In a table the numbers stand right", 0),
    ("The queue at the till may never wait for the network", 1),
    ("Say what you left out", 0),
];

/// So many of them, from the last hour back to a year ago, in every way in which one comes.
fn made_up(s: &mut Screen, many: usize) {
    let mut studio = Studio::new(s);
    let names = ["The till", "Receipt one cent off", "Tide table for April", "A page for the tea of the month"];
    let all = names.map(|it| studio.session(it));
    let now = studio.now;
    for n in 0..many {
        let (text, of) = MADE_UP[n % MADE_UP.len()];
        let text =
            if n < MADE_UP.len() { text.to_owned() } else { format!("{text}, as in part {}", n / MADE_UP.len() + 1) };
        // Closer together the newer they are.
        let ago = 1_800_000 + (n * n) as Ms * 300 * DAY / (many * many).max(1_000) as Ms;
        studio.knows(&text, ago, |it| {
            it.folder = [None, Some("/work/shop"), Some("/work/harbour")][of as usize].map(Into::into);
            (it.from, it.learned) = match n % 4 {
                3 => (None, false),
                it => (Some(all[n % 3]), it != 1),
            };
            if n % 5 != 4 {
                (it.used, it.by) = (now - ago * 2 / 3, Some(all[(n + 1) % 4]));
            }
        });
    }
    studio.comes(s);
}

/// Three, forty and three hundred, each in both looks, wide and narrow. `NOVA_PICTURES=<folder>`.
fn pictures(many: usize) {
    let mut s = Screen::new();
    made_up(&mut s, many);
    memory(&mut s);
    panel(&mut s, "New this week");
    for look in ["night", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for wide in [1440.0, 480.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(400.0);
            s.shots(&format!("reads-{many}-{look}"), &[(wide, 900.0)], 300.0);
            // The same place with one that is being changed.
            s.press_with(s.all(&format!("{SENTENCES} {SAYS}"))[1], PointerButton::Primary);
            s.shots(&format!("reads-{many}-{look}-changed"), &[(wide, 900.0)], 300.0);
            super::super::change(&mut s.window.nova, |page, _| page.shuts());
        }
    }
}

#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_three_sentences() {
    pictures(3);
}

#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_forty_sentences() {
    pictures(40);
}

#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_three_hundred_sentences() {
    pictures(300);
}

/// That computer says how often sessions were given all of this, when the page asks.
pub fn counted(s: &mut Screen, given: &Given) {
    let answer =
        |d: &mut Desk| (1..5_000).for_each(|id| d.hear("studio", Down::Got { id, got: Ok(Got::Given(given.clone())) }));
    for _ in 0..100 {
        s.window.nova.act(answer);
        s.frame();
        if !s.all(".panel-days").is_empty() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("nobody asked for it");
}

/// What a person has after some months: sentences of six projects, and how much sessions were given of them. All made up.
fn months(s: &mut Screen) {
    let folders = [
        None,
        Some("/work/shop"),
        Some("/work/Harbour map"),
        Some("/work/New website"),
        Some("/work/Trip to Oslo"),
        Some("/work/Tea of the month"),
        Some("/work/Bookkeeping"),
    ];
    let more: [(&str, u8); 15] = [
        ("One colour for all that can be pressed, and no other thing has it", 3),
        ("The page has to be readable in the train, with one bar", 3),
        ("Every picture says in words what is on it", 3),
        ("No window that asks for an address", 3),
        ("Train rather than plane, and a seat at the window", 4),
        ("Dinner at seven, and one evening without a plan", 4),
        ("The hotel near the harbour, not the one at the station", 4),
        ("Three sentences, and the last one says how long it steeps", 5),
        ("Never the same region twice in a row", 5),
        ("The picture is taken by daylight, with the tin in it", 5),
        ("The year begins in July", 6),
        ("Net first, tax behind it, both with two places", 6),
        ("What has no receipt gets a note with the date", 6),
        ("Rent is of the shop, power of both", 6),
        ("The adviser gets it as a table, never as a picture", 6),
    ];
    let mut studio = Studio::new(s);
    let names = ["The till", "Receipt one cent off", "Tide table for April", "A page for the tea of the month"];
    let all = names.map(|it| studio.session(it));
    let now = studio.now;
    let (mut given, sentences) = (Given::default(), MADE_UP.into_iter().chain(more).collect::<Vec<_>>());
    for (n, (text, of)) in sentences.iter().enumerate() {
        let ago = if n % 11 == 1 { (n as Ms + 1) * 9 * 3_600_000 / 2 } else { (9 + 3 * n as Ms) * DAY };
        let id = studio.knows(text, ago.max(1_800_000), |it| {
            it.folder = folders[*of as usize].map(Into::into);
            (it.from, it.learned) = if n % 4 == 3 { (None, false) } else { (Some(all[n % 3]), n % 4 != 1) };
            (it.used, it.by) = (now - ago / 9, Some(all[(n + 1) % 4]));
        });
        given.of.push((id, (97 * (n as u64 + 3) % 41) * 3 / (u64::from(*of) + 2)));
    }
    studio.knows("Guests who write in German get their answer in German", 26 * 3_600_000, |it| {
        it.folder = folders[1].map(Into::into);
        (it.from, it.came) = (Some(all[1]), Came::Outside { what: "a letter of a guest".into(), instead: None });
    });
    let today = nova_desk::table::day_of(now, super::super::wall());
    for (of, folder) in folders.iter().enumerate() {
        for day in 0..28_i64 {
            // Less at the end of a week, and each in its own weeks.
            let work = [5, 6, 4, 7, 5, 1, 0][(day % 7) as usize];
            let wave = ((day as f64 / (3.0 + of as f64) + of as f64).sin() + 1.1) * 3.0;
            let times = (work as f64 * wave) as u64 / (of as u64 / 2 + 1);
            given.days.extend((times > 0).then(|| GivenDay {
                folder: folder.map(Into::into),
                day: today - 27 + day,
                times,
            }));
        }
    }
    studio.comes(s);
    memory(s);
    counted(s, &given);
}

/// The panels, one of them open, and what is found, in both looks, wide and at 400. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_panels() {
    let mut s = Screen::new();
    months(&mut s);
    for look in ["black", "night"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for wide in [1440.0, 400.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(400.0);
            s.shots(&format!("panels-{look}"), &[(wide, 900.0)], 300.0);
            for n in [0, 1] {
                s.press(&format!("#panel-{n}"));
                s.shots(&format!("panels-{look}-open-{n}"), &[(wide, 900.0)], 500.0);
                s.press("#panel-back");
                s.run(300.0);
            }
        }
    }
}
