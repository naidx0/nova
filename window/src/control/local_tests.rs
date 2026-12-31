//! The models that run on this computer, in Connections and in the list of models.

use nova_desk::{HERE, locals};
use nova_model::{
    Down,
    local::{BROKE_OFF, Goes, Local, LocalIs, LocalModel, Missing, Step},
};
use serde_json::json;
use stencil_ui::{Key, Modifiers};

use super::tests::connected;
use crate::tests::Screen;

const ROW: &str = "#local-models";
const DOES: &str = "#local-models [data-does=does]";

fn omp(data: &std::path::Path) {
    let one = json!([{"name": "omp", "label": "Oh My Pi", "version": "17.0.0", "signed_in": true, "local": true}]);
    std::fs::write(data.join("agents.json"), one.to_string()).unwrap();
}

/// From the offer to the tick, with the engine of Nova and an Ollama that only pretends.
#[test]
fn one_press_brings_a_model_that_then_stands_among_the_others() {
    let mut s = Screen::with(|data| {
        omp(data);
        std::fs::write(data.join("local.json"), "[]").unwrap();
    });
    connected(&mut s);
    s.until("one that fits", |s| !s.all(ROW).is_empty());
    assert_eq!(s.says("#local-models .plug-what b"), locals::RUNS_HERE);
    assert_eq!(s.says("#local-models .plug-what span"), "MiMo 2.6 9B, small, made for code");
    assert_eq!(s.says(DOES), "Get it, 7 GB");
    s.shot("local-offer");
    s.press(DOES);
    let comes = |s: &Screen| s.says("#local-models .plug-what span").ends_with(" of 7 GB");
    s.until("it comes", comes);
    s.until("a part of it is here", |s| !s.says(ROW).contains(", 0.0 of"));
    assert_eq!((s.says(DOES).as_str(), s.all(".plug-part").len()), ("Stop", 1));
    s.shot("local-comes");
    s.press(DOES);
    s.until("it is stopped", |s| s.says(DOES) == "Get it, 7 GB" && s.all(".plug-part").is_empty());
    s.press(DOES);
    s.until("the tick", |s| s.says("#local-models .plug-what span") == "MiMo 2.6 9B");
    assert_eq!((s.all(DOES).len(), s.all("#local-models .plug-end .ico").len()), (0, 1));
    s.shot("local-there");

    s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(300.0);
    let thing = s.window.nova.here().unwrap();
    crate::talk::choose_model(&mut s.window.nova, thing);
    s.until("it can be chosen", |s| !s.all(".model-row.runs").is_empty());
    s.run(400.0);
    assert_eq!(s.each(".runs .models-name"), ["MiMo 2.6 9B"]);
    assert_eq!(s.each(".models-runs"), [locals::RUNS_HERE]);
    s.shot("local-picker");
    s.types("local");
    s.run(100.0);
    assert_eq!(s.each(".model-row .models-name"), ["MiMo 2.6 9B"], "it is found by what it is");
}

#[test]
fn without_a_row_the_search_says_that_none_fits() {
    let mut s = Screen::new();
    connected(&mut s);
    s.until("its engine said so", |s| s.window.nova.desk.no_model_here("ollama"));
    assert!(s.all(ROW).is_empty());
    s.press("#connect");
    s.types("ollama");
    s.run(100.0);
    assert_eq!(s.each(".plug-says"), [locals::NONE_FITS]);
}

fn plum(is: LocalIs) -> LocalModel {
    LocalModel {
        id: "ollama/plum:9b".into(),
        label: "Plum 9B".into(),
        by: "Ollama".into(),
        size: 7_800_000_000,
        takes: 9_500_000_000,
        is,
        words: "Small, for text and code".into(),
        ..LocalModel::default()
    }
}

/// Each way it can stand, narrow and wide: nothing is cut off, and there is one button at most.
#[test]
fn each_state_has_room_in_its_row() {
    let mut s = Screen::with(omp);
    connected(&mut s);
    s.until("its engine said so", |s| s.window.nova.desk.no_model_here("ollama"));
    let base = || Local { offers: vec![plum(LocalIs::Untried)], ..Local::default() };
    let goes = |step, no: &str| {
        let (id, label) = ("ollama/plum:9b".into(), "Plum 9B".into());
        Some(Goes { id, label, step, done: 3_100_000_000, of: 7_800_000_000, no: no.into() })
    };
    let missing = |there| vec![Missing { name: "Ollama".into(), there, ..Missing::default() }];
    let no = LocalModel { label: "Oak 7B".into(), ..plum(LocalIs::No("It cannot use tools.".into())) };
    let all = [
        ("full", Local { free: Some(4_800_000_000), ..base() }),
        ("needs", Local { goes: goes(Step::Programs, ""), missing: missing(false), ..base() }),
        ("closed", Local { missing: missing(true), ..base() }),
        ("comes", Local { goes: goes(Step::Download, ""), ..base() }),
        ("broke", Local { goes: goes(Step::Download, BROKE_OFF), ..base() }),
        ("tries", Local { goes: goes(Step::Try, ""), ..base() }),
        ("slow", Local { goes: goes(Step::Try, "It did not answer in ten minutes. It is too slow here."), ..base() }),
        ("no", Local { here: vec![no], ..base() }),
        ("lies", Local { here: vec![plum(LocalIs::Untried)], ..base() }),
        ("there", Local { here: vec![plum(LocalIs::Ready)], ..Local::default() }),
    ];
    for (wide, high) in [(1440.0, 900.0), (480.0, 640.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        let mut apart = None;
        for (name, it) in &all {
            s.window.nova.act(|d| d.hear(HERE, Down::Local(it.clone())));
            s.run(500.0);
            let row = s.rect(s.one(ROW));
            let below = s.rect(s.one("#join"))[1] - row[1];
            assert_eq!(*apart.get_or_insert(below), below, "{name} moves what is below it");
            for part in s.all("#local-models .plug-what span, #local-models .act") {
                let (whole, room) = (s.window.ui.scroll_size(part).w, s.window.ui.box_size(part).w);
                assert!(whole <= room + 0.5, "{name} at {wide} is cut off: {}", s.window.ui.text_content(part));
                let it = s.rect(part);
                assert!(
                    it[0] >= row[0] && it[0] + it[2] <= row[0] + row[2] + 0.5,
                    "{name} at {wide}: {it:?} in {row:?}"
                );
            }
            assert!(s.all(DOES).len() <= 1, "{name}");
            let node = s.one(ROW);
            s.window.ui.scroll_into_view(node, stencil_ui::ScrollBlock::Center);
            s.run(50.0);
            s.shot(&format!("local-{name}-{wide}"));
        }
    }
}

#[test]
fn a_model_is_deleted_only_after_a_yes() {
    let mut s = Screen::with(omp);
    connected(&mut s);
    s.until("its engine said so", |s| s.window.nova.desk.no_model_here("ollama"));
    let there = Local { here: vec![plum(LocalIs::Ready)], ..Local::default() };
    s.window.nova.act(|d| d.hear(HERE, Down::Local(there)));
    s.run(200.0);
    s.press("#local-models .plug-entry");
    s.run(500.0);
    assert!(s.says(ROW).contains("Plum 9B runs with Ollama. Takes 9.5 GB of memory."), "{}", s.says(ROW));
    s.press("#local-models [data-does=local-0]");
    s.run(400.0);
    assert!(s.text().contains("Delete Plum 9B?") && s.text().contains("Frees 7.8 GB on the disk"), "{}", s.text());
    s.shot("local-delete");
    s.press("#yes");
    // The engine of this test has no such models, and its answer shows that the act went to it.
    s.until("it was told", |s| s.window.nova.note().is_some_and(|it| it.contains("no models on this computer")));
}
