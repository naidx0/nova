//! Two words of one file that no git knows: what is not the same in them, and a little around it.
use nova_changes::compare;
use nova_model::changes::Is;

#[test]
fn only_what_is_different_is_there_with_two_lines_around_it() {
    let old: Vec<String> = (1..=20).map(|n| format!("line {n}")).collect();
    let mut new = old.clone();
    new[9] = "line ten".into();
    new.push("the end".into());
    let all = compare(&old.join("\n"), &new.join("\n"));
    let says: Vec<_> = all.iter().map(|it| (it.is, it.n, &*it.text)).collect();
    let same = |n: u32, text| (Is::Same, n, text);
    assert_eq!(
        says,
        [
            same(8, "line 8"),
            same(9, "line 9"),
            (Is::Removed, 10, "line 10"),
            (Is::Added, 10, "line ten"),
            same(11, "line 11"),
            same(12, "line 12"),
            same(19, "line 19"),
            same(20, "line 20"),
            (Is::Added, 21, "the end"),
        ]
    );
    assert!(!all[3].marks.is_empty(), "the word that is another one is marked");
    assert!(compare("a\nb", "a\nb").is_empty());
}

/// A program writes a whole file in one line. One reads how it begins, and is told how much more of it there is.
#[test]
fn of_a_very_long_line_only_the_beginning_is_there() {
    let long = |word: &str| format!("{word} {}", "é".repeat(500_000));
    let all = compare(&format!("a\n{}", long("one")), &format!("b\n{}", long("three")));
    let says: Vec<_> = all.iter().map(|it| (it.is, it.n, it.text.len(), it.cut)).collect();
    let want = [
        (Is::Removed, 1, 1, 0),
        (Is::Removed, 2, 2_000, 499_002),
        (Is::Added, 1, 1, 0),
        (Is::Added, 2, 2_000, 499_003),
    ];
    assert_eq!(says, want);
    // What is marked lies in what is there.
    let all = compare(&long("cold"), &long("warm"));
    assert_eq!(all.iter().map(|it| &it.marks[..]).collect::<Vec<_>>(), [[(0, 4)], [(0, 4)]]);
}

/// The first letter that is another one lies far behind what one reads of such a line. Then one reads the part around it.
#[test]
fn of_a_very_long_line_the_part_is_there_that_is_different() {
    let long = |word: &str| format!("{}{word}{}", "é;".repeat(200_000), ";ü".repeat(200_000));
    let all = compare(&long("one"), &long("two"));
    assert_eq!(all.iter().map(|it| (it.is, it.n)).collect::<Vec<_>>(), [(Is::Removed, 1), (Is::Added, 1)]);
    for (it, word) in all.iter().zip(["one", "two"]) {
        assert_eq!(it.text, format!("…;{}{word}{};", "é;".repeat(33), ";ü".repeat(632)));
        assert_eq!(it.cut, 800_003 - 1_335, "all letters that are not there, before it and after it");
        let marked: Vec<_> = it.marks.iter().map(|at| &it.text[at.0 as usize..at.1 as usize]).collect();
        assert_eq!(marked, [word]);
    }
    // Also when one more line came with it.
    let all = compare(&long("one"), &format!("{}\nand more", long("two")));
    assert_eq!(all.len(), 3);
    assert!(all[0].text.contains(";one;") && all[1].text.contains(";two;"), "{} {}", all[0].text, all[1].text);
    // One goes on where the other one ends.
    let all = compare(&"x".repeat(9_000), &format!("{} more", "x".repeat(9_000)));
    assert_eq!(all.iter().map(|it| it.text.len()).collect::<Vec<_>>(), [103, 108]);
    // What is short enough to be read whole is there whole.
    let all = compare(&"x".repeat(1_999), &format!("{}y", "x".repeat(1_999)));
    assert_eq!(all.iter().map(|it| (it.text.len(), it.cut)).collect::<Vec<_>>(), [(1_999, 0), (2_000, 0)]);
}
