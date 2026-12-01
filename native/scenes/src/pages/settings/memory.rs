//! Memory's data, which its page on Home's switch draws (`crate::pages::memory`): what is stored and where, which Pilots
//! read the person's own notes and which other grants stand (#1052, reworked #1597), and the memory dream, which its
//! Routines row tells too. On the person's data it is the core's memory commands (`memapi`, read as "me"); a render
//! has the sample's.

use gpui::{App, SharedString};
use std::path::{Path, PathBuf};

use nova_data::sequence_core::memlayers::UNUSED_DAYS;

use super::data::MEMORY_NOTES;
use super::real;
use super::state::ui;

/// What the Memory page says is stored: each stored file's path, and each pilot with what it remembers.
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    /// The store's files as the person reads them (home shown as `~`).
    pub places: Vec<String>,
    /// Each pilot by name, with its count of notes ("No notes", "1 note", "3 notes").
    pub pilots: Vec<(SharedString, String)>,
    /// Each pilot by slug and whether the person lets it read their own notes (a grant).
    pub readers: Vec<(SharedString, SharedString, bool)>,
    /// Grants to readers that are not pilots in the list (bots, or grants on shared layers).
    pub grants: Vec<real::GrantRow>,
    /// The folder Show in Finder opens and Export writes into.
    pub folder: Option<PathBuf>,
    /// The memory dream: whether it runs by itself and what the last one did.
    pub dream: Dreaming,
}

/// The memory dream as its Routines row and the Memory page tell it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dreaming {
    /// Dreams run by themselves.
    pub on: bool,
    /// How often: "Daily", "Weekly", "Every 3 days".
    pub every: String,
    /// What the last dream did: "Merged 3 notes, removed 2 about finished work", "Nothing to tidy", "Undone"; empty
    /// before the first.
    pub did: String,
    /// When it ran, in words ("2h ago"); empty before the first.
    pub at: String,
    /// The model that read the notes in the last dream that changed them.
    pub model: Option<String>,
    /// That dream, while Undo can take it back.
    pub undo: Option<i64>,
    /// The notes it merged or removed, each with why in a word or three, while Undo can bring them back.
    pub notes: Vec<(String, String)>,
}

impl Dreaming {
    /// What it did and when, on one line: the Routines row's second line.
    pub fn line(&self) -> String {
        if self.did.is_empty() {
            return String::new();
        }
        format!("{}, {}", self.did, self.at)
    }

    /// The Memory page's one quiet line after a dream: "Last dream 2h ago: merged 3 notes, removed 2 about finished
    /// work".
    pub fn memory_line(&self) -> String {
        let mut did = self.did.chars();
        match did.next() {
            Some(first) => format!("Last dream {}: {}{}", self.at, first.to_lowercase(), did.as_str()),
            None => String::new(),
        }
    }
}

/// Why a dream let a note go, in the words the page shows it under.
fn why_words(why: &str) -> String {
    match why {
        "duplicate" | "same_meaning" => "Merged".into(),
        "finished" => "About finished work".into(),
        "expired" => "Out of date".into(),
        _ => format!("Unused for {UNUSED_DAYS} days"),
    }
}

/// What dream `d` did in plain words: the notes it merged into another, then those it removed and why.
fn did_words(d: &serde_json::Value) -> String {
    let n = |k: &str| d[k].as_u64().unwrap_or(0);
    let notes = |n: u64| if n == 1 { "1 note".to_string() } else { format!("{n} notes") };
    let mut parts = Vec::new();
    let merged = n("duplicates") + n("same_meaning");
    if merged > 0 {
        parts.push(format!("Merged {}", notes(merged)));
    }
    let unused = format!("unused for {UNUSED_DAYS} days");
    let gone: Vec<(u64, &str)> = [(n("finished"), "about finished work"), (n("expired"), "out of date"), (n("unused"), unused.as_str())].into_iter().filter(|(k, _)| *k > 0).collect();
    let removed: Vec<String> = gone
        .iter()
        .enumerate()
        .map(|(i, (k, why))| if i == 0 && parts.is_empty() { format!("{} {why}", notes(*k)) } else { format!("{k} {why}") })
        .collect();
    if !removed.is_empty() {
        let verb = if parts.is_empty() { "Removed" } else { "removed" };
        parts.push(format!("{verb} {}", removed.join(" and ")));
    }
    parts.join(", ")
}

/// The dream from the core's `memory_dream_settings` and the newest of `memory_dreams` (`when` words a time): how
/// often it runs, what the last one did, when and on which model, or that the app's last dream found nothing to tidy.
/// Undo and the notes are offered while the newest dream that changed something was not undone.
pub fn dreaming(settings: &serde_json::Value, last: Option<&serde_json::Value>, when: impl Fn(i64) -> String) -> Dreaming {
    let on = settings["enabled"].as_bool().unwrap_or(false);
    let every = match settings["every_days"].as_i64().unwrap_or(1) {
        1 => "Daily".to_string(),
        7 => "Weekly".to_string(),
        n => format!("Every {n} days"),
    };
    let items = last.and_then(|d| d["items"].as_array()).map(Vec::as_slice).unwrap_or_default();
    let changed = last.filter(|_| !items.is_empty());
    let undone = changed.is_some_and(|d| !d["undone_at"].is_null());
    let ran = settings["last_at"].as_i64();
    // The app dreamed after the last dream that changed something: that later one found nothing.
    let clean = ran.filter(|t| changed.is_none_or(|d| d["at"].as_i64().unwrap_or_default() < *t));
    let (did, at, model) = match (clean, changed) {
        (Some(t), _) => ("Nothing to tidy".to_string(), when(t), None),
        (None, Some(d)) => (if undone { "Undone".to_string() } else { did_words(d) }, when(d["at"].as_i64().unwrap_or_default()), d["model"].as_str().map(str::to_string)),
        (None, None) => (String::new(), String::new(), None),
    };
    let undo = changed.filter(|_| !undone).and_then(|d| d["id"].as_i64());
    let notes = if undo.is_some() { items.iter().map(|i| (i["text"].as_str().unwrap_or_default().to_string(), why_words(i["why"].as_str().unwrap_or_default()))).collect() } else { Vec::new() };
    Dreaming { on, every, did, at, model, undo, notes }
}

/// `path` as the person reads it: the home folder shown as `~`.
pub fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if !home.as_os_str().is_empty() => Path::new("~").join(rest).display().to_string(),
        _ => path.display().to_string(),
    }
}

fn remembers(n: usize) -> String {
    match n {
        0 => "No notes".into(),
        1 => "1 note".into(),
        n => format!("{n} notes"),
    }
}

thread_local! {
    static STORE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times [`stored`] has read the store on this thread (tests lock the page's cache with it).
pub fn store_reads() -> usize {
    STORE_READS.with(|c| c.get())
}

/// The person's: the files of the store the core opened, and each pilot's own notes as the core counts them.
/// One `memory_notes` read, uncapped, counted per pilot (as the pilots page counts them).
pub fn stored(api: &nova_data::Api, pilots: &[super::data::PilotRow], home: &Path) -> Stored {
    STORE_READS.with(|c| c.set(c.get() + 1));
    let (places, db) = {
        let store = api.store.lock().unwrap();
        let db = store.db_path().map(PathBuf::from);
        let mut places = Vec::new();
        if let Some(db) = &db {
            places.push(tilde(db, home));
        }
        if let Some(log) = store.runlog_root() {
            places.push(tilde(log, home));
        }
        (places, db)
    };
    let ui_store = api.ui_store();
    let (notes, grants_val, dream) = {
        let store = ui_store.lock().unwrap();
        let args = serde_json::json!({ "by": real::ME, "limit": usize::MAX });
        let grants_args = serde_json::json!({ "by": real::ME });
        let call = |cmd: &str, args: &serde_json::Value| nova_data::sequence_core::memapi::call(&store, cmd, args).ok();
        let dreams = call("memory_dreams", &serde_json::json!({ "by": real::ME, "limit": 1 })).unwrap_or_default();
        (
            call("memory_notes", &args),
            call("memory_grants", &grants_args),
            dreaming(&call("memory_dream_settings", &grants_args).unwrap_or_default(), dreams.get(0), real::when),
        )
    };
    let notes = notes
        .as_ref()
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let grants = real::grants_from_value(grants_val.unwrap_or_default());
    let own = |slug: &str| {
        grants.iter().any(|g| {
            g.bot.as_ref() == slug && g.layer.as_ref() == "person" && g.layer_key == real::ME
        })
    };
    let readers = pilots
        .iter()
        .map(|c| (c.slug.clone(), c.name.clone(), own(c.slug.as_ref())))
        .collect();
    // A pilot's own-notes grant draws as its toggle; every other grant is its own row.
    let pilots_own: Vec<&str> = pilots.iter().map(|c| c.slug.as_ref()).collect();
    let grants = grants
        .into_iter()
        .filter(|g| !(g.layer.as_ref() == "person" && pilots_own.contains(&g.bot.as_ref())))
        .collect();
    let pilots = pilots
        .iter()
        .map(|c| {
            (
                c.name.clone(),
                remembers(
                    notes
                        .iter()
                        .filter(|n| n["pilot"].as_str() == Some(c.slug.as_ref()))
                        .count(),
                ),
            )
        })
        .collect();
    Stored {
        places,
        pilots,
        readers,
        grants,
        folder: db.and_then(|d| d.parent().map(Path::to_path_buf)),
        dream,
    }
}

/// The sample's (a render has no store): the sample pilots in the sample's folder, each counted by
/// the sample notes its slug owns.
pub(crate) fn sample_stored(cx: &mut App) -> Stored {
    let pilots = ui(cx)
        .pilots()
        .into_iter()
        .map(|c| (c.name.clone(), remembers(sample_notes(c.slug.as_ref()))))
        .collect();
    let readers = ui(cx)
        .pilots()
        .into_iter()
        .map(|c| {
            (
                c.slug.clone(),
                c.name.clone(),
                c.slug.as_ref() == "researcher",
            )
        })
        .collect();
    let grants = vec![real::GrantRow {
        bot: "helper".into(),
        layer: "workspace".into(),
        layer_key: "acme".into(),
        by: "you".into(),
    }];
    Stored {
        places: vec!["~/Sequence/sequence.db".into(), "~/Sequence/runlogs".into()],
        pilots,
        readers,
        grants,
        folder: None,
        dream: sample_dream(cx),
    }
}

/// The sample notes `slug` wrote: the explainer's count for its pilot row.
fn sample_notes(slug: &str) -> usize {
    MEMORY_NOTES.iter().filter(|n| n.1 == Some(slug)).count()
}

/// What the sample says a Pilot remembers ("1 note"): its own sample notes, as the Memory page counts them.
pub fn sample_remembers(slug: &str) -> String {
    remembers(sample_notes(slug))
}

/// Every sample note: the search's count, so it adds up to the Pilots' counts and the person's own.
pub fn sample_total() -> usize {
    MEMORY_NOTES.len()
}

/// A store path's file name, for the store row's title.
pub(crate) fn file_name(at: &str) -> &str {
    at.rsplit(std::path::MAIN_SEPARATOR).next().unwrap_or(at)
}

/// The sample's dream switch (a render has no store).
struct SampleDream(bool);
impl Default for SampleDream {
    fn default() -> Self {
        SampleDream(true)
    }
}
impl gpui::Global for SampleDream {}

/// The sample's last dream: what a day's dream on its notes did.
fn sample_dream(cx: &mut App) -> Dreaming {
    let notes = [
        ("Deploys go out on Friday from the release branch", "Merged"),
        ("The hero copy is final", "Merged"),
        ("Reviews need two approvals", "Merged"),
        ("Renamed the login test for ticket 12", "About finished work"),
        ("Bumped the cache size for the import job", "About finished work"),
    ];
    Dreaming {
        on: cx.default_global::<SampleDream>().0,
        every: "Daily".into(),
        did: "Merged 3 notes, removed 2 about finished work".into(),
        at: "2h ago".into(),
        model: Some("Haiku 5.5".into()),
        undo: Some(0),
        notes: notes.iter().map(|(t, w)| (t.to_string(), w.to_string())).collect(),
    }
}

/// The memory dream as the person's store tells it, or the sample's: its Routines row reads this.
pub fn dream(cx: &mut App) -> Dreaming {
    if ui(cx).real.is_some() {
        super::state::ensure(cx);
        let home = cx.try_global::<nova_data::Data>().map(|d| d.paths.home.clone()).unwrap_or_default();
        if let Some(s) = cx.global_mut::<super::state::Ui>().stored(&home) {
            return s.dream;
        }
    }
    sample_dream(cx)
}

/// Turn the dreams that run by themselves on or off: on the person's store, or the sample's.
pub fn set_dream(on: bool, cx: &mut App) -> Result<(), String> {
    let done = match ui(cx).real.as_ref() {
        Some(r) => real::set_dreaming(&r.api, on),
        None => {
            cx.default_global::<SampleDream>().0 = on;
            Ok(())
        }
    };
    if cx.has_global::<super::state::Ui>() {
        cx.global_mut::<super::state::Ui>().memory_stale();
    }
    done
}

#[cfg(test)]
mod tests {
    /// The dream's state in plain words, for its Routines row and the Memory page's line: how often it runs, what the
    /// last dream did, when and on which model, and the notes it merged or removed while Undo can bring them back.
    /// Contract change: the caption said "Forgot 2 notes"; Max asked to see the dream "in play anywhere", as a routine
    /// that says what it did in plain words ("Merged 3 notes, removed 2 about finished work") with the model it used.
    #[test]
    fn the_dream_says_what_it_did_in_plain_words() {
        use serde_json::json;
        let when = |_| "2h ago".to_string();
        let on = json!({ "enabled": true, "every_days": 1 });
        let d = super::dreaming(&on, None, when);
        assert_eq!((d.on, d.every.as_str(), d.did.as_str(), d.at.as_str(), d.undo, d.model.clone()), (true, "Daily", "", "", None, None), "no dream yet: nothing to say");
        assert_eq!(d.line(), "");
        let item = |text: &str, why: &str| json!({ "uid": text, "topic": "t", "text": text, "why": why });
        let last = json!({
            "id": 4, "at": 1, "model": "Haiku 5.5", "undone_at": null,
            "duplicates": 1, "same_meaning": 2, "finished": 2, "expired": 0, "unused": 0,
            "items": [item("a", "duplicate"), item("b", "same_meaning"), item("c", "same_meaning"), item("d", "finished"), item("e", "finished")],
        });
        let d = super::dreaming(&on, Some(&last), when);
        assert_eq!((d.did.as_str(), d.at.as_str(), d.model.as_deref(), d.undo), ("Merged 3 notes, removed 2 about finished work", "2h ago", Some("Haiku 5.5"), Some(4)));
        assert_eq!(d.line(), "Merged 3 notes, removed 2 about finished work, 2h ago");
        assert_eq!(d.notes.len(), 5, "every note it merged or removed: {:?}", d.notes);
        assert_eq!(d.notes[0], ("a".to_string(), "Merged".to_string()));
        assert_eq!(d.notes[4], ("e".to_string(), "About finished work".to_string()));
        // The rules alone: no model, and the reasons they have.
        let rules = json!({ "id": 5, "at": 1, "model": null, "undone_at": null, "expired": 1, "unused": 2, "duplicates": 0, "same_meaning": 0, "finished": 0, "items": [item("x", "expired"), item("y", "unused"), item("z", "unused")] });
        let d = super::dreaming(&json!({ "enabled": true, "every_days": 7 }), Some(&rules), when);
        assert_eq!((d.every.as_str(), d.did.as_str(), d.model.clone()), ("Weekly", "Removed 1 note out of date and 2 unused for 90 days", None));
        let one = json!({ "id": 6, "at": 1, "duplicates": 1, "items": [item("a", "duplicate")] });
        assert_eq!(super::dreaming(&on, Some(&one), when).did, "Merged 1 note");
        // Undone: said so, nothing to bring back, no notes listed.
        let undone = json!({ "id": 4, "at": 1, "undone_at": 9, "duplicates": 1, "items": [item("a", "duplicate")] });
        let d = super::dreaming(&json!({ "enabled": false, "every_days": 3 }), Some(&undone), when);
        assert_eq!((d.on, d.every.as_str(), d.did.as_str(), d.undo, d.notes.len()), (false, "Every 3 days", "Undone", None, 0));
        // The app dreamed again after that dream and found nothing: the line says so, and Undo still takes the older one back.
        let later = json!({ "enabled": true, "every_days": 1, "last_at": 5 });
        let d = super::dreaming(&later, Some(&last), when);
        assert_eq!((d.did.as_str(), d.undo, d.model.clone()), ("Nothing to tidy", Some(4), None));
        assert_eq!(d.line(), "Nothing to tidy, 2h ago");
        let same = json!({ "enabled": true, "every_days": 1, "last_at": 1 });
        assert_eq!(super::dreaming(&same, Some(&last), when).did, "Merged 3 notes, removed 2 about finished work");
        assert_eq!(super::dreaming(&later, None, when).did, "Nothing to tidy");
        // The Memory page's one quiet line.
        assert_eq!(super::dreaming(&on, Some(&last), when).memory_line(), "Last dream 2h ago: merged 3 notes, removed 2 about finished work");
        assert_eq!(super::dreaming(&on, None, when).memory_line(), "");
    }

    /// The explainer's per-pilot counts are the sample notes each pilot owns (#1597 dropped the
    /// graph the counts used to come from).
    #[test]
    fn the_sample_counts_cover_the_pilot_notes() {
        assert_eq!(super::sample_notes("researcher"), 1);
        assert_eq!(super::sample_notes("scout"), 1);
        assert_eq!(super::sample_notes("atlas"), 1);
        assert_eq!(super::MEMORY_NOTES.iter().filter(|n| n.1.is_some()).count(), 3);
    }

    /// The sample's numbers add up: the search counts the same notes the Pilots' rows count, with the person's own,
    /// and a Pilot's editor says what its Memory row here says (the search said 412 beside three Pilots of 1 note).
    #[test]
    fn the_sample_total_is_the_pilots_notes_and_the_persons() {
        let pilots: usize = ["researcher", "scout", "atlas"].iter().map(|s| super::sample_notes(s)).sum();
        let own = super::MEMORY_NOTES.iter().filter(|n| n.1.is_none()).count();
        assert_eq!(super::sample_total(), pilots + own);
        assert_eq!(super::sample_remembers("researcher"), "1 note");
        assert_eq!(super::remembers(0), "No notes", "a Pilot with none says so plainly, no filler 'yet'");
    }
}
