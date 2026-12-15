//! The bytes the harness puts in front of a turn's own words (AI-performance step 1), measured through the same calls
//! the live path makes: the `<sequence>` preamble (`context::preamble_with` around `context::brief_in`; a Pilot's
//! `pilots::profile_block` plus `matememory::prompt_block` of `Store::mate_recall_in`; a direct message adds
//! `dm::DM_NOTE`), the shared `<memory>` block (`Store::recall_turn_for`), and the `seq` MCP server's instructions and
//! `tools/list` (`HarnessServer::listed_tools`, assembled the way `seqd mcp` assembles it, `daemon/src/cli.rs`). Bytes
//! are UTF-8; estimated tokens are bytes / 4 (`context::estimate_tokens`). Each fixture's total is held under a ceiling
//! 15% above its measured size, so a growth fails here, not on a bill.
use seq_mcp::{
    Caller, Caps, Decision, DelegateArgs, Harness, HarnessError, HarnessServer, MemoryEntry,
    TaskResult,
};
use sequence_core::context::{brief_in, preamble_with, Setting};
use sequence_core::matememory as mm;
use sequence_core::sync::Mutex;
use sequence_core::teammates::Teammate;
use sequence_core::threadtools::Scope;
use sequence_core::Store;
use serde_json::{json, Value};
use std::sync::Arc;

/// The request every fixture packs (recall ranking is deterministic for a fixed prompt and store).
const REQUEST: &str = "ship the pricing page update";
/// The context budget a live turn packs to (`seq-shell` turn.rs).
const TURN_BUDGET: usize = 24_000;
/// The three shared notes every fixture keeps (the person's global notes a turn always reads).
const SHARED_NOTES: [(&str, &str); 3] = [
    (
        "deploy-target",
        "the deploy target is the staging cluster, never production",
    ),
    (
        "billing-model",
        "seats are billed per active editor, not per signup",
    ),
    ("style", "keep replies short; the person reads on a phone"),
];

fn tok(bytes: usize) -> usize {
    bytes.div_ceil(4)
}

/// A host that serves the fixed capabilities a fixture asks for; everything else is the trait default.
struct Host(Caps);

#[async_trait::async_trait]
impl Harness for Host {
    async fn caps(&self, _: &Caller) -> Caps {
        self.0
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
}

/// The `tools/list` payload (names, descriptions, lean input schemas) as `seqd mcp` returns it: the seq server's own
/// tools for this run's depth and caps, plus its thread's when the run acts in one (`daemon/src/cli.rs` reads
/// SEQUENCE_THREAD_* the same way). Returns (whole JSON array, per-tool name and size).
async fn tool_list(
    caps: Caps,
    depth: u32,
    thread: Option<seq_mcp::thread::ThreadServer>,
) -> (usize, Vec<(String, usize)>) {
    let mut server = HarnessServer::new(
        Arc::new(Host(caps)),
        Caller {
            run_id: "budget".into(),
            depth,
        },
        seq_mcp::DEFAULT_MAX_DEPTH,
    );
    if let Some(t) = thread {
        server = server.with_thread(t);
    }
    let tools = server.listed_tools().await;
    let per_tool = tools
        .iter()
        .map(|t| (t.name.to_string(), serde_json::to_string(t).unwrap().len()))
        .collect();
    (serde_json::to_string(&tools).unwrap().len(), per_tool)
}

fn thread_server(store: Store, thread_id: i64, read_only: bool) -> seq_mcp::thread::ThreadServer {
    seq_mcp::thread::ThreadServer::new(
        Arc::new(Mutex::new(store)),
        Scope {
            thread_id,
            pilot: "claude".into(),
            read_only,
            on_its_own: false,
        },
    )
}

/// `dm::DM_NOTE` is appended to a direct message's role lines in seq-shell (`turn.rs`), a crate this test cannot link
/// (its seq-peer edge would put network code on the seqd manifest walk). The constant's own string is read out of its
/// source, so the budget follows the real bytes; a shape it does not know fails loudly.
fn dm_note() -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../seq-shell/src/dm.rs");
    let src = std::fs::read_to_string(path).expect("seq-shell's dm.rs is readable");
    let marker = "pub const DM_NOTE: &str = \"";
    let start = src
        .find(marker)
        .expect("dm.rs keeps DM_NOTE a plain literal")
        + marker.len();
    let end = src[start..]
        .find("\";")
        .map(|i| start + i)
        .expect("DM_NOTE ends its string literal");
    src[start..end].to_string()
}

/// A Pilot (`atlas`, like the preset) with a job, instructions, rules, an ask-before list and skills. The skills are
/// resolved the way `teammates::profile` resolves them (from Sequence's shipped set, so the block does not depend on
/// this machine's skills folder).
fn pilot() -> Teammate {
    serde_json::from_value(json!({
        "id": "atlas",
        "name": "Atlas",
        "role": "coding",
        "agent": "claude",
        "model": "sonnet",
        "job": "Build what is handed over, in its own worktree, and prove it works.",
        "permission": "act_then_tell",
        "ask_before": ["email", "merge", "spend"],
        "skills": ["test-first", "commit-hygiene", "no-such-skill"],
        "instructions": "Keep changes small, run the touched gate, and name what you did not verify.",
        "done_when": "The touched gate is green and the report names the evidence.",
        "rules": ["Never weaken a test.", "Fake binaries only."],
        "memory": { "read": ["own", "workspace"] }
    }))
    .expect("a teammate")
}

fn skills_for(t: &Teammate) -> Vec<sequence_core::skills::Skill> {
    let shipped = sequence_core::skills::builtin_skills();
    t.pilot
        .skills
        .iter()
        .map(|id| {
            shipped
                .iter()
                .find(|s| s.dir == *id || s.name == *id)
                .cloned()
                .unwrap_or_else(|| sequence_core::skills::Skill {
                    name: id.clone(),
                    description: String::new(),
                    scope: "user".into(),
                    dir: id.clone(),
                    enabled: true,
                })
        })
        .collect()
}

/// A store with the three shared notes (`SHARED_NOTES`) and a thread the turn reads as.
fn store_with_shared() -> (tempfile::TempDir, Store, i64) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("s.db")).unwrap();
    let thread_id = store.create_thread("a chat", "claude", None).unwrap();
    for (k, b) in SHARED_NOTES {
        store.remember("personal", k, b, "user").unwrap();
    }
    (dir, store, thread_id)
}

/// A Pilot's store: the shared notes and twenty of its own (`mate_remember`, recalled by `mate_recall_in`).
fn pilot_store() -> (tempfile::TempDir, Store, i64, Teammate) {
    let (dir, store, thread_id) = store_with_shared();
    let t = pilot();
    for i in 0..20 {
        store
            .mate_remember(
                &t.id,
                mm::GLOBAL,
                &format!(
                    "note {i:02}: the person asked that pricing pages cite their source and its date"
                ),
                None,
            )
            .unwrap();
    }
    (dir, store, thread_id, t)
}

/// The shared `<memory>` block a fresh session's turn is given, as `turn.rs` packs it.
fn memory_block(store: &Store, thread_id: i64) -> String {
    let reader = store.memory_tags_for_thread(thread_id).unwrap();
    store
        .recall_turn_for(REQUEST, TURN_BUDGET, &reader)
        .unwrap()
        .block(None)
        .0
}

/// One fixture's overhead: every byte of the harness's own text a model request pays for, by section (largest first),
/// then the totals. `first_turn` is what a fresh session's first request carries (MCP instructions and the tool list
/// once, the preamble with the tools note a non-Claude agent gets in the prompt, the memory block); `next_turn` is
/// what a warm turn of a session that continues carries (the setting line plus, for a Pilot's own turn, its @id
/// line — the persona's first line — and the memory block; every 8th warm turn resends the full persona).
struct Overhead {
    name: &'static str,
    rows: Vec<(String, usize)>,
    first_turn: usize,
    next_turn: usize,
}

fn assemble(
    name: &'static str,
    mut rows: Vec<(String, usize)>,
    first_turn: usize,
    next_turn: usize,
) -> Overhead {
    rows.sort_by_key(|(_, b)| std::cmp::Reverse(*b));
    Overhead {
        name,
        rows,
        first_turn,
        next_turn,
    }
}

/// The added bytes a first turn of a non-Claude agent carries for the tools note (the note itself and its newline);
/// the note reads once in the MCP instructions for Claude, so it is never in its prompts.
fn note_in_prompt() -> usize {
    sequence_core::context::HARNESS_TOOLS_NOTE.len() + 1
}

/// A lead's turn in a plain one-to-one chat: the setting line only, no teammates, no project.
async fn plain_chat() -> Overhead {
    let (_dir, store, thread_id) = store_with_shared();
    let memory = memory_block(&store, thread_id);
    let brief = brief_in(Setting::Chat, None);
    let role = preamble_with(false, Some(&brief));
    let noted = preamble_with(true, Some(&brief));
    let instructions = seq_mcp::instructions_at(0, seq_mcp::DEFAULT_MAX_DEPTH);
    let thread = thread_server(store, thread_id, false);
    let (tools, _) = tool_list(Caps::default(), 0, Some(thread)).await;
    assemble(
        "plain_chat",
        vec![
            ("mcp tools/list".into(), tools),
            ("<memory> block (3 shared notes)".into(), memory.len()),
            ("<sequence> preamble, next turns".into(), role.len()),
            ("mcp instructions (tools note)".into(), instructions.len()),
            ("tools note in first-turn prompt".into(), note_in_prompt()),
            ("first-turn preamble (+tools note)".into(), noted.len()),
        ],
        instructions.len() + tools + noted.len() + memory.len(),
        role.len() + memory.len(),
    )
}

/// A Pilot's own persona lines (its profile block, then its memory), as `teammates::brief_with_memory` builds them.
fn pilot_persona(store: &Store, t: &Teammate, project: Option<&str>) -> (usize, usize, String) {
    let skills = skills_for(t);
    let profile = sequence_core::pilots::profile_block(t, &skills);
    let given = store
        .mate_recall_in(&t.id, project, mm::PROMPT_TOKENS)
        .unwrap();
    let memory = mm::prompt_block(&given);
    (profile.len(), memory.len(), format!("{profile}\n{memory}"))
}

/// A Pilot's direct message with the person: its persona and memory, `dm::DM_NOTE`, the DM tool set (read-only
/// thread, `Caps::dm`), on the same shared notes.
async fn pilot_dm() -> Overhead {
    let (_dir, store, thread_id, t) = pilot_store();
    let memory = memory_block(&store, thread_id);
    let (profile, mate_block, persona) = pilot_persona(&store, &t, None);
    let dm = dm_note();
    let full = format!("{persona}\n{dm}");
    let brief = brief_in(Setting::Chat, Some(&full));
    let role = preamble_with(false, Some(&brief));
    let noted = preamble_with(true, Some(&brief));
    // A warm turn pays the setting line and the @id line (the persona's first line) only; the full
    // `role` goes out on a fresh session, a native resume and every 8th warm turn (turn.rs).
    // The persona's first line that is not a section heading, as `teammates::turn_persona` sends it.
    let id_line = full
        .lines()
        .find(|l| !l.starts_with("## ") && !l.trim().is_empty());
    let warm = preamble_with(false, Some(&brief_in(Setting::Chat, id_line)));
    let instructions = seq_mcp::instructions_at(0, seq_mcp::DEFAULT_MAX_DEPTH);
    let thread = thread_server(store, thread_id, true);
    let caps = Caps {
        dm: true,
        teammate: true,
        ..Caps::default()
    };
    let (tools, _) = tool_list(caps, 0, Some(thread)).await;
    assemble(
        "pilot_dm_20",
        vec![
            ("mcp tools/list".into(), tools),
            ("<sequence> preamble, next turns (warm)".into(), warm.len()),
            (
                "<sequence> preamble, every 8th warm turn".into(),
                role.len(),
            ),
            ("  pilot profile block".into(), profile),
            ("  mate memory block (20 notes)".into(), mate_block),
            ("  dm note".into(), dm.len()),
            ("<memory> block (3 shared notes)".into(), memory.len()),
            ("mcp instructions (tools note)".into(), instructions.len()),
            ("tools note in first-turn prompt".into(), note_in_prompt()),
            ("first-turn preamble (+tools note)".into(), noted.len()),
        ],
        instructions.len() + tools + noted.len() + memory.len(),
        warm.len() + memory.len(),
    )
}

/// A Pilot's working turn with every harness connector on: browser, computer, its memory and a git worktree, in a
/// project, on the same persona and notes.
async fn pilot_connectors() -> Overhead {
    let (_dir, store, thread_id, t) = pilot_store();
    let project = "/p/app";
    let memory = memory_block(&store, thread_id);
    let (profile, mate_block, persona) = pilot_persona(&store, &t, Some(project));
    let brief = brief_in(Setting::Project, Some(&persona));
    let role = preamble_with(false, Some(&brief));
    let noted = preamble_with(true, Some(&brief));
    // A warm turn pays the setting line and the @id line (the persona's first line) only; the full
    // `role` goes out on a fresh session, a native resume and every 8th warm turn (turn.rs).
    let warm = preamble_with(
        false,
        Some(&brief_in(Setting::Project, persona.lines().next())),
    );
    let instructions = seq_mcp::instructions_at(0, seq_mcp::DEFAULT_MAX_DEPTH);
    let thread = thread_server(store, thread_id, false);
    let caps = Caps {
        browser: true,
        computer: true,
        teammate: true,
        worktree: true,
        ..Caps::default()
    };
    let (tools, _) = tool_list(caps, 0, Some(thread)).await;
    assemble(
        "pilot_all_connectors",
        vec![
            ("mcp tools/list".into(), tools),
            ("<sequence> preamble, next turns (warm)".into(), warm.len()),
            (
                "<sequence> preamble, every 8th warm turn".into(),
                role.len(),
            ),
            ("  pilot profile block".into(), profile),
            ("  mate memory block (20 notes)".into(), mate_block),
            ("<memory> block (3 shared notes)".into(), memory.len()),
            ("mcp instructions (tools note)".into(), instructions.len()),
            ("tools note in first-turn prompt".into(), note_in_prompt()),
            ("first-turn preamble (+tools note)".into(), noted.len()),
        ],
        instructions.len() + tools + noted.len() + memory.len(),
        warm.len() + memory.len(),
    )
}

/// The first-turn totals this commit measures (bytes: mcp instructions + tools/list + first-turn preamble + memory
/// block); each ceiling is 15% above, so a new line in a preamble or a wordier tool description fails here.
/// Changed contract (lane C): `repo` joined the always-listed tools (+~390 B of schema), so the two non-DM
/// measurements moved; the DM run does not list it and is unchanged.
/// Changed contract (docs/genui-plan.md slice 7a): the thread tools list `goal_set` (+472 B), so plain_chat is
/// measured again at 11,146 B.
/// Changed contract: a direct message keeps its thread's read-only tools again (main's behaviour,
/// restored), so pilot_dm_20's tools/list carries them; the delegate wording slimmed the other way (8,298 B measured with both).
/// Changed contract: the one `browser` tool is eight `browser_*` tools under a 2,560-byte cap of
/// their own (seq-mcp `the_eight_browser_tools_stay_under_their_byte_cap`), so the run with the browser on is measured
/// again at 19,410 B; the other two do not list the browser and are unchanged.
/// Changed contract (lane C1): the eight defer behind `find_tools`/`use_tool` and the slimmer descriptions (10,385 B
/// of tools/list for a lead with the browser on) remeasured all three: plain_chat 9,994, pilot_dm_20 8,019,
/// pilot_all_connectors 16,148.
const MEASURED: [(&str, usize); 3] = [
    ("plain_chat", 9_994),
    ("pilot_dm_20", 8_019),
    ("pilot_all_connectors", 16_148),
];

fn check(o: &Overhead, measured: usize) {
    let ceiling = measured.saturating_mul(115) / 100;
    assert!(
        o.first_turn <= ceiling,
        "{}: first-turn harness overhead is {} B (~{} tok), over the budget {} B (measured {} B, ceiling measured +15%); sections: {:?}",
        o.name,
        o.first_turn,
        tok(o.first_turn),
        ceiling,
        measured,
        o.rows
    );
}

fn report(o: &Overhead) {
    eprintln!("\n== {} ==", o.name);
    for (k, b) in &o.rows {
        eprintln!("{b:>6} B  ~{:>4} tok  {k}", tok(*b));
    }
    eprintln!(
        "{:>6} B  ~{:>4} tok  FIRST-TURN TOTAL\n{:>6} B  ~{:>4} tok  next-turn total",
        o.first_turn,
        tok(o.first_turn),
        o.next_turn,
        tok(o.next_turn)
    );
}

#[tokio::test]
async fn harness_preamble_stays_within_budget() {
    for (o, (name, measured)) in [
        (plain_chat().await, MEASURED[0]),
        (pilot_dm().await, MEASURED[1]),
        (pilot_connectors().await, MEASURED[2]),
    ] {
        assert_eq!(o.name, name, "fixture order matches MEASURED");
        report(&o);
        check(&o, measured);
    }
}

/// Positive control: a deliberately padded section trips the same check (the ceiling must catch growth, not only
/// confirm today).
#[tokio::test]
async fn a_padded_section_trips_the_budget() {
    let mut padded = plain_chat().await;
    let measured = padded.first_turn;
    padded.first_turn += measured / 5 + 1;
    let tripped = std::panic::catch_unwind(|| check(&padded, measured));
    assert!(
        tripped.is_err(),
        "a padded section (+20%) did not trip the budget"
    );
}
