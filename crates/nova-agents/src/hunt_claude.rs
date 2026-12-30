use super::*;
use std::time::Instant;

fn show(what: &str, mut all: Vec<f64>) {
    all.sort_by(f64::total_cmp);
    println!("| {what} | {:.3} ms | {:.3} to {:.3} |", all[all.len() / 2], all[0], all[all.len() - 1]);
}
fn desk() -> Desk {
    Desk::new(words::Folder::new(Path::new("/work")))
}
fn event(event: Value) -> Value {
    json!({"type": "stream_event", "uuid": "u", "session_id": "s", "parent_tool_use_id": null, "event": event})
}

/// An answer in pieces, and the input of a tool in pieces.
#[test]
#[ignore]
fn hunt_claude() {
    for n in [200, 2_000, 20_000] {
        let all = (0..7).map(|_| {
            let (mut speaks, mut desk) = (Speaks::default(), desk());
            speaks.hear(event(json!({"type": "message_start", "message": {"id": "m1"}})), &mut desk);
            let lines: Vec<_> = (0..n).map(|i| event(json!({"type": "content_block_delta", "index": 0,
                "delta": {"type": "text_delta", "text": format!("word {i} ")}}))).collect();
            let began = Instant::now();
            lines.into_iter().for_each(|line| speaks.hear(line, &mut desk));
            began.elapsed().as_secs_f64() * 1e3
        }).collect();
        show(&format!("claude: answer of {n} pieces"), all);
    }
    let todo = json!({"todos": (0..60).map(|i| json!({"content": format!("Step {i}, the next, of many"), "status": "pending", "activeForm": "Doing"})).collect::<Vec<_>>()}).to_string();
    let bash = json!({"command": format!("python3 - <<'X'\n{}X", "f(1, 2, [3, 4], 'a, b')\n".repeat(400)), "description": "Do"}).to_string();
    let file = json!({"file_path": "/work/a.rs", "content": "let a = f(1, 2);\n".repeat(400)}).to_string();
    for (what, name, input) in [("todo list", "TodoWrite", todo), ("long command", "Bash", bash), ("whole file", "Write", file)] {
        for size in [1 << 10, 2 << 10, 4 << 10, 8 << 10] {
            let input = &input[..size.min(input.len())];
            for new in [false, true] {
                let all = (0..5).map(|_| {
                    let (mut speaks, mut desk) = (Speaks::default(), desk());
                    speaks.hear(event(json!({"type": "message_start", "message": {"id": "m1"}})), &mut desk);
                    speaks.hear(event(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "c1", "name": name, "input": {}}})), &mut desk);
                    let pieces: Vec<String> = input.as_bytes().chunks(12).map(|it| String::from_utf8_lossy(it).into()).collect();
                    let began = Instant::now();
                    for piece in &pieces {
                        // The ceiling: a beginning that was no whole one before is none now, so only new commas count.
                        if new && !piece.contains(',') {
                            if let Some((_, input)) = &mut speaks.typed { input.push_str(piece); }
                            continue;
                        }
                        if new && let Some((block, input)) = &mut speaks.typed {
                            let from = input.len();
                            input.push_str(piece);
                            for at in input[from..].match_indices(',').map(|it| it.0 + from) {
                                let v = serde_json::from_str::<Value>(&format!("{}}}", &input[..at])).ok();
                                std::hint::black_box((v, &block));
                            }
                            if input.len() > 4 << 10 { speaks.typed = None; }
                            continue;
                        }
                        speaks.types(piece, &mut desk);
                    }
                    began.elapsed().as_secs_f64() * 1e3
                }).collect();
                show(&format!("claude: {what}, {size} B, {}", if new { "only new commas" } else { "today" }), all);
            }
        }
    }
}
