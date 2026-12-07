//! 3D models in the pane (the preview pane renders video, 3D and data, side by side with the
//! chat). A glb or glTF file is read here with no new dependency: the default scene's meshes (triangle primitives, node
//! transforms applied), flat-shaded with a z-buffer into an image in the theme's accent, and turned by dragging.
//! Bounded: at most `MAX_TRIS` triangles are drawn, every accessor is range-checked, and a bad file is a notice.

use std::sync::{Arc, Mutex};

use gpui::{div, img, AnyElement, App, Entity, ImageSource, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderImage, Styled, Window};
use nova_kit::typeface::SEP;
use nova_kit::{u, ActiveTheme};
use serde_json::Value;

use super::data::Workspace;
use super::widgets::{notice, TEXT13};
use super::{tokens, update, PaneState};

/// The most triangles a model draws (a larger one draws its first `MAX_TRIS`, and says so).
pub const MAX_TRIS: usize = 400_000;
/// The view's size in the pane, in points; the image is drawn at 2x.
pub const VIEW_W: f32 = 560.0;
pub const VIEW_H: f32 = 420.0;
/// The resting turn: a three-quarter view from a little above.
pub const REST: (f32, f32) = (-0.6, 0.35);

/// A model's triangles in world space.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Mesh {
    pub pos: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
    /// Triangles the file had past `MAX_TRIS`.
    pub dropped: usize,
}

type M4 = [f32; 16];
const ID: M4 = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

fn mul(a: &M4, b: &M4) -> M4 {
    // Column-major, as glTF writes them.
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

fn apply(m: &M4, p: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r])
}

fn floats(v: &Value, n: usize) -> Option<Vec<f32>> {
    let a = v.as_array()?;
    (a.len() == n).then(|| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
}

/// A node's local matrix: its `matrix`, else translation * rotation * scale.
fn local(node: &Value) -> M4 {
    if let Some(m) = floats(&node["matrix"], 16) {
        return m.try_into().unwrap_or(ID);
    }
    let t = floats(&node["translation"], 3).unwrap_or(vec![0.0; 3]);
    let q = floats(&node["rotation"], 4).unwrap_or(vec![0.0, 0.0, 0.0, 1.0]);
    let s = floats(&node["scale"], 3).unwrap_or(vec![1.0; 3]);
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let r = [
        1. - 2. * (y * y + z * z), 2. * (x * y + z * w), 2. * (x * z - y * w), 0.,
        2. * (x * y - z * w), 1. - 2. * (x * x + z * z), 2. * (y * z + x * w), 0.,
        2. * (x * z + y * w), 2. * (y * z - x * w), 1. - 2. * (x * x + y * y), 0.,
        0., 0., 0., 1.,
    ];
    let mut m = r;
    for c in 0..3 {
        for k in 0..3 {
            m[c * 4 + k] *= s[c];
        }
    }
    m[12] = t[0];
    m[13] = t[1];
    m[14] = t[2];
    m
}

fn b64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        acc = acc << 6 | val(c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// Reads a glb (binary) or glTF (JSON) model. `sibling` reads a buffer the glTF names by a relative uri.
pub fn load(bytes: &[u8], sibling: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Mesh, String> {
    let (doc, bin): (Value, Option<&[u8]>) = if bytes.starts_with(b"glTF") {
        let word = |i: usize| bytes.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
        let json_len = word(12).ok_or("A cut-off glb header")?;
        let json = bytes.get(20..20 + json_len).ok_or("A cut-off glb JSON chunk")?;
        let doc = serde_json::from_slice(json).map_err(|e| format!("Not a glTF document: {e}"))?;
        let at = 20 + json_len;
        let bin = word(at).and_then(|n| bytes.get(at + 8..at + 8 + n));
        (doc, bin)
    } else {
        (serde_json::from_slice(bytes).map_err(|e| format!("Not a glTF document: {e}"))?, None)
    };
    let buffers: Vec<Vec<u8>> = doc["buffers"]
        .as_array()
        .map(|bs| {
            bs.iter()
                .enumerate()
                .map(|(i, b)| match b["uri"].as_str() {
                    Some(uri) if uri.starts_with("data:") => uri.split_once(",").and_then(|(_, d)| b64(d)).unwrap_or_default(),
                    Some(uri) => sibling(uri).unwrap_or_default(),
                    None if i == 0 => bin.map(<[u8]>::to_vec).unwrap_or_default(),
                    None => Vec::new(),
                })
                .collect()
        })
        .unwrap_or_default();
    // An accessor's elements as f32 rows of `n` (VEC3 positions) or u32 indices (n = 1).
    let read = |a: usize, n: usize| -> Option<Vec<f32>> {
        let acc = &doc["accessors"][a];
        let count = acc["count"].as_u64()? as usize;
        let view = &doc["bufferViews"][acc["bufferView"].as_u64()? as usize];
        let buf = buffers.get(view["buffer"].as_u64()? as usize)?;
        let ct = acc["componentType"].as_u64()?;
        let size = match ct {
            5126 | 5125 => 4,
            5123 => 2,
            5121 => 1,
            _ => return None,
        };
        let stride = view["byteStride"].as_u64().map(|s| s as usize).unwrap_or(size * n);
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let end = start.checked_add(stride.checked_mul(count.saturating_sub(1))?)?.checked_add(size * n)?;
        if count == 0 || end > buf.len() || end > start + view["byteLength"].as_u64()? as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize {
            return (count == 0).then(Vec::new);
        }
        let mut out = Vec::with_capacity(count * n);
        for e in 0..count {
            for k in 0..n {
                let o = start + e * stride + k * size;
                let b = &buf[o..o + size];
                out.push(match ct {
                    5126 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                    5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
                    5123 => u16::from_le_bytes([b[0], b[1]]) as f32,
                    _ => b[0] as f32,
                });
            }
        }
        Some(out)
    };
    let mut mesh = Mesh::default();
    let add = |m: usize, world: &M4, mesh: &mut Mesh| {
        for p in doc["meshes"][m]["primitives"].as_array().into_iter().flatten() {
            if p["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let Some(pos) = p["attributes"]["POSITION"].as_u64().and_then(|a| read(a as usize, 3)) else { continue };
            let base = mesh.pos.len() as u32;
            let nv = pos.len() / 3;
            mesh.pos.extend(pos.as_chunks::<3>().0.iter().map(|c| apply(world, [c[0], c[1], c[2]])));
            let idx: Vec<u32> = match p["indices"].as_u64() {
                Some(a) => read(a as usize, 1).unwrap_or_default().into_iter().map(|i| i as u32).collect(),
                None => (0..nv as u32).collect(),
            };
            for t in idx.as_chunks::<3>().0 {
                if t.iter().any(|&i| i as usize >= nv) {
                    continue;
                }
                if mesh.tris.len() >= MAX_TRIS {
                    mesh.dropped += 1;
                    continue;
                }
                mesh.tris.push([base + t[0], base + t[1], base + t[2]]);
            }
        }
    };
    // The default scene's node trees (else every root node), each node's mesh under its parents' transforms. A
    // depth cap stops a cyclic file.
    let nodes = doc["nodes"].as_array().cloned().unwrap_or_default();
    let scene = doc["scene"].as_u64().unwrap_or(0) as usize;
    let roots: Vec<usize> = match doc["scenes"][scene]["nodes"].as_array() {
        Some(r) => r.iter().filter_map(|n| n.as_u64().map(|n| n as usize)).collect(),
        None => (0..nodes.len()).collect(),
    };
    let mut stack: Vec<(usize, M4, usize)> = roots.into_iter().map(|n| (n, ID, 0)).collect();
    while let Some((n, parent, depth)) = stack.pop() {
        let Some(node) = nodes.get(n) else { continue };
        if depth > 32 {
            continue;
        }
        let world = mul(&parent, &local(node));
        if let Some(m) = node["mesh"].as_u64() {
            add(m as usize, &world, &mut mesh);
        }
        for c in node["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            stack.push((c as usize, world, depth + 1));
        }
    }
    if nodes.is_empty() {
        for m in 0..doc["meshes"].as_array().map_or(0, Vec::len) {
            add(m, &ID, &mut mesh);
        }
    }
    if mesh.tris.is_empty() {
        return Err("No triangles to draw".into());
    }
    Ok(mesh)
}

/// The model turned by (yaw, pitch) and fitted into a `w` x `h` image, flat-shaded in `ink` on a clear ground, RGBA.
pub fn render(mesh: &Mesh, (yaw, pitch): (f32, f32), w: usize, h: usize, ink: [u8; 3]) -> Vec<u8> {
    let mut px = vec![0u8; w * h * 4];
    let mut zb = vec![f32::NEG_INFINITY; w * h];
    let (lo, hi) = mesh.pos.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| ([0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k]))));
    let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
    let radius = [0, 1, 2].map(|k| hi[k] - lo[k]).iter().map(|d| d * d).sum::<f32>().sqrt() / 2.0;
    let s = 0.92 * (w.min(h) as f32 / 2.0) / radius.max(1e-6);
    let ((sy, cy), (sp, cp)) = (yaw.sin_cos(), pitch.sin_cos());
    let v: Vec<[f32; 3]> = mesh
        .pos
        .iter()
        .map(|p| {
            let (x, y, z) = (p[0] - c[0], p[1] - c[1], p[2] - c[2]);
            let (x1, z1) = (cy * x + sy * z, -sy * x + cy * z);
            let (y2, z2) = (cp * y - sp * z1, sp * y + cp * z1);
            [w as f32 / 2.0 + s * x1, h as f32 / 2.0 - s * y2, z2]
        })
        .collect();
    let light = {
        let l = [-0.35f32, 0.55, 0.75];
        let n = l.iter().map(|x| x * x).sum::<f32>().sqrt();
        l.map(|x| x / n)
    };
    for t in &mesh.tris {
        let [a, b, cc] = t.map(|i| v[i as usize]);
        // The face normal in view space (screen y points down, so it is flipped back).
        // Depth is in model units, x and y in pixels: scale it by `s` too, or every face reads as facing the viewer.
        let (e1, e2) = ([b[0] - a[0], a[1] - b[1], s * (b[2] - a[2])], [cc[0] - a[0], a[1] - cc[1], s * (cc[2] - a[2])]);
        let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
        let len = n.iter().map(|x| x * x).sum::<f32>().sqrt();
        if len == 0.0 {
            continue;
        }
        let lit = ((n[0] * light[0] + n[1] * light[1] + n[2] * light[2]) / len).abs();
        let k = 0.32 + 0.68 * lit;
        let col = ink.map(|x| (x as f32 * k).round().min(255.0) as u8);
        let area = (b[0] - a[0]) * (cc[1] - a[1]) - (b[1] - a[1]) * (cc[0] - a[0]);
        if area.abs() < 1e-9 {
            continue;
        }
        let x0 = a[0].min(b[0]).min(cc[0]).floor().max(0.0) as usize;
        let x1 = (a[0].max(b[0]).max(cc[0]).ceil() as usize).min(w.saturating_sub(1));
        let y0 = a[1].min(b[1]).min(cc[1]).floor().max(0.0) as usize;
        let y1 = (a[1].max(b[1]).max(cc[1]).ceil() as usize).min(h.saturating_sub(1));
        if a[0].max(b[0]).max(cc[0]) < 0.0 || a[1].max(b[1]).max(cc[1]) < 0.0 {
            continue;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px_, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((b[0] - px_) * (cc[1] - py) - (b[1] - py) * (cc[0] - px_)) / area;
                let w1 = ((cc[0] - px_) * (a[1] - py) - (cc[1] - py) * (a[0] - px_)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * a[2] + w1 * b[2] + w2 * cc[2];
                let i = y * w + x;
                if z > zb[i] {
                    zb[i] = z;
                    px[i * 4..i * 4 + 4].copy_from_slice(&[col[0], col[1], col[2], 255]);
                }
            }
        }
    }
    px
}

/// The last model read and the last frame drawn, so a repaint at rest costs nothing.
type Frame = ((String, i32, i32, u32), Arc<RenderImage>);
type Loaded = (String, Arc<Result<Mesh, String>>);
static MESH: Mutex<Option<Loaded>> = Mutex::new(None);
static FRAME: Mutex<Option<Frame>> = Mutex::new(None);

/// The turn of the last frame drawn, to a hundredth of a radian (a scene test reads what a drag did).
pub fn last_turn() -> Option<(f32, f32)> {
    FRAME.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|((_, y, p, _), _)| (*y as f32 / 100.0, *p as f32 / 100.0))
}

#[cfg(test)]
pub(crate) fn last_frame_image() -> Option<Arc<RenderImage>> {
    FRAME.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, img)| img.clone())
}

fn mesh_of(ws: &dyn Workspace, file: &str) -> Arc<Result<Mesh, String>> {
    let mut m = MESH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, v)) = m.as_ref() {
        if k == file {
            return v.clone();
        }
    }
    let dir = file.rsplit_once('/').map_or("", |(d, _)| d);
    let loaded = ws.read(file).map_err(|e| format!("Cannot read {file}: {e}")).and_then(|b| {
        load(&b, &|uri| ws.read(&if dir.is_empty() { uri.to_string() } else { format!("{dir}/{uri}") }).ok())
    });
    let v = Arc::new(loaded);
    *m = Some((file.to_string(), v.clone()));
    v
}

/// Releases the cached 3D model render from RAM and `window`'s GPU sprite atlas.
pub(crate) fn release_images(window: &mut Window) {
    if let Some((_, old)) = FRAME.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = window.drop_image(old);
    }
}

fn frame_of(file: &str, mesh: &Mesh, turn: (f32, f32), ink: gpui::Hsla) -> (Arc<RenderImage>, Option<Arc<RenderImage>>) {
    let rgba = gpui::Rgba::from(ink);
    let ink8 = [rgba.r, rgba.g, rgba.b].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    let key = (file.to_string(), (turn.0 * 100.0) as i32, (turn.1 * 100.0) as i32, u32::from_le_bytes([ink8[0], ink8[1], ink8[2], 0]));
    let mut f = FRAME.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, img)) = f.as_ref() {
        if *k == key {
            return (img.clone(), None);
        }
    }
    let (w, h) = ((VIEW_W * 2.0) as usize, (VIEW_H * 2.0) as usize);
    let mut px = render(mesh, turn, w, h, ink8);
    // GPUI's RenderImage is BGRA.
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(w as u32, h as u32, px).expect("w * h * 4 bytes");
    let img = Arc::new(RenderImage::new(vec![image::Frame::new(buf)]));
    let replaced = f.replace((key, img.clone())).map(|(_, old)| old);
    (img, replaced)
}

/// The pane's 3D view: the model on the well, its size under it, turned by dragging (a double-click rests it).
pub fn view(st: &Entity<PaneState>, ws: &dyn Workspace, file: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let mesh = mesh_of(ws, file);
    let mesh = match mesh.as_ref() {
        Ok(m) => m,
        Err(e) => return notice(e.clone(), cx).bg(s.well).into_any_element(),
    };
    let turn = st.read(cx).model_turn;
    let (image, replaced) = frame_of(file, mesh, turn, t.primary);
    if let Some(old) = replaced {
        let _ = window.drop_image(old);
    }
    let (down, moved, rest) = (st.clone(), st.clone(), st.clone());
    let stats = format!(
        "{} triangles{SEP}{} vertices{}{SEP}drag to turn",
        group(mesh.tris.len()),
        group(mesh.pos.len()),
        if mesh.dropped > 0 { format!(" (first {} drawn)", group(MAX_TRIS)) } else { String::new() }
    );
    div()
        .size_full()
        .bg(s.well)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("model-view")
                .debug_selector(|| "model-view".into())
                .w(u(VIEW_W))
                .h(u(VIEW_H))
                .cursor_grab()
                .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                    let p = e.position;
                    if e.click_count >= 2 {
                        update(&rest, w, cx, |s| (s.model_turn, s.model_drag) = (REST, None));
                    } else {
                        update(&down, w, cx, |s| s.model_drag = Some((f32::from(p.x), f32::from(p.y))));
                    }
                })
                .on_mouse_up(MouseButton::Left, {
                    let st = st.clone();
                    move |_, w, cx| update(&st, w, cx, |s| s.model_drag = None)
                })
                .on_mouse_move(move |e, w, cx| {
                    let Some((x0, y0)) = moved.read(cx).model_drag else { return };
                    if e.pressed_button != Some(MouseButton::Left) {
                        return update(&moved, w, cx, |s| s.model_drag = None);
                    }
                    let (x, y) = (f32::from(e.position.x), f32::from(e.position.y));
                    update(&moved, w, cx, |s| {
                        s.model_turn = turned(s.model_turn, x - x0, y - y0);
                        s.model_drag = Some((x, y));
                    });
                })
                .child(img(ImageSource::Render(image)).size_full()),
        )
        .child(div().mt(u(12.)).debug_selector(|| "model-stats".into()).child(nova_kit::typeface::parted(stats, TEXT13, t.text2)))
        .into_any_element()
}

/// A drag of (dx, dy) points turns the model a quarter turn per 180 points; pitch stops short of straight up or down.
pub fn turned((yaw, pitch): (f32, f32), dx: f32, dy: f32) -> (f32, f32) {
    let k = std::f32::consts::FRAC_PI_2 / 180.0;
    (yaw + dx * k, (pitch + dy * k).clamp(-1.4, 1.4))
}

fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit cube as a glTF with an embedded base64 buffer, its node moved by (10, 0, 0).
    fn cube_gltf() -> Vec<u8> {
        let p: [[f32; 3]; 8] = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]];
        let i: [u16; 36] = [0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 3, 7, 6, 3, 6, 2, 0, 4, 7, 0, 7, 3, 1, 2, 6, 1, 6, 5];
        let mut bin: Vec<u8> = p.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
        bin.extend(i.iter().flat_map(|x| x.to_le_bytes()));
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let enc: String = bin.chunks(3).flat_map(|c| {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            (0..4).map(move |k| if k <= c.len() { A[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' })
        }).collect();
        serde_json::json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0, "translation": [10, 0, 0]}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
            "buffers": [{"byteLength": bin.len(), "uri": format!("data:application/octet-stream;base64,{enc}")}],
            "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 96}, {"buffer": 0, "byteOffset": 96, "byteLength": 72}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 8, "type": "VEC3"}, {"bufferView": 1, "componentType": 5123, "count": 36, "type": "SCALAR"}]
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn a_gltf_cube_loads_with_its_node_transform() {
        let m = load(&cube_gltf(), &|_| None).expect("the cube loads");
        assert_eq!((m.pos.len(), m.tris.len(), m.dropped), (8, 12, 0));
        assert!(m.pos.iter().all(|p| (10.0..=11.0).contains(&p[0])), "the node's translation is applied: {:?}", m.pos[0]);
    }

    #[test]
    fn the_same_cube_as_a_glb_loads_the_same() {
        let gltf: Value = serde_json::from_slice(&cube_gltf()).unwrap();
        let uri = gltf["buffers"][0]["uri"].as_str().unwrap();
        let bin = b64(uri.split_once(',').unwrap().1).unwrap();
        let mut doc = gltf.clone();
        doc["buffers"][0] = serde_json::json!({"byteLength": bin.len()});
        let mut json = doc.to_string().into_bytes();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let mut b = Vec::new();
        b.extend(b"glTF");
        b.extend(2u32.to_le_bytes());
        b.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
        b.extend((json.len() as u32).to_le_bytes());
        b.extend(b"JSON");
        b.extend(&json);
        b.extend((bin.len() as u32).to_le_bytes());
        b.extend(b"BIN\0");
        b.extend(&bin);
        assert_eq!(load(&b, &|_| None), load(&cube_gltf(), &|_| None));
    }

    #[test]
    fn bad_files_are_errors_not_panics() {
        for bad in [&b""[..], b"glTF", b"glTF\x02\0\0\0\xff\xff\xff\xff\xff\xff\xff\xffJSON", b"{}", b"{\"meshes\":[{\"primitives\":[{\"attributes\":{\"POSITION\":9}}]}]}", b"not json"] {
            assert!(load(bad, &|_| None).is_err(), "{:?}", String::from_utf8_lossy(bad));
        }
        // An index past the vertices is skipped, not read.
        let mut doc: Value = serde_json::from_slice(&cube_gltf()).unwrap();
        doc["accessors"][0]["count"] = 4.into();
        let m = load(doc.to_string().as_bytes(), &|_| None).unwrap();
        assert!(m.tris.iter().flatten().all(|&i| i < 4), "only triangles inside the 4 vertices: {}", m.tris.len());
    }

    #[test]
    fn the_render_fills_the_middle_and_leaves_the_corners_clear() {
        let m = load(&cube_gltf(), &|_| None).unwrap();
        let px = render(&m, REST, 200, 150, [11, 99, 189]);
        let at = |x: usize, y: usize| px[(y * 200 + x) * 4 + 3];
        assert_eq!(at(100, 75), 255, "the cube covers the centre");
        assert_eq!((at(0, 0), at(199, 0), at(0, 149), at(199, 149)), (0, 0, 0, 0), "the corners are the ground");
        // Faces facing different ways shade differently (it reads as a solid, not a silhouette).
        // The three-quarter view shows three faces of the cube, each lit differently and clearly apart.
        let shades: std::collections::BTreeSet<u8> = px.as_chunks::<4>().0.iter().filter(|p| p[3] == 255).map(|p| p[2]).collect();
        let (lo, hi) = (*shades.first().unwrap(), *shades.last().unwrap());
        assert!(shades.len() >= 3 && hi - lo >= 40, "three face shades at least 40 apart: {shades:?}");
        assert_ne!(render(&m, turned(REST, 90.0, 0.0), 200, 150, [11, 99, 189]), px, "a drag turns it");
    }
}
