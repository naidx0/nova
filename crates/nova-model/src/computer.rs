//! What a computer is called: one word that can be said aloud. The window shows it, and an agent gets and says the same one.

use crate::NICK;
use serde::{Deserialize, Serialize};

/// What a computer is, which is what its sign shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Any with a lid.
    Macbook,
    Imac,
    Studio,
    Mini,
    Tower,
    Server,
    /// A screen on a foot, whatever nothing is known of, and a kind that only a newer version knows.
    #[default]
    #[serde(other)]
    Desktop,
}

impl Kind {
    pub const ALL: [Self; 7] =
        [Self::Macbook, Self::Imac, Self::Studio, Self::Mini, Self::Tower, Self::Server, Self::Desktop];

    /// Its drawing is called that.
    pub fn key(self) -> &'static str {
        ["macbook", "imac", "studio", "mini", "tower", "server", "desktop"][self as usize]
    }
}

/// What is on the case of it, the word for that, and what it is where that is not told by its battery. The longer name of
/// two stands first.
const MADE: [(&str, &str, Option<Kind>); 9] = [
    ("macbook", "MacBook", Some(Kind::Macbook)),
    ("mac studio", "Studio", Some(Kind::Studio)),
    ("mac mini", "Mini", Some(Kind::Mini)),
    ("macmini", "Mini", Some(Kind::Mini)),
    ("minimac", "Mini", Some(Kind::Mini)),
    ("imac", "iMac", Some(Kind::Imac)),
    ("mac pro", "Mac", Some(Kind::Tower)),
    ("surface", "Surface", None),
    ("thinkpad", "ThinkPad", None),
];

/// Names that a machine in a data centre has by itself have one of these in them.
const SERVES: [&str; 9] = ["server", "srv", "vps", "ec2", "ip", "cloud", "droplet", "ubuntu", "debian"];

/// Its words in small letters, with one space between them.
fn plain(name: &str) -> String {
    name.trim().to_lowercase().replace(['-', '_', '.'], " ")
}

/// Its make stands there as a word, also with its kind or a number right behind: "MacBookPro", "iMac27". "Imaculada" is a
/// person.
fn made(plain: &str) -> Option<&'static (&'static str, &'static str, Option<Kind>)> {
    let ends = |rest: &str| {
        let rest = rest.split(' ').next().unwrap_or_default();
        ["", "pro", "air"].contains(&rest) || rest.starts_with(|it: char| it.is_ascii_digit())
    };
    MADE.iter().find(|(make, ..)| format!(" {plain}").split(&format!(" {make}")).skip(1).any(ends))
}

/// Windows makes up such a name: DESKTOP and seven more letters.
fn made_up(plain: &str, what: &str) -> bool {
    plain.split(' ').next() == Some(what) && plain.len() > what.len()
}

fn serves(plain: &str) -> bool {
    let digits = |rest: &str| rest.chars().all(|it| it.is_ascii_digit());
    plain.split(' ').any(|part| SERVES.iter().any(|it| part.strip_prefix(it).is_some_and(digits)))
}

/// What it is, by the words of its maker: "Mac mini (2024)".
pub fn by_maker(words: &str) -> Option<Kind> {
    made(&plain(words)).and_then(|it| it.2)
}

/// What it is, by the number of its case in what the board of a PC says of itself (SMBIOS, "System Enclosure or Chassis
/// Types"). Nothing for a number that says nothing.
pub fn by_case(number: u8) -> Option<Kind> {
    Some(match number {
        3 | 4 | 5 | 15 | 16 => Kind::Desktop,
        6 | 7 => Kind::Tower,
        8 | 9 | 10 | 14 | 30 | 31 | 32 => Kind::Macbook,
        // A screen with all of it inside.
        13 => Kind::Imac,
        17 | 23 | 28 | 29 => Kind::Server,
        35 | 36 => Kind::Mini,
        _ => return None,
    })
}

/// What it is, by its name and its battery: a computer with an older Nova says no more.
pub fn kind(name: &str, laptop: bool) -> Kind {
    let plain = plain(name);
    match made(&plain) {
        Some((_, _, Some(kind))) => *kind,
        _ if laptop || made_up(&plain, "laptop") => Kind::Macbook,
        None if serves(&plain) => Kind::Server,
        _ => Kind::Desktop,
    }
}

/// The word for a computer that nobody gave a name in Nova: its make, or what kind of thing it is. One short word that
/// somebody gave to the computer itself stays as it is.
pub fn word(name: &str, system: &str, laptop: bool) -> String {
    let (name, plain) = (name.trim(), plain(name));
    if let Some((_, word, _)) = made(&plain) {
        return (*word).into();
    }
    let one_word = !name.is_empty() && name.chars().all(char::is_alphabetic);
    match () {
        () if made_up(&plain, "desktop") => "Desktop",
        () if made_up(&plain, "laptop") => "Laptop",
        () if one_word && name.chars().count() <= NICK => name,
        () if !laptop && serves(&plain) => "Server",
        () if system == "macos" => ["Mac", "MacBook"][usize::from(laptop)],
        () if laptop => "Laptop",
        () if system == "linux" => "Linux",
        () => "Desktop",
    }
    .into()
}

/// Several computers, the oldest first: what the person called each, if they did, and the word for it. No two are called the
/// same: a later one gets a number. What a person said stays as it is and goes before what came by itself.
pub fn apart(all: &[(Option<&str>, &str)]) -> Vec<String> {
    let mut names = vec![String::new(); all.len()];
    let is_free = |names: &[String], it: &str| !names.iter().any(|had| !had.is_empty() && same(had, it));
    for (at, (said, _)) in all.iter().enumerate() {
        if let Some(said) = said.filter(|it| is_free(&names, it)) {
            names[at] = said.into();
        }
    }
    for given in [true, false] {
        for (at, (said, word)) in all.iter().enumerate().filter(|(_, it)| it.0.is_some() == given) {
            if !names[at].is_empty() {
                continue;
            }
            let word = said.unwrap_or(word);
            let free = |it: &String| is_free(&names, it);
            let numbered = (2..).map(|n| {
                let end = format!(" {n}");
                // A whole name stays whole. One word gives up its end for the number.
                let long = word.chars().count();
                let room = if long > NICK { long } else { NICK - end.len() };
                format!("{}{end}", word.chars().take(room).collect::<String>().trim_end())
            });
            let next = std::iter::once(word.to_owned()).chain(numbered).find(free);
            names[at] = next.expect("numbers do not end");
        }
    }
    names
}

/// Which of these computers is meant, each with its word and its whole name: by either of them, in small or large letters.
/// Nothing when it is none of them, or could be two.
pub fn meant(said: &str, all: &[(&str, &str)]) -> Option<usize> {
    let by = |is: fn(&(&str, &str)) -> String| -> Vec<usize> {
        let found = all.iter().enumerate().filter(|(_, it)| !said.trim().is_empty() && same(&is(it), said));
        found.map(|it| it.0).collect()
    };
    let words = by(|it| it.0.into());
    let found = if words.is_empty() { by(|it| it.1.into()) } else { words };
    if let [one] = found[..] { Some(one) } else { None }
}

/// As one hears it: "desktop2" is "Desktop 2". Of signs alone nothing is heard, so they are the same as they stand.
fn same(a: &str, b: &str) -> bool {
    let heard =
        |it: &str| it.chars().filter(|it| it.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let (one, other) = (heard(a), heard(b));
    if one.is_empty() && other.is_empty() { a.trim() == b.trim() } else { one == other }
}

/// What a computer says that it is. A kind that only a newer version knows is none: then its name and its battery tell.
pub fn known<'de, D: serde::Deserializer<'de>>(it: D) -> Result<Option<Kind>, D::Error> {
    let said: Option<String> = Option::deserialize(it)?;
    Ok(said.and_then(|said| Kind::ALL.into_iter().find(|kind| kind.key() == said)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_has_one_word_that_can_be_said() {
        let mut wrong = vec![];
        for (name, system, laptop, is) in [
            ("MacBook Pro", "macos", true, "MacBook"),
            ("Anna's MacBook Air", "macos", true, "MacBook"),
            ("annas-mbp.local", "macos", true, "MacBook"),
            ("Mac Studio", "macos", false, "Studio"),
            ("Mac mini", "macos", false, "Mini"),
            ("office-mac-mini.local", "macos", false, "Mini"),
            ("iMac", "macos", false, "iMac"),
            ("DESKTOP-AB12CD3", "windows", false, "Desktop"),
            ("LAPTOP-AB12CD34", "windows", true, "Laptop"),
            ("ip-172-31-4-20", "linux", false, "Server"),
            ("ubuntu-s-1vcpu-1gb", "linux", false, "Server"),
            ("build-server-two", "linux", false, "Server"),
            ("the-machine-under-the-desk", "linux", false, "Linux"),
            ("the-machine-under-the-desk", "windows", false, "Desktop"),
            ("Attic", "windows", false, "Attic"),
            ("Work Mac", "macos", false, "Mac"),
            ("srv-01", "linux", false, "Server"),
            ("ec2-build", "linux", false, "Server"),
            ("Imaculada", "windows", false, "Imaculada"),
            ("MacBookPro", "macos", true, "MacBook"),
            ("iMac27", "macos", false, "iMac"),
            ("web01.vps", "linux", false, "Server"),
            ("MiniMac", "macos", false, "Mini"),
            ("Annas-MiniMac", "macos", false, "Mini"),
            ("ubuntu-on-my-old-laptop", "linux", true, "Laptop"),
            ("🏠", "windows", false, "Desktop"),
            ("Desktop", "windows", false, "Desktop"),
            ("", "windows", false, "Desktop"),
        ] {
            let word = word(name, system, laptop);
            if word != is {
                wrong.push(format!("{name}: {word}, not {is}"));
            }
            assert!(is.split(' ').count() == 1 && is.chars().count() <= NICK, "{is}");
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn a_computer_is_what_it_says_it_is() {
        for (name, laptop, is) in [
            ("Anna's MacBook Air", true, Kind::Macbook),
            ("iMac27", false, Kind::Imac),
            ("Mac Studio", false, Kind::Studio),
            ("office-mac-mini.local", false, Kind::Mini),
            ("Mac Pro", false, Kind::Tower),
            ("build-server-two", false, Kind::Server),
            ("srv-01", false, Kind::Server),
            ("DESKTOP-AB12CD3", false, Kind::Desktop),
            ("LAPTOP-AB12CD34", false, Kind::Macbook),
            ("Surface-Laptop", true, Kind::Macbook),
            ("Surface-Studio", false, Kind::Desktop),
            // Nothing is told by the name: the battery says it.
            ("Attic", true, Kind::Macbook),
            ("Attic", false, Kind::Desktop),
            ("ubuntu", true, Kind::Macbook),
            ("", false, Kind::Desktop),
        ] {
            assert_eq!(kind(name, laptop), is, "{name}");
        }
        for (words, is) in [
            ("MacBook Pro (14-inch, M5)", Some(Kind::Macbook)),
            ("Mac mini (2024)", Some(Kind::Mini)),
            ("Mac Studio (2025)", Some(Kind::Studio)),
            ("iMac (24-inch, 2024)", Some(Kind::Imac)),
            ("Mac Pro (2023)", Some(Kind::Tower)),
            ("Something new (2031)", None),
        ] {
            assert_eq!(by_maker(words), is, "{words}");
        }
        assert_eq!([3, 7].map(by_case), [Kind::Desktop, Kind::Tower].map(Some));
        assert_eq!([10, 13, 23, 35].map(by_case), [Kind::Macbook, Kind::Imac, Kind::Server, Kind::Mini].map(Some));
        assert_eq!([0, 1, 2, 200].map(by_case), [None; 4], "other, unknown and no such number");
        for it in Kind::ALL {
            assert_eq!(serde_json::to_string(&it).unwrap(), format!("\"{}\"", it.key()));
            assert_eq!(serde_json::from_str::<Kind>(&format!("\"{}\"", it.key())).unwrap(), it);
        }
        assert_eq!(serde_json::from_str::<Kind>("\"watch\"").unwrap(), Kind::Desktop, "from a newer version");
        assert!(Kind::ALL.iter().enumerate().all(|(at, it)| *it as usize == at), "each has the key of its place");
    }

    #[test]
    fn two_of_a_kind_are_told_apart_and_what_i_said_goes_first() {
        let desktop = (None, "Desktop");
        assert_eq!(
            apart(&[desktop, (None, "MacBook"), desktop, desktop]),
            ["Desktop", "MacBook", "Desktop 2", "Desktop 3"]
        );
        assert_eq!(apart(&[desktop, (Some("Desktop"), "MacBook")]), ["Desktop 2", "Desktop"]);
        assert_eq!(apart(&[(Some("Desktop 2"), "Desktop"), desktop, desktop]), ["Desktop 2", "Desktop", "Desktop 3"]);
        assert_eq!(apart(&[(Some("Under the desk at home"), "Desktop")]), ["Under the desk at home"], "however long");
        let attic = |name| (Some(name), "Desktop");
        assert_eq!(apart(&[attic("Attic"), attic("Attic"), attic("Attic 2")]), ["Attic", "Attic 3", "Attic 2"]);
        // A sign alone is a name, too.
        assert_eq!(apart(&[(Some("🏠"), "Desktop")]), ["🏠"]);
        assert_eq!(apart(&[(Some("🏠"), "Desktop"), (Some("🏢"), "Desktop"), desktop]), ["🏠", "🏢", "Desktop"]);
        assert_eq!(apart(&[(Some("🏠"), "Desktop"), (Some("🏠"), "MacBook")]), ["🏠", "🏠 2"]);
        assert_eq!(apart(&[]), [""; 0]);
        let long = (None, "Workshop in the yard");
        assert_eq!(
            apart(&[long, long]),
            ["Workshop in the yard", "Workshop in the yard 2"],
            "a whole name stays whole"
        );
    }

    #[test]
    fn an_agent_finds_a_computer_by_its_word_or_its_whole_name() {
        let all = [("Desktop", "DESKTOP-AB12CD3"), ("Desktop 2", "DESKTOP-EF45GH6"), ("MacBook", "Anna's MacBook Air")];
        for (said, is) in [
            ("Desktop", Some(0)),
            ("desktop", Some(0)),
            (" DESKTOP 2 ", Some(1)),
            ("desktop2", Some(1)),
            ("desktop-ef45gh6", Some(1)),
            ("anna's macbook air", Some(2)),
            ("Studio", None),
            ("", None),
        ] {
            assert_eq!(meant(said, &all), is, "{said:?}");
        }
        assert_eq!(meant("shop", &[("Desktop", "Shop"), ("Laptop", "shop")]), None, "it could be two");
        let two = [("Shop", "Alpha"), ("shop", "Beta"), ("Desktop", "Shop")];
        assert_eq!(meant("shop", &two), None, "two have that word, so the whole name of a third is not asked");
        assert_eq!(
            meant("shop", &[("Desktop", "Shop"), ("Shop", "Studio")]),
            Some(1),
            "the word goes before the whole name"
        );
    }
}
