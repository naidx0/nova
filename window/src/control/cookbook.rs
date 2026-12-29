//! A made-up public site with two skills in one repository. The engine's side is proven in `crates/nova-host/tests/skills.rs`.

use std::net::TcpListener;
use std::path::Path;

use serde_json::json;

use super::orchard::serve;

pub const LINK: &str = "https://github.com/example/recipes";

pub fn skill(name: &str, about: &str) -> String {
    format!("---\nname: {name}\ndescription: {about}\n---\nOnly the agent needs these instructions.\n")
}

/// Puts one into a project, or into the home of a person.
pub fn put(folder: &Path, name: &str, about: &str) {
    let folder = folder.join(".agents/skills").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("SKILL.md"), skill(name, about)).unwrap();
}

/// The engine whose folder this is goes there and not to the real one.
pub fn open(data: &Path) {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(data.join("skill-port"), door.local_addr().unwrap().port().to_string()).unwrap();
    // The long names are those that git gives these files: `git hash-object --stdin`.
    let all = [
        ("stock", "Count what is left.", "c4fd676dfb90e5e551195d4080c8be13c8e31539", "1"),
        ("soup", "Cook for many.", "48785e25616c5927a3d63222dcbdd8cddef7111c", "2"),
    ];
    let all = all.map(|(name, about, sha, n)| (name, sha, skill(name, about), n.repeat(40)));
    serve(door, move |path, _, _| {
        let file = |at: String, it: &(&str, &str, String, String)| json!({"path": at, "mode": "100644", "type": "blob", "sha": it.1, "size": it.2.len()});
        let body = if path.contains("/commits/") {
            "c".repeat(40)
        } else if let Some(it) = all.iter().find(|it| path.contains(&format!("trees/{}", it.3))) {
            json!({"sha": it.3, "truncated": false, "tree": [file("SKILL.md".into(), it)]}).to_string()
        } else if path.contains("/trees/") {
            let of = |it: &(&str, &str, String, String)| {
                [
                    json!({"path": it.0, "mode": "040000", "type": "tree", "sha": it.3, "size": 0}),
                    file(format!("{}/SKILL.md", it.0), it),
                ]
            };
            json!({"sha": "a".repeat(40), "truncated": false, "tree": all.iter().flat_map(of).collect::<Vec<_>>()})
                .to_string()
        } else {
            all.iter()
                .find(|it| path.ends_with(&format!("/{}/SKILL.md", it.0)))
                .map(|it| it.2.clone())
                .unwrap_or_default()
        };
        Some((200, String::new(), body))
    });
}
