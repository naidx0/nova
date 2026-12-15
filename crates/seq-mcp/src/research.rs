//! Deferred schemas. The app decodes the same arguments as desktop IPC and approves each local command.
use serde_json::{json, Value};
use std::sync::LazyLock;

pub(super) static CARDS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    fn card(name: &str, description: &str, properties: Value) -> Value {
        let required: Vec<_> = properties
            .as_object()
            .into_iter()
            .flat_map(|o| o.keys())
            .collect();
        json!({"name":name, "description":description, "inputSchema":{
            "type":"object", "properties":properties, "required":required, "additionalProperties":false
        }})
    }
    let text = json!({"type":"string"});
    let strings = json!({"type":"array","items":text});
    let fields = json!({"type":"object","additionalProperties":text});
    let ms = json!({"type":"integer","minimum":0});
    let budget = json!({"type":"integer","minimum":2,"maximum":512});
    let spec = json!({"type":"object","required":["argv"],"additionalProperties":false,
        "properties":{"argv":strings,"env":fields,"config":fields,"files":fields}});
    vec![
        card("parallax_investigate", "Compare trusted non-secret command snapshots in temporary directories. Not sandboxed. Returns a brief and replay probe.",
            json!({"working":spec,"broken":spec,"budget":budget})),
        card("parallax_investigate_git", "Run a trusted check on changed text at two local git revisions. Not sandboxed.",
            json!({"repo":text,"working_rev":text,"broken_rev":text,"check_argv":strings,"budget":budget})),
        card("parallax_replay", "Run a trusted brief's probe and check its exit code. Not sandboxed.",
            json!({"spec":spec,"expected_code":{"type":"integer"}})),
        card("witness_distinguish", "First differing case by rank, or null. Each case is [unsigned rank, input, left output, right output].",
            json!({"cases":{"type":"array","items":{"type":"array","minItems":4,"maxItems":4}}})),
        card("witness_choose", "Turn a witness_distinguish result into a probe for the intended output, preserved fields and time limit.",
            json!({"witness":{"type":"object","required":["given","left","right"]},"choice":{"enum":["left","right"]},"when":text,"preserve":strings,"within_ms":ms})),
        card("witness_verify", "Check a witness_choose probe against observed output, preserved state and elapsed time.",
            json!({"probe":{"type":"object","required":["given","when","expect","preserve","within_ms"]},"out":{},"before":fields,"after":fields,"elapsed_ms":ms})),
    ]
});

pub(super) fn contains(name: &str) -> bool {
    (name.starts_with("witness_") || name.starts_with("parallax_"))
        && CARDS.iter().any(|card| card["name"] == name)
}
