use super::*;
use std::time::Instant;

fn show(what: &str, mut all: Vec<f64>) {
    all.sort_by(f64::total_cmp);
    println!("| {what} | {:.3} ms | {:.3} to {:.3} |", all[all.len() / 2], all[0], all[all.len() - 1]);
}

/// A command whose whole output comes again with each update.
#[test]
#[ignore]
fn hunt_acp() {
    for n in [50, 200, 1_000] {
        let line = "a line of a build that goes on, with some words in it, about eighty letters long\n";
        let lines: Vec<String> = (1..=n).map(|i| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1",
            "update": {"sessionUpdate": "tool_call_update", "toolCallId": "c1", "title": "make", "kind": "execute", "status": "in_progress",
            "rawInput": {"command": "make"}, "content": [{"type": "content", "content": {"type": "text", "text": line.repeat(i)}}]}}}).to_string()).collect();
        let (mut parse, mut hear) = (vec![], vec![]);
        for _ in 0..5 {
            let mut desk = Desk::new(words::Folder::new(Path::new("/work")));
            desk.runs();
            let mut speaks = Speaks { session: "s1".into(), opened: true, ..Speaks::default() };
            let began = Instant::now();
            let all: Vec<Value> = lines.iter().map(|it| serde_json::from_str(it).unwrap()).collect();
            parse.push(began.elapsed().as_secs_f64() * 1e3);
            let began = Instant::now();
            all.iter().for_each(|it| speaks.told(&it["params"]["update"], &mut desk));
            hear.push(began.elapsed().as_secs_f64() * 1e3);
            assert!(!desk.told().is_empty());
        }
        let mb = lines.iter().map(String::len).sum::<usize>() as f64 / 1e6;
        show(&format!("acp: {n} updates, {mb:.1} MB, parsed"), parse);
        show(&format!("acp: {n} updates, {mb:.1} MB, heard"), hear);
    }
}
