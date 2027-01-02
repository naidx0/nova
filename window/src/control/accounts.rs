//! Which of several sign-ins an agent uses: a small clear glass at what was pressed, over the settings too. A press on
//! another one changes it, and nothing else ever does.

use nova_desk::{
    Desk, HERE, Reach, Show,
    accounts::{Other, Row},
    connected::here,
    known::{self as programs, known},
};
use nova_model::{Account, DoAccount, Pick, ThingId, account_folder, health::Part, of_account};
use std::{path::PathBuf, rc::Rc};
use stencil_kit::MenuItem;
use stencil_ui::{Document, NodeId, ui};

use super::row::Entry;
use crate::areas::Area;
use crate::first;
use crate::float::Under;
use crate::marks;
use crate::news::News;
use crate::nova::Nova;
use crate::press::hand;
use crate::press::{focus, in_groups, item, press};
use crate::start::Icon;

pub const NAME: &str = "Accounts";
pub const SWITCH: &str = "Switch account";
pub const ANOTHER: &str = "Sign in with another account";
/// Where another agent goes on, and what stands over several of them.
pub const GO_ON: &str = "Continue with";
/// Who goes on then, behind the dots of a plan.
pub const USED_UP: &str = "When this plan reaches its limit";
/// The line to tick.
const EACH_TIME: &str = "Each time this plan reaches its limit";
/// Of an agent whose program keeps one sign-in, everywhere.
pub const CHANGE: &str = "Change account";
/// As `.accounts` in control.css.
pub const WIDE: f32 = 340.0;
const WORDS: &str = "account-name";

/// The one that gets another name now.
#[derive(Default)]
struct Names(Option<String>);

/// The person wants it for each time, and has not chosen yet with whom.
#[derive(Default)]
struct Each(bool);

/// `at`: the computer. `thing`: pressed at the limit of this session, so its task goes on with the one that is chosen.
pub fn open(nova: &mut Nova, at: usize, agent: String, under: Under, thing: Option<ThingId>) {
    shows(nova, at, agent, under, thing, true);
}

/// The same with the other agents alone.
pub fn open_others(nova: &mut Nova, at: usize, agent: String, under: Under, thing: Option<ThingId>) {
    shows(nova, at, agent, under, thing, false);
}

fn shows(nova: &mut Nova, at: usize, agent: String, under: Under, thing: Option<ThingId>, accounts: bool) {
    nova.my::<Names>().0 = None;
    nova.my::<Each>().0 = false;
    nova.act(|d| {
        d.wall(super::wall());
        d.look_at_accounts(at, &agent);
    });
    nova.sheet_over(under, if accounts { NAME } else { GO_ON }, move |_, node, _| {
        Box::new(Glass { node, at, agent: agent.clone(), accounts, thing, first: true, named: None })
    });
}

/// The ways past the limit of a plan at which a session stands: another account of its agent, or another agent.
pub struct Past {
    /// Where, and of which agent.
    accounts: Option<(usize, String)>,
    stands: Option<(usize, String)>,
    others: Vec<Other>,
}

impl Past {
    /// Nothing when it stands at none, or nobody else can.
    pub fn of(nova: &Nova, thing: ThingId) -> Option<Self> {
        let d = &nova.desk;
        let (accounts, others) = (d.switches_at(thing), d.others_at(thing));
        (accounts.is_some() || !others.is_empty()).then(|| Self { accounts, stands: d.at_limit_of(thing), others })
    }

    /// Nobody else but this one, so there is nothing to choose.
    fn only(&self) -> Option<&Other> {
        if let (None, [it]) = (&self.accounts, &self.others[..]) { Some(it) } else { None }
    }

    fn says(&self) -> String {
        match self.only() {
            Some(it) => format!("{GO_ON} {}", it.name),
            None if self.accounts.is_some() => SWITCH.into(),
            None => format!("{GO_ON} another agent"),
        }
    }

    fn pressed(&self, nova: &mut Nova, thing: ThingId, under: Under) {
        if let Some(it) = self.only() {
            let pick = it.pick.clone();
            return nova.act(|d| d.gives_to(thing, pick));
        }
        self.opens(nova, thing, under);
    }

    fn opens(&self, nova: &mut Nova, thing: ThingId, under: Under) {
        match (self.accounts.clone(), self.stands.clone()) {
            (Some((at, agent)), _) => open(nova, at, agent, under, Some(thing)),
            (_, Some((at, agent))) => open_others(nova, at, agent, under, Some(thing)),
            _ => {}
        }
    }

    /// The button, and beside one that goes at once a small one for each time. `under`: where the glass opens.
    pub fn draw(
        self,
        doc: &mut Document,
        node: NodeId,
        thing: ThingId,
        class: &'static str,
        under: fn(String) -> Under,
    ) -> NodeId {
        let (id, each_id) = (format!("other-account-{thing}"), format!("goes-on-each-{thing}"));
        let (says, only) = (self.says(), self.only().is_some());
        // For the pointer: what the press does not say.
        let about = self.only().and_then(left);
        let (it, at) = (Rc::new(self), id.clone());
        let its = Rc::clone(&it);
        ui!(retain doc, node =>
            <span class="past-limit">
                <button id={id} class={class} title={about} on:click={press(move |n| it.pressed(n, thing, under(at.clone())))}>{says}</button>
                if only { <button id={each_id.clone()} class="icon small past-more" title={EACH_TIME} aria-label={EACH_TIME} aria-haspopup="dialog" on:click={{
                    let (its, each_id) = (Rc::clone(&its), each_id.clone());
                    press(move |n| its.opens(n, thing, under(each_id.clone())))
                }}><i:{Icon::ChevronDown12} class="small"/></button> }
            </span>
        )
    }
}

/// "62% left". Nothing where nobody said it.
fn left(it: &Other) -> Option<String> {
    it.left.map(|it| format!("{it}% left"))
}

/// Whose plan is used up, or may be one day.
#[derive(Clone)]
struct Whose {
    at: usize,
    agent: String,
    thing: Option<ThingId>,
}

impl Whose {
    fn then(&self, nova: &mut Nova, to: Option<Pick>) {
        let agent = self.agent.clone();
        nova.my::<Each>().0 = false;
        nova.act(|d| d.do_account(self.at, DoAccount::Then { agent, to }));
    }

    /// A session at its limit goes on with this one now. `each`: and so does all else from now on.
    fn chooses(&self, nova: &mut Nova, pick: &Pick, each: bool) {
        if let Some(thing) = self.thing {
            nova.shut_over();
            nova.act(|d| d.gives_to(thing, pick.clone()));
        }
        if each || self.thing.is_none() {
            self.then(nova, Some(pick.clone()));
        }
    }

    /// The other agents, under the accounts or alone, and the line that makes one of them the usual way.
    fn draw(&self, doc: &mut Document, node: NodeId, nova: &Nova, all: &[Other]) -> NodeId {
        let then = nova.desk.then(self.at, &self.agent).map(|it| it.agent.clone());
        let each = then.is_some() || nova.see::<Each>().0;
        let head = if each { format!("Each time, {}", GO_ON.to_lowercase()) } else { GO_ON.into() };
        let only = if let [it] = all { Some(it.pick.clone()) } else { None };
        ui!(retain doc, node =>
            <div class="agents-on">
                <p class="head accounts-of">{head.clone()}</p>
                <div role="group" aria-label={head}>
                    for it in all, key = it.pick.agent.clone() {
                        <button id={format!("go-on-{}", it.pick.agent)} class="row agent-one" aria-label={[Some(it.name.clone()), left(it)].into_iter().flatten().collect::<Vec<_>>().join(", ")}
                            aria-pressed={(then.as_ref() == Some(&it.pick.agent)).to_string()} on:click={{
                            let (whose, pick) = (self.clone(), it.pick.clone());
                            press(move |n| whose.chooses(n, &pick, each))
                        }}>
                            <span class="account-tick"><i:{marks::agent(&it.pick.agent)}/></span>
                            <b class="fades">{&it.name}</b>
                            if then.as_ref() == Some(&it.pick.agent) { <i:check class="small"/> }
                            <span class="account-about digits">{left(it).unwrap_or_default()}</span>
                        </button>
                    }
                </div>
                <button id="each-time" class="row each-time" role="checkbox" aria-checked={each.to_string()} on:click={{
                    let (whose, only, stored) = (self.clone(), only.clone(), then.is_some());
                    press(move |n| match &only {
                        _ if stored => whose.then(n, None),
                        Some(pick) if !each => whose.chooses(n, pick, true),
                        _ => n.my::<Each>().0 = !each,
                    })
                }}><i class="yes-box">if each { <i:check/> }</i><span class="fades">{EACH_TIME}</span></button>
            </div>
        )
    }
}

struct Glass {
    node: NodeId,
    at: usize,
    agent: String,
    /// Not only the other agents.
    accounts: bool,
    thing: Option<ThingId>,
    first: bool,
    named: Option<String>,
}

/// Its sign-in, in its own program. The folder is there before that begins.
pub fn signs_in(nova: &mut Nova, at: usize, agent: &str, it: &Account) {
    let (agent, account, command) = (agent.to_owned(), it.id.clone(), it.sign_in.clone());
    nova.shut_over();
    if !account.is_empty() {
        nova.act(|d| d.do_account(at, DoAccount::New { agent, account }))
    }
    first::go(nova, &command);
}

/// Its program keeps one sign-in and somebody is in, so another one takes its place.
fn changes(nova: &Nova, at: usize, agent: &str) -> bool {
    let info = nova.desk.agents_at(at).and_then(|all| all.iter().find(|it| it.name == agent));
    info.is_some_and(|it| it.accounts.is_none() && programs::signs_out(it).is_some() && it.signed_in != Some(false))
}

/// What the button for `another` says.
pub fn says_another(nova: &Nova, at: usize, agent: &str) -> &'static str {
    if changes(nova, at, agent) { CHANGE } else { ANOTHER }
}

/// The account at work has no plan for this session. Another one of the person, or one that they sign in to now. Of a program
/// that has only one the sign-in is done anew.
pub fn another(nova: &mut Nova, at: usize, agent: String, thing: ThingId, under: String) {
    let all = nova.desk.accounts(at, &agent);
    if all.is_some_and(nova_model::Accounts::several) {
        return open(nova, at, agent, Under::Below(under), Some(thing));
    }
    if let Some(next) = all.map(|it| it.next.clone()) {
        nova.act(|d| d.do_account(at, DoAccount::New { agent, account: next.id }));
        return first::goes_for(nova, &next.sign_in, thing);
    }
    if changes(nova, at, &agent) {
        return first::change::asks(nova, at, &agent, Some(thing));
    }
    let info = nova.desk.agents_at(at).and_then(|all| all.iter().find(|it| it.name == agent));
    if let Some(command) = info.map(programs::signs_in) {
        first::goes_for(nova, &command, thing);
    }
}

/// Somebody signed in with this command for the sake of that session, so it goes on with that account.
pub fn goes_on(nova: &mut Nova, thing: ThingId, command: &str) {
    let Some((at, agent)) = nova.desk.no_plan_at(thing) else { return };
    let account = nova.desk.accounts(at, &agent).and_then(|it| it.all.iter().find(|it| it.sign_in == command));
    let account = account.map(|it| it.id.clone());
    nova.act(|d| {
        account.into_iter().for_each(|account| d.do_account(at, DoAccount::Use { agent: agent.clone(), account }));
        d.goes_on_with_account(thing);
    });
}

/// From now on, for all that comes: what is pressed on its card.
pub fn uses_from_now(nova: &mut Nova, at: usize, agent: String, it: &Account) {
    uses(nova, at, agent, it, None);
}

fn uses(nova: &mut Nova, at: usize, agent: String, it: &Account, thing: Option<ThingId>) {
    if !nova.desk.own_computers().iter().any(|(h, c)| *h == at && c.reach == Reach::Here) {
        return;
    }
    let words = format!("{} is used from the next message on", it.name);
    let account = it.id.clone();
    nova.shut_over();
    nova.act(|d| {
        d.do_account(at, DoAccount::Use { agent, account });
        thing.into_iter().for_each(|thing| d.goes_on_with_account(thing));
    });
    if thing.is_none() {
        nova.tell(words)
    }
}

fn more(nova: &mut Nova, at: usize, agent: String, it: Row, under: String) {
    let id = it.is.id.clone();
    let mut all = vec![item(Icon::Pencil, "Rename", move |n| n.my::<Names>().0 = Some(id.clone()))];
    all.extend(leaves(at, agent, &it, under.clone()));
    nova.menu(Under::Node(under), "More", all);
}

/// The same on the page for agents, where its new name is written in the glass.
pub(super) fn of_one(nova: &mut Nova, at: usize, agent: String, it: &Row, under: String) {
    let (id, its, beside) = (it.is.id.clone(), agent.clone(), under.clone());
    let mut all = vec![item(Icon::Pencil, "Rename", move |n| {
        open(n, at, its.clone(), Under::Below(beside.clone()), None);
        n.my::<Names>().0 = Some(id.clone());
    })];
    all.extend(leaves(at, agent, it, under.clone()));
    nova.menu(Under::Node(under), "More", all);
}

/// The ways out of an account: one signs out of it first, and only then it can be removed. That asks once, for nothing brings
/// it back.
fn leaves(at: usize, agent: String, it: &Row, under: String) -> Option<MenuItem> {
    let account = it.is.clone();
    if account.signed_in != Some(false) {
        return (!account.sign_out.is_empty()).then(|| signs_out(account.sign_out));
    }
    let removes = !it.uses && !account.id.is_empty();
    removes.then(|| {
        item(Icon::Trash, "Remove account", move |n| {
            let (agent, account) = (agent.clone(), account.id.clone());
            let sure = item(Icon::Trash, format!("Remove {}", it_is(&n.desk, at, &agent, &account)), move |n| {
                let (agent, account) = (agent.clone(), account.clone());
                n.act(|d| d.do_account(at, DoAccount::Remove { agent, account }));
            });
            n.menu(Under::Below(under.clone()), "Remove account", vec![sure, item(Icon::Undo, "Cancel", |_| ())]);
        })
    })
}

fn it_is(d: &Desk, at: usize, agent: &str, account: &str) -> String {
    d.accounts(at, agent).and_then(|it| it.get(account)).map_or(String::new(), |it| it.name.clone())
}

fn signs_out(command: String) -> MenuItem {
    item(Icon::X, "Sign out", move |n| {
        n.shut_over();
        first::go(n, &command);
    })
}

/// What a new account has from the first moment, and what not.
pub(super) fn comes_along(label: &str) -> String {
    format!("Your instructions are kept. MCP servers of {label} are not")
}

/// Which agent goes on when its plan is used up, as far as another one can.
pub(super) fn used_up(d: &Desk, at: usize, agent: &str, under: String) -> Option<super::row::Way> {
    let can = !d.others_for(at, agent).is_empty() || d.then(at, agent).is_some();
    let agent = agent.to_owned();
    can.then(|| {
        super::row::way("used-up", USED_UP, move |n| {
            open_others(n, at, agent.clone(), Under::Below(under.clone()), None);
        })
    })
}

/// The one that was removed last, for its way back.
#[derive(Default)]
struct Gone(Option<String>);

/// All that one does with a provider, the same behind each of its dots and in the same order. What it cannot do is not there.
/// `key`: the agent with the account. `name`: of the agent.
pub fn choices(nova: &mut Nova, at: usize, key: &str, name: &str, under: String) {
    let ((agent, id), d, button) = (of_account(key), &nova.desk, under.clone());
    let (agent, id, key) = (agent.to_owned(), id.to_owned(), key.to_owned());
    // At another computer nothing can be typed, and its folders cannot be shown.
    let local = here(d) == Some(at);
    let info = d.agents_at(at).and_then(|all| all.iter().find(|it| it.name == agent)).filter(|_| local);
    let accounts = d.accounts(at, &agent);
    let own = accounts.and_then(|it| it.get(&id)).filter(|_| local);
    let signed_in = own.map_or(info.and_then(|it| it.signed_in), |it| it.signed_in);

    let again = {
        let (agent, key) = (agent.clone(), key.clone());
        item(Icon::RefreshCw, "Check again", move |n| {
            crate::usage::minute(n);
            n.act(|d| {
                d.ask_plan(&key);
                d.check(at, Part::Agent(agent.clone()));
            });
        })
    };
    let says = if signed_in == Some(false) { "Sign in" } else { "Sign in again" };
    let sign_in = match own.filter(|it| !it.sign_in.is_empty()).cloned() {
        Some(it) => {
            let agent = agent.clone();
            Some(item(Icon::ArrowRight, says, move |n| signs_in(n, at, &agent, &it)))
        }
        None if programs::takes_others(&agent) => info.map(|_| {
            let (agent, under) = (agent.clone(), under.clone());
            item(Icon::Plus, "Add a plan", move |n| first::offers(n, &agent, Under::Below(under.clone())))
        }),
        None => info.filter(|it| known(&it.name).is_some() || !it.sign_in.is_empty()).map(|it| {
            let command = programs::signs_in(it);
            item(Icon::ArrowRight, says, move |n| {
                n.shut_over();
                first::go(n, &command);
            })
        }),
    };
    let out = match own {
        Some(it) => Some(it.sign_out.clone()).filter(|it| !it.is_empty() && signed_in != Some(false)),
        None => info.filter(|_| signed_in == Some(true)).and_then(programs::signs_out),
    };

    // Its program keeps one sign-in, so another one takes its place.
    let sign_in = match &out {
        Some(_) if own.is_none() => {
            let agent = agent.clone();
            Some(item(Icon::Users, CHANGE, move |n| first::change::asks(n, at, &agent, None)))
        }
        _ => sign_in,
    };
    let out = out.map(|command| match own {
        Some(_) => signs_out(command),
        None => {
            let agent = agent.clone();
            item(Icon::X, "Sign out", move |n| first::change::signs_out(n, at, &agent, &command))
        }
    });

    let names = own.map(|_| {
        let (agent, id, under) = (agent.clone(), id.clone(), under.clone());
        item(Icon::Pencil, "Rename account", move |n| {
            open(n, at, agent.clone(), Under::Below(under.clone()), None);
            n.my::<Names>().0 = Some(id.clone());
        })
    });
    let switch = accounts.filter(|it| it.several()).map(|_| {
        let (agent, under) = (agent.clone(), under.clone());
        item(Icon::Users, SWITCH, move |n| open(n, at, agent.clone(), Under::Below(under.clone()), None))
    });
    let then =
        used_up(d, at, &agent, under.clone()).map(|(_, says, does)| item(Icon::ArrowRight, says, move |n| does(n)));
    let add = accounts.filter(|_| local).map(|it| it.next.clone()).map(|next| {
        let agent = agent.clone();
        item(Icon::Plus, "Add another account", move |n| signs_in(n, at, &agent, &next))
    });

    let there = info.filter(|it| it.version.is_some());
    let update = there.filter(|it| !it.renewing).and_then(|it| {
        if it.renew.is_empty() && !it.newer.is_empty() {
            let name = it.name.clone();
            return Some(item(Icon::ArrowDown, "Update", move |n| n.act(|d| d.renew(at, &name))));
        }
        let (words, command) = if it.renew.is_empty() {
            (super::connected::LOOKS, programs::updates(it)?)
        } else {
            ("Update", it.renew.clone())
        };
        Some(item(Icon::ArrowDown, words, move |n| first::go(n, &command)))
    });
    let kept = match &*id {
        "" => info.map(|it| PathBuf::from(&it.kept)).filter(|it| !it.as_os_str().is_empty()),
        _ => own.map(|_| nova.data.join(account_folder(&agent, &id))),
    };
    let kept = kept.map(|it| item(Icon::Folder, "Show in folder", move |n| n.file(it.clone(), true)));

    let uses = accounts.is_some_and(|it| it.uses == id);
    let removes = match own {
        // One in use stays, so one switches first.
        Some(it) if !id.is_empty() => (!uses).then(|| {
            let (agent, account) = (agent.clone(), id.clone());
            asks(under, format!("Remove {}", it.name), "You stay signed in", move |n| {
                let (agent, account) = (agent.clone(), account.clone());
                n.act(|d| d.do_account(at, DoAccount::Remove { agent, account }));
            })
        }),
        // Of an account at another computer only that one can be meant, and it is removed there.
        _ => (local || id.is_empty()).then(|| {
            let name = name.to_owned();
            let says = "The app itself stays installed";
            asks(under, format!("Remove {name} from Nova"), says, move |n| forgets(n, &agent, &name))
        }),
    };
    let page = Some(item(Icon::Cell, "Manage agents", super::connected::all_agents));
    let all =
        [vec![Some(again), sign_in, out], vec![names, switch, then, add], vec![update, kept, page], vec![removes]];
    nova.menu(Under::Node(button), "More", in_groups(all));
}

/// It asks once, and says what stays.
fn asks(under: String, sure: String, stays: &'static str, does: impl Fn(&mut Nova) + 'static) -> MenuItem {
    let does = Rc::new(does);
    item(Icon::Trash, "Remove", move |n| {
        let does = does.clone();
        let sure = item(Icon::Trash, sure.clone(), move |n| does(n)).detail(stays);
        n.menu(Under::Below(under.clone()), "Remove", vec![sure, item(Icon::Undo, "Cancel", |_| ())]);
    })
}

fn forgets(nova: &mut Nova, agent: &str, name: &str) {
    nova.act(|d| d.take_out(agent));
    nova.quiet::<Gone>().0 = Some(agent.to_owned());
    nova.tell_undo(format!("{name} removed. The app itself stays installed"), |n| {
        if let Some(agent) = n.quiet::<Gone>().0.take() {
            n.act(|d| d.take_in(&agent));
        }
    });
}

impl Area for Glass {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let about = |show: &Show| matches!(show, Show::Control | Show::Computers | Show::Models);
        let own = news.own::<Names>() || news.own::<Each>();
        if !std::mem::take(&mut self.first) && !own && !news.any(about) {
            return;
        }
        let (d, at) = (&nova.desk, self.at);
        let stands = self.thing.map_or(Some((at, self.agent.clone())), |thing| d.at_limit_of(thing));
        let on = self.thing.map_or_else(|| d.others_for(at, &self.agent), |thing| d.others_at(thing));
        let whose = stands.map(|(at, agent)| Whose { at, agent, thing: self.thing });
        let then = |it: &Whose| !on.is_empty() || self.thing.is_none() && d.then(it.at, &it.agent).is_some();
        let whose = whose.filter(then);
        if !self.accounts {
            // The plan is open again, or the last of them is used up as well.
            match whose {
                None => hand(doc, Nova::shut_over),
                Some(whose) => {
                    ui!(retain doc, self.node => <div class="accounts">{|doc: &mut Document, node| whose.draw(doc, node, nova, &on)}</div>);
                }
            }
            return;
        }
        let rows = d.account_rows(at, &self.agent);
        let host = d.own_computers().into_iter().find(|(h, _)| *h == at).map(|(_, c)| c);
        let local = host.as_ref().is_some_and(|c| c.road == Some(HERE));
        let away = host.is_none_or(|c| c.reach != Reach::Here);
        let label = d
            .agents_at(at)
            .and_then(|all| all.iter().find(|it| it.name == self.agent))
            .map_or(&self.agent, |it| &it.label);
        let title = if local { label.clone() } else { format!("{label} on {}", d.nick(at)) };
        let next = d.accounts(at, &self.agent).filter(|_| local && !away).map(|it| it.next.clone());
        let names = &nova.see::<Names>().0;
        let comes = comes_along(&label);
        ui!(retain doc, self.node =>
            <div class="accounts">
                <p class="head accounts-of">{title.clone()}</p>
                <div role="radiogroup" aria-label={format!("Account for {title}")}>
                    for row in rows, key = row.is.id.clone() {
                        <div class="row account" class:on={row.uses}>{|doc: &mut Document, node| {
                            if names.as_ref() == Some(&row.is.id) { self.name(doc, node, &row) } else { self.one(doc, node, row.clone(), local, away) }
                        }}</div>
                    }
                </div>
                if let Some(next) = next {
                    <button id="account-new" class="row account-new" title={comes.clone()} on:click={{
                        let agent = self.agent.clone();
                        press(move |n| signs_in(n, at, &agent, &next))
                    }}><i:plus/>"Sign in to another account"</button>
                }
                if let Some(whose) = &whose { {|doc: &mut Document, node| whose.draw(doc, node, nova, &on)} }
            </div>
        );
        if self.named != *names {
            self.named.clone_from(names);
            if names.is_some() {
                focus(doc, WORDS);
            }
        }
    }
}

impl Glass {
    fn one(&self, doc: &mut Document, node: NodeId, row: Row, local: bool, away: bool) -> NodeId {
        let (at, thing, id) = (self.at, self.thing, format!("account-{}", row.is.id));
        let (more_id, out) = (format!("more-{id}"), row.is.signed_in == Some(false));
        let heard = [&*row.is.name, &*row.about].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(", ");
        ui!(retain doc, node =>
            <div class="account-line" style={if local && !away { "" } else { "padding-right: 10px" }}>
                <button id={id} class="account-one" role="radio" disabled={away || !local && out} aria-checked={row.uses.to_string()} aria-label={heard} on:click={{
                    let (agent, row) = (self.agent.clone(), row.clone());
                    press(move |n| match () {
                        () if out && local => signs_in(n, at, &agent, &row.is),
                        () if out || away => (),
                        // At its limit a press on the one in use changes nothing.
                        () if row.uses => n.shut_over(),
                        () => uses(n, at, agent.clone(), &row.is, thing),
                    })
                }}>
                    <span class="account-tick">if row.uses { <i:check/> }</span>
                    <b class="fades">{&row.is.name}</b>
                    <span class="account-about digits">{if out && local { "Sign in" } else { &row.about }}</span>
                </button>
                if local && !away { <button id={more_id.clone()} class="icon account-more" title="More" aria-label={format!("More for {}", row.is.name)} aria-haspopup="menu" on:click={{
                    let agent = self.agent.clone();
                    press(move |n| more(n, at, agent.clone(), row.clone(), more_id.clone()))
                }}><i:more-horizontal/></button> }
            </div>
        )
    }

    fn name(&self, doc: &mut Document, node: NodeId, row: &Row) -> NodeId {
        let (at, agent, account) = (self.at, self.agent.clone(), row.is.id.clone());
        let enter = Rc::new(move |n: &mut Nova, name: &str| {
            let (agent, account, name) = (agent.clone(), account.clone(), name.trim().to_owned());
            n.my::<Names>().0 = None;
            if !name.is_empty() {
                n.act(|d| d.do_account(at, DoAccount::Name { agent, account, name }));
            }
        });
        let leave = |n: &mut Nova| n.my::<Names>().0 = None;
        ui!(retain doc, node =>
            <div class="account-line account-names">{|doc: &mut Document, at| {
                Entry { id: WORDS, name: "Account name", begins: &row.is.name, secret: false, types: None, enter: enter.clone(), leave: Some(leave) }.draw(doc, at)
            }}</div>
        )
    }
}

#[cfg(test)]
mod tests;
