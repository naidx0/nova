//! The Library as 0.0.10 shows it, with the very things of the pictures of the next version.

use std::time::{Duration, Instant};

use nova_desk::View;
use nova_model::{Down, Got, HostId, ItemId, Made, Ms, PROTOCOL, Piece, PieceId, Row, StartId, ThingId, files};

use crate::tests::Screen;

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

/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact control::tests::library::pictures_of_all_types`
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_all_types() {
    use nova_model::{Workspace, WorkspaceId};
    let (mut s, _) = talk();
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
say There."#);
    s.until("shown", |s| s.text().contains("There.") && rests(s));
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

/// Its last words are here before its row says that it is done, and with that the Library is asked for once more.
fn rests(s: &Screen) -> bool {
    let (d, it) = (&s.window.nova.desk, s.window.nova.here().unwrap());
    !d.paper(it).works && d.thing(it).is_some_and(|it| !it.busy())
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

fn talk() -> (Screen, ThingId) {
    let mut s = Screen::new();
    s.say("say Here.");
    // Not the words of the person, which have it, too: those stand there before the turn has begun.
    s.until("it rests", |s| s.says(".answer").contains("Here.") && rests(s));
    let it = s.window.nova.here().unwrap();
    (s, it)
}

fn knows(s: &mut Screen, all: &[Piece], known: usize) {
    let road = s.window.nova.road_for(all[0].thing).unwrap().to_owned();
    let talk = all[0].thing;
    opens(s);
    s.window.nova.act(|d| {
        let mut it = d.thing(talk).unwrap().clone();
        // Later than any other session there: only then it is asked for again.
        (it.touched, it.rev) = (it.touched.max(crate::nova::now()) + 1, it.rev + 1);
        d.hear(&road, Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false });
        d.ask_library();
        // Nobody says which number the question had. Of all of these the engine asked one.
        let got = Got::Library(all[..known].to_vec());
        (1..5_000).for_each(|id| d.hear(&road, Down::Got { id, got: Ok(got.clone()) }));
    });
}
