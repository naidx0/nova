//! One reader for what an agent puts into its answer: what is a part of a line, what is a guess, in every language, and in
//! every moment while it still comes. And for what the person gives back.
#![allow(clippy::unwrap_used)]

use nova_model::parts::{Back, Field, Form, How, Line, One, Question, cells, several, star};

const FIVE: &str = "title Before I begin
Which boxes? | *Small (€18), *Family (€32), Office (€58) | Nine of ten orders were for these two
Order until | a day, *2027-03-20 | The post needs four days before Easter
How many at most? | 20 to 130, *120 | You packed 104 last year
How do they get them? | Pick up, By post, *Both | Last year four of ten were picked up
A picture for the top | a file | Without one I take last year's
";

fn form(text: &str) -> Form {
    Form::read(text, true).unwrap_or_else(|| panic!("no form: {text}"))
}

fn questions(text: &str) -> Vec<Question> {
    let each = |it| if let Line::Asks(it) = it { Some(it) } else { None };
    form(text).lines.into_iter().filter_map(each).collect()
}

fn field(line: &str) -> Field {
    questions(line).remove(0).field
}

fn one(name: &str, note: &str, guess: bool) -> One {
    One { name: name.into(), note: note.into(), guess }
}

fn words(hint: &str, guess: &str) -> Field {
    Field::Words { hint: hint.into(), guess: guess.into() }
}

fn list(field: &Field) -> (Vec<&str>, bool) {
    let Field::List { all, many } = field else { panic!("no list: {field:?}") };
    (all.iter().map(|it| &*it.name).collect(), *many)
}

#[test]
fn five_questions_are_five_fields_with_a_guess_in_each() {
    let it = form(FIVE);
    assert_eq!((&*it.title, it.lines.len()), ("Before I begin", 5));
    let all = questions(FIVE);
    let asks: Vec<_> = all.iter().map(|it| (&*it.asks, &*it.why)).collect();
    assert_eq!(asks[1], ("Order until", "The post needs four days before Easter"));
    let boxes = vec![one("Small", "€18", true), one("Family", "€32", true), one("Office", "€58", false)];
    assert_eq!(all[0].field, Field::List { all: boxes, many: true });
    assert_eq!(all[1].field, Field::Day { guess: Some("2027-03-20".into()) });
    let Field::Number(it) = &all[2].field else { panic!("{:?}", all[2]) };
    assert_eq!((it.low, it.high, it.by, it.guess), (20.0, 130.0, 1.0, Some(120.0)));
    assert_eq!(list(&all[3].field), (vec!["Pick up", "By post", "Both"], false));
    assert_eq!(all[4].field, Field::File);
}

/// `Paris, France` is one answer.
#[test]
fn a_comma_can_stand_inside_an_answer() {
    assert_eq!(several("Paris, France; *Lyon, France"), ["Paris, France", "*Lyon, France"]);
    assert_eq!(
        list(&field("Where? | Paris, France; *Lyon, France; Nice, France")).0,
        ["Paris, France", "Lyon, France", "Nice, France"]
    );
    assert_eq!(field("Where? | *Paris, France;"), words("", "Paris, France"), "one alone is a guess in words");
    assert_eq!(field("Where? | words, *The Easter shop"), words("", "The Easter shop"), "as a day has its guess");
    assert_eq!(field("The sign? | a file, *logo.png"), words("a file", "logo.png"), "nobody chose that one yet");
    assert!(matches!(field("What is in it? | words, pictures"), Field::List { all, .. } if all.len() == 2));
    // What nobody means as two is one without that.
    assert_eq!(
        several("Small (€18, twelve stems), Family [red, white]"),
        ["Small (€18, twelve stems)", "Family [red, white]"]
    );
    assert_eq!(several("1,240, 2,480, 3,5"), ["1,240", "2,480", "3,5"]);
    assert_eq!(several("“Hello, you”, \"Well, well\", Hi"), ["“Hello, you”", "\"Well, well\"", "Hi"]);
    assert_eq!(several("Small,Family, ,Office,"), ["Small", "Family", "Office"]);
    // One that is opened and never closed takes nothing with it.
    assert_eq!(several("Small (new, Family, Office"), ["Small (new", "Family", "Office"]);
}

#[test]
fn a_bar_can_stand_inside_words() {
    assert_eq!(cells(r"Till \| Post | 5 | C:\new\|old"), ["Till | Post", "5", r"C:\new|old"]);
    assert_eq!(cells("| Till | 5 |"), ["Till", "5"], "written as the row of a table");
    assert_eq!(cells("Till | | 5"), ["Till", "", "5"]);
    assert_eq!(questions(r"Red \| white? | *Red, White")[0].asks, "Red | white?");
}

#[test]
fn a_bold_word_is_no_star() {
    for (text, is) in [
        ("*Total", (true, "Total")),
        ("* Total", (true, "Total")),
        // Who closes it means the same one.
        ("*Total*", (true, "Total")),
        ("**Total**", (false, "Total")),
        ("__Total__ of all", (false, "Total of all")),
        ("***Total**", (true, "Total")),
        ("2 * 3", (false, "2 * 3")),
        ("5*", (false, "5*")),
        ("snake_case_word", (false, "snake_case_word")),
        ("*", (false, "*")),
        ("**", (false, "**")),
    ] {
        assert_eq!(star(text), (is.0, is.1.to_owned()), "{text}");
    }
    assert_eq!(list(&field("Which? | **Small**, *Family, Office")).0, ["Small", "Family", "Office"]);
    let Field::List { all, .. } = field("Which? | **Small**, *Family, Office") else { panic!() };
    assert_eq!(all.iter().map(|it| it.guess).collect::<Vec<_>>(), [false, true, false]);
}

/// The few words of the grammar stay English. Whoever writes them in their own language gets a field for words, and no fault.
#[test]
fn it_reads_in_every_language() {
    let all = questions(
        "Welche Kisten? | *Klein (18 €), Familie (32 €) | Neun von zehn haben diese gewählt
Bis wann? | ein Tag | Die Post braucht vier Tage
Bis wann noch? | ein Tag, *2027-03-20
¿Cuántas como máximo? | 20 a 130, *120
どの箱ですか？ | *小、大、特大 | 十件中九件
أي صندوق؟ | *صغير، كبير",
    );
    assert_eq!(
        all[0].field,
        Field::List { all: vec![one("Klein", "18 €", true), one("Familie", "32 €", false)], many: false }
    );
    assert_eq!(all[1].field, words("ein Tag", ""));
    assert_eq!(all[2].field, words("ein Tag", "2027-03-20"), "and what was guessed stands in it");
    assert_eq!(all[3].field, words("20 a 130", "120"));
    assert_eq!(list(&all[4].field).0, ["小", "大", "特大"]);
    assert_eq!(list(&all[5].field).0, ["صغير", "كبير"]);
    assert_eq!(form("title Bevor ich anfange\nWann? | a day").title, "Bevor ich anfange");
}

#[test]
fn a_number_has_an_end_on_both_sides_and_keeps_its_unit() {
    let number = |line: &str| {
        let Field::Number(it) = field(line) else { panic!("no number: {line}") };
        (it.low, it.high, it.by, it.guess, it.before, it.after)
    };
    let is =
        |low, high, by, guess, before: &str, after: &str| (low, high, by, guess, before.to_owned(), after.to_owned());
    assert_eq!(number("? | 20 to 130"), is(20.0, 130.0, 1.0, None, "", ""));
    assert_eq!(number("? | 10 to 60 by 5, *25"), is(10.0, 60.0, 5.0, Some(25.0), "", ""));
    assert_eq!(number("? | €1,000 to €5,000, *€2,500"), is(1000.0, 5000.0, 1.0, Some(2500.0), "€", ""));
    assert_eq!(number("? | 1 to 8 weeks, *3 weeks"), is(1.0, 8.0, 1.0, Some(3.0), "", "weeks"));
    assert_eq!(number("? | 0.5 to 2.5, *1.5"), is(0.5, 2.5, 0.1, Some(1.5), "", ""));
    assert_eq!(number("? | 0,5 to 2,5 kg"), is(0.5, 2.5, 0.1, None, "", "kg"));
    assert_eq!(number("? | -5 to 5 °C, *-1"), is(-5.0, 5.0, 1.0, Some(-1.0), "", "°C"));
    // Two stretches are two answers, and what cannot be stands there as words.
    assert_eq!(list(&field("? | 1 to 3 days, *4 to 7 days")).0, ["1 to 3 days", "4 to 7 days"]);
    assert_eq!(field("? | 130 to 20"), words("130 to 20", ""));
    assert_eq!(field("? | 20 to 130, *150"), words("20 to 130", "150"), "a guess that it cannot hold is not lost");
}

/// Thousands are parted as its agent parts them, and from ten thousand on in any case. A year is none of these.
#[test]
fn a_number_is_shown_as_its_agent_writes_numbers() {
    let number = |line: &str| if let Field::Number(it) = field(line) { it } else { panic!("no number: {line}") };
    for (line, is, says) in [
        ("€0 to €1,000 by €50, *400", 1000.0, "€1,000"),
        ("€1,000.50 to €5,000.50, *€2,500", 2500.0, "€2,500.00"),
        ("1.000 € to 5.000 €, *2.500 €", 2500.0, "2.500 €"),
        ("0,5 to 2,5 %, *1,500 %", 1.5, "1,500 %"),
        ("1000€ to 250000€", 1000.0, "1,000€"),
        ("1000€ to 250000€", 125_500.0, "125,500€"),
        ("1990 to 2030, *2027", 2027.0, "2027"),
        ("0 to 5000 km", 5000.0, "5000 km"),
        ("-50,000 to 50,000", -1250.0, "-1,250"),
        ("$-500 to $1,500", -500.0, "-$500"),
        ("1 % to 8 % by 0.5 %, *4 %", 4.0, "4.0 %"),
        ("1 000 to 5 000", 2500.0, "2 500"),
        ("1 000 to 5 000 by 100, *2 500", 5000.0, "5 000"),
        ("1\u{202f}000 € to 5\u{202f}000 €, *2\u{202f}500 €", 2500.0, "2\u{202f}500 €"),
        ("0 to 12 000 km", 900.0, "900 km"),
        ("1'000 to 5'000", 2500.0, "2'500"),
    ] {
        let it = number(&format!("? | {line}"));
        assert_eq!(it.says(is), says, "{line}");
        assert_eq!(it.of(says), Some(is), "{line}: and read again");
    }
}

/// Nobody means one with so many digits, and its smallest step would be nothing. It stands there as its words.
#[test]
fn a_number_with_more_digits_than_anybody_reads_is_none() {
    let long = |digits: usize| format!("0.{}1", "0".repeat(digits - 2));
    let ends = |digits: usize| format!("0 to {}", long(digits));
    assert!(matches!(field(&format!("? | {}", ends(40))), Field::Number(_)));
    for digits in [41, 400] {
        assert_eq!(field(&format!("? | {}", ends(digits))), words(&ends(digits), ""), "{digits}");
        let zeros = format!("{} to 5", "0".repeat(digits));
        assert_eq!(field(&format!("? | {zeros}")), words(&zeros, ""), "{digits}");
    }
    let Field::Number(it) = field("? | 0 to 5, *2") else { panic!() };
    assert_eq!(it.of(&long(400)), None);
}

/// What a person types is read as one writes it, never past the ends. A step ends on the next one that there is.
#[test]
fn a_number_is_read_as_one_types_it_and_goes_in_steps() {
    let number = |line: &str| if let Field::Number(it) = field(line) { it } else { panic!("no number: {line}") };
    let boxes = number("How many? | 20 to 130 by 25, *118");
    let typed = ["95", " 95 ", "95.0", "7000", "3", "-3", "1,200"].map(|it| boxes.of(it));
    assert_eq!(typed, [95.0, 95.0, 95.0, 130.0, 20.0, 20.0, 130.0].map(Some));
    for none in ["", "a hundred", "95 kg", "€95", "95 or 100"] {
        assert_eq!(boxes.of(none), None, "{none}");
    }
    let price = number("How much? | €0.50 to €5.00 by 0.125, *€2");
    let typed = ["€1.125", "1,125", "4", "€ 3.5"].map(|it| price.of(it));
    assert_eq!(typed, [1.125, 1.125, 4.0, 3.5].map(Some), "no thousands where there are none");
    let far = number("How far? | 0 to 5000 km");
    assert_eq!(["1.125", "1,125 km"].map(|it| far.of(it)), [1125.0; 2].map(Some));
    let steps = [(118.0, 1), (118.0, -1), (120.0, 1), (130.0, -1), (20.0, -1), (20.0, 2)];
    assert_eq!(steps.map(|(is, by)| boxes.step(is, by)), [120.0, 95.0, 130.0, 120.0, 20.0, 70.0]);
    assert_eq!(
        [0.0, 57.4, 57.6, 126.0, 130.0, 900.0].map(|it| boxes.near(it)),
        [20.0, 45.0, 70.0, 120.0, 130.0, 130.0]
    );
    let tenth = number("How long? | 0 to 1 by 0.1");
    let all = (0..10).fold((0.0, vec![]), |(is, mut all), _| {
        let is = tenth.step(is, 1);
        all.push(tenth.says(is));
        (is, all)
    });
    assert_eq!(all.1.join(" "), "0.1 0.2 0.3 0.4 0.5 0.6 0.7 0.8 0.9 1.0");
}

/// `1.125` is a little more than one or more than a thousand. A number knows its own point and how many digits it shows, and
/// that decides. It never becomes a thousand times as much because the smaller one lies below its least.
#[test]
fn three_digits_behind_a_sign_are_read_as_the_number_is_written() {
    for (line, typed, is) in [
        ("0 to 5000 by 0.125, *2.5", "1.125", 1.125),
        ("0 to 5000 by 0.125, *2.5", "-1.125", -1.125),
        ("0 to 5000 by 0.125, *2.5", "\u{2212}1.125", -1.125),
        ("0 to 5000 by 0.125, *2.5", "1,125", 1.125),
        ("2 to 5000 by 0.125, *2.5", "1.125", 1.125),
        ("0 to 5000 by 0,125, *2,5", "1,125", 1.125),
        ("0 to 5,000 by 0.125, *2.5", "1.125", 1.125),
        ("0 to 5,000 by 0.125, *2.5", "1,125", 1125.0),
        ("0 to 5.000 by 0,125, *2,5", "1.125", 1125.0),
        ("0 to 5.000 by 0,125, *2,5", "1,125", 1.125),
        ("0 to 5,000 by 0.125, *2.5", "1,125.250", 1125.25),
        ("0 to 5 000 by 0.125, *2.5", "1 125", 1125.0),
        ("0 to 5000 by 0.25, *2.5", "1.125", 1.125),
        ("0 to 5000 by 0.25, *2.5", "1,125", 1125.0),
        ("0 kg to 5000 kg by 0.125, *2.5 kg", "1.125 kg", 1.125),
        ("0 to 5000 by 0.125", "1234.500", 1234.5),
        ("0 to 5000 by 0.25", "1234,500", 1234.5),
        ("0 to 5000", "1.125", 1125.0),
        ("0 to 5000", "1,125", 1125.0),
        ("0 to 5 by 0.25", "1,125", 1.125),
    ] {
        let Field::Number(it) = field(&format!("? | {line}")) else { panic!("no number: {line}") };
        assert_eq!(it.typed(typed), Some(is), "{typed} in {line}");
        let now = it.of(typed).unwrap();
        assert_eq!(it.of(&it.says(now)), Some(now), "{} in {line}", it.says(now));
    }
}

/// What one types has no more digits than Nova shows, or a sum would hang on something that nobody sees.
#[test]
fn a_number_is_what_it_shows() {
    let number = |line: &str| if let Field::Number(it) = field(line) { it } else { panic!("no number: {line}") };
    let seat = number("A seat | €35 to €60, *€45");
    for (typed, is) in [("42.40", 42.0), ("42.5", 43.0), ("59.99", 60.0), ("35.2", 35.0)] {
        assert_eq!(seat.of(typed), Some(is), "{typed}");
    }
    let rate = number("Rate | 1.5 % to 6 % by 0.05, *3.1 %");
    assert_eq!([rate.of("2.047"), rate.of("2.044")], [2.05, 2.04].map(Some));
    for it in [seat, rate] {
        for n in 0..500 {
            let is = it.of(&format!("{:.3}", it.low + (it.high - it.low) * f64::from(n) / 500.0)).unwrap();
            assert_eq!(it.of(&it.says(is)), Some(is), "{is}");
        }
    }
}

#[test]
fn a_day_is_one_of_the_calendar() {
    assert_eq!(field("? | a day"), Field::Day { guess: None });
    assert_eq!(field("? | A day, *2028-02-29"), Field::Day { guess: Some("2028-02-29".into()) });
    assert_eq!(field("? | a day, *2027-02-29"), words("a day", "2027-02-29"));
    assert_eq!(field("? | a day, *20 March"), words("a day", "20 March"));
}

/// Several may be taken where several are guessed, or where it says so.
#[test]
fn any_of_them_can_be_taken_when_it_says_so() {
    assert_eq!(list(&field("When? | any of Mon, *Tue, Wed")), (vec!["Mon", "Tue", "Wed"], true));
    assert_eq!(list(&field("When? | Mon, *Tue, Wed")), (vec!["Mon", "Tue", "Wed"], false));
    assert_eq!(list(&field("When? | *Mon, *Tue, Wed")), (vec!["Mon", "Tue", "Wed"], true));
}

/// Nova has no field for a password, a card or a key, in no language, and says so.
#[test]
fn nobody_is_asked_for_a_password_a_card_or_a_key() {
    for asks in [
        "What is your password? | words",
        "Password",
        "Dein Passwort? | Worte",
        "¿Cuál es tu contraseña?",
        "Votre mot de passe ?",
        "The number of your credit card? | words",
        "Kreditkartennummer",
        "CVC | 3 digits",
        "Your API key? | sk-...",
        "Access token",
        "The key of the shop | your secret key",
        "PIN | 0 to 9999",
        "Key file | a file | The private key of the server",
        "What do I still need? | words | Your password for the shop",
        "What opens the door? | words, *0000 | The PIN of the caretaker",
        "Which number? | 0 to 9999 | The PIN of the door",
    ] {
        assert_eq!(field(asks), Field::Never, "{asks}");
    }
    for asks in [
        "Which cards do we print? | *A6, A5",
        "How many cards? | 20 to 130",
        "What is the key message? | words",
        "Shall the page have a password? | yes, *no",
        "Which tokens of the design? | *colours, sizes",
        "Pink or red?",
        "How many signs at least? | 8 to 20, *12 | For the password of a new customer",
    ] {
        assert_ne!(field(asks), Field::Never, "{asks}");
    }
}

/// A list stays a list, whatever it speaks of. But where its question, its explanation or one of its choices speaks of a secret,
/// nobody types words of their own beside it.
#[test]
fn beside_a_list_that_speaks_of_a_secret_nobody_types_anything() {
    let takes = |line: &str| {
        let question = questions(line).remove(0);
        assert!(matches!(question.field, Field::List { .. }), "{line}");
        question.takes_words()
    };
    for line in [
        "Which password do I take? | the old one, *the new one",
        "How do I sign in? | *with a link, as before | I have no password of yours",
        "How do I sign in? | *with a link, with your password",
        "How do I sign in? | *with a link, as before (you give me the API key)",
        "Was machen wir? | any of *Link, Passwort",
    ] {
        assert!(!takes(line), "{line}");
    }
    for line in ["Which cards do we print? | *A6, A5", "When? | any of Mon, *Tue, Wed | The shop is shut on Sunday"] {
        assert!(takes(line), "{line}");
    }
}

/// Whoever writes a sentence between them gets a sentence, and every other line can be answered.
#[test]
fn what_is_no_question_stands_there_as_its_words() {
    let it = form("Only these two are open.\nWhere is it?\nA name for it\n---\n| a | b | c | d |");
    assert_eq!(it.lines[0], Line::Says("Only these two are open.".into()));
    let all = questions("Only these two are open.\nWhere is it?\nA name for it\n---\n| a | b | c | d |");
    assert_eq!(all.iter().map(|it| &*it.asks).collect::<Vec<_>>(), ["Where is it?", "A name for it", "a"]);
    assert_eq!((&all[0].field, &all[1].field), (&words("", ""), &words("", "")));
    assert_eq!((&all[2].field, &*all[2].why), (&words("b", ""), "c | d"));
    assert_eq!(Form::read("Nothing is asked here.", true), None, "that is no form, so its words stand");
    assert_eq!(Form::read("title Only that", true), None);
    assert_eq!(Form::read("", true), None);
}

const ODD: [&str; 6] = [
    FIVE,
    "title Ein Anfang\r\nBis wann? | ein Tag, *2027-03-20 | Die Post\r\n\r\nWo? | Paris, France; *Lyon, France\r\n",
    "Ask me | anything | you | want | here\n* Small | *\n|||\n*|*|*\nto | 20 to | to 30\n",
    "from till.csv\ntitle Not the first any more\nNur dies.\nWas? | any of\nWer? | any of Ada\n",
    "| Frage | Feld |\n|---|---|\n| Wo? | *Hier, Dort |\n",
    "Password? | words\n(a, b | (c, d | e), f\n\"a, b | \"c, d\n",
];

/// Fences out of all that parts something, closes something or begins a field, in an order that nobody would write.
fn odd() -> impl Iterator<Item = String> {
    const BITS: &[&str] = &[
        "|",
        "|",
        "|",
        r"\|",
        "*",
        "**",
        ",",
        ";",
        "、",
        "(",
        ")",
        "“",
        "”",
        "\"",
        "`",
        "__",
        "[",
        " ",
        " ",
        " ",
        "\n",
        "\n",
        "\r\n",
        "title ",
        "from ",
        "a day",
        "a file",
        "any of ",
        " to ",
        " by ",
        "20",
        "130",
        "1,240",
        "2027-03-20",
        "€",
        "é",
        "箱",
        "Wort",
        "word",
        "words",
        "--",
        "- ",
        ".",
        "?",
        ":",
        "\\",
        "password",
        "\u{301}",
    ];
    let mut seed = 7_u64;
    let mut next = move |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % below
    };
    (0..4_000).map(move |_| (0..=next(24)).map(|_| BITS[next(BITS.len())]).collect())
}

/// While it is written, each line stands as it will stand in the end, and half a line is never drawn as something else.
#[test]
fn nothing_that_stands_changes_while_it_still_comes() {
    let mut read = 0;
    for text in ODD.map(String::from).into_iter().chain(odd()) {
        let last = Form::read(&text, true).map(|it| it.lines).unwrap_or_default();
        for (at, _) in text.char_indices() {
            let Some(now) = Form::read(&text[..at], false) else { continue };
            read += 1;
            assert!(now.lines.len() <= last.len() && last.starts_with(&now.lines), "{:?} of {text:?}", &text[..at]);
            let whole = text[..at].matches('\n').count();
            assert!(now.lines.len() <= whole, "half a line stands: {:?}", &text[..at]);
        }
    }
    assert!(read > 20_000, "{read}");
}

/// All that stands on the card, in the order of a line.
fn shown(it: &Form) -> String {
    let mut all = format!("{} {}", it.title, it.from);
    for line in &it.lines {
        let question = match line {
            Line::Says(it) => {
                all += &format!(" {it}");
                continue;
            }
            Line::Asks(it) => it,
        };
        let field = match &question.field {
            Field::Words { hint, guess } => format!("{hint} {guess}"),
            Field::Day { guess } => format!("a day {}", guess.clone().unwrap_or_default()),
            Field::List { all, many } => {
                let each = all.iter().map(|it| format!(" {} {}", it.name, it.note)).collect::<String>();
                format!("{} {each}", if *many { "any of" } else { "" })
            }
            Field::Number(it) => {
                format!("{} to {} by {}", it.says(it.low), it.says(it.high), it.says(it.by))
                    + &it.guess.map(|n| format!(" {}", it.says(n))).unwrap_or_default()
            }
            Field::File => "a file".into(),
            Field::Never => String::new(),
        };
        all += &format!(" {} {field} {}", question.asks, question.why);
    }
    all
}

/// Every word of it stands somewhere on the card.
#[test]
fn no_word_of_it_is_lost() {
    let mut read = 0;
    let words = |of: &str| {
        let all = of.split(|c: char| !c.is_alphabetic() && c != '\u{301}').filter(|it| !it.is_empty());
        // What a field for words is called stands for the field, as a guess stands for its star.
        all.filter(|it| !["title", "from", "words", "any", "of", "by"].contains(it))
            .map(String::from)
            .collect::<Vec<_>>()
    };
    for text in ODD.map(String::from).into_iter().chain(odd()) {
        let Some(it) = Form::read(&text, true) else { continue };
        read += 1;
        let (all, never) = (shown(&it), it.questions().any(|it| it.field == Field::Never));
        // Two words with only a sign of code between them are one, as in any Markdown.
        let there: String = all.chars().filter(|it| it.is_alphabetic() || *it == '\u{301}').collect();
        for word in words(&text) {
            assert!(never || there.contains(&*word), "{word} of {text:?} is lost: {all}");
        }
    }
    assert!(read > 3_000, "{read}");
}

/// More than anybody answers is no reason to draw nothing, nor to draw for ever.
#[test]
fn what_is_too_much_stands_as_words_under_the_first_forty() {
    let text: String = (1..=5_000).map(|n| format!("Question {n}? | a, b\n")).collect();
    let it = form(&text);
    assert_eq!((it.lines.len(), it.questions().count()), (41, 40));
    assert!(
        matches!(&it.lines[40], Line::Says(it) if it.starts_with("Question 41?") && it.ends_with("Question 5000? | a, b"))
    );
}

fn given(all: &[&[&str]]) -> Vec<Vec<String>> {
    all.iter().map(|it| it.iter().map(|it| (*it).to_owned()).collect()).collect()
}

/// Facts, and no sentence that one has to understand again: what was asked, what the person said, and how it came to that.
#[test]
fn what_goes_back_says_each_answer_and_how_it_came_to_that() {
    let it = form(FIVE);
    let back = it.back(&given(&[&["Small", "Family"], &["2027-03-18"], &["120"], &["Both"], &[]]));
    let says = "Before I begin
Which boxes? | Small, Family | as you guessed
Order until | 2027-03-18 | changed
How many at most? | 120 | as you guessed
How do they get them? | Both | as you guessed
A picture for the top | | left open";
    assert_eq!(back.says(), says);
    assert_eq!(Back::read(says), Some(back), "and it is read again");
    // Nothing was guessed there, so nothing was changed. What was guessed and is left out is open.
    let back = it.back(&given(&[&[], &["2027-03-20"], &["45"], &["Pick up"], &["flyer.png"]]));
    let how: Vec<_> = back.lines.iter().map(|it| it.how).collect();
    assert_eq!(how, [How::Open, How::Guessed, How::Changed, How::Changed, How::Given]);
    assert!(back.says().ends_with("\nA picture for the top | flyer.png | answered"), "{}", back.says());
    // One without a head begins with what it asks. And the agent hears that Nova has no field for a secret.
    assert_eq!(form("Until | a day").back(&[]).says(), "Until | | left open");
    let back = form("The API key of the shop | words").back(&given(&[&["abc"]]));
    assert_eq!(back.says(), "The API key of the shop | | Nova has no field for this");
}

/// Commas, bars and lines of one's own, in any language.
#[test]
fn what_went_back_is_read_again_as_it_was() {
    let it = form(
        "title Der Anfang\nWo? | any of Paris, France; *Lyon, France; Nice\nWas noch? | words\nWeg \\| Pfad | *C:\\new",
    );
    let own = "Zuerst das, dann | das.\n\n  Und eingerückt; ja\n| nein |";
    let back = it.back(&given(&[&["Paris, France", "Nice"], &[own], &[r"C:\|new\"]]));
    assert_eq!(back.lines[0].is, "Paris, France; Nice");
    let read = Back::read(&back.says()).unwrap_or_else(|| panic!("{}", back.says()));
    assert_eq!(read, back);
    assert_eq!(read.lines[1].is, own);
    assert_eq!(read.lines[2].asks, "Weg | Pfad");
    let all = questions("Wo? | any of Paris, France; *Lyon, France; Nice\nWer? | *Ada, Bo");
    assert_eq!(all[0].given("Paris, France; Nice"), ["Paris, France", "Nice"]);
    assert_eq!(all[0].given("Nice"), ["Nice"]);
    assert_eq!(all[0].given("Paris, Texas"), ["Paris, Texas"], "that is none of them, so it is the person's own words");
    assert_eq!(all[1].given(""), Vec::<String>::new());
    // One is the beginning of another one, and one has all the others in it.
    let all = questions("Which? | any of Small; Small, blue; Blue; Small, blue; Blue; Small");
    assert_eq!(all[0].given("Small, blue; Blue"), ["Small, blue", "Blue"]);
    // Own words stand behind what was ticked, and are not one word with it.
    let all = questions("Which boxes? | any of *Small, Family, Office\nWho? | *Ada, Bo");
    assert_eq!(
        all[0].given("Small, Office, one for the neighbours, and a ribbon"),
        ["Small", "Office", "one for the neighbours, and a ribbon"]
    );
    assert_eq!(all[0].given("One for the neighbours, Small"), ["One for the neighbours, Small"]);
    assert_eq!(all[1].given("Ada, or her brother"), ["Ada, or her brother"], "of these one takes one");
    let mut it = form(FIVE);
    it.title = String::new();
    let back = it.back(&given(&[&["Office"]]));
    assert_eq!(Back::read(&back.says()), Some(back));
}

/// The card is put away: the agent hears so, and goes on.
#[test]
fn not_now_is_an_answer_too() {
    let it = form(FIVE);
    let back = it.not_now();
    assert_eq!(back.says(), "Before I begin\nNot now. Go on with what you guessed, where you can.");
    assert_eq!(Back::read(&back.says()), Some(back.clone()));
    assert!(it.hears(&back) && !form("title Something else\nWhich boxes? | *Small, Family").hears(&back));
    let bare = form("Which boxes? | *Small, Family");
    assert_eq!(Back::read(&bare.not_now().says()), Some(bare.not_now()));
}

/// Only what answers this card fills it in, also in a room, where it calls the agent first.
#[test]
fn a_card_knows_its_own_answer() {
    let it = form(FIVE);
    let back = it.back(&given(&[&["Office"]]));
    assert!(it.hears(&back));
    assert_eq!(Back::read(&format!("@agent {}", back.says())), Some(back.clone()));
    let mut other = it.clone();
    other.title = "Once more".into();
    assert!(!other.hears(&back), "another head");
    let mut other = it.clone();
    other.lines.swap(0, 1);
    assert!(!other.hears(&back), "another order");
    other.lines.pop();
    assert!(!other.hears(&back), "one less");
    // What people write is none, also with bars in it.
    for words in [
        "Only the small ones, please.",
        "Before I begin",
        "",
        "Till | Post",
        "Small | Family | Office",
        "| a | b |\n|---|---|\n| c | changed |",
        "Which boxes? | Small | changed\nand one more thing",
        "Not now. I am in a hurry.",
        "a | b | changed | c",
    ] {
        assert_eq!(Back::read(words), None, "{words}");
    }
}

/// Whatever an agent asks and whatever a person writes: what comes back is what was given, and the card knows it.
#[test]
fn nothing_that_was_given_changes_on_its_way() {
    const OWN: [&str; 6] = ["Ja, | gern", "a\\", "\\| | \\", "eins\n\n  zwei\n|", "changed", "| | left open"];
    let mut read = 0;
    for (n, text) in ODD.map(String::from).into_iter().chain(odd()).enumerate() {
        let Some(it) = Form::read(&text, true) else { continue };
        let each = |(at, question): (usize, &Question)| match (&question.field, (n + at) % 4) {
            (_, 0) => vec![],
            (_, 1) => question.field.guess(),
            (Field::List { all, .. }, 2) => all.iter().step_by(2).map(|it| it.name.clone()).collect(),
            _ => vec![OWN[(n + at) % OWN.len()].to_owned()],
        };
        let all: Vec<_> = it.questions().enumerate().map(each).collect();
        let back = it.back(&all);
        let again = Back::read(&back.says()).unwrap_or_else(|| panic!("{:?} of {text:?}", back.says()));
        assert_eq!(again, back, "{:?} of {text:?}", back.says());
        assert!(it.hears(&again), "{text:?}");
        assert!(it.hears(&Back::read(&it.not_now().says()).unwrap()), "{text:?}");
        for ((question, line), was) in it.questions().zip(&again.lines).zip(&all) {
            let open = question.field == Field::Never || was.concat().is_empty();
            assert_eq!(matches!(line.how, How::Open | How::Never), open, "{line:?} of {text:?}");
            // Two of the same name are one answer.
            if !open && was.iter().collect::<std::collections::BTreeSet<_>>().len() == was.len() {
                assert_eq!(question.given(&line.is).concat(), was.concat(), "{line:?} of {text:?}");
            }
        }
        read += 1;
    }
    assert!(read > 3_000, "{read}");
}
