// Single integration test binary so Cargo links one GPUI executable instead of one per file.
// New test files in this folder must be added here (or as [[test]] in Cargo.toml); the guard test below enforces it.

#[path = "bot_pose_fixture.rs"]
mod bot_pose_fixture;
#[path = "brand_corners.rs"]
mod brand_corners;
#[path = "brand_icons.rs"]
mod brand_icons;
#[path = "brand_motion.rs"]
mod brand_motion;
#[path = "brand_space.rs"]
mod brand_space;
#[path = "brand_type.rs"]
mod brand_type;
#[path = "build_script.rs"]
mod build_script;
#[path = "button.rs"]
mod button;
#[path = "code_chips.rs"]
mod code_chips;
#[path = "continuous_corners.rs"]
mod continuous_corners;
#[path = "controls.rs"]
mod controls;
#[path = "face_stack.rs"]
mod face_stack;
#[path = "file_links.rs"]
mod file_links;
#[path = "infer_list.rs"]
mod infer_list;
#[path = "focus.rs"]
mod focus;
#[path = "fonts.rs"]
mod fonts;
#[path = "frames.rs"]
mod frames;
#[path = "glide.rs"]
mod glide;
#[path = "grey_pill.rs"]
mod grey_pill;
#[path = "one_chat_box.rs"]
mod one_chat_box;
#[path = "one_popup_shell.rs"]
mod one_popup_shell;
#[path = "hairline_cards.rs"]
mod hairline_cards;
#[path = "hand_corners.rs"]
mod hand_corners;
#[path = "hover.rs"]
mod hover;
#[cfg(target_os = "macos")]
#[path = "inline_code_size.rs"]
mod inline_code_size;
#[cfg(target_os = "macos")]
#[path = "inter_weights.rs"]
mod inter_weights;
#[path = "item_row.rs"]
mod item_row;
#[path = "key_ring_position.rs"]
mod key_ring_position;
#[path = "metal_shaders.rs"]
mod metal_shaders;
#[path = "no_shadow_ring.rs"]
mod no_shadow_ring;
#[path = "quiet_text.rs"]
mod quiet_text;
#[path = "resize_edge.rs"]
mod resize_edge;
#[path = "rev1244.rs"]
mod rev1244;
#[path = "rev1267_review.rs"]
mod rev1267_review;
#[path = "section_heads.rs"]
mod section_heads;
#[path = "secure_field_zeroes.rs"]
mod secure_field_zeroes;
#[path = "segments.rs"]
mod segments;
#[path = "shared_mark.rs"]
mod shared_mark;
#[path = "shimmer.rs"]
mod shimmer;
#[path = "state_icon.rs"]
mod state_icon;
#[path = "toast_exit_slot.rs"]
mod toast_exit_slot;
#[path = "ui_pass_atoms.rs"]
mod ui_pass_atoms;

#[test]
fn every_test_file_is_registered() {
    let registered: std::collections::BTreeSet<&str> = [
        "bot_pose_fixture.rs",
        "brand_corners.rs",
        "brand_icons.rs",
        "brand_motion.rs",
        "brand_space.rs",
        "brand_type.rs",
        "build_script.rs",
        "button.rs",
        "code_chips.rs",
        "continuous_corners.rs",
        "controls.rs",
        "face_stack.rs",
        "file_links.rs",
        "infer_list.rs",
        "focus.rs",
        "fonts.rs",
        "frames.rs",
        "glide.rs",
        "grey_pill.rs",
        "hairline_cards.rs",
        "hand_corners.rs",
        "hover.rs",
        "inline_code_size.rs",
        "integration.rs",
        "inter_weights.rs",
        "item_row.rs",
        "key_ring_position.rs",
        "metal_shaders.rs",
        "no_shadow_ring.rs",
        "one_chat_box.rs",
        "one_popup_shell.rs",
        "quiet_text.rs",
        "resize_edge.rs",
        "rev1244.rs",
        "rev1267_review.rs",
        "section_heads.rs",
        "secure_field_zeroes.rs",
        "segments.rs",
        "shared_mark.rs",
        "shimmer.rs",
        "state_icon.rs",
        "toast_exit_slot.rs",
        "ui_pass_atoms.rs",
        "yes_no.rs",
    ]
    .into_iter()
    .collect();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("read tests/") {
        let name = entry
            .expect("dir entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        if name.ends_with(".rs") && !registered.contains(name.as_str()) {
            missing.push(name);
        }
    }
    assert!(missing.is_empty(), "unregistered test file(s) in tests/ (add to tests/integration.rs or Cargo.toml): {missing:?}");
}
#[path = "yes_no.rs"]
mod yes_no;
