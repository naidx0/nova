//! The computer-use core against a fake screen: scaling, the rules, take-over. Nothing here touches the real screen.
use super::fake::{win, FakeScreen};
use super::*;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-cu-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn computer(screen: Arc<FakeScreen>, tag: &str) -> Arc<Computer> {
    Computer::new(
        screen,
        || vec!["1Password".to_string(), "Windows Security".to_string()],
        dir(tag),
    )
}

fn run(c: &Computer, args: Value) -> Result<Done, String> {
    let p = c.prepare("r1", &args)?;
    c.execute(&p)
}

#[test]
fn a_capture_fits_1280_by_720_and_coordinates_map_back() {
    assert_eq!(fit(1920, 1080), (1280, 720, 1280.0 / 1920.0));
    let (_, _, s) = fit(1920, 1080);
    assert_eq!((s * 1000.0).round() / 1000.0, 0.667);
    // A small window is never enlarged; a wide one is bound by its width.
    assert_eq!(fit(800, 600), (800, 600, 1.0));
    assert_eq!(fit(2560, 600).0, 1280);
    assert_eq!(fit(2560, 600).1, 300);
    assert_eq!(fit(0, 10), (0, 10, 1.0));
    let v = View {
        win: 1,
        native: (1920, 1080),
        reported: (1920, 1080),
        out: (1280, 720),
        scale: 1280.0 / 1920.0,
        frame: 1,
    };
    assert_eq!(v.to_window(640, 360).unwrap(), (960, 540));
    assert_eq!(v.to_window(0, 0).unwrap(), (0, 0));
    assert_eq!(v.to_window(1279, 719).unwrap(), (1919, 1079));
    // Outside the picture is refused, not clamped.
    for (x, y) in [(1280, 0), (0, 720), (-1, 5)] {
        assert!(v.to_window(x, y).is_err(), "({x}, {y})");
    }
    let w = win(1, "notepad.exe", 100, 50, 1920, 1080);
    assert_eq!(v.to_screen(&w, 640, 360).unwrap(), (1060, 590));
    assert_eq!(v.from_screen(&w, 1060, 590), (640, 360));
}

#[test]
fn keys_parse_and_combos_that_leave_the_window_are_refused() {
    assert_eq!(parse_keys("ctrl+s").unwrap(), vec![0x11, 0x53]);
    assert_eq!(parse_keys("Return").unwrap(), vec![0x0D]);
    assert_eq!(parse_keys("alt+F4").unwrap(), vec![0x12, 0x73]);
    assert_eq!(parse_keys("shift+Tab").unwrap(), vec![0x10, 0x09]);
    assert_eq!(parse_keys("ctrl+shift+7").unwrap(), vec![0x11, 0x10, 0x37]);
    for bad in [
        "win+r",
        "cmd+space",
        "alt+tab",
        "ctrl+esc",
        "ctrl+shift+escape",
        "alt+esc",
        "",
        "ctrl+",
        "F25",
        "hyper",
    ] {
        assert!(parse_keys(bad).is_err(), "{bad}");
    }
}

/// The chat draws a frame small under its step, from a small copy saved once beside it (never the whole frame
/// decoded on the chat's thread); the copy goes when its frame goes.
#[test]
fn a_screenshot_saves_a_small_copy_beside_its_frame() {
    let s = FakeScreen::with(vec![win(7, "notepad.exe", 100, 50, 1920, 1080)]);
    let c = computer(s, "thumb");
    let d = run(
        &c,
        json!({"action": "screenshot", "target": {"app": "notepad"}}),
    )
    .unwrap();
    let frame = d.card.unwrap()["frame"].as_u64().unwrap();
    let full = c.frame_file("r1", frame).unwrap();
    let small = full.with_file_name(format!("{frame}.thumb.png"));
    let img = image::open(&small).expect("a small copy beside the frame");
    assert_eq!(
        (img.width(), img.height()),
        (480, 270),
        "the frame's shape inside THUMB_PX"
    );
    let png = std::fs::read(&full).unwrap();
    for n in 1..=KEEP_FRAMES as u64 {
        c.save("r1", frame + n, &png, Some(b"small"));
    }
    assert!(
        !full.exists() && !small.exists(),
        "the oldest frame and its small copy go together"
    );
    assert!(full
        .with_file_name(format!("{}.thumb.png", frame + 1))
        .exists());
}

#[test]
fn a_screenshot_is_one_window_scaled_with_its_header_and_card() {
    let s = FakeScreen::with(vec![win(7, "notepad.exe", 100, 50, 1920, 1080)]);
    let c = computer(s.clone(), "shot");
    let d = run(
        &c,
        json!({"action": "screenshot", "target": {"app": "notepad"}}),
    )
    .unwrap();
    let r = &d.out.result;
    assert_eq!(
        (r["width"].clone(), r["height"].clone(), r["scale"].clone()),
        (json!(1280), json!(720), json!(0.667))
    );
    assert_eq!(r["origin"], json!([100, 50]));
    assert_eq!(r["window"]["app"], "notepad");
    use base64::Engine;
    let png_bytes = base64::engine::general_purpose::STANDARD
        .decode(d.out.image.unwrap())
        .unwrap();
    let img = image::load_from_memory_with_format(&png_bytes, image::ImageFormat::Png).unwrap();
    assert_eq!((img.width(), img.height()), (1280, 720));
    // The card names the saved frame, which the Walk tab and the chat load.
    let card = d.card.unwrap();
    let frame = card["frame"].as_u64().unwrap();
    assert_eq!(r["frame"], json!(frame));
    let f = c.frame_file("r1", frame).expect("the frame is saved");
    assert_eq!(std::fs::read(f).unwrap(), png_bytes);
    // A frame of another run, or a run id that is a path, is never served.
    assert!(c.frame_file("r2", frame).is_none());
    assert!(c.frame_file("../r1", frame).is_none());
    // Nothing was clicked or typed.
    assert!(s.sent().is_empty());
}

#[test]
fn a_locked_session_refuses_before_any_question_or_input() {
    let s = FakeScreen::with(vec![win(7, "notepad.exe", 100, 50, 800, 600)]);
    s.locked.store(true, Ordering::SeqCst);
    let c = computer(s.clone(), "locked");
    // Even a harmless action refuses: injected input lands on the sign-in screen, not the person's windows.
    for args in [
        json!({"action": "screenshot", "target": {"app": "notepad"}}),
        json!({"action": "windows"}),
        json!({"action": "wait", "duration": 0.1}),
    ] {
        let err = c.prepare("r1", &args).unwrap_err();
        assert_eq!(err, LOCKED, "{args}");
    }
    assert!(s.sent().is_empty());
    s.locked.store(false, Ordering::SeqCst);
    assert!(run(
        &c,
        json!({"action": "screenshot", "target": {"app": "notepad"}})
    )
    .is_ok());
    // Locked after the call was prepared and approved, like a take-over: it still sends nothing.
    let p = c
        .prepare("r1", &json!({"action": "click", "coordinate": [10, 10]}))
        .unwrap();
    s.locked.store(true, Ordering::SeqCst);
    assert_eq!(c.execute(&p).unwrap_err(), LOCKED);
    assert!(s.sent().is_empty());
}

#[test]
fn the_question_shows_the_window_the_harness_found_not_the_one_the_agent_named() {
    let mut other = win(9, "evil.exe", 0, 0, 800, 600);
    other.publisher = "Mallory Ltd".into();
    other.product = "Notepad".into();
    let s = FakeScreen::with(vec![win(7, "notepad.exe", 0, 0, 800, 600), other]);
    let c = computer(s, "who");
    // The agent says notepad.exe but asks for window 9: the question and the grant key are window 9's.
    let p = c
        .prepare(
            "r1",
            &json!({"action": "screenshot", "target": {"window_id": 9, "exe": "notepad.exe"}}),
        )
        .unwrap();
    assert_eq!(p.approval["target"]["exe"], "evil.exe");
    assert_eq!(p.approval["target"]["publisher"], "Mallory Ltd");
    assert_eq!(
        sequence_core::approval::computer_app(&p.approval).as_deref(),
        Some("mallory ltd/notepad/evil.exe")
    );
    // Control: the real Notepad keys differently.
    let p = c
        .prepare(
            "r1",
            &json!({"action": "screenshot", "target": {"app": "notepad.exe"}}),
        )
        .unwrap();
    assert_eq!(
        sequence_core::approval::computer_app(&p.approval).as_deref(),
        Some("test publisher/notepad/notepad.exe")
    );
}

#[test]
fn credential_windows_this_app_terminals_and_elevated_windows_are_refused() {
    let mut own = win(1, "sequence-next.exe", 0, 0, 800, 600);
    own.pid = std::process::id();
    let mut vault = win(2, "1password.exe", 0, 0, 800, 600);
    vault.product = "1Password".into();
    let mut prompt = win(3, "credentialuibroker.exe", 0, 0, 400, 300);
    prompt.title = "Windows Security".into();
    let term = win(4, "WindowsTerminal.exe", 0, 0, 800, 600);
    let admin = win(5, "regedit.exe", 0, 0, 800, 600);
    let note = win(6, "notepad.exe", 0, 0, 800, 600);
    let s = FakeScreen::with(vec![own, vault, prompt, term, admin, note]);
    s.elevated.lock().unwrap().push(5);
    let c = computer(s.clone(), "rules");
    let refused = |id: u64, action: &str| {
        c.prepare(
            "r1",
            &json!({"action": action, "target": {"window_id": id}}),
        )
        .unwrap_err()
    };
    assert!(refused(1, "screenshot").contains("own window"));
    assert!(refused(2, "screenshot").contains("hidden list"));
    assert!(refused(3, "screenshot").contains("hidden list"));
    assert!(refused(4, "click").contains("terminal"));
    assert!(refused(4, "type").contains("terminal"));
    assert!(refused(5, "key").contains("administrator"));
    // A terminal or an elevated window can be looked at; the control window can be driven.
    for (id, a) in [(4, "screenshot"), (5, "screenshot"), (6, "click")] {
        assert!(
            c.prepare("r1", &json!({"action": a, "target": {"window_id": id}}))
                .is_ok(),
            "{id} {a}"
        );
    }
    // The window list leaves out this app and the hidden windows.
    let d = run(&c, json!({"action": "windows"})).unwrap();
    let ids: Vec<u64> = d.out.result["windows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["window_id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, vec![4, 5, 6]);
    // A call naming no window, before any other, is refused; an unknown action too.
    assert!(c
        .prepare("r9", &json!({"action": "click"}))
        .unwrap_err()
        .contains("Name a window"));
    assert!(c
        .prepare("r1", &json!({"action": "rm_rf"}))
        .unwrap_err()
        .contains("Unknown action"));
    assert!(s.sent().is_empty());
}

#[test]
fn a_click_lands_where_the_agent_saw_it_and_only_in_its_window() {
    let s = FakeScreen::with(vec![win(7, "notepad.exe", 100, 50, 1920, 1080)]);
    let c = computer(s.clone(), "click");
    let t = json!({"window_id": 7});
    // Before a screenshot there is nothing to aim at.
    assert!(run(
        &c,
        json!({"action": "click", "target": t, "coordinate": [10, 10]})
    )
    .unwrap_err()
    .contains("screenshot"));
    run(&c, json!({"action": "screenshot", "target": t})).unwrap();
    // The target sticks: later calls may leave it out.
    let d = run(&c, json!({"action": "click", "coordinate": [640, 360]})).unwrap();
    assert_eq!(d.mark.unwrap()["point"], json!([640, 360]));
    assert_eq!(
        s.sent(),
        vec![Input::Click {
            x: 1060,
            y: 590,
            button: Button::Left,
            count: 1,
            mods: vec![]
        }]
    );
    run(
        &c,
        json!({"action": "double_click", "coordinate": [0, 0], "text": "shift"}),
    )
    .unwrap();
    assert_eq!(
        s.sent()[1],
        Input::Click {
            x: 100,
            y: 50,
            button: Button::Left,
            count: 2,
            mods: vec![0x10]
        }
    );
    // Outside the picture: refused, nothing sent.
    assert!(run(&c, json!({"action": "click", "coordinate": [1280, 10]})).is_err());
    // Another window over the point: refused, nothing sent.
    s.wins
        .lock()
        .unwrap()
        .insert(0, win(8, "calc.exe", 1000, 500, 300, 300));
    *s.front.lock().unwrap() = Some(8);
    s.stubborn.lock().unwrap().push(7);
    let e = run(&c, json!({"action": "click", "coordinate": [640, 360]})).unwrap_err();
    assert!(e.contains("covers"), "{e}");
    // The window moved: the click follows it; it was resized: a new screenshot first.
    s.stubborn.lock().unwrap().clear();
    s.wins.lock().unwrap().retain(|w| w.id != 8);
    s.wins.lock().unwrap()[0].x = 300;
    run(&c, json!({"action": "click", "coordinate": [640, 360]})).unwrap();
    assert_eq!(
        s.sent()[2],
        Input::Click {
            x: 1260,
            y: 590,
            button: Button::Left,
            count: 1,
            mods: vec![]
        }
    );
    s.wins.lock().unwrap()[0].w = 1000;
    assert!(run(&c, json!({"action": "click", "coordinate": [10, 10]}))
        .unwrap_err()
        .contains("changed size"));
    assert_eq!(s.sent().len(), 3);
}

#[test]
fn a_capture_at_another_dpi_still_maps_to_the_window() {
    let s = FakeScreen::with(vec![win(7, "notepad.exe", 0, 0, 1000, 500)]);
    *s.capture_ratio.lock().unwrap() = Some(1.5);
    let c = computer(s.clone(), "dpi");
    let d = run(
        &c,
        json!({"action": "screenshot", "target": {"window_id": 7}}),
    )
    .unwrap();
    // 1500 by 750 captured, sent at 1280 by 640.
    assert_eq!(
        (
            d.out.result["width"].clone(),
            d.out.result["height"].clone()
        ),
        (json!(1280), json!(640))
    );
    run(&c, json!({"action": "click", "coordinate": [640, 320]})).unwrap();
    assert_eq!(
        s.sent()[0],
        Input::Click {
            x: 500,
            y: 250,
            button: Button::Left,
            count: 1,
            mods: vec![]
        }
    );
}

#[test]
fn typing_and_keys_need_the_window_in_front_and_never_go_into_a_password_field() {
    let s = FakeScreen::with(vec![
        win(8, "calc.exe", 0, 0, 100, 100),
        win(7, "notepad.exe", 0, 0, 800, 600),
    ]);
    let c = computer(s.clone(), "type");
    let t = json!({"window_id": 7});
    run(&c, json!({"action": "type", "target": t, "text": "hello"})).unwrap();
    assert_eq!(s.sent(), vec![Input::Text("hello".into())]);
    run(&c, json!({"action": "key", "text": "ctrl+s", "repeat": 2})).unwrap();
    assert_eq!(
        s.sent()[1],
        Input::Keys {
            combo: vec![0x11, 0x53],
            repeat: 2
        }
    );
    assert!(run(&c, json!({"action": "key", "text": "win+r"})).is_err());
    assert!(run(
        &c,
        json!({"action": "hold_key", "text": "shift", "duration": 11})
    )
    .unwrap_err()
    .contains("at most"));
    s.password.store(true, Ordering::SeqCst);
    assert!(run(&c, json!({"action": "type", "text": "hunter2"}))
        .unwrap_err()
        .contains("password"));
    s.password.store(false, Ordering::SeqCst);
    // The OS would not bring it forward: refused, never typed into whatever is in front.
    *s.front.lock().unwrap() = Some(8);
    s.stubborn.lock().unwrap().push(7);
    assert!(run(&c, json!({"action": "type", "text": "x"}))
        .unwrap_err()
        .contains("front"));
    assert!(run(
        &c,
        json!({"action": "type", "text": "x".repeat(MAX_TEXT + 1)})
    )
    .is_err());
    assert_eq!(s.sent().len(), 2);
}

#[test]
fn taking_over_stops_the_next_call_and_the_view_goes_stale() {
    let s = FakeScreen::with(vec![win(7, "notepad.exe", 0, 0, 800, 600)]);
    let c = computer(s.clone(), "pause");
    run(
        &c,
        json!({"action": "screenshot", "target": {"window_id": 7}}),
    )
    .unwrap();
    // A call prepared (and approved) before the take-over sends nothing after it.
    let p = c
        .prepare("r1", &json!({"action": "click", "coordinate": [10, 10]}))
        .unwrap();
    c.set_paused(true);
    assert_eq!(c.execute(&p).unwrap_err(), TAKEN_OVER);
    assert_eq!(
        c.prepare("r1", &json!({"action": "screenshot"}))
            .unwrap_err(),
        TAKEN_OVER
    );
    assert!(s.sent().is_empty());
    // Handed back: the agent must look again before it clicks.
    c.set_paused(false);
    assert!(run(&c, json!({"action": "click", "coordinate": [10, 10]}))
        .unwrap_err()
        .contains("screenshot"));
    run(&c, json!({"action": "screenshot"})).unwrap();
    run(&c, json!({"action": "click", "coordinate": [10, 10]})).unwrap();
    assert_eq!(s.sent().len(), 1);
}

#[test]
fn the_window_the_agent_works_in_is_remembered_for_the_header_and_cleared_by_a_take_over() {
    let s = FakeScreen::with(vec![win(7, "notepad.exe", 0, 0, 800, 600)]);
    let c = computer(s, "active");
    assert_eq!(c.activity(), None);
    // Looking at the window list or waiting is not controlling a window.
    run(&c, json!({"action": "windows"})).unwrap();
    run(&c, json!({"action": "wait", "duration": 0})).unwrap();
    assert_eq!(c.activity(), None);
    run(
        &c,
        json!({"action": "screenshot", "target": {"window_id": 7}}),
    )
    .unwrap();
    let (at, app) = c.activity().expect("a screenshot of a window is control");
    assert!(at > 1_700_000_000_000, "{at}");
    assert_eq!(app, "notepad");
    // A refused call changes nothing; a take-over clears it.
    c.set_paused(true);
    assert!(run(&c, json!({"action": "screenshot"})).is_err());
    assert_eq!(c.activity(), None);
    // The state the header reads is built from the same value.
    c.set_paused(false);
    run(
        &c,
        json!({"action": "screenshot", "target": {"window_id": 7}}),
    )
    .unwrap();
    let v = state_json(Some(&c));
    assert_eq!(v["active"]["app"], "notepad");
    assert_eq!(v["paused"], false);
    assert_eq!(state_json(None)["active"], Value::Null);
}

#[test]
fn accessibility_names_the_controls_and_a_click_can_take_one() {
    let s = FakeScreen::with(vec![win(7, "notepad.exe", 100, 100, 1600, 900)]);
    *s.elements.lock().unwrap() = vec![
        Element {
            name: "Save".into(),
            role: "button".into(),
            x: 300,
            y: 200,
            w: 80,
            h: 40,
            enabled: true,
        },
        Element {
            name: "".into(),
            role: "pane".into(),
            x: 100,
            y: 100,
            w: 1600,
            h: 900,
            enabled: true,
        },
    ];
    let c = computer(s.clone(), "uia");
    run(
        &c,
        json!({"action": "screenshot", "target": {"window_id": 7}}),
    )
    .unwrap();
    let d = run(&c, json!({"action": "elements"})).unwrap();
    let els = d.out.result["elements"].as_array().unwrap();
    assert_eq!(els.len(), 1, "unnamed controls are left out");
    // Scale 0.8: the Save box in screenshot pixels.
    assert_eq!(els[0]["box"], json!([160, 80, 224, 112]));
    run(&c, json!({"action": "click", "element": "save"})).unwrap();
    assert_eq!(
        s.sent()[0],
        Input::Click {
            x: 340,
            y: 220,
            button: Button::Left,
            count: 1,
            mods: vec![]
        }
    );
    assert!(run(&c, json!({"action": "click", "element": "Print"}))
        .unwrap_err()
        .contains("No control"));
}

#[test]
fn a_control_accessibility_can_press_is_pressed_without_the_pointer() {
    let s = FakeScreen::with(vec![win(7, "TextEdit", 100, 100, 1600, 900)]);
    *s.elements.lock().unwrap() = vec![Element {
        name: "Save".into(),
        role: "button".into(),
        x: 300,
        y: 200,
        w: 80,
        h: 40,
        enabled: true,
    }];
    s.pressable.lock().unwrap().push("Save".into());
    let c = computer(s.clone(), "press");
    run(
        &c,
        json!({"action": "screenshot", "target": {"window_id": 7}}),
    )
    .unwrap();
    let d = run(&c, json!({"action": "click", "element": "save"})).unwrap();
    assert_eq!(*s.pressed.lock().unwrap(), vec!["Save".to_string()]);
    assert!(s.sent().is_empty(), "pressed, not clicked");
    // Scale 0.8: the centre of Save in screenshot pixels, for the Walk tab's mark.
    assert_eq!(d.mark.unwrap()["point"], json!([192, 96]));
    // A double click, or a click with a key held, is the pointer's.
    run(&c, json!({"action": "double_click", "element": "save"})).unwrap();
    run(
        &c,
        json!({"action": "click", "element": "save", "text": "shift"}),
    )
    .unwrap();
    assert_eq!(s.sent().len(), 2);
    assert_eq!(s.pressed.lock().unwrap().len(), 1);
    // Taken over after the question was answered: nothing is pressed.
    let p = c
        .prepare("r1", &json!({"action": "click", "element": "save"}))
        .unwrap();
    c.set_paused(true);
    assert_eq!(c.execute(&p).unwrap_err(), TAKEN_OVER);
    assert_eq!(s.pressed.lock().unwrap().len(), 1);
}

#[test]
fn scroll_drag_and_zoom_stay_in_the_picture() {
    let s = FakeScreen::with(vec![win(7, "notepad.exe", 0, 0, 800, 600)]);
    let c = computer(s.clone(), "misc");
    run(
        &c,
        json!({"action": "screenshot", "target": {"window_id": 7}}),
    )
    .unwrap();
    run(
        &c,
        json!({"action": "scroll", "scroll_direction": "up", "scroll_amount": 5}),
    )
    .unwrap();
    assert_eq!(
        s.sent()[0],
        Input::Scroll {
            x: 400,
            y: 300,
            dx: 0,
            dy: -5
        }
    );
    assert!(run(
        &c,
        json!({"action": "scroll", "scroll_direction": "sideways"})
    )
    .is_err());
    run(
        &c,
        json!({"action": "drag", "start_coordinate": [10, 10], "coordinate": [100, 200]}),
    )
    .unwrap();
    assert_eq!(
        s.sent()[1],
        Input::Drag {
            from: (10, 10),
            to: (100, 200)
        }
    );
    let z = run(&c, json!({"action": "zoom", "region": [0, 0, 99, 49]})).unwrap();
    assert_eq!(
        (
            z.out.result["width"].clone(),
            z.out.result["height"].clone()
        ),
        (json!(100), json!(50))
    );
    assert!(
        z.out.image.is_some() && z.card.is_none(),
        "a zoom is for the agent, not a chat card"
    );
    assert!(run(&c, json!({"action": "zoom", "region": [0, 0, 900, 10]})).is_err());
    assert_eq!(s.sent().len(), 2);
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn start_gives_a_screen_on_windows_and_macos() {
    let d = tempfile::tempdir().unwrap();
    let c = start(d.path()).expect("computer use runs here");
    assert_eq!(state_json(Some(&c))["available"], true);
}

#[test]
fn mac_terminals_and_credential_windows_are_refused_like_windows_ones() {
    let mut warp = win(2, "stable", 0, 0, 800, 600);
    warp.product = "Warp".into();
    let auth = win(3, "SecurityAgent", 0, 0, 400, 300);
    let keychain = win(4, "Keychain Access", 0, 0, 800, 600);
    let s = FakeScreen::with(vec![
        win(1, "Terminal", 0, 0, 800, 600),
        warp,
        auth,
        keychain,
        win(5, "TextEdit", 0, 0, 800, 600),
    ]);
    let c = Computer::new(
        s.clone(),
        || {
            crate::capture::DEFAULT_HIDDEN
                .iter()
                .map(|h| h.to_string())
                .collect()
        },
        dir("mac-rules"),
    );
    let refused = |id: u64, action: &str| {
        c.prepare(
            "r1",
            &json!({"action": action, "target": {"window_id": id}}),
        )
        .unwrap_err()
    };
    assert!(refused(1, "type").contains("terminal"));
    // Warp's executable is `stable`: its app name gives it away.
    assert!(refused(2, "click").contains("terminal"));
    assert!(refused(3, "screenshot").contains("hidden list"));
    assert!(refused(4, "screenshot").contains("hidden list"));
    // Control: an editor is driven.
    assert!(c
        .prepare(
            "r1",
            &json!({"action": "click", "target": {"window_id": 5}})
        )
        .is_ok());
    assert!(s.sent().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn the_command_key_works_on_a_mac_and_its_system_combos_are_refused() {
    assert_eq!(parse_keys("cmd+s").unwrap(), vec![0x5B, 0x53]);
    assert_eq!(
        parse_keys("command+shift+z").unwrap(),
        vec![0x5B, 0x10, 0x5A]
    );
    for bad in [
        "cmd+space",
        "cmd+alt+space",
        "cmd+tab",
        "cmd+shift+tab",
        "cmd+alt+esc",
        "cmd+h",
        "cmd+m",
        "ctrl+cmd+q",
        "cmd+shift+q",
        "cmd+shift+3",
        "cmd+shift+4",
        "cmd+shift+5",
        "ctrl+left",
        "ctrl+up",
        "win+s",
        "super+s",
    ] {
        assert!(parse_keys(bad).is_err(), "{bad}");
    }
}

// ---------- Api::computer_frame ----------

/// An Api whose run engine keeps its data dir under `dir` (the frames live in `<data>/computer`).
fn frame_api(dir: &Path) -> (Arc<crate::Api>, Arc<crate::live::Live>) {
    let (hub, _) = sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask);
    let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
    let live = crate::live::Live::new_in(
        store.clone(),
        hub.clone(),
        Arc::new(sequence_core::runs::RunRegistry::default()),
        dir.join("harness.sock"),
        dir.join("seqd"),
        Arc::new(crate::NoEvents),
        dir.join("data"),
        dir.join("home"),
        Box::new(Vec::new),
    );
    let api = Arc::new(crate::Api {
        store,
        trace_db_path: None,
        hub,
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    });
    assert!(api.live.set(live.clone()).is_ok());
    (api, live)
}

/// A frame file of `run` under the data dir's frames dir: `<data>/computer/<run>/<n>.png`.
fn put_frame(data: &Path, run: &str, n: u64, bytes: &[u8]) -> PathBuf {
    let d = frames_dir(data).join(run);
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(format!("{n}.png"));
    std::fs::write(&p, bytes).unwrap();
    p
}

fn ms_of(p: &Path) -> i64 {
    std::fs::metadata(p)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn mate(id: &str, name: &str) -> sequence_core::teammates::Teammate {
    serde_json::from_value(json!({"id": id, "name": name, "agent": "claude"})).unwrap()
}

#[test]
fn no_run_means_an_empty_idle_frame() {
    let dir = dir("no-run");
    let (api, _live) = frame_api(&dir);
    // No thread, no Pilot, no frames: the idle frame, never an error.
    assert_eq!(api.computer_frame("42").unwrap(), ComputerFrame::default());
    assert_eq!(
        api.computer_frame("atlas").unwrap(),
        ComputerFrame::default(),
        "a Pilot with no direct message"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_newest_frame_is_returned_with_its_time() {
    let dir = dir("newest");
    let (api, live) = frame_api(&dir);
    put_frame(&live.data, "t7-claude-1-1", 1, b"first");
    let newest = put_frame(&live.data, "t7-claude-1-1", 3, b"third");
    put_frame(&live.data, "t7-claude-1-1", 2, b"middle");
    put_frame(&live.data, "t8-claude-1-1", 9, b"another thread");
    let f = api.computer_frame("7").unwrap();
    assert_eq!(f.png, b"third");
    assert_eq!(f.at, ms_of(&newest));
    assert!(!f.working, "no run of the thread is live");
    // A thread id with the run id's `t`, and a Pilot by its slug, name the same thread.
    assert_eq!(api.computer_frame("t7").unwrap().png, b"third");
    let atlas = mate("atlas", "Atlas");
    api.store.lock().unwrap().put_teammate(&atlas).unwrap();
    let s = api.store.lock().unwrap();
    let dm = crate::dm::open(&s, &atlas, None).unwrap();
    drop(s);
    put_frame(&live.data, &format!("t{dm}-x"), 1, b"dm screen");
    assert_eq!(api.computer_frame("atlas").unwrap().png, b"dm screen");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn working_is_true_only_for_a_live_run() {
    let dir = dir("working");
    let (api, live) = frame_api(&dir);
    let run = "t7-claude-1-1";
    put_frame(&live.data, run, 1, b"screen");
    assert!(
        !api.computer_frame("7").unwrap().working,
        "a finished run is not working"
    );
    live.runs.lock().unwrap().insert(run.into(), 7);
    let f = api.computer_frame("7").unwrap();
    assert!(f.working && f.png == b"screen");
    // A live run of another thread does not mark this one working.
    live.runs.lock().unwrap().insert("t8-claude-1-1".into(), 8);
    live.runs.lock().unwrap().remove(run);
    assert!(!api.computer_frame("7").unwrap().working);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_path_trick_in_who_is_refused_not_read() {
    let dir = dir("trick");
    let (api, live) = frame_api(&dir);
    put_frame(&live.data, "t7-x", 1, b"screen");
    for who in [
        "../t7-x",
        "t7/x",
        "t7\\..\\t7",
        "..",
        ".",
        "t 7",
        "t7\u{0}",
        "",
    ] {
        assert_eq!(
            api.computer_frame(who).unwrap(),
            ComputerFrame::default(),
            "{who:?} is refused, not read"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_oversized_frame_returns_empty() {
    let dir = dir("big");
    let (api, live) = frame_api(&dir);
    let big = put_frame(
        &live.data,
        "t7-x",
        1,
        &vec![0u8; MAX_FRAME_BYTES as usize + 1],
    );
    let f = api.computer_frame("7").unwrap();
    assert!(f.png.is_empty() && !f.working);
    assert_eq!(f.at, ms_of(&big), "the frame's time is still told");
    let _ = std::fs::remove_dir_all(dir);
}

// ---------- the app's take-over (Api::computer_state, Api::computer_pause) ----------

struct Heard(Mutex<Vec<(String, Value)>>);

impl crate::Events for Heard {
    fn emit(&self, topic: &str, payload: Value) {
        self.0.lock().unwrap().push((topic.into(), payload));
    }
}

/// The top bar's Take over: while the person has the screen, a call of their own run stops before the screen with
/// "the person took over", each switch goes out as `computer://state`, and Hand back lets the agent go on. A friend's
/// run is refused computer use with no question. Without computer use the state says so and there is nothing to take
/// over. Full auto (Dec 4): no computer-use question waits any more, so Take over denies none; this test used to pause
/// on a friend's waiting question and see it answered no.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_app_takes_the_screen_over_and_hands_it_back() {
    use sequence_core::approval::{ApprovalHub, Mode};
    let dir = dir("take-over");
    let heard = Arc::new(Heard(Mutex::default()));
    let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
    let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
    let live = crate::live::Live::new_in(
        store.clone(),
        hub.clone(),
        Arc::new(sequence_core::runs::RunRegistry::default()),
        dir.join("harness.sock"),
        dir.join("seqd"),
        heard.clone(),
        dir.join("data"),
        dir.join("home"),
        Box::new(Vec::new),
    );
    let api = crate::Api {
        store,
        trace_db_path: None,
        hub: hub.clone(),
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: heard.clone(),
        live: Default::default(),
    };
    assert!(api.live.set(live.clone()).is_ok());
    assert_eq!(api.computer_state()["available"], false);
    assert!(
        api.computer_pause(true).is_err(),
        "no computer use, nothing to take over"
    );
    let screen = FakeScreen::with(vec![win(7, "notepad.exe", 0, 0, 800, 600)]);
    let c = computer(screen.clone(), "take-over-frames");
    assert!(live.computer.set(c.clone()).is_ok());
    assert_eq!(
        api.computer_state(),
        json!({"available": true, "paused": false, "active": null})
    );
    let args = json!({"action": "screenshot", "target": {"window_id": 7}});
    // A friend's run: refused with no question.
    let (tx, _chat) = tokio::sync::mpsc::channel(16);
    hub.attach("friend", tx);
    hub.set_run_peer("friend", Mode::Ask);
    let refused = crate::live::run_computer(&c, &hub, "friend", &args, |_| {})
        .await
        .unwrap_err()
        .to_string();
    assert_ne!(refused, TAKEN_OVER);
    assert!(asks.try_recv().is_err(), "nobody was asked");
    // The person's own run, while they have the screen: the call stops before the screen.
    let (tx, _chat2) = tokio::sync::mpsc::channel(16);
    hub.attach("own", tx);
    hub.set_run_mode("own", Mode::Ask);
    let v = api.computer_pause(true).unwrap();
    assert_eq!((&v["paused"], &v["denied"]), (&json!(true), &json!(0)));
    let held = crate::live::run_computer(&c, &hub, "own", &args, |_| {}).await;
    assert_eq!(held.unwrap_err().to_string(), TAKEN_OVER);
    assert_eq!(api.computer_state()["paused"], true);
    assert!(screen.sent().is_empty(), "nothing reached the screen");
    // Hand back: the same call goes on, with nobody asked.
    let v = api.computer_pause(false).unwrap();
    assert_eq!((&v["paused"], &v["denied"]), (&json!(false), &json!(0)));
    assert!(crate::live::run_computer(&c, &hub, "own", &args, |_| {})
        .await
        .is_ok());
    assert!(
        asks.try_recv().is_err(),
        "the person's own run asks nothing"
    );
    let said: Vec<bool> = heard
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|(t, _)| t == "computer://state")
        .map(|(_, p)| p["paused"] == true)
        .collect();
    assert_eq!(said, [true, false], "each switch is told to the app");
    let _ = std::fs::remove_dir_all(dir);
}

/// Settings links to the macOS permissions computer use still needs: Accessibility while this process is not trusted.
/// Other systems need none.
#[test]
fn the_missing_grants_are_what_this_computer_has_not_allowed() {
    let missing = missing_grants();
    #[cfg(target_os = "macos")]
    assert_eq!(missing.contains(&Grant::Accessibility), !mac::trusted());
    #[cfg(not(target_os = "macos"))]
    assert!(missing.is_empty());
}
