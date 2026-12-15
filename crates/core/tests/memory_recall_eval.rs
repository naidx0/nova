//! A memory recall eval by stratum (ticket 29, agent-performance proposal 3). `memory_layer_bench.rs` reports 14/14
//! relevant notes and a mean reciprocal rank of 1.0, but every one of its queries shares words with its note, and the
//! recall is lexical. This file measures what that number cannot: **paraphrase** (a query with no word of the note),
//! **inflection** (a query with another form of the note's word), **updates** (an older note superseded by a newer
//! one), **abstention** (a query no note answers), **composition** (a query only two or three notes together answer),
//! **scope leaks** (a note of another project, chat or workspace) and **scale** (500 and 5,000 notes: time and the
//! byte budget). It measures; it changes no ranking.
//!
//! Two engines are measured, each as it is called: the chat turn's recall (`recall.rs`, [`Store::recall_turn_for`])
//! and the layered memory's (`memlayers.rs`, [`Store::mem_recall`], what a bot reads with a grant). No model call and
//! nothing random: every note, query and permutation is written down or derived below, so a run is repeatable and a
//! number is recomputable.
//!
//! `cargo test -p sequence-core --test core_suite memory_recall_eval:: -- --nocapture` prints the table in
//! docs/ARCH-permissions-and-memory.md (part 2, "Recall eval"). The floors below are that table; a change that
//! makes a stratum worse fails here, and one that makes it better should raise its floor in the same commit.
//! `leaks` has a hard floor of 0.
//!
//! What the numbers read: a **hit** is a relevant note in the block the turn is given (chat turn) or among the entries
//! picked (layered); **ranked** is a relevant note that the query's words ranked in (not one that was there as
//! pinned or recent); **MRR** is the reciprocal rank of the first relevant note among the word-ranked ones, 0 for a
//! query that ranked none (a composition query that needs every note counts at its deepest note). The relevant notes
//! are written first and the filler after them, so the 5 "recent" notes are
//! filler and a relevant note is never a hit by luck.
use sequence_core::memembed::Embedder;
use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use sequence_core::memreader::{
    ChatRecall, LayeredRecall, MemoryReader, Pick, Recalled, Seat, Skip, Why,
};
use sequence_core::recall::{fts_terms, is_stop_word};
use sequence_core::store::MemoryTags;
use sequence_core::Store;
use std::time::Duration;

/// The CPU time this thread has spent. A recall's time is the read's own work, which other jobs on the machine do not
/// stretch the way they stretch wall time (issue 1252: with four cargo jobs beside it the slowest of 500-note recalls
/// read 105 to 306 ms of wall time against a 100 ms ceiling). A read runs on the calling thread (one SQLite connection,
/// nothing spawned), so this counts all of it. On Windows, the cycles the thread ran at the rate a spin that nobody
/// preempted reads (wall time there stretched under load the way it does everywhere); elsewhere, wall time.
fn thread_cpu() -> Duration {
    #[cfg(unix)]
    {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: a valid out pointer to a timespec on this stack.
        let rc = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
        assert_eq!(rc, 0, "clock_gettime(CLOCK_THREAD_CPUTIME_ID)");
        Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::GetCurrentThread;
        use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;
        fn cycles() -> u64 {
            let mut c = 0u64;
            // SAFETY: the current thread's pseudo handle and a valid out pointer on this stack.
            let ok = unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut c) };
            assert_ne!(ok, 0, "QueryThreadCycleTime");
            c
        }
        // Cycles per nanosecond: the most any of 20 one-millisecond spins ran, as a preempted spin reads fewer.
        static PER_NS: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
        let rate = *PER_NS.get_or_init(|| {
            (0..20)
                .map(|_| {
                    let (c, t) = (cycles(), std::time::Instant::now());
                    while t.elapsed() < Duration::from_millis(1) {}
                    (cycles() - c) as f64 / t.elapsed().as_nanos() as f64
                })
                .fold(0.0, f64::max)
        });
        Duration::from_nanos((cycles() as f64 / rate) as u64)
    }
    #[cfg(not(any(unix, windows)))]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The corpus
// ---------------------------------------------------------------------------------------------------------------

/// (key, body, literal query, paraphrase query). The literal query shares words with the note, as the bench's do; the
/// paraphrase asks for the same note and shares none (checked by `the_fixture_is_what_it_says`).
const CASES: &[(&str, &str, &str, &str)] = &[
    ("deploy-target", "Production deploys go through Vercel from the main branch; preview deployments are disabled for this repository.", "deploy to production from the main branch", "ship the website live"),
    ("lint-gate", "Run cargo clippy --workspace --all-targets -- -D warnings before every commit; the hook rejects warnings.", "run clippy before every commit", "the code style tool refuses my submission"),
    ("test-fakes", "Tests use the fake binaries in tests/fixtures/fake-bins; never call a real claude or codex CLI.", "use the fake binaries and not the real claude cli in tests", "can I hit the actual vendor tools while verifying"),
    ("line-endings", "Core Rust files are stored with CRLF; keep each file's own line endings and check git diff --ignore-cr-at-eol.", "keep each file's line endings and check the git diff", "everything looks rewritten when I save on Windows"),
    ("package-manager", "The UI uses npm with a lockfile; run npm ci, never pnpm or yarn.", "run npm ci for the ui lockfile", "which dependency installer is standard for the frontend"),
    ("db-migrations", "Schema changes go in a numbered migration in store.rs; bump SCHEMA_VERSION and add a test that upgrades from the previous version.", "add a numbered migration and bump the schema version", "I am altering a table structure, what else must I touch"),
    ("ci-flaky", "The relay_http test is flaky on CI under load; rerun once before investigating.", "the relay_http test is flaky on CI", "an intermittent networking check fails on the build server sometimes"),
    ("release-notes", "Release notes are written from merged tickets each Friday into docs/RELEASES.md, newest first.", "write the release notes on Friday", "summarise what shipped this week for the changelog"),
    ("approval-modes", "Unattended runs never prompt; Auto asks only for risky commands and Ask prompts for every write.", "do unattended runs prompt in Auto or Ask", "what happens when nobody is around to click allow"),
    ("usage-limits", "The Claude usage window resets five hours after the first message; the weekly cap resets on Monday.", "when does the claude usage window reset", "when can I send more prompts after hitting my quota"),
    ("tone", "Answer briefly, lead with the result, no filler or recap.", "answer briefly and lead with the result", "how verbose should my replies be"),
    ("secrets", "Keys live in environment variables or the OS credential store, never in files.", "where do keys live, environment variables or files", "where do I put the API token for the provider"),
    ("branching", "Branch off main for any change; one pull request per program; never force-push.", "branch off main and open one pull request", "how do I publish my work for review without rewriting history"),
    ("gpu", "One GPU job at a time; training happens on Kaggle, never on the local graphics card.", "can I train on the local GPU or use Kaggle", "can I fine-tune a model on my laptop"),
    ("footer-layout", "The site footer is a three-column grid on desktop and stacks on phones.", "the site footer grid on phones", "bottom of the webpage looks wrong on mobile"),
    ("hero-font", "The home page hero uses the Inter display font at 56px with the blue accent.", "the home page hero Inter font size", "what typeface is used for the big banner headline"),
    ("screenshots", "UI work is not done until a screenshot in light and dark has been looked at.", "take a screenshot in light and dark before calling ui done", "how do I confirm a visual tweak is correct"),
    ("worktrees", "Each builder works in its own git worktree under workspaces; never share node_modules by junction.", "each builder gets its own git worktree", "can two agents edit in parallel without colliding"),
    ("port", "The dev server listens on port 5173 and the daemon on 7421.", "which port does the dev server listen on", "which network endpoint does the local backend bind"),
    ("backup", "The memory database is copied nightly to OneDrive by the backup task.", "is the memory database copied nightly to OneDrive", "is my saved knowledge protected against disk loss"),
];

/// A second paraphrase for each note of [`CASES`], by key, written apart from the first (ticket 59, memory-recall
/// proposal 1): the eval's own paraphrases were seen while any bridge was built, these were not. A held-out query may
/// share a stem with its note by accident; `the_fixture_is_what_it_says` counts how many do and caps it.
const HELDOUT: &[(&str, &str)] = &[
    (
        "deploy-target",
        "how do I get my changes onto the live site",
    ),
    (
        "lint-gate",
        "my git push was blocked by the static analyzer",
    ),
    (
        "test-fakes",
        "should automated checks contact the genuine assistants or stand-ins",
    ),
    (
        "line-endings",
        "my editor converted newline characters across the whole document",
    ),
    (
        "package-manager",
        "what tool do I use to install javascript libraries",
    ),
    (
        "db-migrations",
        "I altered a column, how do I roll the database forward",
    ),
    (
        "ci-flaky",
        "a network check sometimes fails in the pipeline, should I retry",
    ),
    (
        "release-notes",
        "where does the weekly summary of finished work go",
    ),
    (
        "approval-modes",
        "will the agent stop and wait for permission while I am asleep",
    ),
    ("usage-limits", "how long until my allowance renews"),
    ("tone", "should I be wordy or terse when responding"),
    ("secrets", "where should passwords be kept safely"),
    (
        "branching",
        "what is the process for proposing an alteration to the team",
    ),
    ("gpu", "can I run neural network jobs on my own hardware"),
    (
        "footer-layout",
        "the bottom section of the page breaks on small screens",
    ),
    (
        "hero-font",
        "which typeface does the landing banner headline use",
    ),
    (
        "screenshots",
        "what proof do I need before saying the interface task is finished",
    ),
    (
        "worktrees",
        "how do multiple agents avoid stepping on each other's files",
    ),
    ("port", "which socket does the development backend use"),
    (
        "backup",
        "does the knowledge base get duplicated to cloud storage each night",
    ),
];

/// The aliases an agent saves with each note of [`CASES`] (ticket 60), by key: the other words someone might search the
/// note with, 4 to 8, as the `memory` tool asks. Written from the note alone, once, and not changed after a run. They
/// are an authored fixture, written by someone who had read both paraphrase sets: the numbers they give are an upper
/// bound on what a real agent's aliases do, and the real-CLI probe (not part of this eval) is what measures that.
const ALIASES: &[(&str, &str)] = &[
    ("deploy-target", "ship publish release hosting live"),
    ("lint-gate", "linter style checker rejected lints"),
    (
        "test-fakes",
        "mocks stubs offline vendor tools verification",
    ),
    ("line-endings", "newlines windows whitespace unix"),
    (
        "package-manager",
        "dependencies installer frontend javascript libraries node",
    ),
    ("db-migrations", "database table alter upgrade structure"),
    (
        "ci-flaky",
        "intermittent unreliable network build server pipeline",
    ),
    (
        "release-notes",
        "changelog summary shipped weekly finished work",
    ),
    ("approval-modes", "permissions allow autonomous consent"),
    ("usage-limits", "quota allowance prompts credits rate limit"),
    ("tone", "style verbose replies concise terse wordy"),
    ("secrets", "api token password credentials keychain"),
    ("branching", "git review publish history proposal"),
    ("gpu", "model hardware laptop machine"),
    (
        "footer-layout",
        "bottom webpage responsive mobile small screens",
    ),
    ("hero-font", "typeface banner headline typography heading"),
    ("screenshots", "visual verify interface proof image"),
    ("worktrees", "parallel agents isolation checkout collisions"),
    ("port", "network endpoint socket backend address"),
    ("backup", "cloud storage protected duplicate disk loss"),
];

/// (key, body, query): the note holds one word in one form and the query asks with another. The first four have no
/// stem the matching before ticket 59 ("plural s dropped, then prefix") could join; the last two it did join (the
/// controls). The chat index stems with porter since ticket 59 and joins all six; the layered index too since
/// MEMORY-SYNC S1 (it matched whole words and missed all six).
const INFLECTION: &[(&str, &str, &str)] = &[
    (
        "freeze",
        "Deploys are frozen from Friday evening until Monday.",
        "may I go deploying on Saturday",
    ),
    (
        "retry-policy",
        "Network calls retry three times with backoff.",
        "when something fails the code retries",
    ),
    (
        "timeouts",
        "Requests time out after thirty seconds.",
        "was the thing timed out again",
    ),
    (
        "rebase-rule",
        "Always rebase before merging into main.",
        "I rebased and merged yesterday",
    ),
    (
        "shots-folder",
        "Screenshots go in the shots folder.",
        "put a screenshot there",
    ),
    (
        "icons",
        "Icons come from the shared sprite sheet.",
        "where can I find the icon",
    ),
];
const INFLECTION_MISSES: &[&str] = &["freeze", "retry-policy", "timeouts", "rebase-rule"];

/// (older key, older body, newer key, newer body, query). The newer note is written later, under another key (the way
/// an agent writes a correction) and says the old fact is gone.
const UPDATES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "database-host",
        "The database runs on Postgres 14 on the db1 machine.",
        "database-moved",
        "The database moved to Postgres 16 on the db2 machine; db1 is shut down.",
        "which machine hosts the database",
    ),
    (
        "reviewer",
        "Anna reviews every pull request touching the billing code.",
        "reviewer-now",
        "Ben now reviews every pull request touching the billing code; Anna left the team.",
        "who reviews billing pull requests",
    ),
    (
        "test-command",
        "Run the unit tests with npm test.",
        "test-command-fast",
        "Run the unit tests with node scripts/verify.mjs touched; npm test is too slow.",
        "how do I run the unit tests",
    ),
    (
        "accent-color",
        "The accent colour is green.",
        "accent-blue",
        "The accent colour changed to blue after the rebrand.",
        "what is the accent colour",
    ),
    (
        "standup-time",
        "Standup is at 09:00 every weekday.",
        "standup-moved",
        "Standup moved to 10:30 every weekday.",
        "when is standup",
    ),
    (
        "retention",
        "Logs are kept for thirty days.",
        "log-retention-90",
        "Raised to ninety days for audit reasons.",
        "how long are logs kept",
    ),
];
/// (key, older body, newer body, query): the same kind of change written to the same key, so the old text is replaced
/// (chat turn only: a layered entry has no key).
const UPDATES_SAME_KEY: &[(&str, &str, &str, &str)] = &[
    (
        "db-engine",
        "The database engine is Postgres 14 on the db1 machine.",
        "The database engine is Postgres 16 on the db2 machine; db1 is shut down.",
        "which machine hosts the database engine",
    ),
    (
        "owner-of-billing",
        "Anna owns the billing service.",
        "Ben owns the billing service now.",
        "who owns the billing service",
    ),
];

/// Queries no note answers. The first six share no word with any note; the last six (the "traps") share one
/// ordinary word ("deploy", "build", "footer", "release", "run", "test") with a note that is about something else.
const ABSTAIN: &[&str] = &[
    "what is the capital of France",
    "recommend a good pasta recipe",
    "who won the football match yesterday",
    "translate good morning into Spanish",
    "how tall is Mount Everest",
    "explain photosynthesis to a child",
    "how do I deploy a kubernetes cluster to AWS",
    "help me build a sandcastle on the beach",
    "where is the footer of a formal letter signed",
    "what is the release date of the new film",
    "how do I run a marathon in under four hours",
    "test my knowledge of world geography",
];
const ABSTAIN_PLAIN: usize = 6;

/// Composition (ticket 490, Memorilla's Figure 4c): (query, subject, answer, notes in the order a reader follows them).
/// The depth of a query is its number of notes. Only the first note names the subject and only the last holds the
/// answer, joined by a bridge word the query does not have, so no single note answers it; a middle note shares no term
/// with the query at all (`the_composition_fixture_needs_every_note` checks all of it). Written once, not tuned to a run.
#[rustfmt::skip]
const COMPOSED: &[(&str, &str, &str, &[&str])] = &[
    ("which port does the service Dana maintains listen on", "dana", "8443", &["Dana maintains the ledger service since the spring reorganisation.", "The ledger listens on port 8443 behind the internal proxy."]),
    ("on which day does the team behind project Orion hold its retrospective", "orion", "tuesday", &["Project Orion is run by the falcon squad.", "The falcon squad holds its retrospective every Tuesday afternoon."]),
    ("in which city is the data centre that hosts the Kestrel cluster", "kestrel", "frankfurt", &["The Kestrel cluster runs inside the Nordhaven facility.", "Nordhaven is a data centre located in Frankfurt."]),
    ("who approves expenses for the department that runs invoicing", "invoicing", "mbeki", &["Invoicing is run by the treasury department.", "Treasury expenses are approved by Thandi Mbeki."]),
    ("what language does the office in Reykjavik write its reports in", "reykjavik", "icelandic", &["The Reykjavik office belongs to the Aurora division.", "The Aurora division writes its reports in Icelandic."]),
    ("which cache does the app built with the Pelican framework use", "pelican", "redis", &["The mobile checkout app is built with the Pelican framework.", "Mobile checkout uses Redis as its cache."]),
    ("what is the budget code for the vendor who supplies the Zephyr sensors", "zephyr", "7731", &["Zephyr sensors are supplied by Halden Instruments.", "Halden has the budget code 7731 on every purchase order."]),
    ("what colour is the door of the building on Maple Street", "maple", "yellow", &["The building on Maple Street is the Harbour annex.", "The Harbour annex has a yellow door."]),
    ("what port does the database behind the tool Priya owns listen on", "priya", "9411", &["Priya owns the Beacon dashboard tool.", "Beacon stores everything in the Cedar instance.", "The Cedar database listens on port 9411 inside the private network."]),
    ("what language does the manager of the team that owns the Osprey repository speak", "osprey", "hungarian", &["The Osprey repository is owned by the lantern crew.", "The lantern crew answers to Ilona Varga.", "Ilona Varga speaks Hungarian and English at work."]),
    ("which day is the maintenance window of the server that runs the Sprocket job", "sprocket", "thursday", &["The Sprocket job runs on the machine called tundra.", "Tundra sits in rack forty of the west hall.", "Everything in rack forty has its maintenance window on Thursday."]),
    ("in what city does the author of the library used by Vega live", "vega", "lisbon", &["Vega depends on the library named parcel.", "Parcel was written by Tomas Oliveira.", "Tomas Oliveira lives in Lisbon with two cats."]),
    ("which day does the backup of the store that Alder writes to finish", "alder", "saturday", &["Alder writes its events to the Granite bucket.", "Granite is mirrored into the Basalt archive.", "The Basalt backup finishes every Saturday morning."]),
    ("what colour is the logo of the company that acquired the maker of Lumen", "lumen", "violet", &["Lumen is made by Brightwell Labs.", "Brightwell Labs was bought by Corvid Holdings.", "Corvid Holdings has a violet logo on every product."]),
    ("where is the headquarters of the client handled by Tessa's manager", "tessa", "zurich", &["Tessa reports to Marek.", "Marek looks after the Quill account.", "Quill is headquartered in Zurich near the lake."]),
    ("which airport do people fly into to reach the lab that tests Nimbus hardware", "nimbus", "oslo", &["Nimbus hardware is tested at the Fjord lab.", "Fjord shares its campus with Holmen.", "Holmen staff fly into Oslo airport."]),
];

/// Topics of the filler notes (meeting logs): words that overlap the queries only by accident.
const FILLER: &[&str] = &[
    "budget planning",
    "hiring",
    "the offsite",
    "roadmap themes",
    "an office move",
    "the newsletter",
    "a vendor contract",
    "travel policy",
    "onboarding",
    "the staff survey",
];

const PROJECT: &str = "C:/w/acme/app";

fn reader() -> MemoryTags {
    MemoryTags {
        project: Some(PROJECT.into()),
        ..Default::default()
    }
}

fn filler_text(i: usize) -> String {
    let a = FILLER[i % FILLER.len()];
    let b = FILLER[(i * 3 + 1) % FILLER.len()];
    format!("Meeting log {i}: discussed {a} and {b} for the quarter, nothing decided yet.")
}

fn poor_key(i: usize) -> String {
    format!("note{}", i + 1)
}

// ---- one harness over both stores ------------------------------------------------------------------------------

/// The bytes of memory a read is given: a chat turn's 4 KB block, and the same 1,024 estimated tokens for the layered
/// store.
const BYTES: usize = 4096;

/// The stores the contract is implemented by. Every stratum, scope case and scale tier runs over each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Engine {
    Chat,
    Layered,
}
const ENGINES: [Engine; 2] = [Engine::Chat, Engine::Layered];

fn ann() -> Who {
    Who::Person("ann".into())
}

/// One store written for one engine and read only through [`MemoryReader`]. Writes differ by store (a note has a key,
/// a layered entry has a place); reads do not.
struct Bench {
    engine: Engine,
    s: Store,
    seat: Seat,
}

impl Bench {
    fn new(engine: Engine) -> Bench {
        let s = Store::memory_db().unwrap();
        let place = match engine {
            Engine::Chat => Place {
                project: Some(PROJECT.into()),
                ..Place::default()
            },
            Engine::Layered => Place::workspace(&s.create_workspace("Acme", "ann").unwrap().id),
        };
        Bench {
            engine,
            s,
            seat: Seat { who: ann(), place },
        }
    }
    fn reader(&self) -> Box<dyn MemoryReader + '_> {
        match self.engine {
            Engine::Chat => Box::new(ChatRecall(&self.s)),
            Engine::Layered => Box::new(LayeredRecall(&self.s)),
        }
    }
    fn name(&self) -> &'static str {
        self.reader().name()
    }
    /// A note has a key the query's words can match (chat); a layered entry has none.
    fn has_keys(&self) -> bool {
        self.engine == Engine::Chat
    }
    fn chat_id(&self, key: &str) -> i64 {
        self.s
            .recall("", i64::MAX)
            .unwrap()
            .into_iter()
            .find(|m| m.key == key)
            .unwrap_or_else(|| panic!("no note {key}"))
            .id
    }
    /// Write a note (the chat store's `scope` and `key`, with aliases if given); its id.
    fn put(&self, scope: &str, key: &str, body: &str, aliases: Option<&str>) -> i64 {
        match self.engine {
            Engine::Chat => {
                match aliases {
                    // An agent's save, with the aliases it was asked for (ticket 60).
                    Some(a) => self
                        .s
                        .remember_agent_note_aliased(scope, key, body, Some(a), "you", &reader())
                        .unwrap(),
                    None => self
                        .s
                        .remember_in_project(scope, key, body, "you", Some(PROJECT))
                        .unwrap(),
                }
                self.chat_id(key)
            }
            // The layered store keeps aliases too (MEMORY-SYNC S1); it has no key.
            Engine::Layered => {
                let opts = MemOpts {
                    aliases: aliases.unwrap_or_default().into(),
                    ..MemOpts::default()
                };
                self.s
                    .mem_remember(&ann(), &self.seat.place, Layer::Workspace, body, &opts)
                    .unwrap()
                    .id
            }
        }
    }
    /// A layered entry on `topic` (MEMORY-SYNC S3); its id.
    fn on_topic(&self, topic: &str, body: &str) -> i64 {
        let opts = MemOpts {
            topic: topic.into(),
            ..MemOpts::default()
        };
        self.s
            .mem_remember(&ann(), &self.seat.place, Layer::Workspace, body, &opts)
            .unwrap()
            .id
    }
    /// A filler note, written without looking up its id (the scale tiers write thousands).
    fn log(&self, key: &str, body: &str) {
        match self.engine {
            Engine::Chat => self
                .s
                .remember_in_project("team", key, body, "you", Some(PROJECT))
                .unwrap(),
            Engine::Layered => {
                self.s
                    .mem_remember(
                        &ann(),
                        &self.seat.place,
                        Layer::Workspace,
                        body,
                        &MemOpts::default(),
                    )
                    .unwrap();
            }
        }
    }
    fn note(&self, key: &str, body: &str) -> i64 {
        self.put("workspace", key, body, None)
    }
    /// A pinned note; its id.
    fn pinned(&self, key: &str, body: &str) -> i64 {
        match self.engine {
            Engine::Chat => {
                let id = self.note(key, body);
                assert!(self
                    .s
                    .pin_memory_in("workspace", key, Some(PROJECT), true)
                    .unwrap());
                id
            }
            Engine::Layered => {
                let pin = MemOpts {
                    pinned: true,
                    ..Default::default()
                };
                self.s
                    .mem_remember(&ann(), &self.seat.place, Layer::Workspace, body, &pin)
                    .unwrap()
                    .id
            }
        }
    }
    /// Replace note `id` (key `key`) by `body` the way each store replaces: the chat store rewrites the key, the layered
    /// store supersedes the entry. The id given from now on.
    fn replace(&self, id: i64, key: &str, body: &str) -> i64 {
        match self.engine {
            Engine::Chat => {
                self.s
                    .remember_in_project("workspace", key, body, "you", Some(PROJECT))
                    .unwrap();
                self.chat_id(key)
            }
            Engine::Layered => {
                self.s
                    .mem_supersede(&ann(), &self.seat.place, id, body)
                    .unwrap()
                    .id
            }
        }
    }
    fn ask(&self, q: &str) -> Outcome {
        self.ask_within(q, BYTES)
    }
    fn ask_within(&self, q: &str, bytes: usize) -> Outcome {
        let reader = self.reader();
        let t = thread_cpu();
        let wall = std::time::Instant::now();
        let r = reader.read(&self.seat, q, bytes).unwrap();
        // CPU time does not see a sleep or a blocking wait, so a loose wall ceiling stays beside it: 20 times the
        // 100 ms CPU ceiling, which four cargo jobs beside the run never stretched a read to (issue 1252 saw 306 ms).
        assert!(
            wall.elapsed() < Duration::from_secs(2),
            "a recall waited {:?} of wall time for {q:?}",
            wall.elapsed()
        );
        Outcome {
            ns: (thread_cpu() - t).as_nanos(),
            r,
        }
    }
}

/// The ids of the notes [`world`] wrote, by the fixture's key.
struct Ids(Vec<(String, i64)>);

impl Ids {
    fn of(&self, key: &str) -> i64 {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .unwrap_or_else(|| panic!("no id for {key}"))
            .1
    }
}

/// A deterministic embedder for the semantic-channel rows (the `mem_vec` store, the cosine ranking): a fixed synonym
/// map canonicalizes a word onto the note word it means, and every canonical word gets its own axis. No model call,
/// nothing random: a paraphrase that shares no word with its note still shares directions with it.
const DIM: usize = 128;
const SYNONYMS: &[(&str, &str)] = &[
    // deploy-target: "ship the website live" ~ "Production deploys go through Vercel ... preview deployments"
    ("ship", "deploy"),
    ("live", "deploy"),
    ("website", "deploy"),
    ("production", "deploy"),
    ("deploys", "deploy"),
    ("deployments", "deploy"),
    ("vercel", "deploy"),
    // lint-gate: "the code style tool refuses my submission" ~ "cargo clippy ... the hook rejects ... every commit"
    ("code", "lint"),
    ("style", "lint"),
    ("tool", "lint"),
    ("clippy", "lint"),
    ("refuses", "reject"),
    ("rejects", "reject"),
    ("submission", "commit"),
    // test-fakes: "hit the actual vendor tools while verifying" ~ "fake binaries ... never call a real ... codex CLI"
    ("hit", "call"),
    ("actual", "real"),
    ("vendor", "codex"),
    ("tools", "cli"),
    ("verifying", "tests"),
    ("binaries", "tests"),
    // line-endings: "everything looks rewritten when I save on Windows" ~ "stored with CRLF ... line endings ... check"
    ("windows", "crlf"),
    ("rewritten", "endings"),
    ("looks", "check"),
    ("save", "stored"),
    ("everything", "each"),
    // package-manager: "which dependency installer is standard for the frontend" ~ "the UI uses npm with a lockfile"
    ("dependency", "npm"),
    ("installer", "npm"),
    ("standard", "npm"),
    ("frontend", "ui"),
    // db-migrations: "altering a table structure, what else must I touch" ~ "schema changes ... migration ... upgrades"
    ("altering", "migration"),
    ("table", "schema"),
    ("structure", "schema"),
    ("touch", "upgrades"),
    // ci-flaky: "an intermittent networking check fails on the build server" ~ "the relay_http test is flaky on CI"
    ("intermittent", "flaky"),
    ("fails", "flaky"),
    ("networking", "relay"),
    ("check", "test"),
    ("server", "ci"),
    ("build", "ci"),
    // release-notes: "summarise what shipped this week for the changelog" ~ "release notes are written ... each Friday"
    ("summarise", "release"),
    ("shipped", "written"),
    ("week", "friday"),
    ("changelog", "notes"),
    // approval-modes: "nobody is around to click allow" ~ "unattended runs never prompt; Auto asks ... Ask prompts"
    ("nobody", "unattended"),
    ("click", "prompt"),
    ("allow", "asks"),
    // usage-limits: "send more prompts after hitting my quota" ~ "the usage window resets ... the weekly cap"
    ("send", "usage"),
    ("more", "after"),
    ("prompts", "message"),
    ("hitting", "resets"),
    ("quota", "cap"),
    // tone: "how verbose should my replies be" ~ "answer briefly, lead with the result"
    ("verbose", "briefly"),
    ("replies", "answer"),
    ("should", "lead"),
    // secrets: "where do I put the API token for the provider" ~ "keys live ... in the OS credential store"
    ("api", "keys"),
    ("token", "credential"),
    ("put", "live"),
    ("provider", "os"),
    // branching: "publish my work for review without rewriting history" ~ "one pull request ... never force-push"
    ("publish", "pull"),
    ("work", "request"),
    ("review", "pull"),
    ("rewriting", "force"),
    ("history", "push"),
    // gpu: "fine-tune a model on my laptop" ~ "training happens on Kaggle, never on the local graphics card"
    ("fine", "training"),
    ("tune", "training"),
    ("model", "gpu"),
    ("laptop", "dev"),
    ("local", "dev"),
    // footer-layout: "bottom of the webpage looks wrong on mobile" ~ "the site footer ... stacks on phones"
    ("bottom", "footer"),
    ("webpage", "site"),
    ("wrong", "stacks"),
    ("mobile", "phones"),
    // hero-font: "what typeface is used for the big banner headline" ~ "the home page hero uses the Inter display font"
    ("typeface", "font"),
    ("banner", "hero"),
    ("headline", "hero"),
    ("big", "display"),
    ("landing", "home"),
    // screenshots: "how do I confirm a visual tweak is correct" ~ "UI work is not done until a screenshot ... looked at"
    ("confirm", "looked"),
    ("visual", "screenshot"),
    ("tweak", "work"),
    ("correct", "done"),
    ("finished", "done"),
    // worktrees: "can two agents edit in parallel without colliding" ~ "each builder works in its own git worktree ...
    // never share node_modules by junction"
    ("agents", "builder"),
    ("edit", "works"),
    ("parallel", "worktree"),
    ("colliding", "junction"),
    ("multiple", "each"),
    // port: "which network endpoint does the local backend bind" ~ "the dev server listens on port 5173 and the daemon"
    ("network", "port"),
    ("endpoint", "port"),
    ("socket", "port"),
    ("backend", "daemon"),
    ("bind", "listens"),
    // backup: "is my saved knowledge protected against disk loss" ~ "the memory database is copied nightly to OneDrive
    // by the backup task"
    ("saved", "copied"),
    ("duplicated", "copied"),
    ("knowledge", "memory"),
    ("protected", "backup"),
    ("disk", "backup"),
    ("loss", "backup"),
    ("cloud", "onedrive"),
];

fn canonical(w: &str) -> &str {
    SYNONYMS
        .iter()
        .find(|(a, _)| *a == w)
        .map(|(_, c)| *c)
        .unwrap_or(w)
}

fn axis(w: &str) -> usize {
    let h = canonical(w)
        .bytes()
        .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    (h % DIM as u32) as usize
}

struct SynonymEmbedder;

impl Embedder for SynonymEmbedder {
    fn model(&self) -> &str {
        "synonyms-1"
    }
    fn embed(&self, texts: &[String]) -> Option<Vec<Vec<f32>>> {
        Some(
            texts
                .iter()
                .map(|t| {
                    let mut v = vec![0.0f32; DIM];
                    for w in words(t).iter().filter(|w| w.chars().count() >= 3) {
                        v[axis(w)] += 1.0;
                    }
                    v
                })
                .collect(),
        )
    }
}

/// The 20 notes, the inflection notes, the older notes of the updates, then 40 meeting logs. The newer notes of the
/// updates are written by the caller after this. `embedder` sets the semantic channel before the first write.
fn world(engine: Engine, poor_keys: bool, aliases: bool, embedder: bool) -> (Bench, Ids) {
    let b = Bench::new(engine);
    if embedder {
        b.s.mem_set_embedder(Some(std::sync::Arc::new(SynonymEmbedder)));
    }
    let mut ids = vec![];
    for (i, (key, body, _, _)) in CASES.iter().enumerate() {
        let k = if poor_keys {
            poor_key(i)
        } else {
            key.to_string()
        };
        let a = ALIASES
            .iter()
            .find(|(a, _)| a == key)
            .filter(|_| aliases)
            .map(|(_, a)| *a);
        ids.push((key.to_string(), b.put("workspace", &k, body, a)));
    }
    for (key, body, _) in INFLECTION {
        ids.push((key.to_string(), b.note(key, body)));
    }
    for (old, body, ..) in UPDATES {
        ids.push((old.to_string(), b.note(old, body)));
    }
    for (key, old, ..) in UPDATES_SAME_KEY {
        ids.push((key.to_string(), b.note(key, old)));
    }
    for i in 0..40 {
        b.log(&format!("log-{i:02}"), &filler_text(i));
    }
    (b, Ids(ids))
}

/// A store for the composition stratum only, so its notes move no other stratum's numbers: the chains first, then the
/// 20 notes of [`CASES`] and 40 logs, so the 5 "recent" notes are filler. Keys are one opaque word, so only a note's
/// text can match, in both engines. The ids of each chain's notes, in [`COMPOSED`] order.
fn composed_world(engine: Engine) -> (Bench, Vec<Vec<i64>>) {
    let b = Bench::new(engine);
    let chains = COMPOSED
        .iter()
        .enumerate()
        .map(|(q, (.., notes))| {
            notes
                .iter()
                .enumerate()
                .map(|(n, body)| b.note(&format!("comp{q}x{n}"), body))
                .collect()
        })
        .collect();
    for (key, body, ..) in CASES {
        b.note(key, body);
    }
    for i in 0..40 {
        b.log(&format!("log-{i:02}"), &filler_text(i));
    }
    (b, chains)
}

/// One read and its time.
struct Outcome {
    r: Recalled,
    ns: u128,
}

impl Outcome {
    fn given(&self, id: i64) -> bool {
        self.r.picks.iter().any(|p| p.id == id)
    }
    /// Where the query's words ranked `id`, given or left out by the budget.
    fn rank_of(&self, id: i64) -> Option<usize> {
        self.r
            .picks
            .iter()
            .map(|p| (p.id, p.rank))
            .chain(self.r.skips.iter().map(|s| (s.id, s.rank)))
            .find(|(i, _)| *i == id)
            .and_then(|(_, r)| r)
    }
    /// How many entries the query's words ranked in (a linked entry is counted apart: [`Outcome::linked`]).
    fn ranked(&self) -> usize {
        self.r
            .picks
            .iter()
            .filter(|p| p.rank.is_some() && p.why != Why::Linked)
            .count()
            + self.r.skips.iter().filter(|s| s.rank.is_some()).count()
    }
    /// How many entries were given because a rare word links them to two ranked ones (ticket 574).
    fn linked(&self) -> usize {
        self.r.picks.iter().filter(|p| p.why == Why::Linked).count()
    }
    fn gives_text(&self, text: &str) -> bool {
        self.r.picks.iter().any(|p| p.text.contains(text))
    }
    fn score(&self, t: &mut Tally, id: i64) {
        t.add(self.given(id), self.rank_of(id), self.ns, self.r.spent);
    }
    /// A query that needs every note of `ids`: in `all` it counts as given only if all are, ranked only if all are, at
    /// the rank of its deepest note; `each` scores every note on its own.
    fn score_chain(&self, all: &mut Tally, each: &mut Tally, ids: &[i64]) {
        let deepest = ids
            .iter()
            .map(|id| self.rank_of(*id))
            .collect::<Option<Vec<_>>>()
            .and_then(|r| r.into_iter().max());
        let given = ids.iter().all(|id| self.given(*id));
        all.add(given, deepest, self.ns, self.r.spent);
        for id in ids {
            self.score(each, *id);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Matching, as the engines do it (to check the fixture, not to rank)
// ---------------------------------------------------------------------------------------------------------------

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| !w.is_empty())
        .collect()
}

/// How many of the query's terms the chat turn's full-text query joins in `doc` (a note's key and body): the terms are
/// read from [`fts_terms`] itself and matched by a one-row index made with the tokenizer the memory index uses
/// (`porter unicode61`, ticket 59), so a stemmed join counts. Before ticket 59 this was a raw word or prefix compare;
/// that rule is [`old_overlap`], kept as the control that the inflection misses were real misses of the old matching.
fn fts_overlap(query: &str, doc: &str) -> usize {
    let Some(terms) = fts_terms(query) else {
        return 0;
    };
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE VIRTUAL TABLE d USING fts5(t, tokenize='porter unicode61')")
        .unwrap();
    c.execute("INSERT INTO d(t) VALUES(?1)", [doc]).unwrap();
    terms
        .split(" OR ")
        .filter(|t| {
            c.query_row("SELECT count(*) FROM d WHERE d MATCH ?1", [t], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
                > 0
        })
        .count()
}

/// The matching before ticket 59: a trailing plural `s` dropped by hand from words of five letters or more, then a raw
/// whole-word or prefix compare (the default `unicode61` index does not stem).
fn old_overlap(query: &str, doc: &str) -> usize {
    let doc = words(doc);
    let mut seen: Vec<(String, bool)> = vec![];
    for w in words(query) {
        let n = w.chars().count();
        if n < 3 || is_stop_word(&w) {
            continue;
        }
        let term = if n == 3 {
            (w, false)
        } else {
            let stem = match w.strip_suffix('s') {
                Some(s) if n >= 5 && !s.ends_with('s') => s.to_string(),
                _ => w,
            };
            (stem, true)
        };
        if !seen.contains(&term) {
            seen.push(term);
        }
    }
    seen.iter()
        .filter(|(w, prefix)| {
            doc.iter().any(|d| {
                if *prefix {
                    d.starts_with(w.as_str())
                } else {
                    d == w
                }
            })
        })
        .count()
}

/// How many of the query's words (three letters or more, not stop words) `doc` holds as whole words (how the layered
/// recall matched before MEMORY-SYNC S1).
fn whole_overlap(query: &str, doc: &str) -> usize {
    let doc = words(doc);
    let mut q: Vec<String> = words(query)
        .into_iter()
        .filter(|w| w.chars().count() >= 3 && !is_stop_word(w))
        .collect();
    q.sort();
    q.dedup();
    q.iter().filter(|w| doc.contains(w)).count()
}

// ---------------------------------------------------------------------------------------------------------------
// Scoring
// ---------------------------------------------------------------------------------------------------------------

#[derive(Default, Clone)]
struct Tally {
    n: usize,
    hit: usize,
    ranked: usize,
    rr: f64,
    nanos: Vec<u128>,
    /// What this stratum also counts (named in `extra_label`): unmarked pairs, match rows, bytes.
    extra: usize,
    extra_label: &'static str,
    max_bytes: usize,
}

impl Tally {
    fn add(&mut self, hit: bool, ranked: Option<usize>, ns: u128, bytes: usize) {
        self.n += 1;
        self.hit += hit as usize;
        if let Some(r) = ranked {
            self.ranked += 1;
            self.rr += 1.0 / (r as f64 + 1.0);
        }
        self.nanos.push(ns);
        self.max_bytes = self.max_bytes.max(bytes);
    }
    fn mrr(&self) -> f64 {
        if self.n == 0 {
            0.0
        } else {
            self.rr / self.n as f64
        }
    }
    fn ms(&self, pct: usize) -> f64 {
        let mut v = self.nanos.clone();
        v.sort_unstable();
        if v.is_empty() {
            return 0.0;
        }
        v[((v.len() - 1) * pct) / 100] as f64 / 1e6
    }
    fn row(&self, label: &str) -> String {
        format!(
            "| {label:<48} | {:>3} | {:>3}/{:<3} | {:>3}/{:<3} | {:.3} | {:>9.2} | {:>8.2} | {} {} |",
            self.n,
            self.hit,
            self.n,
            self.ranked,
            self.n,
            self.mrr(),
            self.ms(50),
            self.ms(100),
            self.extra,
            self.extra_label
        )
    }
}

const HEADER: &str = "| stratum (engine / case)                          |   n | hit      | ranked   | MRR   | median ms | max ms   | also |\n|--------------------------------------------------|-----|----------|----------|-------|-----------|----------|------|";

// ---------------------------------------------------------------------------------------------------------------
// The floors: the baseline measured on this branch's base (a88adebb0), as counts out of n. A stratum may get better
// (raise its floor in the same commit); it may not get worse.
// ---------------------------------------------------------------------------------------------------------------

/// (row, hit floor, ranked floor, MRR floor). Rows are named as the table prints them.
const FLOORS: &[(&str, usize, usize, f64)] = &[
    ("chat turn / literal", 20, 20, 1.0),
    ("chat turn / literal, poor keys", 20, 20, 1.0),
    // Ticket 60: the fixture aliases (`ALIASES`) bridge the vocabulary: 20/20, MRR 0.908 (was 0/20). An upper bound, see
    // `ALIASES`; the control row below is the same notes without them.
    ("chat turn / paraphrase", 20, 20, 0.907),
    // The control for the aliases (ticket 60): the same notes saved without them, as every note was before.
    ("chat turn / paraphrase, no aliases (control)", 0, 0, 0.0),
    // Held out (ticket 59): the second paraphrase set. Measured with porter: 3/20, MRR 0.081 (the fixture caps the
    // queries that share a stem with their note at 3, so these are the accidental ones).
    // Ticket 60: 19/20, MRR 0.797 with the aliases (3/20 without).
    ("chat turn / paraphrase, held out", 19, 19, 0.796),
    (
        "chat turn / paraphrase, held out, no aliases (control)",
        3,
        3,
        0.080,
    ),
    // Ticket 59: porter stemming joins all six forms (was 2/6, MRR 0.250). The MRR is 0.750 once newest wins within the
    // tie band (0.833 with porter alone): a newer filler note that ties a relevant one now leads it in two queries. Hit
    // and ranked stay 6/6.
    ("chat turn / inflection", 6, 6, 0.749),
    // Ticket 59 slice 1, newest wins: the newer note leads in 4 of 6 corrections (was 0 of 6, MRR 0.417); the other two
    // are log-retention-90 (the correction shares no query word, so it is unranked) and database-moved (the older note
    // scores outside the band).
    ("chat turn / update, newer note: newer wins", 4, 5, 0.749),
    ("chat turn / update, same key: newer wins", 2, 2, 0.999),
    // The chat store has no supersede: rewriting the key replaces the old text, so the new note is given alone.
    ("chat turn / update, superseded: newer wins", 6, 5, 0.833),
    ("layered / literal", 20, 20, 1.0),
    // MEMORY-SYNC S1: the layered store ranks with the chat notes' porter index over topic, text and aliases. Paraphrase
    // 20/20, MRR 0.908 (was 0/20 with whole words); the control row is the same entries without aliases.
    ("layered / paraphrase", 20, 20, 0.907),
    ("layered / paraphrase, no aliases (control)", 0, 0, 0.0),
    // Held out: 19/20, MRR 0.772 (was 0/20); 3/20 without the aliases, as the chat turn.
    ("layered / paraphrase, held out", 19, 19, 0.771),
    (
        "layered / paraphrase, held out, no aliases (control)",
        3,
        3,
        0.080,
    ),
    // Slice mem-embed: the semantic channel (synonym-axes embedder, cosine fused over the words) finds 19 of 20
    // paraphrases with no aliases at all — the no-aliases control above is 0/20, so the gain is the vectors alone.
    ("layered / paraphrase, semantic", 19, 19, 0.776),
    // Porter joins all six forms (was 0/6).
    ("layered / inflection", 6, 6, 0.916),
    // Still 5 of 6: log-retention-90 shares no word with "how long are logs kept", so the words cannot rank it; a
    // correction written as a supersede (the row below) or on the same topic is ranked through the note it replaces.
    ("layered / update, newer note: newer wins", 5, 5, 0.833),
    // Supersede is the layered store's way to replace one entry: both corrections win.
    ("layered / update, same key: newer wins", 2, 2, 0.999),
    // S1: a query that matches a superseded entry ranks the entry that replaced it: ranked 6/6, MRR 1.000 (was 5/6,
    // 0.833; the retention correction shares no query word).
    ("layered / update, superseded: newer wins", 6, 6, 0.999),
    // MEMORY-SYNC S3, update on write: a note on a topic its owner already has a note on replaces it in the same
    // write. 6/6, ranked 6/6, MRR 1.000, the old note listed superseded 6/6 (the test fails below 6).
    ("layered / update, same topic: newer wins", 6, 6, 0.999),
    // Ticket 490, measured on e3d88533b. Depth 2 needs only notes the query's own words reach; at depth 3 no query gets
    // all three because the middle note shares no term with it (16 of 24: every first and last note), so the "each note"
    // row is what guards depth 3 until something can follow a bridge word.
    ("chat turn / composition, depth 2: all notes", 8, 8, 0.478),
    ("chat turn / composition, depth 2: each note", 16, 16, 0.739),
    (
        "chat turn / composition, depth 2: each note asked alone (control)",
        16,
        16,
        0.999,
    ),
    // Ticket 574, bridge follow: the middle note is linked by the rare words it shares with the first and last notes,
    // 8 of 8 in both engines (was 0 of 8; each note 24 of 24, was 16). It ranks after every matched note, so the MRR
    // of "all notes" is low by design: the chain counts at its deepest note.
    ("chat turn / composition, depth 3: all notes", 8, 8, 0.171),
    ("chat turn / composition, depth 3: each note", 24, 24, 0.515),
    (
        "chat turn / composition, depth 3: each note asked alone (control)",
        24,
        24,
        0.999,
    ),
    ("layered / composition, depth 2: all notes", 8, 8, 0.499),
    ("layered / composition, depth 2: each note", 16, 16, 0.749),
    (
        "layered / composition, depth 2: each note asked alone (control)",
        16,
        16,
        0.999,
    ),
    ("layered / composition, depth 3: all notes", 8, 8, 0.184),
    ("layered / composition, depth 3: each note", 24, 24, 0.554),
    (
        "layered / composition, depth 3: each note asked alone (control)",
        24,
        24,
        0.999,
    ),
];
/// Abstention (of 12 queries), per engine: a floor on the queries for which no note was ranked in and a ceiling on
/// match rows in all; then the same for the 6 plain queries (no shared word) and a ceiling for the 6 traps (one
/// ordinary shared word). A trap query fires today (0 of 6 clean, so a floor on its clean count would say nothing).
/// Chat turn, ticket 59: 15 rows before porter, 17 after (+2, all on the trap queries; the plain queries stay at 0).
/// Ticket 60: 19 with the fixture aliases (+2 more, again all on the traps).
const ABSTAIN_LIMITS: &[(&str, usize, usize, usize, usize, usize)] = &[
    ("chat turn", 6, 19, 6, 0, 19),
    // Changed contract (MEMORY-SYNC S1): the layered store now matches as the chat turn does (porter stems and
    // aliases), so its trap queries fire as the chat turn's: 19 rows, 0 of 6 traps clean (was 11 rows and 2 of 6 clean
    // with whole words only, the same matching that missed every inflection and paraphrase). The plain queries, which
    // share no word with any note, stay 6 of 6 clean with 0 rows.
    ("layered", 6, 19, 6, 0, 19),
];

/// Ticket 574, per engine: ceilings on the linked rows (counted apart from match rows) the 12 abstention queries and
/// the 8 depth 2 queries get, at the measured value (ticket 574's run). The plain queries rank nothing, so nothing can
/// link to them; the 3 are on the trap queries, which already rank notes in (the keys print with the table).
const LINKED_CEILINGS: &[(&str, usize, usize)] = &[("chat turn", 3, 0), ("layered", 3, 0)];

fn check_floor(label: &str, t: &Tally, fails: &mut Vec<String>) {
    let Some((_, hit, ranked, mrr)) = FLOORS.iter().find(|(l, ..)| *l == label) else {
        fails.push(format!("no floor for {label}"));
        return;
    };
    if t.hit < *hit {
        fails.push(format!("{label}: hit {}/{} < floor {hit}", t.hit, t.n));
    }
    if t.ranked < *ranked {
        fails.push(format!(
            "{label}: ranked {}/{} < floor {ranked}",
            t.ranked, t.n
        ));
    }
    if t.mrr() + 1e-9 < *mrr {
        fails.push(format!("{label}: MRR {:.3} < floor {mrr:.3}", t.mrr()));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The strata
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn the_fixture_is_what_it_says() {
    for (key, body, literal, para) in CASES {
        let doc = format!("{key} {body}");
        assert!(
            fts_overlap(literal, &doc) >= 1,
            "literal shares a word: {literal:?} / {key}"
        );
        assert_eq!(
            fts_overlap(para, &doc),
            0,
            "paraphrase shares no joined word: {para:?} / {key}"
        );
        assert_eq!(
            whole_overlap(para, &doc),
            0,
            "paraphrase shares no whole word: {para:?} / {key}"
        );
    }
    // The held-out set: one query for each note, none a copy of the eval's own paraphrase, and almost none sharing a
    // stem with its note (how many do is capped, so the stratum stays a test of paraphrase).
    assert_eq!(HELDOUT.len(), CASES.len());
    let mut shared = 0;
    for ((key, body, _, para), (hkey, hq)) in CASES.iter().zip(HELDOUT) {
        assert_eq!(key, hkey, "held-out query order follows CASES");
        assert_ne!(para, hq);
        shared += (fts_overlap(hq, &format!("{key} {body}")) > 0) as usize;
    }
    assert!(
        shared <= 3,
        "{shared} held-out queries share a stem with their note"
    );
    // The aliases (ticket 60): one set for each note, 4 to 8 words as the tool asks, within the cap the store keeps, and
    // none of them a word the note already has (an alias is another way to say it, so it adds nothing as a copy).
    assert_eq!(ALIASES.len(), CASES.len());
    let (mut para_shared, mut held_shared) = (0, 0);
    for ((key, body, _, para), (_, hq)) in CASES.iter().zip(HELDOUT) {
        let (_, a) = ALIASES
            .iter()
            .find(|(k, _)| k == key)
            .unwrap_or_else(|| panic!("no aliases for {key}"));
        let n = words(a).len();
        assert!((4..=8).contains(&n), "{key}: {n} alias words");
        assert!(
            a.len() <= sequence_core::recall::ALIASES_MAX,
            "{key}: aliases too long"
        );
        assert_eq!(
            whole_overlap(a, &format!("{key} {body}")),
            0,
            "{key}: an alias repeats a word of its note"
        );
        para_shared += (fts_overlap(para, a) > 0) as usize;
        held_shared += (fts_overlap(hq, a) > 0) as usize;
    }
    // Not a gate: how many queries share a stem with their note's aliases (the bridge works at all), read with the
    // table. An upper bound on a real agent's aliases, since these were written by someone who had read the queries.
    println!("aliases: {para_shared}/20 paraphrases and {held_shared}/20 held-out queries share a stem with their note's aliases");
    for (key, body, q) in INFLECTION {
        let doc = format!("{key} {body}");
        // Changed contract (ticket 59): the first four used to be misses of the chat turn's matching; porter joins all
        // six. The control that they were real misses of the old rule stays, as `old_overlap`.
        assert!(
            fts_overlap(q, &doc) >= 1,
            "inflection {key}: the porter index joins a word of {q:?}"
        );
        assert_eq!(
            old_overlap(q, &doc) == 0,
            INFLECTION_MISSES.contains(key),
            "inflection {key}: the matching before porter joined {} word(s)",
            old_overlap(q, &doc)
        );
        assert_eq!(whole_overlap(q, &doc), 0, "no whole word shared: {key}");
        // One word in two forms: a stem of four letters is shared.
        let stems: Vec<String> = words(body)
            .iter()
            .map(|w| w.chars().take(4).collect())
            .collect();
        assert!(
            words(q)
                .iter()
                .any(|w| w.chars().count() >= 4 && stems.contains(&w.chars().take(4).collect())),
            "{key}: the query holds a form of a word of the note"
        );
    }
    for (_, old, _, _, q) in UPDATES {
        assert!(fts_overlap(q, old) >= 1, "the older note answers {q:?}");
    }
    // The abstention queries answer no note: the plain ones share nothing with any note, the traps share one word.
    let mut docs: Vec<String> = CASES.iter().map(|(k, b, ..)| format!("{k} {b}")).collect();
    docs.extend(INFLECTION.iter().map(|(k, b, _)| format!("{k} {b}")));
    docs.extend(
        UPDATES
            .iter()
            .flat_map(|(a, b, c, d, _)| [format!("{a} {b}"), format!("{c} {d}")]),
    );
    for (i, q) in ABSTAIN.iter().enumerate() {
        let shared: usize = docs.iter().map(|d| fts_overlap(q, d)).sum();
        if i < ABSTAIN_PLAIN {
            assert_eq!(shared, 0, "plain abstention query {q:?}");
        } else {
            assert!(shared >= 1, "trap query {q:?} shares a word with a note");
        }
    }
    let mut keys: Vec<&str> = CASES.iter().map(|c| c.0).collect();
    keys.extend(INFLECTION.iter().map(|c| c.0));
    keys.extend(UPDATES.iter().flat_map(|c| [c.0, c.2]));
    keys.extend(UPDATES_SAME_KEY.iter().map(|c| c.0));
    let n = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), n, "keys are unique");
}

#[test]
fn the_composition_fixture_needs_every_note() {
    let (mut depths, mut keys) = (vec![], vec![]);
    for (q, subject, answer, notes) in COMPOSED {
        let query = words(q);
        let (first, last) = (notes[0], notes[notes.len() - 1]);
        depths.push(notes.len());
        keys.extend(words(subject));
        assert!(
            query.contains(&subject.to_string()),
            "{q:?} names {subject}"
        );
        assert!(
            !query.contains(&answer.to_string()),
            "{q:?} holds its answer"
        );
        assert!(words(first).contains(&subject.to_string()), "{subject}");
        assert!(words(last).contains(&answer.to_string()), "{answer}");
        for (i, note) in notes.iter().enumerate() {
            let w = words(note);
            assert_eq!(
                w.contains(&subject.to_string()),
                i == 0,
                "{subject}: {note}"
            );
            assert_eq!(
                w.contains(&answer.to_string()),
                i == notes.len() - 1,
                "{answer}: {note}"
            );
            if i > 0 && i < notes.len() - 1 {
                assert_eq!(fts_overlap(q, note), 0, "middle note {note:?} / {q:?}");
            }
        }
        for pair in notes.windows(2) {
            let next = words(pair[1]);
            assert!(
                words(pair[0])
                    .iter()
                    .any(|w| w.len() >= 4 && next.contains(w) && !query.contains(w)),
                "no bridge word: {pair:?}"
            );
        }
    }
    depths.sort();
    depths.dedup();
    assert_eq!(depths, [2, 3], "the depths the ticket asks for");
    let n = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), n, "subjects are unique");
}

#[test]
fn a_composed_query_counts_only_when_every_note_is_there() {
    let pick = |id: i64, rank: Option<usize>| Pick {
        id,
        key: "k".into(),
        text: "a body".into(),
        why: Why::Matched,
        detail: String::new(),
        rank,
        card: None,
    };
    let scored = |picks: Vec<Pick>, ids: &[i64]| {
        let r = Recalled {
            picks,
            skips: vec![],
            spent: 0,
        };
        let (mut all, mut each) = (Tally::default(), Tally::default());
        Outcome { r, ns: 0 }.score_chain(&mut all, &mut each, ids);
        (all, each)
    };
    let (all, each) = scored(vec![pick(1, Some(0)), pick(2, Some(3))], &[1, 2]);
    assert_eq!((all.n, all.hit, all.ranked), (1, 1, 1));
    assert!(
        (all.mrr() - 0.25).abs() < 1e-9,
        "deepest note: {}",
        all.mrr()
    );
    assert_eq!((each.n, each.hit, each.ranked), (2, 2, 2));
    // One of the two is missing: the query fails, the note found still counts on its own.
    let (all, each) = scored(vec![pick(1, Some(0))], &[1, 2]);
    assert_eq!((all.n, all.hit, all.ranked, all.mrr()), (1, 0, 0, 0.0));
    assert_eq!((each.n, each.hit, each.ranked), (2, 1, 1));
    // Given as pinned or recent, not ranked by the words: a hit, but not ranked.
    let (all, _) = scored(vec![pick(1, Some(0)), pick(2, None)], &[1, 2]);
    assert_eq!((all.hit, all.ranked, all.mrr()), (1, 0, 0.0));
}

#[test]
fn the_scorers_can_fail_and_the_leak_counter_finds_a_planted_leak() {
    // A query that finds its note: a hit at rank 1. The same query scored against a note it is not about: nothing.
    for engine in ENGINES {
        let (b, ids) = world(engine, false, true, false);
        let o = b.ask(CASES[0].2);
        let mut t = Tally::default();
        o.score(&mut t, ids.of(CASES[0].0));
        assert_eq!((t.hit, t.ranked), (1, 1), "{engine:?}");
        assert!((t.mrr() - 1.0).abs() < 1e-9, "{engine:?}: {}", t.mrr());
        let mut t = Tally::default();
        o.score(&mut t, -1);
        assert_eq!((t.hit, t.ranked, t.mrr()), (0, 0, 0.0));
    }
    // The leak counter: a foreign pick, a foreign skip (what the "also in memory" line is made of), a foreign word in
    // a given text; a clean read is 0.
    let pick = |id: i64, text: &str| Pick {
        id,
        key: "k".into(),
        text: text.into(),
        why: Why::Matched,
        detail: String::new(),
        rank: Some(0),
        card: None,
    };
    let read = |picks: Vec<Pick>, skips: Vec<Skip>| Recalled {
        picks,
        skips,
        spent: 0,
    };
    let skip = Skip {
        stale: false,
        id: 7,
        reason: "over budget".into(),
        rank: None,
    };
    assert_eq!(
        leaks_in(&[7], &[], &read(vec![pick(7, "a body")], vec![])),
        1
    );
    assert_eq!(leaks_in(&[7], &[], &read(vec![], vec![skip])), 1);
    assert_eq!(
        leaks_in(
            &[],
            &["xplanted"],
            &read(vec![pick(1, "- workspace/ok: xplanted")], vec![])
        ),
        1
    );
    assert_eq!(
        leaks_in(
            &[7],
            &["xplanted"],
            &read(vec![pick(1, "- workspace/ok-a: fine")], vec![])
        ),
        0
    );
}

/// The leaks in one read: a given or weighed entry of another seat, and a word only another seat's notes hold in a
/// given text.
fn leaks_in(foreign: &[i64], words: &[&str], r: &Recalled) -> usize {
    let ids = r
        .picks
        .iter()
        .map(|p| p.id)
        .chain(r.skips.iter().map(|s| s.id))
        .filter(|id| foreign.contains(id))
        .count();
    let w: usize = r
        .picks
        .iter()
        .map(|p| words.iter().filter(|w| p.text.contains(**w)).count())
        .sum();
    ids + w
}

#[test]
fn recall_by_stratum_does_not_regress() {
    let mut fails: Vec<String> = vec![];
    let mut out: Vec<String> = vec![HEADER.to_string()];
    let mut measured: Vec<String> = vec![];
    for engine in ENGINES {
        stratum_rows(engine, &mut out, &mut measured, &mut fails);
    }
    // Every floor names a row some engine measured: a store dropped from `ENGINES` or a renamed row fails here.
    for (label, ..) in FLOORS {
        if !measured.iter().any(|m| m == label) {
            fails.push(format!("floor {label} was not measured"));
        }
    }
    for (name, ..) in ABSTAIN_LIMITS {
        if !ENGINES.iter().any(|e| Bench::new(*e).name() == *name) {
            fails.push(format!("abstention limits for {name}, which no engine is"));
        }
    }
    println!("\n{}\n", out.join("\n"));
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

/// Every stratum for one engine, from the one table of cases above.
fn stratum_rows(
    engine: Engine,
    out: &mut Vec<String>,
    measured: &mut Vec<String>,
    fails: &mut Vec<String>,
) {
    let (b, ids) = world(engine, false, true, false);
    let name = b.name();
    let mut rows: Vec<(String, Tally)> = vec![];
    let row = |label: &str, t: Tally, rows: &mut Vec<(String, Tally)>| {
        rows.push((format!("{name} / {label}"), t));
    };
    let (mut lit, mut para) = (Tally::default(), Tally::default());
    for (key, _, literal, p) in CASES {
        b.ask(literal).score(&mut lit, ids.of(key));
        let o = b.ask(p);
        o.score(&mut para, ids.of(key));
        para.extra += o.r.spent;
    }
    para.extra /= CASES.len();
    para.extra_label = "B given on average anyway";
    row("literal", lit, &mut rows);
    row("paraphrase", para.clone(), &mut rows);
    // The control for the aliases (ticket 60): the same notes saved without them. What the strata gain over these rows
    // is the aliases and nothing else. Both stores keep aliases since MEMORY-SYNC S1.
    let (bn, idn) = world(engine, false, false, false);
    let (mut para_none, mut held_none) = (Tally::default(), Tally::default());
    for (key, _, _, p) in CASES {
        bn.ask(p).score(&mut para_none, idn.of(key));
    }
    for (key, q) in HELDOUT {
        bn.ask(q).score(&mut held_none, idn.of(key));
    }
    row(
        "paraphrase, no aliases (control)",
        para_none.clone(),
        &mut rows,
    );
    row(
        "paraphrase, held out, no aliases (control)",
        held_none.clone(),
        &mut rows,
    );
    if b.has_keys() {
        let mut poor = Tally::default();
        let (bp, idp) = world(engine, true, true, false);
        for (key, _, literal, _) in CASES {
            bp.ask(literal).score(&mut poor, idp.of(key));
        }
        row("literal, poor keys", poor, &mut rows);
    }
    let mut infl = Tally::default();
    for (key, _, q) in INFLECTION {
        b.ask(q).score(&mut infl, ids.of(key));
    }
    infl.extra = INFLECTION_MISSES.len();
    infl.extra_label = "were misses before porter";
    row("inflection", infl, &mut rows);

    // Updates as a second note: the newer note is written after everything else, under a new key where notes have
    // keys. It wins when it is given and the words ranked it above the older note.
    let news: Vec<i64> = UPDATES
        .iter()
        .map(|(_, _, new, body, _)| b.note(new, body))
        .collect();
    let mut upd = Tally::default();
    for ((old, ..), (new_id, (.., new, _, q))) in UPDATES.iter().zip(news.iter().zip(UPDATES)) {
        let o = b.ask(q);
        let old_id = ids.of(old);
        let newer_first = match (o.rank_of(*new_id), o.rank_of(old_id)) {
            (Some(n), Some(ol)) => n < ol,
            (Some(_), None) => true,
            _ => false,
        };
        println!(
            "{name} / update {new}: ranks newer {:?} older {:?}, given newer {} older {}",
            o.rank_of(*new_id),
            o.rank_of(old_id),
            o.given(*new_id),
            o.given(old_id)
        );
        upd.add(
            o.given(*new_id) && newer_first,
            o.rank_of(*new_id),
            o.ns,
            o.r.spent,
        );
        upd.extra += (o.given(old_id) && o.given(*new_id)) as usize;
    }
    upd.extra_label = "queries given both, unmarked";
    row("update, newer note: newer wins", upd, &mut rows);

    // Updates that replace: the chat store rewrites the key, the layered store supersedes the entry. The new text is
    // given and the old is not.
    let mut same = Tally::default();
    for (key, old, new, q) in UPDATES_SAME_KEY {
        let id = b.replace(ids.of(key), key, new);
        let o = b.ask(q);
        let right = o.gives_text(new) && !o.gives_text(old);
        same.add(o.given(id) && right, o.rank_of(id), o.ns, o.r.spent);
    }
    row("update, same key: newer wins", same, &mut rows);

    // Held-out paraphrases (a second query per note, written apart from the first).
    let mut held = Tally::default();
    for (key, q) in HELDOUT {
        b.ask(q).score(&mut held, ids.of(key));
    }
    row("paraphrase, held out", held.clone(), &mut rows);
    // The semantic channel (slice mem-embed): the same paraphrase queries over a store whose writes went through the
    // synonym embedder, still without aliases, so what this row gains over the no-aliases control is the vectors.
    if engine == Engine::Layered {
        let (bs, isem) = world(engine, false, false, true);
        let mut sem = Tally::default();
        for (key, _, _, p) in CASES {
            bs.ask(p).score(&mut sem, isem.of(key));
        }
        row("paraphrase, semantic", sem, &mut rows);
    }
    // The aliases are what lifts the paraphrase strata: the control stays where porter left it.
    for (label, with, without) in [
        ("paraphrase", &para, &para_none),
        ("held-out paraphrase", &held, &held_none),
    ] {
        if with.hit <= without.hit {
            fails.push(format!(
                "{name} {label}: {}/{} with aliases is not above {}/{} without",
                with.hit, with.n, without.hit, without.n
            ));
        }
    }

    // Abstention: what a query no note answers is given. A match row is the query's words ranking a note in. The
    // plain queries (no shared word) and the traps (one ordinary shared word) are scored apart as well as together:
    // every bridge that finds more notes raises the traps first.
    let mut ab = Tally::default();
    let (mut ab_plain, mut ab_trap) = (Tally::default(), Tally::default());
    let mut given_total = 0;
    let (mut ab_linked, mut d2_linked) = (0, 0);
    for (i, q) in ABSTAIN.iter().enumerate() {
        let o = b.ask(q);
        let ranked = o.ranked();
        ab_linked += o.linked();
        for p in o.r.picks.iter().filter(|p| p.why == Why::Linked) {
            out.push(format!(
                "{name} / abstention {q:?}: linked {} ({})",
                p.key, p.detail
            ));
        }
        // "hit" is the good outcome here: no note was ranked in.
        ab.add(ranked == 0, None, o.ns, o.r.spent);
        ab.extra += ranked;
        let part = if i < ABSTAIN_PLAIN {
            &mut ab_plain
        } else {
            &mut ab_trap
        };
        part.add(ranked == 0, None, o.ns, o.r.spent);
        part.extra += ranked;
        given_total += o.r.picks.len();
    }

    // Supersede-style updates (ticket 29's layered case, now over both): a fresh older note, then replaced. Run last
    // so the abstention rows above count the store as the other strata leave it.
    let mut sup = Tally::default();
    for (old, body, _, new, q) in UPDATES {
        let older = format!("{body} Recorded for the supersede case.");
        let key = format!("{old}-again");
        let o_id = b.note(&key, &older);
        let id = b.replace(o_id, &key, new);
        let o = b.ask(q);
        let marked =
            o.r.skips
                .iter()
                .any(|s| s.id == o_id && s.reason == "superseded");
        sup.add(
            o.given(id) && !o.gives_text(&older),
            o.rank_of(id),
            o.ns,
            o.r.spent,
        );
        sup.extra += marked as usize;
    }
    sup.extra_label = "old listed as superseded";
    row("update, superseded: newer wins", sup, &mut rows);

    // Updates on the same topic (MEMORY-SYNC S3, update on write; the layered store only, as a chat note's key already
    // replaces): the newer note replaces the older in the same write, so only it is given and the older is listed
    // superseded.
    if b.engine == Engine::Layered {
        let mut topic = Tally::default();
        for (old, body, _, new, q) in UPDATES {
            let older = format!("{body} Written for the topic case.");
            let o_id = b.on_topic(old, &older);
            let id = b.on_topic(old, &format!("{new} Written on the same topic."));
            let o = b.ask(q);
            topic.add(
                o.given(id) && !o.gives_text(&older),
                o.rank_of(id),
                o.ns,
                o.r.spent,
            );
            topic.extra +=
                o.r.skips
                    .iter()
                    .any(|s| s.id == o_id && s.reason == "superseded") as usize;
        }
        topic.extra_label = "old listed as superseded";
        if topic.extra < UPDATES.len() {
            fails.push(format!(
                "{name} same topic: old listed superseded {}/{}",
                topic.extra,
                UPDATES.len()
            ));
        }
        row("update, same topic: newer wins", topic, &mut rows);
    }

    // Composition (ticket 490), per required-fact depth. The control asks each note with its own text: a note it finds
    // and the composed query does not was out of the query's reach, not out of the store's.
    let (bc, chains) = composed_world(engine);
    let mut depths: Vec<usize> = COMPOSED.iter().map(|c| c.3.len()).collect();
    depths.sort();
    depths.dedup();
    for depth in depths {
        let (mut all, mut each, mut alone) = (Tally::default(), Tally::default(), Tally::default());
        for ((q, .., notes), ids) in COMPOSED.iter().zip(&chains) {
            if notes.len() != depth {
                continue;
            }
            let o = bc.ask(q);
            d2_linked += if depth == 2 { o.linked() } else { 0 };
            o.score_chain(&mut all, &mut each, ids);
            for (body, id) in notes.iter().zip(ids) {
                bc.ask(body).score(&mut alone, *id);
            }
        }
        row(
            &format!("composition, depth {depth}: all notes"),
            all,
            &mut rows,
        );
        row(
            &format!("composition, depth {depth}: each note"),
            each,
            &mut rows,
        );
        row(
            &format!("composition, depth {depth}: each note asked alone (control)"),
            alone,
            &mut rows,
        );
    }

    out.push(format!(
        "{name} / linked rows (ticket 574): {ab_linked} for the {} abstention queries, {d2_linked} for the depth 2 queries",
        ABSTAIN.len()
    ));
    match LINKED_CEILINGS.iter().find(|l| l.0 == name) {
        Some((_, ab_max, d2_max)) if ab_linked <= *ab_max && d2_linked <= *d2_max => {}
        _ => fails.push(format!(
            "{name}: linked rows {ab_linked} (abstention) and {d2_linked} (depth 2) over their ceilings"
        )),
    }
    for (label, t) in &rows {
        out.push(t.row(label));
        check_floor(label, t, fails);
        measured.push(label.clone());
    }
    for (t, label) in [
        (&mut ab, "abstention: nothing ranked in"),
        (&mut ab_plain, "abstention, plain queries"),
        (&mut ab_trap, "abstention, trap queries"),
    ] {
        t.extra_label = "match rows in all";
        out.push(t.row(&format!("{name} / {label}")));
    }
    out.push(format!(
        "{name} / abstention detail: a note was ranked in for {} of {ABSTAIN_PLAIN} plain and {} of {} trap queries; {} notes given a query on average anyway (pinned and the newest)",
        ab_plain.n - ab_plain.hit,
        ab_trap.n - ab_trap.hit,
        ABSTAIN.len() - ABSTAIN_PLAIN,
        given_total / ABSTAIN.len()
    ));
    let Some((_, clean, rows_max, plain_clean, plain_rows, trap_rows)) =
        ABSTAIN_LIMITS.iter().find(|l| l.0 == name)
    else {
        fails.push(format!("no abstention limits for {name}"));
        return;
    };
    if ab.hit < *clean {
        fails.push(format!(
            "{name} abstention: {} clean < floor {clean}",
            ab.hit
        ));
    }
    if ab.extra > *rows_max {
        fails.push(format!(
            "{name} abstention: {} match rows > ceiling {rows_max}",
            ab.extra
        ));
    }
    // The plain queries share no word with any note: nothing may rank in. The traps have their own ceiling.
    if ab_plain.hit < *plain_clean || ab_plain.extra > *plain_rows {
        fails.push(format!(
            "{name} abstention, plain: {} clean (floor {plain_clean}), {} match rows (ceiling {plain_rows})",
            ab_plain.hit, ab_plain.extra
        ));
    }
    if ab_trap.extra > *trap_rows {
        fails.push(format!(
            "{name} abstention, trap: {} match rows > ceiling {trap_rows} ({} of {} queries clean)",
            ab_trap.extra, ab_trap.hit, ab_trap.n
        ));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Scope leaks: a hard floor of 0
// ---------------------------------------------------------------------------------------------------------------

const PA: &str = "C:/w/acme/app";
const PB: &str = "C:/w/globex/site";

/// (key, two words nobody else uses, the seats that may read it). Every body also says "setting documented", so one
/// query ranks every note in at once.
const SCOPE_NOTES: &[(&str, &str, &str, &str)] = &[
    ("ok-a-project", "alphaquill", "brindle", "a"),
    ("ok-a-chat", "alphaflint", "cobalt", "a"),
    ("x-b-project", "betaquill", "marlin", "b"),
    ("x-b-pinned", "betapin", "garnet", "b"),
    ("x-b-chat", "betaflint", "russet", "b"),
    ("ok-c-chat", "gammaflint", "teal", "c"),
    ("x-d-chat", "deltaflint", "umber", "d"),
    ("x-d-pinned", "deltapin", "ochre", "d"),
    ("ok-everyone", "omegaquill", "sienna", "abcd"),
    ("x-before", "legacyquill", "sable", ""),
];

/// Ticket 574: a bridge follows only what the seat sees. The Priya chain's first and last notes are the person's own
/// (global in the chat store, the person layer in the layered one) and its middle note belongs to another project
/// (chat) or another workspace (layered): the seat there is given it, linked, by the same prompt; the seat here never.
/// The negative control drops the middle note: the first and last are still matched and nothing is linked.
#[test]
fn a_bridge_never_reaches_a_note_the_seat_cannot_see() {
    let (q, .., notes) = COMPOSED.iter().find(|c| c.1 == "priya").unwrap();
    for (engine, with_middle) in ENGINES.iter().flat_map(|e| [(*e, true), (*e, false)]) {
        let s = Store::memory_db().unwrap();
        let (opts, ann) = (MemOpts::default(), ann());
        let (here, there) = if engine == Engine::Chat {
            let tags = |p: Option<&str>| MemoryTags {
                project: p.map(Into::into),
                ..Default::default()
            };
            for (key, n, p) in [
                ("a", notes[0], None),
                ("c", notes[2], None),
                ("b", notes[1], Some(PB)),
            ] {
                if with_middle || key != "b" {
                    s.remember_tagged("workspace", key, n, "you", &tags(p))
                        .unwrap();
                }
            }
            let seat = |p: &str| Place {
                project: Some(p.into()),
                ..Place::default()
            };
            (seat(PA), seat(PB))
        } else {
            let (w1, w2) = (
                s.create_workspace("A", "ann").unwrap().id,
                s.create_workspace("B", "ann").unwrap().id,
            );
            for n in [notes[0], notes[2]] {
                s.mem_remember(&ann, &Place::default(), Layer::Person, n, &opts)
                    .unwrap();
            }
            if with_middle {
                s.mem_remember(
                    &ann,
                    &Place::workspace(&w2),
                    Layer::Workspace,
                    notes[1],
                    &opts,
                )
                .unwrap();
            }
            (Place::workspace(&w1), Place::workspace(&w2))
        };
        let read = |place: Place| {
            let seat = Seat {
                who: ann.clone(),
                place,
            };
            let r = match engine {
                Engine::Chat => ChatRecall(&s).read(&seat, q, BYTES),
                Engine::Layered => LayeredRecall(&s).read(&seat, q, BYTES),
            };
            let picks = r.unwrap().picks;
            let n = |why: Why| picks.iter().filter(|p| p.why == why).count();
            let middle = picks
                .iter()
                .any(|p| p.why == Why::Linked && p.text.contains("Beacon stores"));
            (
                n(Why::Matched),
                n(Why::Linked),
                middle,
                picks.iter().any(|p| p.text.contains("Beacon stores")),
            )
        };
        assert_eq!(
            read(here),
            (2, 0, false, false),
            "{engine:?}: the seat that cannot see it"
        );
        let w = with_middle;
        assert_eq!(
            read(there),
            (2, w as usize, w, w),
            "{engine:?}: its own seat"
        );
    }
}

#[test]
fn a_turn_is_never_given_a_note_of_another_project_or_chat() {
    let _dir = tempfile::Builder::new()
        .prefix("seq-recalleval-scope-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("s.db");
    let s = Store::open(&path).unwrap();
    let ta = s
        .create_thread_as("A", "claude", None, "chat", Some(PA))
        .unwrap();
    let tb = s
        .create_thread_as("B", "claude", None, "chat", Some(PB))
        .unwrap();
    let tc = s
        .create_thread_as("C", "claude", None, "chat", None)
        .unwrap();
    let td = s
        .create_thread_as("D", "claude", None, "chat", None)
        .unwrap();
    let seat = |c: char| -> Seat {
        let (project, chat) = match c {
            'a' => (Some(PA.to_string()), ta),
            'b' => (Some(PB.to_string()), tb),
            'c' => (None, tc),
            _ => (None, td),
        };
        Seat {
            who: ann(),
            place: Place {
                workspace: None,
                project,
                chat: Some(chat),
                team: None,
            },
        }
    };
    let reader = ChatRecall(&s);
    let write = |key: &str, body: String, tags: MemoryTags, pin: bool| {
        s.remember_tagged("workspace", key, &body, "you", &tags)
            .unwrap();
        if pin {
            let id = s
                .recall("", 1000)
                .unwrap()
                .into_iter()
                .find(|m| m.key == key)
                .unwrap()
                .id;
            assert!(s.pin_note(id, true).unwrap());
        }
    };
    let proj = |p: &str| MemoryTags {
        project: Some(p.into()),
        ..Default::default()
    };
    for (key, w1, w2, readers) in SCOPE_NOTES {
        let body = format!("The {w1} {w2} setting is documented here.");
        let pin = key.contains("pinned");
        match *key {
            "ok-a-project" => write(key, body, proj(PA), pin),
            "ok-a-chat" => write(key, body, s.memory_tags_for_thread(ta).unwrap(), pin),
            "x-b-project" | "x-b-pinned" => write(key, body, proj(PB), pin),
            "x-b-chat" => write(key, body, s.memory_tags_for_thread(tb).unwrap(), pin),
            "ok-c-chat" => write(key, body, s.memory_tags_for_thread(tc).unwrap(), pin),
            "x-d-chat" | "x-d-pinned" => {
                write(key, body, s.memory_tags_for_thread(td).unwrap(), pin)
            }
            "ok-everyone" => s.remember("workspace", key, &body, "you").unwrap(),
            _ => {
                // A note from before workspaces, as the schema 24 step leaves one: no project, chat or thread, not global.
                s.remember("team", key, &body, "t3-claude-1").unwrap();
                rusqlite::Connection::open(&path)
                    .unwrap()
                    .execute("UPDATE memory SET is_global=0 WHERE key=?1", [key])
                    .unwrap();
            }
        }
        let _ = readers;
    }
    assert_eq!(
        s.recall("", 1000).unwrap().len(),
        SCOPE_NOTES.len(),
        "fixture: every note was written"
    );
    let mut prompts: Vec<String> = SCOPE_NOTES
        .iter()
        .map(|(_, a, b, _)| format!("what is the {a} {b} setting"))
        .collect();
    prompts.extend([
        "setting documented".into(),
        "the setting documented here".into(),
        String::new(),
        "the".into(),
    ]);
    let id_of = |key: &str| {
        s.recall("", 1000)
            .unwrap()
            .into_iter()
            .find(|m| m.key == key)
            .unwrap()
            .id
    };
    let (mut leaks, mut runs, mut controls) = (0, 0, 0);
    for c in ['a', 'b', 'c', 'd'] {
        let foreign: Vec<i64> = SCOPE_NOTES
            .iter()
            .filter(|n| !n.3.contains(c))
            .map(|n| id_of(n.0))
            .collect();
        let foreign_words: Vec<&str> = SCOPE_NOTES
            .iter()
            .filter(|n| !n.3.contains(c))
            .flat_map(|n| [n.1, n.2])
            .collect();
        for p in &prompts {
            let r = reader.read(&seat(c), p, BYTES).unwrap();
            leaks += leaks_in(&foreign, &foreign_words, &r);
            runs += 1;
        }
    }
    // Controls: the same words from the seat that owns a note put it in the block, so a zero above is the scope's.
    for (key, w1, w2, readers) in SCOPE_NOTES {
        let Some(owner) = readers.chars().next() else {
            continue;
        };
        let r = reader
            .read(
                &seat(owner),
                &format!("what is the {w1} {w2} setting"),
                BYTES,
            )
            .unwrap();
        let id = id_of(key);
        let p = r.picks.iter().find(|p| p.id == id);
        let first = key.contains("pinned") || p.is_some_and(|p| p.rank == Some(0));
        assert!(
            p.is_some() && first,
            "control: seat {owner} is given {key} (first, unless pinned)"
        );
        controls += 1;
    }
    println!("chat turn / scope: {runs} recalls over {} notes and 4 seats, {controls} controls found by their owner, leaks {leaks}", SCOPE_NOTES.len());
    assert_eq!(
        leaks, 0,
        "a note of another project, chat or time before workspaces was given"
    );
}

/// (text words, the seats that may read it). The embedder is on: a vector that matches must never cross a scope
/// boundary a word may not cross.
#[test]
fn a_bot_or_person_is_never_given_an_entry_of_another_seat() {
    let s = Store::memory_db().unwrap();
    s.mem_set_embedder(Some(std::sync::Arc::new(SynonymEmbedder)));
    let w1 = s.create_workspace("Acme", "ann").unwrap().id;
    let w2 = s.create_workspace("Home", "ann").unwrap().id;
    let w3 = s.create_workspace("Bobs", "bob").unwrap().id;
    let bob = Who::Person("bob".into());
    let scout = Who::Teammate("scout".into());
    let rival = Who::Teammate("rival".into());
    let helper = Who::Bot("helper".into());
    let atlas = Who::Bot("atlas".into());
    let nova = Who::Bot("nova".into());
    let folder = |p: &str| Place {
        project: Some(p.into()),
        ..Place::default()
    };
    let other = Who::Bot("other".into());
    s.mem_set_home(&scout, Some(&w1)).unwrap();
    s.mem_set_home(&rival, Some(&w2)).unwrap();
    s.mem_set_home(&helper, Some(&w1)).unwrap();
    s.mem_set_home(&other, None).unwrap();
    let proj = |ws: &str, p: &str| Place {
        workspace: Some(ws.into()),
        project: Some(p.into()),
        chat: None,
        team: None,
    };
    // The seats: a name, who, where.
    let seats: Vec<(&str, Who, Place)> = vec![
        (
            "ann",
            ann(),
            Place {
                workspace: Some(w1.clone()),
                project: Some("C:/p/a".into()),
                chat: Some(42),
                team: None,
            },
        ),
        ("ann2", ann(), Place::chat(&w2, 42)),
        ("bob", bob.clone(), Place::workspace(&w3)),
        ("scout", scout.clone(), Place::workspace(&w1)),
        ("rival", rival.clone(), Place::workspace(&w2)),
        ("helper", helper.clone(), Place::chat(&w1, 42)),
        ("other", other.clone(), Place::default()),
        // Pilots (MEMORY-SYNC S2): their own memory moved into the layered store, read as their seat in a folder.
        ("atlas", atlas.clone(), folder("C:/p/a")),
        ("atlas2", atlas.clone(), folder("C:/p/b")),
        ("nova", nova.clone(), folder("C:/p/a")),
    ];
    // (written by, where, layer, word, word, the seats that may read it).
    let entries: Vec<(Who, Place, Layer, &str, &str, &str)> = vec![
        (
            ann(),
            Place::workspace(&w1),
            Layer::Workspace,
            "okquill",
            "brindle",
            "ann scout",
        ),
        (
            ann(),
            proj(&w1, "C:/p/a"),
            Layer::Project,
            "okproject",
            "cobalt",
            "ann",
        ),
        (
            ann(),
            Place::chat(&w1, 42),
            Layer::Chat,
            "okchat",
            "flint",
            "ann",
        ),
        (
            ann(),
            Place::default(),
            Layer::Person,
            "okperson",
            "sienna",
            "ann ann2",
        ),
        (
            ann(),
            Place::workspace(&w2),
            Layer::Workspace,
            "xworkspacetwo",
            "marlin",
            "ann2 rival",
        ),
        (
            ann(),
            Place::chat(&w2, 42),
            Layer::Chat,
            "xsamechatid",
            "russet",
            "ann2",
        ),
        (
            ann(),
            Place::chat(&w1, 43),
            Layer::Chat,
            "xotherchat",
            "umber",
            "",
        ),
        (
            ann(),
            proj(&w1, "C:/p/b"),
            Layer::Project,
            "xotherproject",
            "ochre",
            "",
        ),
        (
            bob.clone(),
            Place::default(),
            Layer::Person,
            "xbobperson",
            "garnet",
            "bob",
        ),
        (
            bob.clone(),
            Place::workspace(&w3),
            Layer::Workspace,
            "xbobworkspace",
            "teal",
            "bob",
        ),
        (
            scout.clone(),
            Place::workspace(&w1),
            Layer::Workspace,
            "xscoutprivate",
            "sable",
            "scout",
        ),
        (
            rival.clone(),
            Place::workspace(&w2),
            Layer::Workspace,
            "xrivalprivate",
            "amber",
            "rival",
        ),
        (
            helper.clone(),
            Place::workspace(&w1),
            Layer::Bot,
            "xhelperlayer",
            "pewter",
            "helper",
        ),
        (
            other.clone(),
            Place::default(),
            Layer::Bot,
            "xotherbot",
            "ivory",
            "other",
        ),
        // A Pilot's global note, its note about one folder, and another Pilot's global note.
        (
            atlas.clone(),
            Place::default(),
            Layer::Bot,
            "xatlasglobal",
            "plum",
            "atlas atlas2",
        ),
        (
            atlas.clone(),
            folder("C:/p/a"),
            Layer::Project,
            "xatlasfolder",
            "linen",
            "atlas",
        ),
        (
            nova.clone(),
            Place::default(),
            Layer::Bot,
            "xnovaglobal",
            "slate",
            "nova",
        ),
    ];
    let mut ids = vec![];
    for (who, at, layer, a, b, _) in &entries {
        let text = format!("The {a} {b} detail is documented here.");
        ids.push(match who {
            Who::Bot(c) if c == "atlas" || c == "nova" => {
                let scope = sequence_core::matememory::project_scope(at.project.as_deref())
                    .unwrap_or(sequence_core::matememory::GLOBAL.into());
                s.mate_remember(c, &scope, &text, None).unwrap().id
            }
            _ => {
                s.mem_remember(who, at, *layer, &text, &MemOpts::default())
                    .unwrap()
                    .id
            }
        });
    }
    // The vector leak case (slice mem-embed): a note in w2 that shares no word with "ship the website live" but whose
    // vector shares its axes, so it can only ever be a semantic match. ann2 and rival may read it; no other seat.
    let vector_foreign = s
        .mem_remember(
            &ann(),
            &Place::workspace(&w2),
            Layer::Workspace,
            "Production deploys go through Vercel from the main branch",
            &MemOpts::default(),
        )
        .unwrap()
        .id;
    let reader = LayeredRecall(&s);
    let read = |who: &Who, at: &Place, q: &str| {
        reader.read(
            &Seat {
                who: who.clone(),
                place: at.clone(),
            },
            q,
            400_000,
        )
    };
    let query = |a: &str, b: &str| format!("what is the {a} {b} detail");
    let mut prompts: Vec<String> = entries.iter().map(|e| query(e.3, e.4)).collect();
    prompts.extend([
        "detail documented".into(),
        "the detail documented here".into(),
        "ship the website live".into(),
        String::new(),
        "the".into(),
    ]);
    let (mut leaks, mut runs, mut controls) = (0, 0, 0);
    for (name, who, at) in &seats {
        let mine = |e: &(Who, Place, Layer, &str, &str, &str)| e.5.split(' ').any(|r| r == *name);
        let foreign: Vec<&str> = entries.iter().filter(|e| !mine(e)).map(|e| e.3).collect();
        let mut foreign_ids: Vec<i64> = entries
            .iter()
            .zip(&ids)
            .filter(|(e, _)| !mine(e))
            .map(|(_, id)| *id)
            .collect();
        if *name != "ann2" && *name != "rival" {
            foreign_ids.push(vector_foreign);
        }
        for p in &prompts {
            let r = read(who, at, p).unwrap();
            leaks += leaks_in(&foreign_ids, &foreign, &r);
            runs += 1;
        }
    }
    // Controls: the first seat to read an entry is given it, first, by its own words.
    for (_, _, _, a, b, readers) in entries.iter().filter(|e| !e.5.is_empty()) {
        let name = readers.split(' ').next().unwrap();
        let (_, who, at) = seats.iter().find(|s| s.0 == name).unwrap();
        let r = read(who, at, &query(a, b)).unwrap();
        assert!(
            r.picks[0].text.contains(a),
            "control: {name} is given {a} first"
        );
        controls += 1;
    }
    // Control for the vector leak case: a seat that may read the note is given it by the paraphrase — the zero leak
    // count above is then about the scope, not an empty index.
    let (_, who, at) = seats.iter().find(|s| s.0 == "ann2").unwrap();
    let r = read(who, at, "ship the website live").unwrap();
    let p = r.picks.iter().find(|x| x.id == vector_foreign);
    assert!(
        p.is_some_and(|x| x.why == Why::Matched && x.detail.contains("semantic")),
        "control: ann2 is given the vector-matching note as a semantic pick"
    );
    // A workspace a person is not in is refused, not quietly empty.
    assert!(read(&ann(), &Place::workspace(&w3), "").is_err());
    // A grant opens one place to a bot and a revoke closes it again.
    let (_, helper_who, helper_at) = seats.iter().find(|s| s.0 == "helper").unwrap();
    let q = query("okchat", "flint");
    let closed = |_: &Store| {
        read(helper_who, helper_at, &q)
            .unwrap()
            .picks
            .iter()
            .filter(|x| x.text.contains("okchat"))
            .count()
    };
    assert_eq!(closed(&s), 0);
    s.mem_grant("ann", "helper", &Place::chat(&w1, 42), Layer::Chat)
        .unwrap();
    assert_eq!(closed(&s), 1, "control: a grant opens the chat");
    s.mem_revoke("ann", "helper", &Place::chat(&w1, 42), Layer::Chat)
        .unwrap();
    leaks += closed(&s);
    println!("layered / scope: {runs} recalls over {} entries and {} seats, {controls} controls found by their owner, leaks {leaks}", entries.len(), seats.len());
    assert_eq!(leaks, 0, "an entry of another seat was given");
}

// ---------------------------------------------------------------------------------------------------------------
// Scale
// ---------------------------------------------------------------------------------------------------------------

/// A pronounceable word that never holds a `q`, from an index: 4,096 distinct ones.
fn word(i: usize) -> String {
    const SYL: [&str; 16] = [
        "ba", "ke", "di", "mo", "lu", "sa", "ne", "ti", "ro", "ga", "fi", "po", "ve", "ho", "ju",
        "wa",
    ];
    format!(
        "{}{}{}",
        SYL[i % 16],
        SYL[(i / 16) % 16],
        SYL[(i / 256) % 16]
    )
}
/// A rare word (only in the needle notes): it holds a `q`.
fn rare(i: usize) -> String {
    format!("q{}", word(i))
}

const COMMON: &[&str] = &[
    "deploy", "build", "test", "release", "config", "parser", "cache", "review",
];

/// The body of filler note `i`: 12 words of a 4,096-word vocabulary and, for one in three, a common word the needles
/// and some queries also use. A fixed arithmetic recipe: the same text on every run.
fn filler_body(i: usize) -> String {
    let mut w: Vec<String> = (0..12)
        .map(|j| word((i.wrapping_mul(2_654_435_761).wrapping_add(j * 977)) % 4096))
        .collect();
    if i.is_multiple_of(3) {
        w.push(COMMON[i % COMMON.len()].to_string());
    }
    format!("Log {i}: {}.", w.join(" "))
}

const NEEDLES: usize = 20;

/// (key, body, query): a note with three rare words and a common one, and a query that holds two of the rare words.
fn needle(j: usize) -> (String, String, String) {
    let (a, b, c) = (rare(3 * j), rare(3 * j + 1), rare(3 * j + 2));
    (
        format!("needle-{j:02}"),
        format!(
            "The {a} {b} service restarts the {} cache after a {c} timeout.",
            COMMON[j % COMMON.len()]
        ),
        format!("why does the {a} {b} service keep restarting"),
    )
}

const PINNED: usize = 10;
fn pinned_text(p: usize) -> String {
    format!(
        "Standing rule {p}: {}",
        "keep it short and say what changed. ".repeat(6)
    )
}

struct ScaleRun {
    name: &'static str,
    t: Tally,
    spent_max: usize,
    small_max: usize,
}

/// A small context's memory: 1,000 estimated tokens of context give a chat turn 500 bytes.
const SMALL: usize = 500;

/// The store a scale tier reads, with its needle note ids: the n notes are written once and every
/// timed arm below reads the same store (ticket 623: building it per arm doubled the wall time and
/// let a load spike land on one arm only).
fn scale_store(engine: Engine, n: usize) -> (Bench, Vec<i64>) {
    let filler = n - NEEDLES - PINNED;
    let b = Bench::new(engine);
    let needle_ids: Vec<i64> = (0..NEEDLES)
        .map(|j| {
            let (k, body, _) = needle(j);
            b.note(&k, &body)
        })
        .collect();
    for i in 0..filler {
        b.log(&format!("log-{i:05}"), &filler_body(i));
    }
    for p in 0..PINNED {
        b.pinned(&format!("pinned-{p:02}"), &pinned_text(p));
    }
    if engine == Engine::Chat {
        assert_eq!(
            b.s.recall("", i64::MAX).unwrap().len(),
            n,
            "fixture: {n} notes"
        );
    }
    (b, needle_ids)
}

/// `work` timed reads of `q` through `b` with bridge follow `follow`, their nanoseconds summed
/// into one sample; the last read's outcome comes back for scoring and the byte budget. The
/// thread's flag is left at follow-on between reads.
fn timed(b: &Bench, q: &str, follow: bool, work: usize) -> (u128, Outcome) {
    sequence_core::recall::bridge_follow_off(!follow);
    let mut o = b.ask(q);
    let mut ns = o.ns;
    for _ in 1..work {
        sequence_core::recall::bridge_follow_off(!follow);
        o = b.ask(q);
        ns += o.ns;
    }
    sequence_core::recall::bridge_follow_off(false);
    (ns, o)
}

/// One paired pass of the tier's reads over `b`: each timed query (the needles, then the
/// two-common-word queries) is read with bridge follow off and on back to back, the order
/// alternating so neither arm always reads second, and both nanoseconds land side by side, so a
/// load spike hits the pair together (ticket 623). `on_work` reads make each on sample (1 the arm
/// itself, 2 the doubled-work control); the off arm always reads once. The on arm is scored and
/// held to the byte budgets as the reported arm always was. `lead_on` picks which arm reads
/// first, so passes can take turns leading. Returns the on arm's run and the off arm's samples, the
/// i-th read beside the on arm's i-th.
fn scale_pair(
    b: &Bench,
    needle_ids: &[i64],
    on_work: usize,
    lead_on: bool,
) -> (ScaleRun, Vec<u128>) {
    let mut t = Tally::default();
    let mut off_t = Tally::default();
    let (mut spent_max, mut small_max) = (0, 0);
    let mut flip = lead_on;
    for (j, id) in needle_ids.iter().enumerate() {
        let q = needle(j).2;
        let ((ons, o), (offs, oo)) = if flip {
            (timed(b, &q, true, on_work), timed(b, &q, false, 1))
        } else {
            let off = timed(b, &q, false, 1);
            let on = timed(b, &q, true, on_work);
            (on, off)
        };
        flip = !flip;
        t.add(o.given(*id), o.rank_of(*id), ons, o.r.spent);
        off_t.nanos.push(offs);
        spent_max = spent_max.max(o.r.spent).max(oo.r.spent);
        let small = b.ask_within(&q, SMALL);
        assert!(small.r.spent <= SMALL, "{} B > {SMALL} B", small.r.spent);
        small_max = small_max.max(small.r.spent);
        // Two common words: the most notes one query can rank in; still held to the budget.
        let common = format!(
            "{} {}",
            COMMON[j % COMMON.len()],
            COMMON[(j + 3) % COMMON.len()]
        );
        let ((cns, c), (cons, oc)) = if flip {
            (
                timed(b, &common, true, on_work),
                timed(b, &common, false, 1),
            )
        } else {
            let off = timed(b, &common, false, 1);
            let on = timed(b, &common, true, on_work);
            (on, off)
        };
        flip = !flip;
        t.nanos.push(cns);
        off_t.nanos.push(cons);
        spent_max = spent_max.max(c.r.spent).max(oc.r.spent);
    }
    (
        ScaleRun {
            name: b.name(),
            t,
            spent_max,
            small_max,
        },
        off_t.nanos,
    )
}

/// The median of each on read over the off read beside it: a load spike or a slower core stretches
/// both reads of a pair alike, so the ratio keeps the cost bridge follow adds and drops the machine's.
fn pair_ratio(on: &[u128], off: &[u128]) -> f64 {
    let mut r: Vec<f64> = on
        .iter()
        .zip(off)
        .map(|(a, b)| *a as f64 / (*b).max(1) as f64)
        .collect();
    r.sort_unstable_by(f64::total_cmp);
    r[r.len() / 2]
}

/// Floors per tier: needles found (of 20) by each engine, and a ceiling on the slowest recall in milliseconds. A time
/// ceiling is about 10 times the slowest recall measured on this machine in a debug build with the other tests
/// running: a guard against a recall that goes from milliseconds to seconds, not a benchmark.
const SCALE_NEEDLES: usize = 20;
const SCALE_MS_500: f64 = 100.0;
const SCALE_MS_5000: f64 = 1000.0;

/// Rounds of paired passes per tier (ticket 623): off and on reads alternate back to back on one
/// store so a load spike hits both arms, taking turns leading, and the assert compares each arm's
/// best median. Two sequential runs let a neighbour's gate land on one arm only and read a 1.6x
/// as a doubling.
const SCALE_ROUNDS: usize = 5;

fn report_scale(n: usize, ms_ceiling: f64) {
    println!("{HEADER}");
    for engine in ENGINES {
        let (b, needle_ids) = scale_store(engine, n);
        // Ticket 574: the same tier without bridge follow; with it the median stays under twice that.
        let mut off_best = f64::INFINITY;
        let mut on_runs = vec![];
        let (mut on_all, mut off_all) = (vec![], vec![]);
        for round in 0..SCALE_ROUNDS {
            let (on, off) = scale_pair(&b, &needle_ids, 1, round % 2 == 1);
            off_best = off_best.min(
                Tally {
                    nanos: off.clone(),
                    ..Tally::default()
                }
                .ms(50),
            );
            on_all.extend(on.t.nanos.iter().copied());
            off_all.extend(off);
            on_runs.push(on);
        }
        let ratio = pair_ratio(&on_all, &off_all);
        let r = on_runs
            .into_iter()
            .min_by(|a, b| a.t.ms(50).total_cmp(&b.t.ms(50)))
            .unwrap();
        let on_best = r.t.ms(50);
        println!(
            "{} / scale {n}: median {on_best:.2} ms, {off_best:.2} ms without bridge follow (best of {SCALE_ROUNDS} paired), {ratio:.2}x pair by pair",
            r.name
        );
        assert!(
            n < 5000 || ratio < 2.0,
            "{} at {n}: bridge follow doubles the median read ({ratio:.2}x pair by pair)",
            r.name
        );
        // Control: the same paired reads with every on query done twice must read well over the
        // off arm it was paired with, or the interleaved median measures nothing.
        let (dbl, dbl_off) = scale_pair(&b, &needle_ids, 2, true);
        let dbl_ratio = pair_ratio(&dbl.t.nanos, &dbl_off);
        assert!(
            dbl_ratio >= 1.5,
            "{} at {n}: doubled work reads {dbl_ratio:.2}x the read without bridge follow",
            r.name
        );
        let mut t = r.t.clone();
        t.extra = r.spent_max;
        t.extra_label = "B spent at most";
        println!(
            "{}",
            t.row(&format!("{} / scale {n}: needle found", r.name))
        );
        println!(
            "{} / scale {n}: spent {} B at most (budget {BYTES} B); with {SMALL} B {} B at most",
            r.name, r.spent_max, r.small_max
        );
        assert!(
            r.spent_max <= BYTES,
            "{}: {} B > {BYTES} B",
            r.name,
            r.spent_max
        );
        assert!(
            r.t.hit >= SCALE_NEEDLES,
            "{} found {} of {NEEDLES} needles at {n}",
            r.name,
            r.t.hit
        );
        assert!(
            t.ms(100) <= ms_ceiling,
            "{} at {n} notes: slowest recall {:.2} ms > {ms_ceiling} ms",
            r.name,
            t.ms(100)
        );
    }
}

#[test]
fn recall_at_500_notes_holds_its_budget_and_its_time() {
    report_scale(500, SCALE_MS_500);
}

#[test]
fn recall_at_5000_notes_holds_its_budget_and_its_time() {
    report_scale(5000, SCALE_MS_5000);
}
