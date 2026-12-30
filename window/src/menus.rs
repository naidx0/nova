//! What drop-downs cost on their way, and what one sees of them, on a screen of 120 pictures a second.

use nova_desk::{HERE, View};
use nova_model::{Body, Down, Item, ItemId, ThingId};
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Modifiers, NodeId, Pointer, PointerButton};

use crate::control::came::tests::{letters, opens};
use crate::plenty::{everybody_and, plans};
use crate::talk::tests::hears;
use crate::tests::Screen;

const OPEN: &str = ".pop:not(.closing), .sheet:not(.bye)";
const ANY: &str = ".pop, .sheet";
/// More than any of them takes on its way.
const PICTURES: usize = 40;

/// The agent goes on writing, a piece ten times a second.
struct Writes {
    thing: ThingId,
    item: ItemId,
    at: u64,
}

impl Writes {
    fn begins(s: &mut Screen) -> Self {
        let (thing, item, text) = (s.window.nova.here().unwrap(), ItemId::new(), String::from("Here it is. "));
        let at = text.len() as u64;
        let body = Body::Words { text, done: false };
        let new = Item {
            id: item,
            thing,
            n: 10_000,
            rev: 10_000,
            at: s.window.nova.desk.now(),
            run: None,
            stands: None,
            body,
        };
        let down = Down::Items { thing, rev: 10_000, items: vec![new], older: None, anew: false };
        s.window.nova.act(|d| d.hear(HERE, down));
        Self { thing, item, at }
    }

    fn goes_on(&mut self, s: &mut Screen) {
        let text = String::from("the reader takes a piece at once ");
        let (thing, item, at) = (self.thing, self.item, self.at);
        self.at += text.len() as u64;
        s.window.nova.hear(HERE, vec![Down::Grow { thing, item, at, text }]);
        s.pictures.invalidate();
    }
}

/// Each opens and closes three times, by hand, while an agent writes. Three of them lie over its long talk; those of Usage
/// and of the Inbox lie over these. A line for each picture, as `halves-talk.tsv` has it: what moves, which picture, whether
/// it was drawn, the boxes laid out, ms of work, ms of drawing, where the menu is and how much of it one sees.
/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "numbers to look at"]
fn measures_of_the_menus() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = everybody_and(|data| {
        letters(data, &[("Cleo", "Plums", true), ("Ada", "Pears", true), ("Bo", "Apples", true)]);
    });
    plans(&mut s);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let long: String = (1..80)
        .map(|n| format!("Part {n}. The till takes the order once now, and a second press while it is on its way does nothing, which is what the shop asked for in the letter of Monday.\n\n"))
        .collect();
    // These sessions are known only to the window, so what is in one is told to the window too.
    let talk = s.window.nova.desk.things().find(|it| it.name == "Letter 0").unwrap().id;
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    // Its engine answers once that it has nothing of it, and that may come later than this.
    let stands = |s: &Screen| s.says(".answer").contains("Part 79");
    let mut rests = 0;
    for _ in 0..100 {
        if stands(&s) {
            rests += 1;
        } else {
            rests = 0;
            hears(&mut s, [Body::Words { text: long.clone(), done: true }]);
        }
        if rests > 20 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.run(16.0);
    }
    assert!(stands(&s), "the long talk does not stay: {:?}", s.says(".talk"));
    s.window.rate.screen = 120.0;
    s.run(1500.0);
    let here = s.window.nova.here().unwrap();
    let mut writes = Writes::begins(&mut s);
    s.run(400.0);
    s.image();
    let mut out = String::new();
    let mut films = |s: &mut Screen, name: &str, on: NodeId, button: PointerButton| {
        for _ in 0..3 {
            for (does, opens) in [("opens", true), ("closes", false)] {
                let (at, button) = if opens || button == PointerButton::Primary {
                    (on, button)
                } else {
                    // The place it was called at has no second press of its own.
                    (s.one(".talk"), PointerButton::Primary)
                };
                let ((x, y), pointer, mods) = (s.middle(at), Pointer::default(), Modifiers::default());
                s.does(InputEvent::PointerMove { x, y, pointer, mods });
                s.moment();
                s.pictures.invalidate();
                let mut comes_and_goes = false;
                for n in 0..PICTURES {
                    // The first two have the most to do, and `press_with` would let them go by.
                    if n == 0 {
                        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
                    } else if n == 1 {
                        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
                    }
                    if n % 12 == 0 {
                        writes.goes_on(s);
                    }
                    let it = s.moment();
                    let at = s.all(ANY).last().map_or(String::new(), |menu| {
                        let [x, y, w, h] = s.seen(*menu);
                        let much = s.window.ui.node(*menu).style().computed.number(Property::Opacity).unwrap_or(1.0);
                        comes_and_goes |= much > 0.1 && much < 0.9;
                        format!("{x:.2} {y:.2} {w:.2} {h:.2} {much:.2}")
                    });
                    out += &format!(
                        "{name} {does}\t{n}\t{}\t{}\t{:.2}\t{:.2}\t{at}\n",
                        u8::from(it.drawn),
                        it.laid,
                        it.works,
                        it.draws
                    );
                }
                assert_eq!(!s.all(OPEN).is_empty(), opens, "{name} {does}");
                assert!(comes_and_goes, "{name} {does}: nothing of its way was measured");
                s.run(200.0);
            }
        }
    };
    let plus = s.one(&format!("#plus-{here}"));
    films(&mut s, "menu of the box", plus, PointerButton::Primary);
    let model = s.one(&format!("#model-{here}"));
    films(&mut s, "list of models", model, PointerButton::Primary);
    let session = s.one(".session.on");
    films(&mut s, "menu of a session", session, PointerButton::Secondary);
    // What it wrote on the way is what one sees by now.
    let says = s.says(".talk");
    assert!(says.contains("the reader takes a piece at once"), "they lay over something else: {says:?}");
    s.press("#usage");
    // The engine knows of no plans, and says so once more when somebody looks.
    let mut rests = 0;
    for _ in 0..200 {
        rests = if s.all(".usage-plan-head [aria-haspopup]").is_empty() { 0 } else { rests + 1 };
        if rests == 0 {
            plans(&mut s);
        } else if rests > 20 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.run(16.0);
    }
    s.run(800.0);
    let plan = s.all(".usage-plan-head [aria-haspopup]")[0];
    films(&mut s, "menu in Usage", plan, PointerButton::Primary);
    opens(&mut s);
    s.until("its letters", |s| s.all(".mail-one").len() == 3);
    s.run(800.0);
    let groups = s.one("#grouped-by");
    films(&mut s, "menu in the Inbox", groups, PointerButton::Primary);
    std::fs::write(folder.join("menus.tsv"), out).unwrap();
}
