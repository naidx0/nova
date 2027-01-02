//! What opens because of a press opens at what was pressed: near it, lined up with it or with its line, over neither of the two,
//! and whole inside the window. The small question first, which stood in the middle of the window whoever asked.

use nova_desk::{Hold, Onto, Side, View};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton};

use crate::control::orchard::Orchard;
use crate::control::tests::connected;
use crate::float::Ask;
use crate::tests::Screen;

pub const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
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
    let over =
        |[bx, by, bw, bh]: [f32; 4]| x < bx + bw - 0.5 && bx < x + w - 0.5 && y < by + bh - 0.5 && by < y + h - 0.5;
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

pub fn sized(s: &mut Screen, (wide, high): (f32, f32)) {
    s.window.ui.set_viewport(wide, high, 1.0);
    s.run(500.0);
}

pub fn has_keys(s: &Screen, what: &str) -> bool {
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

/// The head of a page in Connections stays at its top, and nobody presses what lies behind that.
fn out_from_the_head(s: &mut Screen, node: NodeId) {
    let head = s.one(".shop-open > .shop-of");
    let (end, y) = (s.rect(head)[1] + s.rect(head)[3], s.rect(node)[1]);
    if y < end {
        let ui = &mut s.window.ui;
        let all: Vec<_> = ui.ancestors(node).collect();
        let scroll = all.into_iter().find(|it| ui.max_scroll(*it).y > 0.0).expect("the page rolls");
        let to = ui.node(scroll).scroll.y - (end - y);
        ui.scroll_to(scroll, 0.0, to, stencil_ui::ScrollBehavior::Instant);
        s.run(100.0);
    }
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
        s.every();
        for to in [stencil_ui::ScrollBlock::Start, stencil_ui::ScrollBlock::Center, stencil_ui::ScrollBlock::End] {
            let button = s.one("#connect-linear");
            s.window.ui.scroll_into_view(button, to);
            s.run(400.0);
            out_from_the_head(&mut s, button);
            let was = presses(&mut s, "#connect-linear");
            s.run(300.0);
            assert_eq!(s.says(".yes-title"), "Connect Linear?");
            stands_at(&mut s, &was);
            assert!(has_keys(&s, "#yes"), "{size:?}: it can be taken back, so Enter is the filled one");
            s.key(Key::Escape, PLAIN);
            s.run(500.0);
            assert!(s.all(".yes-all").is_empty() && s.window.nova.went.is_empty());
            assert!(has_keys(&s, "#connect-linear"), "{size:?}: and afterwards what was pressed");
        }
    }
}

/// In one half of a window the question stays in that half.
#[test]
fn in_a_half_of_the_window_it_keeps_to_that_half() {
    let site = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    let mut s = Screen::new();
    sized(&mut s, (1440.0, 900.0));
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let talk = s.window.nova.here().unwrap();
    connected(&mut s);
    s.every();
    for side in [Side::Left, Side::Right] {
        let pane = s.window.nova.desk.tab().unwrap().pane_of(View::Connections).expect("Connections");
        s.window.nova.act(|d| d.put_down(Hold::Thing(talk), Onto::Pane(pane, side)));
        s.run(700.0);
        let button = s.one("#connect-linear");
        let half = s.window.ui.closest(button, ".pane").expect("its half");
        let [x, _, w, _] = s.rect(half);
        assert!(w < 800.0 && s.all(".pane").len() == 2, "{side:?}: {w}");
        s.window.ui.scroll_into_view(button, stencil_ui::ScrollBlock::Center);
        s.run(300.0);
        let was = presses(&mut s, "#connect-linear");
        s.run(400.0);
        stands_at(&mut s, &was);
        let [sx, _, sw, _] = s.rect(s.one(".sheet:not(.bye)"));
        assert!(sx >= x && sx + sw <= x + w, "{side:?}: {sx} {sw} in {x} {w}");
        s.key(Key::Escape, PLAIN);
        s.run(400.0);
    }
}

/// By key the button that has the keyboard is what was pressed.
#[test]
fn by_key_it_opens_at_what_has_the_keyboard() {
    let site = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    let mut s = Screen::new();
    connected(&mut s);
    s.every();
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
        s.every();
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
    sized(&mut s, (480.0, 800.0));
    connected(&mut s);
    s.every();
    s.run(300.0);
    let button = s.one("#connect-linear");
    s.window.ui.scroll_into_view(button, stencil_ui::ScrollBlock::Center);
    s.run(400.0);
    s.press("#connect-linear");
    s.run(300.0);
    let all: Vec<_> = s.window.ui.ancestors(button).collect();
    let scroll = all.into_iter().find(|it| s.window.ui.max_scroll(*it).y > 100.0).expect("the page rolls");
    let top = s.window.ui.node(scroll).scroll.y;
    s.window.ui.scroll_to(scroll, 0.0, top - 40.0, stencil_ui::ScrollBehavior::Instant);
    s.run(100.0);
    let now = was(&mut s, "#connect-linear");
    stands_at(&mut s, &now);
    let end = s.window.ui.max_scroll(scroll).y;
    let to = if top > end / 2.0 { 0.0 } else { end };
    s.window.ui.scroll_to(scroll, 0.0, to, stencil_ui::ScrollBehavior::Instant);
    s.run(500.0);
    let [_, y, _, h] = s.rect(button);
    assert!(y > 800.0 || y + h < 0.0, "it is out of sight: {y}");
    assert!(s.all(".yes-all").is_empty(), "{}", s.text());
}

/// Nobody scrolled it away: the window got smaller, or the search that it was pressed in made way. What was not answered is still
/// asked then, whole in the window, and it is at its button again as soon as that is there.
#[test]
fn a_question_outlives_what_it_stood_at() {
    fn whole(s: &mut Screen) {
        let open = s.one(".sheet:not(.bye):has(.yes-all)");
        let ([x, y, w, h], ui) = (s.rect(open), &s.window.ui);
        let (wide, high) = (ui.viewport.w, ui.viewport.h);
        assert!(x >= 0.0 && y >= 0.0 && x + w <= wide && y + h <= high, "{x} {y} {w} {h} in {wide} {high}");
    }
    let site = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    // Among the last of them, so that there is room for a smaller window over it.
    nova_desk::services::pretend("Stripe", &site.link());
    let mut s = Screen::new();
    sized(&mut s, (480.0, 800.0));
    connected(&mut s);
    s.every();
    let button = s.one("#connect-stripe");
    s.window.ui.scroll_into_view(button, stencil_ui::ScrollBlock::End);
    s.run(400.0);
    s.press("#connect-stripe");
    s.run(300.0);
    let low = s.rect(button)[1] - 10.0;
    sized(&mut s, (480.0, low));
    let [_, y, _, h] = s.rect(button);
    assert!(low > 200.0 && y + h / 2.0 > low, "it is out of sight: {y} in {low}");
    assert_eq!(s.says(".yes-title"), "Connect Stripe?");
    whole(&mut s);
    s.run(500.0);
    assert_eq!(s.says(".yes-title"), "Connect Stripe?", "nor does it go later");
    sized(&mut s, (480.0, 800.0));
    let now = was(&mut s, "#connect-stripe");
    stands_at(&mut s, &now);
    s.key(Key::Escape, PLAIN);
    s.run(500.0);
    assert!(s.all(".yes-all").is_empty());

    for size in SIZES {
        sized(&mut s, size);
        s.press("#find");
        s.types("linear");
        s.run(300.0);
        s.press("#find-linear");
        s.run(1_000.0);
        assert!(s.all(".find").is_empty(), "the search made way");
        assert_eq!(s.says(".yes-title"), "Connect Linear?", "{size:?}");
        whole(&mut s);
        s.key(Key::Escape, PLAIN);
        s.run(500.0);
        assert!(s.all(".yes-all").is_empty() && s.window.nova.went.is_empty());
    }
}

/// A row that is one button over all of its width says "Connect" at its end. What opens is at the half where one pressed.
#[test]
fn on_a_wide_row_it_opens_at_the_half_that_was_pressed() {
    let mut s = Screen::new();
    sized(&mut s, (1440.0, 900.0));
    s.press("#control");
    s.until("what one can connect", |s| !s.all("#connect-mail").is_empty());
    s.run(300.0);
    for right in [true, false] {
        let was = was(&mut s, "#connect-mail");
        let [x, y, w, h] = was.at;
        assert!(w > 700.0, "the row is one button: {w}");
        let at = if right { x + w - 30.0 } else { x + 30.0 };
        s.press_at(at, y + h / 2.0, PointerButton::Primary);
        s.run(300.0);
        assert_eq!(s.says(".yes-title"), "Connect a mailbox?");
        stands_at(&mut s, &was);
        let open = s.one(".sheet:not(.bye):has(.yes-all)");
        let [ox, _, ow, _] = s.rect(open);
        assert!(ox <= at && at <= ox + ow, "pressed at {at}, and it opened from {ox} to {}", ox + ow);
        s.key(Key::Escape, PLAIN);
        s.run(500.0);
    }
}

/// What can be taken back has Enter on the filled button. What goes for good, gives rights or hands something out has it on the
/// quiet one, and so a quick Enter does none of it.
#[test]
fn enter_gives_nothing_away_and_deletes_nothing() {
    for grave in [false, true] {
        let mut s = Screen::new();
        s.window.nova.yes_or_no(Ask {
            title: "Shop".into(),
            yes: "Does",
            grave,
            does: Box::new(|n, yes| {
                n.tell("Did it");
                yes.ends(n, Ok(()));
            }),
            ..Ask::default()
        });
        s.run(300.0);
        assert!(has_keys(&s, if grave { "#yes-no" } else { "#yes" }), "{grave}");
        s.key(Key::Enter, PLAIN);
        s.run(200.0);
        assert_eq!(s.window.nova.note().is_some(), !grave);
    }
    let mut s = Screen::new();
    s.say("say Keep this");
    s.until("an answer", |s| s.says(".answer").contains("Keep this"));
    let id = s.window.nova.here().unwrap();
    let row = crate::left::line_of(&s.window.nova, id);
    s.press_with(s.one(&format!("#{row}")), PointerButton::Secondary);
    s.choose("Delete");
    s.run(300.0);
    assert!(has_keys(&s, "#delete-no"), "{}", s.text());
    s.key(Key::Enter, PLAIN);
    s.run(300.0);
    assert!(s.window.nova.desk.thing(id).is_some() && s.all("#delete-no").is_empty());
}

/// Nobody pressed for it, so no place is its own.
#[test]
fn what_comes_by_itself_stands_in_the_middle() {
    for (wide, high) in SIZES {
        let mut s = Screen::new();
        sized(&mut s, (wide, high));
        s.window.nova.yes_or_no(Ask { title: "Shop".into(), yes: "Connect", by_itself: true, ..Ask::default() });
        s.run(400.0);
        let [x, y, w, h] = s.rect(s.one(".sheet:not(.bye)"));
        assert!((x + w / 2.0 - wide / 2.0).abs() < 2.0 && y > 0.0 && y + h < high, "{x} {y} {w} {h} in {wide}");
        assert!(s.all(".at-press").is_empty());
    }
}

/// The list is a column of the window, or a sheet of its own where the window is narrow.
fn list(s: &mut Screen) {
    if s.all("#list-more").is_empty() {
        s.press("#fold");
        s.run(400.0);
    }
}

/// A button in a sheet that makes way is gone, and then it is the button of that sheet.
fn or_the_list(s: &mut Screen, was: Was) -> Was {
    if s.all(&was.what).is_empty() { self::was(s, "#fold") } else { was }
}

fn closes(s: &mut Screen) {
    for _ in 0..4 {
        if s.all(OPEN).is_empty() {
            return;
        }
        s.key(Key::Escape, PLAIN);
        s.run(400.0);
    }
    assert!(s.all(OPEN).is_empty(), "{}", s.text());
}

/// Whoever adds something that opens in the middle of the window although it was pressed for finds it here.
#[test]
fn whatever_a_press_opens_opens_at_what_was_pressed() {
    let site = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    let mut wrong = vec![];
    for size in SIZES {
        let mut s = with_an_agent();
        sized(&mut s, size);
        s.say("say Hello");
        s.until("an answer", |s| s.says(".answer").contains("Hello"));
        let id = s.window.nova.here().unwrap();
        for says in ["Open folder", crate::left::bring::NAME] {
            list(&mut s);
            let was = presses(&mut s, "#list-more");
            s.run(300.0);
            wrong.extend(wrongs(&mut s, &was));
            s.choose(says);
            s.run(500.0);
            let was = or_the_list(&mut s, was);
            wrong.extend(wrongs(&mut s, &was).into_iter().map(|it| format!("{says}: {it}")));
            closes(&mut s);
        }
        // With the right button the row is what was pressed, and its menu stands at the pointer.
        list(&mut s);
        let row = format!("#{}", crate::left::line_of(&s.window.nova, id));
        let was = self::was(&mut s, &row);
        s.press_with(s.one(&row), PointerButton::Secondary);
        s.choose("Delete");
        s.run(400.0);
        let was = or_the_list(&mut s, was);
        wrong.extend(wrongs(&mut s, &was).into_iter().map(|it| format!("Delete: {it}")));
        closes(&mut s);
        s.sheet("agents");
        s.window.ui.scroll_into_view(s.one("#import-sessions"), stencil_ui::ScrollBlock::Center);
        s.run(400.0);
        let was = presses(&mut s, "#import-sessions");
        s.run(500.0);
        wrong.extend(wrongs(&mut s, &was).into_iter().map(|it| format!("Import: {it}")));
        assert_eq!(s.all(".bring-sheet").len(), 1);
        closes(&mut s);
        // The settings that it came from are there again, and go by the same key.
        assert_eq!(s.all(".settings-page").len(), 1);
        s.key(Key::Escape, PLAIN);
        s.run(400.0);
        connected(&mut s);
        let was = of_its_menu(&mut s, "Sign out");
        wrong.extend(wrongs(&mut s, &was).into_iter().map(|it| format!("Sign out: {it}")));
        closes(&mut s);
        s.every();
        let all = s.all("[id^=\"connect-\"]");
        let all: Vec<_> =
            all.into_iter().filter_map(|it| Some(s.window.ui.attr(it, "id")?.text()?.into_owned())).collect();
        assert!(all.len() > 5, "{all:?}");
        let mut asked = 0;
        // Gmail asks nothing, its page of passwords comes.
        for what in all.iter().filter(|it| !it.contains("mail")).map(|it| format!("#{it}")) {
            let what = what.as_str();
            s.window.ui.scroll_into_view(s.one(what), stencil_ui::ScrollBlock::Center);
            s.run(400.0);
            let was = presses(&mut s, what);
            s.run(400.0);
            if !s.all(OPEN).is_empty() {
                asked += 1;
                wrong.extend(wrongs(&mut s, &was));
                closes(&mut s);
            }
        }
        assert!(asked > 5, "only {asked} of {all:?}");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The middle of the window is for what nobody pressed for, and for the search. All else asks `Nova::at_press`.
#[test]
fn nobody_else_names_the_middle_of_the_window() {
    fn all(at: &std::path::Path, found: &mut Vec<String>) {
        for it in std::fs::read_dir(at).unwrap().map(|it| it.unwrap().path()) {
            let name = it.to_string_lossy().replace('\\', "/");
            if it.is_dir() {
                all(&it, found);
            } else if name.ends_with(".rs") && !name.contains("tests") && !name.contains("/float/") {
                let words = std::fs::read_to_string(&it).unwrap();
                found.extend(words.lines().filter(|it| it.contains("Under::Window")).map(|it| format!("{name}: {it}")));
            }
        }
    }
    let mut found = vec![];
    all(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
    assert!(found.is_empty(), "{found:#?}");
}
