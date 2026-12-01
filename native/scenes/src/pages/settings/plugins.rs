//! Plugins on the person's machine: each installed plugin as a card, its tools one per row, each with what a call may do
//! (Read, Draft, Write or Send). A tool the plugin declared no scope for reads Write, as the core treats it.
//! "Add a plugin" takes a plugin folder's path, or a pick from the shipped catalog (`Api::plugin_catalog`), and previews
//! it (`Api::plugin_preview`, the folder or the entry's id): its tools with the scope each will run with, and one masked
//! field for each secret an install would ask for. Preview installs nothing; a folder that would not install shows as an error toast. Install
//! (`Api::plugin_install`) runs once every field is filled, off the window's thread, and the plugin then shows as an
//! installed card, switched on for no agent. Each installed card has Uninstall (after a confirm).

use gpui::{div, App, AppContext, Div, ElementId, Entity, Global, InteractiveElement, IntoElement, ParentElement, Styled, Window};
use nova_data::seq_mcp::plugins::{Preview, PreviewTool};
use nova_data::seq_mcp::PluginKind;
use nova_data::sequence_core::connectors::{Connector, Scope};
use nova_kit::controls::{pill_tag, Button, ButtonKind, TextField};
use nova_kit::overlays::{self, Toast};
use nova_kit::typeface::Role;
use nova_kit::{u, ActiveTheme};

use super::state::{ui, update};
use super::ui::{row, open_section};

/// How wide the folder field stands in its row.
const FOLDER_FIELD_W: f32 = 320.0;

/// The Add a plugin section's kept state: the folder field and the last preview.
#[derive(Default)]
struct Add {
    field: Option<Entity<TextField>>,
    shown: Option<Preview>,
    /// One masked field per secret the preview lists; the folder the preview read; an install in flight.
    secrets: Vec<(String, Entity<TextField>)>,
    dir: String,
    busy: bool,
}

impl Global for Add {}

fn add(cx: &mut App) -> &mut Add {
    if !cx.has_global::<Add>() {
        cx.set_global(Add::default());
    }
    cx.global_mut::<Add>()
}

fn folder_field(cx: &mut App) -> Entity<TextField> {
    if let Some(f) = add(cx).field.clone() {
        return f;
    }
    let f = cx.new(|cx| TextField::new("Path to a plugin folder", Role::BODY, cx));
    add(cx).field = Some(f.clone());
    f
}

/// Replace the secret fields with one per name; the old ones are wiped now, not when their last handle drops.
fn set_secrets(names: &[String], cx: &mut App) {
    for (_, f) in std::mem::take(&mut add(cx).secrets) {
        f.update(cx, |f, cx| f.set_text("", cx));
    }
    let fields = names.iter().map(|n| (n.clone(), cx.new(|cx| TextField::new("Paste the value", Role::BODY, cx).secure()))).collect();
    add(cx).secrets = fields;
}

/// Forget the preview: its card, its fields and what was typed in them.
fn clear_preview(cx: &mut App) {
    set_secrets(&[], cx);
    let a = add(cx);
    a.shown = None;
    a.dir.clear();
}

/// What the sample's Preview shows (the sample has no folders to read).
pub fn sample_preview() -> Preview {
    let t = |name: &str, scope, undeclared| PreviewTool { name: name.into(), description: "Closes an issue and says why".into(), scope, undeclared };
    Preview {
        id: "tracker".into(),
        name: "Tracker".into(),
        version: "1.3".into(),
        kind: PluginKind::Tool,
        secrets: vec!["TRACKER_TOKEN".into()],
        tools: vec![t("close_issue", Scope::Write, true)],
    }
}

/// Read the folder in the field. A folder that would not install is an error toast with the reason; nothing is installed.
fn run_preview(cx: &mut App) {
    if add(cx).busy {
        return;
    }
    let dir = folder_field(cx).read(cx).text().trim().to_string();
    let result = match ui(cx).real.as_ref().map(|r| r.api.plugin_preview(dir.clone())) {
        Some(r) => r,
        None => Ok(sample_preview()),
    };
    show_preview(dir, result, cx);
}

/// The shipped catalog: the person's app asks its API, the sample shows the same list.
pub fn catalog(cx: &mut App) -> Vec<nova_data::seq_shell::catalog::Entry<'static>> {
    ui(cx).real.as_ref().map(|r| r.api.plugin_catalog()).unwrap_or_else(|| nova_data::seq_shell::catalog::CATALOG.to_vec())
}

/// Preview a catalog entry by its id, into the same card a folder fills. The id resolves to a git clone, so on the
/// person's data it runs off the window's thread; Preview and Install wait for it.
fn pick(id: String, cx: &mut App) {
    if add(cx).busy {
        return;
    }
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else {
        return show_preview(id, Ok(sample_preview()), cx);
    };
    add(cx).busy = true;
    let job = nova_data::seq_shell::rt::spawn_blocking({ let id = id.clone(); move || api.plugin_preview(id) });
    cx.spawn(async move |cx| {
        let r = job.await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| {
            add(cx).busy = false;
            show_preview(id, r, cx);
        });
    })
    .detach();
}

/// Show what `src` previewed as, or the reason it would not install as an error toast with no card.
fn show_preview(src: String, result: Result<Preview, String>, cx: &mut App) {
    match result {
        Ok(p) => {
            set_secrets(&p.secrets, cx);
            let a = add(cx);
            a.dir = src;
            a.shown = Some(p);
        }
        Err(e) => {
            clear_preview(cx);
            overlays::toast(Toast::error("Could not preview that plugin").detail(e), cx);
        }
    }
    cx.refresh_windows();
}

/// Install the previewed folder. Refused with a toast while any secret field is empty. The install copies files and
/// writes the vault, so it runs on the seq-shell runtime and lands back on the window.
fn run_install(window: &mut Window, cx: &mut App) {
    if add(cx).busy {
        return;
    }
    let Some(api) = nova_data::api(cx) else { return };
    let Some(p) = add(cx).shown.clone() else { return };
    let held = add(cx).secrets.clone();
    let values: Vec<(String, String)> = held.iter().map(|(k, f)| (k.clone(), f.read(cx).text().to_string())).collect();
    if let Some((k, _)) = values.iter().find(|(_, v)| v.trim().is_empty()) {
        overlays::toast(Toast::error("Fill in every value first").detail(format!("{k} is empty.")), cx);
        return;
    }
    let secrets: Vec<nova_data::sequence_core::connectors::SecretValue> =
        values.iter().map(|(k, v)| nova_data::serde_json::from_value(nova_data::serde_json::json!({"key": k, "value": v, "place": "env"})).expect("a secret")).collect();
    let dir = add(cx).dir.clone();
    add(cx).busy = true;
    let handle = window.window_handle();
    let job = nova_data::seq_shell::rt::spawn(async move { api.plugin_install(dir, Some(secrets)).await });
    cx.spawn(async move |cx| {
        let r = job.await;
        cx.update(|cx| {
            add(cx).busy = false;
            match r {
                Ok(Ok(_)) => {
                    clear_preview(cx);
                    overlays::toast(Toast::done(format!("Installed {}. Switch it on for an agent in Tools.", p.name)), cx);
                    let _ = handle.update(cx, |_, w, cx| {
                        if overlays::is_open(DIALOG, cx) {
                            overlays::close(w, cx);
                        }
                        update(w, cx, |s| s.reload())
                    });
                }
                Ok(Err(e)) => overlays::toast(Toast::error("Could not install that plugin").detail(e), cx),
                Err(e) => overlays::toast(Toast::error("Could not install that plugin").detail(e.to_string()), cx),
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The page's Add a plugin: one row whose button opens the add dialog (the step dialog Add provider and Add MCP server
/// use, Max Nov 22: one shared component).
pub fn add_section(cx: &mut App) -> Div {
    let b = Button::setting("plugin-add-open", "Add a plugin", ButtonKind::Secondary).icon("plus").on_click(|_, w, cx| open_dialog(w, cx));
    let r = row("plugin-add-row", "From the catalog or a folder").flush().sub("Check it, then install. It stays off for every agent until you switch it on.").right(div().debug_selector(|| "plugin-add-open".into()).child(b)).last(true);
    open_section("Add a plugin", None, cx).debug_selector(|| "plugin-add".into()).child(r)
}

/// The add dialog's overlay id.
const DIALOG: &str = "plugin-add-dialog";
/// The add dialog's steps: pick a plugin, then review what it gives and install it.
pub const STEPS: [&str; 2] = ["Plugin", "Review"];

thread_local! {
    /// Scenes (615a): the add dialog opens once the page is drawn, on the sample's Review.
    static STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Scenes: Add a plugin open on Review (the sample's preview), as a pick would leave it.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_dialog() {
    STAGE.with(|b| b.set(true));
}

/// Scenes: opens the staged dialog once, on Review with the sample's preview (the page calls it with its window).
pub fn open_staged(window: &mut Window, cx: &mut App) {
    if STAGE.with(|b| b.replace(false)) {
        window.defer(cx, |w, cx| {
            open_dialog(w, cx);
            show_preview("tracker".into(), Ok(sample_preview()), cx);
        });
    }
}

/// Opens Add a plugin at its first step (a preview left from before goes).
pub fn open_dialog(window: &mut Window, cx: &mut App) {
    clear_preview(cx);
    let mut o = crate::pages::modal::overlay_plain(super::master_detail::DIALOG_W, true, |window, cx| dialog(window, cx).into_any_element());
    o.id = DIALOG.into();
    let o = o.on_close(|_, cx| clear_preview(cx));
    // Over the Settings sheet, not in its place: closing the dialog returns to the same page (as Add provider).
    overlays::open_over(o, window, cx);
}

/// The dialog: Plugin (a folder or a catalog entry, each with Preview) until a preview lands, then Review (its tools
/// with their scopes, a masked field per secret) with Install.
fn dialog(window: &mut Window, cx: &mut App) -> Div {
    use super::master_detail as md;
    let shown = add(cx).shown.clone();
    let step = usize::from(shown.is_some());
    let (body, acts) = match shown {
        None => {
            let f = folder_field(cx);
            let field = div().debug_selector(|| "plugin-folder-field".into()).flex_1().min_w_0().max_w(u(FOLDER_FIELD_W)).child(nova_kit::controls::pill_host_h(&f, None, nova_kit::units::sp_14, false, cx));
            let pill = div().debug_selector(|| "plugin-preview".into()).flex_none().child(Button::setting("plugin-preview-go", "Preview", ButtonKind::Secondary).on_click(|_, _, cx| run_preview(cx)));
            let mut list = div().px(u(md::DETAIL_PAD)).flex().flex_col().child(row("plugin-add-folder", "Plugin folder").flush().fill().right(field).right(pill));
            // Each catalog entry previews by its id into the same Review a typed folder fills.
            let entries = catalog(cx);
            let n = entries.len();
            for (i, e) in entries.into_iter().enumerate() {
                let (id, sel) = (e.id.to_string(), format!("plugin-catalog-{}", e.id));
                let go = Button::setting(ElementId::Name(format!("{sel}-go").into()), "Preview", ButtonKind::Secondary).on_click(move |_, _, cx| pick(id.clone(), cx));
                list = list.child(row(ElementId::Name(sel.clone().into()), e.name).flush().sub(e.note).right(div().debug_selector(move || format!("{sel}-pick")).flex_none().child(go)).last(i + 1 == n));
            }
            (list, vec![md::foot_button("plugin-add-cancel", "Cancel", ButtonKind::Text, |w, cx| overlays::close(w, cx))])
        }
        Some(p) => {
            let fields = add(cx).secrets.clone();
            let busy = add(cx).busy;
            let card = div().px(u(md::DETAIL_PAD)).child(preview_card(&p, &fields, cx));
            let acts = vec![
                md::foot_button("plugin-add-back", "Back", ButtonKind::Quiet, |w, cx| {
                    clear_preview(cx);
                    w.refresh();
                }),
                md::foot_primary("plugin-install", if busy { "Installing\u{2026}" } else { "Install" }, !busy, run_install),
            ];
            (card, acts)
        }
    };
    let stepper = md::stepper("plugin-add", &STEPS, step, window, cx);
    md::dialog("plugin-add-card", "Add a plugin", Some("Tools a plugin gives your Pilots, checked before it installs.".into()), "plugin-add-close", stepper, body, md::dialog_foot(acts, cx), cx)
}

/// The previewed plugin's card: name and version, a row per tool with its scope tag (and a note when it declared none),
/// and a masked field per secret an install would ask for (Install is the dialog's foot).
pub fn preview_card(p: &Preview, fields: &[(String, Entity<TextField>)], cx: &App) -> Div {
    let mut s = open_section(format!("{} {}", p.name, p.version), None, cx).debug_selector(|| "plugin-preview-card".into()).child(gives_line("plugin-preview-gives".into(), p.kind, p.tools.len(), cx));
    for tool in &p.tools {
        let mut r = row(ElementId::Name(format!("plugin-preview-tool-{}", tool.name).into()), tool.name.clone()).flush();
        if !tool.description.trim().is_empty() {
            r = r.detail_at(super::ui::DETAIL_X, tool.description.clone());
        }
        r = r.right(pill_tag(scope_word(tool.scope), None, cx));
        if tool.undeclared {
            r = r.right(pill_tag(UNDECLARED, None, cx));
        }
        s = s.child(r);
    }
    let n = fields.len();
    for (i, (name, f)) in fields.iter().enumerate() {
        let host = nova_kit::controls::pill_host_h(f, None, nova_kit::units::sp_14, false, cx);
        let sel = format!("plugin-secret-{name}");
        s = s.child(row(ElementId::Name(sel.clone().into()), name.clone()).flush().fill().right(div().debug_selector(move || sel.clone()).flex_1().min_w_0().max_w(u(FOLDER_FIELD_W)).child(host)).last(i + 1 == n));
    }
    s
}

/// The note on a tool whose manifest named no scope.
pub const UNDECLARED: &str = "No scope declared, runs as Write";

/// One installed plugin: its name, version and each tool with its scope.
#[derive(Clone, Debug, PartialEq)]
pub struct Plugin {
    /// The plugin's id (what `Api::plugin_uninstall` takes).
    pub id: String,
    pub name: String,
    pub version: String,
    pub tools: Vec<(String, Scope)>,
    /// What the plugin is to a Pilot: tools to call, a source to read, or a feed.
    pub kind: PluginKind,
    /// What each tool does, in its manifest's words, by tool name (owner, Nov 19 review 5: a plugin says what it
    /// gives an agent). Empty when the kept manifest is gone.
    pub about: std::collections::BTreeMap<String, String>,
}

/// What a plugin of `kind` with `n` tools gives a Pilot, in one line over its tools.
pub fn gives(kind: PluginKind, n: usize) -> String {
    match kind {
        PluginKind::Tool if n == 1 => "Gives your Pilots 1 tool to call".into(),
        PluginKind::Tool => format!("Gives your Pilots {n} tools to call"),
        PluginKind::Sync => "Gives your Pilots a source to read, kept up to date".into(),
        PluginKind::Events => "Posts each new event to its own thread for your Pilots".into(),
    }
}

/// [`gives`] as the quiet first line of a plugin's card.
fn gives_line(sel: String, kind: PluginKind, n: usize, cx: &App) -> Div {
    let t = cx.theme().clone();
    div()
        .debug_selector(move || sel)
        .px(u(super::ui::ROW_PAD))
        .py(u(nova_kit::units::sp_5))
        .border_b(nova_kit::units::hair(0.5))
        .border_color(t.hairline)
        .child(nova_kit::typeface::label(gives(kind, n), Role::SECONDARY, t.text2))
}

/// The word a scope shows as.
pub fn scope_word(s: Scope) -> &'static str {
    match s {
        Scope::Read => "Read",
        Scope::Draft => "Draft",
        Scope::Write => "Write",
        Scope::Send => "Send",
    }
}

/// The installed plugins among `connectors`. Tool names come from the manifest kept under `data` with the installed
/// version; if it is gone, from the scopes the connector holds.
pub fn installed(connectors: &[Connector], data: &std::path::Path) -> Vec<Plugin> {
    connectors
        .iter()
        .filter_map(|c| {
            let p = c.extra.get("plugin")?;
            let (id, version) = (p.get("id")?.as_str()?, p.get("version")?.as_str()?);
            let manifest = std::fs::read_to_string(data.join("plugins").join(id).join(version).join("plugin.json"))
                .ok()
                .and_then(|t| nova_data::seq_mcp::PluginManifest::parse(&t).ok());
            let kind = manifest.as_ref().map(|m| m.kind).unwrap_or_default();
            let about = manifest.as_ref().map(|m| m.tools.iter().filter(|t| !t.description.trim().is_empty()).map(|t| (t.name.clone(), t.description.clone())).collect()).unwrap_or_default();
            let names: Vec<String> = match manifest {
                Some(m) => m.tools.into_iter().map(|t| t.name).collect(),
                None => c.tool_scopes.keys().cloned().collect(),
            };
            let tools = names.into_iter().map(|n| { let s = c.tool_scopes.get(&n).copied().unwrap_or(Scope::Write); (n, s) }).collect();
            Some(Plugin { id: id.to_string(), name: c.name.clone(), version: version.to_string(), tools, kind, about })
        })
        .collect()
}

/// The sample's plugin: three tools that each do something different.
pub fn sample() -> Plugin {
    let t = |n: &str, s| (n.to_string(), s);
    let about = [("list_issues", "Lists the open issues in a project"), ("draft_reply", "Drafts a reply for you to send"), ("send_digest", "Emails the weekly digest to the team")];
    Plugin {
        id: "tracker".into(),
        name: "Tracker".into(),
        version: "1.2".into(),
        tools: vec![t("list_issues", Scope::Read), t("draft_reply", Scope::Draft), t("send_digest", Scope::Send)],
        kind: PluginKind::Tool,
        about: about.into_iter().map(|(n, d)| (n.to_string(), d.to_string())).collect(),
    }
}

/// Remove the plugin with `id` after a confirm: its connector, secrets and kept versions go; the page reads again.
fn uninstall(id: String, name: String, w: &mut Window, cx: &mut App) {
    overlays::context::confirm(
        "plugin-uninstall-confirm",
        format!("Uninstall {name}?"),
        Some("Its tools and the secrets saved for it go. This cannot be undone.".into()),
        "Uninstall",
        true,
        move |w, cx| {
            let done = ui(cx).real.as_ref().map(|r| r.api.plugin_uninstall(id.clone()));
            match done {
                Some(Ok(done)) => {
                    update(w, cx, |s| s.reload());
                    if !done.unremoved_secrets.is_empty() {
                        let n = done.unremoved_secrets.len();
                        overlays::toast(
                            Toast::error(format!("{n} secret{} could not be removed from the keychain", if n == 1 { "" } else { "s" }))
                                .detail(done.unremoved_secrets.join(", ")),
                            cx,
                        );
                    }
                }
                Some(Err(e)) => overlays::toast(Toast::error("Could not uninstall that plugin").detail(e), cx),
                None => {}
            }
        },
        w,
        cx,
    );
}

/// A plugin's card: its name with the version and an Uninstall button, then a row per tool with its scope tag.
pub fn card(p: &Plugin, cx: &App) -> Div {
    let (id, name) = (p.id.clone(), p.name.clone());
    let off = div()
        .debug_selector({ let n = p.name.clone(); move || format!("plugin-uninstall-{n}") })
        .child(Button::setting(ElementId::Name(format!("plugin-uninstall-go-{}", p.id).into()), "Uninstall", ButtonKind::Destructive).on_click(move |_, w, cx| uninstall(id.clone(), name.clone(), w, cx)))
        .into_any_element();
    let mut s = open_section(format!("{} {}", p.name, p.version), Some(off), cx).debug_selector({ let n = p.name.clone(); move || format!("plugin-card-{n}") });
    let n = p.tools.len();
    s = s.child(gives_line(format!("plugin-gives-{}", p.name), p.kind, n, cx));
    for (i, (tool, scope)) in p.tools.iter().enumerate() {
        let mut r = row(ElementId::Name(format!("plugin-tool-{}-{tool}", p.name).into()), tool.clone()).flush();
        if let Some(does) = p.about.get(tool) {
            r = r.detail_at(super::ui::DETAIL_X, does.clone());
        }
        s = s.child(r.right(pill_tag(scope_word(*scope), None, cx)).last(i + 1 == n));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_data::serde_json::json;

    fn connector(scopes: nova_data::serde_json::Value) -> Connector {
        nova_data::serde_json::from_value(json!({
            "id": "c1", "name": "Mailer", "server": "seqc_mailer", "kind": "stdio", "created_at": 0,
            "tool_scopes": scopes,
            "plugin": {"id": "mailer", "version": "2"}
        }))
        .expect("a connector")
    }

    /// A plugin with a read tool, a send tool and one with no declared scope shows Read, Send and Write.
    #[test]
    fn a_plugins_tools_show_their_declared_scopes() {
        let dir = std::env::temp_dir().join(format!("seq-plugins-card-{}", std::process::id()));
        let at = dir.join("plugins/mailer/2");
        std::fs::create_dir_all(&at).unwrap();
        let tool = |n: &str, scope: Option<&str>| {
            let mut t = json!({"name": n, "description": "d", "input_schema": {}, "risk": "ask"});
            if let Some(s) = scope {
                t["scope"] = json!(s);
            }
            t
        };
        let m = json!({"id": "mailer", "name": "Mailer", "version": "2", "secrets": [], "entry": "bin/p", "files": [{"path": "bin/p", "sha256": "0".repeat(64)}],
            "tools": [tool("inbox", Some("read")), tool("send", Some("send")), tool("cleanup", None)]});
        std::fs::write(at.join("plugin.json"), m.to_string()).unwrap();
        let c = connector(json!({"inbox": "read", "send": "send"}));
        let found = installed(&[c], &dir);
        let words: Vec<_> = found[0].tools.iter().map(|(n, s)| (n.as_str(), scope_word(*s))).collect();
        assert_eq!(words, [("inbox", "Read"), ("send", "Send"), ("cleanup", "Write")]);
        // Review 5: the card says what the plugin gives an agent, in the manifest's own words for each tool.
        assert_eq!(found[0].about.get("inbox").map(String::as_str), Some("d"), "a tool's description is kept");
        assert_eq!((found[0].kind, gives(found[0].kind, found[0].tools.len())), (PluginKind::Tool, "Gives your Pilots 3 tools to call".to_string()));
        assert_eq!(gives(PluginKind::Tool, 1), "Gives your Pilots 1 tool to call");
        assert_ne!(gives(PluginKind::Sync, 1), gives(PluginKind::Events, 1), "a source and a feed read differently");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_four_scopes_have_four_words() {
        let words: Vec<_> = [Scope::Read, Scope::Draft, Scope::Write, Scope::Send].map(scope_word).to_vec();
        assert_eq!(words, ["Read", "Draft", "Write", "Send"]);
    }

    /// The sample page draws the sample plugin with a row for each of its three tools.
    #[gpui::test]
    fn the_sample_page_draws_the_scoped_plugin(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("plugins".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1000.)));
        vcx.run_until_parked();
        let card = vcx.debug_bounds("plugin-card-Tracker").expect("the plugin's card");
        let gives = vcx.debug_bounds("plugin-gives-Tracker").expect("what it gives your Pilots, over its tools");
        for (tool, _) in sample().tools {
            let row = vcx.debug_bounds(Box::leak(format!("plugin-tool-Tracker-{tool}").into_boxed_str())).unwrap_or_else(|| panic!("{tool} has a row"));
            assert!(row.top() >= gives.bottom() && row.bottom() <= card.bottom(), "{tool} sits under the line: {row:?}");
            assert!(sample().about.contains_key(&tool), "{tool} says what it does");
        }
    }

    /// The catalog lists under Add a plugin, a row per entry with its name and note; a pick previews by the entry's id
    /// into the same state and card a typed folder fills, and Install then takes that id.
    #[gpui::test]
    fn a_catalog_pick_previews_through_the_folder_card(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("plugins".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
        vcx.run_until_parked();
        // Contract change (Tools slice 2, Max Nov 22): Add a plugin is the shared step dialog, opened from the page.
        click(vcx, "plugin-add-open");
        let entries = vcx.update(|_, cx| catalog(cx));
        assert!(!entries.is_empty(), "the shipped catalog has an entry");
        for e in &entries {
            let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
            assert!(vcx.debug_bounds(sel(format!("plugin-catalog-{}", e.id))).is_some(), "{} has a row", e.id);
            assert!(vcx.debug_bounds(sel(format!("plugin-catalog-{}-detail", e.id))).is_some(), "{} shows its note", e.id);
        }
        assert!(vcx.update(|_, cx| add(cx).shown.is_none()), "nothing picked yet");
        assert!(vcx.debug_bounds("plugin-add-stepper:1of2").is_some(), "the dialog opens on Plugin");
        click(vcx, Box::leak(format!("plugin-catalog-{}-pick", entries[0].id).into_boxed_str()));
        let (dir, shown) = vcx.update(|_, cx| (add(cx).dir.clone(), add(cx).shown.clone()));
        assert_eq!(dir, entries[0].id, "Install takes the entry's id, as it takes a folder");
        assert_eq!(shown.map(|p| p.id), Some(sample_preview().id), "the pick fills the preview state");
        assert!(vcx.debug_bounds("plugin-preview-card").is_some() && vcx.debug_bounds("plugin-install").is_some(), "the same card and Install");
        assert!(vcx.debug_bounds("plugin-add-stepper:2of2").is_some(), "a preview moves the dialog to Review");
    }

    /// On the person's data the page lists the API's catalog under Add a plugin.
    #[gpui::test]
    fn the_real_page_lists_the_apis_catalog(cx: &mut gpui::TestAppContext) {
        let (api, vcx) = plugins_window(cx, "plugin-catalog");
        let entries = api.plugin_catalog();
        click(vcx, "plugin-add-open");
        assert_eq!(vcx.update(|_, cx| catalog(cx)), entries);
        for e in entries {
            assert!(vcx.debug_bounds(Box::leak(format!("plugin-catalog-{}-pick", e.id).into_boxed_str())).is_some(), "{} has its Preview", e.id);
        }
    }

    /// A plugin folder on disk: one manifest and the one file it lists (the sha256 of "x").
    fn folder(dir: &std::path::Path, tools: nova_data::serde_json::Value) {
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin/p"), "x").unwrap();
        let m = json!({"id": "demo", "name": "Demo", "version": "3", "secrets": ["DEMO_KEY"], "entry": "bin/p",
            "files": [{"path": "bin/p", "sha256": "2d711642b726b04401627ca9fbac32f5c8530fb1903cc4db02258717921a4881"}], "tools": tools});
        std::fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
    }

    /// Preview on the person's data: a bad path is an error toast with the reason and no card; a good folder draws its
    /// tools with their scopes, the undeclared one with its note, and the secrets it would ask for.
    #[gpui::test]
    fn the_add_section_previews_a_folder_and_refuses_a_bad_path(cx: &mut gpui::TestAppContext) {
        use nova_kit::overlays;
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("plugin-preview");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("plugins".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        let click = |vcx: &mut gpui::VisualTestContext, id: &'static str| {
            let b = vcx.debug_bounds(id).unwrap_or_else(|| panic!("{id} drawn"));
            vcx.simulate_click(gpui::point(b.left() + gpui::px(4.), b.top() + gpui::px(4.)), gpui::Modifiers::none());
            vcx.run_until_parked();
        };
        click(vcx, "plugin-add-open");
        let field = vcx.update(|_, cx| folder_field(cx));
        vcx.update(|_, cx| field.update(cx, |f, cx| f.set_text("/no/such/plugin-folder", cx)));
        click(vcx, "plugin-preview");
        let toasts = vcx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts_with_details());
        assert!(toasts.iter().any(|t| t.contains("Could not preview")), "{toasts:?}");
        assert!(vcx.debug_bounds("plugin-preview-card").is_none(), "a bad path draws no card");

        let dir = nova_data::testing::TestDir::new("seq-plugin-add");
        folder(&dir, json!([
            {"name": "look", "description": "d", "input_schema": {}, "risk": "ask", "scope": "read"},
            {"name": "change", "description": "d", "input_schema": {}, "risk": "ask"}
        ]));
        vcx.update(|_, cx| field.update(cx, |f, cx| f.set_text(dir.to_str().unwrap(), cx)));
        click(vcx, "plugin-preview");
        assert!(vcx.debug_bounds("plugin-preview-card").is_some(), "a good folder draws its card");
        for t in ["look", "change"] {
            assert!(vcx.debug_bounds(Box::leak(format!("plugin-preview-tool-{t}").into_boxed_str())).is_some(), "{t} has a row");
        }
        assert!(vcx.debug_bounds("plugin-secret-DEMO_KEY").is_some(), "a field for the secret the preview lists");
        let masked = vcx.update(|_, cx| add(cx).secrets[0].1.clone());
        assert!(masked.read_with(vcx, |f, _| f.is_secure()), "the secret field is masked");
        let shown = vcx.update(|_, cx| add(cx).shown.clone().unwrap());
        assert_eq!(shown.tools.iter().map(|t| (t.name.as_str(), scope_word(t.scope), t.undeclared)).collect::<Vec<_>>(), [("look", "Read", false), ("change", "Write", true)]);
    }

    /// A window on the person's data at the Plugins page, with `api` and a click helper.
    fn plugins_window<'a>(cx: &'a mut gpui::TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::seq_shell::Api>, &'a mut gpui::VisualTestContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp(tag);
        let api = booted.api.clone();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("plugins".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
        vcx.run_until_parked();
        (api, vcx)
    }

    fn click(vcx: &mut gpui::VisualTestContext, id: &'static str) {
        let b = vcx.debug_bounds(id).unwrap_or_else(|| panic!("{id} drawn"));
        vcx.simulate_click(gpui::point(b.left() + gpui::px(4.), b.top() + gpui::px(4.)), gpui::Modifiers::none());
        vcx.run_until_parked();
    }

    /// Install is refused with a toast while a secret field is empty; once filled it installs, the preview goes, the
    /// toast says so and the plugin shows as an installed card. Uninstall asks first, then the card goes.
    #[gpui::test]
    fn install_needs_every_secret_then_the_card_appears_and_uninstall_removes_it(cx: &mut gpui::TestAppContext) {
        use nova_kit::overlays;
        let (api, vcx) = plugins_window(cx, "plugin-install");
        let dir = nova_data::testing::TestDir::new("seq-plugin-install");
        // The install keeps its secret and the uninstall deletes it: that must go to a throwaway profile, never the
        // person's real keychain (a locked or changed keychain made this test fail with OSStatus -25244).
        // The process's one test profile (`testing::isolate`): pointing the variable at a folder of this test's own
        // moved every other test's keys with it, and the provider key tests lost theirs.
        nova_data::testing::isolate();
        folder(&dir, json!([{"name": "look", "description": "d", "input_schema": {}, "risk": "ask", "scope": "read"}]));
        click(vcx, "plugin-add-open");
        let field = vcx.update(|_, cx| folder_field(cx));
        vcx.update(|_, cx| field.update(cx, |f, cx| f.set_text(dir.to_str().unwrap(), cx)));
        click(vcx, "plugin-preview");
        click(vcx, "plugin-install");
        let toasts = vcx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts_with_details());
        assert!(toasts.iter().any(|t| t.contains("Fill in every value")), "{toasts:?}");
        assert!(api.store.lock().unwrap().connectors().unwrap().is_empty(), "an empty field installs nothing");
        assert!(vcx.debug_bounds("plugin-preview-card").is_some(), "the preview stays");

        // Freeze the motion clock for this test: `Toast::done` expires after its ~4.4 s dwell on real wall-clock time,
        // so under heavy parallel test load `s.reload()` + window layout can take longer than the dwell and prune the
        // "Installed Demo" toast before the assertion reads it.
        struct ResetClock;
        impl Drop for ResetClock {
            fn drop(&mut self) {
                nova_kit::motion::set_virtual_now(None);
            }
        }
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now()));
        let _reset_clock = ResetClock;

        let secret = vcx.update(|_, cx| add(cx).secrets[0].1.clone());
        vcx.update(|_, cx| secret.update(cx, |f, cx| f.set_text("not-a-real-key", cx)));
        click(vcx, "plugin-install");
        for _ in 0..200 {
            vcx.run_until_parked();
            nova_kit::motion::run_out();
            vcx.update(|w, cx| { w.simulate_next_frame(cx); });
            vcx.run_until_parked();
            if vcx.debug_bounds("plugin-card-Demo").is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(vcx.debug_bounds("plugin-card-Demo").is_some(), "the installed card appears");
        assert!(vcx.debug_bounds("plugin-preview-card").is_none(), "the preview is cleared");
        assert!(vcx.update(|_, cx| !overlays::is_open(DIALOG, cx)), "the dialog closes on install");
        let toasts = vcx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts_with_details());
        assert!(toasts.iter().any(|t| t.contains("Installed Demo")), "{toasts:?}");
        assert!(!toasts.iter().any(|t| t.contains("not-a-real-key")), "no toast shows the value");

        // The card can show on the frame the dialog starts closing (a loaded run's install lands after the loop's
        // `run_out`): on the pinned clock the closing dialog's ghost, and the catcher that takes the pointer over its
        // place, would never fade, and the Uninstall click landed on it. Let that motion run out first.
        nova_kit::motion::run_out();
        vcx.update(|w, cx| w.simulate_next_frame(cx));
        vcx.run_until_parked();
        click(vcx, "plugin-uninstall-Demo");
        assert!(vcx.debug_bounds("plugin-uninstall-confirm-ok").is_some(), "Uninstall asks first");
        assert_eq!(api.store.lock().unwrap().connectors().unwrap().len(), 1, "asking removes nothing");
        click(vcx, "plugin-uninstall-confirm-ok");
        assert!(api.store.lock().unwrap().connectors().unwrap().is_empty(), "the confirm removes the plugin");
        assert!(vcx.debug_bounds("plugin-card-Demo").is_none(), "the card goes");
    }
}
