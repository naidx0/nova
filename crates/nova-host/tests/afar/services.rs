//! What is signed in at one computer of the person is used from another one through it.
use super::*;
use crate::servers::{Shop, add};
use nova_model::servers::{DoServer, May, Works};

/// A sign-in that is good for both is used from there at once: nobody is asked, here or there, and nothing of it comes here.
#[tokio::test]
async fn an_agent_here_uses_a_service_of_another_computer_and_nobody_is_asked() {
    let (it, mut near, mut far) = Two::new().await;
    let shop = Shop::new();
    let program = format!("{} pretend-server {}", env!("CARGO_BIN_EXE_nova-host"), shop.at.path().display());
    let id = add(it.folders[1].path(), &program).await.unwrap()[0];
    let works = |s: &Seat| {
        let row = |row: &Row| matches!(row, Row::Server(it) if it.id == id && it.works == Works::Yes);
        s.heard.iter().any(|it| matches!(it, Down::Rows { rows, .. } if rows.iter().any(row)))
    };
    until(&mut far, "it works there", works).await;
    far.does(Act::Server(DoServer::May { id, may: May::Agents })).await;

    near.open(it.boss);
    let last = |s: &Seat| s.talk().iter().rev().find(|(by, _)| by.is_none()).map(|it| it.1.clone()).unwrap_or_default();
    near.does(say(it.boss, &tool("find_tool", json!({"words": "buy"})), How::Next)).await;
    until(&mut near, "its tools", |s| last(s).contains("\"buy\"")).await;
    let found = last(&near);
    let all: Vec<serde_json::Value> = serde_json::from_str(found.lines().nth(1).unwrap()).unwrap();
    let buy = all.iter().find(|it| it["name"] == "buy").unwrap();
    let call = json!({"tool": buy["tool"], "arguments": {"what": "pears"}});
    near.does(say(it.boss, &tool("use_tool", call), How::Next)).await;
    until(&mut near, "what came of it", |s| last(s).contains("buy: pears")).await;

    assert_eq!(shop.times("call buy"), 1);
    let asked = |s: &Seat| s.items().iter().any(|it| matches!(it.body, Body::Ask(_)));
    assert!(!asked(&near) && !asked(&far), "nobody was asked");
    let here = near
        .heard
        .iter()
        .any(|it| matches!(it, Down::Rows { rows, .. } if rows.iter().any(|it| matches!(it, Row::Server(_)))));
    assert!(!here, "it is no service of this computer");
}
