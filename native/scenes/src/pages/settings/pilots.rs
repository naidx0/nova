//! 605 Pilots, 606 a pilot, 605b the pilot mark editor, 627 set up with a pilot. On the person's data the list,
//! each pilot's page and the defaults for new pilots come from the store (`real`): Pause, the mark, the role, the
//! model, the effort, the permissions, the sandbox, the spend limit, the instructions and the profile (done when, rules,
//! voice, memory, reviewer) save to the pilot's profile, and Export writes its .claude/agents file. New Pilot is the
//! one flow in `describe`.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::text_area::{AreaStyle, TextArea};
use nova_kit::controls::{pill_tag, Button, ButtonKind, Composer, ComposerConfig, Segmented};
use nova_kit::icons::icon;
use nova_kit::overlays::{self, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::{centered, u, ActiveTheme};

use super::data::{self, PilotRow};
use super::go;
use super::marks::{draw_mark, ink};
use super::real::{self, Detail};
use nova_kit::marks::{self, MarkSpec};
use nova_kit::units::{sp_10, sp_14, sp_3, sp_4, sp_8};
use super::state::{ui, update, Hire};
use super::ui::{brand, choice, choice_of, face, column, gap, line, meta, row, open_section, tile, Choice};
use super::marks::MarkEditor;
use crate::pages::home::platform::this_device_lower;

/// A Pilot row on the list, in px (1040: roomier, Grok bots).
pub const LIST_ROW_HEIGHT: f32 = super::ui::LIST_ROW;
/// Whether `slug` is a pilot New pilot has not made yet.
fn is_fresh(slug: &str, cx: &mut App) -> bool {
    slug == data::NEW_PILOT.slug && ui(cx).real.is_none() && !ui(cx).hired
}

/// Opens the mark editor on `slug`'s current mark (or a fresh grid for a new pilot).
fn edit_mark(slug: SharedString) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    move |e, w, cx| {
        let fresh = is_fresh(&slug, cx);
        let s2 = slug.clone();
        update(w, cx, |s| {
            s.mark = if fresh { MarkEditor::default() } else { MarkEditor::for_mark(s.mark_of(&s2)) };
            s.mark_slug = Some(s2);
        });
        go(format!("pilots/{slug}/mark"))(e, w, cx)
    }
}

/// The core refused a write: its reason is the line, in plain words (1033: never a bare "Could not save that").
fn refused(e: Option<String>, cx: &mut App) {
    if let Some(e) = e {
        let (line, raw) = nova_data::plain_error(&e);
        let toast = Toast::error(line);
        overlays::toast(if let Some(raw) = raw { toast.detail(raw) } else { toast }, cx);
    }
}

// The setup composer's drop under the steps.
const REPLY_TOP: f32 = 246.;
pub fn list(window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let list = ui(cx).pilots();
    super::team_file::open_staged(window, cx);
    // New pilot: one choice per step, its name, its look, then what it runs on. Export team and Import team sit on the
    // title's row above it, where they fit at the narrowest window.
    let new = Button::setting("new-pilot", "New Pilot", ButtonKind::Secondary).icon("plus").on_click(start_new);
    let new = div().debug_selector(|| "new-pilot".into()).child(new).into_any_element();
    let team = || Some(div().flex().items_center().gap(u(sp_4)).children(super::team_file::buttons(!list.is_empty())).into_any_element());
    let said = super::team_file::said(cx);
    // No Pilots: the section's add action alone.
    if list.is_empty() {
        return column("Pilots", team(), cx).children(said).child(super::ui::lead(super::ui::section_head("Your Pilots", Some(new), cx)));
    }
    let team = team();
    let mut yours = open_section("Your Pilots", Some(new), cx);
    let n = list.len();
    for (i, c) in list.into_iter().enumerate() {
        // The agent it runs on; its own model pick, when it has one, follows in muted text (council CM1).
        let logo_sel = format!("pilot-{}-logo", c.slug);
        let logo = div().flex_none().debug_selector(move || logo_sel).child(brand(c.provider, 12., cx));
        // The room the agent column has: from its start to the access words and chevron (`right` holds the 12 before
        // them). Where it cannot hold the agent's name (the narrowest window), the logo stands alone just before the
        // access words, whole at every width; otherwise the model gives way to an ellipsis first.
        let right = 12. + nova_kit::typeface::text_width(&c.permission, Role::META, window) + 10. + 16. + super::ui::ROW_PAD;
        let room = super::column_w() - (AGENT_X + super::ui::ROW_PAD) - right;
        let words = room >= 12. + 6. + nova_kit::typeface::text_width(&c.agent, Role::BODY, window);
        let agent_sel = format!("pilot-agent-{}", c.slug);
        let agent = if words {
            let mut agent = div().flex().items_center().min_w_0().gap(u(6.)).debug_selector(move || agent_sel);
            agent = agent.child(logo).child(label(c.agent.clone(), Role::BODY, t.text1).flex_none());
            // The model it really runs: its own pick, else its agent's default by name, never "Agent default".
            let model = if c.model.is_empty() || c.model.as_ref() == data::AGENT_DEFAULT { real::default_model(&real::agent_kind(&c.agent)) } else { c.model.clone() };
            if model.as_ref() != data::AGENT_DEFAULT {
                agent = agent.child(label(model.clone(), Role::BODY, t.text3).min_w_0().flex_shrink(100.).text_ellipsis());
            }
            agent
        } else {
            div().flex_none().debug_selector(move || agent_sel).child(logo)
        };
        let r = row(ElementId::Name(format!("pilot-{}", c.slug).into()), c.name.clone()).flush()
            .lead(face(&c.slug, nova_kit::controls::LEAD, t.card, cx), super::ui::LIST_PAD, super::ui::LIST_TITLE_X)
            .role(nova_kit::controls::item::ITEM_TITLE)
            .sub(c.status.clone());
        let r = if words { r.col_fill(AGENT_X, agent) } else { r.right(agent) };
        yours = yours.child(
            r
                .right(meta(c.permission.clone(), cx))
                .chevron()
                .height(super::ui::LIST_ROW)
                .last(i + 1 == n)
                .on_click(go(format!("pilots/{}", c.slug))),
        );
    }
    // The page shows the Pilots as they are; there are no defaults for new ones (a new
    // Pilot asks its mode, and its model is picked in its DM).
    column("Pilots", team, cx).children(said).child(super::ui::lead(yours))
}

/// Where the Pilots rows' agent column starts, aligned across rows.
const AGENT_X: f32 = 228.;

/// The brand key of an agent by its name ("Claude Code"): its logo.
fn agent_brand(word: &str) -> &'static str {
    let kind = real::agent_kind(word);
    if kind == "hermes" {
        return "hermes";
    }
    nova_kit::catalog::Provider::parse(&kind).map(data::brand_of).unwrap_or("more")
}

/// The agents the sample's Failover rows chain (the person's own chains come from `agent_failover_get`).
fn sample_chain(kind: &str) -> Vec<String> {
    match kind {
        // Gemini CLI is listed nowhere, so no sample chain holds it.
        "claude" => vec!["codex".into(), "grok".into()],
        "codex" => vec!["claude".into()],
        _ => Vec::new(),
    }
}

/// What a Failover row says while the app's failover switch is off, and while it is on with no chain chosen (a turn
/// then goes to whichever other agent is signed in).
pub const FAILOVER_OFF: &str = "Off";
pub const FAILOVER_ANY: &str = "Any other signed-in agent";

/// The Failover row's words for the agent named `word`: "Off" while the app's switch is off (Settings, Agents), else
/// its chain as "Claude Code → Codex", or "Any other signed-in agent" with none chosen. No agent reads "None".
pub fn failover_text(word: &str, cx: &mut App) -> String {
    if word == "None" {
        return "None".into();
    }
    let kind = real::agent_kind(word);
    let (on, chain) = match ui(cx).real.as_ref() {
        Some(r) => (r.api.failover_default_get().unwrap_or(false), r.api.agent_failover_get(kind.clone()).unwrap_or_default()),
        None => (ui(cx).store.get(super::data::MAIN, "agents.failover").on(), sample_chain(&kind)),
    };
    match (on, chain.is_empty()) {
        (false, _) => FAILOVER_OFF.into(),
        (true, true) => FAILOVER_ANY.into(),
        (true, false) => real::failover_words(&kind, &chain),
    }
}

/// The agents New Pilot and the Runs on rows offer, by (id, name): the ones installed on this computer; the sample
/// offers its three.
pub fn agents(cx: &mut App) -> Vec<(String, SharedString)> {
    let listed = super::agent_page::installed(cx);
    if listed.is_empty() && ui(cx).real.is_none() {
        return data::SAMPLE_AGENTS.iter().map(|a| (a.0.to_string(), SharedString::from(a.1))).collect();
    }
    listed.into_iter().map(|c| (c.kind, c.name)).collect()
}

/// Opens New pilot on its first step with nothing chosen.
fn start_new(e: &gpui::ClickEvent, w: &mut Window, cx: &mut App) {
    let _ = e;
    open_new_pilot(w, cx)
}

/// Opens New Pilot as the focus card over the current screen (T10: the route stays).
pub fn open_new_pilot(w: &mut Window, cx: &mut App) {
    // One flow for every entry: the one-question focus card, whatever is installed.
    super::describe::open(w, cx)
}

/// The pilot's page on the person's data.
fn detail_of(slug: &str, cx: &mut App) -> Option<Detail> {
    ui(cx).real.as_ref().and_then(|r| r.lists.details.iter().find(|d| d.id == slug).cloned())
}

/// A select on a real pilot's field, saved to its profile on pick.
fn field(id: &str, slug: &SharedString, name: &'static str, value: SharedString, options: Vec<SharedString>) -> Choice {
    let slug = slug.clone();
    choice_of(format!("{id}-{slug}"), value, options).tall().on_pick(move |v, w, cx| {
        let e = ui(cx).real.as_ref().and_then(|r| real::pilot_write(&r.api, &r.lists, &slug, name, &v).err());
        update(w, cx, |s| s.reload());
        refused(e, cx);
    })
}

/// The spend limit: the presets, or Custom (#1042), which opens a dollar amount, Cancel and Save in its place.
fn spend_limit(slug: &SharedString, value: SharedString, options: Vec<SharedString>, window: &mut Window, cx: &mut App) -> AnyElement {
    if ui(cx).editing != Some("spend") {
        let s = slug.clone();
        let menu = choice_of(format!("cap-spend-{slug}"), value, options)
            .tall()
            .on_pick(move |v, w, cx| {
                if v.as_ref() == "Custom" {
                    return update(w, cx, |s| s.editing = Some("spend"));
                }
                let e = ui(cx).real.as_ref().and_then(|r| real::pilot_write(&r.api, &r.lists, &s, "spend", &v).err());
                update(w, cx, |s| s.reload());
                refused(e, cx);
            });
        return div().debug_selector(|| "cap-spend-menu".into()).child(menu).into_any_element();
    }
    let seed = value.trim_start_matches('$').split_whitespace().next().filter(|n| n.parse::<f64>().is_ok()).unwrap_or("");
    let area = editor(format!("cap-spend-custom-{slug}"), seed, AreaStyle::line(14., 20.), window, cx);
    let (s, shown) = (slug.clone(), area.clone());
    let save = Button::primary("cap-spend-save", "Save").on_click(move |_, w, cx| {
        let text = area.read(cx).text().to_string();
        let e = ui(cx).real.as_ref().and_then(|r| real::custom_spend(&r.api, &r.lists, &s, &text).err());
        update(w, cx, |st| {
            if e.is_none() {
                st.editing = None;
            }
            st.reload();
        });
        refused(e, cx);
    });
    // Cancel closes the amount unsaved: the menu shows the limit the Pilot had.
    let cancel = Button::secondary("cap-spend-cancel", "Cancel").on_click(|_, w, cx| update(w, cx, |st| st.editing = None));
    div().debug_selector(|| "cap-spend-custom".into()).flex().items_center().gap(u(6.)).child(meta("$", cx)).child(div().w(u(80.)).child(shown)).child(meta("a month", cx)).child(div().debug_selector(|| "cap-spend-cancel".into()).child(cancel)).child(save).into_any_element()
}

/// A pilot's text being edited on the person's data, kept while it is drawn and seeded from the profile.
pub(super) fn editor(key: String, text: &str, style: AreaStyle, window: &mut Window, cx: &mut App) -> gpui::Entity<TextArea> {
    let text = text.to_string();
    window.use_keyed_state(ElementId::Name(key.into()), cx, move |_, cx| {
        let mut a = TextArea::new("", style, cx);
        a.set_text(text, cx);
        a
    })
}

/// Edit opens a pilot's text card; Save writes each editor's text to its profile field (`real::profile_text`).
fn edit_or_save(id: &str, card: &'static str, slug: &SharedString, editors: Vec<(&'static str, gpui::Entity<TextArea>)>, cx: &mut App) -> Button {
    if ui(cx).editing != Some(card) {
        return Button::secondary(SharedString::from(id.to_string()), "Edit").on_click(move |_, w, cx| update(w, cx, |s| s.editing = Some(card)));
    }
    let slug = slug.clone();
    Button::primary(SharedString::from(id.to_string()), "Save").on_click(move |_, w, cx| {
        let texts: Vec<(&str, String)> = editors.iter().map(|(f, a)| (*f, a.read(cx).text().to_string())).collect();
        let e = ui(cx).real.as_ref().and_then(|r| texts.iter().find_map(|(f, t)| real::profile_text(&r.api, &slug, f, t).err()));
        update(w, cx, |s| {
            s.editing = None;
            s.reload();
        });
        refused(e, cx);
    })
}

/// The profile card on the person's data: what done means and the rules (edited together), then the voice, memory and
/// reviewer choices, each saved on pick.
fn profile(d: &Detail, slug: &SharedString, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let editing = ui(cx).editing == Some("profile");
    let words = real::profile_words(&d.pilot);
    let (done, rules) = (d.pilot.done_when.clone().unwrap_or_default(), d.pilot.rules.join("\n"));
    let block = |title: &'static str, area: &gpui::Entity<TextArea>| {
        div().px(u(14.)).py(u(10.)).border_b(u(1.)).border_color(t.hairline).flex().flex_col().gap(u(6.)).child(label(title, Role::META, t.text3)).child(area.clone())
    };
    let mut card = if editing {
        let style = AreaStyle { size: 14., line: 20., max_lines: 10, single_line: false };
        let done_area = editor(format!("cap-done-{slug}"), &done, AreaStyle::line(14., 20.), window, cx);
        let rules_area = editor(format!("cap-rules-{slug}"), &rules, style, window, cx);
        let save = edit_or_save("edit-profile", "profile", slug, vec![("done_when", done_area.clone()), ("rules", rules_area.clone())], cx);
        open_section("Profile", Some(save.into_any_element()), cx).child(block("Done when", &done_area)).child(block("Rules, one a line", &rules_area))
    } else {
        let edit = edit_or_save("edit-profile", "profile", slug, vec![], cx);
        let rules = match d.pilot.rules.len() {
            0 => "None".to_string(),
            1 => "1 rule".to_string(),
            n => format!("{n} rules"),
        };
        let done = if done.is_empty() { "Its role's default".to_string() } else { done };
        open_section("Profile", Some(edit.into_any_element()), cx)
            .child(line("cap-done", "Done when", nova_kit::typeface::clip_line(meta(done, cx), 440.).w_auto().max_w(u(440.)).debug_selector(|| "cap-done-clip".into()), false).flush())
            .child(line("cap-rules", "Rules", meta(rules, cx), false).flush())
    };
    let opts = |w: &[&str]| w.iter().map(|x| SharedString::from(x.to_string())).collect::<Vec<_>>();
    let reviewers: Vec<SharedString> = ["None", "Auto"].into_iter().map(SharedString::from).chain(ui(cx).pilots().into_iter().filter(|c| c.slug != *slug).map(|c| c.name)).collect();
    let reviewer = ui(cx).real.as_ref().map(|r| real::reviewer_word(&r.lists, &d.pilot)).unwrap_or_else(|| "None".into());
    let [reply, asks, cite, reads, writes] = words;
    card = card
        .child(line("cap-reply", "Reply length", field("cap-reply", slug, "reply", reply, opts(&real::REPLY_WORDS.map(|r| r.0))), false).flush())
        .child(line("cap-asks", "When unclear", field("cap-asks", slug, "asks", asks, opts(&real::ASKS.map(|r| r.0))), false).flush())
        .child(line("cap-cite", "Citations", field("cap-cite", slug, "cite", cite, opts(&real::CITES.map(|r| r.0))), false).flush())
        .child(line("cap-memory-read", "Memory it reads", field("cap-memory-read", slug, "memory_read", reads, opts(&real::MEMORY_READS.map(|r| r.0))), false).flush())
        .child(line("cap-memory-write", "Memory it keeps", field("cap-memory-write", slug, "memory_write", writes, opts(&real::MEMORY_WRITES.map(|r| r.0))), false).flush())
        .child(line("cap-reviewer", "Reviewer", field("cap-reviewer", slug, "reviewer", reviewer, reviewers), true).flush());
    card
}

/// Whether a Pilot's page shows its "Always ask before" words: not on Full access, which never asks (the words stay
/// saved and show again once the permission changes).
fn asks_shown(permission: &str) -> bool {
    permission != data::FULL_ACCESS_WORD
}

const ASK_WORDS: [(&str, &str, &str); 3] = [("email", "Email", "mail"), ("merge", "Merging", "git-branch"), ("spend", "Spending", "credit-card")];

pub fn detail(slug: &str, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let Some(c): Option<PilotRow> = ui(cx).pilot(slug) else {
        let back = Button::secondary("pilot-gone", "Pilots").on_click(go("pilots"));
        return column("Pilots", None, cx).child(div().h(u(420.)).child(nova_kit::controls::empty_state("pilots", "That Pilot is gone", Some(back), cx)));
    };
    let real_d = detail_of(slug, cx);
    let paused = real_d.as_ref().map_or(ui(cx).paused, |d| d.paused);
    let status = if paused {
        "Paused".to_string()
    } else if let Some(d) = &real_d {
        match &d.task {
            Some(task) => format!("{} on {task}", c.status),
            None => c.status.to_string(),
        }
    } else if c.slug.as_ref() == data::NEW_PILOT.slug {
        c.status.to_string()
    } else {
        format!("{} in #site-launch", c.status)
    };
    let pause = {
        let slug = c.slug.clone();
        Button::secondary("pause", if paused { "Resume" } else { "Pause" }).on_click(move |_, w, cx| {
            let e = ui(cx).real.as_ref().and_then(|r| r.api.pilot_pause(&slug, !paused).err().map(|e| e.message));
            update(w, cx, |s| {
                if s.real.is_some() {
                    s.reload();
                } else {
                    s.paused = !s.paused;
                }
            });
            refused(e, cx);
        })
    };
    // Open rows: the Pilot's face, name and actions sit on the page with a hairline under them, no card.
    let head = div()
        .debug_selector(|| "pilot-head".into())
        .h(u(100.))
        .border_b(nova_kit::units::hair(0.5))
        .border_color(t.hairline)
        .flex()
        .items_center()
        .child(div().id("head-look").cursor_pointer().on_click(edit_mark(c.slug.clone())).child(face(&c.slug, 44., t.card, cx)))
        .child(
            nova_kit::controls::card::title_detail(
                label(c.name.clone(), Role::PILOT_TITLE, t.text1),
                // BRAND: no status dots, the state in words.
                Some(meta(status, cx).into_any_element()),
            )
            .ml(u(sp_14)),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .gap(u(8.))
                // No buttons shoved in people's faces: two actions here; the look changes from the
                // face itself and Export sits with Memory and tools.
                .child(Button::secondary("open-dm", "Open DM").on_click({
                    // The sidebar keys a DM by the pilot's id on the person's data, by name in the sample.
                    let name = if real_d.is_some() { c.slug.clone() } else { c.name.clone() };
                    move |_, w, cx| super::navigate(nova_shell::Route::Dm(name.clone()), w, cx)
                }))
                .child(pause),
        );

    let (behavior, instructions_text, notes, tools_line, skills_line) = match &real_d {
        Some(d) => {
            let mut chips = div().flex().gap(u(6.));
            for (_, word, glyph_) in ASK_WORDS.iter().filter(|(id, ..)| d.ask_before.iter().any(|a| a == id)) {
                chips = chips.child(pill_tag(*word, Some(*glyph_), cx));
            }
            let chips: AnyElement = if d.ask_before.is_empty() { meta("Nothing", cx).into_any_element() } else { chips.into_any_element() };
            let sandboxes = ui(cx).options("sandbox");
            let efforts: Vec<SharedString> = nova_kit::catalog::EFFORTS.iter().map(|e| SharedString::from(*e)).collect();
            let spends: Vec<SharedString> = ["Off", "$50 a month", "$150 a month", "$500 a month", "Custom"].into_iter().map(SharedString::from).collect();
            let perms: Vec<SharedString> = data::PILOT_PERMISSIONS.iter().map(|(_, n)| SharedString::from(*n)).collect();
            let behavior = open_section("Model and behaviour", None, cx)
                .child(line("cap-role", "Role", field("cap-role", &c.slug, "role", if d.role.is_empty() { "None".into() } else { d.role.clone() }, real::role_names()), false).flush())
                .child(line("cap-model", "Model", model_row(&c.slug, &d.agent, &d.model, cx), false).flush())
                // Failovers and handoffs are set in one place, Models > Agents (Agents and Pilots must not
                // overlap); the row says the chain and opens it.
                .child(line("cap-failover", "Failover", meta(failover_text(&real::agent_name(&d.agent), cx), cx), false).flush().chevron().on_click(go("agents".to_string())))
                .child(line("cap-effort", "Effort", field("cap-effort", &c.slug, "effort", d.effort.clone(), efforts), false).flush())
                .child(line("cap-permission", "Permissions", field("cap-permission", &c.slug, "permission", d.permission.clone(), perms), false).flush())
                .when(asks_shown(&d.permission), |s| s.child(line("cap-ask", "Always ask before", chips, false).flush()))
                .child(line("cap-sandbox", "Sandbox", field("cap-sandbox", &c.slug, "sandbox", d.sandbox.clone(), sandboxes), false).flush())
                .child(line("cap-spend", "Spend limit", spend_limit(&c.slug, d.spend.clone(), spends, window, cx), true).flush());
            let tools = cap_line(&d.tools, "Every tool");
            let skills = cap_line(&d.skills, "None");
            let notes = if d.notes == 1 { "1 note".to_string() } else { format!("{} notes", d.notes) };
            let shown = d.pilot.instructions.clone().map(SharedString::from).unwrap_or_else(|| d.instructions.clone());
            (behavior, shown, notes, tools, skills)
        }
        None => {
            let chips = div()
                .flex()
                .gap(u(6.))
                .child(pill_tag("Email", Some("mail"), cx))
                .child(pill_tag("Merging", Some("git-branch"), cx))
                .child(pill_tag("Spending", Some("credit-card"), cx));
            let behavior = open_section("Model and behaviour", None, cx)
                .child(line("cap-model", "Model", model_row(&c.slug, &real::agent_kind(&c.agent), &real::default_model(&real::agent_kind(&c.agent)), cx), false).flush())
                .child(line("cap-failover", "Failover", meta(failover_text(&c.agent, cx), cx), false).flush().chevron().on_click(go("agents".to_string())))
                .child(line("cap-effort", "Effort", choice("cap-effort", "High", &nova_kit::catalog::EFFORTS).tall(), false).flush())
                .child(line("cap-permission", "Permissions", choice("cap-permission", c.permission.clone(), &data::PILOT_PERMISSIONS.map(|(_, n)| n)).tall(), false).flush())
                .when(asks_shown(&c.permission), |s| s.child(line("cap-ask", "Always ask before", chips, false).flush()))
                .child(line("cap-sandbox", "Sandbox", choice_of("cap-sandbox", "Mac mini", data::sandbox_names()).tall().lead(brand("server", 12., cx)), false).flush())
                .child(line("cap-spend", "Spend limit", choice("cap-spend", "$150 a month", &["Off", "$50 a month", "$150 a month"]).tall(), true).flush());
            let text: SharedString =
                "Research the market, competitors and launch plans. Keep answers short. Cite sources. Hand builds to Grok Build and reviews to Claude Code.".into();
            let tools: Vec<String> = SAMPLE_TOOLS.iter().map(|t| t.to_string()).collect();
            let skills: Vec<String> = ["Web research", "Page watch", "Summaries"].iter().map(|t| t.to_string()).collect();
            (behavior, text, super::memory::sample_remembers(&c.slug), cap_line(&tools, "Every tool"), cap_line(&skills, "None"))
        }
    };

    // The sample's Edit draws inert (kit, no on_click); on the person's data it opens the editor (600 characters).
    let area = match &real_d {
        Some(d) if ui(cx).editing == Some("instructions") => Some(editor(format!("cap-instructions-{slug}"), d.pilot.instructions.as_deref().unwrap_or(""), AreaStyle { size: 14., line: 22., max_lines: 10, single_line: false }, window, cx)),
        _ => None,
    };
    let edit = match (&real_d, &area) {
        (None, _) => Button::secondary("edit-instructions", "Edit"),
        (Some(_), a) => edit_or_save("edit-instructions", "instructions", &c.slug, a.iter().map(|a| ("instructions", a.clone())).collect(), cx),
    };
    // None written and none being written: the section's Edit alone.
    let instructions = match area {
        None if instructions_text.is_empty() => super::ui::section_head("Instructions", Some(edit.into_any_element()), cx),
        area => open_section("Instructions", Some(edit.into_any_element()), cx).child(div().py(u(12.)).child(match area {
            Some(a) => a.into_any_element(),
            None => div()
                // Reading text at the message role (Reason's 14 / 20; was a hand-set 14 on 22).
                .text_size(u(Role::MESSAGE.size))
                .line_height(u(nova_kit::typeface::line_of(Role::MESSAGE)))
                .text_color(t.text1)
                .child(instructions_text)
                .into_any_element(),
        })),
    };
    let profile = real_d.as_ref().map(|d| profile(d, &c.slug, window, cx));
    let memory = open_section("Memory and tools", None, cx)
        .child(row("cap-memory", "Memory").flush().role(Role::BODY).right(meta(notes, cx)).chevron().on_click(|_, w, cx| super::navigate(nova_shell::sidebar::memory(), w, cx)))
        .child(row("cap-tools", "Tools").flush().role(Role::BODY).right(meta(tools_line, cx)).chevron().on_click(go("tools")))
        .child(row("cap-skills", "Skills").flush().role(Role::BODY).right(meta(skills_line, cx)).chevron().last(true).on_click(go("skills")));

    let remove = real_d.is_some().then(|| remove_card(&c.slug, &c.name, cx));
    let export = real_d.is_some().then(|| {
        let slug = c.slug.clone();
        let button = Button::secondary("export", "Export").on_click(move |_, _, cx| {
            let done = ui(cx).real.as_ref().map(|r| real::export(&r.api, &slug, &r.home));
            match done {
                Some(Ok(path)) => overlays::toast(Toast::done("Exported").detail(path), cx),
                Some(Err(e)) => overlays::toast(Toast::error("Could not export that").detail(e), cx),
                None => {}
            }
        });
        open_section("Export", None, cx).child(line("cap-export", "Export to .claude/agents", button, true).flush())
    });
    // Keyed as its DM is: by id on the person's data, by name in the sample.
    let key = if real_d.is_some() { c.slug.to_string() } else { c.name.to_string() };
    let does = does_card(&key, &c.name, cx);
    // Two or three things at a time, so nothing is shoved in the person's face: the page shows one part of the
    // Pilot at a time, picked from one segment under its head.
    let at = detail_tab(cx);
    let tabs = div().debug_selector(|| "pilot-tabs".into()).flex().child(Segmented::view("pilot-tabs", DETAIL_TABS, at).on_change(|i, w, cx| {
        show_detail_tab(i, cx);
        w.refresh();
    }));
    let page = column(c.name.clone(), None, cx).child(super::ui::lead(head)).child(gap(super::ui::TITLE_GAP, tabs));
    match at {
        0 => page.child(gap(super::ui::CARD_GAP, behavior)).children(profile.map(|p| gap(super::ui::CARD_GAP, p))),
        1 => page.child(gap(super::ui::CARD_GAP, memory)).children(export.map(|e| gap(super::ui::CARD_GAP, e))).children(remove.map(|r| gap(super::ui::CARD_GAP, r))),
        _ => page.children(does.map(|d| gap(super::ui::CARD_GAP, d))).child(gap(super::ui::CARD_GAP, instructions)),
    }
}

/// The sample Pilot's tools: as many as a real coding agent reports (24), so the sample shows the row at its real length.
const SAMPLE_TOOLS: [&str; 24] = [
    "Read", "Grep", "Glob", "LS", "NotebookRead", "Edit", "Write", "MultiEdit", "NotebookEdit", "fileChange", "applyPatch", "browser",
    "WebFetch", "WebSearch", "connector", "Bash", "BashOutput", "KillShell", "Task", "TodoWrite", "ExitPlanMode", "SlashCommand", "Skill", "mcp",
];

/// A capability row's value (Tools, Skills): `none` for an empty list, else three names and a count, so the row fits
/// its card (W2: the whole list ran past the card's edge).
pub fn cap_line(list: &[String], none: &str) -> String {
    if list.is_empty() {
        none.to_string()
    } else {
        crate::chat::dm::tools_label(list)
    }
}

/// The parts of a Pilot's page, one shown at a time: how it runs (model, autonomy, computer), what it keeps, and last
/// what it does and its instructions. The page opens on How it runs, where it opened on About.
pub const DETAIL_TABS: [&str; 3] = ["How it runs", "Memory and tools", "Instructions"];

/// The part of the Pilot page open now (it stays as the person moves between Pilots).
#[derive(Default)]
struct DetailTab(usize);
impl gpui::Global for DetailTab {}

pub fn detail_tab(cx: &mut App) -> usize {
    cx.default_global::<DetailTab>().0.min(DETAIL_TABS.len() - 1)
}

/// Opens part `at` of the Pilot page ([`DETAIL_TABS`]).
pub fn show_detail_tab(at: usize, cx: &mut App) {
    cx.default_global::<DetailTab>().0 = at;
}

/// Each part's word in a Pilot page's link: "pilots/scout/runs" opens How it runs.
pub const TAB_LINKS: [&str; 3] = ["runs", "memory", "instructions"];

/// The route last arrived at, so a link's part opens once and a tab picked after it stays picked.
#[derive(Default)]
struct TabRoute(String);
impl gpui::Global for TabRoute {}

/// Opens the part a Pilot page's link names ("pilots/<slug>/runs"), on arriving at that link only.
pub fn tab_from_route(slug: &str, cx: &mut App) {
    if cx.default_global::<TabRoute>().0 == slug {
        return;
    }
    cx.global_mut::<TabRoute>().0 = slug.to_string();
    let part = slug.splitn(3, '/').nth(2).unwrap_or("");
    // A link without a part opens the first, How it runs, whichever part the last Pilot was left on.
    show_detail_tab(TAB_LINKS.iter().position(|w| *w == part).unwrap_or(0), cx);
}

/// "What <name> does": the four cards a Pilot's empty DM shows (`chat::bot_cards`), under a section head of its own
/// since each is a card already. Nothing when no card has data (the person's data, until their Api lands).
fn does_card(key: &str, name: &str, cx: &mut App) -> Option<Div> {
    let data = crate::chat::bot_cards::cards(key, cx);
    let redraw: crate::chat::bot_cards::Redraw = std::rc::Rc::new(|w: &mut Window, cx: &mut App| update(w, cx, |_| {}));
    let grid = crate::chat::bot_cards::open_list(key, name, &data, redraw, cx)?;
    let t = cx.theme();
    let title = crate::chat::bot_cards::title(name);
    // Open rows: the same quiet head and hairline as every other section, the parts flush under it.
    let _ = t;
    Some(open_section(title, None, cx).debug_selector(|| "cap-does".into()).child(grid))
}

/// The last card of a pilot's page: Remove, after a confirm. Its DM and its row on the list go with it, and the page
/// returns to the Pilots list.
fn remove_card(slug: &SharedString, name: &SharedString, cx: &mut App) -> Div {
    let (slug, name) = (slug.clone(), name.clone());
    let button = Button::new("remove-pilot", ButtonKind::Destructive).label("Delete").on_click(move |_, w, cx| {
        let (slug, name) = (slug.clone(), name.clone());
        overlays::context::confirm(
            "remove-pilot-confirm",
            format!("Delete {name}?"),
            Some("Its notes go with it. This cannot be undone.".into()),
            "Delete",
            true,
            move |w, cx| {
                let done = ui(cx).real.as_ref().map(|r| r.api.teammate_remove(slug.to_string()));
                match done {
                    Some(Ok(_)) => {
                        update(w, cx, |s| s.reload());
                        super::navigate(nova_shell::Route::SettingsPage("pilots".into()), w, cx);
                    }
                    Some(Err(e)) => overlays::toast(Toast::error("Could not delete that Pilot").detail(e), cx),
                    None => {}
                }
            },
            w,
            cx,
        );
    });
    open_section("Delete", None, cx).child(line("cap-remove", "Delete this Pilot", div().debug_selector(|| "remove-pilot".into()).child(button), true).flush())
}

/// The Model row's control: the kit's control height (32) and its side padding.
const MODEL_ROW_H: f32 = nova_kit::controls::card::PILL_H;
const MODEL_ROW_PAD: f32 = 10.;

/// The Pilot's one Model row (no "Runs on"): its provider and model, opened in the app's one model
/// picker; a pick changes both, through the same save as the DM's picker.
fn model_row(slug: &SharedString, agent: &str, model: &SharedString, cx: &mut App) -> AnyElement {
    use crate::pages::foundations::composer::OnPick;
    let sel = format!("cap-model-{slug}");
    let slug = slug.clone();
    let on_pick: OnPick = std::rc::Rc::new(move |name, _, effort, ids, w, cx| {
        let effort = crate::chat::turn::effort_id(&name, effort);
        let change = match ids {
            Some(ids) => crate::chat::dm::Change::ModelIds(name, ids, effort),
            None => crate::chat::dm::Change::Model(name, effort),
        };
        let e = nova_data::api(cx).and_then(|api| crate::chat::dm::save(&api, &slug, None, &change).err());
        update(w, cx, |s| s.reload());
        refused(e, cx);
    });
    model_chip(sel, agent, model.clone(), on_pick, cx)
}

/// A model's chip (its provider's logo and name) that opens the app's one model menu on it.
pub(super) fn model_chip(sel: String, agent: &str, model: SharedString, on_pick: crate::pages::foundations::composer::OnPick, cx: &mut App) -> AnyElement {
    model_chip_at(sel, agent, model, None, on_pick, cx)
}

/// [`model_chip`] that also names its effort `level` (an id; the model's recommended one when unset) in third text, as
/// the chat box's tail does, and opens the menu with that level checked (the effort level must be choosable).
pub(super) fn model_chip_at(sel: String, agent: &str, model: SharedString, level: Option<SharedString>, on_pick: crate::pages::foundations::composer::OnPick, cx: &mut App) -> AnyElement {
    use crate::pages::foundations::model_menu;
    use nova_kit::overlays::Placement;
    let t = cx.theme().clone();
    let current = model.to_string();
    let levels = crate::pages::foundations::composer::levels_of(&current);
    let shown_level = level.as_ref().and_then(|id| levels.iter().find(|l| &l.id == id)).or_else(|| levels.iter().find(|l| l.recommended)).map(|l| l.label.clone());
    let effort_sel = format!("{sel}-effort");
    div()
        .id(ElementId::Name(sel.clone().into()))
        .debug_selector(move || sel.clone())
        .flex()
        .items_center()
        .gap(u(crate::chat::strip::ROW_LOGO_GAP))
        .h(u(MODEL_ROW_H))
        .px(u(MODEL_ROW_PAD))
        .rounded_full()
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .child(brand(agent_brand(&real::agent_name(agent)), crate::chat::strip::ROW_LOGO, cx))
        .child(label(super::threads::button_word(&model), Role::CONTROL, t.text1))
        .children(shown_level.map(|l| div().debug_selector(move || effort_sel.clone()).child(label(l, Role::CONTROL, t.text3))))
        .child(icon("chevron-down", crate::chat::strip::ROW_CHEVRON, t.text3))
        .on_click(move |e, w, cx| {
            let anchor = nova_kit::overlays::context::anchor_at(e.position(), cx);
            let hooks = model_menu::Hooks { level: level.clone(), ..Default::default() };
            model_menu::open_with(anchor, Placement::MENU, &current, on_pick.clone(), hooks, None, w, cx);
        })
        .into_any_element()
}

pub fn mark_editor(slug: &str, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    if ui(cx).mark_slug.as_deref() != Some(slug) {
        let fresh = is_fresh(slug, cx);
        let s2: SharedString = slug.to_string().into();
        let state = cx.global_mut::<super::state::Ui>();
        state.mark = if fresh { MarkEditor::default() } else { MarkEditor::for_mark(state.mark_of(&s2)) };
        state.mark_slug = Some(s2);
    }
    let c: PilotRow = match ui(cx).pilot(slug) {
        Some(c) => c,
        None => data::pilot(slug).into(),
    };
    let chosen = ui(cx).mark.chosen();
    marks::body::ensure_brand(&chosen, slug);
    let back = format!("pilots/{}", c.slug);
    let slug: SharedString = c.slug.clone();
    let save = {
        let (slug, back) = (slug.clone(), back.clone());
        move |e: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            update(w, cx, |s| {
                s.set_mark(&slug, chosen);
                s.mark_slug = None;
            });
            crate::chat::add::invalidate_pilot_marks();
            go(back.clone())(e, w, cx);
        }
    };
    let cancel = {
        let back = back.clone();
        move |e: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            update(w, cx, |s| s.mark_slug = None);
            go(back.clone())(e, w, cx);
        }
    };
    let head = div()
        .h(u(92.))
        .rounded(u(nova_kit::units::radius::CARD))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .px(u(20.))
        .flex()
        .items_center()
        .child(draw_mark(chosen, 56., ink(&chosen, cx), t.card))
        .child(nova_kit::controls::card::title_detail(label(c.name.clone(), Role::PILOT_TITLE, t.text1), Some(meta(c.agent.clone(), cx))).ml(u(20.)))
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .gap(u(8.))
                .child(Button::secondary("mark-cancel", "Cancel").on_click(cancel))
                .child(div().debug_selector(|| "mark-save".into()).child(Button::primary("mark-save", "Save").on_click(save))),
        );
    let card = mark_card(&slug, window, cx);
    escape_to(column(c.name.clone(), None, cx), back, window, cx)
        .child(super::ui::subtitle(about_line("about-look", ABOUT_LOOK, cx)))
        .child(super::ui::lead(head))
        .child(gap(super::ui::CARD_GAP, card))
}

/// The `i-pilot-bodies` stage: Lead and Scout wear a rocket and a ghost on marks of their own (the preset's look,
/// colour, pattern and weight pinned on a seed no other screen draws), set on this window's settings only, so nothing
/// else that draws them inherits the bodies; this window's sidebar draws them too.
pub fn stage_bodies(w: &mut Window, cx: &mut App) {
    update(w, cx, |s| {
        for (i, (slug, b)) in [("researcher", "rocket"), ("scout", "ghost")].into_iter().enumerate() {
            let p = s.mark_of(slug);
            let look = Some(marks::spec::look_index(&p) as u8);
            let (colour, pattern, weight) = (Some(p.swatch_index()), Some(p.resolved_pattern()), Some(p.resolved_weight()));
            let m = MarkSpec { seed: 0x1215_b0d1_0000 + i as u64, look, colour, pattern, weight, ..p };
            marks::body::wear(&m, marks::body::gallery(b).map(|g| (g, b.to_string())));
            match s.marks.iter_mut().find(|(k, _)| k.as_ref() == slug) {
                Some(slot) => slot.1 = m,
                None => s.marks.push((slug.into(), m)),
            }
        }
    });
}

/// The `i-pilot-gallery` stage (#1231): the bodies stage, with the mark editor opened on Scout's mark as its Edit
/// button opens it (`edit_mark`), so the page shows Scout's own mark and colour over the Body row.
pub fn stage_gallery(w: &mut Window, cx: &mut App) {
    stage_bodies(w, cx);
    update(w, cx, |s| {
        s.mark = MarkEditor::for_mark(s.mark_of("scout"));
        s.mark_slug = Some("scout".into());
    });
}

/// Stages Lead's mark editor with the Book body and colour swatch `colour` picked (for shots).
pub fn stage_swatch(colour: usize, w: &mut Window, cx: &mut App) {
    update(w, cx, |s| {
        s.mark = MarkEditor::for_mark(s.mark_of("researcher"));
        s.mark_slug = Some("researcher".into());
        s.mark.pick_colour(colour);
        let c = s.mark.chosen();
        marks::body::wear(&c, marks::body::gallery("book").map(|b| (b, "book".to_string())));
    });
}

/// Escape means Cancel: the page takes the keyboard while no control has it (the app's own focus, which the page it was
/// opened from leaves, is none), and its Escape is not also the back key to the nav list (#613).
fn escape_to(page: Div, to: String, window: &mut Window, cx: &mut App) -> Div {
    let focus = window.use_keyed_state("mark-editor-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let app = window.root::<crate::Nova>().flatten().and_then(|n| n.read(cx).focus.clone());
    let held = window.focused(cx);
    if held.is_none() || held == app {
        window.focus(&focus, cx);
    }
    page.track_focus(&focus).on_key_down(move |e: &gpui::KeyDownEvent, w, cx| {
        if e.keystroke.key == "escape" {
            super::navigate(nova_shell::Route::SettingsPage(to.clone().into()), w, cx);
            cx.stop_propagation();
        }
    })
}

/// A shape tile on the mark card: six of them fit the narrowest card, the smallest window at Large (about 340 inside).
const MARK_TILE: f32 = 52.;

/// The mark card (faces and bodies are one thing): the grid is the Good Company cast
/// (Nov 25: the retired faces and the gallery are gone), drawn in the chosen colour; the dot row under it picks that colour
/// with the Accent picker's own circles. A body pick is worn at once and saved like a colour pick
/// (`set_body` persists on the editor's pilot).
fn mark_card(slug: &SharedString, window: &mut Window, cx: &mut App) -> Div {
    use nova_kit::marks::body;
    let t = cx.theme().clone();
    let ed = ui(cx).mark;
    let chosen = ed.chosen();
    let worn = body::worn(&chosen);
    // The twelve shapes in two even rows of six, as the colours: each row spreads its six at most 20 apart and closes
    // the gaps on a narrower card, and a tile is small enough that six fit the narrowest one (the smallest window at
    // Large), so a row never wraps. A body this Pilot drew, imported or described itself stays first.
    let cols = (marks::Shape::ALL.len() / 2) as f32;
    let own = worn.as_ref().filter(|w| body::gallery(&w.id).is_none()).cloned();
    let mut tiles: Vec<AnyElement> = Vec::new();
    if let Some(b) = own {
        tiles.push(
            div().debug_selector(|| "mark-tile-box-own".into()).child(
                tile(ElementId::Name("mark-tile-own".into()), false, window, cx)
                    .size(u(MARK_TILE))
                    .rounded(u(nova_kit::units::radius::CARD))
                    .border_0()
                    .bg(t.selected)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(marks::paint::body_choice(chosen.rig(), Some(b), 30., ink(&chosen, cx), t.selected)),
            )
            .into_any_element(),
        );
    }
    for (i, shape) in marks::Shape::ALL.into_iter().enumerate() {
        let on = worn.is_none() && marks::shape_of(&chosen) == shape;
        let face = MarkSpec { seed: marks::seed_with(shape, marks::pair_of(&chosen).1), ..chosen };
        let slug = slug.clone();
        tiles.push(
            div().debug_selector(move || format!("mark-tile-box-{i}")).child(
                tile(ElementId::Name(format!("mark-tile-{i}").into()), false, window, cx)
                    .size(u(MARK_TILE))
                    .rounded(u(nova_kit::units::radius::CARD))
                    .border_0()
                    .when(on, |d| d.bg(t.selected))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(move |_, w, cx| update(w, cx, |s| {
                        // A design is a pick of its own: the Pilot leaves any body it wore and draws the design.
                        body::wear(&s.mark.chosen(), None);
                        s.set_body(&slug, None);
                        s.mark.pick_shape(i);
                    }))
                    .child(marks::paint::bot_face(&face, 30., marks::State::Idle, ink(&chosen, cx), if on { t.selected } else { t.card })),
            )
            .into_any_element(),
        );
    }
    let mut grid = div()
        .flex()
        .flex_col()
        .gap_y(u(sp_8))
        .w_full()
        .max_w(u(cols * MARK_TILE + (cols - 1.) * sp_10 + 2. * sp_10))
        .px(u(sp_10))
        .py(u(sp_8))
        .debug_selector(|| "mark-grid".into());
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        grid = grid.child(div().flex().w_full().justify_between().children(tiles.by_ref().take(cols as usize)));
    }
    // The colour row (`marks::colour_dot`): the twelve offered colours in two even rows of six round the hue wheel, never
    // one long row and a short one under it. A pick drops the pinned mark.
    let per_row = colour_choices().count().div_ceil(2) as f32;
    // The 20 of side inset is inside the box, so the row allows for it.
    let row_w = per_row * nova_kit::controls::card::PILL_H + (per_row - 1.) * 10. + 2. * 20.;
    let mut dots = div().flex().flex_wrap().gap(u(10.)).max_w(u(row_w)).debug_selector(|| "colour-dots".into());
    let on_colour = marks::wearing(&chosen);
    for c in colour_choices() {
        let spec = MarkSpec::from_seed(ed.seed).colour(c);
        dots = dots.child(
            super::marks::colour_dot(format!("colour-dot-{c}"), ink(&spec, cx), c == on_colour, cx)
                .on_click(move |_, w, cx| update(w, cx, |s| {
                    let before = s.mark.chosen();
                    let worn_before = body::worn(&before).map(|b| ((*b).clone(), b.id.clone()));
                    s.mark.pick_colour(c);
                    let after = s.mark.chosen();
                    // Keep the worn body on the colour-changed preview without dropping it on repeated picks.
                    if let Some(wb) = worn_before {
                        body::wear(&after, Some(wb));
                    }
                })),
        );
    }
    // The row sits inset like the grid (20 from the card edge, 20 above its bottom hairline).
    let card = open_section("Mark", None, cx).child(grid).child(dots.mt(u(18.)).px(u(20.)).pb(u(20.)));
    // #1215's Import, on the same card: a pasted body definition becomes one more mark choice. Beside it, Draw
    // (Pilot states slice 6): a drawing on the pad becomes one; and Describe (6b): the person's own Pilot draws one
    // from a few words.
    let importing = ui(cx).editing == Some("body-import");
    let drawing = ui(cx).editing == Some(super::draw::EDITING);
    let describing = ui(cx).editing == Some(super::describe_body::EDITING);
    let describe = Button::secondary("body-describe", "Describe\u{2026}").on_click(|_, w, cx| {
        update(w, cx, |s| {
            s.editing = Some(super::describe_body::EDITING);
            s.described = super::describe_body::Asked { ask: s.described.ask, ..Default::default() };
        })
    });
    let open = Button::secondary("body-import", "Import\u{2026}").on_click(|_, w, cx| update(w, cx, |s| s.editing = Some("body-import")));
    let draw = Button::secondary("body-draw", "Draw\u{2026}").on_click(|_, w, cx| {
        update(w, cx, |s| {
            s.editing = Some(super::draw::EDITING);
            s.sketch.clear();
        })
    });
    card.child(div().px(u(20.)).pb(u(20.)).child(if drawing {
        super::draw::row(slug, cx)
    } else if describing {
        super::describe_body::row(slug, window, cx)
    } else if importing {
        let area = editor(format!("body-import-{slug}"), "", AreaStyle::line(14., 20.), window, cx);
        let (s, shown) = (slug.clone(), area.clone());
        let wear = Button::primary("body-import-wear", "Wear").on_click(move |_, w, cx| {
            let text = area.read(cx).text().to_string();
            let mut res = Ok(());
            update(w, cx, |st| {
                res = st.import_body(&s, &text);
                if res.is_ok() {
                    st.editing = None;
                }
            });
            if let Err(e) = res {
                overlays::toast(Toast::error(e), cx);
            }
        });
        let cancel = Button::secondary("body-import-cancel", "Cancel").on_click(|_, w, cx| update(w, cx, |s| s.editing = None));
        div().debug_selector(|| "body-import-row".into()).flex().items_center().gap(u(8.)).child(meta("Paste a body definition (JSON)", cx)).child(div().flex_1().child(shown)).child(cancel).child(wear)
    } else {
        div()
            .flex()
            .gap(u(sp_4))
            .child(div().flex_1().debug_selector(|| "body-draw-open".into()).child(draw))
            .child(div().flex_1().debug_selector(|| "body-describe-open".into()).child(describe))
            .child(div().flex_1().child(open))
    }))
}

/// The colours a Pilot's picker offers, as colour indices: graphite, then the saturated row.
pub fn colour_choices() -> impl Iterator<Item = usize> {
    super::marks::offered()
}

/// The providers the DM's Runs on picker offers (`foundations::data::model_providers`: the person's registry on their
/// data), without Favourites, each with its models.
pub(super) fn providers(cx: &App) -> Vec<(SharedString, Vec<SharedString>)> {
    let text1 = cx.theme().text1;
    crate::pages::foundations::data::model_providers(text1).into_iter().skip(1).map(|p| (p.name, p.models.into_iter().map(|m| m.0).collect())).collect()
}

/// The provider names a Pilot can run on.
pub fn provider_names(cx: &App) -> Vec<SharedString> {
    providers(cx).into_iter().map(|p| p.0).collect()
}

/// What the mark editor's word means, one quiet line (council clarity 6.6).
pub const ABOUT_LOOK: &str = "Look: its mark and colour";

/// New Pilot as a Settings page: the one flow's steps (`describe`), the ones its focus card shows.
pub fn create(window: &mut Window, cx: &mut App) -> Div {
    super::describe::take_stage(cx);
    super::describe::page(window, cx)
}

/// A quiet explaining line (13, text-2: it carries meaning, so not text-3).
pub fn about_line(sel: &'static str, text: &'static str, cx: &App) -> Div {
    div().debug_selector(move || sel.into()).child(label(text, Role::SECONDARY, cx.theme().text2))
}

/// Makes a Pilot as `h` says (first-run onboarding's one-click Pilot): the agent it runs on and no model of its own, so
/// it takes the agent's (CM1).
pub fn hire_with(api: &nova_data::Api, preset: Option<&nova_data::sequence_core::teammates::Teammate>, spec: &MarkSpec, h: &Hire) -> Result<String, String> {
    real::hire_as(api, preset, spec, &h.name, h.agent.as_deref(), None, h.effort.as_deref())
}

/// The Pilot the sample's setup chat is with.
const SETUP_PILOT: &str = "Lead";

/// A line of the setup chat as a Pilot's DM draws it (BRAND.md 10, `chat::items`): the Pilot's words in the DM's grey
/// bubble on the left at its reading measure, with no face beside it (the page's title says who this is), the person's
/// in theirs on the right; what a line carries (the tool tiles, its choices) hangs under its bubble.
fn said(sel: &'static str, mine: bool, text: &str, extra: Option<AnyElement>, window: &mut Window, cx: &mut App) -> Div {
    use crate::chat::items::{body_text, bubble_box, dm_ink, fits_in, wraps, BUBBLE_MAX, BUBBLE_PAD_X, BUBBLE_PAD_Y, PILOT_MEASURE};
    let t = cx.theme().clone();
    let ink = dm_ink(&t);
    let bubble = fits_in(bubble_box(mine), text, if mine { BUBBLE_MAX } else { PILOT_MEASURE }, window)
        .debug_selector(move || sel.into())
        .bg(if mine { ink.mine } else { ink.pilot })
        .px(u(BUBBLE_PAD_X))
        .py(u(BUBBLE_PAD_Y))
        .child(wraps(body_text(SharedString::from(text.to_string()), &t)));
    div()
        .flex()
        .flex_col()
        .map(|d| if mine { d.items_end() } else { d.items_start() })
        .child(bubble)
        .children(extra.map(|e| div().mt(u(14.)).child(e)))
}

pub fn setup(window: &mut Window, cx: &mut App) -> Div {
    // On the person's data this is a real conversation (T44): the Setup Pilot's direct thread opens; a failure is the
    // kit's error card, never the raw error (T86).
    if let Some(api) = nova_data::api(cx) {
        return match super::setup::open(&api, &super::setup::home(cx)) {
            Ok(mate) => {
                window.defer(cx, move |window, cx| crate::pages::surfaces::go(nova_shell::Route::Dm(mate.into()), window, cx));
                column("Set up with a Pilot", None, cx)
            }
            Err(e) => {
                let (line, _) = nova_data::plain_error(&e);
                column("Set up with a Pilot", None, cx).child(gap(
                    24.,
                    nova_kit::controls::card::error("setup-error", "Could not start setup", line, "Retry", |_, w, _| w.refresh(), cx),
                ))
            }
        };
    }
    let t = cx.theme().clone();
    let (step, picked) = (ui(cx).setup_step, ui(cx).setup_tools.clone());
    let mut steps = div().flex().gap(u(6.));
    for (i, s) in data::SETUP_STEPS.iter().enumerate() {
        let (done, current) = (i < step, i == step);
        steps = steps.child(
            div()
                .h(u(22.))
                .px(u(8.))
                .flex()
                .items_center()
                .gap(u(sp_3))
                .rounded(u(nova_kit::units::radius::CHIP))
                .when(current, |d| d.border(u(1.)).border_color(t.border_strong))
                .when(!current, |d| d.bg(t.pill))
                .when(done, |d| d.child(icon("check", 12., t.text2)))
                .child(label(*s, Role::META, if current { t.text1 } else if done { t.text2 } else { t.text3 })),
        );
    }
    let mut tools = div().flex().flex_wrap().gap(u(8.));
    for (i, (b, name)) in data::SETUP_TOOLS.iter().enumerate() {
        let on = picked.get(i).copied().unwrap_or(false);
        tools = tools.child(
            tile(ElementId::Name(format!("setup-tool-{i}").into()), on, window, cx)
                .h(u(34.))
                .px(u(10.))
                .flex()
                .items_center()
                .gap(u(sp_4))
                .on_click(move |_, w, cx| update(w, cx, |s| s.setup_tools[i] = !s.setup_tools[i]))
                .child(brand(b, 14., cx))
                .child(label(*name, Role::BODY, t.text1))
                .when(on, |d| d.child(centered(8., 8.).child(icon("chevron-down", 12., t.text1)))),
        );
    }
    let actions = div()
        .flex()
        .gap(u(8.))
        .child(Button::secondary("setup-permissions", "Change permissions").on_click(go("tools/github")))
        .child(Button::primary("setup-ok", "Looks good").on_click(|_, w, cx| update(w, cx, |s| s.setup_step = (s.setup_step + 1).min(data::SETUP_STEPS.len()))));
    use crate::chat::items::{BUBBLE_GAP, TURN_GAP};
    let tools_line = format!("Which tools does Harbor use? I found GitHub and Notion on {}.", this_device_lower());
    let chat = div()
        .debug_selector(|| "setup-chat".into())
        .flex()
        .flex_col()
        .child(said("setup-pilot-0", false, "Your providers are set. Anthropic, OpenAI and xAI are signed in.", None, window, cx))
        .child(gap(BUBBLE_GAP, said("setup-pilot-1", false, &tools_line, Some(tools.into_any_element()), window, cx)))
        .child(gap(TURN_GAP, said("setup-mine-0", true, "Add Linear and Vercel too", None, window, cx)))
        .child(gap(TURN_GAP, said("setup-pilot-2", false, "Attached GitHub, Notion, Linear and Vercel. Pilots can use all four on their own.", Some(actions.into_any_element()), window, cx)));
    // The box a Pilot's DM draws: the kit's one composer, one row, no model and no mic (DECISIONS "The chat box").
    let reply = window.use_keyed_state("setup-reply", cx, |_, cx| {
        let config = ComposerConfig { placeholder: format!("Message {SETUP_PILOT}").into(), model_icon: "", model: "".into(), mentions: Default::default(), commands: Default::default() };
        Composer::new("setup-reply", config, cx)
    });
    column(format!("Set up with {SETUP_PILOT}"), None, cx)
        .child(super::ui::lead(steps))
        .child(gap(22., chat))
        .child(div().mt(u(REPLY_TOP)).flex().justify_center().child(div().w_full().max_w(u(nova_kit::units::CHAT_COLUMN)).child(reply)))
}

#[cfg(test)]
mod hire_words_tests {

    /// W2: a Pilot's 24 tools read as three names and a count, never the whole list.
    #[test]
    fn a_long_tool_list_is_three_names_and_a_count() {
        let tools: Vec<String> = ["Read", "Grep", "Glob", "LS", "NotebookRead", "Edit", "Write", "MultiEdit", "NotebookEdit", "fileChange", "applyPatch", "browser", "WebFetch", "WebSearch", "connector", "Bash", "BashOutput", "KillShell", "Task", "TodoWrite", "ExitPlanMode", "SlashCommand", "Skill", "mcp"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(super::cap_line(&tools, "Every tool"), "Read, Grep, Glob, 21 more");
        assert_eq!(super::cap_line(&[], "Every tool"), "Every tool");
        assert_eq!(super::cap_line(&["Read".into()], "None"), "Read");
    }

    struct ProfileProbe;

    impl gpui::Render for ProfileProbe {
        fn render(&mut self, w: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            let d = super::Detail {
                id: "clip-probe".into(),
                agent: "claude".into(),
                model: "".into(),
                effort: "".into(),
                permission: "".into(),
                ask_before: vec![],
                sandbox: "".into(),
                spend: "".into(),
                instructions: "".into(),
                tools: vec![],
                skills: vec![],
                paused: false,
                task: None,
                notes: 0,
                role: "".into(),
                pilot: nova_data::sequence_core::pilots::Pilot { done_when: Some("Gp".into()), ..Default::default() },
            };
            super::profile(&d, &"clip-probe".into(), w, cx)
        }
    }

    #[gpui::test]
    fn pilot_label_clips_at_the_ink_band(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| ProfileProbe);
        cx.run_until_parked();
        let clip = cx.debug_bounds("cap-done-clip").expect("Done when drawn");
        assert!(clip.size.height >= gpui::px(nova_kit::typeface::scaled(12.).ceil() + 2. * nova_kit::typeface::INK_OVERHANG));
    }

    #[test]
    fn every_sample_pilots_brand_matches_its_agent() {
        for c in super::data::PILOTS.iter().chain([&super::data::NEW_PILOT]) {
            let row = super::data::PilotRow::from(c);
            assert_eq!(super::agent_brand(&row.agent), row.provider, "{}: runs on {} but draws the {} logo", row.slug, row.agent, row.provider);
        }
    }

    /// The 508 card's choices are the kit card's pills (controls::card primary and quiet), the
    /// same control the approval and rate-limit cards use. Contract change (ui-r4 finding 17): the New Pilot stepper this
    /// test also read is gone; the one flow's footer is `describe::tests::the_footer_is_one_decision_row_on_every_step`.
    #[test]
    fn the_ticket_card_choices_are_the_cards_pills() {
        let split = include_str!("../factory/split.rs");
        assert!(split.contains("kcard::quiet(id, words)") && split.contains("kcard::primary(\"split-create\""), "the 508 card's choices are the card's pills");
    }

    /// Contract change: the Pilots list and the Coding apps list are one list row, the kit's (they were 64 and 52, so two
    /// lists a page apart read as two systems): one height, the Pilot's 24 px face in the kit's lead column at the row's
    /// inset, and the name where every list row's title starts. Sections keep the Agents page's gap. Agents' own
    /// numbers are read from developer.rs, not copied.
    #[test]
    fn the_pilots_list_is_the_agents_pages_row() {
        use super::super::ui::{CARD_GAP, LIST_PAD, LIST_ROW, LIST_TITLE_X};
        use nova_kit::controls::{item::ITEM_PAD, ITEM_H, ITEM_TEXT_X, LEAD};
        assert_eq!((LIST_ROW, super::super::developer::AGENT_ROW), (ITEM_H, ITEM_H), "one row height");
        const { assert!(LIST_PAD == ITEM_PAD && LIST_TITLE_X == ITEM_TEXT_X && LEAD == 24., "a 24 px face in the lead column, then the name") };
        assert_eq!(CARD_GAP, super::super::ui::SECTION_GAP, "sections are the Agents page's gap apart");
        assert_eq!(CARD_GAP, 32., "the section gap (reason-ref/09-settings, was 40)");
        let src = include_str!("pilots.rs");
        assert!(src.contains(".height(super::ui::LIST_ROW)") && src.contains("super::ui::LIST_PAD, super::ui::LIST_TITLE_X)"), "the list row uses the shared numbers");
        assert!(src.contains("gap(super::ui::CARD_GAP, defaults)"), "Defaults sits one card gap under Your Pilots");
    }
}

#[cfg(test)]
mod setup_chat_tests {
    use gpui::{AppContext as _, TestAppContext, VisualTestContext};
    use nova_shell::Route;

    /// Full access shows no guardrail: a Pilot on it has no "Always ask before" line; every other permission keeps it.
    #[test]
    fn a_full_access_pilot_shows_no_ask_before_words() {
        use super::super::data::PILOT_PERMISSION_NAMES;
        assert!(!super::asks_shown(super::data::FULL_ACCESS_WORD));
        for p in PILOT_PERMISSION_NAMES.iter().filter(|p| **p != super::data::FULL_ACCESS_WORD) {
            assert!(super::asks_shown(p), "{p}");
        }
    }

    /// Settings `slug` in a window as tall as scene 627.
    fn drawn(slug: &str, cx: &mut TestAppContext) -> VisualTestContext {
        cx.update(nova_kit::init);
        let size = gpui::size(gpui::px(1404.), gpui::px(964.));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
        let slug = slug.to_string();
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(Route::SettingsPage(slug.into()), nova_shell::Chrome::Mac))).unwrap());
        let vcx = VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        vcx
    }

    /// The Pilot's lines had no bubbles and the box was labelled "Reply" ("It looks like a
    /// different product from the DM next to it"; DECISIONS: "One box on every chat surface", "No mic"): Set up with a
    /// Pilot is the Pilot's DM. Its lines are the DM's grey bubbles on the left with no face beside them, the person's
    /// line is their bubble on the right, and the box is the kit composer a DM draws, with no mic.
    #[gpui::test]
    fn the_setup_chat_is_the_pilots_dm(cx: &mut TestAppContext) {
        let mut vcx = drawn("setup", &mut *cx);
        assert!(vcx.debug_bounds("setup-reply-box").is_some(), "the kit's chat box");
        assert!(vcx.debug_bounds("setup-reply-send-slot").is_some(), "with the kit box's send");
        assert!(vcx.debug_bounds("setup-reply-mic").is_none(), "no mic");
        let chat = vcx.debug_bounds("setup-chat").expect("the setup chat");
        for i in 0..3 {
            let b = vcx.debug_bounds(Box::leak(format!("setup-pilot-{i}").into_boxed_str())).unwrap_or_else(|| panic!("the Pilot's line {i} is a bubble"));
            assert!((f32::from(b.left() - chat.left())).abs() < 0.5, "line {i} starts on the chat's left edge, no face beside it: {b:?} in {chat:?}");
            assert!(b.size.width <= gpui::px(crate::chat::items::PILOT_MEASURE + 0.5), "line {i} keeps the DM's measure: {b:?}");
        }
        let mine = vcx.debug_bounds("setup-mine-0").expect("the person's line is a bubble");
        assert!((f32::from(mine.right() - chat.right())).abs() < 0.5, "the person's bubble ends on the chat's right edge: {mine:?} in {chat:?}");
        vcx.update(|w, _| w.remove_window());
    }

    /// COMMON rule 12 (people can interpret things; minimal friction for their interfaces.
    /// No empty-state filler, no explaining line that does not change what the person does): the
    /// Pilots page has no tagline under its title, and an empty Instructions or Pilots list shows its add action alone.
    #[gpui::test]
    fn the_pilots_pages_draw_no_filler(cx: &mut TestAppContext) {
        let mut vcx = drawn("pilots", &mut *cx);
        assert!(vcx.debug_bounds("new-pilot").is_some(), "control: the Pilots list is drawn");
        assert!(vcx.debug_bounds("about-pilot").is_none(), "no tagline under the title");
        let src = include_str!("pilots.rs");
        assert!(src.contains("\"Your Pilots\""), "control: the scan reads this page");
        for gone in [concat!("A Pilot is a teammate ", "you make"), concat!("No instructions ", "yet"), concat!("No Pilots ", "yet")] {
            assert!(!src.contains(gone), "the page still says {gone:?}");
        }
    }
}
