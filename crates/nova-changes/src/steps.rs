//! What a change is made of, said before one reads its lines: the agent's reasons in its own order, each with what is new,
//! gone, renamed, only moved or takes something else now. Which function a line is in git says. What else is told stands in
//! the lines that came and went: the first line of a function, a type, a rule for looks or a part of a text. No language is
//! understood here. What cannot be told is left out.

use crate::{patch::Patch, see::is_test};
use nova_model::changes::{Became, By, Fact, FileChange, Is, Step, Told};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap},
};

/// Without a reason so many files are told one by one, and more of them folder by folder.
const PLACES: usize = 8;
/// So many names stand in one line, each with so many letters, and of so many it is said what they take now.
const NAMES: usize = 5;
const LONG: usize = 90;
/// What a function takes stands on no more lines than this.
const LINES: usize = 40;
/// So many lines that moved are told, though nothing among them has a name.
const FEW: u32 = 10;

const BEFORE: &str = " pub export default async static const public private protected internal unsafe final abstract override \
                      declare virtual inline extern open suspend data sealed partial \"C\" ";
const KINDS: &str = " fn function function* def func fun class struct enum trait interface type protocol macro_rules! ";

/// What can be said, in this order. Before them stands what takes something else now.
const SAYS: [&str; 7] = ["New", "New tests", "Renamed", "Deleted", "Moved", "Changed", "Tests"];

/// What is known of one step.
#[derive(Default)]
struct Made {
    files: Vec<String>,
    takes: Vec<Fact>,
    /// The names, and how many lines that is. By what is said of them, a place in `SAYS`, and where they moved.
    all: BTreeMap<(usize, String), (Vec<String>, u32)>,
}

/// Whether it is one of them, without what stands in braces behind it: `pub(crate)`.
fn known(all: &str, word: &str) -> bool {
    word.split('(').next().is_some_and(|word| !word.is_empty() && all.split(' ').any(|it| it == word))
}

/// The name that a text begins with, and what follows it.
fn first(text: &str) -> (&str, &str) {
    text.split_at(text.find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '$')).unwrap_or(text.len()))
}

/// What this line gives a name to, and whether it is a test.
fn named<'a>(path: &str, line: &'a str) -> Option<(&'a str, bool)> {
    let end = path.rsplit('/').next()?.rsplit_once('.')?.1;
    let name = match end {
        "md" => line.trim_start_matches('#').strip_prefix(' ').filter(|_| line.starts_with('#'))?,
        // A rule for a class, a name or a state.
        "css" | "scss" | "less" => {
            Some(line.split_once('{')?.0.trim()).filter(|it| it.starts_with(['.', '#', ':', '[']))?
        }
        "txt" | "json" | "yaml" | "yml" | "toml" | "lock" | "html" | "xml" | "svg" | "csv" => return None,
        _ => return in_code(line),
    };
    Some((name.trim(), false)).filter(|it| !it.0.is_empty())
}

fn in_code(line: &str) -> Option<(&str, bool)> {
    let (mut rest, mut value) = (line.trim_start(), false);
    if let Some(("it(" | "test(", says)) = rest.split_once(['\'', '"', '`']) {
        return Some((says.split(['\'', '"', '`']).next()?, true));
    }
    while let Some((word, next)) = rest.split_once(' ').filter(|it| known(BEFORE, it.0)) {
        (value, rest) = (matches!(word, "const" | "static"), next.trim_start());
    }
    if let Some((_, next)) = rest.split_once(' ').filter(|it| known(KINDS, it.0)) {
        // What it belongs to stands before its name, in Go.
        let next = next.strip_prefix('(').and_then(|it| it.split_once(") ")).map_or(next, |it| it.1);
        return Some((first(next.trim_start()).0, false)).filter(|it| !it.0.is_empty());
    }
    let (name, after) = first(rest);
    let value = value && !line.starts_with([' ', '\t']) && after.trim_start().starts_with([':', '=']);
    // A function without a word for it: `pay(cart) {`. What it takes ends here, and its body or its type follows.
    let bare = after.starts_with('(') && braced(after).is_some_and(|it| it.1.trim_start().starts_with(['{', ':']));
    (value || bare && !matches!(name, "" | "if" | "for" | "while" | "switch" | "catch")).then_some((name, false))
}

/// What stands in the brace that this begins with, one by one, and what follows it. Nothing when its end is out of sight.
fn braced(text: &str) -> Option<(Vec<String>, &str)> {
    // An arrow closes nothing.
    let plain = text.replace("->", "-\0").replace("=>", "=\0");
    let mut deep = 0;
    let mut level = |c: char| {
        deep += i32::from("([{<".contains(c)) - i32::from(")]}>".contains(c));
        deep
    };
    let end = plain.find(|c| level(c) == 0)?;
    let all = plain[1..end].split(|c| level(c) == 0 && c == ',');
    let one =
        |it: &str| it.split_whitespace().filter(|it| *it != "mut").collect::<Vec<_>>().join(" ").replace('\0', ">");
    Some((all.map(one).filter(|it| !it.is_empty() && !it.ends_with("self")).collect(), &text[end + 1..]))
}

/// All that it takes. The text begins with its name.
fn taken(text: &str) -> Option<Vec<String>> {
    let rest = first(text).1.trim_start();
    let rest = if rest.starts_with('<') { braced(rest)?.1 } else { rest };
    let arrow = rest.strip_prefix("= ").map(|it| it.trim_start_matches("async "));
    let (all, after) = braced(Some(arrow.unwrap_or(rest)).filter(|it| it.starts_with('('))?)?;
    // Of one brace of names each stands by itself, as what a component of a page takes.
    let one = |it: String| if it.starts_with('{') { braced(&it).unwrap_or_default().0 } else { vec![it] };
    (arrow.is_none() || after.lines().next()?.contains("=>")).then(|| all.into_iter().flat_map(one).collect())
}

/// What it took and what of that went, then what came. One that is there before and now with another type says its type.
fn takes(name: &str, old: &[String], new: &[String]) -> Option<Fact> {
    let short = |it: &str| it.split([':', '=']).next().unwrap_or(it).trim().to_owned();
    let one = |is, it: &String, other: &[String]| {
        let twice = is != Told::Plain && other.iter().any(|other| short(other) == short(it));
        (is, clip(&if twice { it.clone() } else { short(it) }))
    };
    let was = old.iter().map(|it| one(if new.contains(it) { Told::Plain } else { Told::Went }, it, new));
    let came = new.iter().filter(|it| !old.contains(it)).map(|it| one(Told::Came, it, old));
    let all: Vec<_> = was.chain(came).collect();
    all.iter().any(|it| it.0 != Told::Plain).then(|| {
        let plain = |it: &str| vec![(Told::Plain, it.to_owned())];
        let told = [vec![(Told::Name, clip(name))], plain("("), between(all).collect(), plain(")")].concat();
        Fact { what: "Now takes".into(), told }
    })
}

/// A name that is a sentence is said as one, and of a very long one what stands before its last whole word.
fn clip(name: &str) -> String {
    let name = if name.matches('_').count() > 3 { name.replace('_', " ") } else { name.to_owned() };
    let Some((end, _)) = name.char_indices().nth(LONG) else { return name };
    name[..name[..end].rfind([' ', '_']).unwrap_or(end)].to_owned()
}

fn between(all: Vec<(Told, String)>) -> impl Iterator<Item = (Told, String)> {
    all.into_iter().flat_map(|it| [(Told::Plain, ", ".to_owned()), it]).skip(1)
}

/// The first of them, each once, and how many more there are.
fn names(all: &[String]) -> Vec<(Told, String)> {
    let mut seen = BTreeSet::new();
    let all: Vec<_> = all.iter().filter(|it| seen.insert(*it)).collect();
    let more = all.len().saturating_sub(NAMES);
    let first = between(all.into_iter().take(NAMES).map(|it| (Told::Name, clip(it))).collect());
    first.chain((more > 0).then(|| (Told::Plain, format!(" and {more} more")))).collect()
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Says of each part and each file to which step it belongs. Gives the steps with only their words or their place: the
/// reasons as the agent had them, and then the places where most changed.
fn divide(files: &mut [FileChange]) -> Vec<Step> {
    let mut whys: Vec<_> = files.iter().flat_map(|it| &it.whys).map(|it| (it.at, it.words.clone())).collect();
    whys.sort();
    let folders = files.len() > PLACES;
    let place = |path: &str| if folders { path.rsplit_once('/').map_or("", |it| it.0) } else { path }.to_owned();
    let of = |file: &FileChange, why: Option<u32>| match why.and_then(|why| file.whys.get(why as usize)) {
        Some(it) => (whys.iter().position(|(_, words)| *words == it.words), String::new()),
        None => (None, if whys.is_empty() { place(&file.path) } else { String::new() }),
    };
    let mut sizes = BTreeMap::<_, u32>::new();
    for file in files.iter() {
        file.parts.iter().for_each(|it| *sizes.entry(of(file, it.why)).or_default() += it.added + it.removed);
        if file.parts.is_empty() {
            sizes.entry(of(file, Some(0))).or_default();
        }
    }
    let mut all: Vec<_> = sizes.into_iter().collect();
    all.sort_by_key(|((at, ..), size)| (at.is_none(), *at, Reverse(*size)));
    let known: HashMap<_, _> = all.iter().map(|it| it.0.clone()).zip(0..).collect();
    for file in files.iter_mut() {
        let steps: Vec<u32> = file.parts.iter().map(|it| known[&of(file, it.why)]).collect();
        file.step = steps.first().copied().unwrap_or_else(|| known[&of(file, Some(0))]);
        file.parts.iter_mut().zip(steps).for_each(|(part, step)| part.step = step);
    }
    let words = |at: Option<usize>| at.map_or(String::new(), |at| whys[at].1.clone());
    all.into_iter().map(|((at, place), _)| Step { words: words(at), place, ..Step::default() }).collect()
}

/// The steps, and to which of them each part belongs. None when there is nothing to say that the names of the files do not.
pub fn steps(patch: &Patch, files: &mut [FileChange], from: &[Option<usize>]) -> Vec<Step> {
    let mut all = divide(files);
    let mut made: Vec<_> = all.iter().map(|_| Made::default()).collect();
    // In which file and which part of it each row is. What others wrote meanwhile is in the patch too, and in no file here.
    let mut places = vec![(usize::MAX, 0); patch.rows.len()];
    for (at, (file, from)) in files.iter().zip(from).enumerate() {
        let name = name_of(&file.path);
        file.parts.iter().map(|it| it.step).chain([file.step]).for_each(|it| made[it as usize].files.push(name.into()));
        let it = &mut made[file.step as usize];
        match (file.became, file.was.as_deref()) {
            (Became::New, _) => it.says("New", "", name),
            (Became::Gone, _) => it.says("Deleted", "", name),
            (Became::Moved, Some(was)) if name_of(was) != name => {
                it.says("Renamed", "", &format!("{} to {name}", name_of(was)));
            }
            (Became::Moved, Some(was)) => it.says("Moved", &way(was, &file.path), name),
            _ => {}
        }
        let Some(of) = from else { continue };
        for (p, (part, hunk)) in file.parts.iter().zip(&patch.files[*of].parts).enumerate() {
            let step = &mut all[part.step as usize];
            (step.added, step.removed) = (step.added + part.added, step.removed + part.removed);
            step.by = if matches!(step.by, By::Any | By::Agent) { part.by } else { step.by };
            places[hunk.rows.clone()].fill((at, p));
        }
    }
    tell(patch, files, from, &places, &mut made);
    for (step, made) in all.iter_mut().zip(made) {
        // One file is named right below, or was just now.
        if files.len() > 1 && made.files[0] != name_of(&step.place) {
            step.files = names(&made.files).into_iter().map(|it| it.1).collect();
        }
        step.facts = made.facts();
    }
    let says = |it: &Step| !it.words.is_empty() || it.facts.iter().any(|it| it.what != "Changed");
    if all.iter().any(says) { all } else { vec![] }
}

/// What the lines say. `places`: in which file and which part of it each row is.
fn tell(patch: &Patch, files: &[FileChange], from: &[Option<usize>], places: &[(usize, usize)], made: &mut [Made]) {
    let step = |row: usize| files[places[row].0].parts[places[row].1].step as usize;
    let path = |row: usize| files[places[row].0].path.as_str();
    let text = |row: usize| std::str::from_utf8(patch.words(&patch.rows[row])).unwrap_or_default();
    let is = |row: usize| patch.rows[row].is;
    // The first line of everything with a name, whether it is a test, and in which of them something is different.
    let (mut heads, mut inside) = (BTreeMap::new(), BTreeSet::new());
    for (file, from) in files.iter().zip(from) {
        let Some(at) = from else { continue };
        let tests = is_test(&file.path);
        let by_name = |name: &str| tests && (name.starts_with("test") || name.matches('_').count() > 2);
        for part in &patch.files[*at].parts {
            let above = named(&file.path, &part.inside).map(|it| heads.insert(part.rows.start, (it.0, by_name(it.0))));
            let mut here = above.map(|_| (part.rows.start, 0));
            for row in part.rows.clone() {
                let line = text(row).trim();
                let deep = text(row).len() - text(row).trim_start().len();
                if let Some((name, test)) = named(&file.path, text(row)) {
                    let over = (part.rows.start..row).rev().map(|row| text(row).trim());
                    let mut marks = over.take_while(|it| it.is_empty() || it.starts_with(['#', '@', '/']));
                    let marked = marks.any(|it| it.starts_with(['#', '@']) && it.to_lowercase().contains("test"));
                    heads.insert(row, (name, test || marked || by_name(name)));
                    here = Some((row, deep));
                }
                let changed = is(row) != Is::Same && !line.is_empty() && !patch.moved().contains_key(&row);
                inside.extend(here.filter(|_| changed).map(|it| it.0));
                here = here.filter(|it| !(line.ends_with([';', '}']) && deep <= it.1));
            }
        }
    }
    // What only helps tests is nothing to tell.
    heads.retain(|row, it| it.1 || !is_test(path(*row)));
    let all = |of: Is| heads.keys().copied().filter(|row| is(*row) == of).collect::<Vec<_>>();
    // By their names: among thousands a search would take minutes.
    let mut came = HashMap::<_, Vec<_>>::new();
    all(Is::Added).into_iter().for_each(|row| came.entry(heads[&row].0).or_default().push(row));
    // The same one, before and now.
    let mut both: Vec<_> = all(Is::Same).into_iter().map(|row| (row, row)).collect();
    let ours = |row: usize| places[row].0 < files.len();
    for (row, there) in patch.moved().iter().filter(|it| is(*it.0) == Is::Added && ours(*it.0) && ours(*it.1)) {
        made[step(*row)].of("Moved", &way(path(*there), path(*row))).1 += 1;
    }
    // Of these something was said, each in its file.
    let mut told = BTreeSet::new();
    let mut say = |row: usize, what: &str, after: &str, name: &str| {
        told.insert((places[row].0, heads[&row].0));
        made[step(row)].says(what, after, name);
    };
    for old in all(Is::Removed) {
        let (name, test) = heads[&old];
        inside.remove(&old);
        let same = |it: &usize| path(*it) == path(old);
        let moved = |it: &usize| {
            // Its first line may be another one there. A line or two are too few to be found by their lines.
            let (a, b) = (text(old).trim(), text(*it).trim());
            let few = !a.contains('(') && (a.ends_with(b) || b.ends_with(a));
            few || (0..2).any(|n| patch.moved().get(&(old + n)) == Some(&(it + n)))
        };
        // One line came for one that went, and only the name is another.
        let next = heads.get(&(old + 1)).map_or("", |it| it.0);
        let alone = patch.rows.get(old + 2).is_none_or(|it| it.is == Is::Same);
        let called = |it: &usize| *it == old + 1 && alone && !test && text(old).replacen(name, next, 1) == text(*it);
        let mut found = |name, is: &dyn Fn(&usize) -> bool| {
            let all = came.get_mut(name)?;
            all.iter().position(is).map(|at| all.remove(at))
        };
        if let Some(it) = found(name, &same) {
            both.push((old, it));
        } else if let Some(it) = found(name, &moved) {
            say(it, "Moved", &way(path(old), path(it)), name);
        } else if let Some(it) = found(next, &called) {
            say(it, "Renamed", "", &format!("{name} to {next}"));
        } else if files[places[old].0].became != Became::Gone {
            say(old, "Deleted", "", name);
        }
    }
    let mut new: Vec<_> = came.into_values().flatten().collect();
    // What others can use comes first.
    new.sort_by_key(|row| (!text(*row).starts_with("pub") && !text(*row).starts_with("export"), *row));
    for it in new {
        say(it, if heads[&it].1 { "New tests" } else { "New" }, "", heads[&it].0);
    }
    let what = |row: usize, not: Is| {
        let lines = (row..places.len()).take_while(|it| places[*it] == places[row]).filter(|it| is(*it) != not);
        let lines: Vec<_> = lines.take(LINES).filter_map(|it| text(it).split("//").next()).collect();
        taken(&lines.join("\n")[lines.first()?.find(heads[&row].0)?..])
    };
    for (old, it) in both {
        let ((name, test), made) = (heads[&it], &mut made[step(it)]);
        let fact = what(old, Is::Added).zip(what(it, Is::Removed)).and_then(|(old, new)| takes(name, &old, &new));
        if let Some(fact) = fact.filter(|_| !test && !text(it).contains("struct ") && made.takes.len() < NAMES) {
            told.insert((places[it].0, name));
            made.takes.push(fact);
        }
    }
    let inside = inside.into_iter().filter_map(|row| Some((row, *heads.get(&row)?)));
    for (row, (name, test)) in inside.filter(|it| !told.contains(&(places[it.0].0, it.1.0))) {
        made[step(row)].says(if test { "Tests" } else { "Changed" }, "", name);
    }
}

/// From where to where. Two files of the same name are told apart by their folders.
fn way(from: &str, to: &str) -> String {
    let same = name_of(from) == name_of(to);
    let [a, b] = [from, to].map(|it| if same { it } else { name_of(it) });
    if from == to { format!("inside {}: ", name_of(to)) } else { format!("from {a} to {b}: ") }
}

impl Made {
    fn of(&mut self, what: &str, after: &str) -> &mut (Vec<String>, u32) {
        let at = SAYS.iter().position(|it| *it == what).unwrap_or(0);
        self.all.entry((at, after.into())).or_default()
    }

    fn says(&mut self, what: &str, after: &str, name: &str) {
        self.of(what, after).0.push(name.into());
    }

    fn facts(self) -> Vec<Fact> {
        let mut out = self.takes;
        for ((what, after), (mut all, lines)) in self.all {
            all.extend((all.is_empty() && lines >= FEW).then(|| format!("{lines} lines")));
            // A few lines without a name are nothing to tell.
            if !all.is_empty() {
                let told = [(Told::Plain, after)].into_iter().chain(names(&all)).collect();
                out.push(Fact { what: SAYS[what].into(), told });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_line_that_names_something_is_known_by_its_words() {
        for (path, line, want) in [
            (
                "a.rs",
                "pub(crate) async fn pay<T: Fn(u32) -> Vec<T>>(cart: &Cart) {",
                Some(("pay", Some("cart: &Cart"))),
            ),
            ("a.rs", "    fn inside(&self) -> bool {", Some(("inside", Some("")))),
            ("a.rs", "pub struct Id(u64);", Some(("Id", Some("u64")))),
            ("a.rs", "const WIDE: f32 = 1.0;", Some(("WIDE", None))),
            ("a.rs", "    const WIDE: f32 = 1.0;", None),
            ("a.rs", "    if ready(it) {", None),
            ("a.rs", "    } else if ready(it) {", None),
            ("a.rs", "    for it in all(it) {", None),
            ("a.rs", "    let it = match all(it) {", None),
            ("a.rs", "        Some(it) => {", None),
            ("a.rs", "        Some(Came {", None),
            ("a.rs", "    all.push(Came {", None),
            ("a.rs", "    each(all).map(|it| {", None),
            ("a.rs", "// type of thing", None),
            ("a.rs", "mod far;", None),
            ("a.ts", "export const pay = async (cart: Cart) => {", Some(("pay", Some("cart: Cart")))),
            ("a.ts", "export default class Cart extends Base {", Some(("Cart", None))),
            ("a.ts", "  async pay(cart: Cart): Promise<void> {", Some(("pay", Some("cart: Cart")))),
            ("a.ts", "  cart.each(it => {", None),
            ("a.ts", "  describe('it', () => {", None),
            ("a.ts", "  each(all).then(function () {", None),
            ("a.ts", "  pay(cart) {", Some(("pay", Some("cart")))),
            (
                "a.tsx",
                "function Row({ name, on: { x } }: { name: string }, id) {",
                Some(("Row", Some("name and on: { x } and id"))),
            ),
            ("a.py", "    async def pay(self, cart):", Some(("pay", Some("cart")))),
            ("a.go", "func (c *Cart) Pay(id string) error {", Some(("Pay", Some("id string")))),
            ("A.java", "    public static void main(String[] all) {", None),
            ("a.css", ".pay:hover { color: red }", Some((".pay:hover", None))),
            ("a.css", "  50% {", None),
            ("a.css", "  color: red;", None),
            ("a.md", "## How one pays", Some(("How one pays", None))),
            ("a.md", "class of its own", None),
            ("a.json", "  \"type\": {", None),
            ("Makefile", "type a (b) {", None),
        ] {
            let is = named(path, line)
                .and_then(|(name, _)| Some((name, taken(&line[line.find(name)?..]).map(|it| it.join(" and ")))));
            let want = want.map(|(name, takes): (_, Option<&str>)| (name, takes.map(str::to_owned)));
            assert_eq!(is, want, "{line}");
        }
    }
}
