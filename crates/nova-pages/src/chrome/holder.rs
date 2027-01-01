use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use super::*;
use crate::{Uuid, Want};

const LIMIT: Duration = Duration::from_secs(10);
const BY: Uuid = Uuid::nil();

struct Browser {
    tab: Tab,
    over: Receiver<u64>,
    navigating: Receiver<()>,
}

fn browser(
    held: impl Fn(Tab, Holder) + Send + Sync + 'static,
    step: impl Fn(u64, bool) + Send + Sync + 'static,
) -> Browser {
    let (finished, over) = channel();
    let (going, navigating) = channel();
    let tab = Tab(Arc::new_cyclic(|weak: &Weak<Inner>| {
        let (worker, extension, listener) = (weak.clone(), weak.clone(), weak.clone());
        let mut jobs = Jobs::new(move || {
            let inner = worker.upgrade().expect("live page");
            while let Some(job) = inner.shared.jobs().next() {
                if let Job::Over { run, .. } = job {
                    inner.work(job);
                    finished.send(run).expect("worker receiver");
                } else {
                    inner.work(job);
                }
            }
        });
        jobs.on_step = Box::new(step);
        Inner {
            shared: Arc::new(Shared::new(PageId(0), Arc::new(jobs))),
            state: Mutex::default(),
            hear: Box::new(move |news| {
                if let News::Held(holder) = news {
                    held(Tab(listener.upgrade().expect("live page")), holder);
                }
            }),
            out: Box::new(move |word| {
                let tab = Tab(extension.upgrade().expect("live page"));
                let method = word["method"].as_str().expect("browser method");
                if method == "Page.navigate" {
                    going.send(()).expect("navigation receiver");
                } else if word["params"]["expression"] == "history.back()" {
                    tab.0.shared.note(|b| b.begun += 1);
                } else {
                    let result = crate::program::capture::reply_to(&tab.0.shared, method, &word["params"]);
                    tab.heard(&json!({"id": word["id"], "result": result}));
                }
            }),
        }
    }));
    tab.0.shared.note(|b| {
        b.open = true;
        b.title = "Inventory".into();
        b.address = "https://example.test/".into();
        b.whose = Some("Stockroom".into());
    });
    Browser { tab, over, navigating }
}

fn ask(tab: &Tab, by: Uuid, want: Want) -> (u64, Receiver<Answer>) {
    let (done, answer) = channel();
    let run = tab.ask_run(Ask { by, want, limit: LIMIT, alone: None }, move |a| done.send(a).expect("answer receiver"));
    (run.expect("admitted"), answer)
}

fn program(source: &str) -> Want {
    Want::Run { program: source.into(), folder: None }
}

fn receive<T>(rx: &Receiver<T>) -> T {
    rx.recv_timeout(LIMIT).expect("page event")
}

fn view(tab: &Tab) -> String {
    let (_, result) = ask(tab, BY, program("back()"));
    let answer = receive(&result);
    assert_eq!(answer.end, End::Done, "{}", answer.text);
    answer.now.expect("view after back")
}

fn cut_before_startup(late: bool) {
    let (send, first) = channel();
    let page = browser(
        move |tab, holder| {
            if holder == Holder::Agent(BY) {
                // Held runs inside admission, before A's worker can start.
                let cleared = tab.0.shared.board().known.is_none();
                tab.cut();
                send.send((cleared, late.then(|| view(&tab)))).expect("admission receiver");
            }
        },
        |_, _| {},
    );
    let tab = &page.tab;
    let look = Want::Look { all: false, picture: false };
    let (old, result) = ask(tab, Uuid::from_u128(1), look.clone());
    assert_eq!(receive(&page.over), old);
    let previous = receive(&result);
    assert_eq!(previous.end, End::Done);
    assert!(previous.text.contains("Stockroom"));
    let full = tab.0.shared.board().known.clone().expect("previous holder looked").1;
    assert_eq!(full.trim(), previous.text);
    tab.give_back();

    let (a, cut) = ask(tab, BY, look);
    assert_eq!(receive(&cut).end, End::Cut);
    let (cleared, early_view) = receive(&first);
    // Either drain A while idle, or let A start only after B has established its view.
    if late {
        let mut workers = [receive(&page.over), receive(&page.over)];
        workers.sort_unstable();
        assert_eq!(workers, [a, a + 1]);
    } else {
        assert_eq!(receive(&page.over), a);
    }
    let initial = early_view.unwrap_or_else(|| view(tab));
    if !late {
        assert_eq!(receive(&page.over), a + 1);
    }
    let next = view(tab);
    assert_eq!(receive(&page.over), a + 2);
    assert_eq!(next, format!("{}\nNothing in sight changed.", full.lines().next().expect("title")));
    assert_eq!(initial, full, "first action after the cut, late={late}");
    assert!(cleared, "the old view was still visible in Held");
}

#[test]
fn a_cut_before_startup_still_gives_the_new_holder_a_full_view() {
    cut_before_startup(false);
}

#[test]
fn a_worker_starting_after_the_next_view_cannot_erase_it() {
    cut_before_startup(true);
}

// Pause A on entry to a helper or just after its success, before step history is updated.
fn replacement(stale: Option<(&'static str, bool)>, take: bool) -> Answer {
    let (paused, waiting) = channel();
    let page = browser(
        |_, _| {},
        move |run, after| {
            if run == 1 && stale.is_some_and(|(_, at_end)| after == at_end) {
                let (resume, ready) = channel();
                paused.send(resume).expect("pause receiver");
                receive(&ready);
            }
        },
    );
    let tab = &page.tab;
    let stopped = stale.map(|(source, _)| {
        let (a, answer) = ask(tab, BY, program(source));
        let resume = receive(&waiting);
        tab.cut_run(a);
        assert_eq!(receive(&answer).end, End::Cut);
        (a, resume)
    });
    let (b, answer) = ask(tab, BY, program("say('from B'); goto('https://example.test/b')"));
    receive(&page.navigating);
    if let Some((a, resume)) = stopped {
        resume.send(()).expect("resume A");
        assert_eq!(receive(&page.over), a);
    }
    if take {
        tab.take();
    } else {
        tab.0.shared.note(|board| board.begun += 1);
    }
    assert_eq!(receive(&page.over), b);
    receive(&answer)
}

fn interrupted(answer: Answer) {
    assert_eq!(answer.end, End::Taken);
    assert_eq!(answer.text.lines().next(), Some("from B"));
    let pending = "In the middle of goto(\"https://example.test/b\"): look whether it was done.";
    assert!(answer.text.ends_with(pending), "{}", answer.text);
    assert!(!answer.text.contains("Done before that:"));
}

#[test]
fn live_say_and_interrupted_step_reach_their_own_answer() {
    let answer = replacement(None, false);
    assert_eq!(answer.end, End::Done);
    assert_eq!(answer.text, "from B");
    interrupted(replacement(None, true));
}

#[test]
fn a_late_say_cannot_write_into_the_next_answer() {
    let answer = replacement(Some(("say('from A')", false)), false);
    assert_eq!(answer.end, End::Done);
    assert_eq!(answer.text, "from B");
}

#[test]
fn a_late_step_cannot_replace_the_next_pending_action() {
    interrupted(replacement(Some(("back()", false)), true));
}

#[test]
fn a_late_completion_cannot_finish_the_next_pending_action() {
    interrupted(replacement(Some(("back()", true)), true));
}
