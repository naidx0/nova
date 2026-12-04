//! The staged update's decisions walked through every order of their events up to a bound: two checks in flight that
//! answer in either order, a download asked, unpacked and ended, Later on any folder, a restart between any two
//! events, a hand install of a build that lists another key, the staged folder removed by hand. [`step`] and
//! [`accepted`] are the real ones; the disk is a hand model of what each caller does with their answer, one event
//! each. It is a test of the decisions, not a proof about the filesystem: the effects' own orders are tested in
//! `update.rs` (a withdrawal under the lock, a marker replaced in one rename before the old tree goes, a path the
//! marker names, a withdrawal that cannot remove its marker). A restart is one atomic event that overlaps no other
//! process's effect. Left out: a crash inside an effect, a delete that fails, a second process, and a second download
//! in flight: each download unpacks into a tree of its own under a number this process never hands out again
//! (`claim`), so two never share a file; the model keeps one tree per version and retires it in the core when it is
//! withdrawn or replaced, so a stale Restart now (Later on any folder, at any time) is refused until a new download
//! ends. Tree identity across downloads of one version is tested in `update.rs`.
use super::*;
use std::collections::HashSet;
use std::fmt::Debug;
use std::hash::Hash;

/// Breadth first over every sequence of events from `start`, at most `depth` long, each state once. `Ok` the number of
/// states reached; `Err` the sentence broken after the shortest sequence that breaks one.
fn explore<S: Clone + Eq + Hash, E: Debug>(
    start: S,
    depth: usize,
    events: impl Fn(&S) -> Vec<E>,
    next: impl Fn(&S, &E) -> Result<S, String>,
) -> Result<usize, String> {
    let mut nodes: Vec<(S, Option<(usize, E)>)> = vec![(start.clone(), None)];
    let mut seen = HashSet::from([start]);
    let mut layer = vec![0];
    for _ in 0..depth {
        let mut below = Vec::new();
        for i in layer {
            for e in events(&nodes[i].0) {
                match next(&nodes[i].0, &e) {
                    Ok(s) if seen.insert(s.clone()) => {
                        below.push(nodes.len());
                        nodes.push((s, Some((i, e))));
                    }
                    Ok(_) => {}
                    Err(why) => {
                        let (mut path, mut at) = (vec![format!("{e:?}")], i);
                        while let Some((up, e)) = &nodes[at].1 {
                            path.push(format!("{e:?}"));
                            at = *up;
                        }
                        path.reverse();
                        return Err(format!("{why}, after {}", path.join(", ")));
                    }
                }
            }
        }
        layer = below;
    }
    Ok(nodes.len())
}

const K1: &str = "k1";
const K2: &str = "k2";
/// What a feed can name: a release below the first build, one above, and one above that signed by the next key.
const RELEASES: [(&str, &str); 3] = [("0.9.0", K1), ("1.1.0", K1), ("1.2.0", K2)];
/// The first build, a hand install that lists only the next key, then each release's own build.
const BUILDS: [(&str, &[&str]); 5] = [
    ("1.0.0", &[K1]),
    ("1.0.5", &[K2]),
    ("0.9.0", &[K1]),
    ("1.1.0", &[K1, K2]),
    ("1.2.0", &[K2]),
];

fn release(i: usize) -> Release {
    Release {
        version: RELEASES[i].0.into(),
        notes: String::new(),
        url: format!("file:///{i}.zip"),
        sha256: i.to_string(),
        size: 1,
    }
}

/// Where `fetch` unpacks a release.
fn folder(i: usize) -> PathBuf {
    updates_dir(Path::new("/data"))
        .join(RELEASES[i].0)
        .join("app")
}

/// What a check can read: the first two releases, all three, or the second served with bytes it was not signed for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Read {
    Two,
    Three,
    Tampered,
}

/// `read_feed` with a build's keys: the releases they verify, and whether any other failed.
fn read(r: Read, keys: &[&str]) -> (Vec<Signed>, bool) {
    let named: &[usize] = match r {
        Read::Two => &[0, 1],
        Read::Three => &[0, 1, 2],
        Read::Tampered => &[1],
    };
    let ok = |i: usize| r != Read::Tampered && keys.contains(&RELEASES[i].1);
    let signed = named.iter().filter(|&&i| ok(i));
    let signed = signed.map(|&i| {
        let key = RELEASES[i].1.to_string();
        (
            release(i),
            Proof {
                key,
                ..Proof::default()
            },
        )
    });
    (signed.collect(), named.iter().any(|&i| !ok(i)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Folder {
    Half,
    Whole,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct World {
    core: Core,
    /// Checks in flight in the order they began: what each read, the build reading, its place among all checks, and
    /// whether one that began later has answered.
    checks: Vec<(Read, usize, u64, bool)>,
    began: u64,
    /// The download in flight and whether it is unpacking.
    fetch: Option<(usize, bool)>,
    marker: Option<String>,
    folders: [Option<Folder>; 3],
    install: usize,
    running: usize,
    /// What the sentences remember: the releases the newest check to answer in this run verified (newest by when it
    /// began); the release the marker names and whether sentence 1 allowed it when staged; folders a marker named that
    /// are still on disk; folders removed by hand.
    trusted: Vec<usize>,
    marked: Option<(usize, bool)>,
    owned: [bool; 3],
    lost: [bool; 3],
}

#[derive(Clone, Copy, Debug)]
enum Ev {
    Begin(Read),
    Answer(usize),
    Download(usize),
    Unpack,
    Downloaded,
    Later(usize),
    Restart,
    HandInstall,
    Lose(usize),
}

/// One transition broken on purpose, to show the walk sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Break {
    Nothing,
    StageUnverified,
    AnyKey,
    AnyVersion,
    NoPayload,
    InPlace,
    KeepFolder,
    StaleAnswer,
}

fn events(w: &World) -> Vec<Ev> {
    let mut out = Vec::new();
    if w.checks.len() < 2 {
        out.extend([Read::Two, Read::Three, Read::Tampered].map(Ev::Begin));
    }
    out.extend((0..w.checks.len()).map(Ev::Answer));
    match w.fetch {
        None => out.extend((0..3).map(Ev::Download)),
        Some((_, false)) => out.push(Ev::Unpack),
        Some((_, true)) => out.push(Ev::Downloaded),
    }
    out.extend((0..3).map(Ev::Later));
    out.push(Ev::Restart);
    if w.install != 1 {
        out.push(Ev::HandInstall);
    }
    out.extend((0..3).filter(|&i| w.folders[i].is_some()).map(Ev::Lose));
    out
}

fn on(w: &mut World, event: Event, b: Break) -> Vec<Effect> {
    let (core, mut effects) = step(&w.core, event.clone());
    if let (Break::StageUnverified, Event::Stage(f)) = (b, event) {
        if let Some((r, _)) = w.core.unpacked.iter().find(|(_, p)| *p == f) {
            let i = RELEASES
                .iter()
                .position(|(v, _)| *v == r.version)
                .unwrap_or(0);
            let (version, key) = (r.version.clone(), RELEASES[i].1.to_string());
            effects = vec![Effect::Mark {
                folder: f,
                version,
                key,
            }];
        }
    }
    w.core = core;
    effects
}

/// `unmark`: the marker goes, then the tree it names, which the core retires.
fn withdraw(w: &mut World, b: Break) {
    if let Some((i, _)) = w.marked.take().filter(|_| b != Break::KeepFolder) {
        (w.folders[i], w.owned[i]) = (None, false);
        on(w, Event::Retired(folder(i)), b);
    }
    w.marker = None;
}

/// `apply_with` as the starting build runs it, and sentences 1 to 3 on what it puts in place.
fn start(w: &mut World, b: Break) -> Result<(), String> {
    let Some(text) = w.marker.clone() else {
        return Ok(());
    };
    let (mut version, mut keys) = BUILDS[w.install];
    match b {
        Break::AnyKey => keys = &[K1, K2],
        Break::AnyVersion => version = "0.0.0",
        _ => {}
    }
    let staged = accepted(&text, keys, version).and_then(|p| (0..3).find(|&i| folder(i) == p));
    let Some(i) = staged.filter(|&i| b == Break::NoPayload || w.folders[i].is_some()) else {
        withdraw(w, b);
        return Ok(());
    };
    let (v, key) = RELEASES[i];
    let (running, listed) = BUILDS[w.install];
    if w.folders[i] != Some(Folder::Whole) {
        return Err(format!(
            "sentence 3: {v} put in place from a {:?} folder",
            w.folders[i]
        ));
    }
    if w.marked != Some((i, true)) || !listed.contains(&key) {
        return Err(format!("sentence 1: {v} put in place unverified when staged, or by a key {running} does not list"));
    }
    if cmp_versions(v, running) != std::cmp::Ordering::Greater {
        return Err(format!("sentence 2: {v} put in place over {running}"));
    }
    (w.install, w.running) = (i + 2, i + 2);
    (w.folders[i], w.owned[i]) = (None, false);
    withdraw(w, b);
    Ok(())
}

/// Sentence 4: the marker names a whole folder (unless it was removed by hand), and a folder it named goes with it.
fn agree(w: &World) -> Result<(), String> {
    let named = w.marked.map(|(i, _)| i);
    if let Some(i) = named.filter(|&i| w.folders[i] != Some(Folder::Whole) && !w.lost[i]) {
        return Err(format!(
            "sentence 4: the marker names a {:?} folder of {}",
            w.folders[i], RELEASES[i].0
        ));
    }
    match (0..3).find(|&i| w.owned[i] && named != Some(i) && w.folders[i].is_some()) {
        Some(i) => Err(format!(
            "sentence 4: the folder of {} outlived its marker",
            RELEASES[i].0
        )),
        None => Ok(()),
    }
}

fn next(w: &World, e: &Ev, b: Break) -> Result<World, String> {
    let mut w = w.clone();
    match *e {
        Ev::Begin(r) => {
            w.checks.push((r, w.running, w.began, false));
            w.began += 1;
        }
        Ev::Answer(i) => {
            let (r, build, n, stale) = w.checks.remove(i);
            let n = if b == Break::StaleAnswer { u64::MAX } else { n };
            let (signed, refused) = read(r, BUILDS[build].1);
            let named = |(r, _): &Signed| RELEASES.iter().position(|(v, _)| *v == r.version);
            let trusted = if refused {
                Vec::new()
            } else {
                signed.iter().filter_map(named).collect()
            };
            let feed = "feed".to_string();
            let event = Event::Checked {
                feed,
                n,
                signed,
                refused,
            };
            if on(&mut w, event, b).contains(&Effect::Withdraw) {
                withdraw(&mut w, b);
            }
            if !stale {
                w.checks[..i].iter_mut().for_each(|c| c.3 = true);
                w.trusted = trusted;
                if let Some(m) = w.marked.as_mut().filter(|_| refused) {
                    m.1 = false;
                }
            }
        }
        Ev::Download(i) => {
            if refusal(&on(&mut w, Event::Download(release(i)), b)).is_ok() {
                w.fetch = Some((i, false));
            }
        }
        // `fetch` unpacks into a tree of its own; the staged one is never written.
        Ev::Unpack => {
            let (i, _) = w.fetch.take().unwrap_or_default();
            w.fetch = Some((i, true));
            if b == Break::InPlace {
                w.folders[i] = Some(Folder::Half);
            }
        }
        Ev::Downloaded => {
            let (i, _) = w.fetch.take().unwrap_or_default();
            if refusal(&on(&mut w, Event::Downloaded(release(i), folder(i)), b)).is_ok() {
                (w.folders[i], w.lost[i]) = (Some(Folder::Whole), false);
            }
        }
        Ev::Later(i) => {
            let effects = on(&mut w, Event::Stage(folder(i)), b);
            if let Some(Effect::Mark {
                folder: f,
                version,
                key,
            }) = effects.first()
            {
                if w.folders[i].is_some() {
                    if w.marked.is_some_and(|(j, _)| j != i) {
                        withdraw(&mut w, b);
                    }
                    w.marker = Some(marker(version, key, f));
                    w.marked = Some((i, w.trusted.contains(&i)));
                    w.owned[i] = true;
                }
            }
        }
        Ev::Restart => {
            (w.core, w.fetch, w.running) = (Core::default(), None, w.install);
            w.checks.clear();
            w.trusted.clear();
            start(&mut w, b)?;
        }
        Ev::HandInstall => w.install = 1,
        Ev::Lose(i) => (w.folders[i], w.owned[i], w.lost[i]) = (None, false, true),
    }
    agree(&w)?;
    Ok(w)
}

const DEPTH: usize = 13;
const BREAKS: [(Break, &str); 7] = [
    (Break::StaleAnswer, "sentence 1"),
    (Break::StageUnverified, "sentence 1"),
    (Break::AnyKey, "sentence 1"),
    (Break::AnyVersion, "sentence 2"),
    (Break::NoPayload, "sentence 3"),
    (Break::InPlace, "sentence 4"),
    (Break::KeepFolder, "sentence 4"),
];

fn walk(b: Break) -> Result<usize, String> {
    explore(World::default(), DEPTH, events, |w, e| next(w, e, b))
}

#[test]
fn every_order_of_update_events_to_the_depth_keeps_the_four_sentences() {
    let t = std::time::Instant::now();
    let reached = walk(Break::Nothing);
    eprintln!("depth {DEPTH}: {reached:?} states in {:?}", t.elapsed());
    assert!(reached.is_ok(), "{}", reached.unwrap_err());
}

#[test]
fn each_sentence_breaks_in_the_walk_when_one_transition_does() {
    for (b, sentence) in BREAKS {
        let got = walk(b);
        eprintln!("{b:?}: {got:?}");
        assert!(
            got.as_ref().is_err_and(|e| e.starts_with(sentence)),
            "{b:?}: {got:?}"
        );
    }
}
