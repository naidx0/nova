//! By hand: does an agent put into its answer what fits, when nobody names it? 24 requests as people make them (`fits.json`),
//! and what a good answer to each would show. Two versions of the words that Nova gives its agents are compared by it.
//!
//!     cargo run -p nova-host --example fits -- claude
//!     cargo run -p nova-host --example fits -- codex <model> 3 14 18 --times 3 --keep <folder>
//!
//! The first name is one that Nova knows: claude, codex, antigravity, grok, omp, devin or opencode, or `pretend` to see that all
//! of this runs. Without a model it takes its own, and without numbers all 24 are put to it. It works on the person's own plan, four at a time, each in a small made-up
//! shop. The engine is one of its own and gives it nothing of the person. It has to ask before it runs a command, and always
//! hears no. A question gets the first of its answers. Its talks stay in the history of its own program, under that shop.
//!
//! What is printed are kinds and numbers, and no word of an answer. With `--keep` the answers lie in that folder, one file each.
#![allow(clippy::unwrap_used)]

mod count;
#[path = "../../tests/desk/mod.rs"]
mod desk;

use count::{Request, Stood, count, given};
use desk::Window;
use nova_host::{Options, Pretend, PretendKeys, Within};
use nova_model::{Pick, files};
use std::{collections::BTreeMap, fs, path::PathBuf, process::ExitCode, sync::Arc};

struct Words {
    pick: Pick,
    /// Places in the list, some of them several times.
    which: Vec<usize>,
    keep: Option<PathBuf>,
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    // This is also the program that gives the agent Nova's tools.
    if args.next_if(|it| it == "mcp").is_some() {
        return nova_mcp::program(args);
    }
    let all = given().asks.len();
    let words = match read(args, all) {
        Ok(words) => words,
        Err(why) => {
            eprintln!("{why}\nfits AGENT [MODEL] [NUMBER ...] [--times N] [--keep FOLDER]");
            return ExitCode::from(2);
        }
    };
    let threads = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    threads.block_on(runs(words))
}

fn read(mut args: impl Iterator<Item = String>, all: usize) -> Result<Words, String> {
    let agent = args.next().ok_or("Which agent?")?;
    let (mut model, mut which, mut times, mut keep) = (None, vec![], 1, None);
    while let Some(it) = args.next() {
        match (&*it, it.parse::<usize>()) {
            ("--times", _) => times = args.next().and_then(|it| it.parse().ok()).ok_or("How many times?")?,
            ("--keep", _) => keep = Some(PathBuf::from(args.next().ok_or("Keep them in which folder?")?)),
            (_, Ok(n)) if (1..=all).contains(&n) => which.push(n - 1),
            (_, Err(_)) if model.is_none() && !it.starts_with('-') => model = Some(it),
            _ => return Err(format!("What is {it}?")),
        }
    }
    if which.is_empty() {
        which = (0..all).collect();
    }
    Ok(Words { pick: Pick { agent, model, effort: None }, which: which.repeat(times), keep })
}

async fn runs(Words { pick, which, keep }: Words) -> ExitCode {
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
    println!("{label}, {}\n", pick.model.as_deref().unwrap_or("its own model"));
    let mut all: Vec<(&Request, Stood)> = vec![];
    count(&mut w, &root.join("work"), &pick, &given, &asks, |at, it| {
        let (ask, n) = (&asks[at], which[at] + 1);
        match &it.no {
            Some(no) => println!("{n:>2} no answer: {no}"),
            None => {
                let (is, wants) = match ask.is_met(&it) {
                    true => ("fits ", String::new()),
                    false => ("wants", format!("  {}: {}", ask.good.join(" or "), ask.why)),
                };
                let asked = if it.asked > 0 { format!(", asked {}", it.asked) } else { String::new() };
                let (took, shown) = (it.took.as_secs(), it.shown.join(", "));
                println!("{n:>2} {is} {took:>3} s {:>5} letters  {shown}{asked}{wants}", it.letters);
            }
        }
        if let Some(folder) = &keep {
            let again = which[..at].iter().filter(|it| **it + 1 == n).count() + 1;
            fs::write(folder.join(format!("{n:02}-{again}.md")), format!("> {}\n\n{}", ask.says, it.text)).unwrap();
        }
        all.push((ask, it));
        // One that is not there, or not signed in, is not asked 24 times.
        all.iter().any(|(_, it)| it.no.is_none())
    })
    .await;
    host.end();
    all.retain(|(_, it)| it.no.is_none());
    if all.is_empty() {
        return ExitCode::FAILURE;
    }
    sums(&all);
    ExitCode::SUCCESS
}

/// How many answers fit, by what would, and what stood there instead.
fn sums(all: &[(&Request, Stood)]) {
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
    println!();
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
    println!("{} s and {} letters in the middle", middle(|it| it.took.as_secs() as usize), middle(|it| it.letters));
}
