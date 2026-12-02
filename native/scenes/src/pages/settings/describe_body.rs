//! Describe your own Pilot (docs/pilot-states-plan.md slice 6b): the Mark card's Describe opens a line for a few words;
//! Make it asks the person's own Pilot for a body definition (`Api::pilot_body_describe`, open-bot-avatar's design
//! prompt), checks it with `body::validate` and, when that refuses it, asks once more with the errors. What comes back
//! is previewed in four states, and Wear puts it on the Pilot the way Import does, so it saves and comes back like any
//! pasted definition.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, Global, InteractiveElement, ParentElement, SharedString, Styled, Window};
use nova_kit::controls::{shimmer_text, AreaStyle, Button};
use nova_kit::marks::body;
use nova_kit::overlays::{self, Toast};
use nova_kit::typeface::Role;
use nova_kit::units::{sp_4, sp_8};
use nova_kit::{u, ActiveTheme};

use super::state::{ui, update};
use super::ui::meta;

/// The editing key the Mark card opens the line under.
pub const EDITING: &str = "body-describe";
pub const WAITING: &str = "Your Pilot is drawing it";
pub const NO_PILOT: &str = "No Pilot is connected here.";

/// What was asked and what came back: `made` is `None` while the Pilot draws, then a checked definition or the line
/// to show. `ask` counts the asks, so an answer to one the person has moved on from is dropped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asked {
    pub words: String,
    pub made: Option<Result<String, String>>,
    pub ask: u32,
}

type Job = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;
type Maker = Arc<dyn Fn(String, Option<(String, Vec<String>)>) -> Job + Send + Sync>;

/// Stands in for the Pilot (tests and the screenshot stage): called with the words and, on the second ask, the
/// definition that failed and the validator's errors.
pub struct DescribeHook(pub Maker);

impl Global for DescribeHook {}

fn maker(cx: &App) -> Maker {
    if let Some(h) = cx.try_global::<DescribeHook>() {
        return h.0.clone();
    }
    match nova_data::api(cx) {
        Some(api) => Arc::new(move |words, repair| {
            let api = api.clone();
            Box::pin(async move { api.pilot_body_describe(words, repair).await.map_err(|e| e.message) })
        }),
        None => Arc::new(|_, _| Box::pin(async { Err(NO_PILOT.to_string()) })),
    }
}

/// One ask as the Pilot answers it: the definition when the validator takes it; else one more ask with its errors, and
/// that answer when the validator takes it; else the line to show.
pub async fn made(make: Maker, words: String) -> Result<String, String> {
    let first = make(words.clone(), None).await?;
    let errors = match body::validate(&first) {
        Ok(_) => return Ok(first),
        Err(e) => e,
    };
    let fixed = make(words, Some((first, errors))).await?;
    body::validate(&fixed).map(|_| fixed).map_err(|e| format!("Your Pilot's drawing did not hold together ({}). Try other words.", e.join("; ")))
}

/// Asks for a body from `words`; the line shows the Pilot drawing at once and fills when the answer arrives.
pub fn ask(words: String, window: &mut Window, cx: &mut App) {
    let make = maker(cx);
    let mut n = 0;
    update(window, cx, |s| {
        n = s.described.ask + 1;
        s.described = Asked { words: words.clone(), made: None, ask: n };
    });
    let (tx, rx) = nova_data::async_channel::bounded(1);
    nova_data::seq_shell::rt::spawn(async move {
        let _ = tx.send(made(make, words).await).await;
    });
    cx.spawn(async move |cx| {
        if let Ok(r) = rx.recv().await {
            cx.update(|cx| {
                if cx.has_global::<super::state::Ui>() {
                    let s = cx.global_mut::<super::state::Ui>();
                    if s.described.ask == n && s.editing == Some(EDITING) {
                        s.described.made = Some(r);
                    }
                }
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

/// The Describe row in the Mark card: the words and Make it; under them the Pilot drawing, then what it drew in four
/// states with Wear, or why it could not.
pub fn row(slug: &SharedString, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let area = super::pilots::editor(format!("body-describe-{slug}"), "", AreaStyle::line(14., 20.), window, cx);
    let asked = ui(cx).described.clone();
    let drawing = !asked.words.is_empty() && asked.made.is_none();
    let words = area.clone();
    let make = Button::primary("body-describe-make", "Make it")
        .on_click(move |_, w, cx| {
            let text = words.read(cx).text().trim().to_string();
            if text.is_empty() {
                overlays::toast(Toast::error("Describe the Pilot first."), cx);
            } else {
                ask(text, w, cx);
            }
        })
        .when(drawing, |b| b.disabled());
    let cancel = Button::secondary("body-describe-cancel", "Cancel").on_click(|_, w, cx| {
        update(w, cx, |s| {
            s.editing = None;
            s.described = Asked { ask: s.described.ask, ..Asked::default() };
        })
    });
    let line = div()
        .flex()
        .items_center()
        .gap(u(8.))
        .child(meta("Describe it in a few words", cx))
        .child(div().flex_1().debug_selector(|| "body-describe-field".into()).child(area))
        .child(div().debug_selector(|| "body-describe-cancel".into()).child(cancel))
        .child(div().debug_selector(|| "body-describe-make".into()).child(make));
    let under: Option<Div> = match &asked.made {
        None if drawing => Some(div().debug_selector(|| "body-describe-wait".into()).child(shimmer_text(WAITING, Role::BODY, t.text2, t.text1, true, window, cx))),
        None => None,
        Some(Err(e)) => Some(div().debug_selector(|| "body-describe-error".into()).child(meta(e.clone(), cx))),
        Some(Ok(def)) => body::validate(def).ok().map(|b| {
            let (slug, def) = (slug.clone(), def.clone());
            let wear = Button::primary("body-describe-wear", "Wear").on_click(move |_, w, cx| {
                let mut res = Ok(());
                update(w, cx, |st| {
                    res = st.import_body(&slug, &def);
                    if res.is_ok() {
                        st.editing = None;
                        st.described = Asked { ask: st.described.ask, ..Asked::default() };
                    }
                });
                if let Err(e) = res {
                    overlays::toast(Toast::error(e), cx);
                }
            });
            div()
                .flex()
                .items_end()
                .justify_between()
                .child(super::draw::faces(Arc::new(b), "body-describe-preview", cx))
                .child(div().debug_selector(|| "body-describe-wear".into()).child(wear))
        }),
    };
    div().debug_selector(|| "body-describe-row".into()).flex().flex_col().gap(u(sp_8)).child(line).when_some(under, |d, x| d.child(x)).child(div().h(u(sp_4)))
}

/// What the `i-pilot-describe` stage's Pilot answers: a teapot, side on, its pot round about its middle, the spout and
/// the handle (a loop you can see through) as parts of their own.
pub const SAMPLE: &str = r#"{"version":1,"id":"teapot","name":"Teapot","body":{"path":"M34 36C34 31 41 28 50 28C59 28 66 31 66 36L72 44C76 50 77 58 76 66C75 78 65 86 50 86C35 86 25 78 24 66C23 58 24 50 28 44ZM45 31C45 22 55 22 55 31ZM28 58C20 56 15 49 12 41C11 37 15 35 17 38C20 43 24 47 30 48ZM70 44C84 41 91 49 91 59C91 69 84 77 70 75ZM77 66C83 66 85 63 85 59C85 55 83 52 77 52Z"},"eyes":{"x":50,"y":56,"spacing":16,"scale":1.1}}"#;
pub const SAMPLE_WORDS: &str = "A teapot with a curly spout";

/// The `i-pilot-describe` stage: Scout's mark page with Describe open on the sample words and the Pilot's teapot.
pub fn stage(w: &mut Window, cx: &mut App) {
    super::stage_gallery(w, cx);
    update(w, cx, |s| {
        s.editing = Some(EDITING);
        s.described = Asked { words: SAMPLE_WORDS.into(), made: Some(Ok(SAMPLE.into())), ask: 1 };
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{px, Bounds, Modifiers, Pixels};
    use std::sync::Mutex;

    fn mark_page(cx: &mut gpui::TestAppContext) -> gpui::VisualTestContext {
        use gpui::AppContext as _;
        // The Pilot's answer is sent from the back end's runtime, a real thread that wakes the page.
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let size = gpui::size(px(1404.0), px(1800.0));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(Bounds::new(gpui::point(px(0.), px(0.)), size))), ..Default::default() };
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(nova_shell::Route::SettingsPage("pilots/scout/mark".into()), nova_shell::Chrome::Mac))).unwrap());
        let vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        vcx
    }

    fn bounds(vcx: &mut gpui::VisualTestContext, sel: &'static str) -> Bounds<Pixels> {
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"))
    }

    /// Parks until the ask's answer has landed: it comes back from the back end's runtime, which `run_until_parked`
    /// does not wait for (the scheduler's own 15 s park guard fails an answer that never comes).
    fn answered(vcx: &mut gpui::VisualTestContext) {
        let ex = vcx.foreground_executor().clone();
        ex.block_test(std::future::poll_fn(|_| match vcx.update(|_, cx| ui(cx).described.made.is_some()) {
            true => std::task::Poll::Ready(()),
            false => std::task::Poll::Pending,
        }));
    }

    /// What a scripted Pilot was asked, one entry per ask.
    type AskLog = Arc<Mutex<Vec<(String, Option<(String, Vec<String>)>)>>>;

    /// A Pilot that answers from a script, one answer per ask, and keeps what it was asked.
    fn scripted(answers: Vec<Result<String, String>>) -> (Maker, AskLog) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let left = Arc::new(Mutex::new(answers.into_iter()));
        let log = asked.clone();
        let make: Maker = Arc::new(move |words, repair| {
            log.lock().unwrap().push((words, repair));
            let r = left.lock().unwrap().next().unwrap_or_else(|| Err("asked too often".into()));
            Box::pin(async move { r })
        });
        (make, asked)
    }

    /// Slice 6b's gate: Describe opens the line; Make it shows the Pilot drawing, then its body in four states; a first
    /// answer the validator refuses is sent back once with the errors; Wear puts it on the Pilot and the save carries
    /// it back after reopening.
    #[gpui::test]
    fn words_become_a_body_previewed_then_worn_and_saved(cx: &mut gpui::TestAppContext) {
        let broken = SAMPLE.replace(r#""x":50,"y":56"#, r#""x":95,"y":56"#);
        let (make, asked) = scripted(vec![Ok(broken.clone()), Ok(SAMPLE.into())]);
        cx.update(|cx| cx.set_global(DescribeHook(make)));
        let mut vcx = mark_page(cx);
        let open = bounds(&mut vcx, "body-describe-open");
        vcx.simulate_click(open.center(), Modifiers::none());
        let field = bounds(&mut vcx, "body-describe-field");
        assert!(vcx.debug_bounds("body-describe-wait").is_none() && vcx.debug_bounds("body-describe-preview").is_none(), "nothing asked yet");
        vcx.simulate_click(field.center(), Modifiers::none());
        vcx.simulate_input(SAMPLE_WORDS);
        let mk = bounds(&mut vcx, "body-describe-make");
        // A loaded machine: the Pilot's answer comes back from the back end's runtime after the page has settled.
        let held = nova_data::testing::hold_runtime();
        vcx.simulate_click(mk.center(), Modifiers::none());
        vcx.run_until_parked();
        assert!(bounds(&mut vcx, "body-describe-wait").size.width > px(0.) && vcx.debug_bounds("body-describe-preview").is_none(), "the Pilot draws");
        drop(held);
        answered(&mut vcx);
        for state in ["idle", "thinking", "waiting", "done"] {
            let sel: &'static str = Box::leak(format!("body-describe-preview-{state}").into_boxed_str());
            assert!(bounds(&mut vcx, sel).size.width >= px(super::super::draw::PREVIEW_PX), "the {state} preview");
        }
        let log = asked.lock().unwrap().clone();
        assert_eq!(log.len(), 2, "asked once, then once more to repair");
        assert_eq!((log[0].0.as_str(), log[0].1.is_none()), (SAMPLE_WORDS, true), "the words go as typed");
        let (src, errors) = log[1].1.clone().expect("the second ask carries the refusal");
        assert_eq!(src, broken);
        assert!(!errors.is_empty() && errors == body::validate(&broken).unwrap_err(), "with the validator's own errors: {errors:?}");

        let wear = bounds(&mut vcx, "body-describe-wear");
        vcx.simulate_click(wear.center(), Modifiers::none());
        vcx.run_until_parked();
        let (worn, saved, editing) = vcx.update(|_, cx| {
            let m = ui(cx).mark_of("scout");
            (body::worn(&m).map(|b| b.id.clone()), body::stored(&m), ui(cx).editing)
        });
        assert_eq!((worn.as_deref(), editing), (Some("teapot"), None), "Scout wears the teapot and the line closes");
        assert!(saved.contains("|body={") && saved.contains("teapot"), "the save carries the definition: {saved}");
        let m = vcx.update(|_, cx| ui(cx).mark_of("scout"));
        body::clear(&m);
        let back = body::load(&saved).expect("the save reads back");
        assert_eq!(body::worn(&back).map(|b| b.id.clone()).as_deref(), Some("teapot"), "it survives save and reopen");
        body::clear(&back);
    }

    /// Twice refused, the line says so and nothing is worn; an empty ask is refused before the Pilot is asked; a Pilot
    /// that cannot answer says why.
    #[gpui::test]
    fn a_drawing_that_will_not_hold_says_so_and_wears_nothing(cx: &mut gpui::TestAppContext) {
        let (make, asked) = scripted(vec![Ok("{\"version\":1}".into()), Ok("{}".into()), Err("Connect an agent so your Pilot can draw.".into())]);
        cx.update(|cx| cx.set_global(DescribeHook(make)));
        let mut vcx = mark_page(cx);
        let before = vcx.update(|_, cx| body::stored(&ui(cx).mark_of("scout")));
        let open = bounds(&mut vcx, "body-describe-open");
        vcx.simulate_click(open.center(), Modifiers::none());
        let mk = bounds(&mut vcx, "body-describe-make");
        vcx.simulate_click(mk.center(), Modifiers::none());
        vcx.run_until_parked();
        assert!(asked.lock().unwrap().is_empty(), "no words, no ask");
        let field = bounds(&mut vcx, "body-describe-field");
        vcx.simulate_click(field.center(), Modifiers::none());
        vcx.simulate_input("a cloud");
        let held = nova_data::testing::hold_runtime();
        vcx.simulate_click(mk.center(), Modifiers::none());
        vcx.run_until_parked();
        drop(held);
        answered(&mut vcx);
        assert!(bounds(&mut vcx, "body-describe-error").size.width > px(0.), "the line says it did not hold");
        assert!(vcx.debug_bounds("body-describe-wear").is_none(), "nothing to wear");
        let made = vcx.update(|_, cx| ui(cx).described.made.clone());
        assert!(made.is_some_and(|m| m.is_err_and(|e| e.starts_with("Your Pilot's drawing did not hold together"))));
        vcx.simulate_click(mk.center(), Modifiers::none());
        answered(&mut vcx);
        let made = vcx.update(|_, cx| ui(cx).described.made.clone());
        assert_eq!(made, Some(Err("Connect an agent so your Pilot can draw.".into())), "the Pilot's own refusal shows");
        assert_eq!(vcx.update(|_, cx| body::stored(&ui(cx).mark_of("scout"))), before, "nothing was worn");
        let cancel = bounds(&mut vcx, "body-describe-cancel");
        vcx.simulate_click(cancel.center(), Modifiers::none());
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| ui(cx).editing.is_none() && ui(cx).described.words.is_empty()), "Cancel closes and forgets");
    }

    #[test]
    fn the_stage_teapot_is_a_body_with_a_handle_you_can_see_through() {
        let b = body::validate(SAMPLE).expect("the sample is a body");
        assert_eq!((b.id.as_str(), b.name.as_str()), ("teapot", "Teapot"));
        assert!(!body::inside(&b.polys, 81.0, 59.0) && body::inside(&b.polys, 88.0, 59.0), "the handle's loop is open, its rim solid");
    }
}
