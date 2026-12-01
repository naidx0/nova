//! 618 Notifications, 619 Voice, 620 Shortcuts (with the recorder: click a shortcut, press keys).

use gpui::{
    div, App, Div, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ModifiersChangedEvent, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use gpui::prelude::FluentBuilder;
use nova_kit::controls::{dot, hover_mix, hover_state, mix, row_fade_listener, search_input, search_matches, search_query, Button, ButtonKind, Segmented, Slider};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_2};

use super::data::{SHORTCUTS, VOICES};
use super::state::{persist, stored, ui, update, Ui};
use super::ui::{app_setting, app_switch, column, gap, glyph, keys, line, meta, open_section, tile};
use crate::pages::home::platform::{caps, this_device_lower};

/// The Replies card's icon: the kit's reply glyph (corner-up-left), not the chat bubble (T17, owner walkthrough Nov 6).
pub const REPLIES_ICON: &str = "reply";

/// 1037 (owner: "just have like a link to Pointcast and the way you set up your microphone"): the Voice row's second
/// line, drawn as text, no hover. Agents do not talk back yet, so voice input lives in Pointcast.
pub const POINTCAST_NOTE: &str = "Talk and mark up your screen to write a prompt";
/// Pointcast has no URL scheme: a file URL to the app opens it (nothing happens when it is not installed).
const POINTCAST_APP: &str = "file:///Applications/Pointcast.app";
/// macOS Privacy and Security, Microphone: where the person lets an app hear them.
const MIC_ACCESS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";

/// The Pointcast row: the note under its name, Microphone access and Open Pointcast on the right. Mac only: both
/// targets are macOS ones (PR 1193 review: Windows would show a ShellExecute error).
fn pointcast_row() -> super::ui::Row {
    let open = |id: &'static str, text: &'static str, url: &'static str, kind: ButtonKind| {
        div().debug_selector(move || id.into()).child(Button::setting(id, text, kind).icon("external").on_click(move |_, _, cx| cx.open_url(url)))
    };
    let both = div()
        .flex()
        .items_center()
        .gap(u(8.))
        .child(open("v-mic-access", "Microphone access", MIC_ACCESS, ButtonKind::Secondary))
        .child(open("v-pointcast-open", "Open Pointcast", POINTCAST_APP, ButtonKind::Primary));
    // 56 like the other two-line rows with buttons (system.rs): room for the note above the hairline (PR 1193 review).
    line("v-pointcast", "Pointcast", both, false).flush().sub(POINTCAST_NOTE).height(56.)
}

pub fn notifications(_window: &mut Window, cx: &mut App) -> Div {
    // Owner, Nov 19/20: a grey second line only where it says what the title cannot.
    let notify = open_section("Notify me about", None, cx)
        .child(line("n-waiting", "Needs you", app_setting("notify_waiting", cx), false).flush().sub("A Pilot needs your answer or approval"))
        .child(line("n-mentions", "Mentions", app_setting("notify_mentions", cx), false).flush())
        .child(line("n-finished", "Run finished", app_setting("notify_finished", cx), false).flush())
        .child(line("n-failed", "Run failed", app_setting("notify_failed", cx), false).flush())
        .child(line("n-digest", "Daily digest", app_setting("notify_digest", cx), true).flush());
    let t = cx.theme().clone();
    let span = div().flex().items_center().gap(u(10.)).child(app_setting("quiet_from", cx)).child(label("to", Role::SECONDARY, t.text3)).child(app_setting("quiet_to", cx));
    let quiet = open_section("Quiet hours", None, cx)
        .child(line("q-on", "Quiet hours", app_switch("quiet_hours", cx), false).flush())
        .child(line("q-from", "From", span, false).flush())
        .child(line("q-urgent", "Let urgent through", app_switch("urgent_through", cx), true).flush().sub("Needs you still reaches you in quiet hours"));
    column("Notifications", None, cx).child(super::ui::lead(notify)).child(gap(super::ui::CARD_GAP, quiet))
}

/// The voice picks' option words (the Segmented rows): stored as words like every static choice.
const TALK_MODES: [&str; 3] = ["Push to talk", "Hands free", "Off"];
const READ_ALOUD: [&str; 3] = ["Always", "When I spoke", "Never"];

/// A stored word's place in `options` (the fixture's `default` when unset or stale).
fn pick(get: &impl Fn(&str) -> Option<String>, key: &str, options: &[&str], default: usize) -> usize {
    get(key).and_then(|v| options.iter().position(|&o| o == v.as_str())).unwrap_or(default)
}

/// The voice page's picks back into the Ui fields, from the local UI settings (`settings.voice_*`, the
/// same file the voice keys with no core home use). `Ui::load` calls this; scenes keep the fixture's.
pub fn restore(s: &mut Ui) {
    apply(s, stored);
}

fn apply(s: &mut Ui, get: impl Fn(&str) -> Option<String>) {
    s.voice = get("settings.voice").and_then(|v| VOICES.iter().position(|(n, _)| *n == v.as_str())).unwrap_or(0);
    s.talk = pick(&get, "settings.talk_mode", &TALK_MODES, 0);
    s.read_aloud = pick(&get, "settings.read_aloud", &READ_ALOUD, 1);
    s.transcription = get("settings.transcription").and_then(|v| v.parse::<usize>().ok()).filter(|i| *i < 2).unwrap_or(0);
    s.speed = get("settings.voice_speed").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.55).clamp(0., 1.);
}

/// Waveform bar heights per voice (619): 2.5 wide, 6 apart.
fn wave(seed: usize, active: bool, cx: &App) -> Div {
    let t = cx.theme();
    let mut d = div().h(u(26.)).flex().items_center().gap(u(sp_2));
    for k in 0..22 {
        let v = (((k * 7 + seed * 11) % 9) as f32 / 8.0 * 0.85 + 0.15) * if k % 5 == 0 { 0.5 } else { 1.0 };
        d = d.child(div().w(u(2.5)).h(u(4. + 20. * v)).rounded(u(nova_kit::units::radius::PILL)).bg(if active { t.text1 } else { t.text3 }));
    }
    d
}

fn level_meter(cx: &App) -> Div {
    let t = cx.theme();
    let mut d = div().flex().items_center().gap(u(2.));
    for k in 0..12 {
        d = d.child(div().w(u(3.)).h(u(12.)).rounded(u(nova_kit::units::radius::PILL)).bg(if k < 6 { t.text1 } else { t.fill }));
    }
    d
}

pub fn voice(window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let st = ui(cx);
    let (chosen, talk, aloud, transcription, speed) = (st.voice, st.talk, st.read_aloud, st.transcription, st.speed);
    let mut voices = div().flex().gap(u(10.));
    for (i, (name, line_)) in VOICES.iter().enumerate() {
        voices = voices.child(
            tile(ElementId::Name(format!("voice-{i}").into()), i == chosen, window, cx)
                .flex_1()
                .min_w(gpui::px(0.))
                .h(u(96.))
                .p(u(14.))
                .flex()
                .flex_col()
                .justify_between()
                .on_click(move |_, w, cx| {
                    update(w, cx, |s| s.voice = i);
                    persist("settings.voice", VOICES[i].0);
                })
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(nova_kit::controls::card::title_detail(label(*name, Role::NAME, t.text1), Some(meta(*line_, cx))))
                        // No voice preview yet: the play mark draws without hover or pointer.
                        .child(
                            div()
                                .size(u(26.))
                                .rounded_full()
                                .border(nova_kit::units::hair(0.5))
                                .border_color(t.border_control)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon("play", 12., t.text3)),
                        ),
                )
                .child(wave(i, i == chosen, cx)),
        );
    }
    let mode = Segmented::view("talk-mode", TALK_MODES, talk)
        .on_change(|i, w, cx| {
            update(w, cx, |s| s.talk = i);
            persist("settings.talk_mode", TALK_MODES[i.min(2)]);
        });
    let mic = div().flex().items_center().gap(u(16.)).child(app_setting("microphone", cx)).child(level_meter(cx));
    // The app has no voice of its own yet (the composer's mic is off on the person's data): there the page only sets up
    // Pointcast and the microphone, and draws no picks that nothing reads.
    if ui(cx).real.is_some() {
        let setup = open_section("Talking", None, cx)
            .when(crate::pages::home::platform::is_mac(), |c| c.child(pointcast_row()))
            .child(line("v-mic", "Microphone", mic, true).flush());
        return column("Voice", None, cx).child(super::ui::lead(setup));
    }
    let speed_ctl = div()
        .flex()
        .items_center()
        .gap(u(16.))
        .child(Slider::new("voice-speed", speed, 10, 180.).format(|v| format!("{:.1}x", 0.5 + v * 1.1).into()).on_change(|v, w, cx| {
            update(w, cx, |s| s.speed = v);
            persist("settings.voice_speed", &v.to_string());
        }))
        .child(meta(format!("{:.1}x", 0.5 + speed * 1.1), cx));
    let talking = open_section("Talking", None, cx)
        .when(crate::pages::home::platform::is_mac(), |c| c.child(pointcast_row()))
        .child(line("v-mode", "Mode", mode, false).flush())
        .child(line("v-shortcut", "Shortcut", keys(&caps("alt-space"), cx), false).flush())
        .child(line("v-mic", "Microphone", mic, false).flush())
        .child(line("v-interrupt", "Interrupt when I speak", app_switch("interrupt", cx), false).flush())
        .child(line("v-speed", "Speed", speed_ctl, true).flush());
    let replies = open_section("Replies", None, cx)
        .child(line(
            "v-aloud",
            "Read replies aloud",
            Segmented::view("read-aloud", READ_ALOUD, aloud)
                .on_change(|i, w, cx| {
                    update(w, cx, |s| s.read_aloud = i);
                    persist("settings.read_aloud", READ_ALOUD[i.min(2)]);
                }),
            false,
        ).flush())
        .child(line(
            "v-transcription",
            "Transcription",
            Segmented::view("transcription", [format!("On {}", this_device_lower()), "Cloud".to_string()], transcription)
                .on_change(|i, w, cx| {
                    update(w, cx, |s| s.transcription = i);
                    persist("settings.transcription", &i.to_string());
                }),
            false,
        ).flush())
        .child(line("v-language", "Language", app_setting("voice_language", cx), true).flush());
    column("Voice", None, cx).child(super::ui::lead(voices)).child(gap(super::ui::CARD_GAP, talking)).child(gap(super::ui::CARD_GAP, replies))
}

fn modifier_names(m: &gpui::Modifiers) -> Vec<&'static str> {
    let mut v = Vec::new();
    if m.platform {
        v.push("cmd");
    }
    if m.control {
        v.push("ctrl");
    }
    if m.alt {
        v.push("alt");
    }
    if m.shift {
        v.push("shift");
    }
    v
}

/// Scene 620: `posed` draws Search mid-recording with command and shift held, as the reference shows it (the scene's
/// frozen state; the app starts idle).
/// The Shortcuts search field's key.
pub const SHORTCUT_SEARCH: &str = "shortcuts";

pub fn shortcuts(posed: bool, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let focus: FocusHandle = window.use_keyed_state("shortcuts-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let mut rec = ui(cx).shortcuts.clone();
    if posed && rec.recording.is_none() {
        rec.recording = Some(2);
        rec.held = vec!["cmd".into(), "shift".into()];
        // The pose shows a changed binding with its own reset (Command menu moved to cmd-p).
        if let Some(k) = rec.keys.get_mut(1) {
            *k = "cmd-p".into();
        }
    }
    let mut card = div()
        .id("shortcuts-card")
        .track_focus(&focus)
        .on_key_down(|e: &KeyDownEvent, w, cx| {
            let mods = modifier_names(&e.keystroke.modifiers);
            let key = e.keystroke.key.clone();
            // A key pressed while recording is the recording's: Escape ends it and does not also leave the page (#613).
            if ui(cx).shortcuts.recording.is_some() {
                cx.stop_propagation();
            }
            update(w, cx, |s| s.shortcuts.press(&key, &mods));
        })
        .on_modifiers_changed(|e: &ModifiersChangedEvent, w, cx| {
            let mods = modifier_names(&e.modifiers);
            let key = mods.last().copied().unwrap_or("");
            update(w, cx, |s| s.shortcuts.press(key, &mods));
        })
        // Good Company BRAND.md 18: plain rows, no card around them.
        .pb(u(8.))
        .flex()
        .flex_col();
    // The search words narrow the list by an action's name or its group; a group with no match draws no heading.
    let q = search_query(SHORTCUT_SEARCH, cx);
    let hit = |group: &str, name: &str| search_matches(&q, &[super::data::shortcut_word(name), name, group]);
    let mut idx = 0;
    let mut any = false;
    // A group's heading, and the line that stands in for the list when the words match nothing.
    let heading = |text: &'static str, cx: &App| div().h(u(40.)).pt(u(12.)).flex().items_center().child(meta(text, cx));
    for (group, items) in SHORTCUTS {
        if items.iter().any(|(name, _)| hit(group, name)) {
            card = card.child(heading(group, cx));
        }
        for (name, _) in *items {
            let i = idx;
            idx += 1;
            if !hit(group, name) {
                continue;
            }
            any = true;
            let recording = rec.recording == Some(i);
            let key_caps: Vec<SharedString> = rec.keys.get(i).map(|k| caps(k)).unwrap_or_default();
            let right = if recording {
                let held: Vec<SharedString> = rec.held.iter().flat_map(|m| caps(&format!("{m}-x")).into_iter().take(1)).collect();
                div()
                    .h(u(28.))
                    .px(u(10.))
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .rounded(u(nova_kit::units::radius::INPUT))
                    .border(u(1.5))
                    .border_color(t.border_strong)
                    .child(dot(7., t.record))
                    .child(keys(&held, cx))
                    .child(meta("Press keys", cx))
                    .into_any_element()
            } else if rec.is_default(i) {
                keys(&key_caps, cx).into_any_element()
            } else {
                // A changed binding gets its own way back (T3 Code's "Reset to default"; MIT, T3 Tools Inc.).
                let back = div()
                    .id(ElementId::Name(format!("shortcut-reset-{i}").into()))
                    .debug_selector(move || format!("shortcut-reset-{i}"))
                    .tooltip(nova_kit::overlays::Tooltip::text("Reset to default"))
                    .child(Button::icon_only(format!("shortcut-reset-btn-{i}"), "refresh").on_click(move |_, w, cx| {
                        cx.stop_propagation();
                        update(w, cx, |s| s.shortcuts.reset_one(i));
                    }));
                div().flex().items_center().gap(u(8.)).child(back).child(keys(&key_caps, cx)).into_any_element()
            };
            let focus = focus.clone();
            let row_id = ElementId::Name(format!("shortcut-{i}").into());
            let hs = hover_state(row_id.clone(), window, cx);
            let k = hover_mix(&hs, window, cx);
            card = card.child(
                div()
                    .id(row_id)
                    .debug_selector(move || format!("shortcut-{i}"))
                    .h(u(42.))
                    .mx(u(-8.))
                    .px(u(8.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(u(nova_kit::units::radius::ROW))
                    .cursor_pointer()
                    .bg(mix(gpui::transparent_black(), t.hover, k))
                    .on_hover(row_fade_listener(hs))
                    .on_click(move |_, w, cx| {
                        w.focus(&focus, cx);
                        update(w, cx, |s| s.shortcuts.start(i));
                    })
                    .child({
                        let word = super::data::shortcut_word(*name);
                        label(word, Role::BODY, t.text1).debug_selector(move || format!("shortcut-{i}-says:{word}"))
                    })
                    .child(right),
            );
        }
    }
    if !any {
        card = card.child(heading("No shortcuts match", cx).debug_selector(|| "shortcuts-none".into()));
    }
    let reset = Button::secondary("shortcuts-reset", "Reset").on_click(|_, w, cx| update(w, cx, |s| s.shortcuts.reset()));
    column("Shortcuts", Some(reset.into_any_element()), cx)
        .child(super::ui::lead(search_input(SHORTCUT_SEARCH, "Search shortcuts", cx).h(u(32.))))
        .child(super::ui::lead(card))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The voice picks persist in the local UI settings and come back at load; unset or stale values
    /// keep the fixture's picks (the controls used to be session-only).
    #[test]
    fn the_voice_picks_restore_from_their_keys() {
        let mut s = Ui::fixture();
        super::apply(&mut s, |k| match k {
            "settings.voice" => Some("Shipper".into()),
            "settings.talk_mode" => Some("Hands free".into()),
            "settings.read_aloud" => Some("Never".into()),
            "settings.transcription" => Some("1".into()),
            "settings.voice_speed" => Some("0.8".into()),
            _ => None,
        });
        assert_eq!((s.voice, s.talk, s.read_aloud, s.transcription), (3, 1, 2, 1));
        assert_eq!(s.speed, 0.8);

        let f = Ui::fixture();
        let mut s = Ui::fixture();
        super::apply(&mut s, |k| match k {
            "settings.voice" => Some("Nobody".into()),
            "settings.talk_mode" => Some("Loud".into()),
            "settings.read_aloud" => Some("Shout".into()),
            "settings.transcription" => Some("9".into()),
            "settings.voice_speed" => Some("loud".into()),
            _ => None,
        });
        assert_eq!((s.voice, s.talk, s.read_aloud, s.transcription), (f.voice, f.talk, f.read_aloud, f.transcription));
        assert_eq!(s.speed.to_bits(), f.speed.to_bits());
    }

    /// T17 (owner walkthrough, Nov 6: "replies: I don't like the chat bubble icon"): Settings > Replies draws the kit's reply
    /// glyph (corner-up-left), a file that exists, and not the bubble.
    #[test]
    fn replies_uses_the_reply_icon_not_the_chat_bubble() {
        assert_eq!(super::REPLIES_ICON, "reply");
        assert_ne!(nova_kit::icons::path(super::REPLIES_ICON), nova_kit::icons::path("message-square"));
        assert_eq!(nova_kit::icons::path(super::REPLIES_ICON), Some("icons/corner-up-left.svg"));
    }
}
