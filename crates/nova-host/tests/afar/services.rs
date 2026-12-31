//! What an agent here uses of a service that is connected on another computer, while its line breaks.

use super::*;
use crate::servers::{Shop, add};
use nova_model::servers::Works;

/// Nobody knows whether that computer is away. What an agent wants of its service waits and is done once, and it is not taken
/// for away when it is back.
#[tokio::test]
async fn a_service_there_waits_for_a_line_that_only_broke() {
    let (it, mut near, mut far) = Two::new().await;
    let shop = Shop::new();
    add(it.folders[1].path(), &shop.config("shop")).await.unwrap();
    let works = |s: &Seat| {
        s.heard.iter().any(|it| {
            matches!(it, Down::Rows { rows, .. }
            if rows.iter().any(|it| matches!(it, Row::Server(it) if it.works == Works::Yes)))
        })
    };
    until(&mut far, "the service works", works).await;
    near.open(it.boss);
    let finds = |s: &Seat| {
        let all = answers(s);
        all.split_once("\"tool\":\"shop/").map(|(_, it)| format!("shop/{}", it.split('"').next().unwrap()))
    };
    asks(&mut near, it.boss, &tool("find_tool", json!({"words": "find"}))).await;
    until(&mut near, "the service of the other one", |s| finds(s).is_some()).await;
    let choice = finds(&near).unwrap();
    let uses = |what| tool("use_tool", json!({"tool": choice, "arguments": {"what": what}}));
    asks(&mut near, it.boss, &uses("tea")).await;
    until(&mut near, "it is used", |s| answers(s).contains("find: tea")).await;

    it.wire.unsure.store(true, SeqCst);
    it.wire.cut();
    // The line that is kept for this session breaks with it, and the first call says so.
    asks(&mut near, it.boss, &uses("milk")).await;
    asks(&mut near, it.boss, &uses("bread")).await;
    // Longer than one is asked whether it is there.
    let _ = timeout(Duration::from_secs(4), async { while near.hear().await.is_ok() {} }).await;
    assert!(!answers(&near).contains("is away"), "{}", answers(&near));
    it.wire.mend();
    until(&mut near, "it was only late", |s| answers(s).contains("find: bread")).await;
    assert_eq!(shop.times("call find"), 2 + usize::from(answers(&near).contains("find: milk")));

    // A search that missed it does not leave it out of the next one.
    it.wire.cut();
    asks(&mut near, it.boss, &tool("find_tool", json!({"words": "key"}))).await;
    until(&mut near, "nobody answered", |s| answers(s).contains("Another computer did not answer")).await;
    it.wire.mend();
    let before = answers(&near).matches("\"tool\":\"shop/").count();
    asks(&mut near, it.boss, &tool("find_tool", json!({"words": "find"}))).await;
    until(&mut near, "there again", |s| answers(s).matches("\"tool\":\"shop/").count() > before).await;
}
