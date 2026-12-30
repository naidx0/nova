use super::*;
use std::time::Instant;

fn show(what: &str, mut all: Vec<f64>) {
    all.sort_by(f64::total_cmp);
    println!("| {what} | {:.3} ms | {:.3} to {:.3} |", all[all.len() / 2], all[0], all[all.len() - 1]);
}

/// What a command prints, in pieces.
#[test]
#[ignore]
fn hunt_codex() {
    for size in [80, 1_000, 8_000] {
        for n in [100, 1_000, 10_000] {
            for bare in [false, true] {
                let all = (0..5).map(|_| {
                    let mut speaks = Speaks::default();
                    let mut desk = Desk::new(words::Folder::new(std::path::Path::new("/work")));
                    let call = Call { tool: Tool::Run, target: "make".into(), state: CallState::Running, ..Call::default() };
                    desk.call("c1", call.clone());
                    speaks.prints.insert("c1".into(), (call, String::new()));
                    let one = format!("{}\n", "\u{1b}[32mok\u{1b}[0m compiled one more part of it; ".repeat(300).get(..size - 1).unwrap());
                    let params = json!({"itemId": "c1", "delta": one});
                    let began = Instant::now();
                    for _ in 0..n {
                        if bare {
                            // The ceiling: only kept, and looked at four times a second.
                            let said = &mut speaks.prints.get_mut("c1").unwrap().1;
                            said.push_str(text(&params["delta"]));
                            if said.len() > KEPT { said.drain(..said.ceil_char_boundary(said.len() - KEPT / 2)); }
                        } else {
                            speaks.told("item/commandExecution/outputDelta", &params, &mut desk);
                        }
                    }
                    began.elapsed().as_secs_f64() * 1e3
                }).collect();
                show(&format!("codex: {n} pieces of {size} B, {}", if bare { "only kept" } else { "today" }), all);
            }
        }
    }
}
