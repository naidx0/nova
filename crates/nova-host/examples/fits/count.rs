//! What stands in an answer, and whether it fits. `tests/fits.rs` looks after it, with the pretended agent.

use crate::desk::Window;
use nova_model::{tools::What, *};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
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
    /// One of these fits. `words`: a sentence, and nothing drawn.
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
    pub letters: usize,
    pub took: Duration,
    /// Why there is no answer.
    pub no: Option<String>,
    pub text: String,
}

pub fn given() -> Given {
    serde_json::from_str(include_str!("fits.json")).expect("the requests")
}

impl Request {
    /// What an agent can find out it does not ask, and nothing drawn is as good as what fits.
    pub fn is_met(&self, it: &Stood) -> bool {
        let fits = |kind: &&str| self.good.iter().any(|good| good == kind);
        let may_ask = ASKING.iter().any(fits);
        it.no.is_none()
            && it.shown.iter().any(fits)
            && (may_ask || it.asked == 0 && !it.shown.iter().any(|kind| ASKING.contains(kind)))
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
            Body::Ended(Ended { why: Why::Failed(why), .. }) => it.no = Some(why.clone()),
            Body::Ended(Ended { why: Why::Limit { .. }, .. }) => {
                it.no = Some("the limit of the plan is reached".into())
            }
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
            let folder = at.join(format!("{next}")).join("shop");
            for (name, lines) in &given.files {
                let file = folder.join(name);
                fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
                fs::write(file, lines.join("\n") + "\n").expect("a file");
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
            if w.ends(thing).is_empty() {
                it.no = Some(format!("no end after {} s", LONGEST.as_secs()));
            }
            _ = w.act(Act::Stop { thing }).await;
            if !tells(n, it) {
                until = next;
            }
        }
    }
}

/// As somebody in a hurry: the advice of the agent, or nothing. A right is never given.
fn answer(ask: &Ask) -> Answer {
    match &ask.kind {
        AskKind::Choice { options, .. } if ask.wants == Wants::Word && !options.is_empty() => Answer::Picked(vec![0]),
        AskKind::Choice { .. } if ask.wants == Wants::Word => Answer::Words("Decide it yourself.".into()),
        _ => Answer::Deny,
    }
}
