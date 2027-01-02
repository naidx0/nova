//! The pane in the whole window, with the real engine, a real repository and an agent that really writes files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use nova_desk::View;
use nova_model::ThingId;
use nova_model::changes::{DoChanges, GoesOut, Kept, Span};
use serde_json::json;
use stencil_ui::color::Rgba8;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton};

use super::rows::Row;
use super::{Asking, Changes, Pane, page_id};
use crate::nova::box_id;
use crate::tests::{Screen, asked};

const NONE: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };

fn git(folder: &Path, args: &[&str]) -> String {
    let said = Command::new("git").args(args).current_dir(folder).output().unwrap();
    assert!(said.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&said.stderr));
    String::from_utf8_lossy(&said.stdout).into_owned()
}

/// A small shop with one commit.
pub fn shop(room: &Path) -> PathBuf {
    let work = room.join("shop");
    fs::create_dir_all(work.join("src")).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["config", "user.name", "Kim"]);
    git(&work, &["config", "user.email", "kim@example.com"]);
    git(&work, &["config", "core.autocrlf", "false"]);
    let mut pay = String::from("import { charge } from './bank'\n\n");
    for name in ["count", "open", "add", "take"] {
        pay += &format!("export function {name}(cart) {{\n  // Nothing special here.\n  return cart.{name}()\n}}\n\n");
    }
    pay += "export async function pay(cart) {\n  const done = await charge(cart.total)\n  return done.receipt\n}\n";
    fs::write(work.join("src/pay.ts"), pay).unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "First"]);
    work
}

const JOB: &str = "say Each payment now carries an id of its own. The bank knows it again, so a second press charges nothing.\n\
    edit src/pay.ts charge(cart.total) => charge(cart.total, { id: cart.payment })\n\
    edit src/pay.ts return cart.count() => return cart.count() ?? 0\n\
    say The id is made once, when the cart is opened, and stays with it.\n\
    edit src/payment.ts // One id for one cart, however often somebody presses.\\nexport function paymentId(cart) {\\n  cart.payment ??= crypto.randomUUID()\\n  return cart.payment\\n}\\n\n\
    quiet made.log 3 tests passed\\n\n\
    say Done. An impatient person pays once.";

/// A window with a thread in the shop, whose agent has done its job.
fn begin(before: impl FnOnce(&Path)) -> (Screen, ThingId, PathBuf) {
    begin_on(Screen::new(), before)
}

fn begin_on(s: Screen, before: impl FnOnce(&Path)) -> (Screen, ThingId, PathBuf) {
    begin_with(s, before, JOB, "Done. An impatient")
}

fn begin_with(mut s: Screen, before: impl FnOnce(&Path), job: &str, ends: &str) -> (Screen, ThingId, PathBuf) {
    let work = shop(s.folder());
    before(&work);
    let folder = work.to_string_lossy().into_owned();
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(folder));
        d.choose_project(thing, project);
    });
    s.run(48.0);
    asks(&mut s, thing, job, ends);
    (s, thing, work)
}

fn asks(s: &mut Screen, thing: ThingId, job: &str, ends: &str) {
    s.say(job);
    s.until("it works, or did", |s| s.window.nova.desk.running().contains(&thing) || !s.all(".row-answer").is_empty());
    // A large one takes its time.
    let from = std::time::Instant::now();
    while s.window.nova.desk.running().contains(&thing) && from.elapsed().as_secs() < 120 {
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.until("the end of the job", |s| {
        s.all(".row-answer").iter().any(|it| s.window.ui.text_content(*it).contains(ends))
            && !s.window.nova.desk.running().contains(&thing)
    });
    // The talk glides to its end.
    s.run(400.0);
}

fn pane(s: &Screen, thing: ThingId) -> &Pane {
    &s.window.nova.see::<Changes>().panes[&thing]
}

fn quiet(s: &Screen, thing: ThingId) -> bool {
    let nova = &s.window.nova;
    nova.see::<Asking>().asked.is_empty()
        && nova
            .see::<Changes>()
            .panes
            .get(&thing)
            .is_some_and(|p| p.look.is_some() && p.doing.is_none() && p.queue.is_empty() && !p.looking)
}

/// How far one is, as somebody hears it who does not see it.
fn did(s: &mut Screen, thing: ThingId, says: &str) {
    s.until(says, |s| {
        let at = s
            .all(".ch-count")
            .first()
            .and_then(|it| s.window.ui.attr(*it, "aria-label"))
            .and_then(|it| it.text().map(|it| it.into_owned()));
        quiet(s, thing) && at.is_some_and(|it| it.ends_with(&format!(", {says}")))
    });
}

/// Every line that came or went, as it is heard.
fn heard(s: &Screen) -> Vec<String> {
    let label = |it| Some(s.window.ui.attr(it, "aria-label")?.text()?.into_owned());
    s.all(".ch-code[aria-label]").into_iter().filter_map(label).collect()
}

fn presses(s: &mut Screen, what: &str, thing: ThingId) {
    s.press(&format!("#changes-{what}-{thing}"));
}

/// The row with this line of code.
fn line(s: &Screen, says: &str) -> NodeId {
    let all = s.all(".ch-code");
    let it = all.iter().find(|it| s.window.ui.text_content(**it).contains(says)).copied();
    it.unwrap_or_else(|| panic!("no {says} in {}", s.says(".changes")))
}

fn number(s: &Screen, says: &str) -> NodeId {
    let row = line(s, says);
    s.all(".ch-number").into_iter().find(|it| s.window.ui.parent(*it) == Some(row)).unwrap()
}

/// What its message says and what its button does.
fn commits(s: &Screen, thing: ThingId) -> String {
    s.says(&format!("#changes-commit-{thing}"))
}

fn menu(s: &mut Screen, thing: ThingId, which: &str) -> Vec<String> {
    presses(s, which, thing);
    s.until("its menu", |s| !s.all(".pop:not(.closing) .mi").is_empty());
    s.all(".pop:not(.closing) .mi").into_iter().map(|it| s.window.ui.text_content(it)).collect()
}

fn span(s: &Screen, thing: ThingId) -> String {
    s.says(&format!("#changes-span-{thing}"))
}

const ALL: &str = "0 of 4 changes reviewed";

const TESTS: (&str, &str) = ("Tests", "cart.count() => cart.count() ?? 0");

/// Helpers that work at the same time, each in its own copy: a name and what it edits.
fn copies(all: &[(&str, &str)]) -> (Screen, ThingId, PathBuf) {
    let start = |(name, edit): &(&str, &str)| {
        format!("tool start {}\n", json!({"name": name, "copy": true, "words": format!("edit src/pay.ts {edit}")}))
    };
    let job = all.iter().map(start).collect::<String>() + "say They are at it";
    let env = |work: &Path| {
        fs::write(work.join(".gitignore"), ".env\nreport.txt\n").unwrap();
        fs::write(work.join(".env"), "KEY=1\n").unwrap();
    };
    let (mut s, thing, work) = begin_with(Screen::new(), env, &job, "They are at it");
    s.watch();
    s.until("each has something", |s| s.all(".crew-list .helper-acts").len() == all.len());
    (s, thing, work)
}

/// While the next turn goes on their lines stay, and the same can be done there.
#[test]
fn the_line_of_a_helper_carries_take_over_look_and_undo_and_stays_in_its_place() {
    let (mut s, thing, work) =
        copies(&[TESTS, ("Letter", "cart.open() => cart.open(true)"), ("Other", "cart.open() => cart.open(1)")]);
    let pay = || fs::read_to_string(work.join("src/pay.ts")).unwrap();
    s.say("wait");
    s.watch();
    // The talk also has a line for each helper. Only the ones over the box carry the actions on the copies.
    let rows = ".crew-list .helps";
    s.until("the next one goes on", |s| s.window.nova.desk.paper(thing).works && s.all(rows).len() == 3);
    s.run(300.0);
    let stand = |s: &mut Screen| s.all(rows).into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    let all = stand(&mut s);
    assert_eq!(
        (all.len(), s.each(".crew-list .helper-name")),
        (3, vec!["Tests".into(), "Letter".into(), "Other".into()])
    );
    assert!(s.each(rows).iter().all(|it| it.ends_with("1 file changedApplyReviewDiscard")), "{:?}", s.each(rows));
    s.press("[aria-label=\"Apply the changes by Letter\"]");
    s.until("it is in the project", |s| {
        pay().contains("open(true)") && s.each(rows)[1].ends_with("1 file appliedUndo")
    });
    s.press("[aria-label=\"Undo the changes by Letter\"]");
    s.until("it is out again", |s| {
        !pay().contains("open(true)") && s.each(rows)[1].ends_with("1 file changedApplyReviewDiscard")
    });
    assert_eq!(stand(&mut s), all, "nobody moved");
}

/// What a helper changed in its own copy stands in its line until the person says what comes of it: into the project from
/// there or from its own talk, or away.
#[test]
fn what_a_helper_changed_in_its_own_copy_is_looked_at_taken_over_or_thrown_away() {
    let (mut s, thing, work) = copies(&[TESTS, ("Letter", "cart.open() => cart.open(true)")]);
    let pay = || fs::read_to_string(work.join("src/pay.ts")).unwrap();
    s.watch();
    let line = s.each(".helper").concat();
    assert!(line.contains("1 file changed") && !line.contains("copy") && !line.contains(".env"), "{line}");
    let told = s
        .all(".helper")
        .into_iter()
        .filter_map(|it| Some(s.window.ui.attr(it, "title")?.text()?.into_owned()))
        .collect::<String>();
    assert!(
        told.contains("In a separate copy of the project, under 1 MB. It doesn't include the project's .env."),
        "{told}"
    );
    let ends: Vec<_> = s.all(".helper-acts").into_iter().map(|it| s.rect(it)).map(|it| it[0] + it[2]).collect();
    assert_eq!(ends[0], ends[1], "the buttons of both stand under each other");
    assert!(!pay().contains("?? 0") && !pay().contains("open(true)"), "nothing of it is in the project yet");

    s.press("[aria-label=\"Review the changes by Tests\"]");
    let View::Changes(helper) = s.window.nova.desk.front() else { panic!("{:?}", s.window.nova.desk.front()) };
    assert_ne!(helper, thing);
    s.until("what it changed", |s| heard(s).iter().any(|it| it.starts_with("Added:") && it.contains("?? 0")));
    s.watch();
    assert_eq!(s.all(".helper-acts").len(), 1, "in its own talk stands its own line");
    assert_eq!(
        s.says(".ch-says"),
        "This is a copy. Apply its changes, then commit in the project.",
        "a commit would go with it"
    );
    s.press("[aria-label=\"Apply the changes by Tests\"]");
    let undo = "[aria-label=\"Undo the changes by Tests\"]";
    s.until("it is in the project", |s| {
        pay().contains("?? 0") && s.each(".helper").concat().contains("1 file applied")
    });
    s.press(undo);
    s.until("it is out again", |s| !pay().contains("?? 0") && s.each(".helper").concat().contains("1 file changed"));
    s.press("[aria-label=\"Apply the changes by Tests\"]");
    s.until("it is there once more", |s| pay().contains("?? 0") && s.all(undo).len() == 1);

    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.run(400.0);
    assert_eq!(s.all(".helper-acts").len(), 2, "{}", s.text());
    // What it changed is nowhere else, so that is asked once.
    let throws = "[aria-label=\"Discard the copy of Letter\"]";
    s.press(throws);
    s.choose("Keep");
    s.run(400.0);
    // Its block in the talk has a line for each too, and folds by itself. Those over the box are the ones that are asked about.
    assert_eq!(s.all(".crew-list .helper").len(), 2);
    s.press(throws);
    s.choose("Discard its changes");
    s.until("it is gone", |s| s.all(".crew-list .helper").len() == 1);
    s.run(400.0);
    assert!(!pay().contains("open(true)"), "{}", pay());
}

/// The name in the talk, the step and the changes all lead to the same file.
#[test]
fn the_middle_button_opens_a_changed_file_once_and_leaves_the_talk_in_front() {
    let (mut s, thing, _) =
        begin_with(Screen::new(), |_| {}, "edit src/pay.ts return cart.count() => return 2\nsay Done", "Done");
    let files = |s: &Screen| {
        let desk = &s.window.nova.desk;
        desk.tabs().into_iter().filter_map(|tab| desk.thing(tab.main.thing()?)?.kind.file()).collect::<Vec<_>>()
    };
    let close = |s: &mut Screen| {
        let desk = &s.window.nova.desk;
        let id = desk
            .tabs()
            .into_iter()
            .find(|tab| tab.main.thing().and_then(|it| desk.thing(it)).is_some_and(|it| it.kind.file().is_some()))
            .unwrap()
            .id;
        s.window.nova.act(|d| d.close_tab(id));
        s.run(300.0);
        assert!(files(s).is_empty());
    };
    s.press(".proof-lines");
    s.run(400.0);
    let file =
        |s: &Screen| s.all(".proof-file").into_iter().find(|it| s.window.ui.text_content(*it).starts_with("pay.ts"));
    s.press_with(file(&s).unwrap(), PointerButton::Auxiliary);
    s.run(300.0);
    let one = files(&s);
    assert!(one.len() == 1 && one[0].ends_with("pay.ts"), "{one:?}");
    assert_eq!(s.window.nova.desk.front(), View::Thing(thing));
    s.press_with(file(&s).unwrap(), PointerButton::Auxiliary);
    assert_eq!(files(&s), one);
    close(&mut s);
    s.window.nova.act(|d| d.stand(thing, u64::MAX));
    s.run(300.0);
    s.press(".took");
    s.run(300.0);
    super::super::talk::tests::opens_parts(&mut s);
    let step = s.all(".told-does").into_iter().find(|it| s.window.ui.text_content(*it).contains("pay.ts")).unwrap();
    s.press_with(step, PointerButton::Auxiliary);
    assert_eq!(files(&s), one);
    assert!(s.all(".told-came").is_empty());
    close(&mut s);
    s.to_changes("pay.ts");
    s.until("the changed file", |s| !s.all(".ch-title").is_empty());
    s.run(300.0);
    s.press_with(s.all(".ch-title")[0], PointerButton::Auxiliary);
    s.run(300.0);
    assert_eq!(s.window.nova.desk.front(), View::Changes(thing));
    assert_eq!(files(&s), one);
    assert!(s.all(".ch-title.shut").is_empty());
    s.still("changed-behind");
}

#[test]
fn i_read_the_change_undo_a_part_and_commit_the_rest() {
    let (mut s, thing, work) = begin(|work| fs::write(work.join("notes.txt"), "my own thoughts\n").unwrap());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    assert_eq!(s.window.nova.desk.front(), View::Changes(thing));
    s.until("the lines", |s| {
        heard(s).contains(&"Added:   const done = await charge(cart.total, { id: cart.payment })".into())
    });
    assert!(!s.says(".changes").contains("my own thoughts"), "what the person had is not in it");

    // The first part, with keys: the count that nobody asked for.
    s.key(Key::Down, NONE);
    s.key(Key::Delete, NONE);
    did(&mut s, thing, "1 of 4 changes reviewed");
    let pay = || fs::read_to_string(work.join("src/pay.ts")).unwrap();
    assert!(!pay().contains("?? 0") && pay().contains("cart.payment"));
    presses(&mut s, "back", thing);
    did(&mut s, thing, ALL);
    assert!(pay().contains("?? 0"), "it is there again");
    assert!(s.all(".ch-back").is_empty(), "there is nothing more to bring back");
    // The keys are for what came back.
    s.key(Key::Delete, NONE);
    did(&mut s, thing, "1 of 4 changes reviewed");

    // The next two are picked with Enter, and the keys go on by themselves.
    s.key(Key::Enter, NONE);
    s.key(Key::Enter, NONE);
    did(&mut s, thing, "3 of 4 changes reviewed");
    let kept = pane(&s, thing).files().iter().map(|f| f.parts[0].kept).collect::<Vec<_>>();
    assert_eq!(kept, [Kept::All, Kept::All, Kept::No]);
    assert_eq!(commits(&s, thing), "Commit 2 of 3");
    presses(&mut s, "commit", thing);
    s.until("the commit", |s| quiet(s, thing) && git(&work, &["log", "--format=%s"]).lines().count() == 2);
    assert_eq!(git(&work, &["show", "--name-only", "--format="]), "src/pay.ts\nsrc/payment.ts\n");
    assert_eq!(git(&work, &["status", "--porcelain"]), "?? made.log\n?? notes.txt\n");
    assert_eq!(fs::read_to_string(work.join("notes.txt")).unwrap(), "my own thoughts\n");
    // Which ones are done is said as long as others are not.
    let done = |s: &Screen| {
        s.all(".ch-page .ch-folder").iter().filter(|it| s.window.ui.text_content(**it) == "Committed").count()
    };
    s.until("two are done", |s| done(s) == 2);
    presses(&mut s, "commit", thing);
    s.until("the other commit", |s| quiet(s, thing) && git(&work, &["log", "--format=%s"]).lines().count() == 3);
    s.run(48.0);
    assert_eq!(done(&s), 0);
}

#[test]
fn all_lines_of_a_change_are_copied() {
    let (mut s, thing, _) = begin(|_| {});
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let all = s.copies_all();
    let has = |line: &str| all.lines().any(|it| it == line);
    assert!(has("src/pay.ts") && has("  const done = await charge(cart.total, { id: cart.payment })"), "{all}");
    assert!(has("src/payment.ts") && has("  cart.payment ??= crypto.randomUUID()"), "also what is further down: {all}");
    assert!(!all.contains("An impatient person"), "the talk beside it is not in it: {all}");
}

#[test]
fn one_press_commits_all_that_is_shown() {
    let (mut s, thing, work) = begin(|work| fs::write(work.join("notes.txt"), "my own thoughts\n").unwrap());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    // Somebody who reads has nothing to decide first.
    assert_eq!(commits(&s, thing), "Commit");
    presses(&mut s, "commit", thing);
    did(&mut s, thing, "4 of 4 changes reviewed");
    assert_eq!(git(&work, &["log", "--format=%s"]).lines().count(), 2);
    assert_eq!(git(&work, &["status", "--porcelain"]), "?? notes.txt\n");
    // It is still there to be read, and there is nothing left to commit or undo.
    assert!(heard(&s).iter().any(|it| it.contains("id: cart.payment")), "{:?}", heard(&s));
    let it = line(&s, "id: cart.payment");
    s.over(it);
    assert_eq!((commits(&s, thing), s.says(".ch-undo")), (String::new(), String::new()));
}

/// The agent goes to a branch that is far behind: what is not there was not deleted by it.
#[test]
fn what_came_with_another_branch_is_one_line_and_no_work_of_the_agent() {
    let mut s = Screen::new();
    let work = shop(s.folder());
    git(&work, &["branch", "behind"]);
    fs::create_dir(work.join("later")).unwrap();
    (0..60).for_each(|n| fs::write(work.join(format!("later/{n}.ts")), format!("export const n = {n}\n")).unwrap());
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "Later"]);
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(work.to_string_lossy().into_owned()));
        d.choose_project(thing, project);
    });
    s.run(48.0);
    s.say("say I look at the older branch.\nhold\nedit src/pay.ts cart.count() => cart.count() ?? 0\nsay Done there.");
    s.until("it waits", |s| {
        s.all(".row-answer").iter().any(|it| s.window.ui.text_content(*it).contains("I look at the older branch."))
    });
    git(&work, &["checkout", "-q", "behind"]);
    fs::write(s.folder().join("go"), "").unwrap();
    s.until("the end of the job", |s| {
        !s.all(".proof-lines, .changed").is_empty() && !s.window.nova.desk.running().contains(&thing)
    });
    s.run(400.0);
    s.to_changes("pay.ts");
    s.until("the change", |s| quiet(s, thing) && !s.all(".ch-head").is_empty());
    assert_eq!(s.all(".ch-head").len(), 1, "{}", s.says(".changes"));
    assert_eq!(s.says(".ch-came"), "60 files from another branch");
    s.in_all_looks("came-with-another-branch");
}

/// The agent worked in a branch of its own and came back: that work is shown with the name of its branch, nothing can be
/// pressed on it here, and one press commits the rest alone.
#[test]
fn what_is_in_another_branch_says_so_and_only_the_rest_is_committed() {
    let mut s = Screen::new();
    let work = shop(s.folder());
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(work.to_string_lossy().into_owned()));
        d.choose_project(thing, project);
    });
    s.run(48.0);
    s.say("say I make a branch for it.\nhold\nedit src/pay.ts cart.count() => cart.count() ?? 0\nsay Done there.");
    s.until("it waits", |s| {
        s.all(".row-answer").iter().any(|it| s.window.ui.text_content(*it).contains("I make a branch for it."))
    });
    let home = git(&work, &["branch", "--show-current"]);
    git(&work, &["checkout", "-q", "-b", "feature"]);
    fs::write(work.join("src/fresh.ts"), "export const fresh = 1\n").unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "Fresh"]);
    git(&work, &["checkout", "-q", home.trim()]);
    fs::write(s.folder().join("go"), "").unwrap();
    s.until("the end of the job", |s| {
        !s.all(".proof-lines, .changed").is_empty() && !s.window.nova.desk.running().contains(&thing)
    });
    s.run(400.0);
    s.to_changes("pay.ts");
    s.until("the change", |s| quiet(s, thing) && s.all(".ch-head").len() == 2 && s.all(".ch-row").len() > 1);
    assert_eq!((s.all(".ch-elsewhere").len(), &*s.says(".ch-elsewhere")), (1, "In feature"));
    assert!(
        s.says(".changes").contains("This is on the branch feature, not in this folder."),
        "{}",
        s.says(".changes")
    );
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(48.0);
    let (here, there) = (line(&s, "cart.count() ?? 0"), line(&s, "export const fresh"));
    s.over(here);
    s.run(48.0);
    assert_eq!(s.all(".ch-undo-at .ch-undo").len(), 1);
    s.over(there);
    s.run(48.0);
    assert!(s.all(".ch-undo-at .ch-undo").is_empty(), "nothing can be taken back here");
    s.in_all_looks("in-another-branch");
    presses(&mut s, "commit", thing);
    s.until("the commit", |s| quiet(s, thing) && git(&work, &["log", "--format=%s"]).lines().count() == 2);
    assert_eq!(git(&work, &["show", "--name-only", "--format=", "HEAD"]), "src/pay.ts\n");
    s.run(400.0);
    s.in_all_looks("in-another-branch-committed");
}

/// An agent that still writes: what nobody has seen is not committed, and one press later it is.
#[test]
fn what_was_written_since_i_looked_is_not_committed_unseen() {
    let (mut s, thing, work) = begin(|_| ());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    fs::write(work.join("src/payment.ts"), "nobody saw this\n").unwrap();
    presses(&mut s, "commit", thing);
    s.until("it says so", |s| quiet(s, thing) && s.says(".ch-trouble").contains("nothing was committed"));
    assert_eq!(git(&work, &["log", "--format=%s"]), "First\n");
    s.until("what is new", |s| heard(s).contains(&"Added: nobody saw this".into()));
    presses(&mut s, "commit", thing);
    s.until("the commit", |s| quiet(s, thing) && git(&work, &["log", "--format=%s"]).lines().count() == 2);
    assert!(s.all(".ch-trouble").is_empty());
}

/// Undo is there where the pointer is, at the right of the first new line of that part, and nowhere else.
#[test]
fn undo_comes_under_the_pointer_and_goes_with_it() {
    let (mut s, thing, work) = begin(|_| ());
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let (new, last) = (line(&s, "id: cart.payment"), line(&s, "return done.receipt"));
    let count = s.one(&format!("#changes-files-{thing}"));
    s.over(count);
    assert!(s.all(".ch-undo-at .ch-undo").is_empty());
    // From any line of the part.
    s.over(last);
    s.run(48.0);
    let undo = s.one(".ch-undo-at .ch-undo");
    let ([x, y, w, _], [left, top, wide, _]) = (s.rect(undo), s.rect(new));
    assert_eq!((left + wide - x - w, y - top), (14.0, 0.0));
    s.over(undo);
    s.run(48.0);
    assert_eq!(s.one(".ch-undo-at .ch-undo"), undo, "it does not run away from who wants to press it");
    s.press_with(undo, PointerButton::Primary);
    did(&mut s, thing, "1 of 4 changes reviewed");
    let pay = fs::read_to_string(work.join("src/pay.ts")).unwrap();
    assert!(pay.contains("?? 0") && !pay.contains("cart.payment"), "{pay}");
    s.over(count);
    s.run(48.0);
    assert!(s.all(".ch-undo-at .ch-undo").is_empty(), "nobody came by key");
    // All of a file has one on its line, when it has several parts.
    presses(&mut s, "back", thing);
    did(&mut s, thing, ALL);
    s.press(".ch-page .ch-undo-file");
    did(&mut s, thing, "2 of 4 changes reviewed");
    assert_eq!(git(&work, &["status", "--porcelain"]), "?? made.log\n?? src/payment.ts\n");
    s.key(Key::Char('z'), Modifiers { primary: true, ..NONE });
    did(&mut s, thing, ALL);
    // Who comes by key sees it at the part they are at: the one after the first that came back.
    s.key(Key::Down, NONE);
    s.run(48.0);
    let first = line(&s, "id: cart.payment");
    let undo = s.one(".ch-undo-at .ch-undo");
    assert_eq!(s.rect(undo)[1], s.rect(first)[1]);
}

/// It lay over the last words of a long line.
#[test]
fn undo_lies_over_no_word_of_a_long_line() {
    let (mut s, thing, _) = begin(|_| ());
    let long = "const words = [".to_owned() + &"one, two, ".repeat(40) + "]";
    asks(&mut s, thing, &format!("edit long.ts {long}\nsay Second is done."), "Second is done.");
    s.to_changes("");
    did(&mut s, thing, "0 of 1 changes reviewed");
    for wide in [1440.0, 1000.0, 860.0] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.over_nothing();
        s.run(400.0);
        let it = line(&s, "const words");
        let before = s.rect(it);
        s.over(it);
        s.run(48.0);
        assert_eq!(s.rect(it), before, "nothing moves when it comes, at {wide}");
        let [x, y, _, h] = s.rect(s.one(".ch-undo-at .ch-undo"));
        let text = s.window.ui.query_all_in(it, ".ch-text > span").unwrap()[0];
        let text = s.window.ui.children(text)[0];
        let long = s.window.ui.text_content(text).len();
        let [from, to] = [0, long].map(|at| stencil_ui::TextPos::new(&s.window.ui, text, at));
        let words: Vec<_> = s.window.ui.text_rects(from, to).into_iter().collect();
        assert!(words.len() > 1, "it goes over several rows at {wide}");
        for it in words.iter().filter(|it| it.y < y + h - 1.0 && it.y + it.h > y + 1.0) {
            assert!(it.x + it.w <= x, "words to {} under a button at {x}, at {wide}", it.x + it.w);
        }
    }
}

/// The window draws only when it is asked to. One move of the pointer over still lines has to be enough.
#[test]
fn undo_comes_with_the_first_move_of_the_pointer_over_a_window_at_rest() {
    let (mut s, thing, _) = begin(|_| ());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let (it, away) = (line(&s, "return done.receipt"), s.one(&format!("#changes-files-{thing}")));
    let (it, away) = (s.middle(it), s.middle(away));
    let (pointer, mods) = (Pointer::default(), Modifiers::default());
    for ((x, y), there) in [(it, 1), (away, 0), (it, 1)] {
        asked(&mut s, 2_000.0);
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        asked(&mut s, 200.0);
        assert_eq!(s.all(".ch-undo-at .ch-undo").len(), there);
    }
}

/// In a part that is longer than the page it is always in reach.
#[test]
fn undo_stands_on_the_first_line_in_sight_of_a_long_part() {
    let (mut s, thing, work) = begin(|_| ());
    let long: String = (0..300).map(|n| format!("const n{n} = {n}\\n")).collect();
    asks(&mut s, thing, &format!("edit long.ts {long}\nsay Second is done."), "Second is done.");
    s.to_changes("");
    did(&mut s, thing, "0 of 1 changes reviewed");
    s.wheel(".ch-page", 2100.0);
    s.until("lines in the middle", |s| quiet(s, thing) && heard(s).iter().any(|it| it.contains("const n110 ")));
    let it = line(&s, "const n110 ");
    s.over(it);
    s.run(48.0);
    let undo = s.one(".ch-undo-at .ch-undo");
    let (page, name) = (s.one(".ch-page"), s.one(".ch-now .ch-file"));
    let ([_, y, ..], [_, top, ..], [.., high]) = (s.rect(undo), s.rect(page), s.rect(name));
    assert!(y >= top + high - 22.0 && y < top + high + 42.0, "{y} under {top} and {high}");
    s.press_with(undo, PointerButton::Primary);
    s.until("all of it is gone", |s| quiet(s, thing) && !work.join("long.ts").exists());
}

/// What is said of a step: what kind of thing, and the words for it.
fn facts(s: &Screen, step: usize) -> Vec<String> {
    let all = s.window.ui.query_all_in(s.all(".ch-step")[step], ".ch-fact").unwrap();
    all.into_iter()
        .map(|it| s.window.ui.children(it).iter().map(|it| s.window.ui.text_content(*it)).collect::<Vec<_>>().join(" "))
        .collect()
}

/// So low that not even a few files are all in sight: what was done stands over them.
fn low(s: &mut Screen) {
    s.window.ui.set_viewport(1440.0, 400.0, 1.0);
    s.run(200.0);
}

/// Over a few files in sight the list said what they say right under it. It stands there from the fourth on, and where they
/// go on below. A step with the name of its file does not say that name again.
#[test]
fn the_list_of_what_was_done_stands_only_over_more_than_one_sees_at_once() {
    let one = "edit src/prices.ts export async function prices(cart) {\\n  return ask(cart)\\n}\\n\nsay Done.";
    let (mut s, thing, _) = begin_with(Screen::new(), |_| (), one, "Done.");
    s.to_changes("pay.ts");
    s.until("its lines", |s| quiet(s, thing) && !heard(s).is_empty());
    assert!(s.all(".ch-map").is_empty(), "{}", s.says(".ch-map"));
    s.shots("changes-one-file", &[(1440.0, 900.0)], 300.0);
    s.window.ui.set_viewport(1440.0, 260.0, 1.0);
    s.run(200.0);
    assert_eq!((s.each(".ch-reason"), facts(&s, 0)), (vec!["prices.tssrc".to_owned()], vec!["New prices".into()]));
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(200.0);
    assert!(s.all(".ch-map").is_empty(), "there is the room again");
    s.press(&format!("#{}", box_id(thing)));
    let more = "edit a.txt One\\n\nedit b.txt Two\\n\nedit c.txt Three\\n\nedit d.txt Four\\n\nsay All four.";
    asks(&mut s, thing, more, "All four.");
    s.to_changes("");
    s.until("the four", |s| quiet(s, thing) && pane(s, thing).files().len() == 4);
    s.run(100.0);
    assert_eq!(s.each(".ch-reason"), ["a.txt", "b.txt", "c.txt", "d.txt"]);
    assert_eq!(s.each(".ch-fact"), ["New"; 4], "the title has said which");
    s.shots("changes-four-files", &[(1440.0, 900.0)], 300.0);
}

/// Changes opens on what was done and what that is made of. Where the lines say all there is to say, they stand alone.
#[test]
fn i_read_what_was_done_before_i_read_a_line() {
    let small = "edit src/pay.ts return cart.count() => return cart.count() ?? 0\nsay It counts.";
    let (mut s, thing, _) = begin_with(Screen::new(), |_| (), small, "It counts.");
    s.to_changes("pay.ts");
    did(&mut s, thing, "0 of 1 changes reviewed");
    assert!(
        s.all(".ch-map").is_empty() && heard(&s).contains(&"Added:   return cart.count() ?? 0".into()),
        "{:?}",
        heard(&s)
    );

    s.press(&format!("#{}", box_id(thing)));
    let job = "say Now I'll give each payment an id. The bank knows it again.\n\
        edit src/pay.ts export async function pay(cart) { => export async function pay(cart, id) {\n\
        edit src/pay.ts export function take(cart) { => export function remove(cart) {\n\
        edit src/id.ts export function paymentId(cart) {\\n  return cart.id\\n}\\n\nsay Second.";
    asks(&mut s, thing, job, "Second.");
    s.to_changes("");
    // Two files in sight have no list over them, and the reason does not go with it: it stands under the name of each.
    s.until("the reason", |s| quiet(s, thing) && s.all(".ch-why").len() == 2);
    assert_eq!((s.each(".ch-why"), s.all(".ch-map").len()), (vec!["Give each payment an id".to_owned(); 2], 0));
    let (name, why, line) = (s.all(".ch-page .ch-file")[0], s.all(".ch-why")[0], s.all(".ch-code")[0]);
    let tops = [name, why, line].map(|it| s.rect(it)[1]);
    assert!(tops[0] < tops[1] && tops[1] < tops[2], "{tops:?}");
    s.shots("changes-reasons", &[(1440.0, 900.0)], 300.0);
    low(&mut s);
    assert!(s.all(".ch-why").is_empty(), "the list says it");
    s.until("the step", |s| quiet(s, thing) && s.all(".ch-step").len() == 1);
    assert_eq!(s.each(".ch-reason"), ["Give each payment an id"]);
    let want = ["Now takes pay(cart, id)", "New id.ts, paymentId", "Renamed take to remove", "In pay.ts, id.ts"];
    assert_eq!(facts(&s, 0), want);
    assert_eq!(s.each(".ch-told .ch-plus"), ["id"], "what it takes now stands out");
    let (step, file) = (s.one(".ch-step"), s.all(".ch-page .ch-file")[0]);
    assert!(s.rect(step)[1] < s.rect(file)[1], "over the lines");
}

const STORY: &str = "say First the price.\nedit src/pay.ts return cart.count() => return cart.count() ?? 0\nedit price.ts LONG\n\
    say Then the cart.\nedit cart.ts LONG\n\
    say First the price.\nedit tax.ts let tax\\n\nquiet made.log 3 tests passed\\n\nsay All of it is done.";

fn told() -> (Screen, ThingId) {
    let long: String = (0..30).map(|n| format!("let n{n}\\n")).collect();
    let (s, thing, _) = begin_with(Screen::new(), |_| (), &STORY.replace("LONG", &long), "All of it is done.");
    (s, thing)
}

fn story() -> (Screen, ThingId) {
    let (mut s, thing) = told();
    s.to_changes("pay.ts");
    s.until("its reasons", |s| quiet(s, thing) && s.all(".ch-step").len() == 3);
    from_the_top(&mut s);
    (s, thing)
}

/// A press on a file goes to its lines, and what stands over them is out of sight.
fn from_the_top(s: &mut Screen) {
    s.run(200.0);
    s.wheel(".ch-page", -100_000.0);
    s.run(200.0);
}

/// Which files stand under it, by their names.
fn below(s: &Screen, thing: ThingId) -> Vec<String> {
    let pane = pane(s, thing);
    let file = |row: &Row| if let Row::File(f) = row { Some(pane.files()[*f as usize].path.clone()) } else { None };
    pane.rows.all.iter().filter_map(file).collect()
}

/// What one sees of a picture that changed stands over it, before and now, with a line to pull. One that is only stored in
/// another way looks the same, and nothing is shown of it.
#[test]
fn a_picture_that_changed_is_seen_before_and_now() {
    let paint = |colour: [u8; 3]| -> Vec<Rgba8> {
        (0..1200 * 100)
            .map(|i| Rgba8(if i % 1200 > 360 { [colour[0], colour[1], colour[2], 255] } else { [240, 240, 240, 255] }))
            .collect()
    };
    let save = |work: &Path, name: &str, colour, scale: f64| {
        let file = fs::File::create(work.join(name)).unwrap();
        stencil_image::encode_png_at_scale(1200, 100, &paint(colour), scale, file).unwrap();
    };
    let before = |work: &Path| {
        save(work, "logo.png", [200, 30, 30], 1.0);
        save(work, "same.png", [30, 30, 200], 1.0);
        git(work, &["add", "."]);
        git(work, &["commit", "-qm", "Pictures"]);
    };
    let (mut s, thing, work) = begin_with(
        Screen::new(),
        before,
        "edit src/pay.ts return cart.count() => return cart.count() ?? 0\nsay It counts.",
        "It counts.",
    );
    save(&work, "logo.png", [30, 160, 60], 1.0);
    save(&work, "same.png", [30, 30, 200], 2.0);
    s.to_changes("pay.ts");
    s.until("the two pictures", |s| quiet(s, thing) && s.all(".ch-stage .ch-shot").len() == 2);
    assert_eq!(pane(&s, thing).files().len(), 3, "the other one did change");
    assert!(s.all(".ch-which").is_empty() && s.all(".ch-step").is_empty(), "{}", s.says(".ch-map"));
    let stage = s.one(".ch-stage");
    let says = |s: &Screen| {
        s.window.ui.attr(stage, "aria-valuetext").and_then(|it| it.text().map(|it| it.into_owned())).unwrap()
    };
    // It stands on what is different, from the 361st of its 1200 dots on, at a third of that.
    assert_eq!(says(&s), "42% before");
    // In a wider window there is more of it to see, and the line goes with it.
    for (wide, line) in [(2560.0, "44% before"), (1280.0, "42% before")] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(400.0);
        assert_eq!(says(&s), line);
    }
    let [x, y, w, h] = s.rect(stage);
    s.pulls((x + w / 2.0, y + h / 2.0), (x + w * 0.9, y + h / 2.0));
    assert_eq!((says(&s).as_str(), s.all(".ch-when.is.gone").len()), ("90% before", 1));
    let cut = s.one(".ch-cut");
    assert!((s.rect(cut)[0] - x - w * 0.9).abs() < 2.0, "it is where one let go");
    s.press_with(stage, PointerButton::Primary);
    s.key(Key::Left, NONE);
    assert_eq!(says(&s), "45% before");
    // It is thrown away with nothing: what the engine laid out is in Nova's own folder.
    let kept = fs::read_dir(s.window.nova.data.join("previews/both")).unwrap().count();
    assert_eq!((kept, git(&work, &["status", "--porcelain"]).lines().count()), (4, 3));
}

/// What only moved is not red here and green there, and it says where it came from and where it went.
#[test]
fn what_only_moved_is_grey_and_says_from_where() {
    let sums =
        "export function sum(all: number[]) {\n  let is = 0;\n  for (const it of all) is += it;\n  return is;\n}\n";
    let before = |work: &Path| {
        fs::write(work.join("src/cart.ts"), format!("export const cart = [];\n\n{sums}")).unwrap();
        git(work, &["add", "."]);
        git(work, &["commit", "-qm", "Cart"]);
    };
    let (mut s, thing, work) = begin_with(
        Screen::new(),
        before,
        "edit src/pay.ts return cart.count() => return cart.count() ?? 0\nsay It counts.",
        "It counts.",
    );
    fs::write(work.join("src/cart.ts"), "export const cart = [];\n").unwrap();
    fs::write(work.join("src/sums.ts"), format!("// Sums.\n{sums}")).unwrap();
    s.to_changes("pay.ts");
    s.until("its lines", |s| quiet(s, thing) && s.each(".ch-from").len() == 2);
    assert_eq!(s.each(".ch-from"), ["To sums.ts:2", "From cart.ts:3"]);
    assert_eq!(s.all(".ch-code.moved").len(), 10);
    assert!(heard(&s).contains(&"Moved here: export function sum(all: number[]) {".into()), "{:?}", heard(&s));
    low(&mut s);
    // It counts for nothing at the names of the files, and it is said once.
    assert_eq!(s.each(".ch-page .ch-head .ch-size"), ["+1\u{2212}1", "\u{2212}15 moved", "+15 moved"]);
    let all: Vec<_> = (0..s.all(".ch-step").len()).flat_map(|i| facts(&s, i)).collect();
    assert!(
        all.contains(&"Moved from cart.ts to sums.ts: sum".into()) && all.iter().all(|it| !it.starts_with("Deleted")),
        "{all:?}"
    );
}

/// The agent's own reasons are the steps, in its order and each once. One that is pressed has only its lines, and a file of
/// another step is one press away.
#[test]
fn a_reason_that_is_pressed_has_only_its_lines() {
    let (mut s, thing) = story();
    let all = below(&s, thing);
    assert_eq!(
        (s.each(".ch-reason"), all.len()),
        (vec!["First the price".to_owned(), "Then the cart".into(), "Also changed".into()], 5)
    );
    assert_eq!(s.each(".ch-no"), ["1", "2", "3"]);
    assert_eq!(s.each(".ch-step .ch-size"), ["+32\u{2212}1", "+30", "+1"]);
    let second = s.all(".ch-step")[1];
    s.press_with(second, PointerButton::Primary);
    assert_eq!((below(&s, thing), &*s.each(".ch-reason")[1]), (vec!["cart.ts".into()], "Then the cart."));
    // Who else wrote is said where one looks at it.
    let third = s.all(".ch-step")[2];
    s.press_with(third, PointerButton::Primary);
    assert!(
        s.says(".ch-story").contains(
            "Changed while the agent was working, but not reported by it. Could be a command, you, or another app."
        ),
        "{}",
        s.says(".ch-story")
    );
    // The menu of all files goes to the lines, whatever the step.
    presses(&mut s, "files", thing);
    s.choose("price.ts");
    s.until("the lines of price.ts", |s| heard(s).contains(&"Added: let n0".into()));
    assert_eq!((below(&s, thing), pane(&s, thing).story.on.is_some()), (all.clone(), false));
    // The same press again shows all of it.
    s.wheel(".ch-page", -9000.0);
    for want in [1, 5] {
        let second = s.all(".ch-step")[1];
        s.press_with(second, PointerButton::Primary);
        assert_eq!(below(&s, thing).len(), want);
    }
}

/// The one before it is gone. One stays at the step one looks at.
#[test]
fn a_step_stays_the_one_i_look_at_when_others_go() {
    let (mut s, thing) = story();
    let second = s.all(".ch-step")[1];
    s.press_with(second, PointerButton::Primary);
    let work = s.folder().join("shop");
    git(&work, &["checkout", "-q", "src/pay.ts"]);
    ["price.ts", "tax.ts"].iter().for_each(|it| fs::remove_file(work.join(it)).unwrap());
    super::back(&mut s.window.nova);
    s.until("one less", |s| quiet(s, thing) && s.all(".ch-step").len() == 2);
    let steps = &pane(&s, thing).look.as_ref().unwrap().steps;
    assert_eq!((pane(&s, thing).story.at(steps), below(&s, thing)), (Some(0), vec!["cart.ts".into()]));
}

/// What stands in the field of a word that is being written.
fn writes(s: &Screen, thing: ThingId) -> Option<String> {
    let field = s.window.ui.get_element_by_id(&super::view::word_id(thing))?;
    assert_eq!(s.window.ui.focused(), Some(field), "one can type at once");
    Some(s.window.ui.input_value(field).to_owned())
}

/// The words on lines, with where they are, as the agent will get them.
fn words(s: &Screen, thing: ThingId) -> Vec<(String, String)> {
    s.window.nova.desk.notes(thing).iter().map(|it| (it.lines.clone(), it.words.clone())).collect()
}

/// A press on a number writes on that line, in the page. It goes to the agent below the next words, and what comes of it
/// is read together with the rest.
#[test]
fn a_word_on_a_line_goes_with_my_next_words_and_the_answer_is_read_with_the_rest() {
    let (mut s, thing, work) = begin(|_| ());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let it = number(&s, "id: cart.payment");
    s.press_with(it, PointerButton::Primary);
    assert_eq!(writes(&s, thing).as_deref(), Some(""));
    let (under, card) = (line(&s, "id: cart.payment"), s.one(".ch-word"));
    let ([_, y, _, h], [_, top, ..]) = (s.rect(under), s.rect(card));
    assert_eq!(y + h, top, "right below its line");
    s.types("What if the cart is empty?");
    assert!(words(&s, thing).is_empty(), "it is not said yet");
    s.key(Key::Enter, NONE);
    s.run(48.0);
    let quote = "src/pay.ts, line 24\n+   const done = await charge(cart.total, { id: cart.payment })";
    assert_eq!(words(&s, thing), [(quote.to_owned(), "What if the cart is empty?".to_owned())]);
    assert_eq!(s.says(".ch-word"), "What if the cart is empty?Sent to the agent with your next message");
    assert_eq!(s.window.ui.focused(), s.window.ui.get_element_by_id(&page_id(thing)), "one reads on");
    // The same number goes on with it, and Escape leaves it as it was.
    let it = number(&s, "id: cart.payment");
    s.press_with(it, PointerButton::Primary);
    assert_eq!(writes(&s, thing).as_deref(), Some("What if the cart is empty?"));
    s.types(" Or paid?");
    s.key(Key::Escape, NONE);
    s.run(48.0);
    assert_eq!(words(&s, thing)[0].1, "What if the cart is empty?");
    // One without a letter was never there, and one can be taken away.
    let it = number(&s, "return done.receipt");
    s.press_with(it, PointerButton::Primary);
    s.key(Key::Enter, NONE);
    s.run(48.0);
    assert_eq!((words(&s, thing).len(), s.all(".ch-word").len()), (1, 1));
    let it = number(&s, "return done.receipt");
    s.press_with(it, PointerButton::Primary);
    s.types("Too much");
    // A press somewhere else ends it too.
    s.press(&format!("#{}", box_id(thing)));
    s.run(48.0);
    assert_eq!(words(&s, thing).len(), 2);
    let away = *s.all(".ch-away").last().unwrap();
    s.press_with(away, PointerButton::Primary);
    s.run(48.0);
    assert_eq!((words(&s, thing).len(), s.all(".ch-word").len()), (1, 1));

    s.press(&format!("#{}", box_id(thing)));
    s.say("say As you like.");
    s.until("the agent has it", |s| {
        s.all(".row-mine").last().is_some_and(|it| {
            s.window.ui.text_content(*it).contains(&format!("say As you like.\n\n{quote}\nWhat if the cart is empty?"))
        })
    });
    s.run(48.0);
    assert!(words(&s, thing).is_empty() && s.all(".ch-word").is_empty(), "it was said once");
    // Its last words: what it said and did before them is put away since the talk of 23 December.
    s.until("its answer", |s| {
        s.all(".row-answer").iter().any(|it| s.window.ui.text_content(*it).contains("What if the cart is empty?"))
            && !s.window.nova.desk.running().contains(&thing)
    });
    assert_eq!(git(&work, &["log", "--format=%s"]), "First\n");
    // What one was reading stays, with the correction in it, until it is committed.
    asks(
        &mut s,
        thing,
        "edit src/pay.ts id: cart.payment => id: cart.id\nsay Now it is the id of the cart.",
        "Now it is the id",
    );
    s.until("the new look", |s| quiet(s, thing) && heard(s).iter().any(|it| it.contains("id: cart.id")));
    did(&mut s, thing, ALL);
    assert_eq!(span(&s, thing), "This turn");
    assert!(
        heard(&s).iter().any(|it| it.contains("cart.count() ?? 0")) && s.says(".changes").contains("made.log"),
        "{:?}",
        heard(&s)
    );
    presses(&mut s, "commit", thing);
    s.until("one commit", |_| git(&work, &["log", "--format=%s"]).lines().count() == 2);
    // It stays, done. New work is what one sees next.
    did(&mut s, thing, "4 of 4 changes reviewed");
    assert_eq!(span(&s, thing), "This turn");
    s.press(&format!("#{}", box_id(thing)));
    asks(&mut s, thing, "edit src/pay.ts cart.take() => cart.takes()\nsay It takes.", "It takes.");
    did(&mut s, thing, "0 of 1 changes reviewed");
    assert_eq!(span(&s, thing), "Last turn");
}

/// The agent goes on with the file while I write about a line of it.
#[test]
fn what_i_write_stays_under_my_hand_when_its_line_goes() {
    let (mut s, thing, work) = begin(|_| ());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let it = number(&s, "id: cart.payment");
    s.press_with(it, PointerButton::Primary);
    s.types("Why ");
    let pay = fs::read_to_string(work.join("src/pay.ts")).unwrap();
    fs::write(work.join("src/pay.ts"), pay.replace("id: cart.payment", "id: 7")).unwrap();
    super::back(&mut s.window.nova);
    s.until("the new line", |s| quiet(s, thing) && heard(s).iter().any(|it| it.contains("id: 7")));
    s.run(48.0);
    s.types("here?");
    assert_eq!(writes(&s, thing).as_deref(), Some("Why here?"), "in {}", s.says(".changes"));
    s.key(Key::Enter, NONE);
    s.run(48.0);
    assert_eq!(words(&s, thing)[0].1, "Why here?");
}

/// What goes to the agent can always be seen, also when its line is not there any more.
#[test]
fn a_word_whose_line_is_gone_stands_under_the_name_of_its_file() {
    let (mut s, thing, work) = begin(|_| ());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let it = number(&s, "id: cart.payment");
    s.press_with(it, PointerButton::Primary);
    s.types("Why here?");
    s.key(Key::Enter, NONE);
    let pay = fs::read_to_string(work.join("src/pay.ts")).unwrap();
    fs::write(work.join("src/pay.ts"), pay.replace("id: cart.payment", "id: 7")).unwrap();
    super::back(&mut s.window.nova);
    s.until("the new line", |s| quiet(s, thing) && heard(s).iter().any(|it| it.contains("id: 7")));
    assert_eq!(
        s.says(".ch-word"),
        "Why here?src/pay.ts, line 24. Sent to the agent with your next message",
        "in {}",
        s.says(".changes")
    );
    let mut edge = |what: &str| s.window.ui.rect(s.all(what)[0]).raw();
    let (name, word) = (edge(".ch-page .ch-file"), edge(".ch-word"));
    assert_eq!(word.y, name.y + name.h);
    assert!(words(&s, thing)[0].0.contains("id: cart.payment"), "the agent hears what it was about");
}

#[test]
fn one_writes_on_several_lines_by_pulling_or_with_shift_or_by_key() {
    let (mut s, thing, _) = begin(|_| ());
    s.window.ui.set_viewport(1280.0, 1400.0, 1.0);
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    // Says one word and gives the lines it is about. Then it is gone again.
    let lines = |s: &mut Screen| {
        assert_eq!(writes(s, thing).as_deref(), Some(""));
        s.types("Hm");
        s.key(Key::Enter, NONE);
        s.run(48.0);
        let all = words(s, thing);
        s.window.nova.act(|d| d.write_on(thing, vec![]));
        s.run(48.0);
        assert!(s.all(".ch-word").is_empty());
        all.into_iter().map(|it| it.0).collect::<Vec<_>>().join("\n\n")
    };
    let (from, to) = (number(&s, "export function paymentId"), number(&s, "return cart.payment"));
    s.opens_first(from);
    let (from, to) = (s.middle(from), s.middle(to));
    let three = "src/payment.ts, lines 2 to 4\n+ export function paymentId(cart) {\n+   cart.payment ??= crypto.randomUUID()\n+   return cart.payment";
    s.carries(from, to);
    assert_eq!((s.all(".chosen").len(), s.all(".ch-word").len()), (3, 0), "nothing comes before one lets go");
    let (pointer, mods) = (Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerUp { x: to.0, y: to.1, button: PointerButton::Primary, pointer, mods });
    s.run(48.0);
    assert_eq!(lines(&mut s), three);
    // It ends where the part ends.
    let far = number(&s, "3 tests passed");
    let far = s.middle(far);
    s.pulls(from, far);
    let some = lines(&mut s);
    assert!(some.starts_with("src/payment.ts, lines 2 to ") && !some.contains("tests passed"), "{some}");
    // With Shift all lines up to the one that is pressed, instead of the one before.
    for (says, shift) in [("export function paymentId", false), ("return cart.payment", true)] {
        let it = number(&s, says);
        let ((x, y), mods, button) = (s.middle(it), Modifiers { shift, ..NONE }, PointerButton::Primary);
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        s.frame();
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        s.run(48.0);
    }
    assert_eq!(lines(&mut s), three);
    // And without a pointer: arrows to the part, Shift and arrows for its lines, Space.
    presses(&mut s, "span", thing);
    s.choose("Uncommitted");
    did(&mut s, thing, ALL);
    s.key(Key::Down, NONE);
    s.key(Key::Char(' '), NONE);
    s.run(48.0);
    assert_eq!(lines(&mut s), "src/pay.ts, line 5\n-   return cart.count()\n+   return cart.count() ?? 0");
}

/// No frame, no remark and no line between them.
#[test]
fn the_lines_of_a_file_stand_right_under_its_name() {
    let (mut s, thing, _) = begin(|_| ());
    asks(&mut s, thing, "edit src/pay.ts cart.take() => cart.takes()\nsay It takes.", "It takes.");
    s.to_changes("");
    did(&mut s, thing, "0 of 1 changes reviewed");
    let mut edge = |what: &str| s.window.ui.rect(s.all(what)[0]).raw();
    let (name, first) = (edge(".ch-page .ch-head"), edge(".ch-code"));
    assert_eq!((name.h, first.y - name.y - name.h, first.h), (36.0, 0.0, 22.0));
}

/// The measures of `docs/ideas/match/nova.html#review`, from the corner of the pane.
#[test]
fn everything_stands_where_the_drawing_has_it() {
    let (mut s, thing, _) = begin(far);
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    // The files go on below, so the steps lead.
    s.window.ui.set_viewport(1280.0, 800.0, 2.0);
    s.run(400.0);
    let it = number(&s, "id: cart.payment");
    s.press_with(it, PointerButton::Primary);
    s.types("What if the page is opened twice?");
    s.key(Key::Enter, NONE);
    s.run(400.0);
    // What one writes on came into sight.
    s.wheel(".ch-page", -9000.0);
    s.run(400.0);
    let pane = s.window.nova.desk.tab().and_then(|t| t.pane_of(View::Changes(thing))).unwrap();
    let head = s.one(&format!("#pane-{pane} .pane-head"));
    let [left, top, wide, high] = s.rect(head);
    let body = s.one(".changes");
    let end = s.rect(body)[1] + s.rect(body)[3];
    let mut at = |what: &str| {
        let [x, y, w, h] = s.rect(s.all(what)[0]);
        [x - left, y - top, left + wide - x - w, h].map(f32::round)
    };
    assert_eq!(high, 48.0);
    // Its button has 10 of its own before its words, which begin where the name of a pane does.
    assert_eq!((at(".ch-count")[0] + 10.0, at(".ch-count")[1] + at(".ch-count")[3] / 2.0), (20.0, 64.0));
    // How many files there are has a ground of its own under the pointer, and the numbers follow without a hole.
    let [files, plus] = [".ch-count", ".ch-line-top .ch-plus .rolling-value"].map(&mut at);
    assert!((3.0..16.0).contains(&(plus[0] - (wide - files[2]))), "{files:?} {plus:?}");
    // The steps lead, and the files stand right under them. Their words begin where the code does.
    let [_, seen, _, high] = at(".ch-seen");
    assert_eq!((seen, at(".ch-reason")[0], at(".ch-page .ch-name")[0]), (94.0, 52.0, 37.0));
    assert_eq!(at(".ch-page .ch-file"), [0.0, seen + high, 0.0, 36.0]);
    assert_eq!(at(".ch-page .ch-code"), [0.0, seen + high + 36.0, 0.0, 22.0]);
    assert_eq!((at(".ch-text")[0], at(".ch-card")[0], at(".ch-card")[2]), (52.0, 52.0, 20.0));
    assert_eq!(at(".ch-card")[3], 56.0);
    let bar = at(".ch-bar");
    assert_eq!(([bar[0], bar[2], bar[3]], (end - top - bar[1] - bar[3]).round()), ([16.0, 16.0, 50.0], 16.0));
    assert_eq!((at(".ch-go")[2], at(".ch-go")[3], at(".ch-message")[0]), (23.0, 36.0, 34.0));
    // The folder stands 8 behind the name, and what does not fit in the message is not begun on a second line.
    let gap = s.rect(s.all(".ch-page .ch-folder")[0])[0]
        - s.rect(s.all(".ch-page .ch-name")[0])[0]
        - s.rect(s.all(".ch-page .ch-name")[0])[2];
    assert_eq!(gap, 8.0 - FADES, "the end of a name that fades is empty");
}

/// So wide is the air in which a name fades.
const FADES: f32 = 22.0;

/// One line at the top: what it is, how much and which changes, in the head of the pane itself.
#[test]
fn the_head_of_the_pane_says_how_much_changed_and_goes_to_a_file() {
    let (mut s, thing, _) = begin(|_| ());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let pane = s.window.nova.desk.tab().and_then(|t| t.pane_of(View::Changes(thing))).unwrap();
    let head = format!("#pane-{pane} .pane-head");
    // In the side of a session the head has the names of what stands there, also of one alone, and the line below does not
    // say it again.
    assert_eq!((s.says(&head), s.says(".ch-top")), ("Changes".into(), "3 files+8\u{2212}2Last turn".into()));
    let icons = s.all(&format!("{head} .icon"));
    // Its cross, one more, the three points and hide: nothing that is about the changes.
    assert_eq!(icons.len(), 4, "what there is to do stands where it is done");
    assert_eq!(menu(&mut s, thing, "files").len(), 3);
    s.choose("made.log");
    let (page, last) = (s.one(".ch-page"), line(&s, "3 tests passed"));
    let ([_, y, _, h], [_, at, ..]) = (s.rect(page), s.rect(last));
    assert!((y..y + h - 80.0).contains(&at), "{at} in {y} and {h}");
    // Beside another tool the names of both stand there, and the line below them.
    s.window.nova.act(|d| d.go(View::Plan(thing)));
    s.window.nova.act(|d| d.go(View::Changes(thing)));
    s.run(200.0);
    assert_eq!(s.says(".ch-top"), "3 files+8\u{2212}2Last turn");
    assert_eq!(s.all(".tool").len(), 2);
}

/// The bar is one line high, and as high as what one writes in it.
#[test]
fn the_message_is_one_line_until_one_writes_in_it() {
    let (mut s, thing, work) = begin(|_| ());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let (pill, go) = (s.one(".ch-bar"), s.one(".ch-go"));
    let before = s.rect(go);
    assert_eq!(s.rect(pill)[3], 50.0);
    s.press(&format!("#changes-message-{thing}"));
    let field = s.window.ui.focused().unwrap();
    s.window.ui.select_input_range(field, 0, usize::MAX);
    s.types("One id for one cart");
    assert_eq!(s.rect(pill)[3], 50.0);
    (0..2).for_each(|_| s.key(Key::Enter, Modifiers { shift: true, ..NONE }));
    s.types("A second press charges nothing.");
    // Several lines have the whole width, over the buttons.
    assert_eq!(s.rect(pill)[3], 128.0);
    let field = s.rect(field);
    let inside = s.rect(pill)[2] - 25.0;
    assert_eq!((field[2], s.rect(go)), (inside, before));
    // The page keeps its place under it: it only lies over the end.
    s.key(Key::Escape, NONE);
    s.run(48.0);
    assert_eq!(s.rect(pill)[3], 50.0);
    s.press(&format!("#changes-message-{thing}"));
    s.key(Key::Enter, NONE);
    s.until("the commit", |s| quiet(s, thing) && git(&work, &["log", "--format=%s"]).lines().count() == 2);
    assert_eq!(
        git(&work, &["log", "-1", "--format=%B"]).trim(),
        "One id for one cart\n\nA second press charges nothing."
    );
}

/// A repository beside the shop to send to, and a branch of its own for the work.
fn far(work: &Path) {
    let far = work.with_file_name("far.git");
    git(work, &["init", "-q", "--bare", "-b", "main", &far.to_string_lossy()]);
    git(work, &["remote", "add", "origin", &far.to_string_lossy()]);
    git(work, &["push", "-q", "origin", "main"]);
}

fn there(work: &Path, what: &str) -> String {
    git(&work.with_file_name("far.git"), &["log", "--format=%s", what, "--"])
}

/// On a branch one press commits and pushes. A branch is made from the bar.
#[test]
fn in_a_branch_of_my_own_one_press_commits_and_pushes() {
    let (mut s, thing, work) = begin(far);
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    // This is the one that everybody starts from: nothing goes there along with a commit.
    assert_eq!((s.says(&format!("#changes-where-{thing}")), commits(&s, thing)), ("main".into(), "Commit".into()));
    menu(&mut s, thing, "where");
    s.choose("New branch");
    s.run(48.0);
    let field = s.one(&format!("#changes-branch-{thing}"));
    assert_eq!(s.window.ui.focused(), Some(field));
    assert!(
        !s.window.ui.input_value(field).is_empty() && !s.window.ui.input_value(field).contains(' '),
        "a name stands there, and typing takes its place"
    );
    s.types("fix/pay-once");
    s.key(Key::Enter, NONE);
    s.until("the branch", |s| quiet(s, thing) && s.says(&format!("#changes-where-{thing}")) == "fix/pay-once");
    assert_eq!(git(&work, &["branch", "--show-current"]), "fix/pay-once\n");
    did(&mut s, thing, ALL);
    assert_eq!(commits(&s, thing), "Commit and push");
    presses(&mut s, "commit", thing);
    s.until("it is there", |s| {
        quiet(s, thing)
            && pane(s, thing).sent.is_none()
            && git(&work, &["branch", "-r"]).contains("origin/fix/pay-once")
    });
    assert_eq!(there(&work, "fix/pay-once").lines().count(), 2);
    assert_eq!(there(&work, "main"), "First\n");
    s.until("nothing more to send", |s| {
        s.all(&format!("#changes-commit-{thing}")).is_empty() && s.all(&format!("#changes-push-{thing}")).is_empty()
    });
}

/// Without a push it stays here, and a press later it goes.
#[test]
fn what_was_only_committed_is_pushed_with_another_press() {
    let (mut s, thing, work) = begin(far);
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    presses(&mut s, "commit", thing);
    s.until("the commit", |s| quiet(s, thing) && !s.all(&format!("#changes-push-{thing}")).is_empty());
    assert_eq!((there(&work, "main"), s.says(".ch-says")), ("First\n".into(), "1 commit to push".into()));
    presses(&mut s, "push", thing);
    s.until("the push", |s| quiet(s, thing) && s.all(&format!("#changes-push-{thing}")).is_empty());
    assert_eq!(there(&work, "main").lines().count(), 2);
}

/// In a branch of my own the quiet button beside it only commits, and the menu of the branch is only where it goes.
#[test]
fn beside_commit_and_push_a_quiet_button_commits_and_sends_nothing() {
    let (mut s, thing, work) = begin(|work| {
        far(work);
        git(work, &["switch", "-q", "-c", "fix/pay-once"]);
    });
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    assert_eq!(menu(&mut s, thing, "where"), ["New branch"]);
    s.key(Key::Escape, NONE);
    let (x, y, pointer, mods) = (300.0, 400.0, Pointer::default(), NONE);
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.run(200.0);
    for wide in [1440.0, 1280.0, 480.0] {
        s.window.ui.set_viewport(wide, 800.0, 2.0);
        s.run(400.0);
        s.shot(&format!("only-commit-{wide}"));
        let all = ["message", "where", "only", "commit"].map(|it| s.rect(s.one(&format!("#changes-{it}-{thing}"))));
        let bar = s.rect(s.one(".ch-bar"));
        assert!(all.iter().all(|it| it[0] >= bar[0] && it[0] + it[2] <= bar[0] + bar[2]), "{wide}: {all:?} in {bar:?}");
        assert!(all[2][0] + all[2][2] <= all[3][0], "{wide}: before the one that is meant: {all:?}");
    }
    presses(&mut s, "only", thing);
    s.until("the commit", |s| quiet(s, thing) && !s.all(&format!("#changes-push-{thing}")).is_empty());
    assert_eq!(git(&work, &["rev-list", "--count", "main..HEAD"]).trim(), "1");
    assert!(!git(&work, &["branch", "-r"]).contains("fix/pay-once"), "nothing went out");
}

/// Enter in the message while a pick was still on its way committed nothing, but what one only committed after it went out.
#[test]
fn enter_while_a_pick_is_on_its_way_sends_nothing_later() {
    let (mut s, thing, work) = begin(|work| {
        far(work);
        git(work, &["switch", "-q", "-c", "fix/pay-once"]);
    });
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    s.press(&format!("#changes-message-{thing}"));
    let file = pane(&s, thing).files()[0].id.clone();
    super::keep(&mut s.window.nova, thing, &file);
    assert!(pane(&s, thing).doing.is_some());
    s.key(Key::Enter, NONE);
    s.until("the pick", |s| quiet(s, thing));
    let commits = || git(&work, &["rev-list", "--count", "main..HEAD"]).trim().to_owned();
    assert_eq!(commits(), "0");
    presses(&mut s, "only", thing);
    s.until("the commit", |s| quiet(s, thing) && pane(s, thing).sent.is_none() && commits() == "1");
    assert!(!git(&work, &["branch", "-r"]).contains("fix/pay-once"), "nothing went out");
}

/// Nothing goes out that the person did not know of.
#[test]
fn after_a_commit_only_that_one_goes_out() {
    let thing = ThingId::new();
    let out = |all: &[&str]| {
        let push = Some(all.iter().map(|it| (*it).to_owned()).collect());
        GoesOut { head: "abc".into(), push, ..GoesOut::default() }
    };
    let knew = |all: &[&str]| all.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
    let goes = |knew: &[String], out: &GoesOut| super::goes_on(thing, knew, Some(out));
    assert_eq!(goes(&knew(&["One"]), &out(&["Two", "One"])), Ok(DoChanges::Push { thing, head: "abc".into() }));
    assert!(goes(&knew(&["One"]), &out(&["Two", "Theirs", "One"])).unwrap_err().contains("click Push"));
    assert!(goes(&knew(&["One"]), &out(&["Two", "Theirs"])).is_err() && goes(&knew(&["One"]), &out(&["Two"])).is_err());
    assert!(goes(&[], &out(&["Theirs", "Two"])).is_err());
    assert!(goes(&[], &out(&[])).is_err() && goes(&[], &GoesOut::default()).is_err());
    // The engine names 50 of them.
    let many: Vec<String> = (0..50).map(|n| format!("Commit {n}")).collect();
    let mut more = vec!["New".to_owned()];
    more.extend_from_slice(&many[..49]);
    assert!(goes(&many, &GoesOut { push: Some(more), ..out(&[]) }).is_ok());
}

#[test]
fn single_lines_are_kept_and_letters_go_to_the_box() {
    let (mut s, thing, work) = begin(|_| ());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    // Down to the part of the new file, and one line of it.
    (0..3).for_each(|_| s.key(Key::Down, NONE));
    s.key(Key::Down, Modifiers { shift: true, ..NONE });
    assert_eq!(s.says(".chosen .ch-text"), "// One id for one cart, however often somebody presses.");
    s.key(Key::Enter, NONE);
    s.until("a line is kept", |s| {
        quiet(s, thing) && pane(s, thing).files().iter().flat_map(|f| &f.parts).any(|p| p.kept == Kept::Some)
    });
    presses(&mut s, "commit", thing);
    s.until("the commit", |s| quiet(s, thing) && git(&work, &["log", "--format=%s"]).lines().count() == 2);
    let shown = git(&work, &["show", "HEAD:src/payment.ts"]);
    assert_eq!(shown, "// One id for one cart, however often somebody presses.\n");
    assert!(fs::read_to_string(work.join("src/payment.ts")).unwrap().contains("randomUUID"), "the file stays whole");
    assert_eq!(s.window.ui.focused(), s.window.ui.get_element_by_id(&page_id(thing)));
    s.key(Key::Char('T'), NONE);
    s.types("Thank you");
    assert_eq!(s.window.nova.desk.paper(thing).text, "Thank you");
}

/// A job from before is opened by its own file, also when others came after it.
#[test]
fn an_older_job_shows_that_one_and_its_file_comes_into_sight() {
    let (mut s, thing, work) = begin(|_| ());
    let long: String = (0..200).map(|n| format!("const n{n} = {n}\\n")).collect();
    asks(&mut s, thing, &format!("edit long.ts {long}\nedit last.ts one\\n\nsay Second is done."), "Second is done.");
    // The talk has one line for a job. A file of it is asked for by whoever names it.
    let press = |s: &mut Screen, name: &str| {
        let desk = &s.window.nova.desk;
        let of = |row: nova_desk::Row| match row.is {
            nova_desk::Is::Files(all) if all.iter().any(|it| it.path.contains(name)) => Some(row.id.item),
            _ => None,
        };
        let item = (0..desk.rows(thing)).filter_map(|at| desk.row(thing, at)).find_map(of).unwrap();
        super::open(&mut s.window.nova, thing, item, Some(name));
        s.run(48.0);
    };
    press(&mut s, "last.ts");
    s.until("the end of the second change", |s| quiet(s, thing) && heard(s).contains(&"Added: one".into()));
    assert_eq!(pane(&s, thing).files().len(), 2);
    assert!(!heard(&s).contains(&"Added: const n0 = 0".into()), "only what is near the eye is drawn");
    // Going up through the long file its name stays over its lines.
    s.wheel(".ch-page", 1500.0);
    s.until("lines of the long file under its name", |s| {
        s.says(".ch-now").contains("long.ts") && heard(s).iter().any(|it| it.contains("const n1"))
    });
    press(&mut s, "payment.ts");
    s.until("the first change", |s| quiet(s, thing) && span(s, thing) == "This turn");
    let files: Vec<_> = pane(&s, thing).files().iter().map(|f| f.path.as_str()).collect();
    assert_eq!(files, ["src/pay.ts", "src/payment.ts", "made.log"]);
    // Somebody else writes there, and it shows once the window is in front again.
    fs::write(work.join("last.ts"), "two\n").unwrap();
    assert_eq!(menu(&mut s, thing, "span"), ["This turn", "Last turn", "Uncommitted", "Branch"]);
    s.choose("Uncommitted");
    s.until("all that is not committed", |s| quiet(s, thing) && pane(s, thing).files().len() == 5);
    fs::write(work.join("new.ts"), "three\n").unwrap();
    super::back(&mut s.window.nova);
    s.until("one more", |s| quiet(s, thing) && pane(s, thing).files().len() == 6);
}

/// The name of the next file is never under the one that stays: it moves that one out.
#[test]
fn the_next_name_moves_out_the_one_that_stays() {
    let (mut s, thing, _) = begin(|_| ());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    s.window.ui.set_viewport(1000.0, 420.0, 2.0);
    s.run(64.0);
    let top = {
        let page = s.one(".ch-page");
        s.window.ui.rect(page).raw().y
    };
    let next = |s: &mut Screen| {
        let row = pane(s, thing).rows.heads[1];
        let list = s.one(".ch-rows");
        s.window.ui.item_element(list, row).map(|it| s.window.ui.rect(it).raw().y - top)
    };
    let mut met = 0;
    for _ in 0..400 {
        s.wheel(".ch-page", 7.0);
        let Some(comes) = next(&mut s).filter(|y| *y < 36.0) else { continue };
        if comes <= 0.0 {
            break;
        }
        met += 1;
        assert!(s.says(".ch-now").starts_with("pay.ts"));
        let stays = s.one(".ch-now .ch-file");
        let r = s.window.ui.rect(stays).raw();
        assert!((r.y + r.h - top - comes).abs() < 0.6, "it ends at {} and the next begins at {comes}", r.y + r.h - top);
    }
    assert!(met >= 3, "it was met on its way {met} times");
    assert!(s.says(".ch-now").starts_with("payment.ts"));
    let stays = s.one(".ch-now .ch-file");
    assert_eq!(s.window.ui.rect(stays).raw().y, top);
}

const PULL: &str = "https://example.com/shop/pull/7";
const JOB_PAGE: &str = "https://example.com/shop/actions/runs/5/job/91";

/// GitHub is a file beside the engine. It has a pull request with two talks about lines, a word to all, and four checks. One
/// failed in a job of its own, and two more pull requests are open.
fn github(data: &Path) {
    let said = |who: &str, words: &str| {
        let hunk = format!(
            "@@ -1 +1 @@\n+{}",
            if words.starts_with("Why") {
                "  const done = await charge(cart.total, { id: cart.payment })"
            } else {
                "  gone()"
            }
        );
        json!({"id": words, "author": {"login": who}, "body": words, "createdAt": "2026-12-23T09:00:00Z", "diffHunk": hunk, "url": format!("{PULL}#{}", words.len())})
    };
    let talk = |id: &str, line: u32, words: &str| {
        json!({"id": id, "path": "src/pay.ts", "line": line, "diffSide": "RIGHT", "viewerCanReply": true, "viewerCanResolve": true, "viewerCanUnresolve": true,
            "isResolved": false, "comments": {"totalCount": 1, "nodes": [said("sam", words)]}})
    };
    let check = |name: &str, end: &str| json!({"__typename": "CheckRun", "name": name, "status": if end.is_empty() { "IN_PROGRESS" } else { "COMPLETED" }, "conclusion": end, "detailsUrl": format!("https://example.com/run/{name}"), "title": "3 failed"});
    let mut test = check("test", "FAILURE");
    test["detailsUrl"] = JOB_PAGE.into();
    let checks = json!([check("lint", "SUCCESS"), test, check("mac", ""), check("docs", "SKIPPED")]);
    let pull = json!({"url": PULL, "number": 7, "title": "Pay once", "state": "OPEN", "headRefName": "pay", "baseRefName": "main",
        "commits": {"nodes": [{"commit": {"statusCheckRollup": {"contexts": {"totalCount": 4, "nodes": checks}}}}]},
        "reviews": {"totalCount": 0, "nodes": []}, "comments": {"totalCount": 1, "nodes": [said("ada", "Is there a test for two presses?")]},
        "reviewThreads": {"totalCount": 2, "nodes": [talk("T1", 24, "Why is the id made by the cart?"), talk("T2", 90, "This went.")]}});
    let log: String = (1..40).map(|n| format!("ok {n} price\n")).collect();
    let log = format!(
        "##[group]Run npm test\n##[endgroup]\n{log}not ok 40 two presses\nexpected 1 payment, got 2\n##[error]Process completed with exit code 1."
    );
    let open = |number: u32, title: &str, from: &str, into: &str, end: &str| {
        json!({"url": format!("https://example.com/shop/pull/{number}"), "number": number, "title": title, "state": "OPEN", "headRefName": from, "baseRefName": into, "isDraft": number == 9,
            "statusCheckRollup": [check("test", end)]})
    };
    let all = json!([
        open(9, "Dark mode", "dark", "main", "SUCCESS"),
        open(8, "Say what was paid", "receipt", "pay", ""),
        open(7, "Pay once", "pay", "main", "FAILURE")
    ]);
    fs::write(data.join("gh.json"), json!({"data": {}, "pulls": [pull], "open": all, "logs": {"91": log}}).to_string())
        .unwrap();
}

fn on_a_branch(work: &Path) {
    far(work);
    git(work, &["switch", "-q", "-c", "pay"]);
}

/// Names of what stands in the page, in its order.
fn stands(s: &Screen, thing: ThingId) -> Vec<Row> {
    pane(s, thing).rows.all.iter().filter(|row| !matches!(row, Row::Line(..) | Row::Air(..))).copied().collect()
}

/// What went to GitHub.
fn went(s: &Screen) -> String {
    fs::read_to_string(s.folder().join("gh.log")).unwrap_or_default()
}

#[test]
fn a_pull_request_is_read_where_its_lines_are_and_answered_with_what_the_agent_says() {
    let (mut s, thing, _) = begin_on(Screen::with(github), on_a_branch);
    s.to_changes("pay.ts");
    s.until("the pull request", |s| quiet(s, thing) && !s.all(".ch-pull").is_empty() && heard(s).len() > 5);
    from_the_top(&mut s);
    assert_eq!(s.says(".ch-page .ch-pull"), "Pay once#71 check failedAsk agent to fix");
    assert_eq!(
        stands(&s, thing)[..7],
        [Row::Pull, Row::Check(1), Row::Talk(0), Row::Seen, Row::File(0), Row::Talk(2), Row::Talk(1)]
    );
    // Right under the line that it is about, though that lies elsewhere here than there.
    let (code, card) = (line(&s, "id: cart.payment"), s.all(".ch-talk")[2]);
    let ([_, y, _, h], [_, under, ..]) = (s.rect(code), s.rect(card));
    assert!((y + h - under).abs() < 0.6, "{} and {under}", y + h);
    assert!(s.window.ui.text_content(card).starts_with("sam"));
    assert!(
        s.window.ui.text_content(s.all(".ch-talk")[1]).starts_with("gone()sam"),
        "a line that is gone says what it was"
    );
    // The checks by name, first the one that failed. A press goes to its page.
    assert_eq!(menu(&mut s, thing, "checks"), ["testFailed", "macRunning", "lintPassed", "docsSkipped"]);
    let first = s.all(".pop:not(.closing) .mi")[0];
    s.press_with(first, PointerButton::Primary);
    assert_eq!(s.window.nova.went, [JOB_PAGE]);
    // An agent looks into all of it. What stands in my box stays there.
    s.window.nova.act(|d| d.typed(thing, "half a thought"));
    s.press(&format!("#changes-hand-{thing}"));
    s.until("the agent has it", |s| {
        s.all(".bubble").iter().any(|it| s.window.ui.text_content(*it).contains("Why is the id made"))
    });
    assert_eq!(s.window.nova.desk.paper(thing).text, "half a thought");
    // This one reads all of it aloud, word by word.
    s.until("it works", |s| s.window.nova.desk.running().contains(&thing));
    s.window.nova.act(|d| d.stop(thing));
    s.until("it was stopped", |s| !s.window.nova.desk.running().contains(&thing));
    s.window.nova.act(|d| d.typed(thing, ""));
    s.press(&format!("#{}", box_id(thing)));
    asks(
        &mut s,
        thing,
        "say 1. There is one now.\\n2. The cart lives longer than the page.\\n3. It went on purpose.",
        "on purpose",
    );
    s.until("it was looked at again", |s| quiet(s, thing));
    assert_eq!(went(&s), "", "nothing goes out without a press");
    // Its words are there to be sent, and can be others.
    let does = |s: &mut Screen, i: usize, what: &str| {
        let card = s.all(".ch-page .ch-talk")[i];
        s.window.ui.scroll_into_view(card, stencil_ui::ScrollBlock::Center);
        s.run(400.0);
        let all = s.all(".ch-page .ch-talk .ch-does-it");
        let it = all
            .into_iter()
            .find(|it| s.window.ui.ancestors(*it).any(|it| it == card) && s.window.ui.text_content(*it) == what);
        let it = it.unwrap_or_else(|| panic!("no {what} in {}", s.window.ui.text_content(card)));
        s.press_with(it, PointerButton::Primary);
    };
    does(&mut s, 2, "Reply");
    s.run(48.0);
    let field = s.one(&format!("#changes-answer-{thing}"));
    assert_eq!(
        (s.window.ui.focused(), s.window.ui.input_value(field)),
        (Some(field), "The cart lives longer than the page.")
    );
    s.key(Key::Escape, NONE);
    s.run(48.0);
    assert!(s.all(".ch-writes").is_empty() && went(&s).is_empty());
    does(&mut s, 2, "Reply");
    s.types(" So it is one id.");
    s.key(Key::Enter, NONE);
    s.until("it is there", |s| quiet(s, thing) && s.says(".ch-page .ch-talk").contains("You"));
    assert_eq!(went(&s), "answer T1 The cart lives longer than the page. So it is one id.\n");
    assert!(s.all(".ch-writes").is_empty());
    does(&mut s, 2, "Resolve");
    s.until("it is settled", |s| quiet(s, thing) && s.all(".ch-page .ch-talk").len() == 2);
    assert!(s.says(".ch-page .ch-pull").contains("Show 1 resolved"));
    // To all.
    does(&mut s, 0, "Reply");
    s.key(Key::Enter, NONE);
    s.until("a word to all", |s| quiet(s, thing) && s.all(".ch-page .ch-talk").len() == 3);
    assert!(went(&s).ends_with("comment There is one now.\n"), "{}", went(&s));
}

/// What GitHub says from now on.
fn github_says(s: &Screen, does: impl FnOnce(&mut serde_json::Value)) {
    let file = s.folder().join("gh.json");
    let mut all = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    does(&mut all);
    fs::write(&file, all.to_string()).unwrap();
}

#[test]
fn why_a_check_failed_stands_there_goes_to_the_agent_and_it_runs_again() {
    let (mut s, thing, _) = begin_on(Screen::with(github), on_a_branch);
    s.to_changes("pay.ts");
    s.until("the end of its log", |s| quiet(s, thing) && s.says(".ch-check").contains("expected 1 payment, got 2"));
    let card = s.says(".ch-check");
    assert!(
        card.starts_with("testFailed3 failed") && card.contains("ok 30 price\n") && !card.contains("ok 2 price"),
        "{card}"
    );
    let does = |s: &mut Screen, what: &str| {
        let all = s.all(".ch-check .ch-does-it");
        let it = all
            .into_iter()
            .find(|it| s.window.ui.text_content(*it) == what)
            .unwrap_or_else(|| panic!("no {what} in {}", s.says(".ch-check")));
        s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Center);
        s.run(400.0);
        s.press_with(it, PointerButton::Primary);
        s.run(48.0);
    };
    does(&mut s, "Show more");
    assert!(s.says(".ch-check").contains("ok 2 price"));
    does(&mut s, "Show less");
    assert!(!s.says(".ch-check").contains("ok 2 price"));
    does(&mut s, "Open");
    assert_eq!(s.window.nova.went, [JOB_PAGE]);
    does(&mut s, "Ask agent to fix");
    let has = |s: &Screen, words: &str| s.all(".bubble").iter().any(|it| s.window.ui.text_content(*it).contains(words));
    // While it answers the talk goes along with its end, away from what is scrolled to.
    s.until("the agent has it", |s| has(s, "> ok 1 price") && s.window.nova.desk.running().is_empty());
    s.run(600.0);
    let more = s.all(".row-mine .under button").into_iter().find(|it| s.window.ui.text_content(*it) == "Show more");
    let more = more.expect("it is long, and folded");
    s.window.ui.scroll_into_view(more, stencil_ui::ScrollBlock::Center);
    s.run(400.0);
    s.press_with(more, PointerButton::Primary);
    s.run(300.0);
    let under = s.each(".row-mine .under button");
    assert!(under.iter().any(|it| it == "Show less"), "it opens: {under:?} at {:?}", s.rect(more));
    s.until("the agent has all of it", |s| has(s, "> ok 1 price") && has(s, "> expected 1 payment, got 2"));
    assert!(!has(&s, "Why is the id made"), "only this one was given");
    assert_eq!(went(&s), "", "nothing goes out without a press");
    does(&mut s, "Rerun");
    s.until("it runs", |s| {
        quiet(s, thing) && s.all(".ch-check").is_empty() && s.says(".ch-page .ch-pull").contains("2 checks running")
    });
    assert_eq!(went(&s), "rerun 91\n");
}

/// The bar has the next step, up to the merge. What stood there a moment ago is not mistaken for it.
#[test]
fn after_the_push_comes_the_merge_of_what_is_shown_and_only_when_github_would() {
    let (mut s, thing, work) = begin_on(Screen::with(github), on_a_branch);
    s.to_changes("pay.ts");
    s.until("the pull request", |s| quiet(s, thing) && !s.all(".ch-pull").is_empty());
    github_says(&s, |it| {
        it["pulls"][0]["mergeStateStatus"] = "CLEAN".into();
        it["pulls"][0]["repository"] = json!({"viewerPermission": "WRITE", "viewerDefaultMergeMethod": "SQUASH"});
    });
    presses(&mut s, "commit", thing);
    s.until("it is there", |s| quiet(s, thing) && !s.all(&format!("#changes-see-{thing}")).is_empty());
    assert!(s.all(&format!("#changes-next-{thing}")).is_empty(), "GitHub speaks of another commit than the one here");
    let head = git(&work, &["rev-parse", "HEAD"]).trim().to_owned();
    github_says(&s, |it| it["pulls"][0]["headRefOid"] = head.clone().into());
    s.jump(91.0);
    s.until("the next step", |s| !s.all(&format!("#changes-next-{thing}")).is_empty());
    assert!(s.says(".ch-bar").starts_with("Into mainpayMerge"), "{}", s.says(".ch-bar"));
    presses(&mut s, "next", thing);
    s.run(400.0);
    // The engine works in real time, so nothing may even be on its way.
    assert!(
        pane(&s, thing).doing.is_none() && !went(&s).contains("merge"),
        "that press was for what stood there before"
    );
    s.run(1_000.0);
    presses(&mut s, "next", thing);
    s.until("it is merged", |s| quiet(s, thing) && s.says(".ch-page .ch-pull").contains("Merged"));
    assert!(went(&s).ends_with(&format!("merge {PULL} --squash --match-head-commit {head}\n")), "{}", went(&s));
    assert!(!s.all(&format!("#changes-see-{thing}")).is_empty() && s.all(".ch-check").is_empty());
}

#[test]
fn what_else_is_open_is_one_press_away_and_leads_to_who_works_on_it() {
    let (mut s, thing, _) = begin_on(Screen::with(github), on_a_branch);
    s.to_changes("pay.ts");
    s.until("the pull request", |s| quiet(s, thing) && !s.all(".ch-pull").is_empty());
    let all = menu(&mut s, thing, "span");
    let open = [
        "Dark mode#9, draft, 1 check passed",
        "Pay once#7, 1 check failed",
        "Say what was paid#8 on #7, 1 check running",
    ];
    assert_eq!(all[all.len() - 3..], open);
    s.choose(open[0]);
    assert_eq!(s.window.nova.went, ["https://example.com/shop/pull/9"], "nobody works on it here");
    assert_eq!(pane(&s, thing).span, Span::Last);
    menu(&mut s, thing, "span");
    s.choose(open[1]);
    s.until("all of its branch", |s| quiet(s, thing) && pane(s, thing).span == Span::Branch);
    // Another session on that branch, and somebody was in it last.
    let shop = s.window.nova.desk.thing(thing).unwrap().workspace;
    s.press("#new-tab");
    let new = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.choose_project(new, shop));
    asks(&mut s, new, "say Looked at the prices", "Looked at the prices");
    github_says(&s, |it| {
        it["open"][0]["title"] =
            "Take the address of a customer from the last order when they pay without an account".into()
    });
    super::show(&mut s.window.nova, thing, Span::Branch);
    s.until("who is on it", |s| quiet(s, thing) && pane(s, thing).pull.open.iter().any(|it| it.thing == Some(new)));
    let all = menu(&mut s, thing, "span");
    let name = s.window.nova.desk.thing(new).unwrap().name.clone();
    assert_eq!(all[all.len() - 2], format!("Pay once#7, 1 check failed, in \"{name}\""));
    assert_eq!(
        all[all.len() - 3],
        "Take the address of a customer from the last\u{2026}#9, draft, 1 check passed",
        "it fits into the window"
    );
    s.choose(&all[all.len() - 2]);
    s.until("the change in that session", |s| quiet(s, new) && pane(s, new).span == Span::Branch);
    assert_eq!(s.window.nova.desk.front(), View::Changes(new));
}

/// GitHub is asked again by itself, and what it cannot say does not take away what it said.
#[test]
fn checks_that_end_show_by_themselves_and_a_silence_takes_nothing_away() {
    let (mut s, thing, _) = begin_on(Screen::with(github), on_a_branch);
    s.to_changes("pay.ts");
    s.until("the pull request", |s| quiet(s, thing) && !s.all(".ch-pull").is_empty());
    let change = |s: &Screen, what: &str, to: &str| {
        let file = s.folder().join("gh.json");
        fs::write(&file, fs::read_to_string(&file).unwrap().replace(what, to)).unwrap();
    };
    change(&s, "FAILURE", "SUCCESS");
    s.run(500.0);
    assert!(s.says(".ch-page .ch-pull").contains("1 check failed"), "not every moment");
    s.jump(21.0);
    s.until("the next one that somebody waits for", |s| s.says(".ch-page .ch-pull").contains("1 check running"));
    change(&s, "\"data\":{}", "\"data\":{},\"does\":\"out\"");
    s.jump(21.0);
    s.until("why not", |s| {
        s.says(".ch-page .ch-pull").contains("May be out of date. GitHub CLI (gh) isn't signed in.")
    });
    assert!(s.says(".ch-page .ch-pull").contains("Pay once") && s.all(".ch-page .ch-talk").len() == 3);
}

/// A picture costs what is new in it, so no more rows are made than one sees, and a few.
#[test]
fn a_long_push_makes_few_more_rows_than_one_sees() {
    let long: String = (0..2_000).map(|n| format!("export const price{n} = total({n})\n")).collect();
    let (mut s, thing, _) = begin(|work| fs::write(work.join("prices.ts"), long).unwrap());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    menu(&mut s, thing, "span");
    s.choose("Uncommitted");
    s.until("all that is not committed", |s| {
        quiet(s, thing) && pane(s, thing).files().iter().any(|f| f.path == "prices.ts")
    });
    s.makes_few_rows(".ch-page", ".ch-rows");
}

/// How long a picture takes while one goes through a file of 50,000 new lines, without the graphics card:
/// `cargo test --release -- --ignored --exact --nocapture changes::tests::a_long_change_is_scrolled_in_time`
#[test]
#[ignore = "a measurement"]
fn a_long_change_is_scrolled_in_time() {
    let long: String =
        (0..50_000).map(|n| format!("export const price{n} = total({n}) // what it costs today\n")).collect();
    let (mut s, thing, _) = begin(|work| fs::write(work.join("prices.ts"), long).unwrap());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    menu(&mut s, thing, "span");
    s.choose("Uncommitted");
    s.until("all that is not committed", |s| {
        quiet(s, thing) && pane(s, thing).files().iter().any(|f| f.path == "prices.ts")
    });
    let page = s.one(".ch-page");
    let (x, y) = s.middle(page);
    let phase = stencil_ui::ScrollPhase::default();
    let mut all: Vec<f64> = (0..400)
        .map(|at| {
            let dy = if at % 2 == 0 { 700.0 } else { 2900.0 };
            let from = std::time::Instant::now();
            s.does(stencil_ui::InputEvent::Wheel {
                x,
                y,
                dx: 0.0,
                dy,
                precise: true,
                phase,
                momentum: phase,
                mods: NONE,
            });
            s.frame();
            from.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    let went = s.window.ui.node(page).scroll.y;
    all.sort_by(f64::total_cmp);
    println!(
        "400 pictures over {went} px: half under {:.2} ms, 99 of 100 under {:.2} ms, the longest {:.2} ms",
        all[200], all[396], all[399]
    );
    assert!(went.abs() > 100_000.0, "it went through it: {went}");
    s.until("its lines came", |s| quiet(s, thing) && heard(s).iter().any(|it| it.contains("export const price")));
    assert!(all[396] < 8.0);
}

/// Of a long one only what one comes back to stays with the window. The engine has the rest.
#[test]
fn a_comparison_that_nobody_looks_at_keeps_the_lines_that_one_comes_back_to() {
    use crate::lately::STAYS;
    let long: String = (0..4_000).map(|n| format!("export const price{n} = total({n})\n")).collect();
    let (mut s, thing, _) = begin(|work| fs::write(work.join("prices.ts"), long).unwrap());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    menu(&mut s, thing, "span");
    s.choose("Uncommitted");
    s.until("all that is not committed", |s| {
        quiet(s, thing) && pane(s, thing).files().iter().any(|f| f.path == "prices.ts")
    });
    let has = |s: &Screen| pane(s, thing).lines.values().flatten().flatten().count();
    for _ in 0..12 {
        s.wheel(".ch-page", 1_500.0);
        s.until("its lines", |s| quiet(s, thing));
    }
    let all = has(&s);
    assert!(all > 900, "{all}");
    let tab = s.window.nova.desk.tab().unwrap().id;
    let comes_back = |s: &mut Screen| {
        s.window.nova.act(|d| d.go_tab(tab));
        s.frame();
        let there: Vec<_> = s.all(".ch-code").into_iter().map(|it| s.window.ui.text_content(it)).collect();
        (s.window.ui.node(s.one(".ch-page")).scroll.y, there)
    };
    s.press("#new-tab");
    s.run(300.0);
    let was = comes_back(&mut s);
    assert!(was.1.len() > 10 && was.1.iter().all(|it| !it.is_empty()), "{was:?}");
    s.press("#new-tab");
    s.run(300.0);
    s.jump(STAYS - 5.0);
    assert_eq!(has(&s), all, "one was there a moment ago");
    s.jump(10.0);
    assert!(has(&s) <= 100, "{} of {all}", has(&s));
    let places: usize = pane(&s, thing).lines.values().map(Vec::capacity).sum();
    assert!(places + pane(&s, thing).rows.all.len() < 200, "{places}");
    assert_eq!(comes_back(&mut s), was, "the first picture");
    s.until("what stands below it", |s| quiet(s, thing) && has(s) > 200);
    assert_eq!(comes_back(&mut s), was, "and a moment later");
}

/// Nobody could bring its lines again. Those that went before say why they are not there.
#[test]
fn a_comparison_whose_computer_is_away_keeps_its_lines_and_says_which_come_later() {
    use crate::lately::STAYS;
    use crate::rest_tests::{apart, goes_away};
    const LATER: &str = "More lines load when Nova is back online";
    let long: String = (0..4_000).map(|n| format!("export const price{n} = total({n})\n")).collect();
    for rests in [false, true] {
        let (s, engine) = apart();
        let (mut s, thing, _) = begin_on(s, |work| fs::write(work.join("prices.ts"), &long).unwrap());
        s.to_changes("");
        did(&mut s, thing, ALL);
        menu(&mut s, thing, "span");
        s.choose("Uncommitted");
        s.until("all that is not committed", |s| {
            quiet(s, thing) && pane(s, thing).files().iter().any(|f| f.path == "prices.ts")
        });
        let down = |s: &mut Screen| {
            for _ in 0..4 {
                s.wheel(".ch-page", 1_500.0);
                s.run(300.0);
            }
        };
        down(&mut s);
        s.until("its lines", |s| quiet(s, thing));
        let tab = s.window.nova.desk.tab().unwrap().id;
        s.press("#new-tab");
        s.run(300.0);
        if rests {
            s.jump(STAYS + 5.0);
            goes_away(&mut s, engine);
        } else {
            goes_away(&mut s, engine);
            s.jump(STAYS + 5.0);
        }
        s.window.nova.act(|d| d.go_tab(tab));
        s.run(300.0);
        let empty = |s: &Screen| s.all(".ch-code").iter().any(|it| s.window.ui.text_content(*it).is_empty());
        assert!(!empty(&s) && s.all(".ch-lacks").is_empty(), "what one comes back to is there");
        down(&mut s);
        assert_eq!(empty(&s), rests);
        s.shot(&format!("comparison-away-{rests}"));
        assert_eq!(s.each(".ch-lacks"), if rests { vec![LATER] } else { vec![] });
    }
}

/// A comparison is kept as long as a tab has it, in sight or not. After that only what the person did there is.
#[test]
fn a_comparison_in_no_tab_is_let_go_and_comes_again_as_it_was_left() {
    let (mut s, thing, _) = begin(|_| ());
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let before = heard(&s);
    s.press(&format!("#changes-message-{thing}"));
    s.types(" by hand");
    let message = pane(&s, thing).message.clone();
    assert!(message.contains("by hand"), "{message}");
    // The side is hidden, or another tool stands in front of it: it is still there.
    s.press(".side-turns");
    s.run(300.0);
    assert!(s.all(".ch-page").is_empty() && pane(&s, thing).look.is_some());
    s.press(".side-turns");
    s.run(300.0);
    assert_eq!(heard(&s), before);
    // Its tab is closed, also while an answer is on its way.
    for asks in [false, true] {
        if asks {
            super::look(&mut s.window.nova, thing);
        }
        s.window.nova.act(|d| d.end_tool(View::Changes(thing)));
        s.until("no answer is on its way", |s| s.window.nova.see::<Asking>().asked.is_empty());
        s.run(300.0);
        let gone = pane(&s, thing);
        let stands = s.window.nova.desk.has_tab(View::Changes(thing));
        assert_eq!((stands, gone.look.is_none(), gone.lines.len()), (false, true, 0), "{asks}");
        s.to_changes("pay.ts");
        did(&mut s, thing, ALL);
        s.until("its lines", |s| heard(s) == before);
        assert_eq!(pane(&s, thing).message, message);
    }
}

/// Not only made, but within what the page shows of itself.
fn in_sight(s: &Screen, node: NodeId) -> bool {
    s.window.ui.visible_part(node).is_some_and(|[top, bottom]| bottom > top)
}

/// A line of code that one hears as this is in sight.
fn sees(s: &Screen, says: &str) -> bool {
    let label = |it| Some(s.window.ui.attr(it, "aria-label")?.text()?.contains(says));
    s.all(".ch-code[aria-label]").into_iter().any(|it| label(it) == Some(true) && in_sight(s, it))
}

/// How long it takes from the press until a change of 200 files, one of them with 10,000 lines, can be read: its new number and
/// the first lines, and further down those of another file once one is there. And then a
/// picture while one goes through it:
/// `cargo nextest run --run-ignored only --no-capture many_files_open_in_time`
#[test]
#[ignore = "a measurement"]
fn many_files_open_in_time() {
    let file = |n: usize, lines: usize, now: usize| -> String {
        (0..lines)
            .map(|i| {
                if i % 97 < 3 {
                    format!("    let price{i} = total({i} + {now});\n")
                } else {
                    format!("{}line {i} of file {n}\n", "  ".repeat(i % 5))
                }
            })
            .collect()
    };
    let write = |work: &Path, now| {
        (0..200).for_each(|n| {
            fs::write(work.join(format!("part{n}.rs")), file(n, if n == 7 { 10_000 } else { 300 }, now)).unwrap()
        })
    };
    let (mut s, thing, work) = begin(|work| {
        write(work, 0);
        git(work, &["add", "."]);
        git(work, &["commit", "-qm", "Many"]);
    });
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    menu(&mut s, thing, "span");
    s.choose("Uncommitted");
    s.until("the look at all that is not committed", |s| quiet(s, thing));
    let page = s.one(".ch-page");
    let (x, y) = s.middle(page);
    let wheel = |s: &mut Screen, dy: f32| {
        let phase = stencil_ui::ScrollPhase::default();
        s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: true, phase, momentum: phase, mods: NONE });
        s.frame();
    };
    let pay = fs::read_to_string(work.join("src/pay.ts")).unwrap();
    let (mut open, mut down) = (vec![], vec![]);
    let ms = |from: std::time::Instant| from.elapsed().as_secs_f64() * 1000.0;
    for now in 1..=8 {
        write(&work, now);
        // It stands on top, and is one line longer each time.
        let more: String = (0..now).map(|n| format!("const round{n} = {now}\n")).collect();
        fs::write(work.join("src/pay.ts"), more + &pay).unwrap();
        let number = s.says(".ch-line-top .ch-plus");
        let from = std::time::Instant::now();
        super::look(&mut s.window.nova, thing);
        s.until("the new number of lines over 200 files", |s| {
            pane(s, thing).files().len() >= 200 && s.says(".ch-line-top .ch-plus") != number
        });
        s.until("the first lines of pay.ts in sight", |s| sees(s, &format!("const round0 = {now}")));
        open.push(ms(from));
        s.until("the end of the look", |s| quiet(s, thing));
        let from = std::time::Instant::now();
        for _ in 0..200 {
            // One stands ready under the edge before it is seen.
            let part = |it: &NodeId| s.window.ui.text_content(*it).starts_with("part") && in_sight(&s, *it);
            if s.all(".ch-name").iter().any(part) {
                break;
            }
            wheel(&mut s, 200.0);
        }
        wheel(&mut s, 200.0);
        s.until("the lines of a part file in sight", |s| sees(s, &format!("+ {now})")));
        down.push(ms(from));
        wheel(&mut s, -1_000_000.0);
    }
    open.sort_by(f64::total_cmp);
    down.sort_by(f64::total_cmp);
    super::look(&mut s.window.nova, thing);
    s.until("the end of the last look", |s| quiet(s, thing));
    let began = s.window.ui.node(page).scroll.y;
    let mut all: Vec<f64> = (0..600)
        .map(|_| {
            let from = std::time::Instant::now();
            wheel(&mut s, 60.0);
            ms(from)
        })
        .collect();
    let went = (s.window.ui.node(page).scroll.y - began).abs();
    all.sort_by(f64::total_cmp);
    println!("OPEN: half under {:.0} ms, from {:.0} to {:.0}", open[4], open[0], open[7]);
    println!("DOWN to a part file: half under {:.0} ms, from {:.0} to {:.0}", down[4], down[0], down[7]);
    println!(
        "SCROLL 600 pictures over {went} px: half under {:.2} ms, 99 of 100 under {:.2} ms, the longest {:.2} ms",
        all[300], all[594], all[599]
    );
    assert!(went > 30_000.0, "it went through them: {went}");
}

/// What can be brought back stands over the pill. The button one presses next stays where it was.
#[test]
fn the_large_button_stays_in_its_place_when_a_part_was_undone() {
    let (mut s, thing, _) = begin(|_| ());
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let place = |s: &mut Screen| {
        let it = s.one(&format!("#changes-commit-{thing}"));
        s.rect(it)
    };
    let before = place(&mut s);
    s.key(Key::Down, NONE);
    s.key(Key::Down, NONE);
    s.key(Key::Delete, NONE);
    did(&mut s, thing, "1 of 4 changes reviewed");
    assert_eq!(s.says(".ch-back"), "DiscardedUndo");
    assert_eq!(place(&mut s), before);
}

/// Larger letters need more room: what goes beside each other is asked of the room there is for them.
#[test]
fn larger_letters_do_not_stand_in_two_columns_without_room() {
    let (mut s, thing, _) = begin(|_| ());
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    let two = |s: &Screen| !s.all(".ch-two").is_empty();
    let alone = |s: &mut Screen, wide: f32| {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        s.window.ui.rect(s.one(".changes")).raw().w
    };
    // The same room for the letters, before and after they grow.
    let small = alone(&mut s, 1800.0);
    let as_it_was = two(&s);
    assert!(!as_it_was, "{small}");
    s.window.nova.act(|d| {
        while d.size() < 150 {
            d.resize(1);
        }
    });
    let large = alone(&mut s, 1800.0 * 1.5);
    assert!(large > 1_000.0, "wide enough to be taken for room: {large}");
    assert_eq!(two(&s), as_it_was);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_copies() {
    let same = ("Price of the week", "cart.count() => cart.count() || 1");
    let (mut s, thing, _work) =
        copies(&[TESTS, ("Letter", "cart.open() => cart.open()\nedit report.txt findings"), same]);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.still("copies");
    s.press("[aria-label=\"Discard the copy of Letter\"]");
    s.still("copies-more");
    s.choose("Keep");
    assert_eq!(s.all(".helper").len(), 3, "what lies only there is not gone without a question");
    s.press("[aria-label=\"Review the changes by Tests\"]");
    s.until("its line", |s| !s.all(".ch-code").is_empty());
    s.still("copies-look");
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.window.ui.set_viewport(620.0, 700.0, 2.0);
    s.still("copies-narrow");
    s.press("[aria-label=\"Apply the changes by Tests\"]");
    s.watch();
    s.until("it is there", |s| s.each(".helper").concat().contains("1 file applied"));
    assert!(s.each(".helper").concat().contains("report.txt is only in its copy"));
    for width in [900, 1440] {
        s.window.ui.set_viewport(width as f32, 900.0, 2.0);
        s.still(&format!("helpers-{width}"));
    }
    s.window.ui.set_viewport(620.0, 700.0, 2.0);
    s.press("[aria-label=\"Apply the changes by Price of the week\"]");
    s.until("it clashes, and its helper left that", |s| !s.all(".calls-you").is_empty());
    // Nobody changes place under the pointer.
    s.over_nothing();
    s.run(300.0);
    assert!(s.says(".helper").starts_with("Price of the week"), "who needs the person stands first");
    s.still("copies-clash-narrow");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.still("copies-clash");
}

/// Not a check of looks: it leaves pictures for somebody to look at, in `NOVA_PICTURES`.
#[test]
#[ignore = "for somebody who looks"]
fn pictures_of_the_changes() {
    let (mut s, thing, _) = begin(far);
    let take = |s: &mut Screen, name: &str| {
        s.run(400.0);
        s.shot(&format!("changes-{name}"));
    };
    s.window.ui.set_viewport(1280.0, 800.0, 2.0);
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    menu(&mut s, thing, "where");
    take(&mut s, "where");
    s.choose("New branch");
    take(&mut s, "branch");
    s.types("fix/pay-once");
    s.key(Key::Enter, NONE);
    s.until("the branch", |s| quiet(s, thing) && s.says(&format!("#changes-where-{thing}")) == "fix/pay-once");
    let it = number(&s, "id: cart.payment");
    s.press_with(it, PointerButton::Primary);
    s.types("What if the page is opened twice?");
    take(&mut s, "writes");
    s.key(Key::Enter, NONE);
    let it = s.one(&format!("#changes-files-{thing}"));
    s.over(it);
    take(&mut s, "review");
    let it = line(&s, "cart.count() ?? 0");
    s.over(it);
    take(&mut s, "undo");
    menu(&mut s, thing, "span");
    take(&mut s, "span");
    s.key(Key::Escape, NONE);
    let name = s.all(".ch-page .ch-name")[0];
    s.press_with(name, PointerButton::Primary);
    s.press_with(name, PointerButton::Primary);
    s.key(Key::Down, NONE);
    s.key(Key::Delete, NONE);
    did(&mut s, thing, "1 of 4 changes reviewed");
    take(&mut s, "undone");
    s.key(Key::Enter, NONE);
    did(&mut s, thing, "2 of 4 changes reviewed");
    take(&mut s, "picked");
    s.press(&format!("#changes-message-{thing}"));
    take(&mut s, "message");
    s.key(Key::Escape, NONE);
    s.window.ui.set_viewport(2300.0, 1000.0, 2.0);
    take(&mut s, "wide");
    s.window.ui.set_viewport(1000.0, 800.0, 2.0);
    take(&mut s, "narrow");
    s.window.nova.act(|d| {
        while d.size() < 150 {
            d.resize(1);
        }
    });
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    take(&mut s, "150");
    s.window.ui.set_viewport(1280.0, 800.0, 2.0);
    s.window.nova.act(|d| {
        while d.size() > 100 {
            d.resize(-1);
        }
    });
    presses(&mut s, "commit", thing);
    s.until("it was sent", |s| quiet(s, thing) && pane(s, thing).sent.is_none());
    take(&mut s, "committed");
}

/// The pull request in its session: as it comes, with an answer being written, and its checks.
#[test]
#[ignore = "for somebody who looks"]
fn pictures_of_the_pull_request() {
    let (mut s, thing, work) = begin_on(Screen::with(github), on_a_branch);
    s.to_changes("pay.ts");
    s.until("the pull request", |s| quiet(s, thing) && s.says(".ch-check").contains("got 2") && heard(s).len() > 5);
    s.window.ui.set_viewport(1280.0, 800.0, 2.0);
    let take = |s: &mut Screen, name: &str| {
        s.run(400.0);
        s.shot(&format!("pull-{name}"));
    };
    take(&mut s, "review");
    menu(&mut s, thing, "checks");
    take(&mut s, "checks");
    s.key(Key::Escape, NONE);
    s.run(400.0);
    menu(&mut s, thing, "span");
    take(&mut s, "others");
    s.key(Key::Escape, NONE);
    s.run(400.0);
    let answer = s.all(".ch-page .ch-does-it").into_iter().find(|it| s.window.ui.text_content(*it) == "Reply").unwrap();
    s.press_with(answer, PointerButton::Primary);
    s.types("There is one now: two presses at once, one payment.");
    take(&mut s, "answer");
    s.key(Key::Escape, NONE);
    presses(&mut s, "commit", thing);
    s.until("it is there", |s| quiet(s, thing) && !s.all(&format!("#changes-see-{thing}")).is_empty());
    let head = git(&work, &["rev-parse", "HEAD"]).trim().to_owned();
    for (name, wide, state, more) in [
        ("merge", 1280.0, "CLEAN", json!({})),
        ("merge-narrow", 760.0, "CLEAN", json!({})),
        ("later-narrow", 760.0, "BLOCKED", json!({"viewerCanEnableAutoMerge": true})),
        ("waits", 1280.0, "BLOCKED", json!({"viewerCanDisableAutoMerge": true, "autoMergeRequest": {}})),
        ("draft", 1280.0, "BLOCKED", json!({"isDraft": true})),
    ] {
        github_says(&s, |it| {
            let it = it["pulls"][0].as_object_mut().unwrap();
            it.extend(json!({"headRefOid": head, "mergeStateStatus": state, "repository": {"viewerPermission": "WRITE", "viewerDefaultMergeMethod": "SQUASH"}}).as_object().unwrap().clone());
            it.extend(more.as_object().unwrap().clone());
            if state == "CLEAN" {
                it["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"][1]["conclusion"] =
                    "SUCCESS".into();
                it["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"][2]["conclusion"] =
                    "SUCCESS".into();
                it["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"][2]["status"] =
                    "COMPLETED".into();
            }
        });
        s.window.ui.set_viewport(wide, 800.0, 2.0);
        s.jump(91.0);
        s.until(name, |s| quiet(s, thing) && !s.all(&format!("#changes-next-{thing}")).is_empty());
        s.run(1_200.0);
        take(&mut s, name);
    }
    // A bad day: three red checks, one with a line without a gap, one of another service, one whose log is gone, and 50 open.
    let long = "Take the address of a customer from the last order when they pay without an account and never ask them for it twice";
    github_says(&s, |it| {
        let test = it["pulls"][0]["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"][1].clone();
        let job = |name: &str, id: u32| {
            let mut it = test.clone();
            (it["name"], it["conclusion"], it["detailsUrl"]) =
                (name.into(), "FAILURE".into(), format!("https://example.com/shop/actions/runs/5/job/{id}").into());
            it
        };
        let other = json!({"__typename": "StatusContext", "context": "ci/checkout-and-payments/preview-deployment-of-every-commit", "state": "ERROR", "targetUrl": "https://example.com/deploy", "description": long});
        let nodes = json!([job("end-to-end (macos-latest, node 26, shard 11 of 12)", 92), job("lint", 93), other]);
        it["pulls"][0]["isDraft"] = false.into();
        it["pulls"][0]["title"] = long.into();
        it["pulls"][0]["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"] =
            json!({"totalCount": 3, "nodes": nodes});
        let line = "abcdef0123456789".repeat(30);
        it["logs"]["92"] = format!(
            "##[group]Run npm test\n##[endgroup]\n{}not ok {line}\n##[error]Process completed with exit code 1.",
            "ok\n".repeat(3000)
        )
        .into();
        let open = it["open"][1].clone();
        let all = (0..50).map(|n| {
            let mut it = open.clone();
            (it["number"], it["title"], it["headRefName"]) =
                ((n + 1200).into(), format!("{long}, part {n}").into(), format!("part-{n}").into());
            it["baseRefName"] = if n % 3 == 0 { "main".into() } else { format!("part-{}", n - 1).into() };
            it["mergeable"] = if n % 4 == 0 { "CONFLICTING".into() } else { "MERGEABLE".into() };
            it
        });
        it["open"] = all.collect();
    });
    for (name, wide) in [("worst", 1280.0), ("worst-narrow", 760.0)] {
        s.window.ui.set_viewport(wide, 800.0, 2.0);
        super::look_far(&mut s.window.nova, thing);
        s.until(name, |s| {
            quiet(s, thing) && stands(s, thing).iter().filter(|it| matches!(it, Row::Check(_))).count() == 3
        });
        take(&mut s, name);
    }
    menu(&mut s, thing, "span");
    take(&mut s, "worst-others");
}

/// The same with what is hard to draw: long names, a long branch, a line without a gap, a letter of several signs.
#[test]
#[ignore = "for somebody who looks"]
fn pictures_of_the_worst() {
    let folder = PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the pictures"));
    let (mut s, thing, work) = begin(|work| {
        far(work);
        git(work, &["switch", "-q", "-c", "feature/customers-who-press-twice-and-pay-only-once-even-offline"]);
    });
    let deep = "packages/checkout-and-payments/src/components/confirmation";
    fs::create_dir_all(work.join(deep)).unwrap();
    let long = format!("export const token = '{}'", "abcdef0123456789".repeat(20));
    fs::write(work.join(deep).join("CustomerPaymentConfirmationDialogWithReceipt.stories.tsx"), long).unwrap();
    fs::write(work.join("\u{4ed8}\u{6b3e}.md"), "\u{4ed8}\u{6b3e}\u{4e00}\u{6b21} \u{1f469}\u{200d}\u{1f4bb}\n\ttab\n")
        .unwrap();
    fs::write(work.join("empty.txt"), "").unwrap();
    s.to_changes("pay.ts");
    s.until("the last turn", |s| quiet(s, thing));
    s.window.ui.set_viewport(1000.0, 800.0, 2.0);
    presses(&mut s, "span", thing);
    s.choose("Uncommitted");
    s.until("all of it", |s| quiet(s, thing) && pane(s, thing).files().len() == 6);
    for name in ["Customer", "\u{4ed8}"] {
        s.until(name, |s| quiet(s, thing));
        let at = pane(&s, thing).files().iter().position(|f| f.path.contains(name)).unwrap();
        let row = pane(&s, thing).rows.heads[at];
        let list = s.one(".ch-rows");
        s.window.ui.reveal_item(list, row, stencil_ui::ScrollBlock::Start);
        s.run(400.0);
        let it = number(&s, if name == "Customer" { "export const token" } else { "tab" });
        s.press_with(it, PointerButton::Primary);
        s.types("Bartholomew.Fitzgerald@northwind-industries-holdings.example.com asks whether this has to be here, and whether anybody but the tests ever reads it.");
        s.run(400.0);
        s.picture(&folder.join(format!("worst-{}.png", name.len())));
        s.key(Key::Enter, NONE);
        s.run(48.0);
    }
}

#[test]
fn opening_a_pull_request_sends_the_branch_i_just_pushed_once() {
    let s = Screen::with(|data| fs::write(data.join("gh.json"), r#"{"data":{},"pulls":[]}"#).unwrap());
    let (mut s, thing, work) = begin_on(s, on_a_branch);
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    assert_eq!(commits(&s, thing), "Commit and push");
    presses(&mut s, "commit", thing);
    s.until("the offer", |s| quiet(s, thing) && !s.all(&format!("#changes-publish-{thing}")).is_empty());
    assert_eq!(there(&work, "main"), "First\n");
    assert_eq!(there(&work, "pay").lines().count(), 2);
    let file = s.folder().join("gh.json");
    let requests = || serde_json::from_slice::<serde_json::Value>(&fs::read(&file).unwrap()).unwrap()["pulls"].clone();
    assert_eq!(requests(), json!([]));
    presses(&mut s, "publish", thing);
    s.until("the request", |s| quiet(s, thing) && !s.all(".ch-pull").is_empty());
    let all = requests();
    assert_eq!(all.as_array().unwrap().len(), 1);
    assert_eq!(all[0]["headRefName"], "pay");
    assert_eq!(all[0]["baseRefName"], "main");
    assert_eq!(all[0]["state"], "OPEN");
}

#[test]
fn a_folder_without_a_history_gets_one_where_one_would_commit() {
    let job = "say I write the page and its style.\nedit index.html <h1>Flowers</h1>\nedit style.css h1 { color: red }\nsay It is there.";
    let (mut s, thing, work) =
        begin_with(Screen::new(), |work| fs::remove_dir_all(work.join(".git")).unwrap(), job, "It is there.");
    s.window.nova.act(|d| d.go(View::Changes(thing)));
    s.until("why not", |s| s.says(".ch-bar").contains("a Git repository yet"));
    s.shots("changes-no-history", &[(1440.0, 900.0)], 300.0);
    s.window.ui.set_viewport(1100.0, 900.0, 1.0);
    s.run(300.0);
    let start = s.one(&format!("#changes-start-{thing}"));
    let ([_, y, _, h], [_, at, _, high]) = (s.rect(s.one(".ch-says")), s.rect(start));
    assert!(
        h > 50.0 && (y + h / 2.0 - at - high / 2.0).abs() < 1.0,
        "in the middle of two lines: {y} {h}, {at} {high}"
    );
    s.press(&format!("#changes-start-{thing}"));
    s.until("it has one", |s| !s.says(".ch-bar").contains("a Git repository yet"));
    assert!(work.join(".git").is_dir());
    s.window.ui.set_viewport(1100.0, 300.0, 1.0);
    s.run(200.0);
    // That they are new says already in which files it is.
    assert_eq!(s.each(".ch-fact"), ["Newindex.html, style.css"]);
}

/// A Mac has none until somebody asks for it, and "install it" alone tells nobody how.
#[test]
fn a_computer_without_git_can_bring_it() {
    let (mut s, thing, _) = begin(|_| ());
    s.to_changes("pay.ts");
    s.until("the steps", |s| quiet(s, thing));
    let pane = s.window.nova.my::<super::Changes>().panes.get_mut(&thing).unwrap();
    *pane = super::Pane { trouble: Some(nova_model::NO_GIT.into()), ..Default::default() };
    s.run(100.0);
    assert_eq!(s.says(".ch-none"), "Git isn't installed on this computer, so Nova can't show changes.Install Git");
    let [button, all] = ["#bring-git", ".ch-none"].map(|it| s.all(it)[0]).map(|it| s.rect(it)[2]);
    assert!(button < all / 2.0, "a button is as wide as its words");
    super::back(&mut s.window.nova);
    s.until("it was looked at again", |s| quiet(s, thing) && s.all("#bring-git").is_empty());
}

/// The files that are new stood in two lines, first as new and then as those it is in.
#[test]
fn a_file_that_is_new_is_named_once_in_its_step() {
    let (mut s, thing, _) = begin(|_| ());
    s.to_changes("pay.ts");
    s.until("the steps", |s| quiet(s, thing));
    low(&mut s);
    let facts = s.each(".ch-fact");
    assert!(
        facts.iter().any(|it| it.starts_with("Newpayment.ts, paymentId")) && facts.contains(&"Inpay.ts".into()),
        "{facts:?}"
    );
    assert!(!facts.contains(&"Inpayment.ts".into()), "{facts:?}");
}

/// The hour of somebody who works all day in it, in its order: eight sessions, two that wait, a page, a terminal, 40 files
/// that changed and a plan. At three widths, and once more one step larger.
#[test]
#[ignore = "for somebody who looks"]
fn pictures_of_a_day() {
    use nova_model::{Kind, Profile};
    let mut files = String::new();
    for n in 0..38 {
        let (at, name) = (
            ["src/cart", "src/bank", "src/orders/history", "tests", "docs"][n % 5],
            ["total", "round", "receipt", "address", "shipping", "refund", "discount", "currency"][n % 8],
        );
        files += &format!(
            "edit {at}/{name}-{n}.ts {}\n",
            (0..n % 7 + 1)
                .map(|it| format!("export const {name}{it} = round({it}{n})"))
                .collect::<Vec<_>>()
                .join("\\n")
        );
    }
    let job = format!(
        "called Round all prices the same way\n{JOB}\n{files}say All prices are rounded once now, in one place. I looked at every page that shows one, and all tests pass."
    );
    let (mut s, thing, _) = begin_with(Screen::new(), |_| (), &job, "All prices are");
    s.asks_first();
    let project = s.window.nova.desk.thing(thing).unwrap().workspace;
    let new = |s: &mut Screen, words: &str| {
        s.press("#new-tab");
        s.run(100.0);
        let count = s.window.nova.desk.tabs().len();
        s.say(words);
        s.until("its session", |s| {
            s.window
                .nova
                .here()
                .is_some_and(|id| s.window.nova.desk.thing(id).is_some_and(|it| it.line.len() + it.name.len() > 12))
                && s.window.nova.desk.tabs().len() >= count
        });
        s.run(200.0);
        let id = s.window.nova.here().unwrap();
        s.window.nova.act(|d| d.move_to(id, project));
        id
    };
    let choose = new(
        &mut s,
        "called Refund rules for gifts\nsay I read the terms of the shop and how three others do it.\nchoose Who gets the money back when a gift is returned? The giver: as the bank wants it, Who returns it: as a voucher, Nobody",
    );
    let clear = new(
        &mut s,
        "called Clear out old builds\nsay They take 14 GB, and nothing uses them.\nask rm -r builds/2026-0[1-9]*",
    );
    let works = new(
        &mut s,
        "called Weekly prices of all shops\nplan Read the lists, Compare with last week, Write the table\nsay I go through the lists of the shops one after the other.\nread lists/north.csv, lists/south.csv\nran npm test => 12 passed\nrun npm run compare -- --week 51\nwait",
    );
    new(&mut s, "called Search by colour\nsay One finds a jacket by its colour now, also with a slip in the word.");
    new(
        &mut s,
        "called Letters to customers\nsay The letter is written. It says in four sentences what changes for them and from when.",
    );
    new(
        &mut s,
        "called Slow checkout on phones\nsay It waits for the map, which nobody sees there.\nfail The tests stopped: the disk is full",
    );
    let plan = json!({"title": "Open the shop on Sundays too", "why": "People ask for it every week, and the bakery next door is open as well.", "steps": [
        {"words": "say Open from 11 to 16", "needs": [], "folder": "hours", "helper": true}, {"words": "sleep 60000", "needs": [], "folder": "page", "helper": true},
        {"words": "Try it as somebody who has never been here: order something for a Sunday, and call it off again.", "needs": [1, 2]},
        {"words": "Tell everybody", "done": "The letter is written and nobody has got it yet"}]});
    let sunday = new(&mut s, &format!("called Open on Sundays\ntool plan {plan}"));
    s.until("the plan", |s| s.window.nova.desk.plan(sunday).is_some());
    s.until("only one works", |s| s.window.nova.desk.running().iter().all(|it| [works, choose, clear].contains(it)));
    for larger in ["", "-larger"] {
        if !larger.is_empty() {
            s.window.nova.act(|d| d.resize(1));
        }
        let shot = |s: &mut Screen, name: &str, open: &dyn Fn(&mut Screen)| {
            for (wide, high) in [(1440.0, 900.0), (1100.0, 760.0), (900.0, 700.0)] {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.run(300.0);
                open(s);
                s.run(700.0);
                s.shot(&format!("day-{name}-{wide}{larger}"));
            }
        };
        let go = |view: View| move |s: &mut Screen| s.window.nova.act(|d| d.go(view));
        shot(&mut s, "01-inbox", &go(View::Control));
        shot(&mut s, "02-asks", &go(View::Thing(choose)));
        shot(&mut s, "03-may", &go(View::Thing(clear)));
        shot(&mut s, "04-works", &go(View::Thing(works)));
        shot(&mut s, "05-done", &go(View::Thing(thing)));
        if larger.is_empty() {
            s.to_changes("pay.ts");
            s.until("the changes", |s| quiet(s, thing));
        }
        shot(&mut s, "06-changes", &|_| ());
        go(View::Thing(sunday))(&mut s);
        s.run(300.0);
        shot(&mut s, "07-plan", &|_| ());
        if larger.is_empty() {
            s.window.nova.act(|d| {
                let tab = d.new_tab(nova_desk::Strip::Browser);
                d.start(
                    tab,
                    Kind::Page { url: "https://shop.example/orders?day=1".into(), profile: Profile::Mine },
                    "Orders of today",
                );
            });
            s.run(300.0);
        }
        shot(&mut s, "08-page", &|s| {
            if let Some(page) =
                s.window.nova.desk.tabs().iter().find(|it| it.strip == nova_desk::Strip::Browser).map(|it| it.main)
            {
                go(page)(s)
            }
        });
        if larger.is_empty() {
            s.press("#new-tab");
            s.run(200.0);
            s.press("#new-terminal");
            s.run(1500.0);
        }
        let shell = s
            .window
            .nova
            .desk
            .tabs()
            .iter()
            .find_map(|it| {
                it.main.thing().filter(|id| {
                    s.window.nova.desk.thing(*id).is_some_and(|it| matches!(it.kind, Kind::Terminal { .. }))
                })
            })
            .unwrap();
        shot(&mut s, "09-terminal", &go(View::Thing(shell)));
        go(View::Thing(works))(&mut s);
        shot(&mut s, "10-find", &|s| {
            s.key(Key::Escape, NONE);
            s.run(300.0);
            s.key(Key::Char('k'), Modifiers { primary: true, ..NONE });
            s.types("price");
        });
        s.key(Key::Escape, NONE);
        shot(&mut s, "11-usage", &|s| {
            if !s.window.nova.desk.tabs().iter().any(|it| it.here && it.main == View::Usage) {
                s.press("#usage")
            }
        });
        shot(&mut s, "12-new", &|s| s.press("#new-tab"));
    }
}

/// In a narrow pane with a long branch stood "M", "Sho" and "S": what has no room for a word says none, and the branch gives way.
#[test]
fn a_long_branch_leaves_every_other_word_whole() {
    let (mut s, thing, _) = begin(|work| {
        git(work, &["switch", "-q", "-c", "feature/customers-who-press-twice-and-pay-only-once-even-offline"]);
    });
    s.to_changes("pay.ts");
    s.until("the last turn", |s| quiet(s, thing));
    presses(&mut s, "span", thing);
    s.choose("Uncommitted");
    s.until("all of it", |s| quiet(s, thing) && !s.all(".ch-message").is_empty());
    for wide in [1440.0, 1000.0, 860.0] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(400.0);
        let says = s.one(".ch-message");
        assert!(s.rect(says)[2] >= 64.0, "{:?} is no room for a message at {wide}", s.rect(says));
        if wide == 860.0 {
            assert!(s.all(".foot-under-box").is_empty(), "there the changes have the window for themselves");
            continue;
        }
        let folder = s.one(".foot-under-box .says-folder .fades");
        assert!(s.window.ui.max_scroll(folder).x < 1.0, "the folder is cut at {wide}");
        let (sign, name) = (s.one(".foot-under-box .says-computers"), s.one(".foot-under-box .says-computers .fades"));
        let ([x, y, w, h], [left, top, long, _]) = (s.rect(sign), s.rect(name));
        assert!(top >= y + h - 0.5 || left + long <= x + w + 8.5, "half of the computer's name is seen at {wide}");
        let [one, two] = [".says-computers", ".says-folder"].map(|it| {
            let sign = s.one(&format!(".foot-under-box {it} .ico"));
            s.middle(sign).1
        });
        assert!((one - two).abs() <= 0.5, "both signs stand on one line at {wide}: {one} and {two}");
    }
}

/// "fix/pay-onc" stood there beside an empty message.
#[test]
fn the_name_of_a_branch_is_whole_as_long_as_it_fits() {
    let (mut s, thing, _) = begin(|work| {
        far(work);
        git(work, &["switch", "-q", "-c", "fix/pay-once"]);
    });
    s.to_changes("pay.ts");
    did(&mut s, thing, ALL);
    assert_eq!(commits(&s, thing), "Commit and push", "beside the longest button");
    let where_to = format!("#changes-where-{thing}");
    for wide in [1440.0, 1000.0, 860.0] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(400.0);
        let name = s.one(&format!("{where_to} .fades"));
        let letters = s.window.ui.children(name)[0];
        let [from, to] = [0, "fix/pay-once".len()].map(|at| stencil_ui::TextPos::new(&s.window.ui, letters, at));
        let end = s.window.ui.text_rects(from, to).iter().map(|it| it.x + it.w).fold(0.0, f32::max);
        let [x, _, w, _] = s.rect(name);
        s.shot(&format!("branch-{wide}"));
        // Its last 22 fade.
        assert!(end <= x + w - 21.0, "the branch is cut at {wide}: its letters end at {end}, and it at {}", x + w);
    }
}

/// The page of one thread without an engine: what it asks and does is answered here.
mod alone {
    use nova_model::changes::{
        AskChanges, CanCommit, DoChanges, FileChange, GoesOut, GotChanges, Kept, Look, Part, Span,
    };
    use nova_model::{
        Act, ActId, Down, Got, Host, HostId, ItemId, Kind, No, NoCode, Outcome, PROTOCOL, Row, RunId, StartId,
    };
    use nova_model::{Thing, ThingId, WorkspaceId};

    use super::super::{Asking, Changes, Pane, commit, done, got, keep, open_plan, welcome};
    use crate::nova::{HERE, Nova};

    struct Alone {
        nova: Nova,
        thing: ThingId,
        _folder: tempfile::TempDir,
    }

    impl Alone {
        fn new(pane: Pane) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let mut nova = Nova::alone(folder.path().into(), false).unwrap();
            nova.desk.link(HERE);
            let (name, system, version) = ("Shop".into(), "test".into(), "1".into());
            let host = Host { id: HostId::new(), name, system, laptop: false, made: None, version };
            let hello = Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() };
            nova.desk.hear(HERE, hello);
            let thing = ThingId::new();
            let row = Thing::new(thing, WorkspaceId::new(), Kind::Thread { pick: None }, "Till".into(), 1);
            nova.desk.hear(HERE, Down::Rows { rev: 1, rows: vec![Row::Thing(row)], anew: true });
            assert_eq!(nova.desk.road_of(thing), Some(HERE));
            nova.my::<Changes>().panes.insert(thing, pane);
            Self { nova, thing, _folder: folder }
        }

        fn pane(&self) -> &Pane {
            &self.nova.see::<Changes>().panes[&self.thing]
        }

        fn kept(&self) -> Vec<Kept> {
            self.pane().files().iter().flat_map(|it| &it.parts).map(|it| it.kept).collect()
        }

        /// What it does now.
        fn does(&self) -> Option<(ActId, DoChanges)> {
            let it = self.pane().doing.clone()?;
            if let Act::Changes(does) = it.act { Some((it.id, does)) } else { None }
        }

        fn looks(&self) -> Vec<u64> {
            let asked = &self.nova.see::<Asking>().asked;
            asked.iter().filter(|(_, it)| matches!(it.1, AskChanges::Look { .. })).map(|it| *it.0).collect()
        }

        fn shows(&mut self, look: &Look) {
            let all = self.looks();
            let [id] = all[..] else { panic!("{} looks are asked for", all.len()) };
            got(&mut self.nova, id, Ok(Got::Changes(GotChanges::Look(Box::new(look.clone())))));
        }
    }

    fn look() -> Look {
        let part = |id: &str| Part { id: id.into(), lines: 2, added: 2, ..Part::default() };
        let file = FileChange {
            id: "file".into(),
            path: "till.ts".into(),
            lines: 4,
            parts: vec![part("one"), part("two")],
            ..FileChange::default()
        };
        Look { id: "first".into(), count: 1, parts: 2, files: vec![file], ..Look::default() }
    }

    /// It shows as kept at once. The engine said no, looked again, found all as it was, and it stayed ticked for ever.
    #[test]
    fn what_the_engine_did_not_keep_is_not_shown_as_kept() {
        let mut it = Alone::new(Pane { look: Some(look().into()), ..Pane::default() });
        it.nova.my::<Changes>().panes.get_mut(&it.thing).unwrap().lay_out();
        for part in ["one", "two"] {
            keep(&mut it.nova, it.thing, part);
        }
        assert_eq!(it.kept(), [Kept::All, Kept::All], "at once");
        let (id, does) = it.does().unwrap();
        assert!(matches!(does, DoChanges::Keep { kept: true, .. }), "{does:?}");
        done(&mut it.nova, id, Outcome::No(No { code: NoCode::Failed, words: "The disk is full.".into() }));
        assert!(it.does().is_none(), "the second was meant for what the first would have left");
        it.shows(&look());
        assert_eq!((it.kept(), it.pane().trouble.as_deref()), (vec![Kept::No; 2], Some("The disk is full.")));
    }

    /// A whole plan, as it is before anything of it is picked.
    fn plan(end: ItemId, id: &str) -> Look {
        let commit = CanCommit {
            message: "Pay once".into(),
            no: Some("Nothing is picked yet.".into()),
            all: true,
            ..CanCommit::default()
        };
        Look { id: id.into(), span: Span::Job(RunId(end.0)), plan: true, commit, ..look() }
    }

    /// The engine has picked what is surely of the plan, and the look that shows it is still on its way. A press on "Commit" in that
    /// moment took everything that is shown, also what the person wrote by hand.
    #[test]
    fn a_press_before_the_picks_of_a_plan_are_seen_does_not_commit_everything() {
        let mut it = Alone::new(Pane::default());
        let (thing, end) = (it.thing, ItemId::new());
        open_plan(&mut it.nova, thing, end);
        it.shows(&plan(end, "first"));
        let (id, does) = it.does().unwrap();
        assert!(matches!(does, DoChanges::KeepOwn { .. }), "{does:?}");
        commit(&mut it.nova, thing);
        assert!(it.pane().queue.is_empty(), "while it picks a press does nothing");
        done(&mut it.nova, id, Outcome::Ok);
        commit(&mut it.nova, thing);
        let does = it.does().map(|it| it.1);
        assert!(!matches!(does, Some(DoChanges::CommitAll { .. })), "{does:?}");
    }

    /// The page still shows the plan before, and an answer about that one comes. It is not the one to pick from.
    #[test]
    fn of_two_plans_the_one_that_was_opened_is_picked() {
        let (one, two) = (ItemId::new(), ItemId::new());
        let was = plan(one, "one");
        let mut it = Alone::new(Pane { span: was.span, look: Some(was.into()), ..Pane::default() });
        let thing = it.thing;
        open_plan(&mut it.nova, thing, two);
        let id = 1 << 50;
        let asked = AskChanges::Lines { look: "one".into(), file: 0, from: 0, count: 2 };
        it.nova.my::<Asking>().asked.insert(id, (thing, asked));
        got(&mut it.nova, id, Ok(Got::Changes(GotChanges::Lines(vec![]))));
        it.shows(&plan(two, "two"));
        let does = it.does().map(|it| it.1);
        let is = Span::Job(RunId(two.0));
        assert!(matches!(&does, Some(DoChanges::KeepOwn { span, .. }) if *span == is), "{does:?}");
    }

    /// The commit was made, and the look that says what goes out was on its way when the link went. Nobody saw the page then,
    /// so nobody looked again, and the push never went.
    #[test]
    fn a_commit_goes_out_also_when_the_link_went_and_nobody_sees_the_page() {
        let mut it =
            Alone::new(Pane { look: Some(look().into()), sent: Some(vec![]), looking: true, ..Pane::default() });
        welcome(&mut it.nova, HERE);
        let out = GoesOut { head: "abc".into(), push: Some(vec!["Mend the till".into()]), ..GoesOut::default() };
        it.shows(&Look { id: "second".into(), out: Some(out), ..look() });
        let does = it.does().map(|it| it.1);
        assert!(matches!(&does, Some(DoChanges::Push { head, .. }) if head == "abc"), "{does:?}");
    }
}

/// Its head takes it along: another session gets the file, and the change stays as it is.
#[test]
fn a_changed_file_is_given_to_another_session() {
    let (mut s, thing, folder) = begin(|_| ());
    let other = crate::table::tests::begins(&mut s, "Till");
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(thing)));
    s.run(400.0);
    s.to_changes("pay.ts");
    s.until("the changed file", |s| !s.all(".ch-title").is_empty());
    s.run(300.0);
    let (head, row) = (s.all(".ch-title")[0], crate::table::tests::row_of(&s, other));
    let path = s.window.ui.attr(head, "title").unwrap().text().unwrap().into_owned();
    let (from, to) = (s.middle(head), s.middle(row));
    s.pulls(from, to);
    s.run(200.0);
    let given: Vec<_> = s.window.nova.desk.paper(other).files.iter().map(PathBuf::from).collect();
    assert_eq!(given, [folder.join(path)]);
}

/// Without a hand too, by the right button and by the keys.
#[test]
fn a_changed_file_is_given_by_its_menu() {
    let (mut s, thing, folder) = begin(|_| ());
    let other = crate::table::tests::begins(&mut s, "Till");
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(thing)));
    s.run(400.0);
    s.to_changes("pay.ts");
    s.until("the changed file", |s| !s.all(".ch-title").is_empty());
    s.run(300.0);
    let head = s.all(".ch-title")[0];
    let path = s.window.ui.attr(head, "title").unwrap().text().unwrap().into_owned();
    s.window.ui.focus(head);
    s.key(Key::F(10), Modifiers { shift: true, ..Modifiers::default() });
    s.run(300.0);
    assert_eq!(s.each(".pop:not(.closing) .mi"), ["Open in tab", "Send to\u{2026}"]);
    s.choose("Send to\u{2026}");
    s.run(300.0);
    s.choose("Till");
    s.run(300.0);
    let given: Vec<_> = s.window.nova.desk.paper(other).files.iter().map(PathBuf::from).collect();
    assert_eq!(given, [folder.join(path)]);
}

/// Today each step of a plan says for itself what it changed, and nothing says it for all of them. At its end stands one line, and
/// what is read there is committed with one press, without what somebody else wrote into the same folder meanwhile.
#[test]
fn a_plan_ends_with_one_line_for_all_its_steps_and_is_read_and_committed_as_one() {
    let (mut s, thing, work) = begin_with(Screen::new(), |_| (), "say Hello", "Hello");
    let steps = [
        "edit src/pay.ts return cart.count() => return cart.count() ?? 0\nsay One",
        "quiet by-hand.txt what the person wrote meanwhile\\n\nedit src/id.ts export const id = 1\\n\nsay Two",
        "ran npm test => 49 passed\nsay All is well.",
    ];
    let steps: Vec<_> = steps.iter().map(|it| json!({ "words": it })).collect();
    s.say(&format!("tool plan {}", json!({"title": "Pay once", "steps": steps})));
    s.until("the plan", |s| s.window.nova.desk.plan(thing).is_some());
    s.until("the agent is done", |s| s.window.nova.desk.running().is_empty());
    s.window.nova.act(|d| d.go(View::Plan(thing)));
    s.run(300.0);
    s.press("#start-plan");
    s.until("the plan is through", |s| s.window.nova.desk.plan(thing).is_some_and(nova_model::plans::Plan::over));
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.until("one line for the plan", |s| s.says(".talk-rows").contains("3 steps in"));
    s.run(600.0);
    assert_eq!(s.all(".proof-line").len(), 1, "no step says it for itself any more: {}", s.text());
    let line = s.says(".proof-line");
    for says in ["49 tests passed", "in 2 files", "and 1 file that may have been changed by others"] {
        assert!(line.contains(says), "{says}: {line}");
    }
    s.shot("plan-through");

    s.press(".proof-lines");
    s.run(600.0);
    s.shot("plan-through-open");
    s.press(".proof-read");
    s.until("what is of the plan is picked", |s| {
        quiet(s, thing) && pane(s, thing).look.as_ref().is_some_and(|it| it.kept > 0)
    });
    s.run(300.0);
    s.shot("plan-to-commit");
    let look = pane(&s, thing).look.clone().unwrap();
    let kept = |f: &nova_model::changes::FileChange| f.parts.iter().any(|it| it.kept == nova_model::changes::Kept::All);
    let all: Vec<_> = look.files.iter().map(|it| (&*it.path, kept(it))).collect();
    assert_eq!(all, [("src/pay.ts", true), ("src/id.ts", true), ("by-hand.txt", false)]);
    assert_eq!(git(&work, &["log", "--format=%s"]).lines().count(), 1, "it was only opened");

    assert!(
        pane(&s, thing).message.starts_with("Pay once"),
        "it is called as the plan is: {}",
        pane(&s, thing).message
    );
    presses(&mut s, "commit", thing);
    s.until("the commit", |s| quiet(s, thing) && git(&work, &["log", "--format=%s"]).lines().count() == 2);
    let files = git(&work, &["show", "--name-only", "--format="]);
    assert_eq!(files.split_whitespace().collect::<Vec<_>>(), ["src/id.ts", "src/pay.ts"]);
    assert_eq!(git(&work, &["status", "--porcelain"]), "?? by-hand.txt\n");
}
