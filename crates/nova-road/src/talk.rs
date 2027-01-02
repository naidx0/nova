//! A talk on the phone: what was said and done, in the words of the window, and what an agent wrote as finished parts of a
//! page. Nothing that comes from a computer is a part of the page itself: its signs are written out as signs.
use nova_desk::{AtBox, Desk, Is, Line, Row, RowId, View, sources, words};
use nova_model::{
    Kind, ThingId, Who,
    files::{self, FileKind},
    rooms::May,
};
use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd, html};
use serde_json::{Value, json};
use std::cell::Cell;

/// Outputs can be long, and a phone shows their end.
const OUT: usize = 8_000;

pub fn name(id: RowId) -> String {
    format!("{}-{:?}", id.item, id.part)
}

/// The row that is called so, as the page has it.
pub fn find(desk: &Desk, thread: ThingId, row: &str) -> Option<RowId> {
    desk.talk(thread).rev().map(|it| it.id).find(|id| name(*id) == row)
}

pub fn from<'a>(desk: &'a Desk, who: &'a Who) -> Option<&'a str> {
    match who {
        Who::Me => None,
        Who::Person(person) => Some(&person.name),
        Who::Caller(by) => Some(&by.name),
        Who::Agent(id) => Some(desk.thing(*id).map_or("Another agent", |t| t.name.as_str())),
    }
}

/// Whether this row looks the same as long as it has its number. Of all others something is known beside the talk: how a
/// session or a file is called, who may answer, how a helper fares, or what time it is.
fn stays(row: &Row) -> bool {
    match &row.is {
        Is::Said(m) => *m.by == Who::Me && m.files.is_empty(),
        // Six signs could be a helper, also one that only comes.
        Is::Words { text, live: false } | Is::Head { says: text, .. } => {
            let names = Cell::new(false);
            words::helpers_by_name(&words::citations(text, false), |_| {
                names.set(true);
                None::<(String, &str)>
            });
            !names.get()
        }
        // Of pictures the page has only their names and files.
        Is::Work(line) => !line.live && line.to.is_none() || row.inside > 0 && !line.pictures.is_empty(),
        // All that these say was put together when they got their number.
        Is::Fold { .. } | Is::Rest { .. } | Is::Live { .. } | Is::Chapter { .. } | Is::Thinks { .. } => true,
        Is::Service { .. } | Is::Change { .. } | Is::Quiet { .. } | Is::Files(_) | Is::Saw(_) | Is::Read { .. } => true,
        Is::Passed { .. } | Is::Job { .. } | Is::Made(_) | Is::Plan { .. } | Is::Ask(_) => false,
        Is::Words { live: true, .. } | Is::Shared(_) | Is::Speaks(_) | Is::End(_) | Is::Over(..) => false,
    }
}

/// The row as the page has it, and whether it `stays`.
pub fn row(desk: &Desk, thread: ThingId, allowed: May, at: usize) -> Option<(Value, bool)> {
    let row = desk.row(thread, at)?;
    #[cfg(test)]
    super::MADE.set((super::MADE.get().0, super::MADE.get().1 + 1));
    // Who waits under the words of Nova changes without them.
    let stays = stays(&row) && !(desk.nova() == Some(thread) && matches!(row.is, Is::Words { .. }));
    // The last of what agents said leads to all of it.
    let quiet = matches!(row.is, Is::Work(_)) && !row.over && !row.wrong;
    let follows = (desk.follows_at(thread) == Some(row.id.item)).then(|| desk.follows(thread));
    let mut shown = match row.is {
        Is::Said(mut m) if m.to.is_some() => {
            let (to, more) = m.to.take().unwrap_or_default();
            let opens = m.text.contains('\n') || m.text.len() > nova_model::LINE;
            json!({"passed":[{"answer":false, "between":to, "more":more, "says":nova_model::plain_line(m.text)}], "out":(opens && m.open).then_some(m.text), "opens":opens, "open":m.open,
                "note":m.note, "again":m.again, "back":m.back, "backs":m.back_says(), "now":m.now})
        }
        Is::Said(m) => {
            let says = m.says();
            let said = if desk.nova() == Some(thread) { words::said_with(&says) } else { (&*says, None) };
            json!({"text":said.0, "to":m.asked, "by":(*m.by == Who::Me && m.by_nova.is_none()).then_some("you"), "step":m.by_nova.map(|it| words::before(it).unwrap_or_default()), "from":from(desk, m.by), "note":m.note,
                "with":said.1.map(|it| it.0), "again":m.again, "back":m.back, "backs":m.back_says(), "now":m.now,
                "files":m.files.iter().map(|it| desk.is_called(it)).collect::<Vec<_>>()})
        }
        Is::Words { text, live } => {
            let waits = |it: &nova_desk::Asking| json!({"thread":it.thing, "name":it.name, "asks":it.asks});
            let waits = desk.asking(thread, at).iter().map(waits).collect::<Vec<_>>();
            let mut said = json!({"text":desk.by_name(thread, &words::citations(text, live)), "md":true, "live":live});
            if !waits.is_empty() {
                said["waits"] = waits.into();
            }
            said
        }
        Is::Ask(q) if q.open && (allowed != May::Ask || q.wants.is_some() && desk.nova().is_none()) => {
            json!({"note":"Waiting for the owner"})
        }
        Is::Ask(q) if q.open => {
            let mut card = super::question(&q);
            // It was put aside here and waits as a line, and so much is ticked in it. No computer is told of either.
            card["aside"] = desk.is_put_aside(thread, AtBox::Asks(q.id)).into();
            card["ticks"] = desk.ticked(thread, q.id).into();
            card
        }
        Is::Ask(q) => {
            json!({"asked":q.text, "wants":q.wants.as_ref().map(|it| &it.thing), "answer":q.answer.as_ref().or(q.yours.as_ref()), "note":q.note})
        }
        // The pictures of a turn that is over, the last of them: a press looks at one.
        Is::Work(line) if row.inside > 0 && !line.pictures.is_empty() => {
            json!({"made":line.pictures.iter().rev().take(3).rev().map(|(path, _, name)| json!({"name":name, "kind":"Picture", "file":path})).collect::<Vec<_>>()})
        }
        Is::Work(line) => work(desk, &line),
        // Each other one in its own line, with what was said last. A press goes there, another shows all of it.
        Is::Passed { all, open } => {
            let one = |it: &nova_desk::Talk| {
                let (newest, name) = (&it.newest, desk.name_then(it.other, it.newest.name));
                let mut line = json!({"answer":newest.to == thread, "between":name, "says":newest.line});
                if !newest.stands().is_empty() {
                    line["stands"] = newest.stands().into();
                } else if it.many > 1 {
                    line["stands"] = words::messages(it.many).into();
                }
                match &it.late[..] {
                    [late] if late.to == thread => line["cancels"] = json!(late.id),
                    // Each of several has its own.
                    [_, _, ..] => {
                        let late = it.late.iter().filter(|it| it.to == thread);
                        line["late"] = late.map(|it| json!({"says":it.line, "cancels":it.id})).collect();
                    }
                    _ => {}
                }
                line
            };
            let said: Vec<_> = all.iter().flat_map(|it| &it.all).collect();
            let whole = |(it, whole): &&(nova_desk::Passed, &str)| {
                let says = if whole.is_empty() { &*it.line } else { whole.trim() };
                // Of several it says whose each is.
                match it.from == thread {
                    _ if said.len() == 1 => says.to_owned(),
                    true => format!("This session\n{says}"),
                    false => format!("{}\n{says}", desk.name_then(it.from, it.name)),
                }
            };
            let out = open.then(|| said.iter().map(whole).collect::<Vec<_>>().join("\n\n"));
            json!({"passed":all.iter().map(one).collect::<Vec<_>>(), "out":out, "opens":true, "open":open, "follows":follows})
        }
        Is::Made(ended) => json!({"made":desk.made(thread, row.id.item, ended).iter().map(|it| {
            let fact = it.port.map(|port| format!("localhost:{port}")).or(it.changes());
            json!({"name":it.name, "kind":it.is, "fact":fact, "old":it.old, "main":it.main, "url":Some(it.url).filter(|it| on_the_net(it)), "file":files::file_path(it.url)})
        }).collect::<Vec<_>>()}),
        Is::Saw(all) => {
            json!({"made":all.iter().rev().take(3).rev().map(|it| json!({"name":it.name, "kind":"Picture", "file":it.kept})).collect::<Vec<_>>()})
        }
        Is::Read { read, open, .. } => pages(read, open),
        Is::Files(all) => json!({"files":all.iter().map(|it| (&it.path, it.added, it.removed)).collect::<Vec<_>>()}),
        Is::Plan { count, .. } => json!({"note":format!("{}, {count}", words::OWN_LIST)}),
        Is::Job { .. } => {
            let job = desk.job(thread, row.id, true);
            let sign = match job.ends {
                it if it.failed > 0 => Some("cross"),
                it if it.over < it.all => None,
                it => Some(if it.stopped + it.aside > 0 { "none" } else { "check" }),
            };
            let older = desk.trace(desk.work_of(thread)).is_some_and(|it| it.many_among(&job.among).1);
            json!({"job":job.name, "sign":sign, "asks":job.asks > 0, "result":job.says(), "wrong":job.ends.failed > 0, "follows":job.messages, "among":json!({"who":job.among.who, "older":older}), "crew":super::crew(desk, thread, job.crew)})
        }
        // What it did, and what came of that or how long it took. In Nova's own talk only that.
        Is::Fold { took, about, failed, open } if desk.nova() != Some(thread) && !about.is_empty() => {
            let took = words::took(took).unwrap_or_default();
            let result = [failed, &*took].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(", ");
            json!({"fold":about, "result":result, "wrong":!failed.is_empty(), "open":open})
        }
        Is::Fold { took, open, .. } => json!({"fold":words::worked(took), "open":open}),
        Is::Chapter { name, wrong, figure, changes, open, .. } => {
            json!({"line":name, "sign":if wrong { "cross" } else { "check" }, "result":figure, "wrong":wrong, "lines":changes.map(|it| (it.added, it.removed)), "open":open})
        }
        // What it says before it begins is the line of what it did then, and opens into that.
        Is::Head { says, works, wrong, figure, changes, open } => {
            let says = nova_model::plain_line(&desk.by_name(thread, &words::citations(says, false)));
            let sign = if works {
                "works"
            } else if wrong {
                "cross"
            } else {
                "check"
            };
            json!({"line":says, "sign":sign, "result":figure, "wrong":wrong, "lines":changes.map(|it| (it.added, it.removed)), "head":true, "folds":true, "open":open})
        }
        Is::Thinks { text, open, .. } => {
            json!({"line":nova_model::plain_line(&text), "open":open, "whole":open.then_some(text)})
        }
        Is::Service { name, says, figure, open, .. } => {
            json!({"line":format!("{name} {says}"), "result":figure, "open":open})
        }
        Is::Change { path, out, changes, open } => {
            // One reads it from its beginning.
            let out = out.trim_end();
            json!({"line":words::short_path(path), "lines":(changes.added, changes.removed), "open":open, "changed":true, "bare":out.is_empty(),
                "out":open.then(|| &out[..out.floor_char_boundary(OUT)]), "more":open && out.len() > OUT})
        }
        Is::Quiet { says, figure, wrong, open, .. } => {
            json!({"line":says, "result":figure, "wrong":wrong, "folds":true, "open":open})
        }
        Is::Live { it, .. } if it.runs => {
            json!({"now":[{"says":format!("{} {}", it.who, it.words()).trim(), "wrong":it.wrong}]})
        }
        // Several steps in one line, which opens into them.
        Is::Live { it, .. } if it.many > 1 => {
            json!({"line":it.words(), "result":it.came, "lines":it.changes.map(|it| (it.added, it.removed)), "folds":true, "open":it.shows})
        }
        // Over, it opens as each other step does.
        Is::Live { it, .. } => {
            let open = it.open.as_ref();
            let out = open.map(|it| &it.out[it.out.ceil_char_boundary(it.out.len().saturating_sub(OUT))..]);
            json!({"verb":it.who, "thing":it.words(), "lines":it.changes.map(|it| (it.added, it.removed)),
                "result":if it.wrong.is_empty() { &it.came } else { &it.wrong }, "wrong":it.broken, "open":open.is_some(),
                "whole":open.map(|it| &it.whole).filter(|whole| !whole.is_empty()), "out":out, "changed":it.changes.is_some()})
        }
        // Of those who helped it says how many failed.
        Is::Rest { about, open, .. } => {
            json!({"line":about, "wrong":about.contains(words::FAILED), "folds":true, "open":open})
        }
        Is::Shared(it) => json!({"shared":it.id, "name":it.name, "kind":it.is, "open":it.open}),
        Is::End(words) => json!({"note":words}),
        Is::Over(end, why) => {
            let all = [&*end.says, &end.tests, &why];
            json!({"note":all.into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(". ")})
        }
        // In the talk of a helper also where it ran from there on.
        Is::Speaks(who) => {
            let run = desk.run_from(thread, row.id.item, who);
            json!({"note":run.map_or_else(|| desk.speaker(thread, who).name, |it| it.brief)})
        }
    };
    shown["id"] = json!(name(row.id));
    // The page keeps the room for them.
    if shown["open"] == true {
        let (comes, kept) = desk.lines_to_come(thread, row.id);
        if comes > 0 {
            (shown["comes"], shown["kept"]) = (json!(comes), json!(kept));
        }
    }
    if row.inside > 0 {
        shown["inside"] = json!(row.inside);
        // While it works a step that failed says so quietly, once another one put it right.
        if quiet && !shown["wrong"].is_null() {
            shown["wrong"] = json!(false);
        }
    }
    Some((shown, stays))
}

/// What nobody has read stands under the talk, as a message with its way back into the box.
pub fn waits(desk: &Desk, thread: ThingId) -> Vec<Value> {
    let one = |it: nova_desk::Waits| {
        let id = RowId { item: it.item, part: nova_desk::Part::Item };
        json!({"id":name(id), "text":it.text, "by":"you", "note":it.note.as_deref().unwrap_or(words::QUEUED), "again":false,
            "waits":!it.sent, "back":it.changes, "backs":words::TAKE_BACK, "now":it.now, "files":it.files.iter().map(|it| desk.is_called(it)).collect::<Vec<_>>()})
    };
    desk.said_waiting(thread).into_iter().map(one).collect()
}

/// How many pages an answer was looked up on, and once that was tapped which. An address says its site by itself.
fn pages(read: &nova_model::sources::Read, open: bool) -> Value {
    let one = |it: &sources::Source| {
        let site = Some(it.site).filter(|_| it.name != sources::bare(it.address));
        json!({"name":it.name, "site":site, "url":Some(it.address).filter(|it| on_the_net(it))})
    };
    let no = |(page, why): (&nova_model::sources::Page, nova_model::sources::Unread)| {
        format!("{}: {}", sources::bare(&page.address), why.words())
    };
    let all = open.then(|| sources::list(read).iter().map(one).collect::<Vec<_>>());
    let not = open.then(|| read.unread().map(no).chain(sources::searches(read).map(Into::into)).collect::<Vec<_>>());
    json!({"pages":sources::says(read), "open":open, "all":all, "rest":sources::rest(read).filter(|_| open), "not":not})
}

fn work(desk: &Desk, it: &Line) -> Value {
    let out = if it.out.is_empty() { it.result } else { &it.out }.trim_end();
    let there = |id: &ThingId| desk.thing(*id).is_some_and(|it| matches!(it.kind, Kind::Thread { .. }));
    json!({"verb":it.verb, "thing":it.thing, "times":(it.times > 1).then(|| words::many(it.times, "time", "times")),
        "lines":it.changes.map(|it| (it.added, it.removed)), "result":it.came(), "wrong":it.wrong.is_some(),
        "thread":it.to.and_then(View::thing).filter(there), "open":it.open, "live":it.live, "bare":it.is_bare() || it.leads.is_some(),
        "whole":Some(it.whole.trim()).filter(|whole| it.open && !whole.is_empty() && *whole != it.thing),
        "out":it.open.then(|| &out[out.ceil_char_boundary(out.len().saturating_sub(OUT))..]),
        "changed":it.changes.is_some(), "last":Some(it.last.join("\n")).filter(|it| !it.is_empty())})
}

/// A site that only the computer itself has is none for a phone.
fn on_the_net(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && words::door(url).is_none()
}

/// What an agent wrote, as parts of a page: a paragraph, a table, a list each. So while it writes, all above the last one
/// stays as it is, with the place of whoever reads there.
pub fn read(text: &str, live: bool) -> Vec<String> {
    let (text, _) = nova_model::marks::out(text);
    let text = words::drives(&text);
    if !live {
        return parts(&text, false);
    }
    let (from, last) = words::on_its_way(&text);
    let open = text[from..].lines().filter(|it| it.trim_start().starts_with("```")).count() % 2 == 1;
    [parts(&text[..from], false), parts(&last, open)].concat()
}

/// The pictures of an answer, `compare` and `pictures`, each with its place. The page asks for them when they are in sight,
/// and a press shows one large.
fn shots(two: bool, text: &str) -> Option<String> {
    let mut lines = text.lines().map(str::trim).filter(|it| !it.is_empty()).peekable();
    let title = lines.next_if(|it| it.starts_with("title "));
    let all = lines.map(words::shot).collect::<Option<Vec<_>>>()?;
    if all.is_empty() || two && all.len() != 2 {
        return None;
    }
    let title = title.map_or(String::new(), |it| format!("<p>{}</p>", sign(it[6..].trim())));
    let one = |(at, (file, says)): (usize, (&str, &str))| {
        let says = if two && says.is_empty() { ["Before", "After"][at] } else { says };
        let name = sign(if says.is_empty() { file } else { says });
        let under = if says.is_empty() { String::new() } else { format!("<small>{}</small>", sign(says)) };
        let file = sign(file);
        format!(
            "<span class=\"shot\" role=\"button\" aria-label=\"Open {name}\" data-file=\"{file}\"><i></i>{under}</span>"
        )
    };
    let all: String = all.into_iter().enumerate().map(one).collect();
    Some(format!("{title}<div class=\"shots{}\">{all}</div>\n", if two { " both" } else { "" }))
}

fn sign(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

/// How words begin and end that lead there: to the net, to a file on the computer, or nowhere.
fn way(to: &str) -> (String, &'static str) {
    if on_the_net(to) {
        (format!("<a class=\"goes\" href=\"{}\">", sign(to)), "</a>")
    } else if words::is_file(to) {
        let kind = FileKind::of(&words::file_link(to).0).word();
        (format!("<span class=\"goes\" role=\"button\" data-kind=\"{kind}\" data-file=\"{}\">", sign(to)), "</span>")
    } else if to.starts_with(words::DID) {
        ("<small>".into(), "</small>")
    } else if words::offered(to).is_some() {
        (String::new(), "")
    } else {
        ("<code>".into(), "</code>")
    }
}

/// Whether this begins the number of a page, as an agent wrote it: a link to the net that says no more than that.
fn cites(all: &[Event]) -> bool {
    let Some((Event::Start(Tag::Link { dest_url, .. }), behind)) = all.split_first() else { return false };
    let words = behind.iter().map_while(|it| if let Event::Text(it) = it { Some(&**it) } else { None });
    on_the_net(dest_url) && sources::number(&words.collect::<String>()).is_some()
}

/// `open`: its last fence is not at its end yet.
fn parts(text: &str, open: bool) -> Vec<String> {
    let raw = |words: String| Event::InlineHtml(CowStr::from(words));
    let (mut ends, mut diff, mut drawn) = (vec![], false, None::<(bool, String)>);
    let events: Vec<_> =
        Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS)
            .collect();
    let small: Vec<_> = (0..events.len()).map(|at| cites(&events[at..])).collect();
    let last = events.iter().rposition(|it| matches!(it, Event::End(TagEnd::CodeBlock)));
    let events = events.into_iter().zip(small).enumerate().flat_map(|(at, (event, small))| match event {
        Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(what))) if matches!(&*what, "compare" | "pictures") => {
            drawn = Some((&*what == "compare", String::new()));
            vec![]
        }
        Event::Text(words) if let Some((_, all)) = &mut drawn => {
            all.push_str(&words);
            vec![]
        }
        Event::End(TagEnd::CodeBlock) if let Some((two, all)) = drawn.take() => {
            if !open || last != Some(at) {
                return match shots(two, &all) {
                    Some(it) => vec![raw(it)],
                    // One with a mistake in it stands there as its words.
                    None => vec![Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)), Event::Text(all.into()), event],
                };
            }
            // Its last line may be half of one.
            let there = if text.ends_with('\n') { &*all } else { &all[..all.trim_end().rfind('\n').unwrap_or(0)] };
            vec![raw(shots(two, there).unwrap_or_else(|| "<div class=\"shots\"></div>\n".into()))]
        }
        // Nobody writes into the page itself.
        Event::Html(words) | Event::InlineHtml(words) => vec![Event::Text(words)],
        // What an agent writes on a line of its own stands on one, as in a terminal.
        Event::SoftBreak => vec![Event::HardBreak],
        Event::Code(words) => match words::site(&words) {
            Some((url, _)) if on_the_net(&url) => vec![raw(format!("{}{}</a>", way(&url).0, sign(&words)))],
            _ if words::is_file(&words) => {
                let ((begins, ends), (folder, name)) = (way(&words), words.split_at(words::name_in(&words)));
                let folder =
                    if folder.is_empty() { String::new() } else { format!("<span hidden>{}</span>", sign(folder)) };
                vec![raw(format!("{begins}{folder}{}{ends}", sign(name)))]
            }
            _ => vec![raw(format!("<code>{}</code>", sign(&words)))],
        },
        Event::Start(Tag::Link { dest_url, .. }) if small => {
            ends.push("</a>");
            vec![raw(format!("<a class=\"cites\" href=\"{}\">", sign(&dest_url)))]
        }
        // A picture from somewhere would tell that somebody reads it.
        Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
            let (begins, end) = way(&dest_url);
            ends.push(end);
            vec![raw(begins)]
        }
        Event::End(TagEnd::Link | TagEnd::Image) => vec![raw(ends.pop().unwrap_or_default().into())],
        Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(what))) => {
            diff = &*what == "diff";
            let drawn = (&*what == "mermaid")
                .then(|| raw("<small>A diagram. The window on your computer draws it.</small>".into()));
            std::iter::once(Event::Start(Tag::CodeBlock(CodeBlockKind::Indented))).chain(drawn).collect()
        }
        Event::End(TagEnd::CodeBlock) => {
            diff = false;
            vec![event]
        }
        Event::Text(words) if diff => {
            let line = |line: &str| {
                let is = match line.as_bytes() {
                    [b'+', b'+', b'+', ..] | [b'-', b'-', b'-', ..] | [b'@', ..] => "where",
                    [b'+', ..] => "added",
                    [b'-', ..] => "less",
                    _ => return raw(sign(line)),
                };
                raw(format!("<span class=\"{is}\">{}</span>", sign(line)))
            };
            words.split_inclusive('\n').map(line).collect()
        }
        event => vec![event],
    });
    let (mut all, mut one, mut deep) = (vec![], vec![], 0);
    for event in events {
        match event {
            Event::Start(_) => deep += 1,
            Event::End(_) => deep -= 1,
            _ => {}
        }
        one.push(event);
        if deep == 0 {
            let mut out = String::new();
            html::push_html(&mut out, one.drain(..));
            // A sign that an agent wrote is no bare one, so these are only what the line above wrote. A table scrolls by
            // itself, and not the page with it. The page takes no styles from outside.
            let ours = [
                ("<table>", "<div class=\"wide\"><table>"),
                ("</table>", "</table></div>"),
                ("<td style=\"text-align: ", "<td align=\""),
                ("<th style=\"text-align: ", "<th align=\""),
            ];
            all.push(ours.iter().fold(out, |out, (theirs, ours)| out.replace(theirs, ours)));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It stood there as its words, with the paths of the pictures in it.
    #[test]
    fn the_pictures_of_an_answer_have_their_places_on_the_phone() {
        let two = "```compare\ntitle The till\nwas.png | Last week\n/a b/is.png\n```\n";
        let html = read(two, false).concat();
        assert!(html.contains("<p>The till</p>") && html.contains("class=\"shots both\""), "{html}");
        for (file, says) in [("was.png", "Last week"), ("/a b/is.png", "After")] {
            let place = format!("data-file=\"{file}\"><i></i><small>{says}</small>");
            assert!(html.contains(&place), "{place} in {html}");
        }
        let row = "Here:\n\n```pictures\none.png | A \"new\" <b>one</b>\ntwo.png\n```\n\nDone.";
        let all = read(row, false);
        assert_eq!((all.len(), all[1].matches("<i></i>").count()), (3, 2), "{all:?}");
        assert!(all[1].contains("&lt;b>") && !all[1].contains("<pre>") && !all[1].contains("| A"), "{all:?}");
        // One with a mistake in it stands there as its words, as it does in the window.
        for wrong in ["```compare\none.png\n```\n", "```pictures\nhttps://example.com/x.png\n```\n", "```pictures\n```"]
        {
            let html = read(wrong, false).concat();
            assert!(html.contains("<pre>") && !html.contains("shots"), "{html}");
        }
        // Half a path is none. The place of a picture is there once its line is whole.
        let html = read("```pictures\none.png | One\nshots/tw", true).concat();
        assert!(html.contains("data-file=\"one.png\"") && !html.contains("shots/tw"), "{html}");
        assert!(!read("```pictures\none", true).concat().contains("data-file"));
        // Between two lines nothing of it stands there as words either.
        for begins in ["```compare\none.png\n", "```pictures\n", "```compare\n"] {
            let html = read(begins, true).concat();
            assert!(html.contains("class=\"shots\"") && !html.contains("<pre>"), "{begins}: {html}");
        }
        let html = read("```pictures\none.png\n", true).concat();
        assert!(html.contains("data-file=\"one.png\""), "its line is whole: {html}");
    }

    #[test]
    fn a_codex_file_citation_is_a_file_on_the_phone() {
        let mark = r#":codex-file-citation{path="/work/May total.xlsx" artifact_kind="workbook" purpose="output"}"#;
        for live in [false, true] {
            let html = read(&words::citations(mark, live), live).concat();
            assert!(
                html.contains("data-file=\"/work/May%20total.xlsx\"") && html.contains(">May total.xlsx</span>"),
                "{html}"
            );
            assert!(!html.contains("codex-file") && !html.contains("artifact_kind"));
        }
    }

    /// As in the window: small, and it leads to the page. A word is a word.
    #[test]
    fn a_number_that_an_agent_wrote_for_a_page_is_small_on_the_phone() {
        let text = "Good [1](https://harbour.example/a?b=1)[[2]](https://town.example/). See [the town](https://town.example/) and [3](a.rs).";
        let html = read(text, false).concat();
        assert!(html.contains("<a class=\"cites\" href=\"https://harbour.example/a?b=1\">1</a>"), "{html}");
        assert!(html.contains("<a class=\"cites\" href=\"https://town.example/\">[2]</a>"), "{html}");
        assert!(html.contains("<a class=\"goes\" href=\"https://town.example/\">the town</a>"), "{html}");
        assert!(html.contains("data-file=\"a.rs\">3</span>"), "a file is one also with such a name: {html}");
    }

    #[test]
    fn what_an_agent_signals_is_a_line_on_the_phone() {
        let text = "Good.\n\n::browser-complete{title=\"Checked the shop\"}\n\n:codex-followup[Print it]{prompt=\"Print the letter.\"}";
        for live in [false, true] {
            let html = read(&words::citations(text, live), live).concat();
            assert!(html.contains("<small>It says: Checked the shop</small>") && html.contains("Print it"), "{html}");
            assert!(!html.contains("::") && !html.contains("prompt") && !html.contains("nova:"), "{html}");
        }
    }

    #[test]
    fn citation_files_markdown_workbooks_keep_their_names_on_the_phone() {
        for live in [false, true] {
            let md =
                r#"[May #2](May #2.xlsx) [time](Reports/10:30.xlsx) [in quotes](12" pipe.xlsx) [a line](a#b.rs#L12)"#;
            let html = read(md, live).concat();
            for (name, path, line) in [
                ("May #2", "May #2.xlsx", None),
                ("time", "Reports/10:30.xlsx", None),
                ("in quotes", "12\" pipe.xlsx", None),
                ("a line", "a#b.rs", Some(12)),
            ] {
                let part = html.split_once(&format!(">{name}</span>")).unwrap_or_else(|| panic!("{html}")).0;
                let to = part.rsplit_once("data-file=\"").unwrap().1.trim_end_matches('"');
                assert_eq!(words::file_link(to), (path.to_owned(), line), "{html}");
            }
            let example = read("`[May #2](May #2.xlsx)`", live).concat();
            assert!(example.contains("<code>[May #2](May #2.xlsx)</code>"), "{example}");
        }
    }

    #[test]
    fn what_an_agent_wrote_is_a_part_of_the_page_and_never_more() {
        let one = |text: &str| read(text, false).concat();
        for bad in ["<img src=x onerror=alert(1)>", "<script>alert(1)</script>", "Hi <b onclick=x>you</b>"] {
            let page = one(bad);
            assert!(page.contains("&lt;") && !["<img", "<script", "<b "].iter().any(|it| page.contains(it)), "{page}");
        }
        assert_eq!(one("[here](javascript:alert(1))"), "<p><code>here</code></p>\n");
        assert_eq!(
            one("[here](https://a.test/?q=\"><i>)"),
            "<p><a class=\"goes\" href=\"https://a.test/?q=&quot;>&lt;i>\">here</a></p>\n"
        );
        assert_eq!(one("[here](https://a.test)"), "<p><a class=\"goes\" href=\"https://a.test\">here</a></p>\n");
        assert_eq!(
            one("[the shop](http://localhost:3000/)"),
            "<p><code>the shop</code></p>\n",
            "only the computer has it"
        );
        assert_eq!(
            one("![a cat](https://a.test/cat.png)"),
            "<p><a class=\"goes\" href=\"https://a.test/cat.png\">a cat</a></p>\n",
            "nothing is fetched by itself"
        );
        let kind = FileKind::Text.word();
        let there = |says: &str| {
            format!(
                "<p><span class=\"goes\" role=\"button\" data-kind=\"{kind}\" data-file=\"src/pay.ts:41\">{says}</span></p>\n"
            )
        };
        assert_eq!(
            one("`src/pay.ts:41`"),
            there("<span hidden>src/</span>pay.ts:41"),
            "its name, and all of its path for who copies it"
        );
        assert_eq!(one("[the till](src/pay.ts:41)"), there("the till"));
        assert_eq!(one("`npm run dev`"), "<p><code>npm run dev</code></p>\n");
        assert_eq!(one("one\ntwo"), "<p>one<br />\ntwo</p>\n");
        let table = one("| Day | Sum |\n|---|---:|\n| `<td style=\"text-align: x` | 2 |");
        assert!(table.starts_with("<div class=\"wide\"><table>") && table.trim_end().ends_with("</div>"), "{table}");
        assert!(table.contains("<td align=\"right\">2</td>") && table.contains("&lt;td style="), "{table}");
    }

    #[test]
    fn a_change_has_its_colours_and_a_diagram_says_where_it_is_drawn() {
        let diff = read("```diff\n--- a\n@@ -1 +1 @@\n one\n-<b>\n+two\n```", false);
        assert_eq!(diff.len(), 1);
        for line in [
            "<span class=\"where\">--- a\n</span>",
            "<span class=\"where\">@@ -1 +1 @@\n</span>",
            " one\n",
            "<span class=\"less\">-&lt;b>\n</span>",
            "<span class=\"added\">+two\n</span>",
        ] {
            assert!(diff[0].contains(line), "{line} in {diff:?}");
        }
        let plain = read("```rust\n-1\n```\n\n```mermaid\npie\n```", false);
        assert!(plain.len() == 2 && !plain[0].contains("<span") && plain[1].contains("draws it"), "{plain:?}");
    }

    #[test]
    fn while_it_writes_only_the_last_thought_is_made_anew() {
        let text = "## Why\n\nIt was **slow** because\n\n- of one\n- and two\n\n| Day |\n|---|\n| Monday |\n\nSo **it is** done.";
        let whole = read(text, false);
        assert_eq!(whole.len(), 5, "each thought is one: {whole:?}");
        assert_eq!(
            read("## Why\n\nIt was **slow", true)[1],
            "<p>It was <strong>slow</strong></p>\n",
            "no bare signs meanwhile"
        );
        for end in 1..text.len() {
            let now = read(&text[..end], true);
            let done = now.len().saturating_sub(1);
            assert_eq!(now[..done], whole[..done], "what stands above moves under who reads it: {:?}", &text[..end]);
        }
    }
}
