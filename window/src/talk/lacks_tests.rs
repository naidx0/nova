use nova_desk::services::{self, Service};
use nova_model::servers::Works;
use stencil_ui::{EditCommand, InputEvent};

use crate::control::orchard::{Orchard, allow, deny};
use crate::tests::Screen;

/// A service of our own, under a name that nobody else in this program has.
fn orchard() -> (std::sync::Arc<Orchard>, &'static Service) {
    let site = Orchard::open();
    let name = format!("Orchard{}", site.link().split([':', '/']).nth(4).unwrap());
    let service = services::pretend(&name, &site.link());
    (site, service)
}

/// While an answer comes in a short talk the line still goes down with it. Nobody presses what moves.
fn press(s: &mut Screen, what: &str) {
    let place = |s: &mut Screen| {
        let node = s.one(what);
        s.rect(node)
    };
    let mut before = place(s);
    loop {
        std::thread::sleep(std::time::Duration::from_millis(60));
        s.run(100.0);
        let now = place(s);
        if now == before {
            return s.press(what);
        }
        before = now;
    }
}

fn went(s: &Screen) -> usize {
    s.window.nova.went.len()
}

#[test]
fn an_agent_looks_for_a_service_and_goes_on_in_the_same_turn_when_i_allow_it() {
    let (_site, service) = orchard();
    let mut s = Screen::new();
    let words = service.key;
    s.say(&format!(
        "tool find_tool {{\"words\":\"{words} ticket\"}}\nhold\ntool find_tool {{\"words\":\"count\"}}\nsay After it"
    ));
    s.until("the offer", |s| s.says(".lacks").contains("would help here"));
    assert!(s.says(".lacks").contains(&format!("It looked for \"{words} ticket\"")), "{}", s.says(".lacks"));
    press(&mut s, ".lacks-yes");
    s.until("the browser", |s| went(s) == 1);
    s.until("it waits", |s| s.says(".lacks").contains("Press Allow in your browser"));
    allow(&s.window.nova.went[0]);
    s.until("it is there", |s| {
        s.says(".lacks").contains("is connected") && s.says(".lacks").contains("1 tool. It goes on where it was.")
    });
    let here = s.window.nova.here().unwrap();
    assert!(s.window.nova.desk.running().contains(&here), "the turn still goes on");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it goes on", |s| s.says(".answer").contains("After it"));
    assert_eq!(s.all(".bubble p").len(), 1, "nothing was said for me while it worked");
    s.jump(6.0);
    assert!(s.all(".lacks").is_empty(), "then the line goes");
}

#[test]
fn when_the_turn_is_over_the_agent_is_told_to_go_on() {
    let (_site, service) = orchard();
    let mut s = Screen::new();
    s.say(&format!("tool find_tool {{\"words\":\"{}\"}}\nsay I cannot read it", service.key));
    let here = s.window.nova.here().unwrap();
    s.until("the offer", |s| !s.all(".lacks-yes").is_empty() && !s.window.nova.desk.running().contains(&here));
    s.types("half a thought");
    press(&mut s, ".lacks-yes");
    s.until("the browser", |s| went(s) == 1);
    deny(&s.window.nova.went[0]);
    s.until("why not", |s| {
        s.says(".lacks").contains("You did not allow Nova to connect.") && !s.all(".lacks-yes").is_empty()
    });
    press(&mut s, ".lacks-yes");
    s.until("the browser again", |s| went(s) == 2);
    allow(&s.window.nova.went[1]);
    s.until("it was told", |s| s.says(".bubble p").contains(&format!("{} is connected now. Go on.", service.name)));
    assert_eq!(s.window.nova.desk.paper(here).text, "half a thought");
}

#[test]
fn not_now_counts_for_this_project_and_also_after_a_restart() {
    let (_site, service) = orchard();
    let mut s = Screen::new();
    let looks = format!("tool find_tool {{\"words\":\"{}\"}}\nsay Without it", service.key);
    s.say(&looks);
    s.until("the offer", |s| !s.all(".lacks-no").is_empty() && s.says(".answer").contains("Without it"));
    press(&mut s, ".lacks-no");
    assert!(s.all(".lacks").is_empty());
    s.run(1500.0);
    let mut s = s.again();
    s.until("the talk", |s| s.says(".answer").contains("Without it"));
    s.say(&looks);
    s.until("it looked again", |s| s.log().matches("find_tool").count() >= 2 || s.all(".answer").len() >= 2);
    s.run(300.0);
    assert!(s.all(".lacks").is_empty());
}

#[test]
fn a_link_in_the_box_offers_its_service_before_it_is_sent() {
    let mut s = Screen::new();
    s.types("What is in https://linear.app/acme/issue/PAY-12");
    assert!(
        s.says(".lacks").contains("Linear would help here") && s.says(".lacks").contains("To open the link you wrote")
    );
    s.does(InputEvent::Command(EditCommand::SelectAll));
    s.types("What is in https://example.com");
    assert!(s.all(".lacks").is_empty());
}

#[test]
fn one_can_leave_the_browser_open_and_say_no_here() {
    let (_site, service) = orchard();
    let mut s = Screen::new();
    s.say(&format!("tool find_tool {{\"words\":\"{}\"}}\nsay So", service.key));
    s.until("the offer", |s| !s.all(".lacks-yes").is_empty() && s.says(".answer").contains("So"));
    press(&mut s, ".lacks-yes");
    s.until("the browser", |s| went(s) == 1 && s.says(".lacks").contains("Press Allow"));
    press(&mut s, ".lacks-no");
    s.until("it is offered again", |s| !s.all(".lacks-yes").is_empty());
    assert_ne!(s.window.nova.desk.servers()[0].works, Works::Yes);
}

/// A few letters of its name in Find, and one press.
#[test]
fn find_connects_a_service_by_a_few_letters() {
    let (_site, service) = orchard();
    let mut s = Screen::new();
    s.press("#find");
    s.types("o");
    s.run(100.0);
    assert!(s.all(".hit[id^=find-]").is_empty(), "one letter is too little to mean a service: {}", s.says(".find"));
    s.types(&service.key[1..]);
    s.run(100.0);
    assert_eq!(s.says(".hit.on .name"), format!("Connect {}", service.name));
    s.press(&format!("#find-{}", service.key));
    s.until("one small question", |s| s.says(".yes-title").contains(&service.name));
    assert_eq!(went(&s), 0, "nothing opens before the yes");
    s.press("#yes");
    s.until("the browser", |s| went(s) == 1);
    // It fades, and the browser can be quicker than that.
    s.run(300.0);
    assert!(s.all(".find").is_empty());
    assert!(s.says(".plug-row").contains("Press Allow in your browser"), "its row says what is next: {}", s.text());
    allow(&s.window.nova.went[0]);
    s.until("it is there", |s| s.says(".plug-row").contains("Your agents can use it"));
    let row = format!("#server-{}", s.window.nova.desk.servers()[0].id);
    s.press(&format!("{row} .entry"));
    assert_eq!(s.all(&format!("{row} [data-does=\"more\"]")).len(), 1, "it is open");
    assert!(s.all(&format!("{row} [data-does=\"tools\"]")).is_empty(), "everybody knows what {} is for", service.name);
    s.press("#find");
    s.types(service.key);
    s.run(100.0);
    assert!(s.all(".hit[id^=find-]").is_empty(), "it is connected already: {}", s.says(".find"));
}

/// Nobody has to know where services are connected.
#[test]
fn who_says_in_the_box_that_they_want_a_service_is_offered_it() {
    let (_site, service) = orchard();
    let mut s = Screen::new();
    s.types("I want");
    s.run(100.0);
    assert!(s.all(".lacks").is_empty());
    s.types(&format!(" {}", service.name));
    s.until("the offer", |s| s.says(".lacks").contains(&format!("{} would help here", service.name)));
    press(&mut s, ".lacks-yes");
    s.until("the browser", |s| went(s) == 1);
    allow(&s.window.nova.went[0]);
    s.until("it is there", |s| s.says(".lacks").contains("is connected"));
}
