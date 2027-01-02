use nova_desk::{Opens, Side, View};
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Physical, Pointer, PointerButton};

use super::{Ask, Writes};
use crate::start::Icon;
use crate::tests::Screen;

/// The words that go away by themselves lie over the foot under the pane in front, or over that pane when the foot is full,
/// and over nothing that one presses or types into.
fn lies_free(s: &mut Screen, when: &str) {
    for words in ["Pushed", "Its sessions stay in the list, and the folder stays on the disk as it is."] {
        s.window.nova.tell(words);
        s.run(400.0);
        assert_eq!(s.says(".note:not(.bye)"), words);
        let (note, pane) = (s.one(".note:not(.bye)"), s.one(".pane.on"));
        let ([x, y, w, h], [px, py, pw, ph]) = (s.rect(note), s.rect(pane));
        let (in_pane, window) = (y >= py && y + h <= py + ph, s.window.ui.viewport.h);
        assert!(
            x >= px && x + w <= px + pw && (in_pane || y >= py + ph && y + h <= window),
            "{when}: {words} at {x} {y} is not in its pane"
        );
        for it in s.all("button:not(.to-end), .looks-up .to-end, a, input, textarea, .pane-head, .box") {
            let [bx, by, bw, bh] = s.rect(it);
            let apart = bw == 0.0 || bh == 0.0 || bx >= x + w || bx + bw <= x || by >= y + h || by + bh <= y;
            assert!(
                apart,
                "{when}: {words} at {x} {y} lies over {} at {bx} {by} {bw} {bh}, pane {px} {py} {pw} {ph}",
                s.window.ui.text_content(it)
            );
        }
    }
}

#[test]
fn a_warning_stays_until_one_closes_it() {
    let mut s = Screen::new();
    s.window.nova.warn("Something is wrong.", true);
    s.run(20_000.0);
    assert!(s.says(".note").starts_with("Something is wrong."));
    s.press(".note [aria-label=Close]");
    s.run(400.0);
    assert!(s.all(".note").is_empty());
    // The way to the connections stands only where it helps.
    for connection in [true, false] {
        s.window.nova.warn("Something is wrong.", connection);
        s.run(400.0);
        assert_eq!(s.says(".note").contains("Connections"), connection);
    }
}

#[test]
fn a_note_lies_over_nothing_that_can_be_pressed() {
    let mut s = Screen::new();
    for round in 1..=4 {
        // Between what one can press there has to be room for a note.
        s.say(&format!("edit a.rs one => two\nedit b.rs three => four\nsay Round {round}\\n\\nBoth are mended.\\n\\nNothing else had to change.\\n\\nShall I go on?"));
        s.until("it rests", |s| {
            s.says(".row-answer").contains(&format!("Round {round}")) && s.window.nova.desk.running().is_empty()
        });
    }
    let each = |s: &mut Screen, panes: usize| {
        for wide in [800.0, 1280.0, 1600.0] {
            s.window.ui.set_viewport(wide, 800.0, 1.0);
            s.run(64.0);
            lies_free(s, &format!("{panes} panes, {wide} wide"));
        }
    };
    each(&mut s, 1);
    let thing = s.window.nova.here().unwrap();
    let pane = s.window.nova.desk.tab().unwrap().pane_of(View::Thing(thing)).unwrap();
    s.window.nova.act(|d| d.open_tool(pane, Opens::Changes));
    s.until("the changes", |s| s.all(".pane").len() == 2);
    each(&mut s, 2);
    s.window.nova.act(|d| {
        d.focus_pane(pane);
        d.split(Side::Down);
    });
    s.until("three", |s| s.all(".pane").len() == 3);
    each(&mut s, 3);
    s.window.nova.act(|d| d.focus_pane(pane));
    each(&mut s, 3);
}

/// Not over the last words of an answer, nor over the row that they are about.
#[test]
fn what_is_said_for_a_moment_stands_over_the_foot_where_nothing_is_read() {
    let mut s = Screen::new();
    s.say(&format!("say {}", "It is all there.\\n\\n".repeat(40)));
    s.until("it rests", |s| s.says(".answer").contains("all there") && s.window.nova.desk.running().is_empty());
    for opens in ["", "#connections", "#settings"] {
        if !opens.is_empty() {
            s.press(opens);
            s.run(400.0);
        }
        s.window.nova.tell("Paper Hat is on. Reload open pages to use it.");
        s.run(400.0);
        let note = s.one(".note:not(.bye)");
        let (top, over) = (s.rect(note)[1], s.all(".sheet:not(.bye)").len());
        assert_eq!(over, usize::from(opens == "#settings"), "the page Connections is no sheet");
        for it in s.all(".pane.on .talk-row, .box, .sheet:not(.bye)") {
            let [_, y, _, h] = s.rect(it);
            assert!(y + h <= top, "{opens}: at {top}, over {}", s.window.ui.text_content(it));
        }
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

/// It stood 1 from the edge of the window and lower than everything else in the foot.
#[test]
fn a_note_in_the_foot_stands_in_one_line_with_what_is_there() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.window.nova.tell("Pushed");
    s.run(400.0);
    let middle = |s: &mut Screen, what: &str| {
        let [_, y, _, h] = s.rect(s.one(what));
        y + h / 2.0
    };
    let (note, gear) = (middle(&mut s, ".note:not(.bye)"), middle(&mut s, "#settings"));
    assert!((note - gear).abs() <= 0.5, "the note at {note}, the gear at {gear}");
}

/// Also a menu of three short words has the width of a menu, and nothing in what opens runs into its edge.
#[test]
fn what_opens_is_wide_and_cuts_none_of_its_lines() {
    let mut s = Screen::new();
    s.say("say Sort the pictures of the last ten years by the place where each of them was taken");
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.run(400.0);
    let thing = s.window.nova.here().unwrap();
    type Does<'a> = &'a dyn Fn(&mut Screen);
    let menu: Does = &|s| {
        let line = s.one(".session.on");
        s.press_with(line, PointerButton::Secondary);
    };
    let all: [(&str, f32, Does); 6] = [
        (".pop", 260.0, menu),
        (".pop", 260.0, &|s| s.press(&format!("#plus-{thing}"))),
        (".models", 560.0, &|s| s.press(&format!("#model-{thing}"))),
        (".foot-more", 332.0, &|s| s.press("#says-memory")),
        (".sheet.high", 800.0, &|s| s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() })),
        (".deletes", 352.0, &|s| {
            menu(s);
            s.choose("Delete");
        }),
    ];
    for (n, (what, wide, open)) in all.into_iter().enumerate() {
        open(&mut s);
        s.run(400.0);
        let it = s.one(&format!("{what}:not(.closing)"));
        assert!(s.rect(it)[2] >= wide, "{n}: {what} is {} wide", s.rect(it)[2]);
        for line in s.all(&format!("{what}:not(.closing) :is(.fades, .mi, p, button)")) {
            let (has, needs) = (s.rect(line)[2], s.window.ui.scroll_size(line).w);
            assert!(needs <= has + 0.5, "{n}: {:?} is {has} wide and needs {needs}", s.window.ui.text_content(line));
        }
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

/// In a low window a sheet still ends in it, and what does not fit is scrolled to and hangs over nothing.
#[test]
fn in_a_low_window_what_opens_ends_in_it() {
    let mut s = Screen::new();
    s.say("used 300 34 108\nsay There");
    s.until("its plan", |s| !s.all("#says-plan-pretend").is_empty());
    for n in 1..=5 {
        s.press("#new-tab");
        s.say(&format!("say There {n}"));
        s.until("its session", |s| s.window.nova.desk.tabs().len() == n + 1);
    }
    // Lower than it ever gets, so that a short list is enough. That of what the line shows has five lines and needs less room
    // than the sheet of a plan, which had them under it.
    let wide = 480.0;
    let all = [("#find", ".find", ".hits", 300.0), ("#says-plan-pretend", ".foot-list", ".foot-list", 200.0)];
    for (press, what, scrolls, high) in all {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(64.0);
        let button = if what == ".find" { PointerButton::Primary } else { PointerButton::Secondary };
        let press = s.one(press);
        s.press_with(press, button);
        if what == ".find" {
            s.types("There");
            // What is found last makes the list longer.
            s.until("all was looked through", |s| !s.window.nova.desk.searching());
        }
        s.run(400.0);
        let [sheet, scrolls] = [".sheet:not(.bye)", scrolls].map(|it| s.one(it));
        let ([x, y, w, h], [_, top, _, inside]) = (s.rect(sheet), s.rect(scrolls));
        assert!(x >= 0.0 && y >= 0.0 && x + w <= wide && y + h <= high, "{what} at {x} {y}, {w} by {h}");
        assert!(top + inside <= y + h, "{what} ends at {} and what is in it at {}", y + h, top + inside);
        assert!(s.window.ui.scroll_size(scrolls).h > inside, "{what}: there is more to scroll to");
        s.window.ui.scroll_to(scrolls, 0.0, 2000.0, stencil_ui::ScrollBehavior::Auto);
        s.run(200.0);
        let last = s.all(&format!("{what} button")).pop().unwrap();
        let [_, at, _, tall] = s.rect(last);
        assert!(at + tall <= y + h, "the last line of {what} ends at {}", at + tall);
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

/// The foot of a window may hang below its screen, or lie behind the taskbar.
#[test]
fn a_menu_opens_where_the_screen_still_shows_it() {
    use stencil_ui::gfx::Rect;
    let (one, under) = (Rect::new(0.0, 0.0, 1920.0, 1032.0), Rect::new(0.0, 1080.0, 1920.0, 1032.0));
    let left = Rect::new(-1920.0, 40.0, 1920.0, 1032.0);
    let window = Rect::new(200.0, 400.0, 1440.0, 900.0);
    assert_eq!([&[one, left][..], &[one, under], &[]].map(|all| super::below(window, all)), [268.0, 0.0, 0.0]);
    assert_eq!(super::below(Rect::new(200.0, 80.0, 1440.0, 900.0), &[one, left]), 0.0);
    for hangs in [0.0, 268.0] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.window.nova.my::<super::Hangs>().1 = hangs;
        let lines = ["One", "Two", "Three", "Four", "Five"].map(|name| crate::press::item(Icon::X, name, |_| {}));
        s.window.nova.menu(super::Under::Point(300.0, 600.0), "Low", lines.into());
        s.run(400.0);
        let menu = s.one(".pop");
        let [x, y, _, high] = s.rect(menu);
        assert_eq!(
            (x, y + high <= 900.0 - hangs, y >= 0.0),
            (300.0, true, true),
            "at {y}, {high} high, with {hangs} out of sight"
        );
        let begins = if hangs == 0.0 { 600.0 } else { 600.0 - high };
        assert!((y - begins).abs() < 0.6, "it begins or ends at the pointer: {y}, {high} high");
    }
}

/// The whole name stands in the hint.
#[test]
fn a_long_name_makes_no_menu_wider_than_the_window() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(640.0, 480.0, 1.0);
    let name =
        "Mend the shop so that nobody who presses Pay twice is charged twice, and say so on the page and in the mail";
    s.window.nova.menu(
        super::Under::Point(20.0, 60.0),
        "Names",
        vec![crate::press::item(Icon::X, "Short", |_| {}), crate::press::item(Icon::X, name, |_| {})],
    );
    s.run(400.0);
    let (menu, lines) = (s.one(".pop"), s.all(".pop .mi"));
    let ([x, _, wide, _], hint) =
        (s.rect(menu), s.window.ui.attr(lines[1], "title").and_then(|it| it.text().map(|it| it.into_owned())));
    assert!(x >= 0.0 && x + wide <= 640.0, "{wide} wide");
    assert_eq!(hint.as_deref(), Some(name));
    assert!(
        s.window.ui.text_content(lines[1]).starts_with("Mend the shop so that")
            && s.window.ui.text_content(lines[0]) == "Short"
    );
}

/// The tick of what is chosen stands where the other lines have their picture, also in a menu with both, and all words begin at one edge.
#[test]
fn a_line_of_a_menu_has_a_picture_or_a_tick_in_the_one_place_before_its_words() {
    use crate::press::{choice, item};
    let mut s = Screen::new();
    s.window.nova.menu(
        super::Under::Point(20.0, 60.0),
        "Computers",
        vec![choice("One", true, |_| {}), choice("Two", false, |_| {}), item(Icon::Desktop, "Add", |_| {})],
    );
    s.run(400.0);
    let lines = s.all(".pop .mi");
    // The middle of what is drawn in a line, and nothing where nothing is.
    let drawn: Vec<Vec<f32>> = lines
        .iter()
        .map(|line| {
            let all = s
                .all(".pop .mi .ico")
                .into_iter()
                .filter(|it| s.window.ui.closest(*it, ".mi") == Some(*line))
                .collect::<Vec<_>>();
            all.into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.0).map(|it| it[0] + it[2] / 2.0).collect()
        })
        .collect();
    let [tick, none, picture] = &drawn[..] else { panic!("{drawn:?}") };
    assert!(
        none.is_empty() && tick.len() == 1 && picture.len() == 1 && (tick[0] - picture[0]).abs() < 0.6,
        "{drawn:?}"
    );
    let slots: Vec<_> = lines
        .iter()
        .map(|line| {
            let all = s
                .all(".pop .mi > .mi-ck, .pop .mi > .mi-lead")
                .into_iter()
                .filter(|it| s.window.ui.closest(*it, ".mi") == Some(*line))
                .collect::<Vec<_>>();
            all.into_iter().map(|it| s.rect(it)[2]).filter(|it| *it > 0.0).count()
        })
        .collect();
    assert_eq!(slots, [1, 1, 1], "one place before the words");
}

/// The one line of the window is another one.
#[test]
fn the_parts_of_a_menu_are_apart_by_air_and_by_no_line() {
    let mut s = Screen::new();
    let menus: [&dyn Fn(&mut Screen); 2] = [
        &|s| {
            s.sheet("browser");
            // It stands further down than the window reaches.
            let row = s.one("#search-with");
            s.window.ui.scroll_into_view(row, stencil_ui::ScrollBlock::Center);
            s.run(200.0);
            s.press("#search-with");
        },
        &|s| {
            s.say("say There");
            s.until("its session", |s| !s.all(".session").is_empty());
            let row = s.one(".session");
            s.press_with(row, PointerButton::Secondary);
        },
    ];
    for (n, open) in menus.into_iter().enumerate() {
        open(&mut s);
        s.run(400.0);
        let all = s.all(".pop:not(.closing) [role=separator]");
        assert!(!all.is_empty(), "{n}: it has parts");
        for parts in all {
            assert_eq!(s.window.ui.node(parts).style().computed.color(Property::BackgroundColor).a(), 0.0, "{n}");
            let (air, rows) = (s.rect(parts), s.all(".pop:not(.closing) .mi"));
            let rows: Vec<_> = rows.into_iter().map(|row| s.rect(row)).collect();
            let above = rows.iter().map(|[_, y, _, h]| y + h).filter(|foot| *foot <= air[1] + 0.5).fold(0.0, f32::max);
            let below = rows.iter().map(|[_, y, ..]| *y).filter(|top| *top >= air[1] - 0.5).fold(f32::MAX, f32::min);
            assert!((6.0..=8.0).contains(&(below - above)), "{n}: {} apart", below - above);
        }
        for _ in 0..2 {
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        }
    }
}

pub fn seen(s: &Screen, it: NodeId) -> f32 {
    s.window.ui.node(it).style().computed.number(Property::Opacity).unwrap_or(1.0)
}

/// Pressed, a sheet is to be seen in the first picture and whole within 100 ms. It grows from what was pressed.
#[test]
fn a_sheet_grows_from_what_was_pressed_and_is_whole_at_once() {
    let mut s = Screen::new();
    s.until("agents are there", |s| !s.all(".pane.on .model").is_empty());
    // The box of a new tab has more room under it, and the one of a talk stands at the foot.
    grows(&mut s, true);
    s.key(Key::Escape, Modifiers::default());
    s.say("say Hello");
    s.until("the talk is there", |s| !s.all(".pane.on .answer").is_empty());
    s.run(400.0);
    grows(&mut s, false);
}

fn grows(s: &mut Screen, down: bool) {
    let button = s.one(".pane.on .model");
    let (x, y) = s.middle(button);
    s.tap(".pane.on .model");
    s.frame();
    let sheet = s.one(".sheet:not(.bye)");
    assert!(seen(s, sheet) >= 0.3, "{}", seen(s, sheet));
    let began = s.window.ui.rect_now(sheet).raw();
    // It is as long on its way as all that comes, 160 ms, and one sees it whole long before.
    s.run(96.0);
    assert!(seen(s, sheet) > 0.99, "{} after 112 ms", seen(s, sheet));
    s.run(64.0);
    assert_eq!(seen(s, sheet), 1.0);
    let whole = s.rect(sheet);
    let beside = if down { whole[1] >= y } else { whole[1] + whole[3] <= y };
    assert!(beside && (0.0..=whole[2]).contains(&(x - whole[0])), "{whole:?} at {x} {y}");
    let (above, below) = (began.y - whole[1], whole[1] + whole[3] - began.y - began.h);
    let (far, near) = if down { (below, above) } else { (above, below) };
    assert!(far > 0.2 && far > near * 4.0, "it comes from the button: {began:?} to {whole:?}");
}

/// In a new tab there is about as much room above the box as under it. Wherever the models open, the row of tabs and the
/// box stay in sight, and nothing of the sheet is cut.
#[test]
fn the_models_lie_neither_over_the_tabs_nor_over_the_box() {
    let models = |names: &[&str]| {
        names.iter().map(|it| serde_json::json!({"name": it, "efforts": ["low", "medium", "high"]})).collect::<Vec<_>>()
    };
    let agents = serde_json::json!([
        {"name": "claude", "label": "Claude Code", "version": "1", "signed_in": true, "models": models(&["Opus 5.6", "Fable 5.2", "Sonnet 5.6", "Haiku 5.5"])},
        {"name": "codex", "label": "Codex", "version": "1", "signed_in": true, "models": models(&["GPT-6.3 Astra", "GPT-6.2 Sol", "GPT-6.1 Terra", "GPT-6 Luna"])},
    ]);
    let mut s = Screen::with(|data| std::fs::write(data.join("agents.json"), agents.to_string()).unwrap());
    for (w, h) in [
        (1000.0, 640.0),
        (1000.0, 720.0),
        (1440.0, 800.0),
        (1440.0, 860.0),
        (1440.0, 900.0),
        (1440.0, 940.0),
        (1920.0, 1080.0),
    ] {
        s.window.ui.set_viewport(w, h, 1.0);
        s.until("a model", |s| !s.all(".model").is_empty());
        s.run(400.0);
        s.press(".model");
        s.run(400.0);
        let sheet = s.one(".models");
        let ([_, y, _, high], [_, top, ..], [_, by, _, bh]) =
            (s.rect(sheet), s.rect(s.one(".pane.on")), s.rect(s.one(".pane.on .box")));
        assert!(y >= top && y + high <= h - 8.0, "from {y} to {} and the pane from {top}, at {w} by {h}", y + high);
        assert!(
            y >= by + bh || y + high <= by,
            "from {y} to {} and the box from {by} to {}, at {w} by {h}",
            y + high,
            by + bh
        );
        let whole = s.window.ui.scroll_size(sheet).h;
        assert!(whole <= high + 1.0, "{whole} in {high}, at {w} by {h}");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

/// In a narrow window the list is as wide as all of it, and it went up over the tabs for a few points of room more.
#[test]
fn in_a_narrow_new_tab_the_models_open_below_the_box_and_the_tabs_stay_in_sight() {
    let mut s = crate::six::with("claude");
    for (w, h) in [(480.0, 800.0), (480.0, 900.0)] {
        s.window.ui.set_viewport(w, h, 1.0);
        s.until("a model", |s| !s.all(".pane.on .model").is_empty());
        s.run(400.0);
        s.press(".pane.on .model");
        s.run(400.0);
        let ([_, y, _, high], [_, by, _, bh]) = (s.rect(s.one(".models")), s.rect(s.one(".pane.on .box")));
        assert!(y >= by + bh && y + high <= h, "from {y} to {}, the box ends at {}, at {w} by {h}", y + high, by + bh);
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

/// The window was made smaller under an open glass, and it stayed where the box had been.
#[test]
fn what_hangs_from_a_box_goes_along_when_the_window_gets_another_size() {
    let mut s = Screen::new();
    s.say("full 16\nused 300 34 108\nsay Hello");
    s.until("it is known how full it is", |s| !s.all(".says-context").is_empty());
    let sizes = [(1000.0, 700.0), (1300.0, 860.0), (1440.0, 900.0)];
    for (press, sheet, box_of) in
        [(".says-context", ".foot-more", ".foot-under-box"), (".model", ".models", ".pane.on .box")]
    {
        s.press(press);
        s.run(300.0);
        for (w, h) in sizes {
            s.window.ui.set_viewport(w, h, 1.0);
            s.run(300.0);
            let (is, of) = (s.one(sheet), s.one(box_of));
            let ([x, y, wide, high], [bx, by, bw, _]) = (s.rect(is), s.rect(of));
            assert!(
                (x + wide - bx - bw).abs() < 1.5 && (y + high + 8.0 - by).abs() < 1.5,
                "{sheet} at {:?} over {:?}, at {w} by {h}",
                [x, y, wide, high],
                [bx, by, bw]
            );
        }
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    }
}

#[test]
fn a_menu_closes_when_the_window_gets_another_size_and_a_sheet_when_its_place_is_gone() {
    let mut s = Screen::new();
    s.say("full 16\nused 300 34 108\nsay Hello");
    s.until("it is known how full it is", |s| !s.all(".says-context").is_empty());
    s.run(300.0);
    s.press("#list-more");
    s.run(300.0);
    assert_eq!(s.all(".pop:not(.closing)").len(), 1);
    s.window.ui.set_viewport(1100.0, 700.0, 1.0);
    s.run(300.0);
    assert!(s.all(".pop:not(.closing)").is_empty());
    s.press(".says-context");
    s.run(300.0);
    assert_eq!(s.all(".foot-more").len(), 1);
    s.window.nova.act(|d| d.run(nova_desk::Command::Close));
    s.run(300.0);
    assert!(s.all(".foot-more").is_empty(), "its session is not in front any more");
}

/// Else a second one lies over the first, and it takes two presses more until nothing does.
#[test]
fn a_second_press_on_what_opened_a_menu_closes_it() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("there is a list", |s| !s.all("#list-more").is_empty());
    for open in [1, 0, 1, 0] {
        s.press("#list-more");
        s.run(400.0);
        assert_eq!(s.all(".pop").len(), open);
    }
    // One by hand and one by key are the same.
    s.press("#list-more");
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    s.press("#list-more");
    s.run(400.0);
    assert_eq!(s.all(".pop").len(), 1);
}

/// The kit has a time of its own for its menus, which is more than twice ours.
#[test]
fn a_menu_is_whole_as_soon_as_a_sheet() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("there is a list", |s| !s.all("#list-more").is_empty());
    s.over(s.one("#list-more"));
    s.run(400.0);
    s.tap("#list-more");
    s.frame();
    let menu = s.one(".pop");
    assert!((0.3..1.0).contains(&seen(&s, menu)), "{}", seen(&s, menu));
    // Since 28 December as long as the cards over the foot: 160 ms, it was 90.
    s.run(176.0);
    assert_eq!((seen(&s, menu), s.rect(menu)[2] >= 260.0), (1.0, true));
}

/// By key it is there with the next picture, and gone with the next.
#[test]
fn by_key_a_sheet_is_there_and_gone_at_once() {
    let mut s = Screen::new();
    s.run(400.0);
    let find = Modifiers { primary: true, ..Modifiers::default() };
    s.does(InputEvent::KeyDown { key: Key::Char('k'), mods: find, repeat: false, physical: Physical::default() });
    s.frame();
    let sheet = s.one(".sheet");
    assert_eq!(seen(&s, sheet), 1.0);
    s.does(InputEvent::KeyDown {
        key: Key::Escape,
        mods: Modifiers::default(),
        repeat: false,
        physical: Physical::default(),
    });
    s.frame();
    s.frame();
    assert!(s.all(".sheet").is_empty());
}

/// Closed while it still comes, a sheet goes on from how much of it is seen, and never comes back first.
#[test]
fn a_sheet_can_be_turned_round_half_way() {
    let mut s = Screen::new();
    s.run(400.0);
    s.tap("#settings");
    s.frame();
    s.frame();
    let sheet = s.one(".sheet");
    let mut was = seen(&s, sheet);
    assert!((0.3..1.0).contains(&was), "it is on its way: {was}");
    s.window.nova.shut();
    for picture in 0..12 {
        s.frame();
        let Some(sheet) = s.all(".sheet").first().copied() else { return };
        let now = seen(&s, sheet);
        // The picture of the press is still one of its coming.
        assert!(now < was || picture == 0 && now < 1.0, "picture {picture}: from {was} to {now}");
        was = now;
    }
    panic!("it is still there: {was}");
}

/// Pressed while a sheet is open, another button goes over to what it opens. The old one went when the finger came down and
/// the new one came when it was lifted, so for some pictures neither was there.
#[test]
fn from_one_that_is_open_to_another_there_is_no_flash() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("there is a list", |s| !s.all("#list-more").is_empty() && !s.all(".pane.on .model").is_empty());
    s.run(400.0);
    let button = PointerButton::Primary;
    let (pointer, mods) = (Pointer::default(), Modifiers::default());
    for (first, then) in [(".pane.on .model", "#list-more"), ("#list-more", ".pane.on .model")] {
        s.press(first);
        s.run(300.0);
        let (x, y) = s.middle(s.one(then));
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        // What comes with the pointer is seen first.
        s.run(300.0);
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        let most = |s: &mut Screen| {
            s.moment();
            s.all(".sheet, body > .pop").into_iter().map(|it| seen(s, it)).fold(0.0, f32::max)
        };
        // A finger is down for about 80 ms.
        let mut way: Vec<_> = (0..10).map(|_| most(&mut s)).collect();
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        way.extend((0..24).map(|_| most(&mut s)));
        assert!(way.iter().all(|it| *it > 0.9), "{first} to {then}: {way:?}");
        assert_eq!(s.all(".sheet, body > .pop").len(), 1, "{first} is gone");
        s.key(Key::Escape, mods);
        s.run(300.0);
    }
}

const YES: &str = ".sheet:not(.bye) .yes-in";
const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };

/// What came of a question, as a note: `Shop, along`.
fn ask(s: &mut Screen, title: &str, along: bool) {
    let its = title.to_owned();
    s.window.nova.yes_or_no(Ask {
        sign: Icon::Globe,
        title: title.into(),
        line: "3 things".into(),
        along: along.then_some("Take the box along"),
        yes: "Connect",
        does: Box::new(move |n, yes| {
            n.tell(if yes.along { format!("{its}, along") } else { its });
            yes.ends(n, Ok(()));
        }),
        ..Ask::default()
    });
    s.run(300.0);
}

fn has_keys(s: &Screen, what: &str) -> bool {
    s.window.ui.focused().is_some_and(|it| s.window.ui.matches(it, what))
}

#[test]
fn enter_is_yes_and_it_goes_by_itself_and_the_keyboard_is_where_it_was() {
    let mut s = Screen::new();
    s.window.nova.focus_box();
    s.run(64.0);
    s.types("half a word");
    ask(&mut s, "Shop", false);
    assert!(has_keys(&s, "#yes"));
    assert_eq!((s.says(".yes-title"), s.says(".yes-line")), ("Shop".into(), "3 things".into()));
    s.key(Key::Enter, PLAIN);
    s.run(64.0);
    assert_eq!((s.window.nova.note(), s.says(".yes-done")), (Some("Shop"), "Done".into()));
    s.run(1_500.0);
    assert!(s.all(YES).is_empty());
    s.types(" more");
    assert!(s.window.nova.here().is_some_and(|it| s.window.nova.desk.paper(it).text == "half a word more"));
}

/// An Enter that was meant for something else is no answer to one that came without a press, also where something is to be written.
/// It stood on Cancel, and so that Enter was a no.
#[test]
fn one_that_comes_by_itself_gives_the_keyboard_to_no_answer_also_beside_a_field() {
    for writes in [None, Some(Writes { name: "Key", secret: true })] {
        let mut s = Screen::new();
        let has = writes.is_some();
        let ask = Ask { title: "Shop".into(), writes, yes: "Connect", by_itself: true, ..Ask::default() };
        s.window.nova.yes_or_no(ask);
        s.run(300.0);
        assert_eq!(s.all("#yes-field").len(), usize::from(has));
        assert!(!has_keys(&s, "button, input"), "with a field: {has}");
        s.key(Key::Enter, PLAIN);
        s.key(Key::Space, PLAIN);
        s.run(600.0);
        assert_eq!((s.says(".yes-title"), s.all(".yes-done").len()), ("Shop".into(), 0), "with a field: {has}");
        // The next key leads to what can be answered.
        s.key(Key::Tab, PLAIN);
        assert!(has_keys(&s, if has { "#yes-field" } else { "#yes" }), "with a field: {has}");
        s.key(Key::Escape, PLAIN);
        s.run(600.0);
        assert!(s.all(YES).is_empty(), "with a field: {has}");
    }
}

#[test]
fn enter_is_yes_from_the_tick_too_and_what_goes_along_is_ticked_until_i_say_no() {
    for (taken, says) in [(false, "Shop, along"), (true, "Shop")] {
        let mut s = Screen::new();
        ask(&mut s, "Shop", true);
        s.key(Key::Tab, PLAIN);
        s.key(Key::Tab, PLAIN);
        assert!(has_keys(&s, "#yes-along"), "Tab stays in it");
        s.key(Key::Char('x'), PLAIN);
        assert!(has_keys(&s, "#yes-along"), "no letter leads out of it");
        if taken {
            s.key(Key::Space, PLAIN);
        }
        s.key(Key::Enter, PLAIN);
        s.run(64.0);
        assert_eq!(s.window.nova.note(), Some(says));
    }
}

#[test]
fn escape_and_cancel_are_no_also_over_the_settings_and_the_next_one_comes_after_it() {
    let mut s = Screen::new();
    s.general();
    s.run(300.0);
    s.window.ui.focus(s.one("#list-general"));
    ask(&mut s, "Shop", false);
    ask(&mut s, "Mail", false);
    assert_eq!(s.says(".sheet:not(.bye) .yes-title"), "Shop");
    s.key(Key::Escape, PLAIN);
    s.run(400.0);
    assert_eq!(s.says(".sheet:not(.bye) .yes-title"), "Mail");
    s.press("#yes-no");
    s.run(400.0);
    assert!(s.all(YES).is_empty() && s.window.nova.note().is_none());
    assert_eq!(s.all("#list-general").len(), 1, "the settings stay");
    assert!(has_keys(&s, "#list-general"), "and the keyboard is where it was, also after two");
}

#[test]
fn it_stands_in_the_middle_and_whole_at_every_width() {
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0), (480.0, 300.0)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, high, 1.0);
        ask(&mut s, "A shop with a name that is long enough to take two lines of it", true);
        let sheet = s.one(".yes-mid:not(.bye)");
        let [x, y, w, h] = s.rect(sheet);
        assert!((x + w / 2.0 - wide / 2.0).abs() < 1.0, "{x} {w} in {wide}");
        assert!(x >= 16.0 && y >= 16.0 && y + h <= high, "{x} {y} {w} {h} in {wide} {high}");
        // The tick changes nothing of its size.
        s.press("#yes");
        s.run(200.0);
        assert_eq!((s.says(".yes-done"), s.rect(sheet)), ("Done".into(), [x, y, w, h]));
    }
}

/// A menu and a sheet are as long on their way as the cards over the foot, and by key they stand there at once.
#[test]
fn a_menu_and_a_sheet_move_as_the_cards_over_the_foot() {
    let mut s = Screen::new();
    s.until("a model", |s| !s.all(".model").is_empty());
    let thing = s.window.nova.here().unwrap();
    for (opens, what) in [(format!("#plus-{thing}"), ".pop"), (format!("#model-{thing}"), ".sheet:has(.models)")] {
        s.tap(&opens);
        let mut way = vec![];
        let began = s.window.ui.now;
        for _ in 0..15 {
            s.frame();
            if let Some(it) = s.all(what).first() {
                let style = s.window.ui.node(*it).style();
                way.push((
                    s.window.ui.now - began,
                    style.computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0),
                ));
            }
        }
        // Its last thousandth is there a little before the 160 ms are over.
        let lands = way.iter().rfind(|it| it.1 < 0.999).map_or(0.0, |it| it.0);
        assert!((100.0..=165.0).contains(&lands), "{what} is on its way for {lands} ms: {way:?}");
        // Over an open one the next would be there whole at once.
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        assert!(s.all(".pop, .sheet").is_empty());
    }
}

/// It is drawn until it has faded, and takes no press: neither its lines do what they say, nor does it come back.
#[test]
fn a_sheet_on_its_way_out_takes_no_press() {
    let mut s = Screen::new();
    s.general();
    s.run(400.0);
    let line = s.one("#to-connections");
    s.window.nova.shut();
    s.frame();
    assert!(s.window.ui.contains(line) && !s.all(".sheet.bye").is_empty(), "it is still drawn");
    let (x, y) = s.middle(line);
    let hit = s.window.ui.hit_test(x, y);
    assert!(hit.is_none_or(|it| s.window.ui.closest(it, ".sheet").is_none()), "what lies under it is hit");
    s.press_with(line, PointerButton::Primary);
    s.run(400.0);
    assert!(s.all(".sheet").is_empty(), "{}", s.text());
}

/// Closed and opened again at once, for a moment it is drawn twice. Every name in it is that of the new one.
#[test]
fn a_sheet_opened_again_at_once_has_its_names_for_itself() {
    let mut s = Screen::new();
    s.general();
    s.run(400.0);
    let before = s.one("#to-connections");
    s.window.nova.shut();
    s.frame();
    s.general();
    assert!(s.window.ui.contains(before) && s.all(".sheet").len() == 2, "the one before is still drawn");
    let new = s.one("#to-connections");
    assert_ne!(new, before);
    assert_eq!(s.window.ui.get_element_by_id("to-connections"), Some(new));
}

/// What comes into the list of a pop-up has its place in the next picture, also when something else in the window is laid out
/// twice for that picture. "Import sessions" could stand there with its buttons and no session in it for as long as it was open.
#[test]
fn what_comes_into_a_pop_up_is_seen_when_something_else_is_laid_out_twice() {
    use stencil_ui::top_layer::{Anchor, AnchorPlacement, InputTrap, LayerTier};
    use stencil_ui::{Document, Tag};
    let mut doc = Document::new();
    doc.set_viewport(400.0, 300.0, 1.0);
    let sheet = "body { margin: 0 } .room { container: room / inline-size; width: 100px } .said { height: 10px }
        @container room (width > 150px) { .said { height: 20px } }
        .up { display: flex; flex-direction: column; width: 200px; height: 120px }
        .list { flex: 1; min-height: 0; overflow-y: auto } .row { height: 30px }";
    assert!(doc.add_sheet("test.css", sheet).is_empty());
    let one = |doc: &mut Document, under: NodeId, class: &str| {
        let node = doc.create(Tag::Div);
        doc.add_class(node, class);
        doc.append(under, node);
        node
    };
    let body = doc.body();
    let room = one(&mut doc, body, "room");
    let said = one(&mut doc, room, "said");
    let up = one(&mut doc, body, "up");
    let list = one(&mut doc, up, "list");
    doc.show_top_layer(up, LayerTier::Popover, InputTrap::None);
    let anchor = Anchor::Node(room);
    let place = AnchorPlacement { anchor, prefer: stencil_ui::placement::Side::Below, gap: 4.0, margin: 8.0 };
    doc.set_layer_anchor(up, Some(place));
    doc.update(0.0);
    // How wide the room is says how high its words are: that is the second time.
    doc.set_style(room, "width: 200px");
    let row = one(&mut doc, list, "row");
    doc.update(16.0);
    assert_eq!(doc.rect_now(said).raw().h, 20.0, "the room was laid out twice");
    let (at, lies) = (doc.rect_now(up).raw(), doc.rect_now(row).raw());
    assert_eq!([lies.x, lies.y, lies.w, lies.h], [at.x, at.y, 200.0, 30.0], "the row of the pop-up at {at:?}");
}
