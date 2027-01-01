//! What reaches the person in another program: how much of it they did not look at yet, at Nova's sign in the task bar or
//! the dock, and a message of the system for each thing that came since they left. It goes when that is answered, wherever
//! it was. While Nova is in front nothing comes by itself: the session has its sign in the list, and the Inbox its number.

use nova_desk::notice::{self, Notice, Reply};
use nova_desk::{Desk, Need, View, words};
use stencil_window::system::{Notification, NotificationAction};

use crate::control::inbox;
use crate::nova::Nova;
use crate::{over, pages};

pub mod leave;

/// With when it came to be, so that the next question of a session is another one.
pub type What = (notice::About, nova_model::Ms);

/// Every message of ours begins so.
const OURS: &str = "nova-";
/// Several at once are one.
const MANY: &str = "nova-many";
const KNOW: &str = "nova-to-know";
const LATE: &str = "nova-late";
/// So long a question waits for its words. Then its message goes without them.
const WORDS: std::time::Duration = std::time::Duration::from_secs(2);
/// And so long the other computers have to say where the person is. Then it is said here.
const WHERE: std::time::Duration = std::time::Duration::from_secs(5);
/// So many of those that need the person stand there each for itself.
const EACH: usize = 3;

#[derive(Clone, Default)]
pub struct Told {
    /// The person knows of these: they were there when they left, or a message said them.
    known: Vec<What>,
    /// They had these in front of them, in the Inbox or in their session, so the sign does not count them.
    seen: Vec<Need>,
    /// What was in front then, and whether the sign has a number.
    front: (Option<View>, bool),
    /// What the messages are about, as long as they stand there.
    said: Vec<What>,
    pub posts: Vec<Post>,
    /// An answer came that nothing waits for any longer. It is said once.
    late: bool,
    pub many: usize,
    /// These came without their words. `true`: they had their time.
    wordless: Vec<(Need, bool)>,
}

/// The title of each message that went to the system.
#[cfg(test)]
#[derive(Default)]
pub struct Sent(pub Vec<String>);

/// One message as it stands there.
#[derive(Clone, Debug, PartialEq)]
pub struct Post {
    pub id: String,
    pub title: String,
    pub body: String,
    pub answers: Vec<Reply>,
    pub leads: View,
    of: Option<notice::About>,
    /// What one for all is about.
    holds: Vec<notice::About>,
}

impl Post {
    fn of(it: &Notice) -> Self {
        Self {
            id: OURS.to_owned() + &it.key(),
            // On one line, as only a Mac has a second one under it.
            title: crate::marks::listed(&[&it.who, &it.place]),
            body: it.body(),
            answers: it.answers.clone(),
            leads: it.leads,
            of: Some(it.of),
            holds: vec![],
        }
    }

    /// It stands there already, word for word.
    fn is(&self, it: &Self) -> bool {
        (&self.id, &self.title, &self.body, &self.answers) == (&it.id, &it.title, &it.body, &it.answers)
    }

    fn many(id: &str, all: &[&Notice]) -> Self {
        let all: Vec<_> = all.iter().map(|it| (*it).clone()).collect();
        let (title, body) = notice::several(&all);
        let holds = all.iter().map(|it| it.of).collect();
        Self { id: id.into(), title, body, answers: vec![], leads: View::Control, of: None, holds }
    }
}

/// What stands there from now on. Only something new brings a message, as each comes over what the person does. What was
/// answered takes its message along, and one for several goes when one of them is answered: whoever does that is looking at
/// them, and the Inbox and the sign still count them. The next new one says all that are there then. `true`: it is new.
fn posts(all: &[(Notice, bool)], had: &[Post]) -> Vec<Post> {
    let (needs, know): (Vec<_>, Vec<_>) = all.iter().partition(|it| !it.0.answers.is_empty());
    let one = |id: &str, all: Vec<&(Notice, bool)>, most| -> Vec<Post> {
        let stands = |it: &Notice| had.iter().any(|post| post.of == Some(it.of));
        if all.iter().any(|it| it.1) {
            if all.len() <= most && all.iter().all(|it| it.1 || stands(&it.0)) {
                return all.iter().map(|it| Post::of(&it.0)).collect();
            }
            return vec![Post::many(id, &all.iter().map(|it| &it.0).collect::<Vec<_>>())];
        }
        let whole = |post: &&Post| post.holds.iter().all(|of| all.iter().any(|it| it.0.of == *of));
        let many = had.iter().find(|it| it.id == id).filter(whole);
        // The words of a question can come after it, and then its message says them.
        many.cloned().into_iter().chain(all.iter().filter(|it| stands(&it.0)).map(|it| Post::of(&it.0))).collect()
    };
    let mut all = one(MANY, needs, EACH);
    all.extend(one(KNOW, know, 1));
    all
}

/// The questions whose words are not here yet. One new thing is one message, so it waits for them a little.
fn wordless(nova: &Nova) -> Vec<(Need, bool)> {
    let told = nova.see::<Told>();
    let asks = |it: &&Need| matches!(it, Need::Asks(id) if nova.desk.questions(*id).is_empty() && nova.desk.yes_at(*id).is_none());
    let all = nova.desk.needs().iter().filter(asks).filter(|it| !nova.desk.is_answered(**it));
    let all = all.map(|need| {
        // What they know of already is not held back, or it would be new afterwards.
        let knows = told.known.iter().any(|it| it.0 == notice::About::Need(*need)).then_some((*need, true));
        let had = knows.or_else(|| told.wordless.iter().find(|it| it.0 == *need).copied());
        had.unwrap_or_else(|| {
            let (post, need) = (nova.post(), *need);
            // A window that nobody sees draws nothing, and this wakes it.
            std::thread::spawn(move || {
                std::thread::sleep(WORDS);
                post.send(move |n| {
                    n.my::<Told>().wordless.iter_mut().filter(|it| it.0 == need).for_each(|it| it.1 = true)
                });
            });
            (need, false)
        })
    });
    all.collect()
}

/// How long nobody touched this computer.
pub fn idle() -> nova_model::Ms {
    if cfg!(any(test, feature = "harness")) { 0 } else { nova_windows::idle() }
}

/// What another large window told the person this one knows from now on.
fn adopts(nova: &mut Nova) {
    if let Some(mut told) = over::told_by_another(nova) {
        // The time of these runs out in that window. Here they get theirs.
        told.wordless.retain(|it| it.1);
        // Of a letter that two computers have the other one may stand for it here.
        for it in told.known.iter_mut().chain(&mut told.said) {
            if let notice::About::Talk(id) = &mut it.0 {
                *id = nova.desk.stands_for(*id);
            }
        }
        *nova.my::<Told>() = told;
        over::told(nova);
    }
}

/// Before each picture, and in a window that nobody sees whenever its engine says something.
pub fn turn(nova: &mut Nova) {
    // Of the windows of this program only one calls: the large one that was in front last, or the small one alone.
    if !nova.small && !over::calls(nova) {
        return;
    }
    adopts(nova);
    if !nova.desk.needs().is_empty() {
        leave::asks(nova);
    }
    // Where the person looks at Nova it calls nobody, and says so to the others.
    let here = nova.desk.focused() || nova.small && !over::alone();
    if nova.desk.came_unasked() {
        let idle = idle();
        if let Some(asked) = nova.act(|d| d.asks_who_tells(idle, here)) {
            let post = nova.post();
            // A window that nobody sees draws nothing, and this wakes it.
            std::thread::spawn(move || {
                std::thread::sleep(WHERE);
                post.send(move |n| n.act(|d| d.nobody_told(asked)));
            });
        }
    }
    let told = nova.see::<Told>();
    let front = (nova.desk.focused().then(|| nova.desk.front()), nova.desk.counts_at_icon());
    let wordless = if here { vec![] } else { wordless(nova) };
    let calls = !here && nova.desk.calls();
    // Each calls on one computer: on that where the person is, and nowhere while they are in Nova. Until that is known it is
    // not there.
    let who = |nova: &Nova, it: &What| if calls { nova.desk.tells_here(*it) } else { Some(true) };
    let knows = |nova: &Nova, it: &What| nova.see::<Told>().known.iter().any(|one| Desk::is_same(*one, *it));
    // What has its answer on the way is no message, and when its computer refuses that answer it is new again.
    let is_now = |it: &What| {
        let waits = |need| nova.desk.is_answered(need) || wordless.contains(&(need, false));
        !matches!(it.0, notice::About::Need(need) if waits(need)) && (knows(nova, it) || who(nova, it).is_some())
    };
    let known: Vec<_> = nova.desk.tells().into_iter().filter(is_now).collect();
    if told.wordless != wordless {
        nova.quiet::<Told>().wordless = wordless;
    }
    let told = nova.see::<Told>();
    let unsaid = told.late && told.posts.iter().all(|it| it.id != LATE);
    // The words of a question can come after it, so what was said is looked at again.
    let says = !here && !told.said.is_empty();
    if told.known == known && told.front == front && !unsaid && !says && !(here && !told.posts.is_empty()) {
        return;
    }
    let is_in = |all: &[What], it: What| all.iter().any(|one| Desk::is_same(*one, it));
    let new = |it: &What| !is_in(&told.known, *it);
    let inbox = front.0 == Some(View::Control);
    let needs = nova.desk.needs();
    let seen: Vec<_> = needs
        .iter()
        .copied()
        .filter(|it| {
            inbox || told.seen.contains(it) || nova.desk.was_there(*it) || {
                let of = nova.desk.session_of(*it).map(|it| View::Thing(it.id));
                front.0.is_some() && of.is_some_and(|of| nova.desk.tab().is_some_and(|tab| tab.views().contains(&of)))
            }
        })
        .collect();
    let looks = inbox && needs.iter().any(|it| !nova.desk.was_there(*it));
    let comes = |it: &What| nova.desk.comes_over(it.0) && who(nova, it) != Some(false);
    let said: Vec<_> =
        known.iter().copied().filter(|it| calls && (is_in(&told.said, *it) || new(it) && comes(it))).collect();
    let mut notices: Vec<_> = said.iter().filter_map(|it| Some((nova.desk.notice(it.0)?, new(it)))).collect();
    notices.sort_by_key(|it| it.0.tells);
    // Only what needs the person makes a sound, and only when it comes.
    let sounds = notices.iter().any(|(it, new)| *new && !it.answers.is_empty());
    let mut posts = posts(&notices, &told.posts);
    let late = told.late && !here;
    if late {
        let (title, body) = ("Nova".into(), words::ANSWERED.into());
        posts.push(Post {
            id: LATE.into(),
            title,
            body,
            answers: vec![],
            leads: View::Control,
            of: None,
            holds: vec![],
        });
    }
    let (was, had) = (told.many, told.posts.clone());
    let many = if front.1 { needs.len() - seen.len() } else { 0 };
    if many != was {
        let sign = (many > 0).then(|| many.to_string());
        nova.system(move |host| host.set_badge(sign.as_deref()));
    }
    // A walk over a hidden window must not call the person who sits here.
    if cfg!(not(feature = "harness")) || pages::asks("calls") {
        let gone = had.iter().filter(|it| posts.iter().all(|now| now.id != it.id)).map(|it| it.id.clone());
        let gone: Vec<_> = gone.collect();
        let come = posts.iter().filter(|it| leave::may(nova) && !had.iter().any(|was| was.is(it)));
        let come: Vec<_> = come.cloned().collect();
        #[cfg(test)]
        nova.my::<Sent>().0.extend(come.iter().map(|it| it.title.clone()));
        let mut sound = sounds;
        if !gone.is_empty() || !come.is_empty() {
            nova.system(move |host| {
                gone.iter().for_each(|it| host.remove_notification(it));
                if sound {
                    host.request_attention(false);
                }
                for it in come {
                    // Several that come at once make one sound. Whoever switched the messages of Nova off in the system
                    // still has the sign.
                    let loud = !it.answers.is_empty() || it.id == MANY;
                    let silent = !(loud && std::mem::take(&mut sound));
                    _ = host.notify(&notification(&it, silent));
                }
            });
        }
    }
    if looks {
        nova.act(nova_desk::Desk::looks_in);
    }
    let wordless = nova.see::<Told>().wordless.clone();
    *nova.my::<Told>() = Told { known, seen, front, said, posts, late, many, wordless };
    over::told(nova);
}

fn notification(it: &Post, silent: bool) -> Notification {
    // Its number is enough: the question is in the name of the message. So a Mac learns each row of buttons only once.
    let action = |(n, it): (usize, &Reply)| NotificationAction {
        id: n.to_string(),
        label: it.words.clone(),
        // Nobody answers for the person at a screen that is locked.
        unlock: true,
    };
    let actions = it.answers.iter().enumerate().map(action).collect();
    let (id, title, body) = (it.id.clone(), it.title.clone(), it.body.clone());
    Notification { id, title, body, actions, silent, ..Notification::default() }
}

/// What a press on a message comes to.
#[derive(Debug, PartialEq)]
pub enum Pressed {
    /// It was one of the buttons, and that is all.
    Answered,
    /// The large window shows it, and does this there.
    Leads(View, Option<notice::About>, Option<Reply>),
    /// Nothing waits for that any longer, and the person is told so.
    Late,
}

/// Nothing: it is no message of ours. An answer goes by the name of its message, so an old one answers nothing else.
pub fn pressed(nova: &mut Nova, id: &str, action: Option<&str>) -> Option<Pressed> {
    if !id.starts_with(OURS) {
        return None;
    }
    // The system says it to any of the windows.
    adopts(nova);
    let it = presses(nova, id, action);
    over::told(nova);
    Some(it)
}

fn presses(nova: &mut Nova, id: &str, action: Option<&str>) -> Pressed {
    // As it is now, and not as it was when it was said: nobody waits for the next picture to see that it is over.
    let post = nova.see::<Told>().posts.iter().find(|it| it.id == id).and_then(|it| match it.of {
        Some(of) => nova.desk.notice(of).map(|it| Post::of(&it)).filter(|it| it.id == id),
        None => Some(it.clone()),
    });
    let Some(post) = post else {
        if nova.desk.focused() {
            nova.tell(words::ANSWERED);
        } else {
            nova.my::<Told>().late = true;
        }
        return Pressed::Late;
    };
    let reply = action.and_then(|it| post.answers.get(it.parse::<usize>().ok()?)).cloned();
    match (reply, post.of) {
        (Some(it), Some(of)) if nova.desk.is_given_there(&it) => {
            inbox::replies(nova, of, post.leads, &it);
            if it.does == notice::Act::Goes {
                nova.my::<Told>().said.retain(|one| one.0 != of);
            }
            Pressed::Answered
        }
        (reply, of) => Pressed::Leads(post.leads, of, reply),
    }
}

/// In the large window.
pub fn leads(nova: &mut Nova, to: View, of: Option<notice::About>, reply: Option<&Reply>) {
    match (of, reply) {
        (Some(of), Some(it)) => inbox::replies(nova, of, to, it),
        (Some(of), None) => inbox::opens(nova, of, to),
        _ => nova.act_then_type(|d| d.visit(to)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Screen;

    /// The messages by their names, and the number at the sign.
    fn told(s: &Screen) -> (Vec<String>, usize) {
        let it = s.window.nova.see::<Told>();
        (it.posts.iter().map(|it| it.title.clone()).collect(), it.many)
    }

    #[test]
    fn what_asks_while_one_is_away_is_told_and_what_one_saw_is_not() {
        let mut s = Screen::new();
        let asks = |s: &mut Screen, words: &str, many: usize| {
            s.press("#new-tab");
            s.say(words);
            s.until("it asks", |s| s.window.nova.desk.needs().len() == many);
            s.run(32.0);
        };
        let none = Vec::<String>::new;
        asks(&mut s, "choose Red, Green\nwait", 1);
        assert_eq!(told(&s), (none(), 0), "they saw it themselves");
        s.window.nova.act(|d| d.focus(false));
        s.run(32.0);
        assert_eq!(told(&s), (none(), 0), "and know of it");
        asks(&mut s, "choose Left, Right\nwait", 2);
        let first = s.window.nova.see::<Told>().posts[0].clone();
        assert!(first.title.contains("Left") && !first.body.contains("Red"), "{first:?}");
        // A press on it leads to that session.
        let asked = s.window.nova.here().unwrap();
        assert_eq!(
            pressed(&mut s.window.nova, &first.id, None),
            Some(Pressed::Leads(View::Thing(asked), first.of, None))
        );
        // Each of up to three has its own. Its buttons answer that question, and none that came after it.
        asks(&mut s, "choose Up, Down\nwait", 3);
        assert_eq!(told(&s).0.len(), 2);
        assert_eq!(first.answers[0].words, "Left");
        assert_eq!(pressed(&mut s.window.nova, &first.id, Some("0")), Some(Pressed::Answered));
        s.until("it is answered", |s| s.window.nova.desk.needs().len() == 2);
        s.run(64.0);
        assert_eq!(told(&s).0.len(), 1, "its message goes with it: {:?}", told(&s));
        // From an old message nothing is answered, and that is said once.
        assert_eq!(pressed(&mut s.window.nova, &first.id, Some("0")), Some(Pressed::Late));
        s.run(64.0);
        assert_eq!(s.window.nova.see::<Told>().posts.last().unwrap().body, words::ANSWERED);
        assert_eq!(s.window.nova.desk.needs().len(), 2);
        assert_eq!(pressed(&mut s.window.nova, "of-another-program", None), None);
        asks(&mut s, "choose North, South\nwait", 3);
        // Back at the window the message goes, and the number is of those that were not looked at.
        s.window.nova.act(|d| d.focus(true));
        s.run(32.0);
        assert_eq!(told(&s), (none(), 1), "the last one is in front");
        s.window.nova.act(nova_desk::Desk::number_or_not);
        s.run(32.0);
        assert_eq!(told(&s).1, 0, "who wants none has none");
        s.window.nova.act(nova_desk::Desk::number_or_not);
        s.run(32.0);
        assert_eq!(told(&s).1, 1);
        // Who wants no message gets none, and the number stays.
        s.window.nova.act(|d| d.call_or_not());
        s.window.nova.act(|d| d.focus(false));
        asks(&mut s, "choose In, Out\nwait", 4);
        assert_eq!(told(&s), (none(), 2));
        s.window.nova.act(|d| d.focus(true));
        // One look into the Inbox, and it is gone. In the window it still says how many wait.
        s.press("#control");
        s.run(32.0);
        assert_eq!((told(&s).1, s.says("#control")), (0, "4".into()));
        s.press("#new-tab");
        s.window.nova.act(|d| d.focus(false));
        s.run(32.0);
        assert_eq!(told(&s).1, 0, "nor does it come back");
        // Nor when Nova starts again.
        let mut s = s.again();
        s.until("they are there again", |s| s.window.nova.desk.needs().len() == 4);
        s.run(64.0);
        assert_eq!(told(&s).1, 0);
    }

    #[test]
    fn four_that_need_one_are_one_message_and_several_that_are_done_another() {
        let mut s = Screen::new();
        s.window.nova.act(Desk::call_for_all_or_not);
        s.window.nova.act(|d| d.focus(false));
        for (n, words) in ["choose A, B", "choose C, D", "choose E, F", "choose G, H"].into_iter().enumerate() {
            s.press("#new-tab");
            s.say(&format!("{words}\nwait"));
            s.until("it asks", |s| s.window.nova.desk.needs().len() == n + 1);
            s.run(32.0);
        }
        assert_eq!(told(&s).0, ["4 need you"]);
        let post = &s.window.nova.see::<Told>().posts[0];
        assert!(post.answers.is_empty() && post.leads == View::Control);
        for words in ["say One", "say Two"] {
            s.press("#new-tab");
            s.say(words);
            s.press("#new-tab");
        }
        s.until("both are done", |s| told(s).0.len() == 2);
        s.until("in one message", |s| told(s).0[1] == "2 are done");
        assert!(notification(&s.window.nova.see::<Told>().posts[1], true).silent);
    }

    fn sent(s: &mut Screen) -> Vec<String> {
        s.run(400.0);
        std::mem::take(&mut s.window.nova.my::<Sent>().0)
    }

    /// Each message of a system comes over what the person does, so only something new brings one.
    #[test]
    fn what_is_answered_elsewhere_takes_its_message_along_and_brings_none() {
        let mut s = Screen::new();
        s.window.nova.act(|d| d.focus(false));
        let asks = |s: &mut Screen, words: &str| {
            let many = s.window.nova.desk.needs().len() + 1;
            s.press("#new-tab");
            s.run(400.0);
            s.say(&format!("{words}\nwait"));
            s.until("it asks", |s| s.window.nova.desk.needs().len() == many);
        };
        // As from the phone.
        let answers = |s: &mut Screen| {
            let many = s.window.nova.desk.needs().len() - 1;
            let of = notice::About::Need(s.window.nova.desk.needs()[0]);
            let it = s.window.nova.desk.notice(of).unwrap();
            inbox::replies(&mut s.window.nova, of, it.leads, &it.answers[0]);
            s.until("it is answered", |s| s.window.nova.desk.needs().len() == many);
        };
        for words in ["choose A, B", "choose C, D", "choose E, F"] {
            asks(&mut s, words);
            assert_eq!(sent(&mut s).len(), 1, "one for each: {words}");
        }
        answers(&mut s);
        assert_eq!((sent(&mut s), told(&s).0.len()), (vec![], 2), "the others stay as they are");
        asks(&mut s, "choose G, H");
        assert_eq!((sent(&mut s).len(), told(&s).0.len()), (1, 3));
        asks(&mut s, "choose I, J");
        assert_eq!((sent(&mut s), told(&s).0), (vec!["4 need you".into()], vec!["4 need you".to_owned()]));
        for left in [3, 2, 1] {
            answers(&mut s);
            assert_eq!((sent(&mut s), told(&s).0), (vec![], vec![]), "{left} are left");
        }
        asks(&mut s, "choose K, L");
        assert_eq!((sent(&mut s), told(&s).0), (vec!["2 need you".into()], vec!["2 need you".to_owned()]));
        // Its project stands on its card, and so it does here.
        let of = notice::About::Need(s.window.nova.desk.needs()[0]);
        let it = Notice { who: "Fix the login".into(), place: "Shop".into(), ..s.window.nova.desk.notice(of).unwrap() };
        assert_eq!(Post::of(&it).title, "Fix the login, Shop");
        assert_eq!(Post::of(&Notice { place: String::new(), ..it }).title, "Fix the login");
    }

    /// The person has another computer, and both windows know of the letter. Only that calls where they are.
    #[test]
    fn a_letter_calls_on_the_computer_that_the_person_is_at() {
        use nova_model::brain::{GotBrain, Talk};
        use nova_model::{Down, Got, Host, HostId, PROTOCOL, StartId, ThingId};
        for at_that_one in [false, true] {
            let mut s = Screen::new();
            s.until("its computer", |s| s.window.nova.desk.host_on(nova_desk::HERE).is_some());
            let here = s.window.nova.desk.host_on(nova_desk::HERE).unwrap();
            // The smallest of all, so it is the one that is asked.
            let on = HostId(uuid::Uuid::from_u128(1));
            let host = Host {
                id: on,
                name: "Studio".into(),
                system: "windows".into(),
                laptop: false,
                made: None,
                version: "1".into(),
            };
            s.window.nova.act(|d| {
                d.focus(false);
                d.call_for_all_or_not();
                d.link("other");
                let start = StartId::new();
                d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start, nova: ThingId::new() });
                d.hear("other", Down::Rows { rev: 1, rows: vec![], anew: true });
            });
            s.run(300.0);
            assert_eq!(sent(&mut s), [""; 0]);
            let at = s.window.nova.desk.now();
            let letter = Talk {
                id: 1,
                title: "Keyboard shortcuts".into(),
                who: "Iris".into(),
                at,
                waits: true,
                ..Talk::default()
            };
            s.window.nova.act(|d| d.hear("other", Down::Waits(vec![letter])));
            assert_eq!((sent(&mut s), s.window.nova.desk.waiting().count()), (vec![], 1), "nobody has said yet where");
            let got = Got::Inbox(GotBrain::Tells(if at_that_one { on } else { here }));
            s.window.nova.act(|d| (1..500).for_each(|id| d.hear("other", Down::Got { id, got: Ok(got.clone()) })));
            assert_eq!(sent(&mut s).len(), usize::from(!at_that_one));
            s.run(1_000.0);
            assert_eq!(sent(&mut s).len(), 0, "and never again");
        }
    }

    /// Another session goes on with this as soon as `lets` lets it, and one is in a talk of one's own by then.
    fn beside(s: &mut Screen, words: &str) -> nova_model::ThingId {
        s.press("#new-tab");
        s.say(&format!("hold\n{words}"));
        let there = s.window.nova.here().unwrap();
        s.press("#new-tab");
        s.say("say Here");
        s.until("one is in a talk", |s| s.says(".answer").contains("Here"));
        let here = s.window.nova.here().unwrap();
        s.until("it rests", |s| s.window.nova.desk.thing(here).is_some_and(|it| it.mark == nova_model::Mark::Seen));
        there
    }

    fn lets(s: &Screen) {
        std::fs::write(s.folder().join("go"), "").unwrap();
    }

    #[test]
    fn a_message_of_the_system_says_the_same_of_each_kind_as_every_other_place() {
        use nova_desk::notice::Tells;
        let kinds = [
            ("ask rm -r old", Tells::Asks, "May I run this?", "Allow, Do not allow, Later"),
            ("choose No refund, As a voucher", Tells::Question, "", "No refund, As a voucher, Later"),
            ("fail The disk is full.", Tells::Failed, "", ""),
            ("say The prices are rounded.", Tells::Done, "Done", ""),
        ];
        for (script, tells, what, answers) in kinds {
            let mut s = Screen::new();
            s.asks_first();
            s.window.nova.act(Desk::call_for_all_or_not);
            beside(&mut s, script);
            s.window.nova.act(|d| d.focus(false));
            s.run(32.0);
            lets(&s);
            // Its words can come after it, and the message then says them.
            let words = |it: &[Reply]| it.iter().map(|it| it.words.clone()).collect::<Vec<_>>().join(", ");
            s.until("its message, whole", |s| {
                let post = s.window.nova.see::<Told>().posts.first();
                post.is_some_and(|it| answers.is_empty() || words(&it.answers) == answers)
            });
            let it = s.window.nova.desk.tells().into_iter().find_map(|it| s.window.nova.desk.notice(it.0)).unwrap();
            assert_eq!(it.tells, tells, "{script}: {it:?}");
            assert!(what.is_empty() || it.what == what, "{it:?}");
            let post = s.window.nova.see::<Told>().posts[0].clone();
            assert_eq!((&post.title, &post.body), (&it.who, &it.body()));
            assert_eq!(words(&post.answers), words(&it.answers));
            assert!(it.answers.is_empty() || it.answers.last().unwrap().words == "Later", "{:?}", it.answers);
        }
    }

    /// While Nova is in front nothing lies down over what one does there. The session has its sign in the list, and where
    /// the list is shut its button has it. What needs the person is counted at the Inbox.
    #[test]
    fn in_nova_nothing_comes_over_the_work_and_the_sign_is_there() {
        use nova_desk::Sign;
        let kinds = [("choose A, B\nwait", "needs", 1), ("say The prices are rounded.", "done", 0)];
        for (words, sign, many) in kinds {
            for (wide, slim) in [(1440.0, false), (1440.0, true), (480.0, false)] {
                let mut s = Screen::new();
                s.window.nova.act(Desk::call_for_all_or_not);
                let there = beside(&mut s, words);
                s.window.nova.act(|d| d.make_slim(slim));
                s.window.ui.set_viewport(wide, 900.0, 1.0);
                s.run(600.0);
                assert_eq!(s.all("#fold .mark").len(), 0, "nothing came yet");
                lets(&s);
                s.until("it came", |s| s.window.nova.desk.tells().len() == 1);
                s.run(1_000.0);
                let at = format!("{words}, {wide}, slim: {slim}");
                assert_eq!((s.all(".call").len(), sent(&mut s)), (0, vec![]), "{at}: nothing lies over the work");
                assert_eq!(s.window.nova.desk.needs().len(), many);
                assert_eq!(s.all("#control .many").len(), many, "{at}: the number at the Inbox");
                if wide > 480.0 {
                    let line =
                        ["side", "in"].iter().find_map(|it| s.window.ui.get_element_by_id(&format!("{it}-{there}")));
                    let line = s.window.ui.closest(line.unwrap(), ".session").unwrap();
                    let light = crate::marks::looks(if many > 0 { Sign::NeedsYou } else { Sign::New }).0;
                    assert!(s.window.ui.has_class(line, light), "{at}: its sign in the list");
                } else {
                    assert_eq!(s.all(&format!("#fold .{sign}")).len(), 1, "{at}: its sign at the button");
                }
                if wide < 1440.0 {
                    let heard =
                        s.window.ui.attr(s.one("#fold"), "aria-label").and_then(|it| Some(it.text()?.to_string()));
                    let says = if many > 0 { "Sessions, Needs you" } else { "Sessions, Done, new" };
                    assert_eq!(heard.as_deref(), Some(says));
                    for (ground, name) in [("night", "night"), ("black", "black")] {
                        s.window.nova.act(|d| _ = d.set("frame", ground));
                        s.still_at(&format!("48-{sign}-{name}-480"), 480.0, 900.0);
                    }
                    s.window.ui.set_viewport(wide, 900.0, 1.0);
                    // One looks there, and it is gone.
                    s.window.nova.act(|d| d.go(View::Thing(there)));
                    s.run(400.0);
                    assert_eq!(s.all("#fold .done").len(), 0);
                }
            }
        }
    }

    /// The person has two computers and is at one of them. Whatever came, only that one says it, and when they are in Nova
    /// there it says nothing either. The other one has it in its list, as always.
    #[test]
    fn each_kind_calls_only_on_the_computer_that_the_person_is_at() {
        use nova_model::brain::GotBrain;
        use nova_model::{Down, Got, Host, HostId, PROTOCOL, StartId, ThingId};
        let kinds = ["ask rm -r old", "choose A, B\nwait", "fail The disk is full.", "say The prices are rounded."];
        for (words, at_that_one) in kinds.into_iter().flat_map(|it| [(it, false), (it, true)]) {
            let mut s = Screen::new();
            s.until("its computer", |s| s.window.nova.desk.host_on(nova_desk::HERE).is_some());
            let here = s.window.nova.desk.host_on(nova_desk::HERE).unwrap();
            // The smallest of all, so it is the one that is asked.
            let on = HostId(uuid::Uuid::from_u128(1));
            let (name, system, version) = ("Studio".into(), "windows".into(), "1".into());
            let host = Host { id: on, name, system, laptop: false, made: None, version };
            s.window.nova.act(|d| {
                d.focus(false);
                d.call_for_all_or_not();
                d.link("other");
                let start = StartId::new();
                d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start, nova: ThingId::new() });
                d.hear("other", Down::Rows { rev: 1, rows: vec![], anew: true });
            });
            s.run(300.0);
            s.press("#new-tab");
            s.say(words);
            s.press("#new-tab");
            s.until("it came", |s| !s.window.nova.desk.tells().is_empty());
            assert_eq!(sent(&mut s), [""; 0], "{words}: nobody has said yet where the person is");
            let got = Got::Inbox(GotBrain::Tells(if at_that_one { on } else { here }));
            s.window.nova.act(|d| (1..500).for_each(|id| d.hear("other", Down::Got { id, got: Ok(got.clone()) })));
            let said = sent(&mut s);
            assert_eq!(said.len(), usize::from(!at_that_one), "{words}, there: {at_that_one}, {said:?}");
            assert_eq!(s.window.nova.desk.tells().len(), 1, "{words}: it stands in the list as always");
            s.run(1_000.0);
            assert_eq!(sent(&mut s), [""; 0], "{words}: and never again");
        }
    }

    /// The other computer is asleep and nobody has noticed yet, so it never answers. The one they left calls all the same.
    #[test]
    fn what_no_computer_answers_is_said_after_five_seconds_unless_nova_is_in_front() {
        use nova_desk::Out;
        use nova_model::brain::AskBrain;
        use nova_model::{
            Down, Get, Host, HostId, Kind, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Up, WorkspaceId,
        };
        for front in [true, false] {
            let mut s = Screen::new();
            s.until("its computer", |s| s.window.nova.desk.host_on(nova_desk::HERE).is_some());
            let (name, system, version) = ("Studio".into(), "windows".into(), "1".into());
            let id = HostId(uuid::Uuid::from_u128(1));
            let host = Host { id, name, system, laptop: false, made: None, version };
            s.window.nova.act(|d| {
                d.focus(front);
                d.link("other");
                let start = StartId::new();
                d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start, nova: ThingId::new() });
                d.hear("other", Down::Rows { rev: 1, rows: vec![], anew: true });
            });
            s.press("#new-tab");
            s.say("choose A, B\nwait");
            s.press("#new-tab");
            s.until("it came", |s| !s.window.nova.desk.tells().is_empty());
            assert!(s.window.nova.my::<Sent>().0.is_empty());
            s.live(6_000.0, |_, _| ());
            assert_eq!(s.window.nova.my::<Sent>().0.len(), usize::from(!front), "in front: {front}");
            // And what this one says of itself when it asks.
            let (id, space, now) = (ThingId::new(), WorkspaceId::new(), s.window.nova.desk.now());
            let it = Thing::new(id, space, Kind::Thread { pick: None }, "The till".into(), now);
            let rows = vec![Row::Thing(Thing { mark: Mark::Asks, ..it })];
            s.window.nova.desk.hear("other", Down::Rows { rev: 2, rows, anew: false });
            // The list is made anew with that.
            s.window.nova.desk.take();
            super::turn(&mut s.window.nova);
            let asked = |out: Out| match out {
                Out::Say { up: Up::Get { get: Get::Inbox(AskBrain::Tells { front, .. }), .. }, .. } => Some(front),
                _ => None,
            };
            let asked: Vec<_> = s.window.nova.desk.take().into_iter().filter_map(asked).collect();
            assert_eq!(asked, [front]);
        }
    }

    /// One is away, and a session that was done has the mark of a question whose words are not here.
    fn marked(s: &mut Screen) -> nova_model::ThingId {
        s.say("say Here");
        let here = s.window.nova.here().unwrap();
        s.until("it rests", |s| s.window.nova.desk.thing(here).is_some_and(|it| it.mark == nova_model::Mark::Seen));
        s.window.nova.act(|d| d.focus(false));
        let mut it = s.window.nova.desk.thing(here).unwrap().clone();
        // What its engine still has to say of it is older.
        (it.mark, it.rev) = (nova_model::Mark::Asks, it.rev + 1_000);
        let rows = nova_model::Down::Rows { rev: 0, rows: vec![nova_model::Row::Thing(it)], anew: false };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, rows));
        here
    }

    /// The mark of a session can come before the words of its question.
    #[test]
    fn a_question_is_one_message_with_its_words_and_an_answer_that_is_refused_brings_it_again() {
        use nova_model::{Ask, AskId, AskKind, AskState, Body, Choice, Down, Item, ItemId, Wants};
        let mut s = Screen::new();
        let here = marked(&mut s);
        let told = |s: &mut Screen, ms: f64| {
            s.live(ms, |_, _| ());
            std::mem::take(&mut s.window.nova.my::<Sent>().0).len()
        };
        assert_eq!(told(&mut s, 300.0), 0, "its words are not here yet");
        let id = AskId(uuid::Uuid::from_u128(7));
        let one = |it: &str| Choice { label: it.into(), note: String::new() };
        let kind = AskKind::Choice { options: vec![one("Red"), one("Green")], many: false, free: true };
        let (text, why, state) = ("Which one?".into(), String::new(), AskState::Open);
        let ask = Ask {
            id,
            kind,
            text,
            why,
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: Wants::Word,
            state,
        };
        let at = s.window.nova.desk.now();
        let item =
            Item { id: ItemId(id.0), thing: here, n: 900, rev: 900, at, run: None, stands: None, body: Body::Ask(ask) };
        let items = Down::Items { thing: here, rev: 900, items: vec![item], older: None, anew: false };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, items));
        assert_eq!(told(&mut s, 2_300.0), 1);
        let post = s.window.nova.see::<Told>().posts[0].clone();
        assert_eq!((&*post.body, &*post.answers[0].words), ("Which one?", "Red"));
        // The engine knows nothing of this question, so it refuses the answer.
        assert_eq!(pressed(&mut s.window.nova, &post.id, Some("0")), Some(Pressed::Answered));
        assert_eq!(told(&mut s, 1_000.0), 1, "nobody answered it, whatever they believe");
        let again = s.window.nova.see::<Told>().posts[0].clone();
        // The question stands in its own line as always, and why it is there again under it.
        assert_eq!(again.body, format!("Which one?\n{}", nova_desk::words::CHOOSE_AGAIN));
        assert_eq!(again.answers[0].words, "Red");
    }

    #[test]
    fn a_question_whose_words_never_come_is_one_message_after_two_seconds() {
        let mut s = Screen::new();
        marked(&mut s);
        s.live(1_500.0, |_, _| ());
        assert_eq!(s.window.nova.my::<Sent>().0.len(), 0);
        s.live(1_500.0, |_, _| ());
        assert_eq!(s.window.nova.my::<Sent>().0.len(), 1);
        assert_eq!(s.window.nova.see::<Told>().posts[0].answers[0].words, words::OPEN);
    }

    /// A Mac asks once. From behind another program nobody would know why.
    #[test]
    fn the_system_asks_the_person_only_while_they_are_in_nova_and_its_no_stands_under_the_switch() {
        use leave::Leave;
        use nova_windows::Messages;
        let mut s = Screen::new();
        let did = |s: &Screen| s.window.nova.see::<Leave>().did;
        let now = |s: &mut Screen, it: Messages| {
            s.window.nova.my::<Leave>().pretend = it;
            leave::looks(&mut s.window.nova);
            s.run(64.0);
        };
        // Its line is lower than the window is high.
        let settings = |s: &mut Screen| {
            s.sheet("notifications");
            s.until("the settings", |s| s.all(".settings-line #calls").len() == 1);
            let line = s.one(".settings-line #calls");
            s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Center);
            s.run(600.0);
        };
        now(&mut s, Messages::NotAsked);
        assert_eq!(did(&s).0, 0, "nothing needs them yet");
        s.window.nova.act(|d| d.focus(false));
        s.say("choose A, B\nwait");
        s.until("it asks", |s| s.window.nova.desk.needs().len() == 1);
        assert_eq!((sent(&mut s).len(), did(&s).0), (0, 0), "they are in another program");
        s.window.nova.act(|d| d.focus(true));
        s.run(64.0);
        assert_eq!(did(&s).0, 1);
        s.run(400.0);
        assert_eq!(did(&s).0, 1, "once");
        // They said no.
        now(&mut s, Messages::Off);
        settings(&mut s);
        s.until("its line", |s| s.all("#calls-allow").len() == 1);
        if std::env::var_os("NOVA_PICTURES").is_some() {
            for (frame, name) in [("night", "night"), ("ultra", "ultra")] {
                s.window.nova.act(|d| _ = d.set("frame", frame));
                s.run(600.0);
                s.shot(&format!("messages-off-{name}"));
            }
        }
        s.press("#calls-allow");
        assert_eq!(did(&s), (1, 1));
        s.press(".settings-line #calls");
        s.run(64.0);
        assert!(s.all("#calls-allow").is_empty(), "who wants no messages misses nothing");
        s.press(".settings-line #calls");
        s.until("its line again", |s| s.all("#calls-allow").len() == 1);
        now(&mut s, Messages::Yes);
        assert!(s.all("#calls-allow").is_empty());
        s.window.nova.act(|d| d.focus(false));
        s.press("#new-tab");
        s.run(400.0);
        s.say("choose C, D\nwait");
        s.until("it asks", |s| s.window.nova.desk.needs().len() == 2);
        assert_eq!(sent(&mut s).len(), 1);
        // Whoever turns the switch on is asked then, also when nothing needs them.
        let mut s = Screen::new();
        settings(&mut s);
        s.press(".settings-line #calls");
        now(&mut s, Messages::NotAsked);
        s.run(64.0);
        assert_eq!(did(&s).0, 0);
        s.press(".settings-line #calls");
        assert_eq!(did(&s).0, 1);
    }
}
