//! A 3D file on its stage: a hand turns it, the wheel brings it nearer, a double press puts it back. The stage, its light
//! and the reading of the files are those of the kit.

use nova_model::ThingId;
use stencil_math::Vec3;
use stencil_mesh::{Mesh, Part, Primitive};
use stencil_model::{ModelStage, Wheel, build};
use stencil_ui::color::Rgba8;
use stencil_ui::{Document, NodeId, ui};

use super::read::{Got, Solid};
use super::{Files, body_id};
use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

pub struct Stage {
    thing: ThingId,
    foot: NodeId,
    stage: ModelStage,
    /// What was read last, and whether the grid was away.
    shown: Option<(u64, bool)>,
}

impl Stage {
    pub fn new(doc: &mut Document, at: NodeId, thing: ThingId) -> Self {
        let [mut node, mut foot] = [NodeId::default(); 2];
        ui!(retain doc, at =>
            <div class="file-solid">
                <div ref={&mut node} id={body_id(thing)} class="file-stage" role="img" aria-label="A 3D model. Pull to turn it."></div>
                <div ref={&mut foot} class="file-foot"></div>
            </div>
        );
        let stage = ModelStage::new(Wheel::Capture);
        stage.mount(doc, node);
        Self { thing, foot, stage, shown: None }
    }
}

/// The ground it stands on. Without it the lines are still there and cannot be seen, so the model stays where it is.
fn ground(mesh: &mut Mesh, seen: bool) {
    let Some(b) = mesh.bounds() else { return };
    let size = (b.max - b.min).max(Vec3::splat(f32::EPSILON));
    // A step is 1, 2 or 5 with some noughts, and some ten of them lie under it.
    let about = size.x.max(size.z).max(size.y / 2.0) / 8.0;
    let nought = 10f32.powf(about.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|it| it * nought).find(|it| *it >= about).unwrap_or(about);
    let first = |from: f32| (from / step).floor();
    let last = |to: f32| (to / step).ceil();
    let (x, z) = ((first(b.min.x), last(b.max.x)), (first(b.min.z), last(b.max.z)));
    let count = mesh.positions.len();
    let mut lines = vec![];
    for i in x.0 as i32..=x.1 as i32 {
        lines
            .extend([Vec3::new(i as f32 * step, b.min.y, z.0 * step), Vec3::new(i as f32 * step, b.min.y, z.1 * step)]);
    }
    for i in z.0 as i32..=z.1 as i32 {
        lines
            .extend([Vec3::new(x.0 * step, b.min.y, i as f32 * step), Vec3::new(x.1 * step, b.min.y, i as f32 * step)]);
    }
    let from = mesh.indices.len() as u32;
    mesh.indices.extend((0..lines.len() as u32).map(|i| count as u32 + i));
    let colours = mesh.colors.get_or_insert_with(|| vec![Rgba8::new(255, 255, 255, 255); count]);
    colours.resize(count, Rgba8::new(255, 255, 255, 255));
    colours.extend(lines.iter().map(|_| Rgba8::new(150, 150, 150, if seen { 90 } else { 0 })));
    mesh.normals.resize(count, Vec3::ZERO);
    mesh.normals.extend(lines.iter().map(|_| Vec3::ZERO));
    if let Some(nodes) = &mut mesh.nodes {
        nodes.resize(count + lines.len(), 0);
    }
    mesh.positions.extend(lines);
    let range = from..mesh.indices.len() as u32;
    mesh.parts.push(Part { primitive: Primitive::Lines, range, material: None, mapped: false, scope: 0 });
}

/// A scene brings no sky, and what is smooth in it would mirror the bright room of our stage: a sea would be white. What
/// is of metal has no other colour than what it mirrors, so it stays.
pub fn dull(mesh: &mut Mesh) {
    if mesh.viewpoint.is_some() {
        let all = mesh.materials.iter_mut().filter_map(|it| it.pbr.as_mut());
        all.filter(|it| it.metallic < 0.5).for_each(|it| it.roughness = it.roughness.max(0.6));
    }
}

impl Area for Stage {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, _: &News) {
        let Some(open) = nova.see::<Files>().open.get(&self.thing) else { return };
        let Some(Got::Solid(solid)) = &open.got else { return };
        if self.shown == Some((open.round, open.no_grid)) {
            return;
        }
        self.shown = Some((open.round, open.no_grid));
        let Solid { mesh, textures } = &**solid;
        let mut mesh = mesh.clone();
        dull(&mut mesh);
        ground(&mut mesh, !open.no_grid);
        self.stage.show(doc, Some(build(&mesh, textures)), mesh.viewpoint.clone());
        let (thing, grid, stage) = (self.thing, !open.no_grid, self.stage.clone());
        ui!(retain doc, self.foot =>
            <div class="several file-tools">
                <button class:on={grid} aria-pressed={grid.to_string()} on:click={press(move |n| {
                    let open = n.my::<Files>().open.entry(thing).or_default();
                    open.no_grid = !open.no_grid;
                })}><i:grid class="small"/>"Grid"</button>
                <button on:click={move |doc: &mut Document, _| stage.reset(doc)}>"Reset view"</button>
            </div>
        );
    }
}
