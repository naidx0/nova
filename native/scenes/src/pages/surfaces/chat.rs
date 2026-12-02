//! A thread beside its pane is the chat lane's own view, on the sample and on a person's data alike: a coding thread
//! is `chat::coding`, the Lead thread beside the browser (212) is `chat::dm`. Nothing here draws a chat by hand; the
//! tests below hold that.

#[cfg(test)]
mod turns_tests {
    use super::super::{thread_route, Open, SAMPLE_THREAD};

    /// Contract change: the sample coding thread used to be a hand-drawn transcript (two agents as
    /// plain turns, its own queue shelf), while a person's coding thread was drawn by the chat lane's view. They are
    /// one view now, so this measures the chat view as a coding thread: the person's words in a bubble on the right,
    /// the agent's reply across the column as one closed run line and no face column, one chat box, and under it one
    /// line with the model and where the thread runs, with no large space.
    #[gpui::test]
    fn the_sample_coding_thread_is_the_chat_view_as_t3_code_draws_one(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(thread_route(&Open::Changes), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        for _ in 0..3 {
            vcx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(vcx.debug_bounds("session-turns").is_none(), "the hand-drawn transcript is gone");
        let column = vcx.debug_bounds("composer-column").expect("one chat box");
        // The person's second ask (the first may sit above the fold in this window).
        let mine = vcx.debug_bounds("bubble-2").expect("the person's words are a bubble");
        assert!((f32::from(mine.right()) - f32::from(column.right())).abs() <= 1.0, "on the right edge of the column: {mine:?} in {column:?}");
        assert!(mine.left() >= column.left(), "and inside it: {mine:?}");
        // The agent's reply: its line of work from the column's left edge (no face column).
        let work = vcx.debug_bounds("work-row-3").expect("the agent's working line");
        assert!(f32::from(work.left()) - f32::from(column.left()) <= 1.0, "no face column beside the reply: {work:?} in {column:?}");
        // Contract change (a working run stands open, as in T3 Code, and closes as soon as it is done; was DECISIONS'
        // "'Worked for Xs' collapsed" for a run still working too):
        // the run that works stands open on its steps. The working line above is the control. Contract change (Dec 2
        // review: a group that stood open while its step ran shut between steps, so the rows under it jumped): its
        // group opens only on a press, the running edit shimmering on the closed group's row.
        assert!(vcx.debug_bounds("step-group-3-0").is_some(), "a coding thread's live run stands open on its group row");
        assert!(vcx.debug_bounds("step-glyph-Editing src/signup/SignupForm.tsx").is_none(), "the group stays closed while its edit runs");
        // The message that waits is a ghost bubble over the chat box (as in T3 Code), and the thread has no
        // goal bar.
        let queued = vcx.debug_bounds("ghost-0").expect("the queued message's ghost");
        assert!(vcx.debug_bounds("queue-chip").is_none(), "no Queued chip");
        assert!(vcx.debug_bounds("tray-row").is_none(), "no goal bar");
        // The model is the quiet words inside the box, and nothing stands under it; where the thread
        // runs is Details' Workspace.
        let boxed = vcx.debug_bounds(format!("composer-{SAMPLE_THREAD}-box").leak()).expect("the chat box");
        let model = vcx.debug_bounds(format!("composer-{SAMPLE_THREAD}-model").leak()).expect("the model in the box");
        assert!(model.top() >= boxed.top() && model.bottom() <= boxed.bottom(), "the model is in the box: {model:?} in {boxed:?}");
        assert!(vcx.debug_bounds("thread-strip").is_none() && vcx.debug_bounds("strip-folder").is_none(), "nothing under the box");
        assert!(queued.bottom() <= boxed.top() + gpui::px(1.), "the queue sits on the chat box: {queued:?} over {boxed:?}");
        let window_h = f32::from(vcx.update(|w, _| w.viewport_size().height));
        let foot = window_h - f32::from(boxed.bottom());
        assert!((foot - crate::chat::view::COMPOSER_FOOT).abs() <= 0.5, "the box stands {foot} over the window's bottom, its one foot");
        let code = include_str!("chat.rs").split("mod turns_tests").next().unwrap();
        assert!(!code.contains("Reply in this thread"), "one composer: the thread has no reply box of its own");
    }

    /// What is reviewed must be what runs: the Lead thread beside the browser (212) was a
    /// hand-drawn column on the sample (a bubble, three rows and a pill placed by measured positions), while a
    /// person's was the chat lane's direct thread. The sample is that same view now: the person's bubble on the right
    /// of the one chat column, Lead's running work open under it, and the lane's own chat box.
    #[gpui::test]
    fn the_lead_thread_beside_the_browser_is_the_chat_view(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        crate::chat::stage(crate::chat::Moment::Browser212);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene_route("dm/browser"), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        for _ in 0..3 {
            vcx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let column = vcx.debug_bounds("composer-column").expect("the chat lane's chat box");
        let mine = vcx.debug_bounds("bubble-0").expect("the person's ask is a bubble");
        assert!((f32::from(mine.right()) - f32::from(column.right())).abs() <= 1.0 && mine.left() >= column.left(), "on the column's right edge: {mine:?} in {column:?}");
        for step in ["Opened staging.example.com", "Read the signup form", "Clicking Join"] {
            let s = vcx.debug_bounds(format!("step-glyph-{step}").leak()).unwrap_or_else(|| panic!("{step} is one of Lead's open steps"));
            assert!(s.top() >= mine.bottom() && s.bottom() <= column.top(), "{step} sits between the ask and the chat box: {s:?}");
        }
        let pane = vcx.debug_bounds("dm-browser-pane").expect("the browser");
        assert!(pane.left() >= column.right(), "the browser is beside the chat, never over it: {pane:?} {column:?}");
        // Lead's top bar stays: its pill (which opens Details) centred over the chat column,
        // clear of the browser that reaches up into the header row.
        let pill = vcx.debug_bounds("dm-title").expect("Lead's title pill is in the header");
        let chat = vcx.debug_bounds("pane-chat").expect("the chat column");
        assert!(pill.right() <= pane.left(), "clear of the browser: {pill:?} {pane:?}");
        let off = f32::from(pill.center().x) - f32::from(chat.center().x);
        assert!(off.abs() <= 1.0, "centred over the chat column, {off} off: {pill:?} {chat:?}");
        let code = include_str!("chat.rs").split("mod turns_tests").next().unwrap();
        assert!(!code.contains("fn "), "nothing in this file draws a chat by hand");
    }
}
