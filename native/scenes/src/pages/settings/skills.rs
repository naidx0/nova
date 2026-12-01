//! 612 Skills: category chips with counts, search, 3 columns of skill cards and the detail panel
//! of the chosen skill (steps and runs), which runs past the column as the reference draws it. On the person's data
//! the cards are their skills and Sequence's own (`skills::list_with_builtins`), the chips are All / On / Off, and the
//! panel's switch moves a skill in or out of the folder the agents read, New skill writes one there and Remove
//! takes it out.

use gpui::{div, App, AppContext, Div, ElementId, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{dialog, pill_tag, search_input, search_matches, search_query, Button, ButtonKind, NoticeRow, Segmented, StatusState, TextField};
use nova_kit::icons::icon;
use nova_kit::overlays::{self, Overlay, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_2, sp_4, sp_5, sp_6, sp_7, sp_8};

use super::data::{self, SKILLS, SKILL_FILTERS};
use super::real::{self, SkillRow};
use super::state::{ui, update};
use super::ui::{column, glyph, meta, tile};

/// Two columns of cards and the detail panel fill the 760 column (612 drew three columns running
/// past it, cut off at the window edge); cards are 114 tall with 14 padding so the text stays inside.
const CARD_W: f32 = 248.0;
const CARD_H: f32 = 114.0;
const PANEL_W: f32 = 240.0;
/// The person's skills: one row each in a list that scrolls by itself. Owner (Nov 5, image-4: "skills need more
/// spacing"): a 44 row with the name and its one-line description 12 apart, rows 8 apart.
pub const SKILL_ROW: f32 = 44.0;
pub const SKILL_NAME_GAP: f32 = 12.0;
pub const SKILL_ROW_GAP: f32 = 8.0;
const SKILL_LIST_H: f32 = 520.0;

/// Runs per day for the detail chart (612 "Runs").
const RUNS: [f32; 12] = [0.2, 0.35, 0.25, 0.55, 0.45, 0.8, 0.3, 0.6, 0.75, 1.0, 0.55, 0.62];

fn detail(i: usize, cx: &App) -> Div {
    let t = cx.theme();
    let s = &SKILLS[i];
    let steps: &[&str] = match s.name {
        "Page watch" => &["Open the page", "Compare with last copy", "Flag copy or layout changes", "Post a short note"],
        "Web research" => &["Search the web", "Read the best sources", "Cite each claim", "Post a summary"],
        _ => &["Read the input", "Do the work", "Post the result"],
    };
    let mut list = div().mt(u(sp_5)).flex().flex_col().gap(u(sp_5));
    for (n, step) in steps.iter().enumerate() {
        list = list.child(
            div()
                .flex()
                .items_center()
                .child(div().flex_none().w(u(24.)).child(label((n + 1).to_string(), Role::META, t.text3)))
                .child(label(*step, Role::BODY, t.text1)),
        );
    }
    let mut bars = div().mt(u(sp_5)).h(u(34.)).flex().items_end().gap(u(sp_2));
    for v in RUNS {
        bars = bars.child(div().w(u(15.)).h(u(6. + 28. * v)).rounded_t(u(2.)).bg(t.text3.opacity(0.7)));
    }
    div()
        .flex_none()
        .w(u(PANEL_W))
        .p(u(sp_8))
        .rounded(u(nova_kit::units::radius::CARD))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .flex()
        .flex_col()
        .child(div().flex().items_center().gap(u(sp_5)).child(icon(glyph(s.icon, "file-text"), 16., t.text1)).child(label(s.name, Role::SECTION_HEAD, t.text1)))
        .child(div().mt(u(sp_8)).child(meta("Steps", cx)))
        .child(list)
        .child(div().mt(u(sp_8)).child(meta("Runs", cx)))
        .child(bars)
        .child(meta("46 runs this month", cx).mt(u(sp_4)))
}

/// The search field's key, and what the list says when the words match no skill.
pub const SEARCH: &str = "skills";
pub const NO_MATCH: &str = "No skills match";

/// The chips on the person's data.
const REAL_FILTERS: [&str; 3] = ["All", "On", "Off"];

fn real_shown(all: &[SkillRow], filter: usize) -> Vec<usize> {
    (0..all.len()).filter(|&i| filter == 0 || (filter == 1) == all[i].enabled).collect()
}

fn real_page(all: Vec<SkillRow>, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let (filter, chosen) = (ui(cx).skill_filter.min(2), ui(cx).skill);
    let counts = (0..REAL_FILTERS.len()).map(|i| Some(SharedString::from(real_shown(&all, i).len().to_string())));
    let chips = Segmented::filter("skill-filter", REAL_FILTERS, filter).counts(counts).on_change(|i, w, cx| update(w, cx, |s| s.skill_filter = i));
    let bar = div().flex().items_center().justify_between().child(chips).child(search_input(SEARCH, "Search skills", cx).w(u(220.)));
    // The search words narrow the list by a skill's name or what it says it does.
    let q = search_query(SEARCH, cx);
    let shown: Vec<usize> = real_shown(&all, filter).into_iter().filter(|&i| search_matches(&q, &[all[i].name.as_ref(), all[i].line.as_ref()])).collect();
    let chosen = if shown.contains(&chosen) { chosen } else { shown.first().copied().unwrap_or(0) };
    // A list that scrolls on its own beside the panel, not a wall of cards (owner, Nov 5: "skills are very hard to
    // scroll").
    let mut list = div().flex().flex_col().gap(u(SKILL_ROW_GAP));
    for i in shown.iter().copied() {
        let s = &all[i];
        list = list.child(
            tile(ElementId::Name(format!("skill-{i}").into()), i == chosen, window, cx)
                .debug_selector(move || format!("skill-row-{i}"))
                .flex_none()
                .h(u(SKILL_ROW))
                .px(u(sp_7))
                .flex()
                .items_center()
                .gap(u(sp_5))
                .on_click(move |_, w, cx| update(w, cx, |st| st.skill = i))
                .child(icon("file-text", 14., t.text2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(u(SKILL_NAME_GAP))
                        .child(div().flex_none().debug_selector(move || format!("skill-name-{i}")).child(label(s.name.clone(), Role::NAME, t.text1)))
                        .child(nova_kit::typeface::clip_line(label(s.line.clone(), Role::SECONDARY, t.text3), 0.).flex_1().min_w_0().debug_selector(move || format!("skill-line-clip-{i}"))),
                )
                .child(meta(if s.enabled { "On" } else { "Off" }, cx).flex_none()),
        );
    }
    let grid = div()
        .id("skill-list")
        .flex_1()
        .min_w_0()
        .max_h(u(SKILL_LIST_H))
        .overflow_y_scroll()
        .child(list);
    let new = div()
        .debug_selector(|| "new-skill".into())
        .child(Button::setting("new-skill", "New skill", ButtonKind::Secondary).icon("plus").on_click(|_, w, cx| open_new(w, cx)));
    let col = column("Skills", Some(new.into_any_element()), cx).child(super::ui::lead(bar));
    let Some(s) = all.get(chosen).filter(|_| !shown.is_empty()).cloned() else {
        // No skills: the page's New skill alone (walk r6: no empty-state filler); a search that finds none
        // still says so.
        if q.is_empty() {
            return col;
        }
        return col.child(super::ui::lead(div().debug_selector(|| "skills-none".into()).h(u(240.)).child(nova_kit::controls::empty_state("file-text", NO_MATCH, None::<Button>, cx))));
    };
    // Sequence's own skills are always on: their switch draws without a handler.
    let toggle = {
        let s2 = s.clone();
        let t = nova_kit::controls::Toggle::new(ElementId::Name(format!("skill-on-{}", s.dir).into()), s.enabled);
        if s.scope == "sequence" {
            t
        } else {
            t.on_change(move |on, w, cx| {
                let e = ui(cx).real.as_ref().and_then(|r| real::skill_set(&r.home, &s2, on).err());
                update(w, cx, |st| st.reload());
                if let Some(e) = e {
                    nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not change that skill").detail(e), cx);
                }
            })
        }
    };
    // A skill of the person's can be removed after a confirm; Sequence's own are not on disk and stay.
    let remove = (s.scope != "sequence").then(|| {
        let (scope, dir, name) = (s.scope.clone(), s.dir.clone(), s.name.clone());
        div()
            .mt(u(sp_8))
            .debug_selector(|| "skill-remove".into())
            .child(Button::new("skill-remove", ButtonKind::Destructive).label("Remove").on_click(move |_, w, cx| {
                let (scope, dir) = (scope.clone(), dir.clone());
                overlays::context::confirm(
                    "skill-remove-confirm",
                    format!("Remove {name}?"),
                    Some("Its folder is deleted. This cannot be undone.".into()),
                    "Remove",
                    true,
                    move |_, cx| remove_skill(scope.clone(), dir.clone(), cx),
                    w,
                    cx,
                );
            }))
    });
    let panel = div()
        .flex_none()
        .w(u(PANEL_W))
        .p(u(sp_8))
        .rounded(u(nova_kit::units::radius::CARD))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .flex()
        .flex_col()
        .child(div().flex().items_center().gap(u(sp_5)).child(icon("file-text", 16., t.text1)).child(label(s.name.clone(), Role::SECTION_HEAD, t.text1)))
        .child(div().mt(u(sp_6)).text_size(u(Role::SECONDARY.size)).line_height(u(nova_kit::typeface::line_of(Role::SECONDARY))).text_color(t.text2).child(s.line.clone()))
        .child(div().mt(u(sp_8)).flex().items_center().justify_between().child(meta(s.scope_word(), cx)).child(toggle))
        .children(remove);
    col.child(div().mt(u(sp_7)).flex().items_start().gap(u(sp_7)).child(grid).child(panel))
}

pub fn page(window: &mut Window, cx: &mut App) -> Div {
    if let Some(all) = ui(cx).real.as_ref().map(|r| r.lists.skills.clone()) {
        return real_page(all, window, cx);
    }
    let t = cx.theme().clone();
    let (filter, chosen) = (ui(cx).skill_filter, ui(cx).skill);
    let counts = (0..SKILL_FILTERS.len()).map(|i| Some(SharedString::from(data::skills_for(i).len().to_string())));
    let chips = Segmented::filter("skill-filter", SKILL_FILTERS.iter().copied(), filter).counts(counts).on_change(|i, w, cx| update(w, cx, |s| s.skill_filter = i));
    let bar = div()
        .flex()
        .items_center()
        .justify_between()
        .child(chips)
        .child(search_input(SEARCH, "Search skills", cx).w(u(220.)));
    let q = search_query(SEARCH, cx);
    let shown: Vec<usize> = data::skills_for(filter).into_iter().filter(|&i| search_matches(&q, &[SKILLS[i].name, SKILLS[i].line, SKILLS[i].category])).collect();
    let mut grid = div().flex_none().w(u(CARD_W * 2. + 10.)).flex().flex_wrap().gap(u(sp_5));
    if shown.is_empty() {
        grid = grid.child(meta(NO_MATCH, cx));
    }
    for i in shown {
        let s = &SKILLS[i];
        grid = grid.child(
            tile(ElementId::Name(format!("skill-{i}").into()), i == chosen, window, cx)
                .w(u(CARD_W))
                .h(u(CARD_H))
                .p(u(sp_7))
                .flex()
                .flex_col()
                .on_click(move |_, w, cx| update(w, cx, |st| st.skill = i))
                .child(div().flex().items_center().gap(u(sp_5)).child(icon(glyph(s.icon, "file-text"), 16., t.text1)).child(label(s.name, Role::SECTION_HEAD, t.text1)))
                .child(div().w_full().mt(u(sp_5)).overflow_hidden().child(label(s.line, Role::SECONDARY, t.text3).whitespace_nowrap().text_ellipsis()))
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(u(sp_5))
                        .child(pill_tag(s.category, None, cx))
                        .child(div().flex_1().min_w_0().flex().justify_end().overflow_hidden().child(meta(s.users, cx).whitespace_nowrap().text_ellipsis())),
                ),
        );
    }
    // No skill editor yet: New skill draws inert (kit, no on_click).
    let new = Button::setting("new-skill", "New skill", nova_kit::controls::ButtonKind::Secondary).icon("plus");
    column("Skills", Some(new.into_any_element()), cx)
        .child(super::ui::lead(bar))
        .child(super::ui::lead(div().flex().items_start().gap(u(sp_7)).child(grid).child(detail(chosen, cx))))
}

/// One skills write off the window's thread (the Api call runs on the shell's runtime); `then` gets its result
/// back on the window's thread and the windows redraw.
fn skill_call<T: Send + 'static>(
    cx: &mut App,
    job: impl std::future::Future<Output = Result<T, String>> + Send + 'static,
    then: impl FnOnce(Result<T, String>, &mut App) + 'static,
) {
    let job = nova_data::seq_shell::rt::spawn(job);
    cx.spawn(async move |cx| {
        let r = job.await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| {
            then(r, cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// What the New skill sheet holds while it is open: its two fields, a refused save's reason (shown until the
/// next try) and whether Save is running, so a second press cannot file twice.
struct NewSkill {
    name: Entity<TextField>,
    line: Entity<TextField>,
    error: Option<SharedString>,
    saving: bool,
}

/// The New skill sheet's overlay id.
const NEW_SKILL: &str = "skills-new";

/// Save on the New skill sheet: the folder is written through `Api::skill_create` off the window's thread, then
/// the sheet closes, the list reads again and picks the new skill.
fn save_new(st: &Entity<NewSkill>, window: &mut Window, cx: &mut App) {
    let s = st.read(cx);
    let (name, line) = (s.name.read(cx).text().trim().to_string(), s.line.read(cx).text().trim().to_string());
    if name.is_empty() || s.saving {
        return;
    }
    st.update(cx, |s, _| (s.saving, s.error) = (true, None));
    window.refresh();
    let (handle, st2) = (window.window_handle(), st.clone());
    skill_call(
        cx,
        async move { nova_data::seq_shell::Api::skill_create(name, line, "user".into(), None).await },
        move |r, cx| match r {
            Ok(skill) => {
                _ = handle.update(cx, |_, w, cx| overlays::close(w, cx));
                let ui = cx.global_mut::<super::state::Ui>();
                ui.skill_filter = 0;
                ui.reload();
                if let Some(i) = ui.real.as_ref().and_then(|r| r.lists.skills.iter().position(|s| s.scope == "user" && s.dir == skill.dir)) {
                    ui.skill = i;
                }
            }
            Err(e) => st2.update(cx, |s, _| (s.saving, s.error) = (false, Some(e.into()))),
        },
    );
}

/// Remove on a chosen skill (its folder, on or off), through `Api::skill_remove` off the window's thread; the
/// list then reads again.
fn remove_skill(scope: String, dir: String, cx: &mut App) {
    skill_call(
        cx,
        async move { nova_data::seq_shell::Api::skill_remove(scope, dir, None).await },
        move |r, cx| match r {
            Ok(()) => {
                cx.global_mut::<super::state::Ui>().reload();
            }
            Err(e) => overlays::toast(Toast::error("Could not remove that skill").detail(e), cx),
        },
    );
}

/// New skill on the person's data: a small sheet (the name and the one line that says when agents should use
/// it), the name field focused. Save stays off while the name is empty; the back end's reason for a refused
/// save shows inside the sheet.
fn open_new(window: &mut Window, cx: &mut App) {
    let mk = |p: &'static str, cx: &mut App| cx.new(|cx| TextField::new(p, Role::BODY, cx));
    let (name, line) = (mk("Name", cx), mk("Description", cx));
    let st = cx.new(|_| NewSkill { name: name.clone(), line: line.clone(), error: None, saving: false });
    for f in [&name, &line] {
        let st = st.clone();
        f.update(cx, |f, _| {
            // Save's disabled state follows the name: the sheet redraws as it changes.
            f.on_change(|_, w, _| w.refresh());
            f.on_submit(move |_, w, cx| save_new(&st, w, cx));
        });
    }
    let sheet = Overlay::sheet(NEW_SKILL, 110., dialog::WIDTH, move |_, cx| {
        let s = st.read(cx);
        let (err, ok) = (s.error.clone(), !s.saving && !s.name.read(cx).text().trim().is_empty());
        let st2 = st.clone();
        let save = if ok {
            nova_kit::controls::card::primary("skills-new-save", "Save").on_click(move |_, w, cx| save_new(&st2, w, cx))
        } else {
            nova_kit::controls::card::primary("skills-new-save", "Save").disabled()
        };
        let body = dialog::body()
            .child(div().debug_selector(|| "skills-new-name".into()).child(dialog::field(&s.name, cx)))
            .child(div().debug_selector(|| "skills-new-line".into()).child(dialog::field(&s.line, cx)))
            .children(err.map(|e| NoticeRow::new("skills-new-error", StatusState::Bad, e).into_any_element()));
        let cancel = nova_kit::controls::card::quiet("skills-new-cancel", "Cancel").on_click(|_, w, cx| overlays::close(w, cx));
        let foot = dialog::foot("skills-new-foot", [("skills-new-cancel".to_string(), cancel)], Some(("skills-new-save".to_string(), save)));
        dialog::shell("skills-new", "New skill", None, body, foot, cx).into_any_element()
    });
    overlays::open(sheet, window, cx);
    window.focus(&name.focus_handle(cx), cx);
}

#[cfg(test)]
mod tests {
    struct SkillsProbe;

    impl gpui::Render for SkillsProbe {
        fn render(&mut self, w: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            let row = |name: &str| super::SkillRow { name: name.to_string().into(), line: "Gp".into(), scope: "sequence".into(), dir: "clip-probe".into(), enabled: true };
            super::real_page(vec![row("Probe"), row("Second")], w, cx)
        }
    }

    /// The Skills search is a field a person types in: its words narrow the list by name, and words in no skill say so.
    #[gpui::test]
    fn typing_in_the_skills_search_narrows_the_list(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| SkillsProbe);
        cx.run_until_parked();
        assert!(cx.debug_bounds("skill-row-0").is_some() && cx.debug_bounds("skill-row-1").is_some(), "both before a word is typed");
        let field = cx.debug_bounds("search-skills").expect("the search field");
        cx.simulate_click(field.center(), gpui::Modifiers::none());
        cx.simulate_input("sec");
        cx.run_until_parked();
        assert!(cx.debug_bounds("skill-row-0").is_none() && cx.debug_bounds("skill-row-1").is_some(), "only Second");
        cx.simulate_input("zzz");
        cx.run_until_parked();
        assert!(cx.debug_bounds("skill-row-1").is_none() && cx.debug_bounds("skills-none").is_some(), "none match, and the page says so");
    }

    #[gpui::test]
    fn skill_label_clips_at_the_ink_band(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| SkillsProbe);
        cx.run_until_parked();
        let clip = cx.debug_bounds("skill-line-clip-0").expect("skill description drawn");
        assert!(clip.size.height >= gpui::px(nova_kit::typeface::scaled(13.).ceil() + 2. * nova_kit::typeface::INK_OVERHANG));
    }

    /// T45 (owner, image-4: "skills need more spacing"): 44 rows, 8 between rows, the description 12 after the name.
    #[gpui::test]
    fn skill_rows_are_44_tall_8_apart_with_the_line_12_after_the_name(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| SkillsProbe);
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, id: &'static str| cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} drawn"));
        let (r0, r1, name, line) = (b(cx, "skill-row-0"), b(cx, "skill-row-1"), b(cx, "skill-name-0"), b(cx, "skill-line-clip-0"));
        let close = |a: gpui::Pixels, e: f32| (f32::from(a) - f32::from(nova_kit::units::u(e))).abs() < 0.5;
        assert!(close(r0.size.height, super::SKILL_ROW) && close(r1.size.height, super::SKILL_ROW), "{r0:?} {r1:?}");
        assert!(close(r1.top() - r0.bottom(), super::SKILL_ROW_GAP), "rows 8 apart: {r0:?} {r1:?}");
        assert!(close(line.left() - name.right(), super::SKILL_NAME_GAP), "line 12 after the name: {name:?} {line:?}");
    }
}
