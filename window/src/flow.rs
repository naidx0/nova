//! Words that stream arrive in jerks: nothing for a fifth of a second, then a whole line. Here they wait a moment and leave
//! at one speed, word by word, so that a talk grows like something that is written and not like something that is thrown.
//! The speed follows what waits, and slowly, so that a jerk is not seen in it.

use std::collections::VecDeque;

use nova_model::{ActId, Body, Down, Ended, Item, ItemId, Mark, Rev, Row, ThingId, Why};

/// So many seconds of words wait while they come evenly. More, and they leave faster; less, and slower.
const HOLDS: f64 = 0.17;
/// Of an agent that sends more at once and less often, enough waits to last until its next piece: so many times its usual
/// pause, because the next one can be later than that.
const LASTS: f64 = 1.25;
/// But no more than so many seconds of words, however rarely it sends.
const MOST: f64 = 1.2;
/// A longer pause than this is no pause between two pieces: it does something else, and that says nothing about the next one.
const STOPS: f64 = 1.5;
/// Pieces that come closer than this came together.
const TOGETHER: f64 = 0.01;
/// Of the pauses only those longer than this count, for what always waits outlasts the others. Pieces can come in bursts:
/// four at once and then nothing for half a second.
const COUNTS: f64 = 0.22;
/// The usual pause is the middle one of these in so many seconds of words. One alone is no habit.
const HEARS: f64 = 5.0;
/// Nor are they one where they take less than so much of that time: Claude begins with two bursts, and then sends small and often.
/// That is unlearned a third of a second later, after three bursts it takes 0.6. An agent whose stops take between half and two
/// thirds of its time is given up for this, as until 0.0.10: its words stand still at each of them. None is known.
const MOSTLY: f64 = 2.0 / 3.0;
/// Letters a second that an agent usually writes, and the longest pause that is guessed from it.
const USUAL: f64 = 150.0;
const GUESS: f64 = 0.6;
/// Lines of a table until it is one: its head, the line under it and the first row (`words::on_its_way`).
const HEAD: usize = 3;
/// Of so many threads at the most it is known how they send.
const KNOWN: usize = 32;
/// What follows words, like the end of an answer, waits for them, but no longer than this.
const ENDS: f64 = 0.15;
/// Where more words wait than leave in that time at so many letters a second, a little longer: up to this.
const HURRIES: f64 = 400.0;
const LATEST: f64 = 0.4;
/// More letters than this in one moment can have been written before, all at once. About a line.
const LINE: usize = 90;
/// And they were when they are so many times what this agent writes in such a pause.
const MUCH: f64 = 2.0;
/// They leave as if they were being written now, so many in a second and four times as many in two, and what follows them waits
/// for that. None take longer than the last of these.
const SECOND: f64 = 400.0;
const LONGEST: f64 = 2.5;
/// How many letters a second it writes is known after so many seconds, and what is so old counts a third.
const KNOWS: f64 = 0.2;
const FORGETS: f64 = 0.5;
/// In this time the speed comes near what it should be.
const TURNS: f64 = 0.12;
/// Letters a second at the least, so that the last few do not drip.
const LEAST: f64 = 120.0;
/// Fewer than so many wait for one step more.
const FEW: f64 = 8.0;
/// A word is no more than so many letters of the way, or a long address would hold up what follows.
const LONG: f64 = 16.0;
/// Words leave this often at the most: each time their thought is laid out again. They fade in for 180 ms, in as many
/// pictures (`pace.rs`), so nobody sees that they leave in fewer steps than 60.
pub const STEP: f64 = 1.0 / 30.0;
/// A picture that comes this much before they are due takes them along. The one after it would be late.
const NEARLY: f64 = 0.005;
/// A second counted in another way can be this much less.
const HAIR: f64 = 0.000_002;
/// A picture catches up with no more than this. What the computer stood still beyond it passes for nobody: else all that
/// waited meanwhile would be there at once.
const CATCHES: f64 = 0.05;

enum Next {
    /// Where they begin, and when the last of them came.
    Words { item: ItemId, at: u64, text: String, came: f64 },
    /// Until when it waits.
    Other(Box<Down>, f64),
}

/// What waits of one thread, in its order.
struct Line {
    road: String,
    thing: ThingId,
    all: VecDeque<Next>,
    /// Letters a second.
    speed: f64,
    /// Letters that could have left and were less than a word.
    over: f64,
    /// Until then what waits is to last.
    lasts: f64,
    /// And until then what came whole.
    whole: f64,
    /// Letters a second that come small and often. They leave as they come, and only what is more has time.
    even: f64,
    /// In the last step too few were due, and they go with the next.
    passed: bool,
}

/// How one thread sends.
struct Beat {
    road: String,
    thing: ThingId,
    /// Who answers there. Empty where nobody said.
    agent: String,
    /// The place of the lowest thing in it that was heard of. 0 when there was none.
    lowest: u64,
    /// What begins with a table, and how many of its first lines are still to come.
    head: Option<(ItemId, usize)>,
    /// When its last piece came.
    came: f64,
    /// So many seconds of words came until then, without what was no pause between two pieces.
    said: f64,
    /// The long pauses of the last of these seconds, and when each ended.
    pauses: VecDeque<(f64, f64)>,
    /// It had a short one.
    often: bool,
    /// The letters of this moment, and the pause before it. None where something new began, or it had stopped.
    moment: (usize, Option<f64>),
    /// Letters of the moments before this one, and the seconds in which they came. This one is held against them.
    wrote: (f64, f64),
}

/// What a piece that came says about the words that wait.
struct Comes {
    /// Until then they are to last.
    lasts: f64,
    /// Letters a second that come small and often. 0 from who does not send so.
    even: f64,
    /// So many seconds what was written before takes. 0 where it is being written.
    whole: f64,
}

impl Beat {
    /// One more piece of it came, and with it so many letters wait.
    fn comes(&mut self, letters: usize, waits: usize, clock: f64) -> Comes {
        if as_before() {
            return Comes { lasts: clock + HOLDS, even: 0.0, whole: 0.0 };
        }
        let since = clock - std::mem::replace(&mut self.came, clock);
        if since >= TOGETHER {
            let stays = (-since / FORGETS).exp();
            // The moment before this is over, and counts from here on.
            let (more, seconds) = self.moment.1.map_or((0.0, 0.0), |pause| (self.moment.0 as f64, pause));
            self.wrote = ((self.wrote.0 + more) * stays, (self.wrote.1 + seconds) * stays);
            self.moment = (0, Some(since).filter(|_| since <= STOPS));
            if since > STOPS {
                self.wrote = (0.0, 0.0);
            }
        }
        self.moment.0 += letters;
        if (TOGETHER..=STOPS).contains(&since) {
            self.said += since;
            if since > COUNTS {
                self.pauses.push_back((self.said, since));
            } else {
                self.often = true;
            }
            self.pauses.retain(|it| it.0 > self.said - HEARS);
        }
        let mut all: Vec<_> = self.pauses.iter().map(|it| it.1).collect();
        all.sort_by(f64::total_cmp);
        let usual = match all.len() {
            // Who begins with much sends seldom. That is only a guess, and the second piece says how it is.
            0 if !self.often => (letters as f64 / USUAL).min(GUESS),
            0 => 0.0,
            1 if self.often => 0.0,
            _ if all.iter().sum::<f64>() < self.said.min(HEARS) * MOSTLY => 0.0,
            many => all[(many - 1) / 2],
        };
        // What always waits outlasts a shorter one by itself.
        let seldom = usual > HOLDS;
        let holds = if seldom { (usual * LASTS).min(MOST) } else { HOLDS };
        let writes = if self.wrote.1 > KNOWS { self.wrote.0 / self.wrote.1 } else { 0.0 };
        let many = |pause| self.moment.0 as f64 > MUCH * writes * pause;
        // Only what is more than waits anyhow has time of its own.
        let more =
            if self.moment.0 > LINE && self.moment.1.is_none_or(many) { waits as f64 - writes * holds } else { 0.0 };
        Comes {
            lasts: clock + holds,
            even: if seldom { 0.0 } else { writes },
            whole: (more.max(0.0) / SECOND).sqrt().min(LONGEST),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// For `tests/flows.rs`: every agent is taken for one that sends small and often, as it was until 0.0.10.
    /// `NOVA_AS_BEFORE=1`: in any test, to see whether a red one is because of that.
    pub static AS_BEFORE: std::cell::Cell<bool> = std::cell::Cell::new(std::env::var_os("NOVA_AS_BEFORE").is_some());
}

fn as_before() -> bool {
    #[cfg(test)]
    return AS_BEFORE.get();
    #[cfg(not(test))]
    false
}

/// How long each piece is on its way, for `counted.rs`.
#[derive(Default)]
pub struct Ways {
    /// Whose words, where they end, how many letters they are, when they came, and how long after the piece before them.
    waits: Vec<(ItemId, u64, usize, f64, f64)>,
    came: Option<f64>,
    /// Letters, seconds since the piece before it, and seconds until its last word left for a picture.
    pub gone: Vec<(usize, f64, f64)>,
}

#[derive(Default)]
pub struct Flow {
    lines: Vec<Line>,
    /// The one that was heard last comes first.
    beats: Vec<Beat>,
    /// When words left last.
    left: f64,
    /// So long the computer stood still. Whatever waits here waits by a clock without it.
    stood: f64,
    /// Where rows of its list wait behind words: up to where that list goes. It is said when the last of them is out, so that
    /// whoever loses the line before that asks for all of them again.
    lists: Vec<(String, Rev)>,
    /// Only where somebody wants to know.
    pub ways: Option<Ways>,
}

impl Flow {
    /// Takes words that stream, and what follows them in their thread: nobody waits for the words of another one. Anything else
    /// comes back at once. When the link itself begins or ends, or its list does, all that waits comes before it. `about`: the
    /// thread in which the person did this.
    pub fn take(
        &mut self,
        road: &str,
        all: Vec<Down>,
        clock: f64,
        about: impl Fn(ActId) -> Option<ThingId>,
    ) -> Vec<Down> {
        let clock = clock - self.stood;
        let mut now = vec![];
        for down in all {
            match down {
                Down::Grow { thing, item, at, text } => {
                    let head = self.head(road, thing, item, &text);
                    let rest = text[head..].to_owned();
                    if head > 0 {
                        now.push(Down::Grow { thing, item, at, text: text[..head].into() });
                    }
                    if head == 0 || !rest.is_empty() {
                        self.wait(road, thing, (item, at + head as u64, rest), clock, &mut now);
                    }
                }
                Down::Welcome { .. } | Down::Bye { .. } | Down::Rows { anew: true, .. } => {
                    now.extend(self.empties(|it| it.road == road).into_iter().map(|it| it.1));
                    now.push(down);
                }
                Down::Items { thing, rev, mut items, older, anew } => {
                    let more = self.begins(road, &mut items, older.is_none() && !anew, clock);
                    let down = Down::Items { thing, rev, items, older, anew };
                    now.extend(self.behind(road, thing, down, clock, |_| true));
                    more.into_iter().for_each(|more| self.wait(road, thing, more, clock, &mut now));
                }
                Down::NotOpen { thing, .. } => now.extend(self.behind(road, thing, down, clock, |_| true)),
                // What it did came right before it. If that waits, what the person sent would be gone until it is there.
                Down::Done { id, .. } if let Some(thing) = about(id) => {
                    now.extend(self.behind(road, thing, down, clock, |it| it.holds(|_| true)));
                }
                Down::Rows { rev, rows, .. } if self.lines.iter().any(|it| it.road == road) => {
                    self.rows(road, rev, rows, clock, &mut now);
                }
                other => now.push(other),
            }
        }
        now
    }

    /// It waits for what is still to come in this thread, or comes back where there is nothing like that.
    fn behind(
        &mut self,
        road: &str,
        thing: ThingId,
        down: Down,
        clock: f64,
        like: impl Fn(&Line) -> bool,
    ) -> Option<Down> {
        match self.lines.iter_mut().find(|it| it.road == road && it.thing == thing && like(it)) {
            Some(line) => {
                line.ends(down, clock);
                None
            }
            None => Some(down),
        }
    }

    /// How a thread is doing comes after what it said: else it asks, or is done, before one can read what. Its row waits for that,
    /// and every later one for that row. The others do not.
    fn rows(&mut self, road: &str, rev: Rev, rows: Vec<Row>, clock: f64, now: &mut Vec<Down>) {
        let part = |rows| Down::Rows { rev: 0, rows, anew: false };
        let mut others = vec![];
        for row in rows {
            let rests = matches!(&row, Row::Thing(it) if !matches!(it.mark, Mark::Working { .. }));
            let waits =
                |it: &&mut Line| it.road == road && row.id() == Some(it.thing.0) && (rests || it.holds(is_list));
            match self.lines.iter_mut().find(waits) {
                Some(line) => line.ends(part(vec![row]), clock),
                None => others.push(row),
            }
        }
        if !self.lines.iter().any(|it| it.road == road && it.holds(is_list)) {
            return now.push(Down::Rows { rev, rows: others, anew: false });
        }
        match self.lists.iter_mut().find(|it| it.0 == road) {
            Some(it) => it.1 = it.1.max(rev),
            None => self.lists.push((road.into(), rev)),
        }
        now.extend((!others.is_empty()).then(|| part(others)));
    }

    /// The lists of which no row waits any more are whole.
    fn whole(&mut self, all: &mut Vec<(String, Down)>) {
        let Self { lines, lists, .. } = self;
        let waits = |road: &str| lines.iter().any(|it| it.road == road && it.holds(is_list));
        let whole = lists.extract_if(.., |it| !waits(&it.0));
        all.extend(whole.map(|(road, rev)| (road, Down::Rows { rev, rows: vec![], anew: false })));
    }

    /// The first piece of new words comes with their place. Its first word stays there, and this is the rest, which flows like
    /// what follows. `live`: it came by itself, and not because somebody opened the thread. Known words can come once more, and
    /// all of them have to be there. Only what is new stands below all that was heard of.
    fn begins(&mut self, road: &str, items: &mut [Item], live: bool, clock: f64) -> Option<(ItemId, u64, String)> {
        let last = items.last_mut()?;
        let beat = self.beat(road, last.thing);
        let before = beat.lowest;
        beat.lowest = before.max(last.n);
        if !live || before == 0 || last.n <= before || as_before() {
            return None;
        }
        let text = match &mut last.body {
            Body::Words { text, done: false } | Body::Thought { text, took: None } => text,
            _ => return None,
        };
        // What it did before this is no pause between two pieces.
        (beat.came, beat.moment, beat.wrote) = (clock, (0, None), (0.0, 0.0));
        let begins = if text.starts_with('|') {
            // Nothing of a table is seen before that.
            let Some((end, _)) = text.match_indices('\n').nth(HEAD - 1) else {
                beat.head = Some((last.id, HEAD - text.matches('\n').count()));
                return None;
            };
            end + 1
        } else {
            // A sign of Markdown alone is no word.
            let letter = text.find(char::is_alphanumeric)?;
            letter + first(&text[letter..])?
        };
        let rest = text.split_off(begins);
        (!rest.is_empty()).then_some((last.id, text.len() as u64, rest))
    }

    /// So much of this belongs to the head of a table with which its words begin. Nothing where something waits before it.
    fn head(&mut self, road: &str, thing: ThingId, item: ItemId, text: &str) -> usize {
        let waits = self.lines.iter().any(|it| it.road == road && it.thing == thing);
        let head = &mut self.beat(road, thing).head;
        let Some((_, lines)) = head.filter(|it| it.0 == item && !waits) else { return 0 };
        let end = text.match_indices('\n').nth(lines - 1).map(|it| it.0 + 1);
        *head = end.is_none().then(|| (item, lines - text.matches('\n').count()));
        end.unwrap_or(text.len())
    }

    fn wait(&mut self, road: &str, thing: ThingId, more: (ItemId, u64, String), clock: f64, now: &mut Vec<Down>) {
        let (item, at, text) = more;
        if let Some(ways) = &mut self.ways {
            let heard = clock + self.stood;
            let since = heard - ways.came.replace(heard).unwrap_or(heard);
            ways.waits.push((item, at + text.len() as u64, text.chars().count(), heard, since));
        }
        if self.lines.is_empty() {
            // The first word after a silence need not wait for a step that began in it.
            self.left = self.left.max(clock - STEP);
        }
        // What the computer stands still before a picture is no pause of the agent.
        let heard = clock.min(self.left + CATCHES);
        let place = self.lines.iter().position(|it| it.road == road && it.thing == thing);
        let place = place.unwrap_or_else(|| {
            self.lines.push(Line {
                road: road.into(),
                thing,
                all: VecDeque::new(),
                speed: 0.0,
                over: 0.0,
                lasts: 0.0,
                whole: 0.0,
                even: 0.0,
                passed: false,
            });
            self.lines.len() - 1
        });
        let (letters, waits) = (letters(&text), self.lines[place].waits());
        let comes = self.beat(road, thing).comes(letters, waits + letters, heard);
        let line = &mut self.lines[place];
        (line.lasts, line.even) = (comes.lasts, comes.even);
        if comes.whole > 0.0 {
            line.whole = line.whole.max(clock + comes.whole);
        }
        let same = line.all.iter_mut().rev().find_map(|it| match it {
            Next::Words { item: id, at, text, came } if *id == item => Some((*at, text, came)),
            _ => None,
        });
        match same {
            Some((from, before, came)) if from + before.len() as u64 == at => {
                before.push_str(&text);
                *came = clock;
            }
            // What does not go on where the last piece ended is for the desk to judge, after what came before it.
            Some(_) => {
                now.extend(self.empties(|it| it.road == road && it.thing == thing).into_iter().map(|it| it.1));
                now.push(Down::Grow { thing, item, at, text });
            }
            None => line.all.push_back(Next::Words { item, at, text, came: clock }),
        }
    }

    /// How this thread sends, as far as that is known.
    fn beat(&mut self, road: &str, thing: ThingId) -> &mut Beat {
        let known = self.beats.iter().position(|it| it.road == road && it.thing == thing);
        let beat = known.map(|at| self.beats.remove(at)).unwrap_or_else(|| Beat {
            road: road.into(),
            thing,
            agent: String::new(),
            lowest: 0,
            head: None,
            came: f64::MIN,
            said: 0.0,
            pauses: VecDeque::new(),
            often: false,
            moment: (0, None),
            wrote: (0.0, 0.0),
        });
        self.beats.truncate(KNOWN - 1);
        self.beats.insert(0, beat);
        &mut self.beats[0]
    }

    /// This agent answers in this thread. How it sent last in another one is the first guess here.
    pub fn answers(&mut self, road: &str, thing: ThingId, agent: &str) {
        if self.beat(road, thing).agent == agent {
            return;
        }
        let same = |it: &&Beat| it.road == road && it.agent == agent && it.said > 0.0;
        let (said, pauses, often) =
            self.beats.iter().find(same).map(|it| (it.said, it.pauses.clone(), it.often)).unwrap_or_default();
        let beat = self.beat(road, thing);
        (beat.agent, beat.said, beat.pauses, beat.often) = (agent.into(), said, pauses, often);
    }

    #[cfg(test)]
    pub fn agent(&self, thing: ThingId) -> Option<&str> {
        self.beats.iter().find(|it| it.thing == thing).map(|it| &*it.agent)
    }

    /// The words of this item that are here and have not left yet.
    pub fn waits(&self, id: ItemId) -> &str {
        let mut all = self.lines.iter().flat_map(|it| &it.all);
        all.find_map(
            |it| if let Next::Words { item, text, .. } = it { (*item == id).then_some(&text[..]) } else { None },
        )
        .unwrap_or_default()
    }

    /// When the next words are due. Nothing while none wait. In the pictures that the kit draws what fades in: between them
    /// each word would cost one of its own.
    pub fn next(&self) -> Option<f64> {
        let left = self.left + self.stood;
        (!self.lines.is_empty()).then_some((left / STEP + 0.5).ceil() * STEP)
    }

    /// When a window that wakes so much later than it is asked has to be asked, so that it wakes for the very picture in which
    /// what fades goes on. One picture later the words would need one of their own.
    pub fn wakes(&self, later: f64) -> Option<f64> {
        self.next().map(|it| it - later - HAIR)
    }

    /// All that waits, at once: nobody sees it come.
    pub fn out(&mut self) -> Vec<(String, Down)> {
        self.out_of(|_| true)
    }

    /// The same of some threads: nobody reads there, or somebody just came to.
    pub fn out_of(&mut self, which: impl Fn(ThingId) -> bool) -> Vec<(String, Down)> {
        self.empties(|it| which(it.thing))
    }

    fn empties(&mut self, which: impl Fn(&Line) -> bool) -> Vec<(String, Down)> {
        let mut all = vec![];
        for line in self.lines.extract_if(.., |it| which(it)) {
            let Line { road, thing, all: waits, .. } = line;
            all.extend(waits.into_iter().map(|it| match it {
                Next::Words { item, at, text, .. } => (road.clone(), Down::Grow { thing, item, at, text }),
                Next::Other(down, _) => (road.clone(), *down),
            }));
        }
        self.whole(&mut all);
        all
    }

    /// What leaves at `clock`, each with its road.
    pub fn step(&mut self, clock: f64) -> Vec<(String, Down)> {
        if self.next().is_none_or(|next| clock < next - NEARLY) {
            return vec![];
        }
        self.stood += (clock - self.stood - self.left - CATCHES).max(0.0);
        let clock = clock - self.stood;
        // A late picture catches up with what it missed.
        let since = clock - self.left;
        self.left = clock;
        let mut all = vec![];
        self.lines.retain_mut(|line| {
            let mut now = vec![];
            line.step(clock, since, &mut now);
            all.extend(now.into_iter().map(|down| (line.road.clone(), down)));
            !line.all.is_empty()
        });
        self.whole(&mut all);
        self.leave(&all, clock + self.stood);
        all
    }

    fn leave(&mut self, all: &[(String, Down)], clock: f64) {
        let Some(mut ways) = self.ways.take() else { return };
        for (_, down) in all {
            let Down::Grow { item, at, text, .. } = down else { continue };
            let to = at + text.len() as u64;
            for (.., letters, came, since) in ways.waits.extract_if(.., |it| it.0 == *item && it.1 <= to) {
                ways.gone.push((letters, since, clock - came));
            }
        }
        // What left all at once is on no way.
        ways.waits.retain(|it| !self.waits(it.0).is_empty());
        self.ways = Some(ways);
    }
}

fn is_list(down: &Down) -> bool {
    matches!(down, Down::Rows { .. })
}

/// The person stopped it.
fn stops(down: &Down) -> bool {
    let is = |it: &Item| matches!(it.body, Body::Ended(Ended { why: Why::Stopped, .. }));
    matches!(down, Down::Items { items, .. } if items.iter().any(is))
}

impl Line {
    /// Something like this waits behind its words.
    fn holds(&self, like: impl Fn(&Down) -> bool) -> bool {
        self.all.iter().any(|it| matches!(it, Next::Other(down, _) if like(down)))
    }

    /// So many letters.
    fn waits(&self) -> usize {
        self.all.iter().map(|it| if let Next::Words { text, .. } = it { letters(text) } else { 0 }).sum()
    }

    /// This comes when all that waits before it is there.
    fn ends(&mut self, down: Down, clock: f64) {
        if stops(&down) {
            self.whole = clock;
        }
        let most = if as_before() { ENDS } else { LATEST };
        let until = (clock + (self.waits() as f64 / HURRIES).clamp(ENDS, most)).max(self.whole);
        self.all.push_back(Next::Other(Box::new(down), until));
    }

    fn step(&mut self, clock: f64, since: f64, now: &mut Vec<Down>) {
        let waits = self.waits();
        // Close to that time, or after it, as if none of it were known.
        let left = self.lasts.max(self.whole) - clock;
        let want = if left > HOLDS {
            self.even + (waits as f64 - self.even * HOLDS).max(0.0) / left
        } else {
            (waits as f64 / HOLDS).max(LEAST)
        };
        if self.speed == 0.0 {
            self.speed = want;
            self.passed = true;
            // The first word is there at once, however slowly the others are to follow.
            if let Some(Next::Words { text, .. }) = self.all.front() {
                self.over = first(text).map_or(0.0, |end| costs(&text[..end]));
            }
        } else {
            self.speed += (want - self.speed) * (since / TURNS).min(1.0);
        }
        // Each thing that waits behind words has its own time, and one speed has to do for all.
        let (mut before, mut end) = (0, None);
        for it in &self.all {
            match it {
                Next::Words { text, .. } => before += letters(text),
                Next::Other(_, until) => {
                    self.speed = self.speed.max(before as f64 / (until - clock).max(since));
                    end = end.or(Some(*until));
                }
            }
        }
        let mut late = end.is_some_and(|until| until <= clock);
        self.over += self.speed * since;
        // Of who sends seldom few leave at a time, all of the time, and each time costs the same.
        self.passed = left > HOLDS + STEP && end.is_none() && self.over < FEW && !self.passed;
        if self.passed {
            return;
        }
        loop {
            match self.all.pop_front() {
                None => break,
                Some(Next::Other(down, _)) => {
                    now.push(*down);
                    // Only what stands before it had to hurry.
                    late = false;
                }
                Some(Next::Words { item, at, mut text, came }) => {
                    // Something behind it: it grows no more.
                    let more = !self.all.is_empty();
                    let whole = late || more || clock - came >= HOLDS;
                    let long = if late { text.len() } else { due(&text, &mut self.over, whole, more) };
                    let rest = text.split_off(long);
                    if long > 0 {
                        now.push(Down::Grow { thing: self.thing, item, at, text });
                    }
                    if !rest.is_empty() {
                        self.all.push_front(Next::Words { item, at: at + long as u64, text: rest, came });
                        break;
                    }
                }
            }
        }
    }
}

fn letters(text: &str) -> usize {
    text.chars().count()
}

/// Where the first word ends, with the space behind it. Nothing while more of it can come. Chinese has no spaces.
fn first(text: &str) -> Option<usize> {
    let (at, last) = text.char_indices().find(|(_, c)| c.is_whitespace() || !c.is_ascii())?;
    Some(at + last.len_utf8())
}

/// Letters of the way that a word takes.
fn costs(word: &str) -> f64 {
    (letters(word) as f64).min(LONG)
}

/// How much of these words can leave for so many letters of the way. Whole words, or one that grows at the end of a line
/// could jump to the next. The last one may be only a part of one that is still coming: it leaves when its time is up.
fn due(text: &str, over: &mut f64, whole: bool, more: bool) -> usize {
    let mut long = 0;
    while long < text.len() {
        let Some(end) = first(&text[long..]).map(|it| long + it).or(whole.then_some(text.len())) else { break };
        let costs = costs(&text[long..end]);
        if *over < costs {
            return long;
        }
        *over -= costs;
        long = end;
    }
    // Nothing is saved up for what is not here yet. What stands behind it is here, and goes on with the rest.
    if !more {
        *over = 0.0;
    }
    long
}

#[cfg(test)]
mod tests {
    use nova_model::Outcome;

    use super::*;

    const HERE: &str = "here";

    impl Flow {
        fn heard(&mut self, all: Vec<Down>, clock: f64) -> Vec<Down> {
            self.take(HERE, all, clock, |_| None)
        }

        /// What came of something that the person did in this session.
        fn heard_done(&mut self, about: ThingId, clock: f64) -> Vec<Down> {
            self.take(HERE, vec![Down::Done { id: ActId::new(), outcome: Outcome::Ok }], clock, |_| Some(about))
        }
    }

    fn say(flow: &mut Flow, id: (ThingId, ItemId), at: u64, text: &str, clock: f64) -> Vec<Down> {
        flow.heard(vec![Down::Grow { thing: id.0, item: id.1, at, text: text.into() }], clock)
    }

    fn text(down: &Down) -> &str {
        if let Down::Grow { text, .. } = down { text } else { "" }
    }

    fn end(thing: ThingId) -> Down {
        Down::Items { thing, rev: 2, items: vec![], older: None, anew: false }
    }

    /// When, and how many letters there were by then.
    type Letters = Vec<(f64, usize)>;

    /// Bursts as a real program sends them, 26 letters a tenth of a second, seen by a screen of so many pictures a second.
    /// Gives the letters that left, those that came, and when the end was heard.
    fn play(rate: f64) -> (Letters, Letters, f64) {
        let (mut flow, id) = (Flow::default(), (ThingId::new(), ItemId::new()));
        let words = "The reader takes a piece as soon as it is there and never waits for one. ".repeat(20);
        let (mut came, mut left, mut from, mut next, mut n) = (vec![], vec![], 0, 1.0, 0);
        let mut out = String::new();
        for i in 0.. {
            let clock = 1.0 + f64::from(i) / rate;
            while next <= clock && from < words.len() {
                let to = (from + [4, 31, 12, 47, 8, 20][n % 6]).min(words.len());
                assert!(say(&mut flow, id, from as u64, &words[from..to], clock).is_empty());
                came.push((clock, to));
                (from, n, next) = (to, n + 1, next + [0.02, 0.19, 0.045, 0.12, 0.06, 0.09][n % 6]);
                if to == words.len() {
                    assert!(flow.heard(vec![end(id.0)], clock).is_empty(), "the end waits for the words");
                }
            }
            for (_, down) in flow.step(clock) {
                let Down::Grow { at, text, .. } = down else {
                    assert_eq!(out, words, "the end came before the words");
                    return (left, came, clock);
                };
                assert_eq!(at as usize, out.len(), "nothing twice and nothing missing");
                out.push_str(&text);
                left.push((clock, out.len()));
            }
            assert!(clock < 100.0, "it never ends");
        }
        unreachable!()
    }

    #[test]
    fn bursts_leave_at_one_speed_and_never_late() {
        for rate in [60.0, 120.0] {
            let (left, came, ended) = play(rate);
            for (when, to) in &came {
                let out = left.iter().find(|(_, out)| out >= to).unwrap().0;
                assert!(out - when <= 0.45, "{to} came at {when:.3} and left at {out:.3}");
            }
            let waits: Vec<_> =
                came.iter().map(|(when, to)| left.iter().find(|(_, out)| out >= to).unwrap().0 - when).collect();
            let usual = waits.iter().sum::<f64>() / waits.len() as f64;
            assert!(usual <= 0.19, "a word waits {usual:.3} s, which one feels as a slow answer");
            assert!(ended - came.last().unwrap().0 <= ENDS + STEP + 1.5 / rate, "the end waits no longer than it says");
            // As they came, one piece in three is 31 letters or more at once, and then nothing for a while.
            let most = left.windows(2).map(|w| w[1].1 - w[0].1).max().unwrap();
            assert!(most <= 16, "{most} letters at once");
            let gap = left.windows(2).map(|w| w[1].0 - w[0].0).fold(0.0, f64::max);
            assert!(gap < 0.09, "nothing for {gap:.3} s");
            // In each fifth of a second about as much as in any other, but at the beginning and the end.
            let by = |clock: f64| left.iter().rev().find(|(at, _)| *at <= clock).map_or(0, |it| it.1) as f64;
            let (first, last) = (left[0].0 + 0.4, came.last().unwrap().0);
            let speeds: Vec<_> = (0..)
                .map(|n| first + 0.05 * f64::from(n))
                .take_while(|at| at + 0.2 < last)
                .map(|at| (by(at + 0.2) - by(at)) / 0.2)
                .collect();
            let usual = speeds.iter().sum::<f64>() / speeds.len() as f64;
            let (slow, fast) =
                (speeds.iter().copied().fold(f64::MAX, f64::min), speeds.iter().copied().fold(0.0, f64::max));
            assert!(
                slow > usual * 0.6 && fast < usual * 1.45,
                "from {slow:.0} to {fast:.0} letters a second, usually {usual:.0}"
            );
        }
    }

    /// A busy computer makes 31 to 34 pictures a second, each a hair before the next words are due.
    #[test]
    fn a_late_picture_catches_up() {
        for rate in [31.0, 32.0, 33.0, 34.0] {
            let most = play(rate).0.windows(2).map(|w| w[1].1 - w[0].1).max().unwrap();
            assert!(most <= 24, "{most} letters at once at {rate} pictures a second");
        }
    }

    /// How many letters the nth piece of an agent has, and how many seconds later the next one comes.
    type Sends = fn(usize) -> (usize, f64);

    const TODAY: Sends = |n| ([4, 31, 12, 47, 8, 20][n % 6], [0.02, 0.19, 0.045, 0.12, 0.06, 0.09][n % 6]);
    const LARGE: Sends =
        |n| ([60, 118, 40, 95, 120, 71, 103][n % 7], [0.41, 0.25, 0.6, 0.33, 0.52, 0.28, 0.57, 0.39][n % 8]);
    const HALVES: Sends = |_| (120, 0.5);
    const LINES: Sends = |n| ([88, 71, 119, 96][n % 4], [1.0, 0.95, 1.05][n % 3]);
    const LETTERS: Sends = |_| (4, 0.015);
    /// Several close together, and then nothing: so it often looks behind a line.
    const FOURS: Sends = |n| ([31, 18, 40, 23][n % 4], if n % 4 == 3 { 0.5 } else { 0.016 });
    const SIXES: Sends = |n| ([12, 31, 20, 26, 17, 24][n % 6], if n % 6 == 5 { 0.7 } else { 0.03 });

    /// Claude Code as it was recorded on 31 December, from its first piece on: letters, and milliseconds until the next. Two
    /// bursts, and then small and often.
    #[rustfmt::skip]
    const RECORDED: ([usize; 126], [u32; 126]) = ([
        9, 34, 24, 2, 13, 22, 11, 25, 17, 33, 5, 5, 8, 17, 24, 25, 14, 23, 24, 12, 9, 8, 6, 3, 17, 13, 10, 13,
        26, 12, 6, 29, 35, 12, 12, 13, 17, 19, 15, 19, 22, 10, 10, 21, 17, 22, 29, 15, 16, 16, 15, 18, 24, 23, 17, 21,
        21, 10, 7, 10, 16, 12, 18, 17, 9, 7, 20, 15, 21, 17, 18, 22, 24, 15, 24, 17, 19, 13, 20, 19, 16, 16, 18, 17,
        19, 14, 13, 17, 15, 24, 17, 22, 16, 18, 17, 11, 20, 26, 14, 17, 23, 14, 23, 29, 19, 12, 15, 13, 16, 13, 12, 9,
        14, 12, 18, 16, 11, 8, 9, 10, 19, 15, 12, 7, 15, 10,
    ], [
        8, 396, 0, 0, 0, 0, 0, 0, 0, 0, 103, 10, 33, 340, 0, 0, 0, 0, 0, 0, 33, 109, 2, 32, 45, 112, 1, 28,
        51, 48, 47, 56, 192, 0, 0, 0, 98, 8, 9, 54, 48, 67, 42, 132, 0, 31, 137, 10, 5, 21, 44, 48, 46, 73, 85, 10,
        19, 41, 107, 0, 33, 51, 51, 47, 65, 88, 0, 48, 158, 0, 2, 27, 47, 50, 48, 48, 94, 6, 53, 47, 87, 5, 49, 62,
        37, 46, 136, 0, 5, 49, 57, 76, 12, 50, 43, 54, 42, 133, 0, 14, 46, 147, 0, 0, 101, 4, 45, 73, 185, 1, 0, 0,
        2, 121, 0, 85, 1, 48, 31, 55, 100, 4, 45, 134, 0, 45,
    ]);
    const CLAUDE: Sends = |n| (RECORDED.0[n % 126], f64::from(RECORDED.1[n % 126]) / 1000.0);

    /// What such an agent said in so many seconds, seen by a screen of 60, with a stop of two seconds after the first half if
    /// it `stops`. As `play`, with the end 40 ms after the last piece.
    fn hears(sends: Sends, seconds: f64, stops: bool) -> (Letters, Letters, f64) {
        sees(sends, seconds, stops, |_| 1.0 / 60.0)
    }

    /// The same where the nth picture comes so many seconds after the one before it.
    fn sees(sends: Sends, seconds: f64, stops: bool, apart: fn(usize) -> f64) -> (Letters, Letters, f64) {
        let (mut flow, id) = (Flow::default(), (ThingId::new(), ItemId::new()));
        let words = "The reader takes a piece as soon as it is there and never waits for one. ".repeat(200);
        let (mut came, mut left, mut next, mut n, mut out) = (vec![], vec![], 1.0, 0, String::new());
        let (mut from, mut ends) = (0, None);
        let mut clock = 1.0;
        for i in 0.. {
            clock += if i == 0 { 0.0 } else { apart(i) };
            while next <= clock && ends.is_none() {
                let (letters, pause) = sends(n);
                say(&mut flow, id, from as u64, &words[from..from + letters], clock);
                from += letters;
                came.push((clock, from));
                let half = 1.0 + seconds / 2.0;
                let stop = if stops && (next..next + pause).contains(&half) { 2.0 } else { 0.0 };
                (n, next) = (n + 1, next + pause + stop);
                if next > 1.0 + seconds {
                    ends = Some(clock + 0.04);
                }
            }
            let mut now = vec![];
            if ends.is_some_and(|it| it <= clock) {
                ends = Some(f64::MAX);
                now = flow.heard(vec![end(id.0)], clock);
            }
            for down in now.into_iter().chain(flow.step(clock).into_iter().map(|it| it.1)) {
                let Down::Grow { at, text, .. } = down else {
                    assert_eq!(out, words[..from], "the end came before the words");
                    return (left, came, clock);
                };
                assert_eq!(at as usize, out.len(), "nothing twice and nothing missing");
                out.push_str(&text);
                left.push((clock, out.len()));
            }
            assert!(clock < 100.0, "it never ends");
        }
        unreachable!()
    }

    /// The share of the time in which nothing came for longer than 0.15 s, and the longest of these times.
    fn stands(left: &[(f64, usize)], from: f64, to: f64) -> (f64, f64) {
        let gaps = left.windows(2).filter(|w| w[0].0 >= from && w[1].0 <= to).map(|w| w[1].0 - w[0].0);
        let long: Vec<_> = gaps.filter(|gap| *gap > 0.15).collect();
        (long.iter().sum::<f64>() / (to - from), long.into_iter().fold(0.0, f64::max))
    }

    /// 120 letters every half second were out in 0.3 s, and then nothing moved until the next.
    #[test]
    fn whoever_sends_much_and_seldom_is_read_as_evenly() {
        for (name, sends) in [
            ("today", TODAY),
            ("large", LARGE),
            ("halves", HALVES),
            ("lines", LINES),
            ("letters", LETTERS),
            ("fours", FOURS),
            ("sixes", SIXES),
        ] {
            let (left, came, ended) = hears(sends, 16.0, false);
            let last = came.last().unwrap().0;
            assert!(left[0].0 - came[0].0 < 0.001, "{name}: the first word came after {:.3} s", left[0].0 - came[0].0);
            // Who sends small and often has little left at the end.
            let ends = if ["today", "letters"].contains(&name) { ENDS } else { LATEST };
            assert!(
                ended - last <= 0.04 + ends + STEP + 1.5 / 60.0,
                "{name}: the end came {:.3} s later",
                ended - last
            );
            let rush = left.windows(2).filter(|w| w[1].0 > last).map(|w| w[1].1 - w[0].1).max().unwrap_or(0);
            assert!(rush <= 24, "{name}: {rush} letters at once at the end");
            // How often it sends is known from its second pause on.
            let known = came.iter().find(|it| it.0 >= 2.5).unwrap().0;
            let (share, longest) = stands(&left, known, last);
            assert!(share < 0.05 && longest < 0.2, "{name}: stands {share:.2} of the time, {longest:.3} s at once");
            let most = left.windows(2).filter(|w| w[1].0 <= last).map(|w| w[1].1 - w[0].1).max().unwrap();
            assert!(most <= 24, "{name}: {most} letters at once");
            for (when, to) in &came {
                let out = left.iter().find(|(_, out)| out >= to).unwrap().0;
                assert!(out - when <= 1.5, "{name}: {to} came at {when:.3} and left at {out:.3}");
            }
        }
    }

    /// How long the pieces after the nth wait until all of each is there.
    fn waits((left, came, _): &(Letters, Letters, f64), after: usize) -> Vec<f64> {
        let waits = |(when, to): &(f64, usize)| left.iter().find(|(_, out)| out >= to).unwrap().0 - when;
        came.iter().skip(after).map(waits).collect()
    }

    fn usual(all: &[f64]) -> f64 {
        all.iter().sum::<f64>() / all.len() as f64
    }

    /// Small and often, and once nothing for a second. That is no habit: what comes then waits as long as before. Nor is it one
    /// to do something else for a while, or what it did long ago.
    #[test]
    fn one_stop_is_no_habit() {
        const ONCE: Sends = |n| (TODAY(n).0, if n == 60 { 1.0 } else { TODAY(n).1 });
        const WORKS: Sends = |n| (TODAY(n).0, if [50, 60].contains(&n) { 2.0 } else { TODAY(n).1 });
        const BEGINS: Sends = |n| if n < 12 { FOURS(n) } else { TODAY(n) };
        let never = usual(&waits(&hears(TODAY, 20.0, false), 90));
        for (name, sends, after) in [("once", ONCE, 61), ("works", WORKS, 61), ("begins", BEGINS, 90)] {
            let waits = usual(&waits(&hears(sends, 20.0, false), after));
            assert!(waits < never + 0.01, "{name}: {waits:.3} s and else {never:.3} s");
        }
    }

    /// It was taken for one that sends seldom because of its two bursts, and for five seconds all of its words came half a second
    /// late. The owner of 0.0.11: "It was really good, 0.09, 0.010, about how fast it came out."
    #[test]
    fn who_begins_in_bursts_is_no_agent_that_sends_seldom() {
        let mut all = waits(&hears(CLAUDE, 6.0, false), 0);
        all.sort_by(f64::total_cmp);
        let (middle, most) = (all[all.len() / 2], all[all.len() * 4 / 5]);
        assert!(middle < 0.21 && most < 0.26, "a piece waits {middle:.3} s, and one of five longer than {most:.3} s");
    }

    /// The most that came within 0.18 s. So long a word fades in, so this is what one sees come at once.
    fn at_once(left: &[(f64, usize)]) -> usize {
        let by = |clock: f64| left.iter().rev().find(|it| it.0 <= clock).map_or(0, |it| it.1);
        left.iter().map(|it| it.1 - by(it.0 - 0.18)).max().unwrap()
    }

    /// A note between two steps, as Claude Code sends them: recorded on 1 January, four of five came whole in one moment, in up
    /// to 73 pieces of some letters, and the next step right behind them. Of a few the first letters came a second `before`.
    /// Gives the letters that left and when the next step was heard, from the moment on when all of it was there.
    fn note(flow: &mut Flow, thing: ThingId, letters: usize, before: f64) -> (Letters, f64) {
        let (id, began) = ((thing, ItemId::new()), 50.0);
        let words = "The reader takes a piece as soon as it is there and never waits for one. ".repeat(20);
        let (mut from, mut ends, mut left, mut out) = (0, false, vec![], 0);
        for n in 0..600 {
            let clock = began + f64::from(n) / 60.0;
            while from < letters && (from == 0 || clock - began >= before) {
                let to = (from + 14).min(letters);
                assert!(say(flow, id, from as u64, &words[from..to], clock).is_empty());
                from = to;
            }
            let mut now = vec![];
            if from == letters && !std::mem::replace(&mut ends, true) {
                now = flow.heard(vec![end(thing)], clock);
            }
            for down in now.into_iter().chain(flow.step(clock).into_iter().map(|it| it.1)) {
                let Down::Grow { at, text, .. } = down else {
                    assert_eq!(out, letters, "the next step came before the words");
                    return (left, clock - began - before);
                };
                assert_eq!(at as usize, out, "nothing twice and nothing missing");
                out += text.len();
                left.push((clock - began - before, out));
            }
        }
        panic!("it never ends");
    }

    /// Of 430 letters 390 were there within a fifth of a second: five lines at once, which one does not see being written. The
    /// owner of 0.0.13: "fat pastes sometimes instead of smooth streaming".
    #[test]
    fn a_note_that_comes_whole_in_one_moment_is_written_and_not_pasted() {
        for talked in [false, true] {
            for (letters, before) in [(100, 0.0), (141, 0.0), (220, 0.0), (430, 0.0), (440, 1.05), (1353, 0.0)] {
                let (mut flow, thing) = (Flow::default(), ThingId::new());
                if talked {
                    // An answer before it came small and often.
                    let (id, line) = ((thing, ItemId::new()), "It comes as it is written. ");
                    for n in 0..40 {
                        say(&mut flow, id, n * line.len() as u64, line, 1.0 + n as f64 / 10.0);
                        flow.step(1.0 + n as f64 / 10.0);
                    }
                    flow.out();
                }
                let (left, ended) = note(&mut flow, thing, letters, before);
                let name = format!("{letters} letters, {before} s, talked {talked}");
                assert!(left[0].0 + before < 0.001, "{name}: the first word is there at once");
                // About a line, and two of what is long.
                let (most, longest) = (at_once(&left), if letters > 500 { (180, 2.0) } else { (100, 1.15) });
                assert!(most <= longest.0, "{name}: {most} letters at once");
                assert!(ended < longest.1, "{name}: the next step waits for {ended:.2} s");
                let stood = left.windows(2).filter(|w| w[0].0 >= 0.0).map(|w| w[1].0 - w[0].0).fold(0.0, f64::max);
                assert!(stood < 0.08, "{name}: nothing for {stood:.3} s");
            }
        }
    }

    const TALKS: &str = "The reader takes a piece as soon as it is there and never waits for one. ";

    /// Sixty pictures a second from `clock` on, until the end of it is heard. Gives how many letters there were after how long,
    /// beside those of before, and when that end came.
    fn leaves(flow: &mut Flow, clock: f64, before: usize) -> (Letters, f64) {
        let (mut left, mut out) = (vec![(0.0, before)], before);
        for n in 0..600 {
            let after = f64::from(n) / 60.0;
            for (_, down) in flow.step(clock + after) {
                let Down::Grow { text, .. } = down else { return (left, after) };
                out += text.chars().count();
                left.push((after, out));
            }
        }
        panic!("it never ends");
    }

    /// 1,300 letters in one piece, and the end with them: about two seconds of writing, whatever came before it.
    fn is_written((left, ended): &(Letters, f64), name: &str) {
        let most = at_once(left);
        assert!(most <= 180 && (1.4..2.2).contains(ended), "{name}: {most} letters at once, over after {ended:.2} s");
    }

    /// What came right before it taught its pace. That pace was taken from the long piece itself, so all of it was there in a third
    /// of a second.
    #[test]
    fn a_long_piece_is_written_whatever_came_before_it() {
        let long = TALKS.repeat(18);
        // A few small ones close together, in the same words.
        let (mut flow, id) = (Flow::default(), (ThingId::new(), ItemId::new()));
        for n in 0..4 {
            say(&mut flow, id, n * 10, "ten of it ", 1.0 + n as f64 / 10.0);
            (0..6).for_each(|i| _ = flow.step(1.0 + n as f64 / 10.0 + f64::from(i) / 60.0));
        }
        say(&mut flow, id, 40, &long, 1.4);
        flow.heard(vec![end(id.0)], 1.4);
        is_written(&leaves(&mut flow, 1.4, 0), "behind small ones");
        // More and seldom, and then an answer of its own that comes whole.
        let (mut flow, thing, id) = (Flow::default(), ThingId::new(), ItemId::new());
        let words = |n, id, text: &str, done| {
            let items = vec![item(thing, n, id, Body::Words { text: text.into(), done })];
            Down::Items { thing, rev: n, items, older: None, anew: false }
        };
        flow.heard(vec![words(1, ItemId::new(), "Before.", true), words(2, id, "It begins. ", false)], 1.0);
        for n in 0..3 {
            let clock = 1.0 + n as f64 / 2.0;
            say(&mut flow, (thing, id), 11 + n * 100, &TALKS.repeat(2)[..100], clock);
            (0..30).for_each(|i| _ = flow.step(clock + f64::from(i) / 60.0));
        }
        flow.out();
        let next = ItemId::new();
        flow.heard(vec![words(3, next, &long, false), words(3, next, &long, true)], 3.5);
        is_written(&leaves(&mut flow, 3.5, 4), "behind seldom ones");
    }

    /// A line or two each fifth of a second. Each was taken for one that was written before, and its words ran 1.7 s behind.
    #[test]
    fn who_sends_a_line_or_two_at_a_time_is_read_as_it_writes() {
        let all: [(usize, Sends); 3] = [
            (100, |n| (100, [0.2, 0.24][n % 2])),
            (150, |n| (150, [0.2, 0.24][n % 2])),
            (250, |n| (250, [0.2, 0.24][n % 2])),
        ];
        for (letters, sends) in all {
            let mut all = waits(&hears(sends, 9.0, false), 0);
            all.sort_by(f64::total_cmp);
            let (most, worst) = (all[all.len() * 4 / 5], all[all.len() - 1]);
            assert!(
                most < 0.45 && worst < 1.0,
                "{letters}: of five one waits longer than {most:.2} s, one {worst:.2} s"
            );
        }
    }

    /// A letter of Chinese takes three bytes, and it was given the time of three.
    #[test]
    fn a_letter_has_its_time_however_many_bytes_it_takes() {
        let took = |text: &str| {
            let (mut flow, id) = (Flow::default(), (ThingId::new(), ItemId::new()));
            say(&mut flow, id, 0, &text.repeat(100), 1.0);
            flow.heard(vec![end(id.0)], 1.0);
            leaves(&mut flow, 1.0, 0).1
        };
        let (latin, chinese) = (took("one two six "), took("请在星期六之前写好标签。"));
        assert!((latin - chinese).abs() < 0.1, "{latin:.2} s and {chinese:.2} s for as many letters");
    }

    /// Who presses Stop wants it to be over. It was still being written for two seconds.
    #[test]
    fn what_was_stopped_is_not_written_to_its_end() {
        let (mut flow, id) = (Flow::default(), (ThingId::new(), ItemId::new()));
        say(&mut flow, id, 0, &TALKS.repeat(18), 1.0);
        (0..12).for_each(|n| _ = flow.step(1.0 + f64::from(n) / 60.0));
        let stopped = Body::Ended(Ended { why: Why::Stopped, ..Ended::default() });
        let items = vec![item(id.0, 9, ItemId::new(), stopped)];
        flow.heard(vec![Down::Items { thing: id.0, rev: 9, items, older: None, anew: false }], 1.2);
        let ended = leaves(&mut flow, 1.2, 0).1;
        assert!(ended <= LATEST + 2.0 * STEP, "it ends after {ended:.2} s");
    }

    /// Two were through in the same moment, and one list said both. All that waited of the first came at once then: a whole answer,
    /// pasted. And who had nothing to say waited for both.
    #[test]
    fn each_session_rests_as_soon_as_its_own_words_are_there() {
        let (long, short, other) = (ThingId::new(), ThingId::new(), ThingId::new());
        let mut flow = Flow::default();
        for (thing, text) in [(long, &*TALKS.repeat(18)), (short, "That is all. ")] {
            say(&mut flow, (thing, ItemId::new()), 0, text, 1.0);
            flow.heard(vec![end(thing)], 1.0);
        }
        let now = flow.heard(vec![list(7, &[(long, Mark::Fresh), (other, Mark::Fresh), (short, Mark::Asks)])], 1.0);
        assert_eq!(said(&now), [(0, vec![other])], "it has no words here, and the list is not whole");
        let (mut left, mut out, mut rests) = (vec![], 0, vec![]);
        for n in 0..240 {
            let after = f64::from(n) / 60.0;
            let now: Vec<_> = flow.step(1.0 + after).into_iter().map(|it| it.1).collect();
            let more: usize = now
                .iter()
                .filter(|it| matches!(it, Down::Grow { thing, .. } if *thing == long))
                .map(|it| text(it).len())
                .sum();
            out += more;
            left.extend((more > 0).then_some((after, out)));
            rests.extend(said(&now).into_iter().map(|it| (after, it)));
        }
        let [(first, (0, one)), (last, (0, two)), (whole, (7, none))] = &rests[..] else { panic!("{rests:?}") };
        assert!(one[..] == [short] && *first < 0.3, "its few words are there: {rests:?}");
        assert!(two[..] == [long] && *last >= left.last().unwrap().0, "behind the last of its own: {rests:?}");
        assert!(none.is_empty() && whole == last, "only now everything of that list is there: {rests:?}");
        assert!(at_once(&left) <= 180, "{} letters at once", at_once(&left));
        assert!(flow.next().is_none());
    }

    /// The rows of each list, by what they are about, and up to where that list goes.
    fn said(all: &[Down]) -> Vec<(u64, Vec<ThingId>)> {
        let one = |it: &Down| match it {
            Down::Rows { rev, rows, .. } => Some((*rev, rows.iter().filter_map(|it| it.id().map(ThingId)).collect())),
            _ => None,
        };
        all.iter().filter_map(one).collect()
    }

    /// The long answer of one session held up what one did in another: its "done", and whatever else the engine said.
    #[test]
    fn what_goes_on_elsewhere_waits_for_no_words() {
        let (mut flow, here, other) = (Flow::default(), ThingId::new(), ThingId::new());
        say(&mut flow, (here, ItemId::new()), 0, &TALKS.repeat(18), 1.0);
        let mine = item(here, 3, ItemId::new(), Body::Note("And the lids?".into()));
        let sent = Down::Items { thing: here, rev: 3, items: vec![mine], older: None, anew: false };
        assert!(flow.heard(vec![sent, list(2, &[(here, Mark::Fresh)])], 1.0).is_empty());
        assert_eq!(kinds(&flow.heard_done(other, 1.0)), ["done"]);
        let more = flow.heard(vec![list(3, &[(other, Mark::Asks)]), Down::Clock(9)], 1.0);
        assert_eq!(kinds(&more), ["list 0", "other"]);
        // What came of something in this one is behind what it did.
        assert!(flow.heard_done(here, 1.0).is_empty());
        let all: Vec<_> = flow.out().into_iter().map(|it| it.1).collect();
        assert_eq!(kinds(&all)[1..], ["items", "list 0", "done", "list 3"]);
        assert!(flow.heard_done(here, 1.1).len() == 1, "and no later than that");
    }

    /// Of a model that writes 1,500 letters a second each piece is more than a line. It is being written all the same, and nobody
    /// waits for it.
    #[test]
    fn who_writes_fast_all_the_time_is_not_held_back() {
        let all = hears(|_| (150, 0.1), 9.0, false);
        let (last, worst) = (all.1.last().unwrap().0, waits(&all, 0).into_iter().fold(0.0, f64::max));
        assert!(worst < 0.5 && all.2 - last < 0.3, "a piece waits {worst:.2} s, the end {:.2} s", all.2 - last);
    }

    /// However rarely it sends, its words do not wait longer for that.
    #[test]
    fn no_word_waits_longer_than_it_says() {
        let all = waits(&hears(|_| (130, 1.4), 16.0, false), 0);
        let worst = all.into_iter().fold(0.0, f64::max);
        assert!(worst < 1.3, "{worst:.3} s");
    }

    /// Each time words leave, their thought is laid out again.
    #[test]
    fn who_sends_seldom_costs_fewer_steps() {
        for (name, sends, most) in [("lines", LINES, 17.0), ("sixes", SIXES, 22.0)] {
            let (left, ..) = hears(sends, 16.0, false);
            let steps = left.len() as f64 / 16.0;
            assert!(steps < most, "{name}: {steps:.1} a second");
        }
    }

    /// Every fifth picture comes 0.3 s late. That is no pause of the agent, and nothing waits longer because of it.
    #[test]
    fn a_full_computer_is_no_slow_agent() {
        let full = sees(TODAY, 16.0, false, |n| if n % 5 == 4 { 0.3 } else { 1.0 / 60.0 });
        let usual = usual(&waits(&full, 0));
        assert!(usual < 0.6, "a word waits {usual:.3} s");
    }

    /// What it had sent is read to its end as evenly as before, and then nothing. The pause itself teaches nothing.
    #[test]
    fn an_agent_that_stops_is_seen_to_stop() {
        for (name, sends) in [("today", TODAY), ("large", LARGE), ("halves", HALVES), ("lines", LINES)] {
            let (left, came, _) = hears(sends, 16.0, true);
            let at = came.windows(2).position(|w| w[1].0 - w[0].0 > 1.8).unwrap();
            let (stopped, again) = (came[at], came[at + 1].0);
            let out = left.iter().find(|it| it.1 >= stopped.1).unwrap().0;
            let way: Vec<_> = left.iter().copied().filter(|it| (stopped.0..=out).contains(&it.0)).collect();
            assert!(out - stopped.0 < 1.4, "{name}: it drips for {:.3} s", out - stopped.0);
            assert!(stands(&way, stopped.0, out).1 < 0.2, "{name}: {way:?}");
            assert!(
                left.iter().any(|it| it.0 >= again && it.0 - again < 0.001),
                "{name}: the next word is there at once"
            );
            let after = came[at + 2].0;
            let (share, longest) = stands(&left, after, came.last().unwrap().0);
            assert!(share < 0.05 && longest < 0.2, "{name}: then {share:.2} of the time, {longest:.3} s at once");
        }
    }

    fn item(thing: ThingId, n: u64, id: ItemId, body: Body) -> Item {
        Item { id, thing, n, rev: n, at: 0, run: None, stands: None, body }
    }

    /// The engine sends the first piece of new words with the place where they stand. A whole line of it was there at once, and
    /// then nothing for a second.
    #[test]
    fn the_first_piece_of_an_answer_flows_like_the_others() {
        let items = |thing, all: Vec<Item>, older| Down::Items { thing, rev: 9, items: all, older, anew: false };
        let line = "The reader takes a piece as soon as it is there and never waits for a second one of them.";
        let here = |down: &Down| match down {
            Down::Items { items, .. } => match &items.last().unwrap().body {
                Body::Words { text, .. } | Body::Thought { text, .. } => text.clone(),
                _ => String::new(),
            },
            down => text(down).into(),
        };
        for thinks in [false, true] {
            let body = |text: &str| {
                if thinks {
                    Body::Thought { text: text.into(), took: None }
                } else {
                    Body::Words { text: text.into(), done: false }
                }
            };
            let (mut flow, thing, id) = (Flow::default(), ThingId::new(), ItemId::new());
            let before = item(thing, 1, ItemId::new(), Body::Words { text: "Before.".into(), done: true });
            flow.heard(vec![items(thing, vec![before], Some(false))], 1.0);
            // New, and it came by itself.
            let now = flow.heard(vec![items(thing, vec![item(thing, 2, id, body(line))], None)], 5.0);
            let mut there: String = now.iter().map(here).collect();
            assert_eq!((now.len(), &*there), (1, "The "), "its place is there at once, with a word in it");
            let (mut most, mut half) = (0, String::new());
            for n in 0..60 {
                let more: String = flow.step(5.0 + f64::from(n) / 60.0).iter().map(|it| here(&it.1)).collect();
                most = most.max(more.len());
                there += &more;
                if n == 12 {
                    half.clone_from(&there);
                }
            }
            assert_eq!(there, line, "nothing twice and nothing missing");
            assert!(most <= 16 && half.len() < 60, "{most} letters at once, {half:?} after 0.2 s");
            // It is known: whatever says it once more says all of it.
            for (n, older) in [(2, None), (3, Some(false)), (9, Some(true))] {
                let known = items(thing, vec![item(thing, n, id, body(line))], older);
                assert_eq!(flow.heard(vec![known], 9.0).iter().map(here).collect::<String>(), line, "{n} {older:?}");
                assert!(flow.next().is_none());
            }
            // Of a thread that nobody heard of before nobody knows what is new.
            let other = ThingId::new();
            let first = items(other, vec![item(other, 7, id, body(line))], None);
            assert_eq!(flow.heard(vec![first], 9.0).iter().map(here).collect::<String>(), line);
        }
    }

    /// An agent that says many short things at once. One of them left with each picture: after 600 in two seconds the talk was eight
    /// seconds behind, and so was each step between them. It was so since 0.0.8.
    #[test]
    fn many_short_notes_at_once_do_not_wait_for_a_picture_each() {
        let (mut flow, thing) = (Flow::default(), ThingId::new());
        let says = |text: &str, done| Body::Words { text: text.into(), done };
        let some = |n, id, body, older| {
            vec![Down::Items { thing, rev: 9, items: vec![item(thing, n, id, body)], older, anew: false }]
        };
        flow.heard(some(1, ItemId::new(), says("Before.", true), Some(false)), 0.5);
        let (mut told, mut ended, mut latest) = (0_u32, 0_u32, 0.0_f64);
        for n in 0..1_200 {
            let past = f64::from(n) / 60.0;
            let mut now = vec![];
            while told < 600 && f64::from(told) / 300.0 <= past {
                let (id, text) = (ItemId::new(), format!("Line {told}."));
                for done in [false, true] {
                    now.extend(flow.heard(some(2 + u64::from(told), id, says(&text, done), None), 1.0 + past));
                }
                told += 1;
            }
            now.extend(flow.step(1.0 + past).into_iter().map(|it| it.1));
            let over = |it: &&Down| matches!(it, Down::Items { items, .. } if matches!(items[0].body, Body::Words { done: true, .. }));
            for _ in now.iter().filter(over) {
                latest = latest.max(past - f64::from(ended) / 300.0);
                ended += 1;
            }
        }
        assert_eq!(ended, 600, "nothing is missing");
        assert!(latest < 0.5, "the talk was {latest:.1} s behind");
    }

    /// Not every agent sends in pieces. What is whole with its first one is written like the rest: until 0.0.13 it was there at
    /// once, and the owner does not want that ("seeing inline fat pastes sometimes instead of smooth streaming").
    #[test]
    fn an_answer_of_one_piece_flows_and_its_end_waits() {
        let line = "The reader takes a piece as soon as it is there and never waits for a second one. ";
        let items = |thing, n, id, text: &str, done| {
            let items = vec![item(thing, n, id, Body::Words { text: text.into(), done })];
            Down::Items { thing, rev: n, items, older: None, anew: false }
        };
        for (lines, seconds) in [(1, 0.6), (3, 1.0), (16, 2.0), (80, 2.8)] {
            let (mut flow, thing, id) = (Flow::default(), ThingId::new(), ItemId::new());
            let all = line.repeat(lines);
            flow.heard(vec![items(thing, 1, ItemId::new(), "Before.", true)], 1.0);
            let now = flow.heard(vec![items(thing, 2, id, &all, false)], 5.0);
            let [Down::Items { items: first, .. }] = &now[..] else { panic!("{now:?}") };
            assert!(
                matches!(&first[0].body, Body::Words { text, .. } if text == "The "),
                "its first word is there at once"
            );
            assert!(flow.heard(vec![items(thing, 2, id, &all, true)], 5.0).is_empty(), "its end waits");
            let (mut left, mut out, mut clock) = (vec![(5.0, 4)], "The ".to_owned(), 5.0);
            let ended = loop {
                clock += 1.0 / 60.0;
                let now: Vec<_> = flow.step(clock).into_iter().map(|it| it.1).collect();
                let ends = now.iter().any(|it| matches!(it, Down::Items { .. }));
                let more: String = now.iter().map(|it| text(it)).collect();
                out += &more;
                left.extend((!more.is_empty()).then_some((clock, out.len())));
                if ends {
                    break clock - 5.0;
                }
                assert!(clock < 9.0, "it never ends");
            };
            assert_eq!(out, all, "nothing twice and nothing missing, and all of it before its end");
            let (most, may) = (at_once(&left), if lines < 16 { 100 } else { all.len() / 7 });
            assert!(most <= may && ended < seconds, "{lines} lines: {most} letters at once, over after {ended:.2} s");
            assert!(flow.next().is_none(), "and nothing is waited for");
        }
    }

    #[test]
    fn how_long_a_piece_is_on_its_way_is_known_where_somebody_asks() {
        let (mut flow, id) = (Flow::default(), (ThingId::new(), ItemId::new()));
        flow.ways = Some(Ways::default());
        say(&mut flow, id, 0, "One and two and ", 1.0);
        say(&mut flow, id, 16, "three and four ", 1.1);
        let mut clock = 1.1;
        while flow.next().is_some() {
            flow.step(clock);
            clock += 1.0 / 60.0;
        }
        let gone = std::mem::take(&mut flow.ways.as_mut().unwrap().gone);
        let [(16, 0.0, first), (15, since, second)] = gone[..] else { panic!("{gone:?}") };
        assert!((since - 0.1).abs() < 0.001 && first >= 0.1 && second > 0.0 && second < clock - 1.1, "{gone:?}");
        // What somebody who comes back sees at once is on no way.
        say(&mut flow, id, 31, "five ", 9.0);
        flow.out();
        say(&mut flow, (id.0, ItemId::new()), 0, "six ", 9.0);
        flow.step(9.1);
        assert_eq!(flow.ways.unwrap().gone.len(), 1);
    }

    /// Nothing of a table can be seen before the first row under its head is whole (`words::on_its_way`).
    #[test]
    fn the_head_of_a_table_waits_for_nothing() {
        let items = |thing, n, id, text: &str| {
            let items = vec![item(thing, n, id, Body::Words { text: text.into(), done: false })];
            Down::Items { thing, rev: n, items, older: None, anew: false }
        };
        let (mut flow, thing, id) = (Flow::default(), ThingId::new(), ItemId::new());
        flow.heard(vec![items(thing, 1, ItemId::new(), "Before. ")], 1.0);
        let begins = "| Part | What it does | After |\n|---|";
        flow.heard(vec![items(thing, 2, id, begins)], 5.0);
        assert!(flow.next().is_none(), "what is here of it");
        let now = say(&mut flow, (thing, id), begins.len() as u64, "---|--", 5.4);
        assert_eq!(now.iter().map(text).collect::<String>(), "---|--");
        let now =
            say(&mut flow, (thing, id), begins.len() as u64 + 6, "-:|\n| reader | soon |\n| row | sooner |\n", 5.8);
        assert_eq!(now.iter().map(text).collect::<String>(), "-:|\n| reader | soon |\n");
        assert_eq!(flow.waits(id), "| row | sooner |\n");
        flow.out();
        // Of one that comes with its rows only the first one is there at once.
        let (head, rows) =
            ("| Part | After |\n|---|---|\n| reader | soon |\n", "| row | sooner |\n| window | last |\n");
        let whole = |n, id| items(thing, n, id, &format!("{head}{rows}"));
        let id = ItemId::new();
        let now = flow.heard(vec![whole(3, id)], 5.9);
        let [Down::Items { items: there, .. }] = &now[..] else { panic!("{now:?}") };
        assert!(matches!(&there[0].body, Body::Words { text, .. } if text == head), "{there:?}");
        assert_eq!(flow.waits(id), rows);
        assert!(flow.heard(vec![whole(3, id)], 5.9).is_empty(), "the others follow before its end");
        // It never overtakes what stands before it.
        let at = (head.len() + rows.len()) as u64;
        let (more, next) = (say(&mut flow, (thing, id), at, "And more. ", 6.0), ItemId::new());
        assert!(more.is_empty() && flow.heard(vec![items(thing, 4, next, begins)], 6.0).is_empty());
        assert!(say(&mut flow, (thing, next), begins.len() as u64, "---|---:|\n", 6.0).is_empty());
    }

    /// How it sent in its last answer is the first guess in a new thread. Of another agent it says nothing.
    #[test]
    fn a_new_thread_knows_how_its_agent_sends() {
        let burst = |flow: &mut Flow, id, from: usize, clock: f64| {
            let mut at = 0;
            for n in 0..4 {
                let (letters, words) = (FOURS(n).0, "nine more ".repeat(5));
                say(flow, id, (from + at) as u64, &words[..letters], clock + 0.016 * n as f64);
                at += letters;
            }
            at
        };
        // What is left of its first burst after a quarter of a second.
        let left = |agent: &str| {
            let (mut flow, one, two) =
                (Flow::default(), (ThingId::new(), ItemId::new()), (ThingId::new(), ItemId::new()));
            flow.answers(HERE, one.0, "one");
            let mut at = 0;
            for n in 0..6 {
                let clock = 1.0 + 0.55 * f64::from(n);
                at += burst(&mut flow, one, at, clock);
                (4..33).for_each(|n| _ = flow.step(clock + f64::from(n) / 60.0));
            }
            flow.out();
            flow.answers(HERE, two.0, agent);
            burst(&mut flow, two, 0, 9.0);
            (3..16).for_each(|n| _ = flow.step(9.0 + f64::from(n) / 60.0));
            flow.waits(two.1).len()
        };
        let (same, other) = (left("one"), left("another"));
        assert!(same > 40 && other < 20, "{same} and {other} letters");
    }

    /// Its next answer begins with a short piece, and what is known of its pauses is no reason to wait for that.
    #[test]
    fn the_first_word_of_the_next_answer_waits_for_nothing() {
        let (mut flow, thing, item) = (Flow::default(), ThingId::new(), ItemId::new());
        for n in 0..5 {
            say(&mut flow, (thing, item), n * 90, &"nine more ".repeat(9), 1.0 + n as f64);
        }
        flow.heard(vec![end(thing)], 5.0);
        flow.out();
        say(&mut flow, (thing, ItemId::new()), 0, "The till is ", 30.0);
        let now: String = flow.step(30.0).iter().map(|(_, down)| text(down)).collect();
        assert!(now.starts_with("The "), "{now:?}");
    }

    /// Half a minute of three parts in turn, as a step or the end of an answer parts them. `luck` says which pictures come
    /// late and which pieces stand still in the engine and then come together. Gives the most letters at once in a picture
    /// on its time and in a late one, and how many never came.
    fn storm(sends: Sends, mut luck: u64, late: u64, stall: u64) -> (usize, usize, usize) {
        let mut of = |many: u64| {
            luck ^= luck << 13;
            luck ^= luck >> 7;
            luck ^= luck << 17;
            luck % many
        };
        let words = "The reader takes a piece as soon as it is there and never waits for one. ".repeat(100);
        let (mut flow, thing, mut item) = (Flow::default(), ThingId::new(), ItemId::new());
        let (mut came, mut next, mut until, mut from) = (vec![], 1.0, 0.0f64, 0);
        for n in 0.. {
            let (letters, pause) = sends(n);
            let to = (from + letters).min(words.len());
            if of(100) < stall {
                until = next + 0.1 + of(400) as f64 / 1000.0;
            }
            came.push((until.max(next), from, to));
            (from, next) = (to, next + pause);
            if to == words.len() {
                break;
            }
        }
        let (mut clock, mut before, mut n, mut begins, mut left) = (1.0, 1.0, 0, 0, 0);
        let (mut usual, mut worst) = (0, 0);
        while n < came.len() || flow.next().is_some() {
            while let Some((_, from, to)) = came.get(n).filter(|it| it.0 <= clock) {
                say(&mut flow, (thing, item), (from - begins) as u64, &words[*from..*to], clock);
                n += 1;
                if n % 9 == 0 {
                    flow.heard(vec![end(thing)], clock);
                    (item, begins) = (ItemId::new(), *to);
                }
            }
            let out: usize = flow.step(clock).iter().map(|(_, down)| text(down).len()).sum();
            let most = if clock - before < 0.03 { &mut usual } else { &mut worst };
            *most = out.max(*most);
            left += out;
            before = clock;
            clock += if of(100) < late { 0.04 + of(250) as f64 / 1000.0 } else { 0.016 };
        }
        (usual, worst, words.len() - left)
    }

    /// What comes behind the end of a part was let go with it, all at once, also when the computer had nothing to do.
    #[test]
    fn the_end_of_one_part_does_not_throw_the_next() {
        for luck in 1..200 {
            let (usual, _, lost) = storm(TODAY, luck, 0, 0);
            // 16 with 60 steps a second. With 30 each carries the letters of two.
            assert!(usual <= 32 && lost == 0, "{usual} letters at once, {lost} lost, luck {luck}");
        }
    }

    /// Others build: one picture in twelve comes up to 290 ms late, and one piece in seven stands still for up to half a second.
    #[test]
    fn words_come_evenly_when_the_computer_is_full() {
        for luck in 1..200 {
            let (usual, worst, lost) = storm(TODAY, luck, 8, 15);
            // 40 with 60 steps a second, as above. A late picture has no more than before.
            assert!(
                usual < 80 && worst < 120 && lost == 0,
                "{usual} letters at once, {worst} in a late picture, {lost} lost, luck {luck}"
            );
        }
    }

    /// The same with agents that send otherwise. After a stop of the engine several of their pieces come together, and at the
    /// end of a part all of them have to be there in time.
    #[test]
    fn no_word_is_lost_or_thrown_however_an_agent_sends() {
        for (name, sends) in [
            ("large", LARGE),
            ("halves", HALVES),
            ("lines", LINES),
            ("letters", LETTERS),
            ("fours", FOURS),
            ("sixes", SIXES),
        ] {
            for luck in 1..100 {
                let (usual, worst, lost) = storm(sends, luck, 8, 15);
                assert!(
                    usual <= 80 && worst <= 80 && lost == 0,
                    "{name}: {usual} letters at once, {worst} in a late picture, {lost} lost, luck {luck}"
                );
            }
        }
    }

    #[test]
    fn a_word_that_is_not_whole_waits_for_its_end_or_its_time() {
        let (mut flow, id) = (Flow::default(), (ThingId::new(), ItemId::new()));
        say(&mut flow, id, 0, "one two thr", 1.0);
        let mut seen = String::new();
        let mut clock = 1.0;
        while clock < 1.0 + HOLDS - STEP {
            seen.extend(flow.step(clock).iter().map(|(_, down)| text(down)));
            assert!(!seen.contains("th"), "{seen}");
            clock += STEP;
        }
        assert_eq!(seen, "one two ");
        for clock in [clock, 1.0 + HOLDS + STEP, 1.0 + HOLDS + 3.0 * STEP] {
            seen.extend(flow.step(clock).iter().map(|(_, down)| text(down)));
        }
        assert_eq!(seen, "one two thr", "its time is up");
        assert!(flow.next().is_none(), "and nothing is waited for");
    }

    /// A long address holds up nothing. Thousands of letters in one moment were there within a second: seven lines in the time
    /// in which one word fades in, and that looks as if it was pasted. They flow now, and it never takes longer than this.
    #[test]
    fn much_leaves_fast() {
        let address = format!("see https://example.com/{} and more ", "a".repeat(200));
        for (words, seconds, most) in [(address, 1.0, 235), ("one two three ".repeat(400), 2.6, 480)] {
            let (mut flow, id) = (Flow::default(), (ThingId::new(), ItemId::new()));
            say(&mut flow, id, 0, &words, 1.0);
            let (mut clock, mut seen, mut left) = (1.0, 0, vec![]);
            while flow.next().is_some() {
                seen += flow.step(clock).iter().map(|(_, down)| text(down).len()).sum::<usize>();
                left.push((clock, seen));
                clock += STEP;
            }
            assert!(seen == words.len() && clock < 1.0 + seconds, "{seen} of {} at {clock}", words.len());
            let once = at_once(&left);
            assert!(once <= most, "{once} letters at once");
        }
    }

    #[test]
    fn what_is_not_words_never_overtakes_the_words_of_its_thread() {
        let (mut flow, one, two) = (Flow::default(), (ThingId::new(), ItemId::new()), (ThingId::new(), ItemId::new()));
        say(&mut flow, one, 0, "first words ", 1.0);
        say(&mut flow, two, 0, "of another", 1.0);
        let rows = Down::Rows { rev: 1, rows: vec![], anew: false };
        assert_eq!(flow.heard(vec![rows], 1.0).len(), 1, "a list has nothing to do with it");
        assert!(flow.heard(vec![end(one.0)], 1.0).is_empty(), "the end waits");
        say(&mut flow, (one.0, ItemId::new()), 0, "and more ", 1.0);
        let bye = |flow: &mut Flow| flow.heard(vec![Down::Bye { words: "the end".into() }], 1.0);
        let now = bye(&mut flow);
        let [first, Down::Items { .. }, more, other, Down::Bye { .. }] = &now[..] else { panic!("{now:?}") };
        assert_eq!([text(first), text(more), text(other)], ["first words ", "and more ", "of another"]);
        assert!(flow.next().is_none(), "and nothing is waited for");
    }

    /// These threads are doing so.
    fn list(rev: u64, all: &[(ThingId, Mark)]) -> Down {
        let row = |(id, mark): &(ThingId, Mark)| {
            let kind = nova_model::Kind::Thread { pick: None };
            let mut it = nova_model::Thing::new(*id, nova_model::WorkspaceId::new(), kind, "Till".into(), 1);
            it.mark = *mark;
            Row::Thing(it)
        };
        Down::Rows { rev, rows: all.iter().map(row).collect(), anew: false }
    }

    /// What it is, and of which list.
    fn kinds(all: &[Down]) -> Vec<String> {
        let one = |it: &Down| match it {
            Down::Grow { text, .. } => text.trim().to_owned(),
            Down::Items { .. } => "items".into(),
            Down::Rows { rev, .. } => format!("list {rev}"),
            Down::Done { .. } => "done".into(),
            _ => "other".into(),
        };
        all.iter().map(one).collect()
    }

    /// A question is written, and then the list says that this thread asks. For 150 ms there was "Needs you" without a question.
    #[test]
    fn a_thread_neither_asks_nor_rests_before_what_it_said_is_there() {
        let works = Mark::Working { work: nova_model::Work::default() };
        for mark in [Mark::Asks, Mark::Fresh, Mark::Stopped] {
            let (mut flow, one) = (Flow::default(), (ThingId::new(), ItemId::new()));
            say(&mut flow, one, 0, "the last words ", 1.0);
            let still = flow.heard(vec![list(1, &[(one.0, works), (ThingId::new(), mark)])], 1.0);
            assert_eq!(kinds(&still), ["list 1"], "it works, and another one has no words here");
            let got = Down::Got { id: 1, got: Ok(nova_model::Got::Older { items: vec![], older: false }) };
            let now = flow.heard(vec![end(one.0), list(2, &[(one.0, mark)]), list(3, &[(one.0, works)]), got], 1.0);
            assert_eq!(kinds(&now), ["other"], "{mark:?}: it waits, and nothing later about it overtakes it");
            let mut all = vec![];
            for n in 1..=12 {
                all.extend(flow.step(1.0 + f64::from(n) / 60.0).into_iter().map(|it| it.1));
            }
            let all = kinds(&all);
            let words = all.iter().position(|it| it == "items").expect("within 200 ms");
            assert_eq!(all[words..], ["items", "list 0", "list 0", "list 3"], "{mark:?}: {all:?}");
        }
    }

    /// A list goes in parts then, and only the last of them says up to where it goes: who loses the line before that asks for all
    /// of it again.
    #[test]
    fn a_list_about_two_threads_is_whole_when_both_have_said_their_words() {
        let ids = [ThingId::new(), ThingId::new()];
        let mut flow = Flow::default();
        for id in ids {
            say(&mut flow, (id, ItemId::new()), 0, "words ", 1.0);
        }
        let mut all = flow.heard(vec![end(ids[0]), end(ids[1])], 1.0);
        assert!(all.is_empty());
        all.extend(flow.heard(vec![list(2, &[(ids[0], Mark::Fresh), (ids[1], Mark::Fresh)]), list(3, &[])], 1.0));
        all.extend(flow.out().into_iter().map(|it| it.1));
        assert_eq!(kinds(&all), ["words", "items", "list 0", "words", "items", "list 0", "list 3"]);
        // A list that begins anew makes void what was before, so all of that is heard first.
        say(&mut flow, (ids[0], ItemId::new()), 0, "more ", 2.0);
        assert!(flow.heard(vec![end(ids[0]), list(4, &[(ids[0], Mark::Asks)])], 2.0).is_empty());
        let anew = Down::Rows { rev: 5, rows: vec![], anew: true };
        assert_eq!(kinds(&flow.heard(vec![anew], 2.0)), ["more", "items", "list 0", "list 4", "list 5"]);
        assert!(flow.next().is_none());
    }

    #[test]
    fn a_piece_that_does_not_fit_goes_to_the_desk_as_it_is() {
        let (mut flow, id) = (Flow::default(), (ThingId::new(), ItemId::new()));
        say(&mut flow, id, 0, "one ", 1.0);
        let now = say(&mut flow, id, 9, "two", 1.0);
        assert!(matches!(&now[..], [one, Down::Grow { at: 9, .. }] if text(one) == "one "), "{now:?}");
        assert!(flow.next().is_none());
    }
}
