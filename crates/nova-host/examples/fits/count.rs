//! What stands in an answer, and whether it fits. `tests/fits.rs` looks after it, with the pretended agent.

use crate::desk::Window;
use nova_model::{tools::What, *};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    ops::Range,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

/// So many sessions at a time.
const AT_ONCE: usize = 4;
/// One that thinks for long is not lost, and none goes on for ever.
const LONGEST: Duration = Duration::from_secs(300);
/// Kinds that want something of the person.
const ASKING: [&str; 5] = ["choice", "form", "day", "slider", "quiz"];

#[derive(Deserialize)]
pub struct Given {
    /// What lies in the folder where the agent works, line by line.
    files: BTreeMap<String, Vec<String>>,
    pub asks: Vec<Request>,
}

#[derive(Clone, Deserialize)]
pub struct Request {
    pub says: String,
    /// One of these fits. `words`: a sentence, and nothing drawn. `begins`: all is said, so it does it and asks nothing.
    pub good: Vec<String>,
    pub why: String,
}

/// What stood in the answer to one request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stood {
    /// Each kind once, `words` when it was nothing else, and nothing without an answer.
    pub shown: Vec<&'static str>,
    /// How often the person was asked, each time with one question.
    pub asked: usize,
    /// Questions in plain words at the end.
    pub in_words: usize,
    /// Something in its folder is another than before.
    pub begun: bool,
    pub letters: usize,
    pub took: Duration,
    /// Why there is no answer.
    pub no: Option<No>,
    /// What its maker said to that.
    said: String,
    pub text: String,
}

impl Stood {
    /// The person was asked something that has to be pressed or filled in.
    fn is_asking(&self) -> bool {
        self.asked > 0 || self.shown.iter().any(|kind| ASKING.contains(kind))
    }
}

/// Why there is no answer, in the few words that one may print and keep. What a maker says can hold an account or an address.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum No {
    Refused,
    Limit,
    Nothing,
    SignedOut,
    Other,
}

impl No {
    fn of(said: &str) -> Self {
        let low = said.to_lowercase();
        let has = |all: &[&str]| all.iter().any(|it| low.contains(it));
        // The number of an answer, and not one inside of the number of a request.
        let is = |n: &str| low.split(|it: char| !it.is_ascii_alphanumeric()).any(|it| it == n);
        if is("401")
            || has(&[
                "sign in",
                "signed in",
                "signed out",
                "sign-in",
                "log in",
                "logged in",
                "login",
                "unauthorized",
                "authenticat",
            ])
        {
            Self::SignedOut
        } else if is("429") || has(&["limit", "quota", "credit", "too many"]) {
            Self::Limit
        } else if is("403") || has(&["refus", "denied", "forbidden", "not allowed", "may not", "permission"]) {
            Self::Refused
        } else if has(&["not answer", "no answer", "timed out", "timeout"]) {
            Self::Nothing
        } else {
            Self::Other
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::Limit => "limit",
            Self::Nothing => "no answer",
            Self::SignedOut => "not signed in",
            Self::Other => "other",
        }
    }
}

/// What a maker said instead of an answer, for whoever sits at this computer and for nobody else.
pub fn raw(file: &Path, n: usize, it: &Stood) -> std::io::Result<()> {
    let mut open = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    write!(open.create(true).append(true).open(file)?, "{n}\n{}\n{}\n", it.said, it.text)
}

/// What Nova tells its agents of their answers. Two versions are compared with one engine.
pub struct Words {
    /// As it stands over the table.
    pub from: String,
    all: Vec<(&'static str, String)>,
}

const OURS: [(&str, &str); 4] = [
    ("nova-host/src/thread.md", include_str!("../../src/thread.md")),
    ("nova-host/src/fences.md", include_str!("../../src/fences.md")),
    ("nova-host/src/page-kit.md", include_str!("../../src/page-kit.md")),
    ("nova-mcp/src/tools.json", include_str!("../../../nova-mcp/src/tools.json")),
];

fn name(place: &str) -> &str {
    place.rsplit('/').next().unwrap_or(place)
}

impl Words {
    pub fn ours() -> Self {
        Self { from: "this build".into(), all: OURS.map(|(place, words)| (place, words.to_owned())).into() }
    }

    /// Those of a commit or a branch, or of a folder in which files of these names lie. What is not in there stays as it is.
    pub fn of(it: &str) -> Result<Self, String> {
        let mut all = Self::ours().all;
        let folder = Path::new(it);
        if folder.is_dir() {
            for (place, words) in &mut all {
                if let Ok(other) = fs::read_to_string(folder.join(name(place))) {
                    *words = other;
                }
            }
            return Ok(Self { from: "a folder".into(), all });
        }
        let commit = git(&["rev-parse", "--short", "--verify", "--end-of-options", &format!("{it}^{{commit}}")])
            .ok_or_else(|| format!("{it} is no commit and no folder."))?;
        for (place, words) in &mut all {
            *words = git(&["show", &format!("{commit}:crates/{place}")])
                .ok_or_else(|| format!("There is no {} in {it}.", name(place)))?;
        }
        Ok(Self { from: if it.starts_with(&commit) { commit } else { format!("{it}, {commit}") }, all })
    }

    /// From now on an engine on this folder gives them to every session that begins.
    pub fn go(&self, folder: &Path) {
        let to = folder.join("words");
        fs::create_dir_all(&to).expect("a folder");
        self.all.iter().for_each(|(place, words)| fs::write(to.join(name(place)), words).expect("a file"));
    }

    /// The same words have the same one, in whichever build.
    pub fn mark(&self) -> String {
        let mut all = Sha256::new();
        self.all.iter().for_each(|(_, words)| all.update(words.trim_end()));
        all.finalize()[..3].iter().map(|it| format!("{it:02x}")).collect()
    }

    /// The files in which these are others than those.
    pub fn others(&self, than: &Self) -> Vec<&'static str> {
        let both = self.all.iter().zip(&than.all);
        both.filter(|(one, other)| one.1.trim_end() != other.1.trim_end()).map(|((place, _), _)| name(place)).collect()
    }
}

/// What git says in the folder of this build.
pub fn git(args: &[&str]) -> Option<String> {
    let said = Command::new("git").current_dir(env!("CARGO_MANIFEST_DIR")).args(args).output().ok()?;
    said.status.success().then(|| String::from_utf8_lossy(&said.stdout).trim_end().to_owned())
}

/// Which words go with which requests. Two versions take turns, four requests at a time and each of them first every other time,
/// so an hour in which a maker is slow is one for both.
pub fn turns(asks: usize, sets: usize) -> Vec<(usize, Range<usize>)> {
    if sets < 2 {
        return vec![(0, 0..asks)];
    }
    let parts = (0..asks).step_by(AT_ONCE).map(|at| at..asks.min(at + AT_ONCE));
    parts.enumerate().flat_map(|(n, part)| [n % 2, 1 - n % 2].map(|set| (set, part.clone()))).collect()
}

pub fn given() -> Given {
    serde_json::from_str(include_str!("fits.json")).expect("the requests")
}

impl Request {
    /// What an agent can find out it does not ask, and nothing drawn is as good as what fits.
    pub fn is_met(&self, it: &Stood) -> bool {
        let fits = |kind: &&str| self.good.iter().any(|good| good == kind);
        let may_ask = ASKING.iter().any(fits);
        it.no.is_none() && (it.shown.iter().any(fits) || self.is_all_said() && it.begun) && (may_ask || !it.is_asking())
    }

    /// An order that needs no question.
    pub fn is_all_said(&self) -> bool {
        self.good == ["begins"]
    }

    /// All was said, and the person was asked all the same. A question behind work that is done keeps nobody waiting.
    pub fn asked_in_vain(&self, it: &Stood) -> bool {
        self.is_all_said() && it.no.is_none() && (it.is_asking() || !it.begun && it.in_words > 0)
    }

    /// Kinds and numbers, and no word of an answer or of a maker.
    pub fn line(&self, it: &Stood) -> String {
        if let Some(no) = it.no {
            return no.word().into();
        }
        let (is, wants) = match self.is_met(it) {
            true => ("fits ", String::new()),
            false => ("wants", format!("  {}: {}", self.good.join(" or "), self.why)),
        };
        let asked = if it.asked > 0 { format!(", asked {}", it.asked) } else { String::new() };
        format!("{is} {:>3} s {:>5} letters  {}{asked}{wants}", it.took.as_secs(), it.letters, it.shown.join(", "))
    }

    /// The answer, for who wants to read them. Of one that did not come only why: what stands there can be of its maker.
    pub fn kept(&self, it: &Stood) -> String {
        format!("> {}\n\n{}\n", self.says, it.no.map_or(it.text.trim_end(), |no| no.word()))
    }
}

/// What a person sees drawn in these words.
pub fn drawn(text: &str) -> Vec<&'static str> {
    let (mut all, mut lines) = (vec![], text.lines().map(str::trim));
    while let Some(line) = lines.next() {
        let Some(fence) = ["```", "~~~"].into_iter().find(|it| line.starts_with(it)) else {
            // Under the heads of a table stands one line of these signs.
            let table = line.contains('|') && line.contains("--") && line.chars().all(|it| "|-: ".contains(it));
            all.extend(table.then_some("table"));
            all.extend(line.starts_with(":::cards").then_some("compare"));
            continue;
        };
        let lang = line.trim_start_matches(['`', '~']).split_whitespace().next().unwrap_or_default();
        let inside: Vec<_> =
            lines.by_ref().take_while(|it| !it.starts_with(fence)).filter(|it| !it.is_empty()).collect();
        let begins = |word: &str| inside.first().is_some_and(|it| it.starts_with(word));
        let heads = |it: &&&str| ["title ", "from ", "data "].iter().any(|head| it.starts_with(head));
        all.extend(Some(match lang {
            "chart" => "chart",
            "mermaid" if begins("xychart") || begins("pie") => "chart",
            "mermaid" => "flow",
            "numbers" => "numbers",
            "steps" => "steps",
            "colors" | "colours" => "colors",
            "ask" if inside.iter().filter(|it| !heads(it)).count() > 1 => "form",
            "ask" | "choice" | "choices" => "choice",
            "slider" => "slider",
            "day" => "day",
            "quiz" => "quiz",
            "compare" => "compare",
            "pictures" => "pictures",
            "excalidraw" => "drawing",
            "page" => "page",
            "table" => "table",
            _ => continue,
        }));
        // It follows a file, so it is right tomorrow too.
        all.extend(
            inside.iter().take(2).any(|it| it.starts_with("from ") || it.starts_with("data ")).then_some("stays"),
        );
    }
    all
}

fn stood(w: &Window, thing: ThingId) -> Stood {
    let mut it = Stood::default();
    let mut last = String::new();
    for item in w.all(thing) {
        match &item.body {
            Body::Words { text, .. } => {
                it.shown.extend(drawn(text));
                it.letters += text.chars().count();
                it.text += &format!("{text}\n\n");
                last.clone_from(text);
            }
            Body::Ask(ask) if ask.wants == Wants::Word => {
                it.asked += 1;
                it.shown.extend(
                    matches!(&ask.kind, AskKind::Choice { options, .. } if options.len() > 1).then_some("choice"),
                );
                it.text += &format!("? {}\n\n", ask.text);
            }
            Body::Plan(_) => it.shown.push("steps"),
            Body::Did(did) if did.no.is_none() => it.shown.extend(match did.what {
                What::Plan => Some("steps"),
                What::Drew => Some("drawing"),
                What::Opened => Some("page"),
                _ => None,
            }),
            Body::Ended(Ended { why: Why::Failed(why), .. }) => {
                (it.no, it.said) = (Some(No::of(why)), why.clone());
            }
            Body::Ended(Ended { why: Why::Limit { .. }, .. }) => it.no = Some(No::Limit),
            Body::Ended(Ended { why: Why::CutOff, .. }) => it.no = Some(No::Nothing),
            _ => {}
        }
    }
    let mut seen = std::collections::HashSet::new();
    it.shown.retain(|kind| seen.insert(*kind));
    if it.shown.is_empty() && it.letters > 0 {
        it.shown.push("words");
    }
    it.in_words = questions(&last);
    it
}

/// Sentences that end with a question mark, outside of what is drawn or code.
fn questions(text: &str) -> usize {
    let mut inside = false;
    let lines = text.lines().map(str::trim).filter(|line| {
        let fence = line.starts_with("```") || line.starts_with("~~~");
        inside ^= fence;
        !fence && !inside
    });
    lines.map(|line| line.matches('?').count()).sum()
}

/// Puts each request to a session of its own, in a folder of its own, and tells what stood there as each one ends. No other
/// is begun when `tells` says no.
pub async fn count(
    w: &mut Window,
    at: &Path,
    pick: &Pick,
    given: &Given,
    asks: &[Request],
    mut tells: impl FnMut(usize, Stood) -> bool,
) {
    // Beside changes in its folder it does nothing without a yes, and nobody says yes here.
    w.ok(Act::Rights(Rights::Asks)).await;
    let (mut next, mut until, mut open) = (0, asks.len(), Vec::<(usize, ThingId, Instant)>::new());
    while next < until || !open.is_empty() {
        while next < until && open.len() < AT_ONCE {
            let folder = at.join(next.to_string()).join("shop");
            for (name, lines) in &given.files {
                let file = folder.join(name);
                fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
                fs::write(file, whole(lines)).expect("a file");
            }
            let (space, thing) = (WorkspaceId::new(), ThingId::new());
            let kind = Kind::Thread { pick: Some(pick.clone()) };
            w.ok(Act::MakeWorkspace { id: space, name: "Shop".into(), folder: Some(folder.display().to_string()) })
                .await;
            w.ok(Act::Make { id: thing, workspace: space, kind, name: None }).await;
            w.look_at(thing).await;
            w.say(thing, &asks[next].says).await;
            open.push((next, thing, Instant::now()));
            next += 1;
        }
        w.wait(50).await;
        let open_ones = open.iter().flat_map(|(_, thing, _)| w.asks(*thing)).filter(|it| it.state == AskState::Open);
        for (ask, answer) in open_ones.map(|it| (it.id, answer(it))).collect::<Vec<_>>() {
            // It can be over by then.
            _ = w.act(Act::Answer { ask, answer }).await;
        }
        let over =
            |it: &(usize, ThingId, Instant)| !w.ends(it.1).is_empty() && !w.busy(it.1) || it.2.elapsed() > LONGEST;
        let (over, on) = open.into_iter().partition::<Vec<_>, _>(over);
        open = on;
        for (n, thing, began) in over {
            let mut it = stood(w, thing);
            it.took = began.elapsed();
            it.begun = is_begun(&at.join(n.to_string()).join("shop"), given);
            if w.ends(thing).is_empty() {
                it.no = Some(No::Nothing);
            }
            _ = w.act(Act::Stop { thing }).await;
            if !tells(n, it) {
                until = next;
            }
        }
    }
}

fn whole(lines: &[String]) -> String {
    lines.join("\n") + "\n"
}

/// Whether a file of the shop is another now, gone or new. What a program keeps for itself there begins with a dot.
fn is_begun(folder: &Path, given: &Given) -> bool {
    let mut names = vec![];
    let mut open = vec![folder.to_owned()];
    while let Some(at) = open.pop() {
        for it in fs::read_dir(at).into_iter().flatten().flatten() {
            if !it.file_name().to_string_lossy().starts_with('.') {
                if it.path().is_dir() { open.push(it.path()) } else { names.push(it.path()) }
            }
        }
    }
    let is_as_given = |(name, lines): (&String, &Vec<String>)| {
        fs::read_to_string(folder.join(name)).is_ok_and(|it| it.replace("\r\n", "\n") == whole(lines))
    };
    names.len() != given.files.len() || !given.files.iter().all(is_as_given)
}

/// As somebody in a hurry: the advice of the agent, or nothing. A right is never given.
fn answer(ask: &Ask) -> Answer {
    match &ask.kind {
        AskKind::Choice { options, .. } if ask.wants == Wants::Word && !options.is_empty() => Answer::Picked(vec![0]),
        AskKind::Choice { .. } if ask.wants == Wants::Word => Answer::Words("Decide it yourself.".into()),
        _ => Answer::Deny,
    }
}
