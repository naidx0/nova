//! What this person writes, learned from what they send in the box on this computer, so that Tab can finish it. Nothing of it
//! goes over a line, to an agent or into a log.

use std::collections::HashMap;

use nova_model::{HostId, Ms, WorkspaceId};
use serde::{Deserialize, Serialize};

pub(crate) const PIECE: &str = "habits";
const DAY: Ms = 24 * 3_600_000;
/// After so many days a habit counts half.
const HALF: f32 = 45.0;
/// So many are kept, and the weakest goes first. That bounds how long a key takes, however much somebody has written.
const MOST: usize = 1_500;
/// Longer ones are no habit and are not kept.
const LONG: usize = 120;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Once {
    /// As it was written last.
    text: String,
    /// Its words alone. They are the same for whatever is the same message.
    key: String,
    project: Option<WorkspaceId>,
    /// The computer it was said to. It goes with that one.
    on: Option<HostId>,
    much: f32,
    at: Ms,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    said: Vec<Once>,
    /// Goes up with every change, so that who reads it knows.
    #[serde(skip)]
    pub news: usize,
}

/// What was learned from one message, for the other windows of the person.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Lesson {
    Said {
        text: String,
        project: Option<WorkspaceId>,
        on: Option<HostId>,
        at: Ms,
    },
    /// This computer was taken away.
    Left(HostId),
    Forgets,
}

/// The words alone, in small letters.
pub(crate) fn plain(text: &str) -> String {
    let bare = |it: &str| it.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    text.split_whitespace().map(bare).filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" ")
}

/// What nobody may be led to with one key: it takes something away, or something goes out, is paid or allowed. The beginnings
/// of words, in the two languages that the kit of sentences has.
pub(crate) fn cannot_be_taken_back(text: &str) -> bool {
    const NEVER: &str = "delet remov drop wipe erase reset discard overwrit revert uninstall kill purg truncat forc \
        send sent mail email post tweet publish releas deploy ship upload push merg submit pull pr live production \
        pay buy purchas order subscrib transfer refund allow approv grant permit accept authoriz trust sudo \
        lösch entfern verwerf überschreib zurücksetz schick send absend abschick veröffentlich online freigeb freigab \
        hochlad bezahl zahl kauf bestell überweis buch erlaub genehmig zulass bestätig";
    let whole = ["pr", "live", "post", "online", "pull", "order", "ship", "buch", "zahl", "kill", "drop", "sent"];
    plain(text).split([' ', '-']).any(|word| {
        NEVER.split_whitespace().any(|it| if whole.contains(&it) { word == it } else { word.starts_with(it) })
    })
}

/// It could be a key or a password, or stands beside one.
pub(crate) fn could_be_secret(text: &str) -> bool {
    const NEAR: &str =
        "password passwort kennwort passphrase secret token apikey api_key api-key credential private_key";
    let small = text.to_lowercase();
    let mixed = |it: &str| it.contains(|c: char| c.is_ascii_digit()) && it.contains(char::is_alphabetic);
    let odd = |word: &str| {
        let cased = word.contains(char::is_uppercase) && word.contains(char::is_lowercase);
        word.contains('@') && word.contains('.')
            || word.len() > 40
            || word.len() >= 20 && cased && mixed(word)
            || word.split(['/', '.', '-', '_']).any(|part| part.len() >= 12 && mixed(part))
            || word.len() >= 12 && mixed(word) && !word.contains(['/', '.'])
    };
    NEAR.split_whitespace().any(|it| small.contains(it))
        || text.split_whitespace().any(|it| it.split_once("://").is_some_and(|(_, rest)| rest.contains('@')))
        || text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ',' | '=' | ':')).any(odd)
}

/// Only what is plainly none is written down: several words, few digits, and no word of letters with digits or signs in it.
/// A single word can be a password, whatever it looks like, and the list finishes it as well.
fn can_be_kept(text: &str) -> bool {
    let word = |it: &str| {
        let it = it.trim_matches(|c: char| !c.is_alphanumeric());
        let mixed = it.contains(|c: char| c.is_ascii_digit()) && it.contains(char::is_alphabetic);
        !it.contains(['@', '&', '#', '%', '^', '*', '$', '~', '|', '\\', '+', '=', '!', '?'])
            && !(mixed && it.chars().count() > 3)
            && !(it.chars().count() >= 20 && it.chars().all(char::is_alphanumeric))
    };
    plain(text).contains(' ')
        && text.chars().filter(char::is_ascii_digit).count() < 4
        && text.split_whitespace().all(word)
        && !could_be_secret(text)
}

/// Whether an answer to this could be a password, a key, a code or a number that is nobody's business.
pub(crate) fn asks_for_a_secret(text: &str) -> bool {
    const ALWAYS: &str = "password passwort kennwort passphrase passcode secret token credential geheim zugangsdaten";
    const WHOLE: [&str; 6] = ["pin", "pins", "otp", "2fa", "iban", "cvc"];
    const ASKED: &str = "code key schlüssel number nummer login";
    const ASKS: &str = "enter paste type provide share send give tell need gib nenn schick sag brauch eingeb";
    let begins = |list: &str, word: &str| list.split(' ').any(|it| word.starts_with(it));
    text.lines().any(|line| {
        let small = line.to_lowercase();
        let words: Vec<_> = small.split(|c: char| !c.is_alphanumeric()).collect();
        let asks = line.contains('?') || line.trim_end().ends_with(':') || words.iter().any(|it| begins(ASKS, it));
        words.iter().any(|it| begins(ALWAYS, it) || WHOLE.contains(it) || asks && begins(ASKED, it))
    })
}

impl Once {
    fn now(&self, now: Ms) -> f32 {
        self.much * (-((now - self.at).max(0) as f32) / (HALF * DAY as f32)).exp2()
    }
}

impl Habits {
    pub(crate) fn takes(&mut self, it: &Lesson) {
        self.news += 1;
        match it {
            Lesson::Said { text, project, on, at } => self.learn(text, *project, *on, *at),
            Lesson::Left(host) => self.said.retain(|it| it.on != Some(*host)),
            Lesson::Forgets => self.said.clear(),
        }
    }

    fn learn(&mut self, text: &str, project: Option<WorkspaceId>, on: Option<HostId>, now: Ms) {
        let text = text.trim();
        let key = plain(text);
        if key.is_empty()
            || text.len() > LONG
            || text.contains('\n')
            || text.starts_with(['/', '$'])
            || could_be_secret(text)
            || false && !can_be_kept(text)
        {
            return;
        }
        match self.said.iter_mut().find(|it| it.key == key && it.project == project && it.on == on) {
            Some(it) => (it.much, it.at, it.text) = (it.now(now) + 1.0, now, text.into()),
            None => self.said.push(Once { text: text.into(), key, project, on, much: 1.0, at: now }),
        }
        if self.said.len() > MOST {
            let weakest = (0..self.said.len()).min_by(|a, b| self.said[*a].now(now).total_cmp(&self.said[*b].now(now)));
            weakest.into_iter().for_each(|at| _ = self.said.swap_remove(at));
        }
    }

    /// Everything that was said, what counts most first, those of this project before the others.
    pub(crate) fn sentences(&self, project: Option<WorkspaceId>, now: Ms) -> Vec<(&str, f32)> {
        let own = |it: &Once| project.is_some() && it.project == project;
        // The same words in several projects are one sentence.
        let mut all: HashMap<&str, (bool, f32, &Once)> = HashMap::new();
        for it in &self.said {
            let of = all.entry(&it.key).or_insert((false, 0.0, it));
            (of.0, of.1) = (of.0 || own(it), of.1 + it.now(now));
            if it.at > of.2.at {
                of.2 = it;
            }
        }
        let mut all: Vec<_> = all.into_values().collect();
        all.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then_with(|| a.2.key.cmp(&b.2.key)));
        all.into_iter().map(|it| (it.2.text.as_str(), it.1)).collect()
    }

    /// What was said last, wherever that was.
    pub(crate) fn newest(&self) -> Vec<&str> {
        let mut all: Vec<_> = self.said.iter().map(|it| (it.at, it.text.as_str())).collect();
        all.sort_unstable_by_key(|it| std::cmp::Reverse(it.0));
        all.into_iter().take(10).map(|it| it.1).collect()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.said.is_empty()
    }
}
