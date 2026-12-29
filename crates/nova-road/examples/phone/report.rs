//! A completed reply for the picture walk. One pretend action keeps the answer in one turn.
pub(super) const TITLE: &str = "Last ferry home";
pub(super) const PROMPT: &str = "Why does the last boat disappear at midnight?";

pub(super) fn report() -> String {
    let answer = r#"## The missing sailing

The **00:15 ferry** was still in the timetable. The departures screen dropped it when the date flipped.

I replayed the trip from the north pier. At 23:59 the last boat was sixteen minutes away. One minute later, the next boat on screen was the 06:30 to the island.

## What changed

The port groups the last boat with the previous evening’s service. Our filter checked that label against today’s date, so it hid a boat that was still boarding.

I switched the filter to the scheduled departure time. The port can keep its printed timetable, and the app can show the next boat even if the two dates differ.

## Midnight crossings

- Keep the last boat until it leaves.
- Find the earliest departure.
- Use pier time on the clock.

~~~swift
let next = sailings
    .filter { $0.leaves > now }
    .min { $0.leaves < $1.leaves }
~~~

| At pier | Next boat | Wait |
| --- | --- | --- |
| 23:59 | 00:15 | 16 min |
| 00:00 | 00:15 | 15 min |
| 00:15 | 06:30 | 6h 15m |

All three checks passed."#;
    format!("say {}", answer.replace('\n', "\\n"))
}

#[test]
fn picture_turn_is_one_scrollable_answer_with_native_reading_blocks() {
    let play = report();
    assert_eq!(play.lines().count(), 1);
    let text = play.strip_prefix("say ").unwrap().replace("\\n", "\n");
    assert!(text.split_whitespace().count() >= 150);
    assert!(text.matches("\n- ").count() >= 2);
    assert!(text.contains("\n~~~swift\n") && text.contains("\n~~~\n"));
    assert!(text.contains("\n| --- | --- | --- |\n"));
    assert!(text.ends_with("All three checks passed."));
}
