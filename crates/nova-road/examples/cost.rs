//! MEASURING ONLY: cargo run --release -p nova-road --example cost
#![allow(dead_code, clippy::unwrap_used)]
#[path = "../src/cost.rs"]
mod cost;
#[path = "../src/tab.rs"]
mod tab;
use cost::Cost;
use std::{hint::black_box, time::Instant};

fn mid(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    format!("{:9.3} ({:.3}..{:.3})", all[all.len() / 2], all[0], all[all.len() - 1])
}
fn runs(name: &str, it: &mut Cost, does: impl Fn(&mut Cost)) {
    let (mut hear, mut view, mut news, mut bytes) = (vec![], vec![], vec![], vec![]);
    for _ in 0..9 {
        let t = Instant::now();
        does(it);
        it.takes();
        hear.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        let v = it.view();
        view.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        let out = it.news(v);
        news.push(t.elapsed().as_secs_f64() * 1e3);
        bytes.push(black_box(out).len() as f64);
    }
    println!("{name:44} hear {} view {} news {} bytes {:.0}", mid(hear), mid(view), mid(news), { bytes.sort_by(f64::total_cmp); bytes[4] });
}
fn main() {
    println!("ms, middle (least..most) of 9");
    for sessions in [100, 2_000, 20_000] {
        let t = Instant::now();
        let mut it = Cost::new(sessions, 40, 1_000);
        let made = t.elapsed();
        let first = it.turn();
        let v: serde_json::Value = serde_json::from_str(&first).unwrap();
        println!("== {sessions} sessions: made {made:?}, first view {} bytes, threads {}, rows {}, reach {}", first.len(), v["view"]["threads"].as_array().unwrap().len(), v["view"]["rows"]["fresh"].as_array().unwrap().len(), v["view"]["reach"]);
        runs("  one fragment of 20 letters", &mut it, |it| it.grow("twenty letters more "));
        runs("  one step of another session", &mut it, Cost::step);
        let t = Instant::now();
        it.bye();
        let kept = it.takes();
        println!("  connection gone: {:?}, keeps {kept} bytes", t.elapsed());
    }
    for talk in [40, 400, 4_000] {
        let mut it = Cost::new(100, talk, 1_000);
        let first = it.turn();
        println!("== talk of {talk} items: first view {} bytes, rows {}", first.len(), it.desk.rows(cost::session(0)));
        runs("  one fragment of 20 letters", &mut it, |it| it.grow("twenty letters more "));
    }
    for answer in [1_000, 10_000, 50_000, 200_000] {
        let mut it = Cost::new(100, 40, answer);
        it.turn();
        println!("== answer of {answer} bytes");
        runs("  one fragment of 20 letters", &mut it, |it| it.grow("twenty letters more "));
    }
}
