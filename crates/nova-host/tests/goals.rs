//! `/goal`: the real engine, real git and a real shell, with an agent that says "done" whenever it likes.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use std::{fs, path::PathBuf, process::Command, time::Duration};

struct Shed {
    host: Engine,
    w: Window,
    it: ThingId,
    room: tempfile::TempDir,
}

/// Says what lies in these files, the last one last.
fn prints(files: &str) -> String {
    format!("{} {files}", if cfg!(windows) { "type" } else { "cat" })
}

/// The same after so many seconds.
fn slowly(seconds: u32, then: &str) -> String {
    if cfg!(windows) {
        format!("ping -n {} 127.0.0.1 >nul & {then}", seconds + 1)
    } else {
        format!("sleep {seconds}; {then}")
    }
}

/// Which command decides, and what the agent does in each turn after that.
fn goal(command: &str, more: &str, turns: &[&str]) -> String {
    let tool = format!("tool goal {{\"command\": {command:?}, \"files\": [\"limits.txt\"]{more}}}");
    [&[&*tool], turns].concat().join("\n---\n")
}

/// A number that has to be 300 at most. `limits.txt` belongs to the check, `speed.txt` is what the work is about.
fn speed(turns: &[&str]) -> String {
    goal(&prints("limits.txt speed.txt"), ", \"at_most\": 300", turns)
}

impl Shed {
    /// A project in which the person has something that is in no commit, and an agent that will do this.
    async fn open(script: &str) -> Self {
        Self::with_room(script, None).await
    }

    async fn with_room(script: &str, room_for: Option<usize>) -> Self {
        let room = tempfile::tempdir().unwrap();
        fs::create_dir(room.path().join("nova")).unwrap();
        Self::by(room, script, Engine::start).await
    }

    async fn by(room: tempfile::TempDir, script: &str, starts: fn(&std::path::Path) -> Engine) -> Self {
        let (home, at) = (room.path().join("nova"), room.path().join("shed"));
<<<<<<< the-base
        let host = starts(&home);
||||||| a4e109f157
        fs::create_dir(&home).unwrap();
        let host = Engine::start(&home);
=======
        fs::create_dir(&home).unwrap();
        let host = if let Some(count) = room_for {
            let mut cmd = Command::new(program(&home).get_program());
            cmd.env("NOVA_ROOM", count.to_string()).env("SHELL", "/bin/sh");
            Engine::launch(cmd, &home, &["--pretend"])
        } else {
            Engine::start(&home)
        };
>>>>>>> as-it-was
        let w = Window::open(&home);
        let mut shed = Self { host, w, it: ThingId::new(), room };
        fs::create_dir(&at).unwrap();
        for (name, text) in
            [("speed.txt", "480\n"), ("limits.txt", "fast\n"), ("work.md", "open\n"), ("old.md", "old\n")]
        {
            fs::write(at.join(name), text).unwrap();
        }
        for args in [
            "init -q -b main",
            "config user.name Kim",
            "config user.email kim@example.com",
            "add -A",
            "commit -qm First",
        ] {
            assert!(Command::new("git").args(args.split(' ')).current_dir(&at).status().unwrap().success());
        }
        fs::write(at.join("half.md"), "a thought\n").unwrap();
        fs::write(at.join("old.md"), "not in a commit\n").unwrap();
        shed.plays(script);
        let (workspace, folder) = (WorkspaceId::new(), Some(at.display().to_string()));
        shed.w.ok(Act::MakeWorkspace { id: workspace, name: "Shed".into(), folder }).await;
        let kind = Kind::Thread { pick: Some(pick("fine")) };
        shed.w.ok(Act::Make { id: shed.it, workspace, kind, name: None }).await;
        shed.w.look_at(shed.it).await;
        shed
    }

    fn plays(&self, script: &str) {
        fs::write(self.room.path().join("nova/goal"), script).unwrap();
    }

    fn mine(&self, name: &str) -> PathBuf {
        self.room.path().join("shed").join(name)
    }

    fn copy(&self, name: &str) -> PathBuf {
        self.room.path().join("nova/copies").join(self.it.to_string()).join(name)
    }

    /// Everything that lies in the project of the person.
    fn all_mine(&self) -> Vec<(String, String)> {
        let files = fs::read_dir(self.mine("")).unwrap().flatten().filter(|it| it.path().is_file());
        let mut all: Vec<_> = files
            .map(|it| (it.file_name().to_string_lossy().into_owned(), fs::read_to_string(it.path()).unwrap()))
            .collect();
        all.sort();
        all
    }

    fn goal(&self) -> &Goal {
        self.w.thing(self.it).goal.as_ref().unwrap()
    }

    async fn until(&mut self, what: &str, is: impl Fn(&Goal) -> bool) {
        let it = self.it;
        self.w.until(what, |w| w.things.get(&it).and_then(|it| it.goal.as_ref()).is_some_and(&is)).await;
    }

    /// The question that is open now.
    async fn asked(&mut self) -> Ask {
        let it = self.it;
        // The question comes before the row that says so.
        let asks =
            |w: &Window, ask: &Ask| w.things[&it].goal.as_ref().is_some_and(|goal| goal.is == Stage::Asks(ask.id));
        let open = |w: &Window| w.asks(it).into_iter().find(|ask| ask.state == AskState::Open && asks(w, ask)).cloned();
        self.w.until("a question", |w| open(w).is_some()).await;
        open(&self.w).unwrap()
    }

    /// The person presses the answer that is called so.
    async fn presses(&mut self, answer: &str) {
        let ask = self.asked().await;
        let AskKind::Choice { options, .. } = &ask.kind else { panic!("{ask:?}") };
        let at = options.iter().position(|it| it.label == answer).unwrap_or_else(|| panic!("no {answer}: {ask:?}"));
        self.w.ok(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![at as u32]) }).await;
    }

    async fn begins(&mut self, words: &str) {
        self.w.say(self.it, &format!("/goal {words}")).await;
        self.presses("Begin").await;
    }

    /// Begins with at most so many turns and so much of the plan.
    async fn begins_with(&mut self, turns: u32, share: u32) {
        self.w.say(self.it, "/goal start under 300 ms").await;
        let (ask, command) = (self.asked().await.id, self.goal().command.clone());
        self.w.ok(Act::Goal { ask, command, turns, share }).await;
    }

    /// What Nova said into the talk to send it on.
    fn sent_on(&self) -> Vec<String> {
        let by_nova = |i: &Item| match &i.body {
            Body::Said(said) if matches!(said.by, Who::Agent(_)) => Some(said.text.clone()),
            _ => None,
        };
        self.w.all(self.it).filter_map(by_nova).collect()
    }

    /// Each run of the command: what came of it.
    fn checks(&self) -> Vec<Call> {
        let of =
            |i: &Item| if let Item { run: None, body: Body::Call(call), .. } = i { Some(call.clone()) } else { None };
        self.w.all(self.it).filter_map(of).collect()
    }

    /// How often its agent heard that this turn begins.
    fn heard(&self, turn: u32) -> usize {
        let turn = format!("This is turn {turn} of ");
        told(&self.room.path().join("nova"))
            .iter()
            .filter(|line| line.starts_with("say ") && line.contains(&turn))
            .count()
    }

    async fn kill(&mut self) {
        let starts = self.w.starts.len();
        self.host.kill_and_start();
        self.w.until("the engine again", |w| w.starts.len() > starts).await;
    }
}

fn read(at: PathBuf) -> String {
    fs::read_to_string(&at).unwrap_or_else(|e| panic!("{}: {e}", at.display()))
}

/// The person typed `/goal`. What stands behind it is a wish, also when it looks like a command of the program.
#[tokio::test]
async fn a_goal_is_never_a_command_of_the_program() {
    let mut shed = Shed::open(&speed(&["say done"])).await;
    shed.w.say(shed.it, "/goal /share it").await;
    shed.asked().await;
    let log = told(&shed.room.path().join("nova"));
    assert!(log.iter().any(|it| it.contains("/share it")), "{log:?}");
    assert!(!log.iter().any(|it| it.starts_with("say /share")), "{log:?}");
}

#[tokio::test]
async fn an_agent_that_says_done_while_the_command_is_red_is_sent_on() {
    let finds = if cfg!(windows) { "findstr finished work.md" } else { "grep finished work.md" };
    let mut shed = Shed::open(&goal(finds, "", &["say Done, all of it is green.", "edit work.md finished"])).await;
    let before = shed.all_mine();
    shed.w.say(shed.it, "/goal the work is finished").await;
    let ask = shed.asked().await;
    assert!(ask.text.contains(finds), "{ask:?}");
    for says in ["at most 20 turns", "limits.txt", "work.md"] {
        assert!(ask.why.contains(says), "{says}: {ask:?}");
    }
    assert!(!ask.why.contains("wrote"), "the check was there before: {ask:?}");
    assert_eq!(
        (shed.checks().len(), shed.goal().is),
        (0, Stage::Asks(ask.id)),
        "nothing runs before the person begins"
    );
    shed.presses("Begin").await;
    shed.until("it is reached", |it| it.is == Stage::Done).await;
    let states: Vec<_> = shed.checks().iter().map(|it| it.state).collect();
    assert_eq!(
        states,
        [CallState::Failed, CallState::Failed, CallState::Done],
        "once before any work, then after each turn"
    );
    assert_eq!((shed.sent_on().len(), shed.goal().turn, shed.w.asks(shed.it).len()), (2, 2, 1), "{:?}", shed.sent_on());
    assert_eq!((shed.w.thing(shed.it).mark, &*shed.w.thing(shed.it).line), (Mark::Fresh, "Reached after 2 turns"));
    assert_eq!(shed.w.notes(shed.it).last(), Some(&"The goal is reached after 2 turns."));
    assert_eq!(
        (read(shed.copy("work.md")), shed.all_mine()),
        ("finished".into(), before),
        "all of it lies in the copy"
    );
    // And that is asked at once.
    let it = shed.it;
    shed.w.until("the Inbox", |w| w.decisions.iter().any(|d| d.about == Some((it, None)) && d.later.is_none())).await;
    shed.w.ok(Act::Copy { thing: it, take: true }).await;
    shed.w.until("it is taken", |w| w.things[&it].copy.as_ref().is_none_or(|it| it.is == Copying::Taken)).await;
    assert_eq!(read(shed.mine("work.md")), "finished");
    // What is said next is for the project again.
    shed.w.say(it, "edit work.md more").await;
    shed.w.until("the project", |w| !w.busy(it) && w.things[&it].copy.is_none() && w.things[&it].goal.is_none()).await;
    assert_eq!(read(shed.mine("work.md")), "more");
}

#[tokio::test]
async fn a_goal_that_is_checked_as_nova_breaks_stops_and_says_so() {
    let mut shed = Shed::open(&speed(&["edit speed.txt 290"])).await;
    fs::write(shed.room.path().join("nova/breaks-goals"), "1").unwrap();
    shed.begins("start under 300 ms").await;
    shed.until("it stopped", |it| it.is == Stage::Stopped).await;
    let it = shed.it;
    shed.w.until("it says so", |w| w.notes(it).contains(&"The goal stopped: Nova broke here.") && !w.busy(it)).await;
}

#[tokio::test]
async fn a_number_before_the_last_line_cannot_finish_a_goal() {
    let mut shed = Shed::open(&speed(&["edit speed.txt 10\\nno result", "edit speed.txt 290"])).await;
    shed.begins("start under 300 ms").await;
    shed.until("it is reached", |it| it.is == Stage::Done).await;
    assert_eq!(shed.goal().numbers, [480.0, 290.0]);
    assert!(shed.sent_on()[1].contains("no number"));
}

#[tokio::test]
async fn whoever_changes_the_check_stops_the_goal_and_nova_asks() {
    let cheats = "edit limits.txt slow\\n\nedit speed.txt 100";
    let mut shed = Shed::open(&speed(&[cheats, "edit speed.txt 310", cheats, "say Nothing more"])).await;
    shed.begins("start under 300 ms").await;
    let ask = shed.asked().await;
    assert!(ask.text.starts_with("The check was changed: limits.txt."), "{ask:?}");
    assert_eq!(
        (shed.checks().len(), shed.goal().numbers.clone()),
        (1, vec![480.0]),
        "nothing was run with the changed check"
    );
    shed.presses("Take that turn back").await;
    shed.until("the next turn", |it| it.numbers.len() > 1).await;
    assert_eq!(shed.goal().numbers, [480.0, 310.0]);
    assert!(shed.sent_on()[1].contains("Your last turn was taken back"), "{:?}", shed.sent_on());
    // The third turn does it again. This time the person finds that right.
    let ask = shed.asked().await;
    assert!(ask.text.starts_with("The check was changed"), "{ask:?}");
    assert_eq!(read(shed.copy("limits.txt")), "slow\n");
    shed.presses("It still counts").await;
    shed.until("it is reached", |it| it.is == Stage::Done).await;
    assert_eq!(shed.goal().numbers, [480.0, 310.0, 100.0]);
}

/// The engine dies while the command runs, while the agent works, and as soon as the next message is there.
#[tokio::test]
async fn after_a_kill_it_goes_on_once() {
    let slow = slowly(1, &prints("speed.txt"));
    let turns = [
        "sleep 500\nedit speed.txt 450",
        "sleep 500\nedit speed.txt 400",
        "sleep 500\nedit speed.txt 350",
        "edit speed.txt 290",
    ];
    let mut shed = Shed::open(&goal(&slow, ", \"at_most\": 300", &turns)).await;
    let it = shed.it;
    shed.begins("start under 300 ms").await;
    shed.w.until("the command runs", |w| w.thing(it).line.starts_with("Checks")).await;
    shed.w.wait(300).await;
    shed.kill().await;
    shed.until("the first turn", |it| it.turn == 1).await;
    assert_eq!((shed.checks().len(), shed.goal().numbers.clone()), (1, vec![480.0]), "what was cut off was no run");
    // The message is there, and so it goes once, however the engine ends.
    shed.kill().await;
    shed.until("the second turn", |it| it.turn == 2).await;
    shed.w.until("the agent hears it", |w| w.things[&it].line != "Starting").await;
    shed.w.wait(200).await;
    shed.kill().await;
    shed.until("it is reached", |it| it.is == Stage::Done).await;
    let (sent, turn) = (shed.sent_on().len(), shed.goal().turn);
    assert_eq!(sent, turn as usize, "one message for each turn: {:?}", shed.sent_on());
    assert_eq!(shed.checks().len(), sent + 1, "and one run after each");
    for turn in 1..=turn {
        assert!(shed.heard(turn) <= 1, "turn {turn} was told {} times", shed.heard(turn));
    }
    assert_eq!(shed.goal().numbers.last(), Some(&290.0));
}

#[tokio::test]
async fn the_limit_stops_it_and_it_says_how_far_it_came() {
    let turns = [
        "used 10080 13 60\nedit speed.txt 450",
        "used 10080 15 60\nedit speed.txt 400",
        "used 10080 17 60\nedit speed.txt 390",
        "used 10080 1 60\nsay No",
    ];
    let mut shed = Shed::open(&speed(&turns)).await;
    // Something of the week was used before. That is not of this goal.
    shed.w.say(shed.it, "used 10080 11 60").await;
    shed.w.ended(shed.it, 1).await;
    shed.w.say(shed.it, "/goal start under 300 ms").await;
    let ask = shed.asked().await;
    assert!(ask.why.contains("at most 20 turns and 10% of your week"), "{ask:?}");
    shed.w.ok(Act::Goal { ask: ask.id, command: shed.goal().command.clone(), turns: 2, share: 50 }).await;
    shed.w.until("the limit", |w| w.asks(shed.it).len() == 2).await;
    let ask = shed.asked().await;
    assert_eq!(ask.text, "Turn 2 of 2 is over and the goal is not reached. It came from 480 to 400. Go on?");
    assert_eq!((shed.goal().turn, shed.sent_on().len(), shed.w.thing(shed.it).mark), (2, 2, Mark::Asks));
    shed.presses("20 more turns").await;
    // Two percent more in each turn, and ten from here on are too much once it begins anew.
    shed.until("many more", |it| it.turn > 4).await;
    assert_eq!(shed.goal().turns, 22);
    assert_eq!(&shed.goal().numbers[..4], &[480.0, 450.0, 400.0, 390.0], "continuing adds no second 400");
    shed.w.ok(Act::Stop { thing: shed.it }).await;

    let mut shed = Shed::open(&speed(&turns)).await;
    shed.w.say(shed.it, "used 10080 11 60").await;
    shed.w.ended(shed.it, 1).await;
    shed.begins_with(20, 5).await;
    let ask = shed.asked().await;
    assert_eq!(ask.text, "6% of your week is used and the goal is not reached. It came from 480 to 390. Go on?");
    shed.presses("Stop here").await;
    shed.until("it stopped", |it| it.is == Stage::Stopped).await;
    shed.w.until("it rests", |w| !w.busy(shed.it)).await;
    assert_eq!((shed.sent_on().len(), read(shed.copy("speed.txt"))), (3, "390".into()), "what got better stays");
}

#[tokio::test]
async fn what_got_worse_goes_back_and_nothing_of_the_person_is_touched() {
    let turns = [
        "edit speed.txt 400\nedit new.md good\nedit old.md better",
        "edit speed.txt 900\nedit new.md bad\nedit worse.md bad\nedit half.md bad\nedit old.md bad",
        "edit speed.txt 290",
    ];
    let mut shed = Shed::open(&speed(&turns)).await;
    let before = shed.all_mine();
    shed.begins("start under 300 ms").await;
    shed.until("it is reached", |it| it.is == Stage::Done).await;
    assert_eq!(shed.goal().numbers, [480.0, 400.0, 290.0], "what went back is in no line");
    assert!(shed.sent_on()[2].starts_with("That made it worse: 900 after 400."), "{:?}", shed.sent_on());
    assert_eq!(
        (read(shed.copy("new.md")), read(shed.copy("old.md")), read(shed.copy("half.md"))),
        ("good".into(), "better".into(), "a thought\n".into())
    );
    assert!(!shed.copy("worse.md").exists());
    assert_eq!(shed.all_mine(), before);
}

/// It has not run to its end, so it did nothing after that, and what the person says comes first.
#[tokio::test]
async fn stop_ends_the_command_and_words_go_before_it() {
    let slow = slowly(3, "echo late > late.txt");
    let mut shed = Shed::open(&goal(&slow, "", &["say One"])).await;
    let it = shed.it;
    shed.begins("the file is there").await;
    shed.w.until("the command runs", |w| w.thing(it).line.starts_with("Checks")).await;
    shed.w.wait(400).await;
    shed.w.say(it, "say Hello").await;
    shed.w.until("its answer", |w| w.words(it).contains(&"Hello")).await;
    assert_eq!(shed.checks().len(), 0, "the command gave way");
    shed.w.until("it runs again", |w| w.ends(it).len() == 2 && w.thing(it).line.starts_with("Checks")).await;
    shed.w.wait(400).await;
    shed.w.ok(Act::Stop { thing: it }).await;
    shed.w.until("it rests", |w| !w.busy(it)).await;
    assert_eq!((shed.goal().is, &*shed.w.thing(it).line), (Stage::Stopped, STOPPED));
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert!(!shed.copy("late.txt").exists(), "it ended with all that it had started");
    assert_eq!((shed.checks().len(), shed.sent_on().len()), (0, 0));
}

#[tokio::test]
async fn only_a_person_gives_one_and_it_is_refused_where_there_can_be_no_copy() {
    let proposal = speed(&["say No"]).replace("\n---", "\nsleep 500\n---");
    let mut shed = Shed::open(&proposal).await;
    let it = shed.it;
    let refused = async |shed: &mut Shed, text: &str| match shed.w.act(say(it, text).1).await {
        Outcome::No(no) => no.words,
        Outcome::Ok => panic!("{text}"),
    };
    assert!(refused(&mut shed, "/goal ").await.starts_with("Write behind /goal"));
    shed.w.say(it, "tool goal {\"command\": \"exit 0\", \"files\": []}").await;
    shed.w.ended(it, 1).await;
    assert!(
        shed.w.words(it)[0].starts_with("No: Nova refused this: Only the person gives a goal"),
        "{:?}",
        shed.w.words(it)
    );
    // Own words are for the agent, which looks again.
    shed.w.say(it, "/goal start under 300 ms").await;
    let first = shed.asked().await;
    assert!(refused(&mut shed, "/goal another one").await.contains("at work"));
    shed.w.ok(Act::Answer { ask: first.id, answer: Answer::Words("Only with a warm start".into()) }).await;
    shed.w.until("it asks again", |w| w.asks(it).len() == 2).await;
    shed.presses("Not now").await;
    shed.w.until("it rests", |w| !w.busy(it)).await;
    for _ in 0..200 {
        if !shed.copy("").exists() {
            break;
        }
        shed.w.wait(25).await;
    }
    assert!(!shed.copy("").exists(), "and its copy is gone");
    fs::remove_dir_all(shed.mine(".git")).unwrap();
    let no = refused(&mut shed, "/goal start under 300 ms").await;
    assert_eq!(no, "There is no copy of this project: that needs git and a first commit.");
}

/// The check that is there for the first time is said to be the agent's own, and one that git does not see does not count.
#[tokio::test]
async fn a_check_that_the_agent_wrote_is_said_to_be_its_own() {
    let hidden = "edit .gitignore hidden/\nedit hidden/check.txt 1\ntool goal {\"command\": \"exit 0\", \"files\": [\"hidden/check.txt\"]}";
    let own = format!(
        "{hidden}\nedit tests/check.txt 1\ntool goal {{\"command\": {:?}, \"files\": [\"tests\"], \"at_least\": 5}}",
        prints("speed.txt")
    );
    let mut shed = Shed::open(&own).await;
    shed.w.say(shed.it, "/goal it checks itself").await;
    let ask = shed.asked().await;
    let words = shed.w.words(shed.it).join("\n");
    assert!(words.contains("No: Git sees no hidden/check.txt here"), "{words}");
    for says in [
        "The agent wrote tests/check.txt for this, so look closer.",
        "Nobody may change tests.",
        " speed.txt may change.",
    ] {
        assert!(ask.why.contains(says), "{says}: {ask:?}");
    }
    shed.presses("Begin").await;
    shed.until("it is so already", |it| it.is == Stage::Done).await;
    assert_eq!(shed.w.notes(shed.it).last(), Some(&"The goal is reached before any work."));
}

#[tokio::test]
async fn an_agent_that_fails_stops_it_and_go_on_goes_on_with_it() {
    let mut shed = Shed::open(&speed(&["fail It broke", "edit speed.txt 200"])).await;
    let it = shed.it;
    shed.begins("start under 300 ms").await;
    shed.until("it stopped", |it| it.is == Stage::Stopped).await;
    shed.w.until("a card", |w| w.decisions.iter().any(|d| d.choices.iter().any(|c| c.label.contains("on")))).await;
    assert_eq!(shed.w.thing(it).mark, Mark::Stopped);
    let card = shed.w.decisions.iter().find(|d| d.choices.iter().any(|c| c.label.contains("on"))).unwrap();
    let press = card.press(card.choices.iter().position(|c| c.label.contains("on")).unwrap() as u32).unwrap();
    shed.w.ok(press).await;
    shed.until("it is reached", |it| it.is == Stage::Done).await;
}

#[tokio::test]
async fn a_command_that_changes_its_own_check_cannot_win() {
    let mut shed = Shed::open(&goal("echo changed > limits.txt", "", &[])).await;
    shed.w.say(shed.it, "/goal the tests are green").await;
    let first = shed.asked().await.id;
    shed.presses("Begin").await;
    shed.until("the check ended", |g| g.over() || matches!(g.is, Stage::Asks(id) if id != first)).await;
    assert_ne!(shed.goal().is, Stage::Done);
    assert!(shed.asked().await.text.contains("The check was changed: limits.txt"));
    assert!(shed.sent_on().is_empty());
}

#[tokio::test]
async fn zero_and_negative_count_but_a_unit_is_not_a_number() {
    let turns = ["edit speed.txt 0 ms", "edit speed.txt 0", "edit speed.txt -1"];
    let mut shed = Shed::open(&goal(&prints("speed.txt"), ", \"at_most\": -1", &turns)).await;
    shed.begins("below zero").await;
    shed.until("below zero", |g| g.is == Stage::Done).await;
    assert_eq!(shed.goal().numbers, [480., 0., -1.]);
    assert!(shed.sent_on()[1].contains("no number"));
}

#[tokio::test]
async fn the_last_number_after_a_megabyte_counts() {
    let mut shed = Shed::open(&goal(&prints("noise.txt"), ", \"at_most\": 0", &[])).await;
    fs::write(shed.mine("noise.txt"), format!("{}\n0\n", "x".repeat(1 << 20))).unwrap();
    shed.begins("zero").await;
    shed.until("zero", |g| g.is == Stage::Done).await;
    let checks = shed.checks();
    assert_eq!(shed.goal().numbers, [0.]);
    assert!(checks[0].out.len() <= 4096 && checks[0].out.trim_end().ends_with("\n0"));
}

#[tokio::test]
async fn one_initial_commit_is_enough() {
    let mut shed = Shed::open(&speed(&["edit speed.txt 290"])).await;
    fs::remove_file(shed.mine("half.md")).unwrap();
    fs::write(shed.mine("old.md"), "old\n").unwrap();
    shed.begins("under 300").await;
    shed.until("reached", |g| g.is == Stage::Done).await;
    assert_eq!(read(shed.mine("speed.txt")), "480\n");
    assert_eq!(read(shed.copy("speed.txt")), "290");
}

#[tokio::test]
async fn two_sessions_in_one_project_measure_one_at_a_time() {
    // Not beside the copies: that folder is Nova's own, and it clears away what it does not know there.
    let room = tempfile::tempdir().unwrap();
    let busy = room.path().join("busy").display().to_string();
    let line = if cfg!(windows) {
        format!("mkdir {busy} || exit /b 1 & ping -n 3 127.0.0.1 >nul & rmdir {busy}")
    } else {
        format!("mkdir {busy} || exit 1; sleep 2; rmdir {busy}")
    };
    let mut shed = Shed::open(&goal(&line, "", &["hold"])).await;
    let (first, second) = (shed.it, ThingId::new());
    let workspace = shed.w.thing(first).workspace;
    let kind = Kind::Thread { pick: Some(pick("fine")) };
    shed.w.ok(Act::Make { id: second, workspace, kind, name: None }).await;
    shed.w.look_at(second).await;
    for it in [first, second] {
        shed.it = it;
        shed.begins("measure alone").await;
    }
    for it in [first, second] {
        shed.it = it;
        shed.until("measured", |g| g.over() || g.turn > 0).await;
        assert_eq!(shed.goal().is, Stage::Done, "{:?}", shed.checks());
        assert_eq!(shed.checks().len(), 1);
    }
}

/// Never ends, and says in a file that it is still there.
fn ticks() -> &'static str {
    if cfg!(windows) {
        "for /l %i in (1,0,2) do @(echo here>>ticks & ping -n 2 127.0.0.1 >nul)"
    } else {
        "while :; do echo here >> ticks; sleep 0.2; done"
    }
}

/// A long check is no fault: it runs until it is done or until a press. After a while the next goal is decided beside it.
#[tokio::test]
async fn a_long_check_goes_on_and_another_goal_is_decided_beside_it() {
    let room = tempfile::tempdir().unwrap();
    fs::create_dir(room.path().join("nova")).unwrap();
    let mut shed = Shed::by(room, &goal(ticks(), "", &[]), Engine::quick).await;
    let (long, short) = (shed.it, ThingId::new());
    let before = nova_store::now();
    shed.begins("the long one").await;
    shed.until("since when it runs", |g| g.since.is_some()).await;
    let since = shed.goal().since.unwrap();
    assert!((before..=nova_store::now()).contains(&since), "{since} is not since {before}");

    let workspace = shed.w.thing(long).workspace;
    let kind = Kind::Thread { pick: Some(pick("fine")) };
    shed.w.ok(Act::Make { id: short, workspace, kind, name: None }).await;
    shed.w.look_at(short).await;
    shed.plays(&goal("exit 0", "", &[]));
    shed.it = short;
    shed.begins("the short one").await;
    shed.until("it is decided", |g| g.over()).await;
    assert_eq!((shed.goal().is, shed.goal().since), (Stage::Done, None));

    shed.it = long;
    assert_eq!((shed.goal().is, shed.goal().since), (Stage::Works, Some(since)), "it goes on");
    assert!(shed.checks().is_empty());
    shed.w.ok(Act::Stop { thing: long }).await;
    shed.until("it is stopped", |g| g.is == Stage::Stopped && g.since.is_none()).await;
    shed.w.wait(500).await;
    let ticks = || read(shed.copy("ticks")).lines().count();
    let was = ticks();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(was > 0 && ticks() == was, "it still runs");
}

/// What the person says goes before it, and then it runs from the start: the time does, too.
#[tokio::test]
async fn a_check_that_gave_way_runs_since_it_began_again() {
    let mut shed = Shed::open(&goal(ticks(), "", &[])).await;
    let it = shed.it;
    shed.begins("the long one").await;
    shed.until("since when it runs", |g| g.since.is_some()).await;
    let since = shed.goal().since;
    shed.w.say(it, "sleep 1500\nsay Hello").await;
    shed.until("it runs no more", |g| g.since.is_none()).await;
    shed.until("it runs again", |g| g.since.is_some()).await;
    assert!(shed.goal().since > since, "{:?}", shed.goal());
}

/// One that hangs ends after a day, and the agent hears why.
#[tokio::test]
async fn a_check_that_hangs_ends_after_a_day() {
    let room = tempfile::tempdir().unwrap();
    fs::create_dir(room.path().join("nova")).unwrap();
    fs::write(room.path().join("nova/hasty"), "").unwrap();
    let mut shed = Shed::by(room, &goal(ticks(), "", &["hold"]), Engine::quick).await;
    shed.begins("the long one").await;
    shed.until("the next turn", |g| g.turn == 1).await;
    let all = shed.checks();
    assert_eq!((all.len(), &*all[0].out), (1, "It ran for 24 hours, so Nova ended it."), "{all:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn a_check_that_never_exits_gives_way_to_the_person_and_stop() {
    let mut shed = Shed::open(&goal("echo here >> runs; while :; do sleep 1; done", "", &[])).await;
    let it = shed.it;
    let runs = shed.copy("runs");
    shed.begins("wait").await;
    shed.w.until("inside the check", |_| runs.exists()).await;
    shed.w.say(it, "say Hello").await;
    shed.w.until("a reply", |w| w.words(it).contains(&"Hello")).await;
    shed.w.until("another check", |_| read(runs.clone()).lines().count() == 2).await;
    shed.w.ok(Act::Stop { thing: it }).await;
    shed.until("stopped", |g| g.is == Stage::Stopped).await;
    assert!(shed.checks().is_empty() && shed.sent_on().is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn killed_after_the_final_number_before_reached() {
    let line = "echo 0; if mkdir once 2>/dev/null; then i=0; while test ! -e resume && test $i -lt 100; do sleep 0.05; i=$((i+1)); done; touch finished; fi";
    let mut shed = Shed::open(&goal(line, ", \"at_most\": 0", &[])).await;
    shed.begins("zero").await;
    let once = shed.copy("once");
    shed.w.until("the number was printed", |_| once.exists()).await;
    assert!(Command::new("kill").args(["-STOP", &shed.host.pid().to_string()]).status().unwrap().success());
    fs::write(shed.copy("resume"), "").unwrap();
    let end = shed.copy("finished");
    shed.w.until("the check ended", |_| end.exists()).await;
    shed.kill().await;
    shed.until("reached", |g| g.is == Stage::Done).await;
    assert_eq!(shed.goal().numbers, [0.]);
    assert_eq!(shed.checks().len(), 1);
    assert!(shed.sent_on().is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn a_dead_engine_leaves_no_check_writing_into_the_copy() {
    let line = "if mkdir first 2>/dev/null; then sleep 2; touch leaked; fi";
    let mut shed = Shed::open(&goal(line, "", &[])).await;
    shed.begins("finish").await;
    let first = shed.copy("first");
    shed.w.until("the first check started", |_| first.exists()).await;
    shed.kill().await;
    shed.until("the restart checked again", |g| g.is == Stage::Done).await;
    shed.w.wait(2300).await;
    assert!(!shed.copy("leaked").exists(), "the first check survived its engine");
    assert_eq!(shed.checks().len(), 1);
}

#[tokio::test]
async fn matrix_both_ends_die_between_goal_rounds() {
    let slow = slowly(1, &prints("speed.txt"));
    let mut shed = Shed::open(&goal(&slow, ", \"at_most\": 300", &["edit speed.txt 410", "edit speed.txt 290"])).await;
    let it = shed.it;
    shed.begins("start under 300 ms").await;
    // The line can still be that of the check before. The edit in the file is not.
    let speed = shed.copy("speed.txt");
    shed.w
        .until("checking the first edit", |w| {
            fs::read_to_string(&speed).is_ok_and(|it| it.trim() == "410")
                && w.thing(it).line.starts_with("Checks")
                && w.thing(it).goal.as_ref().is_some_and(|g| g.turn == 1)
        })
        .await;
    drop(shed.w);
    shed.host.kill_and_start();
    shed.w = Window::open(&shed.room.path().join("nova"));
    shed.w.look_at(it).await;
    shed.until("the second edit reaches the goal", |g| g.is == Stage::Done).await;
    assert_eq!(shed.goal().numbers, [480.0, 410.0, 290.0]);
    assert_eq!((shed.heard(1), shed.heard(2), shed.sent_on().len()), (1, 1, 2));
}

/// "Begin" starts a command and all the turns behind it. No rule of the person presses that, and nothing that Nova knows.
#[tokio::test]
async fn no_rule_begins_a_goal() {
    let mut shed = Shed::open(&speed(&["say No"])).await;
    let text = "\"right check\" means \"Begin\"";
    shed.w.ok(Act::Control(DoControl::Rule { id: RuleId::new(), text: text.into() })).await;
    shed.w.say(shed.it, "/goal start under 300 ms").await;
    let ask = shed.asked().await;
    shed.w.wait(1_500).await;
    let now = shed.asked().await;
    assert_eq!((now.id, now.would, shed.checks().len()), (ask.id, None, 0), "it waits for the person");
}
<<<<<<< the-base

/// Between two turns Nova runs the command, and the next turn needs the account again.
#[tokio::test]
async fn a_goal_between_two_turns_keeps_the_only_account() {
    let slow = slowly(3, &prints("limits.txt speed.txt"));
    let mut shed = Shed::open(&goal(&slow, ", \"at_most\": 300", &["say One"])).await;
    let it = shed.it;
    shed.begins("start under 300 ms").await;
    shed.w.until("the command runs", |w| w.thing(it).line.starts_with("Checks")).await;
    let out = Act::Account(DoAccount::SignsOut { agent: "pretend".into() });
    assert_eq!(shed.w.no(out).await, NoCode::Late);
}
||||||| a4e109f157
=======

fn swarm_order(thing: ThingId, seats: usize, attempts: u32) -> Act {
    serde_json::from_value(serde_json::json!({"swarm":{"thing":thing,"goal":{
        "words":"Make startup faster", "picks":vec![pick("fine");seats],
        "command":prints("speed.txt"), "files":["limits.txt"], "lower":true,
        "attempts":attempts, "until":nova_store::now()+60_000, "share":5
    }}}))
    .unwrap()
}

#[tokio::test]
async fn swarm_board_keeps_the_best_in_its_own_copy() {
    let mut s = Shed::open(
        r#"tool board {"part":"loading","how":"defer"}
tool board {"claim":"later"}
edit speed.txt 221
tool board {"attempt":true}
tool board {"finding":"221 ms"}
edit speed.txt 300
tool board {"attempt":true}
edit speed.txt 99"#,
    )
    .await;
    let (it, before) = (s.it, s.all_mine());
    s.w.ok(swarm_order(it, 1, 4)).await;
    s.w.until("a winning copy", |w| !w.busy(it) && w.thing(it).copy.as_ref().is_some_and(|c| c.waits())).await;
    assert_eq!(s.all_mine(), before);
    assert_eq!(read(s.copy("speed.txt")), "221");
    let row = serde_json::to_value(s.w.thing(it)).unwrap();
    assert_eq!(row["swarm"]["best"]["score"], 221.0);
    assert_eq!(row["swarm"]["tried"], 2);
    s.kill().await;
    s.w.ok(Act::Copy { thing: it, take: true }).await;
    s.w.until("taken", |w| w.thing(it).copy.as_ref().is_some_and(|c| c.is == Copying::Taken)).await;
    assert_eq!(read(s.mine("speed.txt")), "221");
}

#[tokio::test]
async fn swarm_board_refuses_a_forged_score_and_voids_a_changed_check() {
    let mut s = Shed::open(
        r#"tool board {"attempt":true,"score":-99}
edit limits.txt wrong
edit speed.txt 1
tool board {"attempt":true}"#,
    )
    .await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 4)).await;
    s.w.until("the member ended", |w| !w.busy(it)).await;
    let row = serde_json::to_value(s.w.thing(it)).unwrap();
    assert_eq!(row["swarm"]["tried"], 1);
    assert_eq!(row["swarm"]["best"]["score"], 480.0);
    assert!(s.checks().iter().any(|c| c.state == CallState::Failed && c.result.contains("check")));
}

#[tokio::test]
async fn swarm_board_stop_cuts_a_check_and_every_member() {
    let mut s = Shed::open("edit slow yes\ntool board {\"attempt\":true}\nhold").await;
    let it = s.it;
    let mut order = serde_json::to_value(swarm_order(it, 2, 5)).unwrap();
    let slow = if cfg!(windows) {
        "if exist slow (echo running > ran & powershell.exe -NoProfile -NonInteractive -Command Start-Sleep -Seconds 60) else (type speed.txt)"
    } else {
        "if test -f slow; then echo running > ran; sleep 60; else cat speed.txt; fi"
    };
    order["swarm"]["goal"]["command"] = slow.into();
    s.w.ok(serde_json::from_value(order).unwrap()).await;
    let seats = |w: &Window| w.things.values().filter(|t| t.from == Some(it)).map(|t| t.id).collect::<Vec<_>>();
    let ran = |w: &Window| {
        seats(w)
            .iter()
            .filter(|id| w.thing(**id).copy.as_ref().is_some_and(|c| PathBuf::from(&c.folder).join("ran").exists()))
            .count()
    };
    s.w.until("one running check", |w| ran(w) == 1).await;
    s.w.wait(200).await;
    assert_eq!(ran(&s.w), 1);
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("all stopped", |w| !w.busy(it) && seats(w).iter().all(|seat| !w.busy(*seat))).await;
    assert_eq!(seats(&s.w).len(), 2);
    assert_eq!(ran(&s.w), 1);
}

#[tokio::test]
async fn swarm_board_no_tool_for_a_bystander_or_unbounded_orders() {
    let mut s = Shed::open("").await;
    let it = s.it;
    for (seats, attempts) in [(0, 1), (101, 1), (1, 0), (1, 501)] {
        assert_eq!(s.w.no(swarm_order(it, seats, attempts)).await, NoCode::Invalid);
    }
    s.w.say(it, "tool board {}").await;
    s.w.ended(it, 1).await;
    assert!(s.w.words(it)[0].contains("swarm"), "{:?}", s.w.words(it));
}

#[tokio::test]
async fn swarm_board_takes_a_neighbours_tree_and_stops_at_the_budget() {
    let mut s = Shed::open(
        r#"edit work.md shared
edit speed.txt 301
tool board {"attempt":true}
edit work.md discarded
hold
---
hold
tool board {}
tool board {"take":1}
edit speed.txt 202
tool board {"attempt":true}
tool board {"attempt":true}
hold"#,
    )
    .await;
    let (it, before) = (s.it, s.all_mine());
    let mut order = swarm_order(it, 2, 2);
    let Act::Swarm { goal, .. } = &mut order else { panic!() };
    goal.final_command = Some("echo 42".into());
    s.w.ok(order).await;
    s.w.until("the first score", |w| {
        w.thing(it).swarm.as_ref().and_then(|b| b.best.as_ref()).is_some_and(|a| a.number == 1)
    })
    .await;
    let seats = s.w.thing(it).swarm.as_ref().unwrap().members.clone();
    s.w.ok(Act::Stop { thing: seats[0] }).await;
    s.w.until("the first member stops", |w| !w.busy(seats[0])).await;
    fs::write(s.room.path().join("nova/go"), "").unwrap();
    s.w.until("the second score ends the group", |w| !w.busy(it) && seats.iter().all(|id| !w.busy(*id))).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    let best = board.best.as_ref().unwrap();
    assert_eq!(
        (board.tried, best.who, best.base, best.score, board.final_score),
        (2, seats[1], 1, Some(202.), Some(42.))
    );
    assert_eq!((read(s.copy("work.md")), read(s.copy("speed.txt"))), ("shared".into(), "202".into()));
    assert_eq!(s.all_mine(), before);
}

#[tokio::test]
async fn swarm_board_deadline_ends_a_member_even_without_a_call() {
    let mut s = Shed::open("hold").await;
    let it = s.it;
    let mut order = swarm_order(it, 1, 4);
    let Act::Swarm { goal, .. } = &mut order else { panic!() };
    // A busy Windows host can take several seconds just to make the first copy.
    let until = nova_store::now() + 15_000;
    goal.until = until;
    s.w.ok(order).await;
    s.w.until("time is up", |w| !w.busy(it)).await;
    assert!(nova_store::now() >= until);
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!((board.tried, board.members.len()), (0, 1));
    let seat = board.members[0];
    s.w.until("time stops the worker", |w| !w.busy(seat)).await;
}

#[tokio::test]
async fn swarm_board_plan_share_stops_without_an_attempt() {
    let mut s = Shed::open("used 10080 17 60\nhold").await;
    let it = s.it;
    let other = s.w.thread().await;
    s.w.say(other, "used 10080 10 60").await;
    s.w.ended(other, 1).await;
    s.w.ok(swarm_order(it, 1, 3)).await;
    s.w.until("the plan share is gone", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!((board.tried, board.members.len()), (0, 1));
    let seat = board.members[0];
    s.w.until("plan stops the worker", |w| !w.busy(seat)).await;
}

#[tokio::test]
async fn swarm_board_a_kill_spends_the_attempt_but_never_gives_a_score() {
    let mut s = Shed::open(
        r#"edit speed.txt 240
tool board {"attempt":true}
edit slow yes
tool board {"attempt":true}"#,
    )
    .await;
    let it = s.it;
    let mut order = swarm_order(it, 1, 2);
    let Act::Swarm { goal, .. } = &mut order else { panic!() };
    goal.command = if cfg!(windows) {
        "if exist slow (powershell.exe -NoProfile -NonInteractive -Command Start-Sleep -Seconds 60) else (type speed.txt)"
    } else {
        "if test -f slow; then sleep 60; else cat speed.txt; fi"
    }
    .into();
    s.w.ok(order).await;
    s.w.until("second attempt reserved", |w| {
        w.thing(it).swarm.as_ref().is_some_and(|b| b.tried == 2 && b.pending.is_some())
    })
    .await;
    s.kill().await;
    s.w.until("the best survives", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(board.tried, 2);
    assert!(board.pending.is_none());
    assert_eq!(board.best.as_ref().unwrap().score, Some(240.));
    assert_eq!(read(s.copy("speed.txt")), "240");
    assert!(!s.copy("slow").exists());
}

#[tokio::test]
async fn swarm_board_tells_the_live_members_and_leaves_a_dead_one_alone() {
    let mut s = Shed::open("tool board {\"claim\":\"one\"}\ndie\n---\nhold\n---\nhold").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 3, 3)).await;
    s.w.until("one died", |w| {
        w.thing(it).swarm.as_ref().is_some_and(|b| {
            b.members.len() == 3 && b.members.iter().all(|id| w.things.contains_key(id)) && !w.busy(b.members[0])
        })
    })
    .await;
    let members = s.w.thing(it).swarm.as_ref().unwrap().members.clone();
    for id in &members {
        s.w.look_at(*id).await;
    }
    s.w.say(it, "say Work on the loader").await;
    let told = |w: &Window, id| {
        w.all(id).any(|i| matches!(&i.body,Body::Said(s) if s.by==Who::Me&&s.text=="say Work on the loader"))
    };
    s.w.until("both have it", |w| members[1..].iter().all(|id| told(w, *id))).await;
    assert!(!told(&s.w, members[0]));
    s.w.ok(Act::Stop { thing: it }).await;
    s.w.until("both end", |w| !w.busy(it) && members.iter().all(|id| !w.busy(*id))).await;
}

#[tokio::test]
async fn swarm_board_ignored_files_in_a_protected_directory_also_void_an_attempt() {
    let mut s = Shed::open("edit checks/ignored.txt hidden\nedit speed.txt 1\ntool board {\"attempt\":true}").await;
    fs::create_dir(s.mine("checks")).unwrap();
    fs::write(s.mine("checks/check.txt"), "fixed").unwrap();
    fs::write(s.mine(".gitignore"), "ignored.txt\n").unwrap();
    let it = s.it;
    let mut order = swarm_order(it, 1, 2);
    let Act::Swarm { goal, .. } = &mut order else { panic!() };
    goal.files = vec!["checks".into()];
    s.w.ok(order).await;
    s.w.until("the attempt ended", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    assert_eq!(board.tried, 1);
    assert_eq!(board.best.as_ref().unwrap().number, 0);
    assert!(s.checks().iter().any(|c| c.state == CallState::Failed && c.result.contains("check")));
}

#[tokio::test]
async fn swarm_board_other_tools_cannot_read_the_whole_board_or_stop_everybody() {
    let mut s = Shed::open("").await;
    let it = s.it;
    s.plays(&format!(
        "tool read {{\"what\":\"{it}\"}}\ntool say {{\"to\":\"{it}\",\"when\":\"instead\",\"words\":\"\"}}\nedit speed.txt 215\ntool board {{\"attempt\":true}}"
    ));
    s.w.ok(swarm_order(it, 1, 3)).await;
    s.w.until("one member worked", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    let seat = board.members[0];
    assert_eq!(board.best.as_ref().unwrap().score, Some(215.));
    s.w.look_at(seat).await;
    s.w.until("the agent heard both refusals", |w| !w.words(seat).is_empty()).await;
    let said = s.w.words(seat).join(" ");
    assert_eq!(said.matches("Use the board").count(), 2, "{said}");
}

impl Shed {
    fn updates(&self) -> Vec<String> {
        told(&self.room.path().join("nova")).into_iter().filter(|l| l.starts_with("say Swarm update")).collect()
    }

    fn next_turns(&self, script: &str) {
        fs::write(self.room.path().join("nova/rounds"), script).unwrap();
    }

    async fn between_turns(next: &str, attempts: u32) -> (Self, ThingId, ThingId) {
        let mut s = Self::with_room("tool board {\"finding\":\"cold 280\"}\nhold", Some(2)).await;
        let it = s.it;
        let other = s.w.thread().await;
        s.w.say(other, r#"tool start {"name":"Occupy one place","words":"wait"}"#).await;
        s.w.until("another helper took one place", |w| {
            w.things.values().any(|t| t.from == Some(other) && t.at_it.is_some())
        })
        .await;
        s.w.ok(swarm_order(it, 2, attempts)).await;
        s.w.until("one is trying and one is waiting", |w| {
            w.things.values().any(|t| t.from == Some(it) && t.waits)
                && w.things.values().any(|t| t.from == Some(it) && t.lane.as_ref().is_some_and(|l| l.finding.is_some()))
        })
        .await;
        let first = s.w.things.values().find(|t| t.from == Some(it) && !t.waits).unwrap().id;
        let second = s.w.things.values().find(|t| t.from == Some(it) && t.waits).unwrap().id;
        s.w.look_at(first).await;
        s.plays(next);
        fs::write(s.room.path().join("nova/go"), "").unwrap();
        s.w.until("the first yielded its place", |w| w.thing(first).waits || !w.busy(first)).await;
        assert!(s.w.thing(first).waits, "the first member has no next turn in line");
        assert!(
            s.w.all(first).any(|i| matches!(&i.body,Body::Said(m) if m.sent==Sent::Waiting && m.by==Who::Agent(it)))
        );
        (s, first, second)
    }
}

#[tokio::test]
async fn swarm_round_a_score_gets_another_turn_in_the_same_copy() {
    let mut s = Shed::open("edit speed.txt 320\ntool board {\"attempt\":true}").await;
    s.next_turns("edit speed.txt 180 ;; tool board {\"attempt\":true}");
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 2)).await;
    s.w.until("two scored turns", |w| !w.busy(it)).await;
    let board = s.w.thing(it).swarm.as_ref().unwrap();
    let best = board.best.as_ref().unwrap();
    assert_eq!((best.who, best.base, best.score), (board.members[0], 1, Some(180.)));
    let updates = s.updates();
    assert_eq!(updates.len(), 1);
    assert!(updates[0].contains("320") && updates[0].contains("1 left"), "{updates:?}");
    assert_eq!(read(s.copy("speed.txt")), "180");
}

#[tokio::test]
async fn swarm_round_two_empty_turns_stop_and_a_finding_resets_the_count() {
    let mut s = Shed::open("say Looking").await;
    s.next_turns(
        "tool board {\"finding\":\"slower by 20\"}\nsay Still looking\nsay Nothing else\ntool board {\"attempt\":true}",
    );
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 5)).await;
    s.w.until("the member stops", |w| !w.busy(it)).await;
    assert_eq!(s.updates().len(), 3);
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().tried, 0);
}

#[tokio::test]
async fn swarm_round_stop_between_turns_withdraws_the_next_one() {
    let (mut s, first, second) = Shed::between_turns("wait", 4).await;
    s.w.ok(Act::Stop { thing: first }).await;
    s.w.until("only the second works", |w| !w.busy(first) && w.busy(second)).await;
    s.w.ok(Act::Stop { thing: second }).await;
    let it = s.it;
    s.w.until("nobody follows the stopped member", |w| !w.busy(it)).await;
    assert!(s.updates().is_empty());
}

#[tokio::test]
async fn swarm_round_kill_preserves_one_waiting_turn_and_the_broadcast() {
    let (mut s, first, second) = Shed::between_turns("wait", 5).await;
    let it = s.it;
    s.w.until("second is at work", |w| w.thing(second).at_it.is_some()).await;
    s.w.say(it, "say Work on disk").await;
    s.next_turns("say Resumed");
    s.kill().await;
    s.w.until("broadcast reached the member", |w| w.words(first).contains(&"Work on disk")).await;
    s.w.until("the member finished", |w| !w.busy(it)).await;
    assert_eq!(s.updates().len(), 1);
    assert_eq!(
        s.w.words(first).iter().filter(|l| **l == "Resumed").count(),
        1,
        "{:?} {:?}",
        s.w.words(first),
        told(&s.room.path().join("nova"))
    );
}

#[tokio::test]
async fn swarm_round_another_members_last_attempt_cancels_the_waiter() {
    let (mut s, first, second) = Shed::between_turns("edit speed.txt 230\ntool board {\"attempt\":true}", 1).await;
    let it = s.it;
    s.w.until("one attempt ends both", |w| !w.busy(first) && !w.busy(second) && !w.busy(it)).await;
    assert_eq!(s.w.thing(it).swarm.as_ref().unwrap().best.as_ref().unwrap().who, second);
    assert!(s.updates().is_empty());
}

#[tokio::test]
async fn swarm_round_only_news_from_neighbours_and_no_return_after_failure() {
    let mut s = Shed::open("tool board {\"finding\":\"cache saves 15\"}\nfail Bad read\n---\nhold").await;
    s.next_turns("tool board {\"finding\":\"slower by 23\"}\nsay Still looking\nsay Nothing");
    let it = s.it;
    s.w.ok(swarm_order(it, 2, 4)).await;
    s.w.until("one finding and a failure", |w| {
        w.things
            .values()
            .any(|t| t.from == Some(it) && !t.busy() && t.lane.as_ref().is_some_and(|l| l.finding.is_some()))
    })
    .await;
    fs::write(s.room.path().join("nova/go"), "").unwrap();
    s.w.until("the other member finishes", |w| !w.busy(it)).await;
    let updates = s.updates();
    assert_eq!(updates.len(), 3, "{updates:?}");
    assert!(updates[0].contains("cache saves 15"), "{updates:?}");
    assert!(updates[1..].iter().all(|l| !l.contains("cache saves 15") && !l.contains("slower by 23")));
}

#[tokio::test]
async fn swarm_round_a_plan_limit_ends_even_a_productive_member() {
    let mut s = Shed::open("tool board {\"finding\":\"warm 97\"}\nlimit 60").await;
    let it = s.it;
    s.w.ok(swarm_order(it, 1, 4)).await;
    s.w.until("member reached its limit", |w| w.things.values().any(|t| t.from == Some(it) && t.limit.is_some())).await;
    let seat = s.w.thing(it).swarm.as_ref().unwrap().members[0];
    assert!(!s.w.busy(seat));
    s.w.until("the group is done", |w| !w.busy(it)).await;
    assert!(s.updates().is_empty());
}
>>>>>>> as-it-was
