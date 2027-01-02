use nova_model::{Body, Ended, Why};
use stencil_ui::css::Property;
use stencil_ui::{Key, Modifiers, NodeId, PointerButton, Tag};

use super::chart::Chart;
use crate::talk::rows::say;
use crate::talk::tests::hears;
use crate::tests::{Screen, worked};

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };

pub const BREAD: &str = "Four of them sell well:\n\n| Bread | Price | Sold | Best on |\n|---|---|---|---|\n| Rye | 4.20 | 1,250 | Monday |\n| Spelt | 5.80 | 90 | Sunday |\n| Wheat | 3.10 | 800 | Friday |\n| Seeds | 4.90 | – | Tuesday |\n";
pub const WEEK: &str = "Orders went up:\n\n```mermaid\nxychart-beta\n    title \"Orders, last week\"\n    x-axis [Mon, Tue, Wed, Thu, Fri, Sat, Sun]\n    y-axis \"Orders\"\n    bar [214, 198, 240, 261, 312, 390, 120]\n```\n\nSaturday is the best day.\n";
const CARDS: &str = "Three would do:\n\n:::cards\n:::card Hetzner\n- **Price** 4 a month\n- **Memory** 4 GB\n:::\n:::card Fly\n- **Price** 7 a month\n- **Memory** 1 GB\n:::\n:::card Render\n- **Price** 19 a month\n- **Memory** 2 GB\n:::\n:::\n\nI would take the first.\n";

/// A talk at rest with this as its answer.
pub fn answer(text: &str) -> Screen {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    says(&mut s, text);
    s
}

/// And one more answer.
pub fn says(s: &mut Screen, text: &str) {
    hears(s, [Body::Words { text: text.into(), done: true }]);
}

/// A place in the talk for an answer on its way.
fn place(s: &mut Screen) -> NodeId {
    let row = s.one(".row-answer");
    let at = s.window.ui.create(Tag::Div);
    s.window.ui.append(row, at);
    at
}

fn first(s: &Screen) -> Vec<String> {
    s.each(".answer tbody tr > td:first-child")
}

/// The largest number first, then the smallest, then as it was written. Words begin with their first letter, days with
/// Monday, and what is not there stands last each way.
#[test]
fn a_press_on_the_head_of_a_column_puts_the_table_in_its_order() {
    let mut s = answer(BREAD);
    let written = ["Rye", "Spelt", "Wheat", "Seeds"];
    assert_eq!(first(&s), written);
    let places: Vec<_> = s.all(".answer th").into_iter().map(|it| s.rect(it)).collect();
    let press = |s: &mut Screen, n: usize| {
        let head = s.all(".answer th")[n];
        s.press_with(head, PointerButton::Primary);
        s.run(32.0);
        assert_eq!(s.all(".answer th").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>(), places, "no column moves");
        first(s)
    };
    assert_eq!(press(&mut s, 2), ["Rye", "Wheat", "Spelt", "Seeds"]);
    assert_eq!(press(&mut s, 2), ["Spelt", "Wheat", "Rye", "Seeds"]);
    assert_eq!(press(&mut s, 2), written);
    assert_eq!(press(&mut s, 3), ["Rye", "Seeds", "Wheat", "Spelt"]);
    assert_eq!(press(&mut s, 0), ["Rye", "Seeds", "Spelt", "Wheat"]);
    // By key, and one hears which way it stands.
    let head = s.all(".answer th")[1];
    s.window.ui.focus(head);
    s.key(Key::Enter, PLAIN);
    assert_eq!(first(&s), ["Spelt", "Seeds", "Rye", "Wheat"]);
    let way = |s: &Screen, n: usize| {
        s.window.ui.attr(s.all(".answer th")[n], "aria-sort").and_then(|it| Some(it.text()?.into_owned()))
    };
    assert_eq!([way(&s, 0), way(&s, 1)], [Some("none".into()), Some("descending".into())]);
    // Copied it is as its agent wrote it.
    s.press(".answer p");
    let words = s.copies_all();
    assert!(words.contains("Rye\t4.20\t1,250\tMonday\nSpelt"), "{words}");
}

/// A row that comes later goes to its place, and one finds the table as one left it.
#[test]
fn a_table_that_is_put_in_order_stays_so_while_it_is_written_and_when_one_comes_back() {
    let mut s = answer("Good");
    let at = place(&mut s);
    let three = BREAD.find("| Seeds").unwrap();
    say(&mut s.window.ui, at, &BREAD[..three], Some(""));
    s.run(32.0);
    let head = s.all(".answer th")[1];
    s.press_with(head, PointerButton::Primary);
    assert_eq!(first(&s), ["Spelt", "Rye", "Wheat"]);
    for end in three + 1..=BREAD.len() {
        if BREAD.is_char_boundary(end) {
            say(&mut s.window.ui, at, &BREAD[..end], Some(""));
        }
    }
    assert_eq!(first(&s), ["Spelt", "Seeds", "Rye", "Wheat"]);
    s.window.ui.remove(at);
    let at = place(&mut s);
    say(&mut s.window.ui, at, BREAD, None);
    assert_eq!(first(&s), ["Spelt", "Seeds", "Rye", "Wheat"]);
}

#[test]
fn a_chart_is_read_as_its_agent_wrote_it_and_nothing_else_is_one() {
    let words = |text: &str| Chart::read(text, true).map(|it| it.words());
    assert_eq!(
        words("xychart\ntitle \"A, and b\"\nx-axis \"Day\" [Mon, \"Tue, late\"]\ny-axis \"Orders\" 0 --> 400\nbar \"New\" [1250, .5]\nline Old [-3, +4]\n").as_deref(),
        Some("A, and b\n\tNew\tOld\nMon\t1,250\t\u{2212}3\nTue, late\t0.5\t4")
    );
    assert_eq!(
        words("xychart-beta horizontal\nx-axis Years 2020 --> 2024\nline [1, 2, 3]").as_deref(),
        Some("2020\t1\n2022\t2\n2024\t3")
    );
    assert_eq!(
        words("pie showData title Bread\n\"Rye\" : 40\n%% a note\n\"Spelt: dark\" : 10.5\n").as_deref(),
        Some("Bread\nRye\t40\nSpelt: dark\t10.5")
    );
    assert_eq!(
        words("xychart\nx-axis [a, b, c, d]\nbar [0.004, 1.999, 0, 1284.25]").as_deref(),
        Some("a\t0.004\nb\t2\nc\t0\nd\t1,284.25")
    );
    for wrong in [
        "graph TD\nA-->B",
        "xychart\n",
        "xychart\nx-axis [a, b]\nbar [1, two]",
        "xychart\nx-axis [a]\nbar [1, 2]",
        "xychart\nbar [1]\nand so on",
        "pie\n\"a\" : -1",
        "pie title Empty",
        "xychart\nbar [1, NaN]",
        "xychart\nbar [1, 1e300]",
        "pie\n\"a\" : inf",
    ] {
        assert_eq!(words(wrong), None, "{wrong}");
    }
}

/// Each value stands where it will stand, from the first one on, and the words below begin where they began.
#[test]
fn a_chart_stands_from_its_first_value_on_and_nothing_in_it_moves() {
    let mut s = answer("Good");
    let at = place(&mut s);
    let (mut had, mut most) = (vec![], 0);
    let begins = WEEK.find("bar [214,").unwrap() + 9;
    for end in 1..=WEEK.len() {
        say(&mut s.window.ui, at, &WEEK[..end], (end < WEEK.len()).then_some(""));
        s.run(200.0);
        assert!(
            !s.says(".answer").contains("xychart") && s.all(".code").is_empty(),
            "nobody sees how it is written: {}",
            s.says(".answer")
        );
        let field = s.all(".graph-field").first().map(|it| s.rect(*it));
        assert_eq!(field.is_some(), end >= begins, "at {end}: {}", &WEEK[..end]);
        let now: Vec<_> =
            s.all(".graph-bar").into_iter().map(|it| s.rect(it)).map(|it| [it[0], it[2], it[1] + it[3]]).collect();
        assert!(
            now.len() >= had.len() && now.iter().zip(&had).all(|(a, b)| a == b),
            "at {end}: {had:?} became {now:?}"
        );
        most = most.max(now.len());
        had = now;
    }
    assert_eq!((most, s.all(".graph").len()), (7, 1));
    // As high as they are large, from the same ground.
    s.run(200.0);
    let field = s.rect(s.one(".graph-field"));
    let bars: Vec<_> = s.all(".graph-bar").into_iter().map(|it| s.rect(it)).collect();
    let high = |n: usize| bars[n][3] / bars[5][3];
    assert!(
        bars[5][3] > field[3] * 0.7 && (high(0) - 214.0 / 390.0).abs() < 0.01 && (high(6) - 120.0 / 390.0).abs() < 0.01,
        "{bars:?} in {field:?}"
    );
    assert!(bars.iter().all(|it| (it[1] + it[3] - field[1] - field[3]).abs() < 0.5), "{bars:?} in {field:?}");
    let names: Vec<_> = s.all(".graph-names span").into_iter().map(|it| s.middle(it).0).collect();
    assert!(
        bars.iter().zip(&names).all(|(it, name)| it[2] == 24.0 && (it[0] + 12.0 - name).abs() < 1.0),
        "{bars:?} over {names:?}"
    );
    assert!(s.says(".answer").contains("Saturday is the best day."));
}

/// The light over a word that loads had the same name: the share of the part one points at was not there to read, and the
/// window drew for as long as one pointed.
#[test]
fn what_one_points_at_in_a_chart_can_be_read_and_stands_still() {
    let mut s = answer("```mermaid\npie\n\"Rye\" : 40\n\"Spelt\" : 60\n```\n");
    let part = s.all(".graph-row")[0];
    s.over(part);
    s.run(600.0);
    let ui = &s.window.ui;
    let read = s
        .all(".graph-row.lit .digits")
        .into_iter()
        .map(|it| (ui.text_content(it), ui.node(it).style().computed.color(Property::Color).a()));
    // letters.rs says why Windows never has all of it.
    let full = if cfg!(windows) { 0.997 } else { 1.0 };
    assert_eq!(read.collect::<Vec<_>>(), [("40".to_owned(), full), ("40%".to_owned(), full)]);
    assert!(!ui.animations().iter().any(|it| it.node == part), "it goes on moving");
    // The small window over every program is called as a chart is that one points at.
    let strong = |s: &Screen| {
        let of = |it| s.window.ui.node(it).style().computed.number(Property::Opacity).unwrap_or(1.0);
        s.all(".graph circle").into_iter().map(of).collect::<Vec<_>>()
    };
    assert_eq!(strong(&s), [1.0, 0.35], "the other part steps back");
    s.over_nothing();
    let window = s.one(".window");
    s.window.ui.add_class(window, "over");
    s.run(32.0);
    assert_eq!(strong(&s), [1.0; 2]);
}

/// A pointer and the arrows read it, and the line under it says what stands there.
#[test]
fn a_chart_says_the_values_where_one_points() {
    let two = "```mermaid\nxychart-beta\nx-axis [Mon, Tue, Wed]\nbar \"New\" [1200, 1980, 2400]\nline \"Old\" [900, 1100, 1300]\n```\n";
    let mut s = answer(two);
    assert_eq!(s.says(".graph-says"), "NewOld");
    let slot = s.all(".graph-slot")[1];
    let places = |s: &mut Screen| {
        [".graph", ".graph-key"].map(|it| s.all(it).into_iter().map(|it| s.rect(it)).collect::<Vec<_>>())
    };
    let before = places(&mut s);
    assert_eq!(before[1].iter().map(|it| it[3]).collect::<Vec<_>>(), [8.0, 2.0], "a line looks like one");
    s.over(slot);
    s.run(32.0);
    assert_eq!(
        (s.each(".graph-says b"), s.all(".graph-slot.lit").len()),
        (vec!["1,980".into(), "1,100".into(), "Tue".into()], 1)
    );
    assert_eq!(places(&mut s), before, "nothing moves");
    s.over_nothing();
    s.run(32.0);
    assert_eq!(s.says(".graph-says"), "NewOld");
    s.window.ui.focus(s.one(".graph"));
    for (key, says) in [(Key::Right, "Mon"), (Key::Right, "Tue"), (Key::Left, "Mon")] {
        s.key(key, PLAIN);
        assert!(s.says(".graph-says").ends_with(says), "{}", s.says(".graph-says"));
    }
    // A single one says it beside its name, and leaves no empty line for it.
    let mut one = answer("```mermaid\nxychart-beta\ntitle \"Orders\"\nx-axis [Mon, Tue]\nline [1200, 1980]\n```\n");
    let (title, field) = (one.one(".graph-title"), one.one(".graph-field"));
    let ([_, y, _, high], before) = (one.rect(title), one.rect(field));
    assert!(before[1] - y - high <= 12.0, "{} between them", before[1] - y - high);
    let slot = one.all(".graph-slot")[1];
    one.over(slot);
    one.run(32.0);
    assert_eq!((one.each(".graph-says b"), one.rect(field)), (vec!["1,980".into(), "Tue".into()], before));
    // One hears all of it, and copies it as a table.
    let heard = s.window.ui.attr(s.one(".graph"), "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap();
    assert_eq!(heard, "\tNew\tOld\nMon\t1,200\t900\nTue\t1,980\t1,100\nWed\t2,400\t1,300");
    s.press(".answer");
    assert!(s.copies_all().contains("Tue\t1,980\t1,100"));
}

#[test]
fn a_chart_that_is_described_wrongly_shows_its_words() {
    for wrong in ["xychart-beta\nx-axis [a, b]\nbar [1, many]", "pie\n\"Rye\" is most of it", "xychart-beta"] {
        let s = answer(&format!("Look:\n\n```mermaid\n{wrong}\n```\n\nSo it is."));
        let last = wrong.lines().last().unwrap();
        assert!(s.all(".graph").is_empty() && s.says(".answer").contains(last), "{}", s.says(".answer"));
    }
}

/// Cards stand beside each other, what is said of one on the same line as what is said of the next, and below each other
/// where there is no room.
#[test]
fn cards_stand_beside_each_other_and_nothing_moves_while_they_come() {
    let mut s = answer("Good");
    let at = place(&mut s);
    let mut had: Vec<[f32; 2]> = vec![];
    for end in 1..=CARDS.len() {
        say(&mut s.window.ui, at, &CARDS[..end], (end < CARDS.len()).then_some(""));
        s.frame();
        assert!(!s.says(".answer").contains(":::"), "at {end}: {}", s.says(".answer"));
        let now: Vec<_> = s.all(".md-card").into_iter().map(|it| s.rect(it)).map(|it| [it[0], it[1]]).collect();
        assert!(
            now.len() >= had.len() && now.iter().zip(&had).all(|(a, b)| a == b),
            "at {end}: {had:?} became {now:?}"
        );
        had = now;
    }
    assert_eq!(had.len(), 3);
    assert!(had.windows(2).all(|it| it[0][1] == it[1][1] && it[0][0] < it[1][0]), "{had:?}");
    let lines: Vec<_> = s.all(".md-card li").into_iter().map(|it| s.rect(it)[1]).collect();
    assert_eq!([lines[0], lines[1]], [lines[2], lines[3]]);
    // Card text begins on the same left edge as its heading.
    let head = s.rect(s.all(".md-card-head")[0])[0];
    let text = s.rect(s.all(".md-card .li-t")[0])[0];
    assert!((head - text).abs() < 0.5, "head {head} vs text {text}");
    s.window.ui.set_viewport(420.0, 800.0, 1.0);
    s.run(100.0);
    let narrow: Vec<_> = s.all(".md-card").into_iter().map(|it| s.rect(it)).collect();
    assert!(narrow.windows(2).any(|it| it[0][1] < it[1][1]), "{narrow:?}");
}

/// Negative values hang from zero with their caps inside the field and on one line.
#[test]
fn negative_bars_hang_inside_the_field_without_wrapping() {
    let mut s = answer(
        "```mermaid\nxychart-beta\n    x-axis [Mon, Tue, Wed, Thu, Fri, Sat, Sun]\n    y-axis \"Degrees\"\n    bar [-4, -2.5, 1, 3, 6, 2, -1]\n```\n",
    );
    let field = s.rect(s.one(".graph-field"));
    let caps: Vec<_> = s.all(".graph-bar span").into_iter().map(|it| s.rect(it)).collect();
    assert_eq!(caps.len(), 7);
    assert!(
        caps.iter().all(|it| it[1] >= field[1] && it[1] + it[3] <= field[1] + field[3]),
        "caps {caps:?} outside {field:?}"
    );
    assert!(caps.iter().all(|it| it[3] <= 20.0), "cap wrapped: {caps:?}");
    // Each stands at the end of its bar, never on it.
    let bars: Vec<_> =
        s.all(".graph-bar").into_iter().map(|it| (s.rect(it), s.window.ui.has_class(it, "below"))).collect();
    assert_eq!(bars.iter().filter(|it| it.1).count(), 3);
    for ((bar, below), cap) in bars.iter().zip(&caps) {
        assert!(if *below { cap[1] >= bar[1] + bar[3] } else { cap[1] + cap[3] <= bar[1] }, "{cap:?} lies on {bar:?}");
    }
}

/// In Nova's talk charts and cards take the width of their bubble instead of collapsing.
#[test]
fn a_chart_in_novas_talk_keeps_its_width() {
    let mut s = Screen::new();
    s.press(".nova-tile");
    s.run(50.0);
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    hears(&mut s, [Body::Words { text: format!("{WEEK}\n{CARDS}"), done: true }]);
    let field = s.rect(s.one(".graph-field"));
    assert!(field[2] > 300.0, "collapsed in bubble: {field:?}");
    let cards: Vec<_> = s.all(".md-card").into_iter().map(|it| s.rect(it)).collect();
    assert_eq!(cards.len(), 3);
    assert!(cards[0][1] == cards[1][1] && cards[0][0] < cards[1][0], "cards collapsed in bubble: {cards:?}");
}

/// First part appears well under 100 ms of our own time, and fifty parts in one talk stay fast.
#[test]
fn fifty_parts_stand_quickly_and_first_part_is_under_100ms() {
    let mut s = answer("Good");
    let at = place(&mut s);
    let begins = WEEK.find("bar [214,").unwrap() + 9;
    let t0 = std::time::Instant::now();
    say(&mut s.window.ui, at, &WEEK[..begins], Some(""));
    s.frame();
    let first = t0.elapsed();
    assert!(!s.all(".graph-field").is_empty());
    assert!(first.as_millis() < 100, "first part took {first:?}");

    // Fifty of them go by as so many words do.
    let parts: String = (0..17).map(|i| format!("### Part {i}\n\n{BREAD}\n{WEEK}\n{CARDS}\n")).collect();
    let words: String = (0..17)
        .map(|i| {
            format!(
                "### Part {i}\n\n{}\n",
                "Rye keeps for days and wheat is gone by noon, so bake the second one twice.\n\n".repeat(9)
            )
        })
        .collect();
    // A busy computer holds up any frame, but not the same one in three new windows. What costs us stays in all of them.
    let [parts, words] = [(parts, 50), (words, 0)].map(|(text, many)| {
        let mut all = [std::time::Duration::MAX; 100];
        for _ in 0..3 {
            let mut s = answer(&text);
            assert!(s.all(".graph, .tbl, .md-cards").len() >= many);
            let scroll = s.one(".talk-scroll");
            for (n, frame) in all.iter_mut().enumerate() {
                let t = std::time::Instant::now();
                s.window.ui.set_scroll(scroll, 0.0, n as f32 * 40.0);
                s.frame();
                *frame = t.elapsed().min(*frame);
            }
        }
        all.sort();
        (all[50], all[95], all[99])
    });
    println!(
        "first part {first:?}; a frame of 100 while scrolling, middle, 95th and worst: parts {parts:?}, words {words:?}"
    );
    assert!(parts.2.as_millis() < 50, "scroll frame took {parts:?}, of words {words:?}");
}

/// What people really have: long names and short ones, one value, very many, tiny and huge ones, none above nothing.
const WORST: [(&str, &str); 9] = [
    (
        "names",
        "```mermaid\nxychart-beta\ntitle \"Messages that were answered within one working day, by the person who answered them, in the last quarter\"\nx-axis [\"bartholomew.fitzgerald@northwind-industries-holdings.example.com\", \"Jo\", \"Aleksandra Wi\u{15b}niewska-Kowalczyk\", \"\u{6771}\u{4eac}\u{90fd}\u{5343}\u{4ee3}\u{7530}\u{533a}\"]\nbar [1284000000.25, 0.004, 1, 0]\n```",
    ),
    ("one", "```mermaid\nxychart-beta\nx-axis [Mon]\nline [12]\n```"),
    ("many", "```mermaid\nxychart-beta\nx-axis 1 --> 90\nbar [@]\n```"),
    (
        "four",
        "```mermaid\nxychart-beta\nx-axis [January, February, March, April, May, June, July, August, September, October, November, December]\nbar \"North America and Canada\" [@12]\nbar \"Europe\" [@12]\nbar \"Asia\" [@12]\nbar \"Rest\" [@12]\n```",
    ),
    ("below", "```mermaid\nxychart-beta\nx-axis [Mon, Tue, Wed]\nbar [-1200.5, -3, -800]\n```"),
    ("nothing", "```mermaid\nxychart-beta\nx-axis [Mon, Tue, Wed]\nbar [0, 0, 0]\n```"),
    (
        "beyond",
        "```mermaid\nxychart-beta\nx-axis [Mon, Tue, Wed]\ny-axis \"Orders\" 100 --> 200\nbar [90, 150, 900]\n```",
    ),
    (
        "parts",
        "```mermaid\npie\n\"bartholomew.fitzgerald@northwind-industries-holdings.example.com\" : 990000\n\"Jo\" : 1\n\"C\" : 3000\n\"D\" : 2000\n\"E\" : 2000\n\"F\" : 0\n```",
    ),
    (
        "cards",
        ":::cards\n:::card bartholomew.fitzgerald@northwind-industries-holdings.example.com\n- **Address** https://northwind-industries-holdings.example.com/plans/enterprise-annual-with-support\n:::\n:::card Jo\n:::\n:::card C\n- **Price** 4\n:::\n:::card D\nOnly words, and no list of them at all.\n:::\n:::",
    ),
];

fn worst(text: &str) -> String {
    let values = |many: i32| (0..many).map(|n| (n * 37 % 101 + 3).to_string()).collect::<Vec<_>>().join(", ");
    text.replace("@12", &values(12))
        .replace('@', &values(90))
        .replace(&format!("fitzgerald{}", values(90)), "fitzgerald@")
}

#[test]
fn nothing_leaves_an_answer_or_lies_on_something_else_whatever_the_names_and_numbers_are() {
    for (name, text) in WORST {
        let mut s = answer(&worst(text));
        for wide in [420.0, 900.0] {
            s.window.ui.set_viewport(wide, 1000.0, 1.0);
            s.run(200.0);
            let [left, _, room, _] = s.rect(s.one(".answer"));
            let all: Vec<_> = [".graph *", ".md-card", ".md-card *"].iter().flat_map(|it| s.all(it)).collect();
            assert!(!all.is_empty(), "{name} is drawn");
            // What fades at its end is cut there.
            let shown: Vec<_> =
                all.into_iter().filter(|it| s.window.ui.closest(*it, ".fades").is_none_or(|of| of == *it)).collect();
            for node in shown {
                let [x, _, w, _] = s.rect(node);
                assert!(
                    x >= left - 11.0 && x + w <= left + room + 11.0,
                    "{name} at {wide}: {:?} from {x} to {} in {left} to {}",
                    s.window.ui.text_content(node),
                    x + w,
                    left + room
                );
            }
            for (inside, of) in [(".md-card *", ".md-card"), (".graph-row *", ".graph-row")] {
                for it in s
                    .all(inside)
                    .into_iter()
                    .filter(|it| s.window.ui.closest(*it, ".fades").is_none_or(|of| of == *it))
                    .collect::<Vec<_>>()
                {
                    let ([x, _, w, _], [from, _, room, _]) = (s.rect(it), s.rect(s.window.ui.closest(it, of).unwrap()));
                    assert!(
                        x >= from && x + w <= from + room + 0.5,
                        "{name} at {wide}: {:?} to {} in its own to {}",
                        s.window.ui.text_content(it),
                        x + w,
                        from + room
                    );
                }
            }
            for (name_of, next) in
                s.all(".graph-row > .fades").into_iter().zip(s.all(".graph-row > .fades + *")).collect::<Vec<_>>()
            {
                let ([x, _, w, _], [to, ..]) = (s.rect(name_of), s.rect(next));
                assert!(x + w <= to, "{name} at {wide}: a name to {} and what follows from {to}", x + w);
            }
            for what in [".graph-names span", ".graph-bar span"] {
                let names: Vec<_> = s.all(what).into_iter().map(|it| s.rect(it)).collect();
                assert!(
                    names.windows(2).all(|it| it[0][0] + it[0][2] <= it[1][0]),
                    "{name} at {wide}: {what} {names:?}"
                );
            }
            if let Some(field) = s.all(".graph-field").first().map(|it| s.rect(*it)) {
                for it in s.all(".graph-bar, .graph-bar span").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>() {
                    assert!(
                        it[1] >= field[1] - 0.5 && it[1] + it[3] <= field[1] + field[3] + 0.5,
                        "{name} at {wide}: {it:?} in {field:?}"
                    );
                }
            }
        }
    }
}

/// Twice as much is twice as long, also where the numbers need much room and where the range its agent gave leaves some out.
#[test]
fn a_bar_is_as_long_as_its_number() {
    for (text, what, side) in [
        (
            "```mermaid\nxychart-beta horizontal\nx-axis [Mon, Tue]\nbar [642000000.25, 1284000000.5]\n```",
            ".graph-bars i",
            2,
        ),
        (
            "```mermaid\nxychart-beta\nx-axis [Mon, Tue]\ny-axis \"Orders\" 100 --> 200\nbar [450, 900]\n```",
            ".graph-bar",
            3,
        ),
    ] {
        let mut s = answer(text);
        for wide in [420.0, 900.0] {
            s.window.ui.set_viewport(wide, 1000.0, 1.0);
            s.run(200.0);
            let long: Vec<_> = s.all(what).into_iter().map(|it| s.rect(it)[side]).collect();
            assert!((long[1] / long[0] - 2.0).abs() < 0.05, "{what} at {wide}: {long:?}");
        }
    }
}

/// The smallest there is does not look like nothing: a single point is seen, and a small share is not none.
#[test]
fn what_is_very_small_is_still_there() {
    let s = answer("```mermaid\nxychart-beta\nx-axis [Mon]\nline [12]\n```");
    assert_eq!(s.window.ui.node(s.one(".graph-dot")).style().computed.number(Property::Opacity).unwrap_or(1.0), 1.0);
    // Nothing has no bar, only its number.
    let mut s = answer("```mermaid\nxychart-beta horizontal\nx-axis [Mon, Tue, Wed]\nbar [90000, 0.004, 0]\n```");
    let wide: Vec<_> = s.all(".graph-bars i").into_iter().map(|it| s.rect(it)[2]).collect();
    assert_eq!(
        (&wide[1..], s.each(".graph-bars b")),
        (&[2.0, 0.0][..], vec!["90,000".into(), "0.004".into(), "0".into()])
    );
    let s = answer("```mermaid\npie\n\"A\" : 99999\n\"B\" : 1\n\"C\" : 0\n```");
    assert_eq!(s.each(".graph-row > :last-child"), [">99%", "<1%", "0%"]);
}

/// A few categorical bars never drop some of their names: if they do not all fit beside each other, they stand across.
#[test]
fn a_few_bars_never_drop_their_names() {
    let text = "```mermaid\nxychart-beta\ntitle \"CI build time by step\"\nx-axis [\"Compile window\", \"Link\", \"Desk tests\", \"Host tests\", \"Screenshots\"]\nbar [84, 31, 22, 14, 9]\n```";
    let s = answer(text);
    let names = s.each(".graph-names span, .graph-across .graph-row > .fades");
    assert_eq!(names, ["Compile window", "Link", "Desk tests", "Host tests", "Screenshots"]);
}

/// Its numbers were true then. So it says when that was, also when nobody points at it; an old answer in words does not.
#[test]
fn an_old_chart_says_how_old_it_is() {
    let mut s = answer("Good");
    let ended = || Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let part = "**Bread**\n\n:::cards\n:::card Rye\n- **Price** 4\n:::\n:::";
    hears(
        &mut s,
        [
            words(WEEK),
            ended(),
            words("Only words."),
            ended(),
            words(part),
            words("Take that."),
            ended(),
            words("The last."),
            ended(),
        ],
    );
    s.over_nothing();
    s.run(400.0);
    let seen = |it| s.window.ui.node(it).style().computed.number(Property::Opacity).unwrap_or(1.0);
    let told = s.all(".told");
    assert_eq!(told.iter().map(|it| seen(*it)).collect::<Vec<_>>(), [1.0, 0.0, 1.0, 1.0]);
    assert!(s.window.ui.text_content(told[0]).contains("ago"), "{}", s.window.ui.text_content(told[0]));
}

/// The same tool for every agent: here the one that does as it is told, over the real program.
#[test]
fn what_an_agent_shows_with_the_tool_is_drawn_like_what_it_writes() {
    let mut s = Screen::new();
    for (shape, what, rows) in [
        ("bar", ".graph-bar", r#"[["Mon [a]", 3], ["Tue, \"late\"", 4], ["Wed", 5]]"#),
        ("line", ".graph-dot", r#"[["Mon", 3], ["Tue", 4], ["Wed", 5]]"#),
        ("pie", ".graph circle", r#"[["Mon", 3], ["Tue: late", 4], ["Wed", 5]]"#),
        ("table", ".tbl tbody tr", r#"[["Mon", 3], ["Tue|late", 4], ["Wed", 5]]"#),
        ("cards", ".md-card", r#"[["Mon", 3], ["Tue", 4], ["Wed", 5]]"#),
    ] {
        s.say(&format!(
            r#"tool show {{"as": "{shape}", "title": "Orders {shape}", "columns": ["Day", "Orders"], "rows": {rows}}}"#
        ));
        s.until(shape, |s| s.all(what).len() == 3 && s.window.nova.desk.running().is_empty());
        assert!(s.text().contains(&format!("Orders {shape}")), "{}", s.text());
        assert!(!s.text().contains("xychart") && !s.text().contains(":::"), "{}", s.text());
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures() {
    let shoot =
        |s: &mut Screen, name: &str| s.shots(&format!("shown-{name}"), &[(900.0, 1000.0), (1440.0, 1000.0)], 400.0);
    let two = "This year against the last:\n\n```mermaid\nxychart-beta\n    title \"Visitors a month\"\n    x-axis [Jan, Feb, Mar, Apr, May, Jun, Jul, Aug, Sep, Oct, Nov, Dec]\n    bar \"2026\" [8200, 9100, 9900, 12400, 13100, 15800, 17200, 16100, 14900, 13000, 11800, 14200]\n    line \"2025\" [6100, 6800, 7900, 8800, 9900, 11200, 12900, 13100, 11800, 10100, 9300, 10800]\n```\n\nEach month is above the one a year before, July most of all.\n";
    let across = "Where the time goes:\n\n```mermaid\nxychart-beta horizontal\n    title \"Seconds in the build\"\n    x-axis [\"Compiling the window\", \"Linking\", \"Tests of the desk\", \"Pictures\", \"Everything else\"]\n    bar [84, 31.5, 22, 9, 4]\n```\n\n```mermaid\npie title Who orders\n    \"Bakeries\" : 48\n    \"Restaurants\" : 31\n    \"Schools\" : 14\n    \"People\" : 7\n```\n";
    let days = "Degrees at the lake:\n\n```mermaid\nxychart-beta\n    x-axis [Mon, Tue, Wed, Thu, Fri, Sat, Sun]\n    y-axis \"Degrees\"\n    bar [-4, -2.5, 1, 3, 6, 2, -1]\n```\n\n```mermaid\nxychart-beta\n    title \"Milliseconds until the first letter\"\n    x-axis 1 --> 40\n    line [92, 88, 90, 81, 79, 84, 76, 70, 72, 69, 64, 66, 61, 63, 58, 57, 60, 55, 52, 54, 51, 49, 53, 48, 47, 49, 45, 46, 44, 45, 43, 42, 44, 41, 40, 42, 39, 41, 38, 39]\n```\n";
    let mut s = answer(&format!("{BREAD}\n{CARDS}"));
    let head = s.all(".answer th")[2];
    s.press_with(head, PointerButton::Primary);
    shoot(&mut s, "table");
    for (name, text) in [("week", WEEK), ("two", two), ("across", across), ("days", days)] {
        shoot(&mut answer(text), name);
    }
    let mut s = answer(two);
    s.window.ui.set_viewport(1440.0, 1000.0, 2.0);
    s.run(100.0);
    let slot = s.all(".graph-slot")[6];
    s.over(slot);
    shoot(&mut s, "point");
    for (name, end) in [("first", "bar [214,"), ("half", "240, 261,")] {
        let mut s = answer("Good");
        let at = place(&mut s);
        say(&mut s.window.ui, at, &WEEK[..WEEK.find(end).unwrap() + end.len()], Some(""));
        shoot(&mut s, name);
    }
    shoot(
        &mut answer("Look:\n\n```mermaid\nxychart-beta\nx-axis [Mon, Tue]\nbar [12, many]\n```\n\nSo it is."),
        "wrong",
    );
    for (name, text) in WORST {
        shoot(&mut answer(&worst(text)), &format!("worst-{name}"));
    }
    // An older answer above a later one stays intact and keeps its sort order.
    let mut s = answer("Good");
    let ended = || Body::Ended(Ended { why: Why::Done, took: 42_000, ..Ended::default() });
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    hears(&mut s, [words(&format!("{BREAD}\n{WEEK}")), ended(), words("Later answer."), ended()]);
    let head = s.all(".answer th")[2];
    s.press_with(head, PointerButton::Primary);
    s.over_nothing();
    shoot(&mut s, "old");
    // In Nova's own talk (messenger bubbles).
    let mut s = Screen::new();
    s.press(".nova-tile");
    s.run(50.0);
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    hears(&mut s, [Body::Words { text: format!("{WEEK}\n{CARDS}"), done: true }]);
    shoot(&mut s, "nova");
}

pub const TRIP: &str = "Nine days, and it stays under what you wanted:\n\n```numbers\ntitle Lisbon in May\nAll together | €1,840 | €160 under the limit\nA day | €204 | +€9 against Porto | 182, 240, 205, 168, 231, 190, 224, 178, 222\nOn foot | 11 km | a day | 9, 12, 14, 8, 11, 13, 10\nRain | 2 days | most likely 14 and 15 May\n```\n";
pub const MOVE: &str = "This is where it stands:\n\n```steps\ntitle The shop moves to the new server\ndone Export the old orders | 1,240 orders\ndone Copy the pictures | 3.1 GB\nnow Check the prices against the till | 2 differ\nnext Point shop.example to it\nnext Switch the old one off | on Friday\n```\n";
pub const SHOP: &str = "Warm, and dark enough to read:\n\n```colors\ntitle Harbour bakery\nInk #1b2a41 | text\nSea #2f6690 | links\nCrust #c98b4a | buttons\nSand #e8dcc8 | ground\nFlour #faf6ef | cards\n```\n";

#[test]
fn numbers_steps_and_colours_stand_line_by_line_and_nothing_that_is_there_moves() {
    for (text, each, many) in [(TRIP, ".part-number", 4), (MOVE, ".part-step", 5), (SHOP, ".part-colour", 5)] {
        let mut s = answer("Good");
        let at = place(&mut s);
        let mut stood: Vec<[f32; 4]> = vec![];
        for end in (1..=text.len()).filter(|end| text.is_char_boundary(*end)) {
            say(&mut s.window.ui, at, &text[..end], Some(""));
            assert!(!s.says(".answer").contains("title "), "its words stood there as code: {}", &text[..end]);
            if text[..end].ends_with('\n') {
                s.run(16.0);
                let now: Vec<_> = s.all(each).into_iter().map(|it| s.rect(it)).collect();
                // Numbers share the width of their row, so only their height is held.
                let part = |it: &[f32; 4]| if each == ".part-number" { [0.0, it[1]] } else { [it[0], it[1]] };
                assert!(
                    now.len() >= stood.len() && stood.iter().zip(&now).all(|(a, b)| part(a) == part(b)),
                    "{stood:?}, {now:?}"
                );
                stood = now;
            }
        }
        say(&mut s.window.ui, at, text, None);
        s.run(16.0);
        assert_eq!((s.all(each).len(), s.all(".part-title").len()), (many, 1));
        assert!(!s.says(".answer").contains('|'), "{}", s.says(".answer"));
    }
}

#[test]
fn a_part_that_is_described_wrongly_shows_its_words() {
    for (lang, text) in [
        ("numbers", "Orders"),
        ("numbers", "Orders | 12 | a | b | c"),
        ("steps", "perhaps Look"),
        ("colors", "Ink blue"),
        ("colors", "Ink #12345g"),
        ("colors", "Ink url(#a)"),
        ("steps", ""),
    ] {
        let s = answer(&format!("Look:\n\n```{lang}\n{text}\n```\n"));
        assert!(s.all(".part").is_empty() && s.says(".answer").contains(text), "{lang} {text}: {}", s.says(".answer"));
    }
}

/// An old window or the phone, which know nothing of a kind, show its words.
#[test]
fn a_kind_that_a_window_does_not_know_shows_its_words() {
    let s = answer("Look:\n\n```from-tomorrow\ntitle Orders\nMon | 12\n```\n");
    assert!(s.says(".answer").contains("title Orders") && s.says(".answer").contains("Mon | 12"));
}

#[test]
fn a_press_on_a_colour_copies_it_and_says_so() {
    let mut s = answer(SHOP);
    s.run(300.0);
    s.press_with(s.all(".part-colour")[0], PointerButton::Primary);
    assert_eq!(s.clipboard().as_deref(), Some("#1b2a41"));
    assert_eq!(s.all(".part-colour.copied").len(), 1);
    s.run(1_500.0);
    assert!(s.all(".part-colour.copied").is_empty());
}

pub const ROOM: &str = "Three are free on Thursday, and all of them have a projector:\n\n```choice\ntitle Which room for the workshop?\nHarbour room | 24 seats, daylight, quiet after five | €180\nLoft | 40 seats, up two floors without a lift | €320\nGarden house | 16 seats, and the kitchen is yours | €95\n```\n";
const EXTRAS: &str = "```choices\ntitle What else?\nLunch, for all | €14 each\nCoffee | €3 each\nWhiteboard\n```\n";

pub const PARTY: &str = "The room holds sixty, and the kitchen counts in pairs:\n\n```slider\ntitle How many are you?\nguests | 10 to 60 by 2 | 24\nDinner | 45 * x | €\nWine, a bottle for three | 18 * x / 3 | €\nWith the room | 45 * x + 18 * x / 3 + 180 | €\n```\n";
pub const VISIT: &str = "I looked at both calendars. These are free:\n\n```day\ntitle When shall they come?\n2027-01-05 | 9:00, 10:30, 14:00, 16:30\n2027-01-07 | 11:00, 15:00\n2027-01-08 | 9:30\n2027-01-12 | 10:00, 13:30\n2027-01-15 | 9:00, 9:30, 10:00\n```\n";

/// These are words of the person.
pub fn said(text: &str) -> Body {
    Body::Said(nova_model::Said {
        by: nova_model::Who::Me,
        text: text.into(),
        files: vec![],
        pick: None,
        sent: nova_model::Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

/// A press chooses, the button sends it as words of the person, and then it only shows what was chosen, also after a new start.
#[test]
fn what_one_chooses_goes_back_as_words_of_the_person_and_stays() {
    // Its agent says it. One that only the window was told has a number that the engine does not go on from, and is gone
    // from the talk with the next words.
    let mut s = Screen::new();
    s.say(&format!("say {}", ROOM.replace('\n', "\\n")));
    s.until("the choice", |s| s.all(".part-pick").len() == 3 && s.window.nova.desk.running().is_empty());
    s.run(300.0);
    let send = "[data-does=send-picks]";
    let on = |s: &Screen| s.each(".part-pick.on b");
    s.press(send);
    assert!(on(&s).is_empty() && s.all(".row-mine").len() == 1, "nothing is chosen yet");
    s.press_with(s.all(".part-pick")[1], PointerButton::Primary);
    s.press_with(s.all(".part-pick")[2], PointerButton::Primary);
    assert_eq!(on(&s), ["Garden house"], "one takes the place of the other");
    s.press(send);
    s.until("it was said", |s| s.each(".row-mine").iter().any(|it| it.starts_with("Garden house")));
    // The talk goes on to what was said, and what is above has no row while nobody sees it.
    s.until("it was heard", |s| s.says(".answer").contains("You said: Garden house"));
    s.run(900.0);
    s.wheel(".talk-scroll", -900.0);
    s.run(900.0);
    assert_eq!(s.all(".part-pick").len(), 3, "{}", s.text());
    assert!(s.all(send).into_iter().all(|it| s.rect(it)[3] == 0.0), "it is sent once");
    s.press_with(s.all(".part-pick")[0], PointerButton::Primary);
    assert_eq!(on(&s), ["Garden house"]);
}

/// The star is the advice of its agent, in words that one can read. All that is said of one stands there, however much it is,
/// and what goes back is its name alone.
#[test]
fn a_choice_says_what_its_agent_would_take() {
    let mut s = answer(
        "```choice\ntitle Where?\n*Loft | Price: \u{20ac}320 | Seats: 40 | Light: until six\nBarn | Price: \u{20ac}180 | Seats: 60\nOne more offer first\n```\n",
    );
    s.run(300.0);
    let all = s.each(".part-pick");
    assert_eq!(all.len(), 3, "{}", s.text());
    assert!(all[0].contains("Loft") && all[0].contains("Recommended") && !all[0].contains('*'), "{all:?}");
    for word in ["\u{20ac}320", "40", "until six"] {
        assert!(all[0].contains(word), "{word}: {all:?}");
    }
    assert!(!all[1].contains("Recommended") && !all[2].contains("Recommended"), "{all:?}");
    s.press_with(s.all(".part-pick")[0], PointerButton::Primary);
    s.press("[data-does=send-picks]");
    // The first message of the talk can be in sight as well.
    s.until("it was said", |s| s.each(".row-mine .bubble").last().is_some_and(|it| it == "Loft"));
}

#[test]
fn an_answer_that_asks_twice_is_answered_once_and_an_old_one_shows_what_was_chosen() {
    let mut s = answer(&format!("{ROOM}\nAnd:\n\n{EXTRAS}"));
    s.run(300.0);
    let seen = |s: &mut Screen| {
        let all = s.all("[data-does=send-picks]");
        all.into_iter().filter(|it| s.rect(*it)[3] > 0.0).collect::<Vec<_>>()
    };
    let [send] = seen(&mut s)[..] else { panic!("one button for both") };
    s.press_with(s.all(".part-pick")[0], PointerButton::Primary);
    s.press_with(send, PointerButton::Primary);
    assert!(s.all(".row-mine").is_empty(), "the other one is open");
    s.press_with(s.all(".part-pick")[3], PointerButton::Primary);
    s.press_with(s.all(".part-pick")[5], PointerButton::Primary);
    s.press_with(send, PointerButton::Primary);
    let says = "Which room for the workshop? Harbour room\nWhat else? Lunch, for all, Whiteboard";
    s.until("both were said", |s| s.each(".row-mine").iter().any(|it| it.contains("Lunch, for all, Whiteboard")));
    // As another window finds it: nobody pressed there, and the words of the person say it.
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let mut s = answer("Good");
    hears(&mut s, [words(&format!("{ROOM}\nAnd:\n\n{EXTRAS}")), said(says), words("Booked.")]);
    assert_eq!(s.each(".part-pick.on b"), ["Harbour room", "Lunch, for all", "Whiteboard"]);
    assert!(seen(&mut s).is_empty());
}

const SEND: &str = "[data-does=send-picks]";
const ALL_THREE: [&str; 3] = [ROOM, PARTY, VISIT];

pub fn wrote(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

/// What stands there as chosen: names, the number, the hour. A slider that shows none says nothing.
fn chosen(s: &Screen) -> Vec<String> {
    let mut all = s.each(".part-pick.on b");
    all.extend(s.each(".part-asks:not(.says-nothing) .part-is"));
    all.extend(s.each(".part-hour.on"));
    all
}

fn pulls_to_the_end(s: &mut Screen) {
    let run = s.one(".part-run");
    let ([x, y, w, h], (from, _)) = (s.rect(run), s.middle(s.one(".part-knob")));
    s.pulls((from, y + h / 2.0), (x + w, y + h / 2.0));
}

/// It is where the hand is, what follows from it is reckoned, and the words that go back are the ones one sees.
#[test]
fn a_number_goes_along_with_its_knob_and_what_follows_from_it_too() {
    let mut s = answer(PARTY);
    s.run(300.0);
    assert_eq!(s.each(".part-is"), ["24guests"]);
    assert_eq!(s.each(".part-sum b"), ["€1,080", "€144", "€1,404"]);
    let [x, _, w, _] = s.rect(s.one(".part-slide"));
    s.window.ui.focus(s.one(".part-slide"));
    s.key(Key::Home, PLAIN);
    s.run(200.0);
    let at_start = s.rect(s.one(".part-is"));
    assert_eq!(s.each(".part-is"), ["10guests"]);
    assert!((at_start[0] - x).abs() < 1.0, "at the start it stands at the start: {at_start:?}");
    pulls_to_the_end(&mut s);
    s.run(200.0);
    let at_end = s.rect(s.one(".part-is"));
    assert_eq!(s.each(".part-is"), ["60guests"]);
    assert!((at_end[0] + at_end[2] - x - w).abs() < 1.0, "and at the end at the end: {at_end:?}");
    assert_eq!(s.each(".part-sum b"), ["€2,700", "€360", "€3,240"]);
    s.key(Key::Left, PLAIN);
    assert_eq!(s.each(".part-is"), ["58guests"], "a step as the agent named it");
    s.press(SEND);
    s.until("it was said", |s| s.each(".row-mine").iter().any(|it| it.contains("58 guests")));
}

/// A sum is plus, minus, times and divided. Whatever else it says, or a number that is none, and it stands there as its words.
#[test]
fn a_slider_that_cannot_be_reckoned_is_none() {
    let reads = |lines: &[&str]| super::slide::Slides::read(lines).is_some();
    assert!(reads(&["guests | 10 to 60 by 2 | 24", "Each | (120 + 18 * x) / x - -1 | €"]));
    assert!(reads(&["€ | 0.5 to 2 by 0.25"]));
    for sum in ["x ** 2", "exit(1)", "10 / (x - 12)", "(x", "x x", ""] {
        assert!(!reads(&["guests | 10 to 60 by 2", &format!("Each | {sum}")]), "{sum}");
    }
    for range in ["10 to 10", "60 to 10", "1 to 9 by 0", "1 to 9 by -1", "0 to 1e9", "ten to 20", "10"] {
        assert!(!reads(&[&format!("guests | {range}")]), "{range}");
    }
}

/// An answer stays in its talk: one that brings the window down does it again each time that session is opened. Whatever a
/// number, a date, a count or a length in it is, it stands there, if only as its words, and nobody waits for it.
#[test]
fn nothing_that_an_answer_says_brings_the_window_down_or_holds_it_up() {
    let fence = |lang: &str, text: &str| format!("```{lang}\n{text}\n```\n");
    let many = |one: &str, times: usize| vec![one; times].join(", ");
    let zigzag: Vec<_> = (0..4_000).map(|n| format!("[{},{}]", n % 2 * 4000, n)).collect();
    let dotted = format!(
        r#"{{"elements":[{{"type":"freedraw","x":0,"y":0,"strokeStyle":"dotted","points":[{}]}}]}}"#,
        zigzag.join(",")
    );
    let wrong = [
        // Days at the ends of what can be reckoned.
        ("the last day", fence("day", "+262142-12-31 | 9:00")),
        ("the first day", fence("day", "-262143-01-01 | 9:00")),
        ("a year of five digits", fence("day", "12027-01-05")),
        // Digits without an end, and numbers that are not exact any more.
        ("70,000 digits", fence("slider", &format!("x | 0 to 1 by 0.{}1", "0".repeat(70_000)))),
        ("seven digits", fence("slider", "x | 0 to 0.0000002 by 0.0000001")),
        ("too large", fence("slider", "x | 0 to 9000000000000000 by 1000000000000000")),
        ("a sum too large", fence("slider", "x | 1 to 9\nAll | x * 999999999999999 * 9")),
        ("nine sums", fence("slider", &format!("x | 0 to 1000{}", "\nAll | x * 2".repeat(9)))),
        // Lists without an end.
        ("many numbers", fence("numbers", &format!("Orders | 5 | {}", many("7", 100_000)))),
        ("many values", fence("mermaid", &format!("xychart\nbar [{}]", many("7", 100_000)))),
        ("many names", fence("mermaid", &format!("xychart\nx-axis [{}]\nbar [1]", many("a", 100_000)))),
        ("nearly nothing", fence("mermaid", "xychart\ny-axis \"a\" 0 --> 1e-320\nbar [1e-320]")),
    ];
    for (what, text) in &wrong {
        let mut s = answer("Good");
        let began = worked();
        says(&mut s, text);
        s.run(100.0);
        assert!(s.all(".part, .graph").is_empty(), "{what} is drawn");
        assert!(!s.says(".answer").is_empty(), "{what} has no words");
        let took = worked() - began;
        assert!(took < 5.0, "{what} takes {took} s of work");
    }
    for (what, text, is) in [
        ("the last four digits", fence("day", "9999-12-31\n0001-01-01"), ".part-day"),
        ("the ends of a number", fence("numbers", "Orders | 5 | 1e14, -1e14, 0"), ".part-number"),
        ("eight sums", fence("slider", &format!("x | 0 to 1000{}", "\nAll | x * 2".repeat(8))), ".part-sum"),
        ("a bar beside nothing", fence("mermaid", "xychart\nbar [0, 0, 0]"), ".graph-bar"),
        ("a pie of nothing", fence("mermaid", "pie\n\"a\" : 0"), ".graph-pie"),
        ("a line of dots", fence("excalidraw", &dotted), ".drawing"),
    ] {
        let mut s = answer("Good");
        // The first picture makes what draws all of them.
        s.image();
        let began = worked();
        says(&mut s, &text);
        s.run(200.0);
        s.image();
        assert!(!s.all(is).is_empty(), "{what} stands there");
        assert!(!s.text().contains("NaN"), "{what}");
        let took = worked() - began;
        assert!(took < 5.0, "{what} takes {took} s of work");
    }
}

/// The week reads as a week, only what is free is pressed, and the hours are those of the day one sees.
#[test]
fn a_day_and_its_hour_are_taken_from_what_is_free() {
    let mut s = answer(VISIT);
    s.run(300.0);
    let free = |s: &mut Screen| s.sees(".part-week:not([inert]) .part-day");
    assert_eq!(free(&mut s), ["Tue5", "Thu7", "Fri8"]);
    assert_eq!(s.sees(".part-week:not([inert]) .part-not-free"), ["Mon4", "Wed6", "Sat9", "Sun10"]);
    assert_eq!(s.each(".part-hours.is-open .part-hour"), ["9:00", "10:30", "14:00", "16:30"]);
    let (day, none) = (s.all(".part-day > span")[0], s.all(".part-not-free > span")[0]);
    assert_eq!(s.rect(day)[1], s.rect(none)[1], "all of them stand on one line");
    let high = s.rect(s.one(".part-days"));
    s.press_with(s.all(".part-hour")[1], PointerButton::Primary);
    s.press("[data-does=week-after]");
    s.run(300.0);
    assert_eq!(free(&mut s), ["Tue12", "Fri15"]);
    assert_eq!(s.each(".part-hours.is-open .part-hour"), ["10:00", "13:30"]);
    assert!(chosen(&s).is_empty(), "an hour nobody sees any more is not sent");
    assert_eq!(s.rect(s.one(".part-days")), high, "nothing below moves");
    s.press(SEND);
    assert!(s.all(".row-mine").is_empty());
    s.press_with(s.all(".part-hours.is-open .part-hour")[1], PointerButton::Primary);
    s.press(SEND);
    s.until("it was said", |s| s.each(".row-mine").iter().any(|it| it.contains("Tuesday 12 January, 13:30")));
}

/// Digits choose, arrows move, Enter sends, and the words in the box are still there.
#[test]
fn what_an_answer_asks_is_answered_by_key_and_the_box_keeps_its_words() {
    let by_key = |text: &str, first: &str, keys: &[Key], says: &str| {
        let mut s = answer(text);
        s.types("half a thought");
        s.run(300.0);
        s.window.ui.focus(s.all(first)[0]);
        for key in keys {
            s.key(*key, PLAIN);
            s.run(48.0);
        }
        s.until(says, |s| s.each(".row-mine").iter().any(|it| it.contains(says)));
        let thing = crate::talk::tests::thing(&s);
        assert_eq!(s.window.nova.desk.paper(thing).text, "half a thought");
    };
    by_key(ROOM, ".part-pick", &[Key::Char('1'), Key::Down, Key::Enter], "Loft");
    by_key(EXTRAS, ".part-pick", &[Key::Char('3'), Key::Char('1'), Key::Enter], "Lunch, for all, Whiteboard");
    by_key(PARTY, ".part-slide", &[Key::Right, Key::Right, Key::Enter], "28 guests");
    by_key(VISIT, ".part-day", &[Key::Right, Key::Down, Key::Char('2'), Key::Enter], "Thursday 7 January, 15:00");
}

/// A key of two digits is hard to write: the first nine have a number, and the others their first letters.
#[test]
fn of_more_than_nine_to_choose_from_the_others_are_chosen_by_letter() {
    let all = [
        "Aachen", "Berlin", "Bremen", "Cologne", "Dresden", "Essen", "Freiburg", "Goslar", "Hamburg", "Jena", "Kassel",
    ];
    let mut s = answer(&format!("```choice\ntitle Which town first?\n{}\n```\n", all.join("\n")));
    s.run(300.0);
    assert_eq!(s.each(".part-digit"), ["1", "2", "3", "4", "5", "6", "7", "8", "9"]);
    s.window.ui.focus(s.all(".part-pick")[0]);
    for (key, to) in [('k', "Kassel"), ('b', "Berlin"), ('b', "Bremen"), ('1', "Aachen")] {
        s.key(Key::Char(key), PLAIN);
        s.run(48.0);
        assert_eq!(chosen(&s), [to]);
    }
}

/// With the button of an answer there, the arrow of an empty box is not white too.
#[test]
fn one_button_is_white_at_a_time() {
    let mut s = answer(ROOM);
    s.run(300.0);
    let quiet = |s: &Screen| !s.all(".send.send-below").is_empty();
    assert!(quiet(&s));
    s.types("x");
    s.run(100.0);
    assert!(!quiet(&s), "what one writes is sent with it");
    hears(&mut s, [wrote(ROOM), said("The Loft, please"), wrote("Booked.")]);
    s.key(Key::Backspace, PLAIN);
    s.run(100.0);
    assert!(!quiet(&s), "it was answered");
}

/// Who wrote something else chose nothing: no tick, no number, no hour, and nothing to press.
#[test]
fn what_was_answered_in_other_words_shows_nothing_as_chosen() {
    for text in ALL_THREE {
        let mut s = answer("Good");
        hears(&mut s, [wrote(text), said("Neither, we moved it to spring"), wrote("Good.")]);
        s.run(300.0);
        assert!(chosen(&s).is_empty(), "{text}");
        assert_eq!(s.all(".part-asks.says-nothing").len(), 1, "no day looks as if it was taken: {text}");
        assert!(s.all(".part-asks button:not([disabled])").is_empty(), "{text}");
        let slides = s.all(".part-slide");
        if let [slider] = slides[..] {
            s.press_with(slider, PointerButton::Primary);
            assert!(chosen(&s).is_empty());
        }
    }
    let mut s = answer("Good");
    let says =
        "Which room for the workshop? Loft\nHow many are you? 30 guests\nWhen shall they come? Friday 15 January, 9:30";
    hears(&mut s, [wrote(&ALL_THREE.concat()), said(says), wrote("Good.")]);
    assert_eq!(chosen(&s), ["Loft", "30guests", "9:30"], "and what was chosen is there on every window");
    assert_eq!(s.sees(".part-week:not([inert]) .part-day.is-open"), ["Fri15"]);
}

/// Scrolled away and back, narrower, and while more of the answer comes: what was chosen and not sent is still chosen.
#[test]
fn what_is_chosen_and_not_sent_stays() {
    let mut s = answer("Good");
    let thing = crate::talk::tests::thing(&s);
    let (id, mut rev) = (nova_model::ItemId::new(), 60);
    let mut comes = |s: &mut Screen, text: &str, done: bool, more: usize| {
        rev += 1;
        let first = (id, Body::Words { text: text.into(), done });
        let rest = (0..more).map(|n| (nova_model::ItemId::new(), wrote(&format!("Line {n}\n\nand more."))));
        let items = std::iter::once(first).chain(rest).zip(1..);
        let items = items.map(|((id, body), n)| nova_model::Item {
            id,
            thing,
            n,
            rev,
            at: n as i64,
            run: None,
            stands: None,
            body,
        });
        let down = nova_model::Down::Items { thing, rev, items: items.collect(), older: Some(false), anew: true };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
        s.run(400.0);
    };
    s.window.ui.set_viewport(1440.0, 1400.0, 1.0);
    let two = [ROOM, PARTY].concat();
    comes(&mut s, &two, false, 0);
    s.press_with(s.all(".part-pick")[1], PointerButton::Primary);
    pulls_to_the_end(&mut s);
    comes(&mut s, &format!("{two}\nOne more thing.\n"), false, 0);
    assert_eq!(chosen(&s), ["Loft", "60guests"], "a new line came");
    let all = format!("{two}\nOne more thing.\n\n{VISIT}");
    comes(&mut s, &all, true, 0);
    assert_eq!(chosen(&s), ["Loft", "60guests"], "a new part came");
    s.press_with(s.all(".part-day")[1], PointerButton::Primary);
    s.press_with(s.all(".part-hours.is-open .part-hour")[1], PointerButton::Primary);
    let is = ["Loft", "60guests", "15:00"];
    assert_eq!(chosen(&s), is);
    s.window.ui.set_viewport(860.0, 700.0, 1.0);
    s.run(400.0);
    assert_eq!(chosen(&s), is, "narrower");
    comes(&mut s, &all, true, 60);
    let far = |s: &mut Screen, dy: f32| (0..60).for_each(|_| s.wheel(".talk-scroll", dy));
    far(&mut s, 900.0);
    assert!(s.all(".part-asks").is_empty(), "its row is gone");
    far(&mut s, -900.0);
    s.run(300.0);
    assert_eq!(chosen(&s), is, "and it is back");
    assert_eq!(s.sees(".part-week:not([inert]) .part-day.is-open"), ["Thu7"]);
}

/// `NOVA_PICTURES=<folder>`: one real one of each, beside each other.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_parts() {
    let all = [TRIP, MOVE, SHOP, WEEK].concat();
    let both = format!("{PARTY}\nAnd the day:\n\n{VISIT}");
    for (name, text) in [
        ("trip", TRIP),
        ("move", MOVE),
        ("shop", SHOP),
        ("room", ROOM),
        ("party", PARTY),
        ("visit", VISIT),
        ("both", &both),
        ("family", &all),
    ] {
        let mut s = answer(text);
        s.run(300.0);
        if name == "room" {
            s.press_with(s.all(".part-pick")[0], PointerButton::Primary);
            s.over_nothing();
        }
        if ["visit", "both"].contains(&name) {
            s.press_with(s.all(".part-hour")[1], PointerButton::Primary);
            s.over_nothing();
        }
        for frame in ["night", "ultra"] {
            if frame == "ultra" {
                assert!(s.window.nova.act(|d| d.set("frame", "ultra")));
            }
            let high = if ["family", "both"].contains(&name) { 1300.0 } else { 620.0 };
            s.shots(&format!("part-{name}-{frame}"), &[(860.0, high), (1440.0, high)], 500.0);
        }
    }
}

/// `NOVA_PICTURES=<folder>`: at an end, in the next week, and once it is answered.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_was_asked() {
    let both = format!("{PARTY}\n{VISIT}");
    let mut s = answer(&both);
    s.run(300.0);
    let slider = s.one(".part-slide");
    let [x, y, w, h] = s.rect(slider);
    s.pulls((x + 40.0, y + h - 11.0), (x + w, y + h - 11.0));
    s.press("[data-does=week-after]");
    s.press_with(s.all(".part-hours.is-open .part-hour")[0], PointerButton::Primary);
    s.over_nothing();
    s.shots("part-asked-end", &[(860.0, 900.0)], 500.0);
    for (name, says) in [
        ("sent", "How many are you? 60 guests\nWhen shall they come? Tuesday 12 January, 10:00"),
        ("other", "Neither, we moved it to spring"),
    ] {
        let words = |text: &str| Body::Words { text: text.into(), done: true };
        hears(&mut s, [words(&both), said(says), words("Good.")]);
        s.shots(&format!("part-asked-{name}"), &[(860.0, 1000.0)], 500.0);
    }
}

/// A picture of one colour, as a file.
fn dots(s: &Screen, name: &str, wide: u32, high: u32, is: [u8; 3]) -> String {
    let at = s.folder().join(name);
    let dot = stencil_ui::color::Rgba8([is[0], is[1], is[2], 255]);
    stencil_image::write_png(&at, wide, high, &vec![dot; (wide * high) as usize]).unwrap();
    at.to_string_lossy().into_owned()
}

/// Left of the line it is as it was, right of it as it is, and both lie on the same place.
#[test]
fn a_line_is_pulled_between_how_it_was_and_how_it_is() {
    let mut s = answer("Good");
    let (was, is) = (dots(&s, "was.png", 600, 300, [200, 0, 0]), dots(&s, "is.png", 600, 300, [0, 0, 200]));
    hears(&mut s, [wrote(&format!("```compare\ntitle Checkout\n{was} | Last week\n{is}\n```\n"))]);
    let both = s.one(".part-both");
    s.until("both are there", |s| {
        s.all(".part-shot").iter().all(|it| s.window.ui.painted::<crate::files::Stage>(*it).is_some())
    });
    s.run(200.0);
    let [x, y, w, h] = s.rect(both);
    assert_eq!((w, h), (600.0, 300.0), "never larger than it is");
    assert_eq!(s.each(".part-ends span"), ["Last week", "After"]);
    assert!(s.all(".part-ends span").into_iter().all(|it| s.rect(it)[1] >= y + h), "no name lies on a picture");
    let colour = |s: &mut Screen, part: f32| {
        let (image, scale) = (s.image(), s.window.ui.scale);
        let at = |v: f32| (v * scale) as usize;
        let [r, _, b, _] = image.pixels[at(y + h * 0.3) * image.width as usize + at(x + w * part)].0;
        if r > b { "was" } else { "is" }
    };
    assert_eq!([0.3, 0.7].map(|it| colour(&mut s, it)), ["was", "is"]);
    s.pulls((x + w / 2.0, y + 20.0), (x + w * 0.9, y + 20.0));
    assert_eq!([0.3, 0.7].map(|it| colour(&mut s, it)), ["was", "was"]);
    s.key(Key::Home, PLAIN);
    s.run(100.0);
    assert_eq!([0.3, 0.7].map(|it| colour(&mut s, it)), ["is", "is"], "by key too");
}

#[test]
fn a_row_of_pictures_opens_one_large_and_says_when_one_is_gone() {
    let mut s = answer("Good");
    let (one, two) = (dots(&s, "one.png", 400, 200, [9, 90, 9]), dots(&s, "two.png", 200, 400, [90, 9, 9]));
    hears(&mut s, [wrote(&format!("```pictures\n{one} | Night\n{two} | Day\nnever-made.png\n```\n"))]);
    s.until("two are there", |s| s.all(".part-open:not([disabled])").len() == 2);
    s.run(100.0);
    let all: Vec<_> = s.all(".part-open .part-shot").into_iter().map(|it| s.rect(it)).collect();
    assert_eq!((all[0][2], all[1][2]), (300.0, 75.0), "each in its own shape");
    assert!(all.iter().all(|it| it[3] == 150.0 && it[1] == all[0][1]), "in one row: {all:?}");
    assert_eq!(s.all(".part-shot.is-gone").len(), 1);
    s.press_with(s.all(".part-open")[0], PointerButton::Primary);
    s.until("it is open", |s| !s.all(".file-picture").is_empty());
    for wrong in ["```compare\none.png\n```\n", "```pictures\nhttps://example.com/x.png\n```\n"] {
        assert!(answer(wrong).all(".part-shot").is_empty(), "{wrong}");
    }
}

/// What stands there is with the graphics. Nova's own copy, for who goes to and fro, goes after a while, and then the file is
/// read again.
#[test]
fn a_picture_in_an_answer_stands_there_without_a_copy_of_it() {
    use super::pictures::copies;
    let mut s = Screen::new();
    let one = dots(&s, "one.png", 400, 200, [9, 90, 9]).replace('\\', "/");
    // Its engine has it too, for who comes back to it.
    s.say(&format!("say ```pictures\\n{one} | Night\\n```"));
    let there = |s: &Screen| s.all(".part-open:not([disabled])").len();
    s.until("it is there", |s| there(s) == 1);
    assert_eq!(copies(&s.window.nova), [[400, 200]]);
    s.jump(crate::lately::STAYS + 1.0);
    assert_eq!((there(&s), copies(&s.window.nova).len()), (1, 0));
    s.press("#new-tab");
    s.run(400.0);
    assert_eq!(there(&s), 0);
    s.press_with(s.all(".tab")[0], PointerButton::Primary);
    s.until("it was read again", |s| there(s) == 1 && copies(&s.window.nova).len() == 1);
}

/// After a day twenty of them, 11 MB, still lay in a window that nobody had touched for five minutes.
#[test]
fn the_copies_of_pictures_in_answers_are_gone_when_nobody_was_there_for_five_minutes() {
    use super::pictures::copies;
    let mut s = Screen::new();
    let one = dots(&s, "one.png", 400, 200, [9, 90, 9]).replace('\\', "/");
    s.say(&format!("say ```pictures\\n{one} | Night\\n```"));
    s.until("it is there", |s| s.all(".part-open:not([disabled])").len() == 1);
    s.press("#new-tab");
    s.run(400.0);
    s.jump(180.0);
    assert_eq!(copies(&s.window.nova).len(), 1, "somebody may come back");
    s.jump(120.0);
    assert_eq!(copies(&s.window.nova).len(), 0);
}

/// A window that is made small for the night gets no more pictures. Its clock stood with the last one, and all that was left
/// shortly before stayed until somebody looked.
#[test]
fn a_window_that_nobody_sees_lets_go_of_the_copies_too() {
    use super::pictures::copies;
    let mut s = Screen::new();
    let one = dots(&s, "one.png", 400, 200, [9, 90, 9]).replace('\\', "/");
    s.say(&format!("say ```pictures\\n{one} | Night\\n```"));
    s.until("it is there", |s| s.all(".part-open:not([disabled])").len() == 1);
    s.press("#new-tab");
    s.run(400.0);
    s.window.rate.covered = Some(|_| true);
    s.window.ui.set_occluded(true);
    (s.window.goes, s.window.looks) = (std::time::Duration::from_millis(50), false);
    s.frame();
    assert_eq!(copies(&s.window.nova).len(), 1, "somebody may come back");
    // The last picture was five minutes ago. From here on the kit only asks what is new when something wakes it.
    s.window.shown = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(300));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !copies(&s.window.nova).is_empty() {
        assert!(std::time::Instant::now() < end, "it stays until somebody looks");
        std::thread::sleep(std::time::Duration::from_millis(10));
        stencil_window::Doc::refresh(&mut s.window);
    }
}

/// The words of one that is named are others once the answer is whole, and what came behind it was cut where it stood before.
#[test]
fn what_stands_behind_a_picture_that_an_answer_names_stays_in_one_piece() {
    let mut s = Screen::new();
    let there = dots(&s, "one.png", 400, 200, [9, 90, 9]).replace('\\', "/");
    let parts: Vec<_> = (1..9).map(|n| format!("Part {n}. The till takes the order once now.")).collect();
    for (name, says) in [(&*there, "The window"), ("nowhere.png", "Can't find The window")] {
        s.press("#new-tab");
        s.say(&format!("say Here it is.\\n\\n![The window]({name})\\n\\n{}", parts.join("\\n\\n")));
        s.until("its end", |s| s.all(".answer.live").is_empty() && s.says(".answer").contains("Part 8"));
        s.run(600.0);
        let all = s.each(".answer p");
        assert!(all[1].contains(says), "{all:?}");
        assert_eq!(all[2..], parts);
    }
}

/// One of a whole screen took forty times as much memory in a row as one sees of it, here and at the graphics card.
#[test]
fn a_picture_in_an_answer_has_as_many_dots_as_its_place() {
    let mut s = answer("Good");
    let [one, two] = ["one.png", "two.png"].map(|it| dots(&s, it, 1_920, 1_200, [9, 90, 9]));
    hears(
        &mut s,
        [wrote(&format!("```pictures\n{one} | Night\n```\n\n```compare\n{one} | Before\n{two} | After\n```\n"))],
    );
    let all =
        |s: &Screen| s.all(".part-shot").iter().all(|it| s.window.ui.painted::<crate::files::Stage>(*it).is_some());
    s.until("all are there", |s| s.all(".part-shot").len() == 3 && all(s));
    s.run(100.0);
    let mut kept = super::pictures::copies(&s.window.nova);
    kept.sort_unstable();
    assert_eq!(kept, [[480, 300], [1_600, 1_000], [1_600, 1_000]]);
    let place = s.rect(s.one(".part-open .part-shot"));
    assert_eq!(place[2..], [240.0, 150.0], "each of its dots is one of a fine screen");
}

/// Agents keep theirs in temporary folders. Another computer is not even asked, also where a link of this one leads to it.
#[test]
fn a_picture_in_an_answer_comes_from_anywhere_on_this_computer_and_from_no_other() {
    let mut s = answer("Good");
    let work = crate::files::works_in(&s.window.nova, s.window.nova.here().unwrap()).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let there = dots(&s, "there.png", 400, 200, [9, 90, 9]);
    std::fs::copy(&there, work.join("one.png")).unwrap();
    std::fs::copy(&there, elsewhere.path().join("two.png")).unwrap();
    let two = elsewhere.path().join("two.png").display().to_string();
    // The file is there however this is written, so only the way that it is written can be the reason.
    let far = if cfg!(windows) { "//nobody.invalid/there".to_owned() } else { format!("/{there}") };
    let mut names = vec!["one.png".to_owned(), two, far.clone()];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(far, work.join("far.png")).unwrap();
        names.push("far.png".into());
    }
    hears(&mut s, [wrote(&format!("```pictures\n{}\n```\n", names.join("\n")))]);
    s.until("both are there", |s| s.all(".part-open:not([disabled])").len() == 2);
    s.run(300.0);
    assert_eq!((s.all(".part-open").len(), s.all(".part-shot.is-gone").len()), (names.len(), names.len() - 2));
}

/// `NOVA_PICTURES=<folder>`: two real ones, of this window itself.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_pictures() {
    let mut s = answer(MOVE);
    s.run(300.0);
    let files: Vec<_> = [("night", 1200.0), ("ultra", 1200.0), ("narrow", 700.0)]
        .into_iter()
        .map(|(frame, wide)| {
            if frame == "ultra" {
                assert!(s.window.nova.act(|d| d.set("frame", "ultra")));
            }
            s.window.ui.set_viewport(wide, 700.0, 1.0);
            s.run(500.0);
            let at = s.folder().join(format!("{frame}.png"));
            s.picture(&at);
            at.to_string_lossy().into_owned()
        })
        .collect();
    let [night, black, narrow] = &files[..] else { panic!("three") };
    let text = format!(
        "The frame is darker now, and nothing else moved:\n\n```compare\ntitle The window\n{night} | Night\n{black} | Black\n```\n\nAll three:\n\n```pictures\n{night} | Night, 1200\n{black} | Black, 1200\n{narrow} | Narrow\n```\n"
    );
    hears(&mut s, [wrote(&text)]);
    s.until("they are there", |s| s.all(".part-open:not([disabled])").len() == 3);
    for (frame, on) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| d.set("frame", on));
        s.shots(&format!("part-pictures-{frame}"), &[(860.0, 1000.0), (1440.0, 1000.0)], 500.0);
    }
}

const ORDER: &str = include_str!("order.excalidraw");

// A figure gets its display list on a worker after its first paint. A nonempty layout
// box and accessible label alone also pass when the drawing is entirely blank.
fn painted_order(s: &mut Screen, selector: &str) {
    painted(s, selector, |px| px[0].abs_diff(px[2]) > 32);
}

fn painted(s: &mut Screen, selector: &str, so: fn(&[u8; 4]) -> bool) {
    let node = s.one(selector);
    for _ in 0..20 {
        let image = s.image();
        let [x, y, w, h] = s.rect(node).map(|n| (n * s.window.ui.scale).round() as usize);
        let pixels =
            image.pixels.chunks(image.width as usize).skip(y).take(h).flat_map(|line| line.iter().skip(x).take(w));
        if pixels.filter(|px| so(&px.0)).count() > 100 {
            return;
        }
        s.run(80.0);
    }
    panic!("no such shapes painted in {selector}");
}

#[test]
fn excalidraw_keeps_the_scene_and_its_tools_in_the_answer() {
    let mut s = answer(&format!("Where an order goes\n\n```excalidraw\n{ORDER}```\n\nOnly paid orders ship."));
    s.run(300.0);
    let svg = s.one(".answer .drawing .mfig-body > svg");
    let body = s.one(".answer .drawing .mfig-body");
    let name = s.window.ui.attr(body, "aria-label").unwrap().text().unwrap().into_owned();
    assert!(name.contains("Checkout") && name.contains("No & retry") && !name.contains("Old plan"), "{name}");
    let [left, _, width, _] = s.rect(s.one(".answer"));
    let [x, _, w, h] = s.rect(svg);
    assert!(h > 100.0 && w > h && (x + w / 2.0 - left - width / 2.0).abs() < 2.0, "{x} {w} {h} in {left} {width}");
    s.over(svg);
    s.run(300.0);
    painted_order(&mut s, ".answer .drawing .mfig-body > svg");
    s.shot("excalidraw-order");
    s.press(".drawing .mfig-copy");
    assert_eq!(s.clipboard().as_deref(), Some(ORDER.trim_end()));
    s.press(".drawing .mfig-source");
    assert_eq!(s.says(".drawing .mfig-src"), ORDER.trim_end());
    s.press(".drawing .mfig-source");
    s.press(".drawing .mfig-open");
    s.until("the whole scene", |s| !s.all(".seen-large .drawing .mfig-body > svg").is_empty());
    s.run(300.0);
    painted_order(&mut s, ".seen-large .drawing .mfig-body > svg");
    s.shot("excalidraw-large");
    let size = |s: &mut Screen| s.rect(s.one(".seen-large .drawing .mfig-body > svg"))[2];
    let fit = size(&mut s);
    s.press(".canvas-in");
    assert_eq!(s.says(".canvas-fit"), "125%");
    assert!(size(&mut s) > fit * 1.2);
    s.press(".canvas-out");
    assert_eq!(s.says(".canvas-fit"), "100%");
    s.press(".canvas-in");
    s.press(".canvas-fit");
    assert!((size(&mut s) - fit).abs() < 1.0);
    // The large drawing keeps the shape of its labels even as the window changes.
    let large = s.one(".seen-large .drawing .mfig-body > svg");
    for (width, height) in [(1440.0, 900.0), (1440.0, 360.0), (530.0, 720.0)] {
        s.window.ui.set_viewport(width, height, 1.0);
        s.run(300.0);
        let [x, y, wide, high] = s.rect(large);
        assert!(wide > 100.0 && (high - wide * h / w).abs() < 2.0, "{wide} by {high} vs {w} by {h}");
        assert!((x * 2.0 + wide - width).abs() < 3.0 && (y * 2.0 + high - height).abs() < 3.0);
        assert!(x >= 46.0 && y >= 30.0, "{x}, {y}");
    }
}

#[test]
fn canvas_marks_can_be_copied_and_undone_without_editing_the_answer() {
    use stencil_ui::{InputEvent, Pointer};
    let mut s = answer(&format!("\x60\x60\x60canvas\n{ORDER}\x60\x60\x60"));
    let figure = s.one(".answer .drawing .mfig-body");
    s.over(figure);
    s.run(300.0);
    s.press(".drawing .mfig-open");
    s.run(300.0);
    painted_order(&mut s, ".seen-large .drawing .mfig-body > svg");
    s.one(".seen-large .canvas-ink");
    s.press(".canvas-in");
    let pen = s.one(".canvas-pen");
    let (x, y) = s.middle(pen);
    let hit = s.window.ui.hit_test(x, y).unwrap();
    assert_eq!(
        s.window.ui.closest(hit, ".canvas-pen"),
        Some(pen),
        "pencil at {x} {y} hit {hit:?} in {:?}",
        s.window.ui.attr(hit, "class")
    );
    s.press(".canvas-pen");
    s.one(".canvas-pen[aria-pressed=true]");
    let [left, top, width, height] = s.rect(s.one(".seen-large .drawing .mfig-body > svg"));
    let point = |a: f32, b: f32| (left + width * a, top + height * b);
    let (x, y) = point(0.26, 0.43);
    let (pointer, button, mods) = (Pointer::default(), PointerButton::Primary, Modifiers::default());
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, pointer, button, clicks: 1, mods });
    for (a, b) in [(0.30, 0.55), (0.36, 0.57), (0.42, 0.43)] {
        let (x, y) = point(a, b);
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.frame();
    }
    let (x, y) = point(0.42, 0.43);
    s.does(InputEvent::PointerUp { x, y, pointer, button, mods });
    s.run(100.0);
    s.press(".canvas-fit");
    s.run(200.0);
    let original_rect = s.rect(s.one(".seen-large .drawing .mfig-body > svg"));
    let overlay_rect = s.rect(s.one(".canvas-ink > svg"));
    for (a, b) in original_rect.iter().zip(overlay_rect) {
        assert!((a - b).abs() < 1.0, "paper {original_rect:?}, ink {overlay_rect:?}");
    }
    s.one(".canvas-ink path");
    let [x, y, w, h] = original_rect;
    let scale = s.window.ui.scale;
    let image = s.image();
    // The stroke crosses this point. A zero-sized overlay still exports valid JSON.
    let (a, b) = (((x + w * 0.36) * scale) as usize, ((y + h * 0.57) * scale) as usize);
    let hits = image
        .pixels
        .chunks(image.width as usize)
        .skip(b.saturating_sub(5))
        .take(11)
        .flat_map(|line| line.iter().skip(a.saturating_sub(5)).take(11))
        .filter(|pixel| {
            let [r, g, b, _] = pixel.0;
            r > 224 && g > 174 && b < 165
        })
        .count();
    assert!(hits > 3, "no amber ink after changing zoom at ({a},{b})");
    s.shot("canvas-ink");
    s.press(".canvas-copy");
    let original: serde_json::Value = serde_json::from_str(ORDER).unwrap();
    let source = s.clipboard().unwrap();
    let edited: serde_json::Value = serde_json::from_str(&source).unwrap();
    let all = edited["elements"].as_array().unwrap();
    assert_eq!(all.len(), original["elements"].as_array().unwrap().len() + 1);
    let stroke = all.last().unwrap();
    assert_eq!(stroke["type"], "freedraw");
    assert!(stroke["points"].as_array().unwrap().len() >= 4);
    s.press(".canvas-undo");
    s.press(".canvas-copy");
    assert_eq!(s.clipboard().as_deref(), Some(ORDER.trim_end()));
    s.press(".large-shut");
    s.run(400.0);
    s.over(figure);
    s.run(300.0);
    s.press(".drawing .mfig-copy");
    assert_eq!(s.clipboard().as_deref(), Some(ORDER.trim_end()));
    let again = answer(&format!("\x60\x60\x60canvas\n{source}\n\x60\x60\x60"));
    again.one(".answer .drawing .mfig-body > svg");
}

/// Opens the drawing of an answer large.
fn large(s: &mut Screen) {
    let figure = s.one(".answer .drawing .mfig-body");
    s.over(figure);
    s.run(300.0);
    s.press(".drawing .mfig-open");
    // It is painted beside the window, and is there a few pictures later.
    for _ in 0..8 {
        s.image();
        s.run(80.0);
    }
}

/// One stroke of so many small moves, from the left to the right of the drawing.
fn stroke(s: &mut Screen, high: f32, moves: usize) {
    use stencil_ui::{InputEvent, Pointer};
    let [left, top, width, height] = s.rect(s.one(".seen-large .drawing .mfig-body > svg"));
    let at = |n: usize| {
        let part = n as f32 / moves as f32;
        (left + width * (0.1 + 0.8 * part), top + height * (high + 0.1 * (part * 40.0).sin()))
    };
    let (pointer, button, mods) = (Pointer::default(), PointerButton::Primary, Modifiers::default());
    let (x, y) = at(0);
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, pointer, button, clicks: 1, mods });
    for n in 1..=moves {
        let (x, y) = at(n);
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
    }
    let (x, y) = at(moves);
    s.does(InputEvent::PointerUp { x, y, pointer, button, mods });
    s.run(100.0);
}

/// Escape closed the view, and minutes of marks were gone.
#[test]
fn escape_puts_the_pencil_down_first_and_marks_are_there_when_it_opens_again() {
    let mut s = answer(&format!("\x60\x60\x60canvas\n{ORDER}\x60\x60\x60"));
    large(&mut s);
    s.press(".canvas-pen");
    stroke(&mut s, 0.3, 20);
    stroke(&mut s, 0.6, 20);
    s.press(".canvas-copy");
    let copied = s.clipboard().unwrap();
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.one(".seen-large .canvas-pen[aria-pressed=false]");
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    assert!(s.all(".seen-large").is_empty(), "the second one closes it");
    large(&mut s);
    assert!(!s.all(".canvas-ink path").is_empty(), "the marks are there again");
    s.shot("canvas-ink-again");
    s.press(".canvas-copy");
    assert_eq!(s.clipboard().unwrap(), copied, "each as it was");
    s.key(Key::Char('z'), Modifiers { primary: true, ..Modifiers::default() });
    s.press(".canvas-undo");
    s.press(".canvas-copy");
    assert_eq!(s.clipboard().as_deref(), Some(ORDER.trim_end()), "one with the keys, one with the button");
    s.press(".large-shut");
    s.run(400.0);
    large(&mut s);
    assert!(s.all(".canvas-ink path").is_empty(), "what was taken back stays away");
}

/// Each move set the whole line anew, so its cost grew with its length.
#[test]
fn a_long_stroke_is_one_stroke_and_no_move_draws_all_of_it_again() {
    let mut s = answer(&format!("\x60\x60\x60canvas\n{ORDER}\x60\x60\x60"));
    large(&mut s);
    s.press(".canvas-pen");
    stroke(&mut s, 0.4, 1_500);
    let most = s
        .all(".canvas-ink path")
        .into_iter()
        .map(|it| s.window.ui.attr(it, "d").unwrap().text().unwrap().len())
        .max()
        .unwrap();
    assert!(most < 5_000, "a move draws {most} letters of it");
    s.press(".canvas-copy");
    let scene: serde_json::Value = serde_json::from_str(&s.clipboard().unwrap()).unwrap();
    let drawn: Vec<_> = scene["elements"].as_array().unwrap().iter().filter(|it| it["type"] == "freedraw").collect();
    // The drawing itself has one, and ours comes after it.
    assert!(drawn.len() == 2 && drawn[1]["points"].as_array().unwrap().len() > 1_000);
    s.shot("canvas-long-stroke");
    s.press(".canvas-undo");
    assert!(s.all(".canvas-ink path").is_empty(), "and it is taken back as one");
}

/// Two fingers that bring a drawing nearer go on to do that until they are lifted. What they threw moves nothing.
#[test]
fn two_fingers_do_one_thing_until_they_are_lifted() {
    use stencil_ui::{InputEvent, ScrollPhase as P};
    let mut s = answer(&format!("\x60\x60\x60canvas\n{ORDER}\x60\x60\x60"));
    large(&mut s);
    let svg = s.one(".seen-large .drawing .mfig-body > svg");
    let room = s.one(".large-room");
    let (x, y) = s.middle(room);
    let mut send = |s: &mut Screen, dy: f32, phase: P, momentum: P| {
        s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum, mods: Modifiers::default() });
        s.frame();
        s.rect(svg)
    };
    let whole = s.rect(svg);
    let mut was = send(&mut s, -10.0, P::Began, P::None)[2];
    assert!(was > whole[2]);
    for n in 0..8 {
        let now = send(&mut s, -10.0, P::Changed, P::None)[2];
        assert!(now > was * 1.03, "move {n}: {was} to {now}");
        was = now;
    }
    send(&mut s, 0.0, P::Ended, P::None);
    assert_eq!(send(&mut s, -40.0, P::None, P::Began)[2], was, "nothing goes on by itself");
    send(&mut s, 0.0, P::None, P::Ended);
    let stood = s.rect(svg);
    send(&mut s, 20.0, P::Began, P::None);
    let now = send(&mut s, 20.0, P::Changed, P::None);
    assert!((now[2] - was).abs() < 0.5 && now[1] < stood[1] - 30.0, "the next time they pull it: {stood:?} to {now:?}");
}

/// Nothing stood there for as long as it was written, and then all of it at once. Code in such a fence is code from the start.
#[test]
fn a_drawing_has_a_place_while_it_is_written() {
    let mut s = Screen::new();
    s.say("say So:\\n\\n```excalidraw\\n{\"elements\": [{\"type\": \"rectangle\",\nhold");
    s.until("its first words", |s| s.says(".answer").contains("So:"));
    s.run(300.0);
    let place = s.one(".answer .drawing");
    assert_eq!(s.rect(place)[3], 120.0);
    assert!(!s.says(".answer").contains("elements"), "nobody reads that: {}", s.says(".answer"));
    s.shot("drawing-comes");
    let mut s = Screen::new();
    s.say("say So:\\n\\n```canvas\\nconst page = document.body;\\nlet all = 1;\\n\nhold");
    s.until("its code", |s| s.says(".answer").contains("document.body"));
}

#[test]
fn canvas_and_mermaid_share_an_answer() {
    let mut s = answer(&format!("```canvas\n{ORDER}```\n\n{WEEK}"));
    s.window.ui.set_viewport(480.0, 840.0, 1.0);
    s.run(400.0);
    s.one(".answer .graph");
    let [x, _, w, _] = s.rect(s.one(".answer .drawing .mfig-head"));
    let [left, _, width, _] = s.rect(s.one(".answer .drawing"));
    assert!(w > 0.0 && x >= left - 1.0 && x + w <= left + width + 1.0);
    painted_order(&mut s, ".answer .drawing .mfig-body > svg");
    s.shot("canvas-narrow");
}

#[test]
fn malformed_external_and_oversize_drawings_stay_code() {
    let rect = r#"{"type":"rectangle","x":0,"y":0,"width":40,"height":30}"#;
    let many = vec![rect; 257].join(",");
    let points = vec!["[1,2]"; 4097].join(",");
    for bad in [
        "{".to_owned(),
        r#"{"elements":[{"type":"image","x":0,"y":0,"fileId":"remote"}]}"#.into(),
        r#"{"elements":[{"type":"text","x":1e80,"y":0,"text":"Lost"}]}"#.into(),
        format!(r#"{{"elements":[{many}]}}"#),
        format!(r#"{{"elements":[{{"type":"freedraw","x":0,"y":0,"points":[{points}]}}]}}"#),
        format!(r#"{{"elements":[{rect}],"padding":"{}"}}"#, "a".repeat(131_072)),
    ] {
        let s = answer(&format!("```canvas\n{bad}\n```\n"));
        assert!(s.all(".answer .drawing").is_empty());
        assert!(s.says(".answer .code pre").contains(&bad[..bad.len().min(40)]));
    }
}

#[test]
fn drawing_labels_are_literal_next_to_a_mermaid_flowchart() {
    let label = r#"</text><image href="file:///missing"/><script>hello</script>"#;
    let scene = serde_json::json!({"elements":[
        {"type":"text","x":0,"y":0,"text":label,"strokeColor":"url(file:///missing)"}
    ]});
    let mut s = answer(&format!("```canvas\n{scene}\n```\n\n```mermaid\nflowchart LR\nA[Cart] --> B[Order]\n```"));
    s.until("both figures", |s| s.all(".answer .mfig-body > svg").len() == 2);
    let body = s.one(".drawing .mfig-body");
    let name = s.window.ui.attr(body, "aria-label").unwrap().text().unwrap();
    assert!(name.contains(label), "{name}");
    assert!(s.all(".drawing :is(image, script, a)").is_empty());
}

/// Reading an outline of an emoji, which has none, copied the whole font of 192 MB and kept it. Words of a
/// drawing asked for one.
#[cfg(target_os = "macos")]
#[test]
fn an_emoji_in_a_drawing_does_not_bring_all_of_its_font() {
    fn holds() -> u64 {
        let mut it: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
        // SAFETY: this program, and as much room as that kind of answer needs.
        let said = unsafe { libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V2, (&raw mut it).cast()) };
        assert_eq!(said, 0);
        it.ri_phys_footprint / 1_000_000
    }
    let drawing = |words: &str| format!("```mermaid\nflowchart LR\n  A[{words}] --> B[Ship]\n```");
    let shows = |words: &str| {
        let mut s = answer(&drawing(words));
        s.until("the figure", |s| !s.all(".answer .mfig-body > svg").is_empty());
        // The first picture asks for it, and it is made beside the window, in real time.
        s.image();
        s.live(600.0, |_, _| ());
        s.shot("emoji-in-a-drawing");
        painted(&mut s, ".answer .mfig-body > svg", |px| px[1] > 60);
    };
    shows("Done");
    let before = holds();
    shows("\u{2705} \u{1f600} Done \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}");
    let more = holds().saturating_sub(before);
    assert!(more < 100, "{more} MB for three emoji");
}

/// The table, the cards and the chart of `show`, and those that an agent puts into a page, have their measures from one file.
#[test]
fn what_show_draws_has_the_measures_of_the_kit_of_pages() {
    let measures = include_str!("../../../crates/nova-pages/src/kit/measures.css");
    let kit = include_str!("../../../crates/nova-pages/src/kit/kit.css");
    let own = concat!(include_str!("shown.css"), include_str!("../talk/talk.css"));
    for name in
        ["part-pad", "part-gap", "part-under", "part-corner", "field-high", "bar-wide", "bar-corner", "curve", "cell"]
    {
        let uses = format!("var(--{name})");
        assert!(measures.contains(&format!("--{name}: ")), "{name}");
        assert!(kit.contains(&uses) && own.contains(&uses), "{name} is not of both");
    }
    let is = |name: &str| -> f32 {
        let (_, rest) = measures.split_once(&format!("--{name}: ")).unwrap();
        rest.split("px").next().unwrap().parse().unwrap()
    };
    let mut s = answer(
        ":::cards\n:::card One\n- **Cost** 12\n:::\n:::card Two\n- **Cost** 14\n:::\n:::\n\n```mermaid\nxychart-beta\ntitle \"Orders\"\nx-axis [\"Mon\", \"Tue\"]\ny-axis \"Orders\"\nbar [214, 198]\n```\n",
    );
    s.run(300.0);
    let cards = s.all(".md-card");
    let [one, two] = [s.rect(cards[0]), s.rect(cards[1])];
    assert_eq!(two[0] - one[0] - one[2], is("part-gap"), "{one:?} {two:?}");
    let head = s.rect(s.all(".md-card-head")[0]);
    assert_eq!(head[1] - one[1], is("part-pad"));
    assert_eq!(s.rect(s.one(".graph-field"))[3], is("field-high"));
    assert!(s.rect(s.all(".graph-bar")[0])[2] <= is("bar-wide"));
}

/// The tool writes a bar within a name so, and an agent may give a step more than one word beside it.
#[test]
fn a_bar_within_a_name_is_a_bar_in_numbers_and_steps_too() {
    let mut s = answer(
        "```numbers\nOrders \\| all | 14 | The day before: 11 | 9, 12, 11, 14\n```\n\n```steps\ndone Photos \\| all | 3.1 GB | 212 files\nnext It opens\n```\n",
    );
    s.run(200.0);
    let said = s.window.ui.text_content(s.one(".row-answer"));
    assert!(said.contains("Orders | all") && said.contains("Photos | all"), "{said}");
    assert!(said.contains("3.1 GB, 212 files") && !said.contains('\\'), "{said}");
}

/// Prose columns keep the kit's record layout, including the guess in a detail cell.
#[test]
fn table_prose_records_keep_advice_without_grid_tracks() {
    let long = "A sentence with enough words to be read as a detail. ".repeat(5);
    let text = format!(
        "| Name | Reason | Detail |\n|---|---|---|\n| Alpha | * {long} | {long} |\n| Beta | short | short |\n| Gamma | short | short |\n"
    );
    let mut s = answer(&text);
    s.run(200.0);
    assert_eq!(s.all(".answer .md-recs").len(), 1);
    assert_eq!(s.all(".answer dd.advice > em").len(), 1);
    assert!(s.all(".answer .tbl.even").is_empty(), "records own their column sizes");
    assert!(s.says(".answer dd.advice").contains(long.trim()));
    s.in_all_looks("table-prose-advice");
}

/// Sorting stays available in the stacked view, and labels stay with their cells.
#[test]
fn table_sort_survives_stacking_and_return_to_wide() {
    let name = "unbrokenname".repeat(8);
    let text = format!(
        "| Name | Detail | Count |\n|---|---|---|\n| C | {name} | 2 |\n| A | {name} | 3 |\n| B | {name} | 1 |\n"
    );
    let mut s = answer(&text);
    let table = s.one(".answer .tbl");
    let resize = |s: &mut Screen, width: usize| {
        s.window.ui.style(table).set(Property::Width, width as f32).set(Property::MaxWidth, width as f32);
        s.run(300.0);
    };
    resize(&mut s, 700);
    assert!(s.window.ui.has_class(table, "broad"));
    assert!(s.window.ui.max_scroll(table).x > 0.5, "the real wide columns scroll");
    let head = s.all(".answer th")[2];
    s.window.ui.focus(head);
    s.key(Key::Enter, PLAIN);
    assert_eq!(first(&s), ["A", "C", "B"]);
    resize(&mut s, 480);
    assert!(s.window.ui.has_class(table, "stacks"));
    assert!(!s.window.ui.has_class(table, "broad"));
    assert!(s.rect(head)[3] > 0.0, "the sort header is visible and usable");
    for cell in s.all(".answer td[data-head]") {
        assert!(s.window.ui.attr(cell, "data-head").unwrap().text().is_some_and(|it| it == "Detail" || it == "Count"));
    }
    assert_eq!(s.all(".answer td[data-head]").len(), 6);
    let row = s.one(".answer tbody tr:first-child");
    assert!(s.rect(row)[2] <= 481.0, "stacked rows fit their container");
    s.shot("table-sort-narrow");
    s.press_with(head, PointerButton::Primary);
    assert_eq!(first(&s), ["B", "C", "A"]);
    assert_eq!(s.window.ui.attr(head, "aria-sort").unwrap().text().unwrap(), "ascending");
    resize(&mut s, 700);
    assert!(s.window.ui.has_class(table, "broad"));
    assert_eq!(first(&s), ["B", "C", "A"]);
    s.shot("table-sort-wide");
}

#[test]
fn table_advice_survives_copy_markers_and_another_pass() {
    let mut s = answer("Advice:\n\n| Name | Begin |\n|---|---|\n| Jam | * Today |\n");
    assert_eq!(s.all(".answer td.advice").len(), 1);
    super::parts_cells(&mut s.window.ui);
    assert_eq!(s.all(".answer td.advice > .cell-parts").len(), 1);
    let root = s.window.ui.root();
    super::tables(&mut s.window.ui, root);
    assert_eq!(s.all(".answer td.advice > em").len(), 1);
}

#[test]
fn table_stacked_headers_copy_as_one_row() {
    let long = "unbrokenname".repeat(8);
    let mut s = answer(&format!("Copy:\n\n| Name | Detail | Count |\n|---|---|---|\n| Jam | {long} | 3 |\n"));
    let table = s.one(".answer .tbl");
    s.window.ui.style(table).set(Property::Width, 480.0).set(Property::MaxWidth, 480.0);
    s.run(300.0);
    assert!(s.window.ui.has_class(table, "stacks"));
    s.press(".answer p");
    let copied = s.copies_all();
    assert!(copied.contains("Name\tDetail\tCount\n"), "{copied:?}");
}
