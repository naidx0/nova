//! The answer of `talk::sources_tests` in 0.0.10, to lay beside what is built now.

use nova_model::{Body, Ended, Said, Sent, Who, Why};

use super::tests::hears;

const TEXT: &str = "## The ferry to the island\n\nIt leaves every 20 minutes from the old pier, and on Sundays the last one goes at \
    eight in the evening. What it costs is not clear: the harbour says **4 euros**, the town says **6 euros**.\n\n\
    - Bicycles have a place on the lower deck.\n- The old page of the town is gone, and the club shows its page to members alone.\n\
    - A night boat is said to be planned.";

/// The same question and the same answer as in the test of this name on `naid/sources`. Here an agent hears of no number, so its
/// answer has none. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn photos_of_an_answer_with_its_sources() {
    let mut s = super::tests::talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    crate::nova::WALL.set(Some(60_000));
    let ended = Ended { why: Why::Done, took: 34_000, ..Ended::default() };
    let asked = Said {
        by: Who::Me,
        text: "When does the ferry go, and what does it cost?".into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    };
    hears(&mut s, [Body::Said(asked), Body::Words { text: TEXT.into(), done: true }, Body::Ended(ended)]);
    s.over_nothing();
    for look in ["night", "ultra"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.shots(&format!("answer-rest-{look}"), &[(1440.0, 900.0), (860.0, 900.0), (400.0, 900.0)], 600.0);
    }
    crate::nova::WALL.set(None);
}
