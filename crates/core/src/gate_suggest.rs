//! The checks a project already has, read from its own files and never run: a `package.json`'s test, lint, typecheck
//! and build scripts (with the package manager its lockfile names), a Cargo package's `cargo test` and `cargo clippy`,
//! a Go module's `go test ./...` and `go vet ./...`, a Python project's `pytest`, and a Makefile's `test` target.
//! Settings > Checks offers each one with an Add, so setting a project's checks up is a press per check (owner, review
//! 6: "make it clear and easy to set up").

use std::path::Path;

/// One check the project could have: its name on the page and the command it runs in the project's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub name: String,
    pub command: String,
}

/// The `package.json` scripts offered, in order, with the check's name: the first script present of each group.
const SCRIPTS: [(&str, &[&str]); 4] = [
    ("Tests", &["test"]),
    ("Lint", &["lint"]),
    ("Types", &["typecheck", "type-check", "check-types", "tsc"]),
    ("Build", &["build"]),
];

/// The script npm writes into a new `package.json`: not a test suite.
const NO_TEST: &str = "no test specified";

/// The package manager a JavaScript project uses, by its lockfile; npm when there is none.
fn package_manager(root: &Path) -> &'static str {
    if root.join("pnpm-lock.yaml").is_file() {
        "pnpm"
    } else if root.join("yarn.lock").is_file() {
        "yarn"
    } else if root.join("bun.lockb").is_file() || root.join("bun.lock").is_file() {
        "bun"
    } else {
        "npm"
    }
}

/// How `manager` runs the script `script`: `npm test` and `npm run lint`, `pnpm test` and `pnpm run lint`, `yarn lint`,
/// `bun run lint` (a bare `bun test` is Bun's own runner, not the script).
fn run_script(manager: &str, script: &str) -> String {
    match (manager, script) {
        ("npm" | "pnpm", "test") => format!("{manager} test"),
        ("npm" | "pnpm" | "bun", _) => format!("{manager} run {script}"),
        _ => format!("{manager} {script}"),
    }
}

fn from_package_json(root: &Path) -> Vec<Suggestion> {
    let Ok(text) = std::fs::read_to_string(root.join("package.json")) else {
        return Vec::new();
    };
    let Ok(json) = crate::json_from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let Some(scripts) = json.get("scripts").and_then(|s| s.as_object()) else {
        return Vec::new();
    };
    let manager = package_manager(root);
    let mut out = Vec::new();
    for (name, keys) in SCRIPTS {
        let found = keys.iter().find(|k| {
            scripts
                .get(**k)
                .and_then(|v| v.as_str())
                .is_some_and(|body| !body.trim().is_empty() && !body.contains(NO_TEST))
        });
        if let Some(key) = found {
            out.push(Suggestion {
                name: name.into(),
                command: run_script(manager, key),
            });
        }
    }
    out
}

/// Whether the project's Makefile has a `test` target (`test:`, `test :`, `test::`), never a variable (`test:=`).
fn make_test(root: &Path) -> bool {
    let target = |l: &str| {
        let Some(rest) = l.strip_prefix("test") else {
            return false;
        };
        let rest = rest.trim_start_matches([' ', '\t']);
        rest.starts_with(':') && !rest.starts_with(":=") && !rest.starts_with("::=")
    };
    ["Makefile", "makefile", "GNUmakefile"]
        .iter()
        .any(|f| std::fs::read_to_string(root.join(f)).is_ok_and(|t| t.lines().any(target)))
}

/// Whether the project runs pytest: a `pytest.ini`, or pytest settings in `pyproject.toml` (`[tool.pytest]`, or
/// `[tool.pytest.ini_options]`), `setup.cfg` or `tox.ini`.
fn uses_pytest(root: &Path) -> bool {
    root.join("pytest.ini").is_file()
        || std::fs::read_to_string(root.join("pyproject.toml")).is_ok_and(|t| {
            t.lines()
                .any(|l| matches!(l.trim(), "[tool.pytest]" | "[tool.pytest.ini_options]"))
        })
        || std::fs::read_to_string(root.join("setup.cfg"))
            .is_ok_and(|t| t.contains("[tool:pytest]"))
        || std::fs::read_to_string(root.join("tox.ini")).is_ok_and(|t| t.contains("[pytest]"))
}

/// The checks `root` already has, in the order the page offers them: a name appears once (the first source wins), and
/// nothing is offered for a folder that holds none of these files.
pub fn suggest(root: &Path) -> Vec<Suggestion> {
    let s = |name: &str, command: &str| Suggestion {
        name: name.into(),
        command: command.into(),
    };
    let mut all = from_package_json(root);
    if root.join("Cargo.toml").is_file() {
        all.push(s("Tests", "cargo test"));
        all.push(s("Lint", "cargo clippy"));
    }
    if root.join("go.mod").is_file() {
        all.push(s("Tests", "go test ./..."));
        all.push(s("Vet", "go vet ./..."));
    }
    if uses_pytest(root) {
        all.push(s("Tests", "pytest"));
    }
    if make_test(root) {
        all.push(s("Tests", "make test"));
    }
    let mut out: Vec<Suggestion> = Vec::new();
    for x in all {
        if !out.iter().any(|o| o.name == x.name) {
            out.push(x);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        dir
    }

    fn pairs(v: &[Suggestion]) -> Vec<(&str, &str)> {
        v.iter()
            .map(|s| (s.name.as_str(), s.command.as_str()))
            .collect()
    }

    #[test]
    fn a_package_json_offers_its_scripts_with_the_lockfiles_manager() {
        let json = r#"{"scripts":{"build":"vite build","test":"vitest run","lint":"eslint .","typecheck":"tsc --noEmit","dev":"vite"}}"#;
        let npm = project(&[("package.json", json)]);
        assert_eq!(
            pairs(&suggest(npm.path())),
            [
                ("Tests", "npm test"),
                ("Lint", "npm run lint"),
                ("Types", "npm run typecheck"),
                ("Build", "npm run build")
            ]
        );
        let pnpm = project(&[("package.json", json), ("pnpm-lock.yaml", "")]);
        assert_eq!(suggest(pnpm.path())[1].command, "pnpm run lint");
        let yarn = project(&[("package.json", json), ("yarn.lock", "")]);
        assert_eq!(suggest(yarn.path())[0].command, "yarn test");
        let bun = project(&[("package.json", json), ("bun.lock", "")]);
        assert_eq!(suggest(bun.path())[0].command, "bun run test");
    }

    #[test]
    fn npms_placeholder_test_and_an_empty_script_are_not_checks() {
        let dir = project(&[(
            "package.json",
            r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1","lint":"  "}}"#,
        )]);
        assert!(suggest(dir.path()).is_empty());
        let broken = project(&[("package.json", "{ not json")]);
        assert!(suggest(broken.path()).is_empty());
    }

    #[test]
    fn rust_go_python_and_make_projects_offer_their_own_and_a_name_appears_once() {
        assert_eq!(
            pairs(&suggest(project(&[("Cargo.toml", "[package]")]).path())),
            [("Tests", "cargo test"), ("Lint", "cargo clippy")]
        );
        assert_eq!(
            pairs(&suggest(project(&[("go.mod", "module x")]).path())),
            [("Tests", "go test ./..."), ("Vet", "go vet ./...")]
        );
        assert_eq!(
            pairs(&suggest(
                project(&[("pyproject.toml", "[tool.pytest.ini_options]")]).path()
            )),
            [("Tests", "pytest")]
        );
        assert_eq!(
            pairs(&suggest(
                project(&[("Makefile", "build:\n\tcc\ntest:\n\t./t\n")]).path()
            )),
            [("Tests", "make test")]
        );
        // A JavaScript project with a Makefile: its own test script is the one offered.
        let both = project(&[
            ("package.json", r#"{"scripts":{"test":"jest"}}"#),
            ("Makefile", "test:\n\tnpm test\n"),
        ]);
        assert_eq!(pairs(&suggest(both.path())), [("Tests", "npm test")]);
        assert!(suggest(project(&[("README.md", "hi")]).path()).is_empty());
    }

    /// Review: a Makefile variable named `test` is not a target, and a table that only starts like pytest's is not
    /// pytest's; `test :` with a space is a target.
    #[test]
    fn a_make_variable_and_a_lookalike_table_offer_nothing() {
        for make in ["test:=1\n", "test ::= 1\n", "tests:\n\t./t\n"] {
            assert!(
                suggest(project(&[("Makefile", make)]).path()).is_empty(),
                "{make:?}"
            );
        }
        assert_eq!(
            pairs(&suggest(
                project(&[("Makefile", "test : build\n\t./t\n")]).path()
            )),
            [("Tests", "make test")]
        );
        assert!(
            suggest(project(&[("pyproject.toml", "[tool.pytestish]\nx = 1\n")]).path()).is_empty()
        );
        assert_eq!(
            pairs(&suggest(
                project(&[("pyproject.toml", "[project]\n\n[tool.pytest]\n")]).path()
            )),
            [("Tests", "pytest")]
        );
    }
}
