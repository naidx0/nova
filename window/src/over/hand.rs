//! What is held of one window while the hand is outside every window: a small window of its own under the hand. It takes
//! neither the keys nor a press. It is made when the hand goes out, only its place changes while the hand moves, and it is
//! closed when the pull is over, however that ends: nothing of it is kept.

use nova_desk::{Open, TabId};
use stencil_ui::{Document, ui};
use stencil_window::{Chrome, Doc, Level, Size, Vec2, WindowOptions};

use super::both;
use crate::nova::Nova;
use crate::{start, top};

/// As wide as a tab that never stood in the row, as high as one, and air for its shadow.
const WIDE: f32 = 160.0;
const HIGH: f32 = 34.0;
const AIR: f32 = 24.0;

pub(super) struct Card(Document);

impl Doc for Card {
    fn ui(&mut self) -> &mut Document {
        &mut self.0
    }
}

pub struct Hand {
    /// The window that it was taken from.
    of: u32,
    at: Vec2,
    /// It is seen: the hand is over no window.
    pub(super) lies: bool,
    /// Until there is a window for it.
    pub(super) card: Option<(Card, Size)>,
    window: Option<stencil_platform::Window>,
}

/// This tab is under the hand with its left edge and its top here, on the screens.
pub fn lies(nova: &mut Nova, tab: TabId, at: (f32, f32)) {
    let air = AIR * nova.larger();
    let at = Vec2::new(at.0 - air, at.1 - air);
    let there = both(|b| {
        let Some(it) = &mut b.hand else { return false };
        it.at = at;
        let hidden = !std::mem::replace(&mut it.lies, true);
        if let Some(window) = &it.window {
            window.set_position(at);
            if hidden {
                window.show(false);
            }
        }
        true
    });
    if there {
        return;
    }
    let Some(card) = nova.desk.tabs().iter().find(|it| it.id == tab).map(|it| card(nova, it)) else { return };
    both(|b| b.hand = Some(Hand { of: nova.no, at, lies: true, card: Some(card), window: None }));
    nova.system(|host| {
        // It may be over before its window could open.
        let Some(((card, size), at)) = both(|b| b.hand.as_mut().and_then(|it| Some((it.card.take()?, it.at)))) else {
            return;
        };
        let options = WindowOptions {
            title: "Nova".into(),
            size,
            min_size: size,
            background: stencil_ui::color::Rgba::TRANSPARENT,
            titlebar_height: 0.0,
            resizable: false,
            chrome: Chrome::Bare,
            level: Level::Floating,
            non_activating: true,
            click_through: true,
            position: Some(at),
            #[cfg(target_os = "macos")]
            text_accessories: false,
            ..WindowOptions::default()
        };
        let window = crate::pages::plain(|| stencil_window::open(host, card, Default::default(), &options, "hand"));
        both(|b| {
            if let Some(it) = &mut b.hand {
                if !it.lies {
                    window.hide();
                }
                it.window = Some(window);
            }
        });
    });
}

/// The tab with its sign and its name, as over the talk. Nothing of it changes while it is in the hand.
fn card(nova: &Nova, tab: &Open) -> (Card, Size) {
    let larger = nova.larger();
    let mut ui = start::paper();
    crate::signs::knows(&mut ui, &nova.desk);
    let (body, black) = (ui.body(), nova.desk.black_frame());
    ui.toggle_class(body, "ultra-dark", black);
    ui!(retain &mut ui, body =>
        <div class="window alone" style={format!("zoom: {larger}")}>
            <div class="carried glass" style={format!("width: {WIDE}px; padding-left: 12px; transform: translate({AIR}px, {AIR}px)")}>
                <span class="sign">{|doc: &mut Document, at| top::picture(doc, at, nova, tab)}</span>
                <span class="grows fades">{&*tab.look.name}</span>
            </div>
        </div>
    );
    (Card(ui), Size::new((WIDE + 2.0 * AIR) * larger, (HIGH + 2.0 * AIR) * larger))
}

/// The hand is over a window again.
pub fn rests() {
    both(|b| {
        if let Some(it) = &mut b.hand
            && std::mem::take(&mut it.lies)
            && let Some(window) = &it.window
        {
            window.hide();
        }
    });
}

/// It was let go or taken back.
pub fn ends() {
    if let Some(window) = both(|b| b.hand.take()).and_then(|it| it.window) {
        // Closing asks its document first, and nobody sees that.
        window.hide();
        // One empty view of the system stays for each pull, held by nothing of ours, and memory does not grow by it (28 December).
        window.request_close();
    }
}

/// The window that it was taken from closes.
pub fn leaves(of: u32) {
    if both(|b| b.hand.as_ref().is_some_and(|it| it.of == of)) {
        ends();
    }
}
