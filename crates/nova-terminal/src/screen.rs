//! The screen and its history, and what of them a window does not have yet.

use crate::{
    history::History,
    redraw::{BEGINS, COUNTS, Drawing, ENDS, Redraw, place},
    row,
    scan::{ABOVE, Part, Scan},
};
use alacritty_terminal::{
    Term,
    event::{Event, EventListener, WindowSize},
    grid::Dimensions,
    index::Line as At,
    term::{Config, TermDamage, TermMode, cell::Flags, test::TermSize},
    vte::ansi::{CursorShape, NamedColor, Processor, Rgb},
};
use nova_model::{
    RunId,
    terminal::{Cells, Cursor, Frame, Ink, Line, Modes, Mouse, Shape, Size, Spot},
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
    time::Instant,
};

/// The most output that the emulator gets before the rows that left the screen are taken out of it, and how many it can
/// keep until then. So a flood of empty lines never needs more than a few megabytes in there.
const PIECE: usize = 4 << 10;
const SCROLL: usize = 5_000;
/// How many rows go into a file, with those on the screen.
const KEEP: usize = 2_000;
const TITLE: usize = 200;
/// The most that is copied at once, in bytes. It has to fit into one message.
const COPY: usize = 4 << 20;
/// Of the window, to a program that asks: words, background, cursor.
const USUAL: [(u8, u8, u8); 3] = [(0xfa, 0xfa, 0xfa), (0x0c, 0x0c, 0x0c), (0xfa, 0xfa, 0xfa)];

#[derive(Clone, Default)]
struct Ear(Arc<Mutex<Vec<Event>>>);

impl EventListener for Ear {
    fn send_event(&self, event: Event) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(event);
    }
}

/// What a window has.
#[derive(Default)]
pub struct Seen {
    /// How many frames it was given.
    pub n: u64,
    rev: u64,
    era: u64,
    top: u64,
    /// The last frame, without its rows.
    last: Option<Frame>,
}

struct Shown {
    line: Line,
    /// When it became what it is.
    rev: u64,
    /// It is history, so it stays as it is.
    old: bool,
}

pub struct Screen {
    term: Term<Ear>,
    // The parser reserves 2 MiB. A shell still starting has no output to parse.
    parser: Option<Processor>,
    scan: Scan,
    ear: Ear,
    history: History,
    size: Size,
    redraw: Redraw,
    era: u64,
    rev: u64,
    /// The rows of the screen, and before them as many that just left it.
    shown: VecDeque<Shown>,
    /// The first row on the screen when `shown` was made.
    top: u64,
    changed: bool,
    pub run: RunId,
    title: String,
    folder: Option<String>,
    runs: Option<String>,
    pub ended: Option<String>,
    bells: u64,
    /// What the output asked for, to be typed for the program.
    pub answers: String,
    /// What it wants in the clipboard. Only the last counts.
    pub copy: Option<String>,
}

fn term(size: Size, ear: &Ear) -> Term<Ear> {
    let config = Config { scrolling_history: SCROLL, kitty_keyboard: true, ..Config::default() };
    Term::new(config, &TermSize::new(size.cols.into(), size.rows.into()), ear.clone())
}

/// The emulator needs two columns, and nobody has a window with more than this.
pub fn sane(size: Size) -> Size {
    Size { cols: size.cols.clamp(2, 1000), rows: size.rows.clamp(1, 500) }
}

impl Screen {
    /// `era` is one that no window can have heard of before, like the time.
    pub fn new(size: Size, run: RunId, era: u64) -> Self {
        let (size, ear) = (sane(size), Ear::default());
        Self {
            term: term(size, &ear),
            parser: None,
            scan: Scan::default(),
            ear,
            history: History::default(),
            size,
            redraw: Redraw::default(),
            era,
            rev: 1,
            shown: VecDeque::new(),
            top: 0,
            changed: true,
            run,
            title: String::new(),
            folder: None,
            runs: None,
            ended: None,
            bells: 0,
            answers: String::new(),
            copy: None,
        }
    }

    /// The one that it was given last.
    pub fn size(&self) -> Size {
        self.redraw.size.map_or(self.size, |(size, _)| size)
    }

    pub fn era(&self) -> u64 {
        self.era
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn folder(&self) -> Option<&str> {
        self.folder.as_deref()
    }

    /// Where the shell is and what runs in it, as the system says it. True when that is new.
    pub fn stands(&mut self, folder: Option<String>, runs: Option<String>) -> bool {
        let new = folder.is_some() && self.folder != folder || self.runs != runs;
        self.folder = folder.or(self.folder.take());
        self.runs = runs;
        new
    }

    fn advance(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.parser.get_or_insert_default().advance(&mut self.term, bytes);
        }
    }

    /// Takes output of the program.
    pub fn take(&mut self, output: &[u8]) {
        let mut scan = std::mem::take(&mut self.scan);
        for piece in output.chunks(PIECE) {
            scan.each(piece, |part| match part {
                Part::Bytes(bytes) => {
                    self.advance(bytes);
                    self.drain();
                }
                // With the emulator as it was before, every row in it was above the screen.
                Part::Cleared if self.term.mode().contains(TermMode::ALT_SCREEN) => {}
                Part::Cleared => {
                    self.history.clear();
                    self.era += 1;
                }
                Part::Missed(more) => {
                    if more != ABOVE || self.term.grid().cursor.point.line == 1 {
                        self.advance(more);
                    }
                }
                Part::Folder(at) => self.folder = folder(at),
                Part::Home => self.redraws(),
                Part::Shown => self.redrawn(),
            });
        }
        self.scan = scan;
        self.changed = true;
        self.hear();
    }

    /// When a program that draws in one go has had its time, and what it did so far is shown.
    pub fn sync_until(&self) -> Option<Instant> {
        let sync = self.parser.as_ref().and_then(|p| p.sync_timeout().sync_timeout());
        [sync, self.redraw.until()].into_iter().flatten().min()
    }

    pub fn sync_over(&mut self) {
        let over = |at: Option<Instant>| at.is_some_and(|at| at <= Instant::now());
        if let Some(parser) = &mut self.parser
            && over(parser.sync_timeout().sync_timeout())
        {
            parser.stop_sync(&mut self.term);
            self.drain();
        }
        if over(self.redraw.size.map(|(_, until)| until)) {
            self.fits();
        }
        if over(self.redraw.now.as_ref().map(|d| d.until)) {
            self.redrawn();
        }
        self.changed = true;
        self.hear();
    }

    /// As `resize`, for a program on a console of Windows, which draws everything again.
    pub fn resize_redrawn(&mut self, size: Size) {
        let now = Instant::now();
        self.redraw.size = Some((sane(size), now + BEGINS));
        self.redraw.counts = Some(now + COUNTS);
        self.redraw.first = true;
    }

    /// The size that waited.
    fn fits(&mut self) {
        if let Some((size, _)) = self.redraw.size.take() {
            self.resize(size);
        }
    }

    /// Maybe Windows begins to draw the screen again.
    fn redraws(&mut self) {
        self.redrawn();
        let now = Instant::now();
        if self.redraw.counts.is_none_or(|until| until < now) {
            return;
        }
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return self.fits();
        }
        // Windows has gone to its new last row already, and the emulator would drop what is below that.
        let used = self.screen().collect::<Vec<_>>().iter().rposition(|r| !r.text.is_empty()).unwrap_or(0);
        self.term.grid_mut().cursor.point.line = At(used as i32);
        let old = self.size;
        self.fits();
        // It may draw all that was on the old screen, though the new one has less room.
        let all = u64::from(old.rows) * u64::from(1 + old.cols / self.size.cols);
        let top = self.history.end();
        let first = top.saturating_sub(u64::from(self.size.rows) * 2 + all).max(self.history.first);
        let mut before: Vec<Cells> = self.history.rows(first).map(|l| l.row).collect();
        before.extend(self.screen());
        let own = std::mem::take(&mut self.redraw.first);
        if own {
            // Windows draws all of its screen. When that is still the old, lower one, nothing may be left below it.
            self.term.grid_mut().reset_region(..);
        }
        self.redraw.now = Some(Drawing { before, first, top, until: now + ENDS, own });
    }

    /// It did: what of the old rows is not on the screen any more is history, and what is there again is not.
    fn redrawn(&mut self) {
        let Some(Drawing { before, first, top, own, .. }) = self.redraw.now.take() else { return };
        let cleared = self.history.end() < top || self.history.first > first;
        if cleared || self.term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let after = self.history.cut(top);
        let now: Vec<Cells> = after.iter().cloned().chain(self.screen()).collect();
        let was = (top - first) as usize;
        // With nothing in common Windows was ahead, and all that was here is above. A program that draws over its own
        // rows, or an empty screen, leaves them where they were.
        let used = |rows: &[Cells]| rows.iter().rposition(|r| !r.text.trim_end().is_empty()).map_or(0, |at| at + 1);
        let above = if own && used(&now) > 0 { used(&before).max(was) } else { was };
        let (rows, cols) = place(&before, was, &now).unwrap_or((above, 0));
        self.history.cut(first + rows as u64);
        let begun = before
            .get(rows)
            .filter(|_| cols > 0)
            .map(|row| Cells { wraps: true, ..row::wrap(std::slice::from_ref(row), cols).remove(0) });
        before.into_iter().take(rows).skip(was).chain(begun).chain(after).for_each(|cells| self.history.push(&cells));
        self.era += 1;
    }

    /// Rows that left the screen become history.
    fn drain(&mut self) {
        let grid = self.term.grid();
        let old = grid.history_size();
        if old == 0 || self.term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        for n in (1..=old as i32).rev() {
            self.history.push(&row::row(&grid[At(-n)], self.term.colors()));
        }
        self.term.grid_mut().clear_history();
    }

    /// The emulator makes 1,000 rows at once for what leaves the screen, some megabytes, and keeps them. After this it has
    /// those on the screen.
    pub fn rests(&mut self) {
        self.term.grid_mut().truncate();
    }

    /// So many bytes it has in memory: what stands on it, and what has left it.
    pub fn holds(&self) -> usize {
        let grid = self.term.grid();
        let rows = grid.total_lines() * grid.columns();
        rows * size_of::<alacritty_terminal::term::cell::Cell>() + self.history.holds()
    }

    /// Whether `presses` has something to do.
    pub fn is_loose(&self) -> bool {
        self.history.is_loose()
    }

    /// Makes a piece of the history small. For when nothing else is to be done.
    pub fn presses(&mut self) {
        self.history.presses();
    }

    fn hear(&mut self) {
        let events = std::mem::take(&mut *self.ear.0.lock().unwrap_or_else(PoisonError::into_inner));
        for event in events {
            match event {
                Event::Title(title) => self.title = title.chars().filter(|c| !c.is_control()).take(TITLE).collect(),
                Event::ResetTitle => self.title.clear(),
                Event::PtyWrite(answer) => self.answers += &answer,
                Event::ClipboardStore(_, text) => self.copy = Some(text),
                Event::Bell => self.bells += 1,
                Event::ColorRequest(n, answer) => {
                    self.answers += &answer(self.term.colors()[n].unwrap_or_else(|| usual(n)));
                }
                Event::TextAreaSizeRequest(answer) => {
                    let Size { cols, rows } = self.size;
                    let size = WindowSize { num_lines: rows, num_cols: cols, cell_width: 8, cell_height: 22 };
                    self.answers += &answer(size);
                }
                // Nobody reads what a person copied somewhere else.
                _ => {}
            }
        }
    }

    pub fn resize(&mut self, size: Size) {
        let size = sane(size);
        if size == self.size {
            return;
        }
        if size.cols != self.size.cols {
            self.history.wrap(self.size.cols, size.cols);
        }
        self.term.resize(TermSize::new(size.cols.into(), size.rows.into()));
        self.drain();
        self.size = size;
        self.era += 1;
        self.changed = true;
    }

    /// Another shell goes on below what is there.
    pub fn again(&mut self, run: RunId) {
        let rows: Vec<Cells> = self.screen().collect();
        let used = rows.iter().rposition(|r| !r.text.is_empty()).map_or(0, |at| at + 1);
        let words = row::bytes(rows[..used].iter());
        self.ear = Ear::default();
        (self.term, self.parser, self.scan) = (term(self.size, &self.ear), None, Scan::default());
        self.title.clear();
        self.advance(words.as_bytes());
        if used > 0 {
            self.advance(b"\r\n");
        }
        self.drain();
        (self.run, self.ended, self.changed) = (run, None, true);
        self.era += 1;
    }

    fn screen(&self) -> impl Iterator<Item = Cells> {
        (0..i32::from(self.size.rows)).map(|i| row::row(&self.term.grid()[At(i)], self.term.colors()))
    }

    fn numbered(&self) -> impl Iterator<Item = (u64, Cells)> {
        (self.history.end()..).zip(self.screen())
    }

    /// The end of the history and the screen, for a file.
    pub fn keep(&self) -> [Vec<Cells>; 2] {
        let mut screen: Vec<Cells> = self.screen().collect();
        screen.truncate(screen.iter().rposition(|r| !r.text.is_empty()).map_or(0, |at| at + 1));
        let from = self.history.end().saturating_sub(KEEP.saturating_sub(screen.len()) as u64);
        [self.history.rows(from).map(|line| line.row).collect(), screen]
    }

    /// What was kept, as it was.
    pub fn restore(&mut self, [old, screen]: [Vec<Cells>; 2], title: String, folder: Option<String>) {
        old.iter().for_each(|cells| self.history.push(cells));
        self.take(row::bytes(screen.iter()).as_bytes());
        self.answers.clear();
        (self.title, self.folder, self.copy, self.bells) = (title, folder, None, 0);
    }

    /// For each row of the screen, the line it is a part of, and which part.
    fn lines(&self) -> Vec<(u64, u32)> {
        let mut now = self.history.next();
        let next = |i| {
            let wraps = self.term.grid()[At(i)].last().is_some_and(|c| c.flags.contains(Flags::WRAPLINE));
            let after = if wraps { (now.0, now.1 + 1) } else { (now.0 + 1, 0) };
            std::mem::replace(&mut now, after)
        };
        (0..i32::from(self.size.rows)).map(next).collect()
    }

    fn shown(&self, had: Option<Shown>, line: Line, old: bool) -> Shown {
        let rev = had.filter(|s| s.line == line).map_or(self.rev, |s| s.rev);
        Shown { line, rev, old }
    }

    /// Notes what changed since the last look.
    fn look(&mut self) {
        if !std::mem::take(&mut self.changed) {
            return;
        }
        let rows = u64::from(self.size.rows);
        let damaged = match self.term.damage() {
            TermDamage::Full => None,
            TermDamage::Partial(lines) => Some(lines.map(|l| l.line as u64).collect::<Vec<_>>()),
        };
        self.term.reset_damage();
        let top = self.history.end();
        let same_place = damaged.is_some() && top == self.top;
        self.rev += 1;
        let from = top.saturating_sub(rows).max(self.history.first);
        let lines = self.lines();
        let mut before = std::mem::take(&mut self.shown).into_iter().peekable();
        let mut past = None;
        for n in from..top + rows {
            while before.next_if(|s| s.line.n < n).is_some() {}
            let had = before.next_if(|s| s.line.n == n);
            let shown = if n < top {
                match had {
                    Some(had) if had.old => had,
                    had => {
                        let line = past.get_or_insert_with(|| self.history.rows(n)).find(|line| line.n == n);
                        self.shown(had, line.unwrap_or_else(|| unreachable!("it is in there")), true)
                    }
                }
            } else {
                let i = n - top;
                let (line, part) = lines[i as usize];
                let row = match &had {
                    Some(had) if same_place && damaged.as_ref().is_some_and(|d| !d.contains(&i)) => {
                        had.line.row.clone()
                    }
                    _ => row::row(&self.term.grid()[At(i as i32)], self.term.colors()),
                };
                self.shown(had, Line { n, line, part, row }, false)
            };
            self.shown.push_back(shown);
        }
        self.top = top;
    }

    /// What a window needs to be where this is, or nothing when it is.
    pub fn frame(&mut self, seen: &mut Seen) -> Option<Frame> {
        self.look();
        let anew = seen.last.is_none() || seen.era != self.era;
        let from = if anew { self.top } else { self.top.saturating_sub(self.size.rows.into()).max(seen.top) };
        let head = Frame {
            n: 0,
            run: self.run,
            era: self.era,
            anew: false,
            size: self.size,
            first: self.history.first,
            top: self.top,
            from,
            rows: vec![],
            cursor: self.cursor(),
            modes: self.modes(),
            title: self.title.clone(),
            folder: self.folder.clone(),
            runs: self.runs.clone(),
            inks: [NamedColor::Foreground, NamedColor::Background, NamedColor::Cursor]
                .map(|n| self.term.colors()[n].map_or(Ink::Plain, |c| Ink::Rgb(c.r, c.g, c.b))),
            bells: self.bells,
            ended: self.ended.clone(),
        };
        let new = |s: &&Shown| s.line.n >= from && (anew || s.rev > seen.rev);
        let rows: Vec<Line> = self.shown.iter().filter(new).map(|s| s.line.clone()).collect();
        let still = rows.is_empty() && seen.last.as_ref().is_some_and(|l| Frame { from: l.from, ..head.clone() } == *l);
        if still && !anew {
            return None;
        }
        seen.n += 1;
        (seen.rev, seen.era, seen.top) = (self.rev, self.era, self.top);
        seen.last = Some(head.clone());
        Some(Frame { n: seen.n, anew, rows, ..head })
    }

    fn cursor(&self) -> Option<Cursor> {
        let at = self.term.grid().cursor.point;
        let style = self.term.cursor_style();
        let shape = match style.shape {
            CursorShape::Underline => Shape::Under,
            CursorShape::Beam => Shape::Beam,
            CursorShape::Hidden => return None,
            _ => Shape::Block,
        };
        let shown = self.term.mode().contains(TermMode::SHOW_CURSOR) && self.ended.is_none();
        shown.then(|| Cursor { row: at.line.0.max(0) as u16, col: at.column.0 as u16, shape, blinks: style.blinking })
    }

    /// The row with the cursor: its number, what stands in it, and how many columns are before the cursor. A prompt that takes
    /// its row to the last place puts the cursor on the next one. It stands behind that prompt all the same.
    pub fn stands_at(&self) -> (u64, String, u16) {
        let at = self.term.grid().cursor.point;
        let n = self.history.end() + at.line.0.max(0) as u64;
        let of = |line| row::row(&self.term.grid()[line], self.term.colors());
        let row = of(at.line);
        if at.column.0 == 0 && at.line.0 > 0 && row.text.trim_end().is_empty() {
            let above = of(at.line - 1);
            if above.wraps {
                return (n, above.text.trim_end().to_owned(), self.size().cols);
            }
        }
        (n, row.text.trim_end().to_owned(), at.column.0 as u16)
    }

    fn modes(&self) -> Modes {
        let mode = *self.term.mode();
        let has = |m| mode.contains(m);
        Modes {
            arrows: has(TermMode::APP_CURSOR),
            newline: has(TermMode::LINE_FEED_NEW_LINE),
            paste: has(TermMode::BRACKETED_PASTE),
            focus: has(TermMode::FOCUS_IN_OUT),
            alt: has(TermMode::ALT_SCREEN),
            wheel: has(TermMode::ALTERNATE_SCROLL),
            mouse: match () {
                () if has(TermMode::MOUSE_MOTION) => Mouse::Move,
                () if has(TermMode::MOUSE_DRAG) => Mouse::Drag,
                () if has(TermMode::MOUSE_REPORT_CLICK) => Mouse::Press,
                () => Mouse::Off,
            },
            sgr: has(TermMode::SGR_MOUSE),
            keys: ((mode & TermMode::KITTY_KEYBOARD_PROTOCOL).bits() >> 18) as u8,
        }
    }

    /// Rows of history, from a place that a window knows.
    pub fn past(&self, from: Spot, count: usize) -> Vec<Line> {
        let Some(n) = self.history.find(from, self.era, self.size.cols) else { return vec![] };
        self.history.rows(n).take(count).collect()
    }

    /// The words between two places, at most so many bytes.
    pub fn words(&self, from: (u64, u16), to: (u64, u16)) -> String {
        let mut left = COPY;
        let rows = self.history.rows(from.0).map(|line| (line.n, line.row)).chain(self.numbered());
        let rows = rows.skip_while(|(n, _)| *n < from.0).take_while(|(n, row)| {
            left = left.saturating_sub(row.text.len() + 1);
            *n <= to.0 && left > 0
        });
        row::words(rows.map(|(_, row)| row), from.1, to.1)
    }

    /// Every place with these words, the newest first, and whether there are more. Capital letters count only when some
    /// were typed. Words that go over the end of a row are found too.
    pub fn find(&self, text: &str, count: usize) -> (Vec<(u64, u16, u16)>, bool) {
        let mut found = vec![];
        if text.is_empty() {
            return (found, false);
        }
        let exact = text.chars().any(char::is_uppercase);
        let fold = |c: char| if exact { c } else { c.to_lowercase().next().unwrap_or(c) };
        let words: Vec<char> = text.chars().map(fold).collect();
        let plain: String = words.iter().collect();
        let screen: Vec<_> = self.numbered().collect();
        let mut rows = screen.into_iter().rev().chain(self.history.back().map(|line| (line.n, line.row))).peekable();
        while let Some(last) = rows.next() {
            // A line with all its rows.
            let mut line = vec![last];
            while let Some(row) = rows.next_if(|(_, cells)| cells.wraps) {
                line.push(row);
            }
            // Most lines have nothing of it, and where a letter is a byte that is soon seen.
            let mut all: String = line.iter().rev().map(|(_, cells)| &*cells.text).collect();
            if !exact {
                all.make_ascii_lowercase();
            }
            if all.is_ascii() && !all.contains(&plain) {
                continue;
            }
            let mut letters: Vec<(char, u64, u16, u16)> = vec![];
            for (n, cells) in line.iter().rev() {
                letters.extend(
                    cells.letters().filter_map(|l| Some((fold(l.text.chars().next()?), *n, l.col, l.col + l.cols))),
                );
            }
            let mut end = letters.len();
            while let Some(start) = end.checked_sub(words.len()) {
                if !letters[start..end].iter().map(|l| l.0).eq(words.iter().copied()) {
                    end -= 1;
                    continue;
                }
                if found.len() == count {
                    return (found, true);
                }
                let (_, n, first, _) = letters[start];
                let last = letters[start..end].iter().rfind(|l| l.1 == n).map_or(first, |l| l.3);
                found.push((n, first, last));
                end = start;
            }
        }
        (found, false)
    }
}

fn usual(n: usize) -> Rgb {
    let (r, g, b) = match n {
        257 => USUAL[1],
        n if n < 256 => palette(n as u8),
        _ => USUAL[0],
    };
    Rgb { r, g, b }
}

/// The 256 colours as Nova shows them. The first 16 are the greys and states of BRAND.md; blue, magenta and cyan, which
/// have no state, are greys with a breath of colour. The others are those of every terminal.
pub fn palette(n: u8) -> (u8, u8, u8) {
    const OWN: [u32; 16] = [
        0x1d1d1d, 0xff6b6b, 0x3ecf8e, 0xff8a1f, 0x8facd6, 0xbf9fcf, 0x86bfc4, 0xc2c2c2, //
        0x969696, 0xff9c9c, 0x84e3b8, 0xffb36b, 0xb7cdec, 0xdac3e6, 0xb4dde0, 0xfafafa,
    ];
    match n {
        0..16 => {
            let [_, r, g, b] = OWN[usize::from(n)].to_be_bytes();
            (r, g, b)
        }
        16..232 => {
            let step = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            let n = n - 16;
            (step(n / 36), step(n / 6 % 6), step(n % 6))
        }
        _ => {
            let grey = 8 + (n - 232) * 10;
            (grey, grey, grey)
        }
    }
}

/// `file://computer/path` or a plain path.
fn folder(at: &[u8]) -> Option<String> {
    let at = std::str::from_utf8(at).ok()?.trim_matches('"');
    let Some(rest) = at.strip_prefix("file://") else { return (!at.is_empty()).then(|| at.to_owned()) };
    let path = &rest[rest.find('/')?..];
    let mut out = vec![];
    let mut bytes = path.bytes();
    while let Some(b) = bytes.next() {
        let code = if b == b'%' {
            bytes.clone().take(2).map(|b| char::from(b).to_digit(16)).collect::<Option<Vec<_>>>()
        } else {
            None
        };
        match code.as_deref() {
            Some([high, low]) => {
                out.push((high * 16 + low) as u8);
                bytes.nth(1);
            }
            _ => out.push(b),
        }
    }
    let path = String::from_utf8(out).ok()?;
    // `/C:/work` on Windows.
    let drive = path.as_bytes().get(2) == Some(&b':');
    Some(if drive { path[1..].to_owned() } else { path })
}
