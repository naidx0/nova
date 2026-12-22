//! Nova's native window: [`state`] holds what it shows as plain data, [`view`] draws it, and a [`Link`] carries news in
//! and wishes out. `--demo` plays a sample story over that link. See `app/DESIGN.md`.
#![cfg_attr(not(feature = "harness"), windows_subsystem = "windows")]

mod demo;
mod pace;
mod place;
mod reveal;
mod rows;
mod shaders;
mod state;
#[cfg(test)]
mod tests;
mod view;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use demo::Demo;
use nova_model::{Act, Event};
use state::{BEAT, Input, State};
use stencil_ui::{Document, anim::FramePolicy, color::Rgba};
use stencil_window::{
    Chrome, Clipboard, Doc, GpuOptions, Host, Mode, Size, Wake, WindowOptions, read_clipboard,
    system::{DialogId, DialogResult, FileFilter, OpenDialog},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use view::{Do, SETTLE, Said, View};

/// The two ends the window holds: news from the engine, and what the person wants from it.
struct Link {
    events: UnboundedReceiver<Event>,
    acts: UnboundedSender<Act>,
}

struct App {
    ui: Document,
    view: View,
    link: Option<Link>,
    /// The sample story and the other two ends of its link.
    demo: Option<(Demo, UnboundedSender<Event>, UnboundedReceiver<Act>)>,
    /// How many turns and messages were moving when the last rest was set.
    moving: usize,
    /// The file dialog that is open and the pane it answers.
    dialog: Option<(DialogId, u64)>,
    /// When the live graphs move next.
    next_beat: f64,
    /// The window has the keyboard.
    focused: bool,
    sight: pace::Sight,
    /// The next beat is asked for already, so news of words alone need not wake the window.
    awake: Arc<AtomicBool>,
}

/// A new effort is named this long beside its bars.
const NAMED: f64 = 900.0;

fn options() -> WindowOptions {
    WindowOptions {
        title: "Nova".into(),
        size: Size::new(1280.0, 800.0),
        min_size: Size::new(640.0, 480.0),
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
fn boot(args: &[String], mode: Mode) -> Result<App, String> {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let mut ui = Document::new();
    for (name, bytes, weights) in [
        ("H", &include_bytes!("../fonts/HankenGrotesk.ttf")[..], (100.0, 900.0)),
        ("M", &include_bytes!("../fonts/SplineMono.ttf")[..], (300.0, 700.0)),
    ] {
        ui.fonts.add_face_data(name, bytes, weights, false).map_err(|e| e.to_string())?;
    }
    let epoch_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as i64);
    ui.set_frame_policy(FramePolicy { beat: Some(pace::policy()), ..ui.frame_policy() });
    let view = View::new(&mut ui, State::default(), epoch_ms);
    let mut app = App {
        ui,
        view,
        link: None,
        demo: None,
        moving: 0,
        dialog: None,
        next_beat: 0.0,
        focused: true,
        sight: pace::Sight::default(),
        awake: Arc::default(),
    };
    // `--long` is one quiet chat of 2,000 blocks, for measuring.
    if has("--demo") || has("--long") {
        let long = has("--long").then_some(2000);
        let (events, news) = unbounded_channel();
        let (wishes, acts) = unbounded_channel();
        app.link = Some(Link { events: news, acts: wishes });
        app.demo = Some((Demo::new(has("--fast"), long, epoch_ms), events, acts));
        app.hear(0.0);
        app.view.shared.inbox.borrow_mut().extend(Demo::opening(has("--wide")));
    } else if mode == Mode::Window {
        // A picture or a test never starts the person's engine.
        let (events, acts) = nova_link::open(place::engine());
        app.link = Some(Link { events, acts });
    }
    Ok(app)
}

impl App {
    /// Takes the news that came.
    fn hear(&mut self, now: f64) -> bool {
        if let Some((demo, events, acts)) = &mut self.demo {
            while let Ok(act) = acts.try_recv() {
                demo.act(now, act);
            }
            for event in demo.due(now) {
                _ = events.send(event);
            }
        }
        let Some(link) = &mut self.link else { return false };
        let mut any = false;
        while let Ok(event) = link.events.try_recv() {
            any = true;
            if let Event::Term { id, bytes } = &event {
                if let Some(text) = self.view.shared.shells.hear(id, bytes) {
                    self.view.shared.wishes.borrow_mut().push(Do::Copy(text));
                }
                continue;
            }
            let mut state = self.view.shared.state.borrow_mut();
            self.view.shared.reveals.borrow_mut().hear(&state, &event);
            for act in state.apply(event) {
                _ = link.acts.send(act);
            }
        }
        any
    }

    /// Passes on what the shells have to say.
    fn speak(&mut self) {
        for (id, said) in self.view.shared.shells.said() {
            let acts = match said {
                Said::Typed(bytes) => vec![Act::TermWrite { id, bytes }],
                Said::Size(cols, rows) => self.view.shared.state.borrow_mut().on(Input::ShellSize { id, cols, rows }),
            };
            for act in acts {
                if let Some(link) = &self.link {
                    _ = link.acts.send(act);
                }
            }
        }
    }

    /// Does what the person asked for.
    fn answer(&mut self) -> bool {
        let inputs = std::mem::take(&mut *self.view.shared.inbox.borrow_mut());
        for input in &inputs {
            for act in self.view.shared.state.borrow_mut().on(input.clone()) {
                if let Act::Send { session, .. } | Act::Answer { session, .. } = &act {
                    self.view.to_end(session);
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
            let (pass, events) = unbounded_channel();
            let mut from = std::mem::replace(&mut link.events, events);
            let awake = Arc::clone(&self.awake);
            std::thread::spawn(move || {
                while let Some(event) = from.blocking_recv() {
                    let waits = matches!(event, Event::Text { .. } | Event::Pace { .. } | Event::Usage { .. });
                    if pass.send(event).is_err() {
                        return;
                    }
                    if !waits || !awake.load(Ordering::Relaxed) {
                        wake.wake();
                    }
                }
            });
        }
    }

    /// Minimised, a window gets no frames, but a shell waits for its answers all the same.
    fn refresh(&mut self) {
        self.hear(self.ui.now);
        self.speak();
    }

    fn tick(&mut self, _now_ms: f64) -> bool {
        let now = self.ui.now;
        self.view.shared.state.borrow_mut().now_ms = self.view.shared.epoch_ms + now as i64;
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
            self.ui.wake_at(pace::word(next.max(now + 1.0) - 1.0));
        }
        let works = self.view.shared.state.borrow().works();
        self.awake.store(works, Ordering::Relaxed);
        if let Some(again) = self.sight.look(now, works, pace::covered) {
            self.ui.wake_at(again);
        }
        if self.sight.hidden {
            // What changes is remembered, and drawn once somebody can see it.
            self.ui.set_occluded(true);
            self.speak();
            return false;
        }
        if works {
            self.ui.wake_at(pace::beat(now + 2.0));
        }
        let shared = &self.view.shared;
        let still = self.ui.preferences().reduce_motion;
        let words = {
            let mut state = shared.state.borrow_mut();
            let words = shared.reveals.borrow_mut().step(&state, now, still);
            state.dirty.panes |= words;
            words
        };
        if words {
            self.ui.wake_at(pace::word(now));
        }
        // The clock above a chat box counts seconds, while there is one to see.
        if let Some(wait) = self.view.next_second() {
            self.ui.wake_at(pace::beat(now + wait));
        }
        if now >= self.next_beat && shared.state.borrow_mut().beat() {
            self.next_beat = pace::beat(now + BEAT - 2.0);
            self.view.draw_pace(&mut self.ui);
        }
        if self.next_beat > now {
            self.ui.wake_at(self.next_beat);
        }
        self.view.draw(&mut self.ui);
        shared.shells.keep(&shared.state.borrow());
        let glides = shared.shells.step(&mut self.ui, self.focused);
        let moving = shared.state.borrow().moving.len();
        if moving > self.moving {
            let to = shared.clone();
            self.ui.debounce(self.view.root(), SETTLE, move |_| to.inbox.borrow_mut().push(Input::Rest));
        }
        self.moving = moving;
        self.speak();
        glides
    }

    fn fit(&mut self, _now_ms: f64) -> bool {
        self.view.follow(&mut self.ui);
        self.view.shared.shells.fit(&mut self.ui);
        self.speak();
        false
    }

    fn sync(&mut self, host: &mut Host) {
        #[cfg(windows)]
        host.set_maximize_rect(self.view.maximize_button(&mut self.ui));
        for wish in self.view.shared.wishes.take() {
            match wish {
                Do::Minimize => host.minimize(),
                Do::Maximize => host.toggle_maximized(),
                Do::Close => host.close(),
                Do::Copy(text) => host.set_clipboard_text(&text),
                Do::Paste(id) => {
                    let to = self.view.shared.clone();
                    let land = move |doc: &mut Document, text: Option<String>| {
                        to.shells.paste(doc, &id, &text.unwrap_or_default());
                    };
                    match host.detach() {
                        // Another program may take its time to hand it over.
                        Some(clipboard) => {
                            read_clipboard(&mut self.ui, self.view.root(), clipboard, |c| c.text(), land);
                        }
                        None => land(&mut self.ui, host.text()),
                    }
                }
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
        self.focused = focused;
        if !focused {
            self.view.shared.inbox.borrow_mut().push(Input::Release);
        }
    }
}
