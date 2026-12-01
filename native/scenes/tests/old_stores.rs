//! The app on stores an older build left (crates/core/tests/fixtures/old-stores: the schemas of real stores, with
//! neutral rows), upgraded as the app opens them: the app store at boot, the factory store `factory.json` names on the
//! first Home read. Every top-level page reads them with no error, every pilot shows wherever the person looks for one,
//! and a store that cannot be read shows one plain line with the raw SQL only in the hover detail. Never the person's
//! folders, never a real agent CLI.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{TestAppContext, VisualTestContext};
use nova_data::Api;
use nova_scenes::chat::data::ChatSource;
use nova_scenes::pages::home::{HomeState, Tab};
use nova_scenes::pages::settings::state::Ui;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

const PILOTS: [&str; 3] = ["Ada", "Bo", "Cy"];

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/core/tests/fixtures")
}

/// A store as an older build left it: a real schema (`old-stores/<schema>.sql`) with the neutral rows, then `extra`.
fn old_store(schema: &str, path: &Path, extra: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let c = rusqlite::Connection::open(path).unwrap();
    c.execute_batch(&std::fs::read_to_string(fixtures().join("old-stores").join(format!("{schema}.sql"))).unwrap()).unwrap();
    c.execute_batch(&std::fs::read_to_string(fixtures().join("old-store-rows.sql")).unwrap()).unwrap();
    c.execute_batch(extra).unwrap();
}

/// The app on an app store from `main` and a factory store from `factory` (each plus `factory_extra`), in a throwaway
/// folder.
fn app(cx: &mut TestAppContext, tag: &str, main: &str, factory: &str, factory_extra: &str) -> Arc<Api> {
    nova_data::testing::isolate();
    cx.executor().allow_parking();
    let root = std::env::temp_dir().join(format!("nova-old-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let paths = nova_data::Paths::under(&root);
    old_store(main, &paths.store.join("sequence.db"), "");
    let f = root.join("factory").join("sequence.db");
    old_store(factory, &f, factory_extra);
    std::fs::create_dir_all(&paths.data).unwrap();
    std::fs::write(paths.data.join("factory.json"), serde_json::json!({ "path": f }).to_string()).unwrap();
    let peers = nova_data::testing::mem_peers(&Default::default(), Arc::default(), Arc::default());
    let booted = nova_data::boot_with(paths, Some(Box::new(Vec::new)), peers, false).expect("an old app store opens (it is upgraded)");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn go(nova: &gpui::Entity<Nova>, cx: &mut VisualTestContext, route: Route) {
    cx.update(|_, cx| {
        nova.update(cx, |n, cx| {
            n.route = route;
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn toasts(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts().into_iter().map(|t| t.to_string()).collect())
}

/// Every top-level page (each Home view, Automations, Factory, every Settings page, the stored thread, each pilot's
/// DM), and the toasts each one raised.
fn visit_all(nova: &gpui::Entity<Nova>, vcx: &mut VisualTestContext) -> Vec<String> {
    let mut routes: Vec<(Route, Option<Tab>)> = Tab::ALL.iter().map(|t| (Route::Home, Some(*t))).collect();
    routes.extend([(Route::Automations, None), (Route::Factory, None), (Route::Channel("t1".into()), None)]);
    for (_, pages) in nova_scenes::pages::settings::GROUPS {
        routes.extend(pages.iter().map(|(slug, ..)| (Route::SettingsPage((*slug).into()), None)));
    }
    routes.extend(["ada", "bo", "cy"].map(|id| (Route::Dm(id.into()), None)));
    let mut raised = Vec::new();
    for (r, tab) in routes {
        go(nova, vcx, r.clone());
        if let Some(tab) = tab {
            vcx.update(|_, cx| cx.global_mut::<HomeState>().select(tab));
            go(nova, vcx, r.clone());
        }
        raised.extend(toasts(vcx).into_iter().map(|t| format!("{r:?} {tab:?}: {t}")));
    }
    raised
}

fn names<T>(list: &[T], f: impl Fn(&T) -> String) -> Vec<String> {
    list.iter().map(f).collect()
}

/// Every page on stores from `main` (the app store) and `factory`, then every pilot in each place the person looks.
fn every_page_and_every_pilot(cx: &mut TestAppContext, tag: &str, main: &str, factory: &str) {
    let api = app(cx, tag, main, factory, "");
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Win));
    vcx.run_until_parked();
    let raised = visit_all(&nova, vcx);
    assert!(raised.is_empty(), "{tag}: pages raised errors on the upgraded stores: {raised:#?}");

    go(&nova, vcx, Route::Home);
    let home = vcx.update(|_, cx| names(&cx.global::<HomeState>().pilots, |c| c.who.name().to_string()));
    assert_eq!(home, PILOTS, "{tag}: Home's Pilots card");
    go(&nova, vcx, Route::SettingsPage("pilots".into()));
    let (rows, defaults) = vcx.update(|_, cx| {
        let ui = cx.global::<Ui>();
        (names(&ui.pilots(), |c| c.name.to_string()), names(&ui.options("default_pilot"), |o| o.to_string()))
    });
    assert_eq!(rows, PILOTS, "{tag}: Settings > Pilots");
    assert_eq!(defaults[1..], PILOTS, "{tag}: the default pilot offers every pilot");
    // 394: group chats are Direct rows — the old store's "Launch" group reads after the pilots.
    assert_eq!(names(&nova_scenes::real::sidebar(&api).direct, |d| d.name.to_string()), ["Ada", "Bo", "Cy", "Launch"], "{tag}: the sidebar's direct rows");
    let at = nova_scenes::chat::real::Real(api.clone()).mentions();
    // T53: the channel calls @all and @here come first, then every Pilot (followed by lanes and settings).
    assert_eq!(names(&at[..2], |m| m.name.to_string()), ["all", "here"], "{tag}: the channel calls");
    assert_eq!(names(&at[2..2 + PILOTS.len()], |m| m.name.to_string()), PILOTS, "{tag}: the composer's @ list");
    cx.quit();
}

/// The person's shape on Nov 5: an app store upgraded from 39 and the factory store at 29.
#[gpui::test]
fn the_nov_5_stores_read_on_every_page_with_every_pilot(cx: &mut TestAppContext) {
    every_page_and_every_pilot(cx, "nov5", "v39", "v29");
}

/// The oldest schema kept, as the app store and as the factory store.
#[gpui::test]
fn the_oldest_stores_read_on_every_page_with_every_pilot(cx: &mut TestAppContext) {
    every_page_and_every_pilot(cx, "oldest", "v26", "v26");
}

/// A factory store that cannot be read (a column it lacks): Home says so in one plain line, never the raw SQL, and the
/// scan sees the toast it checks for.
#[gpui::test]
fn a_store_that_cannot_be_read_shows_one_plain_line(cx: &mut TestAppContext) {
    app(cx, "broken", "v39", "v39", "ALTER TABLE ticket_events DROP COLUMN to_status; PRAGMA user_version=40;");
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Win));
    vcx.run_until_parked();
    go(&nova, vcx, Route::Home);
    let raised = toasts(vcx);
    assert_eq!(raised, [nova_data::PLAIN_ERROR], "one plain line");
    assert!(!raised.iter().any(|t| t.contains("SELECT") || t.contains("no such")), "{raised:?}");
}
