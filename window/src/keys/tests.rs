//! Every key of the table, with each thing in front that can have the keyboard.

use nova_desk::{Command, KEYS, Over, Side, View};
use nova_model::ThingId;
use stencil_ui::{Key, Modifiers};

use crate::tests::Screen;
use crate::{pages, reach, talk, terminal};

const MAC: bool = cfg!(target_os = "macos");

/// What has the keyboard, and what may lie over it.
const PLACES: [&str; 8] = ["box", "page", "terminal", "models", "menu", "settings", "find", "nova"];

/// What is in front after a key, how many tabs and halves there are, what lies over them, and where the keyboard is. Two
/// tabs were there, `it` in front of `other`, and `closed` was closed.
const DOES: [(&str, &str); 27] = [
    ("Ctrl+T", "new, 3 tabs, 1 half, keys in it"),
    ("Ctrl+Shift+T", "closed, 3 tabs, 1 half, keys in it"),
    ("Ctrl+W", "other, 1 tab, 1 half, keys in it"),
    ("Ctrl+E", "other, 1 tab, 1 half, keys in it, settled"),
    ("Ctrl+0", "inbox, 2 tabs"),
    // At the side of the session, whose talk stays in sight.
    ("Ctrl+I", "its inbox, 2 tabs, 2 halves, keys in it"),
    ("Ctrl+,", "it, 2 tabs, 1 half, Settings, keys there"),
    // Nobody waits.
    ("Ctrl+Shift+A", "it, 2 tabs, 1 half, keys in it"),
    ("Ctrl+Shift+U", "usage, 3 tabs, 1 half"),
    ("Ctrl+J", "it, 2 tabs, 1 half, Nova, keys there"),
    ("Ctrl+B", "it, 2 tabs, 1 half, keys in it"),
    ("Ctrl+Shift+Enter", "it, 2 tabs, 1 half, keys in it"),
    ("Ctrl+D", "new, 2 tabs, 2 halves, keys in it"),
    ("Ctrl+Shift+D", "new, 2 tabs, 2 halves, keys in it"),
    // What stood in that half is a tab of its own again.
    ("Alt+T", "new, 3 tabs, 3 halves, keys in it"),
    ("Ctrl+Tab", "other, 2 tabs, 1 half, keys in it"),
    ("Ctrl+Shift+Tab", "other, 2 tabs, 1 half, keys in it"),
    ("Ctrl+1", "other, 2 tabs, 1 half, keys in it"),
    ("Ctrl+2", "it, 2 tabs, 1 half, keys in it"),
    ("Alt+Left", "it, 2 tabs, 3 halves, keys in it"),
    ("Alt+Right", "new, 2 tabs, 3 halves, keys in it"),
    ("Alt+Up", "it, 2 tabs, 3 halves, keys in it"),
    ("Alt+Down", "new, 2 tabs, 3 halves, keys in it"),
    ("Ctrl+K", "it, 2 tabs, 1 half, Find, keys there"),
    ("Ctrl+=", "it, 2 tabs, 1 half, keys in it, 110 %"),
    ("Ctrl+-", "it, 2 tabs, 1 half, keys in it, 90 %"),
    ("Escape", "it, 2 tabs, 1 half, keys in it"),
];

struct World {
    s: Screen,
    /// Three talks, a page and a terminal.
    all: Vec<(&'static str, ThingId)>,
    it: ThingId,
}

impl World {
    fn new() -> Self {
        let mut s = Screen::new();
        let mut all = vec![];
        for (name, words) in [("other", "say Other"), ("closed", "say Closed"), ("box", "say Box")] {
            s.press("#new-tab");
            s.say(words);
            s.until("an answer", |s| s.says(".answer").contains(&words[4..]));
            all.push((name, s.window.nova.here().unwrap()));
        }
        all.push(("page", pages::tests::page(&mut s)));
        all.push(("terminal", terminal::tests::shell(&mut s)));
        Self { s, it: all[0].1, all }
    }

    fn id(&self, name: &str) -> Option<ThingId> {
        self.all.iter().find(|it| it.0 == name).map(|it| it.1)
    }

    /// What Find would open now, as it says it there.
    fn chosen(&self) -> &'static str {
        let says = if self.s.all(".hit.on").is_empty() { String::new() } else { self.s.says(".hit.on .name") };
        let named = |id| self.s.window.nova.desk.thing(id).is_some_and(|it| it.name == says);
        self.all.iter().find(|it| named(it.1)).map_or("nothing", |it| it.0)
    }

    /// `it` is in front as one uses it, with this over it.
    fn begins(&mut self, place: &str, halves: bool) {
        self.s.key(Key::Escape, Modifiers::default());
        let it = self.id(place).or(self.id("box")).unwrap();
        self.it = it;
        let [other, closed] = ["other", "closed"].map(|name| self.id(name).unwrap());
        self.s.window.nova.shut();
        self.s.window.nova.act(|d| {
            d.settle(it, false);
            for tab in d.tabs().iter().map(|t| t.id).collect::<Vec<_>>() {
                d.go_tab(tab);
                d.unfill();
                let halves = d.tab().unwrap().panes().iter().skip(1).map(|p| p.id).collect::<Vec<_>>();
                halves.into_iter().for_each(|half| d.close_pane(half));
                d.close_tab(tab);
            }
            for thing in [closed, other, it] {
                d.go(View::Thing(thing));
                if thing == closed {
                    d.close_tab(d.tab().unwrap().id);
                }
            }
            let at = d.tab().unwrap().at;
            for side in [Side::Right, Side::Down].into_iter().filter(|_| halves) {
                d.split(side);
                d.focus_pane(at);
            }
        });
        self.s.window.nova.act(|d| d.resize(0));
        if place == "page" {
            pages::tests::awake(&mut self.s, it);
        }
        self.s.window.nova.focus_box();
        self.s.run(300.0);
        match place {
            "models" => talk::choose_model(&mut self.s.window.nova, it),
            "menu" => {
                let id = self.s.window.nova.desk.tab().unwrap().at;
                self.s.press(&format!("#more-{id}"));
            }
            "settings" => self.s.press("#settings"),
            "find" => self.s.press("#find"),
            "nova" => crate::reach::come(&mut self.s.window.nova),
            _ => {}
        }
        self.s.run(300.0);
    }

    fn key(&mut self, keys: &str, place: &str) {
        let held: Vec<_> = keys.split('+').collect();
        let (name, held) = held.split_last().unwrap();
        let key = match *name {
            "Tab" => Key::Tab,
            "Left" => Key::Left,
            "Right" => Key::Right,
            "Up" => Key::Up,
            "Down" => Key::Down,
            "Escape" => Key::Escape,
            "Enter" => Key::Enter,
            letter => Key::Char(letter.chars().next().unwrap().to_ascii_lowercase()),
        };
        // Ctrl and a letter is the shell's, and Nova's with Shift.
        let shells = place == "terminal" && !MAC && ["W", "E", "I", "J", "K", "B"].contains(name);
        let mods = Modifiers {
            primary: held.contains(&"Ctrl") || MAC && held.contains(&"Alt") && *name != "T",
            secondary: MAC && keys == "Alt+T",
            shift: held.contains(&"Shift") || shells,
            alt: held.contains(&"Alt") && !(MAC && *name == "T"),
            ..Modifiers::default()
        };
        if place == "page" {
            pages::tests::types(&mut self.s, key, mods)
        } else {
            self.s.key(key, mods)
        }
        self.s.run(300.0);
    }

    fn is(&self) -> String {
        let (nova, doc) = (&self.s.window.nova, &self.s.window.ui);
        let some = |n: usize, one: &str, more: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {more}") };
        let front = match nova.desk.front() {
            View::Thing(id) if id == self.it => "it",
            View::Thing(id) => self.all.iter().find(|it| it.1 == id).map_or("?", |it| it.0),
            View::New(_) => "new",
            View::Control => "inbox",
            View::Usage => "usage",
            View::Inbox(id) if id == self.it => "its inbox",
            _ => "?",
        };
        let mut all = vec![front.to_owned(), some(nova.desk.tabs().len(), "tab", "tabs")];
        all.extend(nova.desk.tab().map(|t| some(t.panes().len(), "half", "halves")));
        let over = match nova.desk.over() {
            Over::Nothing if !self.s.all(".sheet:not(.bye) .models").is_empty() => "Models",
            Over::Nothing if !self.s.all(".pop:not(.closing) .mi").is_empty() => "Menu",
            Over::Nothing if nova.is_open(reach::NAME) => "Nova",
            Over::Nothing => "",
            Over::Find => "Find",
            Over::Settings => "Settings",
        };
        all.extend(Some(over.to_owned()).filter(|it| !it.is_empty()));
        let has = |what: &str| doc.focused().is_some_and(|it| doc.closest(it, what).is_some());
        let keys = if has(".sheet:not(.bye), .pop") {
            "keys there"
        } else if has(".pane.on") || pages::tests::has_keys(&self.s) {
            "keys in it"
        } else {
            ""
        };
        all.extend((!["inbox", "usage"].contains(&front)).then(|| keys.to_owned()));
        all.extend(
            (!nova.desk.tabs().iter().any(|t| t.main == View::Thing(self.it))
                && !nova.desk.threads().contains(&self.it))
            .then(|| "settled".into()),
        );
        all.extend(Some(format!("{:.0} %", nova.larger() * 100.0)).filter(|it| it != "100 %"));
        all.join(", ")
    }
}

/// Where a key does something else than in the box, and why.
fn but(place: &str, keys: &str) -> Option<String> {
    let lies = !["box", "page", "terminal"].contains(&place);
    let is = DOES.iter().find(|it| it.0 == keys)?.1;
    let rests = "it, 2 tabs, 1 half, keys in it";
    let over = |name: &str| {
        if is.contains(", keys in it") {
            is.replace(", keys in it", &format!(", {name}, keys there"))
        } else {
            format!("{is}, {name}")
        }
    };
    Some(match (place, keys) {
        // What lies over it goes first, and nothing under it.
        (_, "Ctrl+W") if lies => rests.into(),
        ("settings", "Ctrl+,") | ("nova", "Ctrl+J") => rests.into(),
        // There the arrows are the menu's. On a Mac Command is held too, and such keys it leaves to the window.
        // So is a letter with Alt.
        ("menu", "Alt+Left" | "Alt+Right" | "Alt+Up" | "Alt+Down" | "Alt+T") if !MAC => {
            "it, 2 tabs, 3 halves, Menu, keys there".into()
        }
        // Where one stays, so does it. Nova stays beside what one goes to, so that one can say "this one".
        // What lies over the window is not for that key.
        ("settings", "Ctrl+I") => rests.replace("in it", "there").replace("half,", "half, Settings,"),
        ("find", "Ctrl+I") => rests.replace("in it", "there").replace("half,", "half, Find,"),
        (
            "settings",
            "Ctrl+Shift+A" | "Ctrl+B" | "Ctrl+Shift+Enter" | "Ctrl+2" | "Alt+Left" | "Alt+Up" | "Ctrl+=" | "Ctrl+-",
        ) => over("Settings"),
        ("find", "Ctrl+Shift+A" | "Ctrl+B" | "Ctrl+2" | "Alt+Left" | "Alt+Up" | "Ctrl+=" | "Ctrl+-") => over("Find"),
        (
            "models",
            "Ctrl+Shift+A" | "Ctrl+B" | "Ctrl+Shift+Enter" | "Ctrl+2" | "Alt+Left" | "Alt+Up" | "Ctrl+=" | "Ctrl+-",
        ) => over("Models").replace("there", "in it"),
        ("nova", keys)
            if !["Ctrl+T", "Alt+T", "Ctrl+D", "Ctrl+Shift+D", "Ctrl+,", "Ctrl+K", "Ctrl+I", "Escape"]
                .contains(&keys) =>
        {
            over("Nova")
        }
        // The page grows, and not the window.
        ("page", "Ctrl+=" | "Ctrl+-" | "Ctrl+0") => rests.into(),
        // Letters lean there, and a page has no box: the whole Inbox opens from a terminal.
        ("page", "Ctrl+I") => rests.into(),
        ("terminal", "Ctrl+I") => "inbox, 2 tabs".into(),
        // It ends what the shell reads.
        ("terminal", "Ctrl+D") if !MAC => rests.into(),
        // It changes two words there, and a page of a Mac turns two letters round.
        ("terminal", "Alt+T") => "it, 2 tabs, 3 halves, keys in it".into(),
        ("page", "Alt+T") if MAC => "it, 2 tabs, 3 halves, keys in it".into(),
        _ => return None,
    })
}

#[test]
fn every_key_does_what_it_says_whatever_is_in_front() {
    let mut w = World::new();
    let named = |c: &Command| !matches!(c, Command::Tab(3..));
    assert_eq!(KEYS.iter().filter(|it| named(&it.1)).map(|it| it.0).collect::<Vec<_>>(), DOES.map(|it| it.0));
    let mut wrong = vec![];
    for place in PLACES {
        for (keys, does) in DOES {
            w.begins(place, keys.starts_with("Alt"));
            let chosen = w.chosen();
            w.key(keys, place);
            // There every Enter opens what is chosen: what was used last, so a page or the terminal.
            let opens = (place == "find" && keys == "Ctrl+Shift+Enter")
                .then(|| format!("{chosen}, 3 tabs, 1 half, keys in it"));
            let (is, does) = (w.is(), opens.or(but(place, keys)).unwrap_or(does.into()));
            if is != does {
                wrong.push(format!("{place:8} {keys:14} it is     {is}\n{:23} and not {does}", ""));
            }
        }
    }
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// The system of a Mac has it in its menu. On Windows it did nothing at all, in no place.
#[cfg(not(target_os = "macos"))]
#[test]
fn ctrl_q_ends_nova_also_in_a_page_and_with_shift_in_a_terminal() {
    let ctrl = |shift| Modifiers { primary: true, shift, ..Modifiers::default() };
    let asked = |s: &mut Screen| s.window.nova.take_asks().len();
    let mut s = Screen::new();
    asked(&mut s);
    assert!(s.takes_key(Key::Char('q'), ctrl(false)));
    assert_eq!(asked(&mut s), 1);
    let chord = |shift| nova_pages::Chord { key: 0x51, ctrl: true, shift, alt: false };
    assert!(pages::ours(chord(false)) && pages::ours(chord(true)));
    pages::tests::page(&mut s);
    s.run(64.0);
    asked(&mut s);
    pages::from_page(&mut s.window.nova, chord(false));
    s.run(64.0);
    assert_eq!(asked(&mut s), 1);
}

/// Control T beside Command T on a Mac. Elsewhere Ctrl with Alt types letters on many keyboards, so it is Alt alone.
#[test]
fn the_key_for_the_split_is_written_as_it_is_pressed() {
    assert_eq!(super::here("Alt+T"), if MAC { "Ctrl+T" } else { "Alt+T" });
    assert_eq!(super::here("Ctrl+T"), if MAC { "Cmd+T" } else { "Ctrl+T" });
    let held = Modifiers { secondary: MAC, alt: !MAC, ..Modifiers::default() };
    for writes in [false, true] {
        let key = super::desk_key(Key::Char('t'), held, writes).and_then(nova_desk::command);
        assert_eq!(key, Some(Command::NewHere), "also while one writes: {writes}");
    }
}

#[test]
fn a_menu_says_the_keys_of_this_computer() {
    let mut s = Screen::new();
    pages::tests::page(&mut s);
    s.press(".pane .icon[title=\"More\"]");
    let says = s.says(".pop:not(.closing)");
    let (ours, theirs) = if MAC { ("Cmd", "Ctrl") } else { ("Ctrl", "Cmd") };
    assert!(says.contains(ours) && !says.contains(theirs), "{says}");
}

/// `@`, a bracket or the sign of the euro need Option on many keyboards, or AltGr, which comes as Ctrl and Alt. Nobody had
/// the keyboard after a press beside the box, and the letter was gone without a word.
#[test]
fn a_letter_with_option_begins_a_message_as_every_other_does() {
    let mut s = Screen::new();
    s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(300.0);
    s.window.ui.blur();
    // The kit names the key without Option.
    s.key(Key::Char('l'), Modifiers { alt: true, primary: !MAC, ..Modifiers::default() });
    s.types("@shop");
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).text, "@shop");
}
