//! Meeting transcripts in WebVTT, the file Zoom (cloud and local recordings), Microsoft Teams and Google Meet save. One
//! document per file; consecutive cues of one speaker merge into one turn, written `[HH:MM:SS] Speaker: words`, so a turn
//! is a line a question can find and a chunk keeps the speaker's name with the words.
use super::{days_from_civil, mtime_ms, rel, walk, FILE_MAX};
use crate::corpus::{Adapter, Document, Pull};
use std::path::PathBuf;

pub struct Transcripts {
    pub root: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub start_ms: i64,
    pub speaker: String,
    pub text: String,
}

/// `HH:MM:SS.mmm` or `MM:SS.mmm` in milliseconds.
fn stamp(s: &str) -> Option<i64> {
    let s = s.trim().replace(',', ".");
    let (hms, ms) = s.split_once('.').unwrap_or((&s, "0"));
    let parts: Vec<i64> = hms
        .split(':')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let secs = match parts.as_slice() {
        [h, m, s] => h * 3600 + m * 60 + s,
        [m, s] => m * 60 + s,
        _ => return None,
    };
    let ms: i64 = format!("{ms:0<3}")[..3].parse().ok()?;
    Some(secs * 1000 + ms)
}

/// Strip cue markup (`<c>`, `<i>`, `<00:00:01.000>`), keeping a leading `<v Name>` as the speaker.
fn unmark(line: &str) -> (Option<String>, String) {
    let mut speaker = None;
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('>') else {
            out.push_str(&rest[i..]);
            rest = "";
            break;
        };
        let tag = &rest[i + 1..i + j];
        if let Some(v) = tag.strip_prefix("v ").or_else(|| tag.strip_prefix("v.")) {
            if speaker.is_none() {
                let name = v
                    .split_once(' ')
                    .filter(|_| tag.starts_with("v."))
                    .map_or(v, |(_, n)| n);
                speaker = Some(name.trim().to_string());
            }
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    (speaker, out.trim().to_string())
}

/// `Name: words` where `Name` is a short run with no sentence punctuation (Zoom writes cues this way).
fn named(line: &str) -> Option<(String, String)> {
    let (name, words) = line.split_once(": ")?;
    let ok = !name.is_empty()
        && name.len() <= 48
        && name.chars().next().is_some_and(|c| c.is_alphabetic())
        && !name.contains(['.', '?', '!', ',', ';', '(', ')'])
        && name.split_whitespace().count() <= 5;
    ok.then(|| (name.trim().to_string(), words.trim().to_string()))
}

pub fn parse(text: &str) -> Vec<Turn> {
    let mut turns: Vec<Turn> = vec![];
    let mut start = 0i64;
    let mut in_cue = false;
    let mut skipping_note = false;
    for raw in text.lines() {
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            in_cue = false;
            skipping_note = false;
            continue;
        }
        if skipping_note
            || line.starts_with("WEBVTT")
            || line.starts_with("STYLE")
            || line.starts_with("REGION")
        {
            continue;
        }
        if line.starts_with("NOTE") {
            skipping_note = true;
            continue;
        }
        if let Some((a, _)) = line.split_once("-->") {
            if let Some(ms) = stamp(a) {
                start = ms;
                in_cue = true;
            }
            continue;
        }
        if !in_cue {
            continue; // a cue id line (a number or a name) before its timing
        }
        let (tagged, plain) = unmark(line);
        if plain.is_empty() {
            continue;
        }
        let (speaker, words) = match tagged {
            Some(s) => (s, plain),
            None => named(&plain).unwrap_or((String::new(), plain)),
        };
        match turns.last_mut() {
            Some(t) if t.speaker == speaker && !speaker.is_empty() => {
                t.text.push(' ');
                t.text.push_str(&words);
            }
            Some(t) if speaker.is_empty() && !t.text.is_empty() && start == t.start_ms => {
                t.text.push(' ');
                t.text.push_str(&words);
            }
            _ => turns.push(Turn {
                start_ms: start,
                speaker,
                text: words,
            }),
        }
    }
    turns
}

fn clock(ms: i64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}

/// Meeting start from a Zoom file name (`GMT20261115-160000_...`), else none.
fn zoom_start(name: &str) -> Option<i64> {
    let i = name.find("GMT")? + 3;
    let d = name.get(i..i + 8)?;
    let t = name.get(i + 9..i + 15)?;
    let n = |s: &str| s.parse::<i64>().ok();
    let days = days_from_civil(n(&d[0..4])?, n(&d[4..6])?, n(&d[6..8])?);
    Some((days * 86_400 + n(&t[0..2])? * 3600 + n(&t[2..4])? * 60 + n(&t[4..6])?) * 1000)
}

impl Adapter for Transcripts {
    fn kind(&self) -> &'static str {
        "transcripts"
    }

    fn pull(&self, _cursor: &str) -> Result<Pull, String> {
        let files = walk(&self.root, &|n| n.ends_with(".vtt"))?;
        let mut docs = vec![];
        for p in files {
            let Ok(meta) = std::fs::metadata(&p) else {
                continue;
            };
            if meta.len() > FILE_MAX {
                continue;
            }
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            let turns = parse(&String::from_utf8_lossy(&bytes));
            if turns.is_empty() {
                continue;
            }
            let mut speakers: Vec<&str> = vec![];
            for t in &turns {
                if !t.speaker.is_empty() && !speakers.contains(&t.speaker.as_str()) {
                    speakers.push(&t.speaker);
                }
            }
            let text = turns
                .iter()
                .map(|t| {
                    if t.speaker.is_empty() {
                        format!("[{}] {}", clock(t.start_ms), t.text)
                    } else {
                        format!("[{}] {}: {}", clock(t.start_ms), t.speaker, t.text)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let title = stem.trim_end_matches(".transcript").replace('_', " ");
            docs.push(Document {
                ext_id: rel(&self.root, &p),
                title,
                author: speakers.join(", "),
                ts: zoom_start(&stem).unwrap_or_else(|| mtime_ms(&p)),
                url: String::new(),
                acl: String::new(),
                text,
            });
        }
        Ok(Pull {
            docs,
            cursor: String::new(),
            more: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::adapters::temp;
    use crate::corpus::{CorpusStore, Reader};

    const ZOOM: &str = "WEBVTT\n\n1\n00:00:01.000 --> 00:00:04.000\nAnn Lee: Let's start with pricing.\n\n2\n00:00:04.500 --> 00:00:07.000\nAnn Lee: We keep the Pro tier.\n\n3\n00:00:08.000 --> 00:00:10.000\nBob Ray: Agreed, ship it Friday.\n";
    const TEAMS: &str = "WEBVTT\n\nNOTE made by teams\nignore me\n\nabc-123/1-0\n00:00:02.000 --> 00:00:05.000\n<v Carla Gomez>The <c>budget</c> is approved.</v>\n";

    #[test]
    fn zoom_cues_merge_by_speaker() {
        let t = parse(ZOOM);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].speaker, "Ann Lee");
        assert_eq!(t[0].text, "Let's start with pricing. We keep the Pro tier.");
        assert_eq!((t[1].speaker.as_str(), t[1].start_ms), ("Bob Ray", 8000));
    }

    #[test]
    fn teams_voice_tags_and_notes() {
        let t = parse(TEAMS);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].speaker, "Carla Gomez");
        assert_eq!(t[0].text, "The budget is approved.");
    }

    #[test]
    fn a_sentence_with_a_colon_is_not_a_speaker() {
        let t = parse(
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nNote that the plan, as agreed: ship.\n",
        );
        assert_eq!(t[0].speaker, "");
    }

    #[test]
    fn zoom_file_names_give_the_meeting_start() {
        assert_eq!(
            zoom_start("GMT20261115-160000_Recording"),
            Some(1_794_758_400_000)
        );
        assert_eq!(zoom_start("standup"), None);
    }

    #[test]
    fn a_transcript_folder_is_found_by_what_was_said_and_who_said_it() {
        let d = temp("vtt");
        std::fs::write(
            d.join("GMT20261115-160000_Q3_planning.transcript.vtt"),
            ZOOM,
        )
        .unwrap();
        std::fs::write(d.join("teams.vtt"), TEAMS).unwrap();
        let mut s = CorpusStore::memory().unwrap();
        let r = s
            .sync(&Transcripts { root: d }, "meetings", "", "", 1)
            .unwrap();
        assert_eq!(r.new, 2);
        let f = s
            .search("when do we ship", &Reader::default(), None, 600)
            .unwrap();
        assert_eq!(f.hits.len(), 1, "{f:?}");
        assert_eq!(f.hits[0].title, "GMT20261115-160000 Q3 planning");
        assert_eq!(f.hits[0].author, "Ann Lee, Bob Ray");
        assert!(f.hits[0].text.contains("Bob Ray: Agreed, ship it Friday."));
    }
}
