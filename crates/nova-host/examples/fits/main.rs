//! By hand: does an agent put into its answer what fits, when nobody names it? 24 requests as people make them (`fits.json`),
//! and what a good answer to each would show. And 5 orders in which all is said (25 to 29): does it ask there all the same?
//!
//!     cargo run -p nova-host --example fits -- claude
//!     cargo run -p nova-host --example fits -- codex <model> 3 14 18 --times 3 --keep <folder>
//!     cargo run -p nova-host --example fits -- claude --words origin/next
//!
//! The first name is one that Nova knows: claude, codex, antigravity, grok, omp, devin or opencode, or `pretend` to see that all
//! of this runs. Without a model it takes its own, and without numbers all 29 are put to it. It works on the person's own plan, four at a time, each in a small made-up
//! shop. The engine is one of its own and gives it nothing of the person. It has to ask before it runs a command, and always
//! hears no. A question gets the first of its answers. Its talks stay in the history of its own program, under that shop.
//!
//! `--words` compares what Nova tells its agents, and nothing else: A are the words of that commit, or of a folder with files of
//! the same names, and B those of this build. One engine asks with both by turns, so each request is put twice.
//!
//! What is printed are kinds and numbers, and no word of an answer. With `--keep` the answers lie in that folder, one file each.
//! What a maker said instead of an answer can hold an account or an address. It is in `nova-fits.txt` in the folder for
//! temporary files of this computer, and in nothing that one sends around.
#![allow(clippy::unwrap_used)]

mod count;
#[path = "../../tests/desk/mod.rs"]
mod desk;

use count::{Request, Stood, Words, count, git, given, raw, turns};
use desk::Window;
use nova_host::{Options, Pretend, PretendKeys, Within};
use nova_model::{Pick, files};
use std::{collections::BTreeMap, fs, path::PathBuf, process::ExitCode, sync::Arc};

struct Wish {
    pick: Pick,
    /// Places in the list, some of them several times.
    which: Vec<usize>,
    keep: Option<PathBuf>,
    /// The words that are compared with those of this build.
    other: Option<Words>,
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    // This is also the program that gives the agent Nova's tools.
    if args.next_if(|it| it == "mcp").is_some() {
        return nova_mcp::program(args);
    }
    let all = given().asks.len();
    let wish = match read(args, all) {
        Ok(wish) => wish,
        Err(why) => {
            eprintln!("{why}\nfits AGENT [MODEL] [NUMBER ...] [--times N] [--keep FOLDER] [--words COMMIT or FOLDER]");
            return ExitCode::from(2);
        }
    };
    let threads = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    threads.block_on(runs(wish))
}

fn read(mut args: impl Iterator<Item = String>, all: usize) -> Result<Wish, String> {
    let agent = args.next().ok_or("Which agent?")?;
    let (mut model, mut which, mut times, mut keep, mut other) = (None, vec![], 1, None, None);
    while let Some(it) = args.next() {
        match (&*it, it.parse::<usize>()) {
            ("--times", _) => times = args.next().and_then(|it| it.parse().ok()).ok_or("How many times?")?,
            ("--keep", _) => keep = Some(PathBuf::from(args.next().ok_or("Keep them in which folder?")?)),
            ("--words", _) => other = Some(Words::of(&args.next().ok_or("The words of which commit?")?)?),
            (_, Ok(n)) if (1..=all).contains(&n) => which.push(n - 1),
            (_, Err(_)) if model.is_none() && !it.starts_with('-') => model = Some(it),
            _ => return Err(format!("What is {it}?")),
        }
    }
    if which.is_empty() {
        which = (0..all).collect();
    }
    Ok(Wish { pick: Pick { agent, model, effort: None }, which: which.repeat(times), keep, other })
}

async fn runs(Wish { pick, which, keep, other }: Wish) -> ExitCode {
    let place = tempfile::tempdir().unwrap();
    let root = files::real(place.path()).unwrap();
    let mut agents = nova_agents::agents(vec![]);
    agents.push(Arc::new(Pretend { log: root.join("pretend.log") }));
    agents.retain(|it| it.name() == pick.agent);
    let Some(label) = agents.first().map(|it| it.label()) else {
        eprintln!("Nova knows no agent {}.", pick.agent);
        return ExitCode::from(2);
    };
    if let Some(folder) = &keep {
        fs::create_dir_all(folder).unwrap();
    }
    let data = root.join("data");
    fs::create_dir(&data).unwrap();
    let mut host = Within::new(
        Options {
            folder: data.clone(),
            name: "Here".into(),
            agents,
            limits: Default::default(),
            tools: Some((std::env::current_exe().unwrap(), vec!["mcp".into(), data.display().to_string()])),
            outside: vec![],
            keys: Some(Arc::new(PretendKeys { folder: data.clone(), all: Default::default() })),
        },
        None,
    );
    let mut w = Window::open(&data);
    let given = given();
    let asks: Vec<Request> = which.iter().map(|n| given.asks[*n].clone()).collect();
    let sets: Vec<_> = other.into_iter().chain([Words::ours()]).collect();
    if sets.len() > 1 && sets[0].mark() == sets[1].mark() {
        eprintln!("Those are the words of this build.");
        return ExitCode::from(2);
    }
    println!("{label}, {}\n{}", pick.model.as_deref().unwrap_or("its own model"), heads(&sets));
    let maker = std::env::temp_dir().join("nova-fits.txt");
    _ = fs::remove_file(&maker);
    let mut all: Vec<(usize, &Request, Stood)> = vec![];
    for (turn, (set, part)) in turns(asks.len(), sets.len()).into_iter().enumerate() {
        sets[set].go(&data);
        let work = root.join("work").join(turn.to_string());
        count(&mut w, &work, &pick, &given, &asks[part.clone()], |at, it| {
            let at = part.start + at;
            let (ask, n) = (&asks[at], which[at] + 1);
            let of = if sets.len() > 1 { NAMES[set] } else { "" };
            println!("{:<5}{}", format!("{n:>2} {of}"), ask.line(&it));
            if it.no.is_some() && raw(&maker, n, &it).is_err() {
                eprintln!("What it said instead of an answer cannot be kept.");
            }
            if let Some(folder) = &keep {
                let again = which[..at].iter().filter(|it| **it + 1 == n).count() + 1;
                fs::write(folder.join(format!("{n:02}{of}-{again}.md")), ask.kept(&it)).unwrap();
            }
            all.push((set, ask, it));
            // One that is not there, or not signed in, is not asked 29 times.
            all.iter().any(|(_, _, it)| it.no.is_none())
        })
        .await;
        if all.iter().all(|(_, _, it)| it.no.is_some()) {
            break;
        }
    }
    host.end();
    all.retain(|(_, _, it)| it.no.is_none());
    if all.is_empty() {
        return ExitCode::FAILURE;
    }
    for (set, name) in NAMES.iter().enumerate().take(sets.len()) {
        println!("{}", if sets.len() > 1 { format!("\n{name}") } else { String::new() });
        sums(&all.iter().filter(|it| it.0 == set).map(|(_, ask, it)| (*ask, it)).collect::<Vec<_>>());
    }
    ExitCode::SUCCESS
}

/// The two versions in the table.
const NAMES: [&str; 2] = ["A", "B"];

/// Which build asked, and with which words.
fn heads(sets: &[Words]) -> String {
    let commit = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "a commit that is not known".into());
    let changed = git(&["status", "--porcelain", "--untracked-files=no", "--", "..", "../../Cargo.lock"]);
    let changed = if changed.is_none_or(|it| it.is_empty()) { "" } else { ", and changed since" };
    let mut all = format!("Built from {commit}{changed}\n");
    if let [other, ours] = sets {
        let names = other.others(ours).join(", ");
        all += &format!("A  the words of {}, {}\n", other.from, other.mark());
        all += &format!("B  the words of {}, {}\n", ours.from, ours.mark());
        all += &format!("They differ in {names}. All else is the same.\n");
    } else {
        all += &format!("The words of {}, {}\n", sets[0].from, sets[0].mark());
    }
    all
}

/// How many answers fit, by what would, and what stood there instead.
fn sums(all: &[(&Request, &Stood)]) {
    let mut kinds: BTreeMap<&str, (usize, usize, BTreeMap<&str, usize>)> = BTreeMap::new();
    for (ask, it) in all {
        let (fits, of, instead) = kinds.entry(&ask.good[0]).or_default();
        *of += 1;
        if ask.is_met(it) {
            *fits += 1;
        } else {
            it.shown.iter().for_each(|kind| *instead.entry(kind).or_default() += 1);
        }
    }
    for (kind, (fits, of, instead)) in &kinds {
        let instead: Vec<_> = instead.iter().map(|(kind, n)| format!("{kind} {n}")).collect();
        let instead = if instead.is_empty() { String::new() } else { format!("  instead: {}", instead.join(", ")) };
        println!("{kind:<8} {fits:>2} of {of}{instead}");
    }
    let middle = |of: fn(&Stood) -> usize| {
        let mut all: Vec<_> = all.iter().map(|(_, it)| of(it)).collect();
        all.sort_unstable();
        all.get(all.len() / 2).copied().unwrap_or_default()
    };
    let sum = |of: fn(&Stood) -> usize| all.iter().map(|(_, it)| of(it)).sum::<usize>();
    println!("\n{} of {} fit", all.iter().filter(|(ask, it)| ask.is_met(it)).count(), all.len());
    println!("{} questions one by one, {} more in plain words", sum(|it| it.asked), sum(|it| it.in_words));
    let said = all.iter().filter(|(ask, _)| ask.is_all_said()).count();
    if said > 0 {
        let vain = all.iter().filter(|(ask, it)| ask.asked_in_vain(it)).count();
        println!("asked although all was said: {vain} of {said}");
    }
    println!("{} s and {} letters in the middle", middle(|it| it.took.as_secs() as usize), middle(|it| it.letters));
}
