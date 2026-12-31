//! Whether a command ran tests. "1 failed" stands in many outputs, and only where tests ran does it say how the command went:
//! `tail` of an old log prints it too.

/// Whether one of the programs in this command runs tests, by their names and by what they are told to do. It is only asked
/// where a number of tests stands already, for the command is read letter by letter.
pub fn runs_tests(_command: &str) -> bool {
    // As it was until now: whatever a command printed was believed.
    true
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
        "kubectl logs -f job/test ci",
        "pkill -f vitest; tail old.log",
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
