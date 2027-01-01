//! How much there is to read while an agent works, counted as `reads.py` of the lead counts it in a film (#755, number 182): "it's
//! really annoying to track what's going on and really hard to just watch it work".

use super::*;
use nova_desk::{Is, Part};

/// So many words came new into sight in 0.0.10 in this very turn: 189. In 0.0.14 they were 422.
const WORDS: usize = 200;
/// So long a line stands at least, or it only flickers.
const STANDS: f64 = 1_000.0;
/// In so many pictures a line is gone that goes into another one: a quarter of a second.
const FOLDS: usize = 15;
/// So many of the last steps stay in sight.
const LAST: usize = 3;

fn words(says: &str) -> usize {
    says.split_whitespace().filter(|it| it.chars().any(char::is_alphanumeric)).count()
}

/// The lines of the talk in this picture, above the box.
fn lines(seen: &serde_json::Value) -> HashSet<String> {
    let ends = seen["ends"].as_f64().unwrap();
    let all = seen["lines"].as_array().unwrap().iter();
    let here = all.filter(|it| {
        let (y, high) = (it[0].as_f64().unwrap(), it[3].as_f64().unwrap());
        y + high >= 0.0 && y <= ends
    });
    here.map(|it| it[4].as_str().unwrap().trim().to_owned()).filter(|it| !it.is_empty()).collect()
}

/// The words of this line that were not there before. One that grows is not new as a whole.
fn new_in(line: &str, was: &HashSet<String>) -> usize {
    let head = |it: &str| {
        let many = it.chars().count().saturating_sub(3).max(4);
        it.chars().take(many).collect::<String>()
    };
    let grown = was.iter().filter(|old| line.starts_with(&head(old)) || old.starts_with(&head(line)));
    words(line).saturating_sub(grown.map(|it| words(it)).max().unwrap_or(0))
}

/// A line of a step, as long as it is in the talk.
struct Stood {
    from: f64,
    until: f64,
    says: Vec<String>,
}

/// What one has to read of a turn, and how it stands there.
#[derive(Default)]
struct Watched {
    new: usize,
    /// As many came after the turn was over and somebody opened its work and shut it again. In the film of 0.0.10 nobody did.
    opened: usize,
    /// Which words came, and when.
    came: Vec<String>,
    steps: HashMap<nova_desk::RowId, Stood>,
    /// The most steps that stood in sight at once, without one that somebody opened.
    most: usize,
    /// What was said in two places at once, in so many pictures.
    twice: HashMap<String, usize>,
    /// When the page slid and from where, and how many pictures it took for that.
    slides: Vec<(f64, f32)>,
    moving: usize,
}

/// Plays the turn, and opens its work at the end and shuts it again where the film does.
fn watches(s: &mut Screen, reel: Reel) -> Watched {
    let thing = reel.thing.id;
    let (mut it, mut was, mut stood, mut slid) = (Watched::default(), None::<HashSet<String>>, None, false);
    let over = reel.all.iter().rev().find(|it| it.1 == "turn ends").map_or(f64::INFINITY, |it| it.0);
    let presses = reel.presses.iter().map(|it| it.0).fold(f64::INFINITY, f64::min);
    plays_and_presses(s, reel, |s, at| {
        let seen = seen(&mut s.window.ui);
        let now = lines(&seen);
        if let Some(was) = &was {
            for line in now.iter().filter(|it| !was.contains(*it)) {
                let new = new_in(line, was);
                if at < presses {
                    it.new += new
                } else {
                    it.opened += new
                }
                if new > 0 {
                    it.came.push(format!("{:5.1} s {new:2} {line}", at / 1000.0));
                }
            }
        }
        was = Some(now);
        if at >= over {
            return;
        }
        let y = s.window.ui.node(s.one(".talk-scroll")).scroll.y;
        let moves = stood.replace(y).is_some_and(|old: f32| (old - y).abs() > 0.01);
        if moves && !slid {
            it.slides.push((at / 1_000.0, y));
        }
        it.moving += usize::from(moves);
        slid = moves;
        let desk = &s.window.nova.desk;
        let (mut says, mut one_alone) = (vec![], vec![]);
        for at_row in 0..desk.rows(thing) {
            let Some(row) = desk.row(thing, at_row) else { continue };
            // The line that counts says one step alone in its own words.
            if let Is::Quiet { says, .. } = &row.is {
                one_alone.push(says.to_string());
            }
            if row.id.part != Part::Live {
                continue;
            }
            let Is::Live { it: step, .. } = row.is else { continue };
            let line = step.words().to_owned();
            let one = it.steps.entry(row.id).or_insert(Stood { from: at, until: at, says: vec![] });
            one.until = at;
            if !one.says.contains(&line) {
                one.says.push(line.clone());
            }
            says.push(line);
        }
        it.most = it.most.max(says.len());
        let all = seen["lines"].as_array().unwrap().iter().chain(seen["dock"].as_array().unwrap());
        let all: Vec<_> = all.map(|it| (it[0].as_f64().unwrap() as i32, it[4].as_str().unwrap())).collect();
        for line in &says {
            // The same file can be changed twice, and that is two steps.
            let steps = says.iter().chain(&one_alone).filter(|it| it.contains(&**line)).count();
            // What lies within another thing is listed with each of the two.
            let places: HashSet<_> = all.iter().filter(|it| it.1.contains(&**line)).map(|it| it.0).collect();
            if places.len() > steps {
                *it.twice.entry(line.clone()).or_default() += 1;
            }
        }
    });
    it
}

impl Watched {
    /// Those that went into the line that counts before one could read them.
    fn short(&self, over: f64) -> Vec<String> {
        let gone = self.steps.values().filter(|it| it.until < over - 50.0 && it.until - it.from < STANDS - 40.0);
        gone.map(|it| format!("{:.1} s for {:.0} ms: {:?}", it.from / 1000.0, it.until - it.from, it.says)).collect()
    }
}

fn narrow() -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(NARROW, 860.0, 1.0);
    s.window.rate.screen = 60.0;
    s
}

/// "One step is said once, in one place, in words that do not change, and the last three stay in sight" (LEAD, 1 January, #755).
#[test]
fn there_is_little_to_read_while_an_agent_works() {
    let mut s = narrow();
    let reel = chapters(&mut s);
    let over = reel.all.iter().find(|it| it.1 == "turn ends").unwrap().0;
    let it = watches(&mut s, reel);
    let other: Vec<_> = it.steps.values().filter(|it| it.says.len() > 1).map(|it| it.says.join(" > ")).collect();
    let motion = it.moving as f64 / 60.0;
    let (short, slides) = (it.short(over), it.slides.len());
    println!(
        "{} new words and {} when it is opened, {} steps with other words, {} said twice, {} gone at once, {slides} slides in {motion:.1} s",
        it.new,
        it.opened,
        other.len(),
        it.twice.len(),
        short.len()
    );
    println!("slides {:.1?}, twice {:?}", it.slides, it.twice);
    assert!(it.new <= WORDS, "{} words came new into sight:\n{}", it.new, it.came.join("\n"));
    assert!(other.is_empty(), "these changed their words: {other:#?}");
    let twice: Vec<_> = it.twice.iter().filter(|it| *it.1 > FOLDS).map(|it| it.0).collect();
    assert!(twice.is_empty(), "these were said in two places: {twice:#?}");
    assert!(short.is_empty(), "these went before one could read them: {short:#?}");
    assert_eq!(it.most, LAST, "the last of them stay in sight");
    assert!(
        slides <= 6 && motion <= 2.5,
        "the page slides {slides} times, {motion:.1} s of them in motion: {:.1?}",
        it.slides
    );
}

/// Six steps in two seconds, and then six in half a second: the line that counts takes what nobody could read, and what is seen
/// stands for a second.
#[test]
fn a_step_stands_for_a_second_also_when_many_come_at_once() {
    for (each, many) in [(330.0, 6), (80.0, 6), (80.0, 20)] {
        let mut s = narrow();
        let mut reel = begins(&mut s);
        reel.writes("line", "I'll look at all of them.");
        reel.at += 300.0;
        for n in 0..many {
            reel.calls(By::Claude, Tool::Read, &format!("src/part{n}.ts"), "", "", each);
        }
        reel.at += 2_500.0;
        reel.calls(By::Claude, Tool::Read, "src/last.ts", "", "", 400.0);
        reel.at += 1_500.0;
        reel.ends(SHORT);
        let over = reel.all.iter().find(|it| it.1 == "turn ends").unwrap().0;
        let it = watches(&mut s, reel);
        let short = it.short(over);
        assert!(short.is_empty(), "{many} in {each} ms each: {short:#?}");
        assert_eq!(it.most, LAST, "{many} in {each} ms each");
        let last = |it: &Stood| it.says.iter().any(|it| it.contains("last.ts"));
        assert!(it.steps.values().any(last), "the newest one is in sight");
    }
}
