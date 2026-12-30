use super::*;
use std::time::Instant;

fn show(what: &str, mut all: Vec<f64>) {
    all.sort_by(f64::total_cmp);
    println!("| {what} | {:.4} ms | {:.4} to {:.4} |", all[all.len() / 2], all[0], all[all.len() - 1]);
}

/// Lines from a program until they are values, over a real pipe.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn hunt_lines() {
    let words = |size: usize| "a line with \"words\" and more\n".repeat(size / 29 + 1)[..size].to_owned();
    for (size, count) in [(1 << 10, 200), (100 << 10, 100), (10 << 20, 7), (30 << 20, 3)] {
        let line = format!("{}\n", serde_json::json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": words(size)}]}}));
        let file = std::env::temp_dir().join(format!("hunt-{size}-{}", std::process::id()));
        std::fs::write(&file, &line).unwrap();
        let (into, mut lines) = mpsc::channel(256);
        let mut child = tokio::process::Command::new("sh").arg("-c").arg("while read x; do cat \"$0\"; done").arg(&file)
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).kill_on_drop(true).spawn().unwrap();
        let (mut up, out) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        tokio::spawn(read(out, into));
        let mut all = vec![];
        for _ in 0..count {
            let began = Instant::now();
            tokio::io::AsyncWriteExt::write_all(&mut up, b"x\n").await.unwrap();
            lines.recv().await.unwrap();
            all.push(began.elapsed().as_secs_f64() * 1e3);
        }
        show(&format!("line of {} KB, with a new `cat`", size >> 10), all);
        let mut all = vec![];
        for _ in 0..count { let began = Instant::now(); std::hint::black_box(words::parse(line.as_bytes())); all.push(began.elapsed().as_secs_f64() * 1e3); }
        show(&format!("line of {} KB, only parsed", size >> 10), all);
        let text = words(size);
        let mut all = vec![];
        for _ in 0..count { let began = Instant::now(); std::hint::black_box(words::found(&text)); all.push(began.elapsed().as_secs_f64() * 1e3); }
        show(&format!("result of {} KB, stripped for its 4 KB", size >> 10), all);
        std::fs::remove_file(&file).unwrap();
    }
    let one = |i: usize| serde_json::json!({"type": "stream_event", "uuid": "0198f0aa-0000-7000-8000-000000000000", "event": {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": format!("word {i} ")}}});
    let all_lines: String = (0..20_000).map(|i| format!("{}\n", one(i))).collect();
    let mut all = vec![];
    for _ in 0..7 {
        let (into, mut lines) = mpsc::channel(256);
        let bytes = std::io::Cursor::new(all_lines.clone().into_bytes());
        let began = Instant::now();
        tokio::spawn(read(bytes, into));
        while lines.recv().await.is_some() {}
        all.push(began.elapsed().as_secs_f64() * 1e3);
    }
    show("20,000 pieces, read and parsed", all);
    let (a, b): (String, String) = ((0..2_000).map(|i| format!("old {i}\n")).collect(), (0..2_000).map(|i| format!("new {i}\n")).collect());
    let all = (0..7).map(|_| { let began = Instant::now(); std::hint::black_box(words::differ(&a, &b)); began.elapsed().as_secs_f64() * 1e3 }).collect();
    show("differ, 2,000 lines all new", all);
}
