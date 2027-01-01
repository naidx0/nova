//! What the person says stands in the box while they speak, after what stood there. Who makes words of it is behind
//! `nova_windows::Ear`: the system does, on the computer itself.

use nova_model::ThingId;
use nova_windows::{Ear, Heard, Right};
use stencil_ui::{Document, NodeId, ui};

use crate::nova::Nova;
use crate::over;
use crate::press::press;
use crate::start::Icon;

/// Nobody says anything for so long, in seconds: the microphone goes off.
const QUIET: f64 = 20.0;
/// The keys that call Nova are held for so long: the person wants to speak.
const HELD: f64 = 0.35;
/// So often it is looked whether they are let go.
const LOOK: f64 = 0.05;

#[derive(Default)]
pub struct Voice {
    now: Option<Now>,
    /// When the keys that call Nova were pressed.
    keys: Option<f64>,
    /// So many times somebody spoke. What comes late from the time before is not for this one.
    count: u64,
    #[cfg(test)]
    pub held: bool,
}

struct Now {
    thing: ThingId,
    ear: Box<dyn Ear>,
    /// What stood in the box, and what is there with the words so far.
    before: String,
    whole: String,
    /// The last word was at this second.
    at: f64,
    /// The keys are held, and it is over when they are let go.
    held: bool,
    /// The person has said it all, and the last words are on their way.
    ends: bool,
}

/// Where Nova can write what one says.
pub const fn can() -> bool {
    cfg!(any(windows, target_os = "macos"))
}

pub fn listens(nova: &Nova, thing: ThingId) -> bool {
    nova.see::<Voice>().now.as_ref().is_some_and(|it| it.thing == thing && !it.ends)
}

/// Beside the round button.
pub fn button(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let on = listens(nova, thing);
    let title = if on { "Stop dictation" } else { "Dictate" };
    ui!(retain doc, at =>
        <button id={format!("voice-{thing}")} class="icon mid with-tool voice" class:on={on} title={title} aria-label={title} aria-pressed={on.to_string()}
            on:click={press(move |n| turns(n, thing))}>if on { <i:hears/> } else { <i:mic/> }</button>
    )
}

fn turns(nova: &mut Nova, thing: ThingId) {
    if listens(nova, thing) {
        ends(nova);
    } else if over::rights::has(nova, Right::Listen) {
        begins(nova, thing, false);
    } else {
        over::rights::asks(nova, Right::Listen);
    }
    nova.focus_box();
}

fn begins(nova: &mut Nova, thing: ThingId, held: bool) {
    let (count, post) = (nova.see::<Voice>().count + 1, nova.post());
    let says = Box::new(move |heard| {
        post.send(move |n| {
            if n.see::<Voice>().count == count {
                hears(n, heard)
            }
        })
    });
    #[cfg(test)]
    let ear: Result<Box<dyn Ear>, String> = {
        drop(says);
        Ok(Box::new(Pretend))
    };
    #[cfg(not(test))]
    let ear = nova_windows::listen(says);
    match ear {
        Ok(ear) => {
            let before = nova.desk.paper(thing).text.to_owned();
            let now = Now { thing, ear, whole: before.clone(), before, at: nova.clock, held, ends: false };
            let voice = nova.my::<Voice>();
            (voice.now, voice.count) = (Some(now), count);
        }
        Err(why) => nova.tell(why),
    }
}

#[cfg(test)]
struct Pretend;

#[cfg(test)]
impl Ear for Pretend {
    fn ends(&mut self) {}
}

pub fn hears(nova: &mut Nova, heard: Heard) {
    let clock = nova.clock;
    let Some(it) = &mut nova.my::<Voice>().now else { return };
    match heard {
        Heard::Words(words) => {
            let gap = if it.before.is_empty() || it.before.ends_with(char::is_whitespace) { "" } else { " " };
            it.whole = format!("{}{gap}{words}", it.before);
            it.at = clock;
            let (thing, whole) = (it.thing, it.whole.clone());
            nova.act(|d| d.typed(thing, &whole));
        }
        Heard::Over(why) => {
            nova.my::<Voice>().now = None;
            why.into_iter().for_each(|why| nova.tell(why));
        }
    }
}

fn ends(nova: &mut Nova) {
    if let Some(it) = &mut nova.my::<Voice>().now {
        it.ends = true;
        it.ear.ends();
    }
}

/// At once, and what comes late changes nothing: the words are sent, or nobody sees any more that it listens.
pub fn leaves(nova: &mut Nova) {
    if nova.see::<Voice>().now.is_some() {
        nova.my::<Voice>().now = None;
    }
}

/// The keys that call Nova went down. A short press only calls it.
pub fn called(nova: &mut Nova) {
    if can() && over::rights::has(nova, Right::Listen) {
        nova.my::<Voice>().keys = Some(nova.clock);
    }
}

fn holds(_nova: &Nova) -> bool {
    #[cfg(test)]
    return _nova.see::<Voice>().held;
    #[cfg(not(test))]
    nova_windows::holds()
}

/// Before each picture. Gives when it looks again.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    let clock = nova.clock;
    if let Some(since) = nova.see::<Voice>().keys {
        if !holds(nova) {
            nova.my::<Voice>().keys = None;
        } else if clock >= since + HELD {
            nova.my::<Voice>().keys = None;
            over::stays_for_words(nova);
            if let Some(thing) = nova.desk.nova() {
                begins(nova, thing, true);
            }
        } else {
            return Some(clock + LOOK);
        }
    }
    let it = nova.see::<Voice>().now.as_ref()?;
    // Whoever writes with the keys meanwhile, or sends, has the box for themselves.
    if nova.desk.paper(it.thing).text != it.whole {
        leaves(nova);
        return None;
    }
    if !it.ends && (it.held && !holds(nova) || clock >= it.at + QUIET) {
        ends(nova);
        return Some(clock + QUIET);
    }
    // Whoever makes the words has died: the last one was long ago.
    if it.ends && clock >= it.at + 2.0 * QUIET {
        leaves(nova);
        return None;
    }
    Some(clock + if it.held && !it.ends { LOOK } else { 1.0 })
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use crate::over::rights::Page;
    use crate::tests::Screen;
    use stencil_ui::{Key, Modifiers};

    fn start() -> (Screen, ThingId) {
        let mut s = Screen::new();
        s.types("say ");
        let thing = crate::talk::tests::thing(&s);
        (s, thing)
    }

    fn says(s: &mut Screen, words: &str) {
        hears(&mut s.window.nova, Heard::Words(words.into()));
        s.run(50.0);
    }

    fn text(s: &Screen, thing: ThingId) -> String {
        s.window.nova.desk.paper(thing).text.to_owned()
    }

    #[test]
    fn what_one_says_stands_in_the_box_while_one_speaks() {
        let (mut s, thing) = start();
        // The first press asks the system, and nothing listens yet.
        s.press(".voice");
        assert_eq!(
            (s.window.nova.see::<Page>().asked.clone(), listens(&s.window.nova, thing)),
            (vec![Right::Listen], false)
        );
        s.window.nova.my::<Page>().pretend[2] = true;
        s.press(".voice");
        s.run(50.0);
        assert_eq!((listens(&s.window.nova, thing), s.all(".voice.on").len()), (true, 1));
        says(&mut s, "We open");
        says(&mut s, "We open at nine.");
        let field = s.one("textarea");
        assert_eq!(
            (text(&s, thing).as_str(), s.window.ui.input_value(field)),
            ("say We open at nine.", "say We open at nine.")
        );
        // One more press, and the last words still come.
        s.press(".voice");
        assert!(!listens(&s.window.nova, thing));
        says(&mut s, "We open at nine today.");
        hears(&mut s.window.nova, Heard::Over(None));
        assert_eq!(text(&s, thing), "say We open at nine today.");
        // What comes when it was sent changes nothing.
        s.press(".voice");
        says(&mut s, "And ten.");
        s.key(Key::Enter, Modifiers::default());
        says(&mut s, "And ten to twelve.");
        s.until("its answer", |s| s.says(".answer").contains("And ten."));
        assert!(s.window.nova.see::<Voice>().now.is_none() && s.says("textarea").is_empty());
    }

    #[test]
    fn it_listens_while_the_keys_are_held_and_a_short_press_only_calls() {
        let (mut s, thing) = start();
        s.window.nova.my::<Page>().pretend[2] = true;
        s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        let nova = s.window.nova.desk.nova().unwrap();
        called(&mut s.window.nova);
        s.run(600.0);
        assert!(!listens(&s.window.nova, nova), "they were let go");
        s.window.nova.my::<Voice>().held = true;
        called(&mut s.window.nova);
        s.run(600.0);
        assert!(listens(&s.window.nova, nova) && !listens(&s.window.nova, thing));
        says(&mut s, "Good morning");
        s.window.nova.my::<Voice>().held = false;
        s.run(200.0);
        assert!(!listens(&s.window.nova, nova));
        assert_eq!(text(&s, nova), "Good morning");
    }

    #[test]
    fn nobody_is_heard_who_types_or_went_away_or_says_nothing() {
        let (mut s, thing) = start();
        s.window.nova.my::<Page>().pretend[2] = true;
        let ways: [fn(&mut Screen); 3] = [
            |s| s.types("x"),
            |s| stencil_window::Doc::window_focus(&mut s.window, false),
            |s| s.run(QUIET * 1000.0 + 500.0),
        ];
        for leaves in ways {
            s.press(".voice");
            says(&mut s, "One");
            assert!(listens(&s.window.nova, thing));
            leaves(&mut s);
            s.run(50.0);
            assert!(!listens(&s.window.nova, thing));
            hears(&mut s.window.nova, Heard::Over(None));
        }
    }
}
