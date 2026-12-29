//! What an engine said, kept with its times, and said again to a window that a program drives: so two builds can be laid
//! beside each other, to the millisecond and however busy the computer is. `window/tests/stream.py` works with it.
//!
//! `NOVA_KEEP=<file>` keeps what comes. `--scene=play` with `NOVA_PLAY=<file>;<file>` says it again by the window's own
//! clock, each new thread in a pane of its own; every window of one program takes the next file. `NOVA_EYES=<folder>` writes
//! down each picture: every line of words in sight and where.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::fs::File;
use std::io::{LineWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Instant;

use nova_desk::{HERE, Hold, Is, Onto, Side, View};
use nova_model::{Down, Got, Kind, Ms, Row, ThingId};
use serde_json::{Value, json};
use stencil_ui::Document;
use stencil_ui::layout::PlacementEpoch;

use crate::eyes::lines;
use crate::nova::Nova;

/// As it comes from the engine.
pub fn keeps(road: &str, all: &[Down]) {
    static FILE: LazyLock<Option<Mutex<(File, Instant)>>> =
        LazyLock::new(|| Some(Mutex::new((File::create(std::env::var_os("NOVA_KEEP")?).ok()?, Instant::now()))));
    let Some(file) = FILE.as_ref().filter(|_| road == HERE) else { return };
    let (file, began) = &mut *file.lock().unwrap_or_else(PoisonError::into_inner);
    let at = began.elapsed().as_secs_f64() * 1000.0;
    let _ = writeln!(file, "{}", json!({"ms": at, "now": crate::nova::now(), "all": all}));
}

struct Tape {
    all: VecDeque<(f64, Vec<Down>)>,
    /// When it began by the window's clock, and by the one on the wall there.
    began: Option<f64>,
    first: f64,
    wall: Ms,
    now: Ms,
    open: Vec<ThingId>,
    eyes: Option<LineWriter<File>>,
    /// Where all stood when it was written down last.
    placed: Option<PlacementEpoch>,
}

thread_local!(static TAPE: RefCell<Option<Tape>> = const { RefCell::new(None) });

/// What time it was when that was said.
pub fn now() -> Option<Ms> {
    TAPE.with_borrow(|it| it.as_ref().map(|it| it.now))
}

pub fn nova(data: PathBuf) -> Result<Nova, String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let files = std::env::var("NOVA_PLAY").map_err(|e| e.to_string())?;
    let file = PathBuf::from(files.split(';').cycle().nth(NEXT.fetch_add(1, Ordering::Relaxed)).unwrap_or_default());
    let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let lines: Vec<Value> = text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
    let one = |it: &Value| Some((it["ms"].as_f64()?, serde_json::from_value(it["all"].clone()).ok()?));
    let all: VecDeque<_> = lines.iter().filter_map(one).collect();
    if all.is_empty() || all.len() != lines.len() {
        return Err(format!("{} of {} lines can be read", all.len(), lines.len()));
    }
    let wall = lines[0]["now"].as_i64().unwrap_or(0);
    let eyes = std::env::var_os("NOVA_EYES")
        .and_then(|folder| File::create(PathBuf::from(folder).join(file.file_name()?)).ok())
        .map(LineWriter::new);
    let first = all[0].0;
    TAPE.set(Some(Tape { all, began: None, first, wall, now: wall, open: vec![], eyes, placed: None }));
    let mut nova = Nova::alone(data, false)?;
    nova.desk.link(HERE);
    nova.focus_box();
    Ok(nova)
}

/// Before each picture: what has come by now. A new thread is opened, a second one beside the first.
pub fn plays(ui: &mut Document, nova: &mut Nova) {
    let clock = nova.clock * 1000.0;
    loop {
        let due = TAPE.with_borrow_mut(|it| {
            let tape = it.as_mut()?;
            let began = *tape.began.get_or_insert(clock - tape.first);
            tape.now = tape.wall + (clock - began - tape.first) as Ms;
            let next = tape.all.front()?.0;
            if next > clock - began {
                ui.wake_at(began + next);
                return None;
            }
            tape.all.pop_front()
        });
        let Some((_, due)) = due else { return };
        let rows =
            due.iter().filter_map(|down| if let Down::Rows { rows, .. } = down { Some(rows) } else { None }).flatten();
        let threads = rows
            .filter_map(|row| if let Row::Thing(it) = row { Some(it) } else { None })
            .filter(|it| matches!(it.kind, Kind::Thread { .. }));
        let new: Vec<_> = threads.map(|it| it.id).collect();
        nova.hear(HERE, due);
        for id in new {
            let Some(count) = TAPE.with_borrow_mut(|it| {
                let open = &mut it.as_mut()?.open;
                (!open.contains(&id)).then(|| {
                    open.push(id);
                    open.len()
                })
            }) else {
                continue;
            };
            nova.act(|d| match d.tab().map(|tab| tab.at) {
                Some(pane) if count > 1 => d.put_down(Hold::Thing(id), Onto::Pane(pane, Side::Right)),
                _ => d.go(View::Thing(id)),
            });
            // Its talk is made when the desk hands out its work, and what comes before that is lost. What the desk asked then
            // has its answer in the next lines.
            nova.turn();
            nova.hear(
                HERE,
                (1..=64).map(|id| Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) }).collect(),
            );
        }
    }
}

/// After each picture, with all of it placed.
pub fn sees(doc: &mut Document, nova: &Nova) {
    if TAPE.with_borrow(|it| it.as_ref().is_none_or(|it| it.eyes.is_none())) {
        return;
    }
    let root = doc.root();
    doc.rect(root);
    let placed = Some(doc.placement_epoch());
    if TAPE.with_borrow_mut(|it| it.as_mut().is_some_and(|it| std::mem::replace(&mut it.placed, placed) == placed)) {
        return;
    }
    let mut panes = vec![];
    for scroll in doc.query_all(".pane .talk-scroll").unwrap_or_default() {
        let (r, y) = (doc.rect(scroll).raw(), doc.node(scroll).scroll.y);
        let Some(talk) = doc.parent(scroll) else { continue };
        let dock = doc.children(talk).iter().copied().find(|it| doc.has_class(*it, "dock"));
        let (mut words, mut below) = (vec![], vec![]);
        let ends = dock.map_or(r.y + r.h, |dock| doc.rect(dock).raw().y);
        lines(doc, scroll, [r.x, r.y - y], [r.y, r.y + r.h], &mut HashSet::new(), &mut words);
        if let Some(dock) = dock {
            lines(doc, dock, [r.x, r.y], [r.y, r.y + r.h], &mut HashSet::new(), &mut below);
        }
        let answers = doc.query_all(".pane .talk-scroll .answer").unwrap_or_default();
        let says: Vec<_> = answers
            .into_iter()
            .filter(|it| doc.closest(*it, ".talk-scroll") == Some(scroll))
            .map(|it| doc.text_content(it))
            .collect();
        panes.push(json!({"y": y, "most": doc.max_scroll(scroll).y, "high": r.h, "ends": ends - r.y, "lines": words, "dock": below, "says": says.join("\n")}));
    }
    let has: Vec<_> = TAPE
        .with_borrow(|it| it.as_ref().map(|it| it.open.clone()))
        .unwrap_or_default()
        .into_iter()
        .map(|thing| {
            (0..nova.desk.rows(thing))
                .filter_map(|i| {
                    if let Is::Words { text, .. } = nova.desk.row(thing, i)?.is { Some(text.len()) } else { None }
                })
                .sum::<usize>()
        })
        .collect();
    TAPE.with_borrow_mut(|it| {
        let Some(it) = it.as_mut() else { return };
        let line = json!({"ms": doc.now, "at": it.now - it.wall, "has": has, "panes": panes});
        let _ = it.eyes.as_mut().map(|file| writeln!(file, "{line}"));
    });
}
