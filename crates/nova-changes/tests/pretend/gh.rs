//! Stands for GitHub's program. It writes what it was asked into `gh.log` beside the folder it runs in, and does what
//! the file `gh.does` there says: `out` (nobody is signed in), `twice` (there is a pull request already), `none` (there is
//! none), `no` (it refuses). What `gh.pull.json` says there is what it knows of the pull request, `gh.pulls.json` all that
//! are open, `gh.job.txt` what each job wrote.

use std::{fs, io::Read, process::ExitCode};

/// The long questions by their first word.
fn short(arg: &str) -> String {
    let Some(query) = arg.strip_prefix("query=") else { return arg.into() };
    match query.split_once("{ ").filter(|_| query.starts_with("mutation")) {
        Some((_, does)) => does.split('(').next().unwrap_or_default().into(),
        None => "question".into(),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        // As `git` it only says which one it is.
        let which = std::env::var_os("NOVA_GIT_VERSION").and_then(|it| fs::read_to_string(it).ok());
        println!("{}", which.unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    let log = fs::read_to_string("../gh.log").unwrap_or_default();
    let line = args.iter().map(|arg| short(arg)).collect::<Vec<_>>().join("|");
    let _ = fs::write("../gh.log", format!("{log}{line}\n{text}\n"));
    let does = fs::read_to_string("../gh.does").unwrap_or_default();
    let no = |words: &str| {
        eprintln!("{words}");
        ExitCode::FAILURE
    };
    match (args[0].as_str(), args[1].as_str(), does.trim()) {
        ("auth", _, "out") => return ExitCode::FAILURE,
        (.., "out") => return no("To get started with GitHub CLI, please run: gh auth login"),
        ("pr", "create", "twice") => return no("a pull request for this branch already exists"),
        ("pr", "view", "none") => return no("no pull requests found for branch \"pay\""),
        ("api", ..) | ("pr", "comment" | "merge", _) if does.trim() == "no" => {
            return no("GraphQL: Resource not accessible");
        }
        ("api", path, _) if path.ends_with("/logs") => {
            print!("{}", fs::read_to_string("../gh.job.txt").unwrap_or_default())
        }
        ("pr", "list", _) => println!("{}", fs::read_to_string("../gh.pulls.json").unwrap_or_default()),
        ("api", ..) => println!("{}", fs::read_to_string("../gh.pull.json").unwrap_or_default()),
        ("pr", ..) => println!("https://example.com/shop/pull/7"),
        _ => {}
    }
    ExitCode::SUCCESS
}
