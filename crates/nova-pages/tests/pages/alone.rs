//! What a run of a routine does on a page while nobody sits there: it reads.

use std::time::Duration;

use nova_pages::*;

use crate::world;
use crate::world::{ACCOUNT, World};

pub const ALL: &[(&str, fn())] = &[
    ("a_run_reads_as_me_and_the_page_hears_nothing_of_it", a_run_reads_as_me_and_the_page_hears_nothing_of_it),
    ("a_run_leaves_out_whatever_is_more_than_reading", a_run_leaves_out_whatever_is_more_than_reading),
    ("a_page_that_goes_on_takes_no_run_along", a_page_that_goes_on_takes_no_run_along),
    (
        "a_page_of_a_run_that_was_put_away_comes_back_under_the_same_rule",
        a_page_of_a_run_that_was_put_away_comes_back_under_the_same_rule,
    ),
    (
        "once_it_read_what_others_wrote_a_run_opens_only_what_it_should",
        once_it_read_what_others_wrote_a_run_opens_only_what_it_should,
    ),
];

fn site(w: &World) -> String {
    format!("127.0.0.1:{}", w.site.port)
}

fn runs(w: &World, id: PageId, program: &str, only: Option<Vec<String>>) -> Answer {
    w.ask_as(
        id,
        Want::Run { program: program.into(), folder: Some(std::env::temp_dir()) },
        Some(Alone { person: true, only, then: vec![] }),
    )
}

fn left(does: &str, what: &str, site: &str) -> Undone {
    Undone { does: does.into(), what: what.into(), site: site.into() }
}

fn acted(w: &World) -> bool {
    w.site.asked().iter().any(|it| it.contains("acted"))
}

/// The person is signed in there, and agents may have that.
fn as_me(w: &World) {
    let mine = w.open_as(Profile::Mine, "/session");
    w.until("signed in", || w.heard(mine, |n| matches!(n, News::Signed { .. })));
    w.pages.sites(vec![(site(w), true)]);
}

/// All that a run needs to read. The page writes down each press, key and letter that it hears, and there is none.
#[cfg_attr(windows, test)]
fn a_run_reads_as_me_and_the_page_hears_nothing_of_it() {
    let (_data, w) = world();
    as_me(&w);
    let its = w.open_as(ACCOUNT, "/alone");
    let well = |program: &str| {
        let answer = runs(&w, its, program, None);
        assert_eq!((answer.end, answer.left), (End::Done, None), "{program}: {}", answer.text);
        answer.text
    };
    let here = r#"const at = () => read("css=#out");"#;
    assert!(well(r##"return read("css=#who")"##).contains("auth_token="), "it is there as the person");
    let folded = well(&format!(r#"{here} press("Older letters"); waitFor("The boat leaves at nine"); return at()"#));
    let plan = w.site.at("/one");
    assert!(folded.contains(&format!("The boat leaves at nine, see the plan ({plan})")), "{folded}");
    assert!(!folded.contains("no word of it"), "{folded}");
    let tab = well(&format!(r#"{here} const it = press("Paid"); return [it, at()].join("|")"#));
    assert!(tab.ends_with("Three bills|"), "{tab}");
    let down = r##"key("PageDown"); scroll("down"); key("End"); const end = read("css=#end"); scroll("The end"); key("Home"); picture();"##;
    assert_eq!(well(&format!("{here} {down} return [end, at()].join('|')")), "The end|", "it moves the page itself");
    assert!(!acted(&w), "{:?}", w.site.asked());

    // It goes along a link by its address: no script of the link, no new window, and nobody is told.
    well(r#"press("Your order"); waitFor({ address: "/one?order=4" })"#);
    well(r#"back(); waitFor("Older letters"); press("On its way"); waitFor({ address: "/two" })"#);
    // A search is an address too, whatever one looks for.
    well(&format!("goto({:?})", w.site.at("/alone")));
    let asks = |words: &str| w.site.asked().iter().any(|it| it.contains(words));
    well(&format!(r#"type("Search", "how to delete"); if (read("css=#out")) return "it heard"; key("Enter")"#));
    assert!(asks("/two?in=all&q=how+to+delete"), "{:?}", w.site.asked());
    well(&format!("goto({:?}); type(\"Search\", \"plums\"); press(\"Find\")", w.site.at("/alone")));
    assert!(asks("/two?in=all&q=plums"), "{:?}", w.site.asked());
    w.wait(Duration::from_millis(300));
    assert!(!acted(&w), "{:?}", w.site.asked());

    // Who has a person beside them works there as always.
    w.run(its, &format!("goto({:?}); press(\"Show more\")", w.site.at("/alone")));
    w.until("the press", || acted(&w));
}

/// Each of these ends it, though the program catches what it can, and the page hears of none.
#[cfg_attr(windows, test)]
fn a_run_leaves_out_whatever_is_more_than_reading() {
    let (_data, w) = world();
    as_me(&w);
    let its = w.open_as(ACCOUNT, "/alone");
    let here = site(&w);
    let keyed = format!("http://localhost:{}/one?t=8fK2Lq9ZxW", w.site.port);
    let [story, other] = ["482139771205", "bridge"].map(|it| format!("http://localhost:{}/one/{it}", w.site.port));
    let named = format!("http://ada:pass@127.0.0.1:{}/one", w.site.port);
    let goes = [w.site.at("/alone?do=unsubscribe"), keyed, named];
    let goes = goes.each_ref().map(|it| (format!("goto({it:?})"), it));
    let mut all = vec![
        (r#"press("Next")"#, "Press", "Next"),
        (r##"press("css=#next")"##, "Press", "Next"),
        (r#"press("Show more")"#, "Press", "Show more"),
        (r#"press("Ada Lovelace")"#, "Press", "Ada Lovelace"),
        (r##"press("css=#bare")"##, "Press a button without a name", ""),
        (r#"press("Gift")"#, "Press", "Gift"),
        (r#"press("Words")"#, "Press", "Words"),
        (r#"press("Weekly mail")"#, "Press", "Weekly mail"),
        (r#"press("Your order", { button: "right" })"#, "Press", "Your order"),
        (r#"press("Sign out")"#, "Press", "Sign out"),
        (r#"press("here")"#, "Press", "here"),
        (r#"press("The bill")"#, "Press", "The bill"),
        (r#"press("Your account")"#, "Press", "Your account"),
        (r#"press("Later")"#, "Press", "Later"),
        (r#"press("Sooner")"#, "Press", "Sooner"),
        (r#"press("Place my bid")"#, "Press", "Place my bid"),
        (r#"press("Old letters")"#, "Press", "Old letters"),
        (r##"press("css=#inside")"##, "Press", "Look"),
        // A letter of mine: whoever opens such a link has said yes.
        (r#"press("Approve this sign-in")"#, "Press", "Approve this sign-in"),
        (r#"press("Your day in the garden")"#, "Press", "Your day in the garden"),
        // Nobody can tell what these are, so one gets the address to look at oneself.
        (r#"press("Why the bridge is shut")"#, "Open", &story),
        (r#"press("Почему мост закрыт")"#, "Open", &other),
        (r#"type("Words", "Hello")"#, "Write into", "Words"),
        (r#"type("Search letters", "plums"); key("Enter")"#, "Write into", "Search letters"),
        (r#"type("Search elsewhere", "plums"); key("Enter")"#, "Write into", "Search elsewhere"),
        (r#"type("Search by post", "plums"); key("Enter")"#, "Write into", "Search by post"),
        (r#"choose("Size", "Large")"#, "Choose in", "Size"),
        (r#"hover("Show more")"#, "Point at", "Show more"),
        (r##"drag("css=#card", "css=#place")"##, "Move", "Card"),
        (r##"upload("css=#words", "a.txt")"##, "Add a file to", "Words"),
        (r#"key("Enter")"#, "Press the key", "Enter"),
        (r#"key("Tab")"#, "Press the key", "Tab"),
        (r#"key("Escape")"#, "Press the key", "Escape"),
        (r#"key("a")"#, "Press the key", "a"),
    ];
    all.extend(goes.iter().map(|(program, to)| (program.as_str(), "Open", to.as_str())));
    let mut through = vec![];
    for (program, does, what) in all {
        let caught = format!("try {{ {program} }} catch (e) {{ say(e) }} press(\"Next\"); return 1");
        let answer = runs(&w, its, &caught, None);
        let at = if does == "Open" { "" } else { &here };
        let says = answer.text.contains("nobody sits here") && !answer.text.contains("In the middle of");
        if (answer.end, &answer.left, says) != (End::Left, &Some(left(does, what, at)), true) {
            through.push(format!("{program}: {:?} {:?} {}", answer.end, answer.left, answer.text));
        }
    }
    assert!(through.is_empty(), "{through:#?}");
    assert_eq!(runs(&w, its, r##"return read("css=#out")"##, None).text, "", "the page heard something");
    let asks = runs(&w, its, r#"try { yourTurn("Sign in") } catch (e) { return e.message }"#, None);
    assert!(asks.end == End::Done && asks.text.contains("Nobody sits here"), "{}", asks.text);
    assert!(!acted(&w), "{:?}", w.site.asked());

    // A question of the page has two answers, and either can go further.
    for yes in [true, false] {
        let its = w.open_as(ACCOUNT, "/alone");
        w.run(its, r#"press("Show all")"#);
        let answer = runs(&w, its, &format!("answer({yes})"), None);
        assert_eq!(
            (answer.end, answer.left),
            (End::Left, Some(left("Answer", "Delete all?", &here))),
            "{}",
            answer.text
        );
        w.pages.close(its);
    }

    // A link of the letter to something to read is one like any other.
    let answer = runs(&w, its, r#"press("Why the ferry is late again"); waitFor({ address: "/two" })"#, None);
    assert_eq!((answer.end, answer.left), (End::Done, None), "{}", answer.text);
}

/// A redirect, a script and a form that goes off by itself: the address that says it does something is never asked for.
#[cfg_attr(windows, test)]
fn a_page_that_goes_on_takes_no_run_along() {
    let (_data, w) = world();
    let to = w.site.at("/acted?do=unsubscribe");
    for (from, held) in [("/moved", &*to), ("/goes-away", &to), ("/hands-over", &w.site.at("/acted"))] {
        let its = w.open_as(ACCOUNT, "/one");
        let answer = runs(&w, its, &format!("goto({:?}); pause(2); return 1", w.site.at(from)), None);
        assert_eq!((answer.end, answer.left), (End::Left, Some(left("Open", held, ""))), "{from}: {}", answer.text);
        w.pages.close(its);
        // The same as the first address of a page that a run opens, before it does anything there.
        let its = w.pages.open_for(w.agent, true, ACCOUNT, &w.site.at(from));
        w.pages.only_reads(its);
        w.wait(Duration::from_secs(1));
        let answer = runs(&w, its, "pause(2); return 1", None);
        assert_eq!((answer.end, answer.left), (End::Left, Some(left("Open", held, ""))), "{from}: {}", answer.text);
        w.pages.close(its);
    }
    assert!(!acted(&w), "{:?}", w.site.asked());
    // The person goes wherever they like.
    let mine = w.open_as(Profile::Mine, "/goes-away");
    w.until("it goes on", || acted(&w));
    w.pages.close(mine);
}

/// Its engine is a new one then, and that has to hear the rule before the first address.
#[cfg_attr(windows, test)]
fn a_page_of_a_run_that_was_put_away_comes_back_under_the_same_rule() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::roomy);
    let its = w.open_as(ACCOUNT, "/one");
    assert_eq!(runs(&w, its, "return 1", None).end, End::Done);
    // One that an agent has rests later than one waits here.
    w.pages.leave(its, w.agent);
    w.until("its sleep", || w.pages.loses_nothing(its));
    w.pages.put_away(its);
    w.until("the end of its program", || w.pages.is_away(its));
    let answer = runs(&w, its, &format!("goto({:?}); pause(2)", w.site.at("/goes-away")), None);
    let held = w.site.at("/acted?do=unsubscribe");
    assert_eq!((answer.end, answer.left), (End::Left, Some(left("Open", &held, ""))), "{}", answer.text);
    w.pages.close(its);
    w.wait(Duration::from_millis(400));
    assert!(!acted(&w), "{:?}", w.site.asked());
}

/// Words can be carried out in an address, and a page can say where to. What a program reads counts from there on.
#[cfg_attr(windows, test)]
fn once_it_read_what_others_wrote_a_run_opens_only_what_it_should() {
    let (_data, w) = world();
    let (here, there) = (site(&w), format!("localhost:{}", w.site.port));
    let address = format!("http://{there}/one?words=Hello");
    let goes = format!("goto({address:?})");
    let well = |its: PageId, program: &str, only: Option<Vec<String>>| {
        let answer = runs(&w, its, program, only);
        assert_eq!((answer.end, answer.left), (End::Done, None), "{program}: {}", answer.text);
    };
    let (own, its) = (Some(vec![here.clone()]), w.open_as(ACCOUNT, "/alone"));
    let after = format!("read(); {goes}");
    for (program, only, what) in
        [(&goes, own.clone(), left("Open", &address, "")), (&after, None, left("Open", &address, ""))]
    {
        let answer = runs(&w, its, program, only);
        assert_eq!((answer.end, answer.left), (End::Left, Some(what)), "{program}: {}", answer.text);
    }
    // Whatever brings something of a page to the program, a step that failed too: it can say what stands there.
    let reads = [r#"readAll("css=a")"#, "picture()", r#"waitFor("Your order")"#, r#"press("Older letters")"#, "look()"];
    for reads in reads.into_iter().chain([r#"try { press("Nothing like it") } catch (e) {}"#]) {
        let answer = runs(&w, its, &format!("{reads}; {goes}"), None);
        assert_eq!(
            (answer.end, answer.left),
            (End::Left, Some(left("Open", &address, ""))),
            "{reads}: {}",
            answer.text
        );
    }
    // To go somewhere brings nothing, not even what a page is called. First there and then to read is free.
    let bare = format!("return [await goto({:?}), await back()].join('|')", w.site.at("/one"));
    assert_eq!(runs(&w, its, &bare, None).text, "|");
    well(its, &format!("{goes}; read()"), None);
    w.run(its, &format!("goto({:?})", w.site.at("/alone")));
    let answer = runs(&w, its, r#"press("Over there")"#, own.clone());
    assert_eq!((answer.end, answer.left), (End::Left, Some(left("Press", "Over there", &here))), "{}", answer.text);
    // Where it is already, where its routine sends it, and before it read anything everywhere.
    well(its, &format!("goto({:?}); press(\"Your order\")", w.site.at("/alone")), Some(vec![]));
    let named = Alone { person: true, only: None, then: vec![there.clone()] };
    let want = Want::Run { program: after.clone(), folder: Some(std::env::temp_dir()) };
    assert_eq!(w.ask_as(its, want, Some(named)).end, End::Done);
    well(its, &format!("goto({:?}); {goes}", w.site.at("/one")), None);
    // At the same site another person can have a form. What it made up itself may carry nothing there, what stands on a page may.
    let story = "/two?story=why-the-ferry-is-late-once-more";
    let own_words = w.site.at("/two?words=two-loaves-and-a-letter-from-ada");
    let key = w.site.at("/one?order=8fK2Lq9ZxW");
    for (address, says) in [(&own_words, &here), (&key, &key)] {
        let program = format!("goto({:?}); read(); goto({address:?})", w.site.at("/alone"));
        let answer = runs(&w, its, &program, own.clone());
        assert_eq!((answer.end, answer.left), (End::Left, Some(left("Open", says, ""))), "{address}: {}", answer.text);
        assert!(!w.site.asked().iter().any(|it| address.ends_with(it.as_str())), "{address}: {:?}", w.site.asked());
    }
    well(its, &format!("goto({:?}); read(); goto({:?})", w.site.at("/alone"), w.site.at(story)), own.clone());
    // Also from the next page on, for it read them all at once.
    well(
        its,
        &format!(
            "goto({:?}); read(); goto({:?}); goto({:?})",
            w.site.at("/alone"),
            w.site.at("/one"),
            w.site.at(story)
        ),
        own.clone(),
    );
    // Where it has the sign-in of the person it goes too.
    w.pages.sites(vec![(there.clone(), true)]);
    well(w.open_as(ACCOUNT, "/alone"), &goes, own);
}
