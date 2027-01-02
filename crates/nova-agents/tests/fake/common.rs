//! What all fake programs do. The prompt names the behaviour; each fake only knows how its protocol says it.
//! A file `start` in the folder names what goes wrong before the first turn.

#[path = "loads.rs"]
mod loads;

use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, Write, stdin, stdout},
    process::{Command, exit},
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread::{sleep, spawn},
    time::{Duration, Instant},
};

/// The folder of the sign-in that it was started with, and whether somebody is in. Nothing: the first one.
#[allow(dead_code, reason = "not every program has several")]
pub fn home(word: &str) -> Option<bool> {
    let home = std::path::PathBuf::from(env::var_os(word)?);
    let more: Vec<String> = env::args().skip(1).collect();
    match more.last().map(String::as_str) {
        Some("login") => fs::write(home.join("in"), "").unwrap_or_default(),
        Some("logout") => fs::remove_file(home.join("in")).unwrap_or_default(),
        _ => {}
    }
    // Which of the words that would make it somebody else it got to see, and what it was started for.
    let seen: String =
        ["ANTHROPIC_API_KEY", "OPENAI_API_KEY"].into_iter().filter(|it| env::var_os(it).is_some()).collect();
    let line = format!("{} {seen}", more.first().map_or("", String::as_str));
    // Several of them start at once.
    if let Ok(mut ran) = fs::OpenOptions::new().create(true).append(true).open(home.join("ran")) {
        _ = std::io::Write::write_all(&mut ran, format!("{}\n", line.trim()).as_bytes());
    }
    Some(home.join("in").exists())
}

/// It is told to leave something out, and does not take that: a file says so.
#[allow(dead_code, reason = "others give the words back")]
pub fn no_back(said: &str) -> bool {
    said.contains("Leave out") && std::path::Path::new("no-back").exists()
}

/// What came in, in the script's words.
pub enum In {
    Say(String),
    Steer(String),
    Stop,
    #[allow(dead_code, reason = "only Claude Code can")]
    /// The prompt in hand is not to be run any more.
    TakenBack,
    #[allow(dead_code, reason = "only Claude Code can")]
    /// What the turn waits for is to go on behind it.
    Behind,
    Answer(String),
    /// An error for a request of ours.
    Refused,
    /// Its memory is to become shorter.
    Shorten,
}

/// What is in its memory after a turn, and once that was made shorter.
pub const USED: u64 = 105;
pub const SHORT: u64 = 40;
pub const TOO_LITTLE: &str = "Not enough messages to compact.";

pub enum End {
    Done,
    Stopped,
    Failed(&'static str),
    Limit,
    /// As its maker words it, in the fields that its own protocol has for that.
    NoAnswer(Value),
}

/// What the test wants it to say of a request that failed.
pub fn no_answer() -> Value {
    serde_json::from_str(&fs::read_to_string("no-answer").expect("what went wrong")).expect("its fields")
}

/// What kind of limit was reached, in the word of its maker, and its sentence. The everyday one when the test says nothing.
pub fn reached() -> (String, String) {
    let said = std::fs::read_to_string("reached").unwrap_or_else(|_| "\nYou've hit your limit".into());
    let (kind, says) = said.split_once('\n').expect("the kind, then the sentence");
    (kind.into(), says.into())
}

pub enum Did {
    /// Reads `src/lib.rs`: two lines.
    Read,
    /// Runs `cargo test`: 48 passed.
    Test,
    /// Runs `false`: exit 3.
    Fail,
    /// Changes `src/lib.rs`: two lines more, one less.
    Edit,
    /// Uses `color` of the server `nova`.
    Color,
}

pub trait Fake {
    fn hear(&mut self, line: Value) -> Option<In>;
    fn began(&mut self);
    /// A turn begins that nobody asked for.
    fn wakes(&mut self);
    /// So many things run on without it. Not every program says so.
    fn leaves(&mut self, _count: usize) {}
    /// What a command prints while it runs. Not every program says it before the end.
    fn prints(&mut self, _id: &str, _more: &str) {}
    /// The same between two turns.
    fn chatters(&mut self, id: &str, more: &str) {
        self.prints(id, more);
    }
    /// It uses this without a word to anybody, as Nova does not want to know of it.
    fn unasked(&self, _what: &str) -> bool {
        false
    }
    /// The turn was stopped. Did the prompt behind it go with it?
    fn drops(&mut self) -> bool {
        false
    }
    /// The prompt in hand gets into that turn.
    fn joins(&mut self);
    fn words(&mut self, more: &str) -> Value;
    fn thought(&mut self, more: &str);
    /// It thinks, and says something to the person before its next step. Only Claude Code says both as thoughts.
    fn notes(&mut self) {}
    fn starts(&mut self, id: &str, did: &Did);
    /// Sends a helper and waits for it. For most that is a command like any other.
    fn waits(&mut self, id: &str) {
        self.starts(id, &Did::Test);
    }
    fn preview(&self) {}
    fn background(&mut self) {
        self.leaves(1);
    }
    /// A command `job` that runs on until it is stopped, after it said no so many times. Not every program can.
    fn serves(&mut self, _no: u32) {}
    /// A helper `job` in front, which works until it is stopped, after it said no so many times. Claude Code, Codex, Grok and OMP can.
    fn sends(&mut self, _no: u32) {}

    fn clouds(&mut self) {}
    /// The same, and the helper runs a command that outlives it. Nobody tells the session of its end. Seen of Codex.
    fn sends_work(&mut self) {}
    /// The same command, but the turn ends without a word about it.
    fn lives(&mut self) {}
    /// Leaves these running, as real processes.
    fn stay(&mut self, all: &str) {
        leaves(all);
    }
    fn ends(&mut self, id: &str, did: &Did);
    /// Writes `src/long.rs`, and says it in so many pieces. Not every program says that before the file is whole.
    fn writes(&mut self, _pieces: u32) {}
    fn plan(&mut self, first: &str, second: &str);
    /// Tea or coffee?
    fn choice(&mut self);
    /// The same, and it goes on without an answer. Not every program can.
    fn wonders(&mut self) {}
    /// May it run `rm x`? `always`: the answer may be one for the whole talk.
    fn permission(&mut self, always: bool);
    /// May it use the tool `say` of this server, or something outside? Only Codex and Claude Code ask like that.
    fn uses(&mut self, _server: &str) {}
    /// One helper in front, which says and does something, and one that goes on behind the turn and fails there.
    fn helpers(&mut self) {}
    /// A helper wants to run something, and asks.
    fn helper_asks(&mut self) {}
    /// A tool of the person's that takes what the call for a helper takes, and a helper that is told of before its call.
    fn helpers_first(&mut self) {}
    /// Asks whether it may run what opens a page, and something else. Only Claude Code has such a question.
    fn browses(&mut self) {}
    /// A message and a request nobody knows.
    fn odd(&mut self);
    /// The steer in hand was taken.
    fn takes(&mut self);
    /// It has the steer in hand and reads it only after the command that runs.
    fn queues(&mut self) {}
    /// It comes too late.
    fn misses(&mut self);
    fn end(&mut self, how: End);
    /// Over before anything else was said about it.
    fn quick(&mut self);
    /// The prompt is not even taken.
    fn refuse(&mut self);
    /// What stands for the talk, the prompt and its key in a recording.
    fn names(&self) -> (&str, Value, Value);
    /// Does it, or says that there is too little in it before the first turn.
    fn shortens(&mut self) {}
    /// Its memory got shorter in the middle of a turn, because it was full.
    fn was_full(&mut self) {}
    /// The same, and it says no more than that before it ends.
    fn ends_full(&mut self) {}
    /// Everything it was started with, as far as the protocol has it.
    fn about(&self) -> String;
    /// How it was told what it may do.
    fn rights(&self) -> String;
    /// The servers whose tools its model has from the start, where it has to be told so.
    fn at_hand(&self) -> String {
        String::new()
    }
    fn skills(&self) -> Vec<std::path::PathBuf>;
}

/// Asked one question without a talk: how it was started and what got in, on one line, and the question as it reads it.
#[allow(dead_code, reason = "only some are asked so")]
pub fn answer() -> String {
    let args: Vec<_> = env::args().skip(1).collect();
    let question = std::io::read_to_string(stdin()).unwrap_or_default();
    format!("{} loaded {}\n{question}", args.join(" "), loads::loads(&question).join(", "))
}

pub fn send(line: Value) {
    send_text(&line.to_string());
}

pub fn send_text(line: &str) {
    let mut out = stdout().lock();
    _ = out.write_all(format!("{line}\n").as_bytes());
    _ = out.flush();
}

/// A test that asks which programs are left lays a file `programs` beside this one. Each says its number and its birth there,
/// what it is, and the session that it has. `-`: Nova asks it something for itself.
fn counted() {
    let Ok(own) = env::current_exe() else { return };
    let Ok(mut all) = fs::OpenOptions::new().append(true).open(own.with_file_name("programs")) else { return };
    let what = match env::args().nth(1).as_deref() {
        Some(it @ ("stays" | "parent" | "child")) => it.into(),
        Some("--version") => return,
        _ => own.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
    };
    let session = env::var("NOVA_SESSION").unwrap_or_else(|_| "-".into());
    let id = std::process::id();
    let born = nova_agents::runs::born(id).unwrap_or_default();
    _ = all.write_all(format!("{id} {what} {session} {born}\n").as_bytes());
}

/// Is this start to go wrong?
pub fn start() -> String {
    counted();
    match env::args().nth(1).as_deref() {
        Some("parent") => {
            if let Ok(mut child) = env::current_exe().and_then(|own| Command::new(own).arg("child").spawn()) {
                _ = fs::write("starting", child.id().to_string());
                _ = fs::rename("starting", "grandchild");
                _ = child.wait();
            }
            exit(0)
        }
        Some("stays") => {
            stays(&env::args().nth(2).unwrap_or_default());
            exit(0)
        }
        #[cfg(windows)]
        Some("store") => {
            match env::args().nth(2).as_deref() {
                // One with a window, which its command has left.
                Some("window") => println!("{}", Command::new("charmap").spawn().map_or(0, |it| it.id())),
                _ => of_the_store(),
            }
            if env::args().nth(2).as_deref() == Some("stays") {
                sleep(Duration::from_secs(40));
            }
            exit(0)
        }
        Some("child") => loop {
            sleep(Duration::from_secs(60));
        },
        Some("--version") => {
            println!("fake 1.2.3");
            exit(0)
        }
        _ => {}
    }
    let start = fs::read_to_string("start").unwrap_or_default();
    match &*start {
        "silent" => loop {
            sleep(Duration::from_secs(60));
        },
        // The words of OMP 19.8.11.
        "no model" => {
            // As 19.9.0 says it.
            eprintln!(
                "No default model selected. Use /login, set an API key environment variable, or select a local model \
                 with /model or --model.\n\nSet an API key environment variable:\n  ANTHROPIC_API_KEY, OPENAI_API_KEY, \
                 GEMINI_API_KEY, etc.\n\nOr create /home/me/.omp/agent/models.yml"
            );
            exit(1)
        }
        "dies" => {
            eprintln!("\u{1b}[31mno room left\u{1b}[0m");
            exit(9)
        }
        #[cfg(target_os = "macos")]
        "bare helper" => {
            sleep(Duration::from_millis(200));
            bare(32);
            start
        }
        _ => start,
    }
}

pub fn run(mut fake: impl Fake) {
    let (into, lines) = channel();
    spawn(move || {
        for line in stdin().lock().lines().map_while(Result::ok) {
            if let Ok(line) = serde_json::from_str(&line) {
                _ = into.send(line);
            }
        }
    });
    while let Some(next) = wait(&mut fake, &lines) {
        match next {
            In::Say(prompt) => turn(&mut fake, &lines, &prompt),
            In::Shorten => fake.shortens(),
            _ => {}
        }
    }
}

fn wait(fake: &mut impl Fake, lines: &Receiver<Value>) -> Option<In> {
    loop {
        if let Some(next) = fake.hear(lines.recv().ok()?) {
            return Some(next);
        }
    }
}

/// A command as the system sees it: a process that has started another one.
fn real() -> Option<std::process::Child> {
    _ = fs::remove_file("grandchild");
    let mut command = Command::new(env::current_exe().unwrap_or_default());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let child = command.arg("parent").spawn().ok();
    while child.is_some() && !std::path::Path::new("grandchild").exists() {
        sleep(Duration::from_millis(5));
    }
    child
}

fn turn(fake: &mut impl Fake, lines: &Receiver<Value>, prompt: &str) {
    if let "quick" | "refuse" = prompt {
        return if prompt == "quick" { fake.quick() } else { fake.refuse() };
    }
    if let Some(name) = prompt.strip_prefix("seen ") {
        return seen(name, fake.names());
    }
    fake.began();
    // Whatever the message is, what its words name goes in with it.
    let loaded = loads::loads(prompt).join(", ");
    if !loaded.is_empty() {
        send(Fake::words(fake, &format!("loaded {loaded}")));
    }
    let say = |fake: &mut _, more: &str| send(Fake::words(fake, more));
    match prompt {
        "hello" => {
            fake.thought("hm");
            say(fake, "Hello");
            say(fake, " there");
        }
        "small page" => say(
            fake,
            "Try it:\n\n```page\ntitle Tip\n<body style=\"background:#0a5\"><p style=\"height:180px\"><button onclick=\"nova.say('12 percent')\">12</button>\n```\n",
        ),
        "notes" => {
            fake.notes();
            say(fake, "Done.");
        }
        "split" => {
            // The pipe cuts a character in two, and then the program itself does.
            for byte in format!("{}\n", fake.words("zażółć 🦀 ")).bytes() {
                _ = stdout().write_all(&[byte]);
                _ = stdout().flush();
            }
            let half = |fake: &mut _, half: &str| {
                send_text(&Fake::words(fake, "HALF").to_string().replace("HALF", half));
            };
            half(fake, "\\ud83e");
            half(fake, "\\udd80");
        }
        "marks" => {
            for more in ["Keep it open.\u{e200}gen", "ui\u{e202}{\"type\":\"DisplayAutomation\"}", "\u{e201} Done"] {
                say(fake, more);
            }
        }
        "flood" => (0..20_000).for_each(|_| say(fake, "x")),
        "background" => fake.background(),
        // Its command prints on when the turn is long over, and nobody said that it runs behind.
        "lives" => {
            fake.lives();
            fake.end(End::Done);
            sleep(Duration::from_millis(200));
            return fake.prints("job", "a page was asked for\n");
        }
        "tells before" => fake.helpers_first(),
        // Nobody waits for it, and the turn ends.
        "sends on" => fake.sends(0),
        "clouds" => fake.clouds(),
        "sends" => {
            fake.sends(1);
            while !matches!(wait(fake, lines), Some(In::Answer(_)) | None) {}
            say(fake, "I go on");
        }
        "sends work" => {
            fake.sends_work();
            while let Some(next) = wait(fake, lines) {
                if let In::Steer(text) = next {
                    fake.takes();
                    say(fake, &format!("heard {text}"));
                    break;
                }
            }
        }
        all if all.starts_with("leaves ") => fake.stay(&all[7..]),
        server if server.starts_with("server") => fake.serves(server[6..].trim().parse().unwrap_or(0)),
        // Work that takes a while: so many numbers, 5 ms apart. In a new tab two words are for the web, an order is not.
        count if count.trim_start_matches("please ").starts_with("type ") => {
            // A busy Mac wakes us late. Do not add that delay to every number after this one.
            let began = std::time::Instant::now();
            for n in 1..=count.trim_start_matches("please ")[5..].parse::<u32>().unwrap_or(0) {
                if let Some(left) = (Duration::from_millis(5) * n).checked_sub(began.elapsed()) {
                    sleep(left);
                }
                say(fake, &format!("{n} "));
            }
        }
        file if file.starts_with("writes ") => fake.writes(file[7..].parse().unwrap_or(0)),
        // So many rounds of words, thoughts and steps, a step right behind the words and the words right behind it. Then a
        // question and the end, each right behind words too.
        rounds if rounds.starts_with("rounds ") => {
            for round in 0..rounds[7..].parse::<u32>().unwrap_or(0) {
                let words = |fake: &mut _, from: u32| {
                    for n in from..from + 40 {
                        sleep(Duration::from_millis(u64::from(n % 4)));
                        say(fake, &format!("{round}.{n} "));
                    }
                };
                fake.thought("so");
                (0..6).for_each(|n| fake.thought(&format!(" {n}")));
                words(fake, 0);
                let id = format!("r{round}");
                fake.starts(&id, &Did::Read);
                fake.ends(&id, &Did::Read);
                words(fake, 100);
                fake.thought("then");
                fake.thought(" on");
                words(fake, 200);
            }
            fake.permission(false);
            if let Some(In::Answer(answer)) = wait(fake, lines) {
                (0..9).for_each(|n| say(fake, &format!("{answer} {n} ")));
            }
        }
        // A long talk, as fast as it goes: so many steps, and now and then a line of up to 50 KB.
        steps if steps.starts_with("steps ") => {
            for n in 0..steps[6..].parse::<usize>().unwrap_or(0) {
                let id = format!("s{n}");
                fake.starts(&id, &Did::Test);
                fake.ends(&id, &Did::Test);
                if n % 10 == 0 {
                    say(fake, &"one line more\n".repeat(400 + n * 37 % 3_000));
                }
            }
        }
        "preview" => {
            fake.starts("c1", &Did::Test);
            fake.preview();
            say(fake, "still building");
            fake.ends("c1", &Did::Test);
        }
        "silence" => {}
        "full" => {
            say(fake, "one");
            fake.was_full();
            say(fake, "two");
        }
        "matrix starting" | "matrix words" | "matrix hold" | "matrix open" | "matrix answered" => {
            let mut receipt =
                fs::OpenOptions::new().read(true).append(true).open("matrix-receipt").expect("matrix receipt file");
            receipt.try_lock().expect("single delivery");
            writeln!(receipt, "received").expect("record delivery");
            match prompt {
                "matrix words" => say(fake, "partial"),
                "matrix hold" => fake.starts("c1", &Did::Test),
                "matrix open" => fake.permission(false),
                "matrix answered" => {
                    fake.permission(false);
                    while !matches!(wait(fake, lines), Some(In::Answer(_)) | None) {}
                    say(fake, "heard");
                }
                _ => {}
            }
            for _ in 0..1500 {
                if std::path::Path::new("matrix-release").exists() {
                    exit(7);
                }
                sleep(Duration::from_millis(10));
            }
            exit(8)
        }
        "die" => {
            fake.starts("c1", &Did::Test);
            eprintln!("disk on fire");
            exit(7)
        }
        "full and die" => {
            fake.ends_full();
            exit(7)
        }
        "die later" => {
            eprintln!("an old story");
            sleep(Duration::from_millis(2500));
            exit(7)
        }
        "die warned" => {
            eprintln!("Warning: some servers are blocked");
            exit(7)
        }
        "odd" => {
            fake.odd();
            send_text("Warning: this is no JSON");
            while !matches!(wait(fake, lines), Some(In::Refused) | None) {}
            say(fake, "fine");
        }
        "browse" => {
            fake.browses();
            for _ in 0..2 {
                if let Some(In::Answer(answer)) = wait(fake, lines) {
                    say(fake, &answer);
                }
            }
        }
        "wonder" => {
            fake.wonders();
            say(fake, "meanwhile");
        }
        "helpers" => {
            fake.helpers();
            say(fake, "Both are out.");
        }
        "helper asks" => {
            fake.helper_asks();
            if let Some(In::Answer(answer)) = wait(fake, lines) {
                say(fake, &answer);
            }
        }
        what if what.strip_prefix("use ").is_some_and(|what| fake.unasked(what)) => say(fake, "nobody was asked"),
        late if late.starts_with("use late ") => fake.uses(&late[4..]),
        asks if ["ask", "allow", "allow once"].contains(&asks) || asks.starts_with("use ") => {
            if prompt == "ask" {
                fake.choice()
            } else if let Some(server) = prompt.strip_prefix("use ") {
                fake.uses(server)
            } else {
                fake.permission(prompt == "allow")
            }
            let mut heard = String::new();
            loop {
                match wait(fake, lines) {
                    Some(In::Answer(answer)) => {
                        if !heard.is_empty() {
                            fake.takes();
                        }
                        break say(fake, &format!("{answer}{heard}"));
                    }
                    Some(In::Steer(text)) => heard += &format!(" {text}"),
                    Some(In::Stop) => return fake.end(End::Stopped),
                    None => return,
                    _ => {}
                }
            }
        }
        "reach chrome three" => {
            fake.uses("chrome three");
            for _ in 0..3 {
                if let Some(In::Answer(answer)) = wait(fake, lines) {
                    say(fake, &answer);
                }
            }
        }
        // Of a no it hears why: with the no, or right behind it.
        reaches if reaches.starts_with("reach ") => {
            fake.uses(&reaches["reach ".len()..]);
            let Some(In::Answer(answer)) = wait(fake, lines) else { return };
            let more = match answer.contains("no, not the person")
                || !["No", "den", "dec", "rej"].iter().any(|it| answer.starts_with(it))
            {
                true => String::new(),
                false => match wait(fake, lines) {
                    Some(In::Steer(more)) => {
                        fake.takes();
                        more
                    }
                    _ => return,
                },
            };
            say(fake, &format!("{answer} {more}"));
        }
        "prints" => {
            fake.starts("c1", &Did::Test);
            fake.prints("c1", "running 48 tests\n");
            sleep(Duration::from_millis(400));
            fake.prints("c1", "test one ... ok\n");
            sleep(Duration::from_millis(400));
            fake.ends("c1", &Did::Test);
        }
        "work" => {
            for (id, did) in
                [("c1", Did::Read), ("c2", Did::Test), ("c3", Did::Fail), ("c4", Did::Edit), ("c5", Did::Color)]
            {
                fake.starts(id, &did);
                fake.ends(id, &did);
            }
            fake.plan("now", "todo");
            fake.plan("done", "now");
        }
        chatters if chatters.starts_with("chatters") => {
            // A server that prints for ever: its turn is over, and nobody says that it ended. `chatters on`: as a real process.
            fake.starts("srv", &Did::Test);
            let _runs = (chatters == "chatters on").then(real);
            say(fake, "started");
            fake.end(End::Done);
            loop {
                match lines.recv_timeout(Duration::from_millis(20)) {
                    Ok(line) => match fake.hear(line) {
                        Some(In::Say(next)) => {
                            turn(fake, lines, &next);
                            fake.chatters("srv", "GET /\n");
                        }
                        Some(In::Stop) | None => {}
                        Some(_) => return,
                    },
                    Err(RecvTimeoutError::Timeout) => fake.chatters("srv", "GET /\n"),
                    Err(_) => return,
                }
            }
        }
        #[cfg(unix)]
        "ends one" => {
            // Two run on, and it says no word more of them. One is over soon, and the other is not.
            fake.starts("srv", &Did::Test);
            for runs in ["sleep 2; : cargo test", "sleep 40; : serve"] {
                let mut shell = std::process::Command::new("sh");
                std::os::unix::process::CommandExt::process_group(shell.args(["-c", runs]), 0);
                _ = shell.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).spawn();
            }
            say(fake, "started");
            fake.end(End::Done);
            while wait(fake, lines).is_some() {}
            return;
        }
        "hangs" => {
            // It wakes by itself, runs something and says no word more.
            say(fake, "started");
            fake.end(End::Done);
            sleep(Duration::from_millis(100));
            fake.wakes();
            // It is there before anybody hears of it, or the host may look too early.
            let _runs = real();
            fake.starts("own", &Did::Test);
            while wait(fake, lines).is_some() {}
            return;
        }
        held if held.starts_with("held") => {
            // A command as a real process, which has started another one. `held more`: and one more command beside it.
            fake.starts("one", &Did::Test);
            if held == "held more" {
                fake.starts("two", &Did::Fail);
            }
            let mut all = vec![];
            for _ in 0..if held == "held more" { 2 } else { 1 } {
                all.extend(real());
            }
            say(fake, &all[0].id().to_string());
            if held == "held more" {
                while !matches!(wait(fake, lines), Some(In::Stop) | None) {}
                all.iter_mut().for_each(|it| _ = it.kill());
                return fake.end(End::Stopped);
            }
            all.iter_mut().for_each(|it| _ = it.wait());
            fake.ends("one", &Did::Test);
            say(fake, "I go on");
        }
        "wakes" => {
            // The end of a command it left running starts a turn nobody asked for.
            fake.leaves(1);
            say(fake, "started");
            fake.end(End::Done);
            sleep(Duration::from_millis(300));
            fake.leaves(0);
            fake.wakes();
            say(fake, "over");
        }
        "wakes failed" | "wakes limit" | "wakes long" | "wakes deaf" => {
            // It wakes by itself, and that turn goes wrong, runs until it is stopped, or never says that it is over.
            say(fake, "started");
            fake.end(End::Done);
            fake.wakes();
            say(fake, "over");
            return match prompt {
                "wakes failed" => fake.end(End::Failed("the servers are down")),
                "wakes limit" => fake.end(End::Limit),
                _ => {
                    while let Some(next) = wait(fake, lines) {
                        if matches!(next, In::Stop) && prompt == "wakes long" {
                            return fake.end(End::Stopped);
                        }
                    }
                }
            };
        }
        "crosses" | "crosses long" | "joins" => {
            // It wakes when the next prompt is on its way, and that one waits, is stopped, or gets into the same turn.
            say(fake, "started");
            fake.end(End::Done);
            let Some(In::Say(next)) = wait(fake, lines) else { return };
            fake.wakes();
            say(fake, "by myself");
            if prompt == "joins" {
                fake.joins();
                say(fake, &format!("you said {next}"));
                return fake.end(End::Done);
            }
            let mut taken_back = false;
            if prompt == "crosses long" {
                loop {
                    match wait(fake, lines) {
                        Some(In::Stop) => break,
                        Some(In::TakenBack) => taken_back = true,
                        None => return,
                        _ => {}
                    }
                }
            }
            fake.end(if prompt == "crosses" { End::Done } else { End::Stopped });
            if !taken_back && !(prompt == "crosses long" && fake.drops()) {
                turn(fake, lines, &next);
            }
            return;
        }
        // Its command runs until it is told to leave something out. It reads all of them behind that, in their order.
        "leave out" => {
            fake.starts("job", &Did::Test);
            say(fake, "one");
            let mut heard = String::new();
            while !heard.contains("Leave out") {
                match wait(fake, lines) {
                    Some(In::Steer(text)) => {
                        heard += &format!("|{text}");
                        fake.queues();
                    }
                    Some(In::Stop) => return fake.end(End::Stopped),
                    None => return,
                    _ => {}
                }
            }
            fake.ends("job", &Did::Test);
            fake.takes();
            say(fake, &heard);
        }
        "holds" | "holds on" | "holds asks" | "holds helper" => {
            // Its command runs until it is stopped or moved. What is said meanwhile waits for that.
            if prompt == "holds helper" {
                fake.waits("job");
            } else {
                fake.starts("job", &Did::Test);
            }
            say(fake, "one");
            if prompt == "holds asks" {
                fake.permission(false);
            }
            let mut heard = String::new();
            loop {
                match wait(fake, lines) {
                    Some(In::Steer(text)) => {
                        heard = text;
                        fake.queues();
                    }
                    Some(In::Behind) => break,
                    Some(In::Stop) => return fake.end(End::Stopped),
                    None => return,
                    _ => {}
                }
            }
            fake.takes();
            say(fake, &format!(" {heard}"));
            if prompt == "holds on" {
                while !matches!(wait(fake, lines), Some(In::Stop) | None) {}
                return fake.end(End::Stopped);
            }
        }
        // Its command takes so many seconds. It reads what was said meanwhile when that is through, or moved, as real ones do.
        step if step.starts_with("step ") => {
            let ends = Instant::now() + Duration::from_secs(step[5..].parse().unwrap_or(1));
            fake.starts("job", &Did::Test);
            let mut heard = false;
            loop {
                let next = match lines.recv_timeout(ends.saturating_duration_since(Instant::now())) {
                    Ok(line) => fake.hear(line),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                match next {
                    Some(In::Steer(_)) => {
                        heard = true;
                        fake.queues();
                    }
                    Some(In::TakenBack) => heard = false,
                    Some(In::Behind) => break,
                    Some(In::Stop) => return fake.end(End::Stopped),
                    _ => {}
                }
            }
            fake.ends("job", &Did::Test);
            if heard {
                fake.takes();
            }
            say(fake, "read");
        }
        "steer" | "late" => {
            say(fake, "one");
            while let Some(next) = wait(fake, lines) {
                if let In::Steer(text) = next {
                    if prompt == "late" {
                        fake.misses();
                    } else {
                        fake.takes();
                        say(fake, &format!(" {text}"));
                    }
                    break;
                }
            }
        }
        // In the middle of its work: a command in front, one behind it, and what was said to it is heard only later. A real one
        // that is at work does not look whether anybody still hears it.
        "is deep in it" => {
            leaves("run");
            fake.starts("one", &Did::Test);
            let _runs = real();
            say(fake, "one");
            sleep(Duration::from_secs(40));
            exit(0)
        }
        "lets one go" => {
            leaves("free");
            say(fake, "one");
        }
        // One of the Store of Windows, by a command that is gone at once.
        #[cfg(windows)]
        "runs one of the store" => {
            let me = env::current_exe().expect("its own path");
            let mut it = Command::new(me)
                .args(["store", "goes"])
                .stdout(std::process::Stdio::piped())
                .spawn()
                .expect("its own program");
            // Not to the end: the one of the Store has that end of the pipe too.
            let mut id = String::new();
            _ = it.stdout.take().map(|out| std::io::BufReader::new(out).read_line(&mut id));
            _ = it.wait();
            say(fake, id.trim());
        }
        "survivor" => {
            fake.starts("one", &Did::Test);
            let mut command = Command::new(env::current_exe().unwrap_or_default());
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
            if let Ok(mut parent) = command.arg("parent").spawn() {
                while !std::path::Path::new("grandchild").exists() {
                    sleep(Duration::from_millis(5));
                }
                say(fake, &parent.id().to_string());
                std::thread::spawn(move || parent.wait());
            }
            while let Some(next) = wait(fake, lines) {
                if matches!(next, In::Stop) {
                    return fake.end(End::Stopped);
                }
            }
            return;
        }
        "child" => {
            let child = env::current_exe().and_then(|own| Command::new(own).arg("child").spawn());
            let id = child.map(|child| child.id().to_string()).unwrap_or_default();
            say(fake, &id);
        }
        "limit" => return fake.end(End::Limit),
        "fail" => return fake.end(End::Failed("the servers are down")),
        "no answer" => return fake.end(End::NoAnswer(no_answer())),
        "plugin probe" => {
            let about = fake.about();
            let yes = |ok| if ok { "yes" } else { "no" };
            let startup = yes(about.contains("plugin-ready-759"));
            let catalogue = yes(about.contains("Plugin skill, read its file")
                && about.contains("skills/cup/SKILL.md")
                && about.contains("commands/pour.md"));
            say(fake, &format!("startup {startup}, catalogue {catalogue}"));
        }
        "about" => {
            let about = fake.about();
            say(fake, &about);
        }
        "at hand" => {
            let names = fake.at_hand();
            say(fake, &format!("at hand: {names}"));
        }
        "rights" => {
            let rights = fake.rights();
            say(fake, &rights);
        }
        "skills" => {
            let mut bodies = vec![];
            for file in fake.skills() {
                let body = fs::read_to_string(file).expect("the program can open each offered skill");
                bodies.push(body.lines().last().unwrap_or_default().to_owned());
            }
            bodies.sort();
            say(fake, &format!("read {}", bodies.join(", ")));
        }
        other => say(fake, &format!("you said {other}")),
    }
    if let "silence" | "deaf" | "flood" = prompt {
        if prompt == "flood" {
            return fake.end(End::Done);
        }
        while let Some(next) = wait(fake, lines) {
            if matches!(next, In::Stop) && prompt == "silence" {
                return fake.end(End::Stopped);
            }
        }
        return;
    }
    fake.end(End::Done);
}

/// A turn as the real program sent it, from `tests/seen`.
fn seen(name: &str, (talk, prompt, key): (&str, Value, Value)) {
    let file = format!("{}/tests/seen/{name}.jsonl", env!("CARGO_MANIFEST_DIR"));
    let folder = env::current_dir().unwrap_or_default().display().to_string().replace('\\', "/");
    let text = fs::read_to_string(file).unwrap_or_default();
    let text = text.replace("\"PROMPT\"", &prompt.to_string()).replace("\"KEY\"", &key.to_string());
    let text = text.replace("TALK", talk).replace("FOLDER", &folder);
    text.lines().for_each(send_text);
}

/// The answers to tea or coffee, however the protocol wraps them.
#[allow(dead_code, reason = "OMP asks with Nova's tool")]
pub fn picked(answers: &Value) -> String {
    match answers {
        Value::Null => "nothing".into(),
        Value::String(answer) => format!("picked {answer}"),
        Value::Array(all) if !all.is_empty() => picked(&all[0]),
        Value::Object(all) if !all.is_empty() => all.values().next().map(picked).unwrap_or_default(),
        _ => "nothing".into(),
    }
}

#[allow(dead_code, reason = "OMP asks with Nova's tool")]
pub fn options() -> Value {
    json!([{"label": "Tea", "description": "hot"}, {"label": "Coffee", "description": "strong"}])
}

pub const TESTS: &str = "running 48 tests\ntest result: ok. 48 passed; 0 failed; 0 ignored\n";

/// What it leaves running. Nothing of it stays longer than a test.
fn stays(what: &str) {
    let wait = |s| sleep(Duration::from_secs(s));
    if what == "late" {
        wait(4);
    }
    let _door = (what != "run").then(|| std::net::TcpListener::bind("127.0.0.1:0"));
    wait(40);
}

/// `winget`, which Windows puts into a job of its own. It begins asleep, so that it stays, and its number is said.
#[cfg(windows)]
fn of_the_store() {
    use std::os::windows::process::CommandExt;
    const ASLEEP_WITHOUT_A_WINDOW: u32 = 0x0800_0004;
    let folder = env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_default();
    let mut it = Command::new(folder.join("Microsoft/WindowsApps/winget.exe"));
    let none = std::process::Stdio::null;
    it.stdin(none()).stdout(none()).stderr(none()).creation_flags(ASLEEP_WITHOUT_A_WINDOW);
    println!("{}", it.spawn().map_or(0, |it| it.id()));
}

/// A program of the system, whose shell is gone soon after it.
#[cfg(target_os = "macos")]
pub fn bare(seconds: u32) {
    let mut shell = std::process::Command::new("/bin/sh");
    shell.args(["-c", &format!("/bin/sleep {seconds} & /bin/sleep 0.1")]).stdin(std::process::Stdio::null());
    std::os::unix::process::CommandExt::process_group(&mut shell, 0);
    _ = shell.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
}

/// What a tool is given for a long file, a moment between its pieces. Where it goes stands under `name`.
#[allow(dead_code, reason = "only some say it in pieces")]
pub fn long(name: &str, pieces: u32) -> impl Iterator<Item = String> {
    let lines = (0..pieces).map(|n| {
        sleep(Duration::from_millis(2));
        format!("line {n}, and more\\n")
    });
    let begins = format!("{{\"{name}\": \"src/long.rs\", \"content\": \"");
    std::iter::once(begins).chain(lines).chain(std::iter::once("\"}".into()))
}

/// Leaves these running, as real processes.
pub fn leaves(all: &str) {
    for what in all.split(' ').filter(|it| *it != "helper") {
        #[cfg(target_os = "macos")]
        if what == "bare" {
            bare(31);
            continue;
        }
        // As a shell does it: the command is a child of a child.
        let me = env::current_exe().expect("its own path");
        #[cfg(unix)]
        let mut shell = {
            let mut shell = std::process::Command::new("sh");
            // `free`: it let go of its agent. The shell is gone at once, and nobody stands over it any more.
            let after = if what == "free" { "&" } else { "; true" };
            shell.args(["-c", &format!("'{}' stays {what}{after}", me.display())]);
            // As the real ones do it. What stands in the group of the agent is taken for its own helper.
            std::os::unix::process::CommandExt::process_group(&mut shell, 0);
            shell
        };
        // `orphan`: the shell is gone at once, and what it started stays.
        #[cfg(windows)]
        let mut shell = {
            use std::os::windows::process::CommandExt;
            let mut shell = std::process::Command::new("cmd");
            let start = if what == "orphan" { "start \"\" /b " } else { "" };
            shell.raw_arg(format!("/d /s /c \"{start}\"{}\" stays {what} & rem\"", me.display()));
            shell
        };
        _ = shell.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).spawn();
    }
}
