//! What a run of a routine does on a page while nobody sits there.

use nova_pages::*;

use crate::world;
use crate::world::{ACCOUNT, World};

pub const ALL: &[(&str, fn())] = &[
    (
        "a_run_reads_and_fills_in_as_me_and_leaves_out_what_goes_further",
        a_run_reads_and_fills_in_as_me_and_leaves_out_what_goes_further,
    ),
    (
        "once_it_read_what_others_wrote_a_run_writes_only_where_it_should",
        once_it_read_what_others_wrote_a_run_writes_only_where_it_should,
    ),
];

fn site(w: &World) -> String {
    format!("127.0.0.1:{}", w.site.port)
}

fn runs(w: &World, id: PageId, program: &str, only: Option<Vec<String>>) -> Answer {
    w.ask_as(
        id,
        Want::Run { program: program.into(), folder: Some(std::env::temp_dir()) },
        Some(Alone { person: true, only }),
    )
}

fn left(does: &str, what: &str, site: &str) -> Undone {
    Undone { does: does.into(), what: what.into(), site: site.into() }
}

/// All of this is free: it reads, opens, fills in and searches.
const FREE: &str = r##"type("Words", "Hello\r"); choose("Size", "Large"); press("Gift"); press("Show more"); press("Ada Lovelace");
    key("Tab"); type("Search", "plums"); key("Enter"); press("css=#row"); scroll("down"); return "well""##;

#[cfg_attr(windows, test)]
fn a_run_reads_and_fills_in_as_me_and_leaves_out_what_goes_further() {
    let (_data, w) = world();
    let mine = w.open_as(Profile::Mine, "/session");
    w.until("signed in", || w.heard(mine, |n| matches!(n, News::Signed { .. })));
    w.pages.sites(vec![(site(&w), true)]);
    let its = w.open_as(ACCOUNT, "/alone");
    let out = || runs(&w, its, r##"return read("css=#out")"##, None).text;
    assert!(
        runs(&w, its, r##"return read("css=#who")"##, None).text.contains("auth_token="),
        "it is there as the person"
    );
    let answer = runs(&w, its, FREE, None);
    assert_eq!((answer.end, &*answer.text, answer.left), (End::Done, "well", None));
    let free = "more ada searched opened";
    assert_eq!(out(), free);

    // Each of these ends it, though the program catches what it can, and nothing of it was done.
    let there = w.site.at("/alone?do=unsubscribe");
    let goes = format!("goto({there:?})");
    let keyed = format!("http://localhost:{}/one?t=8fK2Lq9ZxW", w.site.port);
    let key = format!("goto({keyed:?})");
    let here = site(&w);
    for (program, does, what) in [
        (r#"press("Send")"#, "Press", "Send"),
        (r##"press("css=#send")"##, "Press", "Send"),
        (r#"press("Senden")"#, "Press", "Senden"),
        (r#"press("Next")"#, "Press", "Next"),
        (r##"press("css=#bare")"##, "Press a button without a name", ""),
        (r#"press("Pay now")"#, "Press", "Pay now"),
        (r#"press("Read more")"#, "Press", "Read more"),
        (r#"press("Weekly mail")"#, "Press", "Weekly mail"),
        (r##"press("css=#part")"##, "Press", "Letters"),
        (r#"press("here")"#, "Press", "here"),
        // A letter of mine: whoever opens such a link has said yes.
        (r#"press("Approve this sign-in")"#, "Press", "Approve this sign-in"),
        (r#"press("Your day")"#, "Press", "Your day"),
        (&key, "Open", &keyed),
        (r#"choose("Colour", "Blue")"#, "Choose in", "Colour"),
        (r#"type("Words", "Hello"); key("Enter")"#, "Press the key", "Enter"),
        (r#"press("Show all"); answer(true)"#, "Say yes to", "Delete all?"),
        (r##"answer(false); drag("css=#card", "css=#place")"##, "Move", "Card"),
        (&goes, "Open", &there),
    ] {
        let caught = format!("try {{ {program} }} catch (e) {{ say(e) }} press(\"Send\"); return 1");
        // What went wrong says it itself.
        let program = if program.contains("answer(") { program } else { &caught };
        let answer = runs(&w, its, program, None);
        let at = if does == "Open" { "" } else { &here };
        assert_eq!((answer.end, answer.left), (End::Left, Some(left(does, what, at))), "{program}: {}", answer.text);
        assert!(
            answer.text.contains("nobody sits here") && !answer.text.contains("In the middle of"),
            "{}",
            answer.text
        );
    }
    assert_eq!(out(), free, "nothing of it was done");
    let asks = runs(&w, its, r#"try { yourTurn("Sign in") } catch (e) { return e.message }"#, None);
    assert!(asks.end == End::Done && asks.text.contains("Nobody sits here"), "{}", asks.text);

    // Who has a person beside them leaves nothing out.
    assert_eq!(w.run(its, r#"press("Send"); press("Next")"#).end, End::Done);
    assert_eq!(out(), format!("{free} sent handed over"));

    // A link of the letter to something to read is one like any other.
    let answer = runs(&w, its, r#"press("Why the ferry is late again"); waitFor({ address: "/two" })"#, None);
    assert_eq!((answer.end, answer.left), (End::Done, None), "{}", answer.text);
}

/// Words can be carried out in an address and in a field. Links are the page's own words, and are free.
#[cfg_attr(windows, test)]
fn once_it_read_what_others_wrote_a_run_writes_only_where_it_should() {
    let (_data, w) = world();
    let (here, there) = (site(&w), format!("localhost:{}", w.site.port));
    let its = w.open_as(ACCOUNT, "/alone");
    let own = Some(vec![here.clone()]);
    let well = |program: &str, only: Option<Vec<String>>| {
        let answer = runs(&w, its, program, only);
        assert_eq!(answer.end, End::Done, "{program}: {}", answer.text);
    };
    well(r#"type("Words", "Hello"); press("Over there"); waitFor("Name")"#, own.clone());
    let address = format!("http://{there}/one?words=Hello");
    for (program, does, what, at) in [
        (r#"type("Name", "Hello")"#, "Write into", "Name", &*there),
        (r#"press("Name"); key("H")"#, "Press the key", "H", &there),
        (r#"choose("Country", "Norway")"#, "Write into", "Country", &there),
        (&*format!("goto({address:?})"), "Open", &address, ""),
    ] {
        let answer = runs(&w, its, program, own.clone());
        assert_eq!((answer.end, answer.left), (End::Left, Some(left(does, what, at))), "{program}: {}", answer.text);
    }
    // Where it has the person's sign-in it writes too, and before it read anything everywhere.
    w.pages.sites(vec![(there, true)]);
    let its = w.pages.open_for(w.agent, true, ACCOUNT, &format!("http://localhost:{}/form", w.site.port));
    let answer = runs(&w, its, r#"waitFor("Name"); type("Name", "Hello")"#, own);
    assert_eq!(answer.end, End::Done, "{}", answer.text);
    w.pages.sites(Vec::<(String, bool)>::new());
    well(&format!("goto({:?})", w.site.at("/one")), None);
}
