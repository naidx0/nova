//! The prompt stash, after T3 Code (MIT, T3 Tools Inc.): Cmd+S in a chat box sets the draft aside, and the "Stash"
//! tab over the box lists what is set aside; picking one puts it back in whichever box it was opened from. One stash
//! for the whole app (T3 keeps one per browser), newest first, at most [`MAX`], kept in the store so it survives a
//! restart.

use std::rc::Rc;

use gpui::{App, Global, WeakEntity, Window};
use nova_kit::controls::composer::{Composer, PromptStash};
use nova_kit::overlays::{Align, Lead, MenuEntry, MenuItem, Placement, Rect, Side};
use serde::{Deserialize, Serialize};

/// The store key the stash lives under.
pub const KEY: &str = "composer:stash";
/// How many prompts the stash keeps (T3 Code's `MAX_STASH_ENTRIES`); the oldest falls off.
pub const MAX: usize = 20;
/// The list's menu id, its heading and the row that empties it.
pub const MENU: &str = "prompt-stash";
pub const HEADING: &str = "Stashed prompts";
pub const CLEAR: &str = "Clear stash";
/// A row shows this many characters of its prompt (T3 Code's `SNIPPET_MAX_CHARS`).
pub const SNIPPET: usize = 90;
const MENU_W: f32 = 400.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stashed {
    pub text: String,
    /// Unix seconds.
    pub at: i64,
}

/// The stash as last read or written: the tab draws its count each frame without a store read.
struct Cache(Vec<Stashed>);
impl Global for Cache {}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn read(cx: &App) -> Vec<Stashed> {
    let Some(api) = nova_data::api(cx) else { return vec![] };
    let raw = api.store.lock().ok().and_then(|s| s.kv(KEY).ok().flatten());
    raw.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

fn write(list: Vec<Stashed>, cx: &mut App) {
    if let Some(api) = nova_data::api(cx) {
        if let (Ok(s), Ok(json)) = (api.store.lock(), serde_json::to_string(&list)) {
            let _ = s.set_kv(KEY, &json);
        }
    }
    cx.set_global(Cache(list));
}

/// The stashed prompts, newest first.
pub fn list(cx: &App) -> Vec<Stashed> {
    match cx.try_global::<Cache>() {
        Some(c) => c.0.clone(),
        None => read(cx),
    }
}

fn count(cx: &App) -> usize {
    cx.try_global::<Cache>().map_or(0, |c| c.0.len())
}

/// Sets `text` aside as the newest entry.
pub fn put(text: String, cx: &mut App) {
    let mut l = list(cx);
    l.insert(0, Stashed { text, at: now() });
    l.truncate(MAX);
    write(l, cx);
}

/// Takes entry `ix` out of the stash and returns its words.
pub fn take(ix: usize, cx: &mut App) -> Option<String> {
    let mut l = list(cx);
    (ix < l.len()).then(|| {
        let e = l.remove(ix);
        write(l, cx);
        e.text
    })
}

pub fn clear(cx: &mut App) {
    write(vec![], cx);
}

/// A row's words: whitespace folded to single spaces, cut at [`SNIPPET`] characters with an ellipsis.
pub fn snippet(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= SNIPPET {
        return flat;
    }
    let cut: String = flat.chars().take(SNIPPET).collect();
    format!("{}…", cut.trim_end())
}

/// Gives `c` the app's stash: Cmd+S keeps its draft, and its tab opens the list. Needs the store (a scene without
/// data has no stash, so no tab).
pub fn install(c: &mut Composer, weak: WeakEntity<Composer>, cx: &mut App) {
    if nova_data::api(cx).is_none() {
        return;
    }
    if cx.try_global::<Cache>().is_none() {
        let l = read(cx);
        cx.set_global(Cache(l));
    }
    c.stash = Some(PromptStash {
        count: Rc::new(count),
        put: Rc::new(put),
        open: Rc::new(move |rect, window, cx| open(weak.clone(), rect, window, cx)),
    });
}

/// Scene 102st: two stashed prompts and the list open over the tab, without a store.
pub fn stage(c: &mut Composer, weak: WeakEntity<Composer>, cx: &mut App) {
    let at = now();
    cx.set_global(Cache(vec![
        Stashed { text: "Draft the launch email: lead with the waitlist numbers, then the three new screens.".into(), at: at - 3 * 60 },
        Stashed { text: "Check why the nightly build is slow on the Mac runner".into(), at: at - 2 * 3600 },
    ]));
    c.stash = Some(PromptStash {
        count: Rc::new(count),
        put: Rc::new(|_, _| {}),
        open: Rc::new(move |rect, window, cx| open(weak.clone(), rect, window, cx)),
    });
    c.stash_staged = true;
}

/// The list over the tab: a row per prompt (its words and when), then Clear. A pick puts the prompt back in `target`.
pub fn open(target: WeakEntity<Composer>, rect: Option<Rect>, window: &mut Window, cx: &mut App) {
    let Some(rect) = rect else { return };
    let at = now();
    let mut entries = vec![MenuEntry::Label(HEADING.into())];
    for (i, e) in list(cx).into_iter().enumerate() {
        let to = target.clone();
        let mins = (at - e.at).max(0) / 60;
        entries.push(MenuEntry::Item(
            MenuItem::new(format!("stash-{i}"), Lead::Icon("bookmark"), snippet(&e.text))
                .hint(nova_kit::platform::ago(mins.min(i64::from(u32::MAX)) as u32))
                .on_select(move |window, cx| restore(&to, i, window, cx)),
        ));
    }
    entries.push(MenuEntry::Divider);
    entries.push(MenuEntry::Item(MenuItem::new("stash-clear", Lead::Icon("trash"), CLEAR).on_select(|window, cx| {
        clear(cx);
        window.refresh();
    })));
    let focus = target.upgrade().map(|c| c.read(cx).text_focus(cx));
    let placement = Placement::new(Side::Top, Align::End).gap(6.0);
    drop(nova_kit::overlays::open_menu(MENU, rect, placement, MENU_W, entries, Some(1), focus, window, cx));
}

/// Entry `ix` back in `target`'s box, under any words already there, with the box focused.
pub fn restore(target: &WeakEntity<Composer>, ix: usize, window: &mut Window, cx: &mut App) {
    let Some(c) = target.upgrade() else { return };
    let Some(words) = take(ix, cx) else { return };
    c.update(cx, |c, cx| c.restore_stashed(&words, cx));
    let f = c.read(cx).text_focus(cx);
    window.focus(&f, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    fn frame(cx: &mut VisualTestContext) {
        for _ in 0..2 {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
    }

    fn press(vcx: &mut VisualTestContext, sel: &str) {
        let at = vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn")).center();
        vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
        frame(vcx);
        vcx.simulate_click(at, gpui::Modifiers::none());
        frame(vcx);
    }

    /// Cmd+S sets the draft aside and empties the box; the Stash tab appears over the box; picking the prompt from its
    /// list puts it back under what was typed since, and the stash is empty again (T3 Code's prompt stash).
    #[gpui::test]
    fn cmd_s_stashes_the_draft_and_the_tab_puts_it_back(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_kit::controls::composer::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-prompt-stash"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Fix the build", "claude", None).unwrap();
            s.add_message(t, "user", "text", "is the nightly green?").unwrap();
            s.add_message(t, "assistant", "text", "It is.").unwrap();
            t
        };
        let key = crate::real::thread_key(t);
        let route = key.clone();
        let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(nova_shell::Route::Channel(route.into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
        frame(vcx);
        let view = vcx.update(|_, cx| super::super::store(cx).views.get(key.as_str()).cloned()).expect("the thread's view");
        let composer = view.read_with(vcx, |v, _| v.composer.clone());
        let tab = format!("composer-{key}-stash");
        assert!(vcx.debug_bounds(Box::leak(tab.clone().into_boxed_str())).is_none(), "no tab while nothing is stashed");
        vcx.update(|window, cx| {
            let f = composer.read(cx).text_focus(cx);
            window.focus(&f, cx)
        });
        vcx.simulate_input("draft for later");
        vcx.simulate_keystrokes("cmd-s");
        frame(vcx);
        assert_eq!(composer.read_with(vcx, |c, cx| c.text(cx)), "", "the box empties");
        let kept = api.store.lock().unwrap().kv(KEY).unwrap().unwrap_or_default();
        assert!(kept.contains("draft for later"), "the stash is in the store: {kept}");
        assert!(vcx.debug_bounds(Box::leak(tab.clone().into_boxed_str())).is_some(), "the tab shows once something is stashed");
        vcx.simulate_keystrokes("cmd-s");
        assert_eq!(vcx.update(|_, cx| list(cx).len()), 1, "an empty box stashes nothing");
        vcx.simulate_input("new words");
        press(vcx, &tab);
        assert!(vcx.update(|_, cx| nova_kit::overlays::is_open(MENU, cx)), "the tab opens the list");
        press(vcx, &format!("{MENU}-stash-0"));
        assert_eq!(composer.read_with(vcx, |c, cx| c.text(cx)), "new words\n\ndraft for later", "the prompt goes back under the new words");
        assert!(vcx.update(|_, cx| list(cx).is_empty()), "and leaves the stash");
        assert!(vcx.debug_bounds(Box::leak(tab.into_boxed_str())).is_none(), "the tab goes with the last prompt");
    }

    #[test]
    fn a_restored_prompt_goes_under_words_already_typed() {
        use nova_kit::controls::composer::with_restored;
        assert_eq!(with_restored("", "later"), "later");
        assert_eq!(with_restored("  \n", "later"), "later");
        assert_eq!(with_restored("now \n", "later"), "now\n\nlater");
    }

    #[test]
    fn a_long_prompt_shows_folded_and_cut() {
        assert_eq!(snippet("fix  the\n\nbuild"), "fix the build");
        let long = "word ".repeat(40);
        let s = snippet(&long);
        assert!(s.ends_with('…') && s.chars().count() <= SNIPPET + 1, "{s}");
    }
}
