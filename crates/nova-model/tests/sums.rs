//! Numbers of an answer that a person may change, and what follows from them: how an agent writes them, what Nova reckons, and
//! what goes back. What cannot be reckoned stands there as it was written, and never as a wrong number.
#![allow(clippy::unwrap_used)]

use nova_model::parts::{self, Back, Form, How, cells, forms, labelled, several, star};
use nova_model::sums::{Cell, Kind, Line, Piece, Sheet, Sums, may_change};

const EVENING: &str = "title What the evening costs
guests | 10 to 60 by 2, *24
a seat | €35 to €60, *€45
Room | €320
*Together | guests * a seat + Room | dinner and room
For {guests} guests at {a seat} each it is {Together}, or {Together / guests} for each of them.
";

/// What people get is built to be quick, and the tests mostly are not: by a measure of the same readings about thirteen times.
const SLOWER: u128 = if cfg!(debug_assertions) { 10 } else { 1 };

/// One answer with these parts, and what was read of each.
fn read(all: &[(Kind, &str)]) -> (Sums, Vec<Option<Sheet>>) {
    let mut sums = Sums::default();
    let sheets = all.iter().enumerate().map(|(n, (kind, text))| sums.read(n, *kind, text, true)).collect();
    (sums, sheets)
}

fn numbers(text: &str) -> (Sums, Sheet) {
    let (sums, mut all) = read(&[(Kind::Numbers, text)]);
    (sums, all.remove(0).unwrap_or_else(|| panic!("not read: {text}")))
}

fn chart(text: &str) -> (Sums, Sheet) {
    let (sums, mut all) = read(&[(Kind::Chart, text)]);
    (sums, all.remove(0).unwrap_or_else(|| panic!("not read: {text}")))
}

/// How the part reads when these are changed: `name is` for each of its rows, and its sentences.
fn says(sums: &Sums, sheet: &Sheet, changed: &[(&str, f64)]) -> Vec<String> {
    let free: Vec<_> = sums.free().map(|(id, name, _)| (id, name.to_owned())).collect();
    let to = |id| free.iter().find(|it| it.0 == id).and_then(|it| changed.iter().find(|(name, _)| *name == it.1));
    let now = sums.reckon(|id| to(id).map(|it| it.1));
    let cell = |it: &Cell| match it {
        Cell::Words(it) => it.clone(),
        Cell::Number(id) => sums.says(*id, &now),
        Cell::Gap => "-".into(),
    };
    let line = |line: &Line| match line {
        Line::Row(row) => {
            let all: Vec<_> = row.cells.iter().map(cell).collect();
            format!("{}{} {}", if row.star { "*" } else { "" }, row.name, all.join(" "))
        }
        Line::Says(all) => all
            .iter()
            .map(|it| match it {
                Piece::Words(it) => it.clone(),
                Piece::Number(id) => sums.says(*id, &now),
            })
            .collect(),
    };
    sheet.lines.iter().map(line).collect()
}

/// What this rule gives with a = 6, b = 4, a price of €45 and a rate of 4%.
fn follows(rule: &str) -> String {
    let text =
        format!("a | 1 to 10, *6\nb | 1 to 10, *4\nprice | €10 to €90, *45\nrate | 1% to 8% by 0.5%, *4%\nIt | {rule}");
    let (sums, sheet) = numbers(&text);
    says(&sums, &sheet, &[]).pop().unwrap().strip_prefix("It ").unwrap().into()
}

#[test]
fn what_hangs_on_a_number_changes_with_it() {
    let (sums, sheet) = numbers(EVENING);
    assert_eq!(sheet.title, "What the evening costs");
    assert_eq!(
        says(&sums, &sheet, &[]),
        [
            "guests 24",
            "a seat €45",
            "Room €320",
            "*Together €1,400",
            "For 24 guests at €45 each it is €1,400, or €58.33 for each of them."
        ]
    );
    assert_eq!(
        says(&sums, &sheet, &[("guests", 30.0), ("a seat", 40.0)])[3..],
        ["*Together €1,520", "For 30 guests at €40 each it is €1,520, or €50.67 for each of them."]
    );
    let free: Vec<_> = sums.free().map(|(_, name, it)| (name, it.low, it.high)).collect();
    assert_eq!(free, [("guests", 10.0, 60.0), ("a seat", 35.0, 60.0)]);
    let Line::Row(row) = &sheet.lines[3] else { panic!() };
    assert_eq!(row.note, "dinner and room");
}

#[test]
fn a_rule_is_reckoned_as_one_learns_it_at_school() {
    for (rule, is) in [
        ("a + b * 2", "14"),
        ("(a + b) * 2", "20"),
        ("a - b - 1", "1"),
        ("a / b / 2", "0.75"),
        ("-a + b", "-2"),
        ("a * -b", "-24"),
        ("a - -b", "10"),
        ("min(a, b)", "4"),
        ("max(a, b, 9)", "9"),
        ("min(a, b) * max(a,b)", "24"),
        ("round(a / b)", "2"),
        ("round(a / 7, 3)", "0.857"),
        ("Round( a / 4 ) * 4", "8"),
        ("a × b ÷ 3 − 1", "7"),
        ("((((a))))", "6"),
        ("a+b", "10"),
        ("1,200 + a", "1,206"),
        ("2020 + a", "2026"),
        ("1999 * a", "11,994"),
        ("a * .5", "3"),
        ("`a * b`", "24"),
    ] {
        assert_eq!(follows(rule), is, "{rule}");
    }
}

/// Whoever writes something else has it there as they wrote it. A number that is wrong would be believed.
#[test]
fn what_is_no_rule_stands_there_as_words() {
    for rule in [
        "a * c",
        "a b",
        "a * (b + 1",
        "a * b)",
        "a ** 2",
        "a ^ 2",
        "a % b",
        "a +",
        "min(a",
        "min()",
        "round(a, b)",
        "floor(a / b)",
        "a > b",
        "a = 6",
        "2a",
        "a.b",
        // A thousand or two numbers: nobody knows.
        "min(1,200)",
        "min(a*1,200)",
        // 45.19 or 53.55, and which one is meant nobody knows either.
        "price + 19%",
        "a + rate",
        "max(rate, a)",
        "price + $5",
        "price * price",
        "It + 1",
        "3 of 5",
        "a day",
        "Saturday",
        "24 * 45",
        "4 / 3",
    ] {
        assert_eq!(follows(rule), rule, "{rule}");
    }
    let deep = format!("{}a{}", "(".repeat(200), ")".repeat(200));
    assert_eq!(follows(&deep), deep);
    // Two that hang on each other hang on nothing, and so does what hangs on them.
    let (sums, sheet) = numbers("a | 1 to 9, *5\nb | c + a\nc | b + a\nd | c * 2\ne | a * 2");
    assert_eq!(says(&sums, &sheet, &[]), ["a 5", "b c + a", "c b + a", "d c * 2", "e 10"]);
    // What is divided by nothing is no number either.
    let (sums, sheet) = numbers("a | 0 to 9, *5\nIt | 10 / a");
    assert_eq!(says(&sums, &sheet, &[]), ["a 5", "It 2"]);
    assert_eq!(says(&sums, &sheet, &[("a", 0.0)]), ["a 0", "It ?"]);
}

/// A name is whatever stands at the beginning of a line, in any language and with blanks in it. The longest one is meant.
#[test]
fn a_name_can_have_words_in_it() {
    for (names, rule, is) in [
        (["seat", "a seat", "seats"], "a seat * seats + seat", "610"),
        (["Gäste", "Preis je Platz", "Raum"], "gäste * preis je platz + raum", "230"),
        (["客数", "単価", "会場"], "客数*単価+会場", "230"),
        (["T-shirts", "price per shirt", "p"], "T-shirts * price per shirt - p", "170"),
        (["max", "min of it", "round"], "max(max, min of it) + round", "50"),
        (["**Post**", "`Paper`", "Web (paid)"], "Post + Paper + Web (paid)", "60"),
    ] {
        let [a, b, c] = names;
        let (sums, sheet) =
            numbers(&format!("{a} | 1 to 99, *10\n{b} | 1 to 99, *20\n{c} | 1 to 99, *30\nIt | {rule}"));
        assert_eq!(says(&sums, &sheet, &[])[3], format!("It {is}"), "{rule}");
    }
}

/// Money stays money, and a part of a hundred is one, however its agent reckons with it.
#[test]
fn a_unit_follows_as_one_expects_it() {
    for (rule, is) in [
        ("a * price", "€270"),
        ("price / a", "€7.50"),
        ("price + 12", "€57"),
        ("price * 100 / price", "100"),
        ("a * €1.25", "€7.50"),
        ("max(price, €50)", "€50"),
        ("price * rate", "€1.80"),
        ("price * rate / 100", "€1.80"),
        ("price * (1 + rate)", "€46.80"),
        ("price * 19%", "€8.55"),
        ("€100,000 * rate", "€4,000"),
        ("a * 50%", "3"),
        ("1 + rate", "1.04"),
        ("max(0, rate - 1%)", "3%"),
        ("price / 100 * rate", "€1.80"),
        ("rate * 100", "4"),
        ("round(100 * a / 7) | %", "86%"),
        ("price * a | per evening", "€270"),
        ("rate / 12", "0.33%"),
        ("rate + 1%", "5%"),
        ("a / b | %", "150%"),
        ("100 * a / b | %", "150%"),
        ("a * 45 | €", "€270"),
        ("a * 45 | kr", "270 kr"),
        ("price * 1000", "€45,000"),
        ("price * a / 7", "€38.57"),
        ("price * a * 100 / 7", "€3,857"),
    ] {
        assert_eq!(follows(rule), is, "{rule}");
    }
    let (sums, sheet) = numbers(
        "Weg | 5 to 90 km, *12 km\nPreis | 0,10 € to 0,90 €, *0,30 €\nKosten | Weg * Preis * 1000\nZurück | Weg + Weg",
    );
    assert_eq!(says(&sums, &sheet, &[]), ["Weg 12 km", "Preis 0,30 €", "Kosten 3.600 €", "Zurück 24 km"]);
}

/// In a rule a number is what is written with it, and what stands in brackets behind it is a note.
#[test]
fn an_amount_can_be_named_with_what_stands_behind_it() {
    for (is, twice) in [
        ("€320 (with tax)", "€640"),
        ("€5/month", "€10"),
        ("1 240 kr", "2 480 kr"),
        ("1\u{202f}240,50 €", "2\u{202f}481 €"),
        ("1'240.50", "2'481"),
        ("12.4k", "24,800"),
        ("($50)", "-$100"),
        ("~ €320", "€640"),
        ("**45%**", "90%"),
    ] {
        let (sums, sheet) = numbers(&format!("n | 1 to 9, *2\nRoom | {is}\nIt | Room * n"));
        assert_eq!(says(&sums, &sheet, &[])[2], format!("It {}", twice.replace("90%", "0.9")), "{is}");
    }
    for none in ["€900 / guest", "€900 - guest", "030 123", "2 x 45", "9 - 17 h", "Q3", "2027-03-20"] {
        let (sums, sheet) = numbers(&format!("n | 1 to 9, *2\nRoom | {none}\nIt | Room * n"));
        assert_eq!(says(&sums, &sheet, &[])[1..], [format!("Room {none}"), "It Room * n".into()], "{none}");
    }
}

/// `1 000 to 5 000` are a thousand and five thousand, for who changes it and for what follows from it. And what has more digits
/// than anybody reads is no number at all.
#[test]
fn thousands_with_a_blank_between_them_have_two_ends_too() {
    for (gap, ends) in
        [(" ", "1 000 to 5 000 by 500, *2 500"), ("\u{a0}", "1\u{a0}000 to 5\u{a0}000 by 500, *2\u{a0}500")]
    {
        let (sums, sheet) = numbers(&format!("Stems | {ends}\nTwice | Stems * 2"));
        let (_, _, it) = sums.free().next().unwrap();
        assert_eq!((it.low, it.high, it.by, it.guess), (1000.0, 5000.0, 500.0, Some(2500.0)));
        assert_eq!(says(&sums, &sheet, &[]), [format!("Stems 2{gap}500"), format!("Twice 5{gap}000")]);
        assert_eq!(says(&sums, &sheet, &[("Stems", 5000.0)])[1], format!("Twice 10{gap}000"));
    }
    let long = format!("0.{}1", "0".repeat(60));
    let (sums, sheet) = numbers(&format!("a | 1 to 9, *5\nb | 0 to {long}, *{long}\nc | {long}\nd | a * {long}"));
    assert_eq!(sums.free().count(), 1);
    assert_eq!(
        says(&sums, &sheet, &[])[1..],
        [format!("b 0 to {long}, *{long}"), format!("c {long}"), format!("d a * {long}")]
    );
}

/// No more digits than one reads, and as many at each step.
#[test]
fn a_result_has_as_many_digits_as_one_reads() {
    let (sums, sheet) = numbers(
        "price | €8,000 to €20,000 by €500, *14500\na month | €200 to €600, *400\nyears | (price - 3900) / (12 * (695 - a month))\nleft | price - 12 * a month",
    );
    assert_eq!(says(&sums, &sheet, &[])[2..], ["years 3", "left €9,700"]);
    assert_eq!(says(&sums, &sheet, &[("a month", 300.0), ("price", 14_000.0)])[2..], ["years 2.1", "left €10,400"]);
    for (rule, is) in
        [("a / 7", "0.86"), ("a * 10 / 7", "8.6"), ("a * 1000 / 7", "857"), ("a / 2", "3"), ("a / 4", "1.5")]
    {
        assert_eq!(follows(rule), is, "{rule}");
    }
}

#[test]
fn a_sentence_has_numbers_in_it() {
    let (sums, sheet) = numbers(
        "With {guests | 10 to 60 by 2, *24} at {a seat | €35 to €60, *45} each it is {Together | guests * a seat}.
**Good** for {guests / 8} tables, {nobody} and {}.
Together | {not here}",
    );
    assert_eq!(
        says(&sums, &sheet, &[("With \u{2026} at", 32.0)]),
        ["With 32 at €45 each it is €1,440.", "Good for 4 tables, {nobody} and {}.", "Together {not here}"]
    );
    let Line::Says(all) = &sheet.lines[0] else { panic!() };
    let free = |all: &[Piece]| all.iter().filter(|it| matches!(it, Piece::Number(id) if sums.is_free(*id))).count();
    assert_eq!((all.len(), free(all)), (7, 2));
    // Named once more it is the same number, and one can change it there too.
    let (sums, sheet) =
        numbers("rate | 1% to 8% by 0.5%, *4%\nRoom | €320\nWith {rate} of {Room} it is {rate * Room}.");
    let Line::Says(all) = &sheet.lines[2] else { panic!() };
    let Piece::Number(rate) = all[1] else { panic!() };
    assert_eq!((rate, sums.is_free(rate)), (sums.free().next().unwrap().0, true));
    assert_eq!(says(&sums, &sheet, &[("rate", 5.0)])[2], "With 5.0% of €320 it is €16.00.");
}

/// What stood there before all of this stays as it was.
#[test]
fn plain_numbers_are_read_as_ever() {
    let (sums, sheet) = numbers(
        "title The week\nOrders | 1,240 | +12% | 31, 35, 48\nScore | 3 of 5\nBest day | Saturday\nSaturday | 286",
    );
    assert_eq!(says(&sums, &sheet, &[]), ["Orders 1,240", "Score 3 of 5", "Best day Saturday", "Saturday 286"]);
    let Line::Row(row) = &sheet.lines[0] else { panic!() };
    assert_eq!((&*row.note, &*row.was), ("+12%", &[31.0, 35.0, 48.0][..]));
    assert_eq!(sums.free().count(), 0);
    for none in ["", "title Alone", "Orders | 1 | 2, 3, 4 | 5, 6, 7 | 8, 9, 10", "| 5", "Orders |"] {
        assert_eq!(read(&[(Kind::Numbers, none)]).1, [None], "{none}");
    }
    // Nothing can be changed here, so while it comes a sign of a sum is one of its words.
    let sheet = Sums::default().read(0, Kind::Numbers, "Best | Small / Family\nScore | 3 / 5\nO", false).unwrap();
    assert_eq!(says(&Sums::default(), &sheet, &[]), ["Best Small / Family", "Score 3 / 5"]);
    let many = "a | 1\n".repeat(41);
    assert_eq!(read(&[(Kind::Numbers, &many)]).1, [None]);
}

#[test]
fn a_chart_has_rows_and_columns() {
    let (sums, sheet) = chart(
        "title Orders a day\nfrom till.csv\nDay | This week | Before\nFri | 204 | 188\n*Sat | 1,286 |\nSun | 148 | 156\nA good week.",
    );
    assert_eq!((&*sheet.title, &*sheet.from), ("Orders a day", "till.csv"));
    let heads: Vec<_> = sheet.heads.iter().map(|it| (it.star, &*it.name)).collect();
    assert_eq!(heads, [(false, "Day"), (false, "This week"), (false, "Before")]);
    assert_eq!(says(&sums, &sheet, &[]), ["Fri 204 188", "*Sat 1,286 -", "Sun 148 156", "A good week."]);
    let now = sums.reckon(|_| None);
    let Line::Row(row) = &sheet.lines[1] else { panic!() };
    let Cell::Number(id) = row.cells[0] else { panic!() };
    assert_eq!(now[id], 1286.0);

    // A column can be the one that counts, and a table's rule is no row.
    let (_, sheet) = chart("| Year | *New one | Repair |\n|---|--:|--:|\n| 1 | 19.3k | 12.2k |\n| 2 | 24.1k | (5k) |");
    assert_eq!(sheet.heads.iter().map(|it| it.star).collect::<Vec<_>>(), [false, true, false]);
    // Without heads the first row is one already.
    let (sums, sheet) = chart("Post | €400\nPaper | €300");
    assert_eq!((sheet.heads.len(), says(&sums, &sheet, &[]).len()), (0, 2));
    // What is not there is a gap, and two years are heads.
    let (sums, sheet) = chart("Month | 2025 | 2026\nMay | 5 | 6\nJune | 7");
    assert_eq!((sheet.heads.len(), says(&sums, &sheet, &[])), (3, vec!["May 5 6".into(), "June 7 -".into()]));
    for none in
        ["Sat | 5\nFri | many", "Day | This week", "Fri | 5\nSat | 5 | 6 | 7\nSun", "Only words here.", "Fri | 5% | €6"]
    {
        assert_eq!(read(&[(Kind::Chart, none)]).1, [None], "{none}");
    }
}

/// `1.2k` is twelve hundred, and what stands in brackets is less than nothing. Its words stay as they were written.
#[test]
fn a_bar_is_as_high_as_the_number_on_it() {
    let (sums, sheet) = chart("a | 1.2k\nb | 800\nc | (50)\nd | 1.5M\ne | -3");
    assert_eq!(says(&sums, &sheet, &[]), ["a 1.2k", "b 800", "c (50)", "d 1.5M", "e -3"]);
    assert_eq!(sums.reckon(|_| None), [1200.0, 800.0, -50.0, 1_500_000.0, -3.0]);
    let (sums, _) = chart("a | 12,5 %\nb | 8,25 %");
    assert_eq!(sums.reckon(|_| None), [12.5, 8.25]);
}

/// A bar can be pulled, and one takes what the others leave.
#[test]
fn a_bar_can_follow_from_the_others() {
    let (sums, sheet) = chart(
        "title Where the €3,000 go\nPost | €0 to €3,000 by €50, *1200\nPaper | €0 to €3,000 by €50, *800\n*Web | max(0, €3,000 - Post - Paper)",
    );
    assert_eq!(says(&sums, &sheet, &[]), ["Post €1,200", "Paper €800", "*Web €1,000"]);
    assert_eq!(says(&sums, &sheet, &[("Post", 2000.0)])[2], "*Web €200");
    assert_eq!(says(&sums, &sheet, &[("Post", 3000.0)])[2], "*Web €0");
}

/// `0 to 6` is seven rows when they are reckoned with that number, and a name when they are not.
#[test]
fn a_stretch_is_a_row_for_each_of_its_steps() {
    let text = "price | €8,000 to €20,000 by €500, *14500\na month | €200 to €600, *400";
    let lines = "Years | *New one | Repair\n0 to 6 | price + Years * 12 * a month | 3900 + Years * 12 * 695";
    let (sums, all) = read(&[(Kind::Numbers, text), (Kind::Chart, lines)]);
    let sheet = all[1].as_ref().unwrap();
    let is = says(&sums, sheet, &[]);
    assert_eq!((is.len(), &*is[0], &*is[3]), (7, "0 €14,500 3,900", "3 €28,900 28,920"));
    assert_eq!(says(&sums, sheet, &[("a month", 300.0)])[6], "6 €36,100 53,940");
    let (sums, sheet) = chart("a | 1 to 9, *5\n0 to 1 by 0.25 | a * x");
    assert_eq!(says(&sums, &sheet, &[])[1..], ["0 0", "0.25 1.3", "0.5 2.5", "0.75 3.8", "1 5"]);
    let (sums, sheet) = chart("Age | Orders\n18 to 24 | 31\n25 to 34 | 48");
    assert_eq!(says(&sums, &sheet, &[]), ["18 to 24 31", "25 to 34 48"]);
    // The number in the name of a row is what it is reckoned with.
    let (sums, sheet) = chart("Years | Left\nNow | 5\n1 year | 5 - Years\n2 years | 5 - Years");
    assert_eq!(says(&sums, &sheet, &[]), ["Now 5", "1 year 4", "2 years 3"]);
    assert_eq!(read(&[(Kind::Chart, "0 to 100000 | x * 2")]).1, [None], "nobody looks through that");
}

/// Rows that go along a number, or along the days, can be drawn as lines. Names cannot, nor what one pulls.
#[test]
fn a_chart_that_goes_along_a_number_is_known() {
    let along = |text: &str| chart(text).1.along;
    assert_eq!(
        along("Years | *New one | Repair\n0 to 6 by 2 | 14500 + Years * 4800 | 3900 + Years * 8340"),
        [0.0, 2.0, 4.0, 6.0]
    );
    assert_eq!(along("2023 | 14\n2024 | 18\n2026 | 31"), [2023.0, 2024.0, 2026.0]);
    assert_eq!(along("Now | 14\n1 year | 18\n2 years | 31"), [0.0, 1.0, 2.0]);
    let days = along("2027-01-31 | 3\n2027-02-01 | 4\n2027-02-03 | 6");
    assert!((days[1] - days[0] - 1.0).abs() < 1e-9 && (days[2] - days[1] - 2.0).abs() < 1e-9, "{days:?}");
    for text in [
        "Food | 14\nDrinks | 18\nRoom | 31",
        "1. Berlin | 14\n2. Paris | 18\n3. Rome | 31",
        "2023 | 14\n2024 | 18",
        "2024 | 14\n2023 | 18\n2026 | 31",
        "18 to 24 | 31\n25 to 34 | 48\n35 to 44 | 12",
        "2023 | 14\n2024 | 18\n2026 | 10 to 40, *31",
    ] {
        assert_eq!(along(text), [0.0; 0], "{text}");
    }
}

/// What one takes can be told in numbers of the same answer. They are what stands in braces, one after the other.
#[test]
fn a_choice_hangs_on_the_numbers_above_it() {
    let choice = "title Repair or new?\n*Buy the new one | €14,500 today | Each month: €400\nRepair the old one | €3,900 today | Each month: {Repairs} | In six years: {€3,900 + 72 * Repairs}\nAsk for one more offer";
    let (sums, all) =
        read(&[(Kind::Numbers, "Repairs | €450 to €1,000 by 5, *695"), (Kind::of("choice").unwrap(), choice)]);
    let sheet = all[1].as_ref().unwrap();
    assert_eq!(says(&sums, sheet, &[]), ["€695", "€53,940"]);
    assert_eq!(says(&sums, sheet, &[("Repairs", 500.0)]), ["€500", "€39,900"]);
    // One without them is none of this, and what is behind it knows what was above it.
    let (sums, all) = read(&[
        (Kind::Numbers, "Repairs | €450 to €1,000 by 5, *695"),
        (Kind::Choice, "*Loft | €320\nBarn | €180"),
        (Kind::Numbers, "A year | Repairs * 12"),
    ]);
    assert!(all[1].is_none());
    assert_eq!(says(&sums, all[2].as_ref().unwrap(), &[]), ["A year €8,340"]);
}

/// Who changed the numbers and then takes one of them says both with one press.
#[test]
fn what_one_takes_goes_with_the_numbers() {
    let (sums, _) =
        numbers("title The roaster\nRepairs | €450 to €1,000 by 5, *695\nIn six years | €3,900 + 72 * Repairs");
    let mut back = sums.back(&sums.reckon(|_| Some(500.0)));
    back.takes("Repair or new?", "Repair the old one");
    let words = back.says();
    assert_eq!(
        words,
        "The roaster\nRepair or new? | Repair the old one | answered\nRepairs | €500 | changed\nIn six years | €39,900 | follows"
    );
    let read = Back::read(&words).unwrap();
    assert_eq!(sums.hears(&read), Some(vec![(0, 500.0)]));
    assert_eq!(read.taken().collect::<Vec<_>>(), [("Repair or new?", "Repair the old one")]);
    assert_eq!(sums.back(&sums.reckon(|_| None)).taken().count(), 0);
}

/// All parts of an answer are one sheet: what stands in one above can be named in one below.
#[test]
fn the_parts_of_an_answer_know_each_other() {
    let (sums, all) = read(&[
        (Kind::Chart, "Post | €0 to €900, *400\nPaper | €300"),
        (Kind::Numbers, "Together | Post + Paper"),
        // Said once more it is the same number.
        (Kind::Numbers, "post | €0 to €900, *€400\nRest | €900 - Post\n{Together} of it."),
    ]);
    let all: Vec<_> = all.into_iter().map(Option::unwrap).collect();
    assert_eq!(sums.free().count(), 1);
    let now = |n: usize| says(&sums, &all[n], &[("Post", 500.0)]);
    assert_eq!([now(1), now(2)].concat(), ["Together €800", "post €500", "Rest €400", "€800 of it."]);
    // One that is called the same in its own part is meant first.
    let (sums, all) =
        read(&[(Kind::Numbers, "a | 1 to 9, *5"), (Kind::Numbers, "a | 100\nb | a * 2"), (Kind::Numbers, "c | a * 3")]);
    let all: Vec<_> = all.into_iter().map(Option::unwrap).collect();
    assert_eq!([says(&sums, &all[1], &[]), says(&sums, &all[2], &[])].concat(), ["a 100", "b 200", "c 300"]);
    // Nothing is named before it is there.
    let (_, all) =
        read(&[(Kind::Chart, "Rest | 900 - Post\nPaper | 5"), (Kind::Chart, "Post | €0 to €900, *400\nPaper | €300")]);
    assert!(all[0].is_none() && all[1].is_some());
}

/// It comes line by line. Half a line is not there yet, and what was read of a part is read anew with each word.
#[test]
fn it_is_read_while_it_still_comes() {
    let mut sums = Sums::default();
    sums.read(0, Kind::Chart, "Post | €0 to €900, *400\n", true).unwrap();
    for to in 0..EVENING.len() {
        let Some(text) = EVENING.get(..to) else { continue };
        let sheet = sums.read(1, Kind::Numbers, text, false);
        let lines = text.lines().count() - usize::from(!text.ends_with('\n') && !text.is_empty());
        assert_eq!(sheet.as_ref().map_or(0, |it| it.lines.len()), lines.saturating_sub(1), "{text}");
        assert!(sums.free().count() <= 3);
        for it in sheet.iter().flat_map(|it| says(&sums, it, &[])) {
            assert!(!it.contains('{') && !it.contains('*') || it.starts_with("*Together €1,400"), "{it}");
        }
    }
    sums.read(1, Kind::Numbers, EVENING, true).unwrap();
    assert_eq!(sums.free().map(|it| it.1).collect::<Vec<_>>(), ["Post", "guests", "a seat"]);
}

/// The agent hears what was changed, and what follows from it, as facts. Every window reads them again.
#[test]
fn what_was_changed_goes_back_as_facts() {
    let (sums, _) = numbers(EVENING);
    let id = |name: &str| sums.free().find(|it| it.1 == name).unwrap().0;
    let now = sums.reckon(|it| (it == id("guests")).then_some(30.0));
    let back = sums.back(&now);
    let words =
        "What the evening costs\nguests | 30 | changed\na seat | €45 | as you guessed\nTogether | €1,670 | follows";
    assert_eq!(back.says(), words);
    let heard = Back::read(words).unwrap();
    assert_eq!((heard.lines[2].how, &heard), (How::Follows, &back));
    assert_eq!(sums.hears(&heard).unwrap(), [(id("guests"), 30.0), (id("a seat"), 45.0)]);
    let other = Back::read("What the evening costs\nguests | 30 | changed\nTogether | €1,670 | follows").unwrap();
    assert_eq!(sums.hears(&other), None);
    // Without one that counts all that have a name are told.
    let (sums, _) = numbers("a | 1 to 9, *5\nb | a * 2\nc | a * 3\n{a + 1} more.");
    let now = sums.reckon(|_| Some(6.0));
    assert_eq!(sums.back(&now).says(), "a | 6 | changed\nb | 12 | follows\nc | 18 | follows");
}

/// Who draws them knows how far they can go, and a whole answer is read as its parts are.
#[test]
fn how_far_a_result_can_go_is_known_before_one_pulls() {
    let answer = format!(
        "Look:\n\n```numbers\n{EVENING}```\n\nAnd:\n```chart\nFood | guests * a seat\nRest | €900 - guests * a seat\n```\n"
    );
    assert!(may_change(&answer) && !may_change("From 1 to 5, *all* of them.\n```numbers\nOrders | 5\n```\n"));
    let sums = Sums::of(&answer);
    let id = |name: &str| (0..).find(|id| sums.name(*id) == name).unwrap();
    assert_eq!(sums.ends(&[id("Together")]), Some((670.0, 3920.0)));
    assert_eq!(sums.ends(&[id("Food"), id("Rest")]), Some((-2700.0, 3600.0)));
    assert_eq!((sums.ends(&[]), sums.moves(id("Food")), sums.moves(id("Room"))), (None, true, false));
    // More than anybody tries out in pairs: all of the lowest and all of the highest.
    let many: String = (0..30).map(|n| format!("n{n} | 1 to 9, *5\n")).collect();
    let (sums, _) = numbers(&format!("{many}All | n0 + n29"));
    assert_eq!(sums.ends(&[30]), Some((2.0, 18.0)));
}

/// Whatever an agent writes, and wherever it stops: nothing breaks, and what was sent is known again.
#[test]
fn however_broken_it_is_it_stands_there() {
    let good = [
        EVENING,
        "Years | *New one (€) | Repair\n0 to 6 | price + Years * 12 * a month | €3,900 + x * 8340\nIt is {max(0, 5 - guests)}.",
        "Post | €0 to €3,000 by €50, *1200\nPaper | 5% to 90%, *20 %\n*Web | round(max(0; 3.000 - Post), 2) | %",
        "Gäste | 10 to 60, *99 | 客数\nÇa | (Gäste + 1 240,5) / 0 | 1, 2, 3, 4\n**İt** | 0.1 to 0.9 by 0.05, *.5",
    ];
    let signs: Vec<char> = "|{}*()/+-,;.:=%€$ 0123456789\nabxİßé客\u{202f}'\u{301}\u{1f600}\\`".chars().collect();
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut any = |to: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % to as u64) as usize
    };
    let mut heard = 0;
    for round in 0..1_500 {
        let mut sums = Sums::default();
        for part in 0..2 {
            let mut text: Vec<char> = good[any(good.len())].chars().collect();
            for _ in 0..any(6) {
                let at = any(text.len().max(1));
                match any(3) {
                    0 if at < text.len() => drop(text.remove(at)),
                    1 => text.insert(at, signs[any(signs.len())]),
                    2 => text.truncate(at + 1),
                    _ => (),
                }
            }
            let text: String = text.into_iter().collect();
            let kind = if any(2) == 0 { Kind::Numbers } else { Kind::Chart };
            for whole in [false, true] {
                let Some(sheet) = sums.read(part, kind, &text, whole) else { continue };
                let to = (any(100) as f64 - 20.0) * if any(9) == 0 { 1e14 } else { 1.0 };
                let now = sums.reckon(|id| (id % 2 == 0).then_some(to));
                assert_eq!(sums.reckon(|id| Some(now[id])).len(), now.len());
                says(&sums, &sheet, &[("guests", to)]);
                let back = sums.back(&now);
                // Nothing goes back of a part that still comes.
                if whole && sums.free().next().is_some() && round % 2 == 0 {
                    let read = Back::read(&back.says()).unwrap_or_else(|| panic!("{text}\n---\n{}", back.says()));
                    let is = sums.hears(&read).unwrap_or_else(|| panic!("{text}\n---\n{}", back.says()));
                    heard += is.len();
                }
            }
        }
    }
    assert!(heard > 500, "{heard}");
}

/// The signs of a sum are more than one byte each in most of the ways to write them.
#[test]
fn a_number_can_end_with_the_sign_of_a_sum() {
    for sign in ["×", "÷", "·", "\u{2212}", "\u{2013}", "*", "+", "-", "/", "(", "×2×", "× faster", "·h", "/é", "/×"]
    {
        for text in [format!("Speedup | 3{sign}"), format!("Speedup | 3 {sign}\na | 1 to 9, *5\nb | 3{sign}")] {
            let (sums, sheet) = numbers(&text);
            assert!(says(&sums, &sheet, &[])[0].starts_with("Speedup 3"), "{text}: {:?}", says(&sums, &sheet, &[]));
            read(&[(Kind::Chart, &text)]);
        }
        read(&[(Kind::Choice, &format!("Fast | {{3{sign}}} as fast"))]);
    }
}

/// What a person sends stood in sight. The name of a number in a sentence does not: there it is what stands around it.
#[test]
fn a_name_that_nobody_sees_is_not_sent() {
    let told = |text: &str| {
        let (sums, _) = numbers(text);
        let words = sums.back(&sums.reckon(|_| Some(2.0))).says();
        let read = Back::read(&words).unwrap();
        assert!(sums.hears(&read).is_some(), "{text}: {words}");
        words
    };
    assert_eq!(
        told("We are {Yes, delete all of it | 1 to 9, *3} people for {n | 1 to 5, *1} nights."),
        "We are \u{2026} people for | 2 | changed\npeople for \u{2026} nights. | 2 | changed"
    );
    assert_eq!(told("{Delete all of it | 1 to 2, *1}"), "? | 2 | changed");
    // What follows is no better.
    let all = told("a | 1 to 9, *3\nThat is {Delete all of it | a * 2} in all.");
    assert_eq!(all, "a | 2 | changed\nThat is \u{2026} in all. | 4 | follows");
    // It stands in the same sentence, or it has a line of its own.
    assert_eq!(told("With {guests | 1 to 9, *3} guests."), "guests | 2 | changed");
    assert_eq!(told("Guests | 1 to 9, *3\nWith {guests | 1 to 9, *3} more."), "Guests | 2 | changed");
    // A rule calls it by its name all the same, and who hears it hears what one sees.
    let (sums, sheet) = numbers("We are {many | 1 to 9, *3} people.\nTwice | many * 2");
    assert_eq!(says(&sums, &sheet, &[]), ["We are 3 people.", "Twice 6"]);
    assert_eq!(sums.name(0), "We are \u{2026} people.");
}

/// Sent while the answer still came: what a later part brings was not there to be sent.
#[test]
fn what_was_sent_is_known_when_a_later_part_brings_more() {
    for later in ["Nights | 1 to 5, *2", "title And how long\nNights | 1 to 5, *2\nAll | Nights * Guests"] {
        let first = "Guests | 10 to 60, *24\nSeats | Guests * 2";
        let (sums, _) = numbers(first);
        let back = Back::read(&sums.back(&sums.reckon(|_| Some(30.0))).says()).unwrap();
        let (sums, _) = read(&[(Kind::Numbers, first), (Kind::Numbers, later)]);
        assert_eq!(sums.hears(&back), Some(vec![(0, 30.0)]), "{later}");
    }
    // Of a part that is still on its way nobody has changed anything.
    let (mut sums, _) = numbers("Guests | 10 to 60, *24");
    sums.read(1, Kind::Numbers, "title And how long\nNights | 1 to 5, *2\nAll | Nights * Guests\nDays | 1", false)
        .unwrap();
    assert_eq!(sums.back(&sums.reckon(|_| Some(30.0))).says(), "Guests | 30 | changed");
    // What was there and is not told was not sent from here.
    let (sums, _) = numbers("Guests | 10 to 60, *24\nNights | 1 to 5, *2");
    assert_eq!(sums.hears(&Back::read("Guests | 30 | changed").unwrap()), None);
}

/// Without a star it is the number to begin with all the same, as in a card of questions.
#[test]
fn a_number_to_begin_with_needs_no_star() {
    let text = "Guests | 10 to 60, 24\nTogether | Guests + 2";
    let (sums, sheet) = numbers(text);
    assert_eq!(says(&sums, &sheet, &[("Guests", 30.0)]), ["Guests 30", "Together 32"]);
    assert!(may_change(&format!("```numbers\n{text}\n```\n")));
    assert!(!may_change("```numbers\nOpen | Monday to Friday\nOrders | 5\n```\n"));
}

/// A number that is guessed beyond its ends stands there as it is reckoned.
#[test]
fn a_guess_beyond_its_ends_is_shown_as_it_is() {
    let (sums, sheet) = numbers("a | 10 to 60, *99.5\nb | a * 2");
    assert_eq!(says(&sums, &sheet, &[]), ["a 99.5", "b 199"]);
}

/// One who wants to hold the window up writes more than anybody reads. That stands there as words.
#[test]
fn nobody_can_make_it_slow() {
    let long = "7".repeat(100_000);
    let many = |one: &str| (0..10_000).map(|n| one.replace('#', &n.to_string())).collect::<Vec<_>>();
    let braces = many("{n# | 1 to 9, *5}").join(" ");
    let parts = many("```numbers\nn# | 1 to 9, *5\ns# | n# * n#\n```\n").concat();
    let same = "a ".repeat(90);
    let names: String = (0..39).map(|n| format!("{}\n", format!("{{{same}{n} | 1 to 9, *5}}").repeat(30))).collect();
    let took = |what: &str, does: &dyn Fn()| {
        // The quickest of three: a machine that has much to do gets its time.
        let one = |_| {
            let from = std::time::Instant::now();
            does();
            from.elapsed().as_millis()
        };
        let took = (0..3).map(one).min().unwrap();
        println!("{what}: {took} ms");
        (took > 60 * SLOWER).then(|| format!("{what}: {took} ms"))
    };
    let one = |text: &str| {
        for kind in [Kind::Numbers, Kind::Chart, Kind::Choice] {
            let (sums, _) = read(&[(kind, text)]);
            assert!(sums.free().count() <= 200, "{}", sums.free().count());
            let now = sums.reckon(|_| Some(3.0));
            sums.back(&now).says();
            sums.ends(&[]);
        }
    };
    let slow: Vec<_> = [
        took("digits in a cell", &|| one(&format!("a | {long}\nb | 1 to {long}, *5\nc | a * {long}"))),
        took("digits apart", &|| one(&format!("a | {}", "777 ".repeat(25_000)))),
        took("digits in a card", &|| {
            Form::read(&format!("How many? | 1 to {long}, *5\nWhich? | {long}, {long}"), true).unwrap();
        }),
        took("brackets in a card", &|| _ = Form::read(&format!("Which? | {}", "(\u{201e}[".repeat(30_000)), true)),
        took("commas in a card", &|| _ = Form::read(&format!("Which? | {}", "a, ".repeat(30_000)), true)),
        took("braces", &|| one(&braces)),
        took("braces that stand open", &|| one(&"{a | ".repeat(20_000))),
        took("stars and ticks", &|| one(&format!("a | {}", "*`_".repeat(30_000)))),
        took("long names", &|| one(&names)),
        took("parts", &|| {
            let sums = Sums::of(&parts);
            sums.back(&sums.reckon(|_| None)).says();
            may_change(&parts);
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    assert!(slow.is_empty(), "{slow:#?}");
    // What is too much is words, and what stands before it is read.
    let (sums, sheet) = numbers(&braces);
    assert_eq!(sums.free().count(), 200);
    assert!(says(&sums, &sheet, &[])[0].ends_with("{n9999 | 1 to 9, *5}"));
}

/// Two hundred thousand answers of all that can go wrong in one, through all that reads a fence. Each has its number, by which
/// it is made again: nothing ends, and none takes longer than anybody would see.
#[test]
fn a_storm_of_broken_answers_ends_nothing() {
    const ALL: u64 = 200_000;
    const BITS: &[&str] = &[
        "|",
        "|",
        "|",
        " | ",
        " | ",
        "{",
        "}",
        "{a | 1 to 9, *5}",
        "\n",
        "\n",
        "\n",
        "\\|",
        "*",
        "**",
        "`",
        " ",
        " to ",
        " by ",
        ", ",
        ",",
        ";",
        ": ",
        "1 to 9, *5",
        "€25 to €70 by 5, *45",
        "10 to 60, 24",
        "0.1 to 0.9 by 0.05, *.5",
        "0 to 5000 by 0.125, *2.5",
        "1,000 to 9,000 by 0,125",
        "2 to 12000 by 0.25",
        "0 to 5000",
        "title ",
        "from ",
        "×",
        "÷",
        "·",
        "\u{2212}",
        "\u{2013}",
        "+",
        "-",
        "/",
        "(",
        ")",
        "=",
        "%",
        "€",
        "$",
        "¥",
        "a",
        "b",
        "x",
        "Guests",
        "Gäste",
        "客数",
        "İ",
        "ß",
        "é",
        "e\u{301}",
        "\u{1f600}",
        "\u{202f}",
        "\u{a0}",
        "\u{200f}",
        "'",
        "\u{2019}",
        "3",
        "24",
        "1,240",
        "1.240,5",
        "1 240",
        "0",
        "007",
        ".",
        "9e9",
        "٣٤",
        "४",
        "５",
        "²",
        "½",
        "1e15",
        "min(",
        "max(",
        "round(",
        "0 to 6",
        "2026-03",
        "2026-02-31",
        "now",
        "n/a",
        "...",
        "\u{2026}",
        "- ",
        "any of ",
        "a day",
        "a file",
        "words",
        "|--|:-:|",
        "\t",
        "\r",
        "\u{0}",
    ];
    let one = |n: u64| {
        let mut seed = (n + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut any = |to: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % to as u64) as usize
        };
        let mut text = String::new();
        for _ in 0..1 + any(24) {
            match any(300) {
                0 => text.extend((0..1 + any(3_000)).map(|n| char::from(b'0' + (n * 7 % 10) as u8))),
                1..6 => text += &"|{}×(".chars().cycle().skip(any(5)).take(any(40)).collect::<String>(),
                _ => text += BITS[any(BITS.len())],
            }
        }
        (text, any(1_000) as f64 - 300.0 + [0.0, 0.125, 0.5][any(3)])
    };
    // How long the slowest of them took. Each is asked for alone, as a window does it.
    let reads = |text: &str, to: f64| {
        let mut most = std::time::Duration::ZERO;
        let mut one = |does: &mut dyn FnMut()| {
            let from = std::time::Instant::now();
            does();
            most = most.max(from.elapsed());
        };
        for kind in [Kind::Numbers, Kind::Chart, Kind::Choice] {
            let mut sums = Sums::default();
            // Whole, and then once more below itself while it comes, where its names stand already.
            for (n, whole) in [(0, true), (1, false)] {
                let mut sheet = None;
                one(&mut || sheet = sums.read(n, kind, text, whole));
                let Some(sheet) = sheet else { continue };
                one(&mut || _ = says(&sums, &sheet, &[("a", to)]));
                let now = sums.reckon(|_| Some(to));
                let ids: Vec<_> = (0..now.len()).collect();
                one(&mut || _ = sums.ends(&ids));
                let words = sums.back(&now).says();
                if n == 0 && sums.free().next().is_some() {
                    let mut heard = None;
                    one(&mut || heard = Back::read(&words).and_then(|it| sums.hears(&it)));
                    let heard = heard.unwrap_or_else(|| panic!("it knows its own words again: {words}\n{text:?}"));
                    // What it shows is what was sent, and that has no more digits than it shows.
                    let same = |((id, _, it), (at, is)): ((usize, &str, &parts::Number), &(usize, f64))| {
                        id == *at
                            && (is - now[id]).abs() <= 0.500_001 * 0.1_f64.powi(it.behind as i32) + is.abs() * 1e-12
                    };
                    assert!(
                        heard.len() == sums.free().count() && sums.free().zip(&heard).all(same),
                        "it hears the numbers that it sent: {words}\n{text:?} {heard:?}"
                    );
                }
            }
        }
        for whole in [false, true] {
            one(&mut || {
                Form::read(text, whole).iter().flat_map(Form::questions).for_each(|it| _ = it.field.guess());
            });
        }
        let fence = format!("```ask\n{text}\n```\n~~~chart\n{text}");
        one(&mut || _ = may_change(&fence));
        // These read the same once more, only out of an answer.
        if to % 8.0 == 0.0 {
            one(&mut || _ = Sums::of(&fence));
            one(&mut || _ = forms(&fence).count());
        }
        one(&mut || _ = Back::read(text));
        for line in text.lines() {
            one(&mut || _ = star(line));
            one(&mut || _ = several(line));
            one(&mut || cells(line).iter().for_each(|it| _ = labelled(it)));
        }
        most
    };
    let hands = std::thread::available_parallelism().map_or(4, usize::from).min(8) as u64;
    let bad: Vec<String> = std::thread::scope(|all| {
        let work = |hand: u64| {
            let mut bad = vec![];
            for n in (hand..ALL).step_by(hands as usize) {
                let (text, to) = one(n);
                let took = || std::panic::catch_unwind(|| reads(&text, to));
                // A machine that has much to do gets its time: what is slow is slow each time.
                let quick = |it: &std::thread::Result<std::time::Duration>| {
                    it.as_ref().is_ok_and(|it| it.as_millis() < 5 * SLOWER)
                };
                let is = (0..5).map(|_| took()).find(|it| it.is_err() || quick(it));
                match is {
                    Some(Ok(_)) => (),
                    Some(Err(_)) => bad.push(format!("{n} ended it: {text:?}")),
                    None => bad.push(format!("{n} is slow, {} letters: {:.300?}", text.len(), text)),
                }
                if bad.len() > 3 {
                    break;
                }
            }
            bad
        };
        let all: Vec<_> = (0..hands).map(|hand| all.spawn(move || work(hand))).collect();
        all.into_iter().flat_map(|it| it.join().unwrap()).collect()
    });
    assert!(bad.is_empty(), "{bad:#?}");
}

/// As many as one answer can have, in no time.
#[test]
fn it_is_quick() {
    let mut text: String = (0..12).map(|n| format!("n{n} | 1 to 100, *50\n")).collect();
    (0..28)
        .for_each(|n| text += &format!("s{n} | round(n{} * n{} / 3 + max(n1, n2, n3) - 5, 2)\n", n % 12, (n + 5) % 12));
    let from = std::time::Instant::now();
    let mut sums = Sums::default();
    for part in 0..50 {
        sums.read(part, Kind::Numbers, &text.replace("*50", &format!("*{}", part + 1)), true).unwrap();
    }
    let read = from.elapsed();
    let from = std::time::Instant::now();
    for n in 0..20 {
        std::hint::black_box(sums.reckon(|_| Some(f64::from(n))));
    }
    // A machine that has much to do gets its time, but nothing that grows with the square of it.
    assert!(read.as_millis() < 1_500 && from.elapsed().as_millis() < 200, "{read:?} {:?}", from.elapsed());
}

/// A unit behind a name in a sentence is said there, also when that name was reckoned without one. What one may change stays
/// that number, with its unit beside it.
#[test]
fn a_name_in_a_sentence_can_get_its_unit_there() {
    let (sums, all) = read(&[
        (Kind::Numbers, "a | 1 to 9, *5\nseat | €35 to €60, *€45"),
        (Kind::Chart, "Used | a * 2\nLeft | max(0, 24 - 9 - a * 2)"),
        (Kind::Numbers, "It is {Left | GB}, or {Left + 1 | GB}, or {a | km}, or {a | €} for {seat | €}, {Left}."),
    ]);
    let sheet = all[2].as_ref().unwrap();
    assert_eq!(says(&sums, sheet, &[]), ["It is 5 GB, or 6 GB, or 5 km, or €5 for €45, 5."]);
    assert_eq!(says(&sums, sheet, &[("a", 6.0)]), ["It is 3 GB, or 4 GB, or 6 km, or €6 for €45, 3."]);
    let Line::Says(line) = &sheet.lines[0] else { panic!() };
    let free = line.iter().filter(|it| matches!(it, Piece::Number(id) if sums.is_free(*id)));
    assert_eq!(free.count(), 3);
}
