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
