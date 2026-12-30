use nova_desk::View;

use crate::tests::Screen;

/// It was not to be seen in the talk itself that it is settled.
#[test]
fn a_settled_session_says_so_over_its_box_and_at_its_tab_and_comes_back_with_a_press() {
    let mut s = Screen::new();
    s.say("say Three crates are left.\ntool start {\"name\": \"Count\", \"words\": \"say Three\"}");
    // What it said before its last step is in the line of its work by then.
    s.until("both rest", |s| {
        s.text().contains("Three crates") && !s.all(".took").is_empty() && s.window.nova.desk.running().is_empty()
    });
    let boss = s.window.nova.here().unwrap();
    s.until("its helper", |s| s.window.nova.desk.helpers_of(boss).iter().any(|it| it.thing.is_some()));
    let helper = s.window.nova.desk.helpers_of(boss)[0].thing.unwrap();
    assert!(s.all(".talk-settled").is_empty());
    s.window.nova.act(|d| d.settle(boss, true));
    s.run(300.0);
    assert_eq!(s.all(".list .session").len(), 0, "its helper went with it");
    for (it, says) in [(boss, "A new message brings it back"), (helper, "With ")] {
        s.window.nova.act(|d| d.go(View::Thing(it)));
        s.until("it says so", |s| s.says(".pane.on .talk-settled").contains(says));
        assert!(s.says(".pane.on .talk-settled").starts_with("Settled"), "{}", s.says(".pane.on .talk-settled"));
        // Not the sign that a helper has while it is at work. The tab that was in front goes first.
        s.run(400.0);
        let tab = s.one(".tab.on");
        let has = |what: &str| s.window.ui.query_all_in(tab, what).unwrap().len();
        assert_eq!((has(".mark .rests"), has(".who")), (1, 0), "{says} {}", s.window.ui.text_content(tab));
        // Under a second nobody waited, and no time says zero.
        assert!(!s.each(".helper-time").contains(&"0 s".into()), "{:?}", s.each(".helper-time"));
    }
    if let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) {
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.window.nova.act(|d| d.go(View::Thing(boss)));
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(500.0);
            s.picture(&folder.join(format!("settled-{wide}.png")));
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.window.nova.act(|d| d.go(View::Thing(helper)));
        s.run(500.0);
        s.picture(&folder.join("settled-helper.png"));
    }
    s.tap(".pane.on .talk-settled [data-does=\"back\"]");
    s.until("it is back", |s| s.all(".talk-settled").is_empty() && !s.window.nova.desk.thing(boss).unwrap().settled);
    // A word brings it back as well.
    s.window.nova.act(|d| d.settle(boss, true));
    // As a press on its tab goes there: with the keyboard in its box.
    s.window.nova.act_then_type(|d| d.go(View::Thing(boss)));
    s.until("settled again", |s| !s.all(".pane.on .talk-settled").is_empty());
    s.run(300.0);
    s.say("say And two more");
    s.until("back", |s| s.all(".talk-settled").is_empty());
}
