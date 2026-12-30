//! What a person sees of what was read on the web: how many pages it was, and which one each statement of an answer is from.

use crate::words::{encode, many};
use nova_model::sources::{Mark, Page, Read, marks};
use std::{borrow::Cow, collections::BTreeMap};

/// The page that a number in an answer stands for. A copy stands for the page that it has its text from.
fn stands_for(read: Option<&Read>, n: u32) -> (u32, Option<&Page>) {
    let of = |n| read.and_then(|it| it.page(n));
    let page = of(n).map(|it| it.same.and_then(of).unwrap_or(it));
    (page.map_or(n, |it| it.n), page)
}

/// Each once, one side behind the other: what one mark names.
fn once<'a>(mark: &Mark, read: Option<&'a Read>) -> Vec<(u32, Option<&'a Page>)> {
    let mut all: Vec<(u32, Option<&Page>)> = vec![];
    for it in mark.all().map(|n| stands_for(read, n)) {
        if all.iter().all(|was| was.0 != it.0) {
            all.push(it);
        }
    }
    all
}

/// A press on the number of a source leads there.
const SOURCE: &str = "nova:source/";
/// This number leads nowhere, and why stands behind it.
const NO_SOURCE: &str = "nova:did/source/";
/// Of a mark whose page Nova did not see. The agent may have it from elsewhere, or made it up.
pub const UNSEEN: &str = "Not read by Nova";

/// How an agent names its sources (`[s3]`), as `link` writes a number and its page. What could not be read and what Nova never
/// saw has the reason instead. It has no room of its own: the words stand as they would without it, and while the turn goes on
/// nothing stands for it. `read` is asked when there is one: nothing while the turn goes on, then what was read for it.
pub(crate) fn numbers<'a, 'b>(
    text: &'a str,
    read: impl FnOnce() -> Option<Option<&'b Read>>,
    link: impl Fn(u32, Result<(&Read, &Page), &str>) -> String,
) -> Cow<'a, str> {
    let all = marks(text);
    if all.is_empty() {
        return text.into();
    }
    let over = read();
    let read = over.flatten();
    let (mut out, mut done) = (String::new(), 0);
    for mark in &all {
        out += &text[done..mark.at.start];
        done = mark.at.end;
        if says(out.rsplit('\n').next().unwrap_or_default()) {
            out.truncate(out.trim_end_matches([' ', '\u{a0}']).len());
        }
        if over.is_none() {
            continue;
        }
        // Behind these signs a link would be a picture, or no link.
        let bare = out.trim_end_matches('\\').len();
        let single = (out.len() - bare) % 2 == 1;
        if single {
            out.push('\\');
        } else if out.ends_with('!') {
            let at = out.len() - 1;
            if (at - out[..at].trim_end_matches('\\').len()) % 2 == 0 {
                out.insert(at, '\\');
            }
        }
        for (n, page) in once(mark, read) {
            out += &link(
                n,
                match page.zip(read) {
                    None => Err(UNSEEN),
                    Some((page, read)) => page.no.map_or(Ok((read, page)), |no| Err(no.words())),
                },
            );
        }
    }
    Cow::Owned(out + &text[done..])
}

/// Whether words stand in this line, and not only the signs with which a point or a cell begins.
fn says(line: &str) -> bool {
    let line = line.trim_start_matches([' ', '\t', '>', '#']).trim_end();
    let point =
        line.strip_suffix(['.', ')']).is_some_and(|it| !it.is_empty() && it.bytes().all(|it| it.is_ascii_digit()));
    !(matches!(line, "" | "-" | "*" | "+") || point || line.ends_with('|'))
}

/// For a window, which knows what a press on it does: `[3](nova:source/3)`.
pub(crate) fn to_press(n: u32, is: Result<(&Read, &Page), &str>) -> String {
    match is {
        Ok(_) => format!("[{n}]({SOURCE}{n})"),
        Err(why) => format!("[{n}]({NO_SOURCE}{})", encode(why, " ")),
    }
}

/// What stands before the number and the name of a source, behind its address in a link.
const TITLE: &str = "nova:source ";

/// For a page on a phone, which knows nothing but what stands there: `[3](https://town.example "nova:source 3, Prices")`.
pub(crate) fn to_read(n: u32, is: Result<(&Read, &Page), &str>) -> String {
    let (to, name) = match is {
        Ok((read, page)) => (encode(&page.address, "()<> \""), is_called(read, page)),
        Err(why) => ("#".into(), why.into()),
    };
    // Without the signs that would end it.
    let name = name.replace(['\\', '"'], "'").replace(['\n', '\r'], " ");
    format!("[{n}]({to} \"{TITLE}{n}, {name}\")")
}

/// The number and the name of the source that a link of `with_links` leads to, by what stands behind its address.
pub fn titled(title: &str) -> Option<&str> {
    title.strip_prefix(TITLE)
}

/// Words that `to_press` wrote, without the numbers, which have no room in them.
pub(crate) fn without_numbers(text: &str) -> Cow<'_, str> {
    let (mut out, mut left) = (String::new(), text);
    while let Some(at) = [SOURCE, NO_SOURCE].iter().filter_map(|it| left.find(&format!("]({it}"))).min() {
        let Some(from) = left[..at].rfind('[') else { break };
        let Some(to) = left[at..].find(')') else { break };
        out += &left[..from];
        left = &left[at + to + 1..];
    }
    if out.is_empty() && left.len() == text.len() { text.into() } else { (out + left).into() }
}

/// What a small number in an answer leads to.
pub enum Named {
    Source(u32),
    /// Why not.
    No(String),
}

pub fn named(link: &str) -> Option<Named> {
    if let Some(why) = link.strip_prefix(NO_SOURCE) {
        return Some(Named::No(why.replace("%20", " ")));
    }
    link.strip_prefix(SOURCE)?.parse().ok().map(Named::Source)
}

/// Which of these numbers a statement has, by the place in its words that one points at: the next one, or else the one before,
/// as long as no sentence ends between the two. `marks`: where in the words they stand, one after the other.
pub fn statement(words: &str, marks: &[usize], at: usize) -> Option<usize> {
    let next = marks.partition_point(|it| *it < at);
    let one = |from: usize, to: usize| {
        let ends = |c: char| matches!(c, '.' | '!' | '?' | '\u{2026}');
        let between = words.get(from..to).unwrap_or("\n");
        // A number can stand behind the sign that ends its sentence.
        let between = between.trim_end_matches(|c| ends(c) || c == ' ');
        !between.contains('\n')
            && !between
                .trim_start()
                .match_indices(ends)
                .any(|(i, it)| between.trim_start()[i + it.len()..].starts_with(' '))
    };
    if next < marks.len() && one(at, marks[next]) {
        return Some(next);
    }
    let last = next.checked_sub(1)?;
    one(marks[last], at).then_some(last)
}

/// The pages of these numbers that say the opposite of another one, as they count.
fn disagree(read: &Read) -> Vec<[u32; 2]> {
    let counts = |n: u32| stands_for(Some(read), n).0;
    read.against
        .iter()
        .map(|it| it.map(counts))
        .filter(|[a, b]| a != b && read.page(*a).is_some() && read.page(*b).is_some())
        .collect()
}

/// Whose word stands against this page.
fn others(read: &Read, n: u32) -> Vec<u32> {
    let mut all: Vec<_> =
        disagree(read).into_iter().filter_map(|[a, b]| if a == n { Some(b) } else { (b == n).then_some(a) }).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// "14 pages, 2 disagree", of an answer that names one of them. One with the text of another counts with that.
pub fn pages_read(read: &Read) -> String {
    let all = read.sources();
    let pages = many(all.len(), "page", "pages");
    match all.iter().filter(|it| !others(read, it.0.n).is_empty()).count() {
        0 => pages,
        some => format!("{pages}, {some} disagree"),
    }
}

/// A source in the list: the page, those that have its text, and whether another one says the opposite.
pub struct Source<'a> {
    pub page: &'a Page,
    pub copies: Vec<&'a Page>,
    pub against: bool,
}

/// All of them, and those that disagree next to each other.
pub fn list(read: &Read) -> Vec<Source<'_>> {
    let mut left = read.sources();
    let mut all = vec![];
    while !left.is_empty() {
        let mut next = vec![left[0].0.n];
        while let Some(n) = next.pop() {
            let Some(at) = left.iter().position(|it| it.0.n == n) else { continue };
            let (page, copies) = left.remove(at);
            let others = others(read, n);
            all.push(Source { page, copies, against: !others.is_empty() });
            next.extend(others.into_iter().rev());
        }
    }
    all
}

/// What stands beside a source that another one disagrees with. Nova does not know which is right, and its day can help.
pub fn against(page: &Page) -> String {
    format!("Disagrees, {}", day(&page.dated).unwrap_or_else(|| "no date".into()))
}

/// "2 could not be read, 3 looked up by the agent itself": what is no source, in one line. Nothing when there is none of it.
pub fn rest(read: &Read) -> Option<String> {
    let no = Some(read.unread().count()).filter(|it| *it > 0).map(|it| format!("{it} could not be read"));
    let own = Some(read.own.many).filter(|it| *it > 0).map(|it| format!("{it} looked up by the agent itself"));
    Some([no, own].into_iter().flatten().collect::<Vec<_>>().join(", ")).filter(|it| !it.is_empty())
}

/// An address without what stands before the site.
pub fn bare(address: &str) -> &str {
    address.split_once("://").map_or(address, |it| it.1)
}

/// What the number of a source is, for whoever cannot see the list: "Prices, town.example, 2 September 2026, disagrees with 1".
pub fn is_called(read: &Read, page: &Page) -> String {
    let title = Some(&*page.title).filter(|it| !it.is_empty()).map(str::to_owned);
    let others: Vec<_> = others(read, page.n).iter().map(u32::to_string).collect();
    let against = Some(others.join(" and ")).filter(|it| !it.is_empty()).map(|it| format!("disagrees with {it}"));
    let site = if title.is_some() { page.host() } else { bare(&page.address) };
    [title, Some(site.to_owned()), day(&page.dated), against].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// "14 May 2026" of "2026-05-14".
pub fn day(written: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let mut parts = written.splitn(3, '-').map(|it| it.parse::<usize>().ok());
    let [year, month, day] = [parts.next()??, parts.next()??, parts.next()??];
    Some(format!("{day} {} {year}", MONTHS.get(month.checked_sub(1)?)?))
}

/// What a page is called: by its own title, else by its address without what stands before it.
pub fn page_called(page: &Page) -> &str {
    if page.title.is_empty() { bare(&page.address) } else { &page.title }
}

/// "[3] Prices, 2 September 2026: https://town.example/prices"
fn line(n: u32, page: Option<&Page>) -> String {
    let Some(page) = page else { return format!("[{n}] {UNSEEN}") };
    let day = day(&page.dated).map(|it| format!(", {it}")).unwrap_or_default();
    let is = page.no.map_or_else(|| format!("{}{day}", page_called(page)), |no| no.words().into());
    format!("[{n}] {is}: {}", page.address)
}

/// The sources that an answer names, a line for each, for whoever takes it elsewhere.
pub(crate) fn listed(text: &str, read: Option<&Read>) -> String {
    let all: BTreeMap<_, _> = marks(text).iter().flat_map(Mark::all).map(|n| stands_for(read, n)).collect();
    let lines: Vec<_> = all.into_iter().map(|(n, page)| line(n, page)).collect();
    if lines.is_empty() { String::new() } else { format!("\n\n{}", lines.join("\n")) }
}

/// The words for whoever takes them elsewhere: the numbers alone.
pub(crate) fn copied(text: &str, read: Option<&Read>) -> String {
    let (mut out, mut done) = (String::new(), 0);
    for mark in marks(text) {
        let side = |all: &Vec<u32>| {
            let one = Mark { at: 0..0, sides: vec![all.clone()] };
            once(&one, read).iter().map(|it| it.0.to_string()).collect::<Vec<_>>().join(", ")
        };
        let sides = mark.sides.iter().map(side).collect::<Vec<_>>().join(" vs ");
        out += &format!("{}[{sides}]", &text[done..mark.at.start]);
        done = mark.at.end;
    }
    out + &text[done..]
}
