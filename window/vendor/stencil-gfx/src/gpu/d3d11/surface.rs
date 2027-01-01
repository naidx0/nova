//! Windows' presentation ([`Surface`]): a flip-model swapchain made for
//! composition, on a `DirectComposition` visual over the window's client
//! area, below its child windows (web views), with premultiplied alpha
//! unless the configuration is opaque and presents without vsync
//! ([`Pacing::Immediate`]). Frames are paced by the swapchain's frame
//! latency waitable object; presenting is part of
//! [`Device::submit`](crate::gpu::backend::Device::submit). An opaque window
//! with a premultiplied chain has each frame's alpha set to 1 as it is
//! submitted (`seal`).
//!
//! Nova: a sequential flip chain shows its buffers in turn and leaves what is
//! in them. So the window's canvas draws into them and keeps no frame of its
//! own beside them, which would be as large as the window (`canvas/onto.rs`):
//! each buffer is known by the frame that it holds ([`Chain::holds`]), and
//! what a buffer lacks is taken from the one that was shown last.
//!
//! Where composition fails (no `DirectComposition` device, target or
//! composition swapchain: old drivers, some virtual machines), the surface
//! logs it once and presents with a flip-model swapchain of the window
//! itself (`CreateSwapChainForHwnd`), alpha ignored, and reports no
//! translucency: the window is opaque, everything else (pacing, the
//! waitable, tearing, resize, occlusion, device removal) as before.
//!
//! The host decides `WS_EX_NOREDIRECTIONBITMAP` before the surface exists,
//! from the window's options: `stencil-window` keeps the redirection
//! surface (`WindowOptions::opaque`) on every window of a process that
//! draws with OpenGL ([`crate::translucent_windows`]), and otherwise gives
//! translucent windows (a material, bare chrome) none. A window without one
//! that falls back here still shows the frames, which DWM takes from the
//! flip-model swapchain rather than a redirection surface, opaque over the
//! material (unverified on Windows).

use std::{
	collections::VecDeque,
	sync::{
		Arc,
		atomic::{AtomicBool, AtomicU32, Ordering},
	},
};

use parking_lot::Mutex;
use windows::{
	Win32::{
		Foundation::{
			CloseHandle, DXGI_STATUS_OCCLUDED, E_FAIL, HANDLE, HWND, RECT, S_OK, WAIT_EVENT,
			WAIT_OBJECT_0, WAIT_TIMEOUT,
		},
		Graphics::{
			Direct3D11::ID3D11Texture2D,
			DirectComposition::{
				DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
			},
			Dxgi::{
				Common::{
					DXGI_ALPHA_MODE, DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED,
					DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
				},
				DXGI_ERROR_INVALID_CALL, DXGI_FRAME_STATISTICS, DXGI_MWA_NO_ALT_ENTER, DXGI_PRESENT, DXGI_PRESENT_ALLOW_TEARING,
				DXGI_PRESENT_PARAMETERS, DXGI_PRESENT_TEST,
				DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
				DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
				DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
				DXGI_USAGE_SHADER_INPUT, IDXGIDevice, IDXGIOutput, IDXGISwapChain1, IDXGISwapChain2,
			},
		},
		System::Threading::WaitForSingleObjectEx,
	},
	core::{IUnknown, Interface},
};

use super::{
	Direct3D11,
	context::{Immediate, corners},
	device::Shared,
	resources::{Texture, dxgi_format},
	seal::Seal,
};
use crate::gpu::{
	backend,
	types::{Acquired, Error, Format, Pacing, SurfaceCaps, SurfaceConfig},
};

/// A swapchain and how its frames are presented, shared with its drawables.
#[derive(Debug)]
pub(super) struct Chain {
	raw:      IDXGISwapChain2,
	/// It was made with `DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING`.
	tearing:  bool,
	/// `Present`'s sync interval.
	interval: AtomicU32,
	/// `Present`'s flags.
	flags:    AtomicU32,
	/// The last present found the window occluded.
	occluded: AtomicBool,
	/// A frame was waited for and not presented yet.
	waited:   AtomicBool,
	/// Nova: the window it shows in.
	window:   isize,
	/// Nova: the frame that each of its buffers holds
	/// ([`backend::Drawable::hold`]), in the order of `GetBuffer`: the one that
	/// is drawn into next, then the others, the one shown last at the end. 0:
	/// unknown.
	holds:    Mutex<VecDeque<u64>>,
	/// Nova: where the buffer that is drawn into next differs from the one that
	/// is shown (`None`: anywhere). A frame that was never shown stays in it.
	differs:  Mutex<Option<Vec<[u32; 4]>>>,
	/// Nova: how many frames in a row were shown that [`Seal`] made opaque. Once
	/// they are as many as there are buffers, all of these are.
	sealed:   AtomicU32,
	/// Nova: how many texels of the frame shown last were sealed, and how many
	/// of them Windows was told of.
	#[cfg(test)]
	took:     Mutex<[u64; 2]>,
}

impl Chain {
	/// Updates presentation under the context's lock. New waitable chains
	/// default to a maximum frame latency of one and start in FIFO here.
	fn configure_present(
		&self,
		config: &SurfaceConfig,
		previous: Option<SurfaceConfig>,
	) -> windows::core::Result<()> {
		if config.latency != previous.map_or(1, |previous| previous.latency) {
			// SAFETY: every chain is created with the frame latency waitable flag.
			unsafe { self.raw.SetMaximumFrameLatency(config.latency) }?;
		}
		if config.pacing != previous.map_or(Pacing::Fifo, |previous| previous.pacing) {
			let (interval, flags) = match config.pacing {
				Pacing::Fifo => (1, DXGI_PRESENT(0)),
				Pacing::Immediate if self.tearing => (0, DXGI_PRESENT_ALLOW_TEARING),
				Pacing::Mailbox | Pacing::Immediate => (0, DXGI_PRESENT(0)),
			};
			self.interval.store(interval, Ordering::Relaxed);
			self.flags.store(flags.0, Ordering::Relaxed);
		}
		Ok(())
	}
}

/// The frame latency waitable object of a swapchain, closed with it.
#[derive(Debug)]
struct Waitable(HANDLE);

impl Waitable {
	/// Even a zero-time poll consumes the frame signal. Keep it through
	/// acquire and any abandoned drawables until the actual present.
	fn reserve(&self, waited: &AtomicBool, timeout: u32) -> WAIT_EVENT {
		if waited.load(Ordering::Acquire) {
			return WAIT_OBJECT_0;
		}
		// SAFETY: the swapchain's live waitable handle; no lock is held.
		let result = unsafe { WaitForSingleObjectEx(self.0, timeout, false) };
		if result == WAIT_OBJECT_0 {
			waited.store(true, Ordering::Release);
		}
		result
	}
}

impl Drop for Waitable {
	fn drop(&mut self) {
		// SAFETY: the handle `GetFrameLatencyWaitableObject` gave, closed
		// once.
		let _ = unsafe { CloseHandle(self.0) };
	}
}

/// A configured swapchain.
#[derive(Debug)]
struct Swap {
	chain:    Arc<Chain>,
	waitable: Waitable,
	/// The chain's alpha mode, which can differ from what was requested.
	alpha:    DXGI_ALPHA_MODE,
	config:   SurfaceConfig,
	/// Its back buffer: `GetBuffer(0)` is always the one to render into.
	texture:  Texture,
	/// Nova: the one shown last, which is always the last `GetBuffer`.
	front:    Texture,
}

impl Swap {
	/// Nova: no frame that was drawn into it and never shown holds one of its
	/// buffers, so they can be resized.
	fn is_free(&self) -> bool {
		Arc::strong_count(&self.texture.0) == 1 && Arc::strong_count(&self.front.0) == 1
	}

	fn keeps_buffers(&self, config: &SurfaceConfig, alpha: DXGI_ALPHA_MODE) -> bool {
		self.alpha == alpha
			&& self.config.size == config.size
			&& self.config.format == config.format
			&& buffer_count(self.config.latency) == buffer_count(config.latency)
	}
}

/// One renderable buffer in addition to the frames that may be queued.
/// The configured latency is already bounded to 1–3.
const fn buffer_count(latency: u32) -> u32 {
	latency + 1
}

/// Releases the context's bindings and flushes deferred destruction after
/// the surface drops its back-buffer view.
fn flush_back_buffer(immediate: &mut Immediate) {
	immediate.clear_state();
	// SAFETY: the caller holds the context's lock.
	unsafe { immediate.context.Flush() };
}

/// The `DirectComposition` tree a composition swapchain shows on: a visual
/// over the window's client area, below its child windows.
#[derive(Debug)]
struct Composition {
	device:  IDCompositionDevice,
	/// Holds the visual over the window.
	_target: IDCompositionTarget,
	visual:  IDCompositionVisual,
}

impl Composition {
	/// The tree over `hwnd`, once a composition swapchain proves possible;
	/// the caller holds the context's lock (`DirectComposition` may use the
	/// device's immediate context).
	fn new(shared: &Shared, hwnd: HWND) -> windows::core::Result<Self> {
		let dxgi = shared.device.cast::<IDXGIDevice>()?;
		// SAFETY: a composition device for the renderer's device; `hwnd` is
		// a live window that outlives the surface (the caller's promise);
		// the visual is this device's. The probe swapchain is released
		// unused.
		unsafe {
			let device = DCompositionCreateDevice::<_, IDCompositionDevice>(&dxgi)?;
			let target = device.CreateTargetForHwnd(hwnd, false)?;
			let visual = device.CreateVisual()?;
			target.SetRoot(&visual)?;
			device.Commit()?;
			let probe = DXGI_SWAP_CHAIN_DESC1 {
				Width:       8,
				Height:      8,
				Format:      DXGI_FORMAT_B8G8R8A8_UNORM,
				Stereo:      false.into(),
				SampleDesc:  DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
				BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
				BufferCount: 2,
				Scaling:     DXGI_SCALING_STRETCH,
				SwapEffect:  DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
				AlphaMode:   DXGI_ALPHA_MODE_PREMULTIPLIED,
				Flags:       0,
			};
			shared.factory.CreateSwapChainForComposition(
				&shared.device,
				&probe,
				None::<&IDXGIOutput>,
			)?;
			Ok(Self { device, _target: target, visual })
		}
	}

	/// Shows `chain` on the visual.
	fn show(&self, chain: &IDXGISwapChain2) -> windows::core::Result<()> {
		// SAFETY: the swapchain becomes the visual's content, shown once
		// committed.
		unsafe {
			self.visual.SetContent(chain)?;
			self.device.Commit()
		}
	}
}

impl Drop for Composition {
	fn drop(&mut self) {
		// SAFETY: detaches the swapchain from the visual before both go.
		unsafe {
			let _ = self.visual.SetContent(None::<&IUnknown>);
			let _ = self.device.Commit();
		}
	}
}

/// A swapchain of `desc`, made by `make`: tearing where `tearing` (and
/// without, clearing it, where the system refuses one that tears), always
/// with a frame latency waitable object.
fn made_with(
	tearing: &mut bool,
	mut desc: DXGI_SWAP_CHAIN_DESC1,
	make: impl Fn(&DXGI_SWAP_CHAIN_DESC1) -> windows::core::Result<IDXGISwapChain1>,
) -> windows::core::Result<IDXGISwapChain2> {
	let waitable = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32;
	desc.Flags = if *tearing {
		waitable | DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32
	} else {
		waitable
	};
	let raw = match make(&desc) {
		Ok(raw) => raw,
		Err(error) if *tearing => {
			tracing::warn!(%error, "no tearing swapchain; presenting without tearing");
			*tearing = false;
			desc.Flags = waitable;
			make(&desc)?
		},
		Err(error) => return Err(error),
	};
	raw.cast::<IDXGISwapChain2>()
}

/// A window's presentation target.
#[derive(Debug)]
pub struct Surface {
	shared:      Arc<Shared>,
	hwnd:        HWND,
	/// The composition tree; `None` where composition failed and the
	/// window presents opaque with a swapchain of its own.
	composition: Option<Composition>,
	swap:        Option<Swap>,
	/// Swapchains may tear (`Pacing::Immediate`).
	tearing:     bool,
	/// Built with the first opaque premultiplied chain.
	seal:        Option<Arc<Seal>>,
	/// The last wait for a frame timed out: the next ones only poll, so a
	/// window whose frames never come back (hidden, the compositor stalled)
	/// costs its thread one second, not one per frame.
	starved:     bool,
}

impl Surface {
	/// A surface over `hwnd`'s client area, below its child windows; over
	/// the window itself, opaque, where composition fails.
	pub(super) fn new(shared: &Arc<Shared>, hwnd: HWND) -> Self {
		let composition = {
			let _immediate = shared.immediate.lock();
			Composition::new(shared, hwnd)
		};
		let composition = match composition {
			Ok(composition) => Some(composition),
			Err(error) => {
				tracing::warn!(%error, "no DirectComposition: the window presents opaque");
				None
			},
		};
		Self {
			shared: Arc::clone(shared),
			hwnd,
			composition,
			swap: None,
			tearing: shared.tearing,
			seal: None,
			starved: false,
		}
	}

	/// A swapchain of `desc` on the composition visual; where that fails,
	/// one of the window itself, opaque, from then on. The caller holds the
	/// context's lock.
	fn create(
		&mut self,
		mut desc: DXGI_SWAP_CHAIN_DESC1,
	) -> windows::core::Result<(Arc<Chain>, Waitable, DXGI_ALPHA_MODE)> {
		let shared = Arc::clone(&self.shared);
		let composed = self.composition.as_ref().map(|composition| {
			made_with(&mut self.tearing, desc, |desc| {
				// SAFETY: a complete description for the renderer's device.
				unsafe {
					shared.factory.CreateSwapChainForComposition(
						&shared.device,
						desc,
						None::<&IDXGIOutput>,
					)
				}
			})
			.and_then(|raw| composition.show(&raw).map(|()| raw))
		});
		let raw = match composed {
			Some(Ok(raw)) => raw,
			composed => {
				if let Some(Err(error)) = composed {
					tracing::warn!(%error, "no composition swapchain: the window presents opaque");
				}
				self.composition = None;
				desc.AlphaMode = DXGI_ALPHA_MODE_IGNORE;
				let hwnd = self.hwnd;
				let raw = made_with(&mut self.tearing, desc, |desc| {
					// SAFETY: a complete description for the renderer's
					// device; `hwnd` is live (`Surface::new`'s promise).
					unsafe {
						shared.factory.CreateSwapChainForHwnd(
							&shared.device,
							hwnd,
							desc,
							None,
							None::<&IDXGIOutput>,
						)
					}
				})?;
				// SAFETY: the window's own swapchain; Alt+Enter stays the
				// host's (no exclusive fullscreen). A refusal changes nothing
				// the renderer relies on.
				let _ = unsafe {
					shared
						.factory
						.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)
				};
				raw
			},
		};
		// SAFETY: its waitable handle is owned by `Waitable`.
		let waitable = Waitable(unsafe { raw.GetFrameLatencyWaitableObject() });
		let chain = Chain {
			tearing: self.tearing,
			interval: AtomicU32::new(1),
			flags: AtomicU32::new(0),
			occluded: AtomicBool::new(false),
			waited: AtomicBool::new(false),
			window: self.hwnd.0 as isize,
			holds: Mutex::default(),
			differs: Mutex::default(),
			sealed: AtomicU32::new(0),
			#[cfg(test)]
			took: Mutex::default(),
			raw,
		};
		Ok((Arc::new(chain), waitable, desc.AlphaMode))
	}

	/// Applies `config` under the context's lock. Keeps existing buffers
	/// when possible; only an alpha-mode change requires a new chain.
	fn swap(
		&mut self,
		config: SurfaceConfig,
		alpha: DXGI_ALPHA_MODE,
		immediate: &mut Immediate,
	) -> windows::core::Result<Swap> {
		let old = match self.swap.take() {
			Some(mut swap) if swap.keeps_buffers(&config, alpha) => {
				if let Err(error) = swap.chain.configure_present(&config, Some(swap.config)) {
					drop(swap);
					flush_back_buffer(immediate);
					return Err(error);
				}
				swap.config = config;
				return Ok(swap);
			},
			old => old,
		};

		let [width, height] = config.size;
		let buffers = buffer_count(config.latency);
		let format = dxgi_format(config.format);
		let (chain, waitable, alpha, previous) = match old {
			Some(swap) if swap.alpha == alpha && swap.is_free() => {
				let Swap { chain, waitable, config: previous, texture, front, .. } = swap;
				drop((texture, front));
				flush_back_buffer(immediate);
				// The flags it was made with, which a resize keeps.
				let flags: DXGI_SWAP_CHAIN_FLAG = if chain.tearing {
					DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT
						| DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING
				} else {
					DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT
				};
				// SAFETY: no reference to its buffers is left (the drawable
				// is back, the context cleared).
				unsafe {
					chain
						.raw
						.ResizeBuffers(buffers, width, height, format, flags)
				}?;
				(chain, waitable, alpha, Some(previous))
			},
			old => {
				// Nova: also where a frame that waited was the last to hold it. A
				// chain ends with the flush after that.
				drop(old);
				flush_back_buffer(immediate);
				let (chain, waitable, alpha) = self.create(DXGI_SWAP_CHAIN_DESC1 {
					Width:       width,
					Height:      height,
					Format:      format,
					Stereo:      false.into(),
					SampleDesc:  DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
					BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT | DXGI_USAGE_SHADER_INPUT,
					BufferCount: buffers,
					Scaling:     DXGI_SCALING_STRETCH,
					SwapEffect:  DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
					AlphaMode:   alpha,
					Flags:       0,
				})?;
				(chain, waitable, alpha, None)
			},
		};
		chain.configure_present(&config, previous)?;
		// SAFETY: plain swapchain calls; the views are of its back buffer. The
		// others can be read and not written.
		let (texture, front) = unsafe {
			let buffers = chain.raw.GetDesc1()?.BufferCount;
			*chain.holds.lock() = vec![0; buffers as usize].into();
			*chain.differs.lock() = None;
			chain.sealed.store(0, Ordering::Relaxed);
			let raw = chain.raw.GetBuffer::<ID3D11Texture2D>(0)?;
			let (mut rtv, mut srv) = (None, None);
			self
				.shared
				.device
				.CreateRenderTargetView(&raw, None, Some(&mut rtv))?;
			self
				.shared
				.device
				.CreateShaderResourceView(&raw, None, Some(&mut srv))?;
			let front = chain.raw.GetBuffer::<ID3D11Texture2D>(buffers - 1)?;
			let missing = || windows::core::Error::from_hresult(E_FAIL);
			let (rtv, srv) = (rtv.ok_or_else(missing)?, srv.ok_or_else(missing)?);
			(
				Texture::buffer(raw, Some(rtv), Some(srv), config.format, config.size),
				Texture::buffer(front, None, None, config.format, config.size),
			)
		};
		self.starved = false;
		Ok(Swap { chain, waitable, alpha, config, texture, front })
	}
}

/// What a window can be made of, the first one before the other.
const FORMATS: [Format; 2] = [Format::Bgra8, Format::Rgba8];

impl backend::Surface<Direct3D11> for Surface {
	fn caps(&self) -> SurfaceCaps {
		let mut pacings = vec![Pacing::Fifo, Pacing::Mailbox];
		if self.tearing {
			pacings.push(Pacing::Immediate);
		}
		SurfaceCaps {
			formats: FORMATS.to_vec(),
			pacings,
			translucent: self.composition.is_some(),
		}
	}

	fn configure(&mut self, config: &SurfaceConfig) -> Result<(), Error> {
		self.shared.live()?;
		let config = SurfaceConfig { latency: config.latency.clamp(1, 3), ..*config };
		if self.swap.as_ref().is_some_and(|swap| swap.config == config) {
			return Ok(());
		}
		// An opaque window's frames are opaque in either mode, but DWM flips
		// an alpha-ignoring chain straight to the display. While such a window
		// has the focus, a variable refresh rate display follows its uneven
		// presents, whatever their sync interval or tearing flags: it flickers
		// and the mouse pointer stutters, starting anew after each move of the
		// window. DWM composes a premultiplied chain at the display's own rate.
		let direct = config.opaque && config.pacing == Pacing::Immediate;
		let alpha = if direct || self.composition.is_none() {
			DXGI_ALPHA_MODE_IGNORE
		} else {
			DXGI_ALPHA_MODE_PREMULTIPLIED
		};
		let shared = Arc::clone(&self.shared);
		if config.opaque && alpha == DXGI_ALPHA_MODE_PREMULTIPLIED && self.seal.is_none() {
			let seal = Seal::new(&shared).map_err(|error| {
				// As on a failed swap, leave no previous drawable to acquire.
				if self.swap.is_some() {
					let mut immediate = shared.immediate.lock();
					drop(self.swap.take());
					flush_back_buffer(&mut immediate);
				}
				shared.error("surface configuration", &error)
			})?;
			self.seal = Some(Arc::new(seal));
		}
		// Swapchain calls are serialized with the immediate context's calls.
		let mut immediate = shared.immediate.lock();
		// Nova: a frame that is drawn and still waits holds the chain. A window
		// gets no second one of its own while the first lives, so the next frame
		// asks for it ([`Acquired::Outdated`]).
		let waits = |swap: &Swap| !swap.keeps_buffers(&config, alpha) && !swap.is_free();
		#[cfg(test)]
		let mends = !crate::nova_surface_tests::NO_MEND.load(Ordering::Relaxed);
		#[cfg(not(test))]
		let mends = true;
		if mends && self.composition.is_none() && self.swap.as_ref().is_some_and(waits) {
			self.swap = None;
			return Ok(());
		}
		let swap = self.swap(config, alpha, &mut immediate);
		drop(immediate);
		self.swap = Some(swap.map_err(|error| shared.error("surface configuration", &error))?);
		Ok(())
	}

	fn buffer_free(&self) -> bool {
		let Some(swap) = &self.swap else {
			return true;
		};
		// After a timeout, retry the same poll before drawing. Even a frame
		// that gets no drawable submits its offscreen work otherwise.
		if self.starved && swap.waitable.reserve(&swap.chain.waited, 0) == WAIT_TIMEOUT {
			return false;
		}
		// Brief contention with another recorder isn't a reason to miss a
		// refresh. Submission still enforces the limit under the lock.
		self
			.shared
			.immediate
			.try_lock()
			.is_none_or(|mut immediate| immediate.ready_for_frame())
	}

	fn acquire(&mut self) -> Acquired<Drawable> {
		if self.shared.gone() {
			return Acquired::Lost;
		}
		let Some(swap) = &self.swap else {
			return Acquired::Outdated;
		};
		let chain = &swap.chain;
		if chain.occluded.load(Ordering::Relaxed) {
			// SAFETY: a test present, which shows nothing. Outside the
			// backend's `immediate` mutex, as every present ([`present`]):
			// whoever holds that may be waiting for the GPU.
			let tested = unsafe { chain.raw.Present(0, DXGI_PRESENT_TEST) };
			if tested == DXGI_STATUS_OCCLUDED {
				return Acquired::Occluded;
			}
			chain.occluded.store(false, Ordering::Relaxed);
		}
		let timeout = if self.starved { 0 } else { 1000 };
		match swap.waitable.reserve(&chain.waited, timeout) {
			WAIT_OBJECT_0 => self.starved = false,
			WAIT_TIMEOUT => {
				self.starved = true;
				return Acquired::Timeout;
			},
			_ => return Acquired::Lost,
		}
		// A composition that failed left the chain ignoring alpha itself.
		let seal = (swap.config.opaque && swap.alpha == DXGI_ALPHA_MODE_PREMULTIPLIED)
			.then(|| self.seal.clone())
			.flatten();
		Acquired::Ready(Drawable {
			chain: Arc::clone(chain),
			texture: swap.texture.clone(),
			front: swap.front.clone(),
			seal,
		})
	}

	fn keeps_frames(&self) -> bool {
		self.swap.is_some()
	}

	fn keeps(&self, frame: u64) -> bool {
		self.swap.as_ref().is_some_and(|swap| {
			let holds = swap.chain.holds.lock();
			[holds.front(), holds.back()].contains(&Some(&frame))
		})
	}
}

impl Drop for Surface {
	fn drop(&mut self) {
		// The visual lets go of the swapchain (`Composition`'s drop), then
		// the swapchain's last references go, all under the context's lock
		// as every composition commit.
		let _immediate = self.shared.immediate.lock();
		drop(self.composition.take());
		drop(self.swap.take());
	}
}

/// One frame of a surface.
#[derive(Debug)]
pub struct Drawable {
	chain:   Arc<Chain>,
	texture: Texture,
	/// Nova: [`Swap::front`].
	front:   Texture,
	/// For an opaque frame in a chain that composites with alpha.
	seal:    Option<Arc<Seal>>,
}

impl Drawable {
	/// Nova: the window it is a picture of.
	pub(super) fn window(&self) -> isize {
		self.chain.window
	}

	/// Nova: says whether the picture that was presented last is on the screen, or a later one. None when the system does not
	/// tell.
	pub(super) fn shown(&self) -> impl Fn() -> Option<bool> + Send + 'static {
		let chain = Arc::clone(&self.chain);
		// SAFETY: a live swapchain says how many pictures it was given.
		let last = unsafe { chain.raw.GetLastPresentCount() };
		move || {
			let mut seen = DXGI_FRAME_STATISTICS::default();
			// SAFETY: as above, which of them it showed last. It writes that alone.
			unsafe { chain.raw.GetFrameStatistics(&mut seen) }.ok()?;
			// Both count round and round.
			Some(seen.PresentCount.wrapping_sub(*last.as_ref().ok()?) as i32 >= 0)
		}
	}

	/// Nova: where this frame differs from the one that is shown (`None`:
	/// anywhere), now that it is about to take its place.
	pub(super) fn parts(&self) -> Option<Vec<[u32; 4]>> {
		let mut parts = self.chain.differs.lock().replace(Vec::new())?;
		crate::damage::normalize(&mut parts);
		Some(parts)
	}

	/// Ends the frame's commands, under the context's lock. Nova: what lies
	/// beside `parts` comes from a frame that was sealed before.
	pub(super) fn seal(&self, immediate: &mut Immediate, parts: Option<&[[u32; 4]]>) {
		#[cfg(test)]
		{
			self.chain.took.lock()[0] = 0;
		}
		let Some(seal) = &self.seal else {
			self.chain.sealed.store(0, Ordering::Relaxed);
			return;
		};
		let sealed = self.chain.sealed.fetch_add(1, Ordering::Relaxed) as usize;
		let parts = parts.filter(|_| sealed >= self.chain.holds.lock().len());
		#[cfg(test)]
		let parts = parts.filter(|_| !crate::nova_surface_tests::ALL.load(Ordering::Relaxed));
		let [w, h] = self.texture.0.size;
		let all = [[0, 0, w, h]];
		let parts = parts.unwrap_or(&all);
		#[cfg(test)]
		{
			self.chain.took.lock()[0] = texels(parts);
		}
		seal.draw(immediate, &self.texture, parts);
	}
}

impl backend::Drawable<Direct3D11> for Drawable {
	fn texture(&self) -> Texture {
		self.texture.clone()
	}

	fn held(&self) -> Option<u64> {
		let holds = self.chain.holds.lock();
		holds.front().copied().filter(|&frame| frame != 0)
	}

	fn hold(&mut self, frame: u64) {
		if let Some(next) = self.chain.holds.lock().front_mut() {
			*next = frame;
		}
		if frame == 0 {
			*self.chain.differs.lock() = None;
		}
	}

	fn draws(&mut self, parts: Option<&[[u32; 4]]>) {
		let mut differs = self.chain.differs.lock();
		match (&mut *differs, parts) {
			(Some(all), Some(parts)) => all.extend_from_slice(parts),
			(all, _) => *all = None,
		}
	}

	fn before(&self) -> Option<Texture> {
		Some(self.front.clone())
	}
}

/// Presents `drawable`, as its surface paces it. Runs outside the backend's
/// `immediate` mutex (`ID3D11Multithread` serializes DXGI against context
/// calls) so a slow present never holds back other threads' stream writes.
///
/// Nova: Windows hears that only `parts` of it are new (`None`, or none: it
/// does not), and passes on to another computer no more than those.
pub(super) fn present(
	shared: &Shared,
	drawable: &Drawable,
	parts: Option<&[[u32; 4]]>,
) -> Result<(), Error> {
	let chain = &drawable.chain;
	let interval = chain.interval.load(Ordering::Relaxed);
	let flags = DXGI_PRESENT(chain.flags.load(Ordering::Relaxed));
	#[cfg(test)]
	let parts = parts.filter(|_| !crate::nova_surface_tests::ALL.load(Ordering::Relaxed));
	let parts = parts.unwrap_or_default();
	#[cfg(test)]
	{
		chain.took.lock()[1] = texels(parts);
	}
	let mut parts: Vec<RECT> = parts.iter().map(|&it| corners(it)).collect();
	let news = DXGI_PRESENT_PARAMETERS {
		DirtyRectsCount: parts.len() as u32,
		pDirtyRects: if parts.is_empty() { std::ptr::null_mut() } else { parts.as_mut_ptr() },
		..Default::default()
	};
	// SAFETY: the swapchain's back buffer was rendered into by the work just
	// replayed, and the parts outlive the call.
	let mut code = unsafe { chain.raw.Present1(interval, flags, &raw const news) };
	if code == DXGI_ERROR_INVALID_CALL && !parts.is_empty() {
		// Nothing was shown. Whatever it has against the parts, it gets all.
		#[cfg(test)]
		{
			chain.took.lock()[1] = 0;
		}
		// SAFETY: as above.
		code = unsafe { chain.raw.Present(interval, flags) };
	}
	chain.waited.store(false, Ordering::Release);
	// Nova: each buffer moved up by one then. With any other answer nobody
	// says whether they did.
	let mut holds = chain.holds.lock();
	if code == S_OK && !holds.is_empty() {
		holds.rotate_left(1);
	} else {
		holds.make_contiguous().fill(0);
		*chain.differs.lock() = None;
	}
	drop(holds);
	if code == DXGI_STATUS_OCCLUDED {
		chain.occluded.store(true, Ordering::Relaxed);
		return Ok(());
	}
	code.ok().map_err(|error| shared.error("present", &error))
}

#[cfg(test)]
fn texels(parts: &[[u32; 4]]) -> u64 {
	parts.iter().map(|it| u64::from(it[2]) * u64::from(it[3])).sum()
}

/// Nova: what the tests of a window ask of its buffers
/// (`nova_surface_tests.rs`).
#[cfg(test)]
impl Surface {
	/// How many texels of the frame that was shown last were made opaque, and
	/// how many Windows was told of as new.
	pub(in crate::gpu) fn took(&self) -> [u64; 2] {
		*self.swap.as_ref().expect("a surface that is set up").chain.took.lock()
	}

	/// The texels of the frame that was shown last, row by row.
	pub(in crate::gpu) fn front(&self) -> Vec<[u8; 4]> {
		use windows::Win32::Graphics::Direct3D11::{
			D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
		};
		let chain = &self.swap.as_ref().expect("a surface that is set up").chain;
		let immediate = self.shared.immediate.lock();
		// SAFETY: the chain's buffers and a staging copy of one, under the
		// context's lock; the mapping is read before it ends.
		unsafe {
			let count = chain.raw.GetDesc1().unwrap().BufferCount;
			let front = chain.raw.GetBuffer::<ID3D11Texture2D>(count - 1).unwrap();
			let mut desc = D3D11_TEXTURE2D_DESC::default();
			front.GetDesc(&mut desc);
			(desc.Usage, desc.BindFlags, desc.MiscFlags) = (D3D11_USAGE_STAGING, 0, 0);
			desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
			let mut copy = None;
			self
				.shared
				.device
				.CreateTexture2D(&desc, None, Some(&mut copy))
				.unwrap();
			let (copy, mut mapped) = (copy.unwrap(), Default::default());
			immediate.context.CopyResource(&copy, &front);
			immediate
				.context
				.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
				.unwrap();
			let texels = (0..desc.Height as usize)
				.flat_map(|y| {
					let row = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
					std::slice::from_raw_parts(row.cast::<[u8; 4]>(), desc.Width as usize).to_vec()
				})
				.collect();
			immediate.context.Unmap(&copy, 0);
			texels
		}
	}

	/// As where nothing can be composed: the window itself has the chain.
	pub(in crate::gpu) fn alone(&mut self) {
		let shared = Arc::clone(&self.shared);
		let _immediate = shared.immediate.lock();
		self.composition = None;
	}

	/// Whether Windows makes another chain of this kind while this one lives.
	pub(in crate::gpu) fn another(&self) -> bool {
		let chain = &self.swap.as_ref().expect("a surface that is set up").chain;
		let _immediate = self.shared.immediate.lock();
		// SAFETY: a chain as this one is, for the live window or for nothing. It
		// is let go at once.
		unsafe {
			let desc = chain.raw.GetDesc1().unwrap();
			let (factory, device) = (&self.shared.factory, &self.shared.device);
			if self.composition.is_some() {
				factory.CreateSwapChainForComposition(device, &desc, None::<&IDXGIOutput>)
			} else {
				factory.CreateSwapChainForHwnd(device, self.hwnd, &desc, None, None::<&IDXGIOutput>)
			}
		}
		.is_ok()
	}

	/// Puts `texel` into the last corner of the buffer that is drawn into next.
	pub(in crate::gpu) fn mark(&self, texel: [u8; 4]) {
		let swap = self.swap.as_ref().expect("a surface that is set up");
		let [right, bottom] = swap.config.size;
		let at = windows::Win32::Graphics::Direct3D11::D3D11_BOX {
			left: right - 1,
			top: bottom - 1,
			front: 0,
			right,
			bottom,
			back: 1,
		};
		let immediate = self.shared.immediate.lock();
		// SAFETY: one texel of the live back buffer, under the context's lock.
		unsafe {
			immediate.context.UpdateSubresource(
				&swap.texture.0.raw,
				0,
				Some(&raw const at),
				texel.as_ptr().cast(),
				4,
				4,
			);
		}
	}
}

#[cfg(test)]
mod tests {
	use std::{num::NonZeroIsize, sync::Arc};

	use stencil_color::PremulRgba;
	use windows::{
		Win32::{
			Graphics::Direct3D11::{
				D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
				ID3D11Texture2D,
			},
			System::{RemoteDesktop::ProcessIdToSessionId, Threading::CreateEventW},
			UI::WindowsAndMessaging::{
				CreateWindowExW, DestroyWindow, WS_EX_NOREDIRECTIONBITMAP, WS_POPUP,
			},
		},
		core::{PCWSTR, w},
	};

	use super::{
		AtomicBool, DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED, Ordering, WAIT_OBJECT_0,
		WAIT_TIMEOUT, Waitable,
	};
	use crate::gpu::{
		Adapter, Device, InstanceDesc, Load, PassDesc, SurfaceTarget,
		d3d11::Direct3D11,
		types::{Acquired, Format, Pacing, SurfaceConfig},
	};

	/// The first texel of the frame last presented: a sequential flip chain
	/// keeps it readable as its last buffer.
	fn shown(device: &Device<Direct3D11>, chain: &super::Chain) -> [u8; 4] {
		let shared = &device.0.raw.0;
		let immediate = shared.immediate.lock();
		// SAFETY: the chain's buffers and a staging copy of one, under the
		// context's lock; the mapping is read before it ends.
		unsafe {
			let count = chain.raw.GetDesc1().unwrap().BufferCount;
			let buffer = chain.raw.GetBuffer::<ID3D11Texture2D>(count - 1).unwrap();
			let mut desc = D3D11_TEXTURE2D_DESC::default();
			buffer.GetDesc(&mut desc);
			desc.Usage = D3D11_USAGE_STAGING;
			desc.BindFlags = 0;
			desc.MiscFlags = 0;
			desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
			let mut staging = None;
			shared
				.device
				.CreateTexture2D(&desc, None, Some(&mut staging))
				.unwrap();
			let staging = staging.unwrap();
			immediate.context.CopyResource(&staging, &buffer);
			let mut mapped = Default::default();
			immediate
				.context
				.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
				.unwrap();
			let texel = mapped.pData.cast::<[u8; 4]>().read();
			immediate.context.Unmap(&staging, 0);
			texel
		}
	}

	/// Nova: Windows without a card translates each program once for each
	/// order of the colours that it draws onto.
	#[test]
	fn nova_a_window_and_its_parts_have_one_order_of_the_colours() {
		assert_eq!(super::FORMATS[0], crate::renderer::TARGET_FORMAT);
	}

	#[test]
	fn switching_vsync_replaces_an_opaque_chain_and_keeps_its_frames_opaque() {
		let mut session = 0;
		// SAFETY: `session` outlives the call that fills it in.
		unsafe { ProcessIdToSessionId(std::process::id(), &raw mut session) }.unwrap();
		if session == 0 {
			// The services' session, where CI runs: Windows makes no swapchains
			// there (`DXGI_ERROR_NOT_CURRENTLY_AVAILABLE`).
			return;
		}
		let device = pollster::block_on(async {
			for adapter in Adapter::<Direct3D11>::list(InstanceDesc::default()).await {
				if let Ok(device) = adapter.open().await {
					return device;
				}
			}
			panic!("no Direct3D 11 device");
		});
		// SAFETY: a hidden window of a system class, destroyed below.
		let hwnd = unsafe {
			CreateWindowExW(
				WS_EX_NOREDIRECTIONBITMAP,
				w!("STATIC"),
				PCWSTR::null(),
				WS_POPUP,
				0,
				0,
				64,
				64,
				None,
				None,
				None,
				None,
			)
		}
		.unwrap();
		let target = SurfaceTarget::Hwnd(NonZeroIsize::new(hwnd.0 as isize).unwrap());
		// SAFETY: the window outlives the surface.
		let mut surface = unsafe { device.surface(target) }.unwrap();
		let tears = device.0.raw.0.tearing;
		let mark = device.faults().mark();
		for pacing in [Pacing::Immediate, Pacing::Mailbox, Pacing::Immediate] {
			if pacing == Pacing::Immediate && !tears {
				continue;
			}
			let config = SurfaceConfig {
				format: Format::Bgra8,
				size: [64, 64],
				pacing,
				opaque: true,
				latency: 2,
			};
			surface.configure(&config).unwrap();
			let chain = Arc::clone(&surface.raw.swap.as_ref().unwrap().chain);
			// SAFETY: a plain description query.
			let alpha = unsafe { chain.raw.GetDesc1() }.unwrap().AlphaMode;
			// Configuration itself can fall back to a window swapchain,
			// which ignores alpha at every pacing.
			let ignores_alpha = pacing == Pacing::Immediate || !surface.caps().translucent;
			assert_eq!(
				alpha,
				if ignores_alpha {
					DXGI_ALPHA_MODE_IGNORE
				} else {
					DXGI_ALPHA_MODE_PREMULTIPLIED
				},
				"{pacing:?}"
			);
			let Acquired::Ready(drawable) = surface.acquire() else {
				panic!("no frame after switching to {pacing:?}");
			};
			let mut commands = device.commands();
			drop(commands.pass(&PassDesc::new(
				"see-through",
				drawable.texture(),
				Load::Clear(PremulRgba([0.0, 0.0, 0.25, 0.25])),
			)));
			device.submit([commands], Some(drawable));
			// Blue and red keep the clear; alpha shows only where the chain
			// ignores it.
			let [blue, _, red, alpha] = shown(&device, &chain);
			assert_eq!((blue, red), (64, 0), "{pacing:?}");
			assert_eq!(alpha, if ignores_alpha { 64 } else { 255 }, "{pacing:?}");
		}
		assert!(device.faults().take_since(mark).is_none());
		drop(surface);
		// SAFETY: the window made above.
		unsafe { DestroyWindow(hwnd) }.unwrap();
	}

	#[test]
	fn polling_an_auto_reset_signal_keeps_the_slot_until_present() {
		// SAFETY: an unnamed, initially signaled auto-reset event owned by
		// `Waitable`.
		let signal = Waitable(unsafe { CreateEventW(None, false, true, PCWSTR::null()) }.unwrap());
		let waited = AtomicBool::new(false);
		assert_eq!(signal.reserve(&waited, 0), WAIT_OBJECT_0, "preflight");
		assert_eq!(signal.reserve(&waited, 0), WAIT_OBJECT_0, "acquire");
		waited.store(false, Ordering::Release);
		assert_eq!(signal.reserve(&waited, 0), WAIT_TIMEOUT, "no second frame");
	}
}
