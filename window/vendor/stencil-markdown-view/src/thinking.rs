//! The turning thinking face of an inline tag's pill (`.md-pill i`).
//!
//! Its painter turns it rather than a CSS animation, which would go on while
//! the pill is scrolled out of view.

use stencil_ui::{Document, ImageKey, NodeId, PaintCx, Painted, gfx};

/// One turn of the face: 15 square frames of 42 px side by side, without a
/// background. Made from Twemoji's art (`THIRD-PARTY-NOTICES.txt`).
const TURN: &[u8] = include_bytes!("../images/thinking.webp");

/// How long a turn takes (ms of document time).
const TURN_MS: f64 = 1000.0;

/// [`TURN`] in a document, uploaded once for all its pills.
#[derive(Clone, Copy)]
struct Turn {
	/// The pixels, owned by the document's body.
	image:  ImageKey,
	/// How many frames they hold.
	frames: u32,
}

impl Turn {
	/// The one `doc` holds, decoded for its first pill.
	fn of(doc: &mut Document) -> Self {
		let body = doc.body();
		if let Some(turn) = doc.state::<Self>(body) {
			return *turn;
		}
		let pixels = stencil_media::codec()
			.decode(TURN)
			.expect("the compiled-in face decodes");
		let frames = pixels.width / pixels.height;
		let image = doc.add_mipmapped_image_for(body, gfx::ImageData {
			width:  pixels.width,
			height: pixels.height,
			format: gfx::ImageFormat::Rgba8Premul,
			bytes:  bytemuck::cast_vec(pixels.data),
		});
		let turn = Self { image, frames };
		doc.set_state(body, turn);
		turn
	}
}

impl Painted for Turn {
	fn paint(&mut self, cx: &mut PaintCx<'_>) {
		let Some(image) = cx.image(self.image) else {
			return;
		};
		let step = TURN_MS / f64::from(self.frames);
		let shown = if cx.doc.reduced_motion {
			0.0
		} else {
			// The slack keeps a wake a rounding short of its step on it.
			let shown = (cx.now / step + 1e-6).floor();
			if cx.in_view(cx.content) {
				cx.request_frame_at((shown + 1.0) * step);
			}
			shown
		};
		let frame = (shown % f64::from(self.frames)) as f32;
		let cell = cx.content.raw();
		let turn = gfx::Rect::new(
			frame.mul_add(-cell.w, cell.x),
			cell.y,
			cell.w * self.frames as f32,
			cell.h,
		);
		cx.scene.push_clip(cell, gfx::Radii::ZERO);
		cx.scene
			.image(turn, gfx::Radii::ZERO, image, 1.0, cx.image_sampling());
		cx.scene.pop_clip();
	}
}

/// Draws the face in `el`, turning while it is in view; still under reduced
/// motion.
pub fn attach(doc: &mut Document, el: NodeId) {
	let turn = Turn::of(doc);
	doc.set_painted(el, turn);
}
