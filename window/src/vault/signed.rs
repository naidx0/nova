//! Only for the pictures of 165 in #753, "signed in on all of one's computers, and out of all of them", and never in a
//! version: every name and number here is made up, and nothing of it signs in or out anywhere.

use nova_model::computer::Kind;
use stencil_ui::{Document, NodeId, ui};

use super::{MINA, ORDERS, sign};
use crate::control::connect;
use crate::marks;
use crate::nova::Nova;
use crate::pages::boxes;
use crate::rove::several;
use crate::signs;
use crate::start::Icon;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shows {
    /// The one table, with a check mark for each computer.
    Table,
    Open,
    /// Signed out everywhere, while the other computer is off.
    Leaves,
    /// One sign-in after the other, in the table itself.
    Round,
    /// By the name that one signs in with.
    Account,
    /// In Connections: only what differs.
    Differs,
    /// In Connections: only on the page of each thing.
    Each,
    /// In Connections: the page of the other computer.
    Desk,
}

impl Shows {
    pub fn in_connections(self) -> bool {
        matches!(self, Self::Differs | Self::Each | Self::Desk)
    }
}

#[derive(Clone, Copy)]
enum Of {
    Agent(&'static str),
    Service(&'static str),
    Site(usize),
}

struct Place {
    name: &'static str,
    who: &'static str,
    of: Of,
    here: bool,
    desk: bool,
    last: &'static str,
    by: &'static str,
}

#[rustfmt::skip]
const fn place(name: &'static str, who: &'static str, of: Of, (here, desk): (bool, bool), last: &'static str, by: &'static str) -> Place {
    Place { name, who, of, here, desk, last, by }
}

const SHOP: &str = "honeyjar-shop";
const BOTH: (bool, bool) = (true, true);
const THERE: (bool, bool) = (false, true);
const HERE: (bool, bool) = (true, false);
const NONE: (bool, bool) = (false, false);
const PLACES: [Place; 19] = [
    place("Claude Code", MINA, Of::Agent("claude"), BOTH, "Now", ""),
    place("Tidepool", ORDERS, Of::Site(0), BOTH, "2 h", "claude"),
    place("Linear", MINA, Of::Service("linear"), THERE, "3 h", ""),
    place("Paperlane", ORDERS, Of::Site(1), BOTH, "5 h", "codex"),
    place("Gmail", MINA, Of::Service("gmail"), THERE, "Yesterday", ""),
    place("Cedar Bank", SHOP, Of::Site(2), HERE, "Yesterday", ""),
    place("Slack", "Honeyjar", Of::Service("slack"), BOTH, "Yesterday", ""),
    place("GitHub", "mina-honeyjar", Of::Service("github"), BOTH, "Yesterday", ""),
    place("Fernmail", MINA, Of::Site(3), THERE, "Yesterday", ""),
    place("Codex", MINA, Of::Agent("codex"), BOTH, "Wednesday", ""),
    place("Maple Post", ORDERS, Of::Site(4), THERE, "Wednesday", "claude"),
    place("Larkspur Cloud", MINA, Of::Site(5), BOTH, "Tuesday", ""),
    place("Saffron Market", "honey jar", Of::Site(6), THERE, "Monday", "codex"),
    place("Northlight Fonts", MINA, Of::Site(7), THERE, "24 December", ""),
    place("Juniper Health", MINA, Of::Site(8), BOTH, "18 December", ""),
    place("Pebble Calendar", MINA, Of::Site(9), BOTH, "12 December", ""),
    place("Harbour Tax", SHOP, Of::Site(10), NONE, "30 November", ""),
    place("Quince Ads", ORDERS, Of::Site(11), BOTH, "21 November", ""),
    place("Olive and Oak", ORDERS, Of::Site(12), BOTH, "9 November", ""),
];

fn only_there() -> impl Iterator<Item = &'static Place> {
    PLACES.iter().filter(|it| it.desk && !it.here)
}

fn only_here() -> impl Iterator<Item = &'static Place> {
    PLACES.iter().filter(|it| it.here && !it.desk)
}

fn on_both() -> impl Iterator<Item = &'static Place> {
    PLACES.iter().filter(|it| it.here && it.desk)
}

fn mark(doc: &mut Document, at: NodeId, of: Of) -> NodeId {
    let icon = match of {
        Of::Site(n) => return boxes(doc, at, Some(&sign(n))),
        Of::Agent(id) => marks::agent(id),
        Of::Service(key) => connect::mark_of(key),
    };
    ui!(retain doc, at => <i:{icon}/>)
}

/// How one stands at one computer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    Yes,
    No,
    Goes,
    Came,
    Next,
    Leaves,
}

fn stands(it: &Place, shows: Shows) -> [On; 2] {
    let at = |on: bool| if on { On::Yes } else { On::No };
    let here = match (shows, it.name) {
        (Shows::Leaves, "Tidepool") => On::No,
        (Shows::Round, "Linear") => On::Goes,
        (Shows::Round, "Gmail") => On::Next,
        (Shows::Round, _) if it.desk && !it.here => On::Came,
        _ => at(it.here),
    };
    [here, if shows == Shows::Leaves && it.name == "Tidepool" { On::Leaves } else { at(it.desk) }]
}

fn on(doc: &mut Document, at: NodeId, it: On) -> NodeId {
    ui!(retain doc, at =>
        <span class="signed-at" class:good={it == On::Came} class:signed-not={it == On::No}>
            if matches!(it, On::Yes | On::Came) { <i:check/> }
            else if it == On::Goes { <i>{|doc: &mut Document, at| signs::waits(doc, at)}</i> }
            else { <b>{match it { On::Next => "Next", On::Leaves => "Signs out", _ => "Sign in" }}</b> }
        </span>
    )
}

fn head(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at =>
        <div class="vault-head">
            <h2>"Vault"</h2>
            <div class="vault-find"><i:search/><span>"Name or site"</span></div>
            <button class="icon" title="Add" aria-label="Add"><i:plus/></button>
            <button class="icon" title="More" aria-label="More"><i:more-horizontal/></button>
        </div>
    )
}

/// What differs, in one line over the table.
fn line(doc: &mut Document, at: NodeId, shows: Shows) -> NodeId {
    let many = only_there().count();
    ui!(retain doc, at =>
        <div class="vault-line">
            if shows == Shows::Round {
                <i class="signed-waits">{|doc: &mut Document, at| signs::waits(doc, at)}</i>
                <p><b>"Linear: press Allow on its page"</b></p>
                <span class="signed-many digits">{format!("{} of {many}", many - 2)}</span>
                <button class="act">"Show it"</button>
                <button class="act bare">"Skip"</button>
                <button class="act bare">"Stop"</button>
            } else {
                <p><b>{format!("{many} are signed in on Desk and not here")}</b></p>
                <button class="act bare vault-others">"Choose"</button>
                <button class="act">"Sign in here too"</button>
            }
        </div>
    )
}

/// The page of the vault, as `shows` has it.
pub fn draw(doc: &mut Document, at: NodeId, shows: Shows) -> NodeId {
    let open = matches!(shows, Shows::Open | Shows::Leaves);
    ui!(retain doc, at =>
        <div class="vault-all">
            <div class="vault-table scrolls soft-end"><div class="vault-in">
                {|doc: &mut Document, at| head(doc, at)}
                {|doc: &mut Document, at| line(doc, at, shows)}
                if shows == Shows::Account { {|doc: &mut Document, at| accounts(doc, at)} } else {
                    <div class="signed-rows">
                        <div class="vault-row signed vault-cols"><span>"Where"</span><span class="vault-who">"Signed in as"</span><span class="signed-of"><i:{marks::computer(Kind::Macbook)}/>"MacBook Pro"</span><span class="signed-of"><i:{marks::computer(Kind::Desktop)}/>"Desk"</span><span class="vault-last">"Last used"</span></div>
                        for it in PLACES.iter(), key = it.name {
                            <button class="row vault-row signed" class:on={open && it.name == "Tidepool"}>
                                <span class="vault-of"><i>{|doc: &mut Document, at| mark(doc, at, it.of)}</i><b class="fades">{it.name}</b></span>
                                <span class="vault-who fades">{it.who}</span>
                                for (n, one) in stands(it, shows).into_iter().enumerate(), key = n { <span>{|doc: &mut Document, at| on(doc, at, one)}</span> }
                                <span class="vault-last">{it.last}<i>if let Some(mark) = marks::maker(it.by) { <i:{mark}/> }</i></span>
                            </button>
                        }
                    </div>
                }
            </div></div>
            if open { {|doc: &mut Document, at| opened(doc, at, shows == Shows::Leaves)} }
        </div>
    )
}

/// The computers that one is signed in on, each with its way out.
fn computers(doc: &mut Document, at: NodeId, leaves: bool) -> NodeId {
    ui!(retain doc, at =>
        <div class="signed-in-on">
            <div><i><i:{marks::computer(Kind::Macbook)}/></i><b class="fades">"MacBook Pro"</b>
                if leaves { <span>"Done"</span> } else { <span>"Since 24 December"</span><button class="act bare">"Sign out"</button> }</div>
            <div><i>if leaves { {|doc: &mut Document, at| signs::asleep(doc, at, Kind::Desktop, false)} } else { <i:{marks::computer(Kind::Desktop)}/> }</i><b class="fades">"Desk"</b>
                if leaves { <span>"As soon as it is on"</span><button class="act bare">"Do not"</button> } else { <span>"Since 2 October"</span><button class="act bare">"Sign out"</button> }</div>
        </div>
    )
}

fn opened(doc: &mut Document, at: NodeId, leaves: bool) -> NodeId {
    let may = [("vault-never", "Never", 0_u8), ("vault-ask", "Ask me", 1), ("vault-always", "Always", 2)];
    let used = [("claude", "Receipt one cent off", "2 h"), ("claude", "Labels for the honey jars", "Tuesday")];
    ui!(retain doc, at =>
        <div class="vault-one scrolls">
            <div class="vault-one-head">
                <button class="icon vault-back" title="Back" aria-label="Back"><i:arrow-left/></button>
                <i class="vault-sign">{|doc: &mut Document, at| boxes(doc, at, Some(&sign(0)))}</i><h2>"Tidepool"</h2>
                <button class="act main">{if leaves { "Sign in" } else { "Open" }}</button>
                <button class="icon vault-closes" title="Close" aria-label="Close"><i:x/></button>
            </div>
            <div class="vault-says"><span>"Name"</span><b class="fades">{ORDERS}</b><button class="icon" title="Copy" aria-label="Copy"><i:copy/></button></div>
            <div class="vault-says"><span>"Password"</span><b class="vault-dots">"••••••••••••"</b><button class="icon" title="Show it" aria-label="Show it"><i:view/></button><button class="icon" title="Copy" aria-label="Copy"><i:copy/></button></div>
            <div class="vault-says"><span>"Code"</span><b class="digits">"260 017"<i>"18 s"</i></b><button class="icon" title="Copy" aria-label="Copy"><i:copy/></button></div>
            <h3>{if leaves { "Signs out everywhere" } else { "Signed in on" }}</h3>
            {|doc: &mut Document, at| computers(doc, at, leaves)}
            if !leaves { <button class="act signed-every">"Sign out everywhere"</button> }
            <h3>"Agents sign in here"</h3>
            <div class="vault-several">{|doc: &mut Document, at| several(doc, at, "Agents", "several", may.map(|(id, says, it)| (id.into(), says.into(), it)), 1, |_, _| ())}</div>
            <h3>"Last used"</h3>
            for (by, where_, when) in used.into_iter(), key = when {
                <div class="vault-used"><i>if let Some(mark) = marks::maker(by) { <i:{mark}/> }</i><span class="fades">{where_}</span><em>{when}</em></div>
            }
        </div>
    )
}

/// What one signs in to with each name. What is not signed in here is faint.
fn accounts(doc: &mut Document, at: NodeId) -> NodeId {
    let of = |who: &'static str| PLACES.iter().filter(move |it| it.who == who).collect::<Vec<_>>();
    let other = PLACES.iter().filter(|it| ![MINA, ORDERS, SHOP].contains(&it.who)).collect();
    let all: [(&str, Vec<&Place>); 4] =
        [(MINA, of(MINA)), (ORDERS, of(ORDERS)), (SHOP, of(SHOP)), ("Other names", other)];
    ui!(retain doc, at =>
        <div class="signed-names">
            for (who, places) in all.iter(), key = *who {
                <div class="signed-name">
                    <div class="signed-name-head"><h3>{*who}</h3>
                        {|doc: &mut Document, at| {
                            let lacks = places.iter().filter(|it| it.desk && !it.here).count();
                            ui!(retain doc, at => <span class="signed-ways">
                                if lacks > 0 { <button class="act bare">{format!("Sign in to {lacks} here")}</button> }
                                <button class="icon" title="More" aria-label="More"><i:more-horizontal/></button>
                            </span>)
                        }}
                    </div>
                    <div class="signed-chips">for it in places.iter(), key = it.name {
                        <span class:signed-faint={!it.here}><i>{|doc: &mut Document, at| mark(doc, at, it.of)}</i>{it.name}</span>
                    }</div>
                </div>
            }
        </div>
    )
}

#[rustfmt::skip]
fn one_line(doc: &mut Document, at: NodeId, sign: Icon, name: &str, end: &str, on: bool) -> NodeId {
    ui!(retain doc, at =>
        <button class="shop-line" class:on={on}><i class="shop-sign"><i:{sign}/></i><b class="fades">{name}</b>if !end.is_empty() { <span class="shop-end">{end}</span> }</button>
    )
}

/// What one has at the left of Connections, with the one of `shows` chosen.
fn yours(doc: &mut Document, at: NodeId, shows: Shows) -> NodeId {
    let (mac, desk) = (marks::computer(Kind::Macbook), marks::computer(Kind::Desktop));
    let through = "Through Desk";
    let services = [
        (connect::mark_of("github"), "GitHub", ""),
        (connect::mark_of("gmail"), "Gmail", through),
        (connect::mark_of("linear"), "Linear", through),
        (connect::mark_of("slack"), "Slack", ""),
    ];
    let agents = [(Icon::Claude, "Claude Code", ""), (Icon::Codex, "Codex", "")];
    let computers = [(mac, "MacBook Pro", "This one"), (desk, "Desk", ""), (Icon::Plus, "Add a computer", "")];
    let groups = [("Services", services.to_vec()), ("Agents", agents.to_vec()), ("Computers", computers.to_vec())];
    let chosen = match shows {
        Shows::Each => "Linear",
        Shows::Desk => "Desk",
        _ => "Sign-ins",
    };
    let many = only_there().count().to_string();
    ui!(retain doc, at =>
        <div class="shop-yours-in">
            <div>{|doc: &mut Document, at| one_line(doc, at, Icon::Grid, "Overview", "", false)}</div>
            <div>{|doc: &mut Document, at| one_line(doc, at, Icon::Skill, "Skills", "12", false)}</div>
            if shows == Shows::Differs { <div>{|doc: &mut Document, at| one_line(doc, at, Icon::Key, chosen, &format!("{many} not here"), true)}</div> }
            for (name, all) in groups.iter(), key = *name {
                <div role="group" aria-label={*name}>
                    <h3 class="shop-head">{*name}</h3>
                    for (sign, name, end) in all.iter().copied(), key = name { <div>{|doc: &mut Document, at| one_line(doc, at, sign, name, end, name == chosen)}</div> }
                </div>
            }
        </div>
    )
}

/// One that stands at one computer only, with the press that changes it.
fn lacks(doc: &mut Document, at: NodeId, it: &Place, press: &str) -> NodeId {
    ui!(retain doc, at =>
        <div class="shop-need signed-lacks">
            <i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, it.of)}</i>
            <span class="shop-what"><b class="fades">{it.name}</b><span class="fades">{it.who}</span></span>
            <button class="act bare">{press}</button>
        </div>
    )
}

fn many_signs(doc: &mut Document, at: NodeId, all: Vec<&Place>) -> NodeId {
    ui!(retain doc, at =>
        <div class="shop-signs">for it in all.iter(), key = it.name {
            <button title={it.name} aria-label={it.name}><i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, it.of)}</i></button>
        }</div>
    )
}

fn differs(doc: &mut Document, at: NodeId) -> NodeId {
    let (there, here) = (only_there().collect::<Vec<_>>(), only_here().collect::<Vec<_>>());
    ui!(retain doc, at =>
        <div class="shop-in shop-open signed-differs">
            <div class="shop-of"><i class="shop-sign"><i:{Icon::Key}/></i><h2>"Sign-ins"</h2><button id="shop-shut" class="icon" title="Close" aria-label="Close"><i:x/></button></div>
            <div class="signed-head"><h3>"Only on Desk"</h3><button class="act">"Sign in here too"</button></div>
            for it in there.iter().copied(), key = it.name { <div>{|doc: &mut Document, at| lacks(doc, at, it, "Sign in")}</div> }
            <div class="signed-head"><h3>"Only here"</h3></div>
            for it in here.iter().copied(), key = it.name { <div>{|doc: &mut Document, at| lacks(doc, at, it, "Sign in on Desk")}</div> }
            <div class="signed-head"><h3>"On both"</h3></div>
            {|doc: &mut Document, at| many_signs(doc, at, on_both().collect())}
        </div>
    )
}

fn each(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at =>
        <div class="shop-in shop-open">
            <div class="shop-of"><i class="shop-sign"><i:{connect::mark_of("linear")}/></i><h2>"Linear"</h2><button id="shop-shut" class="icon" title="Close" aria-label="Close"><i:x/></button></div>
            <div class="shop-is"><p>"Tickets and projects"</p></div>
            <div class="signed-head"><h3>"Signed in on"</h3></div>
            <div class="signed-in-on">
                <div><i><i:{marks::computer(Kind::Desktop)}/></i><b class="fades">"Desk"</b><span>{MINA}</span><button class="act bare">"Sign out"</button></div>
                <div><i><i:{marks::computer(Kind::Macbook)}/></i><b class="fades">"MacBook Pro"</b><span>"Works through Desk"</span><button class="act">"Sign in here too"</button></div>
            </div>
            <button class="act signed-every">"Sign out everywhere"</button>
        </div>
    )
}

/// The page of the other computer. Who lost it or gives it away signs out of all there is.
fn desk(doc: &mut Document, at: NodeId) -> NodeId {
    let all: Vec<_> = PLACES.iter().filter(|it| it.desk).collect();
    let (many, lacks) = (all.len(), only_there().count());
    ui!(retain doc, at =>
        <div class="shop-in shop-open signed-desk">
            <div class="shop-of"><i class="shop-sign"><i:{marks::computer(Kind::Desktop)}/></i><h2>"Desk"</h2><button id="shop-shut" class="icon" title="Close" aria-label="Close"><i:x/></button></div>
            <div class="shop-is"><p>"Nova 0.0.14, the same as here"</p></div>
            <div class="signed-head"><h3>{format!("Signed in to {many}")}</h3></div>
            {|doc: &mut Document, at| many_signs(doc, at, all.clone())}
            <div class="whole-over"><p class="whole-line">{format!("From Desk: {lacks} sign-ins, 2 plugins and 2 skills")}</p><button class="act bare">"Choose"</button><button class="act">"Bring over"</button></div>
            <div class="signed-ends"><button class="act">"Sign out of everything"</button><button class="act bare">"Remove"</button></div>
        </div>
    )
}

/// Connections, as `shows` has it.
pub fn shop(doc: &mut Document, at: NodeId, _nova: &Nova, shows: Shows) {
    ui!(retain doc, at =>
        <div class="shop adds" tabindex="-1" role="region" aria-label="Connections">
            <div class="shop-all">
                <div class="shop-yours">
                    <div class="shop-list scrolls soft-end">{|doc: &mut Document, at| yours(doc, at, shows)}</div>
                    <div class="shop-foot"><span class="foot-space"></span><button class="icon" title="More" aria-label="More"><i:more-horizontal/></button></div>
                </div>
                <div class="shop-side scrolls soft-end"><div>{|doc: &mut Document, at| match shows {
                    Shows::Each => each(doc, at),
                    Shows::Desk => desk(doc, at),
                    _ => differs(doc, at),
                }}</div></div>
            </div>
        </div>
    );
}
