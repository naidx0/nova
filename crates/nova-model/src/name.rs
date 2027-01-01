//! Names that Nova gives by itself. Here, so that a window shows the same one before the host has answered.

use crate::{parts, sums, used::capital};

/// The first `most` letters, cut between words when that is near.
pub fn clip(text: &str, most: usize) -> String {
    let Some((end, _)) = text.char_indices().nth(most) else { return text.into() };
    let cut = &text[..end];
    let cut = cut.rfind(char::is_whitespace).filter(|at| *at > end / 2).map_or(cut, |at| &cut[..at]);
    format!("{}…", cut.trim_end())
}

/// The first line with something in it, without Markdown's marks.
pub fn first_line(text: &str) -> &str {
    let marks = |c: char| "#>*-`".contains(c) || c.is_whitespace();
    text.lines().map(|l| l.trim_start_matches(marks).trim_end()).find(|l| !l.is_empty()).unwrap_or("")
}

/// The same for a list, where nothing is drawn bold: without the marks within it, and of a link only its words.
pub fn plain_line(text: &str) -> String {
    plain_lines(text).next().unwrap_or_default()
}

/// All of a text like that, on one line.
pub fn plain(text: &str) -> String {
    plain_lines(text).collect::<Vec<_>>().join(" ")
}

fn plain_lines(text: &str) -> impl Iterator<Item = String> {
    let mut code = None;
    let lines = text.lines().map(move |line| {
        let line = line.trim();
        if let Some(lang) = line.strip_prefix("```") {
            code = if code.is_none() { Some(lang) } else { None };
            return String::new();
        }
        // Of a drawing, of cards and of what one presses their names.
        match code {
            Some("mermaid") => {
                return line.trim_start_matches("pie ").strip_prefix("title ").unwrap_or("").trim_matches('"').into();
            }
            Some("ask" | "choice" | "numbers" | "chart") => return called_in_a_part(line),
            Some("steps") => {
                let step =
                    line.split_once(' ').filter(|it| ["done", "now", "next"].contains(&it.0.trim_end_matches(':')));
                return called_in_a_part(step.map_or(line, |it| it.1));
            }
            _ => {}
        }
        let line = line.strip_prefix(":::").map_or(line, |it| it.split_once(' ').map_or("", |it| it.1));
        // What stands in code is meant as it is.
        if code.is_some() {
            return line.into();
        }
        let line = crate::signals::plain(line);
        let line = crate::sources::changed(&line, |_| None);
        without_marks(line.trim().trim_start_matches(|c: char| "#>*- ".contains(c)))
    });
    lines.filter(|line| !line.is_empty())
}

/// What one line of a part is called. Its first one can be the title of all of it.
fn called_in_a_part(line: &str) -> String {
    if sums::is_sentence(line) {
        let name = |it: (bool, &str)| if it.0 { parts::cells(it.1).remove(0) } else { it.1.into() };
        return sums::pieces(line).into_iter().map(name).collect();
    }
    let name = line.strip_prefix("title ").map_or_else(|| parts::cells(line).remove(0), Into::into);
    parts::star(&name).1
}

fn without_marks(mut rest: &str) -> String {
    if let Some(cells) = rest.strip_prefix('|') {
        let cells = cells.split('|').filter(|it| !it.trim_matches([' ', '-', ':']).is_empty());
        return cells.map(|it| without_marks(it.trim())).collect::<Vec<_>>().join(", ");
    }
    let mut line = String::new();
    while let Some((before, after)) = rest.split_once("](") {
        let (Some(from), Some(to)) = (before.rfind('['), after.find(')')) else { break };
        line.extend([&before[..from], &before[from + 1..]]);
        rest = &after[to + 1..];
    }
    line += rest;
    // What stands in code is meant as it is. Stars are marks at one end of a word, and none between two or by themselves.
    let (mut plain, mut rest, mut code) = (String::new(), &*line, false);
    while let Some(at) = rest.find(['`', '*']) {
        let before = line[..line.len() - rest.len() + at].chars().next_back();
        let (stars, after) = rest[at..].split_at(rest[at..].bytes().take_while(|b| *b == b'*').count());
        let apart = |is: fn(char) -> bool| before.is_some_and(is) != after.chars().next().is_some_and(is);
        let marks = apart(char::is_alphanumeric) || stars.len() > 1 && apart(|c| !c.is_whitespace());
        plain += &rest[..at];
        if code || !marks {
            plain += stars;
        }
        code ^= stars.is_empty();
        rest = if stars.is_empty() { &after[1..] } else { after };
    }
    plain + rest
}

/// Words after which one waits for the next.
const SMALL: &str = " a an the my your our their its and or but with on in into at of to from for by about as if \
    when that which is are was per it this so where because while after before i we you they has have not und oder mit \
    auf dem den der das ein eine einen im von vom zu zum zur f\u{fc}r wenn dass weil ist sind ich wir man ";

/// This word waits for the next, so no name ends with it.
pub fn is_small(word: &str) -> bool {
    SMALL.contains(&format!(" {} ", word.to_lowercase()))
}

/// The first letter large, unless the word is written in a way of its own, such as "checkout.ts" or "iPhone".
pub fn begins_large(text: &str) -> String {
    let first = text.split(' ').next().unwrap_or_default();
    let own = first.contains(['.', '_', '/', '-']) || first.contains(char::is_uppercase);
    let mut rest = text.chars();
    rest.next().filter(|_| !own).map_or_else(|| text.into(), |first| first.to_uppercase().chain(rest).collect())
}

/// How people ask before they say what for. Of two that begin alike the longer one stands first.
const ASKS: &str = "please|hey nova|hi nova|hello nova|hey|hi|hello|good morning|ok|okay|can you|can u|could you|would you|will you|\
    can we|let's|i want you to|i want to know|i want to learn|i want to understand|i want to|i want|i need you to|\
    i need to|i need|i'd like you to|i'd like to|i'd like|i would like you to|i would like to|i would like|i'd love to|\
    i'd love|i have to|help me to|help me|tell me about|tell me|show me|give me|go ahead and|do some|do a|hallo|moin|\
    guten morgen|guten tag|bitte|kannst du dir|kannst du mir helfen|kannst du|k\u{f6}nntest du|ich m\u{f6}chte dass|\
    ich m\u{f6}chte|ich will dass|ich will|ich brauche|hilf mir|mach mal|mach bitte|mir|mal";
/// The same, where something has to follow that says what: "look at it" stays as it is.
const LOOKS: &str = "have a look at|take a look at|look into|look at|check why|check if|check whether|find out why|\
    figure out why|why is|why are|why does|why do|why the|there is|there's|there are|i have|we have|i think|how do i|\
    how can i|how do we|how can we|es gibt|ich habe|ich hab|wir haben|ich glaube|warum ist|warum sind|wieso ist|\
    wie kann ich|schau dir|schau mal";
const THANKS: &str = "please and thanks|for me|for us|please|thanks|bitte|danke";
const ARTICLES: &str = "a|an|the|my|our|der|die|das|den|dem|ein|eine|einen|mein|meine|meinen|unser|unsere";
/// Work that is called after what it is about: "research on whales" is "whales research".
const WORKS: &str = "research|report|review|analysis|summary|overview";
/// What stands before a name and is none.
const BARE: &str =
    "new session|session|task|title|name|goal|context|request|help with|help|sitzung|aufgabe|titel|hilfe bei|hilfe mit";
/// From here on it says when or why, and not any more what.
const THEN: &str = "so that|because|where|when|while|since|whenever|damit|weil|wenn|sobald|sodass";
/// The thing that was just named, once more.
const AGAIN: &str = "it|they|she|he|sie|er|es";
/// What people mistype most when they ask.
const RIGHT: [(&str, &str); 12] = [
    ("pls", "please"),
    ("plz", "please"),
    ("plese", "please"),
    ("pleas", "please"),
    ("cna", "can"),
    ("coudl", "could"),
    ("woudl", "would"),
    ("thx", "thanks"),
    ("kanst", "kannst"),
    ("kansnt", "kannst"),
    ("k\u{f6}nntst", "k\u{f6}nntest"),
    ("bite", "bitte"),
];
/// With only such words nobody knows what it is about.
const VAGUE: &str = " fix do go on continue again help me make change try look see check test ok okay yes no hi hey hello \
    here now next same more please thanks can could you all them these those problem error bug issue wrong broken work \
    works working mach mache machen weiter hier das dies bitte hilf mir nochmal noch mal ja nein behebe repariere los \
    fehler was what why how warum wie done start stop run image picture screenshot bild ";

/// With these one only asks: a name has a word beside them that says what about.
const HOLLOW: &str = " what who whom whose how why whether should would could can may might must shall will do does did done \
    get gets got give gives given go goes went come comes let need needs want wants had be been being am were there one \
    ones all someone somebody anyone anybody everyone everybody something anything everything nothing still just only \
    really actually even ever also maybe well wer wen wem was welche welcher welches wie wo wann warum wieso weshalb soll \
    sollen sollte sollten kann k\u{f6}nnen k\u{f6}nnte muss m\u{fc}ssen darf wird werden bekommen bekommt gibt geben ";

/// These want another word too, and a cut name does not end on one: "Check my gmail for what", "The shop does".
const WAITS: &str = " what who whom whose how why whether should would could can may might must shall will do does did \
    don't doesn't didn't can't won't isn't aren't wasn't be been being am were had having no any some every each many much only ";

/// At most so many words and letters.
pub const WORDS: usize = 5;
pub const LETTERS: usize = 36;
/// A helper stands in a smaller place.
pub const HELPER: usize = 4;

/// How an agent begins to say what it does next. The longer one stands first.
const NEXT: &str = "i am going to|i'm going to|i will|i'll|i need to|i want to|i have to|we need to|we'll|let me|let us|let's|\
    time to|ich werde|ich will|ich muss|lass mich|lass uns|ich schaue mir|ich schau mir|ich sehe mir|ich gucke mir|\
    schauen wir uns|schaue ich mir|schau ich mir|werde ich|pr\u{fc}fe ich";
/// What stands before or behind that and says nothing by itself.
const STEPS: &str = "as a first step|first of all|next up|now|next|then|first|finally|also|okay|ok|alright|so|and|\
    als n\u{e4}chstes|als erstes|jetzt|nun|zuerst|zun\u{e4}chst|dann|also|und";
const SELF: &str = "i am|i'm|i|we|ich|wir";
const LAST: &str = "first|now|next|quickly|zuerst|an|kurz|jetzt";
/// The name of a step stands in one line.
const LINE: usize = 72;

/// The name of a step of a plan, in letters.
const CALLED: usize = 56;
/// A name that is cut has at least so many.
const LEAST: usize = 12;
/// Before these words a sentence has said what is done, and goes on with how and where.
const JOINS: &str = " and beside inside under with which including so because for from into as while by across through via \
    then using und neben unter mit damit weil dann f\u{fc}r ";
/// What takes back a part of what stands before it: no name ends there.
const BUT: &str = " but except unless without only until not aber au\u{df}er ohne nur bis nicht ";

const ENDS: [char; 6] = [',', ';', ':', '.', '!', '?'];

/// The first of these phrases with which `words` begins, as its number of words.
fn begins<W: AsRef<str>>(words: &[W], phrases: &str) -> Option<usize> {
    let says = |word: &str| {
        let word = word.trim_end_matches(ENDS).replace('\u{2019}', "'").to_lowercase();
        RIGHT.iter().find(|it| it.0 == word).map_or(word, |it| it.1.into())
    };
    let fits = |phrase: &str| {
        let count = phrase.split(' ').count();
        (words.len() >= count && phrase.split(' ').zip(words).all(|(a, b)| a == says(b.as_ref()))).then_some(count)
    };
    phrases.split('|').find_map(fits)
}

const OPENS: &str = "how|what|why|who|which|where|when|whether";

/// "Deep research for me on the last commit and how it came": the last commit, research.
fn work(words: &[String]) -> Option<Vec<String>> {
    let at = words.iter().take(3).position(|word| begins(&[word], WORKS).is_some())?;
    let about = &words[at + 1..];
    let about = &about[begins(about, "for me|for us").unwrap_or(0)..];
    let about = &about[begins(about, "on|about|into|of")?..];
    let about = &about[begins(about, ARTICLES).unwrap_or(0)..];
    let more = |at: &usize| about[*at] == "and" && begins(&about[at + 1..], OPENS).is_some();
    let about = &about[..(0..about.len()).find(more).unwrap_or(about.len())];
    (begins(about, OPENS).is_none() && (1..=3).contains(&about.len()))
        .then(|| [about, &[words[at].to_lowercase()]].concat())
}

/// The words of a line without quotes and lone signs, of a path only its file, and of an address its end.
fn words(line: &str) -> Vec<String> {
    let one = |word: &str| {
        let word = word.replace(['"', '\u{201c}', '\u{201d}', '\u{201e}', '\u{ab}', '\u{bb}'], "");
        let word = word.trim_start_matches(['(', '[', '{', '\'', '@']).trim_end_matches([')', ']', '}', '\'']);
        let bare = word.trim_end_matches(ENDS);
        let mut parts = bare.trim_end_matches('/').rsplit(['/', '\\']);
        let last = parts.next().unwrap_or_default();
        let short = if let Some((_, address)) = bare.split_once("://") {
            match parts.next().filter(|before| !before.is_empty()) {
                None => address.trim_end_matches('/').trim_start_matches("www.").into(),
                Some(before) if last.chars().all(|c| c.is_ascii_digit()) => format!("{before} {last}"),
                Some(_) => last.split(['?', '#']).next().unwrap_or_default().into(),
            }
        } else if last.contains('.') && !bare.contains('*') || bare.starts_with('/') && !last.is_empty() {
            last.into()
        } else {
            bare.into()
        };
        format!("{short}{}", &word[bare.len()..])
    };
    let line = line.split_whitespace().map(one).collect::<Vec<_>>().join(" ");
    line.split(' ').filter(|word| word.contains(char::is_alphanumeric)).map(Into::into).collect()
}

fn is_vague(words: &[String]) -> bool {
    let vague = |word: &String| is_small(word) || VAGUE.contains(&format!(" {} ", word.to_lowercase()));
    words.iter().map(|word| word.trim_end_matches(ENDS).into()).all(|word| vague(&word))
}

/// What one line is about: the thing first, without the asking, the first sentence of it, in at most `most` words and
/// `LETTERS` letters, less the small ones that would hang at the end.
fn about(line: &str, most: usize, given: bool) -> String {
    let all = words(line);
    let mut words = &all[..];
    while let Some(count) =
        begins(words, ASKS).or_else(|| begins(words, LOOKS).filter(|count| !is_vague(&words[*count..]))).or_else(|| {
            begins(words, BARE).filter(|count| given || *count == words.len() || words[count - 1].ends_with(':'))
        })
    {
        words = &words[count..];
    }
    if (given || words.len() < all.len()) && words.len() > 1 {
        words = &words[begins(words, ARTICLES).unwrap_or(0)..];
    }
    let stops = |word: &String| word.ends_with(ENDS);
    // "TypeError: no such file" goes on behind its first word, unless that is said again: "the till, it charges twice".
    let from = usize::from(begins(words.get(1..).unwrap_or_default(), AGAIN).is_none());
    let end = words.iter().skip(from).position(stops).map_or(words.len(), |at| at + from + 1);
    let looks = |word: &String| begins(&[word], "anschauen|ansehen|angucken").is_some();
    let (first, more) = words.split_at(end.min(words.len()));
    let first = &first[..first.len() - usize::from(first.len() > 1 && first.last().is_some_and(looks))];
    let again = begins(more, AGAIN).filter(|_| (1..=2).contains(&first.len()));
    let mut words = again.map_or_else(|| first.to_vec(), |count| [first, &more[count..]].concat());
    if again.is_some() {
        let end = words.iter().skip(first.len()).position(stops).map_or(words.len(), |at| first.len() + at + 1);
        words.truncate(end);
    }
    let done = |words: &[String], at: usize| {
        let (rest, joined) = (&words[at..], begins(&words[at..], "and|und").is_some());
        begins(rest, THANKS) == Some(rest.len())
            || at > 1 && begins(rest, THEN).is_some()
            || joined && begins(&rest[1..], ASKS).is_some()
    };
    while let Some(at) = (1..words.len()).find(|at| done(&words, *at)) {
        words.truncate(at);
    }
    // In the middle of a German sentence these only are kind.
    let mut at = 0;
    words.retain(|word| {
        at += 1;
        at == 1 || begins(&[word], "mir|bitte|mal|doch|please").is_none()
    });
    let mut words = work(&words).unwrap_or(words);
    words.iter_mut().for_each(|word| word.truncate(word.trim_end_matches(ENDS).len()));
    words.retain(|word| !word.is_empty());
    clip(&begins_large(&fit(&words, most).join(" ")), LETTERS)
}

/// The first of these that have room in a name, less the small ones that would hang at its end.
fn fit(words: &[String], most: usize) -> &[String] {
    let mut letters = 0;
    let fits = |word: &&String| {
        letters += word.chars().count() + 1;
        letters <= LETTERS + 1
    };
    // "Add where the stock comes from": one small word more ends it, and without it the sentence is broken.
    let most = most + usize::from(words.len() == most + 1 && is_small(&words[most]));
    let room = words.iter().take(most).take_while(fits).count().max(1).min(words.len());
    if room == words.len() {
        return words;
    }
    // Cut within "the image viewer" it is better without all of that.
    let whole = is_small(&words[room]) || is_small(&words[room - 1]);
    let before = words[..room].iter().rposition(|word| is_small(word)).filter(|at| !whole && *at > 1);
    let waits = |word: &String| {
        WAITS.contains(&format!(" {} ", word.to_lowercase().replace('\u{2019}', "'"))) || is_small(word)
    };
    let to = |end: usize| {
        let last = words[..end].iter().rposition(|word| !waits(word)).filter(|last| *last > 0);
        &words[..last.map_or(room, |last| last + 1)]
    };
    let short = to(before.unwrap_or(room));
    let tells = |word: &String| !is_small(word) && !HOLLOW.contains(&format!(" {} ", word.to_lowercase()));
    match words.iter().position(tells) {
        _ if short.iter().any(tells) => short,
        // "Who should get the money back": up to "get" nobody knows what it is about.
        Some(first) if first < room => to(room),
        // "What should we do about the login page" is about the login page.
        Some(first) => fit(&words[first..], most),
        None => short,
    }
}

/// What a thread is called after its first message, by the rule for all names: what it is about and the thing first, in
/// two to five words and at most `LETTERS` letters, in the person's own language. Else the first file. Nothing when all of
/// it is asking.
pub fn first_name(said: &str, files: &[String]) -> Option<String> {
    let mut files = files.iter().filter(|it| !it.starts_with(crate::ALONG));
    let file = || files.next()?.rsplit(['/', '\\']).next().map(|name| clip(name, LETTERS));
    plain_lines(said)
        .map(|line| about(&line, WORDS, false))
        .find(|name| !name.is_empty())
        .or_else(file)
        .filter(|name| !name.is_empty())
}

/// The name that a program or an agent gives, by the same rule. `most`: words. Nothing when it says nothing.
pub fn given_name(name: &str, most: usize) -> Option<String> {
    plain_lines(name).map(|line| about(&line, most, true)).find(|name| !name.is_empty())
}

/// What an agent says before it does something, as the name of that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepName {
    /// Its own sentence without "I will", in one line.
    pub name: String,
    /// All that it said beside that.
    pub rest: String,
    /// It says what it does next, and not only what it found.
    pub next: bool,
}

/// Of several sentences the last one that says what comes next, else the first. Nothing without a word in it.
pub fn step_name(text: &str) -> Option<StepName> {
    let all: Vec<_> = sentences(text).into_iter().filter_map(|at| Some((at.clone(), step(&text[at])?))).collect();
    let (at, (whole, next)) = all.iter().rfind(|it| it.1.1).or(all.first())?;
    let name = clip(whole, LINE);
    // What had no room goes on under it.
    let more = name
        .strip_suffix('\u{2026}')
        .and_then(|cut| whole.strip_prefix(cut))
        .map(|more| format!("\u{2026} {}", more.trim()));
    let around = [more.as_deref().unwrap_or_default(), text[..at.start].trim(), text[at.end..].trim()];
    let rest = around.iter().filter(|it| !it.is_empty()).copied().collect::<Vec<_>>();
    // Two halves of one line stay on it.
    let gap = if text[..at.start].trim_end_matches(' ').ends_with('\n') || text[at.end..].starts_with('\n') {
        "\n\n"
    } else {
        " "
    };
    Some(StepName { name, rest: rest.join(gap), next: *next })
}

/// So many letters have room in the one line of a heading.
const HEADS: usize = 80;

/// Where the last paragraph of a text begins, when it can be the heading of what comes after it: one sentence, or a few that stand in
/// one line together, in plain words and with nothing behind them. No line of a list, of a table or of code, and no title. A
/// paragraph is one thing: a longer one is no heading, and never only the end of it.
pub fn heads_what_comes(text: &str) -> Option<usize> {
    let text = text.trim_end();
    let at = sentences(text).pop().filter(|at| at.end == text.len())?;
    let line = &text[text[..at.start].rfind('\n').map_or(0, |at| at + 1)..];
    let number = line.trim_start().trim_start_matches(|c: char| c.is_ascii_digit());
    let marks = ['-', '*', '+', '#', '|', '>', '<', '$'];
    let bold = line.trim_start().starts_with("**");
    let listed = number.len() < line.trim_start().len() && number.starts_with(['.', ')']);
    if listed || line.starts_with("    ") || !bold && line.trim_start().starts_with(marks) {
        return None;
    }
    let begins = |from: usize| from + text[from..].len() - text[from..].trim_start().len();
    let paragraph = begins(text.rfind("\n\n").unwrap_or(0));
    let alone = begins(at.start) == paragraph;
    let short = !text[paragraph..].contains('\n') && text[paragraph..].chars().count() <= HEADS;
    (alone || short).then_some(paragraph)
}

/// The first sentence of a text, without its marks, and what stands behind it.
pub fn first_sentence(text: &str) -> Option<(String, &str)> {
    let first = sentences(text).into_iter().next()?;
    let rest = &text[first.end..];
    Some((plain_line(&text[first]).trim_end_matches(['.', ':']).to_owned(), rest)).filter(|it| !it.0.is_empty())
}

/// One sentence without how it begins, and whether it says what comes next.
fn step(sentence: &str) -> Option<(String, bool)> {
    let line = plain_line(sentence);
    let all: Vec<_> = line.split_whitespace().collect();
    let (mut words, mut next) = (&all[..], false);
    loop {
        let leads = begins(words, NEXT).inspect(|_| next = true).or_else(|| begins(words, STEPS));
        // "Good, now let me run them": the first word is only kind.
        let kind = || {
            (words.first()?.ends_with(',')
                && begins(&words[1..], NEXT).or_else(|| begins(&words[1..], STEPS)).is_some())
            .then_some(1)
        };
        let Some(count) = leads.or_else(kind).filter(|count| *count < words.len()) else { break };
        words = &words[count..];
    }
    if !next && let Some(count) = begins(words, SELF).filter(|count| *count < words.len()) {
        words = &words[count..];
    }
    while next && words.len() > 2 && begins(&words[words.len() - 1..], LAST).is_some() {
        words = &words[..words.len() - 1];
    }
    let name = words.join(" ");
    let name = begins_large(name.trim_end_matches(ENDS).trim_end_matches('\u{2026}'));
    name.contains(char::is_alphanumeric).then_some((name, next))
}

/// Where each sentence stands, but for those in a block of code.
fn sentences(text: &str) -> Vec<std::ops::Range<usize>> {
    let (mut all, mut from, mut code) = (vec![], 0, false);
    for line in text.split_inclusive('\n') {
        let to = from + line.len();
        if line.trim_start().starts_with("```") {
            code = !code;
        } else if !code {
            let mut start = from;
            for (at, c) in line.char_indices() {
                let rest = &line[at + c.len_utf8()..];
                let ends =
                    ".!?".contains(c) && rest.starts_with(' ') && !rest.trim_start().starts_with(char::is_lowercase);
                if ends {
                    all.push(start..from + at + 1);
                    start = from + at + 1;
                }
            }
            all.push(start..from + line.trim_end().len().max(start - from));
        }
        from = to;
    }
    all.retain(|at| text[at.clone()].contains(char::is_alphanumeric));
    all
}

/// What a step of a plan is called: its first line, when that is short, else the first thing that it says, without what
/// stands in brackets. Marks are gone, and of a path stands only the file.
pub fn called(words: &str) -> String {
    let line = short_line(words);
    if line.chars().count() <= CALLED {
        return line;
    }
    let line = without_brackets(&line);
    let (mut strong, mut weak, mut letters) = (None, None, 0);
    for (at, word) in line.split(' ').map(|word| (word.as_ptr() as usize - line.as_ptr() as usize, word)) {
        let is = |all: &str, word: &str| all.contains(&format!(" {} ", word.to_lowercase()));
        if letters >= LEAST && is(JOINS, word) {
            weak = Some(at);
        }
        letters += word.chars().count() + 1;
        if letters > CALLED + 1 {
            break;
        }
        let end = at + word.len();
        let takes_back = line[end..].split_whitespace().next().is_some_and(|next| is(BUT, next));
        if letters > LEAST && !takes_back {
            match word.chars().next_back() {
                Some('.' | ':' | ';' | '!' | '?') => {
                    strong = Some(end);
                    break;
                }
                Some(',') => weak = Some(end),
                _ if ["-", "\u{2013}", "\u{2014}"].contains(&word) => weak = Some(at),
                _ => {}
            }
        }
    }
    let cut = strong.or(weak).map(|end| line[..end].trim_end().trim_end_matches(ENDS));
    cut.map_or_else(|| clip(line.trim_end_matches(['.', ':']), CALLED), Into::into)
}

/// The same for a row that fades out where it ends: what would be cut in the middle stands there whole.
pub fn called_in_a_row(words: &str) -> String {
    let name = called(words);
    if name.ends_with('\u{2026}') { short_line(words) } else { name }
}

fn short_line(words: &str) -> String {
    plain_line(words).split_whitespace().map(short_path).collect::<Vec<_>>().join(" ")
}

/// Of a path its file, without the lines in it, and of an address its site. Other words stay as they are.
fn short_path(word: &str) -> String {
    let open = word.len() - word.trim_start_matches(['(', '[', '"', '\'', '\u{201c}']).len();
    let (before, path) = word.split_at(open);
    if let Some((_, address)) = path.split_once("://") {
        return format!(
            "{before}{}",
            address.trim_start_matches("www.").split(['/', '?', '#']).next().unwrap_or_default()
        );
    }
    let last = own_name(path);
    let parts = path.matches(['/', '\\']).count();
    let is_file = last.trim_end_matches(ENDS).contains('.');
    if !is_file && (parts < 4 || !path.starts_with(['/', '~'])) {
        return word.into();
    }
    let lines = |at: &usize| last[*at + 1..].starts_with(|c: char| c.is_ascii_digit());
    let Some(at) = last.find(':').filter(|at| last[..*at].contains('.') && lines(at)) else {
        return format!("{before}{last}");
    };
    let rest = last[at + 1..].trim_start_matches(|c: char| c.is_ascii_digit() || "-:".contains(c));
    format!("{before}{}{rest}", &last[..at])
}

fn without_brackets(line: &str) -> String {
    let (mut said, mut deep) = (String::new(), 0_usize);
    for c in line.chars() {
        match c {
            '(' => deep += 1,
            ')' if deep > 0 => deep -= 1,
            c if deep == 0 => {
                // "desk (the old one), and": nothing stands between a word and its comma.
                if (ENDS.contains(&c) || c == ' ') && said.ends_with(' ') {
                    said.pop();
                }
                said.push(c);
            }
            _ => {}
        }
    }
    // One that never closes takes nothing with it.
    if deep > 0 || said.trim().is_empty() { line.into() } else { said.trim().into() }
}

/// These first words do not say what it is about: "fix this", "continue", or only a picture.
pub fn says_nothing(said: &str) -> bool {
    plain_lines(said).all(|line| is_vague(&words(&line)))
}

/// A command, or whatever else is said, with each file in it by its own name: nobody reads the folders on the way there.
pub fn by_name(text: &str) -> String {
    let (mut said, mut rest) = (String::new(), text);
    while let Some(first) = rest.chars().next() {
        let before = said.chars().next_back();
        let drive = rest.as_bytes().get(1..3).is_some_and(|it| it[0] == b':' && b"/\\".contains(&it[1]));
        let begins = before.is_none_or(|it| it.is_whitespace() || "'\"=(".contains(it))
            && (drive || rest.starts_with(['/', '~']));
        if !begins {
            said.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        }
        // In quotes a space is a part of it.
        let quote = before.filter(|it| "'\"".contains(*it));
        let ends = |c: char| quote.map_or_else(|| c.is_whitespace() || "'\"|&;<>()".contains(c), |quote| c == quote);
        let (path, more) = rest.split_at(rest.find(ends).unwrap_or(rest.len()));
        let long = path.matches(['/', '\\']).count() > 2 || drive;
        said.push_str(if long { own_name(path) } else { path });
        rest = more;
    }
    said
}

/// Of a path the last part.
pub fn own_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or(path)
}

/// The first line of a command with something in it, without the step into its folder that agents write before most of them.
/// What only tells where it is done and where its words go is left out: `git -C <path>`, `2>&1`, `> x.log`.
pub fn command(text: &str) -> String {
    let (line, _) = redirects(first_command(text));
    let (mut said, mut rest, mut quote, mut tool) = (String::new(), &*line, None, false);
    while let Some(first) = rest.chars().next() {
        if tool
            && quote.is_none()
            && let Some(path) = rest.strip_prefix("-C ")
        {
            // In quotes a space is a part of it.
            let end = match path.chars().next() {
                Some(open @ ('"' | '\'')) => path[1..].find(open).map(|at| at + 2),
                _ => path.find(' '),
            };
            rest = end.map_or("", |at| path[at..].trim_start());
            continue;
        }
        match quote {
            Some(open) if first == open => quote = None,
            None if first == '"' || first == '\'' => quote = Some(first),
            _ => {}
        }
        said.push(first);
        rest = &rest[first.len_utf8()..];
        tool = first == ' '
            && ["git", "make", "pnpm", "ninja"].contains(&said.split_whitespace().next_back().unwrap_or(""));
    }
    by_name(said.trim_end())
}

fn first_command(text: &str) -> &str {
    let mut line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    while let Some((step, rest)) =
        line.strip_prefix("cd ").and_then(|it| it.split_once("&&").or_else(|| it.split_once(';')))
    {
        if step.contains('|') || rest.trim().is_empty() {
            break;
        }
        line = rest.trim();
    }
    line
}

/// The file that a command says it writes what it prints into, as the command says it.
pub fn prints_into(command: &str) -> Option<String> {
    redirects(command.trim()).1
}

/// A command without the words that send what it prints into a log or nowhere, and the last file that it goes to. One that
/// writes a file of the project keeps saying so.
fn redirects(line: &str) -> (String, Option<String>) {
    let (mut said, mut file, mut quote, mut rest) = (String::new(), None, None, line);
    while let Some(first) = rest.chars().next() {
        let begins = quote.is_none() && said.chars().next_back().is_none_or(char::is_whitespace);
        if begins && let Some((to, after)) = redirect(rest) {
            let log = to.starts_with('&')
                || ["/dev/null", "NUL"].contains(&to)
                || to.ends_with(".log")
                || ["/tmp/", "/var/folders/", "/Temp/", "\\Temp\\"].iter().any(|it| to.contains(it));
            if !to.starts_with('&') && !rest.starts_with('2') && !["/dev/null", "NUL"].contains(&to) {
                file = Some(to.to_owned());
            }
            if log {
                rest = after.trim_start();
            } else {
                said.push_str(&rest[..rest.len() - after.len()]);
                rest = after;
            }
            continue;
        }
        match quote {
            Some(open) if first == open => quote = None,
            None if first == '"' || first == '\'' => quote = Some(first),
            _ => {}
        }
        said.push(first);
        rest = &rest[first.len_utf8()..];
    }
    (said.trim_end().into(), file)
}

/// "> a.log", ">> a.log", "2>&1", "&> a.log": where to, and what stands behind it.
fn redirect(text: &str) -> Option<(&str, &str)> {
    let to = text.strip_prefix(['1', '2', '&']).unwrap_or(text).strip_prefix('>')?;
    let to = to.strip_prefix('>').unwrap_or(to);
    if to.starts_with('&') {
        return Some(to.split_at(to.find(char::is_whitespace).unwrap_or(to.len())));
    }
    let to = to.trim_start();
    if let Some(open) = to.chars().next().filter(|it| "'\"".contains(*it)) {
        return to[1..].split_once(open).filter(|it| !it.0.is_empty());
    }
    let end = to.find(|c: char| c.is_whitespace() || "|&;<>()".contains(c)).unwrap_or(to.len());
    (end > 0).then(|| to.split_at(end))
}

/// A helper within a program hears only the session that asked it. So the session gets the words, once for all that they are
/// for, with whose they are.
pub fn for_helpers(names: &[&str], works: bool, text: &str) -> String {
    let all = names.join(BETWEEN);
    match (works, names.len()) {
        (true, ..=1) => format!("{TO_ONE}{all}\": {text}"),
        (true, _) => format!("{TO_EACH}{all}\": {text}"),
        (false, ..=1) => format!("{OF_ONE}{all}{ONE_DONE}{text}"),
        (false, _) => format!("{OF_EACH}{all}{EACH_DONE}{text}"),
    }
}

/// One that did not get to its end, or that the person stopped, is to go on. Its session alone can do that.
pub fn starts_again(name: &str, failed: bool) -> String {
    if failed { format!("{FAILED}{name}{STARTS_AGAIN}") } else { format!("{STOPPED}{name}{GOES_ON}") }
}

const TO_ONE: &str = "Pass this on to your helper \"";
const TO_EACH: &str = "Pass this on to each of your helpers, \"";
const OF_ONE: &str = "About your helper \"";
const OF_EACH: &str = "About your helpers \"";
const ONE_DONE: &str = "\", which is done: ";
const EACH_DONE: &str = "\", which are done: ";
const FAILED: &str = "Your helper \"";
const STARTS_AGAIN: &str = "\" did not get to its end. Start it again with the same job.";
const STOPPED: &str = "I stopped your helper \"";
const GOES_ON: &str = "\". Let it go on from where it was.";
const BETWEEN: &str = "\", \"";

/// Whom such a message is for as long as they work, and the words.
pub fn passes_on(message: &str) -> Option<(Vec<&str>, &str)> {
    let (names, text) = message.strip_prefix(TO_ONE).or_else(|| message.strip_prefix(TO_EACH))?.split_once("\": ")?;
    Some((names.split(BETWEEN).collect(), text))
}

/// Any message about who helps that was written for the person: whom it is for, and what they said or pressed. Only the
/// session needs the rest of it.
pub fn to_helpers(message: &str) -> Option<(Vec<&str>, &str)> {
    let about = |begins, then| message.strip_prefix(begins).and_then(|it: &str| it.split_once(then));
    let pressed = |begins, ends| message.strip_prefix(begins).and_then(|it: &str| it.strip_suffix(ends));
    let done = || {
        about(OF_ONE, ONE_DONE)
            .or_else(|| about(OF_EACH, EACH_DONE))
            .map(|(names, text)| (names.split(BETWEEN).collect(), text))
    };
    let again = || pressed(FAILED, STARTS_AGAIN).map(|name| (vec![name], "Try again"));
    passes_on(message)
        .or_else(done)
        .or_else(again)
        .or_else(|| pressed(STOPPED, GOES_ON).map(|name| (vec![name], "Go on")))
}

/// What a person wrote of a message. Nothing, where they only pressed "Try again" or "Go on".
pub fn own_words(message: &str) -> &str {
    to_helpers(message).map_or(message, |(_, text)| if message.ends_with(text) { text } else { "" })
}

/// How orders begin that first say who one is and where.
const IS_WHO: &str = "you are|you're|you will be|act as|your role|context|background|working in|we are|this is|the repo|the project|\
    the codebase|repo|repository|project|important|note|do not|don't|never";
/// And before what there is to do.
const IS_TOLD: &str = "your task is to|your job is to|your goal is to|the task is to|the goal is to|the task|your task|task|goal|\
    find out|figure out|i want you to|i need you to|please|carefully|now";
/// So many words of a name say something. The small ones between them do not count.
const TELLING: usize = 4;
const NAME: usize = 44;
/// And of all that it is for so many letters.
const WHOLE: usize = 200;

/// What a helper is for, all of it: the words that its program sends for it, else what its order is about, without who it is
/// told to be, folders and marks. `short_job` makes the name of it.
pub fn job(about: &str, order: &str) -> String {
    let of = |text: &str| {
        let lines: Vec<_> = plain_lines(text).collect();
        let sentences: Vec<Vec<&str>> = lines
            .iter()
            .flat_map(|line| line.split_inclusive(". "))
            .map(|it| it.split_whitespace().collect())
            .collect();
        let tells = |it: &&Vec<&str>| {
            begins(it, IS_WHO).is_none()
                && begins(it, IS_TOLD) != Some(it.len())
                && it.iter().any(|word| word.contains(char::is_alphabetic))
        };
        let words = sentences.iter().find(tells).or(sentences.first())?;
        whole_job(words)
    };
    of(about).or_else(|| of(order)).unwrap_or_else(|| "Helper".into())
}

/// The same in the few words of a name. It never ends in the middle of a word, and without three dots: `whole` stands under the pointer.
pub fn short_job(whole: &str) -> String {
    let telling = |words: &[&str]| words.iter().filter(|word| !is_small(word)).count();
    let fits = |words: &[&str]| telling(words) <= TELLING && words.join(" ").chars().count() <= NAME;
    let mut short: Vec<&str> = whole.split_whitespace().collect();
    if fits(&short) {
        return whole.into();
    }
    if let Some(at) =
        short.iter().position(|word| ["and", "then", "so"].contains(word)).filter(|at| telling(&short[..*at]) > 1)
    {
        short.truncate(at);
    }
    while short.len() > 1 && (!fits(&short) || short.last().is_some_and(|it| is_small(it))) {
        short.pop();
    }
    short.join(" ")
}

fn whole_job(mut words: &[&str]) -> Option<String> {
    while let Some(count) = begins(words, IS_TOLD).or_else(|| begins(words, ASKS)).filter(|count| *count < words.len())
    {
        words = &words[count..];
    }
    let path = |word: &str| {
        word.starts_with(['/', '~', '\\']) || word.contains(":\\") || word.contains('/') && !word.contains("//")
    };
    // `read_package`: some programs only have such a name.
    let parts: Vec<&str> = match words {
        [one] if !one.contains(['.', '/']) => one.split(['_', '-']).collect(),
        _ => words.to_vec(),
    };
    let mut short: Vec<&str> = vec![];
    for word in parts {
        let word = word.trim_matches(|c: char| "\"'()[]{}<>“”".contains(c));
        let ends = word.ends_with([',', ';', '.', ':', '!', '?']);
        let bare = word.trim_end_matches([',', ';', '.', ':', '!', '?']);
        if path(bare) {
            // A file says what it is about, the way to a folder does not.
            let own = own_name(bare);
            if own.contains('.') {
                short.push(own);
            } else {
                while short.last().is_some_and(|it| is_small(it)) {
                    short.pop();
                }
            }
        } else if !bare.is_empty() {
            short.push(bare);
        }
        if ends && short.len() > 1 {
            break;
        }
    }
    while short.len() > 1 && short.last().is_some_and(|it| is_small(it)) {
        short.pop();
    }
    // One long word is no name of anything.
    short.first().filter(|it| it.chars().count() <= NAME)?;
    Some(clip(&begins_large(&short.join(" ")), WHOLE)).filter(|it| !it.is_empty())
}

/// A model that no list has a name for, by its id: "claude-opus-5-6[1m]" is "Opus 5.6", "gpt-6.2-sol" is "GPT-6.2 Sol".
pub fn model_name(id: &str) -> String {
    let id = id.split('[').next().unwrap_or(id);
    let id = id.rsplit('/').next().unwrap_or(id);
    let id = id.strip_prefix("claude-").unwrap_or(id);
    let number = |it: &str| it.starts_with(|c: char| c.is_ascii_digit());
    let mut name = String::new();
    let mut before = "";
    for part in id.split('-').filter(|it| !(it.len() == 8 && it.bytes().all(|b| b.is_ascii_digit()))) {
        let between = match before {
            "" => "",
            "gpt" => "-",
            it if number(it) && number(part) => ".",
            _ => " ",
        };
        name.push_str(between);
        name.push_str(&if part == "gpt" { "GPT".into() } else { capital(part) });
        before = part;
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_called_by_the_first_thing_it_says() {
        for (words, name) in [
            // Short ones stay as they were written.
            ("Tell everybody", "Tell everybody"),
            ("Read a, b and c, then `write` it down", "Read a, b and c, then write it down"),
            (
                "Bring the till over\nAll of `old/` goes, and nothing else, however long this is and whatever stands in it.",
                "Bring the till over",
            ),
            (
                "Add the harbour shop's web counter (`counter/serve.mjs`) beside `desk` (Rust `till-core`) and `web+shop` inside `/srv/bakery/product/tills/counter/bench/` (`counters.py`), equalize prices",
                "Add the harbour shop's web counter beside desk",
            ),
            (
                "Extend `till-core` receipt v2 (`dev/bakery/run.rs:157-274`) under `books/proposals/03-receipts.md:44-55`'s `price_decision` parent, emitting `{drawer, query}` pairs",
                "Extend till-core receipt v2",
            ),
            (
                "Close the Contract 08 (`08-counter-tools.md`) gap on `till-core` (`core/next` already has `/v1/describe`): add batched `ask`, unified `open`",
                "Close the Contract 08 gap on till-core",
            ),
            ("Mend `/srv/bakery/product/tills/run.rs:12-40`", "Mend run.rs"),
            ("Look at https://shop.example.com/admin/hours?view=all", "Look at shop.example.com"),
            // What takes back a part of it is not left out in silence.
            (
                "Delete all the old receipts, except those of the harbour shop that the tax office still has to see this year",
                "Delete all the old receipts, except those of the\u{2026}",
            ),
            (
                "Open (and this never closes the shop on Sundays and all the other days there are",
                "Open (and this never closes the shop on Sundays",
            ),
            ("Th\u{ea}m gi\u{1edd}", "Th\u{ea}m gi\u{1edd}"),
            ("", ""),
        ] {
            assert_eq!(called(words), name, "{words}");
        }
        let long = "\u{627}\u{641}\u{62a}\u{62d} ".repeat(40);
        assert!(called(&long).chars().count() <= CALLED + 1);
        for odd in [
            "()",
            "(",
            ")))",
            "`",
            "``````",
            "/",
            "://",
            ":1",
            "a:1-2",
            "\u{2014}".repeat(90).as_str(),
            "x".repeat(300).as_str(),
            ". ".repeat(60).as_str(),
        ] {
            assert!(called(odd).chars().count() <= CALLED + 1, "{odd}");
        }
    }

    /// A row fades where it ends, and three dots before that say the same twice.
    #[test]
    fn in_a_row_a_name_that_would_be_cut_is_whole() {
        let long = "Delete all the old receipts, except those of the harbour shop that the tax office still has to see";
        assert!(called(long).ends_with('\u{2026}'));
        assert_eq!(called_in_a_row(&format!("{long}\n- and tell them")), long);
        let ends = "Run the tests of the counter with the card terminal switched off and look at the drawer";
        assert_eq!(called_in_a_row(ends), called(ends));
    }

    #[test]
    fn what_is_for_a_helper_is_told_apart_from_what_the_person_said() {
        for (names, works) in [
            (vec!["Till"], true),
            (vec!["Till"], false),
            (vec!["Till", "Prices"], true),
            (vec!["Till", "Prices"], false),
        ] {
            let message = for_helpers(&names, works, "Leave out: the \"tea\"");
            assert_eq!(to_helpers(&message), Some((names, "Leave out: the \"tea\"")), "{message}");
            assert_eq!(own_words(&message), "Leave out: the \"tea\"");
        }
        for (failed, says) in [(true, "Try again"), (false, "Go on")] {
            let message = starts_again("Till", failed);
            assert_eq!((to_helpers(&message), own_words(&message)), (Some((vec!["Till"], says)), ""));
        }
        for own in ["Your helper \"Till\" is slow.", "About your helper: is it done?", "Pass this on to Till: no tea"] {
            assert_eq!((to_helpers(own), own_words(own)), (None, own));
        }
    }

    #[test]
    fn a_helper_is_called_by_what_it_is_for() {
        for (about, order, name) in [
            ("Check the prices", "You are a reader.", "Check the prices"),
            ("read_package", "", "Read package"),
            (
                "",
                "You are an expert reviewer working in /Users/me/shop. Read src/pay.rs and tell me whether a payment can be made twice.\n\n## Rules",
                "Read pay.rs",
            ),
            (
                "",
                "# Task\n\nYour task is to find every use of `old_name` in /work/shop/src.",
                "Find every use of old_name",
            ),
            (
                "Find out why the tests of the till are slow and say what to do about it",
                "",
                "Why the tests of the till are slow",
            ),
            (
                "",
                "Context: the shop is a small one.\n\nPlease write the new hours into site/index.html.",
                "Write the new hours into index.html",
            ),
            ("", "/Users/me/shop", "Helper"),
            ("", "", "Helper"),
        ] {
            assert_eq!(short_job(&job(about, order)), name, "{about:?} {order:?}");
        }
        assert_eq!(
            job("Find out why the tests of the till are slow and say what to do", ""),
            "Why the tests of the till are slow and say what to do"
        );
        let long = short_job(&job(
            "",
            "Investigate interoperability characteristics of internationalization infrastructure everywhere",
        ));
        assert!(
            long.chars().count() <= NAME && "Investigate interoperability characteristics".starts_with(&long),
            "{long}"
        );
    }

    #[test]
    fn a_command_is_said_without_the_way_to_its_folder() {
        assert_eq!(command("cd /Users/me/shop && python3 tools/check.py --all"), "python3 tools/check.py --all");
        assert_eq!(command("\ncd /a/b/c; cd d && cat /Users/me/shop/data/x.csv | head"), "cat x.csv | head");
        let plain = [
            ("cd /a/b && git -C /a/b/c show pr/16:a.ts > /tmp/a.log 2>&1", "git show pr/16:a.ts"),
            ("npm test 2>/dev/null | tail -5 >>out.log", "npm test | tail -5"),
            ("git -C '/a/my shop' log &> all.log && make -C sub all", "git log && make all"),
            // What it is there for stays.
            ("grep -C 3 'a > b.log' x.ts", "grep -C 3 'a > b.log' x.ts"),
            ("cat a.ts > b.ts", "cat a.ts > b.ts"),
        ];
        plain.iter().for_each(|(all, says)| assert_eq!(command(all), *says));
        assert_eq!((command("cd /a/b/c"), command("ls")), ("cd c".into(), "ls".into()));
    }

    #[test]
    fn a_command_is_said_without_where_its_log_goes() {
        for (said, short, file) in [
            (
                "npm test --prefix harness > /tmp/bakery/pi1.log 2>&1",
                "npm test --prefix harness",
                Some("/tmp/bakery/pi1.log"),
            ),
            ("cargo build >> 'my build.log' && ls", "cargo build && ls", Some("my build.log")),
            ("make 2>/dev/null | head", "make | head", None),
            ("make &> /tmp/a/b/c", "make", Some("/tmp/a/b/c")),
            ("echo hi > notes.md", "echo hi > notes.md", Some("notes.md")),
            ("grep '> /tmp/a' x", "grep '> /tmp/a' x", None),
            ("awk $1->2", "awk $1->2", None),
            ("tee >(cat) >", "tee >(cat) >", None),
        ] {
            assert_eq!((&*command(said), prints_into(said).as_deref()), (short, file), "{said}");
        }
    }

    #[test]
    fn a_model_is_named_by_its_id() {
        for (id, says) in [
            ("claude-opus-5-6[1m]", "Opus 5.6"),
            ("claude-haiku-5-5-20260801", "Haiku 5.5"),
            ("gpt-6.2-sol", "GPT-6.2 Sol"),
            ("ollama/qwen4", "Qwen4"),
        ] {
            assert_eq!(model_name(id), says);
        }
    }

    #[test]
    fn a_step_has_the_name_that_the_agent_gave_it() {
        for (said, name, rest) in [
            ("I will look at where the order is sent first.", "Look at where the order is sent", ""),
            (
                "The tests call it twice. Let me check the reader before I change it.",
                "Check the reader before I change it",
                "The tests call it twice.",
            ),
            ("Now I'll run all tests:", "Run all tests", ""),
            ("Now let me count a press once.\n\n- one\n- two", "Count a press once", "- one\n- two"),
            ("Ich schaue mir die Tests an.", "Die Tests", ""),
            ("Jetzt werde ich die Preise pr\u{fc}fen.", "Die Preise pr\u{fc}fen", ""),
            ("Now the tests pass.", "The tests pass", ""),
            ("I found it in `pay.ts`, e.g. twice.", "Found it in pay.ts, e.g. twice", ""),
            ("checkout.ts calls it", "checkout.ts calls it", ""),
            ("Good, now let me run them.", "Run them", ""),
            ("Okay.", "Okay", ""),
        ] {
            let it = step_name(said).unwrap();
            assert_eq!((&*it.name, &*it.rest), (name, rest), "{said}");
        }
        assert_eq!(step_name(" \n```\nlet a = 1;\n```"), None);
        let long = format!("Let me look at {}and the end.", "one more file ".repeat(9));
        let it = step_name(&long).unwrap();
        assert!(it.name.chars().count() <= LINE + 1 && it.name.ends_with('\u{2026}'), "{it:?}");
        assert!(it.rest.starts_with("\u{2026} ") && it.rest.ends_with("and the end"), "{it:?}");
    }
}
