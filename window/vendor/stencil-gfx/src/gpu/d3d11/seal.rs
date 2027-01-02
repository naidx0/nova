//! Making an opaque frame opaque ([`Seal`]) in a swapchain that composites
//! with alpha: the surface presents some opaque windows through one
//! (`surface`), and [`SurfaceConfig::opaque`](crate::gpu::types::SurfaceConfig)
//! promises that what a frame left in the drawable's alpha does not show.

use windows::Win32::{
	Foundation::E_FAIL,
	Graphics::{
		Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
		Direct3D11::{
			D3D11_BLEND_DESC, D3D11_COLOR_WRITE_ENABLE_ALPHA, D3D11_RENDER_TARGET_BLEND_DESC,
			D3D11_VIEWPORT, ID3D11BlendState, ID3D11PixelShader, ID3D11VertexShader,
		},
	},
};

use super::{context::Immediate, device::Shared, resources::Texture};

/// One triangle over the whole target, writing 1.
///
/// Nova: what the compiler of Windows makes of `HLSL`. It is brought along, so
/// nobody compiles it, and nobody looks for it on the disk.
const VERTEX: &[u8] = include_bytes!("seal-vs.bin");
const PIXEL: &[u8] = include_bytes!("seal-ps.bin");

/// What both were made of: `fxc /Ges /T vs_5_0 /E vs /Fo seal-vs.bin`, and the
/// same with `ps`.
#[cfg(test)]
const HLSL: &str = "
float4 vs(uint id : SV_VertexID) : SV_Position {
	float2 uv = float2((id << 1) & 2, id & 2);
	return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}
float4 ps() : SV_Target { return 1; }
";

/// The state of a draw that sets a target's alpha to 1 and keeps its color.
#[derive(Debug)]
pub(super) struct Seal {
	vertex: ID3D11VertexShader,
	pixel:  ID3D11PixelShader,
	/// Writes the alpha channel only.
	blend:  ID3D11BlendState,
}

impl Seal {
	pub(super) fn new(shared: &Shared) -> windows::core::Result<Self> {
		let mut desc = D3D11_BLEND_DESC::default();
		desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
			RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALPHA.0 as u8,
			..Default::default()
		};
		let (mut vertex, mut pixel, mut blend) = (None, None, None);
		// SAFETY: complete bytecode and description, valid out slots.
		unsafe {
			shared
				.device
				.CreateVertexShader(VERTEX, None, Some(&mut vertex))?;
			shared
				.device
				.CreatePixelShader(PIXEL, None, Some(&mut pixel))?;
			shared.device.CreateBlendState(&desc, Some(&mut blend))?;
		}
		let missing = || windows::core::Error::from_hresult(E_FAIL);
		Ok(Self {
			vertex: vertex.ok_or_else(missing)?,
			pixel:  pixel.ok_or_else(missing)?,
			blend:  blend.ok_or_else(missing)?,
		})
	}

	/// Sets the alpha of all of `target`, a drawable about to be presented,
	/// to 1. Leaves the context cleared.
	pub(super) fn draw(&self, immediate: &mut Immediate, target: &Texture) {
		let inner = &target.0;
		let viewport = D3D11_VIEWPORT {
			Width: inner.size[0] as f32,
			Height: inner.size[1] as f32,
			MaxDepth: 1.0,
			..Default::default()
		};
		// Default rasterizer, depth and input state, whatever the last pass
		// left.
		immediate.clear_state();
		let context = &immediate.context;
		// SAFETY: the caller holds the immediate-context lock; live objects of
		// the target's device.
		unsafe {
			context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
			context.VSSetShader(&self.vertex, None);
			context.PSSetShader(&self.pixel, None);
			context.OMSetRenderTargets(Some(std::slice::from_ref(&inner.rtv)), None);
			context.OMSetBlendState(Some(&self.blend), None, u32::MAX);
			context.RSSetViewports(Some(&[viewport]));
			context.Draw(3, 0);
		}
		immediate.clear_state();
	}
}

#[cfg(test)]
mod tests {
	use windows::{Win32::System::LibraryLoader::GetModuleHandleW, core::w};

	use super::{HLSL, PIXEL, Seal, VERTEX};
	use crate::gpu::{
		Adapter, InstanceDesc,
		d3d11::{Direct3D11, fxc},
	};

	/// Nobody brought these two, so the first start of each version loaded the
	/// compiler for them alone. Other tests load it too, and it stays, so this is a
	/// program of its own.
	#[test]
	fn nova_what_seals_a_window_is_compiled_by_nobody() {
		const ALONE: &str = "NOVA_TEST_SEAL";
		if std::env::var_os(ALONE).is_none() {
			let name = "gpu::d3d11::seal::tests::nova_what_seals_a_window_is_compiled_by_nobody";
			let me = std::process::Command::new(std::env::current_exe().unwrap())
				.args(["--exact", name])
				.env(ALONE, "1")
				.output()
				.unwrap();
			let said = String::from_utf8_lossy(&me.stdout);
			assert!(said.contains("1 passed"), "{said}");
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
		// SAFETY: it only asks.
		let compiler = || unsafe { GetModuleHandleW(w!("d3dcompiler_47.dll")) };
		Seal::new(&device.0.raw.0).unwrap();
		assert!(compiler().is_err(), "the compiler is there");
		for (entry, profile, brought) in [("vs", "vs_5_0", VERTEX), ("ps", "ps_5_0", PIXEL)] {
			let made = fxc::compile(HLSL, entry, profile).unwrap();
			assert!(*made == *brought, "seal-{entry}.bin is to be written anew");
		}
		assert!(compiler().is_ok(), "it does not see the compiler, so this test says nothing");
	}
}
