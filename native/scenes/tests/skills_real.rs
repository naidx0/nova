//! Settings > Skills on the person's data, through the page itself: New skill opens the sheet, Save writes the
//! folder through `Api::skill_create` and the list picks the new skill; Remove asks once and takes the folder out
//! through `Api::skill_remove`; a Sequence skill has no Remove. The HOME the Api calls read is the throwaway one
//! each test makes, never the person's.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::Api;
use nova_scenes::pages::settings::state::{self, Ui};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use std::sync::Arc;

/// The cases share the process's HOME: one at a time.
static HOME: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// What these tests point at their own folders, put back as it was when each test ends (pass or panic), so a later test
/// in the same process never inherits a swept HOME (`cargo test --test-threads=1`).
const ENV: &[&str] = &["HOME", "USERPROFILE", "SEQUENCE_DATA"];

/// The HOME lock and the variables' guard, held for the whole test (the lock was dropped as `boot` returned).
type Held = (std::sync::MutexGuard<'static, ()>, nova_data::testing::EnvGuard);

/// A throwaway back end and a throwaway HOME: `skills::home_dir` reads the environment, so the Api's skill
/// writes land beside the throwaway store, never in the person's own `~/.claude`.
fn boot(cx: &mut TestAppContext, tag: &str) -> (Arc<Api>, std::path::PathBuf, Held) {
    let held: Held = (HOME.lock().unwrap_or_else(|e| e.into_inner()), nova_data::testing::EnvGuard::new(ENV));
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    let (home, data) = (booted.paths.home.clone(), booted.paths.data.clone());
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
    std::env::set_var("USERPROFILE", &home);
    std::env::set_var("SEQUENCE_DATA", &data);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
        cx.global_mut::<Ui>().reload();
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    (api, home, held)
}

fn skills(cx: &mut TestAppContext) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("skills".into()), Chrome::Mac));
    vcx.run_until_parked();
    (nova, vcx)
}

fn click(vcx: &mut VisualTestContext, sel: &'static str) {
    vcx.run_until_parked();
    let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    vcx.run_until_parked();
}

/// Runs the app until `done`: the Api calls finish on the shell's own runtime, so they land after the app has
/// parked. At most 5 s.
fn settle(vcx: &mut VisualTestContext, done: impl Fn(&mut VisualTestContext) -> bool) {
    for _ in 0..500 {
        vcx.run_until_parked();
        if done(vcx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the event never came");
}

/// [`settle`] for a drawn thing: `sel` has bounds within 5 s.
fn settle_drawn(vcx: &mut VisualTestContext, sel: &'static str) {
    settle(vcx, |vcx| vcx.debug_bounds(sel).is_some())
}

#[gpui::test]
fn new_skill_writes_the_folder_and_the_list_picks_it(cx: &mut TestAppContext) {
    let (_api, home, _held) = boot(cx, "skills-new");
    let (_nova, vcx) = skills(cx);
    assert!(vcx.debug_bounds("new-skill").is_some(), "New skill on the person's data");
    click(vcx, "new-skill");
    assert!(vcx.debug_bounds("skills-new-name").is_some(), "the sheet opens with the name field");

    // An empty name keeps Save off: pressing it files nothing and the sheet stays.
    click(vcx, "skills-new-save");
    assert!(vcx.debug_bounds("skills-new-name").is_some(), "the sheet stays open");
    assert!(!home.join(".claude").join("skills").exists(), "nothing was filed");

    // The name field has the keys as the sheet opens; the description takes a click like any field.
    vcx.simulate_input("Release drafter");
    click(vcx, "skills-new-line");
    vcx.simulate_input("Drafts release notes from merged PRs");
    click(vcx, "skills-new-save");
    let dir = home.join(".claude").join("skills").join("release-drafter");
    settle(vcx, |_| dir.join("SKILL.md").exists());
    let listed = |vcx: &mut VisualTestContext| vcx.update(|_, cx| cx.global::<Ui>().real.as_ref().unwrap().lists.skills.clone());
    settle(vcx, |vcx| listed(vcx).iter().any(|s| s.dir == "release-drafter"));
    // The sheet animates out (#1931): wait for its close to finish rather than reading the first frame after the save.
    settle(vcx, |vcx| {
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        vcx.debug_bounds("skills-new-save").is_none()
    });
    let (chosen, listed) = (vcx.update(|_, cx| cx.global::<Ui>().skill), listed(vcx));
    let at = listed.iter().position(|s| s.dir == "release-drafter").expect("the new skill is listed");
    assert_eq!(chosen, at, "the list picks it");
    assert_eq!(listed[at].scope_word(), "Yours");
    assert!(vcx.debug_bounds(format!("skill-row-{at}").leak()).is_some(), "its row draws");
}

/// A name the folder already has is refused by the back end, whose reason shows inside the sheet (no panic).
#[gpui::test]
fn a_duplicate_name_shows_the_back_ends_reason_in_the_sheet(cx: &mut TestAppContext) {
    let (_api, home, _held) = boot(cx, "skills-dup");
    let dir = home.join(".claude").join("skills").join("ship-recap");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("SKILL.md"), "---\nname: Ship recap\ndescription: From merged PRs\n---\nWrite them.\n").unwrap();
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let (_nova, vcx) = skills(cx);
    click(vcx, "new-skill");
    vcx.simulate_input("Ship recap");
    click(vcx, "skills-new-line");
    vcx.simulate_input("Drafts release notes");
    click(vcx, "skills-new-save");
    settle_drawn(vcx, "notice-skills-new-error");
    assert!(vcx.debug_bounds("skills-new-save").is_some(), "the sheet stays open on a refused save");
    assert_eq!(home.join(".claude").join("skills").join("ship-recap").read_dir().unwrap().count(), 1, "the folder is untouched");

    // A refused save is not the end: Save answers again and the reason comes back.
    click(vcx, "skills-new-save");
    settle_drawn(vcx, "notice-skills-new-error");
}

/// Remove on one of the person's skills: a confirm, then the folder goes and the list drops it. A Sequence
/// skill's panel has no Remove.
#[gpui::test]
fn remove_takes_a_skill_out_after_a_confirm(cx: &mut TestAppContext) {
    let (_api, home, _held) = boot(cx, "skills-remove");
    let dir = home.join(".claude").join("skills").join("ship-recap");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("SKILL.md"), "---\nname: Ship recap\ndescription: From merged PRs\n---\nWrite them.\n").unwrap();
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let (_nova, vcx) = skills(cx);

    // A Sequence skill first: its panel has a switch but no Remove.
    let seq = vcx.update(|_, cx| cx.global::<Ui>().real.as_ref().unwrap().lists.skills.iter().position(|s| s.scope == "sequence")).expect("a Sequence skill is listed");
    click(vcx, format!("skill-row-{seq}").leak());
    assert!(vcx.debug_bounds("skill-remove").is_none(), "Sequence's own skills have no Remove");

    let own = vcx.update(|_, cx| cx.global::<Ui>().real.as_ref().unwrap().lists.skills.iter().position(|s| s.dir == "ship-recap")).expect("the person's skill is listed");
    click(vcx, format!("skill-row-{own}").leak());
    click(vcx, "skill-remove");
    assert!(vcx.debug_bounds("skill-remove-confirm-ok").is_some(), "Remove asks first");
    assert!(dir.join("SKILL.md").exists(), "nothing is gone before the confirm");
    click(vcx, "skill-remove-confirm-ok");
    settle(vcx, |_| !dir.exists());
    // The reload lands on the window's thread after the folder goes.
    settle(vcx, |vcx| vcx.update(|_, cx| cx.global::<Ui>().real.as_ref().unwrap().lists.skills.iter().all(|s| s.dir != "ship-recap")));
    let listed = vcx.update(|_, cx| cx.global::<Ui>().real.as_ref().unwrap().lists.skills.clone());
    assert!(listed.iter().all(|s| s.dir != "ship-recap"), "the list drops it");
    assert!(vcx.debug_bounds("skill-remove").is_none(), "only Sequence's skills are left: no Remove");
}
