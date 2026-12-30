//! `hunt fill <file> <sessions> <items> <long>` then `hunt read <file>`, `hunt write <file>`, `hunt delete <file>`, `hunt logs <file> <answers>`.
#![allow(clippy::all, clippy::unwrap_used, clippy::pedantic)]
use nova_model::{*, health::Tokens};
use nova_store::{Keep, Store, logs::{Logs, Answer, Place}};
use std::{path::Path, time::{Duration, Instant}, collections::HashMap};

fn talk(n: usize) -> String {
    let parts = ["ba","re","sto","ki","lum","ner","pa","tri","von","de","sa","gil","mo","fe","chu","wen"];
    let word = |i: usize| {
        let luck = (n * 40 + i).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 24;
        let which = (luck & 0x3FFF).min(luck >> 14 & 0x3FFF).min(luck >> 28 & 0x3FFF);
        [which & 15, which >> 4 & 15, which >> 8 & 15, which >> 12 & 15].map(|it| parts[it]).concat()
    };
    (0..40).map(word).collect::<Vec<_>>().join(" ")
}
fn body(n: usize) -> Body {
    let text = if n % 100_003 == 777 { format!("{} needle", talk(n)) } else { talk(n) };
    match n % 10 {
        0 => Body::Said(Said { by: Who::Me, text, files: vec![], pick: None, sent: Sent::Taken, answers: vec![], left_out: false }),
        9 => Body::Ended(Ended { agent: "claude".into(), model: Some("opus".into()), took: 60_000,
            spent: Some(Spent { input: Some(1000), output: Some(500), cached: Some(9000), ..Spent::default() }), ..Ended::default() }),
        1..4 => Body::Words { text, done: true },
        _ => Body::Call(Call { tool: Tool::Read, target: format!("src/{n}.rs"), result: "120 lines".into(), out: text, state: CallState::Done, took: Some(12), ..Call::default() }),
    }
}
fn ms(d: Duration) -> f64 { d.as_secs_f64() * 1e3 }
fn time(what: &str, n: usize, mut f: impl FnMut() -> usize) {
    let mut all = vec![]; let mut out = 0;
    for _ in 0..n { let t = Instant::now(); out = f(); all.push(ms(t.elapsed())); if all.iter().sum::<f64>() > 6_000.0 { break } }
    all.sort_by(f64::total_cmp);
    println!("{what:44} mid {:>10.3} ms  [{:.3} .. {:.3}] n={} out={out}", all[all.len()/2], all[0], all[all.len()-1], all.len());
}
fn fill(file: &Path, sessions: usize, items: usize, long: usize) {
    let _ = std::fs::remove_file(file);
    let mut s = Store::open(file).unwrap();
    let spaces: Vec<_> = (0..20).map(|_| WorkspaceId::new()).collect();
    let ids: Vec<_> = (0..sessions).map(|_| ThingId::new()).collect();
    s.write(Keep::Soon, |w| {
        for (n, id) in spaces.iter().enumerate() { w.put_workspace(Workspace::new(*id, format!("Project {n}"), Some(format!("/home/me/p{n}")), w.now))?; }
        for (n, id) in ids.iter().enumerate() {
            let kind = match n % 10 { 8 => Kind::Terminal { shell: None }, 
                9 => serde_json::from_value(serde_json::json!({"page":{"url":format!("https://example.com/{n}"),"profile":"mine"}})).unwrap(), _ => Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: Some("opus".into()), effort: None }) } };
            let at = w.now - (sessions - n) as i64 * 600_000;
            let mut t = Thing { line: talk(n).chars().take(100).collect(), mark: Mark::Seen, settled: n % 3 == 0, from: (n % 7 == 3).then(|| ids[n / 2]),
                ..Thing::new(*id, spaces[n % 20], kind, format!("Session {n} about {}", talk(n + 9).chars().take(24).collect::<String>()), at) };
            t.touched = at;
            w.put_thing(t)?;
        }
        Ok(())
    }).unwrap();
    // One long talk, the first; all others share the rest, interleaved.
    let mut n = 0;
    while n < items {
        s.write(Keep::Soon, |w| {
            for _ in 0..5_000 { if n >= items { break }
                let of = if n < long { ids[0] } else { ids[1 + n % (sessions - 1)] };
                w.add(of, ItemId::new(), None, body(n))?; n += 1; }
            Ok(())
        }).unwrap();
    }
    println!("filled {} MB", std::fs::metadata(file).unwrap().len() >> 20);
}
fn first(s: &mut Store) -> (ThingId, Vec<ThingId>) {
    let all: Vec<ThingId> = s.rows(0).unwrap().into_iter().filter_map(|r| if let Row::Thing(t) = r { Some(t) } else { None }).filter(|t| t.is_thread()).map(|t| t.id).collect();
    let long = *all.iter().find(|t| s.finder().is_ok() && s.older(**t, u64::MAX, 1).unwrap().first().is_some_and(|i| i.n >= 900)).unwrap();
    (long, all)
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let file = Path::new(&a[2]);
    let num = |n: usize| a[n].parse::<usize>().unwrap();
    match &*a[1] {
        "fill" => fill(file, num(3), num(4), num(5)),
        "read" => read(file),
        "write" => write(file),
        "delete" => delete(file),
        "catch" => catch(file),
        "logs" => logs(file, num(3)),
        _ => panic!(),
    }
}
fn read(file: &Path) {
    time("open the file", 5, || { Store::open(file).unwrap(); 0 });
    let mut s = Store::open(file).unwrap();
    let (long, all) = first(&mut s);
    println!("== {} threads, long {long}", all.len());
    let since = s.rev();
    let far = all[all.len() / 2];
    time("rows(0): the whole list, under the lock", 7, || s.rows(0).unwrap().len());
    time("rows(since)", 7, || s.rows(since).unwrap().len());
    time("open the long talk at its end (100)", 7, || s.open_thread(long, 0, None, 100).unwrap().len());
    time("open it, changed since the start of time", 5, || s.open_thread(long, 1, None, 100).unwrap().len());
    time("older 100 from the middle", 7, || s.older(long, 500, 100).unwrap().len());
    // Tools of agents: each of these holds the lock of the engine.
    let id = far.0.simple().to_string(); let end = &id[id.len() - 6..];
    macro_rules! w { ($what:expr, $w:ident => $f:expr) => { time($what, 7, || s.write(Keep::Soon, |$w| Ok($f)).unwrap().0) } }
    w!("an empty write", w => { let _ = &w; 0 });
    w!("one thing by id", w => w.thing(far)?.iter().count());
    w!("ending(id): a session by its short id", w => w.ending(end)?.len());
    w!("named(name)", w => w.named("Session 7 about")?.len());
    w!("called_like(words)", w => w.called_like("session 77")?.len());
    w!("pages_at(url)", w => w.pages_at("https://example.com/19")?.len());
    w!("once_at(path)", w => w.once_at("/home/me/x")?.len());
    w!("terminals(command)", w => w.terminals("gh auth login")?.len());
    w!("belong_to", w => w.belong_to(far)?.len());
    w!("started_by", w => w.started_by(far)?.len());
    w!("at_work_for", w => w.at_work_for(far)?);
    w!("sessions(space)", w => w.sessions(WorkspaceId::new())?.len());
    w!("copied", w => w.copied()?.len());
    w!("plans", w => w.plans()?.len());
    w!("drafts", w => w.drafts(far)?.len());
    w!("open_decisions", w => w.open_decisions()?.len());
    w!("errands", w => w.errands()?.len());
    w!("workspaces", w => w.workspaces()?.len());
    w!("busy", w => w.busy()?.len());
    w!("unfinished(long)", w => w.unfinished(long)?.len());
    w!("newest 200(long)", w => w.newest(long, 0, 200)?.len());
    w!("mine(long): last 100 of the person", w => w.mine(long)?.len());
    w!("sent_draft_after(long)", w => w.sent_draft_after(long, since, "xx")? as usize);
    w!("sent_draft_after(long, 0)", w => w.sent_draft_after(long, 0, "xx")? as usize);
    let f = s.finder().unwrap();
    time("things(): the tool find, library, letters", 7, || f.things().unwrap().0.len());
    for (what, text) in [("rare word", "needle"), ("common word", "babareba"), ("most common half word", "ba"), ("one letter", "s"), ("two common", "baba stobaba"), ("no such", "zzzz")] {
        time(&format!("find {what}"), 7, || f.find(text, 50).unwrap().len());
    }
    for n in [3, 4, all.len()] {
        let ids: HashMap<_, _> = all.iter().take(n).map(|id| (*id, ())).collect();
        time(&format!("find_among {n} of a common word"), 5, || f.find_among("ba", 1000, 0, &ids).unwrap().len());
    }
    time("hops of the long talk", 5, || f.hops(long, None, 200).unwrap().0.len());
    time("spent: all turns", 5, || f.spent(0, &|_, _| None).unwrap().len());
    time("made_since(0)", 3, || f.made_since(0, ThingId::new()).unwrap().len());
    time("made_since(an hour ago)", 3, || f.made_since(nova_store::now() - 3_600_000, ThingId::new()).unwrap().len());
    let new = |n: usize| -> nova_model::Piece { nova_model::Piece { id: PieceId::new(), at: n as i64, thing: all[n % all.len()], item: ItemId::new(), from: String::new(), is: Made::File(format!("file:///home/me/{n}.md")),
        name: format!("{n}.md"), line: talk(n).chars().take(100).collect(), topics: vec!["Shop".into()], project: None, wish: None, outside: None, own: false, better: false, before: vec![], on: None, changed: 0, gone: false } };
    s.write(Keep::Soon, |w| { for n in 0..3_000 { w.makes(&format!("m{n}"), new(n))?; } Ok(()) }).unwrap();
    time("library: 3,000 pieces", 5, || f.library(ThingId::new(), 300).unwrap().len());
    time("finds_made one word", 5, || f.finds_made("1234", ThingId::new(), 300).unwrap().len());
    time("changed_since: one piece", 5, || f.changed_since(nova_store::now() + 2_998, ThingId::new()).unwrap().len());
}
fn write(file: &Path) {
    let mut s = Store::open(file).unwrap();
    let (long, all) = first(&mut s);
    let other = all[all.len() / 2];
    let mut n = 0;
    time("a new item, Soon", 200, || { n += 1; s.write(Keep::Soon, |w| w.add(long, ItemId::new(), None, body(n)).map(drop)).unwrap(); 0 });
    time("a new item, Disk", 200, || { n += 1; s.write(Keep::Disk, |w| w.add(long, ItemId::new(), None, body(n)).map(drop)).unwrap(); 0 });
    time("a thing's row, Soon", 200, || { n += 1; s.write(Keep::Soon, |w| w.change_thing(other, |t| t.touched += 1)).unwrap(); 0 });
    // A long answer, saved once a second: 100 letters a time, 400 a second, up to 256 KB.
    for streams in [1usize, 20] {
        for most in [8usize << 10, 64 << 10, 250 << 10] {
            let ids: Vec<_> = (0..streams).map(|k| s.write(Keep::Soon, |w| Ok(w.add(all[k * 3], ItemId::new(), None, Body::Words { text: "x".into(), done: false })?.id)).unwrap().0).collect();
            let more = "word ".repeat(80);
            let (mut t, mut last, mut secs) = (Duration::ZERO, Duration::ZERO, 0);
            for _ in 0..most / 400 {
                for id in &ids { s.grow(*id, &more).unwrap(); }
                let b = Instant::now(); s.save_words().unwrap(); last = b.elapsed(); t += last; secs += 1;
            }
            println!("saving {streams} answers up to {} KB: {secs} saves, all {:.1} ms, usual {:.3} ms, the last {:.3} ms", most >> 10, ms(t), ms(t) / secs as f64, ms(last));
            for (k, id) in ids.iter().enumerate() { let id = *id; let _ = k; s.write(Keep::Soon, |w| { let mut it = w.item(id)?.unwrap(); if let Body::Words { done, .. } = &mut it.body { *done = true } w.put_item(it) }).unwrap(); }
        }
    }
}
fn delete(file: &Path) {
    let mut s = Store::open(file).unwrap();
    let (long, _) = first(&mut s);
    let t = Instant::now(); s.write(Keep::Disk, |w| w.delete_thing(long)).unwrap(); println!("delete the long talk {:.1} ms", ms(t.elapsed()));
    let (t, mut all, mut moves) = (Instant::now(), vec![], vec![]);
    loop { let b = Instant::now(); let more = s.clear().unwrap(); all.push(ms(b.elapsed()));
        if all.len() % 8 == 0 { let b = Instant::now(); s.moves()().unwrap(); moves.push(ms(b.elapsed())); }
        if !more { break } }
    all.sort_by(f64::total_cmp); moves.sort_by(f64::total_cmp);
    println!("clear: {} steps in {:.0} ms, under the lock {:.0} ms, usual {:.2}, longest {:.1}; log moved {} times, usual {:.2}, longest {:.1}", all.len(), ms(t.elapsed()), all.iter().sum::<f64>(), all[all.len()/2], all[all.len()-1], moves.len(), moves.get(moves.len()/2).unwrap_or(&0.0), moves.last().unwrap_or(&0.0));
}
fn logs(file: &Path, answers: usize) {
    let _ = std::fs::remove_file(file);
    let mut l = Logs::open(file).unwrap();
    let names: Vec<String> = (0..answers).map(|n| format!("a{n}")).collect();
    let talks = answers / 100;
    let sess: Vec<String> = (0..talks).map(|n| format!("session-{n}")).collect();
    let now = nova_store::now();
    let mk = |n: usize, twice| Answer { name: &names[n], session: &sess[n / 100 % talks], model: "opus", nova: false, maybe: Some(false), at: now - (answers - n) as i64 * 20_000, tokens: Tokens { input: 100, wrote: 50, ..Tokens::default() }, twice, ..Answer::default() };
    let t = Instant::now();
    for k in 0..talks { l.read("claude", &sess[k], &Place { at: 1, session: sess[k].clone(), ..Place::default() }, (k * 100..(k + 1) * 100).map(|n| mk(n, false))).unwrap(); }
    println!("filled in {:.0} ms", ms(t.elapsed()));
    let mut at = 0;
    time("one more answer of a file", 7, || { at += 1; l.read("claude", &sess[0], &Place::default(), [mk(at, false)].into_iter()).unwrap(); 0 });
    time("the same, of a program that says it twice", 7, || { at += 1; l.read("claude", &sess[0], &Place::default(), [mk(at, true)].into_iter()).unwrap(); 0 });
    time("places", 5, || l.places().unwrap().len());
    time("used, 90 days", 5, || l.used(now - 90 * 86_400_000, 0, &|_, _| None).unwrap().elsewhere.len());
    l.whole("claude", now, 30 * 86_400_000).unwrap();
    time("begins", 5, || l.begins(now - 90 * 86_400_000).unwrap().len());
}

/// A window that was away while `n` items came in one talk, and a drawing that gets another name.
fn catch(file: &Path) {
    let mut s = Store::open(file).unwrap();
    let (long, all) = first(&mut s);
    let size = |items: &[Item]| items.iter().map(|i| serde_json::to_string(i).unwrap().len()).sum::<usize>();
    let last = s.open_thread(long, 0, None, 100).unwrap();
    println!("the last 100: {} KB", size(&last) >> 10);
    for n in [100usize, 1_000, 5_000, 20_000] {
        let since = s.rev();
        s.write(Keep::Soon, |w| { for k in 0..n { w.add(long, ItemId::new(), None, body(k))?; } Ok(()) }).unwrap();
        let got = s.open_thread(long, since, None, 100).unwrap();
        println!("away while {n} items came: {} items, {} KB", got.len(), size(&got) >> 10);
        time("   reading them", 5, || s.open_thread(long, since, None, 100).unwrap().len());
        time("   and as JSON", 5, || size(&s.open_thread(long, since, None, 100).unwrap()));
    }
    let short = all[all.len() / 3];
    time("at_work_on, nothing runs", 5, || s.write(Keep::Soon, |w| Ok(w.at_work_on(&["abc.excalidraw", "xyz"])? as usize)).unwrap().0);
    s.write(Keep::Soon, |w| w.set_turn(short, Some(&nova_store::Turn { run: RunId::new(), agent: "a".into(), at: 0 }))).unwrap();
    time("at_work_on, a short talk is at work", 5, || s.write(Keep::Soon, |w| Ok(w.at_work_on(&["abc.excalidraw", "xyz"])? as usize)).unwrap().0);
    s.write(Keep::Soon, |w| w.set_turn(short, None)).unwrap();
}
