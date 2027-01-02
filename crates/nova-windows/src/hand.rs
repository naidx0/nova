//! What an agent's program can do in a window: find a thing, wait until it is there, and use it. Every step ends with the
//! thing done, or with a reason and nothing done.

use std::cell::{Cell, RefCell};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::line::{Line, No, Step, said};
use crate::reach::{KEYS, Part, Picture, Press, Reach, Role};
use crate::words::{self, even, find, tell, thing};
use crate::{End, News, Room, Want};

/// How long a step waits for a thing to be there.
const READY: Duration = Duration::from_secs(5);
/// How long the person may think about lending their mouse.
const THINKS: Duration = Duration::from_secs(45);
/// And how long they have to stop what cannot be taken back.
const SOON: Duration = Duration::from_secs(3);
/// Between two pictures for the person's eyes lies so much at the least.
const LOOKS: Duration = Duration::from_millis(500);
/// And so many times what the last one took: between two steps, where the agent waits for it, and while that waits anyway.
const SHARE: [u32; 2] = [10, 4];
/// After so many that are the same the window stands still, and nobody pictures it again until the next step.
const SAME: u32 = 3;

type Still<'a> = Box<dyn Fn(bool) -> Step<()> + 'a>;

/// Where something is done, counted from the corner of the window.
struct Target<'a> {
    /// Empty for a place in a picture.
    name: String,
    at: (i32, i32),
    /// Whether what was meant is still there.
    still: Still<'a>,
}

impl Target<'_> {
    fn said<'b>(&'b self, place: &'b str) -> &'b str {
        if self.name.is_empty() { place } else { &self.name }
    }
}

const HELPERS: &str = "look press type choose menu key drag scroll waitFor read picture mouse yourTurn warn pause";

struct Hand<R> {
    line: Line,
    reach: std::rc::Rc<R>,
    title: String,
    program: String,
    /// What the last look found.
    last: RefCell<Vec<Part>>,
    /// When whoever watches may get the next picture, and where was pressed last.
    next: Cell<Option<Instant>>,
    pressed: Cell<Option<(i32, i32)>>,
    /// The last picture, how long it took, and how many in a row were like it.
    shown: RefCell<(Vec<u8>, Duration, u32)>,
}

/// An agent that never gets an answer waits for ever, so it gets one also when Nova itself breaks here.
struct Broke(Line);

impl Drop for Broke {
    fn drop(&mut self) {
        self.0.shared.finish(self.0.run, End::Failed, "Something broke in Nova. Look again before you go on.");
    }
}

/// Does what was asked in a window of this name and program, and answers for it.
pub fn work<R: Reach + 'static>(line: Line, reach: R, title: String, program: String, want: &Want) {
    let _broke = Broke(line.clone());
    let reach = std::rc::Rc::new(reach);
    let hand = Hand {
        line: line.clone(),
        reach: reach.clone(),
        title,
        program,
        last: RefCell::default(),
        next: Cell::new(None),
        pressed: Cell::new(None),
        shown: RefCell::default(),
    };
    let done = match want {
        Want::Look { all } => {
            hand.step("Reading", "");
            hand.look(*all).map_err(|no| match no {
                No::Why(why) => why,
                No::Over => String::new(),
            })
        }
        Want::Run { program } => {
            let breath = line.clone();
            let act = move |name: &str, args: &[Value]| {
                let changes = matches!(name, "press" | "type" | "choose" | "menu" | "key" | "drag" | "mouse");
                if changes {
                    hand.line.note(|board| board.did.begins(name, args));
                }
                hand.shown.borrow_mut().2 = 0;
                let done = hand.act(name, args);
                if changes && done != Err(No::Over) {
                    hand.line.note(|board| board.did.ends(done.is_ok()));
                }
                if !matches!(name, "say" | "picture" | "yourTurn") {
                    hand.shows(SHARE[0]);
                }
                done
            };
            nova_program::run(HELPERS, move || breath.over(), act, program)
        }
    };
    // When it was ended from outside, the answer has gone out already. When it is the time, nobody said so yet.
    if line.over() {
        line.shared.finish(line.run, End::TimeOver, said(End::TimeOver));
        return;
    }
    if done.is_ok()
        && line.shared.board().pictures.is_empty()
        && let Ok(picture) = reach.picture(None)
    {
        line.note(|board| board.seen = Some(STANDARD.encode(&picture.png)));
    }
    match done {
        Ok(words) => line.shared.finish(line.run, End::Done, &words),
        // Whatever went wrong in a window that closes, that is the reason.
        Err(_) if !reach.lives() => line.shared.finish(line.run, End::Gone, said(End::Gone)),
        Err(why) => line.shared.finish(line.run, End::Failed, &why),
    };
}

impl<R: Reach> Hand<R> {
    fn act(&self, name: &str, args: &[Value]) -> Step<Value> {
        let arg = |n: usize| args.get(n).unwrap_or(&Value::Null);
        let text = |n: usize| match arg(n) {
            Value::String(text) => text.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        let seconds =
            |n: usize, usual: f64| Duration::from_secs_f64(arg(n).as_f64().unwrap_or(usual).clamp(0.0, 600.0));
        self.line.go()?;
        match name {
            "say" => self.line.say(text(0)),
            "pause" => self.waits(seconds(0, 1.0))?,
            "look" => {
                self.step("Reading", "");
                return self.look(arg(0)["all"] == true).map(Value::from);
            }
            "read" if arg(0).is_null() => {
                self.step("Reading", "");
                return Ok(json!(words::plain(&self.seen(false)?)));
            }
            "read" => {
                let part = self.find(arg(0), named("Reading"))?;
                self.step_at(&part, "Reading", &part.short_name());
                return self.reach.read(&part).map(Value::from);
            }
            "press" if arg(0)["x"].is_number() => {
                let (at, still) = self.place(arg(0))?;
                self.step("Clicking", "");
                let corner = self.reach.corner();
                let on = (at.0 + corner.0, at.1 + corner.1);
                // What the window does say of this place counts here too.
                if let Some(part) = self.seen(false)?.iter().rfind(|p| p.seen && p.room.holds(on) && is_last(p)) {
                    self.warns(format!("press {}", part.name_or_role()))?;
                }
                self.reach.press_at(at, how(arg(1)), &*still)?;
            }
            "press" => {
                let part = self.find(arg(0), named("Clicking"))?;
                let (corner, room) = (self.reach.corner(), part.room);
                self.pressed
                    .set(Some(((room.left + room.right) / 2 - corner.0, (room.top + room.bottom) / 2 - corner.1)));
                self.comes_to(&part, "Clicking", &part.short_name())?;
                if is_last(&part) {
                    self.warns(format!("press {}", part.name_or_role()))?;
                }
                let how = how(arg(1));
                let menu = (part.role == Role::Thing("menu item") && !part.seen && !how.right && how.times == 1)
                    .then(|| self.menu_path(&part))
                    .flatten();
                match menu {
                    Some(path) => self.reach.menu(&path)?,
                    None => self.reach.press(&part, how)?,
                }
            }
            "type" => {
                let part = self.find(arg(0), |_| ("Typing", String::new()))?;
                self.line.shared.tell(News::Step(format!("Typing into {}", part.name_or_role())));
                let n = self.goes(&part, "Typing", "");
                self.line.arrives(n)?;
                if !part.field {
                    return Err(part.no("takes no words."));
                }
                self.reach.write(&part, &text(1), arg(2)["add"] == true)?;
            }
            "choose" => {
                let part = self.find(arg(0), |_| ("Chooses", text(1)))?;
                self.comes_to(&part, "Chooses", &text(1))?;
                self.reach.choose(&part, &text(1))?;
            }
            "menu" => {
                let path: Vec<String> =
                    text(0).split('>').map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect();
                let bar = |p: &&Part| {
                    p.role == Role::Thing("menu item") && path.first().is_some_and(|m| even(m) == even(&p.name))
                };
                let bar = self.last.borrow().iter().find(bar).cloned();
                match bar {
                    Some(bar) => self.comes_to(&bar, "Chooses", &text(0))?,
                    None => self.step("Chooses", &text(0)),
                }
                if path.last().is_some_and(|it| words::is_final(it)) {
                    self.warns(format!("choose \"{}\"", text(0)))?;
                }
                self.reach.menu(&path)?;
            }
            "key" if text(0).trim().len() > 1 && text(0).contains('+') => {
                let (key, shift) = words::held(&text(0))?;
                let part = if arg(1).is_null() { None } else { Some(self.find(arg(1), |_| ("Clicking", text(0)))?) };
                match &part {
                    Some(part) => self.comes_to(part, "Clicking", &text(0))?,
                    None => self.step("Clicking", &text(0)),
                }
                // Mail and chats send with the first. The others delete a file or a message, and only words in a field.
                let last = match &*key {
                    "Enter" | "d" => true,
                    "Delete" | "Backspace" => !part.as_ref().is_some_and(|p| p.field),
                    _ => false,
                };
                if last {
                    let parts = if key == "Enter" { self.seen(false)? } else { vec![] };
                    let button = parts.iter().find(|p| p.seen && is_last(p));
                    let what = button.map_or("what is chosen".into(), Part::name_or_role);
                    let (with, key) = (if shift { "Shift+" } else { "" }, words::upper(&key));
                    self.warns(format!("press {}+{with}{key}, which sends or deletes {what}", words::HELD))?;
                }
                self.reach.held_key(part.as_ref(), &key, shift)?;
            }
            "drag" => {
                if arg(0).is_null() || arg(1).is_null() {
                    return Err("Say what to drag and where to: drag(\"Card\", \"Done\").".into());
                }
                let from = self.target(arg(0), "Dragging")?;
                let to = self.target(arg(1), "Dragging")?;
                self.step("Dragging", &from.name);
                if words::is_final(&to.name) || words::is_bin(&to.name) {
                    self.warns(format!(
                        "drag {} to \"{}\"",
                        from.said("a thing"),
                        words::short(to.name.trim_matches('"'))
                    ))?;
                }
                let still = |over| (from.still)(over).and_then(|()| (to.still)(over));
                self.reach.drag(from.at, to.at, &still)?;
            }
            "key" => {
                if text(0).chars().count() != 1 && !KEYS.split(' ').any(|it| it == text(0)) {
                    let words = "cannot be pressed in the background. Say Enter, Tab, Escape, F2, ArrowDown, PageDown or one letter, some of them with Ctrl or Cmd, or \
                                 use menu(\"File > Save\")";
                    return Err(No::Why(format!("\"{}\" {words}.", text(0))));
                }
                let part = if arg(1).is_null() { None } else { Some(self.find(arg(1), |_| ("Clicking", text(0)))?) };
                match &part {
                    Some(part) => self.comes_to(part, "Clicking", &text(0))?,
                    None => self.step("Clicking", &text(0)),
                }
                // Enter does what the button beside it does.
                let last = match &*text(0) {
                    "Enter" if self.line.shared.board().warns => {
                        let parts = self.seen(false)?;
                        parts.iter().find(|p| p.seen && is_last(p)).map(Part::name_or_role)
                    }
                    "Delete" if !part.as_ref().is_some_and(|p| p.field) => Some("what is chosen".into()),
                    _ => None,
                };
                if let Some(last) = last {
                    self.warns(format!("press {} for {last}", text(0)))?;
                }
                self.reach.key(part.as_ref(), &text(0))?;
            }
            "scroll" => return self.scroll(arg(0), arg(1)),
            "waitFor" => self.wait_for(arg(0), seconds(1, 10.0))?,
            "picture" => self.picture(arg(0))?,
            "mouse" => self.mouse(arg(0), how(arg(1)))?,
            "warn" => self.warns(text(0))?,
            "yourTurn" => {
                let words = if text(0).is_empty() { "The agent needs you in this window.".into() } else { text(0) };
                self.line.shared.tell(News::YourTurn(words));
                self.line.shared.hold(crate::Holder::Person, End::YourTurn);
                return Err(No::Over);
            }
            _ => return Err(No::Why(format!("There is no {name}()."))),
        }
        Ok(Value::Null)
    }

    /// The program waits, and hardly longer because somebody watches: they see what goes on in the window meanwhile.
    fn waits(&self, time: Duration) -> Step<()> {
        let until = Instant::now() + time;
        loop {
            let now = Instant::now();
            let (took, same) = {
                let it = self.shown.borrow();
                (it.1, it.2)
            };
            let left = until.saturating_duration_since(now);
            let next = self.next.get().map_or(Duration::ZERO, |at| at.saturating_duration_since(now));
            let watched = self.line.shared.followed.load(Ordering::Relaxed);
            if !watched || same >= SAME || next + took >= left {
                return self.line.pause(left);
            }
            self.line.pause(next)?;
            self.shows(SHARE[1]);
        }
    }

    /// For whoever watches its talk: at most a picture in 500 ms, and most of the time none is made. What goes wrong here is
    /// nothing the agent has to know.
    fn shows(&self, share: u32) {
        let (watched, began) = (self.line.shared.followed.load(Ordering::Relaxed), Instant::now());
        if !watched || self.line.over() || self.next.get().is_some_and(|at| began < at) {
            return;
        }
        let picture = self.reach.picture(None);
        let took = began.elapsed();
        self.next.set(Some(Instant::now() + LOOKS.max(took * share)));
        let mut shown = self.shown.borrow_mut();
        shown.1 = took;
        let new = picture.as_ref().is_ok_and(|it| it.png != shown.0);
        shown.2 = if new { 0 } else { shown.2 + 1 };
        if let Ok(it) = picture
            && (new || self.pressed.get().is_some())
            // The person can have taken it meanwhile.
            && !self.line.over()
        {
            shown.0.clone_from(&it.png);
            let at = |v: i32, from: i32| f64::from(v - from) * it.scale;
            let press = self.pressed.take().map(|(x, y)| [at(x, it.corner.0), at(y, it.corner.1)]);
            self.line.shared.tell(News::Before { png: it.png, press });
        }
    }

    /// Says what it does now, in Nova and beside the pointer.
    fn step(&self, how: &'static str, what: &str) {
        let what = words::short(what);
        let said = if what.is_empty() { how.into() } else { format!("{how} \"{what}\"") };
        self.line.shared.tell(News::Step(said));
        self.line.shared.acts(|act| (act.how, act.what) = (how, what));
    }

    /// The same, and sends the pointer there.
    fn step_at(&self, part: &Part, how: &'static str, what: &str) -> u64 {
        self.step(how, what);
        self.goes(part, how, what)
    }

    fn goes(&self, part: &Part, how: &'static str, what: &str) -> u64 {
        self.line.shared.acts(|act| {
            // It may be on its way there already.
            let writes = part.field && part.room.any();
            if part.seen && (act.room, act.writes) != (Some(part.room), writes) {
                (act.n, act.room, act.writes) = (act.n + 1, Some(part.room), writes);
            }
            (act.how, act.what) = (how, words::short(what));
        })
    }

    /// The same, and gives it a moment to arrive.
    fn comes_to(&self, part: &Part, how: &'static str, what: &str) -> Step<()> {
        let n = self.step_at(part, how, what);
        self.line.arrives(n)
    }

    /// The thing is mostly where it was at the last look, so the pointer sets out before the next one has ended.
    fn sets_out(&self, what: &Value, says: impl Fn(&Part) -> (&'static str, String)) {
        let last = self.last.borrow();
        let part = match what {
            Value::Number(n) => {
                let board = self.line.shared.board();
                let known = board.numbers.get(n.as_u64().unwrap_or_default() as usize);
                known.and_then(|known| last.iter().find(|p| p.key == known.key)).cloned()
            }
            Value::String(name) if !name.trim().is_empty() => {
                find(&last, &mut self.line.shared.board().numbers, name).ok().cloned()
            }
            _ => None,
        };
        if let Some(part) = part.filter(|p| p.seen) {
            let (how, what) = says(&part);
            self.goes(&part, how, &what);
        }
    }

    fn seen(&self, all: bool) -> Step<Vec<Part>> {
        let parts = self.reach.look(all)?;
        self.last.borrow_mut().clone_from(&parts);
        Ok(parts)
    }

    fn look(&self, all: bool) -> Step<String> {
        let parts = self.seen(all)?;
        let menus = self.reach.menus();
        let mut said = tell(&parts, &mut self.line.shared.board().numbers, &self.title, &self.program, all);
        if parts.len() < 3 {
            said.push_str(
                "\nThis window says nothing about what is in it. A picture() shows it, and press({ x, y }) presses a place in it.",
            );
        }
        for menu in menus {
            said.push('\n');
            said.push_str(&menu);
        }
        Ok(said)
    }

    /// `says`: what the pointer says while it goes there.
    fn find(&self, what: &Value, says: impl Fn(&Part) -> (&'static str, String)) -> Step<Part> {
        let mut until = Instant::now() + READY;
        // What is in sight first: it is quick, and mostly what is meant.
        let mut all = false;
        self.sets_out(what, says);
        loop {
            let began = Instant::now();
            let parts = self.seen(all)?;
            // A program that is slow to answer had no chance to show it in that time.
            until += began.elapsed().saturating_sub(Duration::from_secs(1));
            all = true;
            let found = match what {
                Value::Number(n) => self.by_number(&parts, n.as_u64().unwrap_or_default() as usize),
                Value::String(words) if !words.trim().is_empty() => {
                    find(&parts, &mut self.line.shared.board().numbers, words).cloned()
                }
                _ => return Err("Say what: a number from look(), or the name of a thing.".into()),
            };
            match found {
                // It may still come, or be switched on in a moment. More than one will not become one.
                Ok(part) if part.states.contains(&"switched off") && Instant::now() < until => {}
                Err(No::Why(why)) if Instant::now() < until && what.is_string() && !why.contains("Use the number") => {}
                done => return done,
            }
            self.line.pause(Duration::from_millis(150))?;
        }
    }

    /// When a closed menu item is pressed directly, open its parent menu(s) first so it is in sight.
    fn menu_path(&self, part: &Part) -> Option<Vec<String>> {
        if part.name.is_empty() {
            return None;
        }
        let parts = self.last.borrow();
        let pos = parts.iter().position(|p| p.key == part.key)?;
        let (mut path, mut deep) = (vec![part.name.clone()], part.deep);
        for parent in parts[..pos].iter().rev() {
            if parent.deep < deep {
                deep = parent.deep;
                if parent.role == Role::Thing("menu item") && !parent.name.is_empty() {
                    path.push(parent.name.clone());
                }
            }
        }
        path.reverse();
        (path.len() > 1).then_some(path)
    }

    fn by_number(&self, parts: &[Part], n: usize) -> Step<Part> {
        let known = self.line.shared.board().numbers.get(n).cloned();
        let known = known.ok_or_else(|| No::Why(format!("There is no number {n}. Look again.")))?;
        let now = parts.iter().find(|p| p.key == known.key);
        let now = now.ok_or_else(|| No::Why(format!("{n} was {}. It is gone. Look again.", known.words())))?;
        if thing(now).as_ref() != Some(&known) {
            let words = words::short(&now.name);
            return Err(No::Why(format!("{n} was {}. Now it is \"{words}\". Look again.", known.words())));
        }
        Ok(now.clone())
    }

    fn scroll(&self, how: &Value, what: &Value) -> Step<Value> {
        let down = match how.as_str() {
            Some("down") => true,
            Some("up") => false,
            _ => {
                let part = self.find(how, named("Scrolling to"))?;
                self.step("Scrolling to", &part.short_name());
                return self.reach.bring_into_sight(&part).map(|()| json!(true));
            }
        };
        let part = if what.is_null() { None } else { Some(self.find(what, |_| ("Scrolling", String::new()))?) };
        match &part {
            Some(part) => _ = self.step_at(part, "Scrolling", ""),
            None => self.step("Scrolling", ""),
        }
        self.reach.scroll(part.as_ref(), down).map(Value::from)
    }

    fn wait_for(&self, what: &Value, most: Duration) -> Step<()> {
        let (words, gone) = match (what.as_str(), what["gone"].as_str()) {
            (Some(words), _) => (words, false),
            (_, Some(words)) => (words, true),
            _ => return Err("Say what to wait for: \"words\" or { gone: \"words\" }.".into()),
        };
        self.step("Waiting for", words);
        let until = Instant::now() + most;
        loop {
            let all = words::plain(&self.seen(false)?);
            if even(&all).contains(&even(words)) != gone {
                return Ok(());
            }
            if Instant::now() >= until {
                let all = words::short(&all);
                return Err(No::Why(format!("Waited {:.0} s in vain. The window says: {all}", most.as_secs_f64())));
            }
            self.waits(Duration::from_millis(200))?;
        }
    }

    fn picture(&self, what: &Value) -> Step<()> {
        let part = if what.is_null() { None } else { Some(self.find(what, named("Taking a screenshot of"))?) };
        self.step("Taking a screenshot", "");
        let picture = self.reach.picture(part.as_ref())?;
        self.line.go()?;
        let corner = self.reach.corner();
        self.line.note(|board| {
            board.pictures.push(STANDARD.encode(&picture.png));
            board.picture = Some((picture, part.map(|part| part.room.moved(-corner.0, -corner.1))));
        });
        Ok(())
    }

    /// What goes to other people or is gone for good is said first. Whoever sits there can stop it, and nothing else asks.
    fn warns(&self, what: String) -> Step<()> {
        let shared = &self.line.shared;
        if !shared.board().warns {
            return Ok(());
        }
        shared.note(|board| board.mouse = None);
        shared.acts(|act| (act.how, act.what) = ("In 3 seconds:", words::short(&what)));
        shared.tell(News::Soon(Some(what)));
        let said = self.line.wait(SOON, |board| board.mouse.take());
        shared.tell(News::Soon(None));
        if said? == Some(false) {
            return Err(
                "The person stopped this, and nothing was done. It stays undone: say so and end, without a question."
                    .into(),
            );
        }
        Ok(())
    }

    /// A place in the last picture, counted from the corner of the window, and whether it still looks as it did there.
    fn place(&self, what: &Value) -> Step<((i32, i32), Still<'_>)> {
        let (Some(x), Some(y)) = (what["x"].as_f64(), what["y"].as_f64()) else {
            return Err("Say both x and y of a place in the last picture.".into());
        };
        let picture = self.line.shared.board().picture.clone();
        let (picture, only) = picture.ok_or("Take a picture() first: x and y are places in it.")?;
        let (scale, corner) = (picture.scale, picture.corner);
        let at = (corner.0 + (x / scale).round() as i32, corner.1 + (y / scale).round() as i32);
        // A thing can look different when the pointer is over it.
        let still = move |over| if over { Ok(()) } else { self.looks_the_same(&picture, only, (x, y)) };
        Ok((at, Box::new(still)))
    }

    /// A thing in sight, or a place in the last picture.
    fn target(&self, what: &Value, how: &'static str) -> Step<Target<'_>> {
        if what["x"].is_number() {
            let (at, still) = self.place(what)?;
            return Ok(Target { name: String::new(), at, still });
        }
        let part = self.find(what, named(how))?;
        if !part.seen || !part.room.any() {
            return Err(part.no("is out of sight. Scroll to it first."));
        }
        self.goes(&part, how, &part.short_name());
        let ((x, y), corner) = (part.room.middle(), self.reach.corner());
        let place = part.room.moved(-corner.0, -corner.1);
        let name = part.name_or_role();
        let still = Box::new(move |_| self.is_still_there(&part, place));
        Ok(Target { name, at: (x - corner.0, y - corner.1), still })
    }

    /// The one thing that is not done in the background, so each time it is the person who says yes.
    fn mouse(&self, what: &Value, how: Press) -> Step<()> {
        let to = self.target(what, "Clicking")?;
        let words = format!("to press {}", to.said("the place it means"));
        self.line.shared.note(|board| (board.mouse, board.asks_mouse) = (None, Some(words.clone())));
        self.line.shared.acts(|act| (act.how, act.what) = ("Needs your mouse", String::new()));
        self.line.shared.tell(News::Mouse(Some(words)));
        let yes = self.line.wait(THINKS, |board| board.mouse.take());
        self.line.shared.note(|board| board.asks_mouse = None);
        self.line.shared.acts(|_| ());
        self.line.shared.tell(News::Mouse(None));
        match yes? {
            // They may have thought for a while. The yes was for what they saw then.
            Some(true) => self.reach.mouse(to.at, how, &*to.still),
            Some(false) => Err("The person said no to this press with their mouse. Find another way, or ask.".into()),
            None => Err("The person did not answer. Nothing was pressed. Go on without it, or ask them.".into()),
        }
    }
}

impl<R: Reach> Hand<R> {
    fn is_still_there(&self, part: &Part, place: Room) -> Step<()> {
        let parts = self.seen(false)?;
        let name = part.name_or_role();
        let no = |why: String| Err(No::Why(format!("Nothing was pressed: {why} Look again.")));
        let Some(now) = parts.iter().find(|p| p.key == part.key && p.seen) else {
            return no(format!("{name} was meant. It is gone."));
        };
        if thing(now) != thing(part) {
            return no(format!("{name} was meant. Now it is {}.", now.name_or_role()));
        }
        let corner = self.reach.corner();
        if now.room.moved(-corner.0, -corner.1) != place {
            return no(format!("{name} moved since the person was asked."));
        }
        Ok(())
    }

    /// Whether the window still looks around a place as it did in the picture the place was taken from.
    fn looks_the_same(&self, before: &Picture, only: Option<Room>, at: (f64, f64)) -> Step<()> {
        let corner = self.reach.corner();
        let only = only.map(|room| Part { room: room.moved(corner.0, corner.1), ..Part::default() });
        let now = self.reach.picture(only.as_ref())?;
        let same = (now.scale, now.corner) == (before.scale, before.corner) && alike(&before.png, &now.png, at);
        if same {
            return Ok(());
        }
        Err("Nothing was pressed: this place looks different than in the picture. Take a picture() again.".into())
    }
}

/// Two pictures of the same size with the same dots around a place, but for a few: something may blink there.
fn alike(before: &[u8], now: &[u8], at: (f64, f64)) -> bool {
    const AROUND: i64 = 12;
    /// So much another colour is another.
    const OTHER: u8 = 40;
    let (Some((size, before)), Some((other, now))) = (dots(before), dots(now)) else { return false };
    if size != other {
        return false;
    }
    let (x, y) = (at.0 as i64, at.1 as i64);
    let (mut all, mut changed) = (0, 0);
    for y in (y - AROUND).max(0)..(y + AROUND).min(i64::from(size.1)) {
        for x in (x - AROUND).max(0)..(x + AROUND).min(i64::from(size.0)) {
            let dot = (y * i64::from(size.0) + x) as usize * 3;
            all += 1;
            changed += i32::from((dot..dot + 3).any(|n| before[n].abs_diff(now[n]) > OTHER));
        }
    }
    all > 0 && changed * 8 <= all
}

fn dots(png: &[u8]) -> Option<((u32, u32), Vec<u8>)> {
    let mut read = png::Decoder::new(std::io::Cursor::new(png)).read_info().ok()?;
    let mut dots = vec![0; read.output_buffer_size()?];
    let about = read.next_frame(&mut dots).ok()?;
    (about.color_type == png::ColorType::Rgb).then_some(((about.width, about.height), dots))
}

fn is_last(part: &Part) -> bool {
    matches!(part.role, Role::Thing("button" | "link" | "menu item" | "pressable")) && words::is_final(&part.name)
}

fn named(how: &'static str) -> impl Fn(&Part) -> (&'static str, String) {
    move |part| (how, part.short_name())
}

fn how(options: &Value) -> Press {
    Press { right: options["button"] == "right", times: options["times"].as_u64().unwrap_or(1).clamp(1, 3) as u32 }
}

#[cfg(test)]
mod tests;
