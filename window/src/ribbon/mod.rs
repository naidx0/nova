//! The ribbon: a ground like one pull of a wide brush, in four hands. The class of a thing chooses its hand (decided 87).

pub mod numbers;

use stencil_ui::{Document, Plugin, gfx};

#[cfg(test)]
pub mod tests;

/// What lies under a ribbon, in every look.
pub const GROUND: u32 = 0x0b0b0c;
/// A window that is pulled larger draws it anew for each size. So long after the last one it is drawn finely, in ms.
const RESTS: f64 = 200.0;

pub struct Ribbon;

impl Plugin for Ribbon {
    fn register() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            stencil_ui::register_paint_source("ribbon", |_, _| {});
        });
    }

    fn install(_: &mut Document) {}
}

/// What draws the window, as the kit says when it opens it.
pub fn drawn_by(_: &gfx::GpuInfo) {}

fn filled(_: &[[f32; 4]; 14]) -> gfx::Paint {
    gfx::Paint::Solid(stencil_ui::color::Rgba8([11, 11, 12, 255]).into())
}
