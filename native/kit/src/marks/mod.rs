//! Pilot marks, person avatars and workspace logos (docs/redesign/MARKS.md).
//!
//! A pilot mark is the shared face of docs/brand/pilot (#347): three pill slices, the middle
//! carrying two eyes, built from a [`MarkSpec`] and transformed by the modes of #388. Colour and
//! the motion's seed tell pilots apart; the spec's stored shape fields parse for compatibility.
//! The geometry is pure Rust (`geom`, `spec`, `states`, `avatar`, `palette`, `svg`); `paint` is the
//! small GPUI adapter.
//!
//! ```ignore
//! let rig = MarkSpec::from_seed(42).rig();
//! let pose = states::pose(&rig, State::Working, clock_ms(), reduced);
//! ```

pub mod avatar;
pub mod body;
pub mod bot_alloc;
pub mod bot_marks;
pub mod bot_motion;
pub mod geom;
pub mod house;
pub mod notes;
pub mod own;
pub mod paint;
pub mod palette;
pub mod ribbons;
pub mod shapes;
pub mod sketch;
pub mod spec;
pub mod states;
pub mod svg;

#[cfg(test)]
mod body_tests;
#[cfg(test)]
mod crisp_tests;
#[cfg(test)]
mod notes_tests;
#[cfg(test)]
mod ribbons_tests;
#[cfg(test)]
mod sketch_tests;
#[cfg(test)]
mod bot_alloc_tests;
#[cfg(test)]
mod bot_motion_tests;
#[cfg(test)]
mod bot_tests;
#[cfg(test)]
mod export;
#[cfg(test)]
mod rev1092;
pub mod squint;
#[cfg(test)]
mod tests;

pub use avatar::{colour_fill, initials, initials_ink, is_person_colour, person_colour, person_fill, Avatar, Logo, LogoContent};
pub use own::{is_own, own, own_photo, set_own_photo};

/// Owner, Nov 17 ("make it very clear and configurable how it moves"): Settings > General > Pilot motion. Off holds
/// every Pilot in its rest pose, as the OS's Reduce motion does, and the eyes alone show the state.
#[derive(Clone, Copy, Debug, Default)]
pub struct PilotMotionOff(pub bool);
impl gpui::Global for PilotMotionOff {}

/// Sets Pilot motion on or off for every mark.
pub fn set_pilot_motion(on: bool, cx: &mut gpui::App) {
    if cx.try_global::<PilotMotionOff>().map(|g| g.0) != Some(!on) {
        cx.set_global(PilotMotionOff(!on));
    }
}

/// Whether marks hold still: the OS asks for reduced motion, or the person turned Pilot motion off.
pub fn still(cx: &gpui::App) -> bool {
    cx.reduce_motion() || cx.try_global::<PilotMotionOff>().is_some_and(|g| g.0)
}
pub use bot_alloc::{allocate_bot, allocate_look, hired_mark, look_of, next_free_design, next_free_shape, pair_of, seed_of, seed_with, shape_of, stored_colour, swatch_of_colour, wearing, BOT_PAIRS, LOOK_SEEDS, OFFERED_COLOURS, PILOT_COLOURS, WEARS};
pub use shapes::Shape;
pub use bot_marks::{bot, bot_svg, BotDesign, BotEl, BotEye, BotGeom};
pub use bot_motion::{
    blend_poses, bot_pose, bot_pose_blended, bot_seed, live_pose, mood_of, mood_pose, BotPose, BotState, EyeShape, Next, HAPPY_MS, MOOD_MS,
};
pub use paint::{pilot, clock_ms, frozen, person, person_disc, workspace, BotMark};
pub use palette::{pilot_swatches, Swatch, PALETTE};
pub use spec::{
    allocate, distance, preset, presets, team, Family, MarkSpec, Pattern, Preset, Rig, Slice,
    Weight,
};
pub use states::{pose, Pose, State};
