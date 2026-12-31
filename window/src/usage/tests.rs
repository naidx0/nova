use nova_desk::{HERE, View, words};
use nova_model::{
    Down,
    health::{Span, Used},
};
use stencil_ui::{InputEvent, Key, Modifiers, Pointer};

use crate::tests::Screen;

/// Goes along the drawing by key: what each sample says, and how high its point stands over the floor.
fn reads(s: &mut Screen) -> (Vec<String>, Vec<f32>) {
    let field = s.one(".usage-chart .plot-field");
    s.window.ui.focus(field);
    s.key(Key::Home, Modifiers::default());
    let many = s.window.ui.attr(field, "aria-valuemax").unwrap().text().unwrap().parse::<usize>().unwrap() + 1;
    let floor = s.window.ui.rect_now(s.one(".plot-floor")).raw();
    let mut all = (vec![], vec![]);
    for n in 0..many {
        let now = s.window.ui.attr(field, "aria-valuenow").unwrap().text().unwrap().into_owned();
        assert_eq!(now, n.to_string(), "one key, one sample");
        let dot = s.window.ui.rect_now(s.one(".plot-dot")).raw();
        all.0.push(s.says(".plot-says"));
        all.1.push(floor.y + floor.h - dot.y - dot.h / 2.0);
        s.key(Key::Right, Modifiers::default());
    }
    s.window.ui.blur();
    s.run(100.0);
    all
}

fn point_at(s: &mut Screen, x: f32, y: f32) {
    s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
    s.frame();
}

/// Names in small letters. Grok is called "Grok Build" where Nova can install it, and these tests are not about that.
fn short(names: &str) -> String {
    names.to_lowercase().replace("grok build", "grok")
}

/// So that each bar shows where one should be by now.
fn paced(s: &mut Screen, name: &str) -> Vec<Used> {
    use nova_model::health::{Theirs, Whose};
    let now = s.window.nova.desk.now();
    let at = |minutes: u32, percent, over: f64| Span {
        minutes: Some(minutes),
        model: String::new(),
        percent,
        until: Some(now + (f64::from(minutes) * 60_000.0 * (1.0 - over)) as i64),
    };
    let of = |agent: &str, plan: &str, spans| Used {
        agent: agent.into(),
        at: now,
        plan: plan.into(),
        spans,
        ..Used::default()
    };
    let model = |model: &str, it: Span| Span { model: model.into(), ..it };
    let long = "Claude and GPT models";
    let omp = vec![
        Theirs {
            of: "ChatGPT".into(),
            plan: "pro".into(),
            spans: vec![at(10_080, 0, 0.3)],
            whose: Whose::Same("codex".into()),
            ..Theirs::default()
        },
        Theirs {
            of: "Claude".into(),
            plan: "Max 5x".into(),
            spans: vec![at(10_080, 100, 0.55)],
            whose: Whose::Another("claude".into()),
            ..Theirs::default()
        },
    ];
    let mut never = at(300, 0, 0.0);
    never.until = None;
    let all = vec![
        of("claude", "max", vec![at(300, 80, 0.4), at(10_080, 34, 0.71)]),
        of("codex", "pro", vec![at(300, 95, 0.6), at(10_080, 50, 0.5)]),
        of("antigravity", "", vec![model(long, never), model(long, at(10_080, 12, 0.9))]),
        of("grok", "Premium", vec![at(43_200, 71, 0.2)]),
        Used { others: omp, ..of("omp", "", vec![]) },
    ];
    s.window.nova.desk.hear(HERE, Down::Plans(all.clone()));
    s.run(300.0);
    s.shots(&format!("pace-{name}"), &[(1440.0, 1300.0), (860.0, 1300.0), (480.0, 1500.0)], 300.0);
    all
}

/// "Pace indicators on where you should be to finish on pace with your plan usage."
#[test]
fn a_mark_in_each_limit_stands_where_even_use_would_be_and_goes_on_with_the_time() {
    let mut s = opened();
    s.window.ui.set_viewport(1440.0, 1300.0, 1.0);
    paced(&mut s, "one");
    // Of eight bars only the one that nobody has begun has none.
    assert_eq!((s.all(".usage-limit .pace").len(), s.all(".usage-limit .pace-mark").len()), (8, 7));
    let place = |s: &mut Screen, n: usize| {
        let mark = in_cards(s, ".usage-limit .pace-mark")[n];
        let pace = s.window.ui.parent(mark).unwrap();
        let bar = s.window.ui.children(pace)[0];
        let ([x, y, w, h], [mx, my, mw, mh]) = (s.rect(bar), s.rect(mark));
        assert!(mx >= x - 0.1 && mx + mw <= x + w + 0.1, "inside: {mx} {mw} in {x} {w}");
        assert!(my < y && my + mh > y + h && mw >= 2.0, "it stands out of what is full");
        (mx - x) / (w - mw)
    };
    // Codex, which is nearly used up, then Antigravity, Claude, Grok and OMP.
    for (n, part) in [0.6, 0.5, 0.9, 0.4, 0.71, 0.2, 0.55].into_iter().enumerate() {
        assert!((place(&mut s, n) - part).abs() < 0.01, "{n}: {} for {part}", place(&mut s, n));
    }
    let bar = s.one(".usage-limit .pace[aria-valuenow='34']");
    let says = |s: &Screen, what: &str| s.window.ui.attr(bar, what).unwrap().text().unwrap().into_owned();
    for what in ["title", "aria-valuetext"] {
        assert_eq!(says(&s, what), "34% used, 71% of the week is over: at this pace it lasts.");
    }
    assert_eq!((says(&s, "role"), says(&s, "tabindex")), ("meter".into(), "0".into()));
    // At both ends it stays in the bar.
    let now = s.window.nova.desk.now();
    let week = |percent, left| Span { until: Some(now + left), ..span(now, 10_080, percent, 0) };
    let spans = vec![week(3, 7 * 86_400_000 - 120_000), week(100, 60_000)];
    let ends = Used { agent: "claude".into(), at: now, spans, ..Used::default() };
    s.window.nova.desk.hear(HERE, Down::Plans(vec![ends]));
    s.run(300.0);
    assert!(place(&mut s, 0) < 0.01 && place(&mut s, 1) > 0.99);
    // An hour later it went on by itself, and no agent said anything.
    let later = now + 3_600_000;
    // As if it was said then, or the page would ask again.
    let five = Used { agent: "claude".into(), at: later, spans: vec![span(now, 300, 50, 4)], ..Used::default() };
    s.window.nova.desk.hear(HERE, Down::Plans(vec![five]));
    s.run(300.0);
    let before = place(&mut s, 0);
    crate::nova::WALL.set(Some(later));
    s.jump(61.0);
    s.run(100.0);
    let after = place(&mut s, 0);
    assert!((after - before - 0.2).abs() < 0.02, "{before} and then {after}");
}

/// The cards as one reads them: from the top, and of two at one height the left one first.
fn cards(s: &mut Screen) -> Vec<stencil_ui::NodeId> {
    let mut all: Vec<_> = s.all(".usage-plan").into_iter().map(|it| (s.rect(it), it)).collect();
    all.sort_by(|(a, _), (b, _)| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    all.into_iter().map(|it| it.1).collect()
}

/// This in each of them, in the same order.
fn in_cards(s: &mut Screen, what: &str) -> Vec<stencil_ui::NodeId> {
    cards(s).into_iter().flat_map(|it| s.window.ui.query_all_in(it, what).unwrap()).collect()
}

const CLUB: &str = "The sewing club of the old harbour road";
const LONG_PLAN: &str = "enterprise for education and research";

fn long_names(s: &mut Screen) {
    agents(s, &[], "", true);
    let now = s.window.nova.desk.now();
    let plans = vec![
        plan(now, "claude", "max", 34, 61),
        plan(now, "codex", LONG_PLAN, 3, 8),
        plan(now, "codex@3", LONG_PLAN, 12, 71),
    ];
    s.window.nova.desk.hear(HERE, Down::Plans(plans));
    s.run(300.0);
}

/// So long is no name of one's own plan, and none of it is cut off.
#[test]
fn a_card_says_long_names_whole_and_its_dots_stay_beside_them() {
    let mut s = opened();
    long_names(&mut s);
    let card = s.all(".usage-plan").into_iter().find(|it| s.window.ui.text_content(*it).contains(CLUB)).unwrap();
    let in_it = |s: &Screen, what: &str| s.window.ui.query_all_in(card, what).unwrap()[0];
    for wide in [1440.0, 860.0, 480.0] {
        s.window.ui.set_viewport(wide, 1000.0, 1.0);
        s.run(300.0);
        let about = in_it(&s, ".usage-about");
        assert!(!s.window.ui.has_class(about, "fades"));
        let ([x, y, w, h], next) = (s.rect(about), {
            let old = in_it(&s, ".usage-old");
            s.rect(old)
        });
        let [_, cy, _, ch] = s.rect(card);
        assert!(x + w <= next[0] + 0.5 && y >= cy && y + h <= cy + ch, "it has its place at {wide}");
        assert!(wide > 1000.0 || h > 30.0, "and takes a second line at {wide}: {h}");
    }
}

/// A long plan at the right of its name left that a third of the card, in four lines.
#[test]
fn at_the_foot_a_long_plan_stands_under_its_name_and_a_short_one_beside_it() {
    let mut s = opened();
    long_names(&mut s);
    let at = |s: &mut Screen, name: &str| {
        s.over_nothing();
        s.run(400.0);
        let number = s.one(&format!("[id^='says-plan-{name}']"));
        s.over(number);
        s.run(600.0);
        s.shot(&format!("foot-{name}"));
        let line = s.all(".foot-body:not(.bye) .foot-whose")[0];
        let (name, plan) = (
            s.window.ui.query_all_in(line, ".limit-name").unwrap()[0],
            s.window.ui.query_all_in(line, "b").unwrap()[0],
        );
        (s.rect(line), s.rect(name), s.rect(plan))
    };
    let (line, name, plan) = at(&mut s, "codex");
    let (own, more) = (s.all(".foot-body:not(.bye) .foot-whose"), s.all(".foot-body:not(.bye) .foot-says-one"));
    let font = |it| {
        use stencil_ui::css::Property;
        [Property::FontSize, Property::FontWeight].map(|of| s.window.ui.node(it).style().computed.number(of))
    };
    assert_eq!((own.len(), font(own[0])), (2, font(own[1])), "each account is a heading");
    let ([_, y, _, h], next) = (s.rect(more[2]), s.rect(own[1]));
    assert!(next[1] - y - h > 12.0, "with room above it: {y} {h} {next:?}");
    assert!(plan[1] >= name[1] + name[3] - 0.5 && plan[0] - line[0] < 1.0, "under it: {name:?} {plan:?}");
    assert!(name[2] > line[2] - 1.0 && name[3] < 40.0, "and the name has the whole line: {name:?} in {line:?}");
    let (line, name, plan) = at(&mut s, "claude");
    assert!((plan[1] - name[1]).abs() < 1.0 && plan[0] + plan[2] > line[0] + line[2] - 1.0, "{name:?} {plan:?}");
}

/// "OMP just repeats Claude information", "Claude and GPT models," twice, and "Sign in" for one that answers.
#[test]
fn a_card_repeats_no_other_and_never_cuts_the_stretch_that_tells_two_lines_apart() {
    let mut s = opened();
    agents(&mut s, &["omp", "grok"], "", false);
    s.press("#joins-omp");
    s.run(300.0);
    let menu = s.each(".pop:not(.closing) .mi");
    assert!(menu.len() == 8 && s.all(".term").is_empty(), "which plan, and no list of 108 rows: {menu:?}");
    s.key(Key::Escape, Modifiers::default());
    s.window.ui.set_viewport(1440.0, 1300.0, 1.0);
    paced(&mut s, "two");
    assert!(s.all("#joins-omp").is_empty() && !s.all(".usage-joins").is_empty());
    let theirs = s.each(".usage-theirs");
    assert_eq!(theirs[0], "Uses Codex, Work");
    assert!(theirs[1].starts_with("Claude, Max 5xnot the account of Claude CodeWeek100%"), "{theirs:?}");
    for wide in [1440.0, 860.0, 480.0] {
        s.window.ui.set_viewport(wide, 1300.0, 1.0);
        s.run(300.0);
        // The model stands once and whole, and under it each of its stretches in the words of all other cards.
        let models = s.all(".usage-group > p");
        assert_eq!(s.each(".usage-group > p"), ["Claude and GPT models"], "{wide}");
        assert!(s.rect(models[0])[3] < 20.0, "in one line at {wide}");
        let group = s.window.ui.parent(models[0]).unwrap();
        let names = s.window.ui.query_all_in(group, ".limit-name").unwrap();
        let names: Vec<_> = names.into_iter().map(|it| s.window.ui.text_content(it)).collect();
        assert_eq!(names, ["5 hours", "Week"], "{wide}");
    }
    let (card, last) = (s.rect(s.one(".usage-joins")), s.all(".usage-joins .usage-join, .usage-joins .usage-more"));
    let below = last.into_iter().map(|it| s.rect(it)).map(|it| it[1] + it[3]).fold(0.0, f32::max);
    assert!(card[1] + card[3] - below < 24.0, "it is as high as what is in it");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_pace() {
    let mut s = opened();
    agents(&mut s, &["omp", "grok"], "", false);
    for (theme, dark) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", theme));
        paced(&mut s, dark);
    }
    long_names(&mut s);
    for (theme, dark) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", theme));
        s.over_nothing();
        let sizes = [(1440.0, 1000.0), (860.0, 1000.0), (480.0, 1100.0)];
        s.shots(&format!("long-names-{dark}"), &sizes, 400.0);
        s.window.ui.set_viewport(1440.0, 1000.0, 2.0);
        s.run(200.0);
        let number = s.one("[id^='says-plan-codex']");
        s.over(number);
        s.run(600.0);
        s.shot(&format!("long-names-foot-card-{dark}"));
        s.over_nothing();
        s.press("[id^='says-plan-codex']");
        s.run(600.0);
        s.shot(&format!("long-names-foot-sheet-{dark}"));
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

#[test]
fn the_page_of_limits_and_each_card_have_one_left_and_one_right_edge() {
    let mut s = opened();
    his(&mut s);
    let now = s.window.nova.desk.now();
    spent(&mut s, daily(now, &[("claude", "claude-opus", 91_000), ("codex", "gpt-6-3-astra", 50_000)], 20));
    s.run(300.0);
    for wide in [1440.0, 860.0, 480.0] {
        s.window.ui.set_viewport(wide, 1700.0, 1.0);
        s.run(300.0);
        let page = s.one(".usage-in");
        s.one_edge(page, ".usage-plan, .usage-chart, .several", &format!("the page at {wide}"));
        for card in s.all(".usage-plan") {
            let name = s.window.ui.text_content(card);
            s.one_edge(card, "nothing", &format!("a card at {wide}: {name}"));
        }
    }
}

/// Limits as they were in the owner's picture: Claude on two computers, one at its end, Antigravity with four lines, two with
/// one line, OMP that spends plans of others, and Devin only on the other computer.
fn his(s: &mut Screen) -> Vec<Used> {
    use nova_model::{AgentInfo, Got, Host, HostId, PROTOCOL, StartId, ThingId, health::Theirs, health::Whose};
    let info = |name: &str, label: &str, there: bool| AgentInfo {
        name: name.into(),
        label: label.into(),
        version: there.then(|| "1.0.0".into()),
        signed_in: there.then_some(name != "omp"),
        ..AgentInfo::default()
    };
    let six = |devin: bool| {
        vec![
            info("claude", "Claude Code", true),
            info("codex", "Codex", true),
            info("antigravity", "Antigravity", true),
            info("grok", "Grok Build", true),
            info("omp", "OMP", true),
            info("devin", "Devin", devin),
        ]
    };
    said_agents(s, six(false));
    let now = s.window.nova.desk.now();
    let of = |agent: &str, plan: &str, spans| Used {
        agent: agent.into(),
        at: now,
        plan: plan.into(),
        spans,
        ..Used::default()
    };
    let model = |model: &str, it: Span| Span { model: model.into(), ..it };
    let (day, week) = (|percent| span(now, 300, percent, 3), |percent| span(now, 10_080, percent, 60));
    let long = "Claude and GPT models";
    let same = |agent: &str| Theirs { spans: vec![week(100)], whose: Whose::Same(agent.into()), ..Theirs::default() };
    let here = vec![
        of("claude", "max 5x", vec![day(12), week(100)]),
        of("codex", "pro", vec![week(1)]),
        of(
            "antigravity",
            "pro",
            vec![model("Gemini", day(0)), model("Gemini", week(3)), model(long, day(0)), model(long, week(22))],
        ),
        of("grok", "Premium", vec![span(now, 43_200, 42, 200)]),
        Used { others: vec![same("claude"), same("codex")], ..of("omp", "", vec![]) },
    ];
    s.window.nova.act(|d| {
        d.link("other");
        let name = "DESKTOP-AB12CD3".into();
        let host =
            Host { id: HostId::new(), name, system: "windows".into(), laptop: false, made: None, version: "1".into() };
        d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear("other", Down::Rows { rev: 1, rows: vec![], anew: true });
        (1..500).for_each(|id| d.hear("other", Down::Got { id, got: Ok(Got::Agents(six(true))) }));
        d.hear(
            "other",
            Down::Plans(vec![of("claude", "max 20x", vec![span(now, 300, 41, 2), span(now, 10_080, 30, 90)])]),
        );
    });
    s.window.nova.desk.hear(HERE, Down::Plans(here.clone()));
    s.run(300.0);
    // The engine of this test says that it knows of no plan, and takes these away with that.
    s.until("its engine has said", |s| !s.each(".usage-old").contains(&"Asking".to_owned()));
    s.window.nova.desk.hear(HERE, Down::Plans(here.clone()));
    s.run(300.0);
    here
}

/// "Codex and Grok have one line and take the height of the card beside them, so half of the page is empty ground."
#[test]
fn a_card_is_as_high_as_what_is_in_it_and_the_next_one_stands_in_the_shorter_column() {
    let mut s = opened();
    let mut plans = his(&mut s);
    s.window.ui.set_viewport(1440.0, 1300.0, 1.0);
    s.run(300.0);
    let places = |s: &mut Screen| {
        let all = s.all(".usage-plan").into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it)));
        all.collect::<Vec<_>>()
    };
    let all = places(&mut s);
    assert_eq!(all.len(), 7, "{all:?}");
    let ends = |x: f32| all.iter().filter(|it| it.1[0] == x).map(|it| it.1[1] + it.1[3]).fold(0.0, f32::max);
    let (left, right) = (all[0].1[0], all.iter().map(|it| it.1[0]).fold(0.0, f32::max));
    let least = all.iter().map(|it| it.1[3]).fold(f32::MAX, f32::min);
    assert!(left < right && (ends(left) - ends(right)).abs() < 160.0, "{all:?}");
    assert!(least < 90.0, "the one with one line is low: {least}");
    // OMP spends plans that have their own cards, so its card is one line with the same room above and under it.
    let omp = all.iter().find(|it| it.0.starts_with("OMP")).unwrap();
    assert!(omp.0.contains("Uses Claude Code and Codex") && omp.1[3] == 48.0, "{omp:?}");
    for x in [left, right] {
        let mut own: Vec<_> = all.iter().filter(|it| it.1[0] == x).map(|it| it.1).collect();
        own.sort_by(|a, b| a[1].total_cmp(&b[1]));
        assert!(own.windows(2).all(|it| (it[1][1] - it[0][1] - it[0][3] - 12.0).abs() < 0.6), "no hole: {own:?}");
    }
    // Other numbers, and each stands where it stood.
    let now = s.window.nova.desk.now();
    let grok = Used {
        agent: "grok".into(),
        at: now,
        plan: "Premium".into(),
        spans: vec![span(now, 43_200, 51, 200)],
        ..Used::default()
    };
    plans.retain(|it| it.agent != "grok");
    plans.push(grok);
    s.window.nova.desk.hear(HERE, Down::Plans(plans));
    s.run(300.0);
    let after = places(&mut s);
    assert!(s.says(".usage-seats").contains("51%"));
    assert!(all.iter().zip(&after).all(|(a, b)| a.1 == b.1), "{all:?} {after:?}");
    // Also where a card is narrow: it has no number whose age one would have to know.
    s.window.ui.set_viewport(860.0, 1300.0, 1.0);
    s.run(300.0);
    let omp = places(&mut s).into_iter().find(|it| it.0.starts_with("OMP")).unwrap();
    assert!(omp.1[3] == 48.0 && !omp.0.contains("Just now"), "{omp:?}");
    // In a narrow window they stand under each other, in the order that they had.
    s.window.ui.set_viewport(480.0, 1500.0, 1.0);
    s.run(300.0);
    let says: Vec<_> = cards(&mut s).into_iter().map(|it| s.window.ui.text_content(it)).collect();
    let begins = ["Claude Code", "Antigravity", "Claude Code", "Codex", "Grok", "OMP", "Add a provider"];
    let order = |all: &[&str]| {
        let mut all: Vec<_> = all.iter().map(|it| it.to_string()).collect();
        all.sort();
        all
    };
    assert_eq!(says.len(), begins.len());
    assert!(says[0].starts_with("Claude Code") && says[1].starts_with("Claude Code"), "one maker together: {says:?}");
    assert!(says[6].starts_with("Add a provider"), "{says:?}");
    let short: Vec<_> = says.iter().map(|it| *begins.iter().find(|name| it.starts_with(**name)).unwrap()).collect();
    assert_eq!(order(&short), order(&begins));
}

/// "Max 5x, on MacBook" took a second line beside "Just now" and a button that the page has already.
#[test]
fn whose_plan_it_is_stands_in_one_line_also_where_two_cards_are_narrow() {
    let mut s = opened();
    let mut plans = his(&mut s);
    s.window.ui.set_viewport(860.0, 1300.0, 1.0);
    s.run(300.0);
    let lines = |s: &mut Screen| {
        let all = in_cards(s, ".usage-about");
        let all: Vec<_> = all.into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it)[3])).collect();
        assert!(all.iter().any(|it| it.0.contains("on MacBook")), "{all:?}");
        assert!(all.iter().all(|it| it.1 < 22.0), "{all:?}");
    };
    lines(&mut s);
    // As old as it gets before it is asked again by itself.
    plans.iter_mut().for_each(|it| it.at -= 4 * 60_000);
    s.window.nova.desk.hear(HERE, Down::Plans(plans));
    s.run(300.0);
    assert!(s.each(".usage-old").contains(&"4 min ago".to_owned()), "{:?}", s.each(".usage-old"));
    lines(&mut s);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_whole_page() {
    let mut s = opened();
    his(&mut s);
    let now = s.window.nova.desk.now();
    spent(&mut s, daily(now, &[("claude", "claude-opus", 91_000), ("codex", "gpt-6-3-astra", 50_000)], 20));
    for (theme, dark) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", theme));
        let sizes = [(1800.0, 1300.0), (1440.0, 1300.0), (1280.0, 1300.0), (860.0, 1300.0), (480.0, 1700.0)];
        s.shots(&format!("whole-{dark}"), &sizes, 400.0);
    }
}

/// What the store of this computer says it used, whatever it really did.
fn spent(s: &mut Screen, rows: Vec<nova_model::health::Spending>) {
    // Of what was elsewhere nothing is known here.
    told(s, rows, nova_model::health::Logged { read: 100, ..Default::default() });
}

/// The engine says what was used in Nova, and what the programs wrote down.
fn told(s: &mut Screen, rows: Vec<nova_model::health::Spending>, logged: nova_model::health::Logged) {
    use nova_desk::Out;
    use nova_model::{Get, Got, Up};
    s.until("what the engine itself knows", |s| s.window.nova.desk.logs_read().is_none());
    let desk = &mut s.window.nova.desk;
    desk.ask_spent();
    let read = logged.read;
    let (mut rows, mut logged) = (Some(rows), Some(logged));
    for out in desk.take() {
        let Out::Say { up: Up::Get { id, get }, .. } = out else { continue };
        let got = match get {
            Get::Spent { .. } => rows.take().map(Got::Spent),
            Get::Logged { .. } => logged.take().map(Got::Logged),
            _ => None,
        };
        if let Some(got) = got {
            desk.hear(HERE, Down::Got { id, got: Ok(got) });
        }
    }
    assert!(rows.is_none() && logged.is_none(), "it asks for both");
    // What it asks next, as long as that was not all, nobody hears.
    let asks = desk.take().iter().any(|it| matches!(it, Out::Say { up: Up::Get { get: Get::Logged { .. }, .. }, .. }));
    assert_eq!(asks, read < 100);
    s.window.nova.changed(nova_desk::Show::Computers);
    s.run(100.0);
}

/// Of each of these agents so many tokens every day for so many days, today last.
fn daily(now: i64, all: &[(&str, &str, u64)], days: i64) -> Vec<nova_model::health::Spending> {
    let one = |(agent, model, tokens): &(&str, &str, u64), day: i64| nova_model::health::Spending {
        agent: (*agent).into(),
        model: (*model).into(),
        at: now - day * 86_400_000,
        tokens: tokens * (day as u64 * 7 % 5 + 1),
        ..Default::default()
    };
    (0..days).flat_map(|day| all.iter().map(move |it| one(it, day))).collect()
}

fn opened() -> Screen {
    let mut s = Screen::new();
    s.press("#usage");
    s.run(300.0);
    s.until("its own store", |s| s.window.nova.desk.spent_known());
    s
}

/// "Those things should be sliding with perfect ux": the read-out is on its way between two samples, comes where it is wanted
/// the first time, stands at the side that has room, and a key does not wait for it.
#[test]
fn the_read_out_glides_from_sample_to_sample_and_a_key_is_there_at_once() {
    let mut s = opened();
    let now = s.window.nova.desk.now();
    spent(&mut s, daily(now, &[("claude", "claude-opus", 40), ("codex", "gpt-6-3-astra", 30)], 7));
    s.over_nothing();
    s.run(300.0);
    let field = s.rect(s.one(".usage-chart .plot-field"));
    let middle = field[1] + 90.0;
    let hair = |s: &Screen| s.window.ui.rect_now(s.one(".plot-hair")).raw().x + 0.5 - field[0];
    let day = field[2] / 6.0;
    point_at(&mut s, field[0] + day * 1.1, middle);
    s.run(16.0);
    assert!((hair(&s) - day).abs() < 1.0, "there at once: {} for {day}", hair(&s));
    point_at(&mut s, field[0] + day * 1.4, middle);
    s.run(48.0);
    assert!((hair(&s) - day).abs() < 1.0, "the same day");
    point_at(&mut s, field[0] + day * 1.9, middle);
    s.run(32.0);
    let passing = hair(&s);
    assert!(passing > day + 1.0 && passing < 2.0 * day - 1.0, "on its way: {passing} between {day} and {}", 2.0 * day);
    s.run(160.0);
    assert!((hair(&s) - 2.0 * day).abs() < 1.0);
    for part in [0.0, 0.3, 0.6, 1.0] {
        point_at(&mut s, field[0] + field[2] * part, middle);
        s.run(200.0);
        let it = s.window.ui.rect_now(s.one(".plot-read")).raw();
        assert!(it.x >= field[0] - 1.0 && it.x + it.w <= field[0] + field[2] + 1.0, "{it:?} in {field:?}");
    }
    s.key(Key::Tab, Modifiers::default());
    let node = s.one(".usage-chart .plot-field");
    s.window.ui.focus(node);
    s.key(Key::Home, Modifiers::default());
    s.takes_key(Key::Right, Modifiers::default());
    s.frame();
    assert!((hair(&s) - day).abs() < 1.0, "{} for {day}", hair(&s));
}

/// Another time or another provider: the old drawing goes over into the new one, and nothing of it is left after that.
#[test]
fn another_range_moves_the_drawing_over_and_leaves_one() {
    use stencil_ui::css::Property;
    let mut s = opened();
    let now = s.window.nova.desk.now();
    spent(&mut s, daily(now, &[("claude", "claude-opus", 40), ("codex", "gpt-6-3-astra", 30)], 90));
    s.run(400.0);
    let seen = |s: &Screen, what: &str| {
        s.window.ui.node(s.one(what)).style().computed.number(Property::Opacity).unwrap_or(1.0)
    };
    for press in ["#usage-month", "#usage-provider-claude", "#usage-day"] {
        // The press itself takes three pictures.
        let node = s.one(press);
        let (x, y) = s.middle(node);
        let (pointer, mods) = (Pointer::default(), Modifiers::default());
        let button = stencil_ui::PointerButton::Primary;
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        s.run(48.0);
        let [old, new] = [".plot-ink.was .plot-moves", ".plot-ink:not(.was) .plot-moves"].map(|it| seen(&s, it));
        assert!(old > 0.0 && old < 1.0 && new > 0.0 && new < 1.0, "{press}: {old} goes, {new} comes");
        s.run(240.0);
        assert_eq!((s.all(".plot-ink").len(), seen(&s, ".plot-ink .plot-moves")), (1, 1.0), "{press}");
    }
}

/// Pressed again before the first movement was over, each drawing goes on from what one sees of it.
#[test]
fn ranges_pressed_in_a_row_let_no_drawing_jump() {
    use stencil_ui::css::Property;
    let mut s = opened();
    let now = s.window.nova.desk.now();
    spent(&mut s, daily(now, &[("claude", "claude-opus", 40), ("codex", "gpt-6-3-astra", 30)], 90));
    s.run(400.0);
    let seen = |s: &Screen| {
        let all = s.all(".plot-moves").into_iter();
        all.map(|it| (it, s.window.ui.node(it).style().computed.number(Property::Opacity).unwrap_or(1.0)))
            .collect::<Vec<_>>()
    };
    for press in ["#usage-month", "#usage-quarter", "#usage-day", "#usage-month", "#usage-week"] {
        let node = s.one(press);
        let before = seen(&s);
        s.window.ui.click(node);
        s.frame();
        let after = seen(&s);
        for (it, much) in before {
            let now = after.iter().find(|one| one.0 == it).map_or(0.0, |it| it.1);
            assert!((now - much).abs() < 0.5, "{press}: from {much} to {now} in one picture");
        }
        s.frame();
    }
    s.run(400.0);
    assert_eq!(s.all(".plot-ink").len(), 1);
}

/// The pointer leaves while the read-out is on its way, and comes back at the other end before it is gone.
#[test]
fn the_read_out_goes_on_from_where_it_is_when_the_pointer_leaves_and_comes_back() {
    let mut s = opened();
    let now = s.window.nova.desk.now();
    spent(&mut s, daily(now, &[("claude", "claude-opus", 40)], 90));
    s.over_nothing();
    s.run(200.0);
    let field = s.rect(s.one(".usage-chart .plot-field"));
    let hair = |s: &Screen| s.window.ui.rect_now(s.one(".plot-hair")).raw().x + 0.5 - field[0];
    let (middle, day) = (field[1] + field[3] / 2.0, field[2] / 6.0);
    point_at(&mut s, field[0] + day, middle);
    s.run(200.0);
    point_at(&mut s, field[0] + day * 5.0, middle);
    s.frame();
    let passing = hair(&s);
    assert!(passing > day && passing < 4.0 * day, "on its way: {passing}");
    point_at(&mut s, field[0] + day * 5.0, field[1] - 60.0);
    let left = hair(&s);
    assert!(left >= passing && left < 4.9 * day, "left: from {passing} to {left} of {}", 5.0 * day);
    point_at(&mut s, field[0] + day, middle);
    let back = hair(&s);
    assert!(back > 1.5 * day, "back: from {left} to {back}");
    s.run(200.0);
    assert!((hair(&s) - day).abs() < 1.0);
}

/// Nothing is no number before the store has answered, five models come before the others, and a long name moves no number.
#[test]
fn usage_holds_with_nothing_with_one_and_with_many() {
    let mut s = opened();
    spent(&mut s, vec![]);
    assert!(s.all(".usage-week").is_empty(), "\"Not used yet\" says it once: {}", s.says(".usage-week"));
    let mut before = daily(s.window.nova.desk.now(), &[("claude", "claude-opus", 700)], 1);
    before.iter_mut().for_each(|it| it.at -= 20 * 86_400_000);
    spent(&mut s, before.clone());
    assert!(s.all(".usage-total, .usage-counts > span").is_empty(), "one sentence and no zero");
    assert!(s.says(".usage-week").contains("No agent used any in the last 7 days."), "{}", s.says(".usage-week"));
    assert!(s.all(".usage-chart").is_empty());
    for (theme, name) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", theme));
        s.shots(&format!("usage-none-{name}"), &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    }
    let now = s.window.nova.desk.now();
    spent(&mut s, daily(now, &[("claude", "claude-opus", 1_900)], 1));
    // Its models are the list below since there is one of all models.
    assert_eq!((s.all(".usage-provider").len(), s.all(".usage-model").len(), s.all(".usage-each").len()), (1, 0, 1));
    assert_eq!(s.all(".usage-providers .usage-full").len(), 0, "alone there is nothing to compare it with");
    // Short everywhere since 27 December ("make millions like 903M"), and to the last one for whoever points at it or hears it.
    assert_eq!(s.each(".usage-amount"), ["1.9k"], "the sum above says that of its agent");
    for what in ["title", "aria-label"] {
        for it in s.all(".usage-count") {
            assert_eq!(s.window.ui.attr(it, what).unwrap().text().unwrap(), "1,900");
        }
    }
    let edge = |s: &mut Screen, what: &str| s.rect(s.one(what)).iter().step_by(2).sum::<f32>();
    assert!((edge(&mut s, ".usage-amount") - edge(&mut s, ".usage-in")).abs() < 0.6, "it ends where the page does");
    assert_eq!(s.each(".plot-across span"), ["500", "1k", "1.5k", "2k"], "each line says its own number");
    let left = |s: &mut Screen, what: &str| s.rect(s.all(what)[0])[0];
    assert_eq!(left(&mut s, ".usage-none"), left(&mut s, ".usage-in"));
    s.shots("usage-one-day", &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    let long = "a-model-that-somebody-gave-a-name-with-very-many-words-in-it-so-that-no-window-has-the-room-for-it";
    let models: Vec<_> = (0..9)
        .map(|n| format!("claude-{}", ["opus", "sonnet", "haiku"][n % 3].to_owned() + &format!("-{}", n + 1)))
        .collect();
    let mut all = vec![
        ("codex", "gpt-6-3-astra", 70_000),
        ("gemini", "gemini-4-neon", 42_000),
        ("grok", "grok-6", 21_000),
        ("copilot", "gpt-6-2-sol", 9_000),
        ("pretend", long, 4_000),
        ("cursor", "composer", 3_000),
        ("opencode", "qwen4", 2_000),
        ("antigravity", "gemini-4-pro", 1_000),
    ];
    all.extend(models.iter().map(|it| ("claude", it.as_str(), 12_000)));
    spent(&mut s, daily(now, &all, 90));
    // Nine are more than a page likes to name at once, and so are nine models.
    assert_eq!((s.all(".usage-provider").len(), s.all(".usage-model").len()), (5, 0));
    assert_eq!(s.says("#usage-more-providers"), "Show 4 more");
    assert_eq!(s.all(".plot-ink:not(.was) .plot-line").len(), 4, "all together and the three largest");
    s.press("#usage-more-providers");
    assert_eq!((s.all(".usage-provider").len(), s.says("#usage-more-providers")), (9, "Show less".into()));
    s.press("#usage-provider-claude");
    assert_eq!((s.all(".usage-model").len(), s.says("#usage-more-claude")), (5, "Show 4 more".into()));
    assert_eq!((s.all(".usage-provider .usage-full").len(), s.all(".usage-model .usage-full").len()), (9, 5));
    assert!(s.all(".usage-ink").iter().all(|it| !s.window.ui.children(*it).is_empty()), "no place is empty");
    // A mark has the same ink wherever it stands on the page.
    let inks: std::collections::HashSet<_> = s
        .all(".usage-ink")
        .into_iter()
        .map(|it| format!("{:?}", s.window.ui.node(it).style().computed.color(stencil_ui::css::Property::Color)))
        .collect();
    assert_eq!(inks.len(), 1, "{inks:?}");
    let left = |s: &mut Screen, what: &str| s.all(what).into_iter().map(|it| s.rect(it)[0]).collect::<Vec<_>>();
    // The button has 10 of its own before its words.
    let (more, names) = (left(&mut s, "#usage-more-claude")[0] + 10.0, left(&mut s, ".usage-name"));
    assert!(names.iter().all(|it| (it - more).abs() < 0.6), "{more} under {names:?}");
    for wide in [480.0, 860.0, 1440.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(200.0);
        let ends: Vec<_> = s.all(".usage-amount").into_iter().map(|it| s.rect(it)).map(|it| it[0] + it[2]).collect();
        assert!(ends.iter().all(|it| (it - ends[0]).abs() < 0.6), "one edge: {ends:?}");
        let page = s.rect(s.one(".usage-in"));
        // The sign of a provider hangs before the words, and with it what lights up a row; in the narrowest pane it is still in there.
        let pane = s.rect(s.one(".usage"));
        for (what, hangs) in
            [(".usage-provider", 35.0), (".usage-model", 35.0), (".plot-across span", 11.0), (".plot-names span", 11.0)]
        {
            for it in s.all(what) {
                let it = s.window.ui.rect_now(it).raw();
                assert!(it.x >= pane[0], "{what} at {wide}: {it:?} in {pane:?}");
                assert!(
                    it.x >= page[0] - hangs - 0.6 && it.x + it.w <= page[0] + page[2] + 11.0,
                    "{what} at {wide}: {it:?}"
                );
            }
        }
    }
    s.press("#usage-provider-claude");
    // The one that the pointer is on comes forward, also when it is none of the three.
    s.window.ui.set_viewport(1440.0, 1700.0, 1.0);
    s.run(200.0);
    let node = s.one("#usage-provider-pretend");
    s.over(node);
    s.run(200.0);
    assert_eq!(s.all(".plot-ink:not(.was) .plot-line").len(), 2);
    s.over_nothing();
    s.run(200.0);
    s.press("#usage-more-providers");
    for (theme, name) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", theme));
        for range in ["week", "quarter"] {
            s.press(&format!("#usage-{range}"));
            s.shots(&format!("usage-six-{range}-{name}"), &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
        }
        let [x, y, w, _] = s.rect(s.one(".usage-chart .plot-field"));
        point_at(&mut s, x + w * 0.3, y + 60.0);
        s.run(200.0);
        let parts = left(&mut s, ".plot-part .fades");
        assert!(
            parts.len() == 4 && parts.iter().all(|it| (it - parts[0]).abs() < 0.6),
            "one without a sign: {parts:?}"
        );
        s.shots(&format!("usage-read-{name}"), &[(1440.0, 900.0)], 300.0);
        s.over_nothing();
    }
    // As long as it reads nobody knows that there was none.
    told(&mut s, before, nova_model::health::Logged { read: 40, ..Default::default() });
    s.run(200.0);
    let says = s.says(".usage-week");
    assert!(says.contains("Reading the logs, 40%") && !says.contains("No agent used any"), "{says}");
}

#[test]
fn usage_wakes_each_minute_without_a_message_from_an_agent() {
    use crate::areas::Area;
    let mut s = Screen::new();
    let mut page = super::Page::new(s.window.ui.root());
    s.window.ui.set_occluded(true);
    assert_eq!(page.beat(&mut s.window.ui, &s.window.nova), None);
    s.window.ui.set_occluded(false);
    for _ in 0..2 {
        let now = s.window.nova.clock;
        assert_eq!(page.beat(&mut s.window.ui, &s.window.nova), Some(now + 60.0));
        s.jump(61.0);
    }
}

/// Activity has its own graph. The plan section stays limited to provider limits.
#[test]
fn a_press_on_the_bars_opens_usage_and_the_limits_stay_current() {
    let mut s = Screen::new();
    s.say("used 300 34 108\nsay There");
    s.until("the answer", |s| s.says(".answer").contains("There"));
    s.press("#usage");
    s.until("the plan", |s| !s.all(".usage-limit").is_empty());
    s.run(500.0);
    let says = s.says(".usage-seats");
    for it in ["5 hours", "34%", "new in 1 h 4"] {
        assert!(says.contains(it), "{it} in {says}");
    }
    for it in ["$", "oken", "Used", "30 days", "price"] {
        assert!(!says.contains(it), "{it} in {says}");
    }

    // A minute later it says anew how long that still goes, though no agent said anything.
    let until = Some(crate::nova::now() + 120_400);
    let span = Span { minutes: Some(300), model: String::new(), percent: 34, until };
    let plan = Used {
        agent: "pretend".into(),
        at: crate::nova::now(),
        spans: vec![span],
        plan: "max".into(),
        ..Used::default()
    };
    s.window.nova.desk.hear(HERE, Down::Plans(vec![plan.clone()]));
    s.until("how long", |s| s.says(".usage").contains("new in 3 min"));
    std::thread::sleep(std::time::Duration::from_millis(500));
    // The page asked when it opened, and a busy computer answers that only now.
    s.frame();
    s.window.nova.desk.hear(HERE, Down::Plans(vec![plan]));
    s.jump(61.0);
    assert!(s.says(".usage").contains("new in 2 min"), "{}", s.says(".usage"));

    // Another turn, and the page says what that one left.
    let mut other = s.beside();
    // It opens where this one is.
    other.press("#new-tab");
    other.say("used 300 51 108\nsay More");
    other.until("the answer", |s| s.says(".answer").contains("More"));
    s.until("the new number", |s| s.says(".usage").contains("51%"));
    s.press("#usage-again");
    assert_eq!((s.window.nova.desk.front(), s.all(".usage-limit").len()), (View::Usage, 1));
    // Its tab has its name. The sign to ask again stands in its first line, and that where the first line of a page is.
    assert!(s.all(".pane-head").is_empty());
    let [pane, line, again] = [".pane", ".usage-head h2", "#usage-again"].map(|it| s.rect(s.one(it)));
    let middle = |it: [f32; 4]| it[1] + it[3] / 2.0;
    assert!((middle(line) - middle(again)).abs() < 1.0, "{line:?} beside {again:?}");
    assert!((line[1] - pane[1] - 64.0).abs() < 6.0, "{line:?} in {pane:?}");
}

#[test]
fn before_an_agent_has_said_anything_the_page_says_so() {
    let mut s = Screen::new();
    s.press("#usage");
    s.run(300.0);
    s.until("who is set up", |s| !s.window.nova.desk.seats().besides.is_empty());
    s.run(100.0);
    assert_eq!(s.each(".usage-seats"), [words::NO_PLAN], "one sentence, and no list of who has none");

    // The keys open it, too, also from the settings.
    s.press("#control");
    assert!(s.all(".usage").is_empty());
    s.press("#settings");
    s.key(Key::Char('U'), Modifiers { primary: true, shift: true, ..Modifiers::default() });
    s.run(48.0);
    assert_eq!(s.all(".usage").len(), 1);
}

fn span(now: i64, minutes: u32, percent: u8, hours: i64) -> Span {
    Span { minutes: Some(minutes), model: String::new(), percent, until: Some(now + hours * 3_600_000 + 60_000) }
}

fn plan(now: i64, agent: &str, plan: &str, day: u8, week: u8) -> Used {
    let spans = vec![span(now, 300, day, 3), span(now, 10_080, week, 60)];
    Used { agent: agent.into(), at: now, spans, plan: plan.into(), ..Used::default() }
}

/// These are set up: four accounts at Claude, three at Codex and one at each of the others. Whoever is in is so with all
/// but two of them. `uses` is the account at Claude that is in use.
fn agents(s: &mut Screen, besides: &[&str], uses: &str, is_in: bool) {
    use nova_model::{Account, Accounts, AgentInfo};
    let account = |id: &str, name: &str, signed_in| Account {
        id: id.into(),
        name: name.into(),
        signed_in: Some(signed_in && is_in),
        sign_in: format!("made-up login {id}"),
        sign_out: String::new(),
    };
    let accounts = |uses: &str, all: Vec<Account>| Accounts {
        next: account("9", "New", false),
        uses: uses.into(),
        each: true,
        all,
    };
    let info = |name: &str, signed_in, accounts| AgentInfo {
        name: name.into(),
        label: words::capital(name),
        version: Some("1.0.0".into()),
        signed_in: Some(signed_in && is_in),
        accounts,
        ..AgentInfo::default()
    };
    let claude = [("", "Work", true), ("2", "Studio", true), ("3", "Lessons", true), ("4", "Home", false)];
    let codex = [("", "Work", true), ("2", "Home", true), ("3", CLUB, true)];
    let mut agents = vec![
        info("claude", true, Some(accounts(uses, claude.map(|(id, name, is)| account(id, name, is)).into()))),
        info("codex", true, Some(accounts("", codex.map(|(id, name, is)| account(id, name, is)).into()))),
    ];
    agents.extend(besides.iter().map(|it| info(it, true, None)));
    agents.push(info("antigravity", false, None));
    said_agents(s, agents);
}

fn said_agents(s: &mut Screen, agents: Vec<nova_model::AgentInfo>) {
    use nova_desk::Out;
    use nova_model::{Get, Got, Up};
    let desk = &mut s.window.nova.desk;
    // What the engine of this test has to say of its own agent goes nowhere.
    desk.do_account(0, nova_model::DoAccount::Use { agent: "pretend".into(), account: String::new() });
    let id = desk.take().into_iter().find_map(|out| match out {
        Out::Say { up: Up::Get { id, get: Get::Agents }, .. } => Some(id),
        _ => None,
    });
    desk.hear(HERE, Down::Got { id: id.unwrap(), got: Ok(Got::Agents(agents)) });
    s.run(200.0);
}

/// Somebody with everything: of the seven accounts at Claude and Codex four have a plan that says its limits.
fn set_up(s: &mut Screen, besides: &[&str]) {
    agents(s, besides, "", true);
    let now = s.window.nova.desk.now();
    let plans =
        [("claude", "max", 34, 61), ("claude@2", "pro", 92, 40), ("codex", "plus", 12, 71), ("codex@2", "pro", 3, 8)];
    let plans = plans.map(|(agent, name, day, week)| plan(now, agent, name, day, week)).into();
    s.window.nova.desk.hear(HERE, Down::Plans(plans));
    s.run(200.0);
}

/// Of four agents, and what each cost.
fn used(s: &mut Screen) {
    let now = s.window.nova.desk.now();
    let all = [
        ("grok", "grok-6", 9_000),
        ("claude@3", "claude-opus", 70_000),
        ("opencode", "qwen4", 2_000),
        ("codex", "gpt-6-3-astra", 50_000),
        ("copilot", "gpt-6-2-sol", 4_000),
    ];
    let mut rows = daily(now, &all, 20);
    // Every program counts dollars. Whoever has a plan does not pay them.
    rows.iter_mut().filter(|it| ["opencode", "codex"].contains(&&*it.agent)).for_each(|it| it.cost = 212_000);
    spent(s, rows);
}

/// Nine that are set up, fourteen accounts of them, and it is no long list: only whose limits are known has a card. "The not
/// signed in and no limit data failure ones are horrible", and on 27 December: "back to card like original".
#[test]
fn only_a_plan_with_limits_has_a_card_and_all_others_share_one_line() {
    let mut s = opened();
    used(&mut s);
    set_up(&mut s, &["gemini", "grok", "copilot", "cursor", "opencode", "pretend"]);
    let plans = [
        "Claude CodeWork, Max5 hours34%new in 3 h 01Week61%new ",
        "Claude CodeStudio, Pro5 hours92%new in 3 h 01Week40%new ",
        "CodexWork, ChatGPT Plus5 hours12%new in 3 h 01Week71%new ",
        "CodexHome, ChatGPT Pro5 hours3%new in 3 h 01Week8%new ",
    ];
    let all = cards(&mut s);
    let says: Vec<_> = all[..4].iter().map(|it| s.window.ui.text_content(*it)).collect();
    assert_eq!(all.len(), plans.len() + 1, "{says:?}");
    for (says, begins) in says.iter().zip(plans) {
        assert!(says.starts_with(begins), "{begins} and not {says}");
    }
    assert_eq!(
        s.each(".usage-beside-one").iter().map(|it| short(it)).collect::<Vec<_>>(),
        ["grok", "github copilot", "opencode", "gemini", "cursor", "pretend"],
        "what was used most first"
    );
    assert_eq!(s.says(".usage-joins"), "Add a providerAntigravitySign in", "one press for whoever is missing");
    let page = s.says(".usage-in").to_lowercase();
    for lacks in ["not signed", "no limit", "not used", "paid by", "lessons", "club"] {
        assert!(!page.contains(lacks), "{lacks} in {page}");
    }
    assert!(s.all("#usage-more-seats").is_empty());
    assert_eq!(s.each(".usage-nearly .usage-of"), ["92%"], "the one that needs a look");
    assert_eq!(s.all(".usage-uses").len(), 2, "of several accounts one sees which one works");

    for (theme, name) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", theme));
        for (wide, high) in [(1440.0, 900.0), (860.0, 1000.0), (480.0, 1300.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(300.0);
            let page = s.rect(s.one(".usage-in"));
            let cards: Vec<_> = cards(&mut s).into_iter().map(|it| s.rect(it)).collect();
            if wide > 480.0 {
                assert!(cards[0][1] == cards[1][1], "both begin at the top: {cards:?}");
                assert!((cards[1][0] - cards[0][0] - cards[0][2] - 12.0).abs() < 0.6, "beside each other: {cards:?}");
            } else {
                assert!(cards.windows(2).all(|it| it[0][0] == it[1][0] && it[0][1] < it[1][1]), "{cards:?}");
            }
            // It took all of its row, and beside a short card that left a hole.
            assert!((cards[4][2] - cards[0][2]).abs() < 0.6, "the last one is as wide as the others: {cards:?}");
            for it in s.all(".usage-seats :not(.usage-column)") {
                // The age of new numbers says nothing, and has no place.
                if s.window.ui.has_class(it, "digits") && s.window.ui.text_content(it).is_empty() {
                    continue;
                }
                let it = s.window.ui.rect_now(it).raw();
                assert!(it.x >= page[0] - 1.0 && it.x + it.w <= page[0] + page[2] + 1.0, "at {wide}: {it:?}");
            }
            // What is said of a stretch is whole at each width, and so is whose it is.
            for it in s.all(".usage-until, .limit-name, .usage-about") {
                let (room, words) = (s.window.ui.rect_now(it).raw().w, s.window.ui.scroll_size(it).w);
                assert!(words <= room + 0.6, "at {wide}: {} has {words} in {room}", s.window.ui.text_content(it));
            }
            s.shot(&format!("usage-seats-{name}-{wide}"));
        }
    }
}

fn terminals(s: &Screen) -> usize {
    s.window.nova.desk.things().filter(|it| matches!(it.kind, nova_model::Kind::Terminal { .. })).count()
}

/// Which account works is said also when nobody knows its limits, and never as a card without one.
#[test]
fn the_account_in_use_is_named_whatever_is_known_of_it() {
    let mut s = opened();
    set_up(&mut s, &[]);
    agents(&mut s, &[], "3", true);
    assert_eq!(s.all(".usage-plan:not(.usage-joins)").len(), 4);
    assert_eq!(s.says(".usage-besides"), "Also set upClaude Code, Lessons");
    agents(&mut s, &[], "4", true);
    assert!(s.all(".usage-besides").is_empty());
    assert_eq!(s.each(".usage-join"), ["Claude CodeHomeSign in", "AntigravitySign in"]);
    s.shots("usage-in-use-Home", &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    assert_eq!(terminals(&s), 0);
    s.press("[id=\"joins-claude@4\"]");
    s.run(300.0);
    assert_eq!(terminals(&s), 1, "it begins in a terminal beside this");
}

/// Nobody is signed in: the one card offers all of them, each one press away.
#[test]
fn while_there_is_no_plan_the_page_offers_to_sign_in() {
    let mut s = opened();
    agents(&mut s, &["grok", "gemini", "cursor", "copilot"], "", false);
    assert_eq!(s.says(".usage-seats .usage-none"), words::NO_PLAN_YET);
    let offers = s.each(".usage-join");
    assert_eq!(offers.len(), 7, "{offers:?}");
    assert_eq!(offers[..2], ["Claude CodeWorkSign in", "CodexWorkSign in"], "of each the account that is in use");
    for (theme, name) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", theme));
        s.shots(&format!("usage-signs-in-{name}"), &[(480.0, 900.0), (860.0, 900.0), (1440.0, 900.0)], 400.0);
    }
    s.press("#joins-claude");
    s.run(300.0);
    assert_eq!(terminals(&s), 1);
    set_up(&mut s, &[]);
    assert_eq!(s.each(".usage-join"), ["AntigravitySign in"]);
}

/// The cost stands where the tokens are, for the same days. It is at list prices since 28 December, so it is there for whoever
/// has a plan too, and what has no known price says that and never that it costs nothing.
#[test]
fn each_provider_says_its_cost_beside_its_tokens() {
    let mut s = opened();
    set_up(&mut s, &["opencode", "grok"]);
    used(&mut s);
    let costs = |s: &mut Screen| {
        let names = s.each(".usage-who").into_iter().map(|it| short(&it));
        names.zip(s.each(".usage-provider .usage-cost")).collect::<Vec<_>>()
    };
    let says = |all: [(&str, &str); 5]| all.map(|(name, cost)| (name.to_owned(), cost.to_owned())).to_vec();
    let all = |cost| {
        let none = "no price";
        [("claude code", none), ("codex", cost), ("grok", none), ("github copilot", none), ("opencode", cost)]
    };
    assert_eq!(costs(&mut s), says(all("$1.48")));
    s.press("#usage-month");
    assert_eq!(costs(&mut s), says(all("$4.24")));
    s.shots("usage-costs", &[(480.0, 1300.0), (1440.0, 900.0)], 400.0);
}

/// Of some plans one stretch is over long before anybody hears of the next one. It keeps its place and is empty, so that
/// under "5 hours" stand only those.
#[test]
fn a_stretch_that_is_over_keeps_its_place_and_is_new_again() {
    let mut s = opened();
    set_up(&mut s, &[]);
    let now = s.window.nova.desk.now();
    let mut one = plan(now, "claude", "max", 95, 61);
    one.spans[0].until = Some(now - 60_000);
    let mut both = plan(now, "claude@2", "pro", 92, 99);
    both.spans.iter_mut().for_each(|it| it.until = Some(now - 60_000));
    s.window.nova.desk.hear(HERE, Down::Plans(vec![one, both, plan(now, "codex", "plus", 12, 71)]));
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    let all = cards(&mut s);
    let says: Vec<_> = all[..3].iter().map(|it| s.window.ui.text_content(*it)).collect();
    assert_eq!(all.len(), 4, "{says:?}");
    assert!(says[0].starts_with("Claude CodeWork, Max5 hoursnew againWeek61%new "), "{says:?}");
    assert_eq!(says[1], "Claude CodeStudio, Pro5 hoursnew againWeeknew again");
    let full: Vec<_> =
        in_cards(&mut s, ".usage-limit .usage-full > div").into_iter().map(|it| s.rect(it)[2] > 1.0).collect();
    assert_eq!(full, [false, true, false, false, true, true]);
    assert!(s.all(".usage-nearly").is_empty(), "what was nearly used up is over");
    let lines: Vec<_> = in_cards(&mut s, ".usage-limit").into_iter().map(|it| s.rect(it)[1]).collect();
    assert!(lines[0] == lines[2] && lines[1] == lines[3], "each stretch keeps its line: {lines:?}");
    s.shots("usage-over", &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
}

/// A plan that counts one model for itself, and more of them than anybody reads.
#[test]
fn a_third_stretch_stands_under_the_others_and_many_plans_wait_behind_a_press() {
    let mut s = opened();
    set_up(&mut s, &[]);
    let now = s.window.nova.desk.now();
    let mut third = plan(now, "claude", "max", 34, 61);
    third.spans.push(Span { model: "Opus".into(), ..span(now, 10_080, 18, 60) });
    s.window.nova.desk.hear(HERE, Down::Plans(vec![third]));
    s.run(200.0);
    let all = s.all(".usage-limit");
    let [first, second, opus] = [0, 1, 2].map(|n| s.rect(all[n]));
    assert!(first[0] == opus[0] && first[1] < second[1] && second[1] < opus[1], "{first:?} {opus:?}");

    let many = (0..10).map(|n| plan(now, &format!("claude@{}", n + 2), "pro", 90 - n, 40)).collect();
    s.window.nova.desk.hear(HERE, Down::Plans(many));
    s.run(200.0);
    let cards = ".usage-plan:not(.usage-joins)";
    assert_eq!((s.all(cards).len(), s.says("#usage-more-seats")), (6, "Show 4 more".into()), "whole rows of two");
    s.press("#usage-more-seats");
    assert_eq!((s.all(cards).len(), s.says("#usage-more-seats")), (10, "Show less".into()));
    s.press("#usage-more-seats");
    s.run(400.0);
    assert_eq!(s.all(cards).len(), 6, "what is folded is gone");
}

/// What was used outside of Nova is told apart, and the sum is of both.
#[test]
fn what_was_used_elsewhere_counts_and_says_so() {
    use nova_model::health::Logged;
    let mut s = opened();
    let now = s.window.nova.desk.now();
    spent(&mut s, daily(now, &[("claude", "claude-opus", 1_000)], 1));
    assert!(s.all(".usage-elsewhere").is_empty());
    let tells = |s: &mut Screen, read| {
        let elsewhere = daily(now, &[("claude", "claude-opus", 2_000), ("codex", "gpt-6-3-astra", 500)], 1);
        let rows = daily(now, &[("claude", "claude-opus", 1_000)], 1);
        told(s, rows, Logged { elsewhere, read, ..Logged::default() });
    };
    tells(&mut s, 100);
    assert_eq!(s.says(".usage-total"), "3.5k");
    assert_eq!(
        (s.says(".usage-in-nova"), s.says(".usage-elsewhere")),
        ("1k in Nova".into(), "2.5k elsewhere on this computer".into())
    );
    assert!(s.all(".usage-reads").is_empty());
    // Each row says its cost and its part too, since the numbers count everything that was processed.
    assert_eq!(s.each(".usage-provider"), ["Claude Codeno price85.7%3k", "Codexno price14.3%500"]);
    s.press("#usage-provider-claude");
    assert_eq!(
        (s.says(".usage-total"), s.says(".usage-elsewhere")),
        ("3k".into(), "2k elsewhere on this computer".into())
    );
    s.press("#usage-provider-claude");
    s.shots("usage-elsewhere", &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    // Of what Nova may have had before it kept all names it does not say that it was elsewhere.
    let elsewhere = daily(now, &[("claude", "claude-opus", 2_000), ("codex", "gpt-6-3-astra", 500)], 1);
    let (unsure, rows) = (elsewhere[..1].to_vec(), daily(now, &[("claude", "claude-opus", 1_000)], 1));
    told(&mut s, rows, Logged { elsewhere, unsure, read: 100, ..Logged::default() });
    assert_eq!(
        (s.says(".usage-total"), s.says(".usage-elsewhere"), s.says(".usage-unsure")),
        ("3.5k".into(), "500 elsewhere on this computer".into(), "2k of unknown origin".into())
    );
    s.shots("usage-unsure", &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    // Until all of it is read it says how far it is.
    tells(&mut s, 40);
    assert_eq!(s.says(".usage-reads"), "Reading the logs, 40%");
}

#[test]
fn usage_counts_turns_once_across_accounts_and_filters_the_week_by_provider() {
    use nova_desk::Out;
    use nova_model::{Get, Got, Up, health::Spending};

    let mut s = Screen::new();
    s.say("used 300 34 108\nsay Done");
    s.until("completed turn", |s| s.says(".answer").contains("Done") && s.window.nova.desk.running().is_empty());
    s.press("#usage");
    // The pretend agent writes 80 tokens. It doesn't say how much input was cached.
    s.until("the actual store reply", |s| s.says(".usage-total").contains("80"));
    s.run(200.0);
    assert_eq!(s.each(".usage-each .usage-amount"), ["80"]);
    // Usage now splits providers by model and never lists personal session titles.
    assert!(s.all(".usage-session").is_empty());
    assert_eq!(s.all(".usage-provider[disabled]").len(), 1, "of one there is nothing to choose");
    let desk = &mut s.window.nova.desk;
    desk.ask_spent();
    let id = desk
        .take()
        .into_iter()
        .find_map(|out| match out {
            Out::Say { up: Up::Get { id, get: Get::Spent { .. } }, .. } => Some(id),
            _ => None,
        })
        .unwrap();
    let now = desk.now();
    let today = chrono::DateTime::from_timestamp_millis(now).unwrap().with_timezone(&chrono::Local).date_naive();
    let row = |agent: &str, days: i64, tokens| Spending {
        agent: agent.into(),
        at: if days == 0 {
            now
        } else {
            (today - chrono::Duration::days(days))
                .and_hms_opt(12, 0, 0)
                .unwrap()
                .and_local_timezone(chrono::Local)
                .single()
                .unwrap()
                .timestamp_millis()
        },
        model: if agent.starts_with("claude") { "sonnet" } else { "astra" }.into(),
        tokens,
        ..Spending::default()
    };
    let rows = vec![
        row("claude", 6, 120),
        row("claude@2", 6, 40),
        row("codex", 6, 20),
        row("codex", 4, 90),
        row("claude", 3, 60),
        row("codex", 2, 140),
        row("claude", 1, 210),
        row("codex", 0, 75),
        row("claude", 0, 15),
        row("codex", 7, 999),
        row("claude", -1, 888),
        row("claude", 45, 300),
        row("codex", 91, 10000),
    ];
    desk.hear(HERE, Down::Got { id, got: Ok(Got::Spent(rows)) });
    s.until("all providers", |s| s.says(".usage-total").contains("770"));
    let (says, high) = reads(&mut s);
    assert_eq!(says, ["180", "0", "90", "60", "140", "210", "90"]);
    assert!(high[1].abs() < 0.6, "nothing stands on the floor: {high:?}");
    assert!(high[5] > high[0] && high[0] > high[2] && high[2] > 0.0, "{high:?}");
    assert!((high[0] - 2.0 * high[2]).abs() < 1.0, "{high:?}");
    assert_eq!(s.each(".usage-provider"), ["Claude Codeno price57.8%445", "Codexno price42.2%325"]);
    if let Ok(folder) = std::env::var("NOVA_PICTURES") {
        for (wide, high) in [(900.0, 700.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.picture(&std::path::Path::new(&folder).join(format!("usage-week-{wide}.png")));
        }
    }
    // The pictures may have changed the room it has.
    let high = reads(&mut s).1;
    assert!(s.all(".usage-session").is_empty());
    s.press("#usage-provider-claude");
    assert_eq!(s.each(".usage-model .usage-amount"), ["445"]);
    assert_eq!(s.says(".usage-total"), "445", "the largest number is of the one that is chosen");
    assert_eq!(reads(&mut s).0, ["160", "0", "0", "60", "0", "210", "15"]);
    s.press("#usage-provider-codex");
    let (says, alone) = reads(&mut s);
    assert_eq!(says, ["20", "0", "90", "0", "140", "0", "75"]);
    assert_eq!(alone[4], high[4], "filtering keeps the scale");
    s.press("#usage-provider-codex");
    s.over_nothing();
    s.run(200.0);
    let (field, ink) = (".usage-chart .plot-field", ".plot-ink:not(.was)");
    assert_eq!(s.all(&format!("{ink} .plot-line")).len(), 3, "all together, and each of them under it");
    assert_eq!(s.all(&format!("{ink} .plot-line.own")).len(), 2);
    assert_eq!(s.all(&format!("{ink} .plot-ground")).len(), 1, "one ground, without colours that overlap");
    // The pointer reads the sample that is nearest: the day, all of it, and each of them.
    let [x, y, w, h] = s.rect(s.one(field));
    point_at(&mut s, x + w * 0.02, y + h / 2.0);
    s.run(200.0);
    assert_eq!(s.says(".plot-says"), "180");
    assert_eq!(s.each(".plot-part"), ["Claude Code160", "Codex20"]);
    s.over_nothing();
    s.run(100.0);
    assert!(s.all(".plot-over").is_empty());
    s.press("#usage-provider-codex");
    assert_eq!(s.all(&format!("{ink} .plot-line")).len(), 1, "it takes the place of all");
    assert_eq!(s.all(&format!("{ink} .plot-line.own")).len(), 0);
    assert_eq!(s.all(".usage-model").len(), 1);
    s.press("#usage-provider-codex");
    assert_eq!(s.each(".usage-overview .several button"), ["24h", "7 days", "1 month", "90 days"]);
    s.press("#usage-month");
    assert!((28..=31).contains(&reads(&mut s).0.len()));
    assert_eq!(s.each(".usage-provider .usage-amount"), ["1.3k", "445"]);
    s.press("#usage-quarter");
    assert_eq!(reads(&mut s).0.len(), 90);
    assert_eq!(s.each(".usage-provider .usage-amount"), ["1.3k", "745"]);
    s.press("#usage-day");
    let says = reads(&mut s).0;
    assert_eq!((says.len(), says.last().unwrap().as_str()), (24, "90"));
    let yesterday_in_window = (today - chrono::Duration::days(1))
        .and_hms_opt(12, 0, 0)
        .unwrap()
        .and_local_timezone(chrono::Local)
        .unwrap()
        .timestamp_millis()
        >= super::scale(now, super::Range::Day)[0].timestamp_millis();
    assert_eq!(s.each(".usage-provider .usage-amount"), if yesterday_in_window { ["225", "75"] } else { ["75", "15"] });
    s.press("#usage-week");
    s.press("#usage-again");
    s.until("fresh store reply", |s| s.says(".usage-total").contains("80"));
}

#[test]
fn a_day_counts_the_full_past_24_hours_even_between_quarter_hours() {
    let hour = 3_600_000;
    let now = 1_800_000_000_000 + 7 * 60_000;
    let bins = super::scale(now, super::Range::Day);
    assert_eq!(bins.len(), 24);
    for (i, time) in bins.iter().enumerate() {
        assert_eq!(time.timestamp_millis(), now - (24 - i as i64) * hour);
    }
}

#[test]
fn hovering_a_provider_shows_only_its_plans_and_resets() {
    let mut s = Screen::new();
    s.say("used 300 34 108\nsay Done");
    s.until("completed turn", |s| s.says(".answer").contains("Done") && s.window.nova.desk.running().is_empty());
    s.press("#usage");
    s.until("the original plan", |s| !s.all(".usage-limit").is_empty());
    s.run(500.0);
    let now = s.window.nova.desk.now();
    let plan = |agent: &str, name: &str, percent| Used {
        agent: agent.into(),
        at: now,
        plan: name.into(),
        spans: vec![Span { minutes: Some(300), model: String::new(), percent, until: Some(now + 2_400_000) }],
        ..Used::default()
    };
    s.window.nova.desk.hear(
        HERE,
        Down::Plans(vec![plan("claude", "max", 42), plan("claude@2", "pro", 27), plan("codex", "plus", 81)]),
    );
    s.until("both providers", |s| !s.all("#says-plan-codex").is_empty() && !s.all("#says-plan-claude").is_empty());
    let node = s.one("#says-plan-claude");
    s.over(node);
    s.run(320.0);
    let rows = s.each(".foot-card p");
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert_eq!(rows[0], "Claude CodeMax");
    assert_eq!(rows[2], "Claude CodePro");
    assert_eq!(rows[1], "5 hoursnew in 40 min42%");
    assert_eq!(rows[3], "5 hoursnew in 40 min27%");
    if let Ok(folder) = std::env::var("NOVA_PICTURES") {
        s.picture(&std::path::Path::new(&folder).join("usage-provider.png"));
    }
    // The card stands there at once, and what one sees of it is on its way.
    let painted = |s: &Screen| s.window.ui.rect_now(s.one(".foot-card .foot-glass")).raw().x;
    let start = painted(&s);
    let node = s.one("#says-plan-codex");
    s.over(node);
    s.run(80.0);
    let rows = s.each(".foot-body:not(.bye) p");
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0], "CodexChatGPT Plus");
    assert_eq!(rows[1], "5 hoursnew in 40 min81%");
    let passing = painted(&s);
    s.run(210.0);
    let end = painted(&s);
    assert!(start < passing && passing < end, "slide {start} -> {passing} -> {end}");
    let [x, _, w, _] = s.rect(node);
    let width = s.rect(s.one(".foot-card"))[2];
    assert!(
        (end - (x + (w - width) / 2.0).min(s.window.ui.viewport.w - width - 8.0)).abs() < 2.0,
        "{end} {x} {w} {width}"
    );
}
#[test]
fn token_history_across_models_and_both_frames() {
    use nova_desk::Out;
    use nova_model::{Get, Got, Up, health::Spending};
    let mut s = Screen::new();
    s.say("used 300 34 108\nsay Done");
    s.until("completed", |s| s.says(".answer").contains("Done") && s.window.nova.desk.running().is_empty());
    s.press("#usage");
    s.until("first reply", |s| s.says(".usage-total").contains("80"));
    let desk = &mut s.window.nova.desk;
    let now = desk.now();
    desk.ask_spent();
    let (id, since) = desk
        .take()
        .into_iter()
        .find_map(|out| match out {
            Out::Say { up: Up::Get { id, get: Get::Spent { since } }, .. } => Some((id, since)),
            _ => None,
        })
        .unwrap();
    assert!(since <= now - 90 * 86_400_000);
    let mut rows = Vec::new();
    for (n, (agent, model, rate)) in [
        ("claude", "claude-opus", 3900),
        ("codex", "gpt-6-3-astra", 6500),
        ("gemini", "gemini-4-neon", 3000),
        ("codex", "gpt-6-2-sol", 1700),
        ("claude", "claude-sonnet", 1000),
    ]
    .into_iter()
    .enumerate()
    {
        for i in 0..90 * 24i64 {
            let wave = 1.4 + (i as f64 * 0.32 + n as f64 * 2.).cos() + 0.35 * (i as f64 * 0.86).sin();
            let tokens = (rate as f64 * wave * (1.0 + 0.65 * (i as f64 * 0.053 + n as f64 * 1.25).cos())) as u64;
            rows.push(Spending {
                agent: agent.into(),
                model: model.into(),
                at: now - i * 3_600_000,
                tokens,
                ..Spending::default()
            });
        }
    }
    desk.hear(HERE, Down::Got { id, got: Ok(Got::Spent(rows)) });
    s.until("all three", |s| s.all(".usage-provider").len() == 3);
    for (theme, width) in [("night", 1440.0), ("ultra", 900.0), ("night", 480.0)] {
        s.window.nova.act(|d| {
            d.set("frame", theme);
        });
        s.window.ui.set_viewport(width, 900.0, 1.0);
        for (id, bins) in [("day", 24), ("month", 0), ("quarter", 90), ("week", 7)] {
            s.press(&format!("#usage-{id}"));
            s.run(320.0);
            let many = s.window.ui.attr(s.one(".usage-chart .plot-field"), "aria-valuemax").unwrap();
            let many = many.text().unwrap().parse::<usize>().unwrap() + 1;
            if id == "month" {
                assert!((28..=31).contains(&many));
            } else {
                assert_eq!(many, bins);
            }
            assert_eq!(s.all(".plot-ink:not(.was) .plot-line.own").len(), 3);
            assert_eq!(s.all(".plot-ink:not(.was) .plot-line:not(.own)").len(), 1);
            let chart = s.rect(s.one(".usage-chart"));
            let choices = s.rect(s.one(".usage-providers"));
            assert!(choices[1] >= chart[1] + chart[3], "{choices:?} below {chart:?}");
            for choice in s.all(".usage-provider") {
                let [x, _, w, _] = s.rect(choice);
                assert!(x >= choices[0] - 0.5 && x + w <= choices[0] + choices[2] + 0.5, "provider fits at {width}");
            }
            assert_eq!(s.all(".usage-provider .usage-amount").len(), 3);
            assert!(s.all(".usage-session").is_empty());
            s.shot(&format!("trends-{id}-{width}"));
        }
    }
}

/// As much as the owner has: nearly all of it was read again, and one model has no known price.
fn processed(s: &mut Screen, times: u64) {
    use nova_model::health::{Begins, Logged, Spending};
    let now = s.window.nova.desk.now();
    let of = |(agent, model, share, price): (&str, &str, u64, Option<u64>), day: i64| {
        let much = share * times * (day as u64 * 7 % 5 + 1);
        Spending {
            agent: agent.into(),
            model: model.into(),
            at: now - day * 86_400_000,
            tokens: much * 25,
            cached: much * 975,
            kept: much * 17,
            wrote: much * 4,
            thought: much,
            price: price.map(|it| it * much),
            ..Spending::default()
        }
    };
    let all = [
        ("claude", "claude-opus-5-5", 140_000, Some(350)),
        ("claude", "claude-opus-5-6", 26_000, Some(460)),
        ("codex", "gpt-6-3-astra", 21_000, Some(580)),
        ("claude", "claude-fable-5-2", 16_000, Some(600)),
        ("claude", "claude-sonnet-5-5", 11_000, Some(240)),
        ("antigravity", "gemini-4-neon", 5_000, None),
        ("codex", "gpt-6-2-sol", 3_000, Some(300)),
        ("claude", "claude-haiku-5-5", 900, Some(90)),
        ("antigravity", "gemini-4-flash", 400, None),
        ("codex", "gpt-6-mini", 20, Some(1)),
    ];
    let elsewhere = (0..90).flat_map(|day| all.map(|it| of(it, day))).collect();
    let begins = vec![Begins { agent: "claude".into(), at: now - 45 * 86_400_000 }];
    told(s, vec![], Logged { elsewhere, begins, read: 100, ..Logged::default() });
}

/// "61.4B": everything counts, with what was read again, and the page says of what kind it was, by whom, by which model, on
/// which day, and what it costs.
#[test]
fn everything_processed_counts_and_says_its_kinds_and_its_cost() {
    // The made-up days are 24 hours apart. An hour before midnight two of them were one day, where the clock had changed.
    let noon = chrono::Local::now().date_naive().and_hms_opt(12, 0, 0).unwrap();
    let noon = noon.and_local_timezone(chrono::Local).unwrap().timestamp_millis();
    crate::nova::WALL.set(Some(noon));
    let mut s = opened();
    s.window.ui.set_viewport(1440.0, 1900.0, 1.0);
    processed(&mut s, 1);
    s.press("#usage-quarter");
    // 223,320 for each of the parts of a day, three of them on average for ninety days, a thousand each.
    assert_eq!(s.says(".usage-total"), "60.3B");
    assert_eq!(s.says(".usage-since").find("Known in full: Claude Code from "), Some(0));
    let words = s.each(".usage-word");
    assert_eq!(
        words,
        ["Read again from cache58.8B", "Read new241M", "Kept in cache1B", "Written241M60.3M of it thinking"],
        "the thinking is a part of one of them and no kind beside it"
    );
    let bar = s.rect(s.one(".usage-bar"));
    for it in s.all(".usage-bar > div") {
        let it = s.rect(it);
        assert!(it[2] >= 6.9 && it[0] >= bar[0] - 0.5 && it[0] + it[2] <= bar[0] + bar[2] + 0.5, "{it:?} in {bar:?}");
    }
    // Ten models, most first, the names of all agents together. One without a price says so.
    assert_eq!((s.all(".usage-each").len(), s.says("#usage-more-by-models")), (5, "Show 5 more".into()));
    s.press("#usage-more-by-models");
    let (costs, shares) = (s.each(".usage-each .usage-cost"), s.each(".usage-each .usage-share"));
    assert_eq!((costs.len(), &*shares[0], &*shares[9]), (10, "62.7%", "<0.1%"));
    assert_eq!(costs.iter().filter(|it| *it == "no price").count(), 2, "{costs:?}");
    // A cent is a price, nothing is none.
    let free = |it: &String| matches!(it.split(' ').next(), Some("$0" | "$0.00"));
    assert!(!s.each(".usage-cost, .usage-costs").iter().any(free), "{costs:?}");
    let plan = s.window.ui.attr(s.one(".usage-costs"), "title").unwrap().text().unwrap().into_owned();
    assert_eq!(plan, "Price by the token, without a plan. 1.5B tokens are not in it, as nobody knows their price.");
    assert_eq!(s.says(".usage-costs"), "at least $23,317 at list prices", "it does not look as if that was all");
    assert!(s.all(".usage-where").is_empty(), "all of it from elsewhere says the sum once more");
    // The same by days, the last one first, and where there is one of the other list nothing of it is left.
    s.press("#usage-by-days");
    assert_eq!((s.all(".usage-each").len(), s.says("#usage-more-by-days")), (5, "Show 85 more".into()));
    assert_eq!(s.each(".usage-each .usage-name")[0], "Today so far");
    // Whoever points at a day reads its kinds.
    let [x, y, w, _] = s.rect(s.one(".usage-chart .plot-field"));
    point_at(&mut s, x + w * 0.5, y + 60.0);
    s.run(200.0);
    assert_eq!(s.all(".plot-kinds .plot-part").len(), 4);
    s.over_nothing();
    // One of them: its own cost and kinds.
    s.press("#usage-provider-codex");
    assert_eq!(s.says(".usage-sum > span"), "tokens, Codex");
    s.press("#usage-provider-codex");
    s.press("#usage-week");
    assert_eq!(s.all(".usage-since").len(), 0);
    // A narrow pane leaves out the cost and the part, and never the tokens.
    let seen = |s: &mut Screen, what: &str| s.all(what).into_iter().filter(|it| s.rect(*it)[2] > 1.0).count();
    for (wide, all) in [(480.0, false), (1440.0, true)] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(200.0);
        // It still lists the days, and a week has seven.
        assert_eq!((seen(&mut s, ".usage-each .usage-cost") > 0, seen(&mut s, ".usage-each .usage-amount")), (all, 7));
        let page = s.rect(s.one(".usage-in"));
        // A sign and the square of a kind hang before the words.
        for (it, hangs) in
            [(".usage-each", 25.0), (".usage-bar", 0.0), (".usage-word", 15.0), (".usage-breakdown > .several", 0.0)]
                .into_iter()
                .flat_map(|(what, hangs)| s.all(what).into_iter().map(move |it| (it, hangs)))
                .collect::<Vec<_>>()
        {
            let it = s.rect(it);
            assert!(
                it[0] >= page[0] - hangs - 0.5 && it[0] + it[2] <= page[0] + page[2] + 0.5,
                "at {wide}: {it:?} in {page:?}"
            );
        }
    }
}

/// The page is about providers, plans and models. How many sessions there were says nothing about any of them.
#[test]
fn usage_says_nothing_of_how_many_sessions_there_were_and_leaves_no_gap() {
    let mut s = opened();
    processed(&mut s, 1);
    s.press("#usage-quarter");
    for wide in [1440.0, 860.0, 480.0, 320.0] {
        s.window.ui.set_viewport(wide, 1900.0, 1.0);
        s.run(300.0);
        assert!(!s.says(".usage-week").contains("session"), "at {wide}: {}", s.says(".usage-week"));
        // The name has its column alone, and what it costs begins where every word of the page does.
        assert_eq!(s.each(".usage-who"), ["Claude Code", "Codex", "Antigravity"], "at {wide}");
        let [sum, cost] = [".usage-sum", ".usage-costs"].map(|it| s.rect(s.one(it))[0]);
        assert!((sum - cost).abs() <= 0.5, "at {wide}: {cost} and {sum}");
    }
    // Where nobody knows a price nothing stands under the sum, and no room is kept for it.
    let now = s.window.nova.desk.now();
    spent(&mut s, daily(now, &[("antigravity", "a-model-of-tomorrow", 9_000)], 1));
    s.run(300.0);
    let empty = |it: &stencil_ui::NodeId| s.window.ui.text_content(*it).is_empty();
    assert!(!s.all(".usage-counts").iter().any(empty), "an empty line under the sum");
}

/// "What it cost stands in Usage under its own name": beside the agents, and not in what one of them took.
#[test]
fn what_reading_letters_took_has_a_name_of_its_own() {
    let mut s = opened();
    let now = s.window.nova.desk.now();
    spent(&mut s, daily(now, &[("claude", "claude-opus-5-6", 9_000), ("letters", "claude-haiku-5-5", 1_000)], 1));
    assert_eq!(s.each(".usage-who"), ["Claude Code", "Reading letters"]);
    assert_eq!(s.each(".usage-provider .usage-amount"), ["9k", "1k"]);
    assert!(s.each(".usage-made")[1].starts_with("Haiku 5.5"), "{:?}", s.each(".usage-made"));
}

/// What a program did not tell is not nothing. The names of the makers stand beside the models, and what a plan counts in a
/// unit of its own is on its card, in every width.
#[test]
fn what_nobody_told_is_not_nothing_and_a_card_says_credits_and_money() {
    use nova_model::health::{Amount, Logged, Spending, Untold};
    let mut s = opened();
    s.window.ui.set_viewport(1440.0, 1500.0, 1.0);
    let now = s.window.nova.desk.now();
    let of = |agent: &str, model: &str, [cached, kept, thought]: [u64; 3], untold| Spending {
        agent: agent.into(),
        model: model.into(),
        at: now,
        tokens: 9_000_000,
        cached,
        kept,
        wrote: 2_000_000,
        thought,
        untold,
        ..Spending::default()
    };
    let (none, some) = (Untold::default(), Untold { kept: true, thought: true, ..Untold::default() });
    let rows = vec![
        of("claude", "claude-opus-5-6", [700_000_000, 3_000_000, 1_000_000], none),
        of("codex", "gpt-6-3-astra", [90_000_000, 0, 0], some),
    ];
    // Something was elsewhere, so that it says where. Of one that is chosen no line goes for it.
    let elsewhere = vec![Spending { tokens: 1_000, wrote: 500, ..of("claude", "claude-opus-5-6", [0; 3], none) }];
    told(&mut s, rows, Logged { elsewhere, read: 100, ..Logged::default() });
    let mut plans = vec![plan(now, "claude", "max", 34, 61), plan(now, "codex", "plus", 12, 71)];
    let extra = Amount { name: "Extra usage".into(), unit: "usd".into(), ..Amount::default() };
    plans[0].amounts = vec![Amount { used: Some(12_500), of: Some(50_000), minutes: Some(43_200), ..extra }];
    plans[1].amounts = vec![Amount { unit: "credits".into(), left: Some(42_000), ..Amount::default() }];
    s.window.nova.desk.hear(HERE, Down::Plans(plans));
    s.run(400.0);
    assert_eq!(s.each(".usage-extra"), ["Extra usage$12.50 of $50", "Credits42 left"]);
    let (kept, wrote) =
        (|s: &mut Screen| s.each(".usage-word")[2].clone(), |s: &mut Screen| s.each(".usage-word")[3].clone());
    assert_eq!(kept(&mut s), "Kept in cacheat least3M");
    assert!(wrote(&mut s).ends_with("at least 1M of it thinking"), "{}", wrote(&mut s));
    assert_eq!(s.each(".usage-made"), ["Opus 5.6Anthropic", "GPT-6.3 AstraOpenAI"]);
    let place = s.rect(s.one("#usage-provider-codex"));
    s.press("#usage-provider-codex");
    s.run(400.0);
    assert_eq!((kept(&mut s), wrote(&mut s)), ("Kept in cachenot told".into(), "Written2Mthinking not told".into()));
    assert_eq!(s.rect(s.one("#usage-provider-codex")), place, "what was pressed stays under the pointer");
    s.press("#usage-provider-codex");
    // The narrowest is what the largest letters leave of 480.
    for wide in [320.0, 480.0, 860.0, 1440.0] {
        s.window.ui.set_viewport(wide, 1500.0, 1.0);
        s.run(300.0);
        let page = s.rect(s.one(".usage-in"));
        for it in s.all(".usage-word > *, .usage-word p > *, .usage-limit > *, .usage-extra > *, .usage-made > *, .usage-numbers > *") {
            let r = s.rect(it);
            // The square of a kind hangs before its number.
            let hangs = if s.window.ui.matches(it, ".usage-word > span") { 15.0 } else { 0.0 };
            // A narrow pane leaves out the cost and the part.
            let fits = r[0] >= page[0] - hangs - 0.5 && r[0] + r[2] <= page[0] + page[2] + 0.5;
            assert!(r[2] == 0.0 || fits, "at {wide}: {r:?} in {page:?}");
        }
        // The cost keeps to its column, "at least" with it.
        for it in s.all(".usage-cost") {
            let (room, needs) = (s.rect(it)[2], s.window.ui.scroll_size(it).w);
            assert!(room == 0.0 || needs <= room + 0.5, "at {wide}: {needs} in {room}");
        }
    }
    s.shots("usage-untold", &[(320.0, 1900.0), (480.0, 1700.0), (860.0, 1300.0), (1440.0, 1300.0)], 400.0);
}

/// More of everything comes while one looks, and nothing but the digits changes.
#[test]
fn no_line_moves_when_the_numbers_come() {
    let mut s = opened();
    processed(&mut s, 1);
    s.run(400.0);
    let places = |s: &mut Screen| {
        let all = s.all(".usage-chart, .usage-word, .usage-provider, .usage-each, .usage-breakdown > .several");
        all.into_iter().map(|it| s.rect(it)).map(|it| [it[0], it[1], it[3]]).collect::<Vec<_>>()
    };
    let before = places(&mut s);
    processed(&mut s, 7);
    s.run(400.0);
    assert_eq!(places(&mut s), before);
}

/// Each picture of a place that opens or closes, 120 a second: how high it is, and where what stands below it begins.
fn unrolls(s: &mut Screen, many: usize, place: &str, below: &str) -> Vec<[f32; 2]> {
    let mut way = vec![];
    for _ in 0..many {
        s.pictures.invalidate();
        s.frame_at(s.now + 1000.0 / 120.0);
        let [place, below] = [place, below].map(|it| s.window.ui.rect_now(s.one(it)).raw());
        way.push([place.h, below.y]);
    }
    way
}

/// "Drop downs and everything should be smooth as well (even in usage for example)." Whatever unrolls here does it a bit in
/// each picture, both ways, turns round where it is, and what stands below goes along with it.
#[test]
fn what_unrolls_goes_a_bit_in_each_picture_and_turns_round_where_it_is() {
    let mut s = opened();
    let now = s.window.nova.desk.now();
    let models: Vec<_> = (0..9).map(|n| format!("claude-opus-{n}")).collect();
    let mut all: Vec<_> = models.iter().map(|it| ("claude", it.as_str(), 90_000)).collect();
    let others = ["codex", "gemini", "grok", "copilot", "cursor", "opencode", "antigravity", "omp", "pretend"];
    all.extend(others.map(|it| (it, "one", 1_000)));
    spent(&mut s, daily(now, &all, 7));
    agents(&mut s, &["grok", "gemini", "cursor", "copilot"], "", false);
    let many = (0..10).map(|n| plan(now, &format!("claude@{}", n + 2), "pro", 30, 40)).collect();
    s.window.nova.desk.hear(HERE, Down::Plans(many));
    s.window.ui.set_viewport(1100.0, 3000.0, 1.0);
    s.run(500.0);
    for (press, place, below) in [
        ("#usage-provider-claude", "#usage-provider-claude + .rolls", "#usage-provider-codex"),
        ("#usage-more-providers", ".usage-providers > .rolls", "#usage-more-providers"),
        ("#usage-more-by-models", ".usage-list > .rolls", "#usage-more-by-models"),
        ("#usage-more-seats", ".usage-seats > .rolls", ".usage-overview"),
        ("#usage-more-joins", ".usage-joins .rolls", ".usage-overview"),
    ] {
        s.over_nothing();
        let rests = unrolls(&mut s, 1, place, below)[0];
        s.tap(press);
        let opens = [vec![rests], unrolls(&mut s, 30, place, below)].concat();
        let whole = opens[30][0] - rests[0];
        s.tap(press);
        let closes = [vec![opens[30]], unrolls(&mut s, 30, place, below)].concat();
        assert!(whole > 60.0 && closes[30][0].abs() < 0.6, "{press}: {opens:?} {closes:?}");
        for way in [&opens, &closes] {
            let steps: Vec<_> = way.windows(2).map(|it| (it[1][0] - it[0][0]).abs()).collect();
            assert!(steps.iter().all(|it| *it < whole * 0.35), "{press} does not jump: {steps:?}");
            assert!(steps.iter().filter(|it| **it > 0.0).count() > 8, "{press} is on its way: {steps:?}");
            let along = way.windows(2).all(|it| (it[1][0] - it[0][0] - it[1][1] + it[0][1]).abs() < 1.1);
            assert!(along, "{press}: what stands below goes along: {way:?}");
        }
        // Half way back again, and again.
        s.tap(press);
        let mut way = unrolls(&mut s, 5, place, below);
        for _ in 0..2 {
            s.tap(press);
            way.extend(unrolls(&mut s, 5, place, below));
        }
        assert!(way.windows(2).all(|it| (it[1][0] - it[0][0]).abs() < whole * 0.35), "{press} turns round: {way:?}");
        assert!(way[4][0] > way[9][0] && way[9][0] < way[14][0], "{press}: {way:?}");
        s.run(400.0);
        s.press(press);
        s.run(400.0);
        assert!(s.window.ui.rect_now(s.one(place)).raw().h < 0.6, "{press}");
    }
    assert!(s.all(".rolled").is_empty(), "nothing of it is left to be found by key");
}

/// A key does what the pointer does, and a card is asked, changed and put away by itself.
#[test]
fn a_card_is_asked_again_alone_and_says_that_it_asks_and_how_old_it_is() {
    use nova_desk::Out;
    use nova_model::{Get, Got, Up};
    let mut s = opened();
    set_up(&mut s, &[]);
    let now = s.window.nova.desk.now();
    let olds = |s: &Screen| s.each(".usage-old");
    let mut old = plan(now, "claude", "max", 34, 61);
    old.at = now - 3 * 60_000;
    s.window.nova.desk.hear(HERE, Down::Plans(vec![old, plan(now, "codex", "plus", 12, 71)]));
    s.run(100.0);
    assert_eq!(olds(&s), ["3 min ago", ""], "what is new does not say so");
    assert!(s.all("[title='Ask again']").is_empty(), "the page has one button for all");
    let button = s.one("#plan-more-claude");
    s.window.ui.focus(button);
    // The engine of this test answers at once, so its answer is held back here.
    s.window.nova.desk.take();
    s.window.nova.act(|d| d.ask_plan("claude"));
    let asked = s.window.nova.desk.take().into_iter().find_map(|out| match out {
        Out::Say { up: Up::Get { id, get: Get::Plans }, .. } => Some(id),
        _ => None,
    });
    // What was taken had also the word that something changed.
    s.window.nova.changed(nova_desk::Show::Computers);
    s.run(60.0);
    assert_eq!(olds(&s), ["Asking", "Asking"], "a computer asks all its programs at once, and so it says");
    assert_eq!(s.window.ui.focused(), Some(button), "the button under the finger is the same one");
    let new = vec![plan(now, "claude", "max", 35, 61), plan(now, "codex", "plus", 12, 71)];
    s.window.nova.desk.hear(HERE, Down::Got { id: asked.expect("it asks"), got: Ok(Got::Plans(new)) });
    s.run(60.0);
    assert_eq!((olds(&s), s.each(".usage-of")[0].clone()), (vec![String::new(), String::new()], "35%".into()));
    // And by the press itself, in its menu.
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    press_line(&mut s, "Look again");
    s.until("it was asked and answered", |s| !olds(s).contains(&"Asking".to_owned()));
}

/// The line of the open menu that begins so. Under it can stand what it leaves.
fn press_line(s: &mut Screen, says: &str) {
    let all = s.all(".pop:not(.closing) .mi");
    let line = all.into_iter().find(|it| s.window.ui.text_content(*it).trim().starts_with(says));
    s.press_with(line.unwrap_or_else(|| panic!("no {says}")), stencil_ui::PointerButton::Primary);
}

/// The six as they really are: two of them can have several accounts, OMP has the plans of others, Devin says no limits, and
/// from Grok somebody signed out.
fn six(s: &mut Screen) {
    use nova_model::{Account, Accounts, AgentInfo, health::Theirs};
    let account = |agent: &str, id: &str, name: &str, signed_in| Account {
        id: id.into(),
        name: name.into(),
        signed_in: Some(signed_in),
        sign_in: format!("{agent} login"),
        sign_out: format!("{agent} logout"),
    };
    let info = |agent: &str, signed_in, all: Vec<Account>| {
        let mut it = AgentInfo {
            name: agent.into(),
            label: agent.into(),
            version: Some("1.0.0".into()),
            signed_in: Some(signed_in),
            accounts: all.first().is_some().then(|| Accounts {
                next: account(agent, "9", "New", false),
                uses: String::new(),
                each: true,
                all,
            }),
            kept: format!("/made-up/{agent}"),
            ..AgentInfo::default()
        };
        it.can.signs_out = agent != "omp";
        it
    };
    let claude = vec![account("claude", "", "Work", true), account("claude", "2", "Studio", true)];
    said_agents(
        s,
        vec![
            info("claude", true, claude),
            info("codex", true, vec![account("codex", "", "Account 1", true)]),
            info("antigravity", true, vec![]),
            info("grok", false, vec![]),
            info("omp", false, vec![]),
            info("devin", true, vec![]),
        ],
    );
    let now = s.window.nova.desk.now();
    let others = vec![Theirs { of: "Kimi".into(), spans: vec![span(now, 10_080, 30, 60)], ..Theirs::default() }];
    let plans = vec![
        plan(now, "claude", "max", 34, 61),
        plan(now, "claude@2", "pro", 12, 40),
        plan(now, "codex", "pro", 3, 8),
        plan(now, "antigravity", "", 0, 20),
        Used { agent: "omp".into(), at: now, others, ..Used::default() },
    ];
    s.window.nova.desk.hear(HERE, Down::Plans(plans));
    s.run(300.0);
}

const DOTS: [(&str, &str); 7] = [
    ("claude", "[id='plan-more-claude']"),
    ("claude-2", "[id='plan-more-claude@2']"),
    ("codex", "[id='plan-more-codex']"),
    ("antigravity", "[id='plan-more-antigravity']"),
    ("grok", "[id='join-more-grok']"),
    ("omp", "[id='plan-more-omp']"),
    ("devin", "[id='beside-more-devin']"),
];

/// "I like the three dots so you can remove an account, do this and that. Just want to keep that consistent across all
/// providers." What one cannot do is not there.
#[test]
fn the_same_menu_is_behind_the_dots_of_all_six_and_the_keys_reach_it() {
    let mut s = opened();
    six(&mut s);
    let offers = |s: &Screen| s.each(".pop:not(.closing) [role=\"menuitem\"]");
    let order = [
        "Look again",
        "Add a plan",
        "Sign in",
        "Sign in again",
<<<<<<< the-base
        "Change account",
||||||| 993d694b1b
=======
        "Add a key",
>>>>>>> as-it-was
        "Sign out",
        "Name this account",
        "Switch account",
        "Add another account",
        "Look for an update",
        "Show where it is kept",
        "Remove",
    ];
    for (who, dots) in DOTS {
        let node = s.one(dots);
        s.over_nothing();
        assert!(s.rect(node)[2] > 10.0, "{who}: it stands there without the pointer");
        s.window.ui.focus(node);
        s.key(Key::Enter, Modifiers::default());
        s.run(300.0);
        let mut is: Vec<_> = order.to_vec();
        let lacks: &[&str] = match who {
<<<<<<< the-base
            "claude" | "claude-2" => &["Sign in", "Change account"],
            "codex" => &["Sign in", "Change account", "Switch account"],
            // Their programs keep one sign-in: another one takes its place.
            "antigravity" | "devin" => {
                &["Sign in", "Sign in again", "Name this account", "Switch account", "Add another account"]
            }
            "grok" => &[
                "Sign in again",
                "Change account",
                "Sign out",
                "Name this account",
                "Switch account",
                "Add another account",
            ],
            // It takes the plans of others, and is signed out of each by itself.
            _ => &[
                "Sign in",
                "Sign in again",
                "Change account",
                "Sign out",
                "Name this account",
                "Switch account",
                "Add another account",
            ],
||||||| 993d694b1b
            "claude" | "claude-2" => &["Sign in"],
            "codex" => &["Sign in", "Switch account"],
            "antigravity" | "devin" => &["Sign in", "Name this account", "Switch account", "Add another account"],
            "grok" => &["Sign in again", "Sign out", "Name this account", "Switch account", "Add another account"],
            // It signs out only within itself.
            _ => &["Sign in again", "Sign out", "Name this account", "Switch account", "Add another account"],
=======
            "claude" | "claude-2" => &["Sign in"],
            "codex" => &["Sign in", "Switch account"],
            "antigravity" | "devin" => &["Sign in", "Name this account", "Switch account", "Add another account"],
            "grok" => &["Sign in again", "Sign out", "Name this account", "Switch account", "Add another account"],
            // It has no sign-in of its own, only keys, and signs out within itself.
            _ => {
                &["Sign in", "Sign in again", "Sign out", "Name this account", "Switch account", "Add another account"]
            }
>>>>>>> as-it-was
        };
<<<<<<< the-base
        is.retain(|it| !lacks.contains(it) && (*it != "Add a plan" || who == "omp"));
||||||| 993d694b1b
        is.retain(|it| !lacks.contains(it));
=======
        is.retain(|it| !lacks.contains(it) && (who == "omp" || *it != "Add a key"));
>>>>>>> as-it-was
        assert_eq!(offers(&s), is, "{who}");
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        assert!(offers(&s).is_empty() && s.window.ui.focused() == Some(node), "{who}: the keys are where they were");
    }
}

/// It asks once, and what stays is said there.
#[test]
fn what_is_behind_the_dots_shows_the_folder_names_and_removes() {
    let mut s = opened();
    six(&mut s);
    for (who, dots) in DOTS {
        s.window.nova.went.clear();
        s.press(dots);
        s.choose("Show where it is kept");
        let place =
            if who == "claude-2" { s.folder().join("accounts/claude-2") } else { ["/made-up", who].iter().collect() };
        // As the system writes it: on Windows each stroke goes the other way.
        let place: std::path::PathBuf = place.components().collect();
        assert_eq!(s.window.nova.went, [format!("show {}", place.display())]);
        s.run(300.0);
        s.press(dots);
        s.choose("Remove");
        s.run(300.0);
        let says = s.each(".pop:not(.closing) .mi").concat();
        let name = if who == "claude-2" { "Remove Studio" } else { "from Nova" };
        assert!(says.contains(name) && says.contains("stays") && says.contains("Keep it"), "{who}: {says}");
        s.choose("Keep it");
        s.run(300.0);
    }
    s.press(DOTS[1].1);
    s.choose("Name this account");
    s.run(400.0);
    assert_eq!(s.all("#account-name").len(), 1, "one writes at once");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_dots() {
    let mut s = opened();
    six(&mut s);
    for (theme, dark) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", theme));
        s.window.ui.set_viewport(1440.0, 1000.0, 2.0);
        s.run(300.0);
        for (who, dots) in DOTS {
            s.press(dots);
            s.run(400.0);
            s.shot(&format!("dots-{who}-{dark}"));
            if who == "claude" {
                s.choose("Remove");
                s.run(400.0);
                s.shot(&format!("dots-remove-{dark}"));
            }
            s.key(Key::Escape, Modifiers::default());
            s.run(300.0);
        }
        s.shots(&format!("dots-none-open-{dark}"), &[(860.0, 1100.0), (480.0, 1500.0)], 300.0);
    }
}

/// All that one does with a provider is behind the three dots of its card.
#[test]
fn the_dots_of_a_card_switch_add_sign_out_and_remove() {
    let mut s = opened();
    set_up(&mut s, &[]);
    s.press("#plan-more-claude");
    let offers = |s: &Screen| s.each("[role=\"menuitem\"]");
    assert_eq!(
        offers(&s),
        [
            "Look again",
            "Sign in again",
            "Name this account",
            "Switch account",
            "Add another account",
            "Look for an update",
            "Remove"
        ],
        "its command to sign out is empty"
    );
    s.shots("usage-more", &[(1440.0, 900.0)], 300.0);
    s.choose("Switch account");
    s.run(300.0);
    assert_eq!(s.each(".account-one b"), ["Work", "Studio", "Lessons", "Home"]);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.press("#plan-more-claude");
    s.choose("Add another account");
    s.run(300.0);
    assert_eq!(terminals(&s), 1, "its sign-in begins beside this");
}

#[test]
fn a_provider_that_is_removed_comes_back_with_one_press() {
    let mut s = Screen::new();
    s.say("used 300 34 108\nsay There");
    s.until("the answer", |s| s.says(".answer").contains("There"));
    s.press("#usage");
    s.until("the plan", |s| !s.all(".usage-limit").is_empty());
    s.press("#plan-more-pretend");
    s.choose("Remove");
    s.run(200.0);
    press_line(&mut s, "Remove Pretend from Nova");
    s.until("its card has gone", |s| s.all(".usage-limit").is_empty());
    s.until("it can be added", |s| s.each(".usage-join") == ["PretendAdd"]);
    s.press("#joins-pretend");
    s.until("it is there again", |s| !s.all(".usage-limit").is_empty() && s.all(".usage-join").is_empty());
    s.press("#plan-more-pretend");
    s.choose("Remove");
    s.run(200.0);
    press_line(&mut s, "Remove Pretend from Nova");
    s.until("it can be undone", |s| s.window.nova.way().is_some() && s.all(".usage-limit").is_empty());
    s.live(1_000.0, |_, _| ());
    assert!(s.all(".usage-limit").is_empty(), "it stays away");
    let (says, undoes) = s.window.nova.way().unwrap();
    assert_eq!(says, nova_desk::words::UNDO);
    undoes(&mut s.window.nova);
    s.until("it is there once more", |s| !s.all(".usage-limit").is_empty());
}

/// What is used while the page stands open comes by itself, and nothing beside the number moves.
#[test]
fn what_a_turn_used_shows_when_it_ends_and_the_line_stands_still() {
    let mut s = Screen::new();
    s.say("used 300 34 108\nsay One");
    s.until("the first turn", |s| s.says(".answer").contains("One") && s.window.nova.desk.running().is_empty());
    s.press("#usage");
    s.until("its tokens", |s| s.says(".usage-total") == "80");
    s.run(400.0);
    let edges = |s: &mut Screen| {
        [".usage-each .usage-amount", ".usage-name", ".usage-chart"].map(|it| s.rect(s.one(it))).map(|it| it[0] + it[2])
    };
    let before = edges(&mut s);
    let mut other = s.beside();
    other.press("#new-tab");
    other.say("used 300 51 108\nsay Two");
    other.until("the answer", |s| s.says(".answer").contains("Two"));
    s.until("the tokens of both, without a press", |s| s.says(".usage-total") == "160");
    assert_eq!(edges(&mut s), before);
}

/// What Usage looks like with nothing yet, with one model, with twelve of four agents, and with a plan near its limit.
#[test]
#[ignore = "pictures to look at"]
fn pictures() {
    let mut s = opened();
    let now = s.window.nova.desk.now();
    let shots = |s: &mut Screen, name: &str| {
        for (theme, dark) in [("night", "night"), ("ultra", "ultra")] {
            s.window.nova.act(|d| _ = d.set("frame", theme));
            s.shots(&format!("usage-{name}-{dark}"), &[(1440.0, 1100.0), (860.0, 1100.0), (480.0, 1300.0)], 400.0);
        }
    };
    let plans = |s: &mut Screen, day| {
        let all = vec![plan(now, "claude", "max", day, 61), plan(now, "codex", "plus", 12, 71)];
        s.window.nova.desk.hear(HERE, Down::Plans(all));
        s.run(200.0);
    };
    // So many providers with a plan, and each with what it used.
    let names = ["claude", "codex", "grok", "antigravity", "omp", "copilot", "gemini", "cursor", "opencode"];
    processed(&mut s, 1);
    plans(&mut s, 34);
    s.press("#usage-quarter");
    s.over_nothing();
    shots(&mut s, "processed");
    let tall = [(1440.0, 1900.0), (860.0, 1900.0), (480.0, 2100.0)];
    s.shots("usage-processed-whole", &tall, 400.0);
    s.press("#usage-by-days");
    s.window.nova.act(|d| d.show_size(150));
    s.shots("usage-processed-days-large", &tall, 400.0);
    s.window.nova.act(|d| d.show_size(100));
    s.window.ui.set_viewport(1440.0, 1100.0, 1.0);
    s.run(200.0);
    let [x, y, w, _] = s.rect(s.one(".usage-chart .plot-field"));
    point_at(&mut s, x + w * 0.4, y + 60.0);
    s.shots("usage-processed-read", &[(1440.0, 1100.0)], 300.0);
    s.over_nothing();
    s.press("#usage-by-models");
    s.press("#usage-week");
    spent(&mut s, vec![]);
    shots(&mut s, "nothing");
    for many in [1, 2, 5, 12] {
        let keys: Vec<_> =
            (0..many).map(|n| if n < 9 { names[n].into() } else { format!("claude@{}", n - 7) }).collect();
        let all = keys.iter().enumerate().map(|(n, it)| plan(now, it, "pro", (n * 37 % 97) as u8, (n * 53 % 90) as u8));
        let mut all: Vec<_> = all.collect();
        // As these two really say it: by groups of models, and with the plans of others.
        for it in &mut all {
            match &*it.agent {
                "antigravity" => {
                    let of = |model: &str, it: &Span| Span { model: model.into(), ..it.clone() };
                    it.spans = ["Gemini", "Claude and GPT"]
                        .iter()
                        .flat_map(|model| it.spans.iter().map(|it| of(model, it)).collect::<Vec<_>>())
                        .collect();
                }
                "omp" => {
                    let spans = std::mem::take(&mut it.spans);
                    it.others = vec![nova_model::health::Theirs {
                        of: "Claude".into(),
                        plan: "Max 5x".into(),
                        spans,
                        ..Default::default()
                    }];
                }
                "grok" => (it.no, it.at) = ("You are signed out of Grok.".into(), now - 3 * 3_600_000),
                _ => {}
            }
        }
        s.window.nova.desk.hear(HERE, Down::Plans(all));
        let rows: Vec<_> = keys
            .iter()
            .map(|it| (it.as_str(), "model-one", 9_000_000 * (many as u64 + 3 - it.len() as u64 % 3)))
            .collect();
        spent(&mut s, daily(now, &rows, 30));
        shots(&mut s, &format!("{many}-providers"));
    }
    spent(&mut s, daily(now, &[("claude", "claude-opus-5-6", 190_000)], 30));
    shots(&mut s, "one");
    let twelve = [
        ("claude", "claude-opus-5-6", 410_000),
        ("claude", "claude-sonnet-5-6", 160_000),
        ("claude", "claude-haiku-5-5", 38_000),
        ("claude", "claude-fable-5-2", 21_000),
        ("codex", "gpt-6-3-astra", 240_000),
        ("codex", "gpt-6-2-sol", 90_000),
        ("codex", "gpt-6-mini", 12_000),
        ("gemini", "gemini-4-pro", 84_000),
        ("gemini", "gemini-4-neon", 30_000),
        ("gemini", "gemini-4-flash", 9_000),
        ("grok", "grok-6", 26_000),
        ("grok", "grok-6-fast", 4_000),
    ];
    spent(&mut s, daily(now, &twelve, 30));
    plans(&mut s, 34);
    shots(&mut s, "twelve");
    s.press("#usage-provider-claude");
    shots(&mut s, "twelve-open");
    s.press("#usage-provider-claude");
    plans(&mut s, 96);
    shots(&mut s, "near");
    used(&mut s);
    set_up(&mut s, &["gemini", "grok", "copilot", "cursor", "opencode"]);
    shots(&mut s, "everything");
    s.shots("usage-everything-narrow", &[(480.0, 1300.0)], 400.0);
}

/// `NOVA_PICTURES=<folder>`: each picture of what opens on this page, 120 a second: the menu of a card, from there to that of
/// the next one, away again, the models of a provider, and the rest of a list.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_menu_and_the_lists() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let folder = folder.join("film");
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = opened();
    processed(&mut s, 1);
    set_up(&mut s, &[]);
    s.press("#usage-quarter");
    s.over_nothing();
    s.window.ui.set_viewport(1100.0, 1900.0, 1.0);
    s.run(600.0);
    let (mut n, mut lines) = (0, String::new());
    let mut films = |s: &mut Screen, says: &str, many: usize| {
        for _ in 0..many {
            s.moment();
            let at = |what: &str| {
                let it = s.all(what).pop().map(|it| (s.window.ui.rect_now(it).raw(), it));
                it.map_or([0.0; 5], |(r, it)| {
                    let much = s.window.ui.node(it).style().computed.number(stencil_ui::css::Property::Opacity);
                    [r.x, r.y, r.w, r.h, much.unwrap_or(1.0)].map(|it| (it * 10.0).round() / 10.0)
                })
            };
            let parts = ["body > .pop:not(.closing)", "body > .pop.closing", ".rolls.opens", ".usage-breakdown"];
            lines += &format!("{n} {says} {:?}\n", parts.map(at));
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
    };
    let dots: Vec<_> = s.all(".usage-plan-head [aria-haspopup]").into_iter().take(2).collect();
    let id = |s: &Screen, it| format!("[id='{}']", s.window.ui.attr(it, "id").unwrap().text().unwrap());
    let dots = [id(&s, dots[0]), id(&s, dots[1])];
    let steps = [
        (&*dots[0], "menu"),
        (&*dots[1], "the next one"),
        ("#usage-provider-claude", "models"),
        ("#usage-provider-claude", "models away"),
        ("#usage-more-by-models", "the rest"),
    ];
    for (what, says) in steps {
        s.tap(what);
        films(&mut s, says, 26);
    }
    std::fs::write(folder.join("parts.txt"), lines).unwrap();
}
