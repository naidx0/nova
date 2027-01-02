//! What a change is made of, said before one reads its lines.
#![allow(clippy::unwrap_used)]

mod world;

use nova_model::changes::*;
use world::*;

const PAY: &str = "\
use crate::bank;

pub fn pay(cart: &Cart, count: u32) -> Receipt {
    let done = bank::charge(cart);
    done.receipt
}

pub fn shut(cart: &Cart) {
    cart.empty();
    cart.leave();
}

fn old(all: u32) -> u32 {
    all + 1
}

impl Cart {
    fn first(&self) -> u32 {
        1
    }

    fn total(&self) -> u32 {
        let one = self.price;
        let two = self.sent;
        let all = one + two;
        all
    }
}
";

/// What is said of a step, line by line. What it takes now has a plus, and what it took a minus.
fn said(it: &Step) -> Vec<String> {
    let one = |(told, words): &(Told, String)| match told {
        Told::Came => format!("+{words}"),
        Told::Went => format!("-{words}"),
        _ => words.clone(),
    };
    it.facts.iter().map(|it| format!("{} {}", it.what, it.told.iter().map(one).collect::<String>())).collect()
}

/// A repository with these files in it.
fn with(files: &[(&str, &str)]) -> World {
    let w = World::new();
    files.iter().for_each(|(path, text)| w.write(path, text));
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Two"]);
    w
}

/// What is said of the only step.
fn facts(w: &World) -> Vec<String> {
    let [one] = w.look(Span::Folder).steps.try_into().unwrap();
    said(&one)
}

#[test]
fn it_says_what_is_new_gone_renamed_and_takes_something_else() {
    let w = with(&[("src/pay.rs", PAY)]);
    let is = PAY
        .replace("cart: &Cart, count: u32", "cart: &Cart, id: Id")
        .replace("fn shut", "fn close")
        .replace("fn old(all: u32) -> u32 {\n    all + 1\n}\n\n", "")
        .replace("self.sent;", "self.sent + 1;")
        + "\nfn fresh() -> Id {\n    Id(7)\n}\n\npub struct Id(u64);\n";
    w.write("src/pay.rs", is);
    let want = [
        "Now takes pay(cart, -count, +id)",
        // What others can use comes first.
        "New Id, fresh",
        "Renamed shut to close",
        "Deleted old",
        // Its first line is out of sight, and it stands in a block: git itself says its name.
        "Changed total",
    ];
    assert_eq!(facts(&w), want);
}

/// Each on its own line, the same in another order, another type: what stands there is compared, not how.
#[test]
fn what_it_takes_is_read_over_several_lines() {
    let long = "fn send(\n    to: &str,\n    words: &str, // what it says\n    all: HashMap<u32, Vec<u8>>,\n) -> bool {\n    true\n}\n";
    let w = with(&[("a.rs", long), ("b.rs", "fn one(a: u32, b: u32) {\n    a + b;\n}\n\nstruct Two(u32);\n")]);
    w.write("a.rs", long.replace("words: &str,", "words: String,").replace("    all:", "    from: &str,\n    all:"));
    w.write("b.rs", "fn one(\n    a: u32,\n    mut b: u32,\n) {\n    a + b;\n}\n\nstruct Two(u64);\n");
    let all: Vec<_> = w.look(Span::Folder).steps.iter().map(said).collect();
    assert_eq!(all, [["Changed one, Two"], ["Now takes send(to, -words: &str, all, +words: String, +from)"]]);
}

/// A function that went to another file is no change: it is neither new nor gone, its lines count for nothing, and it says
/// from where it came. Also when it was opened to others on the way.
#[test]
fn what_only_moved_is_no_change_and_says_from_where() {
    let pays = "fn pay() {\n    open();\n    send();\n    close();\n}\n";
    let w = with(&[("src/cart.rs", &format!("mod a;\n{pays}")), ("src/pay.rs", "mod b;\n")]);
    w.write("src/cart.rs", "mod a;\n");
    let further = pays.lines().map(|it| format!("    {it}\n")).collect::<String>();
    w.write("src/pay.rs", format!("mod b;\nimpl Cart {{\n{further}}}\n"));
    let look = w.look(Span::Folder);
    let ways = |path: &str| -> Vec<Option<String>> {
        let at = look.files.iter().position(|it| it.path == path).unwrap() as u32;
        let lines = w.book.lines(&look.id, at, 0, 100).unwrap();
        lines.into_iter().filter(|it| it.is != Is::Same).map(|it| it.moved).collect()
    };
    let (rest, away) = (Some(String::new()), Some("src/pay.rs:3".to_owned()));
    assert_eq!(ways("src/cart.rs"), [away, rest.clone(), rest.clone(), rest.clone(), rest.clone()]);
    let here = Some("src/cart.rs:2".to_owned());
    assert_eq!(ways("src/pay.rs"), [None, here, rest.clone(), rest.clone(), rest.clone(), rest, None]);
    let counts: Vec<_> = look.files.iter().map(|it| (it.added, it.removed, it.moved)).collect();
    assert_eq!((counts, look.added, look.removed, look.moved), (vec![(0, 0, 5), (2, 0, 5)], 2, 0, 5));

    let all = |w: &World| -> Vec<String> { w.look(Span::Folder).steps.iter().flat_map(said).collect() };
    assert_eq!(all(&w), ["Moved from cart.rs to pay.rs: pay"]);
    w.write("src/pay.rs", format!("mod b;\npub {pays}"));
    assert_eq!(all(&w), ["Moved from cart.rs to pay.rs: pay"]);
    // A line or two are too few to be found by their lines. They are the same ones, also when others can use them now.
    let few = "const PRICE: u32 = 12;\nstruct Note {\n    text: String,\n}\n";
    w.write("src/cart.rs", format!("mod a;\n{few}"));
    w.write("src/pay.rs", "mod b;\n");
    w.git(&["commit", "-qam", "Three"]);
    w.write("src/cart.rs", "mod a;\n");
    let open = few.replace("const", "pub const").replace("struct", "pub struct").replace("text:", "pub text:");
    w.write("src/pay.rs", format!("mod b;\n{open}"));
    assert_eq!(all(&w), ["Moved from cart.rs to pay.rs: PRICE, Note"]);
}

/// A test is told by what it holds, and what only helps it is not told.
#[test]
fn tests_are_told_by_themselves() {
    let one = "#[test]\nfn one_pays_once() {\n    pay();\n}\n";
    let old = "#[test]\nfn nobody_pays_for_it_twice() {\n    pay();\n}\n";
    let w = with(&[("tests/pay.rs", &format!("{one}\n{old}"))]);
    let new =
        "fn world() -> World {\n    World\n}\n\n#[test]\nfn a_cart_that_is_empty_costs_nothing() {\n    pay();\n}\n";
    w.write("tests/pay.rs", format!("{}\n{new}", one.replace("pay();", "pay(1);")));
    w.write("web/pay.test.ts", "it('says what one pays', () => {\n  pay()\n})\n");
    let all: Vec<_> = w.look(Span::Folder).steps.iter().map(said).collect();
    let old =
        ["New tests a cart that is empty costs nothing", "Deleted nobody pays for it twice", "Tests one_pays_once"];
    assert_eq!(all, [&old[..], &["New pay.test.ts", "New tests says what one pays"]]);
}

/// The agent's reasons come first, in its own order and each once; what it said nothing about is the last.
#[test]
fn each_reason_is_a_step_and_the_rest_is_the_last() {
    let w = with(&[("pay.rs", PAY)]);
    let price = PAY.replace("one + two", "one - two");
    let both = price.replace("count: u32", "id: Id");
    let edits = [
        ("pay.rs", &*price, "First the price."),
        ("cart.rs", "fn cart() {}\n", "Then the cart."),
        ("pay.rs", &*both, "First the price."),
    ];
    let run = w.job(w.thing, &edits);
    w.write("made.log", "3 passed\n");
    let look = w.look(Span::Job(run));
    let says: Vec<_> = look.steps.iter().map(|it| (&*it.words, &*it.files, it.added, it.removed)).collect();
    let want = [("First the price.", "pay.rs", 2, 2), ("Then the cart.", "cart.rs", 1, 0), ("", "made.log", 1, 0)];
    assert_eq!(says, want);
    assert_eq!((look.steps[2].by, &*look.steps[2].place), (By::Unclear, ""));
    // Each part and each file without parts knows its step.
    let of = |path: &str| {
        look.files.iter().find(|it| it.path == path).unwrap().parts.iter().map(|it| it.step).collect::<Vec<_>>()
    };
    assert_eq!((of("pay.rs"), of("cart.rs"), of("made.log")), (vec![0, 0], vec![1], vec![2]));
}

/// Nobody gave a reason: then each file is a step, and of many files each folder.
#[test]
fn without_a_reason_it_is_told_place_by_place() {
    let w = World::new();
    let places = |w: &World| w.look(Span::Folder).steps.into_iter().map(|it| it.place).collect::<Vec<_>>();
    w.write("a/one.rs", "fn one() {}\n");
    w.write("b/two.rs", "fn two() {}\n");
    assert_eq!(places(&w), ["a/one.rs", "b/two.rs"]);
    // Where most happened comes first.
    w.write("b/two.rs", "fn two() {}\n\nfn three() {}\n");
    assert_eq!(places(&w), ["b/two.rs", "a/one.rs"]);
    (0..9).for_each(|i| w.write(&format!("a/{}/{i}.rs", i % 2), format!("fn at_{i}() {{}}\n")));
    assert_eq!(places(&w), ["a/0", "a/1", "b", "a"]);
    // Names that nobody reads are counted.
    (0..40).for_each(|i| w.write(&format!("c/{i}.rs"), format!("fn at_{i}() {{}}\n")));
    let look = w.look(Span::Folder);
    let last = look.steps.iter().find(|it| it.place == "c").unwrap();
    assert_eq!(last.files, "0.rs, 1.rs, 10.rs, 11.rs, 12.rs and 35 more");
    assert_eq!(said(last), ["New 0.rs, 1.rs, 10.rs, 11.rs, 12.rs and 75 more"]);
}

#[test]
fn where_nothing_can_be_said_nothing_is_said() {
    let w = with(&[("read.md", "Words.\n\nMore of them.\n"), ("pay.rs", PAY), ("set.json", "{\n  \"class\": 1\n}\n")]);
    w.write("read.md", "Words.\n\nclass of its own\n");
    w.write("set.json", "{\n  \"class\": 2\n}\n");
    assert_eq!(w.look(Span::Folder).steps, []);
    // Two types that have nothing but their place in common are not one that was renamed.
    w.git(&["checkout", "-q", "."]);
    w.write("pay.rs", PAY.replace("fn old(all: u32) -> u32 {\n    all + 1", "fn new(all: u32) -> u32 {\n    all * 8"));
    assert_eq!(facts(&w), ["New new", "Deleted old"]);
}

/// Two agents at work in one folder. What the other one moves is not told here, nor told as this one's.
#[test]
fn what_another_agent_moves_meanwhile_is_not_told_here() {
    for mine in [None, Some("logo.png"), Some("cart.rs")] {
        let w = with(&[("cart.rs", "fn cart() {}\n"), ("shop.rs", PAY), ("till.rs", "\n")]);
        let (run, theirs) = (nova_model::RunId::new(), nova_model::RunId::new());
        w.book.begins(w.thing, run).unwrap();
        w.book.begins(nova_model::ThingId::new(), theirs).unwrap();
        if let Some(path) = mine {
            w.write(
                path,
                if path == "logo.png" {
                    b"\x89PNG\r\n\0\x01".to_vec()
                } else {
                    b"fn cart() {}\n\nfn count() {}\n".to_vec()
                },
            );
            w.book.step(run, None, Some(&w.root.join(path)), "Mine.").unwrap();
        }
        let block = PAY.split("\n\n").nth(1).unwrap();
        for (path, text) in [("shop.rs", PAY.replace(block, "")), ("till.rs", format!("\n{block}\n"))] {
            w.write(path, text);
            w.book.step(theirs, None, Some(&w.root.join(path)), "Theirs.").unwrap();
        }
        let look = w.look(Span::Last);
        assert_eq!(look.files.iter().map(|it| &*it.path).collect::<Vec<_>>(), Vec::from_iter(mine));
        assert!(
            look.steps.iter().flat_map(said).all(|it| !it.contains("Moved") && !it.contains("pay")),
            "{:?}",
            look.steps
        );
    }
}

/// A file that is new says what is in it, one that is gone does not, and one in another folder has moved.
#[test]
fn files_are_told_too() {
    let text: String = (0..30).map(|i| format!("Line {i} of it.\n")).collect();
    let w =
        with(&[("notes/a.txt", &text), ("b.txt", &text.replace("Line", "Row")), ("old.rs", "fn old() {\n    1;\n}\n")]);
    std::fs::create_dir(w.root.join("kept")).unwrap();
    std::fs::rename(w.root.join("notes/a.txt"), w.root.join("kept/a.txt")).unwrap();
    std::fs::rename(w.root.join("b.txt"), w.root.join("c.txt")).unwrap();
    std::fs::remove_file(w.root.join("old.rs")).unwrap();
    w.write("look.css", ".pay, .cart { color: red }\n\n.pay:hover {\n  color: blue;\n}\n");
    w.write("read.md", "# Paying\n\nOnce.\n");
    let mut all: Vec<_> = w.look(Span::Folder).steps.iter().flat_map(said).collect();
    all.sort();
    let want = [
        "Deleted old.rs",
        "Moved from notes/a.txt to kept/a.txt: a.txt",
        "New look.css, .pay, .cart, .pay:hover",
        "New read.md, Paying",
        "Renamed b.txt to c.txt",
    ];
    assert_eq!(all, want);
}

/// Each that went is looked for by its name, not among all that came: ten thousand took a minute and a half.
#[test]
fn many_that_went_are_not_looked_for_among_many_that_came() {
    let text = |word: &str| -> String {
        (0..4_000).map(|n| format!("fn {word}_{n}(a: u32) -> u32 {{\n    a * {n} + 1 // {word}\n}}\n\n")).collect()
    };
    let w = with(&[("all.rs", &text("old"))]);
    w.write("all.rs", text("new"));
    let start = std::time::Instant::now();
    let all = facts(&w);
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    assert!(all.iter().any(|it| it.ends_with(" and 3995 more")), "{all:?}");
}
