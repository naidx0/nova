//! One reading contract over the memory stores: a seat (who asks, and where) and a query go in; the entries given, and
//! the ones weighed and left out, each with why, come out. [`ChatRecall`] reads the chat turn's notes (`recall.rs`),
//! [`LayeredRecall`] the layered store (`memlayers.rs`); each reads exactly as its store does, so the recall eval and
//! the scope-leak tests can measure both through this trait before any caller moves from one to the other.
use crate::context::estimate_tokens;
use crate::memlayers::{Origin, Place, Who};
use crate::recall::note_line;
use crate::store::{MemoryTags, Store};
use serde::Serialize;

/// Who is asking and where they sit: a workspace, a project folder in it and a chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Seat {
    pub who: Who,
    pub place: Place,
}

/// Why an entry was given: it is pinned, the query's words ranked it in, a rare word links it to two that they ranked
/// in (ticket 574), or it is one of the newest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    Pinned,
    Matched,
    Linked,
    Recent,
}

/// One entry given to the seat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pick {
    pub id: i64,
    /// The name the store gives the entry: a note's key, or a layered entry's `layer/place`.
    pub key: String,
    /// The text as the seat reads it.
    pub text: String,
    pub why: Why,
    /// The store's own words for why (a layered pick names its layer and the words it matched).
    pub detail: String,
    /// Place among the unpinned entries the query's words ranked in, given or not; `None` when the words did not.
    pub rank: Option<usize>,
    /// What a "From your brain" card draws for it (a layered entry; a chat note has none).
    pub card: Option<Card>,
}

/// A card drawn from a pick of the turn's recall, never from the reply's prose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Card {
    /// The number the turn's block gave the note, as a reply cites it ("[2]"); 0 outside a block.
    pub n: usize,
    pub uid: String,
    pub text: String,
    pub kind: String,
    pub topic: String,
    pub origin: Origin,
    /// When it was written, in milliseconds.
    pub at: i64,
}

impl Card {
    fn of(e: &crate::memlayers::MemEntry) -> Card {
        Card {
            n: 0,
            uid: e.uid.clone(),
            text: e.text.clone(),
            kind: e.kind.clone(),
            topic: e.topic.clone(),
            origin: e.origin.clone(),
            at: e.created_at,
        }
    }
}

/// One entry the reader weighed and did not give, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skip {
    pub stale: bool,
    pub id: i64,
    pub reason: String,
    pub rank: Option<usize>,
}

/// What one read gave and left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Recalled {
    /// In the order the reader ranked them.
    pub picks: Vec<Pick>,
    pub skips: Vec<Skip>,
    /// The bytes the read spent of its budget, the store's own framing included; never more than it was given.
    pub spent: usize,
}

pub trait MemoryReader {
    /// The store's name in a report.
    fn name(&self) -> &'static str;
    /// What `seat` is given for `query` within `bytes` of text. A seat the store does not serve is refused, not
    /// answered empty.
    fn read(&self, seat: &Seat, query: &str, bytes: usize) -> Result<Recalled, String>;
}

/// The chat turn's notes, as [`Store::recall_turn_for`] gives them: the seat's project and chat notes and the person's
/// global ones, within the byte budget.
pub struct ChatRecall<'a>(pub &'a Store);

impl MemoryReader for ChatRecall<'_> {
    fn name(&self) -> &'static str {
        "chat turn"
    }

    fn read(&self, seat: &Seat, query: &str, bytes: usize) -> Result<Recalled, String> {
        // These notes are the person's; a teammate or bot reads its own memory and grants in the layered store.
        if !matches!(seat.who, Who::Person(_)) {
            return Err(format!(
                "the chat turn's notes are not read by a {}",
                seat.who.kind()
            ));
        }
        let reader = MemoryTags {
            project: seat.place.project.clone(),
            chat: seat.place.chat,
            thread: None,
        };
        // `memory_bytes` gives a turn an eighth of its context budget in bytes (half its tokens).
        let turn = self
            .0
            .recall_turn_for(query, bytes.saturating_mul(2), &reader)
            .map_err(|e| e.to_string())?;
        let mut out = Recalled {
            spent: turn.block(None).0.len(),
            ..Recalled::default()
        };
        let mut ranked = 0;
        for (m, why, sent) in turn.weighed() {
            let rank = matches!(*why, "match" | "linked").then(|| {
                ranked += 1;
                ranked - 1
            });
            if *sent {
                out.picks.push(Pick {
                    id: m.id,
                    key: m.key.clone(),
                    text: note_line(m),
                    why: match *why {
                        "pinned" => Why::Pinned,
                        "match" => Why::Matched,
                        "linked" => Why::Linked,
                        _ => Why::Recent,
                    },
                    detail: why.to_string(),
                    rank,
                    card: None,
                });
            } else {
                out.skips.push(Skip {
                    stale: false,
                    id: m.id,
                    reason: "over budget".into(),
                    rank,
                });
            }
        }
        Ok(out)
    }
}

/// The layered store, as [`Store::mem_recall`] gives it: what the seat's layers and grants let it see, within the
/// budget in estimated tokens (4 bytes each).
pub struct LayeredRecall<'a>(pub &'a Store);

impl MemoryReader for LayeredRecall<'_> {
    fn name(&self) -> &'static str {
        "layered"
    }

    fn read(&self, seat: &Seat, query: &str, bytes: usize) -> Result<Recalled, String> {
        let r = self
            .0
            .mem_recall(&seat.who, &seat.place, query, bytes / 4)?;
        // The rank is the recall's own order over the unpinned entries the words ranked in, given or left out.
        // Linked entries rank after the matched ones (ticket 574).
        let order: Vec<i64> = r.matched.iter().chain(&r.linked).copied().collect();
        let rank = |id: i64| order.iter().position(|m| *m == id);
        let mut out = Recalled {
            // The recall's own cost: estimated tokens plus 4 a pick, in bytes.
            spent: r
                .picked
                .iter()
                .map(|p| (estimate_tokens(&p.entry.text) + 4) * 4)
                .sum(),
            ..Recalled::default()
        };
        for p in r.picked {
            let e = p.entry;
            let why = if e.pinned {
                Why::Pinned
            } else if r.matched.contains(&e.id) {
                Why::Matched
            } else if rank(e.id).is_some() {
                Why::Linked
            } else {
                Why::Recent
            };
            out.picks.push(Pick {
                id: e.id,
                key: format!("{}/{}", e.layer.as_str(), e.key),
                rank: rank(e.id),
                card: Some(Card::of(&e)),
                text: if p.why.contains("unverified") {
                    format!("[unverified] {}", e.text)
                } else {
                    e.text
                },
                why,
                detail: p.why,
            });
        }
        out.skips = r
            .skipped
            .into_iter()
            .map(|s| Skip {
                stale: matches!(s.reason.as_str(), "needs_recheck" | "stale"),
                id: s.id,
                rank: rank(s.id),
                reason: s.reason,
            })
            .collect();
        Ok(out)
    }
}

/// A turn's memory from the layered store: the block the agent is given and the cards its numbers draw.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Brain {
    pub block: String,
    pub cards: Vec<Card>,
}

/// The `<memory>` block `seat`'s turn of `prompt` is given through [`LayeredRecall`] within
/// [`crate::recall::MEMORY_MAX_BYTES`]: each note on one numbered line, `[n] text (origin, date)`, pinned first and then
/// oldest to newest, so an unchanged store gives the same bytes and the cache holds; and the card each number draws.
pub fn brain_for_turn(store: &Store, seat: &Seat, prompt: &str) -> Result<Brain, String> {
    const MAX: usize = crate::recall::MEMORY_MAX_BYTES;
    let r = LayeredRecall(store).read(seat, prompt, MAX)?;
    let header = format!(
        "<memory>\n{} Cite a note you use by its number, as [1].\n{}\n",
        crate::recall::NOTES_HEADER,
        crate::recall::SEARCH_HINT
    );
    let mut used = header.len() + "</memory>\n".len();
    let mut kept: Vec<(bool, i64, i64, String, Card)> = vec![];
    for p in r.picks {
        let Some(card) = p.card else { continue };
        let date = jiff::Timestamp::from_millisecond(card.at)
            .map(|t| t.strftime("%Y-%m-%d").to_string())
            .unwrap_or_default();
        let from = [card.origin.label.as_str(), date.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let line = crate::recall::cut(
            &format!("{} ({from})", p.text).replace('<', "&lt;"),
            crate::recall::NOTE_LINE_MAX,
        );
        // "[n] " and the newline, for up to 999 notes.
        if used + line.len() + 7 <= MAX {
            used += line.len() + 7;
            kept.push((p.why != Why::Pinned, card.at, p.id, line, card));
        }
    }
    crate::sort::by_key(&mut kept, |k| (k.0, k.1, k.2));
    let mut out = Brain::default();
    if kept.is_empty() {
        return Ok(out);
    }
    out.block = header;
    for (i, (_, _, _, line, mut card)) in kept.into_iter().enumerate() {
        card.n = i + 1;
        out.block.push_str(&format!("[{}] {line}\n", card.n));
        out.cards.push(card);
    }
    out.block.push_str("</memory>\n");
    Ok(out)
}

/// The cards a reply draws: each `[n]` it cites that the turn's block gave, once, in the order cited. A number the block
/// did not give draws nothing, whatever the reply says.
pub fn cited(reply: &str, cards: &[Card]) -> Vec<Card> {
    let mut out: Vec<Card> = vec![];
    for part in reply.split('[').skip(1) {
        let Some(n) = part
            .split(']')
            .next()
            .and_then(|d| d.trim().parse::<usize>().ok())
        else {
            continue;
        };
        if let Some(c) = cards
            .iter()
            .find(|c| c.n == n && !out.iter().any(|o| o.n == n))
        {
            out.push(c.clone());
        }
    }
    out
}

impl Store {
    /// Keep the cards a turn of `thread_id` was given (its trace), so a reply's citations draw them after a restart;
    /// the last 20 turns stay. Returns the turn's time.
    pub fn brain_record(&self, thread_id: i64, cards: &[Card]) -> Result<i64, String> {
        let at = crate::store::now();
        let e = |e: rusqlite::Error| e.to_string();
        for c in cards {
            self.conn
                .execute(
                    "INSERT OR REPLACE INTO mem_recalls(thread_id,turn_at,n,uid,why) VALUES(?1,?2,?3,?4,'')",
                    rusqlite::params![thread_id, at, c.n as i64, c.uid],
                )
                .map_err(e)?;
        }
        self.conn
            .execute(
                "DELETE FROM mem_recalls WHERE thread_id=?1 AND turn_at NOT IN
                 (SELECT DISTINCT turn_at FROM mem_recalls WHERE thread_id=?1 ORDER BY turn_at DESC LIMIT 20)",
                [thread_id],
            )
            .map_err(e)?;
        Ok(at)
    }

    /// The cards `reply` draws from the trace [`Store::brain_record`] kept for that turn ([`cited`]), each as the note
    /// reads now; a forgotten note draws none.
    pub fn brain_cards(
        &self,
        thread_id: i64,
        turn_at: i64,
        reply: &str,
    ) -> Result<Vec<Card>, String> {
        let e = |e: rusqlite::Error| e.to_string();
        let trace: Vec<(i64, String)> = self
            .conn
            .prepare("SELECT n, uid FROM mem_recalls WHERE thread_id=?1 AND turn_at=?2 ORDER BY n")
            .map_err(e)?
            .query_map(rusqlite::params![thread_id, turn_at], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(e)?
            .collect::<rusqlite::Result<_>>()
            .map_err(e)?;
        let mut cards = vec![];
        for (n, uid) in trace {
            if let Some(m) = self.mem_by_uid(&uid)?.filter(|m| m.deleted_at.is_none()) {
                cards.push(Card {
                    n: n as usize,
                    ..Card::of(&m)
                });
            }
        }
        Ok(cited(reply, &cards))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memlayers::{Layer, MemOpts};

    fn person() -> Who {
        Who::Person("ann".into())
    }

    #[test]
    fn the_chat_reader_gives_a_project_s_notes_with_why_and_refuses_a_bot() {
        let s = Store::memory_db().unwrap();
        s.remember_in_project(
            "workspace",
            "deploy",
            "deploy with vercel",
            "you",
            Some("C:/p"),
        )
        .unwrap();
        s.remember_in_project(
            "workspace",
            "other",
            "deploy elsewhere",
            "you",
            Some("C:/q"),
        )
        .unwrap();
        let seat = Seat {
            who: person(),
            place: Place {
                project: Some("C:/p".into()),
                ..Place::default()
            },
        };
        let r = ChatRecall(&s).read(&seat, "vercel deploy", 4096).unwrap();
        assert_eq!(r.picks.len(), 1, "{r:?}");
        assert_eq!(
            (r.picks[0].key.as_str(), r.picks[0].why, r.picks[0].rank),
            ("deploy", Why::Matched, Some(0))
        );
        let bot = Seat {
            who: Who::Bot("helper".into()),
            ..seat
        };
        assert!(ChatRecall(&s).read(&bot, "vercel", 4096).is_err());
    }

    #[test]
    fn the_layered_reader_gives_what_mem_recall_gives_and_ranks_a_match_left_out_by_budget() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Acme", "ann").unwrap().id;
        let at = Place::workspace(&ws);
        let put = |t: &str| {
            s.mem_remember(&person(), &at, Layer::Workspace, t, &MemOpts::default())
                .unwrap()
                .id
        };
        let short = put("vercel deploy");
        let long = put(&format!("vercel deploy {}", "word ".repeat(40)));
        let seat = Seat {
            who: person(),
            place: at.clone(),
        };
        // 40 bytes: room for the short entry only.
        let r = LayeredRecall(&s).read(&seat, "vercel deploy", 40).unwrap();
        let direct = s.mem_recall(&person(), &at, "vercel deploy", 10).unwrap();
        assert_eq!(
            r.picks.iter().map(|p| p.id).collect::<Vec<_>>(),
            direct.picked.iter().map(|p| p.entry.id).collect::<Vec<_>>()
        );
        assert_eq!(r.picks[0].id, short);
        // Changed contract (MEMORY-SYNC S1): the layered store ranks by bm25 as the chat notes do. Both matched two words;
        // bm25 weighs the longer entry's words less and it falls outside the tie band, so the shorter ranks first (the
        // newer ranked first when ties went by the number of words). The longer is still ranked, and left out.
        assert_eq!(r.picks[0].rank, Some(0));
        let skip = r.skips.iter().find(|x| x.id == long).unwrap();
        assert_eq!((skip.reason.as_str(), skip.rank), ("over budget", Some(1)));
    }

    /// MEMORY-SYNC S2: a turn reads the layered store through this reader; its block numbers each note, every card
    /// carries where and when the note came from, and a reply draws only the cards the block gave.
    #[test]
    fn a_turn_s_block_numbers_its_notes_and_a_reply_draws_only_the_cards_it_was_given() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Acme", "ann").unwrap().id;
        let at = Place::workspace(&ws);
        // One topic each: a second note on a topic would replace the first (update on write, S3).
        let from = |label: &str, r: &str, topic: &str| MemOpts {
            topic: topic.into(),
            kind: "decision".into(),
            origin: Origin {
                anchor: None,
                kind: "channel".into(),
                reference: r.into(),
                label: label.into(),
            },
            ..MemOpts::default()
        };
        let free = s
            .mem_remember(
                &person(),
                &at,
                Layer::Workspace,
                "Keep a free tier, cap it at 3 seats",
                &from("# nova-pricing", "m1", "Free tier"),
            )
            .unwrap();
        let annual = s
            .mem_remember(
                &person(),
                &at,
                Layer::Workspace,
                "Annual plans get two months free",
                &from("Pricing v2 doc", "d7", "Annual pricing"),
            )
            .unwrap();
        s.mem_remember(
            &person(),
            &at,
            Layer::Workspace,
            "Lunch is at noon",
            &MemOpts::default(),
        )
        .unwrap();
        let seat = Seat {
            who: person(),
            place: at.clone(),
        };
        let b = brain_for_turn(&s, &seat, "what did we decide on pricing").unwrap();
        assert!(
            b.block.starts_with("<memory>\n") && b.block.ends_with("</memory>\n"),
            "{}",
            b.block
        );
        assert!(
            b.block
                .contains("Cite a note you use by its number, as [1]."),
            "{}",
            b.block
        );
        // The block holds the closest few, and says when to search for the rest.
        assert!(b.block.contains(crate::recall::SEARCH_HINT), "{}", b.block);
        // A count or a list: write the candidates out, then one more search in other words (+11 dev, +12 held out).
        assert!(
            b.block.contains("list each candidate with its date")
                && b.block.contains("search once more with different words"),
            "{}",
            b.block
        );
        // Advice: look up what the person said about the topic first (preference questions 20 to 28 of 30), and do not
        // fall back to "the notes do not cover it": without that clause the rule lost 28 to 19 of 30.
        assert!(
            b.block.contains(
                "asks for advice, suggestions or recommendations, search for what the person has said"
            ) && b
                .block
                .contains("do not reply that the notes do not cover it"),
            "{}",
            b.block
        );
        // Oldest to newest, numbered in that order; each line names where the note came from and its date.
        let day = jiff::Timestamp::from_millisecond(free.created_at)
            .unwrap()
            .strftime("%Y-%m-%d")
            .to_string();
        assert!(
            b.block.contains(&format!(
                "[1] Keep a free tier, cap it at 3 seats (# nova-pricing, {day})\n"
            )),
            "{}",
            b.block
        );
        assert!(
            b.block
                .contains("[2] Annual plans get two months free (Pricing v2 doc, "),
            "{}",
            b.block
        );
        // Every card carries origin kind, ref and date.
        assert!(b.cards.len() >= 2);
        for c in &b.cards {
            assert!(c.at > 0 && !c.uid.is_empty(), "{c:?}");
        }
        let card = |n: usize| b.cards.iter().find(|c| c.n == n).unwrap();
        assert_eq!(
            (
                card(1).uid.as_str(),
                card(1).origin.kind.as_str(),
                card(1).origin.reference.as_str(),
                card(1).kind.as_str()
            ),
            (free.uid.as_str(), "channel", "m1", "decision")
        );
        assert_eq!(card(2).uid, annual.uid);
        // An unchanged store gives the same bytes (a recall counts uses, which the block does not show).
        assert_eq!(
            brain_for_turn(&s, &seat, "what did we decide on pricing").unwrap(),
            b
        );
        // A reply draws the cards it cites that the block gave, once each, in its order; [9] was never given.
        let reply = "Two decisions so far [2], and the free tier [1]. Also [9] and [2] again.";
        let drawn: Vec<usize> = cited(reply, &b.cards).iter().map(|c| c.n).collect();
        assert_eq!(drawn, [2, 1]);
        assert!(cited("Nothing cited, or [x] or [].", &b.cards).is_empty());
        // Kept with the turn, the trace draws the same cards later; a forgotten note draws none.
        let thread = s.create_thread("nova-pricing", "claude", None).unwrap();
        let turn = s.brain_record(thread, &b.cards).unwrap();
        assert_eq!(
            s.brain_cards(thread, turn, reply).unwrap(),
            cited(reply, &b.cards)
        );
        s.mem_forget(&person(), &at, annual.id).unwrap();
        let after: Vec<usize> = s
            .brain_cards(thread, turn, reply)
            .unwrap()
            .iter()
            .map(|c| c.n)
            .collect();
        assert_eq!(after, [1]);
    }
}
