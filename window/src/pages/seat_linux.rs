//! For measuring on Linux only: no page has a place.
use std::rc::Rc;
use nova_pages::{PageId, Pages};
use stencil_ui::{Document, NodeId};
use stencil_window::{Backdrop, Extension, Host};
pub fn backdrop() -> Backdrop { Backdrop::Opaque }
pub fn is_there(_: isize) -> bool { false }
pub fn sit(_: &mut Document, _: NodeId, _: &Rc<Pages>, _: PageId) {}
#[derive(Default)]
pub struct Seats;
impl<A: 'static> Extension<A> for Seats {
    fn stage(&mut self, _: &Host, _: &mut Document, _: f64) -> bool { false }
}
