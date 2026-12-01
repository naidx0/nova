//! Screenshot to chat (walkthrough slice 1, docs/CORE-API.md "Screenshot to chat"). One global hotkey grabs the screen
//! under the pointer natively (xcap, no system picker), covers the windows on the hidden list (password managers,
//! credential prompts) and leaves this app's own window out unless the person includes it, then hands the PNG to the
//! composer as an attachment. Settings live in `<data dir>/capture.json`; the hotkey is a Win32 `RegisterHotKey` on a
//! thread of its own (no plugin), and the chord picker records on the Rust side, so it sees keys the webview cannot.
//! Off Windows the hotkey and the capture say "unsupported" until the Mac and Linux slice.
#![cfg_attr(not(windows), allow(dead_code))]
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

// ---------- chords ----------

/// A global shortcut: modifiers plus one key (`A` to `Z`, `0` to `9`, `F1` to `F24`, `Space`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Cmd on macOS, the Windows key elsewhere.
    pub meta: bool,
    pub key: String,
}

const META: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Win"
};

/// The default per platform (docs/WALKTHROUGH-PLAN.md, "Default hotkeys").
pub fn default_chord() -> Chord {
    Chord {
        ctrl: !cfg!(target_os = "macos"),
        meta: cfg!(target_os = "macos"),
        shift: true,
        key: "1".into(),
        ..Chord::default()
    }
}

/// `A`..`Z`, `0`..`9`, `F1`..`F24` and `Space`, in their canonical spelling; anything else is not a key we bind.
fn norm_key(k: &str) -> Option<String> {
    let up = k.trim().to_ascii_uppercase();
    match up.as_str() {
        "SPACE" => return Some("Space".into()),
        s if s.len() == 1 && s.chars().all(|c| c.is_ascii_alphanumeric()) => return Some(up),
        _ => {}
    }
    let n: u8 = up.strip_prefix('F')?.parse().ok()?;
    (1..=24).contains(&n).then(|| format!("F{n}"))
}

impl Chord {
    /// `Ctrl+Shift+1`, `cmd+shift+1`, `Control + Alt + F13`. Exactly one key.
    pub fn parse(s: &str) -> Result<Chord, String> {
        let mut c = Chord::default();
        for part in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => c.ctrl = true,
                "alt" | "option" | "opt" => c.alt = true,
                "shift" => c.shift = true,
                "win" | "cmd" | "command" | "meta" | "super" => c.meta = true,
                _ => {
                    let k = norm_key(part).ok_or_else(|| format!("{part} cannot be bound"))?;
                    if !c.key.is_empty() {
                        return Err("One key only".into());
                    }
                    c.key = k;
                }
            }
        }
        if c.key.is_empty() {
            return Err("Needs a key".into());
        }
        Ok(c)
    }
    /// The keycaps, in order: Ctrl, Alt, Shift, Cmd or Win, the key.
    pub fn keys(&self) -> Vec<String> {
        let mut v: Vec<String> = [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.meta, META),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, k)| k.to_string())
        .collect();
        if !self.key.is_empty() {
            v.push(self.key.clone());
        }
        v
    }
    pub fn label(&self) -> String {
        self.keys().join("+")
    }
    fn mods(&self) -> usize {
        [self.ctrl, self.alt, self.shift, self.meta]
            .iter()
            .filter(|x| **x)
            .count()
    }
}

/// Chords the picker refuses, with the reason shown in Settings: what the OS or this app already uses, plus the rules
/// (a modifier unless F13 to F24, three keys at most, no Ctrl+Alt because it is AltGr on many layouts, no Win key).
pub fn reserved() -> Vec<(&'static str, &'static str)> {
    if cfg!(target_os = "macos") {
        vec![
            ("Cmd+Shift+2", "Sequence: capture a region"),
            ("Cmd+Shift+3", "macOS: screenshot"),
            ("Cmd+Shift+4", "macOS: screenshot"),
            ("Cmd+Shift+5", "macOS: screenshot"),
            ("Cmd+Space", "macOS: Spotlight"),
            ("Ctrl+Space", "macOS: input source"),
        ]
    } else {
        vec![
            ("Ctrl+Shift+2", "Sequence: capture a region"),
            ("Ctrl+Space", "Windows: input method"),
            ("Alt+Space", "Windows: window menu"),
            ("Alt+F4", "Windows: close window"),
            ("Ctrl+Shift+S", "Save as in most apps"),
        ]
    }
}

pub fn refusal(c: &Chord) -> Option<String> {
    let f_high = c
        .key
        .strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| n >= 13);
    if c.mods() == 0 && !f_high {
        return Some("Add Ctrl, Alt or Shift".into());
    }
    if c.mods() + 1 > 3 {
        return Some("Three keys at most".into());
    }
    if !cfg!(target_os = "macos") {
        if c.ctrl && c.alt {
            return Some("Ctrl+Alt types AltGr letters".into());
        }
        if c.meta {
            return Some("Windows: Win shortcuts".into());
        }
    }
    let l = c.label();
    reserved()
        .into_iter()
        .find(|(k, _)| Chord::parse(k).is_ok_and(|r| r == *c) || *k == l)
        .map(|(_, why)| why.to_string())
}

/// Defaults to offer when the chord is taken, best first.
pub fn fallbacks() -> Vec<Chord> {
    ["1", "3", "4", "5", "6", "7", "8", "9"]
        .into_iter()
        .map(|k| Chord {
            key: k.into(),
            ..default_chord()
        })
        .filter(|c| refusal(c).is_none())
        .collect()
}

// ---------- record a chord ----------

/// One key as the recorder sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Ctrl,
    Alt,
    Shift,
    Meta,
    Esc,
    Other(String),
}

/// Record-a-chord: feed it the keys held down at each poll. It shows what is held, commits when every key is up after
/// a key (not only modifiers) was pressed, and cancels on Esc.
#[derive(Debug, Default)]
pub struct Recorder {
    seen: Chord,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Live(Vec<String>),
    Done(Chord),
    Cancel,
}

impl Recorder {
    pub fn feed(&mut self, down: &[Key]) -> Step {
        if down.contains(&Key::Esc) {
            return Step::Cancel;
        }
        if down.is_empty() {
            if !self.seen.key.is_empty() {
                return Step::Done(std::mem::take(&mut self.seen));
            }
            // Modifiers pressed and let go without a key: start again.
            self.seen = Chord::default();
            return Step::Live(vec![]);
        }
        for k in down {
            match k {
                Key::Ctrl => self.seen.ctrl = true,
                Key::Alt => self.seen.alt = true,
                Key::Shift => self.seen.shift = true,
                Key::Meta => self.seen.meta = true,
                Key::Other(n) => {
                    if let Some(n) = norm_key(n) {
                        self.seen.key = n;
                    }
                }
                Key::Esc => {}
            }
        }
        Step::Live(self.seen.keys())
    }
}

// ---------- settings ----------

/// Apps and window titles that never show in a screenshot (a substring, any case, of the app's name or the title).
pub const DEFAULT_HIDDEN: &[&str] = &[
    "1Password",
    "Bitwarden",
    "KeePass",
    "Dashlane",
    "LastPass",
    "Keeper",
    "NordPass",
    "Enpass",
    "RoboForm",
    "Proton Pass",
    "Credential Manager",
    "Windows Security",
    "CredentialUIBroker",
    "Keychain Access",
    "Passwords",
    "SecurityAgent",
    "coreautha",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CaptureSettings {
    /// The chord as stored (`Ctrl+Shift+3`); none means the platform default, so Reset is removing it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkey: Option<String>,
    /// Leave this app's own window in the picture.
    #[serde(default)]
    pub include_app: bool,
    /// The person's hidden list; none means [`DEFAULT_HIDDEN`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<Vec<String>>,
}

pub fn settings_path() -> PathBuf {
    crate::live::data_dir().join("capture.json")
}

impl CaptureSettings {
    /// A missing or invalid file is the defaults; a stored chord that no longer passes the rules is the default too.
    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|b| crate::json_from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(
            &tmp,
            crate::json_to_vec_pretty(self).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }
    pub fn chord(&self) -> Chord {
        self.hotkey
            .as_deref()
            .and_then(|s| Chord::parse(s).ok())
            .filter(|c| refusal(c).is_none())
            .unwrap_or_else(default_chord)
    }
    pub fn hidden_list(&self) -> Vec<String> {
        self.hidden
            .clone()
            .unwrap_or_else(|| DEFAULT_HIDDEN.iter().map(|s| s.to_string()).collect())
    }
}

/// Whether the hotkey is live: `on`, `taken` (another app holds it), `unsupported` (no hotkey on this platform yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyStatus {
    On,
    Taken,
    Unsupported,
}

/// What Settings shows (`capture_settings`, `capture_set`, the recorder's last event).
pub fn view(s: &CaptureSettings, status: HotkeyStatus, suggest: Option<&Chord>) -> Value {
    let c = s.chord();
    json!({
        "hotkey": c.label(),
        "keys": c.keys(),
        "default": default_chord().label(),
        "is_default": c == default_chord(),
        "status": status,
        "suggest": suggest.map(Chord::label),
        "include_app": s.include_app,
        "hidden": s.hidden_list(),
        "reserved": reserved().into_iter().map(|(k, why)| json!({"keys": k, "why": why})).collect::<Vec<_>>(),
    })
}

// ---------- masking ----------

/// A window's rectangle in the picture's pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub fn hides(app: &str, title: &str, list: &[String]) -> bool {
    let (a, t) = (app.to_lowercase(), title.to_lowercase());
    list.iter()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .any(|s| a.contains(&s) || t.contains(&s))
}

/// Paint `r` (clipped to the picture) one flat colour in an RGBA buffer `width` pixels wide.
pub fn mask(buf: &mut [u8], width: u32, height: u32, r: Rect) {
    let (w, h) = (width as i32, height as i32);
    let (x0, y0) = (r.x.clamp(0, w), r.y.clamp(0, h));
    let (x1, y1) = (
        r.x.saturating_add(r.w).clamp(0, w),
        r.y.saturating_add(r.h).clamp(0, h),
    );
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * w + x) * 4) as usize;
            if let Some(px) = buf.get_mut(i..i + 4) {
                px.copy_from_slice(&[24, 24, 27, 255]);
            }
        }
    }
}

/// The area around the pointer that Ask mode sends beside the whole screen, in pixels.
pub const ASK_CROP: (u32, u32) = (960, 600);

/// A `cw` by `ch` cut of an RGBA picture, centred on `(cx, cy)` and moved inside the picture at its edges; answers the
/// cut and where its top left is in the picture. `cw` and `ch` must not exceed the picture.
pub fn crop(
    buf: &[u8],
    width: u32,
    height: u32,
    cx: i32,
    cy: i32,
    cw: u32,
    ch: u32,
) -> (Vec<u8>, u32, u32) {
    let ox = (cx - cw as i32 / 2).clamp(0, (width - cw) as i32) as u32;
    let oy = (cy - ch as i32 / 2).clamp(0, (height - ch) as i32) as u32;
    let mut out = Vec::with_capacity((cw * ch * 4) as usize);
    for y in oy..oy + ch {
        let i = ((y * width + ox) * 4) as usize;
        out.extend_from_slice(&buf[i..i + (cw * 4) as usize]);
    }
    (out, ox, oy)
}

/// A ring in the accent blue around `(cx, cy)`, so the agent sees where the pointer is (GDI does not draw the cursor).
pub fn ring(buf: &mut [u8], width: u32, height: u32, cx: i32, cy: i32) {
    let (r_in, r_out) = (11.0f32, 14.0f32);
    for y in (cy - 15).max(0)..(cy + 16).min(height as i32) {
        for x in (cx - 15).max(0)..(cx + 16).min(width as i32) {
            let d = (((x - cx).pow(2) + (y - cy).pow(2)) as f32).sqrt();
            if (r_in..=r_out).contains(&d) {
                let i = ((y as u32 * width + x as u32) * 4) as usize;
                buf[i..i + 4].copy_from_slice(&[10, 132, 255, 255]);
            }
        }
    }
}

/// The width and height a PNG's header states (IHDR), for a picture the page drew and sent back.
pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24
        || png[..8] != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        || &png[12..16] != b"IHDR"
    {
        return None;
    }
    let w = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(png[20..24].try_into().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

/// Ask mode's two pictures and the pointer in the whole one.
pub struct AskShots {
    pub full: Shot,
    pub near: Shot,
    pub cursor: (i32, i32),
    pub near_cursor: (i32, i32),
}

// ---------- the native side ----------

/// A finished picture, waiting for the composer to take it.
pub struct Shot {
    pub id: u64,
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    #[test]
    fn png_size_reads_the_header_and_refuses_anything_else() {
        let mut p = vec![
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R',
        ];
        p.extend_from_slice(&640u32.to_be_bytes());
        p.extend_from_slice(&360u32.to_be_bytes());
        assert_eq!(png_size(&p), Some((640, 360)));
        // negative controls: too short, wrong magic, wrong chunk, zero size
        assert_eq!(png_size(&p[..20]), None);
        let mut bad = p.clone();
        bad[1] = b'X';
        assert_eq!(png_size(&bad), None);
        let mut chunk = p.clone();
        chunk[12] = b'X';
        assert_eq!(png_size(&chunk), None);
        let mut zero = p.clone();
        zero[16..20].copy_from_slice(&0u32.to_be_bytes());
        assert_eq!(png_size(&zero), None);
    }

    #[test]
    fn chords_parse_in_any_spelling_and_print_one_way() {
        assert_eq!(c("ctrl + shift + 1").label(), "Ctrl+Shift+1");
        assert_eq!(c("Shift+Control+a").label(), "Ctrl+Shift+A");
        assert_eq!(c("Alt+f13").keys(), ["Alt", "F13"]);
        assert_eq!(c("ctrl+space").key, "Space");
        for bad in [
            "Ctrl+Shift",
            "",
            "Ctrl+1+2",
            "Ctrl+Tab",
            "Ctrl+F25",
            "Ctrl+é",
        ] {
            assert!(Chord::parse(bad).is_err(), "{bad}");
        }
        // The default is the plan's table, and it passes its own rules.
        let d = default_chord();
        if cfg!(target_os = "macos") {
            assert_eq!(d.label(), "Shift+Cmd+1");
        } else {
            assert_eq!(d.label(), "Ctrl+Shift+1");
        }
        assert_eq!(refusal(&d), None);
    }

    #[test]
    fn the_picker_refuses_what_breaks_a_rule_or_is_already_used() {
        // Each rule trips on its case...
        assert!(refusal(&c("A")).is_some());
        assert_eq!(refusal(&c("F13")), None, "F13 to F24 need no modifier");
        assert!(refusal(&c("Ctrl+Alt+Shift+K")).is_some());
        if !cfg!(target_os = "macos") {
            assert!(refusal(&c("Ctrl+Alt+S")).unwrap().contains("AltGr"));
            assert!(refusal(&c("Win+Shift+S")).is_some());
            assert!(refusal(&c("Ctrl+Shift+2")).unwrap().contains("Sequence"));
            assert!(refusal(&c("Alt+Space")).is_some());
            assert!(refusal(&c("Ctrl+Shift+S")).is_some());
            // ...and a chord that breaks none passes.
            assert_eq!(refusal(&c("Ctrl+Shift+3")), None);
            assert_eq!(refusal(&c("Alt+Shift+F9")), None);
        }
        // Every entry of the conflict list parses and is refused (derived from the list, not hand picked).
        for (k, why) in reserved() {
            assert_eq!(refusal(&c(k)).as_deref(), Some(why), "{k}");
        }
        // The fallbacks offered when the chord is taken all pass, start at the default, and never repeat.
        let f = fallbacks();
        assert_eq!(f[0], default_chord());
        assert!(f.iter().all(|x| refusal(x).is_none()));
        let mut labels: Vec<_> = f.iter().map(Chord::label).collect();
        labels.dedup();
        assert_eq!(labels.len(), f.len());
    }

    #[test]
    fn the_recorder_commits_on_release_and_cancels_on_esc() {
        use Key::*;
        let k = |s: &str| Other(s.into());
        let mut r = Recorder::default();
        assert_eq!(r.feed(&[Ctrl]), Step::Live(vec!["Ctrl".into()]));
        assert_eq!(
            r.feed(&[Ctrl, Shift, k("3")]),
            Step::Live(vec!["Ctrl".into(), "Shift".into(), "3".into()])
        );
        // Letting go one key at a time keeps the chord as pressed.
        assert!(matches!(r.feed(&[Shift]), Step::Live(_)));
        assert_eq!(r.feed(&[]), Step::Done(c("Ctrl+Shift+3")));
        // Modifiers alone, let go: nothing is committed, recording goes on.
        let mut r = Recorder::default();
        r.feed(&[Alt, Shift]);
        assert_eq!(r.feed(&[]), Step::Live(vec![]));
        assert_eq!(
            r.feed(&[Ctrl, k("q")]),
            Step::Live(vec!["Ctrl".into(), "Q".into()])
        );
        assert_eq!(r.feed(&[]), Step::Done(c("Ctrl+Q")));
        // Esc cancels, whatever else is down.
        let mut r = Recorder::default();
        r.feed(&[Ctrl, k("4")]);
        assert_eq!(r.feed(&[Ctrl, Esc]), Step::Cancel);
    }

    #[test]
    fn settings_round_trip_and_reset_is_removing_the_chord() {
        let dir = std::env::temp_dir().join(format!("seq-capture-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("capture.json");
        // Nothing saved: the defaults, the default hidden list.
        let s = CaptureSettings::load(&path);
        assert_eq!(s.chord(), default_chord());
        assert!(s.hidden_list().iter().any(|h| h == "1Password"));
        assert!(!s.include_app);
        let mine = CaptureSettings {
            hotkey: Some("Ctrl+Shift+3".into()),
            include_app: true,
            hidden: Some(vec!["Vault".into()]),
        };
        mine.save(&path).unwrap();
        let back = CaptureSettings::load(&path);
        assert_eq!(back, mine);
        assert_eq!(back.chord(), c("Ctrl+Shift+3"));
        let v = view(&back, HotkeyStatus::On, None);
        assert_eq!(v["keys"], json!(["Ctrl", "Shift", "3"]));
        assert_eq!(v["is_default"], false);
        // Reset: the stored chord goes, so the default (and a future new default) applies.
        let reset = CaptureSettings {
            hotkey: None,
            ..back
        };
        reset.save(&path).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("hotkey"), "{raw}");
        assert_eq!(CaptureSettings::load(&path).chord(), default_chord());
        let v = view(&reset, HotkeyStatus::Taken, Some(&c("Ctrl+Shift+4")));
        assert_eq!(
            (
                v["is_default"].clone(),
                v["status"].clone(),
                v["suggest"].clone()
            ),
            (json!(true), json!("taken"), json!("Ctrl+Shift+4"))
        );
        // A file edited by hand to a refused chord, or garbage, falls back to the default.
        assert!(refusal(&c("A")).is_some());
        std::fs::write(&path, r#"{"hotkey":"A"}"#).unwrap();
        assert_eq!(CaptureSettings::load(&path).chord(), default_chord());
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(CaptureSettings::load(&path), CaptureSettings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_ask_crop_centres_on_the_pointer_and_stays_inside_the_picture() {
        // A 10x6 picture whose pixel (x, y) holds x and y.
        let (w, h) = (10u32, 6u32);
        let buf: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).flat_map(move |x| [x as u8, y as u8, 0, 255]))
            .collect();
        let at = |b: &[u8], cw: u32, x: u32, y: u32| {
            (
                b[((y * cw + x) * 4) as usize],
                b[((y * cw + x) * 4 + 1) as usize],
            )
        };
        // In the middle: centred.
        let (c, ox, oy) = crop(&buf, w, h, 5, 3, 4, 2);
        assert_eq!((ox, oy, c.len()), (3, 2, 4 * 2 * 4));
        assert_eq!(at(&c, 4, 0, 0), (3, 2));
        // At a corner and past the edge: moved inside, never out of bounds.
        assert_eq!(crop(&buf, w, h, 0, 0, 4, 2).1, 0);
        let (c, ox, oy) = crop(&buf, w, h, 99, 99, 4, 2);
        assert_eq!((ox, oy), (6, 4));
        assert_eq!(at(&c, 4, 3, 1), (9, 5));
        // The whole picture is a crop of itself.
        assert_eq!(crop(&buf, w, h, -5, 2, w, h).0, buf);
        // The ring is drawn around the pointer, not on it, and clipped at the edge without a panic.
        let mut px = vec![0u8; 40 * 40 * 4];
        ring(&mut px, 40, 40, 20, 20);
        let blue =
            |b: &[u8], x: u32, y: u32| b[((y * 40 + x) * 4) as usize..][..3] == [10, 132, 255];
        assert!(blue(&px, 32, 20) && blue(&px, 20, 8));
        assert!(!blue(&px, 20, 20) && !blue(&px, 39, 39));
        ring(&mut px, 40, 40, 0, 39);
    }

    #[test]
    fn hidden_windows_are_matched_by_app_or_title_and_painted_over() {
        let list: Vec<String> = DEFAULT_HIDDEN.iter().map(|s| s.to_string()).collect();
        assert!(hides("1Password", "", &list));
        assert!(hides(
            "Credential Dialog Xaml Host",
            "Windows Security",
            &list
        ));
        assert!(hides("Google Chrome", "Bitwarden Web Vault", &list));
        // Negative controls.
        assert!(!hides("Notepad", "notes.txt", &list));
        assert!(!hides("Notepad", "x", &["  ".into()]));
        // A 4x3 picture, one window over its middle and past its right edge: only that part changes.
        let (w, h) = (4u32, 3u32);
        let mut buf = vec![200u8; (w * h * 4) as usize];
        mask(
            &mut buf,
            w,
            h,
            Rect {
                x: 2,
                y: 1,
                w: 9,
                h: 1,
            },
        );
        let px = |x: u32, y: u32| buf[((y * w + x) * 4) as usize];
        assert_eq!((px(2, 1), px(3, 1)), (24, 24));
        assert_eq!((px(1, 1), px(2, 0), px(2, 2)), (200, 200, 200));
        // Off the picture entirely: nothing changes, nothing panics.
        let before = buf.clone();
        mask(
            &mut buf,
            w,
            h,
            Rect {
                x: -50,
                y: -50,
                w: 10,
                h: 10,
            },
        );
        mask(
            &mut buf,
            w,
            h,
            Rect {
                x: 10,
                y: 0,
                w: i32::MAX,
                h: i32::MAX,
            },
        );
        assert_eq!(buf, before);
    }
}
