//! A chat as the rows a list draws: which blocks show, and which are folded away under "Worked for".

use std::ops::Range;

use nova_model::{Block, Status};

/// One row. `at` is the index of its block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub at: usize,
    pub kind: Kind,
    /// Folded: it is on its way out and takes no room.
    pub shut: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Block,
    /// The line a turn's work folds under. `at` is where the turn ended.
    Fold {
        open: bool,
    },
}

impl Row {
    /// Stays the same while the row does.
    pub fn key(self) -> u64 {
        (self.at as u64) << 1 | u64::from(matches!(self.kind, Kind::Fold { .. }))
    }
}

/// The rows of a chat. `open` tells whether a finished turn is unfolded, `moving` whether it was just folded or
/// unfolded: its work is still drawn then, so it can be seen to go.
pub fn rows(blocks: &[Block], open: impl Fn(usize) -> bool, moving: impl Fn(usize) -> bool) -> Vec<Row> {
    let mut rows = Vec::with_capacity(blocks.len());
    let mut from = 0;
    while from < blocks.len() {
        let turn = turn_from(blocks, from);
        let block = |at| Row { at, kind: Kind::Block, shut: false };
        let first = turn.start + usize::from(matches!(blocks[turn.start], Block::You { .. }));
        rows.extend((turn.start..first).map(block));
        let end = (first..turn.end).find(|&i| matches!(blocks[i], Block::Ended { .. }));
        let work = end.map_or(first..first, |end| worked(blocks, first..end));
        if let Some(end) = end {
            let open = open(end);
            if !work.is_empty() || !ended_well(&blocks[end]) {
                rows.push(Row { at: end, kind: Kind::Fold { open }, shut: false });
            }
            if open || moving(end) {
                rows.extend(work.clone().map(|at| Row { shut: !open, ..block(at) }));
            }
            // What went wrong is never folded away.
            else {
                rows.extend(work.clone().filter(|&i| matches!(blocks[i], Block::Problem { .. })).map(block));
            }
        }
        rows.extend((work.end..turn.end).filter(|&i| Some(i) != end).map(block));
        from = turn.end;
    }
    rows
}

/// From one message of the person to the next.
fn turn_from(blocks: &[Block], from: usize) -> Range<usize> {
    let next = (from + 1..blocks.len()).find(|&i| matches!(blocks[i], Block::You { .. }));
    from..next.unwrap_or(blocks.len())
}

/// Everything up to the last piece of work; the answer comes after it.
fn worked(blocks: &[Block], turn: Range<usize>) -> Range<usize> {
    let last = turn.clone().rev().find(|&i| matches!(blocks[i], Block::Work { .. }));
    turn.start..last.map_or(turn.start, |i| i + 1)
}

fn ended_well(block: &Block) -> bool {
    matches!(block, Block::Ended { status: Status::Done | Status::Idle, .. })
}

/// The words on the line a turn folds under.
pub fn fold_title(took_ms: u64, status: Status) -> String {
    let word = match status {
        Status::Stopped => "Stopped after",
        Status::Failed => "Failed after",
        _ => "Worked for",
    };
    format!("{word} {}", clock(took_ms / 1000))
}

pub fn clock(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!("{}h {}m", seconds / 3600, seconds / 60 % 60),
    }
}

/// A running clock: "0:31".
pub fn minutes(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A number of tokens, short.
pub fn tokens(count: u64) -> String {
    match count {
        ..1000 => count.to_string(),
        1000..100_000 => format!("{:.1}k", count as f64 / 1000.0).replace(".0k", "k"),
        100_000..1_000_000 => format!("{}k", count / 1000),
        _ => format!("{:.1}M", count as f64 / 1e6).replace(".0M", "M"),
    }
}

pub fn ago(ms: i64) -> String {
    match ms / 60_000 {
        ..1 => "Just now".into(),
        m @ 1..60 => format!("{m}m ago"),
        m @ 60..1440 => format!("{}h ago", m / 60),
        m => format!("{}d ago", m / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn you() -> Block {
        Block::You { text: "Fix it".into(), queued: false }
    }
    fn work() -> Block {
        Block::Work { title: "Read".into(), text: String::new(), calls: vec![], done: true }
    }
    fn say() -> Block {
        Block::Say { text: "Done".into(), done: true }
    }
    fn ended(status: Status) -> Block {
        Block::Ended { took_ms: 48_000, status }
    }
    fn shown(blocks: &[Block], open: bool, moving: bool) -> Vec<(usize, bool, bool)> {
        rows(blocks, |_| open, |_| moving).iter().map(|r| (r.at, r.kind != Kind::Block, r.shut)).collect()
    }

    #[test]
    fn a_running_turn_shows_everything_in_order() {
        assert_eq!(
            shown(&[you(), work(), work()], false, false),
            [(0, false, false), (1, false, false), (2, false, false)]
        );
    }

    #[test]
    fn a_finished_turn_folds_its_work_above_the_answer() {
        let blocks = [you(), work(), say(), work(), say(), ended(Status::Done), you()];
        assert_eq!(
            shown(&blocks, false, false),
            [(0, false, false), (5, true, false), (4, false, false), (6, false, false)]
        );
        assert_eq!(
            shown(&blocks, true, false)[1..5],
            [(5, true, false), (1, false, false), (2, false, false), (3, false, false)]
        );
    }

    #[test]
    fn work_that_folds_right_now_is_still_drawn_as_shut() {
        let blocks = [you(), work(), say(), ended(Status::Done)];
        assert_eq!(shown(&blocks, false, true)[1..3], [(3, true, false), (1, false, true)]);
    }

    #[test]
    fn a_problem_is_never_folded_away() {
        let blocks = [you(), work(), Block::Problem { text: "No network".into() }, work(), ended(Status::Failed)];
        assert_eq!(shown(&blocks, false, false), [(0, false, false), (4, true, false), (2, false, false)]);
    }

    #[test]
    fn a_plain_answer_has_nothing_to_fold_but_a_stopped_one_says_so() {
        assert_eq!(shown(&[you(), say(), ended(Status::Done)], false, false).len(), 2);
        assert_eq!(shown(&[you(), say(), ended(Status::Stopped)], false, false).len(), 3);
    }

    #[test]
    fn keys_tell_a_fold_from_the_block_it_stands_for() {
        let fold = Row { at: 3, kind: Kind::Fold { open: true }, shut: false };
        assert_ne!(fold.key(), Row { kind: Kind::Block, ..fold }.key());
        assert_eq!(fold.key(), Row { kind: Kind::Fold { open: false }, ..fold }.key());
    }

    #[test]
    fn times_read_like_a_person_says_them() {
        assert_eq!([clock(48), clock(125), clock(7300)], ["48s", "2m 5s", "2h 1m"]);
        assert_eq!(
            [ago(5_000), ago(120_000), ago(7_200_000), ago(90_000_000)],
            ["Just now", "2m ago", "2h ago", "1d ago"]
        );
        assert_eq!([minutes(5), minutes(125)], ["0:05", "2:05"]);
        assert_eq!([tokens(900), tokens(41_200), tokens(200_000), tokens(1_000_000)], ["900", "41.2k", "200k", "1M"]);
        assert_eq!(fold_title(48_000, Status::Stopped), "Stopped after 48s");
    }
}
