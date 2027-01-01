//! Only for the pictures of the plan in #752, and never in a version: every site, name and number here is made up, and
//! nothing of it reads, keeps or fills in anything.

#[cfg(test)]
mod pictures_tests;
pub mod signed;
#[cfg(test)]
mod signed_tests;

use nova_desk::Show;
use nova_model::computer::Kind;
use stencil_ui::{Document, NodeId, Sheet, sheet, ui};

use crate::areas::Area;
use crate::marks;
use crate::news::News;
use crate::nova::Nova;
use crate::pages::{Pixels, boxes, made_up, set_up};
use crate::press::press;
use crate::rove::several;
use crate::start::Icon;

pub const SHEET: Sheet = sheet!("vault.css");

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Has {
    /// On a Mac.
    Nothing,
    /// On Windows, where the person has a Mac too.
    Beside,
    /// On Windows, with nothing else.
    Alone,
    /// Chrome is open, and Nova waits for its file.
    Waits,
    /// The file is there, and Windows Hello asks.
    Asks,
    /// Out of that file.
    Filed,
    Came,
    #[default]
    All,
}

#[derive(Default)]
pub struct Vault {
    pub has: Has,
    pub open: bool,
    /// For 165: where one is signed in.
    pub shows: Option<signed::Shows>,
}

struct One {
    name: &'static str,
    who: &'static str,
    code: bool,
    agents: &'static str,
    by: &'static str,
    last: &'static str,
    ink: [u8; 3],
}

const fn one(name: &'static str, who: &'static str, code: bool, agents: &'static str, by: &'static str, last: &'static str, ink: [u8; 3]) -> One {
    One { name, who, code, agents, by, last, ink }
}

const ORDERS: &str = "orders@honeyjar.example";
const MINA: &str = "mina@honeyjar.example";
const ALL: [One; 18] = [
    one("Tidepool", ORDERS, true, "", "claude", "2 h", [64, 196, 190]),
    one("Paperlane", ORDERS, false, "Always", "codex", "5 h", [240, 150, 70]),
    one("Cedar Bank", "honeyjar-shop", true, "Never", "", "Yesterday", [90, 170, 110]),
    one("Fernmail", MINA, true, "", "", "Yesterday", [120, 200, 120]),
    one("Maple Post", ORDERS, false, "Always", "claude", "Wednesday", [230, 90, 80]),
    one("Larkspur Cloud", MINA, true, "", "", "Tuesday", [130, 140, 240]),
    one("Saffron Market", "honey jar", false, "", "codex", "Monday", [245, 190, 60]),
    one("Northlight Fonts", MINA, false, "", "", "24 December", [200, 200, 210]),
    one("Juniper Health", MINA, false, "Never", "", "18 December", [170, 130, 220]),
    one("Pebble Calendar", MINA, false, "", "", "12 December", [110, 170, 230]),
    one("Harbour Tax", "honeyjar-shop", true, "Never", "", "30 November", [80, 130, 190]),
    one("Quince Ads", ORDERS, false, "", "", "21 November", [220, 210, 80]),
    one("Olive and Oak", ORDERS, false, "", "", "9 November", [150, 170, 80]),
    one("Thistle Insurance", "honeyjar-shop", false, "Never", "", "2 October", [210, 120, 190]),
    one("Wren Print", ORDERS, false, "", "", "14 September", [200, 150, 110]),
    one("Kestrel Travel", MINA, false, "", "", "3 August", [90, 190, 230]),
    one("Birch Library", MINA, false, "", "", "28 July", [230, 230, 220]),
    one("Plover Radio", MINA, false, "", "", "16 June", [240, 120, 120]),
];

/// A made-up sign, as a site has one: one of six plain shapes in its colour.
fn sign(at: usize) -> Pixels {
    let [r, g, b] = ALL[at].ink;
    let mut bytes = Vec::with_capacity(64 * 64 * 4);
    for n in 0..64 * 64_i32 {
        let (x, y) = ((n % 64) as f32 - 31.5, (n / 64) as f32 - 31.5);
        let far = x.hypot(y);
        // How far inside of its edge a dot is.
        let inside = match at % 6 {
            0 => (30.0 - far).min((y - 6.0 * (x / 7.0).sin()).abs() - 4.0),
            1 => (28.0 - x.abs()).min(28.0 - y.abs()).min((x + y).abs() - 5.0),
            2 => (30.0 - far).min(far - 13.0),
            3 => 30.0 - (x.abs() + y.abs()),
            4 => (26.0 - x.abs()).min(30.0 - y.abs()).min((x.abs() - 5.0).max(-y - 2.0)),
            _ => (29.0 - far).max(-100.0).min((x - 9.0).hypot(y + 9.0) - 14.0),
        };
        let part = (inside + 0.5).clamp(0.0, 1.0);
        bytes.extend([r, g, b].map(|c| (f32::from(c) * part) as u8));
        bytes.push((255.0 * part) as u8);
    }
    made_up(bytes)
}

pub fn icon_at(address: &str) -> Option<Pixels> {
    (address == ORDERS || address == "till@honeyjar.example" || address.contains("tidepool.example")).then(|| sign(0))
}

/// What the address line offers for "tide".
pub fn hits() -> [(&'static str, &'static str); 3] {
    [("Sign in to Tidepool", ORDERS), ("Sign in to Tidepool", "till@honeyjar.example"), ("Tidepool", "https://tidepool.example/")]
}

/// The page of a made-up site. No engine draws pages on Linux, so the picture has this in its place.
pub fn site(doc: &mut Document, at: NodeId, _nova: &Nova) -> NodeId {
    ui!(retain doc, at =>
        <div class="vault-site">
            <div class="vault-site-in">
                <div class="vault-site-name"><i>{|doc: &mut Document, at| boxes(doc, at, Some(&sign(0)))}</i>"Tidepool"</div>
                <b>"Sign in"</b>
                <p>"Email"</p><div class="vault-site-field"></div>
                <p>"Password"</p><div class="vault-site-field"></div>
                <div class="vault-site-go">"Sign in"</div>
            </div>
        </div>
    )
}

pub struct Page(NodeId);

impl Page {
    pub fn new(at: NodeId) -> Self {
        Self(at)
    }
}

impl Area for Page {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(|show| matches!(show, Show::Tabs)) && !news.own::<Vault>() {
            return;
        }
        let its = nova.see::<Vault>();
        let open = its.open || matches!(its.shows, Some(signed::Shows::Open | signed::Shows::Leaves));
        ui!(retain doc, self.0 =>
            <div class="vault" class:vault-opened={open}>
                if let Some(shows) = its.shows { {|doc: &mut Document, at| signed::draw(doc, at, shows)} }
                else if matches!(its.has, Has::Nothing | Has::Beside | Has::Alone) { {|doc: &mut Document, at| nothing(doc, at, nova, its.has)} } else if matches!(its.has, Has::Waits | Has::Asks) { {|doc: &mut Document, at| file(doc, at, nova, its.has)} } else { {|doc: &mut Document, at| all(doc, at, its)} }
            </div>
        );
    }
}

fn line(doc: &mut Document, at: NodeId, its: &Vault) -> NodeId {
    ui!(retain doc, at =>
        <div class="vault-line">
            if matches!(its.has, Has::Came | Has::Filed) {
                <i class="vault-good"><i:check/></i>
                <p><b>{if its.has == Has::Came { "214 are in" } else { "214 are in, and the file is deleted" }}</b><span>"38 were there twice, and 9 older ones lie behind their newer one"</span></p>
                <button class="act bare">"Undo"</button>
            } else {
                <p><b>"Cedar Bank shares its password with 4 other sites"</b></p>
                <button class="act bare vault-others">"2 more"</button>
                <button class="act">"Change it"</button>
            }
        </div>
    )
}

fn all(doc: &mut Document, at: NodeId, its: &Vault) -> NodeId {
    ui!(retain doc, at =>
        <div class="vault-all">
            <div class="vault-table scrolls soft-end"><div class="vault-in">
                <div class="vault-head">
                    <h2>"Vault"</h2>
                    <div class="vault-find"><i:search/><span>"Name or site"</span></div>
                    <button class="icon" title="Add" aria-label="Add"><i:plus/></button>
                    <button class="icon" title="More" aria-label="More"><i:more-horizontal/></button>
                </div>
                {|doc: &mut Document, at| line(doc, at, its)}
                <div class="vault-row vault-cols"><span>"Site"</span><span class="vault-who">"Signs in as"</span><span class="vault-may">"Agents"</span><span class="vault-last">"Last used"</span></div>
                for (n, it) in ALL.iter().enumerate(), key = it.name {
                    <button class="row vault-row" class:on={its.open && n == 0} on:click={press(|n| { let it = n.my::<Vault>(); it.open = !it.open; })}>
                        <span class="vault-of"><i>{|doc: &mut Document, at| boxes(doc, at, Some(&sign(n)))}</i><b class="fades">{it.name}</b></span>
                        <span class="vault-who fades">{it.who}</span>
                        <span class="vault-may">{it.agents}</span>
                        <span class="vault-last">{it.last}<i>if let Some(mark) = marks::maker(it.by) { <i:{mark}/> }</i></span>
                    </button>
                }
            </div></div>
            if its.open { {|doc: &mut Document, at| opened(doc, at)} }
        </div>
    )
}

fn opened(doc: &mut Document, at: NodeId) -> NodeId {
    let may = [("vault-never", "Never", 0_u8), ("vault-ask", "Ask me", 1), ("vault-always", "Always", 2)];
    let used = [("claude", "Receipt one cent off", "2 h"), ("claude", "Labels for the honey jars", "Tuesday"), ("", "You", "24 December")];
    ui!(retain doc, at =>
        <div class="vault-one scrolls">
            <div class="vault-one-head">
                <button class="icon vault-back" title="Back" aria-label="Back"><i:arrow-left/></button>
                <i class="vault-sign">{|doc: &mut Document, at| boxes(doc, at, Some(&sign(0)))}</i><h2>"Tidepool"</h2>
                <button class="act main">"Sign in"</button>
                <button class="icon vault-closes" title="Close" aria-label="Close"><i:x/></button>
            </div>
            <div class="vault-says"><span>"Name"</span><b class="fades">{ORDERS}</b><button class="icon" title="Copy" aria-label="Copy"><i:copy/></button></div>
            <div class="vault-says"><span>"Password"</span><b class="vault-dots">"••••••••••••"</b><button class="icon" title="Show it" aria-label="Show it"><i:view/></button><button class="icon" title="Copy" aria-label="Copy"><i:copy/></button></div>
            <div class="vault-says"><span>"Code"</span><b class="digits">"260 017"<i>"18 s"</i></b><button class="icon" title="Copy" aria-label="Copy"><i:copy/></button></div>
            <h3>"Agents sign in here"</h3>
            <div class="vault-several">{|doc: &mut Document, at| several(doc, at, "Agents", "several", may.map(|(id, says, it)| (id.into(), says.into(), it)), 1, |_, _| ())}</div>
            <p class="vault-quiet">"They never see the password."</p>
            <h3>"Last used"</h3>
            for (by, where_, when) in used.into_iter(), key = when {
                <div class="vault-used"><i>if let Some(mark) = marks::maker(by) { <i:{mark}/> }</i><span class="fades">{where_}</span><em>{when}</em></div>
            }
            <div class="vault-ends"><button class="act">"Change password"</button><button class="icon" title="More" aria-label="More"><i:more-horizontal/></button></div>
        </div>
    )
}

fn nothing(doc: &mut Document, at: NodeId, nova: &Nova, has: Has) -> NodeId {
    const FILE: &str = "Over a file";
    let from: &[(Option<Icon>, &str, &str, bool)] = match has {
        Has::Beside => &[
            (Some(marks::computer(Kind::Macbook)), "MacBook Pro", "214 that are not here", true),
            (None, "Chrome", FILE, false),
            (None, "Edge", FILE, false),
        ],
        Has::Alone => &[(None, "Chrome", FILE, true), (None, "Edge", FILE, false)],
        _ => &[
            (None, "Chrome", "", true),
            (None, "Edge", "", true),
            (Some(marks::computer(Kind::Desktop)), "Desk", "9 that are not here", true),
            (None, "Safari", FILE, false),
        ],
    };
    ui!(retain doc, at =>
        <div class="vault-first">
            <h2>"Bring your passwords in, once"</h2>
            <div class="vault-from">
                for (mark, name, many, on) in from.iter().copied(), key = name {
                    <div><i>{|doc: &mut Document, at| match mark {
                        Some(mark) => ui!(retain doc, at => <i:{mark}/>),
                        None => set_up::sign_at(doc, at, nova, name),
                    }}</i><b>{name}</b><span>{many}</span><em>if on { <i:check/> }</em></div>
                }
            </div>
            <button class="act main large">"Bring them in"</button>
            <button class="act bare">"From another password manager"</button>
        </div>
    )
}

/// The way through the file that Chrome saves.
fn file(doc: &mut Document, at: NodeId, nova: &Nova, has: Has) -> NodeId {
    let steps = [
        ("1", "Paste the copied address", "Ctrl+V, Enter"),
        ("2", "Press \"Download file\" there", "Windows may ask for your PIN"),
        ("3", "Save it in Downloads", ""),
    ];
    let waits = has == Has::Waits;
    ui!(retain doc, at =>
        <div class="vault-first">
            <i class="vault-big">{|doc: &mut Document, at| set_up::sign_at(doc, at, nova, "Chrome")}</i>
            <h2>{if waits { "Chrome is open" } else { "214 passwords from Chrome" }}</h2>
            if waits {
                <div class="vault-from vault-steps">
                    for (n, says, more) in steps.into_iter(), key = n { <div><i>{n}</i><b>{says}</b><span>{more}</span></div> }
                </div>
                <p class="vault-quiet">"Nova sees the file, brings it in and deletes it."</p>
                <button class="act bare">"Choose the file yourself"</button>
            } else {
                <p class="vault-quiet">"Windows Hello asks whether it is you. Then they are in, and the file is deleted."</p>
                <button class="act bare">"Not now"</button>
            }
        </div>
    )
}
