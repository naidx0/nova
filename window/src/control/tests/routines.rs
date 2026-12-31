//! Routines as 0.0.10 shows them, for whoever has none and for whoever has three.

use nova_model::RoutineId;

use super::*;

fn place(s: &mut Screen) {
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    s.press("#nova-tile");
    s.until("its place", |s| !s.all(".nova-does").is_empty());
    s.run(300.0);
}

fn makes(s: &mut Screen, words: &str) -> RoutineId {
    let many = s.window.nova.desk.routines().len();
    assert!(s.window.nova.act(|d| d.add_routine(words)));
    s.until("the engine has it", |s| s.window.nova.desk.routines().get(many).is_some_and(|it| it.rev > 0));
    s.run(300.0);
    s.window.nova.desk.routines()[many].id
}

#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_routines_that_still_run() {
    let mut s = Screen::new();
    place(&mut s);
    let sizes = [(1440.0, 900.0), (480.0, 900.0)];
    let both = |s: &mut Screen, name: &str| {
        for look in ["night", "black"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            for size in sizes {
                s.window.ui.set_viewport(size.0, size.1, 1.0);
                s.run(300.0);
                if size.0 < 1000.0 {
                    s.press("#itself");
                    s.run(400.0);
                }
                s.shots(&format!("still-{name}-{look}"), &[size], 400.0);
                if size.0 < 1000.0 {
                    key(s, Key::Escape);
                    s.run(300.0);
                }
            }
            s.window.ui.set_viewport(1440.0, 900.0, 1.0);
            s.run(300.0);
        }
    };
    both(&mut s, "none");
    for words in ["Every day at 8 say Two orders came", "Fridays at 16 say What was done", "Mondays at 9 say The stock"]
    {
        makes(&mut s, words);
    }
    both(&mut s, "run");
}
