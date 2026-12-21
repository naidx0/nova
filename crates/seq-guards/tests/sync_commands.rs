//! A Tauri command that is not `async` runs on the window's thread. One that touches the disk or starts a process
//! freezes the window while a sleeping network drive answers (perf review W9): such commands are `async` and do the
//! work in `spawn_blocking`, or are on this list with the reason. A command whose body moved to crates/seq-shell is read
//! there too: its Tauri wrapper only calls the function of the same name.
use std::path::{Path, PathBuf};

/// Commands allowed to block, with why. Each entry is `file name:function`.
const ALLOWED: &[&str] = &[
    // Starts the system opener and returns at once (a thread collects it); nothing waits on the disk.
    "lib.rs:open_url",
];

const TOUCHES_DISK: &[&str] = &[
    "std::fs",
    ".is_dir()",
    ".is_file()",
    ".exists()",
    "read_dir",
    "Command::new",
    ".output()",
    "File::open",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `(function name, signature, body)` of each `#[tauri::command]` function in a file's production code.
fn commands(src: &str) -> Vec<(String, String, String)> {
    let src = src.replace("\r\n", "\n");
    let mut out = vec![];
    let mut rest = src.as_str();
    while let Some(i) = rest.find("#[tauri::command") {
        rest = &rest[i + 1..];
        let Some(f) = rest.find("fn ") else { break };
        let sig_start = rest[..f].rfind('\n').map_or(0, |n| n + 1);
        let after = &rest[f + 3..];
        let name: String = after
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        // A command nested in a module (the shell's wrappers in cmd.rs) ends at the brace of its own indentation.
        let line = &rest[sig_start..];
        let indent = &line[..line.len() - line.trim_start().len()];
        let end = after
            .find(&format!("\n{indent}}}\n"))
            .map_or(after.len(), |n| n + 2);
        out.push((
            name,
            rest[sig_start..f + 3].to_string(),
            after[..end].to_string(),
        ));
    }
    out
}

/// The body of `fn name` in `src`, to the brace that closes it at the indentation it was declared with.
fn fn_body(src: &str, name: &str) -> Option<String> {
    let src = src.replace("\r\n", "\n");
    let at = src.find(&format!("fn {name}("))?;
    let line = src[..at].rfind('\n').map_or(0, |n| n + 1);
    let indent = &src[line..line + src[line..].len() - src[line..].trim_start().len()];
    let end = src[at..].find(&format!("\n{indent}}}\n"))?;
    Some(src[at..at + end].to_string())
}

/// The body seq-shell runs for a command, if the command moved there.
fn shell_body(name: &str) -> String {
    let mut files = vec![];
    rust_files(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../seq-shell/src"),
        &mut files,
    );
    files
        .iter()
        .find_map(|f| fn_body(&std::fs::read_to_string(f).unwrap(), name))
        .unwrap_or_default()
}

#[test]
fn blocking_commands_are_async() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/seq-bridge/src");
    let mut files = vec![];
    rust_files(&root, &mut files);
    let main = std::fs::read_to_string(root.join("main.rs"))
        .unwrap()
        .split_whitespace()
        .collect::<String>();
    // Contract change: a phone's call checks it may still run first, on the same blocking thread. The one dispatch is
    // the first thing in that closure.
    assert!(main.contains("spawn_blocking(move||{letcall=|p|rpc::dispatch("));
    assert_eq!(main.matches("rpc::dispatch(").count(), 1);
    assert!(!main.contains("block_on(rpc::dispatch("));
    let mut bad = vec![];
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        for (func, sig, body) in commands(&std::fs::read_to_string(&f).unwrap()) {
            if sig.contains("async") || ALLOWED.contains(&format!("{name}:{func}").as_str()) {
                continue;
            }
            let body = body + &shell_body(&func);
            if let Some(t) = TOUCHES_DISK.iter().find(|t| body.contains(**t)) {
                bad.push(format!("{name}:{func} uses {t}"));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "non-async commands that touch the disk:\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_scanner_sees_a_blocking_command() {
    let src =
        "#[tauri::command]\nfn a(p: String) -> bool {\n    std::path::Path::new(&p).is_dir()\n}\n";
    let c = commands(src);
    assert_eq!(c.len(), 1);
    assert!(TOUCHES_DISK.iter().any(|t| c[0].2.contains(t)));
    let nested = "pub mod m {\n    #[tauri::command]\n    pub fn a(p: String) -> bool {\n        x(&p)\n    }\n\n    fn b() {\n        std::fs::read(\"q\");\n    }\n}\n";
    let c = commands(nested);
    assert_eq!(c[0].0, "a");
    assert!(!c[0].2.contains("std::fs"), "{:?}", c[0].2);
}

#[test]
fn the_scanner_reads_a_moved_command_where_its_body_lives() {
    let method = "impl Api {\r\n    pub fn a(&self) -> bool {\r\n        if self.b {\r\n        }\r\n        Path::new(\"p\").exists()\r\n    }\r\n}\r\n";
    assert!(fn_body(method, "a").unwrap().contains(".exists()"));
    let free = "pub fn a(app: &Api) -> bool {\n    if app.b {\n    }\n    std::fs::metadata(\"p\").is_ok()\n}\nfn c() {}\n";
    let body = fn_body(free, "a").unwrap();
    assert!(body.contains("std::fs") && !body.contains("fn c"));
    assert_eq!(fn_body(free, "z"), None);
    assert!(
        !shell_body("control_list").is_empty(),
        "control_list moved to crates/seq-shell: the scan must find its body"
    );
}
