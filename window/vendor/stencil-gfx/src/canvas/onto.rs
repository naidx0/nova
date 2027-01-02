//! Nova: a window's canvas that draws into the very surfaces the window
//! shows ([`Compose::Surface`]), and not into a frame of its own that is
//! copied there: that frame is as large as the window.
//!
//! The surfaces take turns. A frame goes into one that nothing shows, which
//! still holds a frame of some while ago. What changed since then is taken
//! from the surface with the frame before, and what this frame changes is
//! drawn.
//!
//! On a Mac the canvas keeps the surface with the frame before. A swapchain of
//! Windows keeps it itself, and wants all of its textures back between two
//! frames ([`Canvas::goes_on`], [`Canvas::gives_back`]).

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// Most frames a surface can be behind and still get only what it lacks.
const MOST: usize = 8;

/// The surface with the frame before.
#[derive(Debug)]
enum Last {
	/// It was the frame target.
	Target(Target),
	/// The swapchain keeps it.
	Kept(gpu::Texture),
}

/// What a canvas knows of the surfaces it draws into.
#[derive(Debug)]
pub struct Onto {
	/// The frame target is one of them ([`View::surface`]): the window's pool
	/// has it back, and no other canvas.
	pub(super) on: bool,
	/// The surface keeps its frames itself, and whether it still has the last.
	keeps:         Option<bool>,
	/// The last frame that went into one. No two canvases begin at the same
	/// number, so neither takes a frame of the other for one of its own.
	frame:         u64,
	/// Regions `[x, y, w, h]` that each of the last frames redrew, the newest
	/// at the end; from the first after a whole redraw on.
	changed:       VecDeque<Vec<[u32; 4]>>,
	/// The surface with the frame before, and where the frame target differs
	/// from it (`None`: anywhere), until this frame is encoded.
	last:          Option<(Last, Option<Vec<[u32; 4]>>)>,
}

impl Default for Onto {
	fn default() -> Self {
		static BEGINS: AtomicU64 = AtomicU64::new(1);
		Self {
			on:      false,
			keeps:   None,
			frame:   BEGINS.fetch_add(1, Ordering::Relaxed) << 32,
			changed: VecDeque::new(),
			last:    None,
		}
	}
}

impl Onto {
	/// Where a surface that holds frame `held` differs from the last one
	/// (`None`: anywhere).
	fn behind(&self, held: u64) -> Option<Vec<[u32; 4]>> {
		let frames = usize::try_from(self.frame.checked_sub(held)?).ok()?;
		let first = self.changed.len().checked_sub(frames)?;
		let mut regions = self.changed.range(first..).flatten().copied().collect();
		crate::damage::normalize(&mut regions);
		Some(regions)
	}

	/// The frame is over.
	pub(super) fn end(&mut self) {
		self.last = None;
	}
}

impl Canvas {
	/// [`Self::ensure_frame`] where a surface is, or was, the frame target:
	/// whether it is now. The one with the last frame stays until the next is
	/// there ([`Self::draw_onto`]). `same`: this plan is for what that one was.
	pub(super) fn ensure_surface(&mut self, view: View, same: bool) -> bool {
		let was = std::mem::replace(&mut self.frame.onto.on, view.surface);
		if was != view.surface {
			// Neither goes on with the frame of the other.
			let last = self.frame.frame_target.take();
			self.targets.retired.extend(last.filter(|_| !was));
			self.forget(Tex::Frame);
			self.damage.full_redraw = true;
		}
		if view.surface {
			let [w, h] = view.px;
			self.frame.frame_at = [0; 2];
			self.frame.frame_target.take_if(|t| !fits(t, w, h));
			let there = self.frame.frame_target.is_some() || self.frame.onto.keeps == Some(true);
			self.damage.full_redraw |= !same || !there;
		}
		view.surface
	}

	/// Before a plan for a surface that keeps its frames itself: it goes on
	/// from the last one when the surface still has that (`has`, by its number).
	pub(crate) fn goes_on(&mut self, has: impl FnOnce(u64) -> bool) {
		let onto = &mut self.frame.onto;
		onto.keeps = Some(onto.on && has(onto.frame));
	}

	/// Once a frame is on its way, or given up: a surface that keeps its
	/// frames itself has its textures back. The commands hold them until they
	/// are through.
	pub(crate) fn gives_back(&mut self) {
		if self.frame.onto.on && self.frame.onto.keeps.is_some() {
			self.frame.frame_target = None;
			self.frame.onto.last = None;
		}
	}

	/// Takes the `target` that this plan's frame is drawn into, a surface of
	/// the window that nothing shows now and that holds frame `held`. `kept`:
	/// the one with the frame before, when the surface keeps that itself.
	/// Returns the number of the one it holds then.
	pub(crate) fn draw_onto(
		&mut self,
		target: Target,
		held: Option<u64>,
		kept: Option<gpu::Texture>,
	) -> u64 {
		debug_assert!(self.frame.onto.on, "a plan for a surface");
		let before = self.frame.frame_target.replace(target);
		let onto = &mut self.frame.onto;
		let behind = held.and_then(|held| onto.behind(held));
		let last = kept.map(Last::Kept).or(before.map(Last::Target));
		onto.last = last.map(|last| (last, behind));
		onto.frame += 1;
		if let Some(regions) = &self.damage.redraw {
			onto.changed.push_back(regions.clone());
			if onto.changed.len() > MOST {
				onto.changed.pop_front();
			}
		} else {
			onto.changed.clear();
		}
		onto.frame
	}

	/// Brings the surface this plan draws into up to the frame before, but for
	/// what the plan redraws. Returns the render passes begun.
	///
	/// On a Mac it is drawn and not copied: with the first copy the driver of
	/// its chip takes memory for copies too, until none came for a second.
	pub(super) fn catch_up(&self, env: Env<'_>, commands: &mut gpu::Commands) -> u32 {
		let (Some((last, behind)), Some(now)) = (&self.frame.onto.last, &self.frame.frame_target)
		else {
			return 0;
		};
		let size = [now.w, now.h];
		if self.whole(Tex::Frame, size) {
			return 0;
		}
		let redrawn = self.partial(Tex::Frame).unwrap_or(&[]);
		let within = |a: &[u32; 4], b: &[u32; 4]| {
			(0..2).all(|i| a[i] >= b[i] && a[i] + a[i + 2] <= b[i] + b[i + 2])
		};
		let all = [[0, 0, size[0], size[1]]];
		let mut lacks = behind.as_deref().unwrap_or(&all).to_vec();
		lacks.retain(|region| !redrawn.iter().any(|r| within(region, r)));
		let last = match last {
			Last::Target(last) => last,
			Last::Kept(last) => {
				for [x, y, w, h] in lacks {
					commands.copy(&TextureCopy {
						src:       last,
						src_at:    [x, y],
						dst:       &now.texture,
						dst_at:    [x, y],
						size:      [w, h],
						layers:    1,
						dst_layer: 0,
					});
				}
				return 0;
			},
		};
		let Some(area) = bounds(&lacks) else {
			return 0;
		};
		let (Some(frame), Some(copy)) =
			(&self.stream.frame_data, env.sh.pipes.blit.get(&now.texture.format()))
		else {
			debug_assert!(false, "a plan for a surface was uploaded");
			return 0;
		};
		let mut pass = commands.pass(&PassDesc {
			area: Some(area),
			..PassDesc::new("nova catch up", &now.texture, Load::Load)
		});
		pass.pipeline(copy);
		pass.bind(0, &frame.filter, &[self.targets.copy_params]);
		pass.bind(1, &last.bind, &[]);
		pass.bind(2, &env.sh.dummy.bind, &[]);
		for region in lacks {
			pass.scissor(region);
			pass.draw(0..3, 0..1);
		}
		1
	}
}
