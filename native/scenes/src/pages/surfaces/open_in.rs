//! The top-right "Open in" menu: the apps installed on this machine that can open the thread's folder. Found by their
//! known install paths (no process is spawned to look), read once and kept; File Explorer (Finder) is always there.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gpui::{App, Global, Window};
use nova_kit::overlays::{open_menu, Align, Lead, MenuEntry, MenuItem, Placement, Rect, Side};

/// One app the folder can open in.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenApp {
    pub id: &'static str,
    pub name: String,
    /// The kit's icon for it: its logo where the kit has one, else the generic glyph of its kind.
    pub icon: &'static str,
    /// Its program; `None` for the file manager, which the platform reveals the folder in.
    pub exe: Option<PathBuf>,
}

/// A detection result a test sets in place of this machine's.
pub struct Detected(pub Vec<OpenApp>);

impl Global for Detected {}

/// The known apps found through `env` (variable lookup) and `exists`, then the file manager, which is always listed.
pub fn detect_with(env: &dyn Fn(&str) -> Option<String>, exists: &dyn Fn(&Path) -> bool) -> Vec<OpenApp> {
    let under = |var: &str, rest: &str| env(var).map(|b| Path::new(&b).join(rest));
    let table: [(&'static str, &str, &'static str, [Option<PathBuf>; 3]); 3] = [
        (
            "vscode",
            "VS Code",
            "code",
            [
                under("LOCALAPPDATA", "Programs/Microsoft VS Code/Code.exe"),
                under("ProgramFiles", "Microsoft VS Code/Code.exe"),
                None,
            ],
        ),
        ("cursor", "Cursor", "logo-cursor", [under("LOCALAPPDATA", "Programs/cursor/Cursor.exe"), under("ProgramFiles", "Cursor/Cursor.exe"), None]),
        ("terminal", "Terminal", "terminal", [under("LOCALAPPDATA", "Microsoft/WindowsApps/wt.exe"), None, None]),
    ];
    let mut apps: Vec<OpenApp> = table
        .into_iter()
        .filter_map(|(id, name, icon, paths)| {
            let exe = paths.into_iter().flatten().find(|p| exists(p))?;
            Some(OpenApp { id, name: name.into(), icon, exe: Some(exe) })
        })
        .collect();
    apps.push(OpenApp { id: "files", name: nova_kit::platform::file_manager().into(), icon: "folder", exe: None });
    apps
}

/// This machine's apps, looked for once.
pub fn installed() -> &'static [OpenApp] {
    static FOUND: OnceLock<Vec<OpenApp>> = OnceLock::new();
    FOUND.get_or_init(|| detect_with(&|v| std::env::var(v).ok(), &|p| p.is_file()))
}

/// The apps the menu lists: a test's injected result, else this machine's.
pub fn apps(cx: &App) -> Vec<OpenApp> {
    match cx.try_global::<Detected>() {
        Some(d) => d.0.clone(),
        None => installed().to_vec(),
    }
}

/// The menu's rows, one per app with its icon.
pub fn entries(apps: &[OpenApp], folder: Option<PathBuf>) -> Vec<MenuEntry> {
    apps.iter()
        .map(|a| {
            let (exe, folder) = (a.exe.clone(), folder.clone());
            MenuEntry::Item(MenuItem::new(a.id, Lead::Icon(a.icon), a.name.clone()).on_select(move |_, cx| {
                let Some(root) = folder.as_ref() else { return };
                match &exe {
                    Some(exe) => launch(exe, root),
                    None => cx.reveal_path(root),
                }
            }))
        })
        .collect()
}

/// Starts `exe` on the folder, without a console window.
fn launch(exe: &Path, folder: &Path) {
    let mut c = std::process::Command::new(exe);
    if exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("wt.exe")) {
        c.arg("-d");
    }
    c.arg(folder);
    nova_data::sequence_core::process::hide_console(&mut c);
    let _ = c.spawn();
}

/// Opens the menu under `anchor`.
pub fn open(anchor: Rect, apps: &[OpenApp], folder: Option<PathBuf>, window: &mut Window, cx: &mut App) {
    open_menu("pane-open-in-menu", anchor, Placement::new(Side::Bottom, Align::Start).gap(4.0), anchor.w.max(180.0), entries(apps, folder), None, None, window, cx);
}
