//! What one does with letters one after the other for an hour: clear, take back, give to an agent, put off.
use super::*;
use nova_desk::notice::About;

const MIN: Ms = 60_000;
const DAY: Ms = 24 * 60 * MIN;

/// Elif and Dan ask something, Bo tells something, and Weekly goes to many.
fn four(data: &Path) {
    let mut it = Brain::open(&data.join("brain.db")).unwrap();
    let now = crate::nova::now();
    it.feed("ada", Kind::Mail, "ada@example.com", "").unwrap();
    let one = |(n, (who, title)): (usize, (&str, &str))| Came {
        ext: n.to_string(),
        talk: n.to_string(),
        title: title.into(),
        handle: format!("{}@example.com", who.to_lowercase()),
        name: who.into(),
        at: now - n as Ms * MIN,
        text: format!("The words of {who}."),
        important: Some(true),
        asks: Some(n > 1),
        bulk: n == 0,
        ..Came::default()
    };
    let all = [("Weekly", "Ten ideas"), ("Bo", "The barn"), ("Dan", "Lunch"), ("Elif", "The day")];
    it.put("ada", &all.into_iter().enumerate().map(one).collect::<Vec<_>>(), None, now).unwrap();
}

fn stands() -> Screen {
    let mut s = Screen::with(four);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    opens(&mut s);
    s.until("all four", |s| s.all(".mail-one").len() == 4 && s.window.nova.desk.needs_me() == 2);
    s.run(400.0);
    s
}

fn whose(s: &Screen) -> Vec<String> {
    s.each(".mail-who")
}

fn row(s: &Screen, who: &str) -> stencil_ui::NodeId {
    s.all(".mail-row").into_iter().find(|it| s.window.ui.text_content(*it).contains(who)).unwrap()
}

fn talk(s: &Screen, who: &str) -> Id {
    s.window.nova.desk.came().talks().find(|it| it.who == who).unwrap().id
}

fn takes(s: &mut Screen, who: &[&str]) {
    for who in who {
        let mark = s.part(row(s, who), ".mail-box");
        s.over(mark);
        s.press_with(mark, PointerButton::Primary);
        s.run(100.0);
    }
}

/// Letters, also such in which somebody asks something, and a question of an agent.
#[test]
fn one_press_on_several_has_one_undo_that_brings_all_of_them_back() {
    let mut s = Screen::with(four);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    // The first time says more.
    s.window.nova.act(|d| d.make_table(|it| it.knows_clear = true));
    s.say("free Red, Green\nsay Which paint?");
    s.until("it asks", |s| !s.all(".question").is_empty());
    opens(&mut s);
    s.until("all five", |s| s.all(".mail-one").len() == 5 && s.window.nova.desk.needs_me() == 3);
    s.run(400.0);
    let before = whose(&s);
    let asks = before.iter().find(|it| !["Weekly", "Bo", "Dan", "Elif"].contains(&&***it)).unwrap().clone();
    for all in [vec!["Bo", "Dan", "Elif"], vec!["Bo", "Dan", &*asks]] {
        takes(&mut s, &all);
        let top = s.rect(s.one(".mail-list"))[1];
        s.press(".centre-picked [data-does=\"settle\"]");
        let mut most = 0;
        for _ in 0..30 {
            s.run(50.0);
            std::thread::sleep(std::time::Duration::from_millis(5));
            most = most.max(s.each(".centre .act").iter().filter(|it| it.starts_with("Undo")).count());
        }
        s.still(&format!("smooth-cleared-{}", all.len()));
        assert_eq!(whose(&s).len(), 2, "{:?}", whose(&s));
        assert_eq!(most, 1, "one place says how all of it comes back: {}", s.says(".centre"));
        assert!(s.says(".centre-picked").contains("3 things cleared"), "{}", s.says(".centre-picked"));
        assert_eq!(s.rect(s.one(".mail-list"))[1], top);
        plain(&mut s, Key::Char('z'));
        s.until("all of them again", |s| whose(s) == before && s.window.nova.desk.needs_me() == 3);
        s.run(400.0);
        assert!(!s.says(".centre").contains("Undo"));
    }
}

/// While an agent has it nobody else is asked for it, and it comes back with what the agent made of it.
#[test]
fn what_an_agent_has_needs_nobody_until_the_agent_is_done() {
    let mut s = stands();
    let of = About::Talk(talk(&s, "Dan"));
    s.window.nova.act(|d| _ = d.send_to_agent(&[of], None));
    s.until("the agent has it", |s| s.window.ui.text_content(row(s, "Dan")).contains("With agent"));
    s.run(100.0);
    let with = |s: &Screen| s.window.nova.desk.stands_with(of) == Some(nova_desk::table::State::WithAgent);
    assert!(with(&s) && s.window.nova.desk.needs_me() == 1, "only one still needs a word");
    s.still("smooth-with-agent");
    s.until("the agent is done", |s| s.window.ui.text_content(row(s, "Dan")).contains("Agent is done"));
    s.run(100.0);
    assert_eq!(s.window.nova.desk.needs_me(), 2, "it is there again");
    s.still("smooth-agent-is-done");
}

/// Nobody is offered under every letter that agents read all of them. Whoever gave one to an agent that cannot read on is.
#[test]
fn that_agents_may_read_stands_only_where_one_has_a_letter() {
    let mut s = stands();
    let reads = |s: &mut Screen, who: &str| {
        let title = s.part(row(s, who), ".mail-title");
        s.press_with(title, PointerButton::Primary);
        s.until("the letter", |s| s.says(".mail-open").contains(&format!("The words of {who}")));
        s.run(300.0);
    };
    for who in ["Bo", "Dan"] {
        reads(&mut s, who);
        assert!(!s.says(".mail-open").contains("Let agents read"), "{}", s.says(".mail-open"));
        s.still(&format!("smooth-reads-{who}"));
    }
    let of = About::Talk(talk(&s, "Dan"));
    s.window.nova.act(|d| _ = d.send_to_agent(&[of], None));
    s.until("the offer", |s| s.says(".mail-open").contains("Let agents read ada@example.com"));
}

/// In Important everything is important, so that is said of none.
#[test]
fn a_letter_in_important_does_not_say_why_it_is_important() {
    let mut s = stands();
    for (part, says) in [("Everything", true), ("Important", false)] {
        s.window.nova.act(|d| d.look_for(|it| it.worth = part == "Important"));
        s.run(300.0);
        s.until("the letters", |s| s.says(".mail-list").contains("Bo"));
        let title = s.part(row(&s, "Bo"), ".mail-title");
        s.press_with(title, PointerButton::Primary);
        s.until("the letter", |s| s.says(".mail-open").contains("The words of Bo"));
        s.run(300.0);
        assert_eq!(s.says(".mail-open").contains("Important"), says, "{part}: {}", s.says(".mail-open"));
    }
}

/// It says until when, and that day stands in Later, in place of the one at which it came.
#[test]
fn what_is_put_off_says_until_when() {
    let mut s = stands();
    let id = talk(&s, "Bo");
    let until = s.window.nova.desk.now() + DAY;
    let says = format!("Until {}", s.window.nova.desk.at_the_wall(until));
    assert!(says.starts_with("Until tomorrow, "), "{says}");
    table::does(
        &mut s.window.nova,
        table::Is::Talk(id),
        nova_model::brain::DoTalk::Later(until),
        nova_desk::words::LATER,
    );
    s.until("it says so", |s| s.says(".centre-picked").contains(&says));
    s.still("smooth-put-off");
    s.window.nova.act(|d| d.look_for(|it| it.which = nova_model::brain::Which::Later));
    s.until("it lies in Later", |s| whose(s) == ["Bo"]);
    s.run(300.0);
    assert_eq!(s.each(".table-part h3"), ["Tomorrow"], "{}", s.says(".mail-list"));
    let time = s.window.nova.desk.at_the_wall(until).replace("tomorrow, ", "");
    assert!(s.says(".mail-one").ends_with(&time), "{}", s.says(".mail-one"));
    s.still("smooth-later");
}
