//! A large drawing for tests and pictures: two subjects of a made-up bakery, 41 boxes with a name and much to say about each.
//! Drawn as agents did it before, all in one, and as they do it now, one frame for each part.

use serde_json::{Value, json};
use stencil_canvas::editor::{Editor, End, Make, Measure};
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{Form, Snapshot};

use super::frames;

type Part = (&'static str, &'static [(&'static str, &'static str)]);

pub const BAKERY: [(&str, [Part; 3]); 2] = [
    (
        "How the bakery sells",
        [
            (
                "Order",
                &[
                    (
                        "Counter",
                        "People come in, point at a loaf and pay. What they take goes into the books at once, so the shelf and the list never disagree.",
                    ),
                    (
                        "Telephone",
                        "Somebody writes down what is wanted and for when. Without a time it counts as the next morning, and the caller hears that.",
                    ),
                    (
                        "Order page",
                        "Shows what is baked tomorrow and how much of it is still free. It closes at six in the evening, for the ovens are planned after that, and it says so an hour before.",
                    ),
                    (
                        "Standing orders",
                        "Cafes and schools get the same each day until they say otherwise. A holiday stops them, and the day after they go on.",
                    ),
                    ("Basket", "Holds what somebody chose for two hours. After that it is free for others again."),
                    (
                        "Price list",
                        "One price for each loaf, and a lower one from twenty pieces on. A change counts from the next morning.",
                    ),
                    (
                        "Allergies",
                        "Each loaf names what is in it. Who orders for a school has to tick that they have read it, or the order does not go on.",
                    ),
                ],
            ),
            (
                "Pay",
                &[
                    (
                        "Cash",
                        "Counted at noon and in the evening by two people. What is missing is written down with the hour.",
                    ),
                    (
                        "Card",
                        "The reader asks the bank and waits eight seconds. Without an answer the loaf is still given, and the amount is asked for at night.",
                    ),
                    (
                        "Bill",
                        "For cafes and schools, once a month, with each day on a line of its own. It is due after fourteen days, and a letter comes after twenty.",
                    ),
                    (
                        "Voucher",
                        "A number with a value, sold at the counter. It can be used up in parts, and what is left stands on each slip.",
                    ),
                    ("Refund", "Within two days and without a question, in the way it was paid."),
                    (
                        "Books",
                        "Every sale, refund and bill ends here, in the order it happened. Nothing is ever changed: a mistake gets a line that says so.",
                    ),
                    (
                        "Tax",
                        "Bread to take away has the lower rate, eaten here the higher one. The till asks once, and the answer stands on the slip.",
                    ),
                ],
            ),
            (
                "Bake",
                &[
                    (
                        "Plan for the night",
                        "All orders until six, the standing ones and what the shelf sold on this day last year make one list: how many of each.",
                    ),
                    (
                        "Dough",
                        "Two doughs begin the evening before and one at three in the morning. The list says when each has to be in the bowl.",
                    ),
                    (
                        "Ovens",
                        "Three of them. The large one takes rye first, for it needs the most heat, and rolls go last so that they are warm at six. When one is cold the plan is made again.",
                    ),
                    ("Shelf", "Filled from the back, so that what came first goes first."),
                    (
                        "Flour store",
                        "Counts what each dough takes. Below four sacks an order goes to the mill, and somebody has to say yes to it first.",
                    ),
                    (
                        "Tasting",
                        "One loaf of each kind is cut at half past five. If it is not good, that kind is not sold, and the orders for it hear so.",
                    ),
                    (
                        "What is left",
                        "From five on for half the price. What nobody buys goes to the kitchen of the town, and the books say how much that was.",
                    ),
                ],
            ),
        ],
    ),
    (
        "How the bread gets there",
        [
            (
                "Pack",
                &[
                    (
                        "Crates",
                        "One for each address, the heavy loaves at the bottom. Cakes have a crate of their own that is never put under another.",
                    ),
                    ("Labels", "Name, street, hour and what is in it. The number leads back to the order."),
                    (
                        "Cold room",
                        "Only cakes and butter wait here, and at most until ten. A lamp at the door says when something has been in there too long.",
                    ),
                    (
                        "Second look",
                        "Somebody else than who packed it reads the label aloud and counts. That takes a minute and saves a second ride.",
                    ),
                    (
                        "Loading",
                        "The last address goes in first. When two are in one street, they stand beside each other, and the driver gets a plan of it.",
                    ),
                    (
                        "Deposit",
                        "Each crate costs three until it is back. Cafes pay it with the bill, and all others when they get the bread.",
                    ),
                ],
            ),
            (
                "Ride",
                &[
                    (
                        "Route",
                        "Made at half past five from all that is packed. An hour that was promised counts more than a short way, and schools come first.",
                    ),
                    (
                        "Cargo bike",
                        "For all within three kilometres. It takes twelve crates, and in the old town it is there before any van.",
                    ),
                    (
                        "Van",
                        "For what is farther away or more than twelve crates. It is charged at night, and one ride needs a third of that.",
                    ),
                    (
                        "Driver",
                        "Has the plan on the telephone and presses once at each door. Everybody who waits sees how many stops are left before theirs.",
                    ),
                    ("Weather", "In snow or storm the bike stays, and the van goes twice."),
                    (
                        "Late",
                        "When it gets more than a quarter of an hour late, all that wait for it hear so with the new time, before they ask.",
                    ),
                    (
                        "Breakdown",
                        "The other one takes over what is still in there. A list says who is near, and which bread has to go again.",
                    ),
                ],
            ),
            (
                "Arrive",
                &[
                    (
                        "At the door",
                        "The driver rings, waits two minutes and hands it over. Who wants no bell writes that into the order once, and it stays so.",
                    ),
                    ("Signature", "Only from cafes and schools, for their bill needs it. All others get a letter."),
                    (
                        "Nobody there",
                        "It goes to the neighbour who is named in the order, or back to the shop. There it waits until the evening, already paid.",
                    ),
                    (
                        "Something is wrong",
                        "A picture and two words are enough. The money is back the same day, and the baker sees the picture the next morning.",
                    ),
                    (
                        "Empty crates",
                        "Go along on the next ride. The number on each says whose it was, and the deposit comes back by itself.",
                    ),
                    (
                        "Letter",
                        "Says that it is there, where it stands and what it cost. One press orders the same again for next week.",
                    ),
                    ("Thanks", "After the tenth order there is a cake in it, with a card from who baked it."),
                ],
            ),
        ],
    ),
];

/// As it was drawn before: every box as large as the next, with all of its words in one, by hand, and one subject under the
/// other. 86 shapes.
pub fn before(m: &mut dyn Measure) -> Snapshot {
    let mut it = Editor::new(Snapshot::default(), 5);
    let mut all = it.batch(m);
    let mut top = 0.0;
    for (subject, parts) in BAKERY {
        let boxes: Vec<_> = parts.iter().flat_map(|it| it.1).collect();
        let high = boxes.len().div_ceil(5) as f64 * 430.0 + 40.0;
        frames::adds(&mut all, DRect::new(0.0, top, 2300.0, high), subject).unwrap();
        let mut last = None;
        for (n, (name, about)) in boxes.into_iter().enumerate() {
            let (x, y) = ((n % 5) as f64 * 456.0 + 38.0, top + (n / 5) as f64 * 430.0 + 80.0);
            let (rect, label) = (DRect::new(x, y, 400.0, 240.0), format!("{name}: {about}"));
            let id = all.add(Make::Geo { form: Form::Rect, rect, label }, &[]).unwrap();
            if let Some(from) = last.replace(id) {
                let (from, to) = (End::Shape(from), End::Shape(id));
                all.add(Make::Arrow { from, to, label: String::new() }, &[]).unwrap();
            }
        }
        top += high + 90.0;
    }
    drop(all);
    it.doc().snapshot()
}

/// The steps of an agent that heard what `canvas.md` says: a frame for each part, side by side, and a name in each box.
pub fn now() -> Vec<Value> {
    let mut steps = vec![];
    for (row, (_, parts)) in BAKERY.iter().enumerate() {
        for (column, (part, boxes)) in parts.iter().enumerate() {
            let at = [column as f64 * 1150.0, row as f64 * 1090.0];
            steps.push(json!({"add": "frame", "at": at, "size": [1000, 940], "words": part}));
            for (n, (name, about)) in boxes.iter().enumerate() {
                let (at, color) = ([40 + n % 3 * 340, 50 + n / 3 * 300], ["blue", "green"][row]);
                steps.push(json!({"add": "box", "id": name, "in": part, "at": at, "words": name, "about": about,
                    "color": color, "fill": "thin"}));
                if n > 0 {
                    steps.push(json!({"add": "arrow", "from": boxes[n - 1].0, "to": name}));
                }
            }
            if column > 0 {
                steps.push(json!({"add": "arrow", "from": parts[column - 1].0, "to": part}));
            }
        }
    }
    steps
}
