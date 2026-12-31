//! Windows made with .NET, with the modern parts of Windows, and with a browser inside.

use crate::world::{Specimen, World, hidden, until};

fn reads(it: &Specimen, lines: &[&str]) {
    let w = World::new();
    let id = w.windows.lend(it.id()).expect("a window to lend");
    // A window that has just opened is not whole at once.
    let look = until("the whole window", || Some(w.look(id)).filter(|look| lines.iter().all(|l| look.contains(l))));
    println!("{look}");
    let all = w.does(id, "say(look({ all: true })); return read('Password')");
    assert!(!all.contains("swordfish") && all.ends_with("(hidden)"), "{all}");
}

fn works(it: &Specimen, program: &str, did: &[&str]) {
    let w = World::new();
    let id = w.windows.lend(it.id()).expect("a window to lend");
    let said = w.does(id, program);
    println!("{said}\n{:?}", it.log());
    let all = it.did();
    for line in did {
        assert!(all.iter().any(|d| d == line), "no {line} in {all:?}\n{said}");
    }
}

const FORM: &str = r#"type("Name", "Grace"); type("Password", "new one"); press("Remember me"); choose("Country", "Norway");
    press("Save"); waitFor("Saved it"); say(look()); return read("Name")"#;

#[test]
fn wpf_is_read() {
    if hidden("modern::wpf_is_read") {
        let lines = ["field \"Name\" = \"Ada\"", "password \"Password\" = (hidden)", "option \"Fruit 1\"", "Not saved"];
        reads(&Specimen::modern("wpf"), &lines);
    }
}

#[test]
fn wpf_is_worked_in() {
    if hidden("modern::wpf_is_worked_in") {
        // Its menus open only on a desktop that somebody sees: see `screen`.
        let program = format!("type('Loud', '40'); choose('Fruits', 'Fruit 700'); {FORM}");
        let did = ["loud 40", "fruit 699", "text Grace", "password 7", "remember True", "country 1", "save"];
        works(&Specimen::modern("wpf"), &program, &did);
    }
}

#[test]
fn forms_are_read() {
    if hidden("modern::forms_are_read") {
        let lines = ["field \"Name\" = \"Ada\"", "password \"Password\" = (hidden)", "= \"Item 1\"", "Not saved"];
        reads(&Specimen::modern("forms"), &lines);
    }
}

#[test]
fn forms_are_worked_in() {
    if hidden("modern::forms_are_worked_in") {
        let program = format!("menu('File > Save as'); {FORM}");
        let did = ["menu save", "text Grace", "password 7", "remember True", "country 1", "save"];
        works(&Specimen::modern("forms"), &program, &did);
        let program =
            "press('Ask'); waitFor('Really do it'); say(look()); press('Yes'); waitFor({ gone: 'Really do it' })";
        works(&Specimen::modern("forms"), program, &["asked Yes"]);
    }
}

#[test]
fn xaml_is_read() {
    if hidden("modern::xaml_is_read") {
        let lines = ["field \"Name\" = \"Ada\"", "password \"Password\" = (hidden)", "Not saved"];
        reads(&Specimen::modern("xaml"), &lines);
    }
}

#[test]
fn xaml_is_worked_in() {
    if hidden("modern::xaml_is_worked_in") {
        let did = ["text Grace", "password 7", "remember True", "country 1", "save"];
        works(&Specimen::modern("xaml"), FORM, &did);
    }
}

const PAGE: [&str; 4] =
    ["field \"Name\" = \"Ada\"", "password \"Password\" = (hidden)", "button \"Save\"", "Not saved"];

/// When it gets busy is its own affair: a page that nobody sees has slow clocks.
fn gets_words_when_it_is_busy(it: &Specimen) {
    let w = World::new();
    let id = w.windows.lend(it.id()).expect("a window to lend");
    w.does(id, "press('Get busy')");
    until("a busy page", || it.did().contains(&"busy".into()).then_some(()));
    assert_eq!(w.does(id, "type('Name', 'Grace'); return read('Name')"), "Grace");
    // It is typed in more than one step.
    let did = it.did();
    assert!(
        did.starts_with(&["busy".into(), "busy no more".into()]) && did.ends_with(&["text Grace".into()]),
        "{did:?}"
    );
}

#[test]
fn a_browser_is_read() {
    if hidden("modern::a_browser_is_read") {
        reads(&Specimen::new("page", &[]), &PAGE);
    }
}

const PAGE_WORK: &str = "type('Notes', 'one\\ntwo'); type('Name', 'Grace'); type('Password', 'new one'); press('Remember me'); \
    press('Save'); waitFor('Saved it'); try { choose('Country', 'Norway') } catch (e) { return e.message }";
const PAGE_DID: [&str; 5] = ["notes 7", "text Grace", "password 7", "remember true", "save"];

#[test]
fn a_browser_is_worked_in() {
    if hidden("modern::a_browser_is_worked_in") {
        works(&Specimen::new("page", &[]), PAGE_WORK, &PAGE_DID);
    }
}

#[test]
#[ignore = "by hand: NOVA_ELECTRON says where an electron.exe is"]
fn electron_is_read_and_worked_in() {
    if hidden("modern::electron_is_read_and_worked_in") {
        reads(&Specimen::electron(), &PAGE);
        works(&Specimen::electron(), PAGE_WORK, &PAGE_DID);
        gets_words_when_it_is_busy(&Specimen::electron());
    }
}

/// What is typed comes to a page when that has the time. Until then the old words stand there, and nobody changed them.
#[test]
fn a_browser_that_is_busy_gets_its_words_later() {
    if hidden("modern::a_browser_that_is_busy_gets_its_words_later") {
        gets_words_when_it_is_busy(&Specimen::new("page", &[]));
    }
}

/// The first question makes a browser build its tree anew, and a press in that moment was lost.
#[test]
fn the_first_press_in_a_fresh_page_arrives() {
    if hidden("modern::the_first_press_in_a_fresh_page_arrives") {
        for _ in 0..8 {
            let (w, it) = (World::new(), Specimen::new("page", &[]));
            let id = w.windows.lend(it.id()).expect("a window to lend");
            assert_eq!(w.does(id, "press('Save')"), "", "it answered");
            until("the press", || it.did().contains(&"save".into()).then_some(()));
        }
    }
}

/// It gets the press when it has the time, so nobody presses again and the agent hears how it is.
#[test]
fn a_page_that_does_not_answer_is_not_said_to_have_been_pressed() {
    if hidden("modern::a_page_that_does_not_answer_is_not_said_to_have_been_pressed") {
        let (w, it) = (World::new(), Specimen::new("page", &[]));
        let id = w.windows.lend(it.id()).expect("a window to lend");
        w.does(id, "press('Get busy')");
        until("a busy page", || it.did().contains(&"busy".into()).then_some(()));
        let said = w.fails(id, "press('Save'); press('Remember me')");
        assert_eq!(said, "The page has not answered to this press yet, so look before you press again. (line 1)");
        assert!(!it.did().contains(&"save".into()));
        assert_eq!(w.does(id, "waitFor('Saved it'); press('Remember me')"), "", "it answers again");
        assert_eq!(it.did(), ["busy", "busy no more", "save", "remember true"], "once each");
    }
}

/// Works in one of the made-up programs, and the person's mouse is not asked for. The window in front is for `screen`.
fn quietly(kind: &str, file: &std::path::Path, program: &str) -> Vec<String> {
    let (w, it) = (World::new(), Specimen::made(kind, file));
    let id = w.windows.lend(it.id()).expect("a window to lend");
    println!("{}", w.does(id, program));
    assert!(!w.news().iter().any(|n| matches!(n, nova_windows::News::Mouse(_))), "the mouse was asked for");
    std::thread::sleep(std::time::Duration::from_millis(300));
    it.did()
}

#[test]
fn a_press_on_an_old_tab_opens_its_page() {
    if hidden("modern::a_press_on_an_old_tab_opens_its_page") {
        let program = "press('Sounds'); press('Quiet hours'); press('Apply'); waitFor('are kept')";
        assert_eq!(quietly("settings", "".as_ref(), program), ["quiet True"]);
    }
}

#[test]
fn a_dialog_that_a_menu_opens_is_read_and_answered() {
    if hidden("modern::a_dialog_that_a_menu_opens_is_read_and_answered") {
        let folder = tempfile::tempdir().expect("a folder");
        let program = "menu('File > Close'); waitFor('Do you want to save'); press('Cancel')";
        assert_eq!(quietly("asks", folder.path(), program), ["asks", "said Cancel"]);
    }
}

#[test]
fn a_closed_menu_item_pressed_by_number_opens_its_menu_and_does_not_hang_its_dialog() {
    if hidden("modern::a_closed_menu_item_pressed_by_number_opens_its_menu_and_does_not_hang_its_dialog") {
        let folder = tempfile::tempdir().expect("a folder");
        let program = "const n = +look({ all: true }).match(/(\\d+)\\] menu item \"Close\"/)[1]; \
            press(n); waitFor('Do you want to save'); press('Cancel')";
        assert_eq!(quietly("asks", folder.path(), program), ["asks", "said Cancel"]);
    }
}

#[test]
fn what_a_program_only_paints_is_pressed_by_its_place_in_a_picture() {
    if hidden("modern::what_a_program_only_paints_is_pressed_by_its_place_in_a_picture") {
        // 7, + and 7 again. What the till shows changes meanwhile, and its keys do not.
        let program = "picture(); press({ x: 60, y: 140 }); press({ x: 330, y: 140 }); press({ x: 60, y: 140 })";
        assert_eq!(quietly("painted", "".as_ref(), program), ["key 7", "key +", "key 7"]);
    }
}

#[test]
fn a_place_is_pressed_only_after_a_picture_and_only_inside() {
    if hidden("modern::a_place_is_pressed_only_after_a_picture_and_only_inside") {
        let (w, it) = (World::new(), Specimen::made("painted", "".as_ref()));
        let id = w.windows.lend(it.id()).expect("a window to lend");
        let why = w.fails(id, "press({ x: 60, y: 140 })");
        assert!(why.contains("picture() first"), "{why}");
        // The bar of the window, where closing it is, and a place beside it.
        for place in ["{ x: 490, y: 14 }", "{ x: 4000, y: 140 }"] {
            let why = w.fails(id, &format!("picture(); press({place})"));
            assert!(why.contains("Nothing was pressed"), "{why}");
        }
        assert_eq!(it.did(), [""; 0]);
    }
}

#[test]
fn a_file_gets_another_name_in_a_list_of_files() {
    if hidden("modern::a_file_gets_another_name_in_a_list_of_files") {
        let folder = tempfile::tempdir().expect("a folder");
        // An ending that Windows knows is in its name or not, as the person has set it. This one is always there.
        std::fs::write(folder.path().join("draft.novatest"), "words").expect("a file");
        let program = "waitFor('draft.novatest'); press('option \"draft.novatest\"'); \
            key('F2', 'option \"draft.novatest\"'); pause(0.5); \
            const field = +look().match(/(\\d+)\\] field = \"draft.novatest\"/)[1]; type(field, 'final.novatest'); \
            key('Enter', field); waitFor('final.novatest')";
        quietly("folder", folder.path(), program);
        assert!(folder.path().join("final.novatest").exists());
    }
}

#[test]
fn a_dialog_for_a_name_hears_the_name_that_is_typed() {
    if hidden("modern::a_dialog_for_a_name_hears_the_name_that_is_typed") {
        let folder = tempfile::tempdir().expect("a folder");
        let program = "press('Save as'); type('choice \"File name:\"', 'new.txt'); press('button \"Save\"'); \
            waitFor({ gone: 'File name' })";
        assert_eq!(quietly("names", folder.path(), program), ["named new.txt"]);
    }
}

#[test]
fn a_key_with_ctrl_arrives_in_the_background_and_nothing_stays_held() {
    if hidden("modern::a_key_with_ctrl_arrives_in_the_background_and_nothing_stays_held") {
        let (w, it) = (World::new(), Specimen::modern("moves"));
        let id = w.windows.lend(it.id()).expect("a window to lend");
        w.does(id, "key('Ctrl+S'); key('Ctrl+Shift+Z'); key('Ctrl+Home'); key('F2')");
        let did = until("all of them", || Some(it.did()).filter(|did| did.iter().any(|it| it == "key F2")));
        assert_eq!(did, ["key S with Ctrl", "menu save", "key Z with Ctrl and Shift", "key Home with Ctrl", "key F2"]);
    }
}

#[test]
fn a_thing_is_dragged_in_the_background() {
    if hidden("modern::a_thing_is_dragged_in_the_background") {
        let (w, it) = (World::new(), Specimen::modern("moves"));
        let id = w.windows.lend(it.id()).expect("a window to lend");
        w.does(id, "drag('Card', 'Done')");
        let did = until("it is put down", || Some(it.did()).filter(|did| did.len() > 1));
        assert_eq!(did, ["takes", "puts True"]);
    }
}

/// The system carries it to the place of the real pointer, which is the person's, and drops it there.
#[test]
fn what_the_system_would_drop_under_the_real_pointer_is_given_up() {
    if hidden("modern::what_the_system_would_drop_under_the_real_pointer_is_given_up") {
        let (w, it) = (World::new(), Specimen::modern("moves"));
        let id = w.windows.lend(it.id()).expect("a window to lend");
        let why = w.fails(id, "drag('Parcel', 'Done')");
        assert!(why.contains("Nothing was dropped"), "{why}");
        until("it is over", || it.did().iter().any(|it| it.starts_with("carried")).then_some(()));
        assert_eq!(it.did(), ["carried None"]);
        w.does(id, "press('Done')");
    }
}
