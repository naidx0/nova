//! The name a session has on its tab: one or two telling words of its title, so that many tabs can be read. A title is
//! what the person said first, so it begins with asking and with a verb, and says what it is about after that.

use nova_model::begins_large;

/// This many letters at most, unless the only telling word is longer: no word is ever cut.
pub const MOST: usize = 14;

/// Words that tell nothing by themselves, in the languages most people here write in.
#[rustfmt::skip]
const QUIET: &[&str] = &[
    // English
    "a", "about", "after", "again", "all", "also", "an", "and", "any", "are", "as", "at", "be", "because", "been",
    "before", "but", "by", "can", "could", "did", "do", "does", "doesn't", "don't", "every", "for", "from", "get",
    "gets", "give", "go", "got", "had", "has", "have", "hello", "help", "here", "hey", "hi", "how", "i", "i'd", "i'm",
    "if", "in", "into", "is", "it", "its", "it's", "just", "let", "let's", "like", "make", "may", "me", "more", "must",
    "my", "need", "needs", "never", "new", "no", "not", "now", "of", "off", "ok", "okay", "on", "one", "only", "or", "our", "out",
    "over", "please", "should", "so", "some", "still", "such", "than", "thanks", "that", "the", "their", "them", "then",
    "there", "these", "they", "this", "those", "to", "too", "up", "us", "very", "want", "was", "we", "what", "when",
    "where", "which", "while", "who", "why", "will", "with", "without", "would", "you", "your",
    // German
    "aber", "alle", "als", "am", "auch", "auf", "aus", "bei", "bitte", "das", "dass", "dem", "den", "der", "des", "die",
    "dies", "diese", "diesen", "du", "ein", "eine", "einen", "einer", "er", "es", "für", "hat", "ich", "im", "ist",
    "kannst", "machen", "mach", "mal", "man", "mein", "meine", "mich", "mir", "mit", "nach", "nicht", "nie", "noch",
    "nur", "oder", "sich", "sie", "sind", "soll", "um", "und", "uns", "unser", "unsere", "von", "vor", "warum", "was",
    "wenn", "wie", "wir", "wird", "zu", "zum", "zur",
    // Spanish, French, Italian, Portuguese, Dutch
    "al", "à", "au", "aux", "avec", "ce", "ces", "cette", "che", "como", "con", "da", "dans", "de", "del", "della",
    "di", "do", "du", "e", "een", "el", "en", "est", "et", "favor", "het", "il", "je", "la", "las", "le", "les", "lo", "los",
    "maar", "met", "moi", "mon", "nos", "nous", "o", "op", "os", "para", "pas", "per", "peux", "plaît", "por", "pour",
    "puedes", "que", "qui", "se", "ses", "sur", "te", "tu", "un", "una", "une", "van", "voor", "vous", "y",
    // Russian
    "в", "и", "исправить", "как", "мне", "на", "не", "по", "помоги", "почему", "пожалуйста", "с", "сделай", "что", "это",
];

/// What one asks for tells nothing either, but more than those above.
#[rustfmt::skip]
const ASKS: &[&str] = &[
    "add", "build", "change", "check", "clean", "clear", "create", "delete", "draw", "explain", "find", "fix", "implement",
    "improve", "investigate", "look", "move", "open", "read", "refactor", "remove", "rename", "replace", "review", "run",
    "say", "set", "show", "speed", "start", "stop", "take", "tell", "test", "try", "turn", "update", "use", "write",
];

/// After one of these stands what a verb before it is about.
#[rustfmt::skip]
const LEADS: &[&str] = &[
    "a", "an", "all", "any", "every", "my", "our", "the", "these", "this", "those", "your", "how", "what",
    "which", "why", "where", "whether", "le", "la", "les", "un", "une", "el", "los", "las", "una", "il", "lo", "den", "das", "die",
    "der", "ein", "eine", "einen", "het", "o", "os",
];

/// Before "of" one of these says only how much of something it is about.
const PARTS: &[&str] = &[
    "list", "lists", "number", "count", "page", "pages", "name", "names", "part", "parts", "kind", "set", "end", "top",
    "rest", "order", "way",
];

/// What things in the window are called. Alone on a tab one of these would be read as such a thing, and not as a session
/// that has to do with some.
#[rustfmt::skip]
const THINGS: &[&str] = &[
    "agent", "agents", "browser", "canvas", "changes", "file", "files", "inbox", "page", "pages", "plan", "session",
    "sessions", "settings", "tab", "tabs", "terminal", "terminals", "usage",
];

/// "Last week" is about a week.
const WHICH: &[&str] = &["best", "first", "last", "main", "next", "other", "same", "second", "whole"];

struct Word<'a> {
    text: &'a str,
    /// Where it stood among all of them.
    at: usize,
    /// The sentence goes on behind it.
    goes_on: bool,
}

pub fn name(title: &str) -> String {
    let title = title.trim();
    if letters(title) <= MOST {
        return title.into();
    }
    let all: Vec<_> = title.split_whitespace().collect();
    let words: Vec<_> = all
        .iter()
        .enumerate()
        .map(|(at, raw)| Word { text: bare(raw), at, goes_on: !raw.ends_with([',', '.', ':', ';', '!', '?', ')']) })
        .filter(|w| !w.text.is_empty() && !quiet(w.text))
        .collect();
    // "Migrate the database": the first word is what to do, and the thing it is done to comes after.
    let asks = |w: &Word| {
        let after = all.get(w.at + 1).map(|next| bare(next).to_lowercase());
        w.goes_on && after.is_some_and(|next| LEADS.contains(&next.as_str()))
    };
    let from = usize::from(words.len() > 1 && asks(&words[0]) && words[0].at < 4);
    let words = &words[from..];
    // "The list of bookings" is about bookings.
    let part = |w: &Word| {
        PARTS.contains(&w.text.to_lowercase().as_str()) && all.get(w.at + 1).is_some_and(|next| *next == "of")
    };
    let words = &words[usize::from(words.len() > 1 && part(&words[0]))..];
    // The first that fits. When none does, the first there is, whole.
    let Some(first) = words.iter().position(|w| letters(w.text) <= MOST).or((!words.is_empty()).then_some(0)) else {
        return all.iter().map(|w| bare(w)).find(|w| !w.is_empty()).map_or_else(|| title.into(), begins_large);
    };
    let one = &words[first];
    let two = words.get(first + 1).filter(|two| one.goes_on && two.at == one.at + 1);
    // What is done to it stands before it, when it would be read as a thing in the window by itself.
    let asked = || {
        let before = all[..one.at].iter().rev().map(|raw| bare(raw)).find(|word| has(ASKS, word));
        before.filter(|_| has(THINGS, one.text)).map(|ask| (ask, one.text))
    };
    let both = two.map(|two| (one.text, two.text)).or_else(asked).map(|(a, b)| format!("{a} {b}"));
    match both.filter(|both| letters(both) <= MOST) {
        Some(both) => begins_large(&both),
        None => begins_large(self::one(title, one.text)),
    }
}

/// What a terminal is called that begins with a command: its program and the first word after that, of a path the last part.
pub fn command(line: &str) -> String {
    let line = line.trim();
    let end = |word: &str| {
        let word = word.trim_matches(['"', '\'']).trim_end_matches(['/', '\\']);
        word.rsplit(['/', '\\']).next().unwrap_or(word).to_owned()
    };
    // A path in quotes may have spaces in it.
    let mut quote = None;
    let mut words = line.split(|c: char| {
        match quote {
            Some(open) if c == open => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
        c.is_whitespace() && quote.is_none()
    });
    let both: Vec<_> = words.by_ref().filter(|w| !w.is_empty()).take(2).map(end).filter(|w| !w.is_empty()).collect();
    if both.is_empty() { line.into() } else { both.join(" ") }
}

/// Where there is room for one word only: the first of the short name. One that is quiet, has three letters or says only
/// which one it is says too little, and so does the name of a thing in the window; then it is the first in the title that
/// says more, or else what one asks for.
pub fn one<'a>(title: &'a str, short: &'a str) -> &'a str {
    let words = || title.split_whitespace().map(bare).filter(|word| letters(word) > 3);
    let first = short.split_whitespace().next().unwrap_or(short);
    let tells = |word: &&str| letters(word) > 3 && !quiet(word) && !has(WHICH, word) && !has(THINGS, word);
    if tells(&first) {
        return first;
    }
    let of = |all: &'static [&'static str]| words().find(|word| has(all, word));
    words().find(tells).or_else(|| of(ASKS)).or_else(|| of(THINGS)).unwrap_or(first)
}

/// What parts a page from its site in its title.
const DASHES: [char; 7] = ['-', '|', '\u{2013}', '\u{2014}', '\u{b7}', '\u{2022}', '\u{bb}'];

/// What a page is about, without its site: "Inbox (3)" of "Inbox (3) - Harbour Mail". Its sign says the site already. Where
/// the site stands in front, as its address tells, it is what stands behind it.
pub fn page<'a>(title: &'a str, address: &str) -> &'a str {
    let whole = title.trim().trim_end_matches(|c: char| c == ' ' || DASHES.contains(&c));
    let compact = |it: &str| it.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let host = compact(address.split("://").last().and_then(|it| it.split(['/', '?', '#']).next()).unwrap_or_default());
    let parts = |c: char| [" ", " "].join(c.encode_utf8(&mut [0; 4]));
    let ends = |last: bool| {
        let at = DASHES.iter().filter_map(|c| if last { whole.rfind(&parts(*c)) } else { whole.find(&parts(*c)) });
        let at = if last { at.max() } else { at.min() }?;
        let (before, rest) = whole.split_at(at);
        Some((before.trim(), rest.trim_start().trim_start_matches(DASHES).trim()))
    };
    let is_site = |it: &str| Some(compact(it)).is_some_and(|it| it.chars().count() > 2 && host.contains(&it));
    let about = match (ends(false), ends(true)) {
        (Some((site, about)), _) if is_site(site) => about,
        (_, Some((about, _))) => about,
        _ => whole,
    };
    if about.is_empty() { title } else { about }
}

fn quiet(word: &str) -> bool {
    has(QUIET, word) || has(ASKS, word)
}

fn has(all: &[&str], word: &str) -> bool {
    all.contains(&word.to_lowercase().replace('\u{2019}', "'").as_str())
}

fn letters(text: &str) -> usize {
    text.chars().count()
}

/// A word without what stands around it: quotes, brackets, points. Of a long path the name of the file without its
/// ending, of words without spaces between them the first few signs, and of an address or a bare number nothing.
fn bare(raw: &str) -> &str {
    let word = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '#');
    if word.contains("://") || word.chars().all(|c| c.is_ascii_digit()) {
        return "";
    }
    let long = |word: &str| letters(word) > MOST;
    let word = if long(word) { word.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(word) } else { word };
    let word = if long(word) { word.rsplit_once('.').map_or(word, |(name, _)| name) } else { word };
    // Chinese, Japanese and Korean stand without spaces, and each sign is as wide as two letters.
    let dense = |c: char| matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}');
    match word.char_indices().nth(MOST / 2) {
        Some((end, _)) if word.chars().next().is_some_and(dense) => &word[..end],
        _ => word,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_called_by_what_it_is_about() {
        let all = [
            ("Inbox (3) - Harbour Mail", "https://mail.example/", "Inbox (3)"),
            ("Salt - Bread - Harbour", "https://a.example/", "Salt - Bread"),
            ("Harbour - Salt - Bread", "https://www.harbour.example/", "Salt - Bread"),
            ("Harbour - Harbour", "https://harbour.example/", "Harbour"),
            ("Well-known salt", "https://a.example/", "Well-known salt"),
            ("Well-known salt - ", "https://a.example/", "Well-known salt"),
            ("- ", "https://a.example/", "- "),
            ("", "https://a.example/", ""),
        ];
        for (title, at, about) in all {
            assert_eq!(page(title, at), about, "{title}");
        }
    }

    #[test]
    fn where_one_word_has_room_it_is_the_first_that_says_something() {
        let word = |title: &str| one(title, &name(title)).to_owned();
        assert_eq!(
            ["Clear out the old builds", "Weekly prices of the shop", "Fix the checkout page"].map(word),
            ["builds", "Weekly", "Checkout"]
        );
        // "should" stood on a tab once, and "last" is no better than "How".
        assert_eq!(["Who should get", "Who should get the money"].map(word), ["Who", "Money"]);
        // Alone these say nothing, only which one of what stands behind them.
        assert_eq!(["How did our last week go", "Next release", "Other"].map(word), ["week", "release", "Other"]);
        // "Page" is what a page of the browser is called, and a session that checks some is none.
        assert_eq!(["Check every page", "Read the files again", "Launch page"].map(word), ["Check", "Read", "Launch"]);
        assert_eq!(word("My page"), "page");
    }

    /// As people begin a thread, and what its tab says.
    #[rustfmt::skip]
    const REAL: &[(&str, &str)] = &[
        ("Never charge twice", "Charge twice"),
        ("Fix the login bug on Safari", "Login bug"),
        ("Can you please look at why the uploads fail when the file is larger than 2 GB", "Uploads fail"),
        ("Speed up the search", "Search"),
        ("Say Weekly prices of the shop", "Weekly prices"),
        ("Say Clear out the old", "Clear"),
        ("Write the release notes for 0.4.1", "Release notes"),
        ("Migrate the database to version 17", "Database"),
        ("Refund rules", "Refund rules"),
        ("Launch page", "Launch page"),
        ("Check every page", "Check page"),
        ("Fix the terminal on Windows", "Fix terminal"),
        ("Please move the pages over there", "Move pages"),
        ("Pages", "Pages"),
        ("Clear out old builds", "Old builds"),
        ("i want a dashboard that shows revenue per country and per month", "Dashboard"),
        ("Payments", "Payments"),
        ("Internationalization", "Internationalization"),
        ("src/checkout/payment-form.tsx throws on an empty cart", "payment-form"),
        ("review https://github.com/acme/shop/pull/482 and tell me what is risky", "Risky"),
        ("The tests are flaky, find out which ones", "Tests"),
        ("Why does npm install take 4 minutes in CI?", "Npm install"),
        ("Bitte mach die Suche auf der Startseite schneller", "Suche"),
        ("Zahlungsabwicklung für Bestellungen prüfen", "Bestellungen"),
        ("Corrige el error de inicio de sesión en la aplicación", "Error"),
        ("Ajoute un mode sombre à la page des réglages", "Mode sombre"),
        ("検索ページの速度を改善してください", "検索ページの速"),
        ("Помоги исправить ошибку в корзине покупок", "Ошибку"),
        ("\"Add to cart\" does nothing on phones", "Cart"),
        ("what is the best way to cache avatars?", "Best way"),
        ("hello", "hello"),
        ("Speed up the list of bookings", "Bookings"),
        ("Fix the number of open orders", "Orders"),
        ("How do I do this again, please, and why?", "How"),
    ];

    #[test]
    fn a_tab_wears_one_or_two_telling_words() {
        let wrong: Vec<_> =
            REAL.iter().map(|(t, want)| (*t, *want, name(t))).filter(|(_, want, is)| want != is).collect();
        assert!(wrong.is_empty(), "title, wanted, got: {wrong:#?}");
    }

    #[test]
    fn a_command_is_called_by_its_program_and_its_first_word() {
        for (line, want) in [
            ("npm install -g @anthropic-ai/claude-code", "npm install"),
            ("rm \"/var/folders/3x/T/old build/settings.json\"", "rm settings.json"),
            ("'C:\\Program Files\\nodejs\\npm.cmd' run dev", "npm.cmd run"),
            ("/opt/homebrew/bin/gh auth login", "gh auth"),
            ("  claude  ", "claude"),
            ("ls /", "ls"),
            ("", ""),
        ] {
            assert_eq!(command(line), want, "{line}");
        }
    }

    #[test]
    fn it_is_short_and_no_word_is_cut() {
        for (title, _) in REAL {
            let short = name(title);
            let count = short.split(' ').count();
            assert!(count <= 2 && !short.is_empty(), "{title}: {short}");
            assert!(letters(&short) <= MOST || count == 1, "{title}: {short}");
            // Each word of it stands in the title as it is, whole. Of a file it is the name.
            let parts = |t: &str| -> Vec<String> {
                let ends = |c: char| c.is_whitespace() || "\",?/.".contains(c);
                t.split(ends).map(str::to_lowercase).collect()
            };
            let (long, own) = (parts(title), parts(&short));
            let dense = short.chars().any(|c| c >= '\u{2e80}');
            assert!(dense || own.iter().all(|w| long.contains(w)), "{title}: {short}");
        }
        assert_eq!(name(""), "");
        assert_eq!(name("  ... !!! ??? --- ...  "), "... !!! ??? --- ...");
    }
}
