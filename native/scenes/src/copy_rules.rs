//! Word rules over every string a person reads in this crate (531, ux-taste-audit 4.6): "Pilot" with a capital, and
//! one noun, "provider", for what a person connects so a Pilot can run. What is held for the person is named one
//! way (530, ux-taste-audit 4.5): "Needs you" as a label, "needs you" inside a sentence. The strings come from a walk
//! of `src` (a new screen is read without being listed). A visible string is a literal with a space: ids, routes and
//! keys have none.
//! Comments, assertions, panics, expects and test modules are not drawn, so they are not read.
#![cfg(test)]

use std::path::Path;

/// Strings a rule still finds, each on a surface another ticket owns: (file, string). An entry that no longer
/// matches fails the scan, so the list only shrinks.
const PENDING: [(&str, &str); 3] = [
    // The composer's + menu: the composer is out of this ticket's reach (531 brief); #619 fixes the string.
    ("pages/foundations/composer.rs", "Mention a pilot"),
    // A timeout in plain words (walk r6): these two are sample strings on surfaces other lanes own (the chat and
    // the routines).
    ("chat/data.rs", "Request timed out"),
    ("pages/automations/data.rs", "example.com timed out"),
];

/// Every `.rs` file under `dir`, recursively, with its path from `src` in forward slashes.
fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
        let p = entry.path();
        if p.is_dir() {
            walk(&p, root, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let rel = p.strip_prefix(root).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
            out.push((rel, std::fs::read_to_string(&p).unwrap()));
        }
    }
}

/// The visible strings of one file's text: (line number, string). Reading stops at the inline test module; a file
/// whose name starts with "tests" is all tests. A `#[cfg(test)]` on a `mod x;` declaration or on an item inside a
/// function does not hide what follows it: only `mod x {` ends the drawn part of a file.
fn visible<'a>(name: &str, text: &'a str) -> Vec<(usize, &'a str)> {
    drawn(name, text).into_iter().flat_map(|(n, line)| line.split('"').skip(1).step_by(2).filter(|l| l.contains(' ')).map(move |l| (n, l))).collect()
}

/// The drawn lines of one file's text, as [`visible`] reads them: (line number, line).
fn drawn<'a>(name: &str, text: &'a str) -> Vec<(usize, &'a str)> {
    let mut out = Vec::new();
    if name.rsplit('/').next().is_some_and(|f| f.starts_with("tests")) {
        return out;
    }
    let mut lines = text.lines().enumerate().peekable();
    while let Some((n, line)) = lines.next() {
        let code = line.trim_start();
        if code.starts_with("#![cfg(test)]") {
            break;
        }
        if code.starts_with("#[cfg(test)]") && lines.clone().map(|(_, l)| l.trim_start()).find(|l| !l.is_empty()).is_some_and(|l| l.starts_with("mod ") && l.contains('{')) {
            break;
        }
        if code.starts_with("//") || ["assert", "panic!", "expect("].iter().any(|w| code.contains(w)) {
            continue;
        }
        out.push((n + 1, line));
    }
    out
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty())
}

/// The product's agent named in lower case.
fn lower_pilot(s: &str) -> bool {
    words(s).any(|w| w == "pilot" || w == "pilots")
}

/// A string about connecting or picking that names the thing by another noun than "provider".
fn competing_noun(s: &str) -> bool {
    let low = s.to_lowercase();
    let about = words(&low).any(|w| w.starts_with("connect") || w == "pick");
    about && (words(&low).any(|w| ["agent", "agents", "vendor", "vendors", "cli", "clis"].contains(&w)) || low.contains("model provider"))
}

/// A string that names the held state by a "wait" phrasing instead of "needs you".
fn held_needs_you(s: &str) -> bool {
    let low = s.to_lowercase();
    ["waiting on you", "waits on you", "wait on you", "waiting for you"].iter().any(|p| low.contains(p))
}

/// A channel's name drawn with a space after its "#" (owner, Nov 28 22:23: "#name", no space, everywhere): a "# {}"
/// format or a sample "# site-launch". A Markdown heading ("# Rules") is a document's text, not a channel.
fn spaced_hash(s: &str) -> bool {
    let named = |r: &str| r.starts_with('{') || r.split([' ', ',']).next().is_some_and(|w| w.contains('-') && w.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
    s.strip_prefix("# ").is_some_and(named) || s.match_indices(" # ").any(|(i, _)| named(&s[i + 3..]))
}

/// A timeout named by the machine's word, not by what happened (walk r6: "Claude did not answer in time.", "The page
/// would not load."). A setting that names the limit ("Run timeout") is a name, not an event, so it passes.
fn timed_out(s: &str) -> bool {
    s.to_lowercase().contains("timed out")
}

/// What a rule finds in the files, minus the pending entries; and the pending entries it no longer finds.
fn scan(files: &[(String, String)], rule: fn(&str) -> bool) -> (Vec<String>, Vec<String>) {
    let mut found = Vec::new();
    let mut seen = Vec::new();
    for (name, text) in files {
        for (n, lit) in visible(name, text).into_iter().filter(|(_, l)| rule(l)) {
            match PENDING.iter().find(|(f, s)| f == name && *s == lit) {
                Some(p) => seen.push(*p),
                None => found.push(format!("{name}:{n}: {lit}")),
            }
        }
    }
    (found, PENDING.iter().filter(|p| !seen.contains(p) && files.iter().any(|(n, _)| n == p.0) && rule(p.1)).map(|p| format!("{}: {}", p.0, p.1)).collect())
}

fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&root, &root, &mut files);
    // The walk reaches the first-run screens, Settings > Providers and the thread strip.
    for need in ["pages/foundations/onboarding.rs", "pages/settings/providers.rs", "pages/settings/general.rs", "chat/mod.rs"] {
        assert!(files.iter().any(|(n, _)| n == need), "the walk reads {need}");
    }
    files
}

#[test]
fn visible_strings_say_pilot_with_a_capital() {
    let (found, stale) = scan(&sources(), lower_pilot);
    assert!(found.is_empty(), "lower-case pilot in visible strings: {}", found.join(" | "));
    assert!(stale.is_empty(), "pending entries now fixed, drop them: {}", stale.join(" | "));
}

#[test]
fn what_a_person_connects_is_a_provider_in_every_visible_string() {
    let (found, _) = scan(&sources(), competing_noun);
    assert!(found.is_empty(), "another noun than provider for what a person connects: {}", found.join(" | "));
}

#[test]
fn what_is_held_for_the_person_is_needs_you_in_every_visible_string() {
    let (found, _) = scan(&sources(), held_needs_you);
    assert!(found.is_empty(), "a wait phrasing for what is held for the person: {}", found.join(" | "));
}

#[test]
fn a_channel_reads_hash_against_its_name_in_every_visible_string() {
    let (found, _) = scan(&sources(), spaced_hash);
    assert!(found.is_empty(), "a space between # and a channel's name: {}", found.join(" | "));
}

#[test]
fn a_timeout_says_what_happened_in_every_visible_string() {
    let (found, _) = scan(&sources(), timed_out);
    assert!(found.is_empty(), "\"timed out\" where plain words say what happened: {}", found.join(" | "));
}

/// Controls for the timeout rule: a drawn "Timed out" and a format's "timed out" are found; the limit's name, a
/// comment and an assertion are not.
#[test]
fn the_timeout_rule_finds_a_planted_string() {
    assert!(timed_out("Timed out") && timed_out("{} install timed out.") && !timed_out("Run timeout") && !timed_out("Ran out of time"));
    let planted = "fn a() { label(\"Timed out\"); }\n// a comment: the request timed out\nfn b() { assert!(ok, \"it timed out\"); label(\"Run timeout\"); }".to_string();
    assert_eq!(scan(&[("a.rs".into(), planted)], timed_out).0, vec!["a.rs:1: Timed out".to_string()]);
}

/// Controls for the "#name" rule: a spaced format and a spaced sample are found; "#name", a heading and an id are not.
#[test]
fn the_hash_rule_finds_a_planted_space() {
    assert!(spaced_hash("# {}") && spaced_hash("# site-launch, Sep 12") && spaced_hash("# launch-film") && spaced_hash("Scout in # launch-film"));
    assert!(!spaced_hash("#site-launch") && !spaced_hash("# Rules") && !spaced_hash("# website") && !spaced_hash("hashtag"));
    let planted = [("a.rs".to_string(), "fn a() { let x = label(format!(\"# {}\", n)); }".to_string())];
    assert_eq!(scan(&planted, spaced_hash).0.len(), 1);
}

/// Controls: each rule finds a planted string and passes an identifier, a comment and an assertion.
#[test]
fn the_rules_find_a_planted_string_and_skip_identifiers() {
    let planted = concat!(
        "fn a() { let x = label(", "\"Ask a pilot first\"", "); }",
        "
fn b() { let y = label(", "\"No agent is connected.\"", "); }",
        "
fn c() { let z = label(", "\"Pick a model provider\"", "); }",
        "
fn d() { let w = label(", "\"Pick a provider\"", "); let id = ", "\"sidebar-remove-pilot\"", "; }",
        "
// a comment about a pilot and a connected agent",
        "
fn e() { assert!(ok, ", "\"the pilot is gone\"", "); }",
        "
fn f() { let v = label(", "\"Waiting on you\"", "); }",
        "
fn g() { let u = label(", "\"3 wait on you\"", "); }",
        "
fn h() { let t = label(", "\"Needs you\"", "); let t2 = label(", "\"Nothing needs you\"", "); }",
    );
    let files = vec![("planted.rs".to_string(), planted.to_string())];
    let (caps, _) = scan(&files, lower_pilot);
    assert_eq!(caps, vec!["planted.rs:1: Ask a pilot first".to_string()], "only the drawn lower-case pilot");
    let (nouns, _) = scan(&files, competing_noun);
    assert_eq!(nouns, vec!["planted.rs:2: No agent is connected.".to_string(), "planted.rs:3: Pick a model provider".to_string()]);
    assert!(!competing_noun("Connect a provider") && !competing_noun("An agent with a name, a memory and a job"));
    let (held, _) = scan(&files, held_needs_you);
    assert_eq!(held, vec!["planted.rs:7: Waiting on you".to_string(), "planted.rs:8: 3 wait on you".to_string()], "only the wait phrasings");
    assert!(!held_needs_you("needs you") && !held_needs_you("2 need you"));
    // An inline test module is not read; a `mod x;` declaration or a cfg item inside a function hides nothing after it.
    let tests = "#[cfg(test)]\nmod t {\nfn t() { label(\"a pilot\"); }\n}".to_string();
    assert!(scan(&[("x.rs".into(), tests)], lower_pilot).0.is_empty());
    let decl = "#[cfg(test)]\nmod planted_tests;\nfn g() { label(\"waiting on you\"); }".to_string();
    assert_eq!(scan(&[("y.rs".into(), decl)], held_needs_you).0.len(), 1, "a mod declaration hides nothing");
    let mid = "fn m() {\n#[cfg(test)]\nprobe();\nlabel(\"waiting on you\");\n}".to_string();
    assert_eq!(scan(&[("z.rs".into(), mid)], held_needs_you).0.len(), 1, "a cfg item inside a function hides nothing");
}

/// The files whose copy was swept for empty filler, machine words, spelling and placeholders: the chat's sample and thread files, the
/// pane pages, the routines pages, the sidebar's menus, the samples and the sidebar on the person's data. Other lanes
/// sweep the rest of the crate; a rule here widens as they land.
const SWEPT: [&str; 9] = ["chat/data.rs", "chat/thread_panel.rs", "chat/board_pane.rs", "pages/surfaces/", "pages/automations/", "pages/foundations/sidebar_menu.rs", "fixtures.rs", "real.rs", "chat/"];

fn swept(all: Vec<(String, String)>, only: &[&str]) -> Vec<(String, String)> {
    let files: Vec<_> = all.into_iter().filter(|(n, _)| only.iter().any(|s| if s.ends_with('/') { n.starts_with(s) } else { n == s })).collect();
    for need in only {
        assert!(files.iter().any(|(n, _)| if need.ends_with('/') { n.starts_with(need) } else { n == need }), "the walk reads {need}");
    }
    files
}

/// Empty-state filler (Max: "People aren't stupid"): a "No ..." or "Nothing ..." line that
/// says "yet". An empty place shows its add action alone, or nothing.
fn filler_yet(s: &str) -> bool {
    (s.starts_with("No ") || s.starts_with("Nothing ")) && words(s).any(|w| w == "yet")
}

/// A machine's words where a person's belong: "timed out", "refused the connection", "channel
/// ID".
fn jargon(s: &str) -> bool {
    let low = s.to_lowercase();
    ["timed out", "refused the connection", "channel id"].iter().any(|j| low.contains(j))
}

/// A US spelling: the product writes British, as DECISIONS quotes Max ("colour"). Code inside a string
/// (a style sheet's `color:`) is not copy.
fn us_spelling(s: &str) -> bool {
    const US: [&str; 16] = ["summariz", "organiz", "customiz", "analyz", "recogniz", "prioritiz", "minimiz", "maximiz", "categoriz", "color", "favorit", "behavior", "honor", "center", "cancele", "cancelin"];
    if s.contains(';') || s.contains("var(--") {
        return false;
    }
    let low = s.to_lowercase();
    let us = words(&low).any(|w| US.iter().any(|u| w.starts_with(u)) || w == "gray" || w == "grays");
    us
}

/// A box's empty text that trails off ("Reply..."): a placeholder is the box's name, with no ellipsis.
fn trailing_placeholders(files: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    for (name, text) in files {
        for (n, line) in drawn(name, text).into_iter().filter(|(_, l)| l.contains("placeholder")) {
            for lit in line.split('"').skip(1).step_by(2) {
                if lit.ends_with("\\u{2026}") || lit.ends_with('\u{2026}') || lit.ends_with("...") {
                    out.push(format!("{name}:{n}: {lit}"));
                }
            }
        }
    }
    out
}

#[test]
fn the_swept_files_say_no_empty_filler() {
    let files = swept(sources(), &SWEPT[..8]);
    let (found, _) = scan(&files, filler_yet);
    assert!(found.is_empty(), "empty-state filler: {}", found.join(" | "));
}

#[test]
fn the_chat_and_the_swept_files_use_plain_words_for_errors_and_links() {
    let files = swept(sources(), &SWEPT);
    let (found, _) = scan(&files, jargon);
    assert!(found.is_empty(), "a machine's words: {}", found.join(" | "));
}

/// Max writes British (DECISIONS: "colour", "favourites"). Every drawn string spells so, but in the `chat/` files not
/// yet swept with the chat's own copy.
#[test]
fn drawn_strings_spell_british() {
    let chat = swept(sources(), &SWEPT[..8]);
    let files: Vec<_> = sources().into_iter().filter(|(n, _)| !n.starts_with("chat/") || chat.iter().any(|(s, _)| s == n)).collect();
    for need in ["pages/settings/pilots.rs", "pages/foundations/composer.rs", "chat/data.rs"] {
        assert!(files.iter().any(|(n, _)| n == need), "the walk reads {need}");
    }
    let (found, _) = scan(&files, us_spelling);
    assert!(found.is_empty(), "a US spelling: {}", found.join(" | "));
}

#[test]
fn no_box_trails_off_in_an_ellipsis() {
    let found = trailing_placeholders(&sources());
    assert!(found.is_empty(), "a placeholder with an ellipsis: {}", found.join(" | "));
}

/// Controls for the filler, machine-word, spelling and placeholder rules: each finds its planted string and passes its look-alike.
#[test]
fn the_filler_jargon_spelling_and_placeholder_rules_find_a_planted_string() {
    assert!(filler_yet("No runs yet") && filler_yet("Nothing made in this thread yet") && filler_yet("No checkpoints yet. One is taken each time a turn starts."));
    assert!(!filler_yet("No project") && !filler_yet("Nothing had changed since then") && !filler_yet("Not yet linked"));
    assert!(jargon("Request timed out") && jargon("localhost:3000 refused the connection") && jargon("Copy channel ID"));
    assert!(!jargon("Claude did not answer in time.") && !jargon("Copy link") && !jargon("The channel is idle"));
    assert!(us_spelling("Summarize last week") && us_spelling("Pick a color") && us_spelling("Your favorites") && us_spelling("Light gray"));
    assert!(!us_spelling("Summarise last week") && !us_spelling("No colour") && !us_spelling(":where(a){color:var(--seq-accent);}") && !us_spelling("Centre it"));
    let planted = [("p.rs".to_string(), "fn p() { Field { placeholder: \"Reply\\u{2026}\".into() }; let q = placeholder(\"Search...\"); let r = placeholder(\"Reply\"); }\n// placeholder: \"Ask...\"".to_string())];
    assert_eq!(trailing_placeholders(&planted), vec!["p.rs:1: Reply\\u{2026}".to_string(), "p.rs:1: Search...".to_string()], "the ellipses, not the plain box or a comment");
    let files = vec![("planted.rs".to_string(), "fn a() { label(\"No events yet\"); label(\"Copy channel ID\"); label(\"Summarize it\"); }".to_string())];
    assert_eq!((scan(&files, filler_yet).0.len(), scan(&files, jargon).0.len(), scan(&files, us_spelling).0.len()), (1, 1, 1));
}

/// The pages a coding app is added and set up on. The Providers tab calls them "Coding apps" and adds with "Add
/// coding app" (walk r6, gap 19: one thing, one name), so these pages never call one an agent.
const CODING_APP_PAGES: [&str; 2] = ["pages/settings/agent_page.rs", "pages/settings/registry_card.rs"];

/// A coding app called an agent.
fn agent_for_app(s: &str) -> bool {
    words(s).any(|w| w.eq_ignore_ascii_case("agent") || w.eq_ignore_ascii_case("agents"))
}

#[test]
fn a_coding_apps_pages_never_call_it_an_agent() {
    let files: Vec<(String, String)> = sources().into_iter().filter(|(n, _)| CODING_APP_PAGES.contains(&n.as_str())).collect();
    assert_eq!(files.len(), CODING_APP_PAGES.len(), "control: the walk reads both pages");
    let (found, _) = scan(&files, agent_for_app);
    assert!(found.is_empty(), "a coding app called an agent: {}", found.join(" | "));
}

/// Controls for the agent rule: a drawn "agent's CLI" and a format's "as an agent" are found; a selector, a comment and
/// an assertion are not.
#[test]
fn the_agent_rule_finds_a_planted_string() {
    assert!(agent_for_app("Runs on the agent's own CLI") && agent_for_app("There are no agents to add right now."));
    assert!(!agent_for_app("Custom coding app") && !agent_for_app("Pick an agentic model"));
    let planted = "fn a() { label(\"Any agent program on this computer\"); row(\"local-agent-name\", \"Name\"); }\n// a comment: the agent's CLI\nfn b() { assert!(ok, \"an agent\"); }\nfn c() { let w = format!(\"Checking that {} starts as an agent\", n); }".to_string();
    assert_eq!(scan(&[("a.rs".into(), planted)], agent_for_app).0, vec!["a.rs:1: Any agent program on this computer".to_string(), "a.rs:4: Checking that {} starts as an agent".to_string()]);
}
