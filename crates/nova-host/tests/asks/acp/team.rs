//! One saved command sees its board and the connected shop on the same Nova line.
use super::*;
use nova_model::servers::{DoServer, May};

pub(crate) async fn shopper(w: &mut Window, folder: &std::path::Path) -> nova_model::Pick {
    let id = pretend_shop(w, folder).await;
    w.ok(Act::Server(DoServer::May { id, may: May::Agents })).await;
    let command = fake::command(PROTOCOL, "shop");
    let label = "Elm";
    let add = AskAcp::Add(AcpCommand { label: label.into(), command });
    let Got::AcpChanged(name) = request(w, Get::Acp(add)).await.unwrap() else { panic!("not added") };
    assert!(ready(w, label).await.iter().any(|it| it.name == name && !it.silent()));
    pick_of(&name)
}

pub(super) fn call(open: &serde_json::Value, answer: &str) -> String {
    use nova_mcp::client::Client;

    assert!(matches!(answer, "allowed" | "denied"));
    let mut ready = offered_tools(open, &[nova_mcp::SWARM]);
    ready.patience.silent = 60_000;
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let nova = Client::open(&ready).await.unwrap_or_else(|_| panic!("cannot open Nova tools"));
        let listed = |name: &str| nova.tools.iter().any(|it| it["name"] == name);
        assert!(listed("board") && listed("shop__find") && listed("shop__buy"));
        assert!(!listed("start") && !listed("say"));
        let part = json!({"part":"Tea", "how":"Check the shop"});
        assert_ne!(nova.call("board", &part).await.unwrap()["isError"], true);
        let tea = json!({"what":"tea"});
        let find = nova.call("shop__find", &tea).await.unwrap();
        assert_ne!(find["isError"], true);
        assert_eq!(find["content"][0]["text"], "find: tea");
        let result = if answer == "allowed" {
            let buy = nova.call("shop__buy", &tea).await.unwrap();
            assert_ne!(buy["isError"], true);
            assert_eq!(buy["content"][0]["text"], "buy: tea");
            "Found 1 tea, bought 1"
        } else {
            "Found 1 tea, bought 0"
        };
        let note = json!({"finding":result});
        assert_ne!(nova.call("board", &note).await.unwrap()["isError"], true);
        result.into()
    })
}
