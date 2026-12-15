//! Source guards for the code that ships in the renderer. Discover sources recursively.
pub fn read(path: &str) -> String {
    std::fs::read_to_string(seq_guards::repo_root().join(path))
        .unwrap_or_else(|err| panic!("{path}: {err}"))
}
pub fn sources() -> Vec<String> {
    let mut dirs = vec![seq_guards::repo_root().join("desktop/src")];
    let mut files = vec![];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path)
            } else if matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("jsx" | "tsx" | "ts" | "js" | "mjs" | "cjs")
            ) {
                files.push(std::fs::read_to_string(path).unwrap());
            }
        }
    }
    assert!(files.iter().any(|s| s.contains("createRoot(")));
    files
}
pub fn compact(text: &str) -> String {
    text.split_whitespace().collect()
}
pub fn reject(tokens: &[&str]) {
    let forbidden = |s: &str| tokens.iter().any(|t| compact(s).contains(t));
    for t in tokens {
        assert!(forbidden(&format!("const bad = {t}")))
    }
    assert!(!forbidden("const good = 'className'"));
    for src in sources() {
        for t in tokens {
            assert!(!compact(&src).contains(t), "renderer contains {t}");
        }
    }
}
#[test]
fn main_and_preview_have_no_privileged_web_content() {
    let src = compact(&read("desktop/main.cjs"));
    for term in [
        "contextIsolation:true",
        "sandbox:true",
        "nodeIntegration:false",
        "webSecurity:true",
        "ev.senderFrame!==win.webContents.mainFrame",
        "ev.senderFrame.url!==entry",
        "session.fromPartition(",
        "newWebContentsView(",
        "action:\"deny\"",
    ] {
        assert!(src.contains(term), "missing {term}");
        assert!(!src.replace(term, "").contains(term));
    }
    let preload = read("desktop/preload.cjs");
    assert!(!preload.contains("Authorization") && !preload.contains("require('node:"));
    reject(&[
        "require(",
        "from\"electron\"",
        "from'node:",
        "window.open(",
        "eval(",
    ]);
}
