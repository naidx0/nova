//! Offline paired benchmark. Build a local dependency once, then check a consumer in fresh worktrees.
use sequence_core::worktree::{create, create_warm, WarmSeed};
use std::{fs, path::Path, process::Command, time::Instant};

fn rustc(dir: &Path, args: &[&str]) {
    let mut command = Command::new("rustc");
    sequence_core::process::hide_console(&mut command);
    assert!(command
        .current_dir(dir)
        .args(args)
        .status()
        .unwrap()
        .success());
}

fn dependency(dir: &Path) {
    fs::create_dir_all(dir.join(".nova-cache")).unwrap();
    rustc(
        dir,
        &[
            "--crate-type=rlib",
            "fixture.rs",
            "--out-dir",
            ".nova-cache",
        ],
    );
}

fn main() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    fs::create_dir(&repo).unwrap();
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        sequence_core::process::hide_console(&mut command);
        let o = command
            .current_dir(&repo)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "{:?}", o.stderr);
        String::from_utf8(o.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-q"]);
    let mut modules = String::new();
    for i in 0..128 {
        modules.push_str(&format!("pub mod m{i};\n"));
        let source = (0..16)
            .map(|j| {
                format!(
                    "pub fn f{j}(x:u64)->u64 {{ x.wrapping_mul({}).rotate_left({j}) }}\n",
                    i + 1
                )
            })
            .collect::<String>();
        fs::write(repo.join(format!("m{i}.rs")), source).unwrap();
    }
    fs::write(repo.join("fixture.rs"), modules).unwrap();
    fs::write(repo.join(".gitignore"), "/.nova-cache/\n").unwrap();
    fs::write(
        repo.join("main.rs"),
        "extern crate fixture; fn main(){assert_eq!(fixture::m1::f0(3),6);}",
    )
    .unwrap();
    git(&["add", "--", "*.rs", ".gitignore"]);
    git(&[
        "-c",
        "user.name=Fixture",
        "-c",
        "user.email=fixture@example.com",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "fixture",
    ]);
    let rev = git(&["rev-parse", "HEAD"]);
    dependency(&repo);
    let seed = WarmSeed::capture(&repo.join(".nova-cache/libfixture.rlib"), &rev).unwrap();
    let mut samples = [vec![], vec![]];
    for n in 0..6 {
        for warm in [n % 2 == 1, n % 2 == 0] {
            let id = format!("trial{n}{warm}");
            let start = Instant::now();
            let (wt, hit) = if warm {
                create_warm(temp.path(), &repo, &id, &rev, &seed).unwrap()
            } else {
                (create(temp.path(), &repo, &id, Some(&rev)).unwrap(), false)
            };
            let made = start.elapsed().as_millis();
            if !hit {
                dependency(&wt.path);
            }
            rustc(
                &wt.path,
                &[
                    "main.rs",
                    "--emit=metadata",
                    "--extern",
                    "fixture=.nova-cache/libfixture.rlib",
                ],
            );
            let total = start.elapsed().as_millis();
            println!("{id} cloned={hit} create={made}ms first_check={total}ms");
            samples[warm as usize].push((made, total));
        }
    }
    for (i, rows) in samples.iter().enumerate() {
        let median = |mut v: Vec<u128>| {
            v.sort();
            (v[2] + v[3]) as f64 / 2.
        };
        println!(
            "warm={} median create={}ms first_check={}ms",
            i == 1,
            median(rows.iter().map(|x| x.0).collect()),
            median(rows.iter().map(|x| x.1).collect())
        );
    }
}
