//! What the person added on another of their computers comes over with one press. On the page of that computer: first all of
//! it by kind, what each one is and what it may do, then the one yes. Which can come, and what came, is `nova_desk::carry`.

use nova_desk::carry::{Carrying, Head, Is, Line, Under};
use nova_desk::words::and;
use nova_model::carry::{Carried, Carries};
use nova_model::servers::Reach;
use stencil_ui::{Document, NodeId, ui};

use crate::nova::Nova;
use crate::pages::extensions;
use crate::press::press;
use crate::signs;
use crate::start::Icon;
use crate::unroll::rolls;

/// With more than this each kind is one line with the names, so that all of it and the one press are in one sight.
const FEW: usize = 8;

/// The line that is open, and the kinds that the person opened or folded.
#[derive(Default)]
pub struct Opened(Option<(Carries, String)>, Vec<Head>);

fn looks(nova: &mut Nova, road: &str) {
    *nova.my::<Opened>() = Opened::default();
    let fits = extensions::fits(nova);
    nova.desk.carry_from(road, fits);
}

fn brings(nova: &mut Nova) {
    *nova.my::<Opened>() = Opened::default();
    let all = nova.desk.carry_bring();
    let is_off = |name: &str| {
        let mut lines = nova.desk.carrying().map(Carrying::lines).unwrap_or_default().iter();
        lines.any(|it| it.it.kind == Carries::Extension && it.it.name == name && it.it.off)
    };
    let all = all.into_iter().map(|name| (!is_off(&name), name)).map(|(on, name)| (name, on)).collect();
    extensions::brings(nova, all);
}

fn goes(nova: &mut Nova, road: &str) {
    let all = nova.desk.carry_back(road);
    extensions::takes(nova, &all);
}

/// On the page of another computer of the person. A guest has none of these pages, and a phone has nothing to bring.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, computer: usize, road: &str) -> NodeId {
    let d = &nova.desk;
    let there = d.absent(computer).is_none();
    let now = d.carrying().filter(|it| it.road == road);
    let came = d.carried(road).filter(|_| now.is_none());
    let (from, back) = (road.to_owned(), road.to_owned());
    let nick = d.nick(computer);
    ui!(retain doc, at =>
        <div class="carry">
            if now.is_none() && (there || came.is_some()) {
                <div class="centre-ways">
                    if there { <button data-does="carry" class="act" on:click={press(move |n| looks(n, &from))}>{format!("Bring over from {nick}")}</button> }
                    if let Some(came) = came { <button data-does="carry-back" class="act bare" on:click={press(move |n| goes(n, &back))}>{again(came)}</button> }
                </div>
            }
            {|doc: &mut Document, at| rolls(doc, at, now.is_some(), |doc, at| match now {
                Some(now) => list(doc, at, nova, now),
                None => at,
            })}
        </div>
    )
}

fn again(came: usize) -> String {
    if came == 1 { "Take it away again".into() } else { format!("Take the {came} away again") }
}

/// What stands over the list: what there is, or how far it is.
fn says(it: &Carrying) -> String {
    let missing: usize = it.heads().iter().map(|it| it.missing).sum();
    match &it.is {
        Is::Looks => format!("Looks at {}", it.from),
        Is::No(why) => why.clone(),
        Is::There if it.lines().is_empty() => format!("All that you added on {} is here, too", it.from),
        Is::There if missing == 0 => format!("Nothing more can come from {}", it.from),
        Is::There => format!("{missing} on {} {} missing here", it.from, if missing == 1 { "is" } else { "are" }),
        Is::Comes => format!("Brings {} over from {}", it.ticked(), it.from),
        Is::Came if it.failed() == 0 => format!("{} came over from {}", it.came(), it.from),
        Is::Came => format!("{} came over from {}, {} did not", it.came(), it.from, it.failed()),
    }
}

/// The list has all that will stand in it.
struct Whole(bool);

fn list(doc: &mut Document, at: NodeId, nova: &Nova, it: &Carrying) -> NodeId {
    let heads = it.heads();
    let (again_at, back) = (it.road.clone(), it.road.clone());
    let many = it.ticked();
    let came = nova.desk.carried(&it.road).filter(|_| it.is == Is::Came && it.came() > 0);
    let waits = matches!(it.is, Is::Looks | Is::Comes);
    let node = ui!(retain doc, at =>
        <div class="carry-list" role="group" aria-label={format!("From {}", it.from)}>
            <div class="carry-top">
                if waits { <span class="carry-waits">{|doc: &mut Document, at| signs::waits(doc, at)}</span> }
                <p class="carry-says digits" role="status">{says(it)}</p>
            </div>
            for under in heads.iter(), key = under.head.says() {
                <div>{|doc: &mut Document, at| kind(doc, at, nova, it, under)}</div>
            }
            <div class="centre-ways carry-ends">
                if it.is == Is::There && heads.iter().any(|it| it.missing > 0) {
                    <button id="carry-yes" class="act main digits" disabled={many == 0} on:click={press(brings)}>{if many == 1 { "Bring it over".into() } else { format!("Bring {many} over") }}</button>
                }
                if matches!(it.is, Is::No(_)) { <button id="carry-looks" class="act" on:click={press(move |n| looks(n, &again_at))}>"Look again"</button> }
                if it.is != Is::Comes {
                    <button id="carry-shut" class="act" class:bare={it.is == Is::There} on:click={press(|n| n.desk.carry_shut())}>{if it.is == Is::There && many > 0 { "Not now" } else { "Close" }}</button>
                }
                if let Some(came) = came { <button id="carry-back" class="act bare" on:click={press(move |n| goes(n, &back))}>{again(came)}</button> }
            </div>
        </div>
    );
    // It came from the other computer after the press. All of it comes into sight, with the one yes at its end.
    let whole = it.is == Is::There;
    if whole && !doc.state::<Whole>(node).is_some_and(|it| it.0) {
        crate::unroll::keeps(doc, node);
    }
    doc.set_state(node, Whole(whole));
    node
}

/// How a box to tick stands: all of them, some, or none.
fn stands(ticked: usize, all: usize) -> &'static str {
    match ticked {
        0 => "false",
        _ if ticked < all => "mixed",
        _ => "true",
    }
}

fn turns(nova: &mut Nova, head: Head) {
    let all = &mut nova.my::<Opened>().1;
    match all.iter().position(|it| *it == head) {
        Some(at) => _ = all.remove(at),
        None => all.push(head),
    }
}

fn kind(doc: &mut Document, at: NodeId, nova: &Nova, now: &Carrying, under: &Under) -> NodeId {
    let head = under.head;
    let of = |is: fn(&Line) -> bool| under.lines.iter().filter(|it| is(it)).count();
    let on = stands(of(|it| it.ticked), under.missing);
    let (came, failed) = (of(|it| matches!(it.came, Some(Ok(())))), of(|it| matches!(it.came, Some(Err(_)))));
    // Of what did not come one sees at once why.
    let opens = now.lines().len() <= FEW || failed > 0;
    let open = opens != nova.see::<Opened>().1.contains(&head);
    let counts = match under.missing {
        _ if now.is == Is::Came && failed > 0 => format!("{came} came over, {failed} did not"),
        _ if now.is == Is::Came => format!("{came} came over"),
        0 => "None missing here".into(),
        many => format!("{many} missing here"),
    };
    let names = under.says();
    ui!(retain doc, at =>
        <div class="carry-kind" role="group" aria-label={head.says()}>
            <div class="carry-line">
                if now.is == Is::There && under.missing > 0 {
                    <button id={format!("carry-all-{}", head.says())} class="carry-tick" role="checkbox" aria-checked={on} aria-label={format!("All {}", head.says().to_lowercase())}
                        on:click={press(move |n| n.desk.carry_tick_all(head))}>{|doc: &mut Document, at| tick(doc, at, on)}</button>
                } else if now.is == Is::Came && came > 0 && failed == 0 {
                    <i class="carry-tick came"><i:{Icon::Check12} class="small"/></i>
                } else { <i class="carry-tick"></i> }
                <button id={format!("carry-{}", head.says())} class="carry-name carry-head" aria-expanded={open.to_string()} on:click={press(move |n| turns(n, head))}>
                    <b>{head.says()}<span class="digits">{counts}</span></b>
                    if !open && !names.is_empty() { <span>{names}</span> }
                </button>
            </div>
            {|doc: &mut Document, at| rolls(doc, at, open, |doc, at| ui!(retain doc, at =>
                <div class="carry-lines">
                    for line in under.lines.iter(), key = format!("{:?}-{}", line.it.kind, line.it.key) {
                        <div>{|doc: &mut Document, at| one(doc, at, nova, now, line)}</div>
                    }
                </div>
            ))}
        </div>
    )
}

fn tick(doc: &mut Document, at: NodeId, on: &str) -> NodeId {
    ui!(retain doc, at => <i class="carry-box" class:on={on != "false"}>if on == "true" { <i:{Icon::Check12} class="small"/> } else if on == "mixed" { <b></b> }</i>)
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, now: &Carrying, line: &Line) -> NodeId {
    let it = &line.it;
    let whole = (it.kind, it.key.clone());
    let open = nova.see::<Opened>().0.as_ref() == Some(&whole);
    let says = nova.desk.carry_says(line);
    let (kind, key) = whole.clone();
    let about = about(it, line.can());
    let opens = !about.is_empty();
    let on = stands(line.ticked.into(), 1);
    ui!(retain doc, at =>
        <div class="carry-one" class:stays={!line.can()} data-kind={format!("{kind:?}")}>
            <div class="carry-line">
                if let Some(came) = &line.came {
                    <i class="carry-tick" class:came={came.is_ok()} class:needs={came.is_err()}><i:{if came.is_ok() { Icon::Check12 } else { Icon::X12 }} class="small"/></i>
                } else if line.ticked && now.is == Is::Comes {
                    <i class="carry-tick">{|doc: &mut Document, at| signs::waits(doc, at)}</i>
                } else if line.can() && now.is == Is::There {
                    <button class="carry-tick" role="checkbox" aria-checked={on} aria-label={it.name.clone()} on:click={press(move |n| n.desk.carry_tick(kind, &key))}>{|doc: &mut Document, at| tick(doc, at, on)}</button>
                } else { <i class="carry-tick"></i> }
                <button class="carry-name" disabled={!opens} aria-expanded={open.to_string()} on:click={press(move |n| n.my::<Opened>().0 = (!open).then(|| whole.clone()))}>
                    <b class:fades={!open}>{it.name.clone()}</b>
                    if !says.is_empty() { <span class:fades={!open && line.can()}>{says}</span> }
                </button>
            </div>
            {|doc: &mut Document, at| rolls(doc, at, open && opens, |doc, at| ui!(retain doc, at =>
                <div class="carry-about">for (n, words) in about.iter().enumerate(), key = n { <p>{words.clone()}</p> }</div>
            ))}
        </div>
    )
}

/// What it is, where it came from, and what it may do: before the person says yes.
fn about(it: &Carried, can: bool) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    all.extend((!it.about.is_empty()).then(|| it.about.clone()));
    all.extend((!it.from.is_empty()).then(|| format!("From {}", it.from)));
    // Of a plugin `does` says it already.
    for starts in it.starts.iter().filter(|_| it.kind == Carries::Service) {
        all.push(match starts {
            Reach::Program { command, args } => {
                format!("Starts {}", [command].into_iter().chain(args).cloned().collect::<Vec<_>>().join(" "))
            }
            Reach::Address(url) => format!("Asks {url}"),
        });
    }
    all.extend(it.does.iter().cloned());
    if !it.wants.is_empty() {
        all.push(format!("Needs {}. The key stays where it is, and you add it here", and(it.wants.clone())));
    }
    if it.signs_in && can {
        all.push("You sign in to it on each computer".into());
    }
    if it.off {
        all.push("It is off there, and comes switched off".into());
    }
    all
}
