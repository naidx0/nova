//! What the kit's list does when two rows have one name, and when none have.

use stencil_ui::{Document, ItemSelection, NodeId, Tag};

/// Rows of 40 px in a page of 200, by the names that they have. It is scrolled, and drawn again each time.
fn scrolls(names: &[u64]) {
    let mut doc = Document::new();
    doc.set_viewport(400.0, 300.0, 1.0);
    let root = doc.body();
    doc.add_sheet("t", ".s { height: 200px; overflow-y: auto; width: 300px; } .r { height: 40px; }");
    let (scroll, list) = (doc.create(Tag::Div), doc.create(Tag::Div));
    doc.add_class(scroll, "s");
    doc.append(root, scroll);
    doc.append(scroll, list);
    doc.sync_items(list, ItemSelection::Stored, names.iter().map(|it| (*it, 0)), |_, _| 40.0);
    doc.set_item_overscan(list, 0);
    let bind = |doc: &mut Document| {
        doc.rect(scroll);
        doc.bind_item_rows(list, |doc, _, _, old: Option<NodeId>| {
            old.unwrap_or_else(|| {
                let it = doc.create(Tag::Div);
                doc.add_class(it, "r");
                it
            })
        });
    };
    for y in (0..names.len() * 40).step_by(20).chain((0..names.len() * 40).step_by(20).rev()) {
        doc.set_scroll(scroll, 0.0, y as f32);
        bind(&mut doc);
        bind(&mut doc);
    }
}

#[test]
fn rows_of_other_names_go_by() {
    scrolls(&(0..40).collect::<Vec<_>>());
}

#[test]
#[should_panic(expected = "mounted row")]
fn two_rows_of_one_name_end_the_window() {
    let mut names: Vec<_> = (0..40).collect();
    names[20] = 12;
    scrolls(&names);
}

#[test]
fn a_second_one_gets_a_name_of_its_own() {
    let mut names: Vec<_> = (0..40).collect();
    (names[20], names[21]) = (12, 12);
    let own: Vec<_> = crate::once::once(names.iter().map(|it| (*it, 7))).collect();
    assert!(own[..20].iter().zip(&names).all(|(own, was)| *own == (*was, 7)), "the first keeps it: {own:?}");
    scrolls(&own.iter().map(|it| it.0).collect::<Vec<_>>());
}
