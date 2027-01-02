//! Which sentence of an answer rests on which page, by the links that its agent put there: `[1](https://...)`, or a word that
//! leads to it. Nothing is guessed: a page that no sentence links to has none.

use nova_model::sources::{self, Page, Read};

use crate::sources::{Source, bare, list, number};

/// One line of the list, as the answer has it.
pub struct Cited<'a> {
    /// The number that the answer uses for it, else the next one that is free.
    pub n: u32,
    /// The answer uses this number.
    pub numbered: bool,
    pub page: Source<'a>,
    /// Its address as the answer has it, which can lead to one place in the page.
    pub to: &'a str,
    /// What the answer says with it, in the order in which that stands there.
    pub says: Vec<String>,
    /// The answer has a number for it, and nobody saw that it was read.
    pub only_named: bool,
}

/// A link to a page on the web.
struct Cite {
    n: Option<u32>,
    to: String,
    says: Option<String>,
}

/// An answer, and the links that are in it.
pub struct Cites {
    answer: String,
    cites: Vec<Cite>,
}

impl Cites {
    pub fn of(answer: String) -> Self {
        Self { cites: cites(&answer), answer }
    }
}

/// All pages of the list, and behind them those that the answer has a number for, by these numbers.
pub fn cited<'a>(read: &'a Read, cites: &'a Cites) -> Vec<Cited<'a>> {
    let Cites { answer, cites } = cites;
    let mut used = vec![];
    let mut all: Vec<(Option<u32>, Cited)> = vec![];
    for page in list(read) {
        let its = its(&page);
        let own: Vec<_> = cites.iter().filter(|it| its.contains(&sources::is(&it.to))).collect();
        let marks = named(answer, &page);
        let n = own.iter().find_map(|it| it.n).or(marks.first().map(|it| it.0)).filter(|n| !used.contains(n));
        used.extend(n);
        // One that leads to a place in the page says more than one that leads to its top.
        let to = own.iter().find(|it| it.to.contains('#')).or(own.first()).map_or(page.address, |it| &*it.to);
        let mut says: Vec<String> = vec![];
        for it in own.into_iter().filter_map(|it| it.says.clone()).chain(marks.into_iter().filter_map(|it| it.1)) {
            if it != page.name && !says.contains(&it) {
                says.push(it);
            }
        }
        all.push((n, Cited { n: 0, numbered: n.is_some(), to, page, says, only_named: false }));
    }
    for it in cites.iter().filter(|it| it.n.is_some()) {
        let is = sources::is(&it.to);
        if let Some(there) = all.iter_mut().find(|all| all.1.only_named && sources::is(all.1.to) == is) {
            there.1.says.extend(it.says.clone());
        } else if !all.iter().any(|all| its(&all.1.page).contains(&is))
            && !read.pages.iter().any(|it| sources::is(&it.address) == is)
        {
            let n = it.n.filter(|n| !used.contains(n));
            used.extend(n);
            let page =
                Source { address: &it.to, name: bare(&it.to), site: sources::host(&it.to), page: None, copies: vec![] };
            let says = it.says.iter().cloned().collect();
            all.push((n, Cited { n: 0, numbered: n.is_some(), to: &it.to, page, says, only_named: true }));
        }
    }
    let mut free = (1..).filter(|n| !used.contains(n));
    let mut all: Vec<_> =
        all.into_iter().map(|(n, it)| Cited { n: n.or_else(|| free.next()).unwrap_or(0), ..it }).collect();
    all.sort_by_key(|it| it.n);
    all
}

/// The page and those that have its text: a link to any of them is one to it.
fn its(page: &Source) -> Vec<String> {
    let copies = page.copies.iter().map(|it| &*it.address);
    std::iter::once(page.address).chain(copies).map(sources::is).collect()
}

/// Where the answer names it by its number in the session, `[s3]`.
fn named(answer: &str, page: &Source) -> Vec<(u32, Option<String>)> {
    let Some(Page { n, .. }) = page.page else { return vec![] };
    if !sources::marks(answer).iter().any(|it| it.all().any(|it| it == *n)) {
        return vec![];
    }
    let of = |block: String| {
        let marks = sources::marks(&block);
        let at: Vec<_> = marks.iter().filter(|it| it.all().any(|it| it == *n)).map(|it| it.at.start).collect();
        at.into_iter().map(|at| (*n, sentence(&block, block[..at].trim_end().len()))).collect::<Vec<_>>()
    };
    blocks(answer).into_iter().flat_map(|it| of(plain(&it, &mut vec![]))).collect()
}

fn cites(answer: &str) -> Vec<Cite> {
    let mut all = vec![];
    for block in blocks(answer) {
        let mut links = vec![];
        let text = plain(&block, &mut links);
        for Link { at, words, to } in links {
            let n = number(&words).and_then(|it| it.parse().ok());
            let says = sentence(&text, at).filter(|it| n.is_some() || says_more(it, &words));
            all.push(Cite { n, to, says });
        }
    }
    all
}

/// A name alone is no sentence: in a list of links at the end nothing rests on them.
fn says_more(sentence: &str, link: &str) -> bool {
    sentence.replacen(link, " ", 1).split_whitespace().filter(|it| it.contains(char::is_alphanumeric)).count() > 1
}

/// What stands together in a text: a paragraph, one line of a list, a row of a table. Code says nothing of a page.
fn blocks(text: &str) -> Vec<String> {
    let (mut all, mut goes_on, mut fence) = (vec![], false, None);
    for line in text.lines() {
        let line = line.trim();
        let sign = ["```", "~~~"].into_iter().find(|it| line.starts_with(it));
        if sign.is_some() && (fence.is_none() || fence == sign) {
            (fence, goes_on) = (if fence.is_none() { sign } else { None }, false);
            continue;
        }
        if fence.is_some() || line.is_empty() || line.chars().all(|it| "|-:=* _".contains(it)) {
            goes_on = false;
            continue;
        }
        let line = line.trim_start_matches(['>', ' ']);
        if line.starts_with('|') {
            let cells = line.trim_matches('|').split('|').map(str::trim).filter(|it| !it.is_empty());
            all.push(cells.collect::<Vec<_>>().join(", "));
            goes_on = false;
            continue;
        }
        let (words, begins) = item(line);
        match all.last_mut().filter(|_| goes_on && !begins) {
            Some(last) => *last += &format!(" {words}"),
            None => all.push(words.to_owned()),
        }
        goes_on = !line.starts_with('#');
    }
    all
}

/// Without what makes it a line of a list or a head, and whether it is one.
fn item(line: &str) -> (&str, bool) {
    let head = line.trim_start_matches('#');
    if head.len() < line.len() && head.starts_with(' ') {
        return (head.trim(), true);
    }
    let digits = line.trim_start_matches(|it: char| it.is_ascii_digit());
    let rest =
        if digits.len() < line.len() { digits.strip_prefix(['.', ')']) } else { line.strip_prefix(['-', '*', '+']) };
    rest.and_then(|it| it.strip_prefix(' ')).map_or((line, false), |it| (it.trim(), true))
}

struct Link {
    /// Where its words begin. A number stands behind what it is for and is no part of the words.
    at: usize,
    words: String,
    to: String,
}

/// The words as a person reads them, and the links to the web in them.
fn plain(text: &str, links: &mut Vec<Link>) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(c) = rest.chars().next() {
        let before = out.chars().last();
        let after = rest[c.len_utf8()..].chars().next();
        match c {
            '\\' if after.is_some_and(|it| it.is_ascii_punctuation()) => {
                out.extend(after);
                rest = &rest[2..];
                continue;
            }
            '`' => {
                let run = &rest[..rest.len() - rest.trim_start_matches('`').len()];
                let inner = &rest[run.len()..];
                if let Some(end) = inner.find(run) {
                    out += inner[..end].trim();
                    rest = &inner[end + run.len()..];
                    continue;
                }
            }
            '[' | '!' if c == '[' || after == Some('[') => {
                let picture = c == '!';
                if let Some((words, to, more)) = link(&rest[usize::from(picture)..]) {
                    rest = more;
                    if picture {
                        continue;
                    }
                    let words = plain(words, &mut vec![]);
                    let web = to.starts_with("https://") || to.starts_with("http://");
                    if web && number(&words).is_some() {
                        out.truncate(out.trim_end().len());
                        links.push(Link { at: out.len(), words, to: to.to_owned() });
                        continue;
                    }
                    let at = out.len();
                    out += &words;
                    if web {
                        links.push(Link { at, words, to: to.to_owned() });
                    }
                    continue;
                }
            }
            // A sign of its own has a space on both sides.
            '*' | '~' if [before, after].iter().any(|it| it.is_some_and(|it| !it.is_whitespace())) => {
                rest = &rest[1..];
                continue;
            }
            '_' if ![before, after].iter().all(|it| it.is_some_and(char::is_alphanumeric)) => {
                rest = &rest[1..];
                continue;
            }
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The words of a link, where it leads, and what stands behind it.
fn link(text: &str) -> Option<(&str, &str, &str)> {
    let words = pair(text, ['[', ']'])?;
    let behind = &text[words.len() + 2..];
    let to = pair(behind, ['(', ')'])?;
    let rest = &behind[to.len() + 2..];
    // A title can stand behind the address.
    let to = to.trim().split_whitespace().next()?;
    Some((words, to.trim_start_matches('<').trim_end_matches('>'), rest))
}

/// What stands between these two, which can stand in each other.
fn pair(text: &str, [opens, shuts]: [char; 2]) -> Option<&str> {
    let (mut deep, mut skip) = (0, false);
    for (at, c) in text.char_indices() {
        if skip {
            skip = false;
            continue;
        }
        match c {
            '\\' => skip = true,
            _ if c == opens => deep += 1,
            _ if c == shuts && deep == 1 => return Some(&text[1..at]),
            _ if c == shuts => deep -= 1,
            _ if deep == 0 => return None,
            _ => {}
        }
    }
    None
}

/// The sentence in which this place is. Behind a full stop it is the one before.
fn sentence(text: &str, at: usize) -> Option<String> {
    let mut begin = 0;
    for end in ends(text) {
        if end >= at && !text[begin..end].trim().is_empty() && (end > at || at > begin) {
            return said(&text[begin..end]);
        }
        begin = end;
    }
    said(&text[begin..])
}

fn said(sentence: &str) -> Option<String> {
    let it = sources::changed(sentence.trim(), |_| None).into_owned();
    it.contains(char::is_alphanumeric).then_some(it)
}

/// Behind each sentence. One letter or a number before the stop is no end of it: "No. 5", "z. B.", "3. May".
fn ends(text: &str) -> Vec<usize> {
    let mut all = vec![];
    let mut letters = text.char_indices().peekable();
    while let Some((at, c)) = letters.next() {
        if "。！？".contains(c) {
            all.push(at + c.len_utf8());
            continue;
        }
        if !".!?".contains(c) {
            continue;
        }
        let mut end = at + 1;
        while let Some((at, c)) = letters.next_if(|it| "\"'”’»)".contains(it.1)) {
            end = at + c.len_utf8();
        }
        // Also where a number stands right behind it.
        let word = text[..at].rsplit(char::is_whitespace).next().unwrap_or_default().trim_start_matches(['(', '"']);
        let short =
            c == '.' && (word.chars().count() < 2 || word.bytes().all(|it| it.is_ascii_digit()) || word.contains('.'));
        let more = text[end..].trim_start();
        let counts =
            |it: &str| ["no", "nos", "nr", "art", "fig", "p", "pp", "ca", "approx"].contains(&&*it.to_lowercase());
        let short = short || c == '.' && counts(word) && more.starts_with(|it: char| it.is_ascii_digit());
        let next = text[end..].starts_with(char::is_whitespace) && !more.starts_with(char::is_lowercase);
        if more.is_empty() || next && !short {
            all.push(end);
        }
    }
    if all.last() != Some(&text.len()) {
        all.push(text.len());
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::sources::Own;

    fn page(n: u32, address: &str) -> Page {
        Page { n, address: address.into(), title: format!("Title {n}"), ..Page::default() }
    }

    fn read() -> Read {
        Read {
            pages: vec![
                page(1, "https://harbour.example/ferry"),
                Page { same: Some(1), ..page(2, "https://copies.example/ferry") },
                page(3, "https://town.example/prices"),
            ],
            own: Own { many: 1, what: vec!["https://sea.example/boats".into()] },
            ..Read::default()
        }
    }

    fn all(answer: &str) -> Vec<(u32, String, String, Vec<String>)> {
        let (read, cites) = (read(), Cites::of(answer.into()));
        let all = cited(&read, &cites).into_iter();
        all.map(|it| (it.n, it.page.site.to_owned(), it.to.to_owned(), it.says)).collect()
    }

    fn says(answer: &str, site: &str) -> Vec<String> {
        all(answer).into_iter().find(|it| it.1 == site).unwrap().3
    }

    #[test]
    fn a_page_has_the_number_of_the_answer_and_the_others_those_that_are_free() {
        let is = all(
            "It costs 6 euros [1](https://town.example/prices#adults), and leaves often.[3](https://copies.example/ferry)",
        );
        let short: Vec<_> = is.iter().map(|it| (it.0, &*it.1, &*it.2)).collect();
        assert_eq!(
            short,
            [
                (1, "town.example", "https://town.example/prices#adults"),
                (2, "sea.example", "https://sea.example/boats"),
                (3, "harbour.example", "https://copies.example/ferry"),
            ]
        );
        assert_eq!(all("No link.").iter().map(|it| it.0).collect::<Vec<_>>(), [1, 2, 3]);
        let used = |answer: &str| {
            let (read, cites) = (read(), Cites::of(answer.into()));
            cited(&read, &cites).iter().map(|it| it.numbered).collect::<Vec<_>>()
        };
        assert_eq!(used("No link."), [false; 3]);
        assert_eq!(used("It costs 6 euros [1](https://town.example/prices)."), [true, false, false]);
        // Two pages under one number: the first has it.
        let two = all("A b c [1](https://town.example/prices). D e f [1](https://sea.example/boats).");
        assert_eq!(
            two.iter().map(|it| (it.0, &*it.1)).collect::<Vec<_>>(),
            [(1, "town.example"), (2, "harbour.example"), (3, "sea.example")]
        );
    }

    /// No number of the answer leads to nothing in the list, and what nobody saw is said to be so.
    #[test]
    fn a_number_for_a_page_that_nobody_saw_read_has_its_line_too() {
        let read = Read { pages: vec![page(1, "https://town.example/a")], ..Read::default() };
        let cites = Cites::of(
            "A b [2](https://else.example/b). C d [2](https://else.example/b). See [that](https://more.example/c)."
                .into(),
        );
        let is: Vec<_> =
            cited(&read, &cites).iter().map(|it| (it.n, it.page.site, it.only_named, it.says.len())).collect();
        assert_eq!(is, [(1, "town.example", false, 0), (2, "else.example", true, 2)]);
    }

    #[test]
    fn the_sentence_is_the_one_that_the_link_stands_in_or_behind() {
        let town = |it: &str| says(it, "town.example");
        let to = "(https://town.example/prices)";
        assert_eq!(town(&format!("It is far. It costs **6 euros** [1]{to}. Go by bus.")), ["It costs 6 euros."]);
        assert_eq!(town(&format!("It is far. It costs 6 euros.[[1]]{to} Go by bus.")), ["It costs 6 euros."]);
        assert_eq!(town(&format!("It is far. It costs 6 euros. [1]{to}\n\nGo by bus.")), ["It costs 6 euros."]);
        assert_eq!(
            town(&format!("The [town says]{to} that No. 5 costs 2.50 euros. Go.")),
            ["The town says that No. 5 costs 2.50 euros."]
        );
        assert_eq!(
            town(&format!("- By bus.\n- 6 euros, `one way`\n  and back [1]{to}\n- On foot.")),
            ["6 euros, one way and back"]
        );
        assert_eq!(town(&format!("| Who | Price |\n|---|---|\n| Adults | 6 euros [1]{to} |")), ["Adults, 6 euros"]);
        assert_eq!(town(&format!("One [1]{to}. Two three [1]{to}.")), ["One.", "Two three."]);
        assert_eq!(says("It leaves every 20 minutes [s1, s3].", "harbour.example"), ["It leaves every 20 minutes."]);
    }

    #[test]
    fn nothing_is_said_where_the_answer_says_nothing() {
        let none = |it: &str| assert!(says(it, "town.example").is_empty(), "{it}");
        none("It costs 6 euros.");
        none("Sources:\n- [What it costs](https://town.example/prices)\n- [1](https://town.example/prices)");
        none("See [the town](https://town.example/prices).");
        none("```\nIt costs 6 euros [1](https://town.example/prices)\n```");
        none("It costs 6 euros ![1](https://town.example/prices).");
        none("[1](https://town.example/prices) Title 3");
        // Half a link, and letters that are longer than one byte.
        for it in ["[", "[1](", "[1](https://town.example/prices", "\\", "`ä", "ä[ö](ü", "!", "Öl. [1]()"] {
            all(it);
        }
    }
}
