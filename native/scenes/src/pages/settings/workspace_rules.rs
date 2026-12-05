//! A workspace's own Permissions row and its Rules card (Settings, Workspaces). The row only narrows: the same as
//! Main (stores nothing) or Auto, and only while Main is on Full access; otherwise it says what applies and offers
//! nothing. The card has one row per kind of act the guardrails name, Ask or Allow, starting from what the
//! workspace's access already does and keeping only what the person changed; Allow is offered only where it does
//! something. Core resolves both (`workspace_rules::applies`, `workspace_rules::allow_counts`,
//! `Store::workspace_access`, the admins' `Store::workspace_policy`); this page reads that and writes the workspace's
//! own settings document, never Main's.

use std::collections::HashMap;

use gpui::{div, App, Div, ElementId, Global, InteractiveElement, ParentElement, SharedString, Styled, Window};
use nova_data::sequence_core::approval::{Mode, AUTO_ASKS};
use nova_data::sequence_core::pilots::GUARDRAIL_WORDS;
use nova_data::sequence_core::profiles::effective_mode;
use nova_data::sequence_core::workspace_rules::{allow_counts, applies, WorkspaceAccess, ALLOW, ASK};
use nova_kit::overlays::{self, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use serde_json::{json, Value};

use super::data::AUTO_WORD;
use super::state::ui;
use super::ui::{choice_of, meta, open_section, row, ROW_PAD};
use crate::pages::foundations::composer::permissions_hint;

/// The Permissions row's word for a workspace that stores no mode of its own.
pub const SAME_AS_MAIN: &str = "Same as Main";
/// The Rules card's title.
pub const RULES: &str = "Rules";
/// What the card says under its title (`ws-rules-say`, [`rules_say`]): what its answers do where Full access applies,
/// and on Auto.
pub const RULES_FULL: &str = "Allow runs that kind of act as Full access does; Ask waits for your yes every time.";
pub const RULES_AUTO: &str = "On Auto, Allow runs one plain command of its kind without asking: adding packages from a registry without running this project's own scripts (a package's own setup can still run), publishing this project, or deleting one GitHub item such as an issue, never a repository. Sending email and spending always ask, and so do your own guardrails and anything after the agent reads outside content.";
/// Why every row asks and offers nothing: Main, the workspace's admins, or its own mode.
pub const LOCKED_BY_MAIN: &str = "Every kind asks first: Main is not on Full access, and a workspace never runs wider than Main.";
pub const LOCKED_BY_ADMINS: &str = "Every kind asks first: this workspace's admins keep its runs below Full access.";
pub const LOCKED_BY_ASK: &str = "Every kind asks first: this workspace is on Ask first.";
/// A rule's two answers.
pub const ASK_WORD: &str = "Ask";
pub const ALLOW_WORD: &str = "Allow";
/// What a toast says when a pick could not be saved (the store's reason follows it).
pub const NOT_SAVED: &str = "Could not save this workspace's access";

/// The Rules card's name for each kind of act, in [`GUARDRAIL_WORDS`] order.
pub fn rule_name(word: &str) -> &'static str {
    match word {
        "email" => "Sending email",
        "spend" => "Spending",
        "delete" => "Deleting",
        "publish" => "Publishing",
        "install" => "Installing",
        _ => "",
    }
}

/// The Permissions row: the word it shows and the words it offers. Nothing is offered unless Main is on Full access,
/// so the row never widens Main.
pub fn permission_choice(main: Mode, access: &WorkspaceAccess) -> (&'static str, Vec<&'static str>) {
    let shown = if main == Mode::Skip && access.cap.is_none() { SAME_AS_MAIN } else { permissions_hint(applies(main, access)) };
    let offered = if main == Mode::Skip { vec![SAME_AS_MAIN, AUTO_WORD] } else { vec![] };
    (shown, offered)
}

/// The settings patch a Permissions pick writes in the workspace's own document.
pub fn permission_patch(picked: &str) -> Value {
    json!({ "permission": if picked == AUTO_WORD { json!("act_then_tell") } else { Value::Null } })
}

/// What the workspace's access already does with `word`, for a run that starts in `start` (Main's mode under the admins'
/// ceiling): Full access lets it run, every other mode asks first.
fn default_answer(start: Mode, access: &WorkspaceAccess) -> &'static str {
    if applies(start, access) == Mode::Skip {
        ALLOW_WORD
    } else {
        ASK_WORD
    }
}

/// One rule's row for runs that start in `start`: the word it shows and the words it offers. Allow is offered only
/// where it does something: where Full access applies (it is that mode's own answer), or where core counts it
/// ([`allow_counts`]). Everywhere else the row says Ask and offers nothing, as the runs there ask.
pub fn rule_choice(start: Mode, access: &WorkspaceAccess, word: &str) -> (&'static str, Vec<&'static str>) {
    if applies(start, access) != Mode::Skip && !allow_counts(start, access, word) {
        return (ASK_WORD, vec![]);
    }
    let shown = if access.ask.iter().any(|w| w == word) {
        ASK_WORD
    } else if access.allow.iter().any(|w| w == word) {
        ALLOW_WORD
    } else {
        default_answer(start, access)
    };
    (shown, vec![ASK_WORD, ALLOW_WORD])
}

/// The settings patch a rule pick writes: nothing for the answer the access already gives, else that answer.
pub fn rule_patch(start: Mode, access: &WorkspaceAccess, word: &str, picked: &str) -> Value {
    let stored = if picked == default_answer(start, access) {
        Value::Null
    } else if picked == ALLOW_WORD {
        json!(ALLOW)
    } else {
        json!(ASK)
    };
    json!({ "rules": { word: stored } })
}

/// The sample's workspaces when there is no store: the scenes draw them, a pick changes them here.
#[derive(Default)]
struct Sample(HashMap<String, WorkspaceAccess>);
impl Global for Sample {}

/// Main's mode, the mode runs in workspace `ws` start in (Main's under its admins' ceiling) and what the workspace adds,
/// as core resolves them for a run there.
fn read(ws: &str, cx: &mut App) -> (Mode, Mode, WorkspaceAccess) {
    match ui(cx).real.as_ref().map(|r| r.api.clone()) {
        Some(api) => {
            let main = crate::chat::turn::mode(cx);
            // A store or a policy that cannot be read shows the narrowest answer, as core fails closed.
            // The admins' policy caps no mode (full auto 2e): it only lists the agents a workspace allows.
            let read = api.ui_store().lock().map_err(drop).and_then(|s| Ok((s.workspace_access(ws), s.workspace_policy(ws).map_err(drop)?)));
            let (access, ceiling) = match read {
                Ok((access, _)) => (access, None),
                Err(()) => (WorkspaceAccess { cap: Some(Mode::Ask), ..Default::default() }, Some(Mode::Ask)),
            };
            (main, effective_mode(main, ceiling), access)
        }
        None => (Mode::Skip, Mode::Skip, cx.default_global::<Sample>().0.get(ws).cloned().unwrap_or_default()),
    }
}

/// Stages the sample's workspace `ws` at mode `cap` (the scenes); the person's data is never staged.
pub fn stage(ws: &str, cap: Mode, cx: &mut App) {
    if ui(cx).real.is_none() {
        cx.default_global::<Sample>().0.entry(ws.to_string()).or_default().cap = Some(cap);
    }
}

/// Writes `patch` into workspace `ws`'s own settings document.
pub fn write(ws: &str, patch: Value, window: &mut Window, cx: &mut App) {
    match ui(cx).real.as_ref().map(|r| r.api.clone()) {
        Some(api) => {
            if let Err(e) = super::real::settings(&api, "app_settings_set", json!({ "workspace": ws, "patch": patch })) {
                overlays::toast(Toast::error(NOT_SAVED).detail(e), cx);
            }
        }
        None => {
            let s = cx.default_global::<Sample>().0.entry(ws.to_string()).or_default();
            if let Some(p) = patch.get("permission") {
                s.cap = p.as_str().and_then(nova_data::sequence_core::workspace_rules::mode_of);
            }
            for (w, r) in patch.get("rules").and_then(Value::as_object).into_iter().flatten() {
                s.ask.retain(|x| x != w);
                s.allow.retain(|x| x != w);
                match r.as_str() {
                    Some(ASK) => s.ask.push(w.clone()),
                    Some(ALLOW) => s.allow.push(w.clone()),
                    _ => {}
                }
            }
        }
    }
    window.refresh();
}

/// What the card says under its title, for Main's mode `main` and runs that start in `start` (`main` under the admins'
/// ceiling): what Allow does where Full access applies or on Auto, else why every row asks.
pub fn rules_say(main: Mode, start: Mode, access: &WorkspaceAccess) -> &'static str {
    match (main, start, applies(start, access)) {
        (Mode::Skip, Mode::Skip, Mode::Skip) => RULES_FULL,
        (Mode::Skip, Mode::Skip, Mode::Auto) => RULES_AUTO,
        (Mode::Skip, Mode::Skip, _) => LOCKED_BY_ASK,
        (Mode::Skip, ..) => LOCKED_BY_ADMINS,
        _ => LOCKED_BY_MAIN,
    }
}

/// The Permissions row of workspace `ws` on the person's data: the word it shows and the words it offers.
pub fn permission_now(ws: &str, cx: &mut App) -> (&'static str, Vec<&'static str>) {
    let (main, _, access) = read(ws, cx);
    permission_choice(main, &access)
}

/// Rule `word`'s row of workspace `ws` on the person's data: the word it shows and the words it offers.
pub fn rule_now(ws: &str, word: &str, cx: &mut App) -> (&'static str, Vec<&'static str>) {
    let (_, start, access) = read(ws, cx);
    rule_choice(start, &access, word)
}

/// What workspace `ws`'s Rules card says under its title on the person's data.
pub fn rules_say_now(ws: &str, cx: &mut App) -> &'static str {
    let (main, start, access) = read(ws, cx);
    rules_say(main, start, &access)
}

/// A select, or the word alone when nothing can be picked. Selector `{sel}-pick`.
fn control(sel: String, shown: &'static str, offered: Vec<&'static str>, on: impl Fn(SharedString, &mut Window, &mut App) + 'static, cx: &App) -> Div {
    let pick = format!("{sel}-pick");
    if offered.is_empty() {
        return meta(shown, cx).debug_selector(move || pick);
    }
    let options = offered.into_iter().map(SharedString::from).collect();
    div().debug_selector(move || pick).flex_none().child(choice_of(sel, shown, options).on_pick(on))
}

/// The workspace page's Permissions row (`ws-permission`), with Auto's sentence under it while Auto applies
/// (`ws-permission-auto`).
pub fn permission_row(ws: &SharedString, title: &'static str, last: bool, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let (main, _, access) = read(ws, cx);
    let (shown, offered) = permission_choice(main, &access);
    let id = ws.clone();
    let pick = control("ws-permission".into(), shown, offered, move |w, win, cx| write(&id, permission_patch(&w), win, cx), cx);
    let r = row("ws-permission", title).flush().role(Role::BODY).last(last).right(pick);
    let auto = (applies(main, &access) == Mode::Auto).then(|| {
        div().px(u(ROW_PAD)).pb(u(nova_kit::units::sp_6)).child(label(AUTO_ASKS, Role::META, t.text3).w_full().min_w_0().whitespace_normal().debug_selector(|| "ws-permission-auto".into()))
    });
    div().flex().flex_col().child(r).children(auto)
}

/// The workspace's Rules card (`ws-rules`): what its answers do (`ws-rules-say`), then a row per kind of act
/// (`ws-rule-{word}`).
pub fn card(ws: &SharedString, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let (main, start, access) = read(ws, cx);
    let say = label(rules_say(main, start, &access), Role::META, t.text3).w_full().min_w_0().whitespace_normal().debug_selector(|| "ws-rules-say".into());
    let mut c = open_section(RULES, None, cx).debug_selector(|| "ws-rules".into()).child(div().px(u(ROW_PAD)).py(u(nova_kit::units::sp_6)).child(say));
    for (i, word) in GUARDRAIL_WORDS.into_iter().enumerate() {
        let (shown, offered) = rule_choice(start, &access, word);
        let (id, acc) = (ws.clone(), access.clone());
        let on = move |picked: SharedString, win: &mut Window, cx: &mut App| write(&id, rule_patch(start, &acc, word, &picked), win, cx);
        let pick = control(format!("ws-rule-{word}"), shown, offered, on, cx);
        let r = row(ElementId::Name(format!("ws-rule-{word}").into()), rule_name(word)).flush().role(Role::BODY).last(i + 1 == GUARDRAIL_WORDS.len());
        c = c.child(r.right(pick));
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use nova_shell::{Chrome, Route};

    fn access(cap: Option<Mode>, ask: &[&str], allow: &[&str]) -> WorkspaceAccess {
        let v = |l: &[&str]| l.iter().map(|w| w.to_string()).collect();
        WorkspaceAccess { cap, ask: v(ask), allow: v(allow) }
    }

    /// Every sentence the row and the card draw, word for word.
    #[test]
    fn the_rows_say_these_words() {
        assert_eq!([SAME_AS_MAIN, RULES, ASK_WORD, ALLOW_WORD, NOT_SAVED], ["Same as Main", "Rules", "Ask", "Allow", "Could not save this workspace's access"]);
        assert_eq!(GUARDRAIL_WORDS.map(rule_name), ["Sending email", "Spending", "Deleting", "Publishing", "Installing"], "one row per guardrail word, in its order");
        assert_eq!(RULES_FULL, "Allow runs that kind of act as Full access does; Ask waits for your yes every time.");
        assert_eq!(RULES_AUTO, "On Auto, Allow runs one plain command of its kind without asking: adding packages from a registry without running this project's own scripts (a package's own setup can still run), publishing this project, or deleting one GitHub item such as an issue, never a repository. Sending email and spending always ask, and so do your own guardrails and anything after the agent reads outside content.");
        assert_eq!(LOCKED_BY_MAIN, "Every kind asks first: Main is not on Full access, and a workspace never runs wider than Main.");
        assert_eq!(LOCKED_BY_ADMINS, "Every kind asks first: this workspace's admins keep its runs below Full access.");
        assert_eq!(LOCKED_BY_ASK, "Every kind asks first: this workspace is on Ask first.");
        assert_eq!(AUTO_ASKS, "Auto asks before it deletes, pushes, publishes, sends email, goes online, runs a command it does not know, calls a connector, edits outside the folder or uses your screen.");
    }

    /// With Main on Full access the row offers the same as Main or Auto. With Main on Auto or Ask it offers nothing
    /// and says what applies, and a wider mode written by hand reads as Main's.
    #[test]
    fn the_permission_row_never_offers_wider_than_main() {
        assert_eq!(permission_choice(Mode::Skip, &access(None, &[], &[])), (SAME_AS_MAIN, vec![SAME_AS_MAIN, AUTO_WORD]));
        assert_eq!(permission_choice(Mode::Skip, &access(Some(Mode::Auto), &[], &[])).0, AUTO_WORD);
        for main in [Mode::Auto, Mode::Ask] {
            for cap in [None, Some(Mode::Auto), Some(Mode::Skip)] {
                let (shown, offered) = permission_choice(main, &access(cap, &[], &[]));
                assert!(offered.is_empty(), "{main:?} {cap:?}");
                assert_eq!(shown, permissions_hint(main), "{main:?} {cap:?}");
            }
        }
        assert_eq!(permission_patch(AUTO_WORD), json!({ "permission": "act_then_tell" }));
        assert_eq!(permission_patch(SAME_AS_MAIN), json!({ "permission": null }), "the same as Main stores nothing");
    }

    /// A rule starts from what the access does, stores only a change, and offers nothing while Main is not on Full
    /// access, where Allow could widen nothing.
    #[test]
    fn a_rule_starts_from_the_access_and_stores_only_a_change() {
        let full = access(None, &[], &[]);
        let auto = access(Some(Mode::Auto), &[], &[]);
        assert_eq!(rule_choice(Mode::Skip, &full, "delete"), (ALLOW_WORD, vec![ASK_WORD, ALLOW_WORD]));
        assert_eq!(rule_choice(Mode::Skip, &auto, "delete").0, ASK_WORD);
        assert_eq!(rule_choice(Mode::Skip, &access(None, &["delete"], &[]), "delete").0, ASK_WORD);
        assert_eq!(rule_choice(Mode::Skip, &access(Some(Mode::Auto), &[], &["delete"]), "delete").0, ALLOW_WORD);
        for main in [Mode::Auto, Mode::Ask] {
            assert_eq!(rule_choice(main, &access(None, &[], &["delete"]), "delete"), (ASK_WORD, vec![]), "{main:?}");
        }
        assert_eq!(rule_patch(Mode::Skip, &full, "delete", ASK_WORD), json!({ "rules": { "delete": "ask" } }));
        assert_eq!(rule_patch(Mode::Skip, &full, "delete", ALLOW_WORD), json!({ "rules": { "delete": null } }));
        assert_eq!(rule_patch(Mode::Skip, &auto, "delete", ALLOW_WORD), json!({ "rules": { "delete": "allow" } }));
        assert_eq!(rule_patch(Mode::Skip, &auto, "delete", ASK_WORD), json!({ "rules": { "delete": null } }));
    }

    /// Allow is offered only where it does something: where Full access applies (it is that mode's own answer), or where
    /// core counts it, which is Main on Full access under no admins' ceiling, the workspace on Auto and a kind with acts.
    /// Everywhere else the row says Ask, though Allow is stored, and offers nothing.
    #[test]
    fn allow_is_offered_only_where_it_does_something() {
        use nova_data::sequence_core::profiles::effective_mode;
        let mut counted = vec![];
        for main in [Mode::Skip, Mode::Auto, Mode::Ask] {
            for ceiling in [None, Some(Mode::Auto)] {
                for cap in [None, Some(Mode::Skip), Some(Mode::Auto), Some(Mode::Ask)] {
                    for word in GUARDRAIL_WORDS {
                        let open = main == Mode::Skip && ceiling.is_none();
                        let full = open && cap.is_none_or(|c| c == Mode::Skip);
                        let by_allow = open && cap == Some(Mode::Auto) && ["delete", "publish", "install"].contains(&word);
                        let row = rule_choice(effective_mode(main, ceiling), &access(cap, &[], &[word]), word);
                        let want = if full || by_allow { (ALLOW_WORD, vec![ASK_WORD, ALLOW_WORD]) } else { (ASK_WORD, vec![]) };
                        assert_eq!(row, want, "{main:?} {ceiling:?} {cap:?} {word}");
                        if by_allow {
                            counted.push(word);
                        }
                    }
                }
            }
        }
        assert_eq!(counted, ["delete", "publish", "install"], "on Auto, only the kinds with acts");
    }

    /// The sentence says what Allow does where a row offers it, and why every row asks where none does: Main, the
    /// workspace's admins, or the workspace's own Ask first.
    #[test]
    fn the_sentence_says_what_allow_does_here_or_why_every_row_asks() {
        use nova_data::sequence_core::profiles::effective_mode;
        assert_eq!(rules_say(Mode::Skip, Mode::Skip, &access(None, &[], &[])), RULES_FULL);
        assert_eq!(rules_say(Mode::Skip, Mode::Skip, &access(Some(Mode::Auto), &[], &[])), RULES_AUTO);
        for main in [Mode::Auto, Mode::Ask] {
            assert_eq!(rules_say(main, main, &access(Some(Mode::Auto), &[], &[])), LOCKED_BY_MAIN, "{main:?}");
        }
        assert_eq!(rules_say(Mode::Skip, Mode::Auto, &access(None, &[], &[])), LOCKED_BY_ADMINS);
        assert_eq!(rules_say(Mode::Skip, Mode::Skip, &access(Some(Mode::Ask), &[], &[])), LOCKED_BY_ASK);
        for main in [Mode::Skip, Mode::Auto, Mode::Ask] {
            for ceiling in [None, Some(Mode::Auto), Some(Mode::Ask)] {
                for cap in [None, Some(Mode::Skip), Some(Mode::Auto), Some(Mode::Ask)] {
                    let (start, a) = (effective_mode(main, ceiling), access(cap, &[], &[]));
                    let locked = GUARDRAIL_WORDS.iter().all(|w| rule_choice(start, &a, w).1.is_empty());
                    let said = rules_say(main, start, &a);
                    assert_eq!(locked, [LOCKED_BY_MAIN, LOCKED_BY_ADMINS, LOCKED_BY_ASK].contains(&said), "{main:?} {ceiling:?} {cap:?}");
                }
            }
        }
    }

    /// The scenes' stages put the sample's workspace on Auto (`:rules-auto`) or Ask first (`:rules-ask`), and its card
    /// then says what core says there: Allow for the kinds with acts only, or every row locked with why; at 720 and
    /// beside the list it stays inside the detail pane (604w, 604y, 604z).
    #[gpui::test]
    fn the_rules_stages_draw_the_card_on_auto_and_on_ask_first(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        for (stage, say, install) in [("rules-auto", RULES_AUTO, (ASK_WORD, vec![ASK_WORD, ALLOW_WORD])), ("rules-ask", LOCKED_BY_ASK, (ASK_WORD, vec![]))] {
            let route = Route::SettingsPage(format!("workspaces/harbor:{stage}").into());
            let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(route, Chrome::Mac));
            let vcx: &mut VisualTestContext = vcx;
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1500.)));
            vcx.run_until_parked();
            assert!(vcx.debug_bounds("ws-rules-say").is_some(), "{stage}");
            assert_eq!(vcx.update(|_, cx| rules_say_now("harbor", cx)), say, "{stage}");
            assert_eq!(vcx.update(|_, cx| rule_now("harbor", "email", cx)), (ASK_WORD, vec![]), "{stage}: email");
            assert_eq!(vcx.update(|_, cx| rule_now("harbor", "install", cx)), install, "{stage}: install");
            // At the minimum window and beside the list, every row's answer stays in the pane (the sentence's wrap is the
            // shots' to show: a line that does not wrap still reports its parent's width).
            for w in [720., 1404.] {
                vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(1500.)));
                vcx.run_until_parked();
                let pane = vcx.debug_bounds("ws-detail").expect("the detail pane");
                for sel in ["ws-rule-email-pick", "ws-rule-install-pick"] {
                    let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{stage} w={w}: {sel} drawn"));
                    assert!(b.left() >= pane.left() && b.right() <= pane.right(), "{stage} w={w}: {sel} {b:?} runs past {pane:?}");
                }
            }
        }
    }

    /// The sample's workspace page draws the row and the card; Auto picked there draws its sentence under the row.
    #[gpui::test]
    fn a_workspace_page_draws_the_row_the_card_and_autos_sentence_once_auto_applies(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
        let vcx: &mut VisualTestContext = vcx;
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        vcx.run_until_parked();
        for sel in ["ws-permission-pick", "ws-rules", "ws-rules-say", "ws-rule-email-pick", "ws-rule-install-pick"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{sel}");
        }
        assert!(vcx.debug_bounds("ws-permission-auto").is_none(), "Full access draws no sentence");
        vcx.update(|w, cx| write("harbor", permission_patch(AUTO_WORD), w, cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("ws-permission-auto").is_some(), "Auto's sentence");
    }
}
