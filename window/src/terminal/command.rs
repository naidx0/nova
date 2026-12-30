//! Whether words in the box of a new tab are a command. Everything else goes to an agent, so in doubt it is none.

/// Programs whose names nobody begins a sentence with.
const TOOLS: &str = " apt awk bash brew bun cargo cat cd chmod clang cls cmake cmd composer cp curl deno df dir \
    docker dotnet du env ffmpeg gcc gh git gradle grep hg htop java jq kubectl ls lsof make mkdir mv mvn mysql nano \
    ninja node npm npx nvim pip pip3 pnpm podman powershell ps psql pwd pwsh py python python3 redis-cli rg rm rsync rustc \
    rustup sed sh sqlite3 ssh sudo tar terraform tmux uv uvx vi vim wget winget wsl yarn zig zsh ";
/// What comes after `go` when it is the program.
const GO: &str = " build clean doc env fix fmt generate get install list mod run test tool version vet work ";

/// The command without what marks it as one. `$ ` before it says so in any case.
pub fn command(words: &str) -> Option<&str> {
    let words = words.trim();
    if let Some(sure) = words.strip_prefix("$ ") {
        return Some(sure.trim()).filter(|s| !s.is_empty());
    }
    let mut parts = words.split_whitespace();
    let (first, second) = (parts.next()?, parts.next());
    let has = |list: &str, word: &str| list.contains(&format!(" {word} "));
    let sentence = words.contains('\n') || words.ends_with(['?', '.', '!']) || words.contains(", ");
    // `.` and `..` are places, not the end of a sentence.
    let sentence = sentence && !words.ends_with(" .") && !words.ends_with("..");
    let place = |word: &str| ["./", "../", "~/", ".\\"].iter().any(|start| word.starts_with(start));
    let sign = second.is_none_or(|s| s.starts_with(['-', '.', '/', '~', '*', '"', '\'']));
    let runs = match first {
        "go" => second.is_some_and(|s| has(GO, s)),
        "find" => second.is_some_and(|_| sign),
        // These begin sentences too.
        "clear" | "echo" | "head" | "tail" | "top" | "touch" => sign,
        // An agent by its own program.
        "agy" | "claude" | "codex" | "copilot" | "devin" | "grok" | "omp" | "opencode" => sign,
        // Two words: `make it faster` is for an agent.
        "make" => sign || parts.next().is_none(),
        _ => has(TOOLS, first) || place(first),
    };
    (runs && !sentence).then_some(words)
}

#[cfg(test)]
mod tests {
    use super::command;

    #[test]
    fn a_command_runs_and_a_sentence_does_not() {
        for yes in [
            "ls",
            "git log --graph",
            "cargo test -p nova",
            "cd ..",
            "du -sh .",
            "make",
            "make test",
            "make -j4 all",
            "find . -name x",
            "go test ./...",
            "./run.sh now",
            "npm run dev",
            "clear",
            "top",
            "claude -p hi",
            "codex",
            "agy",
            "grok",
            "omp",
            "devin --help",
            "python3 -c 'print(1)'",
        ] {
            assert_eq!(command(yes), Some(yes));
        }
        assert_eq!(command(" $ whatever this is? "), Some("whatever this is?"));
        for no in [
            "",
            "$ ",
            "make it faster",
            "find the bug in the shop",
            "go through the list",
            "python is slow, why?",
            "git says there is a conflict. Help me.",
            "npm test fails\nhere is the log",
            "test the shop",
            "clear the list",
            "claude fix the shop",
            "grok the shop first",
            "devin fix the shop",
            "fix it",
            "open a page",
        ] {
            assert_eq!(command(no), None, "{no}");
        }
    }
}
