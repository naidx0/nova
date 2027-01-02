//! The Library as cards: only those in sight are made, the keys walk in two directions, and thousands of them scroll.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use nova_desk::View;
use nova_model::{
    Down, Got, HostId, ItemId, LIBRARY, Made, Ms, No, NoCode, PROTOCOL, Piece, PieceId, Row, StartId, ThingId, files,
};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, PointerButton, ScrollPhase};

use crate::tests::{BUILT, Screen};

mod stacks;

thread_local! {
    /// Every card that asked for what is in it.
    pub static PICTURED: std::cell::RefCell<HashSet<String>> = Default::default();
}

/// So many things of one session, the newest first. Of their files a few lie there, each many times.
fn things(s: &mut Screen, many: usize) -> Vec<Piece> {
    let folder = s.folder().join("made");
    std::fs::create_dir_all(&folder).unwrap();
    let drawn = |n: usize| {
        let colour = ["#38506e", "#5a7a5e", "#8a5a4e", "#6e5a8a"][n % 4];
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='880' height='560'><rect width='880' height='560' fill='{colour}'/><circle cx='{}' cy='280' r='120' fill='#d9b36c'/></svg>",
            100 + n * 12 % 700
        )
    };
    let from = crate::nova::now();
    let thing = s.window.nova.here().unwrap();
    (0..many)
        .map(|n| {
            let (name, words) = match n % 3 {
                0 => (
                    format!("sheet {n}.md"),
                    format!("# Sheet {n}\n\nGreen tea sells best, and **{n}** cups were sold.\n\n- One\n- Two\n"),
                ),
                1 => (format!("front {n}.svg"), drawn(n)),
                _ => (format!("prices {n}.csv"), format!("Tea,Cup,Pot\nGreen,38,{n}\nBlack,34,105\nMint,30,96\n")),
            };
            let path = folder.join(&name);
            std::fs::write(&path, words).unwrap();
            Piece {
                id: PieceId::new(),
                at: from - n as Ms * 60_000,
                thing,
                item: ItemId::new(),
                from: "Shop".into(),
                is: Made::File(files::file_url(&path.to_string_lossy())),
                name,
                line: String::new(),
                topics: vec![],
                project: None,
                wish: None,
                outside: None,
                own: false,
                better: false,
                before: vec![],
                on: None,
                changed: 0,
                gone: false,
            }
        })
        .collect()
}

/// A paper with these lines on one page.
fn paper(lines: &[&str]) -> Vec<u8> {
    let mut text = String::from("BT /F1 26 Tf 60 760 Td 0 -8 Td ");
    for (n, line) in lines.iter().enumerate() {
        text += &format!("({line}) Tj {} 0 -30 Td ", if n == 0 { "/F1 15 Tf" } else { "" });
    }
    text += "ET";
    let parts = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let (mut out, mut at) = (String::from("%PDF-1.4\n"), vec![]);
    for (n, part) in parts.iter().enumerate() {
        at.push(out.len());
        out += &format!("{} 0 obj\n{part}\nendobj\n", n + 1);
    }
    let from = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", parts.len() + 1);
    at.iter().for_each(|it| out += &format!("{it:010} 00000 n \n"));
    out += &format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{from}\n%%EOF", parts.len() + 1);
    out.into_bytes()
}

/// What a shop has of its agents: some of each kind, over a few days, and in four projects.
fn shop() -> (Screen, Vec<Piece>) {
    use nova_model::{Workspace, WorkspaceId};
    let (mut s, sold) = talk();
    s.window.nova.act(|d| d.rename(sold, "What sold"));
    let projects: Vec<_> = ["Tea shop", "The till", "Trip to Oslo", "New website"]
        .map(|name| Workspace { rev: 1, ..Workspace::new(WorkspaceId::new(), name.into(), None, 1) })
        .into();
    let plan = crate::canvas::file_of(
        &mut s.window.ui,
        serde_json::json!([
            {"add": "box", "id": "order", "at": [0, 0], "words": "Order", "color": "blue", "fill": "thin"},
            {"add": "box", "id": "till", "at": [300, 0], "words": "Till", "color": "green", "fill": "thin"},
            {"add": "database", "id": "stock", "at": [600, 0], "words": "Stock"},
            {"add": "note", "id": "tea", "at": [310, 190], "words": "Ask before a tea runs out"},
            {"add": "arrow", "from": "order", "to": "till", "words": "paid"},
            {"add": "arrow", "from": "till", "to": "stock"},
        ]),
    );
    let svg = |inside: &str| format!("<svg xmlns='http://www.w3.org/2000/svg' width='800' height='600'>{inside}</svg>");
    let report = "# What sold in autumn\n\nGreen tea still sells best: **214 cups** a day, and on Sundays twice that. Black tea went up by a third since the cold days began.\n\n- Mint went out of season\n- Oolong is new, and people ask for it\n- Cake sells with every third cup\n\n## Next month\n\nMore green, less mint, and one more cake on Saturdays.\n";
    let letter = "# To the supplier\n\nGood morning,\n\nthe last boxes came on Tuesday and all of them were whole. For December we need twice as much green tea, and none of the mint.\n\nCould you send them in two parts? The room behind the shop is small, and before Christmas it is full of cups.\n";
    let steps = "# How we open\n\n1. Light and music\n2. Water on, both kettles\n3. Count the till\n4. Cakes out of the cold\n5. Look into the letters\n6. Turn the sign at nine\n7. Write down what is missing\n";
    let code = "from datetime import date\n\n\ndef low(stock, least=12):\n    \"\"\"What to order today.\"\"\"\n    return [tea for tea, left in stock.items()\n            if left < least]\n\n\ndef order(stock):\n    for tea in low(stock):\n        print(date.today(), tea)\n";
    let web = "const till = document.querySelector('#till');\n\nexport function adds(cup) {\n  const row = document.createElement('li');\n  row.textContent = `${cup.name}  ${cup.price}`;\n  till.append(row);\n  return row;\n}\n";
    let hills = svg(
        "<rect width='800' height='600' fill='#38506e'/><circle cx='580' cy='200' r='90' fill='#d9b36c'/><path d='M0 450 L240 220 L400 360 L540 270 L800 460 V600 H0 Z' fill='#1b2a3d'/>",
    );
    let cup = svg(
        "<rect width='800' height='600' fill='#e8e0d4'/><path d='M230 190 H490 V330 A130 130 0 0 1 230 330 Z' fill='#5a7a5e'/><path d='M490 220 H535 A52 52 0 0 1 535 325 H488' fill='none' stroke='#5a7a5e' stroke-width='24'/>",
    );
    let sign = svg(
        "<rect width='800' height='600' fill='#f3efe6'/><rect x='110' y='170' width='580' height='260' rx='130' fill='#2f4a3a'/><circle cx='250' cy='300' r='62' fill='#e7c98a'/><rect x='360' y='275' width='230' height='22' rx='11' fill='#f3efe6'/><rect x='360' y='320' width='150' height='22' rx='11' fill='#9fb5a5'/>",
    );
    let leaf = svg(
        "<rect width='800' height='600' fill='#20362b'/><path d='M400 90 C620 210 620 430 400 530 C180 430 180 210 400 90 Z' fill='#7fa86f'/><path d='M400 130 V500' stroke='#20362b' stroke-width='10'/>",
    );
    let page = "<title>The till</title><style>body{font:20px sans-serif;background:#f6f2ea;color:#233;padding:40px}</style><h1>The till</h1><p>Every cup is written down before it is shown.</p>";
    let sheets = |rows: usize| {
        (0..rows).fold("Day,Cups,Cakes,Weather\n".to_owned(), |all, n| {
            all + &format!(
                "{} Nov,{},{},{}\n",
                n + 1,
                180 + n * 37 % 90,
                40 + n * 13 % 30,
                ["Rain", "Sun", "Wind"][n % 3]
            )
        })
    };
    let offer = paper(&[
        "Offer for the new counter",
        "Oak, oiled, 3.20 m long and 0.90 m high.",
        "With two drawers and a place for the till.",
        "Built and brought within six weeks.",
        "One half is paid when we begin,",
        "the other half when it stands.",
        "We keep this offer until 31 January.",
        "The price is with tax, and the way to you",
        "is in it. The old counter goes with us.",
        "With kind words, the workshop",
    ]);
    let ticket = paper(&[
        "Oslo, 12 to 15 February",
        "Three nights near the harbour, with breakfast.",
        "Train at 8:14, seat 31 at the window.",
        "Back on Sunday at 16:40.",
        "Please bring this paper along.",
        "The room is kept until ten in the evening.",
    ]);
    let files: Vec<(&str, Vec<u8>, usize, &str, i64)> = vec![
        ("autumn.md", report.into(), 0, "What sold", 0),
        ("offer.pdf", offer, 0, "The new counter", 1),
        ("front.svg", hills.into(), 3, "Front of the shop", 2),
        ("way of an order.canvas.stx", plan.into(), 1, "How an order goes", 3),
        ("november.csv", sheets(24).into(), 0, "What sold", 4),
        ("till.html", page.into(), 1, "The till", 5),
        ("low.py", code.into(), 1, "Stock", 6),
        ("cup.svg", cup.into(), 3, "Front of the shop", 7),
        ("to the supplier.md", letter.into(), 0, "Letters", 26),
        ("prices.csv", "Tea,Cup,Pot\nGreen,38,120\nBlack,34,105\nMint,30,96\nOolong,44,138\n".into(), 0, "Price list", 27),
        ("oslo.pdf", ticket, 2, "Hotels", 28),
        ("sign.svg", sign.into(), 3, "Front of the shop", 29),
        ("how we open.md", steps.into(), 0, "The week", 50),
        ("adds.js", web.into(), 1, "The till", 52),
        ("guests.csv", sheets(12).into(), 0, "What sold", 74),
        ("leaf.svg", leaf.into(), 3, "Front of the shop", 76),
        ("names.md", "# Names for the new tea\n\n- Morning cup\n- The quiet leaf\n- North and mint\n- Second window\n".into(), 3, "Front of the shop", 98),
        ("start.html", page.into(), 3, "New website", 200),
        ("december.csv", sheets(18).into(), 0, "What sold", 220),
        ("letters.md", letter.into(), 0, "Letters", 240),
        ("evening.svg", svg("<rect width='800' height='600' fill='#2b2440'/><circle cx='400' cy='300' r='130' fill='#e0a872'/><rect y='330' width='800' height='270' fill='#1b1730'/>").into(), 3, "Front of the shop", 260),
    ];
    let mut all = things(&mut s, files.len() + 3);
    let folder = s.folder().join("all");
    std::fs::create_dir_all(&folder).unwrap();
    for (it, (name, words, project, from, hours)) in all.iter_mut().zip(files) {
        std::fs::write(folder.join(name), words).unwrap();
        it.is = Made::File(files::file_url(&folder.join(name).to_string_lossy()));
        (it.name, it.from, it.project) = (name.into(), from.into(), Some(projects[project].id));
        it.at = crate::nova::now() - hours * 3_600_000 - 60_000;
    }
    // Three that stand only in a talk, which the engine of the test has.
    s.say(r#"tool show {"as": "bar", "title": "Cups by day", "columns": ["Day", "Cups"], "rows": [["Mon", 214], ["Tue", 198], ["Wed", 240], ["Thu", 226], ["Fri", 302]]}
tool show {"as": "table", "title": "Hotels in Oslo", "columns": ["Hotel", "Price"], "rows": [["Nord", 900], ["Fjord", 1240], ["Havn", 780]]}
tool show {"as": "line", "title": "Visitors since spring", "columns": ["Month", "People"], "rows": [["Mar", 410], ["Apr", 520], ["May", 480], ["Jun", 690], ["Jul", 760]]}
say The numbers are in."#);
    s.until("shown", |s| s.text().contains("The numbers are in.") && rests(s));
    opens(&mut s);
    s.until("the engine said so", |s| s.window.nova.desk.library().len() == 3);
    let shown: Vec<_> = s.window.nova.desk.library().iter().map(|it| it.1.clone()).collect();
    studio(&mut s);
    s.window.nova.act(|d| {
        let rows = projects.iter().cloned().map(Row::Workspace).collect();
        d.hear("other", Down::Rows { rev: 2, rows, anew: false });
        // It made nothing.
        d.ask_library();
        (1..5_000).for_each(|id| d.hear("other", Down::Got { id, got: Ok(Got::Library(vec![])) }));
    });
    for (n, (it, shown)) in all.iter_mut().rev().zip(shown).enumerate() {
        let from = ["What sold", "Hotels", "What sold"][n];
        let at = crate::nova::now() - [3, 27, 51][n] * 3_600_000;
        *it = Piece { at, from: from.into(), project: Some(projects[[0, 2, 0][n]].id), ..shown };
    }
    all.sort_by_key(|it| std::cmp::Reverse(it.at));
    // The page was seen once under its answer.
    let till = all.iter().find(|it| it.name == "till.html").unwrap();
    let Made::File(url) = &till.is else { panic!("no file") };
    let dots = (0..640 * 480).map(|n| match (n % 640, n / 640) {
        (48..260, 60..96) | (48..500, 140..152) | (48..420, 176..188) => [34, 51, 51, 255],
        (48..200, 240..300) => [90, 122, 94, 255],
        _ => [246, 242, 234, 255],
    });
    crate::files::small::saw(url, &s.window.nova.data, dots.map(stencil_ui::color::PremulRgba8).collect());
    (s, all)
}

/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact control::tests::library::pictures_of_all_types`
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_all_types() {
    let (mut s, all) = shop();
    library(&mut s, &all, all.len());
    let shoots = |s: &mut Screen, more: &str| {
        for (wide, name) in [(1440.0, "library-1440"), (900.0, "library-900"), (480.0, "library-480")] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            // A paper takes the system a moment, and a drawing comes with the next pictures.
            for _ in 0..12 {
                s.run(100.0);
                s.image();
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            s.still(&format!("{name}{more}"));
        }
    };
    for look in ["black", "night"] {
        assert!(s.window.nova.act(|d| d.set("frame", look)));
        shoots(&mut s, &format!("-all-{look}"));
    }
    // As on a Mac: there the glass is the clear one.
    let root = s.window.ui.root();
    s.window.ui.toggle_class(root, "clear", true);
    for look in ["night", "black"] {
        assert!(s.window.nova.act(|d| d.set("frame", look)));
        s.run(400.0);
        for (wide, id) in [(1280.0, "#made-kind"), (480.0, "#made-filters")] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(300.0);
            let list = s.one(".centre-scroll");
            s.window.ui.scroll_to(list, 0.0, 60.0, stencil_ui::ScrollBehavior::Auto);
            s.press(id);
            s.run(400.0);
            s.image();
            s.still(&format!("library-{wide}-{look}-menu"));
            super::key(&mut s, Key::Escape);
            s.run(300.0);
        }
    }
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(200.0);
    takes(&mut s, "#made-kind", "Code");
    shoots(&mut s, "-code");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(200.0);
    takes(&mut s, "#made-kind", "Document");
    takes(&mut s, "#made-project", "Tea shop");
    shoots(&mut s, "-two");
}

/// The Inbox once more after something else, and the Library in it with one press when that is not there by itself.
fn comes_back(s: &mut Screen) {
    s.window.nova.act(|d| d.go(View::Control));
    s.run(300.0);
    if s.all(".piece-list").is_empty() {
        super::alt(s, '4');
    }
    s.until("the cards", |s| !s.all(".piece").is_empty());
    s.run(200.0);
}

/// The Library is open, and the engine of the test has said its own: until the window has heard all of a session, it asks
/// once more.
fn opens(s: &mut Screen) {
    if s.window.nova.desk.front() != View::Control {
        s.window.nova.act(|d| d.go(View::Control));
        s.run(300.0);
        super::alt(s, '4');
    }
    let calm = std::cell::Cell::new(Instant::now());
    s.until("the engine has said what it has", |s| {
        let d = &s.window.nova.desk;
        if d.library_due() || !d.knows_library() {
            calm.set(Instant::now());
        }
        calm.get().elapsed() > Duration::from_millis(400)
    });
}

/// The Library with the first `known` of them, as if the engine had said so.
fn library(s: &mut Screen, all: &[Piece], known: usize) {
    knows(s, all, known);
    s.until("the cards", |s| !s.all(".piece").is_empty());
    s.run(100.0);
}

fn knows(s: &mut Screen, all: &[Piece], known: usize) {
    // Of a session that is there. Others can stand before it.
    let talk = all.iter().map(|it| it.thing).find(|it| s.window.nova.desk.thing(*it).is_some()).unwrap();
    let road = s.window.nova.road_for(talk).unwrap().to_owned();
    opens(s);
    // Nobody says which number the question had, so it is tried until it was heard. The next one has a later number.
    let mut next = 1;
    let mut says = |d: &mut nova_desk::Desk, part: &[Piece]| {
        let state = d.library_state();
        while next < 5_000 && d.library_state() == state {
            d.hear(&road, Down::Got { id: next, got: Ok(Got::Library(part.to_vec())) });
            next += 1;
        }
    };
    s.window.nova.act(|d| {
        let mut it = d.thing(talk).unwrap().clone();
        // Later than any other session there: only then it is asked for again.
        (it.touched, it.rev) = (it.touched.max(crate::nova::now()) + 1, it.rev + 1);
        d.hear(&road, Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false });
        d.ask_library();
        says(d, &all[..known.min(LIBRARY)]);
        for part in all[..known].chunks(LIBRARY).skip(1) {
            d.ask_older_library();
            says(d, part);
        }
        let code = |it: &&Piece| matches!(&it.is, Made::File(url) if nova_desk::words::is_code(url));
        assert_eq!(d.library().len(), known - all[..known].iter().filter(code).count());
    });
}

/// Its last words are here before its row says that it is done, and with that the Library is asked for once more.
fn rests(s: &Screen) -> bool {
    let (d, it) = (&s.window.nova.desk, s.window.nova.here().unwrap());
    !d.paper(it).works && d.thing(it).is_some_and(|it| !it.busy())
}

fn talk() -> (Screen, ThingId) {
    let mut s = Screen::new();
    s.say("say Here.");
    // Not the words of the person, which have it, too: those stand there before the turn has begun.
    s.until("it rests", |s| s.says(".answer").contains("Here.") && rests(s));
    let it = s.window.nova.here().unwrap();
    (s, it)
}

/// Another computer of the person, of which nothing is known but that it is here.
fn studio(s: &mut Screen) {
    s.window.nova.act(|d| {
        d.link("other");
        let host = serde_json::json!({ "id": HostId::new(), "name": "Studio", "system": "macos", "version": "1" });
        let host = serde_json::from_value(host).unwrap();
        d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear("other", Down::Rows { rev: 1, rows: vec![], anew: true });
    });
}

/// All that was made on that one.
fn says(s: &mut Screen, all: Vec<Piece>) {
    s.window.nova.act(|d| {
        d.ask_library();
        (1..5_000).for_each(|id| d.hear("other", Down::Got { id, got: Ok(Got::Library(all.clone())) }));
    });
    s.run(200.0);
}

/// So many stand beside each other in the first row.
fn across(s: &mut Screen) -> usize {
    let tops: Vec<_> = s.all(".piece").into_iter().map(|it| s.rect(it)[1]).collect();
    tops.iter().filter(|it| **it == tops[0]).count()
}

#[test]
fn only_the_cards_in_sight_are_made_and_so_many_stand_beside_each_other_as_there_is_room_for() {
    let (mut s, _) = talk();
    let all = things(&mut s, 1_000);
    library(&mut s, &all, 1_000);
    for wide in [1440.0, 900.0, 480.0, 2200.0] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(200.0);
        let beside = across(&mut s);
        let card = s.rect(s.all(".piece")[0])[2];
        assert!((160.0..310.0).contains(&card), "{beside} of {card} each at {wide}");
        assert!(s.all(".piece").len() <= 9 * beside, "{} are made at {wide}", s.all(".piece").len());
        // Its place has its size before its picture is there, and that size is the form of the picture.
        let [_, _, w, h] = s.rect(s.all(".piece .made-picture")[0]);
        assert!((h / w - 0.75).abs() < 0.01, "{w} by {h}");
    }
}

#[test]
fn the_keys_walk_in_two_directions_and_enter_opens() {
    let (mut s, maker) = talk();
    let all = things(&mut s, 30);
    library(&mut s, &all, 30);
    let at = |s: &Screen| s.window.ui.focused().map(|it| s.window.ui.text_content(it)).unwrap_or_default();
    let beside = across(&mut s);
    super::key(&mut s, Key::Down);
    s.run(50.0);
    assert!(at(&s).contains("sheet 0.md"), "{}", at(&s));
    for (key, name) in
        [(Key::Right, 1), (Key::Down, beside + 1), (Key::Left, beside), (Key::Up, 0), (Key::Up, 0), (Key::Left, 0)]
    {
        let name = &all[name].name;
        super::key(&mut s, key);
        s.run(50.0);
        assert!(at(&s).contains(name.as_str()), "{name}: {}", at(&s));
    }
    // From the last whole row to the end of a short one, and it is in sight.
    for _ in 0..12 {
        super::key(&mut s, Key::Right);
        super::key(&mut s, Key::Down);
        s.run(30.0);
    }
    assert!(at(&s).contains("prices 29.csv"), "{}", at(&s));
    let [_, y, _, h] = s.rect(s.window.ui.focused().unwrap());
    assert!(y > 0.0 && y + h <= 900.0, "{y} {h}");
    assert_eq!(s.all(".piece-one[tabindex=\"0\"]").len(), 1, "one stop for Tab");
    super::key(&mut s, Key::Enter);
    s.until("it stands beside its session", |s| {
        s.window.nova.desk.tab().is_some_and(|it| it.pane_of(View::Thing(maker)).is_some())
            && crate::files::tests::named(s) == "prices 29.csv"
    });
}

#[test]
fn whoever_looks_gets_all_of_them_a_part_at_a_time() {
    let (mut s, _) = talk();
    let all = things(&mut s, 600);
    library(&mut s, &all, 400);
    // The engine of the test has no more.
    s.until("it was asked", |s| s.window.nova.desk.library_from().is_none());
}

/// What stands in this menu, and with that it is shut again.
fn menu(s: &mut Screen, id: &str) -> Vec<String> {
    s.press(id);
    s.run(200.0);
    let all = s.each(".pop:not(.closing) .mi");
    super::key(s, Key::Escape);
    s.run(200.0);
    all
}

/// This line of the menu that came last, whatever its number is.
fn picks(s: &mut Screen, name: &str) {
    let is = |s: &Screen, it| {
        let says = s.window.ui.text_content(it);
        says.trim().strip_prefix(name).is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
    };
    // Two menus can have a line of the same name, and one of them is not open.
    let seen = s.all(".pop:not(.closing) .mi").into_iter().filter(|it| s.window.ui.box_size(*it).h > 0.0);
    let it = seen.collect::<Vec<_>>().into_iter().rfind(|it| is(s, *it));
    let it = it.unwrap_or_else(|| panic!("no {name}: {:?}", s.each(".mi")));
    s.press_with(it, PointerButton::Primary);
    s.run(400.0);
}

/// One line of one menu.
pub fn takes(s: &mut Screen, id: &str, name: &str) {
    s.press(id);
    s.run(200.0);
    picks(s, name);
}

/// A computer that is slow to answer leaves no page without a word.
#[test]
fn it_says_on_which_computer_it_waits() {
    let (mut s, _) = talk();
    opens(&mut s);
    // The card that invites says so, and what will stand here.
    let empty = "Nothing here yet";
    s.until("nothing was made", |s| s.says(".library").starts_with(empty));
    studio(&mut s);
    s.until("it waits", |s| s.says(".library") == "Searching Studio");
    says(&mut s, vec![]);
    s.until("it has answered", |s| s.says(".library").starts_with(empty));
}

/// It says so under the cards that are there, and they stay where they are when it has answered.
#[test]
fn the_cards_stay_where_they_are_while_a_computer_has_not_answered() {
    let (mut s, _) = talk();
    let all = things(&mut s, 9);
    library(&mut s, &all, 9);
    studio(&mut s);
    s.until("it looks there", |s| s.says(".library-waits") == "Searching Studio");
    let cards = |s: &mut Screen| s.all(".piece").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    let (had, line) = (cards(&mut s), s.one(".library-waits"));
    let line = s.rect(line);
    assert!(had.iter().all(|it| it[1] + it[3] <= line[1]), "{line:?} under {had:?}");
    says(&mut s, vec![]);
    s.until("it has answered", |s| s.all(".library-waits").is_empty());
    assert_eq!(cards(&mut s), had);
}

/// Whoever is at the cards finds them where they are. What came waits behind one line until it is wanted.
#[test]
fn newer_things_wait_while_somebody_is_at_the_cards() {
    let (mut s, _) = talk();
    let names = ["one.md", "two.svg", "three.csv"];
    let new = things(&mut s, 3).into_iter().zip(names).map(|(it, name)| Piece { name: name.into(), ..it }).collect();
    let all = things(&mut s, 60);
    library(&mut s, &all, 60);
    studio(&mut s);
    let cards = |s: &mut Screen| s.all(".piece").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    let page = s.one(".centre-scroll");
    s.window.ui.scroll_to(page, 0.0, 500.0, stencil_ui::ScrollBehavior::Auto);
    s.run(200.0);
    let had = (s.each(".piece-name"), cards(&mut s));
    says(&mut s, new);
    assert_eq!(s.says(".library-came"), "3 new from Studio");
    assert_eq!((s.each(".piece-name"), cards(&mut s)), had);
    s.still("library-came");
    s.press(".library-came");
    s.run(300.0);
    assert!(s.all(".library-came").is_empty());
    assert!(names.iter().all(|it| s.each(".piece-name")[..6].contains(&(*it).into())));
}

/// The same for one that stands there and was made again: it does not jump to the front.
#[test]
fn one_that_is_made_again_stays_at_its_place_while_somebody_is_at_the_cards() {
    let (mut s, _) = talk();
    let mut all = things(&mut s, 60);
    library(&mut s, &all, 60);
    let page = s.one(".centre-scroll");
    s.window.ui.scroll_to(page, 0.0, 500.0, stencil_ui::ScrollBehavior::Auto);
    s.run(200.0);
    let had = s.each(".piece-name");
    let mut again = all.remove(12);
    again.at = all[0].at + 1;
    let name = again.name.clone();
    all.insert(0, again);
    library(&mut s, &all, 60);
    assert_eq!((s.says(".library-came"), s.each(".piece-name")), ("1 new".into(), had));
    s.press(".library-came");
    s.run(300.0);
    assert_eq!(s.each(".piece-name")[0], name);
}

/// The other computer answers all that it was asked with these.
fn answers(s: &mut Screen, all: &[Piece]) {
    s.window
        .nova
        .act(|d| (1..5_000).for_each(|id| d.hear("other", Down::Got { id, got: Ok(Got::Library(all.to_vec())) })));
    s.run(200.0);
}

/// Older ones come in while the pointer rests on a card, some of the very same moment, or by name before all others: they are
/// not called new, and nothing moves for them.
#[test]
fn older_ones_that_come_in_under_a_hand_are_not_new_and_move_nothing() {
    for by_name in [false, true] {
        let (mut s, _) = talk();
        let mut all = things(&mut s, LIBRARY + 1);
        let at = all[0].at;
        all.iter_mut().filter(|_| !by_name).for_each(|it| it.at = at);
        all[LIBRARY].name = "a first one.md".into();
        opens(&mut s);
        studio(&mut s);
        says(&mut s, all[..LIBRARY].to_vec());
        s.until("the cards", |s| !s.all(".piece").is_empty());
        if by_name {
            takes(&mut s, "#made-by", "Name");
        }
        let card = s.all(".piece-one")[0];
        s.over(card);
        let cards = |s: &mut Screen| s.all(".piece").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
        let had = (s.each(".piece-name"), cards(&mut s));
        answers(&mut s, &all[LIBRARY..]);
        assert_eq!(s.window.nova.desk.library().len(), LIBRARY + 1);
        assert!(s.all(".library-came").is_empty(), "{}", s.says(".library-came"));
        assert_eq!((s.each(".piece-name"), cards(&mut s)), had);
        let find = s.one("#find-made");
        s.over(find);
        s.run(200.0);
        if by_name {
            assert_eq!(s.each(".piece-name")[0], "a first one.md", "it goes to its place when nobody is there");
        }
    }
}

/// Only its computer knows the words in a file, and says so a moment later. That one is found, not new.
#[test]
fn what_a_computer_finds_later_is_shown_and_not_called_new() {
    let (mut s, _) = talk();
    let all = things(&mut s, 9);
    opens(&mut s);
    studio(&mut s);
    says(&mut s, all.clone());
    s.until("the cards", |s| s.all(".piece").len() == 9);
    s.press("#find-made");
    s.types("sheet");
    s.until("those by their names", |s| s.all(".piece").len() == 3);
    let card = s.all(".piece-one")[0];
    s.over(card);
    answers(&mut s, &all[1..2]);
    assert!(s.all(".library-came").is_empty(), "{}", s.says(".library-came"));
    assert_eq!(s.each(".piece-name"), ["sheet 0.md", "sheet 3.md", "sheet 6.md", "front 1.svg"]);
}

/// Things that are not shown yet, for another computer may have some between, are not counted yet either.
#[test]
fn a_menu_counts_only_what_one_can_see() {
    let (mut s, _) = talk();
    let mut old = things(&mut s, 3);
    old.iter_mut().for_each(|it| it.at -= 365 * 24 * 3_600_000);
    // They are of the talk that is in front, so they are made before the Library is.
    let all = things(&mut s, LIBRARY);
    library(&mut s, &old, 3);
    studio(&mut s);
    says(&mut s, all);
    assert!(s.window.nova.desk.library_from().is_some());
    assert_eq!(menu(&mut s, "#made-kind"), ["All", "Document67", "Picture67", "Table66"]);
}

/// Of the newest part nothing shows, for all of it is code: the older ones are asked for all the same.
#[test]
fn behind_a_part_that_is_only_code_it_goes_on() {
    let (mut s, _) = talk();
    let mut all = things(&mut s, 200);
    all.iter_mut().for_each(|it| it.is = Made::File("file:///shop/low.py".into()));
    knows(&mut s, &all, 200);
    assert!(s.window.nova.desk.library_from().is_some());
    s.until("it was asked", |s| s.window.nova.desk.library_from().is_none());
}

/// At the top they come in at once, but not under a pointer that rests on the cards.
#[test]
fn at_the_top_newer_things_come_at_once_when_no_pointer_is_there() {
    for rests in [false, true] {
        let (mut s, _) = talk();
        let new = Piece { name: "new.md".into(), ..things(&mut s, 1).remove(0) };
        let all = things(&mut s, 9);
        library(&mut s, &all, 9);
        studio(&mut s);
        let at = s.all(if rests { ".piece-one" } else { "#find-made" })[0];
        s.over(at);
        says(&mut s, vec![new]);
        assert_eq!(s.all(".library-came").len(), usize::from(rests));
        assert_eq!(s.each(".piece-name").contains(&"new.md".into()), !rests);
    }
}

/// A program is no thing that a person looks for among what was made for them. A page is one. The owner since (#731): "Code"
/// is a choice in the menu, "All" leaves it out as before, and Find finds it.
#[test]
fn code_is_only_there_when_one_asks_for_it() {
    let (mut s, _) = talk();
    let mut all = things(&mut s, 4);
    for (it, name) in all.iter_mut().zip(["low.py", "till.html", "adds.js", "notes.txt"]) {
        (it.name, it.is) = (name.into(), Made::File(format!("file:///shop/{name}")));
    }
    library(&mut s, &all, 4);
    let names = |s: &Screen| s.each(".piece-name");
    assert_eq!(names(&s), ["till.html", "notes.txt"]);
    assert_eq!(menu(&mut s, "#made-kind"), ["All", "Code2", "Page1", "Text1"]);
    takes(&mut s, "#made-kind", "Code");
    assert_eq!(names(&s), ["low.py", "adds.js"]);
    takes(&mut s, "#made-kind", "All");
    assert_eq!(names(&s), ["till.html", "notes.txt"]);
    s.press("#find-made");
    s.types("low");
    assert_eq!(names(&s), ["low.py"]);
    (0..3).for_each(|_| s.backspace());
    assert_eq!(names(&s), ["till.html", "notes.txt"]);
}

/// Of somebody who has nothing else it is said where it is.
#[test]
fn when_all_of_it_is_code_it_says_so() {
    let (mut s, _) = talk();
    let mut all = things(&mut s, 3);
    all.iter_mut().for_each(|it| it.is = Made::File("file:///shop/low.py".into()));
    knows(&mut s, &all, 3);
    s.until("it says so", |s| {
        s.says(".library").contains("Only code files so far. Choose Code under Kind to see them.")
    });
    takes(&mut s, "#made-kind", "Code");
    assert_eq!(s.all(".piece").len(), 3);
}

/// One of each menu, each with its number, and what is chosen is the word of its menu. "All" leads back, and the order stays
/// as it was chosen, also in the next window.
#[test]
fn it_is_narrowed_by_menus_and_the_order_is_kept() {
    // The nine lie a minute apart, and at midnight they were of two days.
    let noon = chrono::Local::now().date_naive().and_hms_opt(12, 0, 0).unwrap();
    crate::nova::WALL.set(Some(noon.and_local_timezone(chrono::Local).unwrap().timestamp_millis()));
    let (mut s, _) = talk();
    let all = things(&mut s, 9);
    library(&mut s, &all, 9);
    let names = |s: &Screen| s.each(".piece-name");
    for id in ["#made-project", "#made-agent", "#made-when"] {
        assert!(s.all(id).is_empty(), "{id}: one alone chooses nothing");
    }
    let whole = ["All", "Document3", "Picture3", "Table3"];
    assert_eq!(menu(&mut s, "#made-kind"), whole);
    takes(&mut s, "#made-by", "Name");
    let sorted = names(&s);
    assert_eq!((&*sorted[0], &*sorted[8]), ("front 1.svg", "sheet 6.md"));
    takes(&mut s, "#made-kind", "Table");
    assert_eq!(names(&s), ["prices 2.csv", "prices 5.csv", "prices 8.csv"]);
    assert!(s.says("#made-kind").contains("Table"), "{}", s.says("#made-kind"));
    assert_eq!(menu(&mut s, "#made-kind"), whole, "so many there would be with each");
    takes(&mut s, "#made-kind", "Picture");
    assert_eq!(names(&s).len(), 3);
    takes(&mut s, "#made-kind", "All");
    assert_eq!(names(&s), sorted);
    assert!(s.says("#made-kind").contains("Kind"));
    let s = s.again();
    assert_eq!(s.window.nova.desk.made_by(), nova_desk::table::MadeBy::Name);
}

/// What would lead to nothing is not offered. By key alone: the arrows and Enter choose.
#[test]
fn a_menu_offers_only_what_is_there_with_what_is_chosen_in_the_others() {
    let (mut s, _) = talk();
    let mut all = things(&mut s, 9);
    all[0].at = crate::nova::now();
    all[1..].iter_mut().for_each(|it| it.at -= 40 * 24 * 3_600_000);
    library(&mut s, &all, 9);
    assert_eq!(menu(&mut s, "#made-when"), ["All", "Today1", "Earlier8"]);
    let when = s.one("#made-when");
    s.window.ui.focus(when);
    super::key(&mut s, Key::Enter);
    s.run(200.0);
    for _ in 0..3 {
        if s.says(".pop:not(.closing) .mi:focus, .pop:not(.closing) .mi.cur").contains("Today") {
            break;
        }
        super::key(&mut s, Key::Down);
        s.run(50.0);
    }
    super::key(&mut s, Key::Enter);
    s.run(200.0);
    assert_eq!(s.each(".piece-name"), ["sheet 0.md"]);
    assert_eq!(menu(&mut s, "#made-kind"), ["All", "Document1"]);
    takes(&mut s, "#made-kind", "Document");
    takes(&mut s, "#made-when", "All");
    assert_eq!(menu(&mut s, "#made-when"), ["All", "Today1", "Earlier2"]);
    assert_eq!(menu(&mut s, "#made-kind"), ["All", "Document3", "Picture3", "Table3"]);
}

#[test]
fn in_a_narrow_window_the_menus_are_one() {
    let (mut s, _) = talk();
    let all = things(&mut s, 9);
    library(&mut s, &all, 9);
    let seen = |s: &mut Screen, id: &str| s.rect(s.all(id)[0])[3] > 0.0;
    assert!(seen(&mut s, "#made-kind") && !seen(&mut s, "#made-filters"));
    // Its menu stands under the line on top, as every one that opens downwards.
    let stands = |s: &mut Screen, id: &str| {
        s.press(id);
        s.run(400.0);
        // The first: those that its lines open are there, too.
        let (menu, line) = (s.all(".pop:not(.closing)")[0], s.one(".bar-top"));
        let (menu, line) = (s.rect(menu), s.rect(line));
        assert!((menu[1] - line[1] - line[3] - 8.0).abs() < 1.0, "{menu:?} under {line:?}");
        super::key(s, Key::Escape);
        s.run(200.0);
    };
    stands(&mut s, "#made-kind");
    s.window.ui.set_viewport(480.0, 900.0, 2.0);
    s.run(200.0);
    assert!(!seen(&mut s, "#made-kind") && seen(&mut s, "#made-filters"));
    stands(&mut s, "#made-filters");
    takes(&mut s, "#made-filters", "Kind");
    picks(&mut s, "Table");
    assert_eq!(s.all(".piece").len(), 3);
    assert!(s.says("#made-filters").contains("Table"));
}

/// The cards go on under the line on top, which stays where it is.
#[test]
fn the_line_on_top_stays_while_the_cards_go_under_it() {
    let (mut s, _) = talk();
    let all = things(&mut s, 100);
    library(&mut s, &all, 100);
    let list = s.one(".centre-scroll");
    let bar = |s: &mut Screen| s.rect(s.all(".library-bar")[0]);
    let first = bar(&mut s);
    s.window.ui.scroll_to(list, 0.0, 900.0, stencil_ui::ScrollBehavior::Auto);
    s.run(200.0);
    let [_, y, _, h] = bar(&mut s);
    assert!((y - first[1]).abs() <= 8.0, "{first:?} {y}");
    let cards: Vec<_> = s.all(".piece").into_iter().map(|it| s.rect(it)).collect();
    assert!(cards.iter().any(|it| it[1] < y + h && it[1] + it[3] > y), "nothing goes under it");
    // What the keys go to is never under it.
    for (key, times) in [(Key::Down, 12), (Key::Up, 12)] {
        for _ in 0..times {
            super::key(&mut s, key);
            s.run(30.0);
            let at = s.rect(s.window.ui.focused().unwrap())[1];
            assert!(at >= y + h, "{at} is under the line, which ends at {}", y + h);
        }
    }
}

#[test]
fn a_small_picture_goes_when_it_is_well_out_of_sight_and_comes_again() {
    let (mut s, _) = talk();
    let all = things(&mut s, 400);
    library(&mut s, &all, 400);
    let first = |s: &Screen| crate::files::tests::has_small(s, &format!("library-{}-", all[0].id.0));
    s.until("its picture", first);
    let list = s.one(".centre-scroll");
    s.window.ui.scroll_to(list, 0.0, 9_000.0, stencil_ui::ScrollBehavior::Auto);
    s.until("it is let go", |s| !first(s));
    s.window.ui.scroll_to(list, 0.0, 0.0, stencil_ui::ScrollBehavior::Auto);
    s.until("it is there again", |s| first(s) && s.says(".piece").contains("Green tea sells best"));
}

/// What Nova tells the person now.
fn told(s: &Screen) -> String {
    format!("{:?}", s.window.nova.note())
}

/// The other computer is away and only its list is known here. The same file can lie here as well, and it is not that one.
#[test]
fn a_card_of_a_computer_that_is_away_says_so_and_opens_no_file_of_this_one() {
    for by_name in [false, true] {
        let (mut s, _) = talk();
        let mut all = things(&mut s, 3);
        (all[1].thing, all[1].on) = (ThingId::new(), Some((HostId::new(), "Studio".into())));
        library(&mut s, &all, 3);
        assert!(s.each(".piece")[1].contains("Studio"), "{:?}", s.each(".piece"));
        s.until("the pictures of the others", |s| {
            crate::files::tests::has_small(s, &format!("library-{}-", all[0].id.0))
        });
        assert!(!crate::files::tests::has_small(&s, &format!("library-{}-", all[1].id.0)), "it is not here");
        if by_name {
            let id = all[1].id;
            super::super::library::opens_made(&mut s.window.nova, id);
        } else {
            s.press_with(s.all(".piece-one")[1], PointerButton::Primary);
        }
        s.run(300.0);
        assert!(told(&s).contains("Studio is offline"), "{by_name}: {}", told(&s));
        assert_eq!(s.window.nova.desk.front(), View::Control, "one stays where one is");
    }
}

/// Its file was deleted while the card stands there.
#[test]
fn a_card_of_a_file_that_is_gone_says_so() {
    let (mut s, _) = talk();
    let all = things(&mut s, 3);
    library(&mut s, &all, 3);
    let Made::File(url) = &all[0].is else { unreachable!() };
    std::fs::remove_file(files::file_path(url).unwrap()).unwrap();
    s.press_with(s.all(".piece-one")[0], PointerButton::Primary);
    s.run(1_000.0);
    let says = format!("{} {}", told(&s), s.text());
    assert!(says.contains("Can't find"), "{says}");
}

/// Broken, empty, of a kind that nobody knows, or with a name without end: each has its sign and the size of the others.
#[test]
fn what_cannot_be_drawn_says_its_name_and_kind_and_a_long_name_ends_in_its_card() {
    let (mut s, _) = talk();
    let mut all = things(&mut s, 5);
    let folder = s.folder().join("made");
    for (it, (name, bytes)) in all.iter_mut().zip([
        ("broken.svg", "<svg"),
        ("empty.pdf", ""),
        ("broken.png", "no picture"),
        ("strange.xyz", "\0\u{1}"),
    ]) {
        std::fs::write(folder.join(name), bytes).unwrap();
        (it.name, it.is) = (name.into(), Made::File(files::file_url(&folder.join(name).to_string_lossy())));
    }
    (all[4].name, all[4].from) = ("What sold in October ".repeat(20) + ".md", "A shop at the harbour ".repeat(20));
    library(&mut s, &all, 5);
    s.run(2_000.0);
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(300.0);
        let cards = s.all(".piece");
        assert_eq!(cards.len(), 5);
        let first = s.rect(cards[0]);
        for (n, card) in cards.into_iter().enumerate() {
            let its = s.rect(card);
            assert!(
                (its[2] - first[2]).abs() < 1.0 && (its[3] - first[3]).abs() < 1.0,
                "{n} at {wide}: {its:?}, {first:?}"
            );
            for part in [".piece-name", ".piece-about", ".piece-when", ".made-picture"] {
                let it = s.part(card, part);
                let it = s.rect(it);
                // One that fades reaches 8 further, and is gone there.
                assert!(it[0] + it[2] <= its[0] + its[2] + 9.0, "{part} of {n} at {wide}: {it:?} in {its:?}");
            }
            if n < 3 {
                let small = s.part(card, ".made-small");
                assert!(s.window.ui.children(small).is_empty(), "{n} has a picture of nothing");
                let (name, kind) = [("broken.svg", "Picture"), ("empty.pdf", "PDF"), ("broken.png", "Picture")][n];
                let says = s.part(card, ".made-picture .made-none");
                assert_eq!(s.window.ui.text_content(says), format!("{name}{kind}"));
                let (says, room) = (s.rect(says), s.part(card, ".made-picture"));
                let room = s.rect(room);
                assert!(says[2] > 0.0 && says[3] > 0.0 && says[3] <= room[3], "{says:?} in {room:?}");
            }
        }
    }
}

/// What one looks at shows its upper part and goes evenly into the ground of its card, as a document does. So all of them look
/// like one family.
#[test]
fn a_picture_and_a_chart_fade_out_at_the_bottom_as_a_document_does() {
    let (mut s, _) = talk();
    s.say(r#"tool show {"as": "bar", "title": "Cups by day", "columns": ["Day", "Cups"], "rows": [["Mon", 214], ["Tue", 198], ["Wed", 240]]}
say The numbers are in."#);
    s.until("shown", |s| s.text().contains("The numbers are in.") && rests(s));
    let mut all = things(&mut s, 3);
    opens(&mut s);
    s.until("the engine said so", |s| s.window.nova.desk.library().len() == 1);
    let chart = s.window.nova.desk.library()[0].1.clone();
    let folder = s.folder().join("made");
    let svg = |w: u32, h: u32| {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#ffffff'/></svg>"
        )
    };
    for (it, (name, words)) in
        all.iter_mut().zip([("wide.svg", svg(900, 400)), ("high.svg", svg(300, 900)), ("plain.svg", svg(800, 600))])
    {
        std::fs::write(folder.join(name), words).unwrap();
        (it.name, it.is) = (name.into(), Made::File(files::file_url(&folder.join(name).to_string_lossy())));
    }
    all.push(Piece { at: crate::nova::now() - 3_600_000, ..chart });
    library(&mut s, &all, 4);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.until("the pictures", |s| s.all(".made-shot").len() == 3 && s.all(".made-chart").len() == 1);
    s.over_nothing();
    s.run(600.0);
    let image = s.image();
    for card in s.all(".piece .made-shot") {
        let [x, y, w, h] = s.rect(card);
        let light = |part: f32| {
            let dot = image.pixel(((x + w / 2.0) * 2.0) as u32, ((y + h * part) * 2.0) as u32).rgb().0;
            i32::from(dot[0])
        };
        let (top, middle, low, end) = (light(0.2), light(0.4), light(0.75), light(0.985));
        assert!(top > 250 && middle > 250, "whole above: {top} {middle}");
        assert!((60..220).contains(&low) && end < 50, "and it fades: {low} {end}");
    }
    let chart = s.one(".made-chart");
    let (its, room) = (s.rect(chart), s.rect(s.window.ui.parent(chart).unwrap()));
    assert!(its[3] >= room[3] - 1.0, "it goes on to the end of its card: {its:?} {room:?}");
}

/// The other computer has an older Nova, which knows only the newest. That it has more is said, in one line.
#[test]
fn it_says_that_an_older_nova_has_more_than_it_can_show() {
    let (mut s, _) = talk();
    let all = things(&mut s, LIBRARY);
    opens(&mut s);
    studio(&mut s);
    says(&mut s, all);
    s.until("the cards", |s| !s.all(".piece").is_empty());
    s.window.nova.act(|d| {
        (1..5_000).for_each(|id| {
            let no = No { code: NoCode::Invalid, words: "Update Nova on that computer.".into() };
            d.hear("other", Down::Got { id, got: Err(no) });
        })
    });
    s.run(300.0);
    assert_eq!(s.says(".library-lacks"), "There are more files on Studio. Update Nova there to see them.");
    assert!(!s.all(".piece").is_empty(), "the newest stand there as before");
}

/// Its small pictures go with the page, and come again with it.
#[test]
fn closed_it_keeps_no_small_pictures() {
    let (mut s, maker) = talk();
    let all = things(&mut s, 30);
    library(&mut s, &all, 30);
    let any = |s: &Screen| crate::files::tests::has_small(s, "library-");
    s.until("the pictures", any);
    s.window.nova.act(|d| d.go_to(maker, None));
    s.run(300.0);
    assert!(!any(&s), "nobody sees them");
    comes_back(&mut s);
    s.until("they are there again", any);
}

/// With the keys alone: to a card, into the search and a menu, and back to that card. Opened, one comes back to it, too.
#[test]
fn by_keys_one_comes_back_to_the_same_card() {
    let (mut s, _) = talk();
    let all = things(&mut s, 60);
    library(&mut s, &all, 60);
    let at = |s: &Screen| {
        let it = s.window.ui.focused().filter(|it| s.window.ui.matches(*it, ".piece-one"));
        it.map(|it| s.window.ui.text_content(it)).unwrap_or_default()
    };
    let beside = across(&mut s);
    for key in [Key::Down, Key::Down, Key::Down, Key::Right] {
        super::key(&mut s, key);
        s.run(50.0);
    }
    let name = all[2 * beside + 1].name.clone();
    assert!(at(&s).contains(&name), "{name}: {}", at(&s));
    super::letter(&mut s, '/');
    s.run(100.0);
    assert_eq!(s.window.ui.focused(), Some(s.one("#find-made")), "the search has the keys");
    super::key(&mut s, Key::Enter);
    s.run(100.0);
    assert!(at(&s).contains(&name), "from the search, {name}: {}", at(&s));
    let kind = s.one("#made-kind");
    s.window.ui.focus(kind);
    super::key(&mut s, Key::Enter);
    s.run(300.0);
    super::key(&mut s, Key::Escape);
    s.run(300.0);
    super::key(&mut s, Key::Down);
    s.run(100.0);
    assert!(at(&s).contains(&name), "from a menu, {name}: {}", at(&s));
    super::key(&mut s, Key::Enter);
    s.until("it is open", |s| crate::files::tests::named(s) == name);
    comes_back(&mut s);
    super::key(&mut s, Key::Down);
    s.run(100.0);
    assert!(at(&s).contains(&name), "from what was open, {name}: {}", at(&s));
    let [_, y, _, h] = s.rect(s.window.ui.focused().unwrap());
    assert!(y > 0.0 && y + h <= 900.0, "{y} {h}");
}

/// A card that goes out of sight at one end is the next one at the other: to make it anew is what scrolling waits for. And
/// nothing of the one that it was stays on it.
#[test]
fn cards_that_leave_become_those_that_come() {
    let (mut s, _) = talk();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let all = things(&mut s, 300);
    library(&mut s, &all, all.len());
    s.run(1_000.0);
    let mut had = HashSet::new();
    let mut goes = |s: &mut Screen, times: usize| {
        let before = had.len();
        for _ in 0..times {
            s.wheel(".centre-scroll", 700.0);
            had.extend(s.all(".piece"));
            s.run(100.0);
            had.extend(s.all(".piece"));
        }
        had.len() - before
    };
    // At first those are made that are needed, and then no more.
    goes(&mut s, 4);
    let new = goes(&mut s, 5);
    assert_eq!(new, 0, "so many were made anew");
    s.run(400.0);

    let mut seen = HashSet::new();
    for card in s.all(".piece") {
        let d = &s.window.ui;
        let of = |what: &str| d.query_all_in(card, what).unwrap()[0];
        let says = |node, what: &str| d.attr(node, what).unwrap().text().unwrap().into_owned();
        let id = says(of(".piece-one"), "data-piece");
        assert!(seen.insert(id.clone()), "one stands there twice");
        let it = all.iter().find(|it| it.id.0.to_string() == id).unwrap();
        assert_eq!(d.text_content(of(".piece-name")).trim(), super::super::library::name(it).0);
        for (node, what) in [(".piece-one", "aria-label"), (".piece-one", "title"), (".piece-more", "aria-label")] {
            let says = says(of(node), what);
            assert!(says.contains(&it.name), "{what} of {} says {says}", it.name);
        }
        assert!(says(of(".made-small"), "id").contains(&id));
        assert!(says(of(".piece-more"), "id").contains(&id));
    }
    // A press leads to the one that it is now.
    let card = s.all(".piece-one").into_iter().find(|it| s.window.ui.rect(*it).raw().y > 200.0).unwrap();
    let id = super::super::library::piece_of(&s.window.ui, card).unwrap();
    let name = super::super::library::name(all.iter().find(|it| it.id == id).unwrap()).0;
    s.press_with(card, PointerButton::Primary);
    s.until("the one that was pressed", |s| crate::files::tests::named(s) == name);
}

/// The card is there at once and has its sign. What is in it, a table or a page of words, takes longer than the card, so
/// only a few of them come with one picture, those in sight first, and what one rushes past is not made at all.
#[test]
fn what_is_in_the_cards_comes_a_few_at_a_time() {
    let (mut s, _) = talk();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let all = things(&mut s, 300);
    library(&mut s, &all, all.len());
    // What was made for the rooms. A card that comes back at once still has its own, and that is not made again.
    let made = |s: &Screen| -> HashSet<NodeId> {
        s.all(".piece .made-small").into_iter().flat_map(|it| s.window.ui.children(it).to_vec()).collect()
    };
    let in_sight = |s: &Screen| {
        let seen = |it: &NodeId| {
            let [_, y, _, h] = s.seen(*it);
            y + h > 0.0 && y < 850.0
        };
        s.all(".piece .made-small").into_iter().filter(seen).collect::<Vec<_>>()
    };
    let all_full = |s: &Screen| in_sight(s).iter().all(|it| !s.window.ui.children(*it).is_empty());
    s.until("all in sight have their picture", |s| in_sight(s).len() > 10 && all_full(s));
    // Down until it is known what is in them, and back.
    let mut had = made(&s);
    for by in [400.0, -400.0] {
        for _ in 0..10 {
            s.wheel(".centre-scroll", by);
            s.until("those in sight", all_full);
            had.extend(made(&s));
        }
    }
    let mut most = 0;
    for _ in 0..10 {
        let (phase, mods) = (ScrollPhase::default(), Modifiers::default());
        let wheel =
            InputEvent::Wheel { x: 900.0, y: 500.0, dx: 0.0, dy: 400.0, precise: true, phase, momentum: phase, mods };
        s.moment_of(|s| s.does(wheel));
        let now = made(&s);
        most = most.max(now.difference(&had).count());
        had.extend(now);
    }
    assert!(most <= 5, "{most} came with one picture");
    // And with nobody at it, none of those in sight stays without.
    s.until("those in sight, a moment later", all_full);
}

/// Down and up again through so many, some lines at a time and then as fast as it goes, so that a hundred are enough for it.
fn scrolls(many: usize, each: impl FnMut(&mut Screen, InputEvent)) {
    scrolls_of(many, many, false, each);
}

/// The same, with so many things of each session. `open`: the first of these stacks is.
fn scrolls_of(many: usize, of_each: usize, open: bool, mut each: impl FnMut(&mut Screen, InputEvent)) {
    let (mut s, _) = talk();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let few = things(&mut s, 99);
    let same = |n: usize| Piece {
        id: PieceId::new(),
        item: ItemId::new(),
        at: few[0].at - n as Ms * 60_000,
        name: format!("{n} {}", few[n % 99].name),
        ..few[n % 99].clone()
    };
    let mut all: Vec<_> = (0..many).map(same).collect();
    for its in all.chunks_mut(of_each).skip(1) {
        let (thing, from) = (ThingId::new(), format!("Session {}", its[0].name));
        its.iter_mut().for_each(|it| (it.thing, it.from) = (thing, from.clone()));
    }
    library(&mut s, &all, many);
    s.run(1_000.0);
    if open {
        let first = s.all(".stack .piece-one")[0];
        s.press_with(first, PointerButton::Primary);
        s.run(1_000.0);
    }
    let list = s.one(".centre-scroll");
    let (x, y) = s.middle(list);
    BUILT.set(0);
    PICTURED.take();
    for n in 0..240 {
        let (phase, mods) = (ScrollPhase::default(), Modifiers::default());
        let dy = if n % 20 < 10 { 1.0 } else { -1.0 } * if n < 120 { 24.0 } else { 280.0 };
        each(&mut s, InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum: phase, mods });
    }
}

/// The lead: "how many rows are built and how many pictures are asked for while ten thousand scroll by, the same as with a
/// hundred". No slow computer changes these.
#[test]
fn ten_thousand_scroll_like_a_hundred() {
    let counts = |many: usize| {
        let mut there = 0;
        scrolls(many, |s, wheel| {
            s.does(wheel);
            s.frame_at(s.now + 1000.0 / 120.0);
            there = there.max(s.all(".piece").len());
        });
        (there, BUILT.get(), PICTURED.take().len())
    };
    let (few, many) = (counts(100), counts(10_000));
    println!("there at once, built, pictures: a hundred {few:?}, ten thousand {many:?}");
    assert_eq!((few.0, few.1), (many.0, many.1), "there at once, and built");
    assert!(many.0 <= 60, "{} cards at once", many.0);
    // Which ones get theirs hangs on how soon a file is read. None that never came near is among them.
    assert!((1..=many.0 * 3).contains(&many.2), "{} pictures, and {} with a hundred", many.2, few.2);
}

/// What one picture takes, the half and the 95th of 240, of the window without the card.
#[test]
#[ignore = "measures, and draws each picture"]
fn how_long_ten_thousand_take_to_scroll() {
    let takes = |many: usize| {
        let (mut took, mut lays) = (vec![], vec![]);
        scrolls(many, |s, wheel| {
            let it = s.moment_of(|s| s.does(wheel));
            took.push(it.works);
            lays.push(it.lays);
        });
        took.sort_by(f64::total_cmp);
        lays.sort_by(f64::total_cmp);
        format!("p50 {:.2} ms, p95 {:.2} ms, of it style and layout {:.2} ms", took[120], took[227], lays[227])
    };
    let says = format!("a hundred: {}; ten thousand: {}", takes(100), takes(10_000));
    println!("{says}");
    crate::tests::notes("library-ten-thousand", &says);
}

/// `NOVA_LIBRARY=<file> cargo test --release -- --ignored --exact control::tests::library::how_long_the_library_takes`
#[test]
#[ignore = "measures, on an idle computer"]
fn how_long_the_library_takes() {
    let mut said = String::new();
    // All of one session, and ten of each.
    for (many, of_each) in [(200, 200), (1_000, 1_000), (10_000, 10_000), (1_000, 10), (10_000, 10)] {
        let (mut s, _) = talk();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let mut all = things(&mut s, many);
        for (n, its) in all.chunks_mut(of_each).enumerate().skip(1) {
            let (thing, from) = (ThingId::new(), format!("Session {n}"));
            its.iter_mut().for_each(|it| (it.thing, it.from) = (thing, from.clone()));
        }
        library(&mut s, &all, many);
        s.run(1_000.0);
        let list = s.one(".centre-scroll");
        let (x, y) = s.middle(list);
        for (what, by) in [("slowly", 24.0), ("fast", 400.0), ("as fast as it goes", 4_000.0)] {
            let (mut whole, mut works) = (vec![], vec![]);
            for n in 0..240 {
                let (phase, mods) = (ScrollPhase::default(), Modifiers::default());
                let dy = if n < 120 { by } else { -by };
                s.pictures.invalidate();
                let it = s.moment_of(|s| {
                    s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum: phase, mods })
                });
                whole.push(it.works + it.draws);
                works.push(it.works);
            }
            whole.sort_by(f64::total_cmp);
            works.sort_by(f64::total_cmp);
            said += &format!(
                "library {many} by {of_each} {what}: p50 {:.2} p95 {:.2} most {:.2} ms, without drawing p95 {:.2} ms\n",
                whole[120], whole[227], whole[239], works[227]
            );
        }
        if s.all(".stack").is_empty() {
            continue;
        }
        s.window.ui.scroll_to(list, 0.0, 0.0, stencil_ui::ScrollBehavior::Auto);
        s.run(1_000.0);
        for what in [".stack .piece-one", ".stack-close"] {
            let it = s.all(what)[0];
            let it = s.moment_of(|s| s.press_with(it, PointerButton::Primary));
            said += &format!("library {many} by {of_each} press on {what}: {:.2} ms without drawing\n", it.works);
        }
    }
    println!("{said}");
    if let Some(to) = std::env::var_os("NOVA_LIBRARY") {
        std::fs::write(to, said).unwrap();
    }
}
