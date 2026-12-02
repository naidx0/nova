//! Import's From Gmail card: the person picks mail by a label, the last days or words to search for, Count says how
//! many mails match before any is read, and Import brings them into their own memory, each mail a note that says it
//! came from Gmail. With no server that has Gmail's tools, one button opens Tools to add one. The mail is read by Nova
//! through that server (`seq_shell::gmail_import`); a render with no store plays a sample mailbox.
use gpui::{div, App, AppContext as _, Div, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window};
use nova_data::seq_shell::gmail_import::{Counted, Imported, Pick, Source, CAP};
use nova_kit::controls::{pill_host, Button, ButtonKind, TextField};
use nova_kit::typeface::Role;
use nova_kit::u;

use super::ui::{brand, choice_of, open_section, row};

/// The days a pick can reach back, and their words: any time first.
pub const DAYS: [(Option<u32>, &str); 4] = [(None, "Any time"), (Some(7), "Last 7 days"), (Some(30), "Last 30 days"), (Some(90), "Last 90 days")];
/// The label menu's first word: no label.
pub const ANY_LABEL: &str = "Any label";

/// Where the card is.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Step {
    #[default]
    Pick,
    Counting,
    Counted(Counted),
    Importing(usize),
    Done(Imported),
    Failed(String),
}

#[derive(Default)]
struct State {
    labels: Option<Vec<String>>,
    reading: bool,
    label: Option<String>,
    days: Option<u32>,
    search: Option<Entity<TextField>>,
    step: Step,
}

impl gpui::Global for State {}

/// The sample mailbox a render plays: its labels, and what a count and an import come to.
pub const SAMPLE_LABELS: [&str; 3] = ["Clients", "Receipts", "Travel"];

fn sampled(cx: &App) -> bool {
    nova_data::api(cx).is_none()
}

/// Where the card is now.
pub fn step(cx: &mut App) -> Step {
    cx.default_global::<State>().step.clone()
}

/// Put the card at `s` (a render's staged state).
pub fn stage(s: Step, cx: &mut App) {
    cx.default_global::<State>().step = s;
}

fn set_step(s: Step, cx: &mut App) {
    stage(s, cx);
    cx.refresh_windows();
}

/// The server the import reads through: the sample's in a render.
fn source(cx: &mut App) -> Option<Source> {
    match nova_data::api(cx) {
        Some(api) => api.gmail_import_source().ok().flatten(),
        None => Some(Source { id: "gmail".into(), name: "Gmail".into() }),
    }
}

/// The mailbox's labels, read once off the UI thread (the sample's in a render).
fn labels(cx: &mut App) -> Vec<String> {
    let Some(api) = nova_data::api(cx) else { return SAMPLE_LABELS.map(String::from).to_vec() };
    let s = cx.default_global::<State>();
    if s.labels.is_none() && !s.reading {
        s.reading = true;
        let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(api.gmail_import_labels()) });
        cx.spawn(async move |cx| {
            let got = task.await.unwrap_or_default();
            cx.update(|cx| {
                let s = cx.default_global::<State>();
                (s.labels, s.reading) = (Some(got), false);
                cx.refresh_windows();
            });
        })
        .detach();
    }
    cx.default_global::<State>().labels.clone().unwrap_or_default()
}

fn search_field(cx: &mut App) -> Entity<TextField> {
    if let Some(f) = cx.default_global::<State>().search.clone() {
        return f;
    }
    let f = cx.new(|cx| TextField::new("Words to search for", Role::BODY, cx).pill());
    f.update(cx, |f, _| f.on_submit(|_, _, cx| count(cx)));
    cx.default_global::<State>().search = Some(f.clone());
    f
}

/// What the person picked, as the back end reads it.
pub fn pick(cx: &mut App) -> Pick {
    let words = cx.default_global::<State>().search.clone().map(|f| f.read(cx).text().trim().to_string()).filter(|w| !w.is_empty());
    let s = cx.default_global::<State>();
    Pick { label: s.label.clone(), search: words, days: s.days }
}

/// Count: how many mails the pick matches, reading none. The sample matches 42.
pub fn count(cx: &mut App) {
    let p = pick(cx);
    if let Err(e) = p.query() {
        return set_step(Step::Failed(e), cx);
    }
    let Some(api) = nova_data::api(cx) else {
        return set_step(Step::Counted(Counted { query: p.query().unwrap_or_default(), count: 42, capped: false }), cx);
    };
    set_step(Step::Counting, cx);
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(api.gmail_import_count(p)) });
    cx.spawn(async move |cx| {
        let got = task.await;
        cx.update(|cx| set_step(got.map_or_else(Step::Failed, Step::Counted), cx));
    })
    .detach();
}

/// Import what was counted. The sample adds 40 notes and finds 2 in memory already.
pub fn import(cx: &mut App) {
    let Step::Counted(c) = step(cx) else { return };
    let p = pick(cx);
    let Some(api) = nova_data::api(cx) else {
        return set_step(Step::Done(Imported { query: c.query, added: 40, kept: 2, failed: 0 }), cx);
    };
    set_step(Step::Importing(c.count), cx);
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(api.gmail_import_run(p)) });
    cx.spawn(async move |cx| {
        let got = task.await;
        cx.update(|cx| {
            if let Ok(d) = &got {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::done(added_words(d)), cx);
            }
            set_step(got.map_or_else(Step::Failed, Step::Done), cx);
        });
    })
    .detach();
}

/// A changed pick is counted again before anything imports.
fn repick(cx: &mut App, f: impl FnOnce(&mut State)) {
    f(cx.default_global::<State>());
    if !matches!(step(cx), Step::Counting | Step::Importing(_)) {
        set_step(Step::Pick, cx);
    }
}

/// What a count says.
pub fn counted_words(c: &Counted) -> String {
    match (c.count, c.capped) {
        (0, _) => "No mail matches.".into(),
        (_, true) => format!("More than {CAP} mails match. Import the newest {CAP} into your memory?"),
        (1, _) => "1 mail matches. Import it into your memory?".into(),
        (n, _) => format!("{n} mails match. Import them into your memory?"),
    }
}

/// What an import did.
pub fn added_words(d: &Imported) -> String {
    let added = match d.added {
        1 => "Added 1 note from Gmail.".to_string(),
        n => format!("Added {n} notes from Gmail."),
    };
    let kept = match d.kept {
        0 => String::new(),
        1 => " 1 was in your memory already.".into(),
        n => format!(" {n} were in your memory already."),
    };
    let failed = match d.failed {
        0 => String::new(),
        1 => " 1 could not be read.".into(),
        n => format!(" {n} could not be read."),
    };
    format!("{added}{kept}{failed}")
}

/// The card.
pub fn card(window: &mut Window, cx: &mut App) -> Div {
    let _ = window;
    let card = open_section("From Gmail", None, cx).debug_selector(|| "import-gmail".into());
    let gmail = |cx: &mut App| row("import-gmail-row", "Gmail").flush().lead(brand("gmail", 18., cx), 15., 44.).role(Role::BODY);
    let Some(src) = source(cx) else {
        let open = Button::setting("import-gmail-connect-btn", "Open Tools", ButtonKind::Secondary)
            .on_click(|_, w, cx| super::navigate(nova_shell::Route::SettingsPage("tools".into()), w, cx));
        let sub = "Add a server with Gmail's tools on Tools to bring your mail into memory.";
        return card.child(gmail(cx).sub(sub).right(div().debug_selector(|| "import-gmail-connect".into()).child(open)).last(true));
    };
    let (label, days, now) = {
        let s = cx.default_global::<State>();
        (s.label.clone(), s.days, s.step.clone())
    };
    let busy = matches!(now, Step::Counting | Step::Importing(_));
    let sub = if sampled(cx) { "Each mail becomes a note in your memory.".to_string() } else { format!("Through {}. Each mail becomes a note in your memory.", src.name) };
    let mut card = card.child(gmail(cx).sub(sub));
    // The pick: a label, how far back, words to search for, and Count.
    let names: Vec<SharedString> = std::iter::once(ANY_LABEL.to_string()).chain(labels(cx)).map(SharedString::from).collect();
    let label_pick = choice_of("import-gmail-label", label.clone().unwrap_or_else(|| ANY_LABEL.into()), names).on_pick(|v, w, cx| {
        repick(cx, |s| s.label = (v.as_ref() != ANY_LABEL).then(|| v.to_string()));
        w.refresh();
    });
    let day_word = DAYS.iter().find(|(d, _)| *d == days).map_or(DAYS[0].1, |(_, w)| *w);
    let days_pick = choice_of("import-gmail-days", day_word, DAYS.iter().map(|(_, w)| SharedString::from(*w)).collect()).on_pick(|v, w, cx| {
        repick(cx, |s| s.days = DAYS.iter().find(|(_, x)| *x == v.as_ref()).and_then(|(d, _)| *d));
        w.refresh();
    });
    let field = search_field(cx);
    let count_btn = Button::setting("import-gmail-count-btn", if matches!(now, Step::Counting) { "Counting" } else { "Count" }, ButtonKind::Secondary);
    let count_btn = if busy { count_btn.disabled() } else { count_btn.on_click(|_, _, cx| count(cx)) };
    let picks = div()
        .debug_selector(|| "import-gmail-pick".into())
        .px(u(super::ui::ROW_PAD))
        .py(u(nova_kit::units::sp_5))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(u(nova_kit::units::sp_4))
        .child(div().debug_selector(|| "import-gmail-label".into()).child(label_pick))
        .child(div().debug_selector(|| "import-gmail-days".into()).child(days_pick))
        .child(div().debug_selector(|| "import-gmail-search".into()).flex_1().min_w(u(160.)).child(pill_host(&field, None, false, cx)))
        .child(div().debug_selector(|| "import-gmail-count".into()).child(count_btn));
    card = card.child(picks);
    // What the count found, the yes, and what the import did.
    let line = |sel: &'static str, words: String, right: Option<gpui::AnyElement>| {
        div().debug_selector(move || sel.into()).child(row(sel, words).flush().role(Role::BODY).right(div().children(right)).last(true)).into_any_element()
    };
    let said = match now {
        Step::Pick | Step::Counting => None,
        Step::Counted(c) if c.count == 0 => Some(line("import-gmail-none", counted_words(&c), None)),
        Step::Counted(c) => {
            let yes = Button::setting("import-gmail-import-btn", "Import", ButtonKind::Primary).on_click(|_, _, cx| import(cx));
            Some(line("import-gmail-counted", counted_words(&c), Some(div().debug_selector(|| "import-gmail-import".into()).child(yes).into_any_element())))
        }
        Step::Importing(n) => {
            let words = if n == 1 { "Importing 1 mail".to_string() } else { format!("Importing {n} mails") };
            Some(line("import-gmail-importing", words, None))
        }
        Step::Done(d) => {
            let see = Button::setting("import-gmail-see-btn", "See in Memory", ButtonKind::Secondary).on_click(|_, w, cx| {
                crate::pages::memory::show_part(3, cx);
                super::navigate(nova_shell::sidebar::memory(), w, cx);
            });
            Some(line("import-gmail-done", added_words(&d), Some(div().debug_selector(|| "import-gmail-see".into()).child(see).into_any_element())))
        }
        Step::Failed(e) => Some(line("import-gmail-failed", e, None)),
    };
    card.children(said.map(|e| div().debug_selector(|| "import-gmail-said".into()).child(e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn import_page(cx: &mut gpui::TestAppContext) -> &mut gpui::VisualTestContext {
        cx.update(nova_kit::theme::init);
        let route = nova_shell::Route::SettingsPage("import".into());
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(1600.)));
        cx.run_until_parked();
        cx
    }

    fn press(cx: &mut gpui::VisualTestContext, sel: &'static str) {
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"));
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    /// Opens the choice under `sel` and picks its option `n`.
    fn choose(cx: &mut gpui::VisualTestContext, sel: &'static str, n: usize) {
        press(cx, sel);
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        let id = cx.update(|_, cx| nova_kit::overlays::open_id(cx)).unwrap_or_else(|| panic!("{sel}: its menu opened"));
        press(cx, format!("{id}-opt{n}").leak());
    }

    /// Import's From Gmail card counts before it reads: Count says how many mails match and offers Import; a changed
    /// pick takes the offer back until it is counted again; Import says what it added, and See in Memory opens the
    /// Requests that list it. (A render plays the sample mailbox.)
    #[gpui::test]
    fn gmail_counts_first_then_imports_and_says_what_it_added(cx: &mut gpui::TestAppContext) {
        let cx = import_page(cx);
        assert!(cx.debug_bounds("import-gmail").is_some(), "the From Gmail card is on Import");
        assert!(cx.debug_bounds("import-gmail-import").is_none(), "nothing to import before a count");
        choose(cx, "import-gmail-days", 1);
        assert_eq!(cx.update(|_, cx| pick(cx)), Pick { label: None, search: None, days: Some(7) });
        press(cx, "import-gmail-count");
        assert!(matches!(cx.update(|_, cx| step(cx)), Step::Counted(Counted { count: 42, .. })));
        assert!(cx.debug_bounds("import-gmail-counted").is_some() && cx.debug_bounds("import-gmail-import").is_some(), "the count and Import");
        choose(cx, "import-gmail-label", 1);
        assert_eq!(cx.update(|_, cx| pick(cx)).label.as_deref(), Some(SAMPLE_LABELS[0]));
        assert!(cx.debug_bounds("import-gmail-import").is_none(), "a new pick is counted again first");
        press(cx, "import-gmail-count");
        press(cx, "import-gmail-import");
        assert!(matches!(cx.update(|_, cx| step(cx)), Step::Done(Imported { added: 40, kept: 2, .. })));
        assert!(cx.debug_bounds("import-gmail-done").is_some());
        press(cx, "import-gmail-see");
        assert!(cx.debug_bounds("memory-requests").is_some(), "See in Memory opens Requests");
    }

    /// A pick of nothing says so instead of counting.
    #[gpui::test]
    fn a_count_of_nothing_picked_says_what_to_pick(cx: &mut gpui::TestAppContext) {
        let cx = import_page(cx);
        press(cx, "import-gmail-count");
        assert_eq!(cx.update(|_, cx| step(cx)), Step::Failed("Pick a label, a search or a number of days.".into()));
        assert!(cx.debug_bounds("import-gmail-failed").is_some());
    }

    #[test]
    fn a_count_and_an_import_say_what_they_found_and_did() {
        let c = |count, capped| counted_words(&Counted { query: "q".into(), count, capped });
        assert_eq!(c(0, false), "No mail matches.");
        assert_eq!(c(1, false), "1 mail matches. Import it into your memory?");
        assert_eq!(c(42, false), "42 mails match. Import them into your memory?");
        assert_eq!(c(CAP, true), format!("More than {CAP} mails match. Import the newest {CAP} into your memory?"));
        let d = |added, kept, failed| added_words(&Imported { query: "q".into(), added, kept, failed });
        assert_eq!(d(40, 2, 0), "Added 40 notes from Gmail. 2 were in your memory already.");
        assert_eq!(d(1, 0, 1), "Added 1 note from Gmail. 1 could not be read.");
        assert_eq!(d(0, 1, 0), "Added 0 notes from Gmail. 1 was in your memory already.");
    }
}
