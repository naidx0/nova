//! Only the submitted scene containing the edit can stop its clock. An older
//! frame may still be on the courier or waiting for another canvas.

use std::cell::Cell;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use stencil_gfx::gpu::d3d11::Drawable;
use stencil_ui::{Document, NodeId};
use stencil_window::tap::{self, Tapped};

struct Main;
static WINDOW: OnceLock<isize> = OnceLock::new();

#[derive(Clone, Copy)]
struct Field {
    node: NodeId,
    revision: u64,
    paint: u64,
    edit: u64,
}

thread_local! {
    static KEY: Cell<Option<u8>> = const { Cell::new(None) };
    static FIELD: Cell<Option<Field>> = const { Cell::new(None) };
}

pub struct Edit {
    pub at: Instant,
    pub count: u32,
    pub position: usize,
    id: u64,
}

#[derive(Default)]
struct Edits {
    last: u64,
    waiting: Option<Edit>,
}

static EDITS: Mutex<Edits> = Mutex::new(Edits { last: 0, waiting: None });

impl Edits {
    fn add(&mut self, at: Instant, position: usize) -> u64 {
        self.last += 1;
        let mut edit = self.waiting.take().unwrap_or(Edit { at, count: 0, position, id: self.last });
        edit.id = self.last;
        edit.position = position;
        edit.count += 1;
        self.waiting = Some(edit);
        self.last
    }

    fn take(&mut self, main: bool, status: i32, tag: u64, now: Instant) -> Option<Edit> {
        self.waiting.take_if(|it| main && status == 0 && it.id == tag && it.at <= now)
    }
}

pub fn attach(doc: &mut Document, hwnd: isize) {
    if std::env::var_os("NOVA_FRAMES").is_none() || WINDOW.set(hwnd).is_err() {
        return;
    }
    doc.set_state(doc.root(), Main);
    tap::install(Some(Box::new(|tap| {
        KEY.set(match tap.what {
            Tapped::Event { event: stencil_window::Event::Text(text), injected: false }
                if text.len() == 1 && text.is_ascii() =>
            {
                Some(text.as_bytes()[0])
            }
            _ => None,
        });
    })));
}

/// Only the composing field of the main window, after a real single-byte text event.
/// Harness commands set up the sessions and clear the box without arming the clock.
pub fn input(doc: &Document, node: NodeId) {
    let Some(key) = KEY.take() else { return };
    let value = doc.input_value(node);
    if doc.state::<Main>(doc.root()).is_none() || doc.focused() != Some(node) || value.as_bytes().last() != Some(&key) {
        return;
    }
    let at = Instant::now();
    let Ok(mut edits) = EDITS.lock() else { return };
    let edit = edits.add(at, value.len());
    FIELD.set(Some(Field {
        node,
        revision: doc.field_generations(node).0,
        paint: doc.node(node).paint().generation,
        edit,
    }));
}

pub fn stage(doc: &Document, hwnd: isize) {
    if WINDOW.get() != Some(&hwnd) {
        return;
    }
    Drawable::staged(hwnd, painted(doc));
}

fn painted(doc: &Document) -> u64 {
    let field = FIELD.get().filter(|it| {
        doc.contains(it.node)
            && doc.focused() == Some(it.node)
            && doc.visible(it.node)
            && doc.visible_part(it.node).is_some_and(|[top, bottom]| bottom > top)
            && doc.field_generations(it.node).0 == it.revision
            && doc.node(it.node).paint().generation > it.paint
    });
    field.map_or(0, |it| it.edit)
}

pub fn presented(chain: usize, status: i32, now: Instant) -> (isize, bool, u64, Option<Edit>) {
    let (hwnd, tag) = Drawable::presenting(chain);
    let main = hwnd != 0 && WINDOW.get() == Some(&hwnd);
    let edit = EDITS.lock().ok().and_then(|mut edits| edits.take(main, status, tag, now));
    (hwnd, main, tag, edit)
}

#[test]
fn an_older_or_hidden_draw_does_not_stop_the_clock() {
    let mut edits = Edits::default();
    let now = Instant::now();
    let a = edits.add(now, 1);
    assert_eq!(edits.take(true, 0, a, now).unwrap().position, 1);
    let b = edits.add(now, 2);
    for (main, status, tag) in [(true, 0, a), (true, 0, 0), (false, 0, b), (true, 0x087a0001, b), (true, -1, b)] {
        assert!(edits.take(main, status, tag, now).is_none());
    }
    let shown = edits.take(true, 0, b, now).unwrap();
    assert_eq!((shown.at, shown.count, shown.position), (now, 1, 2));
    assert!(edits.take(true, 0, b, now).is_none());
    let c = edits.add(now, 3);
    let d = edits.add(now, 4);
    assert!(edits.take(true, 0, c, now).is_none());
    assert_eq!(edits.take(true, 0, d, now).unwrap().count, 2);
}

#[test]
fn only_the_painted_revision_of_the_focused_draft_is_timed() {
    use crate::tests::{Screen, drawn, gpu};
    use stencil_ui::InputEvent;
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("the answer", |s| s.says(".answer").contains("Hello"));
    let (gpu, mut renderer) = {
        let gpu = gpu();
        let renderer = stencil_gfx::Renderer::new(&gpu);
        (gpu, renderer)
    };
    let node = s.one(".pane.on .talk .field");
    s.press(".pane.on .talk .field");
    let doc = &mut s.window.ui;
    doc.set_state(doc.root(), Main);
    assert_eq!(doc.focused(), Some(node));
    let _ = drawn(doc, &gpu, &mut renderer);
    assert_eq!(painted(doc), 0);
    KEY.set(Some(b'x'));
    s.does(InputEvent::Text("x".into()));
    assert!(FIELD.get().is_some(), "the composing field heard the key");
    assert_eq!(painted(&s.window.ui), 0, "the previous picture is still on its way");
    s.frame();
    let _ = drawn(&mut s.window.ui, &gpu, &mut renderer);
    assert!(painted(&s.window.ui) > 0);
    // A harness edit without a matching physical key invalidates that picture.
    s.does(InputEvent::Text("y".into()));
    s.frame();
    let _ = drawn(&mut s.window.ui, &gpu, &mut renderer);
    assert_eq!(painted(&s.window.ui), 0);
}
