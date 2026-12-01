//! Settings > Appearance > Code font: the family and size code blocks and inline code draw in, with a live preview
//! line. Ported from T3 Code's code font row (`apps/web/src/components/settings/TypographySettings.tsx`,
//! `FontFamilyPicker.tsx`, MIT, T3 Tools Inc.): a monospace family, a size, a reset to the default. Ours stays the
//! first and default choice (Geist Mono); the others are the monospace families installed on this machine.

use gpui::{div, App, Div, ParentElement, SharedString, Styled};
use nova_kit::typeface::{code_family, code_size, set_code_font, MONO};
use nova_kit::units::u;
use nova_kit::ActiveTheme;

use super::state::persist;
use super::ui::{choice_of, line, row};

pub const FAMILY_KEY: &str = "settings.code_font";
pub const SIZE_KEY: &str = "settings.code_size";

/// The sizes offered (T3 Code's code size range, 11 to 16); 13 is ours.
pub const SIZES: [f32; 6] = [11.0, 12.0, 13.0, 14.0, 15.0, 16.0];
pub const DEFAULT_SIZE: f32 = 13.0;

/// Monospace families worth offering when installed (T3 Code asks the browser; GPUI lists every face, so the list of
/// known code faces is the filter).
pub const KNOWN: [&str; 14] = [
    "SF Mono",
    "Menlo",
    "Monaco",
    "JetBrains Mono",
    "Fira Code",
    "Cascadia Code",
    "Cascadia Mono",
    "Source Code Pro",
    "IBM Plex Mono",
    "Hack",
    "Consolas",
    "Ubuntu Mono",
    "DejaVu Sans Mono",
    "Courier New",
];

/// The line the preview draws: characters that tell code faces apart.
pub const SAMPLE: &str = "let total = items.iter().map(|x| x.0).sum(); // 0O 1lI";

/// The families to pick from: ours first, then each known code face that is installed, once, in [`KNOWN`]'s order.
pub fn families(installed: &[String]) -> Vec<SharedString> {
    let mut out = vec![SharedString::new_static(MONO)];
    for k in KNOWN {
        if installed.iter().any(|f| f == k) && !out.iter().any(|o| o.as_ref() == k) {
            out.push(SharedString::new_static(k));
        }
    }
    out
}

/// The saved family (`None` is ours) and size.
pub fn saved() -> (Option<SharedString>, f32) {
    use crate::pages::foundations::settings::get;
    let family = get(FAMILY_KEY).filter(|f| !f.is_empty() && f != MONO).map(SharedString::from);
    let size = get(SIZE_KEY).and_then(|s| s.parse::<f32>().ok()).filter(|s| SIZES.contains(s)).unwrap_or(DEFAULT_SIZE);
    (family, size)
}

/// Applies the saved choice, for the first frame.
pub fn apply_saved() {
    let (family, size) = saved();
    set_code_font(family, size);
}

fn size_word(s: f32) -> SharedString {
    format!("{s:.0} px").into()
}

fn pick_family(v: SharedString) {
    let (_, size) = saved();
    persist(FAMILY_KEY, if v.as_ref() == MONO { "" } else { v.as_ref() });
    set_code_font(Some(v), size);
}

fn pick_size(v: SharedString) {
    let size = SIZES.iter().copied().find(|s| size_word(*s) == v).unwrap_or(DEFAULT_SIZE);
    let (family, _) = saved();
    persist(SIZE_KEY, &format!("{size:.0}"));
    set_code_font(family, size);
}

/// The Code font section Appearance mounts at the end of its type settings.
#[cfg(test)]
thread_local! {
    /// Tests: how many times this thread asked the system for every installed font.
    pub static FONT_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The installed code faces, listed once per run: asking the system for every font is a CoreText walk (about 15 ms
/// on the Mac), too slow for a page the theme crossfade redraws on every frame, and too slow for the frame that opens
/// Appearance. The walk runs on a background thread; until it lands the Font menu offers ours and the saved face, and
/// the windows redraw when it does. A face installed while the app runs shows after a restart.
enum Faces {
    Listing,
    Listed(Vec<SharedString>),
}
impl gpui::Global for Faces {}

/// Tests: forgets the listed faces, as a fresh run starts.
#[cfg(test)]
pub fn forget_faces(cx: &mut App) {
    cx.remove_global::<Faces>();
}

/// The code faces this machine offers, for the Font menu. Never walks the fonts on the calling thread.
fn installed_faces(cx: &mut App) -> Vec<SharedString> {
    match cx.try_global::<Faces>() {
        Some(Faces::Listed(f)) => return f.clone(),
        Some(Faces::Listing) => {}
        None => {
            cx.set_global(Faces::Listing);
            let text = cx.text_system().clone();
            let names = cx.background_executor().spawn(async move {
                #[cfg(test)]
                FONT_SCANS.with(|n| n.set(n.get() + 1));
                text.all_font_names()
            });
            cx.spawn(async move |cx| {
                let names: Vec<String> = names.await;
                let faces = families(&names);
                cx.update(|cx| {
                    cx.set_global(Faces::Listed(faces));
                    cx.refresh_windows();
                });
            })
            .detach();
        }
    }
    let mut out = families(&[]);
    let current = code_family();
    if !out.contains(&current) {
        out.push(current);
    }
    out
}

/// The code font's three rows, appended to `section` (Appearance's Look, Nov 23: one group, not a section of its own).
pub fn rows_into(section: Div, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let faces = installed_faces(cx);
    let family = code_family();
    let (_, size) = saved();
    let font = choice_of("code-font-family", family.clone(), faces).on_pick(|v, w, _| {
        pick_family(v);
        w.refresh();
    });
    let sizes = choice_of("code-font-size", size_word(size), SIZES.iter().map(|s| size_word(*s)).collect()).on_pick(|v, w, _| {
        pick_size(v);
        w.refresh();
    });
    let preview = div()
        .min_w(u(0.))
        .overflow_hidden()
        .whitespace_nowrap()
        .font_family(family)
        .text_size(u(code_size()))
        .text_color(t.text2)
        .child(SAMPLE);
    section
        .child(line("code-font-family-row", "Code font", font, false).flush())
        .child(line("code-font-size-row", "Code size", sizes, false).flush())
        .child(row("code-font-preview", "Code preview").flush().right(preview).last(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ours is first and default; installed code faces follow in a fixed order; anything else installed is not offered.
    #[test]
    fn ours_first_then_the_installed_code_faces() {
        let installed: Vec<String> = ["Helvetica", "Menlo", "JetBrains Mono", "SF Mono", "Geist Mono"].map(String::from).to_vec();
        let got: Vec<String> = families(&installed).iter().map(|s| s.to_string()).collect();
        assert_eq!(got, ["Geist Mono", "SF Mono", "Menlo", "JetBrains Mono"]);
        assert_eq!(families(&[]), vec![SharedString::new_static(MONO)]);
    }

    /// The choice reaches what a code block draws with: the family and size the kit hands markdown.
    #[test]
    fn the_choice_reaches_the_code_block_style() {
        set_code_font(Some("Menlo".into()), 15.0);
        assert_eq!(code_family().as_ref(), "Menlo");
        assert_eq!(code_size(), nova_kit::typeface::scaled(15.0));
        set_code_font(Some(MONO.into()), DEFAULT_SIZE);
        assert_eq!(code_family().as_ref(), MONO, "ours is the default, kept as none");
        set_code_font(None, DEFAULT_SIZE);
        assert_eq!(code_family().as_ref(), MONO);
    }

    /// The motion lane's real-window bench (Nov 28, 120 Hz): Settings > Appearance's first frame took 35 to 64 ms, 30 of
    /// them in render. The Code font row walked every installed font through CoreText on that frame (the cache only
    /// spared the frames after it). The headless text system lists fonts for free, so no frame time showed it; this
    /// counts the walk instead: none on the frame that opens the page, one on a background thread after it.
    #[gpui::test]
    fn appearance_opens_without_walking_the_fonts_on_its_frame(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = nova_shell::Route::SettingsPage("appearance".into());
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        // A fresh run: no list yet. Then one frame of Appearance, drawn by hand, with nothing run after it.
        vcx.update(|w, cx| {
            forget_faces(cx);
            FONT_SCANS.with(|n| n.set(0));
            w.refresh();
            w.draw(cx).clear(cx)
        });
        assert!(vcx.debug_bounds("code-font-family-row").is_some(), "the Code font row is drawn on the first frame");
        assert_eq!(FONT_SCANS.with(|n| n.get()), 0, "the frame that opened Appearance walked the installed fonts");
        vcx.run_until_parked();
        assert_eq!(FONT_SCANS.with(|n| n.get()), 1, "the fonts are walked once, after the frame");
    }
}
