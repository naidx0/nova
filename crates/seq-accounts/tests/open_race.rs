// Windows CI (Dec 1): the app's usage watcher and Settings opened one fresh accounts.db at once, and the second opener's
// migration failed with "duplicate column name: wire_api": both read the column as missing, both added it.
use seq_accounts::Accounts;
use std::sync::{Arc, Barrier};

#[test]
fn openers_racing_on_a_fresh_database_all_open_it() {
    for round in 0..20 {
        let dir =
            std::env::temp_dir().join(format!("seqa-open-race-{}-{round}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let n = 8;
        let gate = Arc::new(Barrier::new(n));
        let openers: Vec<_> = (0..n)
            .map(|_| {
                let (dir, gate) = (dir.clone(), gate.clone());
                std::thread::spawn(move || {
                    gate.wait();
                    Accounts::open(dir.join("data"), dir.join("home"))
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                })
            })
            .collect();
        for o in openers {
            o.join()
                .unwrap()
                .unwrap_or_else(|e| panic!("round {round}: an opener failed: {e}"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
