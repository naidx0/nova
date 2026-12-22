//! Shells: what each one printed is kept here for as long as it lives, and a grid draws it while a pane shows it.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
};

use nova_model::Id;
use stencil_term::{
    ClipboardPolicy, ClipboardTarget, Config, Event, Inbox, Screen, StripTrailingSpaces, Terminal, Theme, encode_paste,
};
use stencil_termview::{GridHandle, Options, TermAction, TermPolicy};
use stencil_ui::{Document, EventKind, Key, KeyPress, Modifiers, NodeId, color::Rgb8, text::LineHeight, ui};

use super::{Do, Shared};
use crate::state::{Input, State};

/// Ctrl is a key of shells, and the window has it too.
pub const PC: bool = cfg!(not(target_os = "macos"));
const LINES: usize = 10_000;
const FONT: u16 = 12;
const LINE: f32 = 18.0;
/// A program may put this much on the clipboard, and never read it.
const MOST_COPIED: usize = 1024 * 1024;
/// The first sixteen colours, the same as `--ansi0` to `--ansi15` in nova.css: a program can ask for them.
const COLORS: [u32; 16] = [
    0x2a2a2a, 0xe98f92, 0x7fcf9f, 0xf0c04a, 0x6cb6ff, 0xb7a3ff, 0x56d1bf, 0xc8c8c8, 0x7b7b7b, 0xffa9ac, 0x9be5b8,
    0xffd873, 0x94caff, 0xcdbfff, 0x7ce8d7, 0xffffff,
];

/// What a shell needs the engine to hear.
#[derive(Debug, PartialEq)]
pub enum Said {
    Typed(Vec<u8>),
    Size(u16, u16),
}

/// The way back to the engine. Its pane cannot be asked from here whether a paste wants its marks, so it says so.
struct Wire {
    to: Sender<Said>,
    marks: Arc<AtomicBool>,
}

impl stencil_term::Link for Wire {
    fn write(&mut self, bytes: &[u8]) {
        _ = self.to.send(Said::Typed(bytes.to_vec()));
    }

    fn resize(&mut self, cols: u16, rows: u16, _: u16, _: u16) {
        _ = self.to.send(Said::Size(cols, rows));
    }

    fn paste(&mut self, text: &str, _: Vec<(String, Vec<u8>)>) {
        self.write(&encode_paste(text, self.marks.load(Ordering::Relaxed)));
    }

    fn exit_status(&mut self) -> Option<i32> {
        None
    }

    fn clear(&mut self) {
        self.write(b"\x0c");
    }
}

struct One {
    term: Rc<RefCell<Terminal>>,
    to: Sender<Said>,
    said: Receiver<Said>,
    marks: Arc<AtomicBool>,
    grid: Option<GridHandle>,
    /// It printed something its grid has not drawn.
    fresh: bool,
}

#[derive(Default)]
pub struct Shells {
    list: RefCell<HashMap<Id, One>>,
}

impl One {
    fn new() -> Self {
        let color = |c: u32| Rgb8::new((c >> 16) as u8, (c >> 8) as u8, c as u8);
        let mut theme = Theme {
            foreground: color(0xededed),
            background: Rgb8::BLACK,
            cursor: Some(color(0xededed)),
            cursor_text: Some(Rgb8::BLACK),
            ..Theme::default()
        };
        for (to, from) in theme.palette.iter_mut().zip(COLORS) {
            *to = color(from);
        }
        let clipboard = ClipboardPolicy {
            read_clipboard_ask: false,
            read_primary_ask: false,
            max_write_bytes: MOST_COPIED,
            ..ClipboardPolicy::default()
        };
        let config = Config {
            scrollback_lines: LINES,
            theme,
            clipboard,
            strip_trailing_spaces: StripTrailingSpaces::Smart,
            ..Config::default()
        };
        let (to, said) = channel();
        let marks = Arc::<AtomicBool>::default();
        let link = Wire { to: to.clone(), marks: Arc::clone(&marks) };
        // Any real size differs from this one, so the first fit always tells the engine.
        let term = Terminal::remote(Screen::with_config(2, 1, config), link, &Inbox::default());
        Self { term: Rc::new(RefCell::new(term)), to, said, marks, grid: None, fresh: false }
    }
}

impl Shells {
    /// Takes what a shell printed, and gives it the answers it asked for. Returns what it put on the clipboard.
    pub fn hear(&self, id: &str, bytes: &[u8]) -> Option<String> {
        let mut list = self.list.borrow_mut();
        let one = list.get_mut(id)?;
        let mut term = one.term.borrow_mut();
        let screen = term.screen_mut();
        screen.feed(bytes);
        // Straight to the engine: as typed keys they would scroll back to the end.
        let answers = screen.take_replies();
        if !answers.is_empty() {
            _ = one.to.send(Said::Typed(answers));
        }
        drop(screen.take_read_answers());
        one.marks.store(screen.bracketed_paste(), Ordering::Relaxed);
        term.pump();
        one.fresh = true;
        let copied = term.events().into_iter().filter_map(|event| match event {
            Event::ClipboardWrite { target: ClipboardTarget::Clipboard, data } => {
                data.into_iter().find(|(kind, _)| kind.starts_with("text/plain"))
            }
            _ => None,
        });
        copied.last().map(|(_, text)| String::from_utf8_lossy(&text).into_owned())
    }

    /// Everything the engine has to hear, oldest first.
    pub fn said(&self) -> Vec<(Id, Said)> {
        let list = self.list.borrow();
        list.iter().flat_map(|(id, one)| one.said.try_iter().map(move |said| (id.clone(), said))).collect()
    }

    /// Shells that no pane has any more are forgotten.
    pub fn keep(&self, state: &State) {
        self.list.borrow_mut().retain(|id, _| state.shells.contains_key(id));
    }

    fn shown(&self) -> Vec<(GridHandle, bool)> {
        let mut list = self.list.borrow_mut();
        list.values_mut().filter_map(|one| Some((one.grid?, std::mem::take(&mut one.fresh)))).collect()
    }

    /// One frame of every grid on screen; `true` while one still moves.
    pub fn step(&self, doc: &mut Document, focused: bool) -> bool {
        let mut moves = false;
        for (grid, mut fresh) in self.shown() {
            let more = grid.with(doc, |grid, doc, mut term| {
                if let Some(term) = term.as_deref_mut() {
                    // A program that said "wait with drawing" and never came back is drawn all the same.
                    if term.screen().synchronized() {
                        fresh |= term.pump();
                        doc.wake_at(doc.now + 50.0);
                    }
                    if fresh {
                        grid.draw(doc, term);
                    }
                }
                grid.tick(doc, term, focused)
            });
            moves |= more.unwrap_or(false);
        }
        moves
    }

    /// Gives every shell on screen the rows and columns its pane has room for.
    pub fn fit(&self, doc: &mut Document) {
        let grids: Vec<_> = self.list.borrow().values().filter_map(|one| one.grid).collect();
        for grid in grids {
            grid.with(doc, |grid, doc, term| {
                let Some(term) = term else { return };
                let fit = grid.fit(doc, term);
                if let Some(size) = fit.resize {
                    size.apply(term);
                }
                if fit.draw {
                    grid.draw(doc, term);
                }
            });
        }
    }

    fn grid(&self, id: &str) -> Option<GridHandle> {
        self.list.borrow().get(id)?.grid
    }

    pub fn focus(&self, doc: &mut Document, id: &str) {
        if let Some(grid) = self.grid(id) {
            grid.focus(doc);
        }
    }

    pub fn paste(&self, doc: &mut Document, id: &str, text: &str) {
        if let Some(grid) = self.grid(id) {
            grid.with(doc, |grid, doc, term| {
                if let Some(term) = term {
                    term.paste(text, Vec::new());
                    grid.show_input(doc, term);
                    grid.draw(doc, term);
                }
            });
        }
    }

    #[cfg(test)]
    pub fn text(&self, id: &str) -> String {
        self.list.borrow()[id].term.borrow().screen().scrollback_text()
    }
}

/// Copies what is selected, and lets it go so the same key means its other thing next time.
fn copy(doc: &mut Document, grid: GridHandle) -> bool {
    let copied = grid.with(doc, |grid, doc, term| {
        let Some(term) = term.filter(|t| t.screen().has_selection()) else { return false };
        let copied = grid.copy(doc, Some(term));
        term.screen_mut().clear_selection();
        grid.draw(doc, term);
        copied
    });
    copied.unwrap_or(false)
}

pub fn draw(doc: &mut Document, parent: NodeId, shared: &Rc<Shared>, state: &State, id: &Id) -> NodeId {
    let ended = state.shells.get(id).is_some_and(|s| s.ended);
    ui!(retain doc, parent =>
        <div class="shell">
            {|doc: &mut Document, at| mounted(doc, at, shared, id)}
            if ended {
                <div class="fin" role="status"><span>"This terminal ended."</span>
                    <button class="b" on:click={Input::ShellAgain(id.clone())}>"Open another"</button></div>
            }
        </div>
    )
}

fn mounted(doc: &mut Document, parent: NodeId, shared: &Rc<Shared>, id: &Id) -> NodeId {
    let mut list = shared.shells.list.borrow_mut();
    let one = list.entry(id.clone()).or_insert_with(One::new);
    if let Some(grid) = one.grid.filter(|g| g.get(doc).is_some()) {
        return grid.root();
    }
    let source: Rc<RefCell<Terminal>> = Rc::clone(&one.term);
    let grid = GridHandle::mount(doc, parent, source);
    let root = grid.root();
    one.grid = Some(grid);
    one.fresh = true;
    grid.with_grid(doc, |grid, doc| {
        grid.set_options(doc, Options { line_height: LineHeight::Px(LINE), ..Options::default() });
        grid.set_font(doc, FONT);
    });
    // Off a Mac, Ctrl+V pastes and Ctrl+C copies what is selected, as everywhere else in the window.
    let alone = |mods: Modifiers| PC && mods.primary && !mods.shift && !mods.alt;
    let keeps = move |_: &Document, _: NodeId, press: &KeyPress| {
        alone(press.mods) && press.key.clone().lowercase() == Key::Char('v')
    };
    doc.provide(root, TermPolicy { plain_links: true, keeps: Some(Rc::new(keeps)), ..TermPolicy::default() });
    let (of, name) = (Rc::clone(shared), id.clone());
    doc.on_capture_event(root, EventKind::KeyDown, move |doc, ev| {
        let key = ev.key.clone().map(Key::lowercase);
        let took = if of.state.borrow().shells.get(&name).is_some_and(|s| s.ended) && key == Some(Key::Enter) {
            doc.emit(root, Input::ShellAgain(name.clone()));
            true
        } else {
            alone(ev.mods) && key == Some(Key::Char('c')) && copy(doc, grid)
        };
        if took {
            ev.prevent();
            ev.stop();
        }
    });
    let name = id.clone();
    doc.on_action::<TermAction>(root, move |doc, action| {
        match action {
            TermAction::OpenUrl { url, .. } | TermAction::OpenHyperlink { url, .. }
                if url.starts_with("https://") || url.starts_with("http://") =>
            {
                doc.emit(root, Do::Open(url.clone()));
            }
            TermAction::RequestPaste | TermAction::Menu(_) => {
                if !copy(doc, grid) {
                    doc.emit(root, Do::Paste(name.clone()));
                }
            }
            _ => {}
        }
        true
    });
    root
}
