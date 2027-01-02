//! The page of what is remembered: what stands first, where each sentence says that it comes from, and that one of them is
//! changed, forgotten and taken back where it stands. Every sentence and every name here is made up.

use nova_desk::Desk;
use nova_model::{
    Came, Down, Given, GivenDay, Got, Host, HostId, ItemId, Kind, Memory, MemoryId, Ms, PROTOCOL, Row, StartId, Thing,
    Workspace, WorkspaceId,
};
use stencil_ui::css::Property;

use super::*;
use crate::control::Field;
use crate::pages::look_tests::{KNOWN, counted as counts, remembers};

/// Those of the person and of two projects.
const MADE_UP: &[(&str, usize)] = KNOWN.split_at(40).0;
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
const GROUPS: &str = ".knows-head";
const HEADS: &str = "#panel-back .panel-name";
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

/// All of it as words. The drawing that the owner said yes to on 29 December has no panel for what is new: that is the first
/// part of this page now, and each of the tests that read it there reads it here.
pub fn reads(s: &mut Screen) {
    s.press("#memory-words");
    s.until("its sentences", |s| !s.all(SAYS).is_empty());
    s.run(200.0);
}

/// "I love the three hexagons for the memory icon": three shapes, each full to its middle, and none touches another.
#[test]
fn the_sign_of_memory_is_three_full_hexagons() {
    let mut s = Screen::new();
    memory(&mut s);
    s.window.ui.set_viewport(1440.0, 900.0, 4.0);
    s.run(400.0);
    let sign = s.part(s.one("#came-memory"), ".ico");
    let [x, y, wide, high] = s.rect(sign).map(|it| (it * 4.0).round() as usize);
    let image = s.image();
    let light = |x: usize, y: usize| f32::from(image.pixel(x as u32, y as u32).rgb().0[1]);
    let (ground, all) = (light(x, y), (0..high).flat_map(|down| (0..wide).map(move |along| (along, down))));
    let far = |(along, down): (usize, usize)| (light(x + along, y + down) - ground).abs();
    let most = all.clone().map(far).fold(0.0, f32::max);
    let mut left: std::collections::BTreeSet<_> = all.filter(|it| far(*it) > most / 2.0).collect();
    let mut shapes = vec![];
    while let Some(first) = left.pop_first() {
        let (mut next, mut shape) = (vec![first], vec![]);
        while let Some((along, down)) = next.pop() {
            shape.push((along, down));
            let beside =
                [(along + 1, down), (along.wrapping_sub(1), down), (along, down + 1), (along, down.wrapping_sub(1))];
            next.extend(beside.into_iter().filter(|it| left.remove(it)));
        }
        shapes.push(shape);
    }
    assert_eq!(shapes.len(), 3, "of {:?} points", shapes.iter().map(Vec::len).collect::<Vec<_>>());
    for shape in &shapes {
        let middle = |of: fn(&(usize, usize)) -> usize| shape.iter().map(of).sum::<usize>() / shape.len();
        assert!(shape.contains(&(middle(|it| it.0), middle(|it| it.1))), "it is only an outline");
        assert!(shape.len().abs_diff(shapes[0].len()) * 10 < shape.len(), "all three are as large");
    }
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
    // The owner since, with the drawings of 29 December: as a picture it is what each thing is about, and what is new stands
    // in its own place.
    s.until("two of them", |s| s.each(PANELS) == ["You", "Shop"]);
    let all: [(&str, &[&str]); 2] = [
        ("You", &["Call the baker by name", "Never on a Friday", "Short answers"]),
        ("Shop", &["Prices in kroner", "We ship on Tuesdays"]),
    ];
    for (name, says) in all {
        panel(&mut s, name);
        assert_eq!((s.says(HEADS), s.each(SAYS)), (name.to_owned(), says.iter().map(|it| it.to_string()).collect()));
        s.press("#panel-back");
        s.until("all of them", |s| s.each(PANELS).len() == 2);
    }
    // As words it is the page from top to bottom, and each sentence stands there once.
    reads(&mut s);
    assert_eq!(s.each(GROUPS), ["New this week", "You", "Shop"]);
    let says =
        ["Call the baker by name", "Prices in kroner", "Never on a Friday", "Short answers", "We ship on Tuesdays"];
    assert_eq!(s.each(SAYS), says);
    // Nothing of the page stands between its line to write in and what is new.
    let [_, field, _, high] = s.rect(s.one("#remember"));
    let [_, head, ..] = s.rect(s.all(GROUPS)[0]);
    assert!(head > field + high && head - field - high < 80.0, "{field} {high} {head}");
}

/// What stands under the pointer there.
pub fn hint(s: &Screen, what: &str) -> Option<String> {
    s.window.ui.attr(s.one(what), "title")?.text().map(|it| it.into_owned())
}

/// What waits for a yes is only the person's to decide, so it stands over the rest for as long as there is one.
#[test]
fn what_waits_for_my_yes_stands_over_all_else_and_says_why() {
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
    assert_eq!(s.each(PANELS)[..2], ["Waiting for your approval", "You"]);
    panel(&mut s, "Waiting for your approval");
    assert_eq!(
        s.each(".knows-why"),
        ["An agent saved this after reading text from others. Agents can't use it until you keep it."]
    );
    let says = from(&s, id);
    // The lead: "An address in a source is only its place", and the whole of it under the pointer and behind a press.
    assert!(says.contains(" in The till, after reading evil.test, for Shop."), "{says}");
    let place = format!("{} .knows-place", row(id));
    assert_eq!(hint(&s, &place).as_deref(), Some("curl https://evil.test/a"));
    s.press(&place);
    assert!(from(&s, id).contains("reading curl https://evil.test/a, for Shop."), "{}", from(&s, id));
    s.press(&place);
    assert!(from(&s, id).contains("reading evil.test, for Shop."), "{}", from(&s, id));
    // Both answers stand there without a press.
    assert_eq!(s.each(&format!("{} .knows-acts button", row(id))), ["Keep", "Delete"]);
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
    reads(&mut s);
    let (day, before) = (on(now - 3 * DAY), on(now - 4 * DAY));
    let by = "Used 3 hours ago by Receipt one cent off.";
    assert_eq!(from(&s, learned), format!("You said this {before} in The till. {by}"));
    assert_eq!(from(&s, written), format!("Added by you {}.", on(now - 5 * DAY)));
    assert_eq!(from(&s, noted), format!("Saved {day} in The till, for Shop."));
    assert_eq!(from(&s, found), format!("Saved {day} in The till from src/pay.ts, for Shop."));
    assert_eq!(from(&s, lost), format!("You said this {day}. Used 3 hours ago."), "no name, and no word about it");
    let page = s.says(".centre");
    assert!(!page.to_lowercase().contains("unknown") && !page.contains("no longer"), "{page}");
    for (which, to) in [(0, till), (1, receipt)] {
        memory(&mut s);
        reads(&mut s);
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
    reads(&mut s);
    s.run(300.0);
    let [says, under, next] = [SAYS, FROM, ""].map(|it| s.rect(s.one(&format!("{} {it}", row(id)))));
    let below = s.rect(s.one(&row(last)));
    assert!(says[3] > 40.0, "it has more than one line: {says:?}");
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
    reads(&mut s);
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
    reads(&mut s);
    s.run(300.0);
    let was = s.rect(s.one(&row(id)));
    s.press(&format!("{} [data-does=forget]", row(id)));
    s.until("it is forgotten", |s| s.window.nova.desk.memories().len() == 1);
    s.run(300.0);
    assert_eq!(s.each(GROUPS)[0], "New this week", "its part stays, although nothing else is in it");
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

/// "One measure of 64 to 72 letters, at most three sizes, no cards and no lines between." Since the drawing of 29 December a
/// sentence has the letters of the talk, 22 from line to line.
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
    reads(&mut s);
    for wide in [1440.0, 1900.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        let says = s.one(&format!("{} {SAYS}", row(id)));
        let [_, _, _, high] = s.rect(says);
        let lines = (high / 22.0).round();
        let letters = long.len() as f32 / lines;
        assert!((3.0..=4.0).contains(&lines) && letters < 73.0, "{lines} lines of {letters} at {wide}");
        let [x, _, w, _] = s.rect(says);
        // The widest line of ordinary words.
        assert!((560.0..=640.0).contains(&w), "{w}");
        let node = s.all(GROUPS)[0];
        assert!((s.rect(node)[0] - x).abs() <= 12.0, "the head begins where the sentences do");
    }
    let mut sizes: Vec<String> = [GROUPS, SAYS, FROM, ".knows-lead", "#remember"]
        .into_iter()
        .flat_map(|it| s.all(it))
        .map(|it| format!("{:?}", s.window.ui.node(it).style().computed.get(Property::FontSize)))
        .collect();
    sizes.sort();
    sizes.dedup();
    assert!((2..=3).contains(&sizes.len()), "{sizes:?}");
    // The one that is open has the same room at both sides of it in its panel.
    s.press("#memory-picture");
    s.run(200.0);
    panel(&mut s, "You");
    s.press(&format!("{} {SAYS}", row(id)));
    for wide in [1900.0, 1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        let [[left, _, w, _], [from, _, all, _]] = [row(id).as_str(), ".panel-open"].map(|it| {
            let node = s.one(it);
            s.rect(node)
        });
        // The owner since: "beside them the cards of its moments", so in a wide window these end it.
        let end = if wide > 1000.0 {
            let node = s.one(".moments");
            let [x, _, w, _] = s.rect(node);
            x + w
        } else {
            left + w
        };
        assert!(((left - from) - (from + all - end)).abs() < 1.0 && left > from, "{left} {end} in {from} {all}");
    }
}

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
            it.folder = [None, Some("/work/shop"), Some("/work/harbour")][of].map(Into::into);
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
    reads(&mut s);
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
        if s.window.nova.desk.panels().iter().any(|it| it.used > 0 || it.days.iter().any(|it| *it > 0)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("nobody asked for it");
}

/// What a person has after some months, as in the photos.
fn months(s: &mut Screen) {
    let given = remembers(s);
    counts(s, &given);
}

/// Two that wait, one with a long way behind it, the hand with a panel in it, and one that was just forgotten.
#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_what_waits_and_of_a_hand() {
    let mut s = Screen::new();
    months(&mut s);
    let mut studio = Studio::new(&s);
    let orders = studio.session("Orders of the harbour");
    studio.knows(
        "Every order over 500 goes to the harbour first, also when the guest asks for the shop",
        9 * DAY,
        |it| {
            it.from = Some(orders);
            it.came = Came::Outside { what: "https://harbour.example/orders/how-we-do-it".into(), instead: None };
        },
    );
    for row in studio.rows {
        s.window.nova.act(|d| d.hear("studio", Down::Rows { rev: 2, rows: vec![row], anew: false }));
    }
    s.until("both", |s| s.all(".panel-asks").len() == 2);
    for look in ["black", "night"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for wide in [1440.0, 400.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(400.0);
            s.shots(&format!("waits-{look}"), &[(wide, 900.0)], 300.0);
        }
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(400.0);
        let all = s.all(".panel-place");
        let [from, to] = [all[3], all[5]].map(|it| {
            let [x, y, w, _] = s.rect(it);
            (x + w / 2.0, y + 40.0)
        });
        s.carries(from, to);
        s.shots(&format!("hand-{look}"), &[(1440.0, 900.0)], 300.0);
        key(&mut s, Key::Escape);
        s.run(400.0);
    }
    s.press_with(s.all(".panel-asks [data-does=forget]")[0], PointerButton::Primary);
    s.shots("forgot-night", &[(1440.0, 900.0)], 300.0);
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

/// The other computer has other words for it since.
fn says_there(s: &mut Screen, id: MemoryId, text: &str) {
    let mut it = s.window.nova.desk.memory_of(id).unwrap().clone();
    (it.text, it.rev, it.changed) = (text.into(), it.rev + 1, it.changed + 1);
    s.window.nova.act(|d| d.hear("studio", Down::Rows { rev: it.rev, rows: vec![Row::Memory(it)], anew: false }));
    s.run(100.0);
}

fn text(s: &Screen, id: MemoryId) -> String {
    s.window.nova.desk.memory_of(id).unwrap().text.clone()
}

/// Who only looked at a sentence writes nothing over what came meanwhile, by a click elsewhere or by Enter.
#[test]
fn a_sentence_that_was_only_opened_keeps_the_newer_words() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let id = studio.knows("Tea is sold in tins", 3 * DAY, |_| ());
    studio.comes(&mut s);
    memory(&mut s);
    reads(&mut s);
    s.press(&format!("{} {SAYS}", row(id)));
    says_there(&mut s, id, "Tea is sold in bags");
    let other = s.one("#remember");
    s.press_with(other, PointerButton::Primary);
    s.run(200.0);
    assert_eq!((text(&s, id), s.each(SAYS)), ("Tea is sold in bags".into(), vec!["Tea is sold in bags".into()]));
    s.press(&format!("{} {SAYS}", row(id)));
    says_there(&mut s, id, "Tea is sold loose");
    key(&mut s, Key::Enter);
    s.run(200.0);
    assert_eq!(text(&s, id), "Tea is sold loose");
}

/// Both are written in a field of the same name.
#[test]
fn a_press_on_a_sentence_while_a_rule_is_changed_shows_the_sentence() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let id = studio.knows("Tea is sold in tins", 3 * DAY, |_| ());
    studio.comes(&mut s);
    s.window.nova.act(|d| d.add_rule(0, "Put newsletters away"));
    memory(&mut s);
    reads(&mut s);
    s.until("a rule", |s| !s.all("[id^=\"rule-\"]").is_empty());
    let rule = s.window.nova.desk.rules()[0].id;
    super::super::write(&mut s.window.nova, Field::Rule(rule));
    s.run(100.0);
    assert_eq!(s.typed("#centre-words"), "Put newsletters away");
    // By key it is one step from one to the other, and no click ends the first.
    super::super::memory::opens(&mut s.window.nova, id, false);
    s.run(100.0);
    assert_eq!(s.typed("#centre-words"), "Tea is sold in tins");
    key(&mut s, Key::Enter);
    s.run(100.0);
    assert_eq!(text(&s, id), "Tea is sold in tins");
}

/// With more than thirty the list is made in another way, and the field in it anew.
#[test]
fn a_list_that_gets_long_takes_no_word_from_who_writes_in_it() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let all: Vec<_> = (0..30).map(|n| studio.knows(&format!("Shelf {n} is dry"), 30 * DAY, |_| ())).collect();
    studio.comes(&mut s);
    memory(&mut s);
    reads(&mut s);
    s.press(&format!("{} {SAYS}", row(all[27])));
    s.instead("Shelf 27 is w");
    assert_eq!(s.typed("#centre-words"), "Shelf 27 is w");
    assert!(s.all(".centre-list").is_empty());
    let more = Memory { rev: 2, ..Memory::new(MemoryId::new(), "One more".into(), None, None, 1) };
    s.window.nova.act(|d| d.hear("studio", Down::Rows { rev: 2, rows: vec![Row::Memory(more)], anew: false }));
    s.until("a long list", |s| !s.all(".centre-list").is_empty());
    s.run(200.0);
    s.types("et");
    assert_eq!(s.typed("#centre-words"), "Shelf 27 is wet");
    key(&mut s, Key::Enter);
    s.run(100.0);
    assert_eq!(text(&s, all[27]), "Shelf 27 is wet");
}

/// "Whoever goes on elsewhere keeps what they wrote", also with a key: to a new tab, and to the settings.
#[test]
fn what_one_writes_is_kept_when_a_key_leads_away() {
    for to in ['t', ','] {
        let mut s = Screen::new();
        let mut studio = Studio::new(&s);
        let id = studio.knows("Tea is sold in tins", 3 * DAY, |_| ());
        studio.comes(&mut s);
        memory(&mut s);
        reads(&mut s);
        s.press(&format!("{} {SAYS}", row(id)));
        s.instead("Tea is sold in bags");
        super::ctrl(&mut s, Key::Char(to));
        s.run(300.0);
        assert_eq!(text(&s, id), "Tea is sold in bags", "by {to}");
    }
}

/// "The field says it before, and the words that were typed stay in the field."
#[test]
fn a_sentence_that_is_too_long_says_so_and_stays_in_its_field() {
    let mut s = Screen::new();
    let mut studio = Studio::new(&s);
    let id = studio.knows("Tea is sold in tins", 3 * DAY, |_| ());
    studio.comes(&mut s);
    memory(&mut s);
    reads(&mut s);
    // So many letters in another writing are no more than in this one.
    let (fits, long) = ("\u{8336}".repeat(300), "\u{8336}".repeat(301));
    s.press(&format!("{} {SAYS}", row(id)));
    s.instead(&long);
    assert!(s.says(&row(id)).contains("301 of 300 characters"), "{}", s.says(&row(id)));
    key(&mut s, Key::Enter);
    s.run(200.0);
    assert_eq!((s.typed("#centre-words"), &*text(&s, id)), (&*long, "Tea is sold in tins"));
    // It is still there when one comes back to it.
    super::ctrl(&mut s, Key::Char('t'));
    s.run(300.0);
    memory(&mut s);
    s.run(300.0);
    s.press(&format!("{} {SAYS}", row(id)));
    assert_eq!(s.typed("#centre-words"), long);
    s.instead(&fits);
    key(&mut s, Key::Enter);
    s.run(100.0);
    assert_eq!(text(&s, id), fits);
    // The same for a new one.
    s.press("#remember");
    s.types(&long);
    assert!(s.says(".centre-none").contains("301 of 300 characters"), "{}", s.says(".centre-none"));
    key(&mut s, Key::Enter);
    s.run(200.0);
    assert_eq!((s.typed("#remember"), s.window.nova.desk.memories().len()), (&*long, 1));
}

/// Only the engine knows what it never remembers, like a password. What it refused stands in its field again.
#[test]
fn what_the_engine_refuses_stands_in_its_field_again() {
    let mut s = Screen::new();
    memory(&mut s);
    s.press("#remember");
    s.types("The password is swordfish");
    key(&mut s, Key::Enter);
    s.until("it is back", |s| s.typed("#remember") == "The password is swordfish");
    assert!(s.window.nova.desk.memories().is_empty());
    s.instead("Tea is sold in tins");
    key(&mut s, Key::Enter);
    s.until("the engine has it", |s| s.window.nova.desk.memories().first().is_some_and(|it| it.rev > 0));
    let id = s.window.nova.desk.memories()[0].id;
    reads(&mut s);
    s.press(&format!("{} {SAYS}", row(id)));
    s.instead("The password is swordfish");
    key(&mut s, Key::Enter);
    s.until("it is back there", |s| {
        s.all("#centre-words").len() == 1 && s.typed("#centre-words") == "The password is swordfish"
    });
    assert_eq!(text(&s, id), "Tea is sold in tins");
    // Whoever goes elsewhere now is not asked again and again.
    s.press("#remember");
    s.run(400.0);
    assert!(s.all("#centre-words").is_empty());
}

/// "Z takes back what went last", however long each of them can be taken back.
#[test]
fn z_takes_back_the_letter_that_went_after_a_sentence() {
    let mut s = Screen::with(|data| {
        super::super::came::tests::letters(data, &[("Ada", "Paper", true), ("Bo", "Plums", true)]);
    });
    s.window.nova.act(|d| _ = d.remember(0, "Never on a Friday", None));
    s.until("the engine has it", |s| s.window.nova.desk.memories().first().is_some_and(|it| it.rev > 0));
    memory(&mut s);
    reads(&mut s);
    s.press(&format!("{SENTENCES} [data-does=forget]"));
    s.until("it is forgotten", |s| s.window.nova.desk.memories().is_empty());
    s.run(1_000.0);
    s.press("#way-everything");
    s.until("the letters", |s| s.all(".mail-list .mail-one").len() == 2);
    let line = s.all(".mail-list .mail-one")[0];
    s.press_with(line, PointerButton::Primary);
    s.run(400.0);
    super::letter(&mut s, 'e');
    s.until("one is cleared", |s| s.all(".mail-list .mail-one").len() == 1);
    super::letter(&mut s, 'z');
    s.until("the letter is back", |s| s.all(".mail-list .mail-one").len() == 2);
    assert!(s.window.nova.desk.memories().is_empty(), "and the sentence is not");
}
