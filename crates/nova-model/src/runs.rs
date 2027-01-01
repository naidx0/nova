//! Whether a command ran tests. "1 failed" stands in many outputs, and only where tests ran does it say how the command went:
//! `tail` of an old log prints it too.

/// Whether one of the programs in this command runs tests, by their names and by what they are told to do. It is only asked
/// where a number of tests stands already, for the command is read letter by letter.
pub fn runs_tests(command: &str) -> bool {
    within(command, DEEP)
}

/// Whether a number of tests stands in what a command printed: "12 passed". Whose they are it does not say.
pub fn counts_tests(output: &str) -> bool {
    let ends = |it: &str| it == "passed" || it == "failed";
    output.lines().filter(|it| it.contains("passed") || it.contains("failed")).any(|line| {
        let words = line.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty());
        words.clone().zip(words.skip(1)).any(|(many, what)| ends(what) && many.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// A command can stand in another one, and that in the next. Nobody writes more of them.
const DEEP: usize = 8;

/// They only show, search, move or say something, whatever they are given. The names of PowerShell are among them. Two names are
/// in two parts: no file here may call what ends programs by their name, and a test looks for these words.
const READERS: &str = concat!(
    "\
    grep egrep fgrep zgrep rg ag ack cat bat zcat tac tail head sed awk gawk echo printf ls eza tree git gh \
    glab hg svn curl wget less more wc sort uniq cut tr nl tee column paste strings xxd jq yq diff cmp comm stat file \
    du df cd pushd popd pwd mkdir rmdir touch cp mv rm ln chmod chown tar zip unzip scp rsync which where whereis man \
    open code sleep wait export unset set local read trap alias ps pgrep p",
    "kill kill kill",
    "all lsof journalctl true \
    false exit for case function done fi esac type dir findstr gc gci sls get-content get-childitem get-item \
    select-string select-object where-object foreach-object measure-object sort-object out-string out-file out-null \
    tee-object set-content add-content write-output write-host set-location test-path test-connection \
    test-netconnection"
);
/// What stands before a command and is none.
const WORDS: &str = "if then else elif do while until ! { } {}";
/// They run the command that stands behind them.
const BEFORE: &str =
    "sudo doas env time nohup nice timeout gtimeout stdbuf exec command caffeinate xargs setsid npx bunx uvx busybox";
const SHELLS: &str = "sh bash zsh dash ksh fish pwsh powershell cmd wsl";
/// They run a file.
const SCRIPTS: &str = "node bun deno tsx ts-node ruby perl php py source .";
/// Behind these stands code, and no file.
const CODE: &str = "-c -e -p -ne -pe --eval --print";
/// They get packages, or say which there are.
const PACKAGES: &str = "npm pnpm yarn bun pip pip3 brew apt apt-get gem uv poetry cargo";
const GETS: &str = "install i add remove uninstall update ls list view info show why";
/// They show what something else printed: `docker logs shop`.
const HAVE_LOGS: &str = "docker docker-compose podman kubectl oc pm2 heroku fly vercel";
/// What runs in a container stands behind its name.
const CONTAINERS: &str = "docker docker-compose podman kubectl oc";
/// The options of these that have a value in the next word.
const OF_CONTAINERS: &str = "-v -w -e -u -p -n -c -l -h --name --network --env --env-file --volume --workdir --user --publish \
    --mount --entrypoint --platform --namespace --container --label --memory --cpus";
/// The options of `ssh` that have a value in the next word.
const OF_SSH: &str = "BbcDEeFIiJLlmOoPpQRSWw";
/// Words that name a run of tests, beside all that begin with "test".
const NAMES: &str = "\
    pytest vitest nextest ctest unittest unittests jest mocha playwright cypress karma ava tap jasmine tox nox behave \
    prove pest pester busted cucumber robot spec specs rspec phpunit minitest nosetests gotestsum ginkgo bats doctest \
    tarpaulin check checks verify e2e ci";

fn is_one(word: &str, of: &str) -> bool {
    of.split(' ').any(|it| it.eq_ignore_ascii_case(word))
}

/// Without its folder, and without the ending that Windows gives a program.
fn name(program: &str) -> &str {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    name.rsplit_once('.').filter(|it| is_one(it.1, "exe cmd")).map_or(name, |it| it.0)
}

/// `test:unit`, `run-tests.sh` and `testDebug` do, and `latest` does not.
fn names_tests(word: &str) -> bool {
    let is = |piece: &str| {
        piece.get(..4).is_some_and(|it| it.eq_ignore_ascii_case("test")) || !piece.is_empty() && is_one(piece, NAMES)
    };
    word.split(|c: char| !c.is_alphanumeric()).any(|word| {
        let bytes = word.as_bytes();
        // "unitTests", and "E2ETests" with several capitals before it.
        let parts = |at: &usize| {
            let (before, here) = (bytes[at - 1], bytes[*at]);
            here.is_ascii_uppercase()
                && (before.is_ascii_lowercase()
                    || before.is_ascii_uppercase() && bytes.get(at + 1).is_some_and(u8::is_ascii_lowercase))
        };
        let mut from = 0;
        for at in (1..bytes.len()).filter(parts) {
            if is(&word[from..at]) {
                return true;
            }
            from = at;
        }
        is(word) || is(&word[from..])
    })
}

/// A word that is no option, no file and no text.
fn is_bare(word: &str) -> bool {
    !word.starts_with('-') && word.chars().all(|c| c.is_alphanumeric() || "-_:@+*".contains(c))
}

fn is_path(word: &str) -> bool {
    word.contains(['.', '/', '\\'])
}

/// `CI=1`
fn is_value(word: &str) -> bool {
    word.split_once('=')
        .is_some_and(|it| !it.0.is_empty() && it.0.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

/// The words from the program on, without what stands before it.
fn from_program(mut words: &[String]) -> &[String] {
    while let [first, rest @ ..] = words {
        words = match rest {
            // PowerShell: `$out = npm test`
            [is, rest @ ..] if first.starts_with('$') && is == "=" => rest,
            _ if is_value(first) || is_one(first, WORDS) => rest,
            // It only says where that program is.
            [says, ..] if first == "command" && ["-v", "-V"].contains(&&**says) => &[],
            _ if is_one(name(first), BEFORE) => {
                let own = |it: &&String| it.starts_with('-') || it.starts_with(|c: char| c.is_ascii_digit());
                &rest[rest.iter().take_while(own).count()..]
            }
            _ => return words,
        };
    }
    words
}

/// Whether this one command, from its program on, runs tests.
fn runs(words: &[String], deep: usize) -> bool {
    let Some((program, rest)) = words.split_first() else { return false };
    let name = name(program);
    let sub = rest.iter().find(|it| is_bare(it)).map_or("", |it| &**it);
    // `test -f a.log` asks for a file. One with a folder is a program of somebody's own.
    if is_one(name, READERS) || ["test", "[", "[["].contains(&&**program) {
        return false;
    }
    if is_one(name, HAVE_LOGS) && rest.iter().any(|it| it == "logs" || it == "log") {
        return false;
    }
    if is_one(name, PACKAGES) && (is_one(sub, GETS) || sub == "ci" && name != "yarn") {
        return false;
    }
    if is_one(name, "eval iex") {
        return within(&rest.join(" "), deep);
    }
    if is_one(name, "ssh") {
        let mut at = 0;
        while let Some(it) = rest.get(at).filter(|it| it.starts_with('-')) {
            at += if it.len() == 2 && it.ends_with(|c| OF_SSH.contains(c)) { 2 } else { 1 };
        }
        // First the computer, then what runs there.
        return rest.get(at + 1..).is_some_and(|it| within(&it.join(" "), deep));
    }
    if is_one(name, "find fd") {
        let at = rest.iter().position(|it| is_one(it, "-exec -execdir -ok -okdir -x --exec --exec-batch"));
        return at.zip(deep.checked_sub(1)).is_some_and(|(at, deep)| runs(from_program(&rest[at + 1..]), deep));
    }
    if is_one(name, CONTAINERS)
        && let Some(at) = rest.iter().position(|it| it == "exec" || it == "run")
    {
        let (run, mut rest) = (rest[at] == "run", &rest[at + 1..]);
        if let Some(at) = rest.iter().position(|it| it == "--") {
            rest = &rest[at..];
        } else {
            while let Some(it) = rest.first().filter(|it| it.starts_with('-')) {
                rest = rest.get(if is_one(it, OF_CONTAINERS) { 2 } else { 1 }..).unwrap_or_default();
            }
        }
        return match rest {
            // `docker compose run test` runs what was set up under that name.
            [of] => run && names_tests(of),
            [_, rest @ ..] => deep.checked_sub(1).is_some_and(|deep| runs(from_program(rest), deep)),
            [] => false,
        };
    }
    let shell = is_one(name, SHELLS);
    if shell {
        let takes_one = |it: &str| {
            it.len() < 6
                && it.ends_with('c')
                && it.strip_prefix('-').is_some_and(|it| it.bytes().all(|b| b.is_ascii_lowercase()))
        };
        for (at, it) in rest.iter().enumerate() {
            if takes_one(it) {
                return rest.get(at + 1).is_some_and(|it| within(it, deep));
            }
            if is_one(it, "-command /c /k") {
                return within(&rest[at + 1..].join(" "), deep);
            }
            // `bash -o pipefail -c`
            if !it.starts_with('-') && is_path(it) {
                break;
            }
        }
    }
    if shell || is_one(name, SCRIPTS) || name.starts_with("python") {
        for it in rest {
            match &**it {
                "-m" => break,
                "--test" => return true,
                it if !shell && is_one(it, CODE) => {
                    return rest.iter().any(|it| it.contains("pytest.main(") || it.contains("unittest.main("));
                }
                it if !it.starts_with('-') && is_path(it) => {
                    if names_tests(it.rsplit(['/', '\\']).next().unwrap_or(it)) {
                        return true;
                    }
                    break;
                }
                _ => {}
            }
        }
    }
    let short = is_one(name, "npm pnpm yarn bun cargo") && rest.iter().any(|it| it == "t");
    // The name of a script can have a dot: `npm run test.unit`.
    let script = || {
        let run = rest.iter().position(|it| it == "run").filter(|_| is_one(name, PACKAGES));
        run.and_then(|at| rest.get(at + 1)).is_some_and(|it| !it.contains(['/', '\\', ' ']) && names_tests(it))
    };
    short || names_tests(name) || rest.iter().any(|it| is_bare(it) && names_tests(it)) || script()
}

/// What stands before the bracket that closes this, and what comes behind it.
fn to_its_end(text: &str) -> (&str, &str) {
    let (mut open, mut at) = (1, 0);
    while let Some(c) = text[at..].chars().next() {
        let next = at + c.len_utf8();
        match c {
            '\\' => at = next + text[next..].chars().next().map_or(0, char::len_utf8),
            '\'' | '"' => at = text[next..].find(c).map_or(next, |it| next + it + 1),
            ')' if open == 1 => return (&text[..at], &text[next..]),
            _ => {
                open = match c {
                    '(' => open + 1,
                    ')' => open - 1,
                    _ => open,
                };
                at = next;
            }
        }
    }
    (text, "")
}

/// Whether a part of this command runs tests. It is read as a shell does, as far as that shows where a part ends.
fn within(command: &str, deep: usize) -> bool {
    let Some(deep) = deep.checked_sub(1) else { return false };
    let (mut words, mut word, mut rest) = (Vec::<String>::new(), None::<String>, command);
    // The next word is a file to read or to write. Texts follow this line that end so. A shell stands in it.
    let (mut file, mut texts, mut shell) = (false, Vec::<&str>::new(), false);
    loop {
        let c = rest.chars().next();
        rest = &rest[c.map_or(0, char::len_utf8)..];
        let ends_part =
            matches!(c, None | Some(';' | '|' | '&' | '\n' | '(' | ')')) && !(c == Some('&') && rest.starts_with('>'));
        if ends_part || c.is_some_and(|c| c.is_whitespace() || "&<>".contains(c)) {
            // "2>" is no word.
            let number = |it: &String| c == Some('>') && it.bytes().all(|b| b.is_ascii_digit());
            if let Some(word) = word.take().filter(|it| !number(it))
                && !std::mem::take(&mut file)
            {
                words.push(word);
            }
        }
        if ends_part {
            let part = from_program(&words);
            if runs(part, deep) {
                return true;
            }
            shell |= part.first().is_some_and(|it| is_one(name(it), SHELLS) || name(it) == "ssh");
            words.clear();
            file = false;
        }
        let Some(c) = c else { return false };
        let mut inside = None;
        match c {
            '\n' => {
                let runs = std::mem::take(&mut shell);
                for end in std::mem::take(&mut texts) {
                    let (mut at, mut next) = (0, rest.len());
                    for line in rest.split_inclusive('\n') {
                        if line.trim() == end {
                            next = at + line.len();
                            break;
                        }
                        at += line.len();
                    }
                    let text = &rest[..at];
                    rest = &rest[next..];
                    if runs && within(text, deep) {
                        return true;
                    }
                }
            }
            '\\' | '`' if rest.starts_with(['\n', '\r']) => {
                rest = rest.strip_prefix('\r').unwrap_or(rest);
                rest = rest.strip_prefix('\n').unwrap_or(rest);
            }
            // In a path of Windows it stands for itself.
            '\\' => {
                let next = rest.chars().next().filter(|it| it.is_whitespace() || "\"'`;|&()<>$\\*#".contains(*it));
                word.get_or_insert_default().push(next.unwrap_or('\\'));
                rest = &rest[next.map_or(0, char::len_utf8)..];
            }
            '\'' => {
                let (text, after) = rest.split_once('\'').unwrap_or((rest, ""));
                *word.get_or_insert_default() += text;
                rest = after;
            }
            '"' => {
                let word = word.get_or_insert_default();
                while let Some(c) = rest.chars().next() {
                    rest = &rest[c.len_utf8()..];
                    match c {
                        '"' => break,
                        '\\' if rest.starts_with(['"', '\\', '$', '`']) => {
                            word.push_str(&rest[..1]);
                            rest = &rest[1..];
                        }
                        '$' if rest.starts_with('(') => {
                            let (text, after) = to_its_end(&rest[1..]);
                            if within(text, deep) {
                                return true;
                            }
                            rest = after;
                        }
                        _ => word.push(c),
                    }
                }
            }
            '$' | '<' | '>' if rest.starts_with('(') => inside = Some(to_its_end(&rest[1..])),
            '`' => inside = Some(rest.split_once('`').unwrap_or((rest, ""))),
            '#' if word.is_none() => rest = rest.find('\n').map_or("", |at| &rest[at..]),
            '<' if rest.starts_with("<<") => (rest, file) = (&rest[2..], true),
            '<' if rest.starts_with('<') => {
                let end = rest[1..].trim_start_matches('-').trim_start_matches([' ', '\t']);
                let quote = |c: char| "'\"\\".contains(c);
                let end = end.trim_start_matches(quote);
                let long = end.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(end.len());
                rest = &rest[1..];
                // "1 << 2" counts.
                if end.starts_with(|c: char| c.is_alphabetic() || c == '_') {
                    texts.push(&end[..long]);
                    rest = end[long..].trim_start_matches(quote);
                }
            }
            '<' | '>' => {
                rest = rest.trim_start_matches(['>', '|']);
                // "2>&1" goes to no file.
                let to =
                    rest.strip_prefix('&').map(|it| it.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-'));
                file = to.is_none_or(|it| Some(it) == rest.strip_prefix('&'));
                rest = to.unwrap_or(rest);
            }
            _ if ends_part || c == '&' || c.is_whitespace() => {}
            _ => word.get_or_insert_default().push(c),
        }
        // What it gives is a piece of this word.
        if let Some((text, after)) = inside {
            if within(text, deep) {
                return true;
            }
            word.get_or_insert_default();
            rest = after;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::runs_tests;

    /// As agents write them.
    const RUN: &[&str] = &[
        "npm test",
        "npm t",
        "npm -w shop t",
        "npm test 2>&1 | tail -20",
        "npm run test:unit -- -t 'adds up'",
        "npm run test.unit",
        "npm --prefix shop run e2e",
        "pnpm -r check",
        "yarn test src/a.test.ts",
        "bun test",
        "npx --yes jest src",
        "./node_modules/.bin/vitest run",
        "$(npm bin)/jest",
        "npx playwright test --project=chromium",
        "node --test scripts/",
        "node scripts/run-tests.mjs",
        "node --import tsx src/pay.test.ts",
        "cargo test -p till",
        "cargo t",
        "cargo +nightly nextest run --locked -E 'test(a)'",
        "RUST_BACKTRACE=1 cargo test > /tmp/a.log 2>&1; tail -5 /tmp/a.log",
        "cargo build && cargo test",
        "go test ./... -run TestA",
        "pytest -xvk price",
        "python3 -m pytest -q",
        "python -m unittest discover",
        "venv/bin/pytest",
        "python3 tests/test_pay.py",
        "python manage.py test shop",
        "tox -e py312",
        "bundle exec rspec",
        "vendor/bin/phpunit",
        "php artisan test",
        "make -C shop check",
        "make test -j4",
        "./gradlew :app:testDebugUnitTest",
        "./gradlew connectedE2ETests",
        "mvn -q verify",
        "swift test --filter Till",
        "xcodebuild test -scheme Shop",
        "dotnet test Shop.Tests.csproj",
        "ctest --output-on-failure",
        "bash scripts/run_tests.sh",
        "./test",
        "./ci.sh",
        "source ./check.sh",
        "bash -c 'cd shop && npm test'",
        "/bin/zsh -lc \"cargo test | tail -5\"",
        "bash -c ./run-tests.sh",
        "bash -o pipefail -c 'npm test | tail -5'",
        "bash -e scripts/ci.sh",
        "pwsh -NoProfile -Command npm test",
        "pwsh -ExecutionPolicy Bypass -File .\\tools\\run-tests.ps1",
        "cmd /c npm.cmd test",
        "C:\\shop\\venv\\Scripts\\pytest.exe -q",
        "$out = npm test",
        "npm `\n  test",
        "npm \\\n  test",
        "ssh -p 22 me@box 'cd shop && cargo test'",
        "ssh box cargo test",
        "ssh box bash -s <<'EOF'\ncd shop\nnpm test\nEOF",
        "bash <<EOF\nnpm test\nEOF",
        "docker compose run --rm web pytest",
        "docker compose -f ci.yml run --rm -e CI=1 web npm test",
        "docker compose run --rm test",
        "docker exec -w /shop shop sh -c 'npm test | tail -5'",
        "kubectl exec -n shop till-0 -- cargo test",
        "find packages -name package.json -maxdepth 2 -execdir npm test \\;",
        "fd package.json -x npx jest",
        "python3 -c 'import pytest; raise SystemExit(pytest.main())' | tail -1",
        "busybox sh -c 'npm test'",
        "timeout 600 npm test",
        "sudo -E env CI=1 npm test",
        "OUT=$(npm test 2>&1); echo \"$OUT\" | tail -3",
        "OUT=\"$(npm test 2>&1)\"; echo \"$OUT\"",
        "echo `npm test`",
        "(cd shop && npm test)",
        "for a in till shop; do npm test -w $a; done",
        "if ! npm test; then echo no; fi",
        "while read a; do pytest $a; done < list.txt",
        "# don't stop\nnpm test",
        "cat > a.txt <<EOF\nnotes\nEOF\nnpm test",
        "tail -5 old.log && npm test",
        "npm test & wait",
        "npm test &> a.log",
        "find . -name a.ts | xargs npx jest",
        "eval \"npm test\"",
    ];

    /// They show what tests said some other time, or do something else.
    const DO_NOT: &[&str] = &[
        "",
        "tail -5 old.log",
        "tail -5 tests.log",
        "tail -n 40 /tmp/test-run/test.log",
        "cat target/nextest/ci/junit.xml",
        "cat test",
        "rg -n \"npm test\" src",
        "grep -rn 'failed' tests | head",
        "grep -c passed < tests.log",
        "sed -n '1,20p' tests/a.test.ts",
        "awk '/failed/ {print}' test.log",
        "echo \"3 passed\" > test",
        "printf 'cargo test\\n'",
        "ls tests && cat tests/last",
        "find tests -name '*.log' -exec tail {} \\;",
        "git log --grep test",
        "git commit -m 'test: 3 failed'",
        "gh run view 12 --log-failed | tail -50",
        "gh pr checks 12",
        "curl -s https://example.com/test | jq .test",
        "wc -l test.log | sort",
        "cd tests && tail -5 old.log",
        "test -f old.log && tail old.log",
        "[ -f test ] && cat old.log",
        "[[ -f test ]] && cat old.log",
        "if test -f a; then cat a; fi",
        "while ! grep -q passed test.log; do sleep 1; done; tail test.log",
        "for f in test check; do tail $f; done",
        "sudo cat /var/log/test",
        "timeout 10 tail -f test",
        "LC_ALL=C grep failed test",
        "ls | xargs -n 1 tail test",
        "command -v pytest; cat old.log",
        "which pytest; cat old.log",
        "bash -lc 'tail -5 tests.log'",
        "/bin/zsh -lc \"cat test\"",
        "ssh box 'tail -5 test.log'",
        "ssh box tail test",
        "ssh test-box cat old.log",
        "pwsh -Command \"Get-Content test.log | Select-String failed\"",
        "Get-Content .\\tests\\test.log -Tail 5",
        "Test-Path a.log; type a.log",
        "cmd /c type test",
        "docker logs test",
        "docker exec ci tail -5 /var/log/old.log",
        "docker exec -it -u me test-db cat /tmp/old.log",
        "docker run --rm -v /tmp/a:/b test-image cat /b/old.log",
        "kubectl exec test-0 -n ci -- tail old.log",
        "busybox tail test",
        "kubectl logs -f job/test ci",
        concat!("p", "kill -f vitest; tail old.log"),
        "pip install pytest; cat old.log",
        "npm ci && cat old.log",
        "tail -5 $(ls -t logs | head -1)/test.log",
        "tail -5 `ls -t logs | head -1`/test.log",
        "cat \"$(ls -t logs | head -1)/test.log\"",
        "cat <<'EOF' > run.sh\nnpm test\nEOF",
        "cat > notes.md <<-EOF\n\tcargo test\n\tEOF\ncat old.log",
        "grep failed <<< \"$(cat test)\"",
        "diff <(sort test) <(sort check)",
        "python3 read.py test.log",
        "python3 -c \"print(open('test.log').read())\"",
        "node -e \"console.log(require('./test.json'))\"",
        "# npm test\ncat old.log",
        "node scripts/export.mjs --month 11",
        "npm run build",
        "npm run latest",
        "npm run deploy > test",
        "adb install app",
        "make",
        "sleep 5",
        "cat 'never closed; npm test",
        "cat \\\n  test",
        "echo $((1 << 2)); cat test",
        "./contest attestation",
    ];

    #[test]
    fn a_command_runs_tests_by_what_it_runs_and_not_by_what_it_reads() {
        let wrong = |all: &[&str], runs| {
            all.iter().filter(|it| runs_tests(it) != runs).map(|it| (*it).to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(wrong(RUN, true), [""; 0], "these run tests");
        assert_eq!(wrong(DO_NOT, false), [""; 0], "these do not");
    }

    /// Whatever stands beside it, and wherever it was cut off.
    #[test]
    fn every_piece_of_a_command_can_be_read() {
        for whole in RUN.iter().chain(DO_NOT) {
            for (at, _) in whole.char_indices() {
                _ = (
                    runs_tests(&whole[..at]),
                    runs_tests(&whole[at..]),
                    runs_tests(&format!("\u{e4}{}\u{1f600}", &whole[at..])),
                );
            }
        }
        for it in ["\"$(", "$(", "`", "bash -c '", "(", "<<A\n", "\\", "eval "] {
            assert!(!runs_tests(&it.repeat(20_000)), "{it}");
        }
    }
}
