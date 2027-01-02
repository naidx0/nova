//! `@` and `/` in the box, with real keys and a real engine.

use nova_desk::{Command, Over, Side, View};
use stencil_ui::css::Property;
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, NodeId, PointerButton, ScrollBlock};

use crate::tests::Screen;

const FILES: [&str; 5] = ["src/pay.rs", "src/pay_card.rs", "src/cart.rs", "docs/Opening hours.md", "店舗/営業.md"];

/// A session in the folder of a shop, with a second one beside it in the list.
fn shop() -> (Screen, tempfile::TempDir) {
    let mut s = Screen::new();
    let folder = tempfile::Builder::new().prefix("shop").tempdir().unwrap();
    for file in FILES {
        let file = folder.path().join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "one line\n").unwrap();
    }
    super::projects::of(&mut s.window.nova, folder.path());
    s.run(64.0);
    for says in ["Refund rules", "Pay by card"] {
        s.window.nova.act(|d| d.run(Command::New(nova_desk::Strip::Agent)));
        s.run(64.0);
        s.works_in(&folder.path().file_name().unwrap().to_string_lossy());
        s.window.nova.focus_box();
        s.run(32.0);
        s.say(&format!("say {says}"));
        s.until("an answer", |s| s.says(".pane.on .answer").contains(says));
        s.until("it rests", |s| s.window.nova.desk.running().is_empty());
        let here = s.window.nova.here().unwrap();
        s.window.nova.act(|d| d.rename(here, says));
    }
    s.run(64.0);
    (s, folder)
}

fn key(s: &mut Screen, key: Key) {
    s.key(key, Modifiers::default());
}

fn value(s: &Screen) -> String {
    s.window.ui.input_value(s.one(".pane.on .field")).to_owned()
}

/// The kit hears the key first, and what nothing took takes a letter away.
fn back(s: &mut Screen) {
    let was = value(s);
    key(s, Key::Backspace);
    if value(s) == was {
        s.does(InputEvent::Command(EditCommand::DeleteBackward));
        s.run(32.0);
    }
}

fn clears(s: &mut Screen) {
    s.does(InputEvent::Command(EditCommand::SelectAll));
    back(s);
    assert_eq!(value(s), "");
}

fn lit(s: &Screen) -> String {
    s.says(".name-row.on .is")
}

/// The files are there: they are asked for with the first letter.
fn files(s: &mut Screen) {
    s.types("@cart");
    s.until("the files", |s| lit(s) == "cart.rs");
    clears(s);
}

#[test]
fn the_list_stands_over_the_box_and_enter_leaves_a_chip_that_one_backspace_takes() {
    let (mut s, _folder) = shop();
    files(&mut s);
    s.types("look at @pay");
    let (list, paper) = (s.rect(s.one(".names")), s.rect(s.one(".pane.on .box")));
    assert!(
        (list[1] + list[3] + 8.0 - paper[1]).abs() < 1.0 && list[0] == paper[0] && list[2] == paper[2],
        "{list:?} {paper:?}"
    );
    assert!(s.all(".name-row").len() <= 8 && s.says(".name-row.on .whose") == "File");
    for row in s.all(".name-row") {
        let [is, tells, whose] = [".is", ".tells", ".whose"].map(|it| s.rect(s.part(row, it)));
        let row = s.rect(row);
        assert!(
            is[0] + is[2] <= tells[0] && tells[0] + tells[2] <= whose[0],
            "one behind the other: {is:?} {tells:?} {whose:?}"
        );
        assert!(
            (whose[0] + whose[2] + 10.0 - row[0] - row[2]).abs() < 1.0 && tells[1] >= row[1] && tells[3] <= row[3],
            "{row:?} {whose:?} {tells:?}"
        );
    }
    // The window gets narrower under it.
    s.window.ui.set_viewport(700.0, 900.0, 1.0);
    s.run(100.0);
    let (list, paper) = (s.rect(s.one(".names")), s.rect(s.one(".pane.on .box")));
    assert!(list[0] == paper[0] && list[2] == paper[2], "{list:?} {paper:?}");
    let first = lit(&s);
    key(&mut s, Key::Down);
    assert_ne!(lit(&s), first);
    key(&mut s, Key::Up);
    key(&mut s, Key::Enter);
    let text = format!("look at @{first} ");
    assert_eq!((value(&s), s.all(".names").len(), s.all(".grounds i").len()), (text.clone(), 0, 1));
    // The ground lies under its letters.
    let ground = s.rect(s.one(".grounds i"));
    assert!(ground[2] > 40.0 && ground[3] > 14.0 && ground[1] > paper[1], "{ground:?}");
    key(&mut s, Key::Backspace);
    assert_eq!((value(&s).as_str(), s.all(".grounds i").len()), ("look at ", 0));
    s.does(InputEvent::Command(EditCommand::Undo));
    s.run(32.0);
    assert_eq!((value(&s), s.all(".grounds i").len()), (text, 1), "undo brings it back");

    // Sent, a press opens it beside the talk. The agent got its path.
    s.types("now");
    key(&mut s, Key::Enter);
    s.until("it was sent", |s| s.all(".row-mine").len() == 2);
    assert_eq!((s.says(".row-mine .named"), s.all(".row-mine .file").len()), (format!("@{first}"), 0));
    s.press(".row-mine .named");
    s.until("the file", |s| crate::files::tests::named(s) == first);
}

#[test]
fn a_project_is_a_folder_and_a_press_opens_it() {
    let (mut s, folder) = shop();
    let name = folder.path().file_name().unwrap().to_string_lossy().into_owned();
    s.types(&format!("@{}", &name[..6]));
    s.until("the project", |s| lit(s) == name);
    assert_eq!(s.says(".name-row.on .whose"), "Project");
    key(&mut s, Key::Enter);
    key(&mut s, Key::Enter);
    s.until("it was sent", |s| s.says(".row-mine .named") == format!("@{name}"));
    s.press(".row-mine .named");
    assert_eq!(
        s.window.nova.went.last().map(|it| it.ends_with(&name) && it.starts_with("open ")),
        Some(true),
        "{:?}",
        s.window.nova.went
    );
}

/// Each letter and the key that ends it, in one picture.
#[test]
fn enter_before_the_next_picture_takes_what_fits_the_last_letter() {
    let (mut s, _folder) = shop();
    files(&mut s);
    for letter in "@cart".chars() {
        s.does(InputEvent::Text(letter.to_string()));
    }
    key(&mut s, Key::Enter);
    assert_eq!(value(&s), "@cart.rs ");
    assert_eq!(s.all(".row-mine").len(), 1, "nothing was sent");
}

#[test]
fn only_a_sign_that_one_types_opens_the_list() {
    let (mut s, _folder) = shop();
    files(&mut s);
    for text in ["pay@cart", "https://cart", "/usr/bin", "src/cart", "@zzzz", "/zzzz", "@ cart", "/ model"] {
        s.types(text);
        assert_eq!(s.all(".names").len(), 0, "{text}");
        clears(&mut s);
    }
    s.does(InputEvent::Paste("@cart".into()));
    s.run(64.0);
    assert_eq!((value(&s).as_str(), s.all(".names").len()), ("@cart", 0), "pasted");
    clears(&mut s);
    s.types("see @src/car");
    assert_eq!(lit(&s), "cart.rs", "by its path: that stroke is no sign");
    clears(&mut s);
    s.types("@営");
    assert_eq!(lit(&s), "営業.md", "another script");
    // Escape leaves the letters and what goes on is no name, until there is another sign.
    key(&mut s, Key::Escape);
    s.run(32.0);
    s.types("業");
    assert_eq!((value(&s).as_str(), s.all(".names").len()), ("@営業", 0));
    s.types(" @cart");
    assert_eq!(lit(&s), "cart.rs");
    // A press beside it does the same, and one on a row takes it.
    s.press(".pane.on .answer");
    s.run(32.0);
    assert_eq!(s.all(".names").len(), 0);
    s.window.nova.focus_box();
    s.run(32.0);
    clears(&mut s);
    s.types("@hours");
    s.press(".name-row");
    s.run(32.0);
    assert_eq!((value(&s).as_str(), s.all(".grounds i").len()), ("@Opening hours.md ", 1));
}

#[test]
fn what_needs_no_words_is_done_at_once_and_the_rest_waits_for_them() {
    let (mut s, _folder) = shop();
    let here = s.window.nova.here().unwrap();
    let name = |s: &Screen| s.window.nova.desk.thing(here).unwrap().name.clone();
    s.types("/pin");
    assert_eq!((lit(&s).as_str(), s.says(".name-row.on .whose").as_str()), ("pin", "Nova"));
    key(&mut s, Key::Enter);
    s.until("it is pinned", |s| s.window.nova.desk.thing(here).unwrap().pinned);
    assert_eq!(value(&s), "");
    s.types("/ren");
    key(&mut s, Key::Tab);
    assert_eq!((value(&s).as_str(), s.all(".grounds i").len()), ("/rename ", 1));
    key(&mut s, Key::Enter);
    assert!(
        s.window.nova.note().is_some_and(|it| it.contains("/rename")) && value(&s) == "/rename ",
        "it says what is missing"
    );
    s.types("Card payments");
    key(&mut s, Key::Enter);
    s.until("its new name", |s| name(s) == "Card payments");
    assert_eq!((value(&s).as_str(), s.all(".row-mine").len()), ("", 1), "nothing of it was said to the agent");
    s.types("/set");
    key(&mut s, Key::Down);
    key(&mut s, Key::Up);
    s.types("tings");
    key(&mut s, Key::Enter);
    s.until("the settings", |s| s.window.nova.desk.over() == Over::Settings);
    key(&mut s, Key::Escape);
    s.until("they are gone", |s| s.window.nova.desk.over() == Over::Nothing);
    s.types("/mod");
    assert_eq!(lit(&s), "model", "in a box that was sent");
    key(&mut s, Key::Enter);
    s.until("the models", |s| !s.all(".models").is_empty() || !s.all(".hard").is_empty());
}

#[test]
fn it_is_there_in_a_new_session_beside_and_in_novas_talk() {
    let (mut s, _folder) = shop();
    s.until("Nova is known", |s| s.window.nova.desk.nova().is_some());
    s.window.nova.act(|d| d.split(Side::Right));
    s.run(300.0);
    s.window.nova.focus_box();
    s.run(32.0);
    s.types("/usa");
    assert_eq!(lit(&s), "usage", "in an empty half");
    clears(&mut s);
    s.window.nova.act(|d| d.run(Command::Nova));
    s.window.nova.focus_box();
    s.run(100.0);
    s.types("what about @pay by");
    assert_eq!((lit(&s).as_str(), s.says(".name-row.on .whose").as_str()), ("Pay by card", "Session"), "{}", value(&s));
    key(&mut s, Key::Enter);
    key(&mut s, Key::Enter);
    s.until("it was sent", |s| s.says(".row-mine .named") == "@Pay by card");
    let line = "Stop none of another project: [Pay by card](nova:";
    s.until("the agent hears of it", |s| s.log().contains(line));
    s.press(".row-mine .named");
    let is = |s: &Screen| s.window.nova.here().and_then(|it| Some(s.window.nova.desk.thing(it)?.name.clone()));
    s.until("it is in front", |s| is(s).is_some_and(|it| it == "Pay by card"));
    assert!(matches!(s.window.nova.desk.front(), View::Thing(_)));
}

/// `NOVA_PICTURES=<folder>`: each sign in a session, beside, and in Nova's talk, at two widths.
#[test]
#[ignore = "takes pictures, for a person to look at"]
fn pictures_of_names() {
    let (mut s, _folder) = shop();
    s.until("Nova is known", |s| s.window.nova.desk.nova().is_some());
    files(&mut s);
    let shoot = |s: &mut Screen, place: &str| {
        for (sign, types) in [("at", "Compare @pay"), ("slash", "/"), ("chips", "")] {
            if sign == "chips" {
                let [one, other] = if place == "nova" { ["refund", "pay by"] } else { ["cart", "hours"] };
                s.types(&format!("Look at @{one}"));
                key(s, Key::Enter);
                s.types(&format!("and @{other}"));
                key(s, Key::Enter);
                s.types("and say what is wrong");
            } else {
                s.types(types);
            }
            s.shots(&format!("{place}-{sign}"), &[(900.0, 700.0), (1440.0, 900.0)], 300.0);
            clears(s);
        }
    };
    shoot(&mut s, "session");
    s.window.nova.act(|d| d.split(Side::Right));
    s.run(300.0);
    s.window.nova.focus_box();
    s.run(32.0);
    shoot(&mut s, "beside");
    s.window.nova.act(|d| d.run(Command::Nova));
    s.window.nova.focus_box();
    s.run(300.0);
    shoot(&mut s, "nova");
    s.types("Look at @refund");
    key(&mut s, Key::Enter);
    key(&mut s, Key::Enter);
    shoot(&mut s, "sent");
}

#[test]
fn while_the_names_stand_there_nothing_else_says_that_enter_is_for_it() {
    let (mut s, _folder) = shop();
    s.press("#new-tab");
    s.run(100.0);
    s.types("Look at ");
    let hidden = |s: &Screen| s.all(".pane.on .waits > .others").len();
    assert_eq!((s.all(".pane.on .ways").len(), hidden(&s)), (1, 0));
    s.types("@");
    s.until("the names", |s| !s.all(".names").is_empty());
    assert_eq!(hidden(&s), 1, "Ask, Enter goes while Enter takes a name");
    key(&mut s, Key::Escape);
    s.until("no names", |s| s.all(".names").is_empty());
    assert_eq!(hidden(&s), 0);
}

/// Nobody had moved, and Enter took the third row, because new files came in above it.
#[test]
fn what_comes_in_above_the_first_row_is_the_first_row() {
    let (mut s, folder) = shop();
    let name = folder.path().file_name().unwrap().to_string_lossy().into_owned();
    s.types("@shop");
    s.until("the project", |s| lit(s) == name);
    clears(&mut s);
    std::fs::write(folder.path().join("shop.html"), "new\n").unwrap();
    s.types("@shop");
    s.until("the new file", |s| s.each(".name-row").iter().any(|it| it.contains("shop.html")));
    assert_eq!(lit(&s), "shop.html", "over the project");
}

/// How far down the list is, and that there is more than one sees.
fn down(s: &mut Screen) -> f32 {
    let list = s.one(".names");
    assert!(s.window.ui.max_scroll(list).y > 60.0, "there is more than one sees");
    s.window.ui.node(list).scroll.y
}

/// "Scrolling the @ menu is a little jagged and it pulls up super often": whatever an agent did drew the box anew, and
/// each time the list went back to its first row.
#[test]
fn the_list_stays_where_one_scrolled_it_while_agents_work() {
    let (mut s, _folder) = shop();
    files(&mut s);
    s.say("sleep 900\nrun make\nsleep 300\nran make => ok\nsleep 300\nrun make two\nsleep 300\nran make two => ok\nsay All made");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    s.types("@");
    s.until("the files", |s| s.each(".name-row").iter().any(|it| it.contains("cart.rs")));
    s.wheel(".names", 90.0);
    let (was, rows) = (down(&mut s), s.each(".name-row .is"));
    assert!(was > 50.0, "{was}");
    let mut least = was;
    let began = std::time::Instant::now();
    // In its answer: the words of the person say it, too, and then nothing would have happened yet.
    let made = |s: &Screen| s.says(".pane.on .answer").contains("All made");
    assert!(!made(&s), "it is still at it");
    while !made(&s) {
        assert!(began.elapsed().as_secs() < 20, "it never ended");
        s.run(16.0);
        least = least.min(down(&mut s));
    }
    s.run(64.0);
    assert_eq!((least, down(&mut s)), (was, was), "it went by itself");
    assert_eq!(s.each(".name-row .is"), rows, "a row went from under the pointer");
    // With the keys one goes to what one does not see, and it comes.
    let many = rows.len();
    for _ in 1..many {
        key(&mut s, Key::Down);
    }
    s.run(32.0);
    assert!(down(&mut s) > was, "the chosen row is in sight");
    // Another letter is another list, and that begins at its top.
    s.types("p");
    s.run(32.0);
    assert_eq!(s.window.ui.node(s.one(".names")).scroll.y, 0.0);
}

/// What one went to stays chosen, also when something new was said there meanwhile. Only the time behind it is another one.
#[test]
fn the_chosen_row_stays_chosen_when_something_happens_there() {
    let (mut s, _folder) = shop();
    let other = s.window.nova.desk.things().find(|it| it.name == "Refund rules").unwrap().id;
    s.types("@");
    s.until("the names", |s| s.all(".name-row").len() > 4);
    while lit(&s) != "Refund rules" {
        key(&mut s, Key::Down);
    }
    let touched = |s: &Screen| s.window.nova.desk.thing(other).unwrap().touched;
    let (here, was) = (s.window.nova.here().unwrap(), touched(&s));
    s.window.nova.act(|d| d.say(other, "say Once more"));
    s.until("it answered", |s| touched(s) > was && s.window.nova.desk.running().is_empty());
    s.window.nova.act(|d| d.rename(here, "Another name"));
    s.run(100.0);
    assert_eq!(lit(&s), "Refund rules");
}

/// Who went away from it is done with it. It stood there again each time one came back to the box.
#[test]
fn a_list_that_one_left_does_not_come_again_by_itself() {
    let (mut s, _folder) = shop();
    s.types("Look at @cart");
    s.until("the names", |s| !s.all(".names").is_empty());
    let field = s.one(".pane.on .field");
    s.window.ui.blur();
    s.run(64.0);
    assert_eq!(s.all(".names").len(), 0);
    s.window.nova.focus_box();
    s.run(64.0);
    assert_eq!((s.window.ui.focused(), s.all(".names").len()), (Some(field), 0), "nobody typed a sign");
    s.types(" @pay");
    assert_eq!(s.all(".names").len(), 1, "a new sign");
}

/// "Slash commands didn't seem to work": Nova's own talk never asked for them, and an unknown one went out without a word.
#[test]
fn a_slash_has_the_commands_of_the_agent_everywhere_and_an_unknown_one_is_said() {
    let (mut s, _folder) = shop();
    s.press("#new-tab");
    s.run(100.0);
    s.types("/");
    let has = |s: &Screen| s.each(".name-row .is").iter().any(|it| it == "where");
    assert!(has(&s), "at once in a new tab: {:?}", s.each(".name-row .is"));
    clears(&mut s);
    s.window.nova.act(|d| d.run(Command::Nova));
    s.window.nova.focus_box();
    s.run(100.0);
    s.types("/");
    assert!(has(&s), "in Nova's own talk: {:?}", s.each(".name-row .is"));
    clears(&mut s);
    s.types("/whe");
    key(&mut s, Key::Enter);
    key(&mut s, Key::Enter);
    s.until("it was sent as it is", |s| s.log().lines().any(|it| it.trim_end() == "say /where"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    let many = s.all(".row-mine").len();
    s.types("/zzz");
    key(&mut s, Key::Enter);
    assert!(s.window.nova.note().is_some_and(|it| it.contains("does not know /zzz")), "{:?}", s.window.nova.note());
    assert_eq!((value(&s).as_str(), s.all(".row-mine").len()), ("/zzz", many), "it stands there and nothing was sent");
    key(&mut s, Key::Enter);
    s.until("the person means it", |s| s.all(".row-mine").len() == many + 1);
}

/// "You have to @Nova, @threads, in different chats."
#[test]
fn nova_a_session_and_a_folder_are_chips_in_a_session() {
    let (mut s, _folder) = shop();
    files(&mut s);
    for (types, group, stands) in
        [("Ask @nov", "Nova", "@Nova"), ("and @refund", "Session", "@Refund rules"), ("and @src", "Folder", "@src")]
    {
        s.types(types);
        assert_eq!(s.says(".name-row.on .whose"), group, "{:?}", s.each(".name-row"));
        key(&mut s, Key::Enter);
        assert!(value(&s).ends_with(&format!("{stands} ")), "{}", value(&s));
    }
    assert_eq!(s.all(".grounds i").len(), 3);
    key(&mut s, Key::Enter);
    s.until("three chips", |s| s.all(".row-mine .named").len() == 3);
    s.until("its agent is told how to ask Nova", |s| s.log().contains("calls their main agent into this"));
}

/// "`@` offers what Nova can do": each with its own sign, and the chip tells the agent how to begin.
#[test]
fn what_nova_can_do_has_a_sign_of_its_own_and_its_agent_hears_how_it_begins() {
    let (mut s, _folder) = shop();
    files(&mut s);
    s.types("@");
    s.until("the tools", |s| s.each(".name-row .whose").iter().any(|it| it == "Tool"));
    let ours = |s: &Screen| -> Vec<_> {
        s.all(".name-row").into_iter().filter(|it| s.window.ui.text_content(s.part(*it, ".whose")) == "Tool").collect()
    };
    let rows = ours(&s);
    assert_eq!(rows.len(), 9);
    for row in &rows {
        s.part(*row, ".ico");
        assert!(!s.window.ui.text_content(s.part(*row, ".tells")).is_empty());
    }
    s.shots("at-tools", &[(900.0, 700.0), (1440.0, 900.0)], 300.0);
    clears(&mut s);
    s.types("Draw the shop on @canvas");
    s.shot("at-canvas");
    key(&mut s, Key::Enter);
    assert_eq!((value(&s).as_str(), s.all(".grounds i").len()), ("Draw the shop on @Canvas ", 1));
    key(&mut s, Key::Enter);
    s.until("it was sent", |s| s.each(".row-mine").last().is_some_and(|it| it.contains("@Canvas")));
    s.until("its agent hears how", |s| s.log().contains("Canvas: `draw` with page"));
}

#[test]
fn the_menu_of_the_box_writes_a_tool_into_it() {
    let (mut s, _folder) = shop();
    let here = s.window.nova.here().unwrap();
    s.types("Draw the shop");
    s.press(&format!("#plus-{here}"));
    s.run(200.0);
    s.shot("plus-tools");
    s.choose("Canvas");
    s.until("it stands there", |s| value(s) == "Draw the shop @Canvas ");
    s.until("as a chip", |s| s.all(".grounds i").len() == 1);
}

/// A press on `@Canvas` did nothing, and it looked as if it did.
#[test]
fn a_tool_in_a_message_leads_to_its_place_and_is_only_a_word_where_there_is_none() {
    let (mut s, folder) = shop();
    s.until("Nova is known", |s| s.window.nova.desk.nova().is_some());
    let here = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.add_server(&crate::tests::server("parcels", folder.path(), false), false));
    s.until("a service", |s| {
        s.window.nova.desk.servers().iter().any(|it| it.works == nova_model::servers::Works::Yes && it.usable() > 0)
    });
    let front = |s: &Screen| s.window.nova.desk.front();
    let back = |s: &mut Screen| {
        s.window.nova.act_then_type(|d| d.go(View::Thing(here)));
        s.run(200.0);
    };
    // The talk has grown, and the message is above what one sees.
    let presses = |s: &mut Screen, tool: &str| {
        let chip = s.one(&format!(".row-mine .named[data-go$='/{tool}']"));
        s.window.ui.scroll_into_view(chip, ScrollBlock::Center);
        s.run(100.0);
        s.press_with(chip, PointerButton::Primary);
    };
    for tool in ["canvas", "browser", "terminal", "plan", "library", "memory", "inbox", "parcels"] {
        s.types(&format!("@{tool}"));
        key(&mut s, Key::Enter);
    }
    key(&mut s, Key::Enter);
    let chips = |s: &Screen| s.each(".row-mine a.named");
    let always = ["@Library", "@Memory", "@Inbox", "@parcels"];
    s.until("those that are always there", |s| chips(s) == always);
    // What leads nowhere looks no different.
    assert_eq!(s.each(".row-mine .named")[..4], ["@Canvas", "@Browser", "@Terminal", "@Plan"]);
    let looks = |it: &NodeId| s.window.ui.node(*it).style().computed.color(Property::BackgroundColor).to_rgba8();
    let grounds: Vec<_> = s.all(".row-mine .named").iter().map(looks).collect();
    assert!(grounds.iter().all(|it| *it == grounds[7] && it.0[3] > 0), "{grounds:?}");
    // Before it has begun it rests as well, and the next message would go into its turn.
    s.until("it has answered", |s| {
        s.each(".answer").last().is_some_and(|it| it.ends_with("@parcels")) && s.window.nova.desk.running().is_empty()
    });
    for (ground, name) in [("ultra", "ultra"), ("night", "night")] {
        s.window.nova.act(|d| d.set("frame", ground));
        s.shots(&format!("sent-tools-{name}"), &[(900.0, 700.0), (1440.0, 900.0)], 300.0);
    }

    // The drawing comes later than the message, and then its word leads there.
    std::fs::write(folder.path().join("Shop.canvas.stx"), "").unwrap();
    let url = nova_model::files::file_url(&folder.path().join("Shop.canvas.stx").to_string_lossy());
    let kind = nova_model::Kind::Page { url, profile: nova_model::Profile::Mine };
    s.window.nova.act(|d| d.page_beside(here, kind, "Shop"));
    s.run(300.0);
    back(&mut s);
    s.until("a chip of the canvas", |s| chips(s) == [&["@Canvas"][..], &always].concat());
    presses(&mut s, "canvas");
    s.until("the drawing", |s| front(s).thing().is_some_and(|it| it != here));

    // Each leads to its own, also when one of the others was opened after it.
    let page = "https://example.test/shop".to_owned();
    let page = nova_model::Kind::Page { url: page, profile: nova_model::Profile::Mine };
    let page = s.window.nova.act(|d| d.start_beside(here, page, "Shop page"));
    let shell = nova_model::Kind::Terminal { shell: Some(crate::terminal::tests::SHELL.get().into()) };
    let shell = s.window.nova.act(|d| d.start_beside(here, shell, "Shop shell"));
    back(&mut s);
    let plan = serde_json::json!({"title": "Open on Sundays", "steps": [{"words": "say Open", "needs": []}]});
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.say(&format!("tool plan {plan}"));
    s.until("a chip of each", |s| chips(s) == [&["@Canvas", "@Browser", "@Terminal", "@Plan"][..], &always].concat());
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    for (tool, to) in [("browser", View::Thing(page)), ("terminal", View::Thing(shell)), ("plan", View::Plan(here))] {
        back(&mut s);
        presses(&mut s, tool);
        s.until(tool, |s| front(s) == to);
    }
    back(&mut s);
    presses(&mut s, "inbox");
    s.until("the Inbox", |s| front(s) == View::Control);
    back(&mut s);
    presses(&mut s, "library");
    s.until("the library", |s| !s.all(".library").is_empty());
    back(&mut s);
    presses(&mut s, "memory");
    s.until("what Nova knows", |s| s.all(".library").is_empty() && !s.all("#remember").is_empty());
    back(&mut s);
    presses(&mut s, "parcels");
    let id = s.window.nova.desk.servers()[0].id;
    s.until("the service itself, open", |s| s.all(&format!("#open-server-{id}")).len() == 1);
}
