//! Whether a command only reads. "1 failed" stands in many outputs, and `tail` of an old log prints it too, where nothing failed.

/// They show what stands somewhere, or say something, and start no other program.
const READERS: &str = "cat tac zcat head tail grep egrep fgrep zgrep rg ls wc cut tr uniq nl sort less awk sed jq echo printf cd \
    pwd true get-content gc type select-string sls select-object";
/// With one of these, one of them starts a program after all: `rg --pre`, `sort --compress-program`, `less +!`.
const STARTS: [&str; 4] = ["--pre", "--hostname-bin", "--com", "+"];

/// Whether every part of this command surely just reads. A number of tests in what it printed is none of its own then. Whatever is
/// not known here does not, for a failure that is lost is worse than a red too many.
pub fn only_reads(command: &str) -> bool {
    let Some(mut parts) = parts(command) else { return false };
    parts.retain(|it| !it.is_empty());
    !parts.is_empty() && parts.iter().all(|it| reads(it))
}

fn reads(part: &[String]) -> bool {
    let (program, rest) = (part[0].to_ascii_lowercase(), &part[1..]);
    match (&*program, rest) {
        ("sh" | "bash" | "zsh" | "/bin/sh" | "/bin/bash" | "/bin/zsh", [how, text]) => {
            ["-c", "-lc"].contains(&&**how) && only_reads(text)
        }
        // This one and the next can start programs from their own language.
        ("awk", _) => rest.iter().all(|it| {
            !it.contains(['|', '@']) && !it.contains("system") && (!it.starts_with('-') || it.starts_with("-F"))
        }),
        // Lines by their numbers or by what stands in them: "1,20p", "/failed/,$p".
        ("sed", [how, lines, files @ ..]) => {
            let plain = |it: &str| it.chars().all(|c| c.is_ascii_digit() || ",;$p! ".contains(c));
            how == "-n"
                && !files.iter().any(|it| it.starts_with('-'))
                && !lines.contains('\\')
                && lines.split('/').step_by(2).all(plain)
        }
        ("sed", _) => false,
        _ => {
            READERS.split(' ').any(|it| it == program)
                && !rest.iter().any(|it| STARTS.iter().any(|start| it.starts_with(start)))
        }
    }
}

/// The words of each part. Nothing where a shell would do more with them than to part them.
fn parts(command: &str) -> Option<Vec<Vec<String>>> {
    let (mut parts, mut word, mut rest, mut last) = (vec![vec![]], None::<String>, command, ' ');
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            // "2>&1" is one word.
            ' ' | '\t' | '\r' | '\n' | ';' | '|' | '&' if (last, c) != ('>', '&') => {
                parts.last_mut()?.extend(word.take());
                if !" \t\r".contains(c) {
                    parts.push(vec![]);
                }
            }
            '\'' | '"' => {
                let (text, after) = rest.split_once(c)?;
                if c == '"'
                    && (text.ends_with('\\') || text.contains('`') || text.contains("$(") || text.contains("${ "))
                    || last == '$'
                {
                    return None;
                }
                word.get_or_insert_default().push_str(text);
                rest = after;
            }
            '#' if word.is_none() => rest = rest.find('\n').map_or("", |at| &rest[at..]),
            '`' | '(' | ')' | '{' | '}' => return None,
            '<' if last == '<' => return None,
            // In a path of Windows it stands for itself.
            '\\' if !rest.starts_with(|c: char| c.is_alphanumeric() || c == '.') => return None,
            _ => word.get_or_insert_default().push(c),
        }
        last = c;
    }
    parts.last_mut()?.extend(word);
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::only_reads;

    /// The number of tests in what these print is kept: they ran some, or nobody can say that they did not.
    const KEPT: &[&str] = &[
        // Two rounds of readers found these: tests that ran, and the pipe behind them hides how they ended.
        "npm run coverage | tail -5",
        "cargo llvm-cov | tail -5",
        "npx wdio run wdio.conf.ts 2>&1 | tail -5",
        "npm --prefix install run test:unit | tail -5",
        "node -r dotenv/config node_modules/.bin/jest 2>&1 | tail -5",
        "node --import ./setup.mjs node_modules/jest/bin/jest.js | tail -5",
        "sudo -u app bash -lc 'npm test 2>&1 | tail -5'",
        "env -u FOO bash -c 'npm test | tail -5'",
        "ls packages | xargs -I % sh -c 'cd packages/% && npm test | tail -5'",
        "docker exec shop npm test -- -t checkout | tail -20",
        "docker exec shop pytest -k logs | tail -5",
        "docker run --rm --entrypoint sh shop -c 'npm test 2>&1 | tail -5'",
        "docker exec -i shop bash <<'EOF'\ncd /shop\nnpm test 2>&1 | tail -5\nEOF",
        "cat > src/pay.test.ts <<'EOF'\ntest('a')\nEOF\nnpx vitest run 2>&1 | tail -20",
        "npm test > /dev/null && tail old.log",
        // Nobody knows what runs in these.
        "make",
        "bash all.sh | tail -5",
        "npm run build",
        "npm run lint",
        "./tail old.log",
        "$SHOW old.log",
        "cat run.sh | sh",
        "docker logs test",
        "tail -5 $(./newest.sh)",
        "tail -5 \"$(npm test)\"",
        "cat `npm test`",
        "echo \"${ npm test; }\"",
        "cat <(npm test)",
        // Who waits reads what is only being made.
        "sleep 60; tail -5 /tmp/test.log",
        // They only read as well, and something stands around them. Rather one red too many than one that is lost.
        "sudo -u ci cat old.log",
        "busybox tail test",
        "docker exec ci tail -5 /var/log/old.log",
        "ssh test-box cat old.log",
        "printf x | xargs -I {} tail -1 test",
        "for f in test check; do tail $f; done",
        // Each of these begins with one that reads.
        "tail old.log; npm test",
        "tail old.log & npm test",
        "tail old.log\nnpm test",
        "echo \">\"&npm test",
        "tail old.log # don't\nnpm test # don't",
        "echo \\'; npm test; echo \\'",
        "echo \"\\\"\"; npm test; echo \"\\\"\"",
        "Get-Content \"C:\\logs\\\"; npm test; echo \"a\"",
        "echo $'\\''; npm test; echo '",
        "cat <<A\n'\nA\nnpm test\necho '",
        "awk 'BEGIN { system(\"npm test\") }' old.log",
        "awk 'BEGIN { while ((\"npm test\" | getline a) > 0) print a }' old.log",
        "awk -f runs.awk old.log",
        "sed -n '1e npm test' old.log",
        "sed 's/a/npm test/e' old.log",
        "sed -n -f runs.sed old.log",
        "sed -n 1p -e '1e npm test' old.log",
        "rg --pre ./runs.sh failed old.log",
        "sort --compress-program=./runs.sh old.log",
        "less '+!npm test' old.log",
        "Get-Content old.log | Select-Object @{e={npm test}}",
        "bash -c 'tail old.log; npm test'",
        "bash old.log",
        // It is not whole.
        "cat 'never closed",
        "",
        " ; ",
        // As agents write them.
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

    /// And here it is dropped: every part of them surely just reads.
    const DROPPED: &[&str] = &[
        // The person saw "1 failed" in red at these.
        "tail -5 old.log",
        "tail -n 40 /tmp/test-run/test.log",
        "grep -rn 'failed' tests | head",
        "grep -c passed < tests.log",
        "cat test",
        "cat target/nextest/ci/junit.xml",
        "rg -n \"npm test\" src",
        "rg --color=never 'failed|passed' test.log",
        "grep \"failed\\|passed\" test.log 2>/dev/null",
        "grep -E '^(ok|not ok)|failed' test.log 2>&1 | tail -20",
        "sed -n '1,20p' tests/a.test.ts",
        "sed -n '/failed/,$p' test.log",
        "sed -n 5p test.log",
        "awk '/failed/ {print}' test.log",
        "awk -F: '{ print $2 }' test.log",
        "wc -l test.log | sort",
        "less test.log",
        "ls tests && cat tests/last",
        "cd tests && tail -5 old.log",
        "cd /w/shop\ntail -5 old.log",
        "# npm test, and what it said\ncat old.log",
        "echo \"3 passed\" > test",
        "printf 'cargo test\\n'",
        "echo '--- it said'; tail -5 \"$LOG\"; echo; tail -5 b.log || true",
        "tail -5 old.log | grep failed | sort | uniq -c | cut -c 1-80",
        "cat 'a; npm test.log'",
        "bash -lc 'tail -5 tests.log'",
        "/bin/zsh -lc \"cat test | head -5\"",
        "Get-Content .\\tests\\test.log -Tail 5",
        "Get-Content 'C:\\logs\\test.log' | Select-String failed | Select-Object -Last 5",
    ];

    #[test]
    fn a_number_of_tests_is_dropped_only_where_every_part_surely_just_reads() {
        let wrong = |all: &[&str], kept| {
            all.iter().filter(|it| only_reads(it) == kept).map(|it| (*it).to_owned()).collect::<Vec<_>>()
        };
        assert_eq!((wrong(KEPT, true), wrong(DROPPED, false)), (vec![], vec![]), "to be kept, and to be dropped");
    }

    /// Wherever it was cut off, and whatever letters stand beside it.
    #[test]
    fn every_piece_of_a_command_can_be_read() {
        for whole in KEPT.iter().chain(DROPPED) {
            for (at, _) in whole.char_indices() {
                _ = (only_reads(&whole[..at]), only_reads(&format!("\u{e4}{}\u{1f600}", &whole[at..])));
            }
        }
        for it in ["\"$(", "$(", "`", "bash -c '", "(", "<<A\n", "\\", "eval ", "'\"", "cat 'a' \"b\";"] {
            _ = only_reads(&it.repeat(20_000));
        }
    }
}
