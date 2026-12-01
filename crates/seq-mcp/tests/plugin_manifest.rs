use seq_mcp::PluginManifest;
use sequence_core::approval::Mode;
use serde_json::{json, Value};

fn valid() -> Value {
    json!({
        "id": "example", "name": "Example", "version": "1",
        "tools": [
            {"name": "one", "description": "First", "input_schema": {"type": "object"}, "risk": "ask"},
            {"name": "two", "description": "Second", "input_schema": {}, "risk": "auto"},
            {"name": "three", "description": "Third", "input_schema": {}, "risk": "skip"}
        ],
        "secrets": ["API_KEY"],
        "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}]
    })
}

#[test]
fn plugin_manifest_parses_valid_contract() {
    let manifest = PluginManifest::parse(&valid().to_string()).unwrap();
    assert_eq!(
        (&*manifest.id, &*manifest.name, &*manifest.version),
        ("example", "Example", "1")
    );
    assert_eq!(manifest.tools.len(), 3);
    assert_eq!(
        (&*manifest.tools[0].name, &*manifest.tools[0].description),
        ("one", "First")
    );
    assert_eq!(
        manifest.tools[0].input_schema,
        *json!({"type": "object"}).as_object().unwrap()
    );
    assert_eq!(
        manifest
            .tools
            .iter()
            .map(|t| t.risk_mode())
            .collect::<Vec<_>>(),
        vec![Mode::Ask, Mode::Auto, Mode::Skip]
    );
    assert_eq!(manifest.secrets, ["API_KEY"]);
    assert_eq!(manifest.files[0].path, "bin/plugin");
    assert_eq!(
        manifest.files[0].sha256,
        valid()["files"][0]["sha256"].as_str().unwrap()
    );
}

#[test]
fn plugin_manifest_rejects_invalid_contract() {
    assert!(PluginManifest::parse("{").is_err());
    let mut cases = Vec::new();
    for key in ["id", "name", "version", "tools", "secrets", "files"] {
        let mut v = valid();
        v.as_object_mut().unwrap().remove(key);
        cases.push(v);
    }
    for key in ["id", "name", "version"] {
        let mut v = valid();
        v[key] = json!("");
        cases.push(v);
    }
    for key in ["name", "description", "input_schema", "risk"] {
        let mut v = valid();
        v["tools"][0].as_object_mut().unwrap().remove(key);
        cases.push(v);
    }
    for key in ["name", "description"] {
        let mut v = valid();
        v["tools"][0][key] = json!("");
        cases.push(v);
    }
    for key in ["path", "sha256"] {
        let mut v = valid();
        v["files"][0].as_object_mut().unwrap().remove(key);
        cases.push(v);
    }
    for location in 0..3 {
        let mut v = valid();
        match location {
            0 => v["extra"] = json!(1),
            1 => v["tools"][0]["extra"] = json!(1),
            _ => v["files"][0]["extra"] = json!(1),
        }
        cases.push(v);
    }
    for (field, value) in [
        ("tools", json!({})),
        ("secrets", json!([1])),
        ("files", json!(null)),
    ] {
        let mut v = valid();
        v[field] = value;
        cases.push(v);
    }
    for schema in [json!(null), json!([]), json!("object"), json!(1)] {
        let mut v = valid();
        v["tools"][0]["input_schema"] = schema;
        cases.push(v);
    }
    for risk in ["ASK", "unknown", ""] {
        let mut v = valid();
        v["tools"][0]["risk"] = json!(risk);
        cases.push(v);
    }
    for hash in [
        "",
        "abc",
        "0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef",
        "gggggggggggggggggggggggggggggggggggggggggggggggggggggggggggggggg",
    ] {
        let mut v = valid();
        v["files"][0]["sha256"] = json!(hash);
        cases.push(v);
    }
    for path in [
        "",
        "/etc/file",
        "C:/file",
        "a\\b",
        "a//b",
        "a/./b",
        "a/../b",
        "a/",
        "./a",
    ] {
        let mut v = valid();
        v["files"][0]["path"] = json!(path);
        cases.push(v);
    }
    let mut v = valid();
    v["tools"][1]["name"] = json!("one");
    cases.push(v);
    let mut v = valid();
    v["secrets"] = json!(["API_KEY", "API_KEY"]);
    cases.push(v);
    let mut v = valid();
    v["secrets"] = json!([""]);
    cases.push(v);
    let mut v = valid();
    let file = v["files"][0].clone();
    v["files"].as_array_mut().unwrap().push(file);
    cases.push(v);
    for v in cases {
        assert!(
            PluginManifest::parse(&v.to_string()).is_err(),
            "accepted {v}"
        );
    }
}

#[test]
fn plugin_manifest_rejects_unlisted_tool() {
    let manifest = PluginManifest::parse(&valid().to_string()).unwrap();
    assert_eq!(manifest.tool("one").unwrap().name, "one");
    assert!(manifest.tool("missing").is_err());
}

#[test]
fn plugin_manifest_preserves_secret_names_only() {
    let mut v = valid();
    v["secrets"] = json!(["UNRESOLVED_SECRET_NAME"]);
    assert_eq!(
        PluginManifest::parse(&v.to_string()).unwrap().secrets,
        ["UNRESOLVED_SECRET_NAME"]
    );
}

#[test]
fn plugin_manifest_rejects_unlisted_entry() {
    let mut v = valid();
    v["entry"] = json!("bin/other");
    assert!(PluginManifest::parse(&v.to_string()).is_err());
    let mut v = valid();
    v.as_object_mut().unwrap().remove("entry");
    assert!(PluginManifest::parse(&v.to_string()).is_err());
}
