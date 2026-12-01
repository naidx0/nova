//! Shot evidence for the work panel on real data (Nov 27 walk, W1 to W4): with SEQUENCE_SHOT_FAKES set, one fake-Claude
//! run in a throwaway folder outside Git writes a page; the scene opens the panel on it. Without fakes it is the sample.

use super::{real_route, scene_route, Open};
use nova_shell::Route;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static SEEDED: AtomicBool = AtomicBool::new(false);

/// Whether the panel reads its thread before drawing: only in a shot over the seeded thread.
pub fn reads_now() -> bool {
    SEEDED.load(Ordering::Relaxed)
}

const PAGE: &str = "<!doctype html><html><body style=\"font-family:-apple-system,sans-serif;margin:48px\"><h1>Tree gallery</h1><p>Oak, birch and maple, drawn from the field notes.</p><ul><li>Oak</li><li>Birch</li><li>Maple</li></ul></body></html>";

fn seeded() -> Option<i64> {
    static ID: OnceLock<Option<i64>> = OnceLock::new();
    *ID.get_or_init(|| {
        std::env::var_os("SEQUENCE_SHOT_FAKES")?;
        let api = nova_data::current()?;
        let dir = std::path::PathBuf::from("/tmp").join(format!("trees-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).ok()?;
        let dir = dir.canonicalize().ok()?;
        std::fs::write(dir.join("field-notes.md"), "# Field notes\n").ok()?;
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(dir.join("field-notes.md")).ok()?.set_modified(old).ok()?;
        let project = dir.to_string_lossy().into_owned();
        let id = api.create_thread("Tree gallery".into(), "claude".into(), None, Some(project.clone()), None).ok()?;
        std::thread::sleep(std::time::Duration::from_millis(20));
        let page = dir.join("tree-gallery.html");
        // The fake reports the Write; the real tool writes the file, so the seed puts it on disk as the tool would.
        std::fs::write(&page, PAGE).ok()?;
        let input = nova_data::serde_json::json!({ "file_path": page.to_string_lossy(), "content": "<h1>Tree gallery</h1>" });
        let emit: nova_data::seq_shell::Emit = std::sync::Arc::new(|_| true);
        let prompt = format!("Make a page of the trees in my field notes\nTOOL Write {input}");
        let run = api.run_agent(id, prompt, "claude".into(), nova_data::sequence_core::approval::Mode::Auto, None, None, Some(project), None, None, None, emit);
        nova_data::seq_shell::rt::block_on(run).ok()?;
        // The run's events are kept a moment after it returns: wait for its page to be on record.
        for _ in 0..100 {
            if api.ui_store().lock().ok().and_then(|s| s.thread_outputs(id).ok()).is_some_and(|o| !o.here.is_empty()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        SEEDED.store(true, Ordering::Relaxed);
        Some(id)
    })
}

/// The panel on `key` ("changes", "outputs", "preview") over the seeded thread, else the sample scene's.
pub fn route(key: &str) -> Route {
    match (seeded(), Open::parse(key)) {
        (Some(id), Some(open)) => real_route(id, &open),
        _ => scene_route(key),
    }
}
