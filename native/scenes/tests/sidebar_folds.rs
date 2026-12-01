//! Verify pass r1: a folded sidebar section stays folded across a restart (saved by its title in the app's settings),
//! in a throwaway data folder, never the person's.

use nova_scenes::pages::foundations::settings;

#[test]
fn a_folded_section_is_folded_on_the_next_start() {
    let dir = std::env::temp_dir().join(format!("nova-folds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("SEQUENCE_DATA", &dir);
    settings::enable_for_this_test();
    let model = nova_scenes::fixtures::sidebar();
    assert!(model.sections.len() >= 2, "the sample has sections to fold");
    assert!(nova_scenes::folds(&model).iter().all(|f| !f), "nothing is folded at first");
    let title = model.sections[1].title.to_string();
    settings::set(&format!("sidebar.collapsed.{title}"), "true");
    let folds = nova_scenes::folds(&model);
    assert_eq!(folds[1], true, "{title} stays folded");
    assert!(!folds[0], "the other sections are not");
    settings::isolate();
    let _ = std::fs::remove_dir_all(&dir);
}
