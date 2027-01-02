//! An agent's hand on a page. Its asks come from the engine, the page answers them, and the person sees who has it and
//! takes it back with one press.

use std::time::Duration;

use nova_desk::words;
use nova_model::{Mark, Ms, PageAnswer, PageAsk, PageWant, SignsIn, ThingId, Up, WENT_ON, Yours, place_of};
use nova_pages::{Answer, Ask, End, Holder, Pages, Want, site_of};
use stencil_ui::{Document, NodeId, ui};
use uuid::Uuid;

use super::{extensions, is_agents, page, page_mut, seen, signed, web};
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;
use crate::talk::sees;

/// The one pill over what an agent uses, here and on a lent window.
const USES: &str = "Nova is using this page";
/// The same where it is signed in as the person.
const AS_YOU: &str = "Nova is using this page with your account";
const TAKE: &str = "Take over";
/// In place of the number of a program: Nova signs in there, and none runs.
const SIGNS_IN: u64 = 0;
/// Said of a page that the person took.
const YOURS: &str = "You're in control. The agent is paused.";

/// Who works on a page, until the turn in which it did is over, or the person gave back what they took.
pub struct Hand {
    pub by: ThingId,
    pub since: Ms,
    /// When the person had last said something to it, before the page was theirs.
    spoke: Option<Ms>,
    /// Its talk is in sight.
    followed: bool,
    /// Why only the person can go on.
    pub turn: Option<String>,
    /// Where its pointer is in the page's own points, and how often it pressed.
    pub at: Option<[f64; 2]>,
    pub presses: u32,
}

impl Hand {
    pub fn new(by: Uuid, spoke: Option<Ms>) -> Self {
        Self { by: ThingId(by), since: crate::nova::now(), spoke, followed: false, turn: None, at: None, presses: 0 }
    }
}

fn take(nova: &mut Nova, thing: ThingId) {
    #[cfg(test)]
    web(nova).did(thing, "take");
    seen(nova).with(thing, Pages::take);
}

pub fn spoke(nova: &Nova, thread: ThingId) -> Option<Ms> {
    nova.desk.thing(thread)?.spoke
}

fn works(nova: &Nova, thread: ThingId) -> bool {
    nova.desk.thing(thread).is_some_and(|t| matches!(t.mark, Mark::Working { .. } | Mark::Asks))
}

/// An agent wants something of a page. Only of one that is an agent's, whatever the engine thinks. One of the person it may
/// read where it was when they named it, and it does not keep it.
pub fn asked(nova: &mut Nova, ask: PageAsk) {
    let PageAsk { id, page, by, limit, want, given, person, alone, signs_in: signs } = ask;
    let person = person || alone.as_ref().is_some_and(|it| it.person);
    signed::follows(nova);
    #[cfg(test)]
    if let Some(site) = super::page(nova, page).and_then(|it| site_of(&it.address))
        && seen(nova).doors.contains(&site)
    {
        use nova_pages::Agents;
        let signs_in = match &want {
            PageWant::Run { program, .. } if program.contains("signIn()") => {
                let wants_in = signed::wants_in(nova, page).ok();
                Some(PageAnswer { text: "Stopped here to sign in.".into(), wants_in, ..Default::default() })
            }
            _ if signs.is_some() && seen(nova).signed.hello_stands.is_some() => {
                return signed::says_where(nova, page);
            }
            _ if signs.is_some() => {
                Some(PageAnswer { ok: true, text: "You are signed in.".into(), signed_in: true, ..Default::default() })
            }
            _ => None,
        };
        if let Some(answer) = signs_in {
            return nova.ask(page, Up::Paged { id, answer });
        }
        let may = person.then(|| signed::may_be(nova, by, &site));
        let text = match may {
            Some(Agents::May) => "2 loaves for you",
            Some(Agents::Ask) => "",
            Some(Agents::Never) | None => "Loaves for nobody",
        };
        // As the page does it where nobody sits: a press that goes further is not done.
        let left = alone.is_some().then(|| match &want {
            PageWant::Run { program, .. } => program.split_once("press(\"").and_then(|(_, it)| it.split_once('"')),
            PageWant::Look => None,
        });
        let left = left.flatten().map(|(what, _)| nova_model::Undone {
            does: "Click".into(),
            what: what.into(),
            site: site.clone(),
        });
        let signed = (may == Some(Agents::Ask)).then_some(site);
        let ok = signed.is_none() && left.is_none();
        let answer = PageAnswer { ok, text: text.into(), signed, left, ..Default::default() };
        return nova.ask(page, Up::Paged { id, answer });
    }
    // Its agent waits for it, so it does not wait for others.
    if super::page(nova, page).is_some_and(|it| it.begun.is_none()) {
        super::opens(nova, page, false);
    }
    let at = seen(nova).id(page).filter(|_| is_agents(nova, page) || want == PageWant::Look);
    if at.is_some() && !is_given(nova, page, &given) {
        return nova.ask(page, Up::Paged { id, answer: went_on() });
    }
    if is_agents(nova, page) {
        seen(nova).with(page, |pages, at| pages.person(at, by.0, person));
    }
    if let Some(SignsIn { origin, name, always }) = signs {
        let Some(at) = at else { return super::not_here(nova, page, id) };
        web(nova).asked.insert(id, (at, SIGNS_IN));
        return signed::signs_in_for(nova, signed::For { page, by, ask: id, limit }, (&origin, name), always);
    }
    // One is on its way there, and this program hears how it ends.
    if let Some(at) = at
        && signed::signs_in_still(nova, signed::For { page, by, ask: id, limit })
    {
        web(nova).asked.insert(id, (at, SIGNS_IN));
        return signed::says_how(nova, page);
    }
    let Some((pages, at)) = seen(nova).pages.clone().zip(at) else { return super::not_here(nova, page, id) };
    let want = match want {
        PageWant::Look => Want::Look { all: false, picture: true },
        PageWant::Run { program, folder } => Want::Run { program, folder: Some(folder.into()) },
    };
    let post = nova.post();
    let ask = Ask { by: by.0, want, limit: Duration::from_millis(limit.into()), alone };
    let run = pages.ask_run(at, ask, move |answer| {
        post.send(move |n| {
            if web(n).asked.remove(&id).is_some() {
                sees::does(n, by, String::new());
                if !is_agents(n, page)
                    && let Some(pages) = &seen(n).pages
                {
                    pages.leave(at, by.0);
                }
            }
            // They may have gone on while it was read.
            let wants = (answer.end == End::SignIn).then(|| signed::wants_in(n, page));
            let mut answer = if is_given(n, page, &given) { said(n, page, answer) } else { went_on() };
            match wants {
                Some(Ok(wants)) => answer.wants_in = Some(wants),
                Some(Err(why)) => answer.text = format!("{}\n{why}", answer.text).trim().into(),
                None => {}
            }
            n.ask(page, Up::Paged { id, answer });
        });
    });
    if let Some(run) = run {
        // An earlier reply waiting for the next frame must not give this page back.
        let asked = &mut web(nova).asked;
        asked.retain(|_, (other, _)| *other != at);
        asked.insert(id, (at, run));
    }
}

/// Whether an agent may read there now. The engine of the pages knows first where the person went.
fn is_given(nova: &Nova, thing: ThingId, given: &[String]) -> bool {
    let web = seen(nova);
    let now = web.pages.as_ref().zip(web.id(thing)).and_then(|(pages, id)| pages.at(id));
    let now = now.or_else(|| page(nova, thing).map(|it| it.address.clone()));
    is_agents(nova, thing) || now.is_some_and(|now| given.contains(&place_of(&now)))
}

fn went_on() -> PageAnswer {
    PageAnswer { ok: false, text: WENT_ON.into(), ..Default::default() }
}

pub(super) fn said(nova: &Nova, page: ThingId, it: Answer) -> PageAnswer {
    let signed = super::page(nova, page).filter(|_| it.end == End::Signed).and_then(|it| site_of(&it.address));
    // On a Mac no page of an agent has any.
    let extended = cfg!(windows) && signed.is_some() && extensions::any(nova);
    let text = [Some(it.text), it.now].into_iter().flatten().filter(|it| !it.is_empty()).collect::<Vec<_>>().join("\n");
    PageAnswer {
        ok: it.end == End::Done,
        text,
        pictures: it.pictures,
        seen: it.seen,
        sign_in: it.sign_in,
        signed,
        wants_in: None,
        signed_in: false,
        signs_in_still: false,
        tells: None,
        left: it.left,
        extended,
        set: None,
        drew: None,
        read: it.read,
    }
}

/// Whoever asked does not wait any more.
pub fn cut(nova: &mut Nova, id: Uuid) {
    let Some(&(at, run)) = seen(nova).asked.get(&id) else { return };
    // A late yes at Hello finds nothing to go on with.
    if run == SIGNS_IN {
        web(nova).asked.remove(&id);
        signed::signs_in_no_more(nova, id);
    }
    if let Some(pages) = &seen(nova).pages {
        if run == SIGNS_IN { pages.signs_in_no_more(at) } else { pages.cut_run(at, run) }
    }
}

/// Before each picture: a page is free again when the turn of its agent is over, and the engine knows which are alive.
pub fn turn(nova: &mut Nova) {
    let hands = seen(nova).open.iter().filter_map(|(thing, page)| Some((*thing, page.hand.as_ref()?)));
    let now: Vec<_> =
        hands.map(|(thing, hand)| (thing, hand.spoke, spoke(nova, hand.by), works(nova, hand.by))).collect();
    for (thing, was, spoke, works) in now {
        let Some(page) = page(nova, thing) else { continue };
        // Who has to sign in, or took it, keeps the page until they are done or say something to the agent themselves.
        // It can have another turn without that: by a helper, a routine, or a message that waited.
        if if waits(page) { works && spoke != was } else { !works } {
            free(nova, thing);
        } else if !waits(page)
            && spoke != was
            && let Some(hand) = page_mut(nova, thing).and_then(|p| p.hand.as_mut())
        {
            hand.spoke = spoke;
        }
        let followed = page_by(nova, thing).is_some_and(|by| sees::followed(nova, by));
        if self::page(nova, thing).and_then(|p| p.hand.as_ref()).is_some_and(|it| it.followed != followed) {
            seen(nova).with(thing, |pages, id| pages.follow(id, followed));
            #[cfg(test)]
            web(nova).did(thing, format_args!("follow {followed}"));
            page_mut(nova, thing).and_then(|p| p.hand.as_mut()).into_iter().for_each(|it| it.followed = followed);
        }
    }
    let mut alive: Vec<_> = seen(nova).open.iter().filter(|(_, p)| p.id.is_some()).map(|(thing, _)| *thing).collect();
    alive.sort();
    let of = |(page, it): (&ThingId, &super::Page)| {
        let hand = it.hand.as_ref().filter(|_| waits(it))?;
        Some(Yours { page: *page, by: hand.by, turn: hand.turn.clone() })
    };
    let mut yours: Vec<_> = seen(nova).open.iter().filter_map(of).collect();
    yours.sort_by_key(|it| it.page);
    super::tell_alive(nova, alive, yours);
}

/// Whose agent works there.
pub(super) fn page_by(nova: &Nova, thing: ThingId) -> Option<ThingId> {
    Some(page(nova, thing)?.hand.as_ref()?.by)
}

/// The page where this agent works, and the newest of several.
pub fn page_of(nova: &Nova, by: ThingId) -> Option<ThingId> {
    seen(nova)
        .open
        .iter()
        .filter(|(_, it)| it.hand.as_ref().is_some_and(|hand| hand.by == by))
        .map(|(thing, _)| *thing)
        .max()
}

/// Its agent waits until the person did something on a page.
pub fn waits_there(nova: &Nova, by: ThingId) -> bool {
    seen(nova).open.values().any(|it| waits(it) && it.hand.as_ref().is_some_and(|hand| hand.by == by))
}

/// Its agent said what only the person can do there, and waits.
pub(super) fn wants_me(page: &super::Page) -> bool {
    page.hand.as_ref().is_some_and(|h| h.turn.is_some())
}

/// The person has it, and the agent waits for them.
pub(super) fn waits(page: &super::Page) -> bool {
    page.held == Holder::Person || wants_me(page)
}

/// Nobody has it: an agent may work there.
fn free(nova: &mut Nova, thing: ThingId) {
    signed::was_heard(nova, thing);
    seen(nova).with(thing, Pages::give_back);
    page_mut(nova, thing).into_iter().for_each(|p| p.hand = None);
}

/// The person is done there, and the agent hears it.
pub(super) fn let_go_on(nova: &mut Nova, thing: ThingId) {
    let by = page(nova, thing).and_then(|p| p.hand.as_ref()).map(|h| h.by);
    free(nova, thing);
    if let Some(by) = by {
        nova.act(|d| d.go_on(by, words::GO_ON));
    }
}

pub(super) fn agent_has(page: &super::Page) -> bool {
    matches!(page.held, Holder::Agent(_))
}

/// The agent's pointer on the page while it works there, and one pill for who has the page.
pub fn frame(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let it = page(nova, thing).filter(|p| p.hand.is_some());
    let has = it.is_some_and(agent_has);
    let turn = it.and_then(|p| p.hand.as_ref()?.turn.as_deref());
    let uses = if it.is_some_and(|p| p.as_person) { AS_YOU } else { USES };
    let says = if has { uses } else { turn.unwrap_or(YOURS) };
    let pointer = it.filter(|_| has).and_then(|p| {
        let hand = p.hand.as_ref()?;
        let [x, y] = hand.at?.map(|v| v * p.zoom);
        Some((format!("transform: translate({x:.1}px, {y:.1}px)"), hand.presses))
    });
    ui!(retain doc, at =>
        <div class="page-hand">
            if let Some((place, presses)) = &pointer {
                <div class="page-agent" style={place.clone()} aria-hidden="true">
                    for n in [*presses], key = n { <i class="page-agent-tip" class:presses={n > 0}><i:hand/></i> }
                    <span>"Nova"</span>
                </div>
            }
            if it.is_some() {
                <div class="page-foot">
                <div class="glass floats page-yours" role="status" aria-label={says}>
                    if turn.is_some() && !has { <i class="needs"><i:asks/></i> }
                    <p>{says}</p>
                    if has {
                        <button class="act main page-take" on:click={press(move |n| take(n, thing))}>{TAKE}</button>
                    } else {
                        <button class="act main page-take" on:click={press(move |n| let_go_on(n, thing))}>"Resume"</button>
                    }
                </div>
                </div>
            }
        </div>
    )
}
