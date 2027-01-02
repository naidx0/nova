//! What an agent's program can do to a page: find a thing, wait until it is ready, and touch it the way a person would.
//! Every step ends with the thing done, or with a reason and nothing done.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use nova_model::{
    files,
    harmless::{Sees, carries, has_key, only_opens},
    house_of, origin_of, site_of,
};
use serde_json::{Value, json};

use crate::line::{Extensions, Job, Line, No, Session, Step, asks};
use crate::log::Log;
use crate::look::{
    Frame, Thing, all_frames, evaluate, frames, is_captcha, look, number, one_line, short, shown_by_extensions, thing,
};
use crate::reads::{did_not_come, reads};
use crate::signs::is_door;
use crate::{Holder, News, Turn};

/// How long a step waits for a thing to be there and ready.
const READY: Duration = Duration::from_secs(5);
/// How long one looks for a thing on a page where nothing happened for so long already. A name can be a wrong guess.
const LOOKS_FOR: Duration = Duration::from_secs(2);
/// How long a page may take to load before the program goes on with what is there.
const LOAD: Duration = Duration::from_secs(20);
/// Within this time after a press a page says that it starts to load something.
const REACTS: Duration = Duration::from_millis(80);

/// How often a long piece of typing asks whether its field still has the keyboard. `inside.js` counts on it.
const STILL_THERE: Duration = Duration::from_millis(150);

/// A picture for the person's eyes is so many dots wide.
const WIDE: f64 = 1360.0;
/// So many dots has the longer side of a picture of the whole page for the agent, as one of a drawing. It pays for each of
/// them, and a part of the page comes with all that it has.
const MOST: f64 = 1568.0;

pub struct Hand {
    pub line: Line,
    /// The word for a step whose thing is not found yet, for whoever watches.
    verb: Cell<Option<&'static str>>,
    /// What a run of a routine wrote into a search: the address that finds it, and the words. See `seeks`.
    pub sought: std::cell::RefCell<Option<(String, String)>>,
}

/// A thing in the page, held for one step.
struct Held {
    frames: Vec<Frame>,
    at: usize,
    object: String,
    words: String,
    /// All of its kind and name. Empty: only a path or plain words led to it.
    whole: String,
    /// `Board::begun` when it was found, or when the page was seen to stay in spite of that.
    begun: Cell<u64>,
}

impl Held {
    fn frame(&self) -> &Frame {
        &self.frames[self.at]
    }
}

enum Landed {
    Right,
    /// It met something else, which felt nothing of it.
    Wrong,
    /// Nobody saw it come.
    Unfelt,
}

struct Spot {
    x: f64,
    y: f64,
    /// The same place in each frame from the thing's own outwards, with the element that holds the next one in.
    chain: Vec<(usize, f64, f64)>,
    room: Value,
    /// All that can be reached of it is a page of its own.
    framed: bool,
}

impl Hand {
    pub fn new(line: Line) -> Self {
        Self { line, verb: Cell::default(), sought: Default::default() }
    }

    /// One helper by its name, and written down when it changes something.
    pub fn step(&self, name: &str, args: &[Value]) -> Step<Value> {
        #[cfg(test)]
        (self.line.shared.jobs().on_step)(self.line.run, false);
        let changes =
            matches!(name, "goto" | "back" | "press" | "drag" | "type" | "key" | "choose" | "upload" | "answer");
        if changes {
            // A program that catches the end goes on for a moment, and nothing of that begins.
            self.line.record(|board| {
                if board.cut.is_none() {
                    board.did.begins(name, args);
                }
            });
        }
        match name {
            "press" => self.verb.set(Some("Clicking")),
            "type" => self.verb.set(Some("Typing into")),
            "choose" => self.verb.set(Some("Choosing in")),
            "drag" => self.verb.set(Some("Dragging")),
            "upload" => self.verb.set(Some("Uploading a file to")),
            "goto" => self.does("Opening a page"),
            "back" => self.does("Going back"),
            "scroll" => self.does("Scrolling"),
            "waitFor" => self.does("Waiting for the page"),
            "look" | "read" | "readAll" => self.does("Reading"),
            _ => {}
        }
        let done = self.act(name, args);
        #[cfg(test)]
        if done.is_ok() {
            (self.line.shared.jobs().on_step)(self.line.run, true);
        }
        if done.is_ok() && matches!(name, "look" | "read" | "readAll" | "picture") {
            reads(&self.line);
        } else if changes && done != Err(No::Over) {
            did_not_come(&self.line, args.first().and_then(Value::as_str).filter(|_| name == "goto" && done.is_err()));
        }
        self.verb.set(None);
        if changes && done != Err(No::Over) {
            self.line.record(|board| board.did.ends(done.is_ok()));
        }
        done
    }

    /// Said to whoever watches, and to nobody else.
    pub fn does(&self, words: &str) {
        if self.line.shared.board().followed {
            let news = News::Does(self.line.shared.board().clean(words));
            self.line.job(|page, run| Job::Tell { page, run, news });
        }
    }

    /// What it has in front of it now, for whoever watches, and the one that stays when it is done.
    pub(crate) fn small(&self) -> Step<(String, [f64; 2])> {
        let (frames, all) = all_frames(&self.line)?;
        let (clip, size) = self.in_sight(&frames, |w, _| WIDE / w)?;
        Ok((self.taken(&frames, all, json!({ "format": "jpeg", "quality": 75, "clip": clip }))?, size))
    }

    /// What of the page is in sight, and how large that is. `scale`: of so many dots, and never more than all of them.
    fn in_sight(&self, frames: &[Frame], scale: impl Fn(f64, f64) -> f64) -> Step<(Value, [f64; 2])> {
        let ask = "[scrollX, scrollY, innerWidth, innerHeight, devicePixelRatio]";
        let is = evaluate(&self.line, "", frames.first().ok_or(IS_GONE)?.context, ask)?;
        let [x, y, w, h, dots] = [0, 1, 2, 3, 4].map(|n| number(&is[n]));
        let scale = scale((w * dots).max(1.0), (h * dots).max(1.0)).min(1.0);
        Ok((json!({ "x": x, "y": y, "width": w, "height": h, "scale": scale }), [w, h]))
    }

    /// What comes back is for the program.
    pub fn act(&self, name: &str, args: &[Value]) -> Step<Value> {
        let arg = |n: usize| args.get(n).unwrap_or(&Value::Null);
        let text = |n: usize| match arg(n) {
            Value::String(text) => text.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        if !matches!(name, "answer" | "say" | "yourTurn" | "pause") {
            let asked = Some(self.line.shared.board()).filter(|it| it.dialog.is_some()).map(|it| asks(&it));
            if let Some(asked) = asked {
                self.has_read();
                return Err(No::Why(asked));
            }
            self.wipe()?;
            if !matches!(name, "read" | "readAll" | "waitFor" | "log") {
                self.stays(matches!(name, "look" | "picture" | "scroll" | "key"));
            }
        }
        let alone = self.line.shared.board().nobody.is_some();
        if alone {
            let done = self.only_reads(name, args).unwrap_or_else(|| self.takes(name, args));
            // Why something could not be done can say what stands there.
            if done.is_err() {
                self.has_read();
            }
            return done;
        }
        self.takes(name, args)
    }

    fn takes(&self, name: &str, args: &[Value]) -> Step<Value> {
        let arg = |n: usize| args.get(n).unwrap_or(&Value::Null);
        let text = |n: usize| arg(n).as_str().unwrap_or_default().to_owned();
        match name {
            "say" => {
                self.line.record(|board| board.say(text(0)));
                Ok(Value::Null)
            }
            "pause" => self.line.pause(seconds(arg(0), 1.0)).map(|()| Value::Null),
            "goto" => self.goto(&text(0)),
            "back" => self.load(None),
            "look" => {
                let seen = look(&self.line, arg(0)["all"] == true)?;
                Ok(json!(seen.text))
            }
            "press" => self.press(arg(0), arg(1)),
            "drag" => self.drag(arg(0), arg(1)),
            "hover" => self.hover(arg(0)),
            "type" => self.write(arg(0), &text(1), arg(2)["add"] == true),
            "key" => self.key(&text(0)),
            "choose" => self.choose(arg(0), arg(1)),
            "waitFor" => self.wait_for(arg(0), seconds(arg(1), 10.0)),
            "read" => self.read(arg(0)),
            "readAll" => self.read_all(&text(0)),
            "scroll" => self.scroll(arg(0), arg(1)),
            "upload" => self.upload(arg(0), arg(1)),
            "picture" => self.picture(arg(0)),
            "log" => self.log(arg(0) == "all"),
            "answer" => self.answer(arg(0) != &json!(false), arg(1).as_str().map(Into::into)),
            "signIn" => self.sign_in(),
            "yourTurn" => {
                let words = if text(0).is_empty() { "The agent needs you on this page.".into() } else { text(0) };
                self.your_turn(Turn::Other, words)
            }
            _ => Err(No::Why(format!("There is no {name}()."))),
        }
    }

    // A run of a routine, at which nobody sits. It goes to addresses, reads, and moves what is in sight. No press and no letter of
    // it ever comes to a page: `Line::send` lets none through.

    /// What becomes of a helper that does more than that for others. Nothing: it is the same for all.
    fn only_reads(&self, name: &str, args: &[Value]) -> Option<Step<Value>> {
        let arg = |n: usize| args.get(n).unwrap_or(&Value::Null);
        let text = |n: usize| arg(n).as_str().unwrap_or_default().to_owned();
        let leaves = |does: &str| {
            let held = match arg(0).as_str().filter(|it| !it.starts_with("css=")) {
                // What one sorts by hand need not be something to press.
                Some(words) => self.by_any(words)?,
                None => self.find(arg(0))?,
            };
            self.leaves(does, &self.name_of(&held)?, &self.site_at(&held))
        };
        Some(match name {
            "say" | "pause" | "back" => return None,
            "look" | "waitFor" | "read" | "readAll" | "scroll" | "picture" | "log" => {
                self.has_read();
                return None;
            }
            "goto" => self.opens(&text(0)),
            "press" => self.follows(arg(0), arg(1)),
            "type" => self.seeks(arg(0), &text(1), arg(2)["add"] == true),
            "key" => self.moves(&text(0)),
            "choose" => leaves("Select an option in"),
            "drag" => leaves("Drag"),
            "upload" => leaves("Upload a file to"),
            "hover" => leaves("Hover over"),
            "answer" => {
                let asks = self.line.shared.board().dialog.as_ref().map(|it| (it.choice, it.words.clone()));
                // Of one that only says something there is nothing to choose.
                if matches!(asks, Some((false, _))) {
                    return None;
                }
                let at = self.line.shared.board().address.clone();
                self.leaves("Answer", &asks.unwrap_or_default().1, &at)
            }
            "signIn" => {
                let at = self.line.shared.board().address.clone();
                self.leaves("Sign in", "", &at)
            }
            "yourTurn" => Err(NOBODY.into()),
            _ => return None,
        })
    }

    /// What it makes of that can stand in an address, so from here on it goes nowhere else.
    fn has_read(&self) {
        self.line.record(|board| board.nobody.iter_mut().for_each(nova_model::Alone::has_read));
    }

    /// Nobody sits at this agent, so it ends here, before this was done.
    fn leaves<T>(&self, does: &str, what: &str, at: &str) -> Step<T> {
        self.line.owned()?.leaves(does, what, at);
        Err(No::Over)
    }

    fn name_of(&self, held: &Held) -> Step<String> {
        let params = json!({ "objectId": held.object, "fetchRelatives": false });
        let tree = self.line.call(&held.frame().session, "Accessibility.getPartialAXTree", params)?;
        let name = one_line(tree["nodes"][0]["name"]["value"].as_str().unwrap_or_default());
        if !name.is_empty() {
            return Ok(name);
        }
        let words = self.ask(held, "function() { return nova.words(this) }", json!([]))?;
        Ok(words.as_str().unwrap_or_default().into())
    }

    /// Where a thing stands: a part of the page can be from another site.
    fn site_at(&self, held: &Held) -> String {
        let own = held.frame().url.clone();
        if site_of(&own).is_some() { own } else { self.line.shared.board().address.clone() }
    }

    /// Out of a page where it is the person, to another house. A letter there can stand in a frame of its own.
    fn leads_away(&self, to: &str, from: &str) -> bool {
        let board = self.line.shared.board();
        board.paced && [from, &board.address].iter().any(|at| origin_of(at) != origin_of(to))
    }

    fn opens(&self, address: &str) -> Step<Value> {
        let address = address_of(address)?;
        let (from, read, reaches) = {
            let board = self.line.shared.board();
            let read = board.nobody.as_ref().is_some_and(|it| it.only.is_some());
            (board.address.clone(), read, board.may_take(&address))
        };
        if !reaches {
            // What it read can stand in the rest, and whoever opened that would send it.
            return self.leaves("Open", &house_of(&address), "");
        }
        let away = self.leads_away(&address, &from);
        if read {
            self.keeps_links()?;
        }
        let linked = read && self.line.shared.board().links.contains(&address);
        // It can have the address from a letter that it read there, or before. And at the same site somebody else can have a form.
        let strange = away || read && (site_of(&from) != site_of(&address) || !linked);
        if read && !linked && carries(&address) {
            return self.leaves("Open", &house_of(&address), "");
        }
        if !only_opens(&address) || strange && has_key(&address) {
            return self.leaves("Open", &address, "");
        }
        self.line.record(|board| board.goes(&address));
        self.goes_to(address, None)
    }

    /// The links of this page, for as long as the run is here: it reads a list, and opens one after the other.
    fn keeps_links(&self) -> Step<()> {
        const MOST: usize = 5_000;
        let frames = frames(&self.line)?;
        let Some(main) = frames.first() else { return Ok(()) };
        let all = match evaluate(&self.line, &main.session, main.context, "nova.links()") {
            Err(No::Why(_)) => return Ok(()),
            all => all?,
        };
        self.line.record(|board| {
            let room = MOST.saturating_sub(board.links.len());
            board.links.extend(all_of(&all).into_iter().take(room));
        });
        Ok(())
    }

    fn goes_to(&self, address: String, sought: Option<String>) -> Step<Value> {
        self.line.owned()?.sought = sought;
        self.load(Some(address))
    }

    /// A link by its address, and what is folded by its words. The page hears of neither.
    fn follows(&self, what: &Value, how: &Value) -> Step<Value> {
        let held = self.find(what)?;
        let (name, at) = (self.name_of(&held)?, self.site_at(&held));
        let plain = how["button"].as_str().is_none_or(|it| it == "left");
        let it = self.ask(&held, "function() { return nova.leads(this) }", json!([]))?;
        if let Some(words) = it["folded"].as_str().filter(|_| plain) {
            let words = self.line.shared.board().clean(words);
            self.has_read();
            self.line.record(|board| board.say(nova_model::clip(&words, FOLDED)));
            return Ok(json!(words));
        }
        if plain
            && it["finds"] == true
            && let Some((to, words)) = self.sought.take()
        {
            return self.goes_to(to, Some(words));
        }
        let to = it["to"].as_str().filter(|_| plain).map(str::to_owned);
        let away = to.as_ref().is_some_and(|to| self.leads_away(to, &at));
        self.keeps_links()?;
        let sees = Sees { role: "link".into(), name: name.clone(), also: all_of(&it["says"]), to: to.clone(), away };
        match to {
            Some(to) if sees.is_harmless() && self.line.shared.board().reaches(&to) => self.goes_to(to, None),
            Some(to) if sees.is_in_doubt() => self.leaves("Open", &to, ""),
            _ if name.trim().is_empty() => self.leaves("Click a button without a name", "", &at),
            _ => self.leaves("Click", &name, &at),
        }
    }

    /// A search is an address too, when its form says so. Nothing is written: Enter, or the button of that form, goes there.
    fn seeks(&self, what: &Value, words: &str, add: bool) -> Step<Value> {
        let held = self.find(what)?;
        let (at, words) = (self.site_at(&held), one_line(words));
        let it = self.ask(&held, "function(words) { return nova.finds(this, words) }", json!([words]))?;
        let to = it["to"].as_str().filter(|to| !add && self.line.shared.board().may_take(to)).map(str::to_owned);
        // With the words of the run in it, its address could say anything.
        let bare = it["bare"].as_str().map(str::to_owned);
        let sees =
            Sees { role: "link".into(), name: "search".into(), also: all_of(&it["says"]), to: bare, away: false };
        let Some(to) = to.filter(|_| sees.is_harmless()) else {
            return self.leaves("Type into", &self.name_of(&held)?, &at);
        };
        self.sought.replace(Some((to, words)));
        Ok(Value::Null)
    }

    /// Of all keys only those that move the page, and Enter behind the words of a search.
    fn moves(&self, name: &str) -> Step<Value> {
        let low: String = name.to_lowercase().split_whitespace().collect();
        let to_end = |way: f64| {
            for _ in 0..30 {
                if !self.wheel(way, &Value::Null)? {
                    break;
                }
            }
            Ok(Value::Null)
        };
        match &*low {
            "enter" | "return" if self.sought.borrow().is_some() => {
                let (to, words) = self.sought.take().unwrap_or_default();
                self.goes_to(to, Some(words))
            }
            "pagedown" | "arrowdown" | "down" => self.wheel(1.0, &Value::Null).map(Value::Bool),
            "pageup" | "arrowup" | "up" => self.wheel(-1.0, &Value::Null).map(Value::Bool),
            "end" => to_end(1.0),
            "home" => to_end(-1.0),
            _ => {
                let at = self.line.shared.board().address.clone();
                self.leaves("Press", name, &at)
            }
        }
    }

    /// Before anything else is done or read. A page that keeps a password stays closed.
    pub fn wipe(&self) -> Step<()> {
        if !self.line.shared.board().unwiped {
            return Ok(());
        }
        for frame in &frames(&self.line)? {
            if evaluate(&self.line, &frame.session, frame.context, "nova.wipe()")? != true {
                return Err(
                    "A password that the person wrote stands on this page. Ask them to send it or take it out.".into(),
                );
            }
        }
        self.line.record(|board| board.unwiped = false);
        Ok(())
    }

    /// What the last step brings is there, or a second is over.
    pub fn waits_for_more(&self) {
        if let Ok(frames) = frames(&self.line) {
            let _ = evaluate(&self.line, "", frames[0].context, "nova.rests()");
        }
    }

    pub fn finish(&self) {
        let _ = self.line.call("", "Runtime.releaseObjectGroup", json!({ "objectGroup": "nova" }));
    }

    /// The program ends here, and none runs while Nova signs in. What it hears afterwards is one of three things, and no name
    /// and no password.
    fn sign_in(&self) -> Step<Value> {
        let origin = origin_of(&self.line.shared.board().address).unwrap_or_default();
        let ask = format!("nova.door({})", json!(origin));
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let frames = frames(&self.line)?;
            let door = evaluate(&self.line, "", frames.first().ok_or(IS_GONE)?.context, &ask)?;
            match door["why"].as_str() {
                None => break,
                Some("more") => return Err(ASKS_MORE.into()),
                Some(_) if Instant::now() > until => return Err(NO_DOOR.into()),
                Some(_) => self.line.pause(Duration::from_millis(200))?,
            }
        }
        self.line.job(|page, run| Job::SignIn { page, run });
        self.line.wait(Duration::from_secs(5), |_| None::<()>)?;
        Err(No::Over)
    }

    fn your_turn(&self, reason: Turn, words: String) -> Step<Value> {
        self.line.job(|page, run| Job::YourTurn { page, run, reason, words });
        // The window ends the program.
        self.line.wait(Duration::from_secs(5), |_| None::<()>)?;
        Err(No::Over)
    }

    // Finding.

    fn find(&self, what: &Value) -> Step<Held> {
        let held = self.found(what)?;
        let verb = self.verb.take();
        if let Some(verb) = verb {
            self.does(&format!("{verb} {}", split_role(&held.words).1));
        }
        Ok(held)
    }

    fn found(&self, what: &Value) -> Step<Held> {
        match what {
            Value::Number(n) => self.by_number(n.as_u64().unwrap_or_default() as usize),
            Value::String(words) if !words.trim().is_empty() => self.awaited(|| self.by_words(words)),
            Value::Object(it) if it.get("name").is_some_and(Value::is_string) => {
                self.awaited(|| self.by_place(&it["name"], it.get("beside")))
            }
            _ => Err(SAY_WHAT.into()),
        }
    }

    /// Looks again and again until there is one, or more than one.
    fn awaited(&self, find: impl Fn() -> Step<Held>) -> Step<Held> {
        let acted = self.line.shared.board().acted;
        let until = (Instant::now() + LOOKS_FOR).max(acted.map_or(Instant::now(), |at| at + READY));
        let mut said = None;
        loop {
            match find() {
                Err(No::Why(why)) if Instant::now() < until && !why.contains(" things ") => {
                    // What was just drawn anew is there already.
                    self.line.pause(Duration::from_millis(if why == IS_GONE { 10 } else { 150 }))?;
                    said = Some(why).filter(|why| why != IS_GONE).or(said);
                }
                Err(No::Why(why)) if why == IS_GONE => {
                    // What a whole page said before counts for more.
                    if let Some(why) = said {
                        return Err(No::Why(why));
                    }
                    return Err("The page draws it anew faster than it can be found. A CSS path is quicker.".into());
                }
                done => return done,
            }
        }
    }

    /// Where the agent works as the person, two steps do not come closer than a quick person's. What it thought and what
    /// the page took counts.
    fn pace(&self) -> Step<()> {
        const STEP: Duration = Duration::from_millis(250);
        let board = self.line.shared.board();
        let left = board.acted.filter(|_| board.paced).map_or(Duration::ZERO, |at| STEP.saturating_sub(at.elapsed()));
        drop(board);
        if !left.is_zero() {
            self.line.pause(left)?;
        }
        self.line.owned()?.acted = Some(Instant::now());
        Ok(())
    }

    /// Whoever moves the page with their own wheel is not pulled away from where they read, however long that takes.
    fn rests(&self) -> Step<()> {
        const STROKE: Duration = Duration::from_millis(800);
        while self.line.shared.board().rolled.is_some_and(|at| at.elapsed() < STROKE) {
            self.line.pause(Duration::from_millis(50))?;
        }
        Ok(())
    }

    /// Whether what is read goes by before somebody. Not where they read themselves.
    fn shown(&self) -> bool {
        const THEIRS: Duration = Duration::from_secs(10);
        let Ok(mut board) = self.line.owned() else { return false };
        let shown = board.seen && board.rolled.is_none_or(|at| at.elapsed() > THEIRS);
        board.reads |= shown;
        shown
    }

    /// Nothing goes by under what it does now. `back`: it goes by what stands in the window, as before it read.
    pub fn stays(&self, back: bool) {
        let reads = self.line.owned().is_ok_and(|mut board| std::mem::take(&mut board.reads));
        if reads && let Ok(frames) = frames(&self.line) {
            let _ = evaluate(&self.line, &frames[0].session, frames[0].context, &format!("nova.stays({back})"));
        }
    }

    /// Presses what was found. When the page draws it anew before that, it felt nothing, and a name finds the new one.
    /// Nor did it when it moved just then, by itself or because the person moved the page: then the hand aims again. When
    /// another page came before the press, the same thing is looked for there, and nothing else is pressed.
    /// `settles`: it waits for what comes of the press.
    fn touch(&self, what: &Value, mut held: Held, button: &str, times: u64, settles: bool) -> Step<Held> {
        self.pace()?;
        let until = Instant::now() + READY;
        let rolled = || self.line.shared.board().rolled;
        // One was sent and nothing said that it was felt. What the page does from then on can be the work of that.
        let mut sent = false;
        loop {
            let before = rolled();
            match self.press_held(&held, button, times, settles) {
                Err(No::Why(why))
                    if why.contains(NOTHING)
                        && !why.contains(FRAMED)
                        && (rolled() != before || Instant::now() < until) =>
                {
                    sent |= why.contains(UNFELT);
                }
                Err(No::Why(why)) if why.contains(ELSEWHERE) && sent => {
                    self.may_be_done(&held);
                    if settles {
                        self.loaded()?;
                    }
                    return Ok(held);
                }
                Err(No::Why(why)) if why.contains(ELSEWHERE) => held = self.anew(what, &held)?,
                Err(No::Why(why)) if why.contains(GONE) && !what.is_number() && Instant::now() < until => {
                    let now = self.find(what)?;
                    held = if now.frame().loader == held.frame().loader { now } else { same(&held, now)? };
                }
                done => return done.map(|()| held),
            }
        }
    }

    /// The same thing on the page that came in the place of the one where it was found.
    fn anew(&self, what: &Value, held: &Held) -> Step<Held> {
        if what.is_number() {
            return Err(elsewhere(held));
        }
        same(held, self.find(what).map_err(|no| if no == No::Over { no } else { elsewhere(held) })?)
    }

    /// Something before the press did not work. When that is because its page is not there any more, it says so.
    fn before<T>(&self, held: &Held, step: Step<T>) -> Step<T> {
        or(step, |why| {
            let there = match frames(&self.line) {
                Ok(all) => all.iter().any(|it| it.loader == held.frame().loader),
                Err(No::Over) => return Err(No::Over),
                // It waits for an answer, or nothing has come yet.
                Err(No::Why(_)) => self.line.shared.board().dialog.is_some(),
            };
            Err(if there { No::Why(why) } else { elsewhere(held) })
        })
    }

    fn may_be_done(&self, held: &Held) {
        let why = format!("The page changed under the press on {}: look whether it was done.", held.words);
        self.line.record(|board| board.say(why));
    }

    fn by_number(&self, n: usize) -> Step<Held> {
        let thing = self.line.shared.board().numbers.get(n);
        let thing = thing.ok_or_else(|| No::Why(format!("There is no number {n}. Look again.")))?;
        self.hold(&thing).map_err(|no| match no {
            No::Why(why) if why == IS_GONE && !thing.name.is_empty() => No::Why(format!(
                "{n} was {}. {why} Look again, or if the page draws it anew all the time, name it: {}.",
                thing.words(),
                beside(&thing.name)
            )),
            No::Why(why) => No::Why(format!("{n} was {}. {why} Look again.", thing.words())),
            over => over,
        })
    }

    fn holds(&self, (at, object, frames): (usize, String, Vec<Frame>), words: String, whole: String) -> Held {
        Held { frames, at, object, words, whole, begun: Cell::new(self.line.shared.board().begun) }
    }

    /// Takes hold of the thing itself, and makes sure that it is still what it was.
    fn hold(&self, thing: &Thing) -> Step<Held> {
        let frames = frames(&self.line)?;
        let at = frames.iter().position(|f| f.loader == thing.loader).ok_or("The page has changed since then.")?;
        let session = &frames[at].session;
        let params = resolve_params(thing.node, frames[at].context);
        let found = self.line.call(session, "DOM.resolveNode", params).map_err(gone)?;
        let object = found["object"]["objectId"].as_str().ok_or(IS_GONE)?.to_owned();
        let held = self.holds((at, object, frames), thing.words(), whole(thing));
        let there = self.ask(&held, "function() { return nova.keeps(this) }", json!([]))?;
        if there != true {
            return Err(IS_GONE.into());
        }
        let now = self.name_now(&held, thing)?;
        if now != thing.name {
            return Err(No::Why(format!("Now it is \"{}\".", self.line.shared.board().clean(&short(&now)))));
        }
        Ok(held)
    }

    /// The same for what was looked for by its words: when the page has drawn it anew since, the one that stands there now.
    fn hold_now(&self, thing: &Thing) -> Step<Held> {
        const TIMES: usize = 20;
        let frames = frames(&self.line)?;
        let at = frames.iter().position(|f| f.loader == thing.loader).ok_or("The page has changed since then.")?;
        let session = frames[at].session.clone();
        let params = resolve_params(thing.node, frames[at].context);
        let found = self.line.call(&session, "DOM.resolveNode", params).map_err(gone)?;
        let object = found["object"]["objectId"].as_str().ok_or(IS_GONE)?.to_owned();
        let mut held = self.holds((at, object, frames), thing.words(), whole(thing));
        // Its name is asked of the engine, and until that has said it the page can have drawn it anew once more.
        for _ in 0..TIMES {
            let params = json!({ "objectId": held.object, "functionDeclaration": "function() { return nova.now(this) }", "objectGroup": "nova" });
            let now = self.line.call(&session, "Runtime.callFunctionOn", params)?;
            held.object = now["result"]["objectId"].as_str().ok_or(IS_GONE)?.to_owned();
            if self.ask(&held, "function() { return nova.keeps(this) }", json!([]))? != true {
                continue;
            }
            let name = self.name_now(&held, thing)?;
            if name == thing.name {
                return Ok(held);
            }
            if self.ask(&held, "function() { return this.isConnected }", json!([]))? == true {
                return Err(No::Why(format!("Now it is \"{}\".", self.line.shared.board().clean(&short(&name)))));
            }
        }
        Err(IS_GONE.into())
    }

    fn name_now(&self, held: &Held, thing: &Thing) -> Step<String> {
        if thing.role == "pressable" {
            let words = self.ask(held, "function() { return nova.words(this) }", json!([]))?;
            let words = words.as_str().unwrap_or_default().to_owned();
            // The tree and the layout put their spaces differently.
            let bare = |s: &str| s.split_whitespace().collect::<String>();
            return Ok(if bare(&words) == bare(&thing.name) { thing.name.clone() } else { words });
        }
        let params = json!({ "objectId": held.object, "fetchRelatives": false });
        let tree = self.line.call(&held.frame().session, "Accessibility.getPartialAXTree", params)?;
        let name = tree["nodes"][0]["name"]["value"].as_str().unwrap_or_default();
        let name = self.line.shared.board().clean(name);
        Ok(one_line(&name))
    }

    /// By name, or by a CSS path.
    fn by_words(&self, words: &str) -> Step<Held> {
        if let Some(path) = words.strip_prefix("css=") {
            return self.by_css(path);
        }
        let (name, found) = self.called(words)?;
        match &found[..] {
            [] => Err(nothing(name)),
            [(_, thing)] => self.hold_now(thing),
            _ => Err(several(name, &found)),
        }
    }

    /// By name, and of several the one in the same row as some words.
    fn by_place(&self, name: &Value, words: Option<&Value>) -> Step<Held> {
        let words_of = |v: &Value| v.as_str().map_or_else(|| v.to_string(), Into::into);
        let (name, Some(words)) = (words_of(name), words.map(words_of)) else { return self.by_words(&words_of(name)) };
        if name.starts_with("css=") || !words.contains(char::is_alphanumeric) {
            return Err(SAY_WHAT.into());
        }
        let (name, found) = self.called(&name)?;
        let frames = frames(&self.line)?;
        let mut close = Vec::new();
        for frame in &frames {
            let here: Vec<_> = found.iter().filter(|(_, t)| t.loader == frame.loader).collect();
            // All at once: each question on its own can take as long as a picture of the window.
            let asked: Vec<_> = here
                .iter()
                .map(|(_, thing)| {
                    self.line.send(&frame.session, "DOM.resolveNode", resolve_params(thing.node, frame.context))
                })
                .collect();
            let answers = |calls: Vec<u64>| -> Step<Vec<Value>> {
                calls.into_iter().map(|call| self.line.answer(&frame.session, call)).collect::<Step<_>>().map_err(gone)
            };
            let found = answers(asked)?;
            let among = |(n, it): (usize, &Value)| {
                let params = json!({
                    "objectId": it["object"]["objectId"], "arguments": [{ "value": n == 0 }],
                    "functionDeclaration": "function(first) { nova.among(this, first) }",
                    "returnByValue": true,
                });
                self.line.send(&frame.session, "Runtime.callFunctionOn", params)
            };
            let asked: Vec<_> = found.iter().enumerate().map(among).collect();
            answers(asked)?;
            let closest =
                evaluate(&self.line, &frame.session, frame.context, &format!("nova.beside({})", json!(words)))?;
            let closest = closest.as_array().ok_or(IS_GONE)?.iter().filter_map(Value::as_u64);
            close.extend(closest.filter_map(|n| here.get(n as usize)).map(|it| (*it).clone()));
        }
        match &close[..] {
            [] if found.is_empty() => Err(nothing(name)),
            [] => Err(No::Why(format!("Nothing called \"{name}\" stands in one row with \"{words}\". Look again."))),
            [(_, thing)] => self.hold_now(thing),
            _ => Err(several(name, &close)),
        }
    }

    /// Everything of that name, and the name without the kind before it.
    fn called<'a>(&self, words: &'a str) -> Step<(&'a str, Vec<(usize, Thing)>)> {
        let (role, name) = split_role(words);
        let plain = |s: &str| one_line(s).to_lowercase();
        let wanted = plain(name);
        if let Some(thing) = self.only(role, name)? {
            let n = self.line.owned()?.numbers.give(thing.clone());
            return Ok((name, vec![(n, thing)]));
        }
        let things = look(&self.line, true)?.things;
        let of_role = |t: &Thing| role.is_none_or(|r| t.role == r);
        let mut found: Vec<_> = things.iter().filter(|(_, t, _)| of_role(t) && plain(&t.name) == wanted).collect();
        if found.is_empty() {
            found = things.iter().filter(|(_, t, _)| of_role(t) && plain(&t.name).contains(&wanted)).collect();
        }
        Ok((name, found.into_iter().map(|(n, thing, _)| (*n, thing.clone())).collect()))
    }

    /// The one thing of that name, where the engine finds it by itself: a look reads all of a page for it, and a large one takes
    /// long. `None` where there may be another, or none, or a field, which can hold a secret: then that look says it.
    fn only(&self, role: Option<&str>, name: &str) -> Step<Option<Thing>> {
        // A Mac has no such question, and what Nova's extension in the person's own Chrome lets through has none either.
        let has = cfg!(windows) && self.line.shared.jobs().extensions() != Extensions::Unknown;
        if !has || role.is_some_and(|it| !PRESSED.contains(&it)) || one_line(name).is_empty() {
            return Ok(None);
        }
        or(self.finds(role, name), |_| Ok(None))
    }

    fn finds(&self, role: Option<&str>, name: &str) -> Step<Option<Thing>> {
        let (frames, all) = all_frames(&self.line)?;
        let mut found = Vec::new();
        for (at, frame) in frames.iter().enumerate() {
            // The engine never answers the short question for a frame that is out of sight. Most are small.
            let answer = if at > 0 {
                self.line.call(&frame.session, crate::look::TREE, json!({ "frameId": frame.id }))?
            } else {
                let document = json!({ "expression": "document", "contextId": frame.context, "objectGroup": "nova" });
                let document = self.line.call(&frame.session, "Runtime.evaluate", document)?;
                let ask = json!({ "objectId": document["result"]["objectId"], "accessibleName": name });
                let call = self.line.send(&frame.session, "Accessibility.queryAXTree", ask);
                self.line.answer_in(Duration::from_secs(1), &frame.session, call)?
            };
            for node in answer["nodes"].as_array().into_iter().flatten() {
                if node["ignored"] == true || node["name"]["value"] != name {
                    continue;
                }
                let Some(kind) = thing(node["role"]["value"].as_str().unwrap_or_default()) else { continue };
                if role.is_none_or(|it| it == kind) {
                    found.push((at, kind, node["backendDOMNodeId"].as_i64().unwrap_or_default()));
                }
            }
        }
        let [(at, kind, node)] = found[..] else { return Ok(None) };
        let clean = one_line(&self.line.shared.board().clean(name));
        if !all || clean != name || !PRESSED.contains(&kind) {
            return Ok(None);
        }
        for (n, frame) in frames.iter().enumerate() {
            let words = json!(name);
            let alone = if n == at {
                let one = self.line.call(&frame.session, "DOM.resolveNode", resolve_params(node, frame.context))?;
                let one = one["object"]["objectId"].as_str().ok_or(IS_GONE)?;
                self.on(&frame.session, one, "function(words) { return nova.alone(this, words) }", json!([words]))?
            } else {
                evaluate(&self.line, &frame.session, frame.context, &format!("nova.alone(null, {words})"))?
            };
            if alone != true {
                return Ok(None);
            }
        }
        Ok(Some(Thing { loader: frames[at].loader.clone(), node, role: kind.into(), name: clean }))
    }

    /// Words that stand on the page, whether they can be pressed or not.
    fn by_text(&self, words: &str) -> Step<Held> {
        let frames = frames(&self.line)?;
        for (at, frame) in frames.iter().enumerate() {
            let (holds, session) = (format!("nova.holds({})", json!(words)), &frame.session);
            if evaluate(&self.line, session, frame.context, &format!("{holds}.length"))? != 1 {
                continue;
            }
            let params =
                json!({ "expression": format!("{holds}[0]"), "contextId": frame.context, "objectGroup": "nova" });
            let found = self.line.call(session, "Runtime.evaluate", params)?;
            let object = found["result"]["objectId"].as_str().ok_or(IS_GONE)?.to_owned();
            return Ok(self.holds((at, object, frames), format!("\"{words}\""), String::new()));
        }
        Err(No::Why(format!("\"{words}\" does not stand on the page, down to its end.")))
    }

    fn by_any(&self, words: &str) -> Step<Held> {
        or(self.by_words(words), |_| self.by_text(words))
    }

    fn by_css(&self, path: &str) -> Step<Held> {
        let frames = frames(&self.line)?;
        let mut found = Vec::new();
        let secrets = json!(self.line.shared.board().secrets);
        for (at, frame) in frames.iter().enumerate() {
            let params = json!({
                "expression": format!("nova.css({}, {secrets})", json!(path)), "contextId": frame.context, "objectGroup": "nova",
            });
            let list = self.line.call(&frame.session, "Runtime.evaluate", params)?;
            if !list["exceptionDetails"].is_null() {
                return Err(No::Why(format!("\"{path}\" is not a CSS path.")));
            }
            let list = list["result"]["objectId"].as_str().unwrap_or_default();
            let count = self.on(&frame.session, list, "function() { return this.length }", json!([]))?;
            for n in 0..count.as_u64().unwrap_or_default().min(9) {
                let params = json!({
                    "objectId": list, "functionDeclaration": "function(n) { return this[n] }",
                    "arguments": [{ "value": n }], "objectGroup": "nova",
                });
                let one = self.line.call(&frame.session, "Runtime.callFunctionOn", params)?;
                found.push((at, one["result"]["objectId"].as_str().unwrap_or_default().to_owned()));
            }
        }
        match &found[..] {
            [] => Err(No::Why(format!("There is nothing at \"{path}\"."))),
            [(at, object)] => Ok(self.holds((*at, object.clone(), frames), format!("\"{path}\""), String::new())),
            _ => Err(No::Why(format!("{} things are at \"{path}\". Say which.", found.len()))),
        }
    }

    /// Calls a function of ours on an object in the page.
    fn on(&self, session: &Session, object: &str, function: &str, args: Value) -> Step<Value> {
        let args: Vec<_> = args.as_array().into_iter().flatten().map(|v| json!({ "value": v })).collect();
        let params = json!({
            "objectId": object, "functionDeclaration": function, "arguments": args, "returnByValue": true,
            "awaitPromise": true,
        });
        let answer = self.line.call(session, "Runtime.callFunctionOn", params)?;
        match answer["exceptionDetails"]["exception"]["description"].as_str() {
            Some(why) => Err(No::Why(why.into())),
            None => Ok(answer["result"]["value"].clone()),
        }
    }

    fn ask(&self, held: &Held, function: &str, args: Value) -> Step<Value> {
        self.on(&held.frame().session, &held.object, function, args)
    }

    /// The element that holds a frame, in the document around it.
    fn holder(&self, frames: &[Frame], at: usize) -> Step<Option<(usize, String)>> {
        let (Some(parent), Some(owner)) = (frames[at].parent, frames[at].owner) else { return Ok(None) };
        let around = &frames[parent];
        let found = self.line.call(&around.session, "DOM.resolveNode", resolve_params(owner, around.context))?;
        let object = found["object"]["objectId"].as_str().ok_or("Its frame is gone.")?;
        Ok(Some((parent, object.to_owned())))
    }

    /// Waits until a thing stands still, can be seen and, to be touched, lies on top. Then says where it is.
    fn ready(&self, held: &Held, touch: bool) -> Step<Spot> {
        let until = Instant::now() + READY;
        loop {
            self.rests()?;
            let why = match self.spot(held, touch)? {
                Ok(_) if self.ask(held, "function() { return nova.still(this) }", json!([]))? != true => {
                    "it does not stand still".into()
                }
                // Bringing it into sight can have moved it, so where it is counts from now.
                Ok(_) => match self.spot(held, touch)? {
                    Ok(spot) => return Ok(spot),
                    Err(why) => why,
                },
                Err(why) => why,
            };
            if Instant::now() >= until {
                return Err(No::Why(format!("Nothing was done to {}: {why}.", held.words)));
            }
            self.line.pause(Duration::from_millis(30))?;
        }
    }

    fn spot(&self, held: &Held, touch: bool) -> Step<Result<Spot, String>> {
        // Frames are brought into sight from the outside in.
        let mut holders = Vec::new();
        let mut at = held.at;
        while let Some((parent, object)) = self.holder(&held.frames, at)? {
            holders.push((parent, object));
            at = parent;
        }
        for (parent, object) in holders.iter().rev() {
            let session = &held.frames[*parent].session;
            let seen = self.on(session, object, "function() { return nova.spot(this, false) }", json!([]))?;
            if let Some(why) = seen["why"].as_str() {
                return Ok(Err(why.into()));
            }
        }
        let spot = self.ask(held, "function(touch) { return nova.spot(this, touch) }", json!([touch]))?;
        if spot["gone"] == true {
            return Err(No::Why(format!("{} {GONE}", capital(&held.words))));
        }
        if let Some(why) = spot["why"].as_str() {
            return Ok(Err(why.into()));
        }
        let (mut x, mut y) = (number(&spot["x"]), number(&spot["y"]));
        let mut room = spot["place"].clone();
        let mut chain = vec![(held.at, x, y)];
        for (parent, object) in &holders {
            let session = &held.frames[*parent].session;
            let corner = self.on(session, object, "function() { return nova.corner(this) }", json!([]))?;
            let grow = number(&corner["grow"]);
            (x, y) = (number(&corner["x"]) + x * grow, number(&corner["y"]) + y * grow);
            room = json!({
                "x": number(&corner["x"]) + number(&room["x"]) * grow, "y": number(&corner["y"]) + number(&room["y"]) * grow,
                "w": number(&room["w"]) * grow, "h": number(&room["h"]) * grow,
            });
            if touch {
                let over =
                    self.on(session, object, "function(x, y) { return nova.over(this, x, y) }", json!([x, y]))?;
                if let Some(over) = over.as_str() {
                    return Ok(Err(format!("{over} lies over it")));
                }
            }
            chain.push((*parent, x, y));
        }
        Ok(Ok(Spot { x, y, chain, room, framed: spot["framed"] == true }))
    }

    // Touching.

    fn press(&self, what: &Value, how: &Value) -> Step<Value> {
        let mut held = self.find(what)?;
        // These open a window of the system, in front of whoever sits there.
        let kind = |held: &Held| self.before(held, self.ask(held, "function() { return nova.what(this) }", json!([])));
        let kind = match kind(&held) {
            Err(No::Why(why)) if why.contains(ELSEWHERE) => {
                held = self.anew(what, &held)?;
                kind(&held)?
            }
            it => it?,
        };
        if kind["kind"] == "select" {
            let why = format!("{} is a list. choose(what, \"option\") takes one.", capital(&held.words));
            return Err(No::Why(why));
        }
        if kind["kind"] == "color" {
            return Err(No::Why(format!("Set {} with type(what, \"#ff8800\").", held.words)));
        }
        let button = how["button"].as_str().unwrap_or("left");
        if !matches!(button, "left" | "right" | "middle") {
            return Err("button is \"left\", \"right\" or \"middle\".".into());
        }
        let held = self.touch(what, held, button, how["times"].as_u64().unwrap_or(1).clamp(1, 3), true)?;
        if self.line.shared.board().dialog.is_some() {
            return Ok(Value::Null);
        }
        match self.ask(&held, "function() { return nova.refused(this) }", json!([])) {
            Ok(Value::String(why)) if !why.is_empty() => {
                Err(No::Why(format!("Pressed, but the form was not sent. Not right yet: {why}.")))
            }
            Err(No::Over) => Err(No::Over),
            // The press can have opened another page.
            _ => Ok(Value::Null),
        }
    }

    fn press_held(&self, held: &Held, button: &str, times: u64, settles: bool) -> Step<()> {
        if held.frame().parent.is_some() && is_captcha(&held.frame().url) {
            self.your_turn(Turn::Captcha, "The site wants to know whether you are a person.".into())?;
        }
        let spot = self.before(held, self.ready(held, true))?;
        self.mouse("mouseMoved", &spot, "none", 0)?;
        // Coming near can move things. What is there now is what counts.
        let moved = || No::Why(format!("{NOTHING}: {} moved away. Look again.", held.words));
        match self.before(held, self.spot(held, true))? {
            Ok(now) if (now.x - spot.x).abs() < 1.0 && (now.y - spot.y).abs() < 1.0 => {}
            _ => return Err(moved()),
        }
        // The names in a vault are the person's to press.
        let mut asked = HashMap::new();
        for (at, x, y) in &spot.chain {
            let frame = &held.frames[*at];
            if !asked.contains_key(&frame.session) {
                asked.insert(&frame.session, shown_by_extensions(&self.line, &frame.session)?);
            }
            if asked[&frame.session].iter().any(|(id, room)| *id == frame.id && room.holds(*x, *y)) {
                return Err(No::Why(format!("{NOTHING}: an extension of the person shows something there.")));
            }
        }
        if let Some(why) = self.framed(held, &spot)? {
            return Err(No::Why(format!("{NOTHING}: {why} Name the thing in the frame.")));
        }
        self.before(held, self.arms(held, &spot))?;
        let begun = self.line.shared.board().begun;
        // Another page is on its way since it was found, and could stand there when the press comes. That one is waited for.
        if held.begun.replace(begun) != begun {
            self.line.wait(LOAD, |b| (!b.loading || b.dialog.is_some()).then_some(()))?;
            self.before(held, self.ask(held, "function() { return nova.keeps(this) }", json!([])))?;
            return Err(moved());
        }
        let landed = self.guarded(held, &spot, || {
            let mut last = 0;
            for time in 1..=times {
                for kind in ["mousePressed", "mouseReleased"] {
                    last = self.line.send("", "Input.dispatchMouseEvent", mouse(kind, &spot, button, time));
                }
            }
            last
        })?;
        match landed {
            Landed::Right => {}
            Landed::Wrong => return Err(moved()),
            // It can have come between, and then it was pressed.
            Landed::Unfelt if self.has_frames()? => {
                return Err(No::Why(format!("{} {UNFELT}, but a frame may have. Look again.", capital(&held.words))));
            }
            Landed::Unfelt => return Err(No::Why(format!("{NOTHING}: {} {UNFELT}. Look again.", held.words))),
        }
        if settles && self.line.shared.board().dialog.is_none() { self.settle(begun).map(drop) } else { Ok(()) }
    }

    /// Also one that is there and that nobody can look into: a Mac says so.
    fn has_frames(&self) -> Step<bool> {
        Ok(frames(&self.line)?.iter().any(|it| it.parent.is_some())
            || self.line.call("", "Page.getFrameTree", json!({}))?["unseen"] == true)
    }

    /// Why nothing is pressed there: a page of its own is what would feel it. Of one in a closed part of the page only the
    /// frame itself can tell, and also of one that has just come over it.
    fn framed(&self, held: &Held, spot: &Spot) -> Step<Option<&'static str>> {
        if spot.framed {
            return Ok(Some(FRAMED));
        }
        let (_, x, y) = spot.chain[0];
        for at in (0..held.frames.len()).filter(|at| held.frames[*at].parent == Some(held.at)) {
            // One that has gone since lies nowhere.
            let over = match self.holder(&held.frames, at) {
                Ok(Some((_, object))) => self.on(
                    &held.frame().session,
                    &object,
                    "function(x, y) { return this.isConnected ? nova.over(this, x, y) : \"\" }",
                    json!([x, y]),
                ),
                Ok(None) => continue,
                Err(no) => Err(no),
            };
            match over {
                Ok(Value::Null) => return Ok(Some("a frame lies over it.")),
                Err(No::Over) => return Err(No::Over),
                _ => {}
            }
        }
        Ok(None)
    }

    /// From here on everything on the way of a press watches where it lands.
    fn arms(&self, held: &Held, spot: &Spot) -> Step<()> {
        for (n, (at, x, y)) in spot.chain.iter().enumerate() {
            let frame = &held.frames[*at];
            if n == 0 {
                self.ask(held, "function(x, y) { nova.arm(this, x, y) }", json!([x, y]))?;
            } else {
                evaluate(&self.line, &frame.session, frame.context, &format!("nova.arm(null, {x}, {y})"))?;
            }
        }
        Ok(())
    }

    /// Does one press under that watch.
    fn guarded(&self, held: &Held, spot: &Spot, press: impl FnOnce() -> u64) -> Step<Landed> {
        let pressed = self.line.answer("", press());
        if self.line.shared.board().dialog.is_some() {
            return Ok(Landed::Right);
        }
        pressed?;
        let mut landed = Vec::new();
        // The page can feel it a moment after the engine said that it was sent.
        let until = Instant::now() + FEELS;
        for (at, _, _) in &spot.chain {
            let frame = &held.frames[*at];
            loop {
                let last = !landed.is_empty() || Instant::now() >= until;
                match evaluate(&self.line, &frame.session, frame.context, &format!("nova.landed({last})")) {
                    Ok(word) if word == "none" && !last => self.line.pause(Duration::from_millis(20))?,
                    Ok(word) => break landed.push(word),
                    // The press opened another page: it did land.
                    Err(No::Why(_)) => break landed.push(json!("right")),
                    Err(no) => return Err(no),
                }
            }
        }
        if landed[0] == "wrong" && self.ask(held, "function() { return this.isConnected }", json!([]))? == false {
            return Err(No::Why(format!("{} {GONE}", capital(&held.words))));
        }
        if landed[0] == "lost" {
            self.may_be_done(held);
        } else if landed[0] == "none" {
            return Ok(Landed::Unfelt);
        } else if landed[0] != "right" {
            return Ok(Landed::Wrong);
        }
        Ok(Landed::Right)
    }

    fn mouse(&self, kind: &str, spot: &Spot, button: &str, times: u64) -> Step<()> {
        self.line.call("", "Input.dispatchMouseEvent", mouse(kind, spot, button, times)).map(|_| ())
    }

    /// A card or a column is mostly nothing to press, so its words are enough.
    fn drag(&self, what: &Value, to: &Value) -> Step<Value> {
        let find = |it: &Value| match it {
            Value::String(words) if !words.trim().is_empty() => self.awaited(|| self.by_any(words)),
            _ => self.find(it),
        };
        let (held, to) = (find(what)?, find(to)?);
        self.pace()?;
        let begun = self.line.shared.board().begun;
        if held.frame().loader == to.frame().loader {
            let (_, x, y) = self.ready(&to, true)?.chain[0];
            let took = self.ask(&held, "function(x, y) { return nova.carries(this, x, y) }", json!([x, y]))?;
            if took == false {
                return Err(No::Why(format!("{} does not take it, so nothing was moved.", capital(&to.words))));
            } else if took == true {
                return self.settle(begun);
            }
        }
        let from = self.ready(&held, true)?;
        if let Some(why) = self.framed(&held, &from)? {
            return Err(No::Why(format!("Nothing was moved: {why} Name the thing in the frame.")));
        }
        self.mouse("mouseMoved", &from, "none", 0)?;
        self.mouse("mousePressed", &from, "left", 1)?;
        // Many pages take only what moves in steps, and the place itself can move once something is held.
        let goes = || -> Step<Spot> {
            let mut spot = self.spot(&to, false)?.map_err(No::Why)?;
            let (x, y) = (spot.x, spot.y);
            for part in [0.02, 0.1, 0.3, 0.6, 0.9, 1.0, 1.0] {
                (spot.x, spot.y) = (from.x + (x - from.x) * part, from.y + (y - from.y) * part);
                self.mouse("mouseMoved", &spot, "left", 0)?;
                self.line.pause(Duration::from_millis(30))?;
            }
            Ok(spot)
        };
        let went = goes();
        // Whatever happened on the way, no button stays held.
        let _ = self.line.send(
            "",
            "Input.dispatchMouseEvent",
            mouse("mouseReleased", went.as_ref().unwrap_or(&from), "left", 1),
        );
        went?;
        self.settle(begun)
    }

    fn hover(&self, what: &Value) -> Step<Value> {
        let held = self.find(what)?;
        let spot = self.ready(&held, true)?;
        self.mouse("mouseMoved", &spot, "none", 0)?;
        self.line.pause(REACTS)?;
        Ok(Value::Null)
    }

    /// Gives the page a moment to react, and waits when it loads something. With that a step is done.
    fn settle(&self, begun: u64) -> Step<Value> {
        let reacts = self.line.wait(REACTS, |b| (b.begun != begun || b.dialog.is_some()).then_some(()))?;
        if reacts.is_some() {
            self.loaded()?;
        }
        Ok(Value::Null)
    }

    fn loaded(&self) -> Step<()> {
        let done = self.line.wait(LOAD, |b| (!b.loading || b.dialog.is_some()).then(|| b.trouble.take()))?;
        match done {
            // Nor does the next step wait for it.
            None => self.line.record(|b| {
                b.loading = false;
                b.say(format!("Still loading after {} s.", LOAD.as_secs()));
            }),
            Some(Some(why)) => return Err(No::Why(format!("Couldn't load the page: {why}."))),
            Some(None) => {}
        }
        Ok(())
    }

    fn write(&self, what: &Value, words: &str, add: bool) -> Step<Value> {
        let held = self.find(what)?;
        let kind = self.ask(&held, "function() { return nova.what(this) }", json!([]))?;
        if kind["set"] == true {
            self.ready(&held, true)?;
            let now = self.ask(&held, "function(v) { return nova.set(this, v) }", json!([words]))?;
            if now != words {
                return Err(No::Why(format!(
                    "{} takes {} as a page writes it (2026-12-22, 14:30, 2026-12-22T14:30, #ff8800), not \"{words}\".",
                    capital(&held.words),
                    kind["kind"].as_str().unwrap_or("a value"),
                )));
            }
            return Ok(Value::Null);
        }
        if kind["field"] != true {
            return Err(No::Why(format!("Nothing can be typed into {}.", held.words)));
        }
        let begun = self.line.shared.board().begun;
        let held = self.touch(what, held, "left", 1, false)?;
        let others: Vec<_> = (0..held.frames.len()).filter(|at| *at != held.at).collect();
        self.in_frames(&held, &others, "nova.types(null)")?;
        let done = if self.ask(&held, "function() { return nova.types(this) }", json!([]))? == true {
            self.letters(&held, words, add, begun)
        } else {
            Err(No::Why(format!("Nothing was typed: {} did not take the keyboard.", held.words)))
        };
        // Also after a step that failed, and then a page that asks something hears it once it goes on.
        let all: Vec<_> = (0..held.frames.len()).collect();
        let kept = self.in_frames(&held, &all, "nova.typed()");
        done?;
        // The last letter can have sent the page on.
        if !kept? && self.line.shared.board().begun == begun {
            return Err(taken_away(&held));
        }
        self.settle(begun)
    }

    fn letters(&self, held: &Held, words: &str, add: bool, begun: u64) -> Step<()> {
        if !add {
            self.keys(&[("Ctrl+A", Some("selectAll"))])?;
            self.keys(&[("Delete", None)])?;
        } else {
            self.keys(&[("Ctrl+End", None)])?;
        }
        let all: Vec<_> = (0..held.frames.len()).collect();
        let mut looked = Instant::now();
        // Letter by letter as a person does it; a long text at once, as pasted.
        if words.chars().count() > 200 {
            self.line.call("", "Input.insertText", json!({ "text": words }))?;
        } else {
            for letter in words.chars() {
                if self.line.shared.board().begun != begun {
                    let why =
                        "The page went to another page while {} was written, so the rest was not typed. Look again.";
                    return Err(No::Why(why.replace("{}", &held.words)));
                }
                if looked.elapsed() > STILL_THERE {
                    looked = Instant::now();
                    if !self.in_frames(held, &all, "nova.typesOn()")? {
                        return Err(taken_away(held));
                    }
                }
                if letter == '\n' {
                    self.line.call("", "Input.insertText", json!({ "text": "\n" }))?;
                    continue;
                }
                let letter = letter.to_string();
                let down = json!({ "type": "keyDown", "text": letter, "key": letter });
                self.line.send("", "Input.dispatchKeyEvent", down);
                self.line.call("", "Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": letter }))?;
            }
        }
        Ok(())
    }

    /// Asks several frames at once. False when one says so, or when the one that is typed into is gone.
    fn in_frames(&self, held: &Held, which: &[usize], what: &str) -> Step<bool> {
        let ask = |at: &usize| {
            let frame = &held.frames[*at];
            let params = json!({ "expression": what, "contextId": frame.context, "returnByValue": true });
            (*at, self.line.send(&frame.session, "Runtime.evaluate", params))
        };
        let asked: Vec<_> = which.iter().map(ask).collect();
        let mut yes = true;
        for (at, call) in asked {
            match self.line.answer(&held.frames[at].session, call) {
                Ok(answer) => yes &= answer["result"]["value"] == true,
                Err(No::Over) => return Err(No::Over),
                Err(No::Why(why)) if self.line.shared.board().dialog.is_some() => return Err(No::Why(why)),
                Err(No::Why(_)) => yes &= at != held.at,
            }
        }
        Ok(yes)
    }

    fn key(&self, name: &str) -> Step<Value> {
        // What was copied last is the person's, and can be a password.
        let bare: String = name.to_lowercase().split_whitespace().collect();
        let (held, last) = bare.rsplit_once('+').unwrap_or(("", &bare));
        let copies = ["ctrl", "control", "meta", "cmd"].iter().any(|key| held.contains(key));
        if copies && matches!(last, "c" | "x" | "v") {
            let why = "What is copied on this computer is the person's. Use read(what) and type(what, \"words\").";
            return Err(why.into());
        }
        for frame in frames(&self.line)? {
            // Without what an extension shows it can only be a part of the site's own.
            if evaluate(&self.line, &frame.session, frame.context, "nova.keysElsewhere()")? == true
                && !shown_by_extensions(&self.line, &frame.session)?.is_empty()
            {
                return Err("No key was pressed: the keyboard is in what an extension of the person shows.".into());
            }
        }
        let begun = self.line.shared.board().begun;
        self.keys(&[(name, None)])?;
        self.settle(begun)
    }

    fn keys(&self, names: &[(&str, Option<&str>)]) -> Step<()> {
        for (name, command) in names {
            let mut down = key_event(name).ok_or_else(|| {
                No::Why(format!("There is no key \"{name}\". Say Enter, Tab, Escape, ArrowDown, a letter, or Ctrl+A."))
            })?;
            let mut up = down.clone();
            down["type"] = json!(if down["text"].is_null() { "rawKeyDown" } else { "keyDown" });
            if let Some(command) = command {
                down["commands"] = json!([command]);
            }
            up["type"] = json!("keyUp");
            up["text"] = Value::Null;
            self.line.send("", "Input.dispatchKeyEvent", clean(down));
            let last = self.line.send("", "Input.dispatchKeyEvent", clean(up));
            let done = self.line.answer("", last);
            if self.line.shared.board().dialog.is_none() {
                done?;
            }
        }
        Ok(())
    }

    fn choose(&self, what: &Value, option: &Value) -> Step<Value> {
        let held = self.find(what)?;
        let wanted: Vec<String> = match option {
            Value::Array(all) => all.iter().map(|v| v.as_str().map_or(v.to_string(), Into::into)).collect(),
            Value::String(one) => vec![one.clone()],
            other => vec![other.to_string()],
        };
        let kind = self.ask(&held, "function() { return nova.what(this) }", json!([]))?;
        let begun = self.line.shared.board().begun;
        if kind["kind"] == "select" {
            // The list the system opens is a window of its own, which no DevTools press can reach.
            self.ready(&held, false)?;
            let done = self.ask(&held, "function(w) { return nova.choose(this, w) }", json!([wanted]))?;
            if let Some(why) = done["why"].as_str() {
                return Err(No::Why(format!("Nothing was chosen: {why}.")));
            }
            return self.settle(begun);
        }
        let held = self.touch(what, held, "left", 1, true)?;
        for one in wanted {
            let option = or(self.find(&json!(format!("option \"{one}\""))), |_| self.by_words(&one));
            let writes = format!(" To write into {}, use type.", held.words);
            let writes = if kind["field"] == true { &*writes } else { "" };
            let option = or(option, |why| Err(No::Why(why + writes)))?;
            self.press_held(&option, "left", 1, true)?;
        }
        Ok(Value::Null)
    }

    // Waiting and reading.

    fn goto(&self, address: &str) -> Step<Value> {
        self.load(Some(address_of(address)?))
    }

    fn load(&self, address: Option<String>) -> Step<Value> {
        self.pace()?;
        let begun = {
            let mut board = self.line.owned()?;
            board.trouble = None;
            board.begun
        };
        // Another place on the same page loads nothing. Every other address does, however busy the computer is.
        let on = |at: &str| at.split('#').next().unwrap_or_default().to_owned();
        let same =
            address.as_ref().is_none_or(|to| to.contains('#') && on(to) == on(&self.line.shared.board().address));
        let begins = if same { Duration::from_secs(1) } else { LOAD };
        self.line.job(|page, run| Job::Go { page, run, address });
        if self.line.wait(begins, |b| (b.begun != begun).then_some(()))?.is_some() {
            self.loaded()?;
        }
        let board = self.line.shared.board();
        // What a page is called are words of the page, and a run that only goes there has read none.
        Ok(if board.nobody.is_some() { Value::Null } else { json!(board.clean(&board.title)) })
    }

    fn wait_for(&self, what: &Value, most: Duration) -> Step<Value> {
        if let Some(n) = what.as_u64().filter(|n| self.line.shared.board().numbers.get(*n as usize).is_none()) {
            return Err(No::Why(format!("There is no number {n}. To wait a while, use pause(seconds).")));
        }
        let until = Instant::now() + most;
        let text = |name: &str| what[name].as_str().map(str::to_owned);
        loop {
            let there = if let Some(gone) = text("gone") {
                !self.is_there(&json!(gone))?
            } else if let Some(part) = text("address") {
                let board = self.line.shared.board();
                board.clean(&board.address).contains(&part)
            } else {
                self.is_there(what)?
            };
            if there {
                return Ok(Value::Null);
            }
            if Instant::now() >= until {
                let page = self.words_of_page()?;
                return Err(No::Why(format!(
                    "Waited {:.0} s for {what} in vain. The page says: {}",
                    most.as_secs_f64(),
                    one_line(&page.chars().take(400).collect::<String>()),
                )));
            }
            self.line.pause(Duration::from_millis(100))?;
        }
    }

    /// Words anywhere on the page, a thing by CSS path or number.
    fn is_there(&self, what: &Value) -> Step<bool> {
        let found = match what {
            Value::String(words) if !words.starts_with("css=") => {
                let plain = |s: &str| one_line(s).to_lowercase();
                self.words_of_page().map(|page| plain(&page).contains(&plain(words)))
            }
            Value::String(path) => {
                or(self.by_css(path.trim_start_matches("css=")).map(|_| true), |why| Ok(why.contains(" things ")))
            }
            Value::Number(n) => self.by_number(n.as_u64().unwrap_or_default() as usize).map(|_| true),
            Value::Object(it) if it.contains_key("name") => self.by_place(&it["name"], it.get("beside")).map(|_| true),
            _ => return Err(SAY_WHAT_FOR.into()),
        };
        // While a page changes there can be nothing to ask.
        or(found, |_| Ok(false))
    }

    fn words_of_page(&self) -> Step<String> {
        self.of_frames("nova.text()")
    }

    fn of_frames(&self, what: &str) -> Step<String> {
        let frames = frames(&self.line)?;
        let mut all = String::new();
        for frame in &frames {
            let words = evaluate(&self.line, &frame.session, frame.context, what)?;
            all.push_str(words.as_str().unwrap_or_default());
            all.push('\n');
        }
        Ok(self.line.shared.board().clean(&all))
    }

    fn read(&self, what: &Value) -> Step<Value> {
        if what.is_null() {
            let all = format!("nova.follows(null, {}), nova.text() + nova.fields()", self.shown());
            return Ok(json!(self.of_frames(&all)?.trim()));
        }
        let held = match what {
            // Words to read need not be something to press.
            Value::String(words) if !words.starts_with("css=") => self.by_words(words)?,
            _ => self.find(what)?,
        };
        let says = "function(seen, secrets) { const el = nova.follows([this], seen)[0]; \
                    return nova.splits(secrets)(el) ? '(hidden)' : nova.value(el) + nova.unfolded(this) }";
        let secrets = json!(self.line.shared.board().secrets);
        let value = self.ask(&held, says, json!([self.shown(), secrets]))?;
        Ok(json!(self.line.shared.board().clean(value.as_str().unwrap_or_default().trim())))
    }

    fn read_all(&self, path: &str) -> Step<Value> {
        let path = path.strip_prefix("css=").unwrap_or(path);
        let frames = frames(&self.line)?;
        let (mut all, seen) = (Vec::new(), self.shown());
        for frame in &frames {
            let secrets = json!(self.line.shared.board().secrets);
            let things = format!("nova.css({}, {secrets}).slice(0, 5000)", json!(path));
            let ask = format!(
                "((all, part) => all.map((el) => part(el) ? '(hidden)' : nova.value(el).trim()))(nova.follows({things}, {seen}), nova.splits({secrets}))"
            );
            let list = evaluate(&self.line, &frame.session, frame.context, &ask)
                .map_err(|no| if no == No::Over { no } else { No::Why(format!("\"{path}\" is not a CSS path.")) })?;
            all.extend(list.as_array().into_iter().flatten().map(|v| v.as_str().unwrap_or_default().to_owned()));
        }
        let all = self.line.shared.board().clean_all(&all);
        if all.len() >= 5000 {
            self.line.record(|b| b.say(format!("Only the first 5000 of \"{path}\" were read.")));
        }
        Ok(json!(all))
    }

    /// True when it went on, false at the end.
    fn scroll(&self, how: &Value, what: &Value) -> Step<Value> {
        let held = match how.as_str() {
            Some("down") => return self.wheel(1.0, what).map(Value::Bool),
            Some("up") => return self.wheel(-1.0, what).map(Value::Bool),
            Some(words) if !words.trim().is_empty() && !words.starts_with("css=") => self.down_to(words, what)?,
            _ => self.find(how)?,
        };
        self.ready(&held, false)?;
        Ok(json!(true))
    }

    /// Goes down until some words are there. A long list has only what was looked at so far.
    fn down_to(&self, words: &str, list: &Value) -> Step<Held> {
        const LOADS: Duration = Duration::from_secs(3);
        let mut moved = Instant::now();
        loop {
            match self.by_any(words) {
                Err(No::Why(why)) if moved.elapsed() > LOADS => return Err(No::Why(why)),
                Err(No::Why(_)) if self.wheel(1.0, list)? => moved = Instant::now(),
                Err(No::Why(_)) => {}
                done => return done,
            }
        }
    }

    fn wheel(&self, way: f64, what: &Value) -> Step<bool> {
        let frames = frames(&self.line)?;
        let (at, x, y, inner) = if what.is_null() {
            let size = evaluate(&self.line, "", frames[0].context, "[innerWidth / 2, innerHeight / 2]")?;
            let (x, y) = (number(&size[0]), number(&size[1]));
            (0, x, y, (x, y))
        } else {
            let held = self.find(what)?;
            let spot = self.ready(&held, false)?;
            (held.at, spot.x, spot.y, (spot.chain[0].1, spot.chain[0].2))
        };
        self.rests()?;
        let ask = format!("nova.scroller({}, {})", inner.0, inner.1);
        let state = || evaluate(&self.line, &frames[at].session, frames[at].context, &ask);
        let before = state()?;
        let step = way * (before[2].as_f64().unwrap_or(600.0) * 0.8).max(50.0);
        let alone = self.line.shared.board().nobody.is_some();
        let roll = || {
            if alone {
                let ask = format!("nova.rolls({}, {}, {step})", inner.0, inner.1);
                return evaluate(&self.line, &frames[at].session, frames[at].context, &ask);
            }
            let wheel = json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": step });
            self.line.call("", "Input.dispatchMouseEvent", wheel)
        };
        roll()?;
        // It glides, and a list may load more at its end.
        let mut last = before.clone();
        let mut still = 0;
        for poll in 0..40 {
            self.line.pause(Duration::from_millis(50))?;
            let now = state()?;
            still = if now == last { still + 1 } else { 0 };
            last = now;
            let at_end = way > 0.0 && number(&last[0]) + number(&last[2]) + 2.0 >= number(&last[1]);
            // The first wheel can arrive before the page accepts input. Never retry at a boundary or after motion.
            let room = if way > 0.0 { !at_end } else { number(&last[0]) > 0.0 };
            if poll == 2 && still == 3 && room {
                roll()?;
                still = 0;
                continue;
            }
            if still >= if at_end { 12 } else { 3 } {
                break;
            }
        }
        Ok(last[0] != before[0] || last[1] != before[1])
    }

    fn upload(&self, what: &Value, files: &Value) -> Step<Value> {
        let held = self.find(what)?;
        let root = self.line.folder.as_deref().ok_or("There is no folder to take files from.")?;
        let names: Vec<&str> = match files {
            Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
            one => one.as_str().into_iter().collect(),
        };
        if names.is_empty() {
            return Err("Say which file: upload(what, \"path\").".into());
        }
        let paths = names.iter().map(|name| below(root, name)).collect::<Step<Vec<_>>>()?;
        let kind = self.ask(&held, "function() { return nova.what(this) }", json!([]))?;
        if kind["kind"] != "file" {
            return Err(No::Why(format!(
                "{} takes no files. Look for the field that does: \"css=input[type=file]\".",
                capital(&held.words)
            )));
        }
        if paths.len() > 1 && kind["many"] != true {
            return Err(No::Why(format!("{} takes only one file.", capital(&held.words))));
        }
        let begun = self.line.shared.board().begun;
        let params = json!({ "files": paths, "objectId": held.object });
        self.line.call(&held.frame().session, "DOM.setFileInputFiles", params)?;
        self.settle(begun)
    }

    /// What the page asked for and what broke. An engine that does not tell has at least a list in the page.
    fn log(&self, all: bool) -> Step<Value> {
        let mut board = self.line.owned()?;
        if board.log.hears {
            let told = board.log.tells(all);
            return Ok(json!(board.clean(&told)));
        }
        drop(board);
        let mut log = Log::default();
        for frame in frames(&self.line)? {
            let list = "performance.getEntriesByType('resource').slice(-200).map((it) => \
                        [it.initiatorType, it.name, it.responseStatus || null])";
            let found = evaluate(&self.line, &frame.session, frame.context, list)?;
            for it in found.as_array().into_iter().flatten() {
                let status = it[2].as_u64().and_then(|it| u16::try_from(it).ok());
                log.lists(it[0].as_str().unwrap_or_default(), it[1].as_str().unwrap_or_default(), status);
            }
        }
        Ok(json!(self.line.owned()?.clean(&log.tells(all))))
    }

    pub fn picture(&self, what: &Value) -> Step<Value> {
        let picture = self.capture(what)?;
        self.line.record(|board| board.pictures.push(picture));
        Ok(Value::Null)
    }

    pub(crate) fn capture(&self, what: &Value) -> Step<String> {
        let mut params = json!({ "format": "png" });
        if !what.is_null() {
            let held = self.find(what)?;
            let room = self.ready(&held, false)?.room;
            let down = evaluate(&self.line, "", held.frames[0].context, "[scrollX, scrollY]")?;
            params["clip"] = json!({
                "x": number(&room["x"]) + number(&down[0]), "y": number(&room["y"]) + number(&down[1]),
                "width": room["w"], "height": room["h"], "scale": 1,
            });
        }
        // Another document can lie in the part that is cut out.
        let (frames, all) = all_frames(&self.line)?;
        if what.is_null() {
            let (clip, _) = self.in_sight(&frames, |w, h| MOST / w.max(h))?;
            if number(&clip["scale"]) < 1.0 {
                params["clip"] = clip;
            }
        }
        self.taken(&frames, all, params)
    }

    /// With every password covered, or none. `all`: every document of the page is among them.
    fn taken(&self, frames: &[Frame], all: bool, params: Value) -> Step<String> {
        let _alone = self.line.pictures()?;
        let cover = |on: bool| {
            for frame in frames {
                let _ = evaluate(&self.line, &frame.session, frame.context, &format!("nova.cover({on})"));
            }
        };
        // This and the next, before and after: the page goes on meanwhile.
        let stands = || -> Step<bool> {
            let ask = |f: &Frame| evaluate(&self.line, &f.session, f.context, "nova.stands()");
            frames.iter().try_fold(false, |any, frame| Ok(any | (ask(frame)? != false)))
        };
        // Where nobody can say it, it counts as one.
        let signs_in = || {
            let says = |f: &Frame| evaluate(&self.line, &f.session, f.context, "nova.asksIn()");
            !all || frames.iter().any(|f| !says(f).is_ok_and(|it| it.as_str().is_some_and(|at| !is_door(at))))
        };
        let extension = || {
            let mut sessions: Vec<_> = frames.iter().map(|it| &it.session).collect();
            sessions.sort_unstable();
            sessions.dedup();
            for it in sessions {
                if !shown_by_extensions(&self.line, it)?.is_empty() {
                    return Err(No::from(
                        "There is no picture: an extension of the person shows something on this page. read() works.",
                    ));
                }
            }
            Ok(())
        };
        extension()?;
        cover(true);
        let (before, signed) = (stands(), signs_in());
        let shot = self.line.call("", "Page.captureScreenshot", params);
        let after = stands();
        let came = extension();
        let sign_in = signs_in() || signed;
        self.line.record(|board| board.sign_in = Some(sign_in || board.sign_in == Some(true)));
        cover(false);
        if before? || after? {
            return Err(
                "There is no picture: a password, a card or a code stands in the words of this page. read() gives them without it."
                    .into(),
            );
        }
        came?;
        Ok(shot?["data"].as_str().unwrap_or_default().to_owned())
    }

    fn answer(&self, yes: bool, text: Option<String>) -> Step<Value> {
        let begun = {
            let board = self.line.shared.board();
            if board.dialog.is_none() {
                return Err("The page asks nothing.".into());
            }
            board.begun
        };
        self.line.job(|page, run| Job::Reply { page, run, yes, text });
        self.line.wait(READY, |b| b.dialog.is_none().then_some(()))?;
        self.settle(begun)
    }
}

const SAY_WHAT: &str = "Say what: a number from look(), the name of a thing, { name: \"Delete\", beside: \"words in its row\" }, or \"css=...\".";
const SAY_WHAT_FOR: &str =
    "Say what to wait for: words, a number, \"css=...\", { gone: \"words\" } or { address: \"part\" }.";
const NOBODY: &str = "Nobody sits here. Go on without it, and say at the end what they have to do on this page.";
/// So much of what was folded comes back by itself.
const FOLDED: usize = 3_000;
const IS_GONE: &str = "It is gone.";
const NO_DOOR: &str =
    "No form to sign in with stands on this page. Go to where the site asks for a name or a password first.";
const ASKS_MORE: &str = "This form asks for more than a name and a password, so Nova does not fill it in. The person does: yourTurn(\"why\").";
const NOTHING: &str = "Nothing was pressed";
/// Said before anything was pressed.
const GONE: &str = "is gone. Look again.";
const ELSEWHERE: &str = "The page changed before the press on";
const UNFELT: &str = "did not feel it";
const FRAMED: &str = "a frame lies there.";
const FEELS: Duration = Duration::from_millis(400);
/// What can be pressed and has no words that somebody typed.
const PRESSED: [&str; 7] = ["button", "link", "checkbox", "radio", "switch", "tab", "menu item"];

fn elsewhere(held: &Held) -> No {
    No::Why(format!("{ELSEWHERE} {}. Look again.", held.words))
}

/// What was found by its name is the same on another page when it is of the same kind and name. A path or plain words in
/// quotes do not say what they lead to.
fn same(was: &Held, now: Held) -> Step<Held> {
    if now.whole == was.whole && !was.whole.is_empty() { Ok(now) } else { Err(elsewhere(was)) }
}

fn whole(thing: &Thing) -> String {
    format!("{} {}", thing.role, thing.name)
}

/// What there is when it did not work. A run that is over stays over.
fn or<T>(step: Step<T>, other: impl FnOnce(String) -> Step<T>) -> Step<T> {
    step.or_else(|no| if let No::Why(why) = no { other(why) } else { Err(no) })
}

/// The engine does nothing with what the page took away meanwhile, whatever it says of it.
fn gone(no: No) -> No {
    if no == No::Over { no } else { IS_GONE.into() }
}

fn beside(name: &str) -> String {
    format!("{{ name: {}, beside: \"words in its row\" }}", json!(short(name)))
}

fn nothing(name: &str) -> No {
    No::Why(format!("There is nothing called \"{name}\" to press or type into."))
}

fn several(name: &str, found: &[(usize, Thing)]) -> No {
    let list: Vec<_> = found.iter().take(8).map(|(n, thing)| format!("{n} {}", thing.words())).collect();
    No::Why(format!(
        "{} things are called \"{name}\": {}. Use the number, or {}.",
        found.len(),
        list.join(", "),
        beside(name)
    ))
}

fn taken_away(held: &Held) -> No {
    No::Why(format!(
        "The page took the keyboard away from {} in the middle, so the rest was not typed. Look again.",
        held.words
    ))
}

fn resolve_params(node: i64, context: i64) -> Value {
    json!({ "backendNodeId": node, "executionContextId": context, "objectGroup": "nova" })
}

fn mouse(kind: &str, spot: &Spot, button: &str, times: u64) -> Value {
    let mut it = json!({ "type": kind, "x": spot.x, "y": spot.y, "button": button, "clickCount": times });
    if kind == "mouseMoved" && button == "left" {
        it["buttons"] = json!(1);
    }
    it
}

/// What the person sees of an agent's pointer, for a call on its way to the engine.
pub fn seen(method: &str, params: &Value) -> Option<News> {
    let kind = params["type"].as_str().filter(|_| method == "Input.dispatchMouseEvent")?;
    let at = [params["x"].as_f64()?, params["y"].as_f64()?];
    (kind != "mouseReleased").then_some(News::Hand { at, presses: kind == "mousePressed" })
}

fn seconds(value: &Value, usual: f64) -> Duration {
    Duration::from_secs_f64(value.as_f64().unwrap_or(usual).clamp(0.0, 3600.0))
}

fn all_of(says: &Value) -> Vec<String> {
    says.as_array().into_iter().flatten().filter_map(Value::as_str).map(Into::into).collect()
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// `button "Send"` names a role too.
fn split_role(words: &str) -> (Option<&str>, &str) {
    const ROLES: &str = "button|link|field|password|choice|list|checkbox|radio|switch|slider|tab|menu item|option|\
                         tree item|pressable";
    ROLES
        .split('|')
        .find_map(|role| {
            let name = words.strip_prefix(role)?.trim().strip_prefix('"')?.strip_suffix('"')?;
            Some((Some(role), name))
        })
        .unwrap_or((None, words))
}

/// Only what a site on the web can be. Not files, not the engine's own pages, no scripts.
pub fn address_of(address: &str) -> Step<String> {
    let address = address.trim();
    let local = ["localhost", "127.", "[::1]"].iter().any(|h| address.starts_with(h));
    let lower = address.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower == "about:blank" {
        return Ok(address.into());
    }
    let port = address.split_once(':').is_some_and(|(_, rest)| rest.starts_with(|c: char| c.is_ascii_digit()));
    if address.is_empty() || address.contains(char::is_whitespace) || (address.contains(':') && !port && !local) {
        return Err(No::Why(format!("\"{address}\" is not an address an agent can open. It opens http and https.")));
    }
    Ok(format!("{}://{address}", if local { "http" } else { "https" }))
}

/// A file below the folder, also after every link is followed.
fn below(root: &Path, name: &str) -> Step<String> {
    let root = files::real(root).map_err(|_| No::from("The folder to take files from is gone."))?;
    let file = files::real(root.join(name)).map_err(|_| No::Why(format!("There is no file \"{name}\".")))?;
    if !files::bare(&file).starts_with(files::bare(&root)) {
        return Err(No::Why(format!("\"{name}\" is not in the folder of this work.")));
    }
    if !file.is_file() {
        return Err(No::Why(format!("\"{name}\" is not a file.")));
    }
    Ok(file.to_string_lossy().into_owned())
}

pub fn clean(mut event: Value) -> Value {
    if let Some(fields) = event.as_object_mut() {
        fields.retain(|_, v| !v.is_null());
    }
    event
}

/// A key by its name, as DevTools wants it. `Ctrl+Shift+K` works too.
pub fn key_event(name: &str) -> Option<Value> {
    let mut modifiers = 0;
    let mut rest = name.trim();
    while let Some((first, more)) = rest.split_once('+').filter(|(f, m)| !f.is_empty() && !m.is_empty()) {
        modifiers |= match first.to_ascii_lowercase().as_str() {
            "alt" => 1,
            "ctrl" | "control" => 2,
            "meta" | "cmd" => 4,
            "shift" => 8,
            _ => return None,
        };
        rest = more;
    }
    let (key, code, number, text): (String, String, u32, Option<String>) = match rest.to_ascii_lowercase().as_str() {
        "enter" | "return" => ("Enter".into(), "Enter".into(), 13, Some("\r".into())),
        "tab" => ("Tab".into(), "Tab".into(), 9, None),
        "escape" | "esc" => ("Escape".into(), "Escape".into(), 27, None),
        "backspace" => ("Backspace".into(), "Backspace".into(), 8, None),
        "delete" => ("Delete".into(), "Delete".into(), 46, None),
        "space" => (" ".into(), "Space".into(), 32, Some(" ".into())),
        "arrowleft" | "left" => ("ArrowLeft".into(), "ArrowLeft".into(), 37, None),
        "arrowup" | "up" => ("ArrowUp".into(), "ArrowUp".into(), 38, None),
        "arrowright" | "right" => ("ArrowRight".into(), "ArrowRight".into(), 39, None),
        "arrowdown" | "down" => ("ArrowDown".into(), "ArrowDown".into(), 40, None),
        "pageup" => ("PageUp".into(), "PageUp".into(), 33, None),
        "pagedown" => ("PageDown".into(), "PageDown".into(), 34, None),
        "end" => ("End".into(), "End".into(), 35, None),
        "home" => ("Home".into(), "Home".into(), 36, None),
        other => {
            if let Some(n) =
                other.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=12).contains(n))
            {
                (format!("F{n}"), format!("F{n}"), 111 + n, None)
            } else {
                let mut letters = rest.chars();
                let letter = letters.next().filter(|_| letters.next().is_none())?;
                let big = letter.to_ascii_uppercase();
                let code = if big.is_ascii_uppercase() {
                    format!("Key{big}")
                } else if big.is_ascii_digit() {
                    format!("Digit{big}")
                } else {
                    String::new()
                };
                let number = if big.is_ascii_alphanumeric() { big as u32 } else { 0 };
                // A command is named by its large letter; the keyboard says the small one unless Shift is held.
                let letter =
                    if modifiers & 7 != 0 && modifiers & 8 == 0 { letter.to_ascii_lowercase() } else { letter };
                (letter.to_string(), code, number, Some(letter.to_string()))
            }
        }
    };
    // With Ctrl, Alt or the command key a letter is a command and writes nothing.
    let text = text.filter(|_| modifiers & 7 == 0);
    Some(json!({ "key": key, "code": code, "windowsVirtualKeyCode": number, "modifiers": modifiers, "text": text }))
}

/// Whether an agent may start on a page now.
pub fn may(holder: Holder, by: uuid::Uuid) -> Result<(), &'static str> {
    match holder {
        Holder::Person => Err("The person has this page. End your turn: you hear when they give it back."),
        Holder::Agent(other) if other != by => Err("Another agent has this page."),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_opens_only_sites() {
        for (typed, opened) in [
            ("example.com", "https://example.com"),
            ("localhost:3000/a", "http://localhost:3000/a"),
            ("127.0.0.1:80", "http://127.0.0.1:80"),
            ("example.com:8080", "https://example.com:8080"),
            ("http://a.b/c?d=e:f", "http://a.b/c?d=e:f"),
        ] {
            assert_eq!(address_of(typed), Ok(opened.into()));
        }
        for refused in ["file:///c:/x", "javascript:alert(1)", "edge://settings", "data:text/html,x", "two words", ""] {
            assert!(address_of(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_key_with_ctrl_writes_nothing() {
        assert_eq!(key_event("a").expect("a key")["text"], "a");
        let chord = key_event("Ctrl+Shift+A").expect("a chord");
        assert_eq!((&chord["modifiers"], &chord["text"], &chord["code"]), (&json!(10), &Value::Null, &json!("KeyA")));
        assert_eq!(key_event("Ctrl+A").expect("a chord")["key"], "a");
        assert_eq!(key_event("+").expect("plus")["key"], "+");
        assert_eq!(key_event("Hyper+A"), None);
        assert_eq!(key_event("Entre"), None);
    }

    #[test]
    fn files_come_only_from_the_folder() {
        let folder = std::env::temp_dir().join(format!("nova-pages-below-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("in")).expect("a folder");
        std::fs::write(folder.join("in/a.txt"), "a").expect("a file");
        std::fs::write(folder.join("out.txt"), "b").expect("a file");
        let root = folder.join("in");
        assert!(below(&root, "a.txt").is_ok());
        for refused in ["../out.txt", "b.txt", ".", folder.join("out.txt").to_str().expect("a path")] {
            assert!(below(&root, refused).is_err(), "{refused}");
        }
        std::fs::remove_dir_all(&folder).expect("gone");
    }
}
