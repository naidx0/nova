//! What other machines may see of a run on this machine. The chat's members watch the owner's agent work, but this
//! computer's folders are not theirs to see: the project's path becomes the project's display name and the home
//! folder becomes `~`, everywhere in an event. What is only for this machine never leaves it: raw output lines, a
//! process's stderr, shared memory notes, the provider's session id and a tool call's full input.
//!
//! A run streams its text in pieces, and a path can be cut between two of them (`C:\Users\al` + `ex\code`), which a
//! scrubber that looks at one piece at a time lets through. [`Stream`] keeps back the end of the text that could still
//! become a hidden path (at most the longest spelling less one byte) until the next piece decides it, another event
//! comes, or the run ends, so what members are sent, joined, is exactly [`Hide::scrub`] of the whole text.
//!
//! The scrubber hides the folders an agent prints; it is not a guard against an agent asked to spell them out (a
//! member can ask it to), which is why every tool call still needs the owner's own approval.
use seq_peer::stream::PeerOutcome;
use sequence_core::{AgentEvent, TextPhase};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The replacements for one chat on this machine: longest first, so the project inside the home folder wins.
/// Needles are kept in ASCII lowercase (matching ignores ASCII case, as Windows does).
#[derive(Debug, Clone, Default)]
pub struct Hide {
    swaps: Vec<(String, String)>,
    home: Option<PathBuf>,
}

fn spellings(p: &Path) -> Vec<String> {
    let s = p
        .to_string_lossy()
        .trim_end_matches(['/', '\\'])
        .to_string();
    if s.len() < 3 {
        // A root or a drive alone is not something to hide (and would eat every slash).
        return vec![];
    }
    let mut v = vec![s.clone(), s.replace('\\', "/"), s.replace('/', "\\")];
    // A Windows path the agent printed with forward slashes and a lowercase drive (`c:/users/...`).
    v.push(s.replace('\\', "/").to_ascii_lowercase());
    v.sort();
    v.dedup();
    v
}

impl Hide {
    /// `project` is shown as `display`, `home` as `~`.
    pub fn new(project: Option<&Path>, display: &str, home: Option<&Path>) -> Hide {
        let mut swaps = vec![];
        if let Some(p) = project {
            for s in spellings(p) {
                swaps.push((s, display.to_string()));
            }
        }
        if let Some(h) = home {
            for s in spellings(h) {
                swaps.push((s, "~".to_string()));
            }
        }
        let mut hide = Hide {
            swaps,
            home: home.map(Path::to_path_buf),
        };
        hide.finish();
        hide
    }

    /// Account config homes and ids are this machine's own metadata: peers never learn which login ran.
    pub fn protect_accounts(&mut self, paths: &[PathBuf], ids: &[String]) {
        for path in paths {
            let mut forms = spellings(path);
            if let Some(home) = &self.home {
                let home = home
                    .to_string_lossy()
                    .trim_end_matches(['/', '\\'])
                    .replace('\\', "/")
                    .to_ascii_lowercase();
                let account = path
                    .to_string_lossy()
                    .trim_end_matches(['/', '\\'])
                    .replace('\\', "/")
                    .to_ascii_lowercase();
                let prefix = format!("{home}/");
                if let Some(rel) = account.strip_prefix(&prefix) {
                    forms.push(format!("~/{rel}"));
                    forms.push(format!("~\\{}", rel.replace('/', "\\")));
                }
            }
            for spelling in forms {
                self.swaps.push((spelling, "<account-config>".to_string()));
            }
        }
        for id in ids {
            if !id.is_empty() {
                self.swaps.push((id.clone(), "<account>".to_string()));
            }
        }
        self.finish();
    }

    fn finish(&mut self) {
        for s in self.swaps.iter_mut() {
            s.0.make_ascii_lowercase();
        }
        self.swaps
            .sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
        self.swaps.dedup_by(|a, b| a.0 == b.0);
    }

    /// The thread's project folder (or that of the thread that started it) shown by its name, the home folder as `~`.
    pub fn for_thread(s: &sequence_core::store::Store, thread_id: i64, home: &Path) -> Hide {
        let t = s.thread(thread_id).ok().flatten();
        let parent = t.as_ref().and_then(|t| t.parent_id);
        let project = t.and_then(|t| t.project).or_else(|| {
            parent
                .and_then(|p| s.thread(p).ok().flatten())
                .and_then(|p| p.project)
        });
        let path = project
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from);
        let name = path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Hide::new(path.as_deref(), &name, Some(home))
    }

    /// `text` with every spelling of the hidden folders replaced (ASCII case does not matter, as on Windows): one
    /// pass, left to right, the longest spelling at each place.
    pub fn scrub(&self, text: &str) -> String {
        self.scan(text, true).0
    }

    /// Scrub peer-visible outcome details with the same per-chat path policy as streamed agent events.
    pub fn scrub_peer_outcome(&self, mut outcome: PeerOutcome) -> PeerOutcome {
        if let Some(reason) = outcome.reason.take() {
            outcome.reason = Some(self.scrub(&reason).chars().take(512).collect());
        }
        outcome
    }

    /// Scrub the part of `text` that is decided: `(shown, used)`, where `text[used..]` could still turn into a hidden
    /// path with more text after it (always empty when `last`).
    fn scan(&self, text: &str, last: bool) -> (String, usize) {
        let lower = text.to_ascii_lowercase();
        let b = lower.as_bytes();
        let mut out = String::with_capacity(text.len());
        let (mut i, mut plain) = (0, 0);
        while i < b.len() {
            let rest = &b[i..];
            let mut full: Option<(usize, &str)> = None;
            let mut open = false;
            for (needle, with) in &self.swaps {
                let n = needle.as_bytes();
                if n[0] != rest[0] {
                    continue;
                }
                if rest.len() >= n.len() {
                    // Longest first: the first whole match is the longest one.
                    if full.is_none() && &rest[..n.len()] == n {
                        full = Some((n.len(), with));
                    }
                } else if !last && n.starts_with(rest) {
                    // Longer than what is left, so longer than any whole match here: wait for more text.
                    open = true;
                }
            }
            if open {
                break;
            }
            match full {
                Some((len, with)) => {
                    out.push_str(&text[plain..i]);
                    out.push_str(with);
                    i += len;
                    plain = i;
                }
                None => i += text[i..].chars().next().map_or(1, char::len_utf8),
            }
        }
        out.push_str(&text[plain..i]);
        (out, i)
    }

    fn scrub_value(&self, v: &mut Value) {
        match v {
            Value::String(s) => *s = self.scrub(s),
            Value::Array(a) => a.iter_mut().for_each(|x| self.scrub_value(x)),
            Value::Object(m) => m.values_mut().for_each(|x| self.scrub_value(x)),
            _ => {}
        }
    }

    /// The event as another machine may see it, or `None` for one that stays here. A piece of streamed text is
    /// scrubbed on its own here, which misses a path cut between pieces: a run's events go through [`Stream`].
    pub fn event(&self, ev: AgentEvent) -> Option<AgentEvent> {
        let ev = match sequence_core::proof::shared_step(ev) {
            AgentEvent::Raw { .. } | AgentEvent::Memory { .. } => return None,
            AgentEvent::Session { model, .. } => AgentEvent::Session {
                session_id: String::new(),
                model,
            },
            AgentEvent::Exit {
                code,
                duration_ms,
                termination,
                ..
            } => AgentEvent::Exit {
                code,
                duration_ms,
                stderr_tail: String::new(),
                termination,
            },
            AgentEvent::Approval {
                id, label, tool, ..
            } => AgentEvent::Approval {
                id,
                label,
                tool,
                input: Value::Null,
            },
            // The file goes to members as a shared file (when its type may); the stream carries only its name.
            AgentEvent::Artifact {
                key,
                title,
                path,
                kind,
                language,
                ..
            } => AgentEvent::Artifact {
                artifact_id: None,
                version: None,
                key,
                title,
                path,
                kind,
                language,
                content: String::new(),
            },
            other => other,
        };
        let mut v = serde_json::to_value(&ev).ok()?;
        self.scrub_value(&mut v);
        serde_json::from_value(v).ok()
    }
}

/// A streamed piece's kind: text, with the phase it declares, or thinking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece {
    Text(Option<TextPhase>),
    Thinking,
}

impl Piece {
    /// Whether a `next` piece joins this one: of one kind, and text of no different declared phases.
    fn joins(self, next: Piece) -> bool {
        match (self, next) {
            (Piece::Text(a), Piece::Text(b)) => TextPhase::continues(a, b),
            (a, b) => a == b,
        }
    }

    /// This piece with `next` joined: text declares the phase either declared.
    fn with(self, next: Piece) -> Piece {
        match (self, next) {
            (Piece::Text(a), Piece::Text(b)) => Piece::Text(a.or(b)),
            (a, _) => a,
        }
    }
}

fn piece_event(kind: Piece, s: String) -> AgentEvent {
    match kind {
        Piece::Text(phase) => AgentEvent::Text { delta: s, phase },
        Piece::Thinking => AgentEvent::Thinking { text: s },
    }
}

/// One run's events as another machine may see them, with streamed text scrubbed across its pieces: the end of a
/// piece that could be the start of a hidden path waits for the next piece (or the next other event, or the end of
/// the run, [`Stream::finish`]). Text and thinking are kept apart, as the receiver joins them apart; an event that
/// stays on this machine does not end a piece (the receiver never sees it, so its text joins across it).
#[derive(Debug, Clone)]
pub struct Stream {
    hide: Hide,
    held: Option<(Piece, String)>,
}

impl Stream {
    pub fn new(hide: Hide) -> Stream {
        Stream { hide, held: None }
    }

    pub fn hide(&self) -> &Hide {
        &self.hide
    }

    pub fn protect_accounts(&mut self, paths: &[PathBuf], ids: &[String]) {
        self.hide.protect_accounts(paths, ids);
    }

    /// The events to send for `ev`, in order (none, while a piece waits).
    pub fn push(&mut self, ev: AgentEvent) -> Vec<AgentEvent> {
        match ev {
            AgentEvent::Text {
                ref delta,
                phase: Some(_),
            } if delta.is_empty() => {
                let mut out = self.finish();
                out.push(ev);
                out
            }
            AgentEvent::Text { delta, phase } => self.piece(Piece::Text(phase), delta),
            AgentEvent::Thinking { text } => self.piece(Piece::Thinking, text),
            other => {
                let Some(shown) = self.hide.event(other) else {
                    return vec![];
                };
                let mut out = self.finish();
                out.push(shown);
                out
            }
        }
    }

    fn piece(&mut self, kind: Piece, s: String) -> Vec<AgentEvent> {
        let mut out = vec![];
        let (kind, mut raw) = match self.held.take() {
            Some((k, held)) if k.joins(kind) => (k.with(kind), held),
            Some(other) => {
                self.held = Some(other);
                out.extend(self.finish());
                (kind, String::new())
            }
            None => (kind, String::new()),
        };
        raw.push_str(&s);
        let (shown, used) = self.hide.scan(&raw, false);
        if used < raw.len() {
            self.held = Some((kind, raw[used..].to_string()));
        }
        if !shown.is_empty() {
            out.push(piece_event(kind, shown));
        }
        out
    }

    /// The end of the run (or of a piece): whatever was kept back, scrubbed as the end of the text.
    pub fn finish(&mut self) -> Vec<AgentEvent> {
        match self.held.take() {
            Some((kind, raw)) => {
                let shown = self.hide.scrub(&raw);
                if shown.is_empty() {
                    vec![]
                } else {
                    vec![piece_event(kind, shown)]
                }
            }
            None => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::event::{StepKind, StepStatus};

    fn hide() -> Hide {
        Hide::new(
            Some(Path::new("C:\\Users\\alex\\code\\editor")),
            "editor",
            Some(Path::new("C:\\Users\\alex")),
        )
    }

    #[test]
    fn peer_outcome_reason_hides_local_paths() {
        let reason = format!(
            "failed in {}\\secret.rs",
            PATHS[0].trim_end_matches("\\src\\main.rs")
        );
        let visible = planted().scrub_peer_outcome(PeerOutcome {
            kind: seq_peer::stream::PeerOutcomeKind::Failed,
            reason: Some(reason),
        });
        let reason = visible.reason.unwrap();
        assert!(!reason.to_ascii_lowercase().contains(PLANT));
        assert!(!reason.contains("C:\\Users"));
        assert!(reason.contains("editor"));
    }

    #[test]
    fn the_project_path_becomes_its_name_and_the_home_folder_a_tilde_in_every_spelling() {
        let h = hide();
        for (raw, want) in [
            (
                "C:\\Users\\alex\\code\\editor\\src\\a.rs",
                "editor\\src\\a.rs",
            ),
            ("c:/users/alex/code/editor/src/a.rs", "editor/src/a.rs"),
            ("C:/Users/Alex/Downloads/x.txt", "~/Downloads/x.txt"),
            (
                "see C:\\USERS\\ALEX\\notes and C:\\Users\\alex\\code\\editor",
                "see ~\\notes and editor",
            ),
            ("nothing to hide", "nothing to hide"),
        ] {
            assert_eq!(h.scrub(raw), want, "{raw}");
        }
    }

    #[test]
    fn account_homes_and_ids_never_leave_in_any_home_spelling() {
        let mut h = Hide::new(None, "", Some(Path::new("C:\\Users\\alex")));
        h.protect_accounts(
            &[PathBuf::from("C:\\Users\\alex\\.claude")],
            &["acc_claude_studio".into()],
        );
        assert_eq!(
            h.scrub("acc_claude_studio at C:\\Users\\alex\\.claude or ~/.claude"),
            "<account> at <account-config> or <account-config>"
        );
    }

    #[test]
    fn what_is_only_for_this_machine_stays_here() {
        let h = hide();
        assert_eq!(
            h.event(AgentEvent::Raw {
                line: "token=abc".into()
            }),
            None
        );
        assert_eq!(
            h.event(AgentEvent::Memory {
                scope: "s".into(),
                key: "k".into(),
                body: "b".into()
            }),
            None
        );
        let step = h
            .event(AgentEvent::Step {
                place: None,
                kind: StepKind::Read,
                label: "Read".into(),
                target: "C:\\Users\\alex\\code\\editor\\README.md".into(),
                status: StepStatus::Done,
                id: None,
                detail: Some("C:\\Users\\alex\\.ssh is not read".into()),
                added: None,
                removed: None,
                patch: None,
                exit_code: None,
                output_hash: None,
                duration_ms: None,
                output: None,
                output_bytes: None,
                tool: None,
                result: None,
            })
            .unwrap();
        let s = crate::json_to_string(&step).unwrap();
        assert!(!s.to_ascii_lowercase().contains("users"), "{s}");
        assert!(s.contains("editor\\\\README.md"), "{s}");
        let ex = h
            .event(AgentEvent::Exit {
                code: Some(1),
                duration_ms: 5,
                stderr_tail: "C:\\Users\\alex secret".into(),
                termination: None,
            })
            .unwrap();
        assert_eq!(
            ex,
            AgentEvent::Exit {
                code: Some(1),
                duration_ms: 5,
                stderr_tail: String::new(),
                termination: None,
            }
        );
        let ap = h
            .event(AgentEvent::Approval {
                id: "a1".into(),
                label: "Run git push".into(),
                tool: "Bash".into(),
                input: serde_json::json!({ "command": "git push https://alex:tok@x" }),
            })
            .unwrap();
        assert!(!crate::json_to_string(&ap).unwrap().contains("tok"));
        // Positive control: plain text passes as it is.
        assert_eq!(
            h.event(AgentEvent::Text {
                delta: "Done.".into(),
                phase: None
            }),
            Some(AgentEvent::Text {
                delta: "Done.".into(),
                phase: None
            })
        );
    }

    /// The home folder's name carries a marker: if any of it reaches the wire, a path leaked.
    const PLANT: &str = "planted7f3a";

    fn planted() -> Hide {
        Hide::new(
            Some(Path::new("C:\\Users\\alex-PLANTED7f3a\\code\\editor")),
            "editor",
            Some(Path::new("C:\\Users\\alex-PLANTED7f3a")),
        )
    }

    /// Every spelling an agent prints, the home folder alone, and a sibling folder whose name starts like the project's.
    const PATHS: [&str; 5] = [
        "C:\\Users\\alex-PLANTED7f3a\\code\\editor\\src\\main.rs",
        "c:/users/ALEX-planted7F3A/code/editor",
        "C:/Users/alex-PLANTED7f3a/Downloads/notes.txt",
        "C:\\USERS\\ALEX-PLANTED7F3A",
        "C:\\Users\\alex-PLANTED7f3a\\code\\editorial\\x",
    ];

    /// The text members are sent for `pieces` (each a `Text` delta), joined.
    fn streamed(h: &Hide, pieces: &[&str]) -> String {
        let mut s = Stream::new(h.clone());
        let mut out = vec![];
        for p in pieces {
            out.extend(s.push(AgentEvent::Text {
                delta: (*p).into(),
                phase: None,
            }));
        }
        out.extend(s.finish());
        joined(&out)
    }

    /// The old way (before this stream): each piece scrubbed on its own.
    fn per_piece(h: &Hide, pieces: &[&str]) -> String {
        let out: Vec<AgentEvent> = pieces
            .iter()
            .filter_map(|p| {
                h.event(AgentEvent::Text {
                    delta: (*p).into(),
                    phase: None,
                })
            })
            .collect();
        joined(&out)
    }

    fn joined(evs: &[AgentEvent]) -> String {
        evs.iter()
            .map(|e| match e {
                AgentEvent::Text { delta, .. } => delta.as_str(),
                other => panic!("only text was sent in: {other:?}"),
            })
            .collect()
    }

    fn boundaries(s: &str) -> Vec<usize> {
        (0..=s.len()).filter(|i| s.is_char_boundary(*i)).collect()
    }

    /// A path planted at every place of a sentence, then the text cut in two at every place: what members get,
    /// joined, is the whole text scrubbed, and never a byte of the home folder's name. The same cases through the
    /// old per-piece scrubber leak (the negative control).
    #[test]
    fn a_path_cut_between_two_pieces_at_any_place_never_leaks() {
        let h = planted();
        let base = "Read the file \u{e9}t\u{e9} first. Done!";
        let (mut cases, mut old_leaks) = (0, 0);
        for path in PATHS {
            for at in boundaries(base) {
                let text = format!("{}{path}{}", &base[..at], &base[at..]);
                let whole = h.scrub(&text);
                assert!(!whole.to_ascii_lowercase().contains(PLANT), "{whole}");
                for cut in boundaries(&text) {
                    let pieces = [&text[..cut], &text[cut..]];
                    let got = streamed(&h, &pieces);
                    assert_eq!(got, whole, "{pieces:?}");
                    cases += 1;
                    if per_piece(&h, &pieces).to_ascii_lowercase().contains(PLANT) {
                        old_leaks += 1;
                    }
                }
            }
        }
        assert!(cases > 4000, "{cases}");
        // Negative control: the check finds a leak when there is one.
        assert!(old_leaks > 500, "{old_leaks} of {cases}");
    }

    /// xorshift64: the same random cases on every run.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    /// Random texts of words, paths, half paths and other letters, cut into 1 to 16 pieces at random places, with
    /// events that stay on this machine (raw lines) between pieces: joined, always the whole text scrubbed.
    #[test]
    fn random_texts_cut_into_random_pieces_join_to_the_whole_scrub() {
        let h = planted();
        let words = [
            "ok ",
            "C:\\Users\\al",
            "\\code\\",
            "\u{65e5}\u{672c}",
            "\n",
            "c:/USERS/",
            "editor ",
            "~/x ",
            "C:",
        ];
        let mut r = Rng(0x5eed_cafe_f00d_1234);
        let mut old_leaks = 0;
        for _ in 0..3000 {
            let mut text = String::new();
            for _ in 0..(1 + r.below(8)) {
                if r.below(3) == 0 {
                    text.push_str(PATHS[r.below(PATHS.len())]);
                } else {
                    text.push_str(words[r.below(words.len())]);
                }
            }
            let b = boundaries(&text);
            let mut cuts: Vec<usize> = (0..r.below(16)).map(|_| b[r.below(b.len())]).collect();
            cuts.push(0);
            cuts.push(text.len());
            cuts.sort_unstable();
            cuts.dedup();
            let pieces: Vec<&str> = cuts.windows(2).map(|w| &text[w[0]..w[1]]).collect();
            let mut s = Stream::new(h.clone());
            let mut out = vec![];
            for p in &pieces {
                out.extend(s.push(AgentEvent::Text {
                    delta: (*p).into(),
                    phase: None,
                }));
                out.extend(s.push(AgentEvent::Raw {
                    line: "C:\\Users\\alex-PLANTED7f3a".into(),
                }));
            }
            out.extend(s.finish());
            let got = joined(&out);
            assert_eq!(got, h.scrub(&text), "{pieces:?}");
            assert!(!got.to_ascii_lowercase().contains(PLANT), "{pieces:?}");
            if per_piece(&h, &pieces).to_ascii_lowercase().contains(PLANT) {
                old_leaks += 1;
            }
        }
        assert!(old_leaks > 50, "{old_leaks}");
    }

    /// Other events end a piece in order (what was kept back goes first), thinking and text are kept apart, and what
    /// waits is never more than the longest hidden spelling.
    #[test]
    fn a_piece_waits_only_for_what_could_still_be_a_path_and_keeps_its_place() {
        let mut s = Stream::new(planted());
        assert_eq!(
            s.push(AgentEvent::Text {
                delta: "See C:\\Users\\alex-PLANTED7f3a\\code\\edi".into(),
                phase: None
            }),
            vec![AgentEvent::Text {
                delta: "See ".into(),
                phase: None
            }]
        );
        let held = s.held.as_ref().map(|(_, t)| t.len()).unwrap();
        let longest = s.hide().swaps.iter().map(|x| x.0.len()).max().unwrap();
        assert!(held < longest, "{held} {longest}");
        let step = AgentEvent::Step {
            place: None,
            kind: StepKind::Read,
            label: "Read".into(),
            target: "C:\\Users\\alex-PLANTED7f3a\\code\\editor\\a.rs".into(),
            status: StepStatus::Done,
            id: None,
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code: None,
            output_hash: None,
            duration_ms: None,
            output: None,
            output_bytes: None,
            tool: None,
            result: None,
        };
        let out = s.push(step);
        assert_eq!(
            out[0],
            AgentEvent::Text {
                delta: "~\\code\\edi".into(),
                phase: None
            },
            "the end of the text, before the step"
        );
        assert!(matches!(&out[1], AgentEvent::Step { target, .. } if target == "editor\\a.rs"));
        // Thinking, then text: two pieces, each scrubbed whole.
        assert!(s
            .push(AgentEvent::Thinking {
                text: "in C:/Users/alex-PLANTED7f3a/co".into()
            })
            .iter()
            .all(|e| matches!(e, AgentEvent::Thinking { .. })));
        let out = s.push(AgentEvent::Text {
            delta: "de/editor".into(),
            phase: None,
        });
        assert_eq!(
            out,
            vec![
                AgentEvent::Thinking {
                    text: "~/co".into()
                },
                AgentEvent::Text {
                    delta: "de/editor".into(),
                    phase: None
                }
            ]
        );
        // The end of the run lets the last held piece go, scrubbed.
        assert_eq!(
            s.push(AgentEvent::Text {
                delta: " and C:\\Users\\alex-PLANTED7f3a".into(),
                phase: None
            }),
            vec![AgentEvent::Text {
                delta: " and ".into(),
                phase: None
            }]
        );
        assert_eq!(
            s.finish(),
            vec![AgentEvent::Text {
                delta: "~".into(),
                phase: None
            }]
        );
        assert!(s.finish().is_empty());
    }
}
