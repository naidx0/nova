//! Pages behind each route. Each returns its header title, the header's right slot and the body.

pub mod activity;
pub mod automations;
pub(crate) mod chat;
pub mod customize;
mod empty;
pub mod factory;
pub mod foundations;
pub mod home;
pub mod memory;
pub mod modal;
pub mod settings;
pub mod surfaces;
mod tokens;

use gpui::{AnyElement, App, Window};
use nova_kit::motion::Stage;
use nova_shell::{HeaderTitle, Route};

use crate::SceneFlags;

pub struct Page {
    pub title: HeaderTitle,
    pub right: Option<AnyElement>,
    pub body: AnyElement,
}

thread_local! {
    /// The live stages handed over while a page builds for an owner that draws them (see [`live_page`]).
    static LIVE: std::cell::RefCell<Option<Vec<Stage>>> = const { std::cell::RefCell::new(None) };
}

/// Builds the route's page as [`page`] does, and returns with it the live stages of its loop views (a working
/// thread's loops, its shimmer and spinners): the caller draws their layer outside the page, so it can keep the
/// page as drawn while those loops redraw on their own (Nova's cached page column, T6).
pub fn live_page(route: &Route, flags: SceneFlags, window: &mut Window, cx: &mut App) -> (Page, Vec<Stage>) {
    let outer = LIVE.with(|l| l.replace(Some(Vec::new())));
    let page = page(route, flags, window, cx);
    let stages = LIVE.with(|l| std::mem::replace(&mut *l.borrow_mut(), outer)).unwrap_or_default();
    (page, stages)
}

/// Hands `stage` to the owner building this page with [`live_page`]. False when none is (a page drawn on its own):
/// the caller then draws the stage's layer in place.
pub fn live(stage: &Stage) -> bool {
    LIVE.with(|l| match l.borrow_mut().as_mut() {
        Some(list) => {
            list.push(stage.live());
            true
        }
        None => false,
    })
}

pub fn page(route: &Route, flags: SceneFlags, window: &mut Window, cx: &mut App) -> Page {
    match route {
        Route::NewThread => chat::new_thread(window, cx),
        Route::Channel(name) => chat::channel(name, flags, window, cx),
        Route::Dm(name) => chat::dm(name, window, cx),
        Route::Search(query) => crate::chat::search_page(query, window, cx),
        Route::Home => home::page(window, cx),
        // docs/sidebar-clean-plan.md slice 4: `Route::moved` opens Activity as Home; drawn as Home here too for a caller
        // that skips the move. The Routines page has no sidebar row: Settings, Routines opens it.
        Route::Activity => home::page(window, cx),
        Route::Automations => automations::page("", window, cx),
        Route::Automation(path) => automations::page(path, window, cx),
        Route::Factory => factory::page(window, cx),
        Route::Settings => settings::home(window, cx),
        Route::SettingsPage(slug) => settings::page(slug, window, cx),
        Route::Page(slug) if slug.as_ref() == nova_shell::sidebar::MEMORY => memory::page(window, cx),
        Route::Page(slug) => settings::full_page(slug, window, cx),
        Route::Tokens => tokens::page(window, cx),
        Route::Foundation(id) => foundations::page(id, window, cx),
        Route::Thread(..) | Route::Surface(..) => surfaces::page(route, window, cx)
            .unwrap_or_else(|| empty::page("Not found", "search", "Nothing here", None, cx)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Voice notes have no back end in the app yet (the mic only posted a "Voice note" line). Rewritten Nov 27 2026
    /// (Max: what is reviewed is what runs): no box draws a mic, the scenes' samples included; was
    /// the_composer_mic_is_scenes_only.
    #[gpui::test]
    fn no_composer_draws_a_mic(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Channel("site-launch".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("composer-site-launch-send-slot").is_some(), "control: the sample thread's box is drawn");
        assert!(vcx.debug_bounds("composer-site-launch-mic").is_none(), "the sample thread draws no mic");

        let booted = nova_data::testing::boot_temp("pages-voice");
        let id = vcx.update(|_, cx| {
            nova_data::install(booted, cx);
            nova_data::api(cx).unwrap().store.lock().unwrap().create_thread("Plain thread", "claude", None).unwrap()
        });
        vcx.update(|_, cx| {
            nova.update(cx, |n, cx| {
                n.route = Route::Channel(format!("t{id}").into());
                cx.notify();
            });
        });
        vcx.run_until_parked();
        let mic = format!("composer-t{id}-mic");
        assert!(vcx.debug_bounds(Box::leak(mic.into_boxed_str())).is_none(), "no mic on the person's data");
    }
}
