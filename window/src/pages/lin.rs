//! For tests alone: no page ever stands in the window on Linux, so nothing here does anything.

use std::rc::Rc;

use nova_pages::{PageId, Pages};
use stencil_ui::{Document, NodeId};
use stencil_window::{Backdrop, Extension};

pub fn backdrop(_: &crate::nova::Nova) -> Backdrop {
    Backdrop::Opaque
}

pub fn is_there(_: isize) -> bool {
    false
}

pub fn sit(_: &mut Document, _: NodeId, _: &Rc<Pages>, _: PageId) {}

#[derive(Default)]
pub struct Seats;

impl<A: 'static> Extension<A> for Seats {}
