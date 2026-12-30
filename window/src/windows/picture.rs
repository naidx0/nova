//! A window of another program as it is right now, small, in a place of ours. The system draws it, over everything that we
//! draw, so it goes away while something else lies there. It costs nothing while that window stands still.

use std::cell::Cell;
use std::rc::Rc;

use nova_windows::{LentId, Live, Open, Room, Windows};
use stencil_ui::{Document, NodeId};

/// All of it, and what can be seen of that, in dots of the window.
type Placed = (Room, Room);

pub struct Picture {
    /// None where the system can not.
    live: Option<Live>,
    placed: Cell<Option<Placed>>,
    /// As it was when it was chosen.
    size: (i32, i32),
}

impl Picture {
    pub fn of(open: &Open, window: Option<isize>) -> Rc<Self> {
        let live = window.and_then(|here| Live::new(open.id, here as usize));
        Rc::new(Self { live, placed: Cell::new(None), size: open.size })
    }

    /// The place of one that shows nothing.
    pub fn none() -> Rc<Self> {
        Rc::new(Self { live: None, placed: Cell::new(None), size: (0, 0) })
    }

    /// Width by height. A window that says nothing about itself is as wide as most.
    fn shape(&self) -> f32 {
        let (wide, high) = self.live.as_ref().and_then(Live::size).unwrap_or(self.size);
        if wide > 0 && high > 0 { wide as f32 / high as f32 } else { 1.6 }
    }

    pub fn place(&self, at: Option<Placed>) {
        if self.placed.replace(at) != at {
            self.draw();
        }
    }

    /// As large as fits into this node, and only what can be seen in the one that it scrolls in.
    pub fn fit(&self, doc: &mut Document, node: NodeId, port: NodeId) {
        let (r, port, dots) = (doc.rect(node).raw(), doc.rect(port).raw(), doc.scale);
        if r.w <= 0.0 || r.h <= 0.0 {
            return self.place(None);
        }
        let shape = self.shape();
        let (wide, high) = if r.w / r.h > shape { (r.h * shape, r.h) } else { (r.w, r.w / shape) };
        let whole = [r.x + (r.w - wide) / 2.0, r.y + (r.h - high) / 2.0, wide, high];
        self.place(Some((room(whole, dots), room([port.x, port.y, port.w, port.h], dots))));
    }

    fn draw(&self) {
        match (&self.live, self.placed.get()) {
            (Some(live), Some((whole, seen))) => live.place(whole, seen),
            (Some(live), None) => live.hide(),
            _ => {}
        }
    }
}

/// The place where a lent window is shown, with its dialogs and the pointer of its agent. What of it is looked at, and how
/// close, the library decides.
pub struct Stage {
    windows: Windows,
    id: LentId,
    /// The window that it is shown in.
    window: Option<isize>,
    placed: Cell<Option<Placed>>,
}

impl Stage {
    pub fn new(windows: Windows, id: LentId, window: Option<isize>) -> Self {
        Self { windows, id, window, placed: Cell::new(None) }
    }

    pub fn place(&self, at: Option<Placed>) {
        if self.placed.replace(at) != at
            && let Some(here) = self.window
        {
            self.windows.shows(self.id, here as usize, at);
        }
    }

    /// In all of this node, and only what can be seen in the one that it scrolls in.
    pub fn fit(&self, doc: &mut Document, node: NodeId, port: NodeId) {
        let mut of = |node| {
            let r = doc.rect(node).raw();
            room([r.x, r.y, r.w, r.h], doc.scale)
        };
        self.place(Some((of(node), of(port))));
    }

    #[cfg(test)]
    pub fn placed(&self) -> Option<Placed> {
        self.placed.get()
    }
}

fn room([x, y, w, h]: [f32; 4], dots: f32) -> Room {
    let at = |v: f32| (v * dots).round() as i32;
    Room { left: at(x), top: at(y), right: at(x + w), bottom: at(y + h) }
}
