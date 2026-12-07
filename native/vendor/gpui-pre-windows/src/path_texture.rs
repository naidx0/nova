//! The path intermediate texture's sizes and coordinates (`directx_renderer.rs`), with no Direct3D in it so
//! `native/app/tests/path_texture_footprint.rs` checks it on every platform. Like the Metal renderer's
//! `ensure_path_textures`, the texture covers the largest batch of paths drawn so far, not the window.

/// Paths are rasterized at this many times the window's resolution on each axis and sampled down as they are copied
/// to the drawable (a 2x2 grid per pixel), which antialiases them on every GPU. It replaces 4x MSAA, which an RTX 2060
/// SUPER resolved to one sample per pixel, so paths drew jagged.
pub(crate) const PATH_SUPERSAMPLE: u32 = 2;
/// The texture grows in steps of this many texels a side, so a path that grows a little does not reallocate.
pub(crate) const PATH_TEXTURE_STEP: u32 = 256;
#[cfg(test)]
/// Bytes a texel of the texture takes (BGRA8).
pub(crate) const BYTES_PER_TEXEL: u64 = 4;

/// A rect of whole device pixels on the drawable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The device pixels a batch of paths covers: the union of their clipped bounds (`[x, y, width, height]`), out to whole
/// pixels and inside the drawable. None when the batch is empty or none of it is on screen.
pub(crate) fn batch_rect(bounds: impl IntoIterator<Item = [f32; 4]>, drawable: (u32, u32)) -> Option<PixelRect> {
    let (x0, y0, x1, y1) = bounds.into_iter().fold(None, |acc: Option<(f32, f32, f32, f32)>, [x, y, w, h]| {
        let b = (x, y, x + w, y + h);
        Some(acc.map_or(b, |a| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))))
    })?;
    let x0 = (x0.floor() as i64).max(0);
    let y0 = (y0.floor() as i64).max(0);
    let x1 = (x1.ceil() as i64).min(drawable.0 as i64);
    let y1 = (y1.ceil() as i64).min(drawable.1 as i64);
    (x1 > x0 && y1 > y0).then(|| PixelRect {
        x: x0 as u32,
        y: y0 as u32,
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
    })
}

/// How many texels a side a batch's pixel takes: `PATH_SUPERSAMPLE`, or 1 when that would not fit the device's largest
/// texture.
pub(crate) fn supersample(batch: PixelRect, max_texture: u32) -> u32 {
    if batch.width.max(batch.height).saturating_mul(PATH_SUPERSAMPLE) <= max_texture { PATH_SUPERSAMPLE } else { 1 }
}

/// The texels a batch draws into, from the texture's top left.
pub(crate) fn batch_texels(batch: PixelRect, supersample: u32) -> (u32, u32) {
    (batch.width * supersample, batch.height * supersample)
}

/// The largest the texture ever gets for a drawable: the whole drawable supersampled, within the device's limit.
fn texture_cap(drawable: (u32, u32), max_texture: u32) -> (u32, u32) {
    let cap = |n: u32| n.saturating_mul(PATH_SUPERSAMPLE).min(max_texture);
    (cap(drawable.0), cap(drawable.1))
}

/// The texture a batch needing `need` texels draws into: `current` when it fits, else one rounded up to whole
/// `PATH_TEXTURE_STEP`s and never smaller than `current`, capped at the supersampled drawable.
pub(crate) fn texture_size(
    current: Option<(u32, u32)>,
    need: (u32, u32),
    drawable: (u32, u32),
    max_texture: u32,
) -> (u32, u32) {
    if let Some(have) = current.filter(|have| have.0 >= need.0 && have.1 >= need.1) {
        return have;
    }
    let (w0, h0) = current.unwrap_or((0, 0));
    let (cap_w, cap_h) = texture_cap(drawable, max_texture);
    let up = |n: u32| n.div_ceil(PATH_TEXTURE_STEP) * PATH_TEXTURE_STEP;
    (up(need.0).max(w0).min(cap_w).max(need.0), up(need.1).max(h0).min(cap_h).max(need.1))
}

/// Whether a texture of `current` texels stays after the drawable becomes `drawable`: only while it is no larger than
/// the new drawable supersampled, so a window made smaller gives the memory back.
pub(crate) fn keeps_texture(current: (u32, u32), drawable: (u32, u32), max_texture: u32) -> bool {
    let (cap_w, cap_h) = texture_cap(drawable, max_texture);
    current.0 <= cap_w && current.1 <= cap_h
}

#[cfg(test)]
/// Bytes a texture of `size` texels takes.
pub(crate) fn texture_bytes(size: (u32, u32)) -> u64 {
    size.0 as u64 * size.1 as u64 * BYTES_PER_TEXEL
}

/// The texels to clear before a batch draws, as `[left, top, right, bottom]`; None when the batch fills the texture and
/// clearing all of it is the same.
pub(crate) fn clear_rect(texture: (u32, u32), batch_texels: (u32, u32)) -> Option<[i32; 4]> {
    (batch_texels != texture).then_some([0, 0, batch_texels.0 as i32, batch_texels.1 as i32])
}

/// The path shaders' `PathParams` constant buffer (register b2 in `shaders.hlsl`): 32 bytes, two 16-byte registers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C, align(16))]
pub(crate) struct PathParams {
    /// The batch's top left on the drawable, in device pixels.
    pub origin: [f32; 2],
    /// The batch's size in device pixels: the rasterizing viewport spans it.
    pub target_size: [f32; 2],
    /// Texture coordinates per device pixel: the supersample over the texture's size.
    pub uv_scale: [f32; 2],
    pub _pad: [f32; 2],
}

const _: () = assert!(std::mem::size_of::<PathParams>() == 32);

/// The constants a batch draws with, into a texture of `texture` texels.
pub(crate) fn path_params(batch: PixelRect, supersample: u32, texture: (u32, u32)) -> PathParams {
    let ss = supersample as f32;
    PathParams {
        origin: [batch.x as f32, batch.y as f32],
        target_size: [batch.width as f32, batch.height as f32],
        uv_scale: [ss / texture.0 as f32, ss / texture.1 as f32],
        _pad: [0.0; 2],
    }
}

#[cfg(test)] // the shader math, mirrored for the test; the renderer runs it on the GPU
/// Where the rasterizer puts drawable point `p`, in texels: `path_rasterization_vertex`'s clip-space position, then
/// the viewport transform over `batch_texels`.
pub(crate) fn raster_texel(p: [f32; 2], params: &PathParams, batch_texels: (u32, u32)) -> [f32; 2] {
    let ndc_x = (p[0] - params.origin[0]) / params.target_size[0] * 2.0 - 1.0;
    let ndc_y = (p[1] - params.origin[1]) / params.target_size[1] * -2.0 + 1.0;
    [(ndc_x + 1.0) * 0.5 * batch_texels.0 as f32, (1.0 - ndc_y) * 0.5 * batch_texels.1 as f32]
}

#[cfg(test)] // the shader math, mirrored for the test; the renderer runs it on the GPU
/// The texture coordinate `path_sprite_vertex` samples drawable point `p` at.
pub(crate) fn sample_uv(p: [f32; 2], params: &PathParams) -> [f32; 2] {
    [(p[0] - params.origin[0]) * params.uv_scale[0], (p[1] - params.origin[1]) * params.uv_scale[1]]
}
