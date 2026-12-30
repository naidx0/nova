//! How an agent sends its words, in numbers and never in words, and only for whoever asks for that.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;

#[tokio::test]
async fn how_an_agent_sends_is_written_down_only_where_somebody_asks_and_without_a_word_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    let script = "say Eleven more\nsleep 60\nmore  letters\nthink Hm.";
    let to = folder.path().join("pieces");
    w.say(thing, script).await;
    w.until("the first answer", |w| w.thing(thing).mark == Mark::Fresh).await;
    assert!(!to.exists(), "nobody asked");
    std::fs::create_dir(&to).unwrap();
    w.say(thing, script).await;
    let read = || std::fs::read_to_string(to.join("pretend.txt")).unwrap_or_default();
    w.until("the second answer", |_| read().contains("end")).await;
    let all = read();
    let lines: Vec<Vec<&str>> = all.lines().map(|it| it.split(' ').collect()).collect();
    let [first, more, thought, end] = &lines[..] else { panic!("{all}") };
    assert_eq!((first[..].to_vec(), more[..2].to_vec()), (vec!["words", "11", "0"], vec!["words", "8"]), "{all}");
    assert!(more[2].parse::<u64>().unwrap() >= 50, "{all}");
    assert_eq!((thought[..2].to_vec(), end[..2].to_vec()), (vec!["thought", "3"], vec!["end", "0"]), "{all}");
    assert!(!all.contains("Eleven") && !all.contains("letters"), "{all}");
}
