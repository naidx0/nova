//! #1238 review (PR 1255): the Local agent card on Settings > Agents at the narrowest window (720). Each row's title
//! draws whole beside its field, and the words under the rows (a long refusal here) wrap beside Add, never under it.
//! A throwaway back end on the repo's fake agent CLIs. Contract change (review 8): the card is Add agent's own page
//! (agents/new), no longer a card at the foot of the Agents list.

use gpui::{px, size, TestAppContext};
use nova_scenes::pages::settings::{agent_page, clis};

fn settle(cx: &mut TestAppContext, done: impl Fn(&mut gpui::App) -> bool) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if cx.update(|cx| done(cx)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it never happened");
}

#[gpui::test]
fn at_720_titles_draw_whole_and_the_words_wrap_beside_add(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(nova_data::testing::boot_fakes("1238-card-720"), cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    // Contract change (provider add flow, Nov 24): nothing checks the CLIs at launch; each is checked when asked.
    let e = cx.update(|cx| {
        let e = clis::clis(cx);
        for kind in ["claude", "codex"] {
            clis::refresh_one(kind, cx);
        }
        e
    }).expect("the CLI view");
    settle(cx, |cx| e.read(cx).checked && e.read(cx).checking_one.is_empty());
    let long = "/Users/someone/Library/Application Support/agents/very-long-folder-name/bin/my-own-acp-agent";
    cx.update(|cx| {
        let f = agent_page::local_form(cx);
        let command = f.read(cx).command.clone();
        command.update(cx, |c, cx| c.set_text(long, cx));
        f.update(cx, |f, _| f.said = Some((false, format!("{long} is not a program this computer can run."))));
    });
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("agents/new".into()), nova_shell::Chrome::Mac));
    let mut vcx = vcx.clone();
    const ROWS: [&str; 3] = ["local-agent-name", "local-agent-command", "local-agent-args"];
    let clip = |row: &str| -> &'static str { Box::leak(format!("{row}-title-clip").into_boxed_str()) };
    // Each title's whole width, read on a wide window where nothing is short of room.
    vcx.simulate_resize(size(px(1600.), px(1500.)));
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let whole: Vec<_> = ROWS.iter().map(|r| vcx.debug_bounds(clip(r)).expect("drawn").size.width).collect();
    vcx.simulate_resize(size(px(720.), px(1500.)));
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let mut b = |s: &'static str| vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
    for (row, whole) in ROWS.into_iter().zip(whole) {
        let clip = b(clip(row));
        assert!(clip.size.width >= whole - px(0.5), "{row}: title cut to {:?} of {:?}", clip.size.width, whole);
        let field = b(row);
        assert!(field.left() >= clip.right(), "{row}: the field starts at {:?}, under the title ending {:?}", field.left(), clip.right());
        assert!(field.size.width > px(40.), "{row}: the field is {:?} wide", field.size.width);
    }
    let card_right = b("local-agent-args-right").right();
    assert!(b("local-agent-choose").right() <= card_right + px(0.5), "Choose stays in the card");
    let (text, add) = (b("local-agent-said-text"), b("local-agent-add"));
    assert!(text.right() <= add.left(), "the words end at {:?}, under Add at {:?}", text.right(), add.left());
    assert!(text.size.height > px(20.), "the long words wrap onto more lines: {:?}", text.size.height);
}
