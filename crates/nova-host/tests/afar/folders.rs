//! Which files a helper works on, with one beside it that works on another computer.

use super::*;

/// Two never write into one folder. One on another computer writes into none of this one.
#[tokio::test]
async fn a_helper_elsewhere_makes_none_here_only_read() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("There", "wait")).await;
    let there = helper(&mut far, it.boss, "There").await.id;
    until_row(&mut near, there, "it works", |it| it.busy()).await;
    asks(&mut near, it.boss, &tool("start", json!({"name": "Here", "words": "say One"}))).await;
    helper(&mut near, it.boss, "Here").await;
    until(&mut near, "that it began", |s| answers(s).contains("Here")).await;
    assert!(!answers(&near).contains("It only reads"), "{}", answers(&near));
}

/// A folder is one of this computer, so it says nothing there.
#[tokio::test]
async fn a_folder_of_this_computer_is_none_for_a_helper_elsewhere() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let given = json!({"name": "Till", "words": "say One", "computer": "desk", "folder": it.shop(0)});
    asks(&mut near, it.boss, &tool("start", given)).await;
    until(&mut near, "a no", |s| answers(s).contains("leave folder out")).await;
    assert!(!far.all().contains("Till"), "nothing began there");
}
