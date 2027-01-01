//! What opens because of a press opens at what was pressed: near it, lined up with it or with its line, over neither of the two,
//! and whole inside the window. The small question first, which stood in the middle of the window whoever asked.

use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton};

use crate::control::orchard::Orchard;
use crate::control::tests::connected;
use crate::tests::Screen;

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };
/// Whatever lies over the page because somebody asked for it, and is not on its way out.
const OPEN: &str = ".sheet:not(.bye):not(.from-foot-ways), body > .pop:not(.closing)";
/// So far from the line of what was pressed a thing may open.
const NEAR: f32 = 12.0;
/// So much air is between what opens and the edge of the window.
const EDGE: f32 = 8.0;

/// What was pressed, as it lay when it was pressed.
pub struct Was {
    what: String,
    at: [f32; 4],
    /// With the words that one needs to read for the answer.
    line: [f32; 4],
}

/// The smallest thing around it that has words which are no button's. Too high, and it is a page and no line.
fn line_of(s: &mut Screen, node: NodeId) -> [f32; 4] {
    let at = s.rect(node);
    let all: Vec<_> = s.window.ui.ancestors(node).collect();
    for it in all {
        let [x, y, w, h] = s.rect(it);
        if h > 200.0 {
            break;
        }
        let ui = &s.window.ui;
        let (mut left, mut words) = (vec![it], false);
        while let Some(it) = left.pop() {
            words |= ui.node(it).is_text() && !ui.text_content(it).trim().is_empty();
            if !ui.node(it).is_text() && !ui.matches(it, "button, [role=button]") {
                left.extend(ui.children(it).iter().copied());
            }
        }
        if words {
            return [x, y, w, h];
        }
    }
    at
}

pub fn was(s: &mut Screen, what: &str) -> Was {
    let node = s.one(what);
    Was { what: what.into(), at: s.rect(node), line: line_of(s, node) }
}

/// Presses it, and says where it lay.
pub fn presses(s: &mut Screen, what: &str) -> Was {
    let was = was(s, what);
    s.press(what);
    was
}

/// How far what is open now is from what was pressed, and every rule that it breaks.
pub fn wrongs(s: &mut Screen, was: &Was) -> Vec<String> {
    let Some(open) = s.all(OPEN).last().copied() else { return vec![format!("{}: nothing is open", was.what)] };
    let ([x, y, w, h], [lx, ly, lw, lh], [ax, ay, aw, ah]) = (s.rect(open), was.line, was.at);
    let (wide, high) = (s.window.ui.viewport.w, s.window.ui.viewport.h);
    let mut all = vec![];
    if x < 0.0 || y < 0.0 || x + w > wide + 0.5 || y + h > high + 0.5 {
        all.push("not whole in the window".to_owned());
    }
    let over = |[bx, by, bw, bh]: [f32; 4]| {
        x < bx + bw - 0.5 && bx < x + w - 0.5 && y < by + bh - 0.5 && by < y + h - 0.5
    };
    if over(was.at) {
        all.push("over what was pressed".to_owned());
    } else if over(was.line) {
        all.push("over its line".to_owned());
    }
    let apart = (ly - (y + h)).max(y - (ly + lh));
    if apart > NEAR {
        all.push(format!("{apart:.0} above or under it"));
    }
    let same = |a: f32, b: f32| (a - b).abs() < 1.5;
    let lined = same(x, ax) || same(x + w, ax + aw) || same(x, lx) || same(x + w, lx + lw);
    // Where the window ends it gives way.
    let gives_way = same(x, EDGE) || same(x + w, wide - EDGE);
    if !lined && !(gives_way && x < ax + aw && ax < x + w) {
        all.push(format!("no edge of it is one of {} or its line", was.what));
    }
    if !all.is_empty() {
        all.push(format!(
            "{wide} by {high}: {} at {ax:.0} {ay:.0} {aw:.0} {ah:.0}, line {lx:.0} {ly:.0} {lw:.0} {lh:.0}, opened {x:.0} {y:.0} {w:.0} {h:.0}",
            was.what
        ));
    }
    all
}

pub fn stands_at(s: &mut Screen, was: &Was) {
    let all = wrongs(s, was);
    assert!(all.is_empty(), "{all:#?}\n{}", s.text());
}

fn sized(s: &mut Screen, (wide, high): (f32, f32)) {
    s.window.ui.set_viewport(wide, high, 1.0);
    s.run(500.0);
}

fn has_keys(s: &Screen, what: &str) -> bool {
    s.window.ui.focused().is_some_and(|it| s.window.ui.matches(it, what))
}

/// Behind the dots of the row of a program.
fn of_its_menu(s: &mut Screen, says: &str) -> Was {
    const MORE: &str = "#open-program-1 [data-does=\"more\"]";
    if s.all(MORE).is_empty() {
        s.opens("#program-1");
        s.run(400.0);
    }
    let was = presses(s, MORE);
    s.choose(says);
    s.run(400.0);
    was
}

fn with_an_agent() -> Screen {
    let all = serde_json::json!([{"name": "antigravity", "label": "Antigravity", "version": "1.6.5", "signed_in": true,
        "says_who": false, "accounts": false, "models": ["old"], "sign_in": "echo login"}]);
    Screen::with(|data| std::fs::write(data.join("agents.json"), all.to_string()).unwrap())
}

/// "Desk sign out is popping up in the middle of the whole screen."
#[test]
fn to_sign_out_is_asked_at_the_row_and_says_of_what_and_where() {
    for size in SIZES {
        let mut s = with_an_agent();
        sized(&mut s, size);
        connected(&mut s);
        let was = of_its_menu(&mut s, "Sign out");
        let here = s.window.nova.desk.computers()[0].name.to_owned();
        assert_eq!(s.says(".yes-title"), format!("Sign out of Antigravity on {here}?"));
        assert_eq!(s.says("#yes"), "Sign out");
        stands_at(&mut s, &was);
        // A press beside it is a no.
        s.press_at(size.0 - 3.0, size.1 / 2.0, PointerButton::Primary);
        s.run(400.0);
        assert!(s.all(".yes-all").is_empty(), "{size:?}");
    }
}

#[test]
fn a_service_is_asked_about_at_its_button_also_far_down_the_page() {
    let site = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    for size in SIZES {
        let mut s = Screen::new();
        sized(&mut s, size);
        connected(&mut s);
        for to in [stencil_ui::ScrollBlock::Start, stencil_ui::ScrollBlock::Center, stencil_ui::ScrollBlock::End] {
            let button = s.one("#connect-linear");
            s.window.ui.scroll_into_view(button, to);
            s.run(400.0);
            let was = presses(&mut s, "#connect-linear");
            s.run(300.0);
            assert_eq!(s.says(".yes-title"), "Connect Linear?");
            stands_at(&mut s, &was);
            // An Enter that was meant for the press before gives nothing.
            assert!(has_keys(&s, "#yes-no"), "{size:?}: the safe answer has the keyboard");
            s.key(Key::Enter, PLAIN);
            s.run(500.0);
            assert!(s.all(".yes-all").is_empty() && s.window.nova.went.is_empty());
            assert!(has_keys(&s, "#connect-linear"), "{size:?}: and afterwards what was pressed");
        }
    }
}

/// By key the button that has the keyboard is what was pressed.
#[test]
fn by_key_it_opens_at_what_has_the_keyboard() {
    let site = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    let mut s = Screen::new();
    connected(&mut s);
    let button = s.one("#connect-linear");
    s.window.ui.scroll_into_view(button, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.window.ui.focus(button);
    s.key(Key::Tab, PLAIN);
    s.key(Key::Tab, Modifiers { shift: true, ..PLAIN });
    assert!(has_keys(&s, "#connect-linear"));
    let was = was(&mut s, "#connect-linear");
    s.key(Key::Enter, PLAIN);
    s.run(300.0);
    stands_at(&mut s, &was);
    s.key(Key::Escape, PLAIN);
    s.run(400.0);
    assert!(s.all(".yes-all").is_empty() && has_keys(&s, "#connect-linear"));
}

/// The second press of a double click lands where the first did. It is no answer, and nothing that answers lies there.
#[test]
fn a_double_click_answers_nothing() {
    let site = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    for size in SIZES {
        let mut s = Screen::new();
        sized(&mut s, size);
        connected(&mut s);
        let button = s.one("#connect-linear");
        s.window.ui.scroll_into_view(button, stencil_ui::ScrollBlock::Center);
        s.run(400.0);
        let (x, y) = s.middle(button);
        let (pointer, mods, button) = (Pointer::default(), PLAIN, PointerButton::Primary);
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        for clicks in [1, 2] {
            s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
            s.frame();
            s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
            s.run(80.0);
            if let Some(yes) = s.all(".sheet:not(.bye) #yes").first().copied() {
                let [bx, by, bw, bh] = s.rect(yes);
                assert!(!(bx..=bx + bw).contains(&x) || !(by..=by + bh).contains(&y), "{size:?}: under the pointer");
            }
        }
        s.run(500.0);
        assert!(s.window.nova.went.is_empty() && s.window.nova.desk.servers().is_empty(), "{size:?}");
    }
}

/// As a menu does: it closes when what it belongs to is not in sight any more, and goes along with it until then.
#[test]
fn it_goes_along_with_its_row_and_closes_when_that_is_out_of_sight() {
    let site = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    let mut s = Screen::new();
    connected(&mut s);
    let button = s.one("#connect-linear");
    s.window.ui.scroll_into_view(button, stencil_ui::ScrollBlock::Center);
    s.run(400.0);
    s.press("#connect-linear");
    s.run(300.0);
    let scroll = s.one(".centre-scroll");
    let top = s.window.ui.node(scroll).scroll.y;
    s.window.ui.scroll_to(scroll, 0.0, top - 40.0, stencil_ui::ScrollBehavior::Instant);
    s.run(100.0);
    let now = was(&mut s, "#connect-linear");
    stands_at(&mut s, &now);
    s.window.ui.scroll_to(scroll, 0.0, 0.0, stencil_ui::ScrollBehavior::Instant);
    s.run(500.0);
    let [_, y, ..] = s.rect(button);
    assert!(y > 900.0, "it is out of sight: {y}");
    assert!(s.all(".yes-all").is_empty(), "{}", s.text());
}
