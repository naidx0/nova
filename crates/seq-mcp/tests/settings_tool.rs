//! `settings_read` and `settings_change` over the thread server, with the app's harness: a plain change is made at once
//! and told to the app; a change to permission waits for the person's Approve on the card the call posts, and no answer
//! in time changes nothing.
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};
use seq_mcp::*;
use sequence_core::settingstools::PERSON_ANSWER;
use sequence_core::sync::Mutex;
use sequence_core::threadtools::Scope;
use sequence_core::Store;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone, Default)]
struct C;
impl ClientHandler for C {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

/// The app: it records which settings it was told changed.
#[derive(Default)]
struct App(Mutex<Vec<Option<String>>>);

#[async_trait::async_trait]
impl Harness for App {
    async fn caps(&self, _: &Caller) -> Caps {
        Caps::default()
    }
    async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
        Decision::Deny
    }
    async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
        Ok("t".into())
    }
    async fn await_task(&self, _: &Caller, t: &str, _: u64) -> Result<TaskResult, HarnessError> {
        Err(HarnessError::UnknownTask(t.into()))
    }
    async fn memory_read(
        &self,
        _: &Caller,
        _: &str,
        _: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        Ok(vec![])
    }
    async fn memory_write(&self, _: &Caller, _: MemoryEntry) -> Result<(), HarnessError> {
        Ok(())
    }
    async fn settings_changed(
        &self,
        _: &Caller,
        workspace: Option<&str>,
    ) -> Result<(), HarnessError> {
        self.0.lock().unwrap().push(workspace.map(String::from));
        Ok(())
    }
}

async fn call(
    c: &rmcp::service::RunningService<rmcp::RoleClient, C>,
    tool: &'static str,
    args: Value,
) -> (bool, Value) {
    let r = c
        .call_tool(
            CallToolRequestParams::new(tool).with_arguments(args.as_object().unwrap().clone()),
        )
        .await
        .unwrap();
    let text = r.content[0].as_text().unwrap().text.clone();
    (
        r.is_error == Some(true),
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

#[tokio::test]
async fn an_agent_changes_a_setting_and_asks_first_for_permission() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("s.db")).unwrap();
    let thread_id = store.create_thread("Tidy up", "claude", None).unwrap();
    let store = Arc::new(Mutex::new(store));
    let app = Arc::new(App::default());
    let scope = Scope {
        thread_id,
        pilot: "claude".into(),
        read_only: false,
        on_its_own: true,
    };
    let caller = Caller {
        run_id: "run-1".into(),
        depth: 0,
    };
    let server = thread::ThreadServer::new(store.clone(), scope).with_app(app.clone(), caller);
    let (a, b) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();

    let (e, read) = call(&c, "settings_read", json!({})).await;
    assert!(!e, "{read}");
    assert_eq!(read["main"]["permission"], "full_autonomy");

    // A plain setting: made at once, and the app is told so its Settings pages follow.
    let (e, done) = call(
        &c,
        "settings_change",
        json!({"settings": {"theme": "dark"}}),
    )
    .await;
    assert!(!e, "{done}");
    assert_eq!(done["values"]["theme"], "dark");
    assert_eq!(app.0.lock().unwrap().as_slice(), [None]);

    // Permission waits for the person, even for a Pilot on its own: the card's Approve, by the person, makes it.
    let person = store.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            let s = person.lock().unwrap();
            let card = s
                .thread_lines_since(thread_id, 0, 100)
                .unwrap()
                .into_iter()
                .find(|l| l.kind == "card");
            if let Some(card) = card {
                s.card_answer(thread_id, card.id, "Approve", PERSON_ANSWER)
                    .unwrap();
                return;
            }
        }
    });
    let (e, done) = call(
        &c,
        "settings_change",
        json!({"settings": {"permission": "ask_first"}, "timeout": 10}),
    )
    .await;
    assert!(!e, "{done}");
    assert_eq!(done["values"]["permission"], "ask_first");
    assert_eq!(app.0.lock().unwrap().len(), 2);

    // No answer in time: nothing changes, the card stays, and the app hears nothing.
    let (e, said) = call(
        &c,
        "settings_change",
        json!({"settings": {"daily_spend_limit": 5}, "timeout": 1}),
    )
    .await;
    assert!(e, "{said}");
    assert!(
        said.as_str().unwrap().contains("No answer within 1s"),
        "{said}"
    );
    let now = store.lock().unwrap().app_settings(None).unwrap().values;
    assert_eq!(now["daily_spend_limit"], Value::Null);
    assert_eq!(app.0.lock().unwrap().len(), 2);
}
