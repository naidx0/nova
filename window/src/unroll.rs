//! What comes and goes under the one that was pressed. Its place opens and closes a bit in every picture, and what stands
//! below goes along. Pressed again half way it turns round from where it is: it is the same place with the same things in it.
//! A key and whoever wants less motion have it at once. Everything that folds uses this, and a list that holds only what is in
//! sight goes by `glide::along`.

use stencil_ui::{Document, ExitTransition, NodeId, ScrollBehavior, ScrollBlock, ui};

/// Longer than `--unrolls`, so that the last picture is in it.
const LONG: f64 = 220.0;

struct Open(bool);

/// This one is to stay in sight while something in it unrolls, and until when. What goes on top is led there in that time, from
/// where it stood in its list: what closes over it would pull it along much faster.
struct Keeps(NodeId, Option<f64>, ScrollBlock, Option<(NodeId, f32)>);

/// `draws` is asked only for what is open. What closes keeps what it showed until its place has.
pub fn rolls(doc: &mut Document, at: NodeId, open: bool, draws: impl Fn(&mut Document, NodeId) -> NodeId) -> NodeId {
    let node = ui!(retain doc, at =>
        <div class="rolls" class:opens={open}>
            if open { <div class="rolled" exit={ExitTransition::class("bye")}>{|doc: &mut Document, at| draws(doc, at)}</div> }
        </div>
    );
    if doc.state::<Open>(node).is_some_and(|it| it.0 != open) {
        crate::glide::rolled(doc);
    }
    doc.set_state(node, Open(open));
    node
}

/// It was opened near the edge of what one sees: all of it comes into sight as it unrolls.
pub fn keeps(doc: &mut Document, node: NodeId) {
    keeps_at(doc, node, ScrollBlock::Nearest);
}

/// `Start`: there is no room for all of it, and what one opened stands on top.
pub fn keeps_at(doc: &mut Document, node: NodeId, block: ScrollBlock) {
    let root = doc.root();
    let glides = matches!(block, ScrollBlock::Start) && !crate::pace::at_once(doc);
    let list = doc.closest(node, ".scrolls").filter(|_| glides);
    let from = list.map(|list| (list, stands(doc, node, list)));
    doc.set_state(root, Keeps(node, None, block, from));
    if from.is_none() {
        doc.scroll_into_view(node, block);
    }
}

/// Another line is the one to see now.
pub fn lets_go(doc: &mut Document) {
    let root = doc.root();
    doc.take_state::<Keeps>(root);
}

/// With every picture, once everything has its place.
pub fn fit(doc: &mut Document) {
    let (root, now) = (doc.root(), doc.now);
    let Some(it) = doc.state_mut::<Keeps>(root) else { return };
    let (node, until, block, from) = (it.0, *it.1.get_or_insert(now + LONG), it.2, it.3);
    let over = now > until;
    if over || !doc.is_attached(node) {
        doc.take_state::<Keeps>(root);
        // However few pictures there were, what goes on top is there in the end.
        if from.is_none() || !doc.is_attached(node) {
            return;
        }
    }
    let Some((list, from)) = from.filter(|_| !over) else { return doc.scroll_into_view(node, block) };
    let lies = stands(doc, node, list) + doc.node(list).scroll.y;
    doc.scroll_into_view(node, block);
    let (to, left) = (lies - doc.node(list).scroll.y, ((until - now) / LONG) as f32);
    let end = doc.max_scroll(list).y;
    let now = (lies - to - (from - to) * left.powi(2)).clamp(0.0, end.max(0.0));
    doc.scroll_to(list, 0.0, now, ScrollBehavior::Instant);
}

/// How far below the upper edge of its list.
fn stands(doc: &mut Document, node: NodeId, list: NodeId) -> f32 {
    (doc.rect(node).raw().y - doc.rect(list).raw().y) / doc.current_zoom(list)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// How each place moves that says of itself that it is open or not: so many in this file, and by what.
    const FOLDS: [(&str, usize, &str); 42] = [
        ("changes/view.rs", 2, "the list: glide, .ch-rows"),
        ("control/came.rs", 2, "rolls"),
        ("control/differs.rs", 1, "rolls"),
        ("control/itself.rs", 2, "rolls"),
        ("control/letter.rs", 1, "at once: the names under a field are others with each letter that one types"),
        ("control/library.rs", 1, "a stack: its cards come out of it, and the others make room: glide::goes"),
        ("control/memory.rs", 1, "rolls"),
        ("control/looks.rs", 1, "a sheet"),
        ("control/mod.rs", 1, "at once, and its parts come in: in a narrow window they are a row that goes sideways"),
        ("control/roster.rs", 1, "rolls"),
        ("control/row.rs", 1, "rolls"),
        ("control/settings.rs", 1, "rolls"),
        ("control/skills.rs", 1, "rolls"),
        (
            "control/table.rs",
            1,
            "at once: only the lines in sight are built, and `glide` does not know such a list yet",
        ),
        ("files/card.rs", 5, "the talk: Talk::unfolds"),
        ("float/picks.rs", 1, "rolls"),
        ("foot/mod.rs", 1, "a sheet"),
        ("foot/sheet.rs", 1, "rolls"),
        ("fresh/going.rs", 1, "rolls"),
        ("helpers/mod.rs", 1, "rolls"),
        ("left/mod.rs", 4, "rolls, and the list: glide::slide"),
        ("pages/does.rs", 1, "rolls"),
        ("pages/signed.rs", 2, "rolls"),
        ("panes/mod.rs", 1, "a menu"),
        ("plans/view.rs", 3, "the page: glide, .pl-in, and a sheet"),
        ("plans/glass.rs", 2, "rolls, and a sheet"),
        ("reach/mod.rs", 2, "a sheet"),
        ("setup/mod.rs", 1, "rolls"),
        ("shown/card.rs", 2, "it stays as high as it is, and its lines go to their place: glide::goes"),
        ("talk/aside.rs", 1, "one takes the place of the other, and comes in as a question does: `comes`"),
        ("talk/crew.rs", 2, "a sheet"),
        ("talk/going.rs", 1, "a sheet that gets higher: glide"),
        ("talk/head.rs", 1, "a menu"),
        ("talk/models.rs", 3, "rolls, and a sheet"),
        ("talk/passed.rs", 3, "rolls"),
        ("talk/proof.rs", 3, "rolls"),
        ("talk/opened.rs", 5, "rolls, and rows that come: Talk::unfolds"),
        ("talk/rows.rs", 8, "rolls, and rows that come: Talk::unfolds"),
        ("talk/sees.rs", 2, "rolls"),
        ("talk/sources.rs", 2, "rolls"),
        ("top/bundles.rs", 1, "the tabs"),
        ("usage/mod.rs", 2, "rolls"),
    ];

    /// "Everything should be smooth." A place that is not in the table came later, and nobody has said how it moves.
    #[test]
    fn of_all_that_folds_it_is_known_how_it_moves() {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut left, mut found) = (vec![from.clone()], vec![]);
        while let Some(at) = left.pop() {
            for it in std::fs::read_dir(at).unwrap().map(|it| it.unwrap().path()) {
                let name = it.strip_prefix(&from).unwrap().to_string_lossy().replace('\\', "/");
                if it.is_dir() {
                    left.push(it);
                } else if name.ends_with(".rs") && !name.contains("tests") && name != "unroll.rs" {
                    // With the space before it: what only looks for one that is open, `[aria-expanded=true]`, folds nothing.
                    let many = std::fs::read_to_string(&it).unwrap().matches(" aria-expanded=").count();
                    found.extend((many > 0).then_some((name, many)));
                }
            }
        }
        found.sort();
        let mut known: Vec<_> = FOLDS.iter().map(|it| (it.0.to_owned(), it.1)).collect();
        known.sort();
        assert!(found.len() > 20, "it looks at the code: {found:?}");
        assert_eq!(found, known, "say in FOLDS how a new one moves: with `unroll::rolls` where it can");
        // What says that it uses the piece does.
        for (name, _, how) in FOLDS.iter().filter(|it| it.2.starts_with("rolls")) {
            let code = std::fs::read_to_string(from.join(name)).unwrap();
            assert!(code.contains("rolls(doc, at, "), "{name}: {how}");
        }
    }
}
