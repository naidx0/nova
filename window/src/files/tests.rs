//! What an agent made, read and looked at beside its talk. Every file here lies in a folder of the test.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nova_desk::{Strip, View};
use nova_model::files::{self, FileKind};
use nova_model::{Kind, ThingId};
use stencil_ui::color::Rgba8;
use stencil_ui::{Key, Modifiers, PointerButton};

use super::read::{Drawn, Got, Seen};
use super::{Files, STAYS};
use crate::tests::Screen;

const REPORT: &str = "# The shop in winter\n\nWhat sold, and what did not.\n\n![How it went](chart.svg)\n\n## Numbers\n\n\
    | Month | Sold |\n|---|---|\n| October | 41 |\n| November | 58 |\n\n## Tea\n\nTea sold best. See [the numbers](sales.csv) and [Tea](#tea).\n\n\
    ```rust\nfn main() {\n    println!(\"tea\");\n}\n```\n\n## Cups\n\nCups did not.\n\n## Snow\n\nIt fell twice.\n\n## Doors\n\nThey stuck.\n\n## Next\n\nMore tea.\n";
const CHART: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 160"><rect width="480" height="160" rx="12" fill="#242424"/><path d="M24 120 L150 84 L280 96 L456 32" fill="none" stroke="#f5f5f5" stroke-width="4"/></svg>"##;
const CUBE: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n\
    f 4 3 2 1\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n";

/// A window with a talk in a project, whose agent said this about files that lie there.
fn talk(says: &str, files: &[(&str, &[u8])]) -> (Screen, PathBuf) {
    talk_in(Screen::new(), says, files)
}

fn talk_in(mut s: Screen, says: &str, files: &[(&str, &[u8])]) -> (Screen, PathBuf) {
    let work = s.folder().join("shop");
    std::fs::create_dir_all(&work).unwrap();
    let work = nova_model::files::real(work).unwrap();
    for (name, bytes) in files {
        std::fs::create_dir_all(work.join(name).parent().unwrap()).unwrap();
        let mut file = std::fs::File::create(work.join(name)).unwrap();
        std::io::Write::write_all(&mut file, bytes).unwrap();
        // The turn made them, however late it begins on a computer that is busy.
        file.set_modified(std::time::SystemTime::now() + Duration::from_secs(60 * 60)).unwrap();
    }
    let folder = work.to_string_lossy().into_owned();
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(folder));
        d.choose_project(thing, project);
    });
    s.run(48.0);
    s.say(&format!("say {says}"));
    s.until("its answer", |s| !s.all(".answer a").is_empty() && s.window.nova.desk.running().is_empty());
    (s, work)
}

/// The same, with the one file open beside it.
fn opened(name: &str, bytes: &[u8], there: &str) -> (Screen, PathBuf) {
    let (mut s, work) = talk(&format!("I made [{name}]({name})."), &[(name, bytes)]);
    s.press(".row-answer a");
    s.until("the file", |s| !s.all(there).is_empty());
    (s, work)
}

/// A file with a diagram is opened: what stands under it comes when it is drawn, and stays there.
#[test]
fn words_under_a_diagram_in_a_file_never_move() {
    let text = include_str!("../talk/answers/21-a-diagram.md");
    let (mut s, work) = talk("I made [plan.md](plan.md).", &[("plan.md", text.as_bytes())]);
    s.window.ui.set_viewport(1100.0, 900.0, 1.0);
    // Others are drawn before it, however late the file comes.
    let (begun, mut n) = (Instant::now(), 0);
    let mut others = |s: &mut Screen| {
        while crate::talk::rows::undrawn(&mut s.window.ui).borrow().len() < 8 {
            n += 1;
            crate::talk::tests::draws_long(s, &format!("Long {n}"));
        }
    };
    others(&mut s);
    // Its card may have drawn them already, and what was drawn once is there at once.
    writes(&work.join("plan.md"), &text.replace("Shop]", "Shop again]").replace("as Shop", "as The shop"));
    s.press(".row-answer a");
    while s.all(".file-column .mmd-wait").is_empty() {
        assert!(begun.elapsed().as_secs() < 20, "never the file: {}", s.says(".file-column"));
        others(&mut s);
        s.frame();
    }
    let page = s.one(".file-column");
    crate::talk::tests::never_moves(&mut s, page);
}

/// What the window asked of the system.
fn went(what: &str, path: &Path) -> String {
    format!("{what} {}", path.display())
}

fn file(s: &Screen) -> ThingId {
    *s.window.nova.see::<Files>().open.keys().next().expect("a file is open")
}

/// How wide the small picture on its card is: that of a model is 264.
fn wide(s: &Screen) -> Option<f32> {
    s.window
        .nova
        .see::<Files>()
        .small
        .values()
        .find_map(|it| if let Got::Picture(it) = it { Some(it.size.w) } else { None })
}

/// Where the open file lies, as a head says it.
fn lies(s: &Screen) -> String {
    let path = super::path(&s.window.nova, file(s)).unwrap();
    nova_desk::words::short_path(&path.parent().unwrap().to_string_lossy())
}

/// The small picture of a room that begins so is kept.
pub fn has_small(s: &Screen, room: &str) -> bool {
    s.window.nova.see::<super::Files>().small.keys().any(|it| it.starts_with(room))
}

/// The file whose line stands there. The line itself says where that lies when a tab has its name.
pub fn named(s: &Screen) -> String {
    let title = |it: &stencil_ui::NodeId| Some(s.window.ui.attr(*it, "title")?.text()?.into_owned());
    let whole = s.all(".file-line b").first().and_then(title).unwrap_or_default();
    whole.rsplit('/').next().unwrap_or_default().into()
}

fn button(s: &mut Screen, says: &str) {
    s.press(&format!(".file-line [aria-label=\"{says}\"]"));
    s.run(48.0);
}

/// A file system that counts whole seconds would not tell the second writing from the first one.
fn writes(path: &Path, words: &str) {
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(path, words).unwrap();
}

#[test]
fn a_file_name_in_an_answer_opens_the_file_in_a_pane_of_its_own() {
    let (mut s, _) = opened("report.md", REPORT.as_bytes(), ".file-column h1");
    assert_eq!(named(&s), "report.md");
    assert_eq!((s.says(".tool.on .fades"), s.says(".file-line b")), ("report.md".into(), lies(&s)));
    assert!(s.all(".file-kind").is_empty(), "its name and its sign say what it is");
    assert!(s.all(".page-address, [title=Back], [title=Forward], [title=Reload]").is_empty(), "it is no browser");
    assert!(!s.text().contains("file:"), "{}", s.text());
    assert!(!s.window.nova.desk.tab().unwrap().panes().is_empty());
    let panes = s.all(".pane").len();
    assert_eq!(panes, 2, "beside the talk");
    // Again goes to it and opens no second one.
    s.press(".row-answer a");
    s.run(100.0);
    assert_eq!((s.all(".pane").len(), s.all(".tool").len()), (panes, 1), "{}", s.text());
}

/// Two ways lead from a file to its pane: it is looked at again and again, and who writes here says so. What one of them read
/// first and brings last is old.
#[test]
fn what_was_read_first_and_comes_last_changes_nothing() {
    let (mut s, work) = opened("tea.rs", b"let tea = 1;", ".file-code");
    let (path, thing) = (work.join("tea.rs"), file(&s));
    let nova = &mut s.window.nova;
    let kind = super::kind(nova, thing, &path);
    let first = super::read::now(&path, kind).unwrap();
    std::fs::write(&path, "let tea = 2;").unwrap();
    super::wrote(nova, thing);
    super::came(nova, thing, &path, kind, first);
    s.run(48.0);
    assert!(s.says(".file-code").contains("tea = 2"), "{}", s.says(".file-code"));
}

/// Its own line stands there already, and where it lies is nobody's address.
#[test]
fn a_file_among_other_tools_has_no_line_of_a_browser() {
    let (mut s, _) = talk(
        "I made [paper.pdf](paper.pdf) and [film.mp4](film.mp4).",
        &[("paper.pdf", b"%PDF-1.4"), ("film.mp4", b"")],
    );
    for name in ["paper.pdf", "film.mp4"] {
        let link = s.all(".row-answer a").into_iter().find(|&it| s.window.ui.text_content(it) == name).unwrap();
        s.press_with(link, PointerButton::Primary);
        s.until("the file", |s| named(s) == name);
        // The talk gives way, and its links with it.
        s.run(300.0);
    }
    s.run(200.0);
    assert_eq!(s.all(".web-tool, .page-address").len(), 0, "{}", s.text());
}

#[test]
fn a_path_typed_where_an_address_goes_opens_the_file() {
    let mut s = Screen::new();
    let file = s.folder().join("my report.md");
    std::fs::write(&file, REPORT).unwrap();
    s.window.nova.act(|d| _ = d.new_tab(Strip::Browser));
    s.window.nova.focus_box();
    s.run(64.0);
    s.say(&file.to_string_lossy());
    s.until("the file", |s| !s.all(".file-column h1").is_empty());
    assert_eq!(named(&s), "my report.md");
    // Its tab on top says that already. Beside another one it stands under the name of that one, and says its own.
    assert_eq!(s.says(".file-line b"), lies(&s));
    s.window.nova.act(|d| d.run(nova_desk::Command::Split(nova_desk::Side::Right)));
    s.run(300.0);
    assert_eq!(s.says(".file-line b"), lies(&s), "the tab is still called after it");
}

/// Also one that begins with a drive, and with the line in it.
#[test]
fn a_whole_path_in_an_answer_is_a_link() {
    let mut s = Screen::new();
    let file = s.folder().join("notes.md");
    std::fs::write(&file, "# Tea").unwrap();
    // The made up agent takes a backslash before an n for a new line.
    s.say(&format!("say See [the notes]({}:1).", file.display()).replace('\\', "/"));
    // Its name is there before its address.
    s.until("a link", |s| !s.all(".answer a:not(.link-comes)").is_empty());
    s.press(".answer a");
    s.until("the file", |s| !s.all(".file-column h1").is_empty());
}

#[test]
fn a_codex_file_citation_to_a_local_workbook_offers_its_own_program() {
    let mut s = Screen::new();
    let file = s.folder().join("May totals.xlsx");
    // Only the binary fallback matters. The test records the request without launching another app.
    std::fs::write(&file, b"PK\x03\x04\0").unwrap();
    let path = file.to_string_lossy().replace('\\', "/");
    s.say(&format!("say :codex-file-citation{{path=\"{path}\" artifact_kind=\"workbook\" purpose=\"output\"}}"));
    s.until("a workbook", |s| !s.all(".answer .link-to").is_empty());
    s.press(".answer .link-to");
    s.until("the file", |s| !s.all(".file-not").is_empty());
    s.run(300.0);
    s.shot("workbook");
    assert!(s.window.nova.went.is_empty());
    assert!(s.says(".file-not").contains(super::PROGRAM));
    assert!(matches!(super::icon_of(&path), crate::start::Icon::Table));
    // The session can redraw between pressing the button and letting go.
    let open = s.one(".file-not button:first-child");
    s.window.nova.changed(nova_desk::Show::Tabs);
    s.frame();
    assert_eq!(s.one(".file-not button:first-child"), open);
    s.press_with(open, PointerButton::Primary);
    s.run(100.0);
    // Nova resolves the temporary folder's symlink on the Mac.
    assert_eq!(s.window.nova.went, [went("open", &nova_model::files::real(&file).unwrap())]);
}

#[test]
fn a_codex_file_citation_opens_from_its_name_in_the_answer() {
    let mut s = Screen::new();
    let file = s.folder().join("Coffee [May] #2.md");
    std::fs::write(&file, "# Coffee in May").unwrap();
    let path = file.to_string_lossy().replace('\\', "/");
    let output = r#":codex-file-citation{path="/Users/test/outputs/Shop-benchmarks.xlsx" artifact_kind="workbook" purpose="output"}"#;
    s.say(&format!("say I saved the results separately.\\n\\n{output}\\n\\n## My recommendation\\n\\nSee :codex-file-citation{{path=\"{path}\" purpose=\"output\"}}."));
    s.until("the full answer", |s| s.says(".answer").contains("Coffee") && s.window.nova.desk.running().is_empty());
    s.run(350.0);
    s.shot("file-citation");
    let text = s.says(".answer");
    assert!(!text.contains("codex-file") && !text.contains("artifact_kind") && !text.contains("/Users/"), "{text}");
    assert_eq!(s.says(".answer h2"), "My recommendation");
    let links = s.all(".answer .link-to");
    let names: Vec<_> = links.iter().map(|at| s.window.ui.text_content(*at)).collect();
    assert_eq!(names, ["Shop-benchmarks.xlsx", "Coffee [May] #2.md"]);
    s.press_with(links[1], PointerButton::Primary);
    s.until("the file", |s| !s.all(".file-column h1").is_empty());
    assert_eq!(s.says(".file-column h1"), "Coffee in May");
}

/// A file or a site in an answer is a word of its sentence: pale blue, with its sign, in the letters around it.
#[test]
fn what_opens_is_a_blue_word_of_its_sentence() {
    let says = "I read `docs/plans/hours.md`, `src/talk/mod.rs:41`, `pay.ts`, [the prices](prices.csv) and [the shop](https://shop.test/a), then ran `cargo test` in this order and wrote down what came out of it.";
    let hours = b"# Opening hours\n\nMonday to Friday, nine to five.\n";
    let (mut s, _) = talk(says, &[("docs/plans/hours.md", hours), ("prices.csv", b"tea,2\n")]);
    let widths = [1500.0, 900.0].into_iter().chain((0..24).map(|n| 480.0 + n as f32 * 7.0));
    for width in widths {
        s.window.ui.set_viewport(width, 800.0, 1.0);
        s.run(60.0);
        let words = s.rect(s.one(".row-answer .answer .md p"))[3];
        assert!(words < if width > 800.0 { 73.0 } else { 220.0 }, "it stands in its sentence: {words} high at {width}");
        let all = s.all(".answer .link-to");
        assert_eq!(all.len(), 5);
        for it in all {
            let sign = s.window.ui.query_all_in(it, ".link-pic").unwrap();
            assert_eq!(sign.len(), 1);
            let [x, y, w, h] = s.rect(sign[0]);
            let (right, middle) = (x + w + 8.0, y + h / 2.0);
            let name = s.window.ui.hit_test(right, middle).and_then(|at| s.window.ui.closest(at, ".link-to"));
            assert!(name == Some(it) && w == 14.0, "the name begins right behind its sign at {width}");
            let [_, top, _, high] = s.rect(it);
            assert!(
                high > 30.0 || (top + high / 2.0 - middle).abs() < 1.6,
                "on one middle line at {width}: {middle} in {top}, {high}"
            );
        }
    }
    s.window.ui.set_viewport(900.0, 800.0, 2.0);
    s.run(300.0);
    let image = s.image();
    let mut blank = vec![];
    for sign in s.all(".answer .link-pic") {
        let dots: std::collections::HashSet<_> =
            crate::tests::dots(&image, s.rect(sign)).into_iter().map(|it| it.0).collect();
        if dots.len() < 2 {
            blank.push(s.window.ui.text_content(s.window.ui.closest(sign, ".link-to").unwrap()));
        }
    }
    assert!(blank.is_empty(), "no sign is seen before {blank:?}");
    let mut look = |what: &str| {
        let it = s.one(what);
        let font = s.window.ui.font_metrics(it).unwrap();
        ((font.size, font.ch), s.window.ui.node(it).style().computed.color(stencil_ui::css::Property::Color))
    };
    let (words, link, code) = (
        look(".row-answer .answer .md p"),
        look(".answer code.link-to[data-go^=docs]"),
        look(".answer code:not(.link-to)"),
    );
    assert!(words.0 == link.0 && words.1 != link.1, "{words:?} {link:?}");
    assert!(code.1 == words.1 && code.0 != words.0, "{code:?} {words:?}");
    let folders: Vec<_> =
        s.all(".answer .link-from").into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it)[2])).collect();
    assert_eq!(folders, [("docs/plans/".into(), 0.0), ("src/".into(), 0.0)], "for who copies it, and not in sight");
    let hours = s.one(".answer .link-to[data-go^=docs]");
    s.over(hours);
    s.run(1_500.0);
    let card = s.window.ui.attr(hours, "title").and_then(|it| Some(it.text()?.into_owned()));
    assert_eq!(card.as_deref(), Some("docs/plans/hours.md\n# Opening hours\nMonday to Friday, nine to five."));
    s.shots("links", &[(900.0, 600.0), (1500.0, 600.0)], 600.0);
}

#[test]
fn a_page_shows_through_the_engine_and_again_when_what_lies_beside_it_is_written() {
    let (mut s, work) = talk(
        "I made [shop.html](shop.html).",
        &[("shop.html", b"<link rel=stylesheet href=shop.css>Tea"), ("shop.css", b"p{}")],
    );
    s.press(".row-answer a");
    s.until("the page", |s| !s.all(".file-room .web").is_empty());
    assert!(s.all(".page-address").is_empty());
    let again = |s: &Screen| crate::pages::did(&s.window.nova).iter().filter(|it| it.1 == "again").count();
    s.run(1_500.0);
    assert_eq!(again(&s), 0, "nothing was written");
    writes(&work.join("shop.css"), "p { color: red }");
    s.until("it again", |s| again(s) == 1);
}

/// The engine still has the one from before when a page is there again under its name.
#[test]
fn a_page_that_was_gone_is_loaded_again_when_it_is_there_again() {
    let (mut s, work) = talk("I made [shop.html](shop.html).", &[("shop.html", b"Tea")]);
    s.press(".row-answer a");
    s.until("the page", |s| !s.all(".file-room .web").is_empty());
    let again = |s: &Screen| crate::pages::did(&s.window.nova).iter().filter(|it| it.1 == "again").count();
    std::fs::remove_file(work.join("shop.html")).unwrap();
    s.until("that it is gone", |s| !s.all(".file-not").is_empty());
    assert_eq!(again(&s), 0);
    writes(&work.join("shop.html"), "Coffee");
    s.until("the page once more", |s| !s.all(".file-room .web").is_empty());
    assert_eq!(again(&s), 1);
}

/// The engine has the page from before for as long as one reads its code.
#[test]
fn a_page_that_was_written_while_one_read_its_code_is_the_new_one_when_one_turns_back() {
    let (mut s, work) = talk(
        "I made [shop.html](shop.html).",
        &[("shop.html", b"<script type=module src=shop.mjs></script>Tea"), ("shop.mjs", b"1")],
    );
    s.press(".row-answer a");
    let is_page = |s: &mut Screen| s.until("the page", |s| !s.all(".file-room .web").is_empty());
    let code = |s: &mut Screen, says: &str| s.until("its code", |s| s.says(".file-room").contains(says));
    let again = |s: &Screen| crate::pages::did(&s.window.nova).iter().filter(|it| it.1 == "again").count();
    is_page(&mut s);
    s.press(".file-turns");
    code(&mut s, "Tea");
    s.press(".file-turns");
    is_page(&mut s);
    s.run(1_500.0);
    assert_eq!(again(&s), 0, "nobody wrote it");
    s.press(".file-turns");
    code(&mut s, "Tea");
    writes(&work.join("shop.html"), "<script type=module src=shop.mjs></script>Coffee");
    code(&mut s, "Coffee");
    assert_eq!(again(&s), 0, "nobody sees it yet");
    s.press(".file-turns");
    is_page(&mut s);
    s.until("the new one", |s| again(s) == 1);
    // A script with the other ending counts as one too.
    writes(&work.join("shop.mjs"), "2");
    s.until("it once more", |s| again(s) == 2);
    s.run(1_500.0);
    assert_eq!(again(&s), 2);
}

/// The next page is no other state of this one, and this one may be another when one comes back to it.
#[test]
fn a_page_that_leads_to_the_next_one_loads_nothing_twice_and_is_the_new_one_when_one_goes_back() {
    let (mut s, work) =
        talk("I made [shop.html](shop.html).", &[("shop.html", b"<a href=two.html>"), ("two.html", b"Two")]);
    s.press(".row-answer a");
    s.until("the page", |s| !s.all(".file-room .web").is_empty());
    let page =
        s.window.nova.desk.tab().unwrap().panes().iter().find_map(|it| super::of(&s.window.nova, it.view)).unwrap();
    let again = |s: &Screen| crate::pages::did(&s.window.nova).iter().filter(|it| it.1 == "again").count();
    let goes_to = |s: &mut Screen, name: &str| {
        let url = files::file_url(&work.join(name).to_string_lossy());
        crate::pages::tests::hears(s, page, nova_pages::News::Address(url));
        crate::pages::tests::hears(s, page, nova_pages::News::Title(name.into()));
        crate::pages::tests::hears(s, page, nova_pages::News::Loaded { ok: true });
        s.jump(30.0);
        s.until("it is that file", |s| super::path(&s.window.nova, page).is_some_and(|it| it.ends_with(name)));
        // It is read, and looked at once more.
        s.run(1_500.0);
    };
    s.run(1_500.0);
    goes_to(&mut s, "two.html");
    goes_to(&mut s, "shop.html");
    assert_eq!(again(&s), 0, "nobody wrote any of them");
    goes_to(&mut s, "two.html");
    writes(&work.join("shop.html"), "Coffee");
    goes_to(&mut s, "shop.html");
    s.until("the new one", |s| again(s) == 1);
}

/// The card under the answer: what was made, and not all that was touched for it.
#[test]
fn what_an_agent_made_is_one_line_under_its_answer_and_all_of_it_opens_it() {
    let mut s = Screen::new();
    let work = s.folder().join("shop");
    std::fs::create_dir_all(&work).unwrap();
    let folder = nova_model::files::real(work).unwrap();
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(folder.to_string_lossy().into_owned()));
        d.choose_project(thing, project);
    });
    s.run(48.0);
    s.say("edit notes.md # Mine\\n\nquiet chart.svg <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 480 160\"><rect width=\"480\" height=\"160\" fill=\"red\"/></svg>\nsay The chart is in chart.svg.");
    s.until("the card", |s| !s.all(".made-one").is_empty());
    assert_eq!(s.all(".made-one").len(), 1, "{}", s.text());
    assert_eq!(s.says(".made-name"), "chart.svg");
    s.until("what it is and how large", |s| s.each(FACTS)[..].starts_with(&["Picture".into(), "480 by 160".into()]));
    let (card, answer) = (s.one(".made"), s.one(".row-answer .answer p"));
    let (card, answer) = (s.rect(card), s.rect(answer));
    assert!(card[1] >= answer[1] + answer[3], "under the words");
    let told = s.one(".told");
    assert!(s.rect(told)[1] >= card[1] + card[3], "when and how long is the last of it");
    s.until("its small picture", |s| !s.all(".made-shot").is_empty());
    let small = s.one(".made-small");
    assert_eq!(s.rect(small)[2..], [56.0, 36.0]);
    assert_eq!(card[3], 44.0, "one line, and it had that height before the picture came");
    // Its two signs stand on the middle of the line, each with the room of a button.
    let middle = |s: &mut Screen, what: &str| {
        let [x, y, w, h] = {
            let it = s.one(what);
            s.rect(it)
        };
        [x + w / 2.0, y + h / 2.0]
    };
    let [beside, keeps] = [".made-beside", ".made-keeps"].map(|it| middle(&mut s, it));
    let line = middle(&mut s, ".made-go")[1];
    assert_eq!([beside[1], keeps[1]], [line; 2], "one stands lower than the other");
    assert_eq!(keeps[0] - beside[0], 30.0);
    let go = s.one(".made-go");
    s.over(go);
    s.run(300.0);
    s.shot("made-signs");
    // A press opens it beside the talk, and one more goes there.
    s.press(".made-go");
    s.until("the file", |s| !s.all(".file-stage").is_empty());
    assert_eq!(s.all(".pane").len(), 2);
    s.press(".made-go");
    s.run(100.0);
    assert_eq!((s.all(".pane").len(), s.all(".tool").len()), (2, 1));
}

/// A server with a page, until it is told to end.
struct Served {
    port: u16,
    ends: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

fn serves() -> Served {
    serves_at(0)
}

fn serves_at(port: u16) -> Served {
    use std::io::{Read, Write};
    let door = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let port = door.local_addr().unwrap().port();
    let ends = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let over = ends.clone();
    std::thread::spawn(move || {
        for mut one in door.incoming().flatten() {
            if over.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            let mut asked = [0; 1024];
            let n = one.read(&mut asked).unwrap_or(0);
            let page = !asked[..n].starts_with(b"GET /mcp");
            let kind = if page { "text/html" } else { "application/json" };
            _ = one.write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\n\r\n<title>Training</title>").as_bytes(),
            );
        }
    });
    Served { port, ends }
}

impl Served {
    /// Nobody listens there any more when this is over.
    fn end(&self) {
        self.ends.store(true, std::sync::atomic::Ordering::SeqCst);
        _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
        while std::net::TcpStream::connect(("127.0.0.1", self.port)).is_ok() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn a_site_that_an_agent_serves_here_opens_beside_the_talk_with_one_press() {
    let site = serves();
    let place = format!("localhost:{}", site.port);
    let mut s = Screen::new();
    s.say(&format!("ran npm start => Listening on {}\nsay The shop runs at `{place}`.", site.port));
    s.until("the card", |s| !s.all(".made-one").is_empty() && !s.all(".told-end").is_empty());
    s.run(400.0);
    assert_eq!((s.says(".made-name"), s.says(".made-kind")), ("Training".into(), place));
    let pages = |s: &Screen| s.window.nova.desk.things().filter(|it| matches!(it.kind, Kind::Page { .. })).count();
    s.press(".row-answer code");
    s.run(300.0);
    assert_eq!((s.all(".pane").len(), s.all(".web").len(), pages(&s)), (2, 1, 1), "{}", s.text());
    // The card goes to the same one.
    s.press(".made-go");
    s.run(300.0);
    assert_eq!((s.all(".pane").len(), pages(&s)), (2, 1));
}

/// Five cards of one server stood under one answer, three of them an empty black field.
#[test]
fn five_addresses_of_one_server_are_one_line_that_says_when_nobody_answers_and_is_not_pressed_in_vain() {
    let site = serves();
    let at = site.port;
    let mut s = Screen::new();
    s.say(&format!(
        "ran npm start => Listening on {at}\nsay It runs: http://127.0.0.1:{at}/#project/1/training http://127.0.0.1:{at}/#home/2 \
         http://localhost:{at} http://127.0.0.1:{at} http://127.0.0.1:{at}/mcp"
    ));
    s.until("the row", |s| !s.all(".made-one").is_empty());
    s.run(100.0);
    assert_eq!(
        (s.all(".made-one").len(), s.says(".made-name"), s.says(".made-kind")),
        (1, "Training".into(), format!("localhost:{at}"))
    );
    assert!(s.all(".made-small > *").is_empty(), "no empty picture");
    site.end();
    s.until("that it stopped", |s| s.says(".made-kind") == "Stopped");
    let (row, panes) = (s.one(".made"), s.all(".pane").len());
    assert_eq!(s.rect(row)[3], 44.0);
    s.press(".made-go");
    s.run(300.0);
    assert_eq!(s.all(".pane").len(), panes, "nothing opens");
}

/// What one reads or hears of what was made: only its name, in one line.
const NAMES: &str = ".made-names .made-last";
/// What it is, how large, what changed.
const FACTS: &str = ".made-kind > span";

/// `n` files that end so, all named in one answer.
fn parts(n: usize, end: &str) -> (Screen, PathBuf) {
    let names: Vec<String> = (1..=n).map(|n| format!("part-{n}.{end}")).collect();
    let files: Vec<(&str, &[u8])> = names.iter().map(|it| (&**it, CHART.as_bytes())).collect();
    talk(&names.iter().map(|it| format!("[{it}]({it})")).collect::<Vec<_>>().join(" "), &files)
}

#[test]
fn seven_things_are_two_previews_until_the_rest_are_requested() {
    // Keep a large batch compact until the reader opens it.
    let (mut s, _) = parts(7, "svg");
    for wide in [1440.0, 640.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(200.0);
        let (row, all) = (s.one(".made"), s.all(".made-one"));
        let (row, places) = (s.rect(row), all.iter().map(|it| s.rect(*it)).collect::<Vec<_>>());
        assert_eq!((all.len(), s.says(".made-more")), (2, "5 more".into()));
        assert!(places.windows(2).all(|two| two[0][1] == two[1][1] && two[1][0] == two[0][0] + 140.0), "{places:?}");
        assert_eq!(s.rect(s.all(".made-picture")[0])[2..], [132.0, 84.0]);
        assert_eq!(row[3], 126.0);
    }
    s.shot("files-folded-narrow");
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(200.0);
    s.shot("files-folded");
    s.press(".made-more");
    s.run(100.0);
    let row = s.one(".made");
    assert_eq!((s.all(".made-one").len(), s.all(".made-more").len(), s.rect(row)[3]), (7, 0, 126.0));
    s.window.ui.set_viewport(640.0, 900.0, 1.0);
    s.run(200.0);
    assert!(s.window.ui.max_scroll(s.one(".made")).x > 0.0, "what has no room goes on sideways");
}

#[test]
fn a_batch_of_files_has_one_count_and_all_its_links_on_demand() {
    let files = [
        ("tea.svg", CHART.as_bytes()),
        ("milk.svg", CHART.as_bytes()),
        ("recipe.md", REPORT.as_bytes()),
        ("stock.csv", b"a,b\n1,2\n".as_slice()),
        ("bell.wav", b"RIFF".as_slice()),
    ];
    let (mut s, _) = talk(&files.iter().map(|it| format!("[{0}]({0})", it.0)).collect::<Vec<_>>().join(" "), &files);
    s.until("the pictures", |s| s.all(".made-one").len() == 2);
    s.run(200.0);
    s.shot("files-mixed");
    assert_eq!(s.says(".made-more"), "3 more");
    assert!(s.sees(NAMES).is_empty());
    s.press(".made-more");
    s.run(200.0);
    assert_eq!(s.each(".made-name"), ["tea.svg", "milk.svg", "recipe.md", "stock.csv"]);
    assert_eq!(s.sees(NAMES), ["bell.wav"]);
    assert!(s.sees(".made-more").is_empty());
    s.shot("files-expanded");
}

/// A page and a model stood there with a sign each, and the two pictures were behind "2 more".
#[test]
fn pictures_have_the_previews_before_anything_else() {
    let files = [("shop.html", b"".as_slice()), ("cube.obj", CUBE.as_bytes()), ("tea.svg", CHART.as_bytes())];
    let (mut s, _) = talk(&files.iter().map(|it| format!("[{0}]({0})", it.0)).collect::<Vec<_>>().join(" "), &files);
    s.until("the previews", |s| s.all(".made-one").len() == 2);
    assert_eq!(s.each(".made-name"), ["tea.svg", "shop.html"]);
}

/// At the end of a talk that has more than the window shows, what one reads stays where it is.
#[test]
fn a_batch_opens_and_folds_and_the_words_over_it_stay() {
    let names: Vec<_> = (1..=7).map(|n| format!("p{n}.svg")).chain((1..=5).map(|n| format!("n{n}.wav"))).collect();
    let files: Vec<_> = names.iter().map(|it| (&**it, CHART.as_bytes())).collect();
    let says = names.iter().map(|it| format!("[{it}]({it})")).collect::<Vec<_>>().join(" ");
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 560.0, 1.0);
    let (mut s, _) = talk_in(s, &format!("{}{says}", "One line of it.\\n\\n".repeat(12)), &files);
    s.until("the batch", |s| !s.all(".made-more").is_empty());
    s.run(600.0);
    let stood = |s: &mut Screen| {
        let row = s.one(".made");
        s.rect(row)[1]
    };
    let before = stood(&mut s);
    let says =
        |s: &Screen, what: &str| s.window.ui.attr(s.one(what), "aria-expanded").unwrap().text().unwrap().into_owned();
    assert_eq!((says(&s, ".made-more"), s.all(".made-all[aria-expanded]").len()), ("false".into(), 0));
    s.press(".made-more");
    for n in 0..30 {
        s.frame();
        let now = stood(&mut s);
        assert!(now <= before + 0.6 && now > before - 60.0, "picture {n} of opening: {before} to {now}");
    }
    assert_eq!((s.all(".made-one").len(), s.sees(NAMES).len()), (7, 5));
    s.shot("files-open-at-the-end");
    assert_eq!(says(&s, ".made-less"), "true");
    let open = stood(&mut s);
    s.press(".made-less");
    for n in 0..30 {
        s.frame();
        let now = stood(&mut s);
        assert!((now - open).abs() < 0.6 || now > open, "picture {n} of folding: {open} to {now}");
    }
    assert_eq!((s.all(".made-one").len(), s.says(".made-more")), (2, "10 more".into()));
    // With the keyboard one opens and folds it in the same place.
    for (from, to) in [(".made-more", ".made-less"), (".made-less", ".made-more")] {
        let button = s.one(from);
        s.window.ui.focus(button);
        s.key(Key::Enter, Modifiers::default());
        s.run(200.0);
        assert_eq!(s.window.ui.focused(), Some(s.one(to)), "after {from}");
    }
}

/// `NOVA_PICTURES=<folder>`: 1, 2, 3, 7 and 40 things, folded and open.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_batch() {
    let end = |n: usize| ["svg", "md", "svg", "csv", "html", "obj", "rs"][n % 7];
    for many in [1, 2, 3, 7, 40] {
        let names: Vec<_> = (0..many).map(|n| format!("part-{n}.{}", end(n))).collect();
        let bytes = |it: &str| if it.ends_with("obj") { CUBE.as_bytes() } else { CHART.as_bytes() };
        let files: Vec<_> = names.iter().map(|it| (&**it, bytes(it))).collect();
        let says = names[..many.min(3)].iter().map(|it| format!("[{it}]({it})")).collect::<Vec<_>>().join(" ");
        let rest = names[many.min(3)..].iter().map(|it| format!("[.]({it})")).collect::<String>();
        let (mut s, _) = talk(&format!("It is ready: {says} {rest}"), &files);
        s.until("the row", |s| !s.all(".made-one").is_empty());
        for dark in ["", "-black"] {
            if !dark.is_empty() {
                assert!(s.window.nova.act(|d| d.set("frame", "ultra")));
            }
            s.shots(&format!("batch-{many}{dark}"), &[(1440.0, 700.0), (860.0, 700.0), (480.0, 700.0)], 900.0);
        }
        if !s.all(".made-more").is_empty() {
            s.press(".made-more");
            s.over_nothing();
            s.shots(&format!("batch-{many}-open"), &[(1440.0, 700.0), (860.0, 700.0), (480.0, 700.0)], 900.0);
        }
    }
}

/// "Some type of information there": each kind of file shows its first lines or itself, no larger than a picture does.
#[test]
fn whatever_can_be_seen_shows_itself_small_and_says_what_it_is_and_how_large() {
    let files: [(&str, &[u8]); 4] = [
        ("tea.svg", CHART.as_bytes()),
        ("plan.md", b"# The shop in winter\n\nTea first."),
        ("sales.csv", b"month,tea\nOctober,41\n"),
        ("later.md", b""),
    ];
    let (mut s, _) = talk(&files.iter().map(|it| format!("[{0}]({0})", it.0)).collect::<Vec<_>>().join(" "), &files);
    s.until("the row", |s| !s.all(".made-more").is_empty());
    s.press(".made-more");
    s.until("their small pictures", |s| s.all(".made-small > *").len() == 3 && s.each(FACTS).len() == 8);
    s.run(300.0);
    let shows = s.each(".made-small").concat();
    for it in ["The shop in winter", "October"] {
        assert!(shows.contains(it), "{it} in {shows}");
    }
    assert_eq!(
        s.each(FACTS),
        ["Picture", "480 by 160", "Document", "32 bytes", "Table", "21 bytes", "Document", "0 bytes"]
    );
    let all: Vec<_> = s.all(".made-picture").into_iter().map(|it| s.rect(it)).collect();
    assert!(all.iter().all(|it| it[2..] == [132.0, 84.0]), "{all:?}");
    // Its words are as large as half of those in the talk, so one can read them.
    let page = s.all(".made-page").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    assert!(page.iter().all(|it| it[2..] == [132.0, 84.0]), "{page:?}");
}

#[test]
fn under_a_thing_stands_what_this_turn_changed_in_it() {
    let (mut s, work) = talk("I made [plan.md](plan.md).", &[("plan.md", REPORT.as_bytes())]);
    let made = vec![files::file_url(&work.join("plan.md").to_string_lossy())];
    let ended = |added, removed| {
        let wrote = vec![nova_model::Wrote { path: "plan.md".into(), added, removed, new: false }];
        nova_model::Body::Ended(nova_model::Ended { made: made.clone(), wrote, ..Default::default() })
    };
    for ((more, less), says) in [((12, 3), "+12 \u{2212}3"), ((4, 0), "+4"), ((0, 5), "\u{2212}5")] {
        crate::talk::tests::hears(&mut s, [ended(more, less)]);
        s.until(says, |s| s.each(FACTS).last().is_some_and(|it| it == says));
    }
}

/// Only what one hears has nothing to show.
#[test]
fn what_one_hears_is_a_name_in_one_line_and_nothing_of_it_is_read_there() {
    let files: [(&str, &[u8]); 4] =
        [("tea.svg", CHART.as_bytes()), ("bell.wav", b"RIFF"), ("song.mp3", b"ID3"), ("hum.flac", b"fLaC")];
    for from in [0, 1] {
        let (mut s, _) =
            talk(&files[from..].iter().map(|it| format!("[{0}]({0})", it.0)).collect::<Vec<_>>().join(" "), &files);
        s.until("the names", |s| s.all(NAMES).len() == 3);
        s.run(300.0);
        assert_eq!((s.all(".made-one").len(), s.sees(".made-rest").len()), (1 - from, 0));
        let asked: Vec<_> = s.window.nova.see::<Files>().asked.borrow().values().cloned().collect();
        assert!(asked.len() == 1 - from && asked.iter().all(|it| it.ends_with("tea.svg")), "{asked:?}");
        let all: Vec<_> = s.all(NAMES).into_iter().map(|it| s.rect(it)).collect();
        assert!(all.iter().all(|it| it[1] == all[0][1] && it[3] == 28.0), "one line: {all:?}");
        let said = s.one(".row-answer .answer");
        let sign = s.one(".made-names .made-last:first-child .ico");
        let (said, sign) = (s.rect(said), s.rect(sign));
        assert_eq!((sign[0], sign[2]), (said[0], 14.0), "on the edge of the words");
        if from == 0 {
            let picture = s.one(".made");
            assert!(s.rect(picture)[1] + s.rect(picture)[3] <= all[0][1], "below what one looks at");
        }
        let first = s.one(".made-names .made-last:first-child");
        let ground = |s: &Screen| {
            s.window.ui.node(first).style().computed.color(stencil_ui::css::Property::BackgroundColor).to_rgba8()
        };
        assert_eq!(ground(&s).0[3], 0, "no ground at rest");
        s.over(first);
        s.run(300.0);
        assert_eq!(ground(&s).0[..3], [0x1a; 3]);
    }
}

#[test]
fn names_without_room_are_a_number_in_the_same_line_until_a_press_shows_them() {
    let (mut s, work) = parts(12, "wav");
    s.until("the names", |s| s.all(NAMES).len() == 12);
    let mut shown = vec![];
    for wide in [1440.0, 640.0, 1440.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(200.0);
        let (line, more) = (s.one(".made-names"), s.one(".made-rest"));
        let (row, more, seen) = (s.rect(line), s.rect(more), s.sees(NAMES).len());
        assert!((1..12).contains(&seen), "{seen} at {wide}");
        assert_eq!((s.sees(".made-rest > *").concat(), row[3]), (format!("{} more", 12 - seen), 28.0));
        assert!(more[0] + more[2] <= row[0] + row[2] + 0.5, "{more:?} in {row:?}");
        shown.push(seen);
    }
    assert!(shown[1] < shown[0] && shown[0] == shown[2], "{shown:?}");
    // One that says more takes the room of others.
    std::fs::remove_file(work.join("part-1.wav")).unwrap();
    s.until("that it is gone", |s| s.says(".made-fact") == "Gone");
    s.run(100.0);
    let (line, more) = (s.one(".made-names"), s.one(".made-rest"));
    let (row, more) = (s.rect(line), s.rect(more));
    assert!(more[0] + more[2] <= row[0] + row[2] + 0.5, "{more:?} in {row:?}");
    s.press(".made-rest");
    s.run(200.0);
    assert_eq!((s.sees(NAMES).len(), s.sees(".made-rest").len()), (12, 0));
    let last = s.all(NAMES)[11];
    let last = s.rect(last);
    assert!(last[1] > row[1] && last[0] + last[2] <= row[0] + row[2] + 0.5, "all in sight below each other");
}

/// A lead works for hours. What it shows meanwhile had a line that folds away, and a link that one had to find.
#[test]
fn what_is_shown_while_the_agent_works_stands_there_as_a_card_and_then_under_its_end() {
    let (mut s, _) = talk("I begin with [pay.ts](pay.ts).", &[("pay.ts", b"let tea = 1;")]);
    let go = |s: &Screen, name: &str| std::fs::write(s.folder().join(name), "").unwrap();
    s.say(
        "quiet target/proof/report.md # The shop in winter\nsay I show [the report](target/proof/report.md).\nran ls => ok\nran pwd => ok\n\
         hold one\nran date => ok\nsay I look at the rest.\nran ls => ok\nhold two\nsay All is done.",
    );
    s.until("its card", |s| !s.all(".made-one").is_empty());
    assert_eq!(s.window.nova.desk.running().len(), 1, "it still works");
    assert_eq!((s.each(".made-name"), s.all(".row-made").len()), (vec!["report.md".to_owned()], 1));
    // It stands where the agent speaks of it.
    // As long as it works these are the first line of its steps.
    let words = s.all(".row-answer, .row-heads");
    let words = words.into_iter().find(|it| s.window.ui.text_content(*it).contains("I show")).unwrap();
    let (words, card) = (s.rect(words), s.rect(s.one(".row-made")));
    assert!(card[1] >= words[1] + words[3] - 0.5 && card[1] < words[1] + words[3] + 40.0, "{card:?} under {words:?}");
    go(&s, "one");
    s.until("what it does then", |s| s.text().contains("I look at the rest"));
    s.run(400.0);
    assert_eq!(s.all(".made-one").len(), 1, "it does not fold away with the steps");
    s.press(".made-go");
    s.until("the file beside", |s| s.says(".file-column h1") == "The shop in winter");
    go(&s, "two");
    s.until("the end", |s| s.window.nova.desk.running().is_empty());
    s.run(400.0);
    assert_eq!((s.each(".made-name"), s.all(".row-made").len()), (vec!["report.md".to_owned()], 1));
    let words =
        s.all(".row-answer").into_iter().find(|it| s.window.ui.text_content(*it).contains("All is done")).unwrap();
    let (words, card) = (s.rect(words), s.rect(s.one(".row-made")));
    assert!(card[1] > words[1], "under the last words: {card:?}, {words:?}");
}

/// Never two that look alive of one file.
#[test]
fn what_is_made_again_is_a_quiet_name_where_it_stood_and_leads_to_the_same() {
    for name in ["chart.svg", "report.md"] {
        let (mut s, work) = talk(
            &format!("I made [{name}]({name})."),
            &[("chart.svg", CHART.as_bytes()), ("report.md", REPORT.as_bytes())],
        );
        s.until("it", |s| !s.all(".made-one").is_empty());
        writes(&work.join(name), if name == "report.md" { "# The shop in spring" } else { CHART });
        s.say(&format!("say I made [{name}]({name}) again."));
        s.until("both rows", |s| s.all(".row-made").len() == 2 && s.all(".made-old").len() == 1);
        s.run(200.0);
        assert_eq!((s.all(".made-one").len(), s.says(".made-old")), (1, name.to_owned()));
        assert_eq!(s.each(FACTS).last().unwrap(), "1 change");
        let old = s.all(".made-names")[0];
        assert_eq!(s.rect(old)[3], 28.0, "one line");
        s.press(".made-old");
        s.until("the file", |s| {
            if name == "report.md" {
                s.says(".file-column h1") == "The shop in spring"
            } else {
                !s.all(".file-stage").is_empty()
            }
        });
    }
}

#[test]
fn a_file_that_is_gone_says_so_and_is_back_when_it_is_back() {
    let (mut s, work) = talk("I made [report.md](report.md).", &[("report.md", REPORT.as_bytes())]);
    s.until("what it is", |s| s.each(FACTS).len() == 2 && s.each(FACTS)[0] == "Document");
    let file = work.join("report.md");
    std::fs::remove_file(&file).unwrap();
    s.until("that it is gone", |s| s.says(".made-kind") == "Gone");
    s.press(".made-go");
    s.run(300.0);
    assert_eq!((s.all(".pane").len(), s.window.nova.note()), (1, None));
    std::fs::write(&file, REPORT).unwrap();
    s.until("that it is back", |s| s.says(".made-kind").starts_with("Document"));
    s.press(".made-go");
    s.until("the file", |s| !s.all(".file-column h1").is_empty());
}

/// Its agent writes on, and the small picture under the answer still showed what it was an hour ago.
#[test]
fn the_small_picture_follows_when_the_file_is_written_again() {
    let sized = |wide: u32| CHART.replace("0 0 480 160", &format!("0 0 {wide} 160"));
    let (mut s, work) = talk(
        "I made [tea.svg](tea.svg) and [cups.svg](cups.svg).",
        &[("tea.svg", CHART.as_bytes()), ("cups.svg", CHART.as_bytes())],
    );
    s.until("both pictures", |s| s.all(".made-shot").len() == 2 && s.each(".made-kind") == ["Picture480 by 160"; 2]);
    let row = s.one(".made");
    let was = s.rect(row);
    s.run(300.0);
    writes(&work.join("tea.svg"), &sized(300));
    writes(&work.join("cups.svg"), &sized(200));
    s.until("both as they are now", |s| {
        s.all(".made-shot").len() == 2 && s.each(".made-kind") == ["Picture300 by 160", "Picture200 by 160"]
    });
    assert_eq!(s.rect(row), was, "nothing moves");
}

/// What an agent made, opened with one press on its small picture: it is the thing itself, it follows what the agent writes,
/// it says so when it is gone, and closing it ends nothing but the look.
#[test]
fn what_was_made_opens_itself_follows_and_closing_it_ends_only_the_look() {
    let png = |colour| {
        let mut it = vec![];
        stencil_image::encode_png(160, 100, &vec![Rgba8(colour); 16_000], &mut it).unwrap();
        it
    };
    for (name, before, after, was, now) in [
        (
            "report.md",
            REPORT.as_bytes().to_vec(),
            b"# The shop in spring".to_vec(),
            "The shop in winter",
            "The shop in spring",
        ),
        ("sales.csv", b"month,tea\nOctober,41\n".to_vec(), b"month,tea\nApril,12\n".to_vec(), "October", "April"),
        ("till.png", png([200, 100, 0, 255]), png([0, 100, 200, 255]), "red 200", "red 0"),
        ("page.html", b"<h1>Tea</h1>".to_vec(), b"<h1>Coffee</h1>".to_vec(), "page 0", "page 1"),
    ] {
        let (mut s, work) = talk(&format!("I made [{name}]({name})."), &[(name, &before)]);
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(200.0);
        let from = s.window.nova.desk.front().thing().unwrap();
        s.press(".made-go");
        s.until(was, |s| s.all(".pane").len() == 2 && file_shows(s).contains(was));
        s.run(700.0);
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(work.join(name), after).unwrap();
        s.until(now, |s| file_shows(s).contains(now));
        s.run(300.0);
        takes(&mut s, name);
        std::fs::remove_file(work.join(name)).unwrap();
        s.until("that it is gone", |s| s.says(".file-not").contains("not there any more"));
        takes(&mut s, &format!("gone-{name}"));
        // Its agent is at something new while one closes it.
        s.window.nova.act(|d| d.go(View::Thing(from)));
        s.window.nova.focus_box();
        s.run(100.0);
        s.say("wait");
        s.until("it works", |s| !s.window.nova.desk.running().is_empty());
        s.press(".tool .cross");
        s.run(400.0);
        assert_eq!((s.all(".pane").len(), s.window.nova.desk.running().len()), (1, 1), "{name}");
    }
}

/// A picture for whoever wants to look.
fn takes(s: &mut Screen, name: &str) {
    if let Ok(folder) = std::env::var("NOVA_PICTURES") {
        s.picture(&Path::new(&folder).join(format!("live-{name}.png")));
    }
}

/// What the pane beside the talk shows, in words: of a picture how red it is, of a page how often it was loaded again.
fn file_shows(s: &Screen) -> String {
    match s.window.nova.see::<Files>().open.values().find_map(|it| it.got.as_ref()) {
        Some(Got::Picture(it)) => {
            if let Drawn::Dots(it) = &it.is {
                format!("red {}", it.bytes[0])
            } else {
                String::new()
            }
        }
        Some(Got::Page) => {
            format!("page {}", crate::pages::did(&s.window.nova).iter().filter(|it| it.1 == "again").count())
        }
        _ => s.says(".file-room"),
    }
}

/// The page of a server that ended stays as one saw it last, and its line says so. When it runs again a page that could not
/// be shown comes by itself. Closing it ends no server.
#[test]
fn of_a_long_file_and_a_long_table_only_the_rows_in_sight_are_made() {
    let lines: String = (0..2_000).map(|n| format!("Line {n}\n")).collect();
    let cells: String = (0..2_000).map(|n| format!("{n},Tea\n")).collect();
    for (name, words) in [("long.txt", lines), ("long.csv", cells)] {
        let (mut s, _) = opened(name, words.as_bytes(), ".file-rows > *");
        s.makes_few_rows(".file-scroll", ".file-rows");
    }
}

#[test]
fn a_site_beside_the_talk_says_when_its_server_is_gone_and_comes_back_with_it() {
    let site = serves();
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.say(&format!("ran npm start => Listening on {0}\nsay It runs at http://localhost:{0}.", site.port));
    s.until("the card", |s| !s.all(".made-one").is_empty());
    s.press(".made-go");
    s.until("the site", |s| !s.all(".page-address").is_empty());
    s.run(700.0);
    assert!(!s.says(".page-address").contains("Stopped"), "{}", s.says(".page-address"));
    site.end();
    s.until("that it stopped", |s| s.says(".page-address").contains("Stopped"));
    takes(&mut s, "stopped");
    assert!(s.all(".page-trouble").is_empty(), "what one saw stays");
    // One loads it anew, in vain.
    let page = s.window.nova.desk.things().find(|it| matches!(it.kind, Kind::Page { .. })).unwrap().id;
    crate::pages::tests::hears(&mut s, page, nova_pages::News::Failed("The site does not answer.".into()));
    let again = |s: &Screen| crate::pages::did(&s.window.nova).iter().filter(|it| it.1 == "again").count();
    let was = again(&s);
    let back = serves_at(site.port);
    s.until("it by itself", |s| again(s) == was + 1);
    assert!(s.all(".page-trouble").is_empty() && !s.says(".page-address").contains("Stopped"));
    s.press(".tool .cross");
    s.run(400.0);
    assert!(s.all(".pane").len() == 1 && std::net::TcpStream::connect(("127.0.0.1", back.port)).is_ok());
}

#[test]
fn a_paper_says_its_pages_and_a_picture_its_size() {
    let paper = b"%PDF-1.4\n1 0 obj << /Type /Pages /Count 2 >> endobj 2 0 obj << /Type /Page >> endobj 3 0 obj <</Type/Page/Parent 1 0 R>> endobj";
    for (name, bytes, says) in [("chart.svg", CHART.as_bytes(), "480 by 160"), ("paper.pdf", &paper[..], "2 pages")] {
        let (mut s, _) = talk(&format!("I made [{name}]({name})."), &[(name, bytes)]);
        s.until(says, |s| s.each(FACTS).last().is_some_and(|it| it == says));
    }
}

/// The disk has it, so nothing is made a second time, and a file written again is another one.
#[test]
fn a_small_picture_is_made_once_also_for_the_next_window() {
    let mut photo = vec![];
    stencil_image::encode_png(1600, 1000, &vec![Rgba8([200, 100, 0, 255]); 1_600_000], &mut photo).unwrap();
    let (mut s, work) = talk("I made [photo.png](photo.png).", &[("photo.png", &photo)]);
    s.until("its small picture", |s| !s.all(".made-shot").is_empty());
    let kept = |s: &Screen| -> Vec<_> {
        std::fs::read_dir(s.window.nova.data.join("small"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|it| (it.path(), it.metadata().unwrap().modified().unwrap()))
            .collect()
    };
    let before = kept(&s);
    assert_eq!(before.len(), 1);
    assert!(before[0].0.metadata().unwrap().len() < 200_000);
    let place = before[0].0.clone();
    let Some(Got::Picture(it)) = super::small::read(&place) else { panic!("no picture") };
    let Drawn::Dots(dots) = &it.is else { panic!("no dots") };
    assert_eq!(
        (it.size.w, it.size.h, &dots.bytes[..4]),
        (1600.0, 1000.0, &[200, 100, 0, 255][..]),
        "how large it is as a file, and its colour"
    );
    let mut s = s.again();
    s.until("it again", |s| !s.all(".made-shot").is_empty());
    assert_eq!(kept(&s), before, "nothing was made");
    // Written again it is another one.
    photo.clear();
    stencil_image::encode_png(1200, 900, &vec![Rgba8([0, 100, 200, 255]); 1_080_000], &mut photo).unwrap();
    std::fs::write(work.join("photo.png"), &photo).unwrap();
    let mut s = s.again();
    s.until("the new one", |s| kept(s).len() == 2);
    assert!(kept(&s).contains(&before[0]));
}

/// The pill takes no room, shows the thing large under the pointer, opens it, and is there after a new start.
#[test]
fn one_thing_is_kept_over_the_box_until_one_takes_it_down() {
    let (mut s, work) = talk(
        "I made [report.md](report.md) and [sales.csv](sales.csv).",
        &[("report.md", REPORT.as_bytes()), ("sales.csv", b"a,b\n1,2\n")],
    );
    s.run(300.0);
    let dock = s.one(".box");
    let before = s.rect(dock);
    // Its menu has it too.
    let keeps = |s: &mut Screen, n: usize| {
        s.press_with(s.all(".made-go")[n], PointerButton::Secondary);
        s.run(200.0);
        s.choose("Keep in sight");
        s.run(200.0);
    };
    keeps(&mut s, 1);
    assert_eq!(s.says(".kept-pill .fades"), "sales.csv");
    // Another one takes its place.
    keeps(&mut s, 0);
    assert_eq!(s.says(".kept-pill .fades"), "report.md");
    let (dock, pill) = (s.one(".box"), s.one(".kept-pill"));
    let (dock, pill) = (s.rect(dock), s.rect(pill));
    assert_eq!(dock, before, "it takes no room");
    assert!(
        pill[3] == 28.0 && pill[1] + pill[3] <= dock[1] && dock[1] - pill[1] - pill[3] < 40.0,
        "{pill:?} over {dock:?}"
    );
    let go = s.one(".kept-go");
    s.over(go);
    s.run(500.0);
    assert!(s.all(".kept-large").is_empty(), "not while it only passes");
    s.run(200.0);
    s.until("it large", |s| s.says(".kept-large").contains("The shop in winter"));
    s.over_nothing();
    s.run(100.0);
    assert!(s.all(".kept-large").is_empty());
    let mut s = s.again();
    s.until("the pill after a new start", |s| s.says(".kept-pill .fades") == "report.md");
    s.press(".kept-go");
    s.until("the file", |s| !s.all(".file-column h1").is_empty());
    std::fs::remove_file(work.join("report.md")).unwrap();
    s.until("that it is gone", |s| s.says(".kept-pill .helper-time") == "Gone");
    s.press(".kept-away");
    s.run(200.0);
    assert!(s.all(".kept-place").is_empty());
}

#[test]
fn the_menu_of_a_thing_keeps_it_in_sight_and_the_pill_says_whether_it_runs() {
    let site = serves();
    let mut s = Screen::new();
    s.say(&format!("ran npm start => Listening on {0}\nsay It runs at http://localhost:{0}.", site.port));
    s.until("the row", |s| !s.all(".made-one").is_empty());
    s.run(100.0);
    let go = s.one(".made-go");
    s.press_with(go, PointerButton::Secondary);
    s.run(200.0);
    s.choose("Keep in sight");
    s.run(200.0);
    assert_eq!((s.says(".kept-pill .fades"), s.says(".kept-pill .helper-time")), ("Training".into(), "Runs".into()));
    site.end();
    s.until("that it stopped", |s| s.says(".kept-pill .helper-time") == "Stopped");
}

/// 200 turns with things in them: what a picture costs while one goes through them, and that only what is near is looked at.
/// `NOVA_STILL=1 quiet.sh cargo nextest run --release --run-ignored only -E 'test(what_200_turns_with_things_cost)' --no-capture`
#[test]
#[ignore = "a measurement"]
fn what_200_turns_with_things_cost() {
    let (mut s, work) = talk("I made [report.md](report.md).", &[("report.md", REPORT.as_bytes())]);
    let thing = s.window.nova.here().unwrap();
    for n in 0..200 {
        let names: Vec<_> = (0..4).map(|k| format!("part-{n}-{k}.{}", ["svg", "md", "csv", "obj"][k])).collect();
        for (name, text) in names.iter().zip([CHART, REPORT, "a,b\n1,2\n", CUBE]) {
            std::fs::write(work.join(name), text).unwrap();
        }
        s.say(&format!(
            "say Turn {n}: {}.",
            names.iter().map(|it| format!("[{it}]({it})")).collect::<Vec<_>>().join(", ")
        ));
        s.until("its end", |s| {
            s.window.nova.desk.running().is_empty()
                && s.window.nova.desk.talk(thing).filter(|it| matches!(it.is, nova_desk::Is::Made(_))).count() == n + 2
        });
    }
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.image();
    s.shot("file-scroll");
    for name in [".row-made", ".row-told", ".row-answer", ".made-names"] {
        let heights: Vec<_> = s.all(name).into_iter().map(|node| s.rect(node)[3]).take(5).collect();
        println!("{name} measured {heights:?}");
    }
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let (x, y) = s.middle(s.one(".talk-scroll"));
    // `busy` is the time of the processor for this thread alone: others who build beside it change it little.
    let (mut took, mut busy, mut seen) = (vec![], vec![], std::collections::HashSet::new());
    // The wheel, what is ours and laid out, and what is painted.
    let mut parts = [0.0; 3];
    println!("it moves");
    for step in 0..400 {
        let (dy, phase) = (if step < 200 { -100.0 } else { 100.0 }, stencil_ui::ScrollPhase::default());
        let (began, worked) = (std::time::Instant::now(), stencil_window::perf::thread_cpu_ms());
        s.does(stencil_ui::InputEvent::Wheel {
            x,
            y,
            dx: 0.0,
            dy,
            precise: true,
            phase,
            momentum: phase,
            mods: Modifiers::default(),
        });
        let moved = began.elapsed().as_secs_f64() * 1e3;
        s.frame();
        let framed = began.elapsed().as_secs_f64() * 1e3;
        s.window.ui.scene(&gpu, &mut renderer);
        let all = began.elapsed().as_secs_f64() * 1e3;
        [moved, framed - moved, all - framed].iter().zip(&mut parts).for_each(|(it, sum)| *sum += it / 400.0);
        took.push(all);
        busy.push(stencil_window::perf::thread_cpu_ms() - worked);
        // The threads that make the small pictures have the time they have in a real window.
        std::thread::sleep(Duration::from_millis(8));
        seen.extend(s.each(".made-name"));
    }
    took.sort_by(f64::total_cmp);
    busy.sort_by(f64::total_cmp);
    println!(
        "the processor for a picture: middle {:.2} ms, 95 of 100 under {:.2}, all {:.0}",
        busy[200],
        busy[380],
        busy.iter().sum::<f64>()
    );
    println!(
        "a picture: middle {:.2} ms, 95 of 100 under {:.2}, longest {:.2}; {} names went by, asked for {} small pictures",
        took[200],
        took[380],
        took[399],
        seen.len(),
        s.window.nova.see::<Files>().asked.borrow().len()
    );
    println!("the wheel {:.2}, laid out {:.2}, painted {:.2} ms", parts[0], parts[1], parts[2]);
    assert!(seen.len() > 150, "it went through the talk");
    assert!(took[380] < 8.0);
}

/// `NOVA_PICTURES=<folder>`: a page in "target" that is linked at work, then under the end, the same with three things, and one
/// that was opened beside.
#[test]
#[ignore = "for looking at"]
fn pictures_of_what_is_shown_at_work() {
    const PAGE: &str =
        "<title>The tea shop</title><body style='font:20px sans-serif;margin:48px'><h1>The tea shop</h1>";
    let takes = |s: &mut Screen, name: &str| {
        for (look, wide, high) in [
            ("black", 1440.0, 900.0),
            ("black", 480.0, 800.0),
            ("night", 1440.0, 900.0),
            ("night", 480.0, 800.0),
            ("dusk", 1440.0, 900.0),
        ] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.window.ui.set_viewport(wide, high, 2.0);
            for _ in 0..12 {
                s.run(100.0);
                std::thread::sleep(Duration::from_millis(50));
            }
            // Nobody writes to an agent as we do to the pretended one.
            for (said, words) in
                s.all(".bubble p").into_iter().zip(["What does a cup cost?", "Make a page for the shop."])
            {
                s.window.ui.set_text(said, words);
            }
            s.still(&format!("{name}-{look}-{wide}"));
        }
    };
    let page = "target/proof/index.html";
    let makes = format!("quiet {page} {PAGE}\nran npm run build => ok");
    for (name, shows, most) in [
        ("one", format!("{makes}\nsay The first draft stands: [the page]({page})."), 1),
        (
            "three",
            format!(
                "{makes}\n\
                 say The first draft stands: [the page]({page}). The [report](report.md) and the [chart](chart.svg) are in it."
            ),
            3,
        ),
        ("opened", format!("{makes}\nsay I show it to you.\ntool open {{\"what\":\"{page}\"}}"), 1),
    ] {
        let (mut s, _) = talk(
            "It stands in [pay.ts](pay.ts): two coins.",
            &[("pay.ts", b"let tea = 2;"), ("report.md", REPORT.as_bytes()), ("chart.svg", CHART.as_bytes())],
        );
        s.say(&format!(
            "{shows}\nran npm test => ok\nran ls => ok\nsay I check the rest.\nran date => ok\nhold\nsay All is done."
        ));
        s.until("what it does then", |s| s.text().contains("I check the rest"));
        // Nova before this had none: its pictures are taken with the same talk.
        for _ in 0..60 {
            s.run(50.0);
            std::thread::sleep(Duration::from_millis(50));
        }
        println!("{name}: {} of {most} at work", s.all(".made-one").len());
        takes(&mut s, &format!("{name}-1-at-work"));
        std::fs::write(s.folder().join("go"), "").unwrap();
        s.until("the end", |s| s.window.nova.desk.running().is_empty());
        takes(&mut s, &format!("{name}-2-ended"));
    }
}

/// `NOVA_PICTURES=<folder>`: one thing, five, one that runs, one that is gone, made again, one kept over the box.
#[test]
#[ignore = "for looking at"]
fn pictures_of_what_was_made() {
    let mut takes = crate::talk::tests::takes();
    let page = b"<body style='background:#fff'><h1>Shop</h1>";
    let files: [(&str, &[u8]); 7] = [
        ("chart.svg", CHART.as_bytes()),
        ("report.md", REPORT.as_bytes()),
        ("cube.obj", CUBE.as_bytes()),
        ("shop.html", page),
        ("the numbers of the whole winter.csv", b"month,tea\nOctober,41\nNovember,58\n"),
        ("notes.md", b"# Notes\n\nTea first."),
        ("cups.csv", b"month,cups\nOctober,3\n"),
    ];
    let says =
        |many: usize| files[..many].iter().map(|it| format!("[{0}](<{0}>)", it.0)).collect::<Vec<_>>().join(", ");
    let mut all = |s: &mut Screen, name: &str| {
        for wide in [1440.0, 1000.0, 640.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            std::thread::sleep(Duration::from_millis(400));
            takes(s, &format!("{name}-{wide}"));
        }
    };
    for (many, name) in [(1, "one"), (5, "five"), (7, "seven")] {
        let (mut s, work) = talk(&format!("It is ready. Tea sold best in every month: {}.", says(many)), &files);
        s.run(600.0);
        all(&mut s, name);
        if many == 5 {
            s.press_with(s.all(".made-keeps")[1], PointerButton::Primary);
            s.over_nothing();
            all(&mut s, "kept");
            for wide in [1440.0, 1000.0, 640.0] {
                s.window.ui.set_viewport(wide, 900.0, 2.0);
                s.run(200.0);
                s.over(s.one(".kept-go"));
                s.run(400.0);
                s.until("its picture", |s| !s.all(".kept-large .made-small > *").is_empty());
                s.picture(
                    &PathBuf::from(std::env::var("NOVA_PICTURES").unwrap()).join(format!("kept-large-{wide}.png")),
                );
            }
            s.over_nothing();
            writes(&work.join("report.md"), "# The shop in spring\n\nIt sold more.");
            s.say("say I wrote it again: [report.md](report.md).");
            s.until("both", |s| s.all(".row-made").len() == 2);
            all(&mut s, "again");
        }
        if many == 1 {
            for wide in [1440.0, 1000.0, 640.0] {
                s.window.ui.set_viewport(wide, 900.0, 2.0);
                s.run(200.0);
                s.over(s.one(".made-go"));
                s.run(400.0);
                s.picture(
                    &PathBuf::from(std::env::var("NOVA_PICTURES").unwrap())
                        .join(format!("one-under-the-pointer-{wide}.png")),
                );
            }
            std::fs::remove_file(work.join("chart.svg")).unwrap();
            s.over_nothing();
            s.until("that it is gone", |s| s.says(".made-kind") == "Gone");
            all(&mut s, "gone");
        }
    }
    let site = serves();
    let mut s = Screen::new();
    s.say(&format!(
        "ran npm start => Listening on {0}\nsay The training page is ready at http://localhost:{0}.",
        site.port
    ));
    s.until("the row", |s| !s.all(".made-one").is_empty());
    all(&mut s, "runs");
    s.press(".made-keeps");
    all(&mut s, "runs-kept");
}

#[test]
fn a_model_has_a_small_picture_with_its_shape_and_its_light() {
    let room = tempfile::tempdir().unwrap();
    let file = room.path().join("cube.obj");
    std::fs::write(&file, CUBE).unwrap();
    let Some(Got::Picture(it)) = super::card::small(&file, room.path()) else { panic!("no picture") };
    let super::read::Drawn::Dots(dots) = &it.is else { panic!("no dots") };
    assert_eq!((dots.width, dots.height), (264, 168));
    let at = |x: u32, y: u32| dots.bytes[((y * dots.width + x) * 4) as usize..][..4].to_vec();
    assert_eq!(at(2, 2)[3], 0, "nothing beside it");
    let (top, front) = (at(132, 47), at(118, 117));
    assert!(top[3] == 255 && front[3] == 255 && top[0] > front[0] + 20, "{top:?} {front:?}");
}

/// A small red thing on a smooth floor without an end, a glass before it, and the eye of the scene.
fn scene(room: &Path) -> PathBuf {
    let square = |at: &dyn Fn(f32, f32) -> [f32; 3]| {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| at(x, y)).concat()
    };
    let points =
        [square(&|x, y| [x * 200.0, -1.0, y * 200.0]), square(&|x, y| [x, y, 0.0]), square(&|x, y| [x, y, 1.0])]
            .concat();
    let json = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1]}],"nodes":[{"mesh":0},{"camera":0,"translation":[0,0,6]}],
        "cameras":[{"type":"perspective","perspective":{"yfov":0.8,"znear":0.1}}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0},{"attributes":{"POSITION":1},"material":1},{"attributes":{"POSITION":2},"material":2}]}],
        "materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0,0,1,1],"metallicFactor":0.2,"roughnessFactor":0.1}},
            {"pbrMetallicRoughness":{"baseColorFactor":[1,0,0,1],"metallicFactor":1,"roughnessFactor":0.1}},
            {"alphaMode":"BLEND","pbrMetallicRoughness":{"baseColorFactor":[0,0,0,0.2]}}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":6,"type":"VEC3","min":[-200,-1,-200],"max":[200,-1,200]},
            {"bufferView":0,"byteOffset":72,"componentType":5126,"count":6,"type":"VEC3","min":[-1,-1,0],"max":[1,1,0]},
            {"bufferView":0,"byteOffset":144,"componentType":5126,"count":6,"type":"VEC3","min":[-1,-1,1],"max":[1,1,1]}],
        "bufferViews":[{"buffer":0,"byteLength":216}],"buffers":[{"byteLength":216}]}"#;
    let file = room.join("scene.glb");
    std::fs::write(&file, glb_of(json, &points)).unwrap();
    file
}

#[test]
fn the_small_picture_of_a_scene_is_what_its_camera_sees() {
    let room = tempfile::tempdir().unwrap();
    let Some(Got::Picture(it)) = super::card::small(&scene(room.path()), room.path()) else { panic!("no picture") };
    let super::read::Drawn::Dots(dots) = &it.is else { panic!("no dots") };
    let at = |x: u32, y: u32| dots.bytes[((y * dots.width + x) * 4) as usize..][..4].to_vec();
    let (thing, floor, sky) = (at(132, 84), at(132, 163), at(132, 5));
    assert!(thing[0] > 100 && thing[2] < 40, "the thing, and not the glass before it: {thing:?}");
    assert!(floor[2] > 60 && floor[0] < 40, "the floor goes on under the eye: {floor:?}");
    assert_eq!(sky[3], 0, "nothing is there");
    assert!(!it.on_light, "it stands on the ground of its pane");
}

/// It brings no sky, and the bright room of our stage would lie on its sea.
#[test]
fn a_scene_does_not_mirror_a_room_that_is_not_in_it() {
    let room = tempfile::tempdir().unwrap();
    let Ok(Got::Solid(it)) = super::read::read(&scene(room.path()), FileKind::Solid, 0, 0) else { panic!("no scene") };
    let rough = |mut mesh: stencil_mesh::Mesh| {
        super::solid::dull(&mut mesh);
        [0, 1].map(|at: usize| mesh.materials[at].pbr.as_ref().unwrap().roughness)
    };
    let [floor, metal] = rough(it.mesh.clone());
    assert!(floor > 0.5 && metal == 0.1, "a floor is dull and gold is gold: {floor} {metal}");
    let alone = stencil_mesh::Mesh { viewpoint: None, ..it.mesh.clone() };
    assert_eq!(rough(alone), [0.1, 0.1], "a thing by itself stands in our room");
}

#[cfg(target_os = "macos")]
#[test]
fn a_film_and_a_paper_have_their_small_picture() {
    let room = tempfile::tempdir().unwrap();
    let paper = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
        3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 400]/Contents 4 0 R/Resources<<>>>>endobj\n\
        4 0 obj<</Length 26>>stream\n1 0 0 rg 0 0 400 400 re f\nendstream endobj\ntrailer<</Root 1 0 R/Size 5>>\n%%EOF\n";
    let film = include_bytes!("../../../crates/nova-pages/tests/mac/red.mp4").as_slice();
    for (name, bytes) in [("red.mp4", film), ("red paper.pdf", paper.as_bytes())] {
        let file = room.path().join(name);
        std::fs::write(&file, bytes).unwrap();
        let Some(Got::Picture(it)) = super::card::small(&file, room.path()) else { panic!("no picture of {name}") };
        let super::read::Drawn::Dots(dots) = &it.is else { panic!("no dots") };
        let middle = &dots.bytes[((dots.height / 2 * dots.width + dots.width / 2) * 4) as usize..][..4];
        assert!(middle[0] > 180 && middle[1] < 80, "{name}: {middle:?}");
    }
}

/// The programs of the system that draw for this folder now.
#[cfg(target_os = "macos")]
fn drawers(folder: &Path) -> usize {
    let all = std::process::Command::new("/bin/ps").args(["-axwwo", "args="]).output().unwrap().stdout;
    let (all, folder) = (String::from_utf8_lossy(&all).into_owned(), folder.to_string_lossy().into_owned());
    all.lines().filter(|it| it.starts_with("/usr/bin/qlmanage") && it.contains(&folder)).count()
}

/// The system draws a broken film for ever. 261 programs lay in memory after two days of this.
#[cfg(target_os = "macos")]
#[test]
fn small_pictures_are_drawn_a_few_at_a_time_and_none_outlives_the_window() {
    let names: Vec<_> = (0..6).map(|n| format!("broken {n}.mp4")).collect();
    let files: Vec<_> = names.iter().map(|it| (it.as_str(), b"".as_slice())).collect();
    let says = names.iter().map(|it| format!("[{it}](<{it}>)")).collect::<Vec<_>>().join(" and ");
    let (mut s, work) = talk(&format!("I made {says}."), &files);
    s.until("the cards", |s| !s.all(".made-more").is_empty());
    s.press(".made-more");
    let work = nova_model::files::real(work).unwrap();
    s.until("the system draws", |_| drawers(&work) > 0);
    let mut most = 0;
    for _ in 0..20 {
        s.run(50.0);
        std::thread::sleep(std::time::Duration::from_millis(50));
        most = most.max(drawers(&work));
    }
    drop(s);
    let (left, own) = (drawers(&work), format!("nova-small-{}-", std::process::id()));
    let folders = std::fs::read_dir(std::env::temp_dir()).unwrap().flatten();
    let folders = folders.filter(|it| it.file_name().to_string_lossy().starts_with(&own)).count();
    println!("at once {most}, left {left}, folders left {folders}");
    assert!((1..=2).contains(&most), "{most} at once");
    assert_eq!((left, folders), (0, 0), "programs and folders that stay");
}

#[test]
fn a_file_that_is_not_there_says_so_in_one_line() {
    let (mut s, _) = talk("See [the notes](notes/of/yesterday.md).", &[]);
    s.press(".row-answer a");
    s.run(64.0);
    assert_eq!(s.says(".note"), "notes/of/yesterday.md is not there");
    assert_eq!(s.all(".pane").len(), 1);
}

/// Then it works in a folder that Nova made for it.
#[test]
fn what_was_made_without_a_project_opens_too() {
    let mut s = Screen::new();
    s.say("say I made [long.md](long.md).");
    s.until("its answer", |s| !s.all(".answer a").is_empty() && s.window.nova.desk.running().is_empty());
    let thing = s.window.nova.here().unwrap();
    let space = s.window.nova.desk.thing(thing).unwrap().workspace;
    let work = s.folder().join("work").join(space.to_string());
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("long.md"), "# What it made\n").unwrap();
    s.press(".row-answer a");
    s.until("the file", |s| s.says(".file-column h1") == "What it made");
}

#[test]
fn a_report_is_set_for_reading() {
    let (mut s, _) = opened("report.md", REPORT.as_bytes(), ".file-column h1");
    // With the pane alone in the window its headings stand at the side.
    s.window.ui.set_viewport(2200.0, 900.0, 1.0);
    s.run(100.0);
    let text = s.one(".file-column .md");
    let wide = s.rect(text)[2];
    assert!((676.0..=720.0).contains(&wide), "a column to read in, and it is {wide}");
    button(&mut s, "Open large");
    s.run(200.0);
    assert_eq!(s.all(".file-heading").len(), 7);
    assert_eq!(s.all(".file-column table").len(), 1);
    s.press(".file-heading:last-child");
    s.run(400.0);
    let last = s.all(".file-column h2").pop().unwrap();
    let scroll = s.one(".file-scroll");
    let (last, scroll) = (s.rect(last), s.rect(scroll));
    assert!(last[1] < scroll[1] + scroll[3], "a press on a heading goes there");
}

/// "MD view: much cleaner. Maybe they can center it." With headings at its side it stood 106 further left.
#[test]
fn a_markdown_file_stands_in_the_middle_of_its_pane_and_begins_with_its_title() {
    let says = format!("---\nname: shop\nowner: Kim\n---\n{REPORT}");
    let (mut s, _) = opened("report.md", says.as_bytes(), ".file-column h1");
    assert!(!s.says(".file-column").contains("owner"), "{}", s.says(".file-column"));
    button(&mut s, "Open large");
    let mut beside = false;
    for wide in [900.0, 1440.0, 1700.0, 2200.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(200.0);
        let [pane, text] = [".file-words", ".file-column .md"].map(|it| s.rect(s.one(it)));
        let off = (text[0] + text[2] / 2.0) - (pane[0] + pane[2] / 2.0);
        assert!(off.abs() < 1.0, "{wide}: {off} off the middle, {text:?} in {pane:?}");
        let side = s.rect(s.one(".file-headings"));
        assert!(side[2] == 0.0 || text[0] + text[2] <= side[0], "{wide}: {side:?} over {text:?}");
        assert_eq!(side[2] > 0.0, pane[2] >= 1272.0, "{wide}: {side:?} in {pane:?}");
        beside |= side[2] > 0.0;
    }
    assert!(beside, "in a wide one they stand there");
    button(&mut s, "As text");
    s.until("its text", |s| s.says(".file-room").contains("owner: Kim"));
}

/// What stands in it and how: of every part its place, its size and what sets it.
fn set(s: &mut Screen, at: &str, parts: usize) -> Vec<String> {
    let all: Vec<_> = s.all(&format!("{at} .md > *")).into_iter().take(parts).collect();
    let (x, y) = {
        let first = s.rect(all[0]);
        (first[0], first[1])
    };
    let mut set = vec![];
    for part in all {
        for it in [part].into_iter().chain(s.window.ui.query_all_in(part, "*").unwrap()) {
            let r = s.rect(it);
            let is: Vec<_> = ["leads", "titled", "to-do", "even", "broad"]
                .into_iter()
                .filter(|name| s.window.ui.has_class(it, name))
                .collect();
            let side = s.window.ui.node(it).style().computed.keyword(stencil_ui::css::Property::TextAlign);
            let goes = s.window.ui.attr(it, "data-go").is_some();
            set.push(format!("{:.0} {:.0} {:.0} {:.0} {is:?} {side:?} {goes}", r[0] - x, r[1] - y, r[2], r[3]));
        }
    }
    set
}

#[test]
fn a_file_looks_as_the_same_words_in_an_answer() {
    let said = "# Tea in winter\n\n**Green** sold best, as `sales.csv` says.\n\n| Kind | What one says of it | Sold |\n|---|---|---|\n| Green | It is the one that most of them come for | 41 |\n\
        | Black | Few ask | 8 |\n\n**Next steps**\n\n- More of it\n- Fewer cups\n\n## Cups\n\nThey stay.\n";
    let (mut s, _) =
        talk(&format!("{said}\nIt is in [tea.md](tea.md).").replace('\n', "\\n"), &[("tea.md", said.as_bytes())]);
    s.window.ui.set_viewport(2000.0, 900.0, 1.0);
    s.run(100.0);
    s.press(".row-answer a");
    s.until("the file", |s| !s.all(".file-column h2").is_empty());
    s.run(400.0);
    // A press parts the cells of a table for a copy, and the one before came before the file did.
    s.press(".file-column h2");
    s.run(100.0);
    let (answer, file) = (set(&mut s, ".row-answer", 7), set(&mut s, ".file-column", 7));
    assert!(
        answer.iter().any(|it| it.contains("to-do")) && answer.iter().any(|it| it.contains("Right")),
        "{answer:#?}"
    );
    assert_eq!(file, answer);
}

/// What a report calls by its name is there under that name, beside the report or in the project.
#[test]
fn a_name_in_a_report_opens_what_it_names() {
    let (mut s, work) = talk("I made [notes/tea.md](notes/tea.md).", &[("cups.txt", b"Twelve.")]);
    std::fs::create_dir(work.join("notes")).unwrap();
    std::fs::write(work.join("notes/tea.md"), "The cups are in `cups.txt:1`.").unwrap();
    s.press(".row-answer a");
    s.until("the report", |s| !s.all(".file-column code").is_empty());
    s.press(".file-column code");
    s.until("what it names", |s| s.text().contains("Twelve."));
}

/// Its small picture is one button, whatever stands in it.
/// A link in its small picture could be pressed in the place of the file, or be reached with the keyboard.
#[test]
fn a_press_on_a_document_opens_it_and_not_what_a_link_in_it_names() {
    let (mut s, _) = talk(
        "I made [tea.md](tea.md).",
        &[("tea.md", b"[What sold in winter](sales.csv)"), ("sales.csv", b"month,tea\nOctober,41\n")],
    );
    s.until("its first lines", |s| !s.all(".row-made .made-page a").is_empty());
    s.run(200.0);
    let go = s.one(".made-go");
    s.window.ui.focus(go);
    s.key(Key::Tab, Modifiers::default());
    assert_eq!(s.window.ui.focused(), Some(s.one(".made-keeps")), "no link of it is in the way of the keyboard");
    let [left, top, wide, high] = s.rect(s.one(".row-made .made-page a"));
    let under = s.window.ui.hit_test(left + wide / 2.0, top + high / 2.0).unwrap();
    assert!(s.all(".made-go, .made-go *").contains(&under) && s.window.ui.closest(under, "a").is_none());
    s.press_with(under, PointerButton::Primary);
    s.until("the file", |s| !s.all(".file-room > *").is_empty());
    assert_eq!(named(&s), "tea.md");
}

#[test]
fn large_it_has_the_whole_window_with_its_talk_beside_it_and_escape_puts_all_back() {
    let (mut s, _) = opened("report.md", REPORT.as_bytes(), ".file-column h1");
    let sizes = |s: &mut Screen| {
        s.run(400.0);
        let all = s.all(".pane");
        all.into_iter().map(|it| s.rect(it).map(f32::round)).collect::<Vec<_>>()
    };
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let was = sizes(&mut s);
    // One movement: in every picture on the way one sees it nearer to where it ends. It is laid out there from the first.
    s.press(".file-line [aria-label=\"Open large\"]");
    let (mut from, mut wide) = (was[0][0], was[1][2]);
    for _ in 0..3 {
        s.frame();
        let (talk, file) = (s.all(".pane")[0], s.all(".pane")[1]);
        let (now, wider) = (s.seen(talk)[0], s.seen(file)[2]);
        assert!(now < from && now > 8.0 && wider > wide, "{now} after {from}, {wider} after {wide}");
        (from, wide) = (now, wider);
    }
    let large = sizes(&mut s);
    let [talk, file] = large[..] else { panic!("{large:?}") };
    let list = s.one(".left");
    assert_eq!((s.rect(list)[2], talk[0], file[0] + file[2]), (0.0, 8.0, 1432.0), "nothing stands at its sides");
    assert!((380.0..420.0).contains(&talk[2]) && file[2] > 1_000.0 && file[1] + file[3] > 890.0, "{large:?}");
    // One goes on talking there, and it stays as large as it is.
    s.press(".field");
    s.say("say One more thing.");
    s.until("the next answer", |s| s.text().contains("One more thing.") && s.window.nova.desk.running().is_empty());
    assert_eq!(sizes(&mut s), large);
    // Where both have no room only the file is there.
    s.window.ui.set_viewport(1000.0, 900.0, 1.0);
    assert_eq!(sizes(&mut s).len(), 1);
    assert_eq!(named(&s), "report.md");
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    assert_eq!(sizes(&mut s), large);
    s.key(Key::Escape, Modifiers::default());
    assert_eq!(sizes(&mut s), was);
}

/// A page has the keyboard for itself, and Escape with it. Not when it fills the window.
#[test]
fn escape_brings_a_large_page_back_too() {
    let (mut s, _) = opened("shop.html", b"Tea", ".file-room .web");
    let escape = nova_pages::Chord { key: 0x1b, ctrl: false, shift: false, alt: false };
    assert!(!crate::pages::ours(escape));
    button(&mut s, "Open large");
    assert!(crate::pages::ours(escape));
    crate::pages::from_page(&mut s.window.nova, escape);
    s.run(100.0);
    assert!(!s.window.nova.large() && !crate::pages::ours(escape));
}

#[test]
fn a_picture_that_lies_beside_a_report_stands_in_it() {
    let (mut s, work) =
        talk("I made [report.md](report.md).", &[("report.md", REPORT.as_bytes()), ("chart.svg", CHART.as_bytes())]);
    s.press(".row-answer a");
    s.until("its picture", |s| !s.all(".file-column .md-img.framed:not(.loading)").is_empty());
    // The link in it opens the next file, beside it as well.
    std::fs::write(work.join("sales.csv"), "month,sold\nOctober,41\n").unwrap();
    // The pane has come to its place.
    s.run(300.0);
    let link = s.all(".file-column p a")[0];
    s.press_with(link, PointerButton::Primary);
    s.until("the table", |s| !s.all(".file-table-head .file-cell").is_empty());
    assert_eq!(s.all(".tool").len(), 2, "both stand there by their names");
}

/// A document often lies in a folder of its own. What it names elsewhere in the project is shown, and nothing else is read.
#[test]
fn a_report_shows_pictures_of_its_project_and_no_others() {
    let says = "# Sums\n\n![a](../maps/a.svg)\n\n![b](../../b.svg)\n\n![c](//far.invalid/share/c.svg)\n";
    let files: [(&str, &[u8]); 3] =
        [("first.md", b"# First"), ("docs/report.md", says.as_bytes()), ("maps/a.svg", CHART.as_bytes())];
    let (mut s, work) = talk("I made [first.md](first.md).", &files);
    std::fs::write(work.join("../b.svg"), CHART).unwrap();
    let thing = s.window.nova.here().unwrap();
    assert!(crate::files::open(&mut s.window.nova, thing, "docs/report.md", false));
    s.until("each is known", |s| {
        s.all(".file-column .md-img").len() == 3 && s.all(".file-column .md-img.loading").is_empty()
    });
    assert_eq!(s.all(".file-column .md-img.framed:not(.loading)").len(), 1, "{}", s.says(".file-column"));
}

#[test]
fn it_shows_again_when_it_is_written_again_and_stays_where_one_was() {
    let many: String = (0..80).map(|i| format!("## Part {i}\n\nWhat was found there, in some words.\n\n")).collect();
    let (mut s, work) = opened("notes.md", many.as_bytes(), ".file-column h2");
    s.run(100.0);
    s.wheel(".file-scroll", 900.0);
    s.run(600.0);
    // What one reads: the first heading in sight, and where it stands.
    let reads = |s: &mut Screen| {
        let scroll = s.one(".file-scroll");
        let top = s.rect(scroll)[1];
        let all = s.all(".file-column h2");
        let first = all.into_iter().find(|it| s.rect(*it)[1] >= top).unwrap();
        (s.window.ui.text_content(first), s.rect(first)[1])
    };
    let was = reads(&mut s);
    assert_ne!(was.0, "Part 0");
    // Also when something new stands above it.
    writes(&work.join("notes.md"), &format!("# Written later\n\nAt the top.\n\n{many}## The end\n"));
    s.until("what was written later", |s| s.says(".file-column").contains("Written later"));
    s.run(200.0);
    let now = reads(&mut s);
    assert!(now.0 == was.0 && (now.1 - was.1).abs() < 1.0, "from {was:?} to {now:?}");
    // And when one was somewhere else in between.
    let it = file(&s);
    s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
    s.run(100.0);
    assert!(s.all(".file-column").is_empty());
    s.window.nova.act(|d| d.go(View::Thing(it)));
    s.run(300.0);
    let back = reads(&mut s);
    assert!(back.0 == was.0 && (back.1 - was.1).abs() < 1.0, "from {was:?} to {back:?}");
}

/// Each was counted as one line high, and a window full of them was made to show one.
#[test]
fn a_file_of_records_as_long_as_a_page_opens_as_quickly_as_one_with_three() {
    let work = |many: usize| {
        let all = ("a record that is long ".repeat(500) + "\n").repeat(many);
        let (mut s, _) = talk("I made [it.log](it.log).", &[("it.log", all.as_bytes())]);
        s.window.ui.take_flush_times();
        s.press(".row-answer a");
        s.until("the file", |s| !s.all(".file-code").is_empty());
        s.run(200.0);
        s.window.ui.take_flush_times()
    };
    let (some, many) = (work(3), work(60));
    assert!(many.laid_out * 4 < some.laid_out * 5, "{some:?}, and then {many:?}");
}

/// 10,000 parts at once took 54 ms, and the first picture waited for all of them.
#[test]
fn a_long_file_is_there_at_once_and_grows_and_one_is_back_where_one_was() {
    let part = |i| format!("## Part {i}\n\nWhat was [found][there] in {i}.\n\n- one\n- two\n\n");
    let many: String = (0..2000).map(part).chain(["[there]: https://found.test/\n".into()]).collect();
    let (mut s, _) = talk("I made [long.md](long.md).", &[("long.md", many.as_bytes())]);
    let (link, parts) = (s.one(".row-answer a"), RefCell::new(vec![0]));
    s.window.ui.click(link);
    s.until("some of it", |s| !s.all(".file-column h2").is_empty());
    let (top, first) = (s.all(".file-column h2")[0], s.all(".file-column h2").len());
    assert!(first <= 64, "the first picture built {first} headings before showing the top");
    assert_eq!(
        s.all(".file-column a[href=\"https://found.test/\"]").len(),
        first,
        "what stands at its end counts at its top"
    );
    s.until("all of it", |s| {
        parts.borrow_mut().push(s.all(".file-column h2").len());
        parts.borrow().last() == Some(&2000)
    });
    let most = parts.borrow().windows(2).map(|it| it[1] - it[0]).max();
    assert!(most < Some(400), "so many in one picture: {:?}", parts.borrow());
    assert_eq!(s.all(".file-column h2")[0], top, "nothing was set twice");
    assert_eq!(s.all(".file-heading").len(), 2000);
    s.window.ui.set_viewport(2200.0, 900.0, 1.0);
    s.run(100.0);
    s.wheel(".file-scroll", 60_000.0);
    s.run(600.0);
    let reads = |s: &mut Screen| {
        let scroll = s.one(".file-scroll");
        let top = s.rect(scroll)[1];
        let first = s.all(".file-column h2").into_iter().find(|it| s.rect(*it)[1] >= top).unwrap();
        (s.window.ui.text_content(first), s.rect(first)[1])
    };
    let was = reads(&mut s);
    let under = |s: &Screen| s.each(".file-heading.on");
    assert!(was.0 != "Part 0" && under(&s).len() == 1, "{was:?} {:?}", under(&s));
    let it = file(&s);
    s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
    s.run(100.0);
    s.window.nova.act(|d| d.go(View::Thing(it)));
    s.until("it again", |s| !s.all(".file-column h2").is_empty());
    s.run(300.0);
    let back = reads(&mut s);
    assert!(back.0 == was.0 && (back.1 - was.1).abs() < 1.0, "from {was:?} to {back:?}");
    assert_eq!(under(&s).len(), 1);
}

/// It came in the second or third picture after the press.
#[test]
fn the_words_of_a_document_stand_in_the_first_picture() {
    let many: String = (0..2000).map(|i| format!("## Part {i}\n\nWhat was found in {i}.\n\n")).collect();
    let (mut s, _) = talk("I made [long.md](long.md).", &[("long.md", many.as_bytes())]);
    let link = s.one(".row-answer a");
    s.window.ui.click(link);
    while s.all(".file-all").is_empty() {
        s.run(1.0);
    }
    assert!(s.says(".file-column").starts_with("Part 0"), "the pane is there without its words");
}

#[test]
fn a_link_leads_to_what_is_not_set_yet() {
    let many: String =
        (0..2000).map(|i| format!("## Part {i}\n\nThe end is in [the last one](#part-1999).\n\n")).collect();
    let (mut s, _) = talk("I made [long.md](long.md).", &[("long.md", many.as_bytes())]);
    let link = s.one(".row-answer a");
    s.window.ui.click(link);
    s.until("some of it", |s| !s.all(".file-column a").is_empty());
    let link = s.all(".file-column a")[0];
    s.window.ui.click(link);
    s.run(600.0);
    let (last, scroll) = (s.all(".file-column h2").pop().unwrap(), s.one(".file-scroll"));
    let (says, last, scroll) = (s.window.ui.text_content(last), s.rect(last), s.rect(scroll));
    assert!(says == "Part 1999" && last[1] < scroll[1] + scroll[3], "{says} at {last:?} in {scroll:?}");
}

#[test]
fn what_it_looks_like_and_its_text_are_one_press_apart() {
    let (mut s, _) = opened("report.md", REPORT.as_bytes(), ".file-column h1");
    button(&mut s, "As text");
    s.until("its text", |s| s.says(".file-code").contains("# The shop in winter"));
    assert!(s.all(".file-column").is_empty());
    button(&mut s, "As it looks");
    s.until("how it looks", |s| !s.all(".file-column h1").is_empty());
    assert!(s.all(".file-code").is_empty());
}

#[test]
fn code_has_its_lines_and_its_colours() {
    let code = "// Tea.\nfn main() {\n    let sold = \"41\";\n}\n";
    let (mut s, _) = opened("tea.rs", code.as_bytes(), ".file-code");
    assert_eq!(s.window.ui.attr(s.one(".file-icon"), "title").and_then(|it| it.text()).as_deref(), Some("Text"));
    assert!(s.all("[aria-label=\"As text\"]").is_empty(), "it is one already");
    assert_eq!(s.all(".file-code").len(), 4);
    s.until("its colours", |s| {
        !s.all(".file-code .tk-keyword").is_empty() && !s.all(".file-code .tk-string").is_empty()
    });
    s.run(48.0);
}

#[test]
fn a_block_of_code_has_its_copy_button_in_its_own_corner() {
    let (mut s, _) = opened("report.md", REPORT.as_bytes(), ".file-column .code");
    s.run(100.0);
    let (block, copy) = (s.one(".file-column .code"), s.one(".file-column .code button"));
    let ([x, y, w, _], [cx, cy, cw, ch]) = (s.rect(block), s.rect(copy));
    assert!(cx > x + w / 2.0 && cx + cw <= x + w && cy >= y && cy + ch < y + 40.0, "{:?} in {:?}", [cx, cy], [x, y, w]);
}

#[test]
fn a_table_has_its_head_and_only_the_rows_one_sees() {
    let rows: String = (0..5_000).map(|i| format!("Tea {i},{}\n", i * 3)).collect();
    let (s, _) = opened("sales.csv", format!("name,sold\n{rows}").as_bytes(), ".file-rows .file-cell");
    assert_eq!(s.window.ui.attr(s.one(".file-icon"), "title").and_then(|it| it.text()).as_deref(), Some("Table"));
    assert_eq!(s.says(".file-table-head"), "namesold");
    assert!(s.all(".file-rows .file-cells").len() < 200, "{} rows are drawn", s.all(".file-rows .file-cells").len());
    let last = s.all(".file-rows .file-cell.number")[0];
    assert_eq!(s.window.ui.text_content(last), "0", "numbers stand at the right");
}

/// All of it, also what is not drawn, and as it looks.
#[test]
fn all_words_of_a_file_are_copied_as_they_look() {
    let rows: String = (0..5_000).map(|i| format!("Tea {i},{}\n", i * 3)).collect();
    let code = "// Tea.\nfn main() {\n    let sold = \"41\";\n}\n";
    let report = "# Tea\n\nIt sells **well**.\n\n| Name | Sold |\n|---|---|\n| Green | 3 |\n";
    for (name, bytes, there, reads) in [
        ("tea.rs", code.to_owned(), ".file-code", code.trim_end().to_owned()),
        (
            "sales.csv",
            format!("name,sold\n{rows}"),
            ".file-rows .file-cell",
            format!("name,sold\n{rows}").trim_end().replace(',', "\t"),
        ),
        ("report.md", report.to_owned(), ".file-column h1", "Tea\n\nIt sells well.\n\nName\tSold\nGreen\t3".to_owned()),
    ] {
        let (mut s, _) = opened(name, bytes.as_bytes(), there);
        s.run(100.0);
        let (x, y) = s.middle(s.all(there)[0]);
        s.press_at(x, y, PointerButton::Primary);
        assert!(s.copies_all() == reads, "{name}");
    }
}

/// A picture of a whole screen took 22 ms to come, most of it reading, and a person sees that the pane is empty until then.
#[test]
fn a_picture_is_there_at_once_as_its_card_has_it_and_then_as_it_is() {
    let mut photo = vec![];
    stencil_image::encode_png(1600, 1000, &vec![Rgba8([200, 100, 0, 255]); 1_600_000], &mut photo).unwrap();
    let (mut s, _) = talk("I made [photo.png](photo.png).", &[("photo.png", &photo)]);
    s.until("its small picture", |s| !s.all(".made-shot").is_empty());
    let card = s.one(".made-go");
    s.window.ui.click(card);
    s.until("its pane", |s| !s.all(".file-all").is_empty());
    assert_eq!(s.says(".file-size"), "1600 by 1000", "as large as it is, though the card has fewer dots");
    let whole = |it: &Got| matches!(it, Got::Picture(Seen { is: Drawn::Dots(it), .. }) if it.width == 1600);
    s.until("all of it", |s| s.window.nova.see::<Files>().open.values().any(|it| it.got.as_ref().is_some_and(whole)));
    assert_eq!(s.says(".file-size"), "1600 by 1000");
}

fn read_files(s: &Screen) -> usize {
    s.window.nova.see::<Files>().open.values().filter(|it| it.got.is_some()).count()
}

#[test]
fn a_closed_file_takes_no_memory() {
    let mut photo = vec![];
    stencil_image::encode_png(1600, 1000, &vec![Rgba8([200, 100, 0, 255]); 1_600_000], &mut photo).unwrap();
    let (mut s, _) = opened("photo.png", &photo, ".file-size");
    let whole = |it: &Got| matches!(it, Got::Picture(Seen { is: Drawn::Dots(it), .. }) if it.width == 1600);
    let all = |s: &Screen| s.window.nova.see::<Files>().open.values().any(|it| it.got.as_ref().is_some_and(whole));
    s.until("all of it", |s| all(s));
    s.press(".tool .cross");
    s.run(400.0);
    assert_eq!((s.all(".pane").len(), read_files(&s)), (1, 0), "what was in it stays in memory");
    s.press(".row-answer a");
    s.until("all of it again", |s| all(s));
}

/// Who goes to and fro between tabs sees it at once. After a while nobody comes back to it.
#[test]
fn a_picture_in_a_tab_that_nobody_sees_goes_after_a_while() {
    let mut photo = vec![];
    stencil_image::encode_png(1600, 1000, &vec![Rgba8([200, 100, 0, 255]); 1_600_000], &mut photo).unwrap();
    let (mut s, _) = opened("photo.png", &photo, ".file-size");
    let whole = |it: &Got| matches!(it, Got::Picture(Seen { is: Drawn::Dots(it), .. }) if it.width == 1600);
    let all = |s: &Screen| s.window.nova.see::<Files>().open.values().any(|it| it.got.as_ref().is_some_and(whole));
    s.until("all of it", |s| all(s));
    s.jump(STAYS + 1.0);
    assert!(all(&s), "one sees it");
    let tab = s.window.nova.desk.tab().unwrap().id;
    s.press("#new-tab");
    s.run(400.0);
    s.jump(STAYS - 1.0);
    assert!(all(&s), "somebody may come back");
    s.jump(2.0);
    assert!(!all(&s));
    let weighs = |it: &super::Open| if let Some(Got::Picture(it)) = &it.got { it.weighs_here() } else { 0 };
    let left: Vec<_> = s.window.nova.see::<Files>().open.values().map(weighs).collect();
    assert_eq!(left, [96 * 60 * 4], "a tiny one stays in its place");
    s.window.nova.act(|d| d.go_tab(tab));
    s.frame();
    let stage = s.one(".file-stage");
    assert!(
        s.window.ui.painted::<super::Stage>(stage).is_some_and(|it| it.is_tiny),
        "it is there in the first picture"
    );
    assert_eq!(s.says(".file-size"), "1600 by 1000");
    s.until("all of it again", |s| all(s) && s.says(".file-size") == "1600 by 1000");
}

/// They stayed until they weighed 64 MB together. Then all of them went, the one too from which one had just come.
#[test]
fn of_the_pictures_in_tabs_that_nobody_sees_the_last_ones_stay() {
    let mut photo = vec![];
    stencil_image::encode_png(2400, 1500, &vec![Rgba8([200, 100, 0, 255]); 3_600_000], &mut photo).unwrap();
    let names = ["a.png", "b.png", "c.png", "d.png"];
    let (mut s, _) = talk("I made all four, [the first](a.png) too.", &names.map(|it| (it, &photo[..])));
    let from = s.window.nova.here().unwrap();
    let whole = |s: &Screen, name: &str| {
        let nova = &s.window.nova;
        let is = |it: &Got| matches!(it, Got::Picture(Seen { is: Drawn::Dots(it), .. }) if it.width == 2400);
        nova.see::<Files>().open.iter().any(|(thing, it)| {
            super::path(nova, *thing).is_some_and(|at| at.ends_with(name)) && it.got.as_ref().is_some_and(is)
        })
    };
    for name in names {
        assert!(super::open(&mut s.window.nova, from, name, true), "{name} opens");
        s.until("all of it", |s| whole(s, name));
        s.run(1_000.0);
    }
    assert_eq!(names.map(|it| whole(&s, it)), [false, true, true, true], "14 MB each, and the last one is in sight");
}

/// A press on a card has its picture at once, so that stays for as long as the card stands there.
#[test]
fn a_small_picture_stays_with_its_card_and_goes_a_while_after_it() {
    let mut photo = vec![];
    stencil_image::encode_png(1600, 1000, &vec![Rgba8([200, 100, 0, 255]); 1_600_000], &mut photo).unwrap();
    let (mut s, _) = talk("I made [photo.png](photo.png).", &[("photo.png", &photo)]);
    s.until("its small picture", |s| wide(s).is_some() && !s.all(".made-shot").is_empty());
    s.jump(STAYS + 1.0);
    assert!(wide(&s).is_some(), "its card stands there");
    s.press("#new-tab");
    s.run(400.0);
    assert!(wide(&s).is_some(), "somebody may come back");
    s.jump(STAYS + 1.0);
    assert_eq!(wide(&s), None);
    s.press_with(s.all(".tab")[0], PointerButton::Primary);
    s.until("it was read again", |s| wide(s).is_some() && !s.all(".made-shot").is_empty());
}

/// A whole tab that was closed comes back as it was, also what stood beside its talk.
#[test]
fn a_file_whose_tab_was_closed_comes_back_as_one_left_it() {
    let (mut s, _) = opened("report.md", REPORT.as_bytes(), ".file-column h1");
    button(&mut s, "As text");
    s.until("its text", |s| !s.all("[aria-label=\"As it looks\"]").is_empty() && read_files(s) == 1);
    let thing = file(&s);
    let tab = s.window.nova.desk.tab().unwrap().id;
    s.window.nova.act(|d| d.close_tab(tab));
    s.run(400.0);
    assert_eq!(read_files(&s), 0, "what was in it stays in memory");
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.until("its text again", |s| !s.all("[aria-label=\"As it looks\"]").is_empty() && read_files(s) == 1);
}

#[test]
fn a_picture_that_is_drawn_again_leaves_nothing_on_the_graphics_card() {
    let dots = |n: u8| {
        let mut out = vec![];
        stencil_image::encode_png(
            64 + u32::from(n),
            64,
            &vec![Rgba8([n, 100, 0, 255]); (64 + usize::from(n)) * 64],
            &mut out,
        )
        .unwrap();
        out
    };
    let (mut s, work) = opened("photo.png", &dots(0), ".file-size");
    s.until("all of it", |s| s.window.nova.see::<Files>().open.values().any(|it| it.round == 1));
    s.run(50.0);
    let stage = s.one(".file-stage");
    let key = |s: &Screen| s.window.ui.painted::<super::picture::Stage>(stage).unwrap().key.unwrap();
    for n in 1..4 {
        let was = key(&s);
        std::fs::write(work.join("photo.png"), dots(n)).unwrap();
        let says = format!("{} by 64", 64 + n);
        s.until("the new one", |s| s.says(".file-size") == says);
        assert_ne!(key(&s), was);
        assert!(!s.window.ui.release_image_for(stage, was), "the one before it is still there");
    }
}

/// Eighty of them were kept, whatever they weigh.
#[test]
fn small_pictures_are_kept_by_their_weight() {
    let mut s = Screen::new();
    let one = || {
        let pixels = vec![stencil_ui::color::PremulRgba8([9, 9, 9, 255]); 1_408 * 896];
        Got::Picture(Seen::dots(stencil_image::PremulBitmap { width: 1_408, height: 896, pixels }))
    };
    for n in 0..20 {
        super::card::came(&mut s.window.nova, format!("large-{n}"), Some(one()));
    }
    let mine = s.window.nova.see::<Files>();
    let weigh: usize = mine.small.values().map(Got::weighs).sum();
    println!("{} pictures, {} MB", mine.small.len(), weigh >> 20);
    assert!(weigh <= 24 << 20 && mine.small.contains_key("large-19"), "{weigh}");
}

#[test]
fn a_picture_is_whole_at_first_and_comes_nearer_under_the_wheel() {
    let (mut s, _) = opened("chart.svg", CHART.as_bytes(), ".file-picture .file-stage");
    assert_eq!(s.window.ui.attr(s.one(".file-icon"), "title").and_then(|it| it.text()).as_deref(), Some("Picture"));
    let near = |s: &Screen| s.window.ui.painted::<super::picture::Stage>(s.one(".file-stage")).unwrap().near;
    assert_eq!(near(&s), 1.0);
    s.wheel(".file-stage", -200.0);
    assert!(near(&s) > 1.5, "{}", near(&s));
    // A double press goes back to the whole of it.
    let stage = s.one(".file-stage");
    let (x, y) = s.middle(stage);
    crate::panes::tests::twice(&mut s, (x, y));
    assert_eq!(near(&s), 1.0);
}

#[test]
fn a_model_stands_on_a_grid_that_can_be_switched_off() {
    let (mut s, _) = opened("cube.obj", CUBE.as_bytes(), ".file-solid .file-tools");
    assert_eq!(s.window.ui.attr(s.one(".file-icon"), "title").and_then(|it| it.text()).as_deref(), Some("3D"));
    let on = |s: &Screen| s.window.ui.has_class(s.one(".file-tools button:first-child"), "on");
    assert!(on(&s));
    s.press(".file-tools button:first-child");
    s.run(48.0);
    assert!(!on(&s));
    let thing = file(&s);
    assert!(
        matches!(&s.window.nova.see::<Files>().open[&thing].got, Some(Got::Solid(it)) if it.mesh.parts.len() == 1),
        "its own parts stay as they are"
    );
}

/// The pictures of a window are BGRA on a Mac, and the crate that draws models knows RGBA alone.
#[test]
fn a_red_and_a_blue_model_keep_their_colours() {
    // Red at the left, blue at the right, and seen from both sides.
    let square = |x: i32, colour: &str| {
        let at = |x, y| format!("v {x} {y} 0 {colour}\n");
        [at(x, 0), at(x + 1, 0), at(x + 1, 1), at(x, 1)].concat()
    };
    let faces = "f 1 2 3 4\nf 4 3 2 1\nf 5 6 7 8\nf 8 7 6 5\n";
    let flag = square(-2, "1 0 0") + &square(1, "0 0 1") + faces;
    let (mut s, _) = opened("flag.obj", flag.as_bytes(), ".file-solid .file-tools");
    s.window.ui.set_viewport(1100.0, 800.0, 2.0);
    s.run(400.0);
    let place = s.rect(s.one(".file-stage"));
    let wide = (place[2] * 2.0) as usize;
    let dots = crate::tests::dots(&s.image(), place);
    // How many dots of a colour there are, and how far from the left they lie.
    let all = |is: fn([u8; 4]) -> bool| {
        let at: Vec<usize> = (0..dots.len()).filter(|n| is(dots[*n].0)).map(|n| n % wide).collect();
        (at.len(), at.iter().sum::<usize>() / at.len().max(1))
    };
    let red = all(|[r, g, b, _]| r > 90 && r / 2 > g.max(b));
    let blue = all(|[r, g, b, _]| b > 90 && b / 2 > r.max(g));
    s.shot("solid-red-and-blue");
    assert!(red.0 > 2000 && blue.0 > 2000 && red.1 + 100 < blue.1, "red {red:?}, blue {blue:?}");
}

#[test]
fn a_broken_model_says_so_and_its_folder_can_be_opened() {
    let (mut s, work) = opened("cube.glb", b"no model at all", ".file-not");
    assert!(s.says(".file-not").contains("3D"), "{}", s.says(".file-not"));
    s.press(".file-not .page-way");
    s.run(32.0);
    assert_eq!(s.window.nova.went, [went("show", &work.join("cube.glb"))]);
}

/// Blender's own file with the small picture that Blender keeps in it.
fn blend(side: u32) -> Vec<u8> {
    let mut it = b"BLENDER-v300REND".to_vec();
    it.extend(4u32.to_le_bytes());
    it.extend([0; 16]);
    it.extend([7; 4]);
    it.extend(b"TEST");
    it.extend((8 + side * side * 4).to_le_bytes());
    it.extend([0; 16]);
    it.extend([side.to_le_bytes(), side.to_le_bytes()].concat());
    it.extend([90, 160, 220, 255].repeat((side * side) as usize));
    it
}

/// As Blender 5 saves it (zstd), with nothing made smaller.
fn packed(bytes: &[u8]) -> Vec<u8> {
    let size = bytes.len() as u32;
    [&[0x28, 0xb5, 0x2f, 0xfd, 0xa0], &size.to_le_bytes()[..], &(size << 3 | 1).to_le_bytes()[..3], bytes].concat()
}

#[test]
fn without_blender_its_file_shows_the_picture_in_it_and_what_is_missing() {
    let path = tempfile::tempdir().unwrap();
    let file = path.path().join("room.blend");
    let read = |bytes: &[u8]| {
        std::fs::write(&file, bytes).unwrap();
        super::read::of_blender(&file, None, path.path())
    };
    let all = blend(16);
    for file in [&all, &[packed(&all[..500]), packed(&all[500..])].concat()] {
        assert!(matches!(read(file), Ok(Got::Picture(it)) if it.size.w == 16.0 && it.says == Some(super::NO_BLENDER)));
    }
    assert!(matches!(read(b"BLENDER-v300ENDB"), Err(why) if why == super::NO_BLENDER));
}

/// It is told where to write by the same name as the real one, and is there from one moment to the next.
#[cfg(unix)]
fn fake_blender(place: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let (it, half, made) = (place.join("blender"), place.join("half"), place.join("cube.glb"));
    std::fs::write(&made, glb()).unwrap();
    std::fs::write(
        &half,
        format!(
            "#!/bin/sh\necho \"$@\" >> '{}'\ncp '{}' \"$NOVA_GLB\"\n",
            place.join("runs").display(),
            made.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&half, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::rename(&half, &it).unwrap();
    it
}

#[cfg(unix)]
#[test]
fn a_file_of_blender_says_how_to_get_it_and_turns_as_soon_as_it_is_there() {
    let place = tempfile::tempdir().unwrap();
    let mut s = Screen::new();
    s.window.nova.my::<Files>().blender.0 = vec![place.path().join("blender")];
    let (mut s, _) = talk_in(s, "I made [room.blend](room.blend).", &[("room.blend", &blend(16))]);
    s.until("the card", |s| s.says(".made-kind") == "Needs Blender, free at blender.org");
    s.press(".made-go");
    s.until("what is missing", |s| s.says(".file-size span") == super::NO_BLENDER);
    s.run(300.0);
    s.press(".file-size .page-way");
    s.run(300.0);
    let gets = |s: &Screen| {
        s.window.nova.desk.things().any(|it| matches!(&it.kind, Kind::Page { url, .. } if url == super::GET_BLENDER))
    };
    assert!(gets(&s) && s.all(".pane").len() == 2, "its page is beside the talk too");
    s.press(".made-go");
    s.until("the file again", |s| !s.all(".file-size").is_empty());
    fake_blender(place.path());
    s.until("the model", |s| !s.all(".file-solid .file-tools").is_empty());
}

/// A real one needs seconds. It waits for this file.
#[cfg(unix)]
fn slow_blender(place: &Path) -> (PathBuf, PathBuf) {
    let (it, go) = (fake_blender(place), place.join("go"));
    let script = std::fs::read_to_string(&it).unwrap();
    std::fs::write(&it, script.replace("\ncp", &format!("\nuntil [ -e '{}' ]; do sleep 0.05; done\ncp", go.display())))
        .unwrap();
    (it, go)
}

#[cfg(unix)]
#[test]
fn while_blender_works_one_sees_the_picture_in_its_file_and_reads_why() {
    let place = tempfile::tempdir().unwrap();
    let (blender, go) = slow_blender(place.path());
    let mut s = Screen::new();
    s.window.nova.my::<Files>().blender.0 = vec![blender];
    let (mut s, _) = talk_in(s, "I made [room.blend](room.blend).", &[("room.blend", &blend(16))]);
    s.press(".made-go");
    s.until("what it waits for", |s| s.says(".file-size span") == super::AT_IT);
    assert!(s.all(".file-size .page-way").is_empty(), "Blender is there, nobody has to get it");
    s.until("on the card too", |s| wide(s) == Some(16.0));
    std::fs::write(go, "").unwrap();
    s.until("the model", |s| !s.all(".file-solid .file-tools").is_empty());
    s.until("the model on the card", |s| wide(s) == Some(264.0));
}

#[cfg(unix)]
#[test]
fn blender_makes_its_file_into_one_that_turns_and_does_it_once() {
    let place = tempfile::tempdir().unwrap();
    let ((fake, go), file) = (slow_blender(place.path()), place.path().join("room.blend"));
    let data = place.path().join("data");
    let read = || {
        let got = super::read::of_blender(&file, Some(&fake), &data);
        assert!(matches!(&got, Ok(Got::Solid(it)) if it.mesh.positions.len() == 3), "{:?}", got.err());
    };
    let runs = || std::fs::read_to_string(place.path().join("runs")).unwrap();
    std::fs::write(&file, blend(4)).unwrap();
    std::thread::scope(|all| {
        // Two windows look at it.
        all.spawn(read);
        all.spawn(read);
        std::thread::sleep(std::time::Duration::from_millis(400));
        std::fs::write(&go, "").unwrap();
    });
    read();
    assert_eq!(runs().lines().count(), 1, "{}", runs());
    let how = ["--background", "--disable-autoexec", "export_cameras=True"];
    assert!(how.iter().all(|it| runs().contains(it)), "{}", runs());
    // The agent goes on with it. What was made of the state before does not stay for good.
    std::fs::write(&file, blend(8)).unwrap();
    read();
    assert_eq!(runs().lines().count(), 2, "{}", runs());
    let kept = |at: &Path| std::fs::read_dir(at).unwrap().map(|it| it.unwrap().path()).collect::<Vec<_>>();
    let folders = kept(&data.join("previews"));
    assert_eq!((folders.len(), kept(&folders[0]).len()), (1, 1), "{folders:?}");
}

/// The smallest of these files: one triangle.
#[cfg(unix)]
fn glb() -> Vec<u8> {
    let json = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}],"bufferViews":[{"buffer":0,"byteLength":36}],"buffers":[{"byteLength":36}]}"#;
    glb_of(json, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])
}

fn glb_of(json: &str, points: &[f32]) -> Vec<u8> {
    let mut json = json.as_bytes().to_vec();
    json.resize(json.len().next_multiple_of(4), b' ');
    let points: Vec<u8> = points.iter().flat_map(|it| it.to_le_bytes()).collect();
    let mut it = b"glTF".to_vec();
    it.extend(2u32.to_le_bytes());
    it.extend((12 + 8 + json.len() + 8 + points.len()).to_le_bytes()[..4].iter());
    for (kind, bytes) in [(b"JSON", &json), (b"BIN\0", &points)] {
        it.extend((bytes.len() as u32).to_le_bytes());
        it.extend(kind);
        it.extend(bytes);
    }
    it
}

#[test]
fn its_menu_has_what_one_does_with_a_file() {
    let (mut s, work) = opened("report.md", REPORT.as_bytes(), ".file-column h1");
    let more = s.all("[aria-label=More]").pop().unwrap();
    s.press_with(more, PointerButton::Primary);
    s.run(200.0);
    assert!(!s.says(".pop").contains("address") && !s.says(".pop").contains("browser"), "{}", s.says(".pop"));
    s.choose("Open in its own program");
    s.run(32.0);
    assert_eq!(s.window.nova.went, [went("open", &work.join("report.md"))]);
}

/// Not a check of looks: it leaves pictures for somebody to look at.
/// `NOVA_PICTURES=<folder> cargo nextest run --run-ignored only files::tests::pictures`, with `NOVA_FILES=<folder>` for files
/// of one's own instead of these.
#[test]
#[ignore = "for looking at"]
fn pictures() {
    let folder = PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let mut own: Vec<(String, Vec<u8>)> = vec![];
    for file in std::env::var_os("NOVA_FILES").map(std::fs::read_dir).into_iter().flatten().flatten().flatten() {
        own.push((file.file_name().to_string_lossy().into_owned(), std::fs::read(file.path()).unwrap_or_default()));
    }
    own.sort();
    let mut files: Vec<(&str, &[u8])> = own.iter().map(|it| (&*it.0, &*it.1)).collect();
    let ours: [(&str, &[u8]); 5] = [
        ("chart.svg", CHART.as_bytes()),
        ("cube.obj", CUBE.as_bytes()),
        ("report.md", REPORT.as_bytes()),
        ("sales.csv", b"month,tea,cups\nOctober,41,3\nNovember,58,1\nDecember,97,12\n"),
        ("tea.rs", include_bytes!("rows.rs")),
    ];
    files.extend(ours.into_iter().filter(|it| !own.iter().any(|own| own.0 == it.0)));
    let all: Vec<_> = files.iter().map(|it| format!("[{0}]({0})", it.0)).collect();
    let (mut s, _) = talk(&format!("All of it is ready: {}.", all.join(", ")), &files);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.until("all small pictures", |s| s.all(".made-small > *").len() == s.all(".made-one").len());
    s.run(1_200.0);
    s.picture(&folder.join("card.png"));
    for (name, _) in &files {
        // What it knows of letters is of one window.
        let (mut s, _) = talk(
            &format!(
                "The report is ready. I put it into [{name}]({name}), with the numbers of the last three months.\\n\\n```rust\\n// Tea and a cup.\\nlet all = 97;\\n```"
            ),
            &files,
        );
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.press(".row-answer a");
        s.until("the file", |s| !s.all(".file-room > *").is_empty());
        s.until("its small picture", |s| s.all(".made-small > *").len() == s.all(".made-one").len());
        s.run(1_200.0);
        s.picture(&folder.join(format!("{name}.png")));
        if name.ends_with(".blend") && s.window.nova.see::<Files>().blender.find().is_some() {
            s.until("the model that Blender makes", |s| !s.all(".file-solid .file-tools").is_empty());
            s.until("the model on the card", |s| wide(s) == Some(264.0));
            s.run(1_200.0);
            s.picture(&folder.join(format!("{name}-turns.png")));
        }
        if name.ends_with(".md") {
            s.wheel(".file-scroll", 1_100.0);
            s.run(600.0);
            s.picture(&folder.join(format!("{name}-further.png")));
            // Alone and wide its headings stand at the side.
            button(&mut s, "Open large");
            s.run(400.0);
            s.picture(&folder.join(format!("{name}-large.png")));
            button(&mut s, "Back to its place");
            s.window.ui.set_viewport(1920.0, 1080.0, 2.0);
            s.press(".shuts");
            s.run(400.0);
            s.picture(&folder.join("talk-in-a-full-screen.png"));
        }
    }
}

/// The cross lay on the end of the name of the tab in front, and the file stopped in the middle of a line.
#[test]
fn in_a_narrow_side_the_tab_in_front_has_its_whole_name_and_the_file_fades_at_its_end() {
    let (mut s, _) = talk(
        "The report is in [report.md](report.md), and the shop runs at [localhost:3000](http://localhost:3000).",
        &[("report.md", REPORT.as_bytes())],
    );
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.press(".side-turns");
    s.press("#new-terminal");
    s.run(400.0);
    for at in [1, 0] {
        let link = s.all(".row-answer a")[at];
        s.press_with(link, PointerButton::Primary);
        s.run(400.0);
    }
    s.window.ui.set_viewport(1000.0, 700.0, 1.0);
    s.run(400.0);
    assert_eq!(s.all(".tool").len(), 3, "{:?}", s.each(".tool"));
    assert_eq!(s.says(".tool.on"), "report.md");
    let ([x, _, w, _], cross) = (s.rect(s.one(".tool.on .fades")), s.rect(s.one(".tool.on .cross")));
    let name = s.one(".tool.on .fades");
    assert!(
        x + w <= cross[0] && s.window.ui.max_scroll(name).x < 1.0,
        "it ends at {}, the cross begins at {}",
        x + w,
        cross[0]
    );
    assert!(s.window.ui.has_class(s.one(".file-scroll"), "soft-end"));
}

/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact files::tests::pictures_of_the_side`
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_side() {
    let mut takes = crate::talk::tests::takes();
    let says = "The report is in [report.md](report.md), and the shop runs at [localhost:3000](http://localhost:3000).";
    let (mut s, _) = talk(says, &[("report.md", REPORT.as_bytes())]);
    let wide = |s: &mut Screen, w: f32| {
        s.window.ui.set_viewport(w, 900.0, 2.0);
        s.run(400.0);
    };
    wide(&mut s, 1440.0);
    takes(&mut s, "side-empty-1440");
    s.press(".side-turns");
    takes(&mut s, "side-new-1440");
    s.press("#new-terminal");
    s.run(400.0);
    for at in 0..2 {
        let link = s.all(".row-answer a")[at];
        s.press_with(link, PointerButton::Primary);
        s.run(400.0);
    }
    assert_eq!(s.all(".tool").len(), 3);
    s.press("[id^=\"adds-\"]");
    takes(&mut s, "side-new-with-one-1440");
    s.press(".tool.on .cross");
    std::thread::sleep(Duration::from_millis(500));
    for (at, name) in ["terminal", "report", "localhost"].into_iter().enumerate() {
        for w in [1440.0, 1000.0, 860.0] {
            wide(&mut s, w);
            let tool = s.all(".tool-name")[at];
            s.press_with(tool, PointerButton::Primary);
            takes(&mut s, &format!("side-{name}-{w}"));
        }
    }
    for w in [1440.0, 1000.0, 860.0] {
        wide(&mut s, w);
        // Below 900 the talk is in front already, because one was in it.
        if w > 900.0 {
            s.press(".side-turns");
        }
        takes(&mut s, &format!("side-hidden-{w}"));
        s.press(".side-turns");
        s.run(300.0);
    }
    // Another session beside it in the row on top, with a side of its own.
    wide(&mut s, 1440.0);
    s.press("#new-tab");
    s.say("say The docs are at [localhost:4000](http://localhost:4000).");
    s.until("its answer", |s| s.all(".row-answer a").len() == 1 && s.window.nova.desk.running().is_empty());
    s.press(".row-answer a");
    takes(&mut s, "side-of-another-1440");
}

/// The owner, 26 December: with Cmd, or Ctrl on Windows, and with the middle button it opens in a tab behind this one.
#[test]
fn with_cmd_or_the_middle_button_it_opens_in_a_tab_behind_and_with_shift_in_front() {
    use stencil_ui::{InputEvent, Pointer};
    fn with(s: &mut Screen, what: &str, button: PointerButton, mods: Modifiers) {
        let ((x, y), pointer) = (s.middle(s.one(what)), Pointer::default());
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        s.run(300.0);
    }
    let (plain, cmd) = (Modifiers::default(), Modifiers { primary: true, ..Modifiers::default() });
    let shift = Modifiers { shift: true, ..cmd };
    let (first, middle) = (PointerButton::Primary, PointerButton::Auxiliary);
    let says = "I read `hours.md`, `pay.md` and [the prices](prices.csv).";
    let (mut s, _) = talk(says, &[("hours.md", b"# Hours\n"), ("pay.md", b"# Pay\n"), ("prices.csv", b"tea,2\n")]);
    let stands =
        |s: &Screen| (s.window.nova.desk.tabs().len(), s.window.nova.desk.tab().map(|it| (it.id, it.panes().len())));
    let (tabs, here) = stands(&s);
    let (hours, pay, prices) = (".answer [data-go='hours.md']", ".answer [data-go='pay.md']", ".answer a.link-to");
    // Releasing over a different file is not a press on either of them.
    let pointer = Pointer::default();
    let (x, y) = s.middle(s.one(hours));
    s.does(InputEvent::PointerDown { x, y, button: middle, clicks: 1, pointer, mods: plain });
    let (x, y) = s.middle(s.one(pay));
    s.does(InputEvent::PointerMove { x, y, pointer, mods: plain });
    s.does(InputEvent::PointerUp { x, y, button: middle, pointer, mods: plain });
    s.run(300.0);
    assert_eq!(stands(&s), (tabs, here));
    for _ in 0..2 {
        with(&mut s, hours, first, cmd);
        assert_eq!(stands(&s), (tabs + 1, here), "behind, and the same file only once");
    }
    with(&mut s, pay, middle, plain);
    assert_eq!(stands(&s), (tabs + 2, here), "the middle button");
    // The middle button does nothing where nothing opens.
    let text = "say this stays";
    s.press(".pane.on .field");
    s.types(text);
    with(&mut s, ".pane.on .send", middle, plain);
    assert!(s.window.nova.desk.running().is_empty(), "it sends nothing");
    with(&mut s, prices, first, plain);
    assert_eq!(
        (stands(&s).0, s.window.nova.desk.tab().unwrap().panes().len()),
        (tabs + 2, 2),
        "a plain press opens it beside"
    );
    with(&mut s, hours, first, shift);
    assert_eq!((stands(&s).0, stands(&s).1 == here), (tabs + 2, false), "with Shift one is there");
}

#[test]
fn a_link_in_a_note_leads_to_a_settled_session() {
    let (mut s, work) = talk("I made [note.md](note.md).", &[("note.md", b"# Later")]);
    let from = s.window.nova.here().unwrap();
    s.press("#new-tab");
    let (till, _) = crate::float::tidied_tests::settled_one(&mut s);
    let note = format!("# Later\n\nSee nova://{}\n", nova_model::tools::short(till.0));
    std::fs::write(work.join("note.md"), note).unwrap();
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(from)));
    s.run(300.0);
    s.press(".row-answer a");
    let link = ".file-column :is([href^='nova:'], [data-href^='nova:'], [data-go^='nova:'])";
    s.until("the note", |s| !s.all(link).is_empty());
    s.run(300.0);
    let link = s.one(link);
    crate::float::tidied_tests::leads(&mut s, link, till, "the note");
}
