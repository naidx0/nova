//! Nova's native window: [`state`] holds what it shows as plain data, [`view`] draws it, and a [`Link`] carries news in
//! and wishes out. `--demo` plays a sample story over that link. See `app/DESIGN.md`.
#![cfg_attr(not(feature = "harness"), windows_subsystem = "windows")]

mod demo;
mod news;
mod reveal;
mod rows;
mod shaders;
mod state;
mod view;

use std::{
    sync::mpsc::{Receiver, Sender, channel},
    time::{SystemTime, UNIX_EPOCH},
};

use demo::Demo;
use news::News;
use nova_model::Act;
use state::{Input, State};
use stencil_ui::{Document, color::Rgba};
use stencil_window::{
    Chrome, Doc, GpuOptions, Host, Mode, Rect, Size, Wake, WindowOptions,
    system::{DialogId, DialogResult, FileFilter, OpenDialog},
};
use view::{Do, SETTLE, View};

/// The two ends the window holds: news from the engine, and what the person wants from it.
struct Link {
    events: Receiver<News>,
    acts: Sender<Act>,
}

struct App {
    ui: Document,
    view: View,
    link: Option<Link>,
    /// The sample story and the other two ends of its link.
    demo: Option<(Demo, Sender<News>, Receiver<Act>)>,
    /// How many turns and messages were moving when the last rest was set.
    moving: usize,
    /// The file dialog that is open and the pane it answers.
    dialog: Option<(DialogId, u64)>,
    /// No graph is drawn again before this.
    next_pace: f64,
}

/// A new effort is named this long beside its bars.
const NAMED: f64 = 900.0;
/// The live graph changes at most five times a second.
const PACE: f64 = 200.0;

fn options() -> WindowOptions {
    WindowOptions {
        title: "Nova".into(),
        size: Size::new(1280.0, 800.0),
        min_size: Size::new(420.0, 480.0),
        background: Rgba::BLACK,
        chrome: Chrome::Client,
        titlebar_height: 40.0,
        ..WindowOptions::default()
    }
}

fn gpu_options() -> GpuOptions {
    shaders::prepare();
    GpuOptions::default()
}

#[cfg_attr(
    feature = "harness",
    stencil_window::app(name = "nova", id = "app.trysequence.nova", display_name = "Nova", window = options, gpu_options = gpu_options, harness)
)]
#[cfg_attr(
    not(feature = "harness"),
    stencil_window::app(name = "nova", id = "app.trysequence.nova", display_name = "Nova", window = options, gpu_options = gpu_options)
)]
fn boot(args: &[String], _mode: Mode) -> Result<App, String> {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let mut ui = Document::new();
    for (name, bytes, weights) in [
        ("H", &include_bytes!("../fonts/HankenGrotesk.ttf")[..], (100.0, 900.0)),
        ("M", &include_bytes!("../fonts/SplineMono.ttf")[..], (300.0, 700.0)),
    ] {
        ui.fonts.add_face_data(name, bytes, weights, false).map_err(|e| e.to_string())?;
    }
    let epoch_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as i64);
    let view = View::new(&mut ui, State::default(), epoch_ms);
    let mut app = App { ui, view, link: None, demo: None, moving: 0, dialog: None, next_pace: 0.0 };
    // `--long` is one quiet chat of 2,000 blocks, for measuring.
    if has("--demo") || has("--long") {
        let long = has("--long").then_some(2000);
        let (events, news) = channel();
        let (wishes, acts) = channel();
        app.link = Some(Link { events: news, acts: wishes });
        app.demo = Some((Demo::new(has("--fast"), long, epoch_ms), events, acts));
        app.hear(0.0);
        app.view.shared.inbox.borrow_mut().extend(Demo::opening(has("--wide")));
    }
    Ok(app)
}

impl App {
    /// Takes the news that came.
    fn hear(&mut self, now: f64) -> bool {
        if let Some((demo, events, acts)) = &mut self.demo {
            acts.try_iter().for_each(|act| demo.act(now, act));
            for event in demo.due(now) {
                _ = events.send(event);
            }
        }
        let Some(link) = &self.link else { return false };
        let mut any = false;
        for event in link.events.try_iter() {
            any = true;
            let mut state = self.view.shared.state.borrow_mut();
            if let News::Event(event) = &event {
                self.view.shared.reveals.borrow_mut().hear(&state, event);
            }
            for act in state.apply(event) {
                _ = link.acts.send(act);
            }
        }
        any
    }

    /// Does what the person asked for.
    fn answer(&mut self) -> bool {
        let inputs = std::mem::take(&mut *self.view.shared.inbox.borrow_mut());
        for input in &inputs {
            for act in self.view.shared.state.borrow_mut().on(input.clone()) {
                if matches!(act, Act::Send { .. } | Act::Answer { .. }) {
                    self.view.to_end();
                }
                if let Some(link) = &self.link {
                    _ = link.acts.send(act);
                }
            }
        }
        if inputs.iter().any(|i| matches!(i, Input::Effort { .. })) {
            let to = self.view.shared.clone();
            self.ui.debounce(self.view.root(), NAMED, move |_| to.inbox.borrow_mut().push(Input::Named));
        }
        !inputs.is_empty()
    }
}

impl Doc for App {
    fn ui(&mut self) -> &mut Document {
        &mut self.ui
    }

    /// News from another thread has to wake the window; the story runs on the window's own clock.
    fn waker(&mut self, wake: Wake) {
        if self.demo.is_some() {
            return;
        }
        if let Some(link) = &mut self.link {
            let (pass, events) = channel();
            let from = std::mem::replace(&mut link.events, events);
            std::thread::spawn(move || {
                for event in from {
                    if pass.send(event).is_err() {
                        return;
                    }
                    wake.wake();
                }
            });
        }
    }

    fn tick(&mut self, _now_ms: f64) -> bool {
        let now = self.ui.now;
        let width = self.ui.viewport.w;
        self.view.shared.inbox.borrow_mut().push(Input::Width(width));
        // What the person does can bring news at once, and only a story could go on for ever.
        for _ in 0..4 {
            let did = self.answer();
            if !self.hear(now) && !did {
                break;
            }
        }
        if let Some(next) = self.demo.as_ref().and_then(|d| d.0.next()) {
            self.ui.wake_at(next.max(now + 1.0));
        }
        let shared = &self.view.shared;
        let still = self.ui.preferences().reduce_motion;
        let words = {
            let mut state = shared.state.borrow_mut();
            let words = shared.reveals.borrow_mut().step(&state, now, still);
            state.dirty.panes |= words;
            words
        };
        // The clock above a chat box counts seconds, while there is one to see.
        if let Some(next) = self.view.next_second(now) {
            self.ui.wake_at(next);
        }
        self.view.draw(&mut self.ui);
        if shared.state.borrow().dirty.pace {
            if now >= self.next_pace {
                self.view.draw_pace(&mut self.ui);
                self.next_pace = now + PACE;
            } else {
                self.ui.wake_at(self.next_pace);
            }
        }
        let moving = shared.state.borrow().moving.len();
        if moving > self.moving {
            let to = shared.clone();
            self.ui.debounce(self.view.root(), SETTLE, move |_| to.inbox.borrow_mut().push(Input::Rest));
        }
        self.moving = moving;
        words
    }

    fn fit(&mut self, _now_ms: f64) -> bool {
        self.view.follow(&mut self.ui);
        false
    }

    fn sync(&mut self, host: &mut Host) {
        host.set_maximize_rect(
            self.view
                .maximize_button(&mut self.ui)
                .map(|r| Rect::new(f64::from(r.x), f64::from(r.y), f64::from(r.w), f64::from(r.h))),
        );
        for wish in self.view.shared.wishes.take() {
            match wish {
                Do::Minimize => host.minimize(),
                Do::Maximize => host.toggle_maximized(),
                Do::Close => host.close(),
                Do::Open(page) => {
                    if host.open_url(&page).is_err() {
                        let mut state = self.view.shared.state.borrow_mut();
                        state.failed = Some("That page did not open.".into());
                        state.dirty.float = true;
                    }
                }
            }
        }
        let attach = self.view.shared.state.borrow_mut().attach.take();
        if let Some((pane, pictures)) = attach {
            let types = ["png", "jpg", "jpeg", "gif", "webp"].map(String::from).into();
            let picture = FileFilter { name: "Pictures".into(), extensions: types };
            let filters = if pictures { vec![picture] } else { Vec::new() };
            self.dialog = Some((host.open_dialog(&OpenDialog { filters, ..OpenDialog::default() }), pane));
        }
    }

    fn host_event(&mut self, _host: &mut Host, event: &stencil_window::Event) -> bool {
        let stencil_window::Event::Dialog { id, result: DialogResult::Open { files, .. } } = event else {
            return false;
        };
        let Some((_, pane)) = self.dialog.take_if(|d| d.0 == *id) else { return false };
        if let Some(file) = files.first() {
            let text = format!("@{} ", file.display());
            self.view.shared.inbox.borrow_mut().push(Input::Add { pane, text });
            self.view.focus(&mut self.ui, pane);
            self.ui.wake_at(self.ui.now);
        }
        true
    }

    fn window_focus(&mut self, focused: bool) {
        if !focused {
            self.view.shared.inbox.borrow_mut().push(Input::Release);
        }
    }
}
