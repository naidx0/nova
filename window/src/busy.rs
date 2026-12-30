//! Many sessions at work, a person who goes from one to the next faster than anything answers, and agents who open things
//! meanwhile. Nothing jumps, stands in a wrong place, lies over another or is squeezed. `NOVA_SEED` chooses one round.

use nova_desk::{Command, HERE, Side, Strip, View};
use nova_model::{Down, Kind, Profile, Row, Thing, ThingId};
use stencil_ui::css::Property;
use stencil_ui::{Key, Modifiers, NodeId};

use crate::crowd::day;
use crate::tests::Screen;

const NONE: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..NONE };

struct Luck(u64);

impl Luck {
    fn to(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % n
    }
}

/// An agent opens a page to be seen.
fn agent(s: &mut Screen, by: ThingId, n: usize) -> ThingId {
    let d = &s.window.nova.desk;
    let (space, now) = (d.thing(by).unwrap().workspace, d.now());
    let kind = Kind::Page { url: format!("https://page-{n}.example/"), profile: Profile::Agents };
    let mut it = Thing::new(ThingId::new(), space, kind, format!("Page {n}"), now);
    (it.rev, it.from) = (1, Some(by));
    let id = it.id;
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows: vec![Row::Thing(it)], anew: false }));
    id
}

/// What is wrong in this picture.
fn wrong(s: &mut Screen) -> Vec<String> {
    let mut all = vec![];
    let (wide, high) = (s.window.ui.viewport.w, s.window.ui.viewport.h);
    let panes: Vec<_> = s.all(".pane").into_iter().map(|it| s.rect(it)).collect();
    for [x, y, w, h] in &panes {
        if *w < 200.0 || *h < 100.0 || *x < -0.5 || x + w > wide + 0.5 || y + h > high + 0.5 {
            all.push(format!("a pane at {x} {y}, {w} by {h}, in {wide} by {high}"));
        }
    }
    let over = |a: &[f32; 4], b: &[f32; 4]| {
        a[0] + 0.5 < b[0] + b[2] && b[0] + 0.5 < a[0] + a[2] && a[1] + 0.5 < b[1] + b[3] && b[1] + 0.5 < a[1] + a[3]
    };
    for (n, a) in panes.iter().enumerate() {
        if panes[n + 1..].iter().any(|b| over(a, b)) {
            all.push(format!("one pane lies over another: {panes:?}"));
        }
    }
    let fronts = s.all(".tab-place:not(.bye) .tab.on").len();
    if fronts != usize::from(s.window.nova.desk.tab().is_some_and(|_| !s.window.nova.desk.at_nova())) {
        all.push(format!("{fronts} tabs are in front"));
    }
    let desk = &s.window.nova.desk;
    if let Some(tab) = desk.tab() {
        for pane in tab.panes() {
            for view in tab.tools(pane.id) {
                let of = view.thing().and_then(|it| desk.carrier(it));
                if matches!(view, View::Thing(_)) && of.is_some() && of != desk.talk_of(pane.id) {
                    all.push(format!("{view:?} stands beside another session"));
                }
            }
        }
    }
    all
}

/// Where everything stands that a jump would move.
fn places(s: &mut Screen) -> Vec<(String, [i32; 4])> {
    let all = s.all(".pane, .tab-place:not(.bye) .tab, #new-tab, .tool, .box");
    all.into_iter()
        .map(|it| {
            let id = s.window.ui.attr(it, "id").and_then(|it| it.text().map(|it| it.into_owned())).unwrap_or_default();
            (id, s.rect(it).map(|it| it.round() as i32))
        })
        .collect()
}

#[test]
fn a_person_in_a_hurry_and_twenty_agents_leave_everything_in_its_place() {
    hurry(std::env::var("NOVA_SEED").ok().and_then(|it| it.parse().ok()).unwrap_or(5));
}

#[test]
fn a_second_hurry_in_another_order_does_so_too() {
    hurry(11);
}

#[test]
fn a_third_hurry_in_another_order_does_so_too() {
    hurry(14);
}

fn hurry(seed: u64) {
    let mut luck = Luck(seed);
    let mut s = day();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let mut works = s.window.nova.desk.running().to_vec();
    works.sort_unstable();
    let sessions: Vec<_> = s.window.nova.desk.threads()[..20].to_vec();
    let (mut before, mut opened) = (vec![], 0);
    for step in 0..64 {
        let of = sessions[luck.to(20)];
        let is_agent = luck.to(4) == 0;
        if is_agent {
            // What the person did last has to be drawn, else its focus would count as the agent's.
            (0..3).for_each(|_| s.frame());
        }
        let front = s.window.nova.desk.front();
        let focus = s.window.ui.focused();
        let what = if is_agent {
            opened += 1;
            agent(&mut s, works[luck.to(works.len())], opened);
            "an agent opens a page".to_owned()
        } else {
            match luck.to(11) {
                0..3 => {
                    s.window.nova.act_then_type(|d| d.go(View::Thing(of)));
                    "a line of the list".into()
                }
                3 => {
                    s.key(Key::Char('t'), CTRL);
                    "Cmd+T".into()
                }
                4 => {
                    s.key(Key::Char('w'), CTRL);
                    "Cmd+W".into()
                }
                5 => {
                    s.window.nova.act_then_type(|d| d.run(Command::Reopen));
                    "Cmd+Shift+T".into()
                }
                6 => {
                    s.window.nova.act_then_type(|d| d.run(Command::LastTab));
                    s.window.nova.act(|d| d.ctrl_up());
                    "Ctrl+Tab".into()
                }
                7 => {
                    if let Some(at) = s.window.nova.desk.tab().map(|it| it.at) {
                        s.window.nova.act_then_type(|d| d.turn_side(at));
                    }
                    "the side".into()
                }
                8 => {
                    let wide = [860.0, 1000.0, 1200.0, 1440.0][luck.to(4)];
                    s.window.ui.set_viewport(wide, 800.0, 1.0);
                    format!("{wide} wide")
                }
                9 => {
                    s.window.nova.act_then_type(|d| {
                        d.page_beside(
                            of,
                            Kind::Page { url: format!("https://mine-{step}.example/"), profile: Profile::Mine },
                            "Mine",
                        )
                    });
                    "a link".into()
                }
                _ => {
                    if s.window.nova.desk.tab().is_some_and(|it| it.panes().len() < 2) {
                        s.window.nova.act_then_type(|d| _ = d.split(Side::Right));
                    }
                    "Cmd+D".into()
                }
            }
        };
        before.push(what);
        // Often the next one is there before this one was drawn.
        (0..luck.to(4)).for_each(|_| s.frame());
        if is_agent {
            s.frame();
            assert_eq!(s.window.nova.desk.front(), front, "an agent took the front, seed {seed}: {before:?}");
            assert_eq!(s.window.ui.focused(), focus, "an agent took the keyboard, seed {seed}: {before:?}");
        }
        if step % 8 == 7 {
            s.run(400.0);
            let all = wrong(&mut s);
            assert!(all.is_empty(), "seed {seed}, step {step}: {all:?}\n{before:?}");
            let is = places(&mut s);
            s.run(200.0);
            assert_eq!(places(&mut s), is, "it moves though nobody does anything, seed {seed}: {before:?}");
        }
    }
    // Closed and opened in the middle of it.
    let stands = |s: &Screen| {
        let desk = &s.window.nova.desk;
        let real = |id: &ThingId| desk.thing(*id).is_some_and(Thing::is_thread);
        desk.tabs().iter().filter_map(|it| it.main.thing().filter(real)).collect::<Vec<_>>()
    };
    let was = stands(&s);
    s.run(1500.0);
    let mut s = s.again();
    s.until("its sessions", |s| stands(s).len() == was.len());
    assert_eq!(stands(&s), was, "each tab is where it was");
    s.run(400.0);
    assert_eq!(wrong(&mut s), Vec::<String>::new());
}

/// Less of a word than this says nothing.
const READ: f32 = 34.0;

/// Words that are cut to nearly nothing, and what is pressed and has no name.
fn poor(s: &mut Screen, at: &str) -> Vec<String> {
    let mut all = vec![];
    let larger = s.window.nova.larger();
    let sees = |s: &mut Screen, it: NodeId| {
        let [x, y, w, h] = s.rect(it);
        let view = s.window.ui.viewport;
        s.window.ui.visible(it) && w > 0.0 && h > 0.0 && x < view.w && y < view.h && x + w > 0.0 && y + h > 0.0
    };
    for it in s.all(".fades") {
        let (says, wide) = (s.window.ui.text_content(it), s.rect(it)[2] / larger);
        if !says.trim().is_empty() && sees(s, it) && wide < READ && s.window.ui.max_scroll(it).x > 1.0 {
            all.push(format!("{at}: {says:?} has {wide:.0} of its place"));
        }
    }
    for it in s.all(".tab-place:not(.bye) .tab.on") {
        // Beside the number of the others it needs 72, and only where not even that is left it is a sign.
        let [strip, hold] = ["#tabs", "#hold"].map(|it| {
            let node = s.one(it);
            s.rect(node)[2] / larger
        });
        let (wide, name) = (s.rect(it)[2] / larger, s.part(it, ".fades"));
        let says = !s.window.ui.text_content(name).trim().is_empty() && s.rect(name)[2] / larger >= READ;
        if !says && strip + hold - 12.0 >= 76.0 {
            all.push(format!("{at}: the tab in front has {wide:.0} of {strip:.0} and says no name"));
        }
    }
    for it in s.all("button, input, textarea, [role=tab], [role=slider], [role=separator]") {
        let ui = &s.window.ui;
        // A title is only for the pointer: no screen reader hears it.
        let named = ["aria-label", "aria-labelledby", "placeholder"].iter().any(|name| ui.attr(it, name).is_some());
        if !named && ui.text_content(it).trim().is_empty() {
            let of = |name| ui.attr(it, name).and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
            let over = ui.inclusive_ancestors(it).skip(1).take(4);
            let over: Vec<_> = over.filter_map(|it| Some(ui.attr(it, "class")?.text()?.into_owned())).collect();
            all.push(format!("{at}: #{} .{} in {over:?} has no name", of("id"), of("class")));
        }
    }
    all
}

#[test]
fn no_word_is_squeezed_and_every_button_has_a_name() {
    tight(1000.0, 800.0, 100);
}

#[test]
fn no_word_is_squeezed_in_the_smallest_window() {
    tight(860.0, 700.0, 100);
}

#[test]
fn no_word_is_squeezed_with_letters_half_as_large_again() {
    tight(1000.0, 800.0, 150);
}

#[test]
fn no_word_is_squeezed_in_the_smallest_window_with_letters_half_as_large_again() {
    tight(860.0, 700.0, 150);
}

#[test]
fn no_word_is_squeezed_with_letters_twice_as_large() {
    tight(1000.0, 800.0, 200);
}

#[test]
fn no_word_is_squeezed_in_the_smallest_window_with_letters_twice_as_large() {
    tight(860.0, 700.0, 200);
}

/// On Windows the row of tabs holds the buttons of the window as well.
const ROWS: [(bool, &str); 2] = [(false, ""), (true, "-buttons")];

/// Every page of a crowded day in this window.
fn tight(wide: f32, high: f32, size: u16) {
    let mut s = day();
    // `NOVA_FRAME=ultra` for its pictures in Black.
    if let Ok(frame) = std::env::var("NOVA_FRAME") {
        s.window.nova.act(|d| _ = d.set("frame", &frame));
    }
    let works = s.window.nova.desk.running().to_vec();
    let mut all = vec![];
    let mut looks = |s: &mut Screen, name: &str| {
        for (buttons, with) in ROWS {
            crate::top::AS_ON_WINDOWS.set(buttons);
            s.window.nova.act(|d| d.show_size(size));
            s.window.ui.set_viewport(wide, high, 1.0);
            s.run(300.0);
            all.extend(poor(s, &format!("{name}{with}, {wide} at {size} %")));
            s.shot(&format!("tight-{name}{with}-{wide}-{size}"));
            crate::top::AS_ON_WINDOWS.set(false);
            s.window.nova.act(|d| d.show_size(100));
            s.window.ui.set_viewport(1440.0, 900.0, 1.0);
            s.run(200.0);
        }
    };
    for it in &works[..4.min(works.len())] {
        s.window.nova.act_then_type(|d| d.go(View::Thing(*it)));
    }
    looks(&mut s, "talk");
    for n in 0..5 {
        agent(&mut s, works[0], n);
    }
    s.window.nova.act_then_type(|d| d.go(View::Thing(works[0])));
    looks(&mut s, "side");
    s.window.nova.act_then_type(|d| _ = d.new_tab(Strip::Agent));
    looks(&mut s, "new");
    for (key, name) in [('0', "inbox"), ('k', "find"), (',', "settings"), ('j', "nova")] {
        s.key(Key::Char(key), CTRL);
        s.run(300.0);
        looks(&mut s, name);
        s.key(Key::Escape, NONE);
        s.run(300.0);
    }
    all.sort();
    all.dedup();
    assert!(all.is_empty(), "{}\n{}", all.len(), all.join("\n"));
}

/// Every name that fades is made so long that it has to, and what stands beside it is not where it ends.
fn lies(s: &mut Screen, at: &str) -> Vec<String> {
    let mut long = vec![];
    for it in s.all(".fades") {
        let ui = &s.window.ui;
        let mut inside = vec![it];
        let mut last = None;
        while let Some(node) = inside.pop() {
            if ui.node(node).is_text() && !ui.text_content(node).trim().is_empty() {
                last = Some(node);
            }
            inside.extend(ui.children(node));
        }
        if let Some(node) = last.filter(|_| ui.visible(it)) {
            long.push((it, node, ui.text_content(node)));
        }
    }
    for (_, node, was) in &long {
        s.window.ui.set_text(*node, &format!("{was} {}", "and all that is said behind it ".repeat(8)));
    }
    (0..2).for_each(|_| s.frame());
    let mut all = vec![];
    for (it, ..) in &long {
        let ([x, y, w, h], over) = (s.rect(*it), s.window.ui.inclusive_ancestors(*it).collect::<Vec<_>>());
        if w < 1.0 || !s.window.ui.visible(*it) || s.window.ui.max_scroll(*it).x < 1.0 {
            continue;
        }
        let Some(row) = over.get(over.len().min(4) - 1) else { continue };
        for other in s.window.ui.query_all_in(*row, "*").unwrap_or_default() {
            let ui = &s.window.ui;
            let says =
                ui.children(other).iter().any(|it| ui.node(*it).is_text() && !ui.text_content(*it).trim().is_empty());
            // What comes over the end of a line under the pointer brings a ground of its own.
            let covers = ui.closest(other, ".mail-acts").is_some();
            let is_part = covers || over.contains(&other) || ui.inclusive_ancestors(other).any(|of| of == *it);
            let gone = |of: NodeId| ui.node(of).style().computed.number(Property::Opacity).is_some_and(|it| it < 0.05);
            if is_part
                || !says && !ui.has_class(other, "ico")
                || !ui.visible(other)
                || ui.inclusive_ancestors(other).any(gone)
            {
                continue;
            }
            let pads = if says { ui.node(other).style().computed.px(Property::PaddingLeft, 0.0) } else { 0.0 };
            let [left, top, wide, high] = s.rect(other);
            let (left, middle) = (left + pads, top + high / 2.0);
            let stands: Vec<_> = over.iter().take(4).map(|it| s.rect(*it)).map(|it| (it[0], it[2])).collect();
            if wide > 0.0 && middle > y && middle < y + h && left > x && left + 0.5 < x + w {
                let ui = &s.window.ui;
                let of = |it: NodeId| {
                    ui.node(it)
                        .classes
                        .iter()
                        .map(|it| format!("{it:?}"))
                        .collect::<Vec<_>>()
                        .join(".")
                        .replace('"', "")
                };
                all.push(format!(
                    "{at}: .{} in .{} goes {:.0} into .{} in .{} ({x:.0} {w:.0}, {left:.0}, {:?})",
                    of(*it),
                    of(over[1]),
                    x + w - left,
                    of(other),
                    of(ui.inclusive_ancestors(other).nth(1).unwrap()),
                    stands
                ));
            }
        }
    }
    for (_, node, was) in &long {
        s.window.ui.set_text(*node, was);
    }
    all.sort();
    all.dedup();
    all
}

/// The end of a name that fades lies over nothing: neither over the time behind it nor over a sign.
#[test]
fn no_name_fades_into_what_stands_beside_it() {
    let mut s = day();
    let works = s.window.nova.desk.running().to_vec();
    let mut all = vec![];
    let mut looks = |s: &mut Screen, name: &str| {
        for wide in [1440.0, 900.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(300.0);
            all.extend(lies(s, &format!("{name}, {wide}")));
        }
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(200.0);
    };
    s.window.nova.act_then_type(|d| d.go(View::Thing(works[0])));
    looks(&mut s, "talk");
    for n in 0..5 {
        agent(&mut s, works[0], n);
    }
    looks(&mut s, "side");
    s.window.nova.act_then_type(|d| _ = d.new_tab(Strip::Agent));
    looks(&mut s, "new");
    s.press(".pane.on .model");
    looks(&mut s, "models");
    s.key(Key::Escape, NONE);
    s.run(300.0);
    s.press("#new-project");
    looks(&mut s, "projects");
    s.key(Key::Escape, NONE);
    s.run(300.0);
    for (key, name) in [('0', "inbox"), ('k', "find"), ('j', "nova")] {
        s.key(Key::Char(key), CTRL);
        s.run(300.0);
        looks(&mut s, name);
        s.key(Key::Escape, NONE);
        s.run(300.0);
    }
    use crate::control::List;
    for (list, name) in
        [(List::General, "general"), (List::Connected, "connected"), (List::Keys, "keys"), (List::Nova, "work of nova")]
    {
        crate::control::open(&mut s.window.nova, list);
        looks(&mut s, name);
    }
    let mut s = crate::talk::tests::commands();
    all.extend(lies(&mut s, "commands"));
    // It finds one that does.
    let one = s.all(".prints-of")[1];
    s.window.ui.set_style(one, "margin-right: -8px");
    let found = lies(&mut s, "");
    assert!(found.iter().any(|it| it.contains(".prints-of")), "it sees none: {found:?}");
    assert!(all.is_empty(), "{}\n{}", all.len(), all.join("\n"));
}

/// What people, sites and other languages call things. No two of them break in the same way.
const CALLED: [(&str, &str); 14] = [
    ("Lantern website", "Login breaks on Safari 19"),
    ("Lantern website", "Login page in Dutch"),
    ("Harbour office", "Fix the till"),
    ("Orchard maps", "Fix the till"),
    ("Bakery stock", "J"),
    ("Bakery stock", "Benachrichtigungseinstellungen"),
    ("Lantern website", "Đặng Thị Ngọc Hân asks for Ừ and Ở"),
    ("請求書", "請求書の合計を直してからもう一度送る"),
    ("Ferry bookings", "نور الهدى عبد الرحمن"),
    ("Copper labels", "🦊 Fox labels 👩🏽‍💻"),
    ("Willow archive", "<b>Bold</b> &amp; **stars**"),
    ("Quarry invoices", "Q3_Board_Deck_FINAL_(revised)_v12_approved_by_legal.pdf"),
    ("Granite payroll", "Check the payroll of November"),
    ("Granite payroll", "Check the payroll of December"),
];

/// All of them in tabs, and pages whose sites call themselves whatever they like.
fn called() -> Screen {
    let mut s = Screen::new();
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let all: Vec<_> = CALLED.iter().map(|it| crate::crowd::begin(&mut s, it.0, Some(it.1), "say Done.")).collect();
    s.until("they are done", |s| s.window.nova.desk.running().is_empty());
    let pages = [
        ("https://example.test/one", "Sign in"),
        ("https://example.org/two", "Sign in"),
        ("https://example.test/four", "Line one\nLine two"),
    ];
    for (url, name) in pages {
        s.window.nova.act(|d| {
            let new = d.new_tab(Strip::Browser);
            d.start(new, Kind::Page { url: url.into(), profile: Profile::Mine }, name);
        });
    }
    all.iter().for_each(|it| s.window.nova.act_then_type(|d| d.go(View::Thing(*it))));
    s.run(400.0);
    s
}

#[test]
fn whatever_things_are_called_their_names_are_read_and_told_apart() {
    let mut s = called();
    let mut all = vec![];
    for (wide, size, buttons) in
        [(1440.0, 100, false), (860.0, 100, false), (860.0, 100, true), (1000.0, 200, false), (1000.0, 200, true)]
    {
        crate::top::AS_ON_WINDOWS.set(buttons);
        s.window.nova.act(|d| d.show_size(size));
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(400.0);
        let at = format!("{wide} at {size} %{}", if buttons { " with buttons" } else { "" });
        s.shot(&format!("called-row-{wide}-{size}-{buttons}"));
        all.extend(poor(&mut s, &at));
        let mut read: Vec<(String, String)> = vec![];
        for it in s.all(".tab-place:not(.bye) .tab") {
            let whole = s.window.ui.attr(it, "title").and_then(|it| it.text()).unwrap_or_default();
            let (whole, part) = (whole.lines().next().unwrap_or_default().to_owned(), s.part(it, ".fades"));
            let mut says = s.window.ui.text_content(part);
            if s.window.ui.max_scroll(part).x > 1.0 {
                says = says.split(' ').next().unwrap_or_default().to_owned();
            }
            if read.iter().any(|it| it.0 != whole && it.1 == says) {
                all.push(format!("{at}: two tabs are read as {says:?}, one of them is {whole:?}"));
            }
            read.push((whole, says));
            let ([_, y, _, h], says) = (s.rect(it), s.window.ui.text_content(it));
            let word = s.part(it, ".fades");
            let [_, top, _, high] = s.rect(word);
            if says.trim().is_empty() || top < y - 0.5 || top + high > y + h + 0.5 {
                all.push(format!("{at}: a tab says {says:?}, its words stand from {top} for {high} in {y} for {h}"));
            }
        }
        s.press("#more-tabs");
        s.run(300.0);
        s.shot(&format!("called-list-{wide}-{size}"));
        let lines = s.each(".pop:not(.closing) .mi");
        if lines.iter().any(|it| it.trim().is_empty()) {
            all.push(format!("{at}: a line of the list says nothing: {lines:?}"));
        }
        if (1..lines.len()).any(|i| lines[..i].contains(&lines[i])) {
            all.push(format!("{at}: two lines of the list say the same: {lines:?}"));
        }
        for it in s.all(".pop:not(.closing) .mi") {
            let [x, _, w, _] = s.rect(it);
            if x < 0.0 || x + w > wide + 0.5 {
                all.push(format!("{at}: a line of the list leaves the window"));
            }
        }
        s.key(Key::Escape, NONE);
        s.run(300.0);
        for words in ["fix the till", "sign in", "請求書", "check", "no such thing anywhere"] {
            s.key(Key::Char('k'), CTRL);
            s.types(words);
            s.until("all was looked through", |s| !s.window.nova.desk.searching());
            s.run(300.0);
            s.shot(&format!("called-find-{}-{wide}-{size}", words.split(' ').next().unwrap()));
            all.extend(poor(&mut s, &format!("Find {words}, {at}")));
            let found: Vec<_> =
                s.all(".hit").into_iter().map(|it| s.window.ui.text_content(s.part(it, ".says"))).collect();
            if (1..found.len()).any(|i| found[..i].contains(&found[i])) {
                all.push(format!("Find {words}, {at}: two lines say the same: {found:?}"));
            }
            s.key(Key::Escape, NONE);
            s.run(300.0);
        }
    }
    assert!(all.is_empty(), "{}\n{}", all.len(), all.join("\n"));
}

/// What opens and closes is pressed again at a third and at two thirds of its way, and five times in a second.
#[test]
fn whoever_changes_their_mind_halfway_has_what_they_pressed_last() {
    let mut s = called();
    s.window.ui.set_viewport(1000.0, 800.0, 1.0);
    s.run(400.0);
    let mut all = vec![];
    // How far each thing is there from picture to picture: nothing leaps when it turns round.
    let mut films = |s: &mut Screen, what: &str, name: &str, ms: f64| {
        let mut was: Option<f32> = None;
        for _ in 0..(ms / 16.0) as usize {
            s.frame();
            let is = s.all(what).first().map_or(0.0, |it| {
                s.window.ui.node(*it).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0)
            });
            if let Some(was) = was.filter(|was| (is - was).abs() > 0.6 && is > 0.0 && *was > 0.0) {
                all.push(format!("{name}: from {was} to {is} in one picture"));
            }
            was = Some(is);
        }
    };
    let button = |s: &mut Screen, what: &str| {
        let it = s.one(what);
        s.press_with(it, stencil_ui::PointerButton::Primary);
    };
    for part in [48.0, 96.0] {
        button(&mut s, "#more-tabs");
        films(&mut s, ".pop", "the list at the end", part);
        s.key(Key::Escape, NONE);
        films(&mut s, ".pop", "the list at the end goes", part);
        button(&mut s, "#more-tabs");
        films(&mut s, ".pop", "and comes again", 300.0);
        assert_eq!(s.all(".pop:not(.closing)").len(), 1, "it was pressed last");
        s.key(Key::Escape, NONE);
        s.run(300.0);
        button(&mut s, "#find");
        films(&mut s, ".find", "Find", part);
        s.key(Key::Escape, NONE);
        films(&mut s, ".find", "Find goes", part);
        button(&mut s, "#find");
        films(&mut s, ".find", "and comes again", 300.0);
        s.types("till");
        assert_eq!(s.typed("#find-words"), "till", "it has the keyboard");
        s.key(Key::Escape, NONE);
        s.run(300.0);
        assert!(s.all(".find").is_empty() && s.window.ui.focused().is_some());
    }
    let count = s.window.nova.desk.tabs().len();
    // What is on its way out holds no press back from what lies below it.
    button(&mut s, "#find");
    s.run(300.0);
    s.key(Key::Escape, NONE);
    s.frame();
    button(&mut s, "#new-tab");
    s.run(400.0);
    assert_eq!(s.window.nova.desk.tabs().len(), count + 1, "the press went through");
    for _ in 0..5 {
        s.key(Key::Char('k'), CTRL);
        s.run(100.0);
    }
    s.run(400.0);
    assert_eq!(s.all(".find").len(), 1, "the fifth press opened it");
    s.window.nova.shut();
    s.run(400.0);
    s.window.nova.act_then_type(|d| d.run(Command::LastTab));
    s.window.nova.act(|d| d.ctrl_up());
    let at = s.window.nova.desk.tab().unwrap().at;
    let talk = s.window.nova.desk.session_here().unwrap();
    let beside = Kind::Page { url: "https://example.test/beside".into(), profile: Profile::Mine };
    s.window.nova.act_then_type(|d| d.page_beside(talk, beside, "Beside"));
    s.run(400.0);
    let was = s.window.nova.desk.aside(at);
    assert_eq!(was, Some(nova_desk::Aside::Shown));
    for _ in 0..6 {
        s.window.nova.act_then_type(|d| d.turn_side(at));
        s.run(48.0);
    }
    s.run(500.0);
    assert_eq!(s.window.nova.desk.aside(at), was, "six times is where it was");
    assert_eq!(wrong(&mut s), Vec::<String>::new());
    assert!(all.is_empty(), "{}", all.join("\n"));
}
