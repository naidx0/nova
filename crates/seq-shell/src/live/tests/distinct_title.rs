use super::*;

/// Two Pilots asked for "Open items" open two side threads that read apart; the first keeps the
/// task's own words, a settled (archived) one frees the name, and a side thread no Pilot opened keeps its title.
#[test]
fn two_pilots_asked_for_the_same_thing_get_distinct_side_threads() {
    let s = Store::memory_db().unwrap();
    let first = distinct_title(&s, "Open items".into(), Some("Shipper"));
    assert_eq!(first, "Open items");
    let id = s.create_thread(&first, "claude", None).unwrap();
    assert_eq!(
        distinct_title(&s, "Open items".into(), Some("Scout")),
        "Scout: Open items"
    );
    assert_eq!(distinct_title(&s, "Open items".into(), None), "Open items");
    s.set_archived(id, true, sequence_core::store::ArchiveSource::Menu)
        .unwrap();
    assert_eq!(
        distinct_title(&s, "Open items".into(), Some("Scout")),
        "Open items"
    );
}
