//! COMPONENTS A "Sidebar" with its workspace header, nav rows, collapsible channel sections, the
//! Direct list and the footer. Positions are the 102 vertical map in window coordinates minus 18.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, App, AppContext, Context, Div, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, Point, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, WindowControlArea,
};
use nova_kit::controls::{avatar, dot, face_stack, stack_face, signal_dot, fade_listener, hover_mix, hover_state, mix, on_press, press_state, pressed, row_fade_listener, Button, ListRow};
use nova_kit::controls::focus::KeyRing;
use nova_kit::overlays::context::ContextMenuExt;
use nova_kit::icons::{icon, Mark};
use nova_kit::typeface::{label, Role, SEP, SEP_GAP};
use nova_kit::{u, ActiveTheme, MarkState, Theme};

use crate::chrome::Chrome;

/// A row's glyph ([`Channel::glyph`]: a channel's `hashtag`, a thread's place) at `size`: a thread's is [`NAV_GLYPH`], a
/// channel's `#` [`CHANNEL_GLYPH`], a step under it.
fn kind_lead_at(key: &SharedString, glyph: &'static str, size: f32, ink: Hsla) -> Div {
    let k = key.clone();
    div().w(u(NAV_ICON)).flex().justify_center().debug_selector(move || format!("sb-hash-{k}")).child(icon(glyph, size, ink))
}

/// A channel row's `#` (channels read lighter than Pilots, which are the thickest): 16
/// in third text beside a name in the regular weight, so the list reads lighter than the Pilots over it.
pub const CHANNEL_GLYPH: f32 = 16.0;
/// The widest a channel's project tag grows ("Mobile app" is the right size, and no tag goes past one line): a
/// two-word name fits, a longer one ends in an ellipsis, so every tag stops
/// at the same line and the channel's name keeps the row.
pub const PROJECT_TAG_W: f32 = 84.0;
/// Where a section title (Pilots, Channels, Pinned ...) starts inside its header row: on the 4 px grid (11 until
/// Nov 23 2026, BRAND 6).
pub const SECTION_TITLE_X: f32 = LEAD_X;
/// The sidebar's lead edge inside a row (after Reason's: pinned left, which reads clean): where a
/// nav glyph's box starts, and where a section's name, a thread's title and its meta line start.
pub const LEAD_X: f32 = NAV_ICON_X - (NAV_GLYPH - NAV_ICON) / 2.;
/// The sidebar's text edge inside a row: where a nav label, a Pilot's or person's name and a channel's name start.
pub const TEXT_X: f32 = nova_kit::units::nav::label_x(NAV_ICON_X, NAV_ICON);
/// The tag's inset each side of its name (7 until Nov 23 2026, BRAND 6).
const TAG_PAD_X: f32 = 8.0;

/// Whether a project's whole name fits its tag under [`PROJECT_TAG_W`]; one that does not is left off the row.
pub fn tag_fits(project: &str, window: &Window) -> bool {
    tag_w(project, window) <= PROJECT_TAG_W
}

fn tag_w(project: &str, window: &Window) -> f32 {
    nova_kit::typeface::text_width(project, Role::CAPTION, window) + 2.0 * TAG_PAD_X
}

/// Whether a channel row shows its project tag: the tag fits its cap and the whole name, the tag and the row's light
/// (when it has one) all fit the row at its width. When both cannot, the tag leaves and the project shows on hover
/// (orchestrator, Nov 23 2026: a name cut to "factory-r..." to keep a tag is worse than no tag).
pub fn tag_shows(name: &str, role: Role, project: &str, light: bool, window: &Window) -> bool {
    // The name starts 37 in and the row keeps 10 on the right; the meta sits 8 after the name, its light 6 after the tag.
    let room = row_w() - SECTION_INSET - TEXT_X - 10.0;
    let need = nova_kit::typeface::text_width(name, role, window) + 8.0 + tag_w(project, window) + if light { 6.0 + PILL_H } else { 0.0 };
    tag_fits(project, window) && need <= room
}
/// A read channel's name: the row size in the regular weight. Unread it takes [`UNREAD_ROLE`].
pub const CHANNEL_ROLE: Role = Role { weight: gpui::FontWeight::NORMAL, ..SB_ROW };

/// The gap between a coding line's parts (the computer, the folder, the branch or newest answer): wider than a meta
/// line's SEP_GAP, so where a thread works and what it last did read as separate things.
pub const CODE_PART_GAP: f32 = 12.0;

/// The widest a coding line's leading part (its folder, its computer) stands before it too gives way: half the line.
const CODE_LEAD_MAX: f32 = 120.0;

/// A coding thread's second line (BRAND 10): its branch and where it stands in third text, a count ("+5 -2") in mono.
/// Its parts are joined with SEP and drawn a gap apart, never with a comma.
fn code_line(text: &SharedString, t: &Theme) -> Div {
    // The line is as tall as its slot: a box only as tall as the caption's own line cut the descenders ("g", "p") off.
    // It takes the room its row leaves and no more, so the branch has an edge to give way at.
    let mut d = div().h_full().flex_1().min_w_0().flex().items_center().gap(u(CODE_PART_GAP)).overflow_hidden().whitespace_nowrap();
    let words: Vec<&str> = text.split(SEP).filter(|p| !p.starts_with(['+', '-', '\u{2212}'])).collect();
    let last = words.last().copied();
    for part in text.split(SEP) {
        let count = part.starts_with(['+', '-', '\u{2212}']);
        // A leading part (the folder it works in, the computer) stays whole up to a cap; the last one gives way.
        let lead = !count && words.len() > 1 && Some(part) != last;
        let part = part.to_string();
        // The count stays whole; the branch gives way with an ellipsis (at Large it was cut mid-letter: "+30 -!").
        d = if count {
            d.child(label(part, Role::MONO_META, t.text3).flex_none().debug_selector(|| "sb-code-count".into()))
        } else {
            // Reason's subline (its type hierarchy reads clean): 12 at the
            // third ink, under the 13 title (was 13 in text 2, as loud as the title).
            let l = label(part, SUBLINE, t.text3).text_ellipsis().debug_selector(|| "sb-code-branch".into());
            d.child(if lead { l.flex_none().max_w(u(CODE_LEAD_MAX)) } else { l.flex_shrink(1.).min_w_0() })
        };
    }
    d
}

/// A thread line split before its trailing count ("feat/x | +30 -5" is "feat/x" and "+30 -5"); a line without one is
/// whole.
fn split_count(text: &str) -> (String, Option<String>) {
    match text.rsplit_once(SEP) {
        Some((head, tail)) if tail.starts_with(['+', '-', '\u{2212}']) => (head.to_string(), Some(tail.to_string())),
        _ => (text.to_string(), None),
    }
}

/// A line of SEP-joined parts in `role` and `ink`, a gap apart: each part whole but the last, which gives way with an
/// ellipsis (an archived thread's place and branch).
fn parts_line(text: &str, role: Role, ink: gpui::Hsla) -> Div {
    let parts: Vec<&str> = text.split(SEP).collect();
    let n = parts.len();
    div().flex().items_center().gap(u(SEP_GAP)).min_w_0().overflow_hidden().whitespace_nowrap().children(parts.into_iter().enumerate().map(|(i, p)| {
        let l = label(p.to_string(), role, ink);
        if i + 1 < n { l.flex_none() } else { l.flex_shrink(1.).min_w_0().text_ellipsis() }
    }))
}

/// The glyph a thread's status line opens with (T3 Code's rows): a pull request that waits in the theme's green, a
/// merged one in its merged ink, else the branch of a coding thread. A chat has none.
pub fn status_glyph(status: Option<SessionStatus>, code: bool, t: &Theme) -> Option<(&'static str, Hsla)> {
    match status {
        Some(SessionStatus::PrReady) => Some(("git-pull-request", t.ok)),
        Some(SessionStatus::Merged) => Some(("git-merge", t.merged)),
        Some(SessionStatus::Failed) => Some(("alert-circle", t.bad)),
        _ if code => Some(("git-branch", t.text3)),
        _ => None,
    }
}

/// The glyph a session row's second line opens with ([`status_glyph`]); a coding thread's branch glyph only while
/// the line starts with its branch.
pub fn line_glyph(ch: &Channel, status: Option<SessionStatus>, t: &Theme) -> Option<(&'static str, Hsla)> {
    status_glyph(status, ch.kind.is_code() && !ch.unbranched, t)
}

/// A channel's badge: its unread (and mention) count only, hidden at zero (not the total thread count).
pub fn badge(unread: Option<u32>) -> Option<u32> {
    unread.filter(|n| *n > 0)
}

/// The name of a channel or Direct row as Slack draws it: unread (or open) at weight 600 in full ink, read in the
/// row's plain weight and muted ink.
pub fn name_style(unread: bool, selected: bool, t: &Theme) -> (Role, Hsla) {
    if unread {
        (UNREAD_ROLE, t.text1)
    } else if selected {
        (SB_ROW, t.text1)
    } else {
        (SB_ROW, t.text2)
    }
}

/// An unread row's name: the row size at weight 500, the one weight above the row's in the sidebar (no bold anywhere
/// else).
pub const UNREAD_ROLE: Role = Role { weight: gpui::FontWeight::MEDIUM, ..SB_ROW };
/// A sidebar row's label (the sidebar ran long and Direct looked too big): 13 in
/// the UI weight, one step under the page's 14, so the sidebar reads as navigation, not as another thread list.
/// Good Company BRAND 5: a sidebar row is 14/18 at 500, second text; text when selected or unread.
pub const SB_ROW: Role = Role::SECONDARY;
/// A two-line row's second line: Reason's sidebar subline, 12 / 16.
pub const SUBLINE: Role = Role::CAPTION;

/// The mention pill: 16 tall, at least as wide, the ink colour (text 1) with the page colour on it: Slack's red count
/// in the xAI palette, never the accent blue.
pub const PILL_H: f32 = 18.0;

/// The right column every row's trailing mark sits in (the green dot, the "1" pill and the plain count did not
/// line up): one 18-wide slot per mark, the mark centred in it, so dots, pills and counts share a centre line.
pub fn trail(el: impl IntoElement) -> Div {
    div().flex_none().min_w(u(PILL_H)).flex().items_center().justify_center().child(el)
}
/// Where every mark at a row's end centres, in from its right edge: as far as a channel's inline # centres in from its
/// left, so the space beside the # on the left and the "..." on the right is the same either side. A light, the
/// "...", a pin, a folded head's light and Home's light share it; the settle check sits just before the "...".
pub fn end_c() -> f32 {
    LEAD_X + STATUS_GLYPH / 2.0
}
/// A [`trail`] slot's inset from its row's right edge, so the mark in it centres on [`end_c`].
pub fn trail_right() -> f32 {
    end_c() - PILL_H / 2.0
}

/// A count that tells the person something is new (a channel's mentions, a Direct row's messages, Activity's unread):
/// one pill everywhere, the signal with ink figures (ink on sky holds 9.8:1, BRAND 2). Every
/// notification wears one colour, the pill small, and past nine it reads "9+".
pub fn count_pill(n: u32, sel: String, t: &Theme) -> Div {
    // No numbers on a row. Anything new is the one blue light, the dot a waiting row wears.
    let _ = n;
    trail(div().debug_selector(move || sel).child(signal_dot(t.signal)))
}

/// What a channel row shows on its right: one light. Its run's state (needs you, failed), a mention, or plain unread
/// all read as the same signal dot (no numbers: anything new is the blue light), and a row
/// never wears two.
pub fn channel_meta(ch: &Channel, t: &Theme) -> Option<Div> {
    let dot_el = ch.dot(t).map(|(state, c)| {
        let key = ch.key.clone();
        // Good Company BRAND 2: a row that waits for you carries the signal dot; nothing else wears a status dot.
        let mark: gpui::AnyElement = signal_dot(c).into_any_element();
        trail(div().flex_none().debug_selector(move || format!("sb-dot-{state}-{key}")).child(mark))
    });
    let pill = badge(ch.mentions).filter(|_| dot_el.is_none()).map(|n| count_pill(n, format!("sb-mention-{}", ch.key), t));
    let ink_dot = (pill.is_none() && dot_el.is_none() && badge(ch.unread).is_some() && !ch.muted).then(|| {
        let key = ch.key.clone();
        trail(div().debug_selector(move || format!("sb-unread-dot-{key}")).child(signal_dot(t.signal)))
    });
    // 1242: a kept draft shows where the row's state trails, and only when nothing louder is there; the glyph stays.
    let draft = ch.draft.then(|| {
        let key = ch.key.clone();
        trail(div().debug_selector(move || format!("sb-draft-{key}")).child(icon("pencil", 12., t.text3)))
    });
    dot_el.or(pill).or(ink_dot).or(draft)
}

/// Reads a time (ms) as a local date: year, month 1 to 12, day.
type LocalDate = fn(i64) -> Option<(i16, i8, i8)>;

/// How the app reads a time (ms) as a local date (year, month 1 to 12, day): the scenes give it the system's zone. Unset
/// (a test, a scene with no app), a date is read in UTC.
static LOCAL_DATE: std::sync::Mutex<Option<LocalDate>> = std::sync::Mutex::new(None);

/// The app's reading of a time as a local date, for [`recency`].
pub fn on_local_date(f: fn(i64) -> Option<(i16, i8, i8)>) {
    *LOCAL_DATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
}

/// `ms` as a UTC date (year, month, day), the civil calendar's days from the epoch.
fn utc_date(ms: i64) -> (i16, i8, i8) {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((yoe + era * 400 + i64::from(m <= 2)) as i16, m as i8, d as i8)
}

fn local_date(ms: i64) -> (i16, i8, i8) {
    let f = *LOCAL_DATE.lock().unwrap_or_else(|e| e.into_inner());
    f.and_then(|f| f(ms)).unwrap_or_else(|| utc_date(ms))
}

/// A row's recency at its title line's end (T3 Code's sidebar time): "now" inside a minute, then "5m", "2h" and "3d",
/// and past a week the date, "Nov 23", with the year when it is another year's ("Nov 2025"). `now` and `at` in ms; a
/// time ahead of `now` (another computer's clock) reads "now".
pub fn recency(now: i64, at: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let min = (now - at).max(0) / 60_000;
    match min {
        0 => "now".into(),
        1..=59 => format!("{min}m"),
        60..=1439 => format!("{}h", min / 60),
        1440..=10_079 => format!("{}d", min / 1440),
        _ => {
            let ((y, m, d), (this_year, _, _)) = (local_date(at), local_date(now));
            let month = MONTHS[(m as usize).clamp(1, 12) - 1];
            if y == this_year { format!("{month} {d}") } else { format!("{month} {y}") }
        }
    }
}

/// Now, in ms, as a row's [`Channel::active_at`] is kept.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// A count as a row shows it: past 99 it reads "99+" (1236), so a long backlog never widens the row.
pub fn count_text(n: u32) -> String {
    if n > 99 {
        "99+".into()
    } else {
        n.to_string()
    }
}

/// The hover tooltip of a section header: the total thread count lives here, not in a badge.
pub fn threads_tip(n: usize) -> String {
    format!("{n} thread{}", if n == 1 { "" } else { "s" })
}

/// Every place the sidebar can take you.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Route {
    NewThread,
    Home,
    /// The Activity page (Slack's): mentions, replies, reactions and approvals in time order, under Home in the nav.
    Activity,
    Automations,
    /// An Automations page by path ("new/schedule", "detail/<id>", "run/<id>/<n>", "table"); Automations is a tab of
    /// Factory, so the sidebar lights the Factory row for all of them.
    Automation(SharedString),
    Factory,
    Channel(SharedString),
    Dm(SharedString),
    Settings,
    /// A Settings page by its slug ("account", "pilot/researcher"); `Settings` is the settings nav list, or beside the
    /// nav (960 px and wider) the page used last (#613).
    SettingsPage(SharedString),
    /// A full-pane page reached from the sidebar's bottom-left menu ("people", "team", "skills", or one of
    /// their sub-paths such as "people/asks"): drawn in the main column like Home, with no Settings rail.
    Page(SharedString),
    /// Search everywhere (112) with its query.
    Search(SharedString),
    /// The 001 foundations sheet (header "Design tokens", Home selected in the reference).
    Tokens,
    /// A foundations reference (002 to 013): the overlay that screen shows, staged over the real channel scene (102,
    /// #site-launch), over the page its stage names, or on a bare kit sheet. The sidebar lights the row of the page
    /// under the overlay, as that page's own scene does.
    Foundation(&'static str),
    /// A child thread under a channel: (channel, thread). Drawn as an indented row under its
    /// channel while it is open (201-216 "pricing-editor" under # nova-pricing).
    Thread(SharedString, SharedString),
    /// A surface opened on a host page: (host, surface key), e.g. the Files pane of a thread or
    /// the browser beside a DM. The sidebar selects the host.
    Surface(Box<Route>, SharedString),
}

impl Route {
    /// The route the sidebar shows as selected for this one.
    pub fn host(&self) -> &Route {
        match self {
            Route::Surface(host, _) => host.host(),
            r => r,
        }
    }

    /// Where an old route to a page that left Settings opens now: `SettingsPage("people…" | "team…" | "skills…")` is
    /// that [`Route::Page`], sub-path kept, and Settings, Members (`access`) is Team. Metrics (it was unclear what it
    /// meant and how to reach it) is part of the workspace's Usage now, so its old routes open Settings, Usage. Memory
    /// is a view of Home now, so Settings, Memory and the old page's sub-paths open it ([`memory`]). `None` keeps the
    /// route.
    pub fn moved(&self) -> Option<Route> {
        match self {
            Route::Page(slug) | Route::SettingsPage(slug) if slug.split('/').next() == Some(METRICS_MOVED) => Some(Route::SettingsPage("usage".into())),
            Route::SettingsPage(slug) if is_page(slug) => Some(Route::Page(slug.clone())),
            Route::SettingsPage(slug) if slug.split('/').next() == Some(MEMBERS_MOVED) => Some(Route::Page("team".into())),
            Route::SettingsPage(slug) if slug.split('/').next() == Some(MEMORY) => Some(Route::Page(MEMORY.into())),
            Route::Page(slug) if slug.split('/').next() == Some(MEMORY) && slug.as_ref() != MEMORY => Some(Route::Page(MEMORY.into())),
            // docs/sidebar-clean-plan.md slice 4: Activity's page is gone (a mention lights its own chat; Needs you is
            // Home's). The Routines page stays its own route, opened from Settings, Routines.
            Route::Activity => Some(Route::Home),
            _ => None,
        }
    }
}

/// The pages that live outside Settings, in the bottom-left menu's order: (slug, icon, label).
pub const PAGES: &[(&str, &str, &str)] = &[("people", "user", "People"), ("team", "users", "Team"), ("skills", "sparkle", "Skills")];

/// Memory's slug: the fourth view of Home's switch (Home, Docs, Usage, Memory), drawn as its own page
/// (`Route::Page(MEMORY)`), never a Settings page; Settings, Memory opens it ([`Route::moved`]).
pub const MEMORY: &str = "memory";

/// The Memory view's route.
pub fn memory() -> Route {
    Route::Page(MEMORY.into())
}

/// Whether `route` is drawn under Home's row: the tokens sheet, and Memory, a view of Home's switch.
pub fn under_home(route: &Route) -> bool {
    *route == Route::Tokens || *route == memory()
}

/// The old Metrics page's slug: its routes open Settings, Usage ([`Route::moved`]).
pub const METRICS_MOVED: &str = "metrics";

/// The old Settings, Members page's slug: Team holds a workspace's people now, so its routes open Team
/// ([`Route::moved`]).
pub const MEMBERS_MOVED: &str = "access";

/// Whether `slug` (a Settings slug or sub-path) names one of [`PAGES`].
pub fn is_page(slug: &str) -> bool {
    let head = slug.split('/').next().unwrap_or("");
    PAGES.iter().any(|p| p.0 == head)
}

pub struct NavItem {
    pub icon: &'static str,
    pub label: SharedString,
    /// A key ("Cmd-N", drawn only while the row is hovered or holds the keyboard) or a count.
    pub meta: Option<SharedString>,
    pub route: Route,
}

/// What a row in Channels or Threads is (BRAND 10): the icon its row starts with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A room of people and Pilots: `hashtag`, one line.
    #[default]
    Channel,
    /// A chat with whoever is called in: `chat`, one line.
    Chat,
    /// A coding thread on this computer: `laptop`, two lines.
    Code,
    /// A coding thread on a cloud computer: `cloud`, two lines.
    Cloud,
}

impl Kind {
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Channel => "hashtag",
            Kind::Chat => "chat",
            Kind::Code => "laptop",
            Kind::Cloud => "cloud",
        }
    }

    /// A coding thread: two lines in the sidebar, and it opens with its panel.
    pub fn is_code(self) -> bool {
        matches!(self, Kind::Code | Kind::Cloud)
    }
}

/// The two sections between Pilots and People (BRAND 10), in their order.
pub const CHANNELS: &str = "Channels";
pub const THREADS: &str = "Threads";
/// A chat's second line before anything was said in it (Reason's empty row; it used to read "Chat").
pub const NO_MESSAGES: &str = "No messages yet";
/// A folded section's last row (Reason's words; BRAND 10 said "See all" until Nov 27 2026).
pub const SHOW_MORE: &str = "Show more";

#[derive(Default)]
pub struct Channel {
    /// What the route carries (`Route::Channel(key)`): the name for samples, `t<thread id>` for the store's threads.
    pub key: SharedString,
    pub name: SharedString,
    pub live: bool,
    /// Messages since the person last read it: the name at weight 600 in full ink (Slack), no count.
    pub unread: Option<u32>,
    /// Messages that mention the person: the one count a channel row shows, an ink pill on the right (Slack).
    pub mentions: Option<u32>,
    /// Its run waits on the person (an approval): an amber dot that outranks live (1235).
    pub needs: bool,
    /// Its last run failed: a red dot, under live (1235).
    pub failed: bool,
    /// The composer holds unsent text for this row (1242): a quiet pencil trails the row; its glyph stays.
    pub draft: bool,
    pub kind: Kind,
    /// The project it works in, by name: a channel's row says it on the right; a coding thread is made inside it.
    pub project: Option<SharedString>,
    /// A coding thread's second line: its branch and where it stands ("feat/pricing | +5 -2", "PR ready"), parts joined by SEP.
    pub line: Option<SharedString>,
    /// The channel a thread was started from (its route key): the thread lists in Threads, never under the channel.
    pub from: Option<SharedString>,
    /// The icon the person gave the row in place of its kind's; `None` draws its place.
    pub icon: Option<&'static str>,
    /// Where a thread runs, as that place's icon (never a text block; always the environment it runs on): this
    /// computer's or a linked one's icon as Settings > Where
    /// shows it, `cloud`, or `server`. The scenes read it from the store; `None` (a channel, a sample) draws
    /// [`Channel::glyph`]'s stand-in.
    pub place: Option<&'static str>,
    /// The computer it runs on, by the name Settings > Where gives it: the place glyph's tooltip, and a right-click on
    /// that glyph edits the computer's name and icon ([`on_computer`]). `None` (a channel, the cloud, a sample) has neither.
    pub computer: Option<SharedString>,
    /// A coding thread with no branch of its own: its line is its newest answer or its project, so no branch glyph
    /// leads it (an answer must never read as a branch name).
    pub unbranched: bool,
    /// A coding thread's project tile (plan section 14): drawn where the laptop or cloud stood, unless the person gave
    /// the row an icon of its own. `None` (no project) keeps the kind's glyph.
    pub tile: Option<nova_kit::project_tile::ProjectTile>,
    /// When the person settled it (ms), T3 Code's settle: it leaves its section for the Threads head's settled list,
    /// newest first, until they restore it or write to it again. `None` while it is not settled.
    pub settled_at: Option<i64>,
    /// The colour the person gave it (a `project_look` palette hex): its lead glyph wears it.
    pub color: Option<u32>,
    /// The person muted it (Slack): its name reads quieter and new messages light nothing; a mention still counts.
    pub muted: bool,
    /// Its latest activity (ms): the row's title line ends on how long ago that was ([`recency`]), as T3 Code's rows.
    pub active_at: Option<i64>,
}

impl Channel {
    /// The row's glyph wherever a thread shows: the icon the person gave it, else where it runs; a channel's `#`. A
    /// thread with no place read (a sample) stands on a laptop, or the cloud for a cloud one; never a chat bubble.
    pub fn glyph(&self) -> &'static str {
        self.icon.or(self.place).unwrap_or(match self.kind {
            Kind::Channel => "hashtag",
            Kind::Cloud => "cloud",
            Kind::Chat | Kind::Code => "laptop",
        })
    }

    /// Where the row goes: a thread a channel started opens as that channel's thread, anything else as itself.
    pub fn route(&self) -> Route {
        match &self.from {
            Some(p) => Route::Thread(p.clone(), self.key.clone()),
            None => Route::Channel(self.key.clone()),
        }
    }

    /// Whether the person settled it.
    pub fn settled(&self) -> bool {
        self.settled_at.is_some()
    }

    /// Whether the row reads as unread: anything since the last read, or a mention.
    pub fn is_unread(&self) -> bool {
        (badge(self.unread).is_some() && !self.muted) || badge(self.mentions).is_some()
    }

    /// The row's state dot, if any: needs you (amber) over working (green) over failed (red); none leaves the unread count.
    pub fn dot(&self, t: &Theme) -> Option<(&'static str, Hsla)> {
        // A live run is not a call for the person; a wait or a failure is, and both wear the one signal.
        if self.needs {
            Some(("needs", t.signal))
        } else if self.failed {
            Some(("failed", t.signal))
        } else {
            None
        }
    }
}

pub struct Section {
    pub title: SharedString,
    pub channels: Vec<Channel>,
}

pub enum DmWho {
    Pilot(Mark),
    Person { initials: SharedString, fill: u32 },
    /// A group chat (394): a stacked face of its first members (people's initials, Pilots' marks, agents' logos).
    Group(Vec<nova_kit::overlays::Lead>),
}

pub struct Dm {
    /// What the route carries (`Route::Dm(key)`): the name for samples, the pilot's id for the store's.
    pub key: SharedString,
    pub who: DmWho,
    pub name: SharedString,
    pub status: SharedString,
    pub working: bool,
    /// The pilot's live state, drawn by the animated mark (people stay still).
    pub live: MarkState,
    /// Messages since the person last opened it (1236): a count on the right and the name at weight 600, as Slack.
    pub unread: Option<u32>,
    /// A person's presence (1239): a dot on the face's corner.
    pub presence: Option<Presence>,
    /// A bot's latest message, one line (Reason's teammate row): its row's second line. `None` keeps one line.
    pub latest: Option<SharedString>,
}

impl Dm {
    /// A bot: drawn in the Pilots block under the nav, not in Direct.
    pub fn is_pilot(&self) -> bool {
        matches!(self.who, DmWho::Pilot(_))
    }

    /// Whether the row is two lines (Reason R2): a bot, unless "Bigger Pilot rows" is off, its status or
    /// latest message under its name. A person and a group are two lines too, so every face
    /// in the sidebar is a Pilot's.
    pub fn two_line(&self, small_pilots: bool) -> bool {
        !small_pilots || !self.is_pilot()
    }

    /// A row's second line, only what the data has. A bot: its status while it works ("Working on the launch page"), else
    /// its latest message, else its status ("Idle"). A person: their latest message, else their presence ("Active",
    /// "Away"). A group: its latest message, else who is in it ("2 people, 1 Pilot").
    pub fn second_line(&self) -> SharedString {
        let latest = self.latest.clone().filter(|l| !l.is_empty());
        match (&self.who, latest) {
            (DmWho::Pilot(_), Some(l)) if !self.working => l,
            (DmWho::Pilot(_), _) => self.status.clone(),
            (_, Some(l)) => l,
            (DmWho::Person { .. }, None) => match self.presence {
                Some(Presence::Online) => "Active".into(),
                Some(Presence::Away) => "Away".into(),
                None => self.status.clone(),
            },
            (DmWho::Group(_), None) => self.status.clone(),
        }
    }
}

/// A session's state on its row's second line (Reason R2): a dot and a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionStatus {
    Working,
    NeedsYou,
    PrReady,
    Merged,
    /// Its last run failed.
    Failed,
    /// Its run was stopped before it finished.
    Stopped,
    /// It was at work on another of the person's computers when the link to that computer dropped.
    Off,
}

impl SessionStatus {
    /// Every status, in the order a tray ranks them most urgent first.
    pub const ALL: [SessionStatus; 7] = [SessionStatus::NeedsYou, SessionStatus::Failed, SessionStatus::Working, SessionStatus::Off, SessionStatus::PrReady, SessionStatus::Stopped, SessionStatus::Merged];

    /// The state a status line names in its first part ("PR ready", "Merged | 3 files"), when it names one.
    pub fn from_line(line: &str) -> Option<SessionStatus> {
        let head = line.split(SEP).next().unwrap_or_default();
        SessionStatus::ALL.into_iter().find(|s| s.word() == head)
    }

    pub fn word(self) -> &'static str {
        match self {
            SessionStatus::Working => "Working",
            SessionStatus::NeedsYou => "Needs you",
            SessionStatus::PrReady => "PR ready",
            SessionStatus::Merged => "Merged",
            SessionStatus::Failed => "Failed",
            SessionStatus::Stopped => "Stopped",
            SessionStatus::Off => "Off",
        }
    }

    /// The one place a stored thread status (core `ThreadStatus` text) becomes a session's state: queued and running
    /// work, waiting (or an approval asked of the person, `needs`) needs you, failed fails, stopped stops, off (its computer
    /// went while it worked, `peers::env::OFF`) is off; idle and done say nothing of their own (PR ready and Merged come from the PR, not the run).
    pub fn from_thread(status: &str, needs: bool) -> Option<SessionStatus> {
        if needs {
            return Some(SessionStatus::NeedsYou);
        }
        match status {
            "queued" | "running" => Some(SessionStatus::Working),
            "waiting" => Some(SessionStatus::NeedsYou),
            "failed" => Some(SessionStatus::Failed),
            "stopped" => Some(SessionStatus::Stopped),
            "off" => Some(SessionStatus::Off),
            _ => None,
        }
    }

    /// The ink of a state's word or glyph: second text, every one (Good Company BRAND.md 8: no dot and no colour, the
    /// words carry the meaning; the one that waits for a person wears the `alert-circle` icon).
    pub fn ink(self, t: &Theme) -> Hsla {
        t.text2
    }
}

/// What the sidebar knows of a session (a thread under its channel) beyond its title: its state and files changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub key: SharedString,
    pub status: Option<SessionStatus>,
    pub files: Option<u32>,
}

/// How a settled thread ended, as its archive row says it (the row gives more than a title): its pull request's last
/// read state, else a run that stopped or failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    Merged,
    PrOpen,
    Draft,
    Closed,
    Stopped,
    Failed,
}

impl Ending {
    /// From a stored pull request state (`open`, `draft`, `merged`, `closed`) and the thread's run status. A thread with
    /// no PR read and no stopped or failed run says nothing (never a guess).
    pub fn of(pr_state: Option<&str>, status: &str) -> Option<Ending> {
        match (pr_state, status) {
            (Some("merged"), _) => Some(Ending::Merged),
            (Some("open"), _) => Some(Ending::PrOpen),
            (Some("draft"), _) => Some(Ending::Draft),
            (Some("closed"), _) => Some(Ending::Closed),
            (_, "stopped") => Some(Ending::Stopped),
            (_, "failed") => Some(Ending::Failed),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Ending::Merged => "PR merged",
            Ending::PrOpen => "PR open",
            Ending::Draft => "Draft PR",
            Ending::Closed => "PR closed",
            Ending::Stopped => "Stopped",
            Ending::Failed => "Failed",
        }
    }

    /// Its glyph and ink: a session row's PR glyphs ([`status_glyph`]), the rest in third text.
    pub fn glyph(self, t: &Theme) -> (&'static str, Hsla) {
        match self {
            Ending::Merged => ("git-merge", t.merged),
            Ending::PrOpen => ("git-pull-request", t.ok),
            Ending::Draft => ("pr-draft", t.text3),
            Ending::Closed => ("x-circle", t.text3),
            Ending::Stopped => ("stop", t.text3),
            Ending::Failed => ("alert-circle", t.bad),
        }
    }
}

/// What the archive box says of a settled thread besides its title and when it settled: who ran
/// it, the other computer it ran on, its branch and how it ended. Each is what the store holds, never a guess.
#[derive(Clone, Debug, PartialEq)]
pub struct Settled {
    pub key: SharedString,
    /// The Pilot or agent that ran it: its mark or logo, and its name.
    pub by: Option<(nova_kit::overlays::Lead, SharedString)>,
    /// The linked computer it ran on; `None` is this one (or the cloud, for a cloud thread).
    pub computer: Option<SharedString>,
    pub branch: Option<SharedString>,
    pub end: Option<Ending>,
}

/// Where a settled thread ran, in words: the other computer's name, the cloud, else this computer; then its branch.
pub fn settled_where(ch: &Channel, s: Option<&Settled>) -> String {
    let place = match (s.and_then(|s| s.computer.as_ref()), ch.kind) {
        (Some(c), _) => c.to_string(),
        (None, Kind::Cloud) => "Cloud".to_string(),
        (None, _) => "This computer".to_string(),
    };
    std::iter::once(place).chain(s.and_then(|s| s.branch.as_ref()).map(ToString::to_string)).collect::<Vec<_>>().join(SEP)
}

/// "3 files", "1 file".
pub fn files_text(n: u32) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

/// A person's presence dot (1239): filled when online, a hairline ring when away; offline draws none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Presence {
    Online,
    Away,
}

pub struct SidebarModel {
    pub workspace: SharedString,
    /// The workspace tile (marks::workspace; MARKS.md 3.4).
    pub logo: nova_kit::marks::Logo,
    pub nav: Vec<NavItem>,
    pub sections: Vec<Section>,
    pub direct: Vec<Dm>,
    pub user: (SharedString, SharedString, u32),
    /// Appearance "Bigger Pilot rows" off (BRAND 18): Pilot rows are one line at the row pitch. Audit r2 #51: it no
    /// longer changes any other row (the old compact sidebar's 28 and 36 rows broke rule 20).
    pub small_pilots: bool,
    /// Settings > General "Show pilot marks in sidebar".
    pub show_marks: bool,
    /// Settings > General "Rows per section" (BRAND 10): a section shows this many rows, then "See all"; `usize::MAX`
    /// is all of them.
    pub rows_per_section: usize,
    /// The Pinned block under the nav, top to bottom: the routes of the rows the person pinned (a thread or channel, a
    /// Pilot or person, a page). A pinned row is drawn there and not in its own section.
    pub pinned: Vec<Route>,
    /// Where the Direct list sits among the sections (`None` or past the end: last).
    pub direct_at: Option<usize>,
    /// The places the person opened last, newest first, by their rows' keys: Search opens on them.
    /// The sidebar draws no Recent block.
    pub recent: Vec<SharedString>,
    /// The footer pill's providers: every signed-in provider, in the Providers page's order, with the used share of
    /// its window nearest its limit. Empty: the pill is a bare ring that still opens Usage.
    pub usage: Vec<UsageMark>,
    /// What is known of the sessions under channels (Reason R2): a session row reads its state and file count here.
    pub sessions: Vec<Session>,
    /// What the archive box says of each settled thread besides its title.
    pub settled: Vec<Settled>,
    /// The thread each working Pilot is in, by row keys (`(Pilot, thread)`): a Pilot that needs the person there is the
    /// same ask as that thread's row, counted once.
    pub works_in: Vec<(SharedString, SharedString)>,
}

/// One signed-in provider in the footer pill: its kit mark ("claude", "codex"), its name ("Claude Code") and the used
/// share (0..1) of its window nearest its limit; `None` when it reports no window.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageMark {
    pub logo: SharedString,
    pub name: SharedString,
    pub used: Option<f32>,
}

/// A pinned row as the sidebar draws it.
pub enum PinnedRow<'a> {
    Channel(usize, &'a Channel),
    Dm(&'a Dm),
    Page(&'a NavItem),
}

impl SidebarModel {
    /// Whether `route` is drawn in the Pinned block.
    pub fn is_pinned(&self, route: &Route) -> bool {
        self.pinned.contains(route)
    }

    /// The pinned rows that still exist, in the block's order (an archived thread's pin draws nothing).
    pub fn pinned_rows(&self) -> Vec<(Route, PinnedRow<'_>)> {
        self.pinned
            .iter()
            .filter_map(|r| {
                let row = match r {
                    Route::Channel(k) => self.sections.iter().enumerate().find_map(|(si, s)| s.channels.iter().find(|c| c.key == *k).map(|c| PinnedRow::Channel(si, c))),
                    Route::Dm(k) => self.direct.iter().find(|d| d.key == *k).map(PinnedRow::Dm),
                    r => self.nav.iter().find(|n| n.route == *r).map(PinnedRow::Page),
                }?;
                Some((r.clone(), row))
            })
            .collect()
    }

    /// What the archive box says of settled thread `key`, when the model knows more than its title.
    pub fn settled_of(&self, key: &str) -> Option<&Settled> {
        self.settled.iter().find(|s| s.key.as_ref() == key)
    }

    /// Whether any row is settled: the Threads head then holds its archive box.
    pub fn has_settled(&self) -> bool {
        self.sections.iter().flat_map(|s| &s.channels).any(Channel::settled)
    }

    /// A session row's second line, `key` its thread: the model's [`Session`], else what its listed thread's flags
    /// say (needs you over working); nothing known leaves the row one line (no invented text).
    pub fn session_line(&self, key: &str) -> (Option<SessionStatus>, Option<u32>) {
        if let Some(s) = self.sessions.iter().find(|s| s.key.as_ref() == key) {
            return (s.status, s.files);
        }
        let ch = self.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == key);
        // Needs you over failed over working: what asks the person first.
        let status = ch.and_then(|c| {
            if c.needs {
                Some(SessionStatus::NeedsYou)
            } else if c.failed {
                Some(SessionStatus::Failed)
            } else if c.live {
                Some(SessionStatus::Working)
            } else {
                None
            }
        });
        (status, None)
    }

    /// The row an open route lights: the thread's own row (a coding thread lists in Threads), else the row of the
    /// channel it was opened from (a reply or an aside lists no row of its own).
    pub fn lit(&self, route: &Route) -> Option<SharedString> {
        let listed = |k: &SharedString| self.sections.iter().flat_map(|s| &s.channels).any(|c| c.key == *k);
        match route.host() {
            Route::Channel(k) => Some(k.clone()),
            Route::Thread(parent, thread) => Some(if listed(thread) { thread.clone() } else { parent.clone() }),
            _ => None,
        }
    }

    /// The second line of coding thread `ch`: its own line, else what is known of its session in words.
    pub fn code_line(&self, ch: &Channel) -> Option<SharedString> {
        if !ch.kind.is_code() {
            return None;
        }
        if ch.line.is_some() {
            return ch.line.clone();
        }
        let (st, files) = self.session_line(&ch.key);
        let words: Vec<String> = st.map(|s| s.word().to_string()).into_iter().chain(files.map(files_text)).collect();
        (!words.is_empty()).then(|| words.join(SEP).into())
    }

    /// The second line of a row in Threads (a thread is always two lines, as T3 Code and Reason list
    /// them): a coding thread's line, a chat's own line, else where it runs in a word. A channel's is its latest
    /// activity, as Reason's rows show under their sections, else No messages yet.
    pub fn thread_line(&self, ch: &Channel) -> Option<SharedString> {
        match ch.kind {
            Kind::Channel => Some(ch.line.clone().unwrap_or_else(|| NO_MESSAGES.into())),
            Kind::Chat => Some(ch.line.clone().unwrap_or_else(|| NO_MESSAGES.into())),
            Kind::Code => Some(self.code_line(ch).unwrap_or_else(|| "This computer".into())),
            Kind::Cloud => Some(self.code_line(ch).unwrap_or_else(|| "Cloud".into())),
        }
    }

    /// The height of row `ch`: a thread is two lines (48), a channel one.
    pub fn row_h(&self, ch: &Channel, pitch: f32) -> f32 {
        if TWO_LINE_THREADS.with(std::cell::Cell::get) && self.thread_line(ch).is_some() { row::h() } else { pitch }
    }

    /// Whether block `b` of [`Self::blocks`] draws at all (no empty header: a section's header hides when it has no
    /// rows, and a collapsed section keeps its header): People with a person or group to list, a section with a row to
    /// list (folded or not), and Threads always (its header stays even with no thread open).
    pub fn shows(&self, b: Option<usize>) -> bool {
        match b {
            // People always: its + is Add friend.
            None => true,
            Some(si) => self.sections.get(si).is_some_and(|s| s.title.as_ref() == THREADS || s.channels.iter().any(|c| !c.settled() && !self.is_pinned(&c.route()))),
        }
    }

    /// The blocks under the Pinned one, top to bottom: each section by index, and Direct (`None`). Unplaced, People
    /// is last, under Threads (Threads above People, People at the bottom; it had sat above Threads); a person's drag
    /// places it.
    pub fn blocks(&self) -> Vec<Option<usize>> {
        let mut out: Vec<Option<usize>> = (0..self.sections.len()).map(Some).collect();
        out.insert(self.direct_at.unwrap_or(usize::MAX).min(self.sections.len()), None);
        out
    }
}

/// A row or section header in the sidebar, for its context menu and for drag and drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidebarTarget {
    /// A thread row: its section's index and its route key.
    Thread { section: usize, key: SharedString },
    /// A section's header.
    Section(usize),
    /// A Direct row, by its route key.
    Dm(SharedString),
    /// The Direct list's header.
    Direct,
    /// A row of the Pinned block, by its place there.
    Pinned(usize),
    /// The Pinned header: a row dropped here is pinned last (a drop zone while a row is dragged and nothing is pinned).
    PinnedHeader,
    /// A page's row (a nav row, or a pinned page), by its route.
    Page(Route),
    /// The end of the sidebar: a section dropped here goes last.
    End,
}

/// What a drag in the sidebar carries: the row or section, and the words its preview shows.
#[derive(Clone, Debug)]
pub struct SidebarDrag {
    pub what: SidebarTarget,
    pub title: SharedString,
}

thread_local! {
    /// The sidebar drag in flight (set when it starts), so rows draw the drop line on the side the
    /// item will land.
    static DRAGGING: RefCell<Option<SidebarTarget>> = const { RefCell::new(None) };
}

/// The sidebar item being dragged now.
pub fn dragging(cx: &App) -> Option<SidebarTarget> {
    if !cx.has_active_drag() {
        return None;
    }
    DRAGGING.with(|d| d.borrow().clone())
}

/// The floating copy of a dragged row: its name on a raised pill under the pointer.
pub struct DragPreview {
    title: SharedString,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .h(u(30.))
            .max_w(u(row_w()))
            .px(u(12.))
            .flex()
            .items_center()
            .rounded(u(nova_kit::units::radius::SIDEBAR_ROW))
            .bg(t.raised)
            .border(nova_kit::units::hair(0.5))
            .border_color(t.border_popover)
            .shadow(t.shadow_popover())
            .opacity(0.94)
            .child(label(self.title.clone(), Role::ROW, t.text1).whitespace_nowrap().text_ellipsis())
    }
}

/// Where a new name goes once the person renames themselves bottom-left (the app sets it: its settings store).
static SAVE_NAME: std::sync::Mutex<Option<fn(&str)>> = std::sync::Mutex::new(None);

/// What the profile row opens (the app sets it), given the row's bounds in layer px; unset, the row opens Settings > Account.
#[allow(clippy::type_complexity)] // one-off callback slot
static PROFILE: std::sync::Mutex<Option<fn(nova_kit::overlays::place::Rect, &mut Window, &mut App)>> = std::sync::Mutex::new(None);

/// The app's popover for the profile row.
pub fn on_profile(open: fn(nova_kit::overlays::place::Rect, &mut Window, &mut App)) {
    *PROFILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(open);
}

/// What a click on your face in the profile row opens (the app sets it: your picture), given the disc's bounds in layer
/// px; unset, it opens Settings > Account.
#[allow(clippy::type_complexity)] // one-off callback slot
static AVATAR: std::sync::Mutex<Option<fn(nova_kit::overlays::place::Rect, &mut Window, &mut App)>> = std::sync::Mutex::new(None);

/// What a right-click on a thread row's place glyph opens (the app sets it: the computer's name and icon), given the
/// row's key and the pointer (window px).
#[allow(clippy::type_complexity)] // one-off callback slot
static COMPUTER: std::sync::Mutex<Option<fn(SharedString, Point<Pixels>, &mut Window, &mut App)>> = std::sync::Mutex::new(None);

/// The app's editor for the computer a thread row runs on.
pub fn on_computer(open: fn(SharedString, Point<Pixels>, &mut Window, &mut App)) {
    *COMPUTER.lock().unwrap_or_else(|e| e.into_inner()) = Some(open);
}

/// The app's picker for your face in the profile row.
pub fn on_avatar(open: fn(nova_kit::overlays::place::Rect, &mut Window, &mut App)) {
    *AVATAR.lock().unwrap_or_else(|e| e.into_inner()) = Some(open);
}

/// The account disc (28) centres on the leading column: the row sits at ROW_X, the disc PROFILE_DISC_X into it.
const PROFILE_DISC: f32 = 28.0;
const PROFILE_DISC_X: f32 = LEAD_CX - PROFILE_DISC / 2.0;
const PROFILE_NAME_X: f32 = PROFILE_DISC_X + PROFILE_DISC + 10.0;
/// The profile row, and the "N working" line over it, hugging the bottom left so the fade does not start too high:
/// the row is 44 with its disc 8 off the floor (was 48 and 10), and the work line sits right on it (was 8 higher).
const PROFILE_H: f32 = 44.0;
const WORK_H: f32 = 26.0;
/// The profile's disc, name, usage button and gear are each 28, centred in the profile row.
const FOOT_INSET: f32 = (PROFILE_H - 28.0) / 2.0;
/// The foot had too little space under it: the foot's controls stand one
/// foot, 16, over the floor, as every chat box does (the book's "one foot, 16, over the floor everywhere") and as far
/// as the disc stands from the left edge; the profile row sits that much less its own inset above the floor.
const FOOT_FLOOR: f32 = nova_kit::units::sp_8 - FOOT_INSET;
/// The pinned footer's height, with and without the work line: the rows scroll above it.
pub fn foot_h(busy: bool) -> f32 {
    if busy { PROFILE_H + WORK_H + FOOT_FLOOR } else { PROFILE_H + FOOT_FLOOR }
}
/// The footer's usage pill (clear, and for multiple providers): one small ring per signed-in
/// provider around its kit mark, at most [`PILL_RINGS`] and then "+N", nearest its limit first. No numbers, except
/// beside a ring at [`WARN_USED`] or more, which turns the warning tone. A click opens the Usage popover over it.
pub const USAGE_PILL_H: f32 = 24.0;
/// A provider's small ring, its band and the mark inside it: the ring sits two px inside the pill's hairline,
/// concentric with its round end.
const MARK_RING: f32 = 18.0;
const RING_STROKE: f32 = 2.0;
const MARK_LOGO: f32 = 10.0;
/// The pill's hairline, its inset to the first ring, the gap between its parts, and the room after words at its end.
const PILL_LINE: f32 = 1.0;
const PILL_PAD: f32 = 2.0;
const PILL_GAP: f32 = 4.0;
const PILL_WORDS_END: f32 = 6.0;
/// At most this many rings; the rest are counted "+N".
pub const PILL_RINGS: usize = 3;
/// A ring at this used share or more warns and shows its percent.
pub const WARN_USED: f32 = 0.90;
/// The pill's right end inside the profile row, and the least room it leaves after the avatar.
const PILL_END: f32 = 4.0;
const PILL_FROM_DISC: f32 = 6.0;
/// The least room between the name and the pill.
const NAME_TO_PILL: f32 = 8.0;
const USAGE_BTN_Y: f32 = (PROFILE_H - USAGE_PILL_H) / 2.0;

/// The profile row's width with the search glyph at `search_x`.
pub fn profile_w(search_x: f32) -> f32 {
    search_x - ROW_X - 8.0
}

/// The pill's providers, nearest their limit first: by used share, highest first, those with no window last, ties in
/// the Providers page's order.
pub fn pill_order(usage: &[UsageMark]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..usage.len()).collect();
    order.sort_by(|&a, &b| usage[b].used.unwrap_or(-1.0).total_cmp(&usage[a].used.unwrap_or(-1.0)));
    order
}

/// The percent beside a ring: only at [`WARN_USED`] or more, as the share used ("92%").
pub fn pill_percent(used: Option<f32>) -> Option<String> {
    used.filter(|u| *u >= WARN_USED).map(|u| format!("{}%", (u.min(1.0) * 100.0).round() as u32))
}

/// How the footer row lays out (the avatar never drops; the name shows whole or hides): which rings the
/// pill shows, how many it counts past them, where it sits and how wide, and whether the name draws.
#[derive(Clone, Debug, PartialEq)]
pub struct FootFit {
    /// Indices into the usage, nearest the limit first.
    pub rings: Vec<usize>,
    pub more: usize,
    pub pill_x: f32,
    pub pill_w: f32,
    pub name: bool,
}

/// The pill's width with `rings` shown and `more` counted, its words measured by `words_w`.
fn pill_width(usage: &[UsageMark], rings: &[usize], more: usize, words_w: &dyn Fn(&str) -> f32) -> f32 {
    let mut parts: Vec<f32> = Vec::new();
    let mut words_last = false;
    for &i in rings {
        parts.push(MARK_RING);
        words_last = false;
        if let Some(p) = pill_percent(usage[i].used) {
            parts.push(words_w(&p).ceil());
            words_last = true;
        }
    }
    if more > 0 {
        parts.push(words_w(&format!("+{more}")).ceil());
        words_last = true;
    }
    if parts.is_empty() {
        parts.push(MARK_RING);
    }
    let end = if words_last { PILL_WORDS_END } else { PILL_PAD };
    2.0 * PILL_LINE + PILL_PAD + end + parts.iter().sum::<f32>() + PILL_GAP * (parts.len() - 1) as f32
}

/// The footer row in a profile row `profile_w` wide: up to [`PILL_RINGS`] rings, fewer when the pill would reach the
/// avatar; the name only when it fits whole before the pill.
pub fn foot_fit(profile_w: f32, usage: &[UsageMark], name_w: f32, words_w: &dyn Fn(&str) -> f32) -> FootFit {
    let order = pill_order(usage);
    let room = profile_w - PILL_END - (PROFILE_DISC_X + PROFILE_DISC + PILL_FROM_DISC);
    let mut k = order.len().min(PILL_RINGS);
    while k > 1 && pill_width(usage, &order[..k], order.len() - k, words_w) > room {
        k -= 1;
    }
    let (rings, more) = (order[..k].to_vec(), order.len() - k);
    let pill_w = pill_width(usage, &rings, more, words_w);
    let pill_x = profile_w - PILL_END - pill_w;
    let name = name_w > 0.0 && PROFILE_NAME_X + name_w + NAME_TO_PILL <= pill_x;
    FootFit { rings, more, pill_x, pill_w, name }
}

/// Words as the pill draws them: META in Inter with tabular figures (`figures`), at the current text size.
pub fn figures_w(words: &str, window: &Window) -> f32 {
    use nova_kit::typeface::{scaled, tabular_features, UI};
    if words.is_empty() {
        return 0.0;
    }
    let font = gpui::Font { family: UI.into(), features: tabular_features(), fallbacks: None, weight: Role::META.weight, style: gpui::FontStyle::Normal };
    let run = gpui::TextRun { len: words.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None, font_size: None };
    let shaped = window.text_system().shape_line(words.to_string().into(), u(scaled(Role::META.size)), &[run], None);
    f32::from(shaped.width) / nova_kit::units::zoom()
}

/// A request waiting for the person's yes: a friend
/// request or an invitation into a chat, answered in the inbox the needs-you line opens. The app lists them
/// ([`set_requests`]) and answers them ([`on_answer`]); the shell only draws them.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// What [`on_answer`]'s function is given back.
    pub id: SharedString,
    pub initials: SharedString,
    pub fill: u32,
    /// The whole ask ("Ana Kim wants to be your friend").
    pub text: SharedString,
    /// One quiet line under it (how it reached you).
    pub line: SharedString,
    /// A room invitation: it leads with the room's small icon, as People's row does, not the inviter's disc.
    pub room: bool,
    /// A computer asking to link: it leads with that computer's icon, bare.
    pub glyph: Option<&'static str>,
}

/// What waits for the person's yes now, as the app last listed it.
#[derive(Default)]
pub struct Requests(pub Vec<Request>);
impl gpui::Global for Requests {}

/// The app lists what waits; the sidebar redraws only when that changed.
pub fn set_requests(list: Vec<Request>, cx: &mut App) {
    if cx.try_global::<Requests>().is_some_and(|r| r.0 == list) {
        return;
    }
    cx.set_global(Requests(list));
    cx.refresh_windows();
}

fn requests(cx: &App) -> Vec<Request> {
    cx.try_global::<Requests>().map(|r| r.0.clone()).unwrap_or_default()
}

/// How a request is answered (the app sets it): its id, and yes or no.
#[allow(clippy::type_complexity)] // one-off callback slot
static ANSWER: std::sync::Mutex<Option<fn(&str, bool, &mut Window, &mut App)>> = std::sync::Mutex::new(None);

/// The app's answer to a request in the inbox.
pub fn on_answer(f: fn(&str, bool, &mut Window, &mut App)) {
    *ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
}

/// The inbox's popover id.
pub const INBOX: &str = "sb-inbox";
/// The inbox's width: an ask's two lines, its answers on a strip under them.
const INBOX_W: f32 = 320.0;
/// An ask's lead (its face, room or computer) and the gap to its words; the line under the title starts at the words.
const INBOX_LEAD: f32 = 28.0;
const INBOX_GAP: f32 = 10.0;

/// One live thread or Pilot in the footer pill's menu.
#[derive(Clone)]
struct WorkingRow {
    route: Route,
    text: SharedString,
    hint: &'static str,
    lead: nova_kit::overlays::Lead,
    needs: bool,
    /// Its ask is another row's: a Pilot waiting in a thread listed as waiting. It is listed, not counted again.
    counted: bool,
}

/// Every coding thread or Pilot across the workspace that is working or needs the person, needs-you first.
fn working_rows(model: &SidebarModel) -> Vec<WorkingRow> {
    let mut out = Vec::new();
    let mut waiting: Vec<&SharedString> = Vec::new();
    for ch in model.sections.iter().flat_map(|s| &s.channels).filter(|c| c.kind.is_code()) {
        let (status, _) = model.session_line(&ch.key);
        let needs = status == Some(SessionStatus::NeedsYou);
        let working = status == Some(SessionStatus::Working);
        if needs {
            waiting.push(&ch.key);
        }
        if needs || working {
            out.push(WorkingRow {
                route: ch.route(),
                text: ch.name.clone(),
                hint: if needs { "needs you" } else { "working" },
                lead: nova_kit::overlays::Lead::Icon(ch.glyph()),
                needs,
                counted: needs,
            });
        }
    }
    for dm in &model.direct {
        let DmWho::Pilot(mark) = dm.who else { continue };
        let needs = matches!(dm.live, MarkState::Waiting | MarkState::Error);
        let working = dm.working || matches!(dm.live, MarkState::Thinking | MarkState::Searching | MarkState::Reading | MarkState::Writing | MarkState::Working | MarkState::HandingOff);
        // Waiting in a thread that is listed as waiting: one ask, already counted on the thread's row.
        let same = model.works_in.iter().any(|(p, t)| *p == dm.key && waiting.contains(&t));
        if needs || working {
            out.push(WorkingRow {
                route: Route::Dm(dm.key.clone()),
                text: dm.name.clone(),
                hint: if needs { "needs you" } else { "working" },
                lead: nova_kit::overlays::Lead::Mark(mark),
                needs,
                counted: needs && !same,
            });
        }
    }
    let (mut needs, rest): (Vec<_>, Vec<_>) = out.into_iter().partition(|r| r.needs);
    needs.extend(rest);
    needs
}

/// The pill's words: the count that needs the person (requests too, each ask once) wins, else the count working.
fn working_words(rows: &[WorkingRow], asks: usize) -> String {
    let needs = rows.iter().filter(|r| r.counted).count() + asks;
    if needs > 0 {
        format!("{needs} needs you")
    } else {
        format!("{} working", rows.len())
    }
}

/// The footer pill, and its upward menu of everything live across the workspace.
fn working_button(rows: &[WorkingRow], asks: usize, ev: &SidebarEvents, window: &mut Window, cx: &mut App) -> Option<gpui::Stateful<Div>> {
    if rows.is_empty() && asks == 0 {
        return None;
    }
    use nova_kit::overlays::{MenuEntry, MenuItem, Placement};
    let t = cx.theme().clone();
    let needs = asks > 0 || rows.iter().any(|r| r.needs);
    let words = working_words(rows, asks);
    let (inbox_rows, inbox_nav) = (rows.to_vec(), ev.navigate.clone());
    let entries: Vec<MenuEntry> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let nav = ev.navigate.clone();
            let route = r.route.clone();
            MenuEntry::Item(MenuItem::new(format!("working-{i}"), r.lead.clone(), r.text.clone()).hint(r.hint).on_select(move |w, cx| nav(route.clone(), w, cx)))
        })
        .collect();
    let anchor = nova_kit::overlays::AnchorSlot::new();
    let probe = anchor.clone();
    let hs = hover_state(ElementId::Name("sb-working-h".into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    Some(
        div()
            .id("sb-working")
            .debug_selector(|| "sb-working".into())
            .absolute()
            .left(u(ROW_X))
            .bottom(u(PROFILE_H + FOOT_FLOOR))
            .w(u(row_w()))
            .h(u(WORK_H))
            .rounded(u(nova_kit::units::radius::SIDEBAR_ROW))
            .bg(mix(gpui::transparent_black(), t.sidebar_hover, h))
            .cursor_pointer()
            .flex()
            .items_center()
            // The "2 working" footer read poorly and had to change: a
            // quiet line in Reason's manner ("Show more"): its words on the section heads' edge, in third text, no glyph
            // and no chevron; a Pilot that needs the person still says so in the signal tone.
            .pl(u(SECTION_TITLE_X))
            .pr(u(8.))
            .overflow_hidden()
            .on_hover(row_fade_listener(hs))
            .child(anchor.probe())
            .child(div().debug_selector(|| "sb-working-words".into()).flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(if needs {
                label(words, SUBLINE, t.signal).text_ellipsis()
            } else {
                // Work in progress shimmers, as a working thread's line does.
                nova_kit::controls::shimmer_text(words, SUBLINE, mix(t.text3, t.text2, h), t.text1, true, window, cx).debug_selector(|| "sb-working-shimmer".into())
            }))
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                let Some(at) = probe.rect(cx) else { return };
                // Something waits for a yes: the inbox, each ask with its answers inline and the live rows under them.
                if !requests(cx).is_empty() {
                    let (rows, nav) = (inbox_rows.clone(), inbox_nav.clone());
                    let o = nova_kit::overlays::Overlay::popover(INBOX, at, Placement::new(nova_kit::overlays::Side::Top, nova_kit::overlays::Align::Start).gap(6.), move |w, cx| inbox(&rows, nav.clone(), w, cx));
                    return nova_kit::overlays::open(o, w, cx);
                }
                nova_kit::overlays::open_menu(
                    "sb-working-menu",
                    at,
                    Placement::new(nova_kit::overlays::Side::Top, nova_kit::overlays::Align::Start).gap(6.),
                    260.,
                    entries.clone(),
                    None,
                    None,
                    w,
                    cx,
                );
            }),
    )
}

/// The inbox opened over `at` with no live rows (the scenes' stage of it).
pub fn open_inbox(at: nova_kit::overlays::Rect, window: &mut Window, cx: &mut App) {
    use nova_kit::overlays::{Align, Overlay, Placement, Side};
    type Navigate = Rc<dyn Fn(Route, &mut Window, &mut App)>;
    let nav: Navigate = Rc::new(|_, _, _| {});
    nova_kit::overlays::open(Overlay::popover(INBOX, at, Placement::new(Side::Top, Align::Start).gap(6.), move |w, cx| inbox(&[], nav.clone(), w, cx)), window, cx);
}

/// The inbox over the needs-you line: each request as its lines with Decline and Accept (the X and the check) beside them, then the threads
/// and Pilots that are live, each a row that opens it. It closes once nothing is left in it.
#[allow(clippy::type_complexity)]
fn inbox(rows: &[WorkingRow], nav: Rc<dyn Fn(Route, &mut Window, &mut App)>, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let t = cx.theme().clone();
    let asks = requests(cx);
    if asks.is_empty() && rows.is_empty() {
        let w = window.window_handle();
        cx.defer(move |cx| {
            let _ = w.update(cx, |_, w, cx| nova_kit::overlays::close(w, cx));
        });
    }
    let mut list = div().debug_selector(|| INBOX.into()).w(u(INBOX_W)).p(u(6.)).flex().flex_col();
    for (i, a) in asks.into_iter().enumerate() {
        let id = a.id.clone();
        // The kit's plain yes/no pair, at the card's right on the title's line: Decline is the X, Accept the check.
        let answers = nova_kit::controls::YesNo::new(format!("sb-inbox-{i}"), "Decline", "Accept").on_answer(move |yes, w, cx| {
            let f = *ANSWER.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(f) = f {
                f(&id, yes, w, cx);
            }
            w.refresh();
        });
        // A long name ends in an ellipsis on the second line, so the answers keep their place.
        let words = div().flex_1().min_w_0().child(label(a.text.clone(), Role::BODY, t.text1).whitespace_normal().line_clamp(2).text_ellipsis().debug_selector({ let s = format!("sb-inbox-{i}-text"); move || s.clone() }));
        // Never cut: a computer's ask says its pairing number here, and the person compares all of it. The line runs
        // under the title to the card's edge, so the six groups stay on one line beside nothing.
        let line = div().pl(u(INBOX_LEAD + INBOX_GAP)).child(label(a.line.clone(), SUBLINE, t.text2).whitespace_normal().debug_selector({ let s = format!("sb-inbox-{i}-line"); move || s.clone() }));
        // The ask reads whole on its lines; its answers sit beside it, so the card has no row under its words.
        let head = div()
            .flex()
            .items_start()
            .gap(u(INBOX_GAP))
            .child(div().flex_none().child(if let Some(glyph) = a.glyph {
                let sel = format!("sb-inbox-{i}-computer");
                div().debug_selector(move || sel).size(u(INBOX_LEAD)).flex().items_center().justify_center().child(icon(glyph, 16., t.text2))
            } else if a.room {
                let sel = format!("sb-inbox-{i}-room");
                div().debug_selector(move || sel).size(u(28.)).rounded_full().bg(t.fill).flex().items_center().justify_center().child(icon("hashtag", 16., t.text2))
            } else {
                nova_kit::marks::person_disc(a.initials.clone(), a.fill, 28., SharedString::from(format!("sb-inbox-{i}-face")))
            }))
            .child(words)
            .child(answers);
        list = list.child(div().debug_selector({ let s = format!("sb-inbox-{i}"); move || s.clone() }).px(u(8.)).py(u(8.)).flex().flex_col().child(head).child(line));
    }
    for (i, r) in rows.iter().enumerate() {
        let (nav, route) = (nav.clone(), r.route.clone());
        let hs = hover_state(ElementId::Name(format!("sb-inbox-live-{i}-h").into()), window, cx);
        let h = hover_mix(&hs, window, cx);
        list = list.child(
            div()
                .id(ElementId::Name(format!("sb-inbox-live-{i}").into()))
                .debug_selector({ let s = format!("sb-inbox-live-{i}"); move || s.clone() })
                .h(u(32.))
                .px(u(8.))
                .rounded(u(nova_kit::units::radius::ROW))
                .bg(mix(gpui::transparent_black(), t.sidebar_hover, h))
                .cursor_pointer()
                .on_hover(row_fade_listener(hs))
                .flex()
                .items_center()
                .gap(u(10.))
                .child(div().w(u(28.)).flex().justify_center().child(nova_kit::overlays::menu::lead(&r.lead, 14., t.text2, &t)))
                .child(label(r.text.clone(), Role::BODY, t.text1).flex_1().min_w_0().whitespace_nowrap().text_ellipsis())
                .child(label(r.hint, SUBLINE, if r.needs { t.signal } else { t.text3 }))
                .on_click(move |_, w, cx| {
                    nova_kit::overlays::close(w, cx);
                    nav(route.clone(), w, cx)
                }),
        );
    }
    list.into_any_element()
}

/// A ring's fill: the used share of its window, clamped to the ring; a provider with no window fills none (the bare
/// track).
fn ring_fill(used: Option<f32>) -> f32 {
    used.unwrap_or(0.0).clamp(0.0, 1.0)
}

/// A ring's filled arc (start, end radians clockwise from 12 o'clock): every fill grows clockwise from the top, so
/// every ring starts from the same point.
fn ring_arc(fill: f32) -> (f32, f32) {
    (0.0, fill.clamp(0.0, 1.0) * std::f32::consts::TAU)
}

/// A ring's tone (a ring at 90% or more turns to the warning tone): quiet ink below [`WARN_USED`], the
/// warning tone at it or more, and the word a test reads it by.
fn ring_tone(used: Option<f32>, t: &Theme) -> (Hsla, &'static str) {
    if ring_fill(used) >= WARN_USED {
        (t.warn, "warn")
    } else {
        (t.text3, "ink")
    }
}

/// One provider's ring around its kit mark (a name with no mark shows its first letter).
fn usage_mark(m: &UsageMark, t: &Theme) -> Div {
    let (tone, word) = ring_tone(m.used, t);
    let (a0, a1) = ring_arc(ring_fill(m.used));
    let (logo, tlogo) = (m.logo.clone(), m.logo.clone());
    let mark = match nova_kit::logos::logo(&m.logo, MARK_LOGO, t) {
        Some(svg) => svg.into_any_element(),
        None => label(m.name.chars().next().map(String::from).unwrap_or_default(), Role::META, t.text2).into_any_element(),
    };
    div()
        .relative()
        .flex_none()
        .size(u(MARK_RING))
        .debug_selector(move || format!("sb-usage-mark-{logo}"))
        .child(div().absolute().top_0().left_0().debug_selector(move || format!("sb-usage-tone-{tlogo}:{word}")).child(nova_kit::controls::ring(MARK_RING, RING_STROKE, t.border_input, vec![(a0, a1, tone)])))
        .child(div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(mark))
}

/// The pill's insides: each shown ring with its percent when it warns, then "+N"; with no provider, one bare ring.
fn pill_parts(usage: &[UsageMark], fit: &FootFit, t: &Theme) -> Vec<gpui::AnyElement> {
    if usage.is_empty() {
        return vec![nova_kit::controls::ring(MARK_RING, RING_STROKE, t.border_input, vec![]).debug_selector(|| "sb-usage-ring".into()).into_any_element()];
    }
    let mut out = Vec::new();
    for &i in &fit.rings {
        let m = &usage[i];
        out.push(usage_mark(m, t).into_any_element());
        if let Some(p) = pill_percent(m.used) {
            let sel = format!("sb-usage-pct-{}:{p}", m.logo);
            out.push(nova_kit::typeface::figures(p, Role::META, t.warn).flex_none().whitespace_nowrap().debug_selector(move || sel).into_any_element());
        }
    }
    if fit.more > 0 {
        let words = format!("+{}", fit.more);
        let sel = format!("sb-usage-more:{words}");
        out.push(nova_kit::typeface::figures(words, Role::META, t.text2).flex_none().whitespace_nowrap().debug_selector(move || sel).into_any_element());
    }
    out
}

/// The app's save for the person's name.
pub fn on_rename(save: fn(&str)) {
    *SAVE_NAME.lock().unwrap_or_else(|e| e.into_inner()) = Some(save);
}

/// The open profile-name field and its event/focus-out subscriptions (dropped together when editing ends).
struct NameEdit {
    area: gpui::Entity<nova_kit::controls::TextArea>,
    _subs: [gpui::Subscription; 2],
}

/// Closes the name field, keeping what was typed when `keep` (Enter, a click away or focus leaving it) and the old name
/// when not (Escape).
fn finish_name(area: &gpui::Entity<nova_kit::controls::TextArea>, slot: &gpui::Entity<Option<NameEdit>>, keep: bool, cx: &mut App) {
    if slot.read(cx).is_none() {
        return;
    }
    let typed = area.read(cx).text().to_string();
    if keep {
        rename_me(&typed);
    }
    slot.update(cx, |v, _| *v = None);
    cx.refresh_windows();
}

/// Names the person `name` (trimmed; an empty name is ignored): the kit's person at once, and the app's save for the
/// next launch. The sidebar and Settings' Profile both rename through here.
pub fn rename_me(name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    nova_kit::platform::set_me(Some(name));
    if let Some(save) = *SAVE_NAME.lock().unwrap_or_else(|e| e.into_inner()) {
        save(name);
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static LAST_NAME_FIELD: std::cell::RefCell<Option<gpui::WeakEntity<nova_kit::controls::TextArea>>> = const { std::cell::RefCell::new(None) };
}

/// Whether the last sidebar profile-name editor entity is still alive (tests check it drops on close).
#[cfg(any(test, feature = "test-support"))]
pub fn name_field_alive() -> bool {
    LAST_NAME_FIELD.with(|f| f.borrow().as_ref().is_some_and(|w| w.upgrade().is_some()))
}

/// The name field bottom-left (a click on the name edits it): seeded with the name and focused;
/// Enter or a click away saves a non-empty name (the kit's person, then the app's save) and closes, Escape closes.
fn edit_name(slot: gpui::Entity<Option<NameEdit>>, name: SharedString, window: &mut Window, cx: &mut App) {
    use nova_kit::controls::{AreaStyle, TextArea, TextAreaEvent};
    let area = cx.new(|cx| {
        let mut a = TextArea::new("Your name", AreaStyle::line(14., 20.), cx);
        a.set_text(name.to_string(), cx);
        a
    });
    #[cfg(any(test, feature = "test-support"))]
    LAST_NAME_FIELD.with(|f| *f.borrow_mut() = Some(area.downgrade()));
    let s = slot.clone();
    let sub_area = cx.subscribe(&area, {
        let s = s.clone();
        move |area, e: &TextAreaEvent, cx| match e {
            TextAreaEvent::Submit => finish_name(&area, &s, true, cx),
            TextAreaEvent::Escape => finish_name(&area, &s, false, cx),
            _ => {}
        }
    });
    // The field stood there with its focus ring until Enter. Focus leaving it, as a click
    // elsewhere does, is the same as Enter.
    let handle = area.read(cx).focus_handle_ref().clone();
    let away = area.downgrade();
    let sub_blur = window.on_focus_out(&handle, cx, move |_, _, cx| {
        if let Some(area) = away.upgrade() {
            finish_name(&area, &s, true, cx);
        }
    });
    window.focus(&handle, cx);
    slot.update(cx, |v, _| *v = Some(NameEdit { area, _subs: [sub_area, sub_blur] }));
}

/// What the sidebar asks its owner to do.
#[derive(Clone)]
#[allow(clippy::type_complexity)] // a bag of one-off callbacks, aliases would not be reused
pub struct SidebarEvents {
    pub navigate: Rc<dyn Fn(Route, &mut Window, &mut App)>,
    pub toggle_section: Rc<dyn Fn(usize, &mut Window, &mut App)>,
    /// The workspace header was clicked (opens the workspace switcher, 009).
    pub open_workspace: Rc<dyn Fn(&mut Window, &mut App)>,
    /// The search icon was clicked (opens search, 007).
    pub open_search: Rc<dyn Fn(&mut Window, &mut App)>,
    /// A right-click on a row or section header, with the pointer (window px).
    pub context: Rc<dyn Fn(SidebarTarget, Point<Pixels>, &mut Window, &mut App)>,
    /// A drag ended on a row, a section header or the end: (what was dragged, where it landed).
    pub dropped: Rc<dyn Fn(SidebarTarget, SidebarTarget, &mut Window, &mut App)>,
    /// A thread row's hover check (T3 Code's settle) was clicked: settle the row with this key.
    pub settle: Rc<dyn Fn(SharedString, &mut Window, &mut App)>,
    /// The Threads head's archive button was clicked: the settled threads, under the pointer (window px).
    pub open_settled: Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>,
    /// The head's back and forward chevrons (#1234); `None` draws that one dimmed and inert (nothing that way).
    pub back: Option<HistoryStep>,
    pub forward: Option<HistoryStep>,
}

/// What a history chevron runs.
pub type HistoryStep = Rc<dyn Fn(&mut Window, &mut App)>;

/// The back and forward chevrons left of search (#1234): small hit boxes on the search row, the icon set's hairline
/// glyphs, dimmed as a disabled button is when there is nowhere to go.
pub const HISTORY_BOX: f32 = 24.0;
pub const HISTORY_GLYPH: f32 = 14.0;
const HISTORY_DIM: f32 = 0.4;
/// The two chevrons' width and their gap to search: the switcher on the Windows search row ends left of them.
pub const HISTORY_W: f32 = 2.0 * HISTORY_BOX + 4.0;

/// One history chevron at `x` on the search row: `go` runs it, `None` dims it.
fn history_chevron(id: &'static str, glyph: &'static str, tip: &'static str, x: f32, go: Option<HistoryStep>, t: &nova_kit::Theme) -> gpui::Stateful<Div> {
    history_button(id, glyph, tip, go, t.sidebar_hover, t).absolute().left(u(x)).top(u(nova_kit::platform::SEARCH_CENTRE_Y - HISTORY_BOX / 2.0))
}

/// Back or Forward (dimmed with nowhere to go), on a `hover` fill: the sidebar's head, or the top bar while it is closed.
pub fn history_button(id: &'static str, glyph: &'static str, tip: &'static str, go: Option<HistoryStep>, hover: gpui::Hsla, t: &nova_kit::Theme) -> gpui::Stateful<Div> {
    let on = go.is_some();
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_none()
        .size(u(HISTORY_BOX))
        .rounded(u(nova_kit::units::radius::BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .child(icon(glyph, HISTORY_GLYPH, t.text3))
        .when(!on, |d| d.opacity(HISTORY_DIM))
        .when_some(go, |d, go| d.cursor_pointer().hover(move |s| s.bg(hover)).tooltip(nova_kit::overlays::Tooltip::text(tip)).on_click(move |_, w, cx| go(w, cx)))
}

/// Makes `el` a drag source for `what` (titled `title`), a drop target for sidebar drags, and the
/// owner of its context menu.
fn interactive<E>(el: E, what: SidebarTarget, title: SharedString, ev: &SidebarEvents) -> E
where
    E: StatefulInteractiveElement + ContextMenuExt,
{
    interactive_as(el, what.clone(), what, title, ev)
}

/// [`interactive`] whose right-click opens the menu of `menu` (a pinned row opens its thread's or Pilot's menu).
fn interactive_as<E>(el: E, menu: SidebarTarget, what: SidebarTarget, title: SharedString, ev: &SidebarEvents) -> E
where
    E: StatefulInteractiveElement + ContextMenuExt,
{
    let (open, drop, onto) = (ev.context.clone(), ev.dropped.clone(), what.clone());
    el.on_context_menu(move |at, w, cx| {
        open(menu.clone(), at, w, cx);
        menu_opened(menu.clone(), cx);
    })
        .on_drag(SidebarDrag { what, title }, |d, _, _, cx| {
            DRAGGING.with(|x| *x.borrow_mut() = Some(d.what.clone()));
            let title = d.title.clone();
            cx.new(|_| DragPreview { title })
        })
        .on_drop(move |d: &SidebarDrag, w, cx| {
            DRAGGING.with(|x| *x.borrow_mut() = None);
            if d.what != onto {
                drop(d.what.clone(), onto.clone(), w, cx)
            }
        })
}

thread_local! {
    /// The row whose menu was opened last and that menu's overlay: the row stays lit while that menu shows, as a section
    /// head keeps its tools while its archive shows.
    static MENU_ON: RefCell<Option<(SidebarTarget, SharedString)>> = const { RefCell::new(None) };
}

/// Notes that the menu open now belongs to `target` (a right-click, a row's "...", an interaction scene's staging).
pub fn menu_opened(target: SidebarTarget, cx: &mut App) {
    let shown = nova_kit::overlays::open_id(cx);
    MENU_ON.with(|m| *m.borrow_mut() = shown.map(|id| (target, id)));
}

/// The thread row whose own menu shows, by its key (a sidebar input: the row is drawn lit).
pub fn menu_row(cx: &App) -> Option<SharedString> {
    MENU_ON.with(|m| match m.borrow().as_ref() {
        Some((SidebarTarget::Thread { key, .. }, id)) if nova_kit::overlays::shows(id, cx) => Some(key.clone()),
        _ => None,
    })
}

fn menu_open_on(key: &str, cx: &App) -> bool {
    menu_row(cx).is_some_and(|k| k.as_ref() == key)
}

/// The + on the People head (on hover, as on Channels, Pilots and Threads; People's + is Invite, as an invite flow
/// exists): Settings > People, the invite and code flow, in one click.
/// It was a menu of New message, Invite a person and Add an agent (#1046); New starts a message and the Pilots head's
/// + adds an agent.
fn direct_add(ev: &SidebarEvents, t: &nova_kit::Theme) -> gpui::Stateful<Div> {
    let nav = ev.navigate.clone();
    let hover = t.sidebar_hover;
    div()
        .id("sb-direct-add")
        .debug_selector(|| "sb-direct-add".into())
        .absolute()
        .right(u(HEAD_ADD_C - 10.))
        .top_0()
        .size(u(20.))
        .rounded(u(nova_kit::units::radius::BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .tooltip(nova_kit::overlays::Tooltip::text("Add friend"))
        .child(icon("plus", 12., t.text3))
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            let add = *ADD_FRIEND.lock().unwrap_or_else(|e| e.into_inner());
            match add {
                Some(f) => f(w, cx),
                None => nav(Route::Page("people".into()), w, cx),
            }
        })
}

type AddFriend = fn(&mut Window, &mut App);

/// What the People head's + opens (the app sets it: Add friend's sheet); unset, People.
static ADD_FRIEND: std::sync::Mutex<Option<AddFriend>> = std::sync::Mutex::new(None);

/// The app's Add friend, for the People head's +.
pub fn on_add_friend(f: fn(&mut Window, &mut App)) {
    *ADD_FRIEND.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
}

/// The + on the Pilots header (the same way Direct has a plus): New Pilot (the New Pilot flow),
/// Message a Pilot (a list of the Pilots; a pick opens that Pilot's DM, Nov 23 2026: it opened the New page) and Group
/// with Pilots (the new thread page, where Pilots are picked; a thread with several of them is a group chat).
fn pilots_add(ev: &SidebarEvents, pilots: Vec<(SharedString, SharedString)>, t: &nova_kit::Theme) -> gpui::Stateful<Div> {
    use nova_kit::overlays::{Lead, MenuEntry, MenuItem, Placement};
    let anchor = nova_kit::overlays::AnchorSlot::new();
    let probe = anchor.clone();
    let nav = ev.navigate.clone();
    let hover = t.sidebar_hover;
    div()
        .id("sb-pilots-add")
        .debug_selector(|| "sb-pilots-add".into())
        .absolute()
        .right(u(HEAD_ADD_C - 10.))
        .top_0()
        .size(u(20.))
        .rounded(u(nova_kit::units::radius::BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .tooltip(nova_kit::overlays::Tooltip::text("New Pilot or group"))
        .child(anchor.probe())
        .child(icon("plus", 12., t.text3))
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            let Some(at) = probe.rect(cx) else { return };
            let item = |id: &'static str, glyph: &'static str, text: &'static str, r: Route| {
                let nav = nav.clone();
                MenuEntry::Item(MenuItem::new(id, Lead::Icon(glyph), text).on_select(move |w, cx| nav(r.clone(), w, cx)))
            };
            let rows = pilots.iter().map(|(key, name)| nova_kit::controls::pick_list::PickRow::new(key.clone(), name.clone())).collect();
            let (keys, go) = (pilots.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(), nav.clone());
            let message = MenuItem::new("pilot-message", Lead::Icon("message-square"), "Message a Pilot").pick_list("sb-pilot-pick", rows, 180., move |i, w, cx| {
                if let Some(k) = keys.get(i) {
                    go(Route::Dm(k.clone()), w, cx);
                }
            });
            let mut entries = vec![item("pilot-new", "spark", "New Pilot", Route::SettingsPage("pilots/new".into()))];
            if !pilots.is_empty() {
                entries.push(MenuEntry::Item(message));
            }
            entries.push(item("pilot-group", "users", "Group with Pilots", Route::NewThread));
            nova_kit::overlays::open_menu("sb-pilots-menu", at, Placement::MENU, 200., entries, None, None, w, cx);
        })
}

/// The one New menu (BRAND 10): a thread or a channel, like T3 Code's New (it was Chat, Group chat and
/// Channel). A Pilot is hired, messaged or grouped from the plus on Pilots.
#[allow(clippy::type_complexity)]
fn new_menu(at: nova_kit::overlays::Rect, nav: Rc<dyn Fn(Route, &mut Window, &mut App)>, w: &mut Window, cx: &mut App) {
    use nova_kit::overlays::{Lead, MenuEntry, MenuItem, Placement};
    let kind = |id: &'static str, glyph: &'static str, text: &'static str, want: &'static str| {
        let nav = nav.clone();
        MenuEntry::Item(MenuItem::new(id, Lead::Icon(glyph), text).on_select(move |w, cx| {
            cx.set_global(NewWant(Some(want)));
            nav(Route::NewThread, w, cx)
        }))
    };
    let entries = vec![
        // A chat and a coding thread are one thing, so Thread wears the laptop.
        kind("new-thread", Kind::Code.icon(), "Thread", "chat"),
        kind("new-channel", Kind::Channel.icon(), "Channel", "channel"),
    ];
    nova_kit::overlays::open_menu("sb-new-menu", at, Placement::MENU, 220., entries, None, None, w, cx);
}

/// What the New page should start as, set by a section's plus and taken by the page as it opens.
#[derive(Default)]
pub struct NewWant(pub Option<&'static str>);
impl gpui::Global for NewWant {}

/// BRAND 10: the `plus` on Channels and on Threads opens New on that kind (a channel, a coding thread).
fn section_add(title: &SharedString, ev: &SidebarEvents, t: &nova_kit::Theme) -> Option<gpui::Stateful<Div>> {
    let (id, kind, tip) = match title.as_ref() {
        CHANNELS => ("sb-channels-add", "channel", "New channel"),
        THREADS => ("sb-threads-add", "code", "New thread"),
        _ => return None,
    };
    let (nav, hover) = (ev.navigate.clone(), t.sidebar_hover);
    Some(
        div()
            .id(id)
            .debug_selector(move || id.into())
            .absolute()
            .right(u(HEAD_ADD_C - 10.))
            .top_0()
            .size(u(20.))
            .rounded(u(nova_kit::units::radius::BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(nova_kit::overlays::Tooltip::text(tip))
            .child(icon("plus", 12., t.text3))
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                cx.set_global(NewWant(Some(kind)));
                nav(Route::NewThread, w, cx);
            }),
    )
}

/// A drop target that is not dragged itself (the Pinned header, the end of the sidebar).
fn drop_zone(id: &'static str, onto: SidebarTarget, ev: &SidebarEvents) -> gpui::Stateful<Div> {
    let drop = ev.dropped.clone();
    div().id(id).group(id).on_drop(move |d: &SidebarDrag, w, cx| {
        DRAGGING.with(|x| *x.borrow_mut() = None);
        drop(d.what.clone(), onto.clone(), w, cx)
    })
}

/// Which edge of a target the drop line runs along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropLine {
    Above,
    Below,
}

/// Where the drop line goes on `target` while `dragged` is over it: a thread moving down within its
/// section lands after the row it is dropped on (line below), anything else before it (line above);
/// a thread over a section header goes to the top of that section (line under the header); a
/// section goes before the header it is dropped on, or last on the end. `None`: not a drop target.
pub fn drop_line(dragged: &SidebarTarget, target: &SidebarTarget, model: &SidebarModel) -> Option<DropLine> {
    use SidebarTarget as T;
    let index = |s: usize, k: &SharedString| model.sections.get(s).and_then(|sec| sec.channels.iter().position(|c| c.key == *k));
    let dm = |k: &SharedString| model.direct.iter().position(|d| d.key == *k);
    let row = matches!(dragged, T::Thread { .. } | T::Dm(_) | T::Page(_));
    let after = |down: bool| Some(if down { DropLine::Below } else { DropLine::Above });
    match (dragged, target) {
        (a, b) if a == b => None,
        // A row moves within its own list only: a channel is not a thread (BRAND 10).
        (T::Thread { section: a, key: ka }, T::Thread { section: b, key: kb }) if a == b => after(index(*a, ka) < index(*b, kb)),
        (T::Thread { .. }, T::Thread { .. } | T::Section(_)) => None,
        (T::Dm(a), T::Dm(b)) => after(dm(a) < dm(b)),
        (T::Pinned(a), T::Pinned(b)) => after(a < b),
        (_, T::Pinned(_)) if row => Some(DropLine::Above),
        (_, T::PinnedHeader) if row => Some(DropLine::Below),
        // A pinned row dropped on a section or Direct is unpinned.
        (T::Pinned(_), T::Section(_) | T::Direct) => Some(DropLine::Below),
        (T::Section(_) | T::Direct, T::Section(_) | T::Direct | T::End) => Some(DropLine::Above),
        _ => None,
    }
}

/// The 2 px drop line along the top or bottom of a target, lit only while a sidebar drag is over
/// the target's group.
fn line_for(group: SharedString, side: Option<DropLine>, cx: &App) -> Option<Div> {
    let side = side?;
    let c = cx.theme().primary;
    let line = div()
        .debug_selector(|| "sb-drop-line".into())
        .absolute()
        .left(u(8.))
        .right(u(8.))
        .h(u(2.))
        .rounded_full()
        .group_drag_over::<SidebarDrag>(group, move |s| s.bg(c));
    Some(match side {
        DropLine::Above => line.top(u(-1.)),
        DropLine::Below => line.bottom(u(-1.)),
    })
}

/// A one-line label that ends with an ellipsis when its row is too narrow (no clipping: the line box is tighter than
/// the glyphs, so the label is never overflow-hidden).
fn ellipsis(d: Div) -> Div {
    d.flex_1().min_w(gpui::px(0.)).text_ellipsis()
}

/// A two-line row's title in the line's room: the label keeps its own width (what it draws) and ends in an ellipsis
/// when the room is short; the slot takes the rest of the line, so what follows stays at the line's end.
fn title_slot(title: Div) -> Div {
    div().flex_1().min_w(gpui::px(0.)).flex().items_center().child(title.flex_initial().min_w(gpui::px(0.)).text_ellipsis())
}

/// A row's inset from the sidebar's edges (the borders read too tight side by side; was Reason R2's 8).
pub const ROW_X: f32 = 12.0;
/// Rows under a section header (Pilots, Pinned, a project's channels, Direct, Recent) step this far
/// in: headers read flush left, their children sit one level under them (a hierarchy).
pub const SECTION_INSET: f32 = 0.0;
/// A row's width: the sidebar's width now less the inset each side, so a dragged sidebar's rows follow its edge.
pub fn row_w() -> f32 {
    nova_kit::units::sidebar_open_w() - 2.0 * ROW_X
}
/// A row's pitch (DIRECTION.md 3: back to Reason R2's 30 for air, after Nov 15's 28) and a two-line row's (a session under its channel, a bot with
/// its latest message: 44).
/// Good Company BRAND 16: a chat row is 32, a two-line row (a coding thread, a Pilot) 48.
pub const ROW_H: f32 = 32.0;
/// The one two-line row (Pilots, People, Channels, Threads): 60, so text-only rows read as units the way a face
/// groups a Pilot's lines. The gap between rows stays at least twice the gap inside one ([`row::LINE_GAP`]); 52 gave
/// 1.87, 56 with a 4 gap gave 2.21, 60 with a 6 gap gives 2.03.
pub const TWO_LINE_H: f32 = 60.0;
/// The sidebar's two row formats, as Reason's (channels and threads have their own way of showing, the same way
/// Reason does under Sessions). A face row (Pilots and People): a face, the title and a second
/// line beside it. A session row (Channels and Threads): text-led, the title and a small meta line under it. Both
/// stack their two lines alike, centred in one height. Reason's titles measure 14 / 420 (a Reason's, and its nav) and
/// 13 / 420 (a Session's); they read as one, Pilot titles the same size as the other row titles, so
/// every row's title is the one 14 / 420, as the nav's.
pub mod row {
    use nova_kit::typeface::{line_px, Role};

    /// A face row's title: Reason's Reason-row name and nav label, 14 / 420 on 18.
    pub const TITLE: Role = Role::ROW;
    /// An unread title: the one weight above it in the sidebar (no bold).
    pub const TITLE_UNREAD: Role = Role { weight: gpui::FontWeight::MEDIUM, ..TITLE };
    /// A session row's title (a channel's or a thread's): the one row title.
    pub const SESSION_TITLE: Role = TITLE;
    pub const SESSION_UNREAD: Role = TITLE_UNREAD;
    /// Either format's second line: Reason's 12 / 16 in third text.
    pub const SUB: Role = Role::CAPTION;
    /// The room between the title's line and the second line: 6, so the gap the eye sees (the title's baseline to the
    /// second line's capitals) is 13.5 at Default, 3 over Reason's 10.0: the title and its description read apart
    /// (it was 4, an 11.5 gap, and 2, a 9.5 gap, before that).
    pub const LINE_GAP: f32 = nova_kit::units::sp_3;
    /// The least air over the title's line and under the second line's: 10 in the 60 row at Default text, which keeps
    /// the row 60 at Default and grows it at Large (was 9 in a 56 row, 7 in a 52 row).
    pub const PAD_Y: f32 = (super::TWO_LINE_H - 18.0 - LINE_GAP - 16.0) / 2.0;
    /// The face column's inset from the row's left edge (one 4 px step inside the selected fill).
    pub const FACE_X: f32 = 6.0;
    /// The text's inset from the row's right edge.
    pub const RIGHT: f32 = 10.0;
    /// A two-line row's fill in from its pitch over and under: lit rows stand 4 apart (Reason's session rows: 42
    /// fills 3 apart in a 45 pitch, measured on 03-session-thread-light.png), and the pitch keeps BRAND's 60.
    pub const FILL_Y: f32 = 2.0;

    /// The two lines' stack under a `title`: its line, the gap, the second line.
    pub fn stack(title: Role) -> f32 {
        line_px(title) + LINE_GAP + line_px(SUB)
    }

    /// Where the title's line starts in a row `h` tall under a `title`: the stack centred in the row.
    pub fn title_top(h: f32, title: Role) -> f32 {
        ((h - stack(title)) / 2.0).round()
    }

    /// Either format's height: 60 at Default text, grown at Large so the lines keep at least [`PAD_Y`] over and under them
    /// (at Large two-line rows nearly touched their edges).
    pub fn h() -> f32 {
        // Grown in step with the lines at Large, not by their growth alone: the gap inside keeps its fixed 6, so the
        // gap between rows keeps twice it (an even [`PAD_Y`] gave 1.92 at Large).
        let grown = |title: Role| super::TWO_LINE_H * stack(title) / DEFAULT_STACK;
        super::TWO_LINE_H.max(grown(TITLE)).max(grown(SESSION_TITLE))
    }

    /// The two lines' stack at Default text: an 18 title line, the gap and a 16 second line.
    const DEFAULT_STACK: f32 = 18.0 + LINE_GAP + 16.0;

    /// A face row's title type, read or unread.
    pub fn title(unread: bool) -> Role {
        if unread { TITLE_UNREAD } else { TITLE }
    }

    /// A session row's title type, read or unread.
    pub fn session_title(unread: bool) -> Role {
        if unread { SESSION_UNREAD } else { SESSION_TITLE }
    }

    /// The face column's width in a row `h` tall: a Pilot's face box (a person's disc and a group's stack
    /// centre in it).
    pub fn face(h: f32) -> f32 {
        super::pilot_face(h)
    }

    /// Where the title and the second line start in a row `h` tall: one icon gap after the face column.
    pub fn text_x(h: f32) -> f32 {
        FACE_X + face(h) + nova_kit::units::nav::ICON_GAP
    }
}

/// A sidebar row's corner (Reason R2: 6); the selected row is the theme's `selected` tint, with no accent bar.
pub const ROW_RADIUS: f32 = nova_kit::units::radius::SIDEBAR_ROW;
/// The labels over blocks (Pinned, a project, Direct, Recent): Reason's section name, the kit's head, 13 / 420 on 18
/// in sentence case (demo.reasonmachines.com, Nov 27 2026; was 12 / 400).
pub const SECTION_LABEL: Role = Role::HEAD;
/// A section head's ink: the kit's, Reason's section name read on our sidebar (was the third text a quarter of the way
/// to the sidebar's ground, darker than Reason's: 143 against 161 on its shots).
pub use nova_kit::typeface::head_ink;
/// The glyph that opens a thread's status line, 13 beside 13 text.
pub const STATUS_GLYPH: f32 = 12.0;
/// Nav rows: a 16 icon at 10; the label follows the kit's one icon gap (`units::nav`).
pub const NAV_ICON_X: f32 = 10.0;
pub const NAV_ICON: f32 = 16.0;
/// The one leading column (so an initials disc sits centred): nav glyphs, channel `#`, Pilot
/// marks, person discs and group stacks all centre on this x inside the row.
pub const LEAD_CX: f32 = NAV_ICON_X + NAV_ICON / 2.0;
/// The glyph of the search icon, New thread, Home, Factory and the settings cog (council run 3): 18 square, drawn from
/// the master's stroke, one px left of the 16 slot so the labels keep their place.
pub const NAV_GLYPH: f32 = 18.0;
/// Home's glyph, in the nav and wherever Home is listed (a house looked like every other app's and said little): the
/// inbox tray, what Home's row does here (it lights while anything waits on the person). Of the candidates shot
/// beside it, layout is the sidebar button's shape, sun the theme's and spark reads as New.
pub const HOME_ICON: &str = "inbox";
/// From the block above to a group label's 20-tall box, and from that box to the group's first row (council, Nov 6:
/// 24 and 8). Our organization was not on par with Reason's:
/// Reason's groups sit close, a head 16 under the block above and its rows 15 under the head's centre; ours were 22
/// and 14. The type matches Reason's section name exactly, checked against
/// 03-session-thread-light.png for weight and the gap above and below: a head's centre 16 under the block above, as
/// Reason's (14.5 under its nav, 16 under a list), and its rows 14 under (Reason's 14).
pub const GROUP_GAP: f32 = 6.0;
pub const LABEL_TO_ROW: f32 = 4.0;

/// Where a head's + centres, in from the head's right edge; a folded head's light rests there, beside its chevron.
const HEAD_ADD_C: f32 = 34.0;

/// A section head's hover and how far it has faded in: its tools (the +, the fold chevron) come in with it, so at rest
/// an open head is its name alone (Pilots and People as Channels and Threads, Reason's sectioned sidebar).
fn head_hover(id: &'static str, window: &mut Window, cx: &mut App) -> (gpui::Entity<nova_kit::motion::Tween>, f32) {
    let hs = hover_state(ElementId::Name(id.into()), window, cx);
    let k = hover_mix(&hs, window, cx);
    (hs, k)
}

/// A head's keyboard focus, and its tools' fade (`k`, from its hover) with it: the head Tab holds brings its + and
/// chevron in as a hovered head does (as Reason's group actions show on hover and while focus is within).
fn head_ring(id: &ElementId, k: f32, window: &mut Window, cx: &mut App) -> (KeyRing, f32) {
    let ring = KeyRing::new(id, None, window, cx);
    let k = if ring.shown() { 1.0 } else { k };
    (ring, k)
}

/// Tests read whether a head's tools show (`<sel>:shown`) or rest (`<sel>:rest`).
fn head_tools(sel: &'static str, k: f32) -> Div {
    div().debug_selector(move || format!("{sel}:{}", if k > 0.5 { "shown" } else { "rest" }))
}

/// A section head's name (Pilots, Channels, Threads, People): one type, ink and edge for every head (the Channels and
/// People heads had looked on different lines), as Reason's "Reasons" and "Sessions".
fn head_name(text: SharedString, sel: String, t: &Theme) -> Div {
    div()
        .absolute()
        .left(u(SECTION_TITLE_X))
        .right(u(48.))
        .top_0()
        .h_full()
        .flex()
        .items_center()
        .child(label(text, SECTION_LABEL, head_ink(t)).flex_initial().min_w(gpui::px(0.)).text_ellipsis().debug_selector(move || sel))
}

/// A head's fold chevron, the same on every head, beside the archive box like Reason Machines' fold arrow: as
/// Reason's group actions, at the head's end (the rows' end column, [`end_c`]) and in with the head's hover; a folded
/// head keeps it in sight. It turns over `ease::TURN` (at once under reduced motion) as the section folds. `turn_id`
/// keys its turn; `sel` names it for tests, with its angle, and with ":shown" while it is in.
fn head_chevron(sel: String, turn_id: String, open: bool, k: f32, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let turn = nova_kit::controls::turn_mix(ElementId::Name(turn_id.into()), open, window, cx);
    let k = if open { k } else { 1.0 };
    let shown = (k > 0.5).then(|| {
        let sel = sel.clone();
        div().debug_selector(move || format!("{sel}:shown"))
    });
    let chevron = div().debug_selector(move || format!("{sel}:{:.0}", 90. * turn)).child(nova_kit::icons::turned(icon("chevron-right", 12., t.text3), 90. * turn));
    div().absolute().left(u(row_w() - end_c() - 4.)).top(u(6.)).opacity(k).children(shown).child(nova_kit::centered(8., 8.).child(chevron))
}

/// What a folded head shows for the rows it hides (a collapsed header still shows a notification): their counts in
/// one pill, else the one light when any of them is unread or waits on the person; nothing when none does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadLight {
    Count(u32),
    Dot,
}

/// The light of a folded section: its rows' mentions in one pill, else the signal dot for any unread, waiting or
/// failed row (a channel row's own lights, [`channel_meta`]).
pub fn channels_light<'a>(rows: impl Iterator<Item = &'a Channel>) -> Option<HeadLight> {
    let (mut count, mut any) = (0u32, false);
    for c in rows {
        count = count.saturating_add(badge(c.mentions).unwrap_or(0));
        any |= c.needs || c.failed || c.is_unread();
    }
    if count > 0 { Some(HeadLight::Count(count)) } else { any.then_some(HeadLight::Dot) }
}

/// The light of a folded Pilots or People head: its rows' unread counts in one pill.
pub fn dms_light<'a>(rows: impl Iterator<Item = &'a Dm>) -> Option<HeadLight> {
    let n = rows.filter_map(|d| badge(d.unread)).fold(0u32, u32::saturating_add);
    (n > 0).then_some(HeadLight::Count(n))
}

/// A folded head's light (`sel` names it for tests), one slot in from its chevron, where the head's + comes in (the
/// chevron keeps the rows' end column); it gives way to the + as its hover (`k`) comes in.
fn head_light(sel: String, light: Option<HeadLight>, k: f32, t: &Theme) -> Option<Div> {
    let el = match light? {
        HeadLight::Count(n) => count_pill(n, format!("{sel}-count"), t).into_any_element(),
        HeadLight::Dot => {
            let dot = format!("{sel}-dot");
            trail(div().debug_selector(move || dot).child(signal_dot(t.signal))).into_any_element()
        }
    };
    Some(div().debug_selector(move || sel).absolute().right(u(HEAD_ADD_C - PILL_H / 2.)).top_0().h_full().flex().items_center().opacity(1.0 - k).child(el))
}

thread_local! {
    /// Where the Threads head's archive box was last drawn, so its popover hangs from the box.
    static SETTLED_AT: nova_kit::overlays::AnchorSlot = nova_kit::overlays::AnchorSlot::new();
}

/// The Threads head's archive box as drawn (review of the archive-popover shot: "Anchor it to its trigger"), for the
/// popover it opens to follow.
pub fn settled_slot() -> nova_kit::overlays::AnchorSlot {
    SETTLED_AT.with(Clone::clone)
}

/// The Threads head's archive box (the archive hides in the Threads header as a little box that pops over the archived
/// threads): beside the plus, in with the head's hover, while anything is settled.
/// The popover the Threads head's archive box opens: the archived threads, to pull one back.
pub const SETTLED_MENU: &str = "sidebar-settled-menu";

/// The Threads head's archive box, faded in with the head's hover (`k`) and shown while its popover is open, so the
/// popover hangs from a box that is there (review of final-archive: "The popover must anchor to that box"). Tests read
/// `sb-threads-settled:shown` or `:rest`.
fn section_archive(title: &SharedString, model: &SidebarModel, ev: &SidebarEvents, t: &nova_kit::Theme, k: f32, cx: &App) -> Option<gpui::Stateful<Div>> {
    if title.as_ref() != THREADS || !model.has_settled() {
        return None;
    }
    let (open, hover) = (ev.open_settled.clone(), t.sidebar_hover);
    let showing = nova_kit::overlays::shows(SETTLED_MENU, cx);
    let k = if showing { 1.0 } else { k };
    Some(
        div()
            .id("sb-threads-settled")
            .debug_selector(|| "sb-threads-settled".into())
            .child(div().debug_selector(move || format!("sb-threads-settled:{}", if k > 0.5 { "shown" } else { "rest" })))
            .opacity(k)
            .when(showing, |d| d.bg(hover))
            .child(settled_slot().probe())
            .absolute()
            .right(u(48.))
            .top_0()
            .size(u(20.))
            .rounded(u(nova_kit::units::radius::BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(nova_kit::overlays::Tooltip::text("Settled"))
            // The overlay glyph: the kit embeds no "archive" icon file, so its `icon` drew an empty box.
            .child(nova_kit::overlays::glyph("archive", 12., t.text3))
            .on_click(move |e, w, cx| {
                cx.stop_propagation();
                open(e.position(), w, cx);
            }),
    )
}

/// The folds the person keeps (`collapsed`), in order: each section's, then the Pilots head's, then People's. Each one's
/// saved key, so a fold is remembered across restarts.
pub fn fold_keys(model: &SidebarModel) -> Vec<String> {
    model.sections.iter().map(|s| format!("sidebar.collapsed.{}", s.title)).chain(["sidebar.collapsed.head.pilots".to_string(), "sidebar.collapsed.head.people".to_string()]).collect()
}

/// The Pilots head's fold in `collapsed` (after the sections').
pub fn pilots_fold(model: &SidebarModel) -> usize {
    model.sections.len()
}

/// The People head's fold in `collapsed`.
pub fn people_fold(model: &SidebarModel) -> usize {
    model.sections.len() + 1
}

/// Whether fold `i` is folded.
pub fn folded(collapsed: &[bool], i: usize) -> bool {
    collapsed.get(i).copied().unwrap_or(false)
}

/// How far the sidebar's pinned head reaches: down to the first nav row (the switcher's row on macOS, the search row
/// on Windows).
pub fn head_height(mac: bool) -> f32 {
    nova_kit::platform::title_row_on(mac).nav_y - 1.0
}

/// The soft edge under the head once rows scroll beneath it.
pub const HEAD_FADE: f32 = 12.0;
/// The air under the list's last row, scrolled to its end, above the foot.
pub const LIST_END: f32 = 40.0;

/// A section shows its five most recent rows, then "See all" (BRAND 10 and 16); each person can set 3, 5, 10 or all.
pub const FOLD_AT: usize = 5;
/// The choices Settings offers for the rows a section shows; the last is all of them.
pub const ROWS_CHOICES: [usize; 4] = [3, 5, 10, usize::MAX];

/// A section's fold row: the threads folded away, or "Show less" once the person opened them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    More(usize),
    Less,
}

/// The projects the person unfolded, by section title (kept for the session).
#[derive(Default)]
pub struct Unfolded(pub std::collections::HashSet<SharedString>);
impl gpui::Global for Unfolded {}

/// Whether the person opened section `title`'s folded threads.
pub fn unfolded(title: &SharedString, cx: &App) -> bool {
    cx.try_global::<Unfolded>().is_some_and(|u| u.0.contains(title))
}

/// The threads section `si` draws, in order, and its fold row: past [`FOLD_AT`] the rest fold away, except the open
/// thread, which always shows (last, above the fold row). Pinned rows draw in the Pinned block, not here.
pub fn shown_channels<'a>(model: &'a SidebarModel, si: usize, route: &Route, unfolded: bool) -> (Vec<&'a Channel>, Option<Fold>) {
    let all: Vec<&Channel> = model.sections[si].channels.iter().filter(|c| !model.is_pinned(&Route::Channel(c.key.clone()))).collect();
    let cap = model.rows_per_section.max(1);
    let lit = model.lit(route);
    let open = |c: &Channel| lit.as_ref() == Some(&c.key);
    // Settling a thread archives it, a simple way to keep the view small: a settled
    // thread leaves the list for the Threads head's settled list; one opened from there or from search shows while open.
    let active: Vec<&Channel> = all.into_iter().filter(|c| !c.settled() || open(c)).collect();
    if unfolded && active.len() > cap {
        return (active, Some(Fold::Less));
    }
    let shown = if active.len() <= cap {
        active.clone()
    } else {
        // BRAND 10: the open thread, and every row that is unread or waits for the person, stays in view past the fold.
        let mut shown = active[..cap].to_vec();
        shown.extend(active[cap..].iter().copied().filter(|c| open(c) || c.unread.is_some() || c.needs || c.failed));
        shown
    };
    let fold = match active.len() - shown.len() {
        0 => None,
        m => Some(Fold::More(m)),
    };
    (shown, fold)
}

/// The sidebar's rows top to bottom as it draws them (#1240), each route with whether it is unread: the nav rows, the
/// Pinned block, then the sections and Direct in the person's order; a collapsed section's rows and a fold's hidden
/// threads are not drawn, so they are not listed.
pub fn row_order(model: &SidebarModel, route: &Route, collapsed: &[bool], unfolded: &std::collections::HashSet<SharedString>) -> Vec<(Route, bool)> {
    // Search opens a palette, not a place: arrows skip it.
    let mut out: Vec<(Route, bool)> = model.nav.iter().filter(|n| !matches!(n.route, Route::Search(_))).map(|n| (n.route.clone(), false)).collect();
    // The Pilots block under the nav, then Pinned.
    out.extend(model.direct.iter().filter(|d| d.is_pilot() && !folded(collapsed, pilots_fold(model))).map(|d| (Route::Dm(d.key.clone()), d.unread.is_some())).filter(|(r, _)| !model.is_pinned(r)));
    for (r, row) in model.pinned_rows() {
        let unread = match row {
            PinnedRow::Channel(_, c) => c.unread.is_some(),
            PinnedRow::Dm(d) => d.unread.is_some(),
            PinnedRow::Page(_) => false,
        };
        out.push((r, unread));
    }
    for block in model.blocks() {
        match block {
            None => out.extend(model.direct.iter().filter(|d| !d.is_pilot() && !folded(collapsed, people_fold(model))).map(|d| (Route::Dm(d.key.clone()), d.unread.is_some())).filter(|(r, _)| !model.is_pinned(r))),
            Some(si) if !collapsed.get(si).copied().unwrap_or(false) => {
                let (shown, _) = shown_channels(model, si, route, unfolded.contains(&model.sections[si].title));
                out.extend(shown.into_iter().map(|c| (c.route(), c.unread.is_some())));
            }
            Some(_) => {}
        }
    }
    out
}

/// The fold row under a section's threads: "N more" opens the rest, "Show less" folds them again.
fn fold_row(si: usize, title: SharedString, fold: Fold, y: f32, pitch: f32, window: &mut Window, cx: &mut App) -> gpui::Stateful<Div> {
    let t = cx.theme().clone();
    let hover = t.sidebar_hover;
    let id = ElementId::Name(format!("sb-fold-{si}").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let (_glyph, text) = match fold {
        // BRAND 10: "See all", never a count of what is hidden (the section head keeps the count).
        Fold::More(_) => ("chevron-down", SHOW_MORE.to_string()),
        Fold::Less => ("chevron-up", "Show less".to_string()),
    };
    let ring_id = id.clone();
    row_at_in(y, pitch, SECTION_INSET)
        .id(id)
        .debug_selector(move || format!("sb-fold-{si}"))
        .rounded(u(ROW_RADIUS))
        .cursor_pointer()
        .map(|d| KeyRing::new(&ring_id, None, window, cx).on(d, ROW_RADIUS, px(0.), &t))
        .bg(mix(gpui::transparent_black(), hover, h))
        .on_hover(row_fade_listener(hs))
        .on_click(move |_, w, cx| {
            let set = &mut cx.default_global::<Unfolded>().0;
            if !set.remove(&title) {
                set.insert(title.clone());
            }
            w.refresh();
        })
        // Reason's "Show more": the words alone on the lead edge, in third text.
        .child(div().absolute().left(u(LEAD_X)).top_0().h(u(pitch)).flex().items_center().child(label(text, Role::BODY, t.text3).debug_selector(move || format!("sb-fold-{si}-text"))))
}

fn row_at(y: f32, h: f32) -> Div {
    row_at_in(y, h, 0.0)
}

/// A row under its section header, stepped in by [`SECTION_INSET`].
fn row_at_in(y: f32, h: f32, inset: f32) -> Div {
    div().absolute().left(u(ROW_X + inset)).top(u(y)).w(u(row_w() - inset)).h(u(h))
}

thread_local! {
    /// Settings, Appearance, "Two-line coding threads": off draws every coding thread as one line.
    static TWO_LINE_THREADS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Sets whether a coding thread's row may take its second line (the person's choice, read each frame).
pub fn set_two_line_threads(on: bool) {
    TWO_LINE_THREADS.with(|c| c.set(on));
}

/// The open Direct row reads as active the way an open channel row does, so what is active is
/// plain to see: the selected fill (a step deeper than a channel's, never lighter); the name is weight 500 only
/// while unread (no bold for the open row).
/// A Pilot or person row's fill now (selected, or its hover faded in) and the opaque colour under its face.
fn row_fill(id: &ElementId, selected: bool, t: &Theme, window: &mut Window, cx: &mut App) -> (gpui::Hsla, gpui::Hsla) {
    if selected {
        return (lifted_fill(dm_fill(t)), if FILL_LIFTED.with(|f| f.get()) { t.sidebar } else { dm_fill(t) });
    }
    let k = hover_mix(&hover_state(id.clone(), window, cx), window, cx);
    (mix(gpui::transparent_black(), t.sidebar_hover, k), mix(t.sidebar, t.sidebar_hover, k))
}

thread_local! {
    /// The selection's highlight is travelling to the selected row (the morph): the row is selected
    /// (its ink and weight are live) but draws no fill of its own; the one moving highlight is its fill.
    static FILL_LIFTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Where the rows' scroller stands, as the sidebar last drew it: the band it shows (CSS px in from the sidebar's top and
/// bottom: under the pinned head, over the footer) and how far its rows are scrolled now. The root draws the
/// selection's travelling highlight in the same place, so it rides the rows as they are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowsView {
    pub top: f32,
    pub bottom: f32,
    pub scrolled: f32,
}

thread_local! {
    static ROWS: RefCell<Option<(gpui::ScrollHandle, f32, f32)>> = const { RefCell::new(None) };
}

/// The rows' scroller as the sidebar last drew it, its scroll read live; `None` before the sidebar is first drawn.
pub fn rows_view() -> Option<RowsView> {
    ROWS.with(|r| {
        r.borrow().as_ref().map(|(handle, top, bottom)| RowsView { top: *top, bottom: *bottom, scrolled: (-f32::from(handle.offset().y)).max(0.0) / nova_kit::zoom() })
    })
}

/// Set by the root around a sidebar build while the selection's highlight travels.
pub fn set_fill_lifted(on: bool) {
    FILL_LIFTED.with(|c| c.set(on));
}

/// The selected row's own fill `c`, or none while the travelling highlight stands in for it.
fn lifted_fill(c: gpui::Hsla) -> gpui::Hsla {
    if FILL_LIFTED.with(|f| f.get()) { gpui::transparent_black() } else { c }
}

pub fn dm_fill(t: &Theme) -> gpui::Hsla {
    t.selected_dm
}

/// A Direct row's height: one line, the channel rows' pitch (Slack).
pub fn dm_pitch() -> f32 {
    ROW_H
}

pub fn dm_name_role(unread: bool) -> Role {
    if unread { UNREAD_ROLE } else { SB_ROW }
}

/// A Direct row's box at `top` (`h` tall): the Pilot's mark (every mark in the sidebar `face_px`) or the
/// person's disc, the name, and the status under it (`one_line`: on its right, and only while the bot is Working unless
/// `keep_status`, as Slack's Direct rows carry no second line).
#[allow(clippy::too_many_arguments)]
fn dm_row(dm: &Dm, id: ElementId, top: f32, h: f32, one_line: bool, keep_status: bool, right: f32, sel: String, face_px: f32, face_top: f32, selected: bool, show_marks: bool, window: &mut Window, cx: &mut App) -> gpui::Stateful<Div> {
    let t = cx.theme().clone();
    // A Pilot or person row fades in its hover as every other sidebar row does, and
    // a face's ring takes the row's fill under it.
    let (fill, surface) = row_fill(&id, selected, &t, window, cx);
    let hs = hover_state(id.clone(), window, cx);
    let face: Option<gpui::AnyElement> = match &dm.who {
        DmWho::Pilot(_) if !show_marks => None,
        DmWho::Pilot(m) => {
            // A Pilot face reads bigger than a person's disc here too.
            let side = pilot_face(h);
            let k = dm.key.clone();
            Some(div().absolute().left(u(BOT_MARK_X)).top(u((h - side) / 2.0)).debug_selector(move || format!("sb-face-{k}")).child(nova_kit::icons::live_face(*m, dm.live, side, surface, window, cx)).into_any_element())
        }
        DmWho::Person { initials, fill } => {
            let size = if one_line { face_px + 4.0 } else { nova_kit::icons::list_face(h) };
            // 1239: presence on the face's corner, in a ring of the row's surface (Slack): filled online, a hairline ring away.
            let presence = dm.presence.map(|p| {
                let (state, mark) = match p {
                    Presence::Online => ("online", dot(6., t.ok_dot)),
                    Presence::Away => ("away", div().size(u(6.)).rounded_full().border(u(1.)).border_color(t.text3)),
                };
                let key = dm.key.clone();
                div().absolute().right(u(-1.5)).bottom(u(-1.5)).p(u(1.5)).rounded_full().bg(surface).child(mark.debug_selector(move || format!("sb-presence-{state}-{key}")))
            });
            let k = dm.key.clone();
            let face = div().relative().size(u(size)).debug_selector(move || format!("sb-face-{k}")).child(avatar(initials.clone(), size, *fill)).children(presence);
            let (left, top) = if one_line { (LEAD_CX - size / 2.0, face_top - 2.0) } else { (BOT_MARK_X + (pilot_face(h) - size) / 2.0, (h - size) / 2.0) };
            Some(div().absolute().left(u(left)).top(u(top)).child(face).into_any_element())
        }
        // The group's face: up to three member faces stacked as one, ringed by the row's ground.
        DmWho::Group(faces) if !faces.is_empty() => {
            // The stack takes a Pilot's face, the row driving the size.
            let side = nova_kit::icons::list_face(h);
            let face = stack_face(side) - 3.0;
            let leads = faces.iter().map(|l| nova_kit::overlays::menu::lead(l, face, t.text2, &t).into_any_element());
            let k = dm.key.clone();
            Some(div().absolute().left(u(BOT_MARK_X + (pilot_face(h) - side) / 2.0)).top(u((h - side) / 2.0)).debug_selector(move || format!("sb-face-{k}")).child(face_stack(leads, side, surface)).into_any_element())
        }
        DmWho::Group(_) => None,
    };
    // A group row's name clears its stacked glyph; every other face is one disc.
    let name_x = match &dm.who {
        DmWho::Group(faces) if !faces.is_empty() => row::text_x(h),
        // A pinned Pilot's name lines up with the Pilots block's names.
        DmWho::Pilot(_) if face.is_some() => row::text_x(h),
        DmWho::Person { .. } if face.is_some() && !one_line => row::text_x(h),
        _ if face.is_some() => DM_NAME_X,
        _ => 21.0,
    };
    let status = div()
        .flex()
        .items_center()
        .child(ellipsis(label(dm.status.clone(), Role::CAPTION, t.text3)));
    let ring_id = id.clone();
    let row = div()
        .id(id)
        .absolute()
        .left(u(ROW_X))
        .top(u(top))
        .w(u(row_w()))
        .h(u(h))
        .rounded(u(ROW_RADIUS))
        .cursor_pointer()
        .map(|d| KeyRing::new(&ring_id, None, window, cx).on(d, ROW_RADIUS, px(0.), &t))
        .map(|d| {
            // The press shows on mouse-down, before the click routes (round 2, lane M).
            let ps = press_state(ring_id.clone(), window, cx);
            let p = hover_mix(&ps, window, cx);
            on_press(d.child(row_bg(h, pressed(fill, t.sidebar_hover, p), format!("sb-fill-{}", dm.key))), &ps)
        })
        .on_hover(row_fade_listener(hs))
        // The face stays inside its row (a Pilot's face box runs past a 32 row at Large and crossed the name above).
        .children(face.map(|f| div().absolute().left_0().top_0().size_full().overflow_hidden().child(f)));
    // 1236: unread reads as Slack's, the name at weight 600 in full ink and the count an ink pill on the right; a read
    // row's name is muted.
    let unread = badge(dm.unread).is_some();
    let ink = name_style(unread, selected, &t).1;
    // A two-line row's name is a Pilot row's: one type and ink for Pilots and People.
    let (role, ink) = if one_line { (dm_name_role(unread), ink) } else { (row::title(unread), t.text1) };
    let name = label(dm.name.clone(), role, ink).debug_selector(move || sel.clone());
    let count = badge(dm.unread).map(|n| div().flex_none().ml(u(8.)).child(count_pill(n, format!("sb-dm-badge-{}", dm.key), &t)));
    // A light centres on the end column, so every row's ending is spaced the same; a pinned row
    // keeps that column for its pin and passes its light's own inset.
    let right = if count.is_some() && right <= row::RIGHT { trail_right() } else { right };
    let two_right = if count.is_some() { trail_right() } else { row::RIGHT };
    if one_line {
        // One line: the name, and the status on the right only while it says something (Working, or a Recent row).
        let status = (keep_status || dm.working).then(|| status.min_w(gpui::px(0.)).max_w(u(120.)).ml(u(8.)));
        row.child(div().absolute().left(u(name_x)).right(u(right)).top_0().h(u(h)).flex().items_center().child(ellipsis(name)).children(status).children(count))
    } else {
        // Two lines: a bot's latest message at 12 in text 2 (Reason's teammate row), else the status (a Recent row).
        let key = dm.key.clone();
        let second = match dm.latest.clone().filter(|l| !l.is_empty()) {
            Some(l) => div().debug_selector(move || format!("sb-dm-latest-{key}")).flex().items_center().child(ellipsis(label(l, row::SUB, t.text3))),
            None if dm.is_pilot() => status,
            None => div().flex().items_center().child(ellipsis(label(dm.second_line(), row::SUB, t.text3))),
        };
        let key = dm.key.clone();
        // No flex_1 here: in the column it would grow the line down the row and part the two lines.
        let second = div().debug_selector(move || format!("sb-dm-second-{key}")).min_w(gpui::px(0.)).flex().items_center().child(second.flex_1().min_w(gpui::px(0.)));
        // The two lines stack in one column centred in the row, as a Pilot's: at Large they grow apart, never into each other.
        let first = div().flex().items_center().child(title_slot(name)).children(count);
        row.child(div().absolute().left(u(name_x)).right(u(two_right)).top_0().h(u(h)).flex().flex_col().justify_center().gap(u(row::LINE_GAP)).child(first).child(second))
    }
}

/// A row's glyph, the same in its section and pinned: a settled check, the person's colour, the project's tile or the
/// kind. A kept draft never changes it (the pencil read as rename).
fn channel_lead(ch: &Channel, selected: bool, two_lines: bool, t: &Theme) -> gpui::AnyElement {
    // A working thread keeps its own mark, the one its header's pill wears (the
    // working eyes had stood in for the project's tile here and not there); its second line shimmers.
    if ch.settled() {
        // Still-open S1: a settled thread leads with a quiet check in place of its glyph.
        let k = ch.key.clone();
        div().w(u(NAV_ICON)).flex().justify_center().debug_selector(move || format!("sb-settled-{k}")).child(icon("check", NAV_GLYPH, t.text3)).into_any_element()
    } else if let Some(c) = ch.color {
        // Still-open S1: a coloured thread's glyph wears its colour (over its project tile: the person chose it).
        let k = ch.key.clone();
        kind_lead_at(&ch.key, ch.glyph(), if !two_lines && ch.kind == Kind::Channel { CHANNEL_GLYPH } else { NAV_GLYPH }, gpui::rgb(c).into()).debug_selector(move || format!("sb-color-{k}")).into_any_element()
    } else if let Some(tile) = ch.tile.as_ref().filter(|_| ch.kind.is_code() && ch.icon.is_none()) {
        let k = ch.key.clone();
        div().w(u(NAV_ICON)).flex().justify_center().child(nova_kit::project_tile::tile(format!("sb-tile-{k}"), tile, NAV_GLYPH)).into_any_element()
    } else if !two_lines && ch.kind == Kind::Channel {
        kind_lead_at(&ch.key, ch.glyph(), CHANNEL_GLYPH, if selected || ch.is_unread() { t.text1 } else { t.text3 }).into_any_element()
    } else {
        kind_lead_at(&ch.key, ch.glyph(), NAV_GLYPH, if selected { t.text1 } else { t.text2 }).into_any_element()
    }
}

/// A session row's title ink: full (under the Pilots' 600, over the channels' regular), a muted row's quieter.
fn title_ink(ch: &Channel, selected: bool, t: &Theme) -> Hsla {
    if ch.muted && !selected { t.text3 } else { t.text1 }
}

/// The first glyph of a thread's second line (Reason's session row: where it runs, small and quiet): its place's
/// ([`Channel::glyph`]), in the colour the person gave the row, or a check once it is settled (`mark_settled`;
/// the archive box, where every row is settled, leaves it off). A channel's # is the same glyph, inline before its name.
/// A thread's place glyph names its computer in a tooltip and opens that computer's name and icon on a right-click.
fn meta_place(ch: &Channel, mark_settled: bool, t: &Theme) -> gpui::AnyElement {
    let k = ch.key.clone();
    let (glyph, ink, sel) = if mark_settled && ch.settled() {
        ("check", t.text3, format!("sb-settled-{k}"))
    } else if let Some(c) = ch.color {
        (ch.glyph(), gpui::rgb(c).into(), format!("sb-color-{k}"))
    } else {
        (ch.glyph(), t.text3, format!("sb-meta-kind-{k}"))
    };
    let place = format!("sb-meta-place-{k}");
    let inner = div().debug_selector(move || sel).child(icon(glyph, STATUS_GLYPH, ink));
    let Some(name) = ch.computer.clone().filter(|_| ch.kind != Kind::Channel) else {
        return div().flex_none().debug_selector(move || place).child(inner).into_any_element();
    };
    let (said, key) = (format!("sb-computer-{k}:{name}"), k.clone());
    div()
        .id(ElementId::Name(format!("sb-meta-place-{k}").into()))
        .flex_none()
        .debug_selector(move || place)
        .tooltip(nova_kit::overlays::Tooltip::text(name))
        .on_context_menu(move |at, w, cx| {
            let open = *COMPUTER.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(open) = open {
                open(key.clone(), at, w, cx);
            }
        })
        .child(div().debug_selector(move || said))
        .child(inner)
        .into_any_element()
}

/// A session row's quiet "..." (Slack; Reason's session row ends its hover actions with it): it fades in with the row's
/// hover over the row's light, in the end column on the title's line, and opens the row's menu, the one a right-click
/// opens.
fn channel_more(me: &SidebarTarget, ch: &Channel, h: f32, selected: bool, k: f32, ev: &SidebarEvents, t: &Theme) -> gpui::Stateful<Div> {
    let (open, me) = (ev.context.clone(), me.clone());
    let key = ch.key.clone();
    let (fill, hover) = (if selected { lifted_fill(t.selected) } else { t.sidebar_hover }, t.hover_raised);
    let shown = (k > 0.5).then(|| {
        let key = key.clone();
        div().debug_selector(move || format!("sb-more-{key}:shown"))
    });
    div()
        .id(ElementId::Name(format!("sb-more-{key}").into()))
        .debug_selector(move || format!("sb-more-{key}"))
        .absolute()
        .right(u(end_c() - SETTLE_BOX / 2.0))
        .top(u(end_top(ch, h)))
        .size(u(SETTLE_BOX))
        .rounded(u(nova_kit::units::radius::BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .bg(fill)
        .opacity(k)
        .children(shown)
        .child(icon("dots", 14., t.text2))
        // No `occlude`: a control that blocks the row's hitbox takes the row's hover away, the row's fade runs out,
        // the control (drawn only while the row is hovered) goes and the row is hovered again, a blink every 150 ms
        // under a resting pointer. Its click still stops here.
        .when(k > 0.0, |d| {
            d.cursor_pointer().hover(move |s| s.bg(hover)).tooltip(nova_kit::overlays::Tooltip::text("More")).on_click(move |e, w, cx| {
                cx.stop_propagation();
                open(me.clone(), e.position(), w, cx);
                menu_opened(me.clone(), cx);
            })
        })
}

/// The settle check's box on a thread row's title line, and its glyph (T3 Code's: a 12 check in muted ink).
pub const SETTLE_BOX: f32 = 20.0;
const SETTLE_GLYPH: f32 = 12.0;

/// Where a 20 box at a row's end sits: on a two-line row's title line, as Reason's lights do, so the second line runs
/// under it whole; centred in a one-line row.
fn end_top(ch: &Channel, h: f32) -> f32 {
    let role = row::session_title(ch.is_unread());
    let top = if h < row::h() { (h - SETTLE_BOX) / 2.0 } else { row::title_top(h, role) + (nova_kit::typeface::line_px(role) - SETTLE_BOX) / 2.0 };
    top.round()
}

/// A thread row's settle check (a check mark at the top right on hover, so a hovered thread can be settled): it
/// fades in with the row's hover at the title line's right end, just before the row's "..." (Reason's session row:
/// its actions, the "..." last), on the row's hover fill so the title's end gives way, and one click settles it.
/// Whether a row settles from its hover check: a thread not yet settled (a channel does not settle).
fn settles(ch: &Channel) -> bool {
    ch.kind != Kind::Channel && !ch.settled()
}

fn settle_check(ch: &Channel, h: f32, selected: bool, k: f32, ev: &SidebarEvents, t: &Theme) -> gpui::Stateful<Div> {
    let (settle, key, sel) = (ev.settle.clone(), ch.key.clone(), ch.key.clone());
    let (fill, hover) = (if selected { lifted_fill(t.selected) } else { t.sidebar_hover }, t.hover_raised);
    let shown = (k > 0.5).then(|| {
        let key = key.clone();
        div().debug_selector(move || format!("sb-settle-{key}:shown"))
    });
    div()
        .id(ElementId::Name(format!("sb-settle-{key}").into()))
        .debug_selector(move || format!("sb-settle-{sel}"))
        .absolute()
        .right(u(end_c() + SETTLE_BOX / 2.0 + 2.0))
        .top(u(end_top(ch, h)))
        .size(u(SETTLE_BOX))
        .rounded(u(nova_kit::units::radius::BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .bg(fill)
        .opacity(k)
        .children(shown)
        .child(icon("check", SETTLE_GLYPH, t.text2))
        // No `occlude`: a control that blocks the row's hitbox takes the row's hover away, the row's fade runs out,
        // the control (drawn only while the row is hovered) goes and the row is hovered again, a blink every 150 ms
        // under a resting pointer. Its click still stops here.
        .when(k > 0.0, |d| {
            d.cursor_pointer().hover(move |s| s.bg(hover)).tooltip(nova_kit::overlays::Tooltip::text("Settle")).on_click(move |_, w, cx| {
                cx.stop_propagation();
                settle(key.clone(), w, cx)
            })
        })
}

/// A one-line channel's name reads in the regular weight until it is unread.
fn channel_role(ch: &Channel, two_lines: bool, role: Role) -> Role {
    if !two_lines && ch.kind == Kind::Channel && !ch.is_unread() { CHANNEL_ROLE } else { role }
}

/// A session row's title line in its two-line row: its top and its height.
fn session_title_line(ch: &Channel) -> (f32, f32) {
    let role = row::session_title(ch.is_unread());
    (row::title_top(row::h(), role), nova_kit::typeface::line_px(role))
}

/// Reason's session row, the one format a channel and a thread share, as Reason Machines draws them: no leading slot;
/// the title on the heads' edge, a channel's # inline before its name, beside it; under it the second line
/// on the same edge, a thread's place glyph and status first. The title ends `right.0` and the second line `right.1`
/// in from the row's right, before the end column ("the blue dots for activity... overlap sometimes some of the text"),
/// the title further in while a hovered thread's settle check stands on its line.
#[allow(clippy::too_many_arguments)]
fn session_lines(model: &SidebarModel, ch: &Channel, text: &SharedString, selected: bool, working: bool, right: (f32, f32), t: &Theme, window: &mut Window, cx: &mut App) -> Vec<gpui::AnyElement> {
    let k = ch.key.clone();
    let role = row::session_title(ch.is_unread());
    let (line1, line1_h) = session_title_line(ch);
    let line2 = line1 + line1_h + row::LINE_GAP;
    let channel = ch.kind == Kind::Channel;
    let (title_sel, line_sel) = (format!("sb-title-line-{k}"), format!("sb-session-line-{k}"));
    let mut out = Vec::new();
    if channel {
        out.push(div().absolute().left(u(LEAD_X)).top(u(line1)).h(u(line1_h)).flex().items_center().child(meta_place(ch, true, t)).into_any_element());
    }
    let label_k = k.clone();
    // A session's title is in full ink: under the Pilots' 600, over the channels' regular. A muted one reads quieter.
    let title = label(ch.name.clone(), role, title_ink(ch, selected, t)).debug_selector(move || format!("ch-{label_k}-label"));
    out.push(
        div()
            .absolute()
            .left(u(if channel { LEAD_X + STATUS_GLYPH + 4. } else { LEAD_X }))
            .right(u(right.0))
            .top(u(line1))
            .h(u(line1_h))
            .flex()
            .items_center()
            .debug_selector(|| "thread-row-title".into())
            .child(div().absolute().left_0().top_0().size_full().debug_selector(move || title_sel))
            .child(title_slot(title))
            .into_any_element(),
    );
    let status = line_glyph(ch, model.session_line(&ch.key).0.or_else(|| SessionStatus::from_line(text)), t);
    out.push(
        div()
            .debug_selector(move || line_sel)
            .absolute()
            .left(u(LEAD_X))
            .right(u(right.1))
            .top(u(line2))
            .h(u(nova_kit::typeface::line_px(row::SUB)))
            .flex()
            .items_center()
            .gap(u(4.))
            .when(!channel, |d| d.child(meta_place(ch, true, t)))
            .children(status.map(|(g, c)| {
                let k = k.clone();
                div().flex_none().debug_selector(move || format!("sb-status-{g}-{k}")).child(icon(g, STATUS_GLYPH, c))
            }))
            // A channel's line is its latest activity in words; only a session's line shimmers.
            .child(if working && !channel {
                // Only the branch shimmers and gives way; the count stays whole beside it (201 at Large). The head's own
                // parts (a computer, the branch) shimmer a gap apart, the last giving way.
                let (head, count) = split_count(text);
                let parts: Vec<String> = head.split(SEP).map(str::to_string).collect();
                let last = parts.len() - 1;
                let mut d = div().h_full().flex_1().min_w_0().flex().items_center().gap(u(CODE_PART_GAP)).overflow_hidden().whitespace_nowrap();
                for (i, part) in parts.into_iter().enumerate() {
                    let s = nova_kit::controls::shimmer_text(part, SUBLINE, t.text3, t.text1, true, window, cx);
                    d = d.child(if i < last { s.flex_none() } else { s.flex_shrink(1.).min_w_0().text_ellipsis().debug_selector(|| "sb-code-live".into()) });
                }
                d.children(count.map(|c| label(c, Role::MONO_META, t.text3).flex_none().debug_selector(|| "sb-code-count".into())))
            } else {
                code_line(text, t)
            })
            .into_any_element(),
    );
    out
}

/// How many rows the archive box shows before its list scrolls.
pub const SETTLED_ROWS: usize = 8;
/// The archive box's row width: room for who ran a thread, where and how it ended beside its title.
pub const SETTLED_W: f32 = 320.0;
/// The mark of who ran a settled thread, before its title, centred on its second line's place glyph.
const SETTLED_MARK: f32 = 16.0;

/// A settled thread in the Threads head's archive box, with more than its title: Reason's session row, its title
/// over its second line on one edge. The title leads with the mark of the Pilot or agent that ran it, in the place
/// glyph's column, and ends on when it settled ("2d ago"); the second line says where it ran (this computer, another
/// or the cloud) with its branch, and ends on how it ended (PR merged, PR open, draft, stopped). Hovered, the time
/// gives way to Restore (`restore`: it pulls the thread back and leaves the box open); a click on the row (`open`)
/// opens the thread, left settled (the coordinator's call with the note: "On hover a row shows Restore. Clicking the
/// row opens the thread").
/// `now` is the time, in ms, its settled time is told against.
#[allow(clippy::too_many_arguments)]
pub fn settled_row(model: &SidebarModel, ch: &Channel, w: f32, now: i64, open: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static, restore: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let t = cx.theme().clone();
    let k = ch.key.clone();
    let id = ElementId::Name(format!("settled-row-{k}").into());
    let hs = hover_state(id.clone(), window, cx);
    let hm = hover_mix(&hs, window, cx);
    let info = model.settled_of(&k);
    let role = row::session_title(ch.is_unread());
    let (line1, line1_h) = session_title_line(ch);
    let line2 = line1 + line1_h + row::LINE_GAP;
    let marker = |sel: String| div().absolute().debug_selector(move || sel);
    // The mark sits centred on the place glyph's column; both lines' words start one edge after it.
    let mark_x = LEAD_X + (STATUS_GLYPH - SETTLED_MARK) / 2.0;
    let text_x = LEAD_X + STATUS_GLYPH + 6.0;
    let by = info.and_then(|s| s.by.clone());
    let mark = {
        let (sel, named) = (format!("settled-by-{k}"), by.as_ref().map(|(_, n)| format!("settled-by-{k}:{n}")));
        div()
            .absolute()
            .left(u(mark_x))
            .top(u(line1 + (line1_h - SETTLED_MARK) / 2.0))
            .size(u(SETTLED_MARK))
            .flex()
            .items_center()
            .justify_center()
            .debug_selector(move || sel)
            .children(named.map(marker))
            .children(by.map(|(lead, _)| nova_kit::overlays::menu::lead(&lead, SETTLED_MARK, t.text2, &t)))
    };
    let ago = nova_kit::platform::ago(((now - ch.settled_at.unwrap_or(now)).max(0) / 60_000) as u32);
    let trailing = if hm > 0.5 {
        let (sel, shown, rk) = (format!("settled-restore-{k}"), format!("settled-restore-{k}:shown"), k.clone());
        let restore = Rc::new(restore);
        div()
            .flex_none()
            .debug_selector(move || sel)
            .opacity((hm - 0.5) * 2.0)
            .child(marker(shown))
            .child(Button::quiet_text(ElementId::Name(format!("settled-restore-button-{rk}").into()), "Restore").on_click(move |_, w, cx| {
                cx.stop_propagation();
                restore(w, cx);
            }))
            .into_any_element()
    } else {
        let (sel, said) = (format!("settled-ago-{k}"), format!("settled-ago-{k}:{ago}"));
        div().flex_none().debug_selector(move || sel).opacity(1.0 - hm * 2.0).child(marker(said)).child(label(ago, row::SUB, t.text3)).into_any_element()
    };
    let (title_sel, titled) = (format!("settled-title-{k}"), format!("settled-title-{k}:{}", ch.name));
    let first = div()
        .absolute()
        .left(u(text_x))
        .right(u(LEAD_X))
        .top(u(line1))
        .h(u(line1_h))
        .flex()
        .items_center()
        .gap(u(8.))
        .child(div().flex_1().min_w_0().flex().items_center().debug_selector(move || title_sel).child(marker(titled)).child(title_slot(label(ch.name.clone(), role, title_ink(ch, false, &t)))))
        .child(trailing);
    let place = settled_where(ch, info);
    let glyph = ch.place.unwrap_or_else(|| if ch.kind == Kind::Cloud && info.and_then(|s| s.computer.as_ref()).is_none() { "cloud" } else { "laptop" });
    let (place_sel, where_sel, said) = (format!("settled-place-{k}"), format!("settled-where-{k}"), format!("settled-where-{k}:{place}"));
    let end = info.and_then(|s| s.end).map(|e| {
        let (g, ink) = e.glyph(&t);
        let (sel, said) = (format!("settled-end-{k}"), format!("settled-end-{k}:{}", e.word()));
        div().flex_none().flex().items_center().gap(u(4.)).debug_selector(move || sel).child(marker(said)).child(icon(g, STATUS_GLYPH, ink)).child(label(e.word(), row::SUB, t.text3))
    });
    let second = div()
        .absolute()
        .left(u(LEAD_X))
        .right(u(LEAD_X))
        .top(u(line2))
        .h(u(nova_kit::typeface::line_px(row::SUB)))
        .flex()
        .items_center()
        .gap(u(6.))
        .child(div().flex_none().debug_selector(move || place_sel).child(icon(glyph, STATUS_GLYPH, t.text3)))
        .child(div().flex_1().min_w_0().h_full().flex().items_center().overflow_hidden().whitespace_nowrap().debug_selector(move || where_sel).child(marker(said)).child(parts_line(&place, row::SUB, t.text3)))
        .children(end);
    div()
        .id(id)
        .debug_selector(move || format!("settled-row-{k}"))
        .relative()
        .flex_none()
        .w(u(w))
        .h(u(row::h()))
        .rounded(u(ROW_RADIUS))
        .cursor_pointer()
        .bg(mix(gpui::transparent_black(), t.hover, hm))
        .on_hover(row_fade_listener(hs))
        .on_click(open)
        .child(mark)
        .child(first)
        .child(second)
        .into_any_element()
}

/// The room a session row's hover actions take on its title line, in from the end column's right edge: the "..." and,
/// on a thread that settles, the settle check before it.
fn hover_room(ch: &Channel) -> f32 {
    end_c() + SETTLE_BOX / 2.0 + if settles(ch) { SETTLE_BOX + 2.0 } else { 0.0 } - trail_right()
}

/// A row's fill: a two-line row's stands [`row::FILL_Y`] in from its pitch over and under, so two lit rows never touch
/// (Reason's session rows: 42 fills 3 apart in a 45 pitch); a one-line row's fills its pitch.
fn row_bg(h: f32, fill: Hsla, sel: String) -> Div {
    let y = if h >= row::h() { row::FILL_Y } else { 0.0 };
    div().absolute().left_0().right_0().top(u(y)).bottom(u(y)).rounded(u(ROW_RADIUS)).bg(fill).debug_selector(move || sel)
}

/// A thread's two-line row, the same in its section and pinned (which adds the pin on its title line). The title line
/// ends as T3 Code's rows do: the pin, the recency time ([`recency`], second role, quiet), then the row's light top
/// right, where a hover's actions take their place; the second line runs the row's width under them.
#[allow(clippy::too_many_arguments)]
fn thread_row(model: &SidebarModel, ch: &Channel, text: SharedString, selected: bool, working: bool, _lead: gpui::AnyElement, on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static, pin: Option<gpui::AnyElement>, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let t = cx.theme().clone();
    let id = ElementId::Name(format!("ch-{}", ch.key).into());
    let hs = hover_state(id.clone(), window, cx);
    // Lit as on hover while its own menu shows.
    let hm = if menu_open_on(&ch.key, cx) { 1.0 } else { hover_mix(&hs, window, cx) };
    let meta = channel_meta(ch, &t);
    let pinned = pin.is_some();
    let k = ch.key.clone();
    let (line1, line1_h) = session_title_line(ch);
    let time = ch.active_at.map(|at| recency(now_ms(), at));
    let time_w = time.as_ref().map_or(0.0, |s| nova_kit::typeface::text_width(s, row::SUB, window).ceil());
    // The light keeps the end column; with none the time ends on the row's text edge, as far in as the words start.
    let end = if meta.is_some() { PILL_H } else { LEAD_X - trail_right() };
    let rest = time_w + end;
    let pin_room = if pinned { PILL_H + PIN_GAP } else { 0.0 };
    // The title ends before the time, the light and the pin; hovered, before the actions that take their place.
    let room = if hm > 0.0 { rest.max(hover_room(ch)) } else { rest };
    let title_right = trail_right() + room + pin_room + TITLE_GAP;
    let lines = session_lines(model, ch, &text, selected, working, (title_right, LEAD_X), &t, window, cx);
    let time_el = time.map(|said| {
        let (sel, marked) = (format!("sb-time-{k}"), format!("sb-time-{k}:{said}"));
        div().flex_none().debug_selector(move || sel).child(div().absolute().debug_selector(move || marked)).child(label(said, row::SUB, t.text3).whitespace_nowrap())
    });
    let at_rest = div().flex_none().h_full().flex().items_center().opacity(1.0 - hm).children(time_el).child(match meta {
        Some(m) => m,
        None => div().flex_none().w(u(end)),
    });
    let end_line = div()
        .absolute()
        .right(u(trail_right()))
        .top(u(line1))
        .h(u(line1_h))
        .flex()
        .items_center()
        .gap(u(PIN_GAP))
        .debug_selector({
            let k = k.clone();
            move || format!("sb-end-line-{k}")
        })
        .children(pin)
        .child(at_rest.min_w(u(if hm > 0.0 { room } else { 0.0 })).justify_end());
    let fill_sel = format!("sb-fill-{k}");
    div()
        .id(id.clone())
        .debug_selector(|| "thread-row".into())
        .size_full()
        .cursor_pointer()
        .map(|d| {
            let ps = press_state(id.clone(), window, cx);
            let p = hover_mix(&ps, window, cx);
            on_press(d.child(row_bg(row::h(), pressed(if selected { lifted_fill(t.selected) } else { mix(gpui::transparent_black(), t.sidebar_hover, hm) }, t.sidebar_hover, p), fill_sel)), &ps)
        })
        .on_hover(row_fade_listener(hs))
        .map(|d| KeyRing::new(&id, None, window, cx).on(d, ROW_RADIUS, px(0.), &t))
        .on_click(on_click)
        .children(lines)
        .child(end_line)
        // The open coding thread, for tests: its row is lit where it lists.
        .children((selected && ch.kind != Kind::Channel).then(|| div().absolute().left_0().top_0().size_full().debug_selector(|| "thread-row-open".into())))
        .into_any_element()
}

/// Between the pin, the time and the light on a title line, and the least gap from the title to them.
const PIN_GAP: f32 = 4.0;
const TITLE_GAP: f32 = 8.0;

/// A bot's mark in the Pilots block (just the native Pilot logo, no square around it):
/// the bare mark at one native size, drawing and moving while the Pilot works, drawn bigger.
/// The Pilots must read nice and large: Reason's bot mark measures 27 in its 45
/// row; ours is a 28 tile (one round shape for every Pilot) in the 48 two-line row every thread row has.
/// The Pilot face fills the two-line row (about 32 px at Default text, scaling with text size):
/// the kit's list face at Default text; a row draws [`nova_kit::icons::list_face`] of its height.
pub const BOT_MARK: f32 = nova_kit::icons::LIST_FACE;
/// What a Pilot's mark inks of its `face` box: the flat tile inside the kit's whole-pixel margin.
pub fn mark_ink(face: f32) -> f32 {
    face - 2.0 * nova_kit::marks::house::margin(face)
}
/// A Pilot's face box in a sidebar row `row_h` tall: the smallest whole box whose mark reads at a person's disc there
/// (a Pilot's face reads as big as a person's), 36 at Default text for a 32 disc, held inside the row. A person's disc
/// and a group's stack centre in it.
pub fn pilot_face(row_h: f32) -> f32 {
    let disc = nova_kit::icons::list_face(row_h);
    let fits = (disc as u32..disc as u32 + 16).map(|b| b as f32).find(|b| mark_ink(*b) >= disc).unwrap_or(disc + 4.0);
    fits.min(row_h - 6.0)
}
/// A two-line Pilot row (bigger marks, room to read what each one is doing).
pub const BOT_ROW_H: f32 = TWO_LINE_H;
/// The mark's inset from its row's edge (centred on the nav glyphs' line, the 38 mark ran past the
/// selected row's fill; one 4 px step keeps it inside).
pub const BOT_MARK_X: f32 = row::FACE_X;

/// A Pilot's name in its row: Reason's bot name, 14 / 420, and the unread weight over it.
pub const PILOT_NAME: Role = row::TITLE;
pub const PILOT_UNREAD: Role = row::TITLE_UNREAD;
/// A person's or group's name in Direct: one icon gap right of the disc.
const DM_NAME_X: f32 = nova_kit::units::nav::label_x(NAV_ICON_X, NAV_ICON);

/// A Direct or Pilot row's height: [`BOT_ROW_H`] with its second line, else the Direct pitch.
pub fn bot_h(dm: &Dm, small_pilots: bool) -> f32 {
    if dm.two_line(small_pilots) { row::h() } else { dm_pitch() }
}

/// COMPONENTS A "Pilot row": 44 tall (with "Bigger Pilot rows" off one line at the row pitch), the tile, the name 14/420
/// on line 1 (500 while unread) with its unread pill on the right, and its status or latest message at 12 text 2 on
/// line 2, each line ending in an ellipsis.
#[allow(clippy::too_many_arguments)]
fn bot_row(dm: &Dm, sel: String, right: f32, top: f32, h: f32, small: bool, selected: bool, show_marks: bool, window: &mut Window, cx: &mut App) -> gpui::Stateful<Div> {
    let t = cx.theme().clone();
    let id = ElementId::Name(format!("dm-{}", dm.key).into());
    let ring_id = id.clone();
    // The hover fades in, and the mark's ring is the row's fill (it was the white page
    // ground, a halo on the grey sidebar in light).
    let (fill, surface) = row_fill(&id, selected, &t, window, cx);
    let hs = hover_state(id.clone(), window, cx);
    // The mark reads at a person's disc (a 40 box at Default, with the text), its box inside the row.
    let face = pilot_face(h);
    let tile = match &dm.who {
        DmWho::Pilot(m) if show_marks => Some(
            div()
                .debug_selector({
                    let k = dm.key.clone();
                    move || format!("sb-bot-mark-{k}")
                })
                .absolute()
                .left(u(BOT_MARK_X))
                .top(u((h - face) / 2.0))
                .size(u(face))
                .child(nova_kit::icons::live_face(*m, dm.live, face, surface, window, cx)),
        ),
        _ => None,
    };
    let name_x = if tile.is_some() { row::text_x(h) } else { 21.0 };
    let unread = badge(dm.unread).is_some();
    let ink = name_style(unread, selected, &t).1;
    // Reason's font hierarchy: a Pilot's name is Reason's bot name, 14 / 420 in ink
    // (was BRAND 5's 600); unread still lifts it to the unread weight.
    let _ = ink;
    let name = label(dm.name.clone(), row::title(unread), t.text1).debug_selector(move || sel.clone());
    let count = badge(dm.unread).map(|n| div().flex_none().ml(u(8.)).child(count_pill(n, format!("sb-dm-badge-{}", dm.key), &t)));
    // A light centres on the end column, so every row's ending is spaced the same; a pinned row
    // keeps that column for its pin and passes its light's own inset.
    let right = if count.is_some() && right <= row::RIGHT { trail_right() } else { right };
    let row = div()
        .id(id)
        .absolute()
        .left(u(ROW_X))
        .top(u(top))
        .w(u(row_w()))
        .h(u(h))
        .rounded(u(ROW_RADIUS))
        .cursor_pointer()
        .map(|d| KeyRing::new(&ring_id, None, window, cx).on(d, ROW_RADIUS, px(0.), &t))
        .map(|d| {
            // The press shows on mouse-down, before the click routes (round 2, lane M).
            let ps = press_state(ring_id.clone(), window, cx);
            let p = hover_mix(&ps, window, cx);
            on_press(d.child(row_bg(h, pressed(fill, t.sidebar_hover, p), format!("sb-fill-{}", dm.key))), &ps)
        })
        .on_hover(row_fade_listener(hs))
        .children(tile);
    if small {
        return row.child(div().absolute().left(u(name_x)).right(u(right)).top_0().h(u(h)).flex().items_center().child(ellipsis(name)).children(count));
    }
    let key = dm.key.clone();
    let second = div()
        .debug_selector(move || format!("sb-dm-latest-{key}"))
        .flex()
        .items_center()
        .children(pilot_lead(dm, &t).map(|(state, mark)| {
            let key = dm.key.clone();
            div().flex_none().mr(u(6.)).flex().items_center().debug_selector(move || format!("sb-pilot-{state}-{key}")).child(mark)
        }))
        // A working Pilot's line shimmers, so it is easy to see which lanes are working.
        // Reason's subline: 12 at its third ink (was text 2), as every thread row's second line.
        .child(if dm.working { ellipsis(nova_kit::controls::shimmer_text(dm.second_line(), row::SUB, t.text3, t.text1, true, window, cx)) } else { ellipsis(label(dm.second_line(), row::SUB, t.text3)) });
    // The two lines stack in one column centred in the row (at Large they grow apart, never into each
    // other); at Default the stack is 18 and 16 in 48, the same 7 and 25 the fixed tops gave.
    let first = div().flex().items_center().child(title_slot(name)).children(count);
    row.child(div().absolute().left(u(name_x)).right(u(right)).top_0().h(u(h)).flex().flex_col().justify_center().gap(u(row::LINE_GAP)).child(first).child(second))
}

/// A Pilot row's state mark before its second line: the same family as the thread rows. Working
/// keeps the small dot; waiting is a clock, a stop on an error an alert, and done a check. Idle draws nothing.
pub fn pilot_lead(dm: &Dm, t: &Theme) -> Option<(&'static str, gpui::AnyElement)> {
    match dm.live {
        // Good Company BRAND 2: the words say the state; only a Pilot that waits for you (or stopped on an error)
        // carries the signal dot. The face's own motion shows it working.
        MarkState::Waiting => Some(("needs", signal_dot(t.signal).into_any_element())),
        MarkState::Error => Some(("failed", signal_dot(t.signal).into_any_element())),
        _ => None,
    }
}

pub fn sidebar(model: &SidebarModel, route: &Route, collapsed: &[bool], chrome: Chrome, ev: &SidebarEvents, window: &mut Window, cx: &mut App) -> Div {
    // The kit's fine lines are at least one device pixel of this window (units::hair).
    nova_kit::units::set_scale(window.scale_factor());
    let t = cx.theme().clone();
    let nav_to = |r: Route| {
        let f = ev.navigate.clone();
        move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| f(r.clone(), w, cx)
    };
    let route = route.host();
    let dragged = dragging(cx);
    let pitch = ROW_H;
    let frame = div()
        .relative()
        .w(u(nova_kit::units::sidebar_open_w() + 1.))
        .h_full()
        .bg(nova_kit::platform::sidebar_ground(&t))
        .border_r(u(1.))
        .border_color(t.hairline)
        .overflow_hidden();
    // Everything above the footer scrolls (small windows); the footer stays pinned.
    let mut root = div().relative().w(u(nova_kit::units::sidebar_open_w()));
    // The workspace switcher heads the sidebar, laid out per platform (kit platform helper): on Windows on the
    // search row, on macOS in its own row under the traffic lights.
    let tr = nova_kit::platform::title_row_on(chrome == Chrome::Mac);
    // The head (switcher, search, the drag strip) stays put on the sidebar's own fill while the rows scroll under it
    // (the search glyph did not overlay cleanly); once they scroll, a soft fade, not a line, is its edge.
    let scroll_handle = window.use_keyed_state("sidebar-scroll-handle", cx, |_, _| gpui::ScrollHandle::new()).read(cx).clone();
    let scrolled = (-f32::from(scroll_handle.offset().y)).max(0.0);
    let head_h = head_height(chrome == Chrome::Mac);
    let top_strip = div()
        .absolute()
        .left_0()
        .top_0()
        .w(u(nova_kit::units::sidebar_open_w()))
        .h(u(head_h))
        .child(div().id("sidebar-head").debug_selector(|| "sb-head".into()).absolute().left_0().top_0().size_full().bg(nova_kit::platform::sidebar_ground(&t)).occlude())
        .children((scrolled > 0.0).then(|| {
            let edge = gpui::Hsla { a: t.sidebar.a * (scrolled / HEAD_FADE).min(1.0), ..t.sidebar };
            let clear = gpui::Hsla { a: 0.0, ..t.sidebar };
            div()
                .debug_selector(|| "sb-head-fade".into())
                .absolute()
                .left_0()
                .top(u(head_h))
                .w(u(nova_kit::units::sidebar_open_w()))
                .h(u(HEAD_FADE))
                .bg(gpui::linear_gradient(180., gpui::linear_color_stop(edge, 0.), gpui::linear_color_stop(clear, 1.)))
        }))
        // Top row: the window drag strip (macOS draws its traffic lights here), the sidebar button and history. Search is a
        // nav row, as in Reason's sidebar.
        .child(crate::chrome::title_strip(
            div()
                .id("sidebar-titlebar")
                .absolute()
                .left_0()
                .top_0()
                .w(u(nova_kit::units::sidebar_open_w()))
                .h(u(51.))
                .window_control_area(WindowControlArea::Drag),
            cx,
        ))
        // Search is a nav row (as in Reason's sidebar), so the head has no search icon; the frame draws the one
        // sidebar button (lane M2) and Back and Forward keep their places after it.
        .child(history_chevron("sb-back", "chevron-left", "Back", tr.search_x - HISTORY_W, ev.back.clone(), &t))
        .child(history_chevron("sb-forward", "chevron-right", "Forward", tr.search_x - HISTORY_W + HISTORY_BOX, ev.forward.clone(), &t))
        .child(
            div()
                .id("workspace")
                .debug_selector(|| "sb-workspace".into())
                .absolute()
                .left(u(tr.x))
                .top(u(tr.centre_y - 14.))
                .h(u(28.))
                .px(u(4.))
                .ml(u(-4.))
                .rounded(u(nova_kit::units::radius::BUTTON))
                .flex()
                .items_center()
                .cursor_pointer()
                .hover({
                    let hover = t.sidebar_hover;
                    move |d| d.bg(hover)
                })
                .occlude()
                .map(|d| KeyRing::new(&"workspace".into(), None, window, cx).on(d, nova_kit::units::radius::BUTTON, px(0.), &t))
                .on_click({
                    let f = ev.open_workspace.clone();
                    move |_, w, cx| f(w, cx)
                })
                // On Windows the switcher shares the head row: it ends 8 left of the sidebar button.
                .max_w(u(if chrome == Chrome::Mac { tr.max_w } else { tr.max_w - HISTORY_W - 4. }))
                .child(div().flex_none().child(nova_kit::marks::workspace(&model.logo, tr.tile)))
                .child(ellipsis(label(model.workspace.clone(), Role::NAME, t.text1).ml(u(12.))).flex_initial())
                .child(nova_kit::centered(8., 8.).flex_none().ml(u(8.)).child(icon("chevron-down", 12., t.text3))),
        );

    // Nav rows: 30 pitch from the helper's nav_y (91 on macOS), under the switcher. A page's row pins (right-click or a drag).
    // Where each row and section head lies in the list, so the list can end on a whole one above the footer.
    let mut rows: Vec<(f32, f32)> = Vec::new();
    for (i, item) in model.nav.iter().enumerate() {
        let selected = (*route == item.route && !matches!(item.route, Route::Search(_)))
            || (item.route == Route::Home && under_home(route));
        // Activity's meta is its unread count, an ink pill as a mention's (Slack); the others' a key or a plain count.
        let count = item.meta.as_ref().and_then(|m| m.parse::<u32>().ok());
        let meta = match (&item.route, count) {
            // Home holds Needs you (docs/sidebar-clean-plan.md slice 1): its row wears the one light while anything waits.
            // Its light sits in the rows' end column, under theirs (the row's meta ends 10 in from its right edge).
            (Route::Home, Some(n)) => badge(Some(n)).map(|n| div().mr(u(trail_right() - 10.)).child(count_pill(n, "sb-home-light".into(), &t)).into_any_element()),
            // A count on any other page (Mission Control's tickets) is not news: the row carries no figure and no light.
            _ => None,
        };
        // No key hints at rest, as Reason's sidebar: a row's key ("Cmd-N" by New) draws only
        // while the row is hovered or holds the keyboard, faded in on the kit's hover and ring tokens, laid over the
        // row's end where the meta sat so nothing in the row moves. Its tooltip keeps the key.
        let key = item.meta.clone().filter(|_| count.is_none());
        let key_id = ElementId::Name(format!("nav-key-{i}").into());
        let focus = key.as_ref().map(|_| {
            window.use_keyed_state(ElementId::Name(format!("nav-focus-{i}").into()), cx, |_, cx| cx.focus_handle().tab_stop(true).tab_index(0)).read(cx).clone()
        });
        let key_hover = key.as_ref().map(|_| hover_state(key_id.clone(), window, cx));
        let key_alpha = match (&focus, &key_hover) {
            (Some(f), Some(hs)) => {
                let posed = nova_kit::controls::focus::posed(&format!("nav-{i}"));
                let keyed = posed || (f.is_focused(window) && nova_kit::controls::focus::keyboard_ring(window));
                hover_mix(hs, window, cx).max(nova_kit::controls::focus::ring_alpha(&key_id, keyed, posed, window, cx))
            }
            _ => 0.0,
        };
        // Reason's nav labels are its rows' titles, 14 / 420, as its sidebar items are; the
        // label keeps its own width, Home's light at the line's end.
        // Home, Search and New take the row titles' darker primary colour, size and weight, not a muted one: Reason's
        // nav is its titles' ink, glyph and label alike.
        let ink = t.text1;
        let ink_word = if ink == t.text1 { "full" } else { "muted" };
        let row = ListRow::new(ElementId::Name(format!("nav-{i}").into()), item.label.clone())
            .role(row::TITLE)
            .text_color(ink)
            .meta_inline()
            .leading(div().flex_none().size(u(NAV_GLYPH)).debug_selector(move || format!("sb-glyph-nav-{i}")).child(icon(item.icon, NAV_GLYPH, ink)))
            .leading_x(NAV_ICON_X - (NAV_GLYPH - NAV_ICON) / 2.)
            .label_x(nova_kit::units::nav::label_x(NAV_ICON_X, NAV_ICON))
            .selected(selected)
            .selected_fill(lifted_fill(t.selected))
            .when_some(meta, |r, m| r.meta(m))
            .when_some(focus.as_ref(), |r, f| r.track_focus(f))
            .height(pitch)
            .radius(ROW_RADIUS)
            ;
        // BRAND 10: the kinds come from one New menu, which this row opens (Cmd+N still opens a new chat at once).
        let new_at = nova_kit::overlays::AnchorSlot::new();
        let row = match item.route {
            Route::NewThread => {
                let (at, nav) = (new_at.clone(), ev.navigate.clone());
                row.on_click(move |_, w, cx| {
                    let Some(rect) = at.rect(cx) else { return };
                    new_menu(rect, nav.clone(), w, cx)
                })
            }
            Route::Search(_) => {
                let f = ev.open_search.clone();
                row.on_click(move |_, w, cx| f(w, cx))
            }
            _ => row.on_click(nav_to(item.route.clone())),
        };
        rows.push((tr.nav_y + pitch * i as f32, pitch));
        let tip = key.as_ref().map(|k| format!("{}{}{k}", item.label, nova_kit::typeface::SEP));
        let hint = key.filter(|_| key_alpha > 0.0).map(|k| {
            div()
                .absolute()
                .right(u(10.))
                .top_0()
                .h_full()
                .flex()
                .items_center()
                .opacity(key_alpha)
                .child(trail(label(k, Role::META, t.text3).debug_selector(move || format!("sb-count-nav-{i}"))))
        });
        let slot = row_at(tr.nav_y + pitch * i as f32, pitch)
            .id(ElementId::Name(format!("nav-slot-{i}").into()))
            .debug_selector(move || format!("nav-slot-{i}"))
            .child(row)
            .children(hint)
            .when_some(key_hover, |d, hs| d.on_hover(fade_listener(hs)))
            .when_some(tip, |d, tip| d.tooltip(nova_kit::overlays::Tooltip::text(tip)))
            .child(div().debug_selector(move || format!("nav-ink-{i}:{ink_word}")))
            .when(item.route == Route::NewThread, |d| d.child(new_at.probe()));
        root = root.child(match item.route {
            Route::NewThread | Route::Search(_) => slot,
            ref r => interactive(slot, SidebarTarget::Page(r.clone()), item.label.clone(), ev),
        });
    }

    // Blocks on one rule (council, Nov 6: the gaps were a 34 and 35 mix): GROUP_GAP from the block above to a label's
    // 20-tall box, rows LABEL_TO_ROW under it; the one fade sits between the nav and the first block.
    let mut bottom = tr.nav_y + pitch * model.nav.len() as f32;
    let section_gap = GROUP_GAP + 10.0;
    let face_px = 18.0;
    // Pilots (like Reason's "Reasons" list): the bots right under the nav, each a two-line row; Direct
    // below the projects keeps the people and groups. A pinned bot draws in the Pinned block instead.
    let pilots: Vec<(usize, &Dm)> = model.direct.iter().enumerate().filter(|(_, d)| d.is_pilot() && !model.is_pinned(&Route::Dm(d.key.clone()))).collect();
    if !pilots.is_empty() {
        let label_c = bottom + section_gap;
        let (hs, k) = head_hover("pilots-head", window, cx);
        let (fold, toggle) = (pilots_fold(model), ev.toggle_section.clone());
        let shut = folded(collapsed, fold);
        let ring_id: ElementId = "pilots-head".into();
        let (ring, k) = head_ring(&ring_id, k, window, cx);
        rows.push((label_c - 10., 20.));
        root = root.child(
            div()
                .id(ring_id.clone())
                .debug_selector(|| "pilots-head".into())
                .on_hover(row_fade_listener(hs))
                .absolute()
                .left(u(ROW_X))
                .top(u(label_c - 10.))
                .w(u(row_w()))
                .h(u(20.))
                .cursor_pointer()
                .map(|d| ring.on(d, 0., px(0.), &t))
                .on_click(move |_, w, cx| toggle(fold, w, cx))
                .child(head_tools("pilots-tools", k))
                .child(head_name("Pilots".into(), "pilots-title".into(), &t))
                .child(pilots_add(ev, model.direct.iter().filter(|d| d.is_pilot()).map(|d| (d.key.clone(), d.name.clone())).collect(), &t).opacity(k))
                .children(if shut { head_light("sb-fold-light-pilots".into(), dms_light(pilots.iter().map(|(_, d)| *d)), k, &t) } else { None })
                .child(head_chevron("sb-pilots-chevron".into(), "sb-pilots-turn".into(), !shut, k, window, cx)),
        );
        let mut top = label_c + 10.0 + LABEL_TO_ROW;
        // The rows fold on the kit's size spring, cut to the share showing, as a section's do.
        let share = nova_kit::motion::present::fold_share("sb-fold-share-pilots", !shut, window, cx);
        let (top0, mut sec) = (top, div().absolute().left_0().top_0().w_full());
        for (i, dm) in pilots.into_iter().filter(|_| share > 0.0) {
            let r = Route::Dm(dm.key.clone());
            let h = bot_h(dm, model.small_pilots);
            let me = SidebarTarget::Dm(dm.key.clone());
            let group: SharedString = format!("sb-dm-{}", dm.key).into();
            let line = dragged.as_ref().and_then(|d| line_for(group.clone(), drop_line(d, &me, model), cx));
            let row = bot_row(dm, format!("dm-name-{i}"), 10.0, top, h, model.small_pilots, *route == r, model.show_marks, window, cx)
                .left(u(ROW_X + SECTION_INSET))
                .w(u(row_w() - SECTION_INSET))
                .group(group)
                .debug_selector(move || format!("sb-dm-{i}"))
                .on_click(nav_to(r))
                .children(line);
            sec = sec.child(interactive(row, me, dm.name.clone(), ev));
            rows.push((top, h));
            top += h;
        }
        bottom = top0 + (top - top0) * share;
        root = root.child(sec.h(u(bottom)).when(share < 1.0, |d| d.overflow_hidden()));
    }
    let pinned = model.pinned_rows();
    let row_drag = matches!(dragged, Some(SidebarTarget::Thread { .. } | SidebarTarget::Dm(_) | SidebarTarget::Page(_)));
    if pinned.is_empty() && row_drag {
        // Nothing pinned yet: while a row is dragged the gap under the nav takes it (nothing below moves).
        let line = dragged.as_ref().and_then(|d| line_for("sb-pinned".into(), drop_line(d, &SidebarTarget::PinnedHeader, model), cx));
        let c = t.text3;
        root = root.child(
            drop_zone("sb-pinned", SidebarTarget::PinnedHeader, ev)
                .absolute()
                .left(u(ROW_X))
                .top(u(bottom + 7.))
                .w(u(row_w()))
                .h(u(24.))
                .flex()
                .items_center()
                .child(label("Pin here", Role::LABEL, gpui::Hsla { a: 0.0, ..c }).ml(u(SECTION_TITLE_X)).group_drag_over::<SidebarDrag>("sb-pinned", move |s| s.text_color(c)))
                .children(line),
        );
    }
    if !pinned.is_empty() {
        let label_c = bottom + section_gap;
        let line = dragged.as_ref().and_then(|d| line_for("sb-pinned".into(), drop_line(d, &SidebarTarget::PinnedHeader, model), cx));
        rows.push((label_c - 10., 20.));
        root = root.child(
            drop_zone("sb-pinned", SidebarTarget::PinnedHeader, ev)
                .absolute()
                .left(u(ROW_X))
                .top(u(label_c - 10.))
                .w(u(row_w()))
                .h(u(20.))
                .flex()
                .items_center()
                .child(label("Pinned", SECTION_LABEL, head_ink(&t)).ml(u(SECTION_TITLE_X)).debug_selector(|| "pinned-title".into()))
                .children(line),
        );
        let mut row_y = label_c + 10.0 + LABEL_TO_ROW;
        for (pi, (r, row)) in pinned.iter().enumerate() {
            // A pinned row keeps its own row's height, face and type (pinning had made it smaller).
            let h = match row {
                PinnedRow::Channel(_, ch) => model.row_h(ch, pitch),
                PinnedRow::Dm(dm) if dm.is_pilot() => bot_h(dm, model.small_pilots),
                _ => pitch,
            };
            let selected = *route == *r;
            let me = SidebarTarget::Pinned(pi);
            let group: SharedString = format!("sb-pin-{pi}").into();
            let line = dragged.as_ref().and_then(|d| line_for(group.clone(), drop_line(d, &me, model), cx));
            let pin = trail(div().debug_selector(move || format!("pin-glyph-{pi}")).child(icon("pin", 12., t.text3)));
            let (el, menu, title) = match row {
                PinnedRow::Channel(si, ch) => {
                    let second = (h == row::h()).then(|| model.thread_line(ch)).flatten();
                    let (role, ink) = name_style(ch.is_unread(), selected, &t);
                    let role = channel_role(ch, second.is_some(), role);
                    let lead = channel_lead(ch, selected, second.is_some(), &t);
                    let el = match second {
                        Some(text) => {
                            let working = model.session_line(&ch.key).0 == Some(SessionStatus::Working);
                            thread_row(model, ch, text, selected, working, lead, nav_to(r.clone()), Some(pin.into_any_element()), window, cx)
                        }
                        None => {
                            let meta = div()
                                .flex()
                                .items_center()
                                .gap(u(8.))
                                .children(channel_meta(ch, &t))
                                .child(pin);
                            ListRow::new(ElementId::Name(format!("ch-{}", ch.key).into()), ch.name.clone())
                                .role(role)
                                .text_color(ink)
                                .leading(lead)
                                .leading_x(NAV_ICON_X)
                                .label_x(TEXT_X)
                                .selected(selected)
                                .selected_fill(lifted_fill(t.selected))
                                .height(pitch)
                                .radius(ROW_RADIUS)
                                .meta(meta)
                                .on_click(nav_to(r.clone()))
                                .into_any_element()
                        }
                    };
                    (el, SidebarTarget::Thread { section: *si, key: ch.key.clone() }, ch.name.clone())
                }
                PinnedRow::Dm(dm) if dm.is_pilot() => {
                    // The pin in the end column, on a two-line row's title line as a session row's (top right); the
                    // row's light a slot further in beside it.
                    let (pin_top, pin_h) = if h >= row::h() {
                        let role = row::title(badge(dm.unread).is_some());
                        (row::title_top(h, role), nova_kit::typeface::line_px(role))
                    } else {
                        (0.0, h)
                    };
                    let pin_sel = format!("sb-pin-line-{}", dm.key);
                    let el = bot_row(dm, format!("pin-name-{}", dm.key), trail_right() + PILL_H + 8., 0.0, h, model.small_pilots, selected, model.show_marks, window, cx)
                        .left_0()
                        .w(u(row_w() - SECTION_INSET))
                        .on_click(nav_to(r.clone()))
                        .child(div().absolute().right(u(trail_right())).top(u(pin_top)).h(u(pin_h)).flex().items_center().debug_selector(move || pin_sel).child(pin))
                        .into_any_element();
                    (el, SidebarTarget::Dm(dm.key.clone()), dm.name.clone())
                }
                PinnedRow::Dm(dm) => {
                    let el = dm_row(dm, ElementId::Name(format!("pin-dm-{}", dm.key).into()), 0.0, pitch, true, false, trail_right() + PILL_H + 8., format!("pin-name-{}", dm.key), face_px, (pitch - face_px) / 2.0, selected, model.show_marks, window, cx)
                        .left_0()
                        .on_click(nav_to(r.clone()))
                        .child(div().absolute().right(u(trail_right())).top_0().h(u(pitch)).flex().items_center().child(pin))
                        .into_any_element();
                    (el, SidebarTarget::Dm(dm.key.clone()), dm.name.clone())
                }
                PinnedRow::Page(n) => {
                    let el = ListRow::new(ElementId::Name(format!("pin-page-{pi}").into()), n.label.clone())
                        .role(SB_ROW)
                        .leading(icon(n.icon, NAV_ICON, if selected { t.text1 } else { t.text2 }))
                        .leading_x(NAV_ICON_X)
                        .label_x(nova_kit::units::nav::label_x(NAV_ICON_X, NAV_ICON))
                        .selected(selected)
                        .selected_fill(lifted_fill(t.selected))
                        .height(pitch)
                        .radius(ROW_RADIUS)
                        .meta(pin)
                        .on_click(nav_to(r.clone()))
                        .into_any_element();
                    (el, SidebarTarget::Page(r.clone()), n.label.clone())
                }
            };
            let slot = row_at_in(row_y, h, SECTION_INSET)
                .id(ElementId::Name(format!("sb-pin-{pi}").into()))
                .group(group)
                .debug_selector(move || format!("pinned-{pi}"))
                .child(el)
                .children(line);
            root = root.child(interactive_as(slot, menu, me, title, ev));
            rows.push((row_y, h));
            row_y += h;
        }
        bottom = row_y;
    }
    for block in model.blocks() {
        if !model.shows(block) {
            continue;
        }
        let Some(si) = block else {
            // Direct: label centre 44 below the block above, rows 44 tall from 12 below it.
            let label_c = bottom + section_gap;
            let me = SidebarTarget::Direct;
            let line = dragged.as_ref().and_then(|d| line_for("sb-direct".into(), drop_line(d, &me, model), cx));
            let (hs, k) = head_hover("sb-direct-head", window, cx);
            let (fold, toggle) = (people_fold(model), ev.toggle_section.clone());
            let shut = folded(collapsed, fold);
            let ring_id: ElementId = "sb-direct".into();
            let (ring, k) = head_ring(&ring_id, k, window, cx);
            let header = div()
                .id(ring_id.clone())
                .debug_selector(|| "sb-direct".into())
                .group("sb-direct")
                .on_hover(row_fade_listener(hs))
                .absolute()
                .left(u(ROW_X))
                .top(u(label_c - 10.))
                .w(u(row_w()))
                .h(u(20.))
                .cursor_pointer()
                .map(|d| ring.on(d, 0., px(0.), &t))
                .on_click(move |_, w, cx| toggle(fold, w, cx))
                .child(head_tools("direct-tools", k))
                .child(head_name("People".into(), "direct-title".into(), &t))
                .child(direct_add(ev, &t).opacity(k))
                .children(if shut {
                    let people = model.direct.iter().filter(|d| !d.is_pilot() && !model.is_pinned(&Route::Dm(d.key.clone())));
                    head_light("sb-fold-light-people".into(), dms_light(people), k, &t)
                } else {
                    None
                })
                .child(head_chevron("sb-people-chevron".into(), "sb-people-turn".into(), !shut, k, window, cx))
                .children(line);
            root = root.child(interactive(header, me, "Direct".into(), ev));
            rows.push((label_c - 10., 20.));
            let mut top = label_c + 10.0 + LABEL_TO_ROW;
            let share = nova_kit::motion::present::fold_share("sb-fold-share-people", !shut, window, cx);
            let (top0, mut sec) = (top, div().absolute().left_0().top_0().w_full());
            for (i, dm) in model.direct.iter().enumerate() {
                let r = Route::Dm(dm.key.clone());
                // Bots draw in the Pilots block; Direct is the people and groups, two lines each as a Pilot's.
                if share <= 0.0 || model.is_pinned(&r) || dm.is_pilot() {
                    continue;
                }
                let two = dm.two_line(model.small_pilots);
                let h = bot_h(dm, model.small_pilots);
                let me = SidebarTarget::Dm(dm.key.clone());
                let group: SharedString = format!("sb-dm-{}", dm.key).into();
                let line = dragged.as_ref().and_then(|d| line_for(group.clone(), drop_line(d, &me, model), cx));
                let row = dm_row(dm, ElementId::Name(format!("dm-{}", dm.key).into()), top, h, !two, false, 10.0, format!("dm-name-{i}"), face_px, (h - face_px) / 2.0, *route == r, model.show_marks, window, cx)
                    .left(u(ROW_X + SECTION_INSET))
                    .w(u(row_w() - SECTION_INSET))
                    .group(group)
                    .debug_selector(move || format!("sb-dm-{i}"))
                    .on_click(nav_to(r))
                    .children(line);
                sec = sec.child(interactive(row, me, dm.name.clone(), ev));
                rows.push((top, h));
                top += h;
            }
            bottom = top0 + (top - top0) * share;
            root = root.child(sec.h(u(bottom)).when(share < 1.0, |d| d.overflow_hidden()));
            continue;
        };
        let section = &model.sections[si];
        let label_c = bottom + section_gap;
        let toggle = ev.toggle_section.clone();
        let is_collapsed = collapsed.get(si).copied().unwrap_or(false);
        let me = SidebarTarget::Section(si);
        let group: SharedString = format!("sb-section-{si}").into();
        let line = dragged.as_ref().and_then(|d| line_for(group.clone(), drop_line(d, &me, model), cx));
        // No bar under Pin, the header speaks for itself:
        // no line under the nav; every block's header stands on its own (was one soft fade).
        let ring_id = ElementId::Name(format!("section-{si}").into());
        // The head drags whole, as a row does (review: "drag by the whole row, as Slack and Linear do"); its hover
        // brings its tools in. The chevron turns over ease::TURN as the section folds (motion pass).
        let ghs = hover_state(ElementId::Name(format!("sb-section-grip-hover-{si}").into()), window, cx);
        let gk = hover_mix(&ghs, window, cx);
        // Reason's group actions stay in while their menu is open, so the fold arrow stays
        // beside the archive box: the archive popover keeps the Threads head's tools and chevron in.
        let gk = if section.title.as_ref() == THREADS && nova_kit::overlays::shows(SETTLED_MENU, cx) { 1.0 } else { gk };
        let (ring, gk) = head_ring(&ring_id, gk, window, cx);
        let header = div()
                .id(ring_id.clone())
                .debug_selector(move || format!("section-{si}"))
                .group(group)
                .on_hover(row_fade_listener(ghs))
                .absolute()
                .left(u(ROW_X))
                .top(u(label_c - 10.))
                .w(u(row_w()))
                .h(u(20.))
                .cursor_pointer()
                .map(|d| ring.on(d, 0., px(0.), &t))
                .on_click(move |_, w, cx| toggle(si, w, cx))
                // BRAND 10: a section is its name and its count, on the Pilots label's line; the chevron folds it.
                // Reason's section head is its name at rest: the add and the fold chevron come in
                // with the head's hover; a folded section rests on its name, its light and its chevron.
                .child(div().debug_selector(move || format!("sb-section-tools-{si}:{}", if gk > 0.5 { "shown" } else { "rest" })))
                .children(section_add(&section.title, ev, &t).map(|a| a.opacity(gk)))
                .children(section_archive(&section.title, model, ev, &t, gk, cx))
                .children(if is_collapsed {
                    let rows = section.channels.iter().filter(|c| !c.settled() && !model.is_pinned(&Route::Channel(c.key.clone())));
                    head_light(format!("sb-fold-light-section-{si}"), channels_light(rows), gk, &t)
                } else {
                    None
                })
                // Section heads match Reason's: the name alone, no count.
                .child(head_name(section.title.clone(), format!("section-title-{si}"), &t))
                .child(head_chevron(format!("sb-section-chevron-{si}"), format!("sb-section-turn-{si}"), !is_collapsed, gk, window, cx))
                .children(line);
        root = root.child(interactive(header, me, section.title.clone(), ev));
        rows.push((label_c - 10., 20.));
        let mut row_y = label_c + 10.0 + LABEL_TO_ROW;
        // The rows fold on the kit's size spring, cut to the share showing.
        let share = nova_kit::motion::present::fold_share(format!("sb-fold-share-{si}"), !is_collapsed, window, cx);
        let (row0, mut sec) = (row_y, div().absolute().left_0().top_0().w_full());
        if share > 0.0 {
            let lit = model.lit(route);
            let (shown, fold) = shown_channels(model, si, route, unfolded(&section.title, cx));
            for ch in shown {
                let r = ch.route();
                let selected = lit.as_ref() == Some(&ch.key);
                let me = SidebarTarget::Thread { section: si, key: ch.key.clone() };
                let group: SharedString = format!("sb-ch-{}", ch.key).into();
                let line = dragged.as_ref().and_then(|d| line_for(group.clone(), drop_line(d, &me, model), cx));
                let h = model.row_h(ch, pitch);
                let second = (h == row::h()).then(|| model.thread_line(ch)).flatten();
                let working = second.is_some() && model.session_line(&ch.key).0 == Some(SessionStatus::Working);
                let lead = channel_lead(ch, selected, second.is_some(), &t);
                // Slack's unread rail: an unread name in strong weight and full ink, a read one muted.
                let (role, ink) = name_style(ch.is_unread(), selected, &t);
                let role = channel_role(ch, second.is_some(), role);
                let row = match second {
                    // A coding thread (BRAND 10): two lines, 48 high, in the Threads list like any other row.
                    Some(text) => thread_row(model, ch, text, selected, working, lead, nav_to(r), None, window, cx),
                    None => {
                        // A channel says the project it works in, quietly, before its dot or count.
                        // A tag is whole or absent (Nov 23: "Mobile..." was noise): like T3 Code's trailing meta it keeps its
                        // width and the name ellipsizes first; a project too long for the cap leaves the row and shows on hover.
                        let light = channel_meta(ch, &t).is_some();
                        let project = ch.project.clone().filter(|_| ch.kind == Kind::Channel).filter(|p| tag_shows(&ch.name, role, p, light, window)).map(|p| {
                            let k = ch.key.clone();
                            // The project was hard to read as bare third text. It is a tag now: second text on
                            // a quiet fill, so it reads as a label and not as part of the name.
                            div().flex_none().h(u(18.)).px(u(TAG_PAD_X)).rounded_full().bg(if selected { t.hover_raised } else { t.hover }).flex().items_center().debug_selector(move || format!("sb-project-{k}")).child(label(p, Role::CAPTION, t.text2).whitespace_nowrap())
                        });
                        let meta = channel_meta(ch, &t);
                        let mut row = ListRow::new(ElementId::Name(format!("ch-{}", ch.key).into()), ch.name.clone())
                            .leading(lead)
                            .leading_x(NAV_ICON_X)
                            .label_x(TEXT_X)
                            .selected(selected)
                            .selected_fill(lifted_fill(t.selected))
                            .height(pitch)
                            .radius(ROW_RADIUS)
                            .role(role)
                            .text_color(ink)
                            .on_click(nav_to(r));
                        if project.is_some() || meta.is_some() {
                            let tagged = project.is_some();
                            row = row.meta(div().when(tagged, |d| d.ml(u(8.)).min_w(gpui::px(0.))).flex().items_center().gap(u(6.)).children(project).children(meta));
                            if tagged {
                                row = row.meta_inline();
                            }
                        }
                        row.into_any_element()
                    }
                };
                let sel = format!("sb-row-{}", ch.key);
                let weight = format!("sb-{}-{}", if ch.is_unread() { "unread" } else { "read" }, ch.key);
                // The row drags whole and shows no grip (review: "drag by the whole row, as Slack and Linear do"); its
                // hover brings in its ... or its settle check.
                let ghs = hover_state(ElementId::Name(format!("sb-grip-hover-{}", ch.key).into()), window, cx);
                let gk = if menu_open_on(&ch.key, cx) { 1.0 } else { hover_mix(&ghs, window, cx) };
                // A project too long for its tag is left off the row: no hover tooltip either, as one drawn under the
                // pointer covers the next row's name (a tooltip must not cover the list it labels).
                // Every session row ends its hover with its "..." (Reason's), a thread's settle check just before it.
                let more = Some(channel_more(&me, ch, h, selected, gk, ev, &t));
                // Built only while the row is hovered: at rest the check takes no room over the title.
                let check = (settles(ch) && gk > 0.0).then(|| settle_check(ch, h, selected, gk, ev, &t));
                let slot = row_at_in(row_y, h, SECTION_INSET)
                    .id(ElementId::Name(sel.clone().into()))
                    .debug_selector(move || sel)
                    .group(group)
                    .on_hover(row_fade_listener(ghs))
                    .child(row)
                    .child(div().absolute().left_0().top_0().size_full().debug_selector(move || weight))
                    .children(more)
                    .children(check)
                    .children(line);
                sec = sec.child(interactive(slot, me, ch.name.clone(), ev));
                rows.push((row_y, h));
                row_y += h;
            }
            if let Some(fold) = fold {
                sec = sec.child(fold_row(si, section.title.clone(), fold, row_y, pitch, window, cx));
                rows.push((row_y, pitch));
                row_y += pitch;
            }
        }
        bottom = row0 + (row_y - row0) * share;
        root = root.child(sec.h(u(bottom)).when(share < 1.0, |d| d.overflow_hidden()));
    }
    // The end of the sidebar: a section or Direct dropped here goes last.
    let end_line = dragged.as_ref().and_then(|d| line_for("sb-end".into(), drop_line(d, &SidebarTarget::End, model), cx));
    root = root.child(drop_zone("sb-end", SidebarTarget::End, ev).absolute().left(u(ROW_X)).top(u(bottom + 4.)).w(u(row_w())).h(u(24.)).children(end_line));
    let content_h = bottom + LIST_END;

    // Footer: avatar 28 at (16, 821), name 14/500 at 55, settings gear at 227.5 (active on Settings).
    // The person opens Settings > Account; the footer never scrolls.
    let (initials, name, fill) = model.user.clone();
    let settings = matches!(route, Route::Settings | Route::SettingsPage(_));
    let work_rows = working_rows(model);
    let asks = requests(cx).len();
    let busy = !work_rows.is_empty() || asks > 0;
    let foot_h = foot_h(busy);
    let profile_width = profile_w(nova_kit::platform::search_x());
    // Always there, a bare ring before any provider signs in, so Usage is one click away.
    let fit = foot_fit(profile_width, &model.usage, nova_kit::typeface::text_width(&name, SB_ROW, window), &|s| figures_w(s, window));
    // No jitter bottom left: a row the footer's edge
    // crossed showed its top through a fade there, a face's rim and the tops of its words. The list ends on the top of
    // that row instead: it shows whole once it clears the footer, and under the list there is only the sidebar's ground.
    // The page's height, not the window's: a shot draws a scene taller than its window on a canvas the root sizes (the
    // root's size this frame, CSS px; the window's while no root has told it).
    let page_h = match nova_kit::overlays::root_size() {
        (_, h) if h > 0.0 => h * nova_kit::zoom(),
        _ => f32::from(window.viewport_size().height),
    };
    let foot_line = page_h - foot_h + scrolled;
    let list_end = rows.iter().filter(|(top, h)| *top < foot_line && top + h > foot_line).map(|(top, _)| *top).fold(content_h, f32::min);
    ROWS.with(|r| *r.borrow_mut() = Some((scroll_handle.clone(), head_h, foot_h)));
    let scroll = div()
        .id("sidebar-scroll")
        .debug_selector(|| "sidebar-scroll".into())
        .absolute()
        .left_0()
        // The scroller starts under the pinned head and its rows are drawn a head higher, so they sit where they did
        // and every row's clip ends at the head: a working Pilot's moving face, drawn on the motion stage after the
        // page, is cut by that clip too instead of landing over the workspace switcher.
        .top(u(head_h))
        .w(u(nova_kit::units::sidebar_open_w()))
        .bottom(u(foot_h))
        .overflow_y_scroll()
        .track_scroll(&scroll_handle)
        // The last thing the list paints: a test reads what lies between the scroller and this mark as its content,
        // cut to its view, even a row scrolled wholly out of it (text_size_safe).
        // GPUI measures the scroll from the body's raised top, so its height leaves the head out or the list would stop a
        // head's height above the foot.
        .child(
            div().relative().w_full().h(u(content_h - head_h)).child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .w_full()
                    .h(u((list_end - head_h).max(0.)))
                    .overflow_hidden()
                    .child(root.mt(u(-head_h)).h(u(content_h - head_h)).child(div().absolute().debug_selector(|| "sidebar-scroll-end".into()))),
            ),
        );
    let face_nav = ev.navigate.clone();
    let face_anchor = nova_kit::overlays::AnchorSlot::new();
    let face_probe = face_anchor.clone();
    let account_nav = ev.navigate.clone();
    let anchor = nova_kit::overlays::AnchorSlot::new();
    let probe = anchor.clone();
    let account = std::rc::Rc::new(move |w: &mut Window, cx: &mut App| {
        let open = *PROFILE.lock().unwrap_or_else(|e| e.into_inner());
        match (open, probe.rect(cx)) {
            (Some(open), Some(at)) => open(at, w, cx),
            _ => account_nav(Route::SettingsPage("account".into()), w, cx),
        }
    });
    let pill_anchor = nova_kit::overlays::AnchorSlot::new();
    let pill_probe = pill_anchor.clone();
    let usage_nav = ev.navigate.clone();
    let hover = t.sidebar_hover;
    let ring = div()
        .id("sb-usage")
        .debug_selector(|| "sb-usage-btn".into())
        .absolute()
        .left(u(fit.pill_x))
        .top(u(USAGE_BTN_Y))
        .w(u(fit.pill_w))
        .h(u(USAGE_PILL_H))
        .pl(u(PILL_PAD))
        .gap(u(PILL_GAP))
        .rounded_full()
        .border(nova_kit::units::hair(PILL_LINE))
        .border_color(t.hairline)
        .flex()
        .items_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .tooltip(nova_kit::overlays::Tooltip::text("Usage"))
        // The Usage popover opens over the pill itself.
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            let open = *PROFILE.lock().unwrap_or_else(|e| e.into_inner());
            match (open, pill_probe.rect(cx)) {
                (Some(open), Some(at)) => open(at, w, cx),
                _ => usage_nav(Route::SettingsPage("account".into()), w, cx),
            }
        })
        .child(pill_anchor.probe())
        .children(pill_parts(&model.usage, &fit, &t));
    let slot = window.use_keyed_state("profile-name-edit", cx, |_, _| None::<NameEdit>);
    let field = slot.read(cx).as_ref().map(|e| e.area.clone());
    let editing = field.is_some();
    let name_el = match field {
        Some(area) => Some(div()
            .id("profile-name-field")
            .debug_selector(|| "profile-name-field".into())
            .on_mouse_down_out({
                let (area, slot) = (area.clone(), slot.clone());
                move |_, _, cx| finish_name(&area, &slot, true, cx)
            })
            .absolute()
            .left(u(PROFILE_NAME_X))
            .top(u(FOOT_INSET))
            .w(u(150.))
            .h(u(28.))
            .px(u(6.))
            .rounded(u(nova_kit::units::radius::INPUT))
            .border(nova_kit::units::hair(1.))
            .border_color(t.border_strong)
            .bg(t.bg)
            .flex()
            .items_center()
            .child(area)
            .into_any_element()),
        // The name shows whole or not at all (the avatar's tooltip names the person), never cut short.
        None if !fit.name => None,
        None => {
            let seed = name.clone();
            Some(div()
                .id("profile-name")
                .debug_selector(|| "profile-name".into())
                .absolute()
                .left(u(PROFILE_NAME_X))
                .top(u(FOOT_INSET))
                .h(u(28.))
                .flex()
                .items_center()
                .cursor_text()
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    edit_name(slot.clone(), seed.clone(), w, cx)
                })
                // Whole or hidden ([`foot_fit`]), never cut; its holder names the name shown.
                .child({
                    let said = format!("profile-name:{name}");
                    div().debug_selector(move || said).child(label(name.clone(), SB_ROW, t.text1).whitespace_nowrap().debug_selector(|| "profile-name-text".into()))
                })
                .into_any_element())
        }
    };
    frame.child(scroll).child(top_strip).child(
        div()
            .absolute()
            .left_0()
            .bottom_0()
            .w(u(nova_kit::units::sidebar_open_w()))
            .h(u(foot_h))
            .when(!editing && busy, |d| d.children(working_button(&work_rows, asks, ev, window, cx)))
            .child(
                div()
                    .id("profile")
                    .debug_selector(|| "profile".into())
                    .absolute()
                    .left(u(ROW_X))
                    .bottom(u(FOOT_FLOOR))
                    .h(u(PROFILE_H))
                    .w(u(profile_width))
                    .rounded(u(nova_kit::units::radius::SIDEBAR_ROW))
                    .cursor_pointer()
                    .map(|d| KeyRing::new(&"profile".into(), None, window, cx).on(d, ROW_RADIUS, px(0.), &t))
                    .on_click(move |_, w, cx| account(w, cx))
                    .child(anchor.probe())
                    // Your face is its own target, your picture a click away; the rest of the row opens the profile
                    // popover. The avatar always draws; while the name is hidden its tooltip is the person's whole name.
                    .child(
                        div()
                            .id("profile-face")
                            .absolute()
                            .left(u(PROFILE_DISC_X))
                            .top(u(FOOT_INSET))
                            .debug_selector(|| "profile-mark".into())
                            .cursor_pointer()
                            .tooltip(nova_kit::overlays::Tooltip::text(if fit.name { SharedString::from("Change picture") } else { name }))
                            .on_click(move |_, w, cx| {
                                cx.stop_propagation();
                                let open = *AVATAR.lock().unwrap_or_else(|e| e.into_inner());
                                match (open, face_probe.rect(cx)) {
                                    (Some(open), Some(at)) => open(at, w, cx),
                                    _ => face_nav(Route::SettingsPage("account".into()), w, cx),
                                }
                            })
                            .child(face_anchor.probe())
                            .child(nova_kit::marks::person_disc(initials, fill, PROFILE_DISC, "profile-disc")),
                    )
                    .children(name_el)
                    .when(!editing, |d| {
                        d.child(ring)
                    }),
            )
            .child(
                div()
                    .id("settings")
                    .debug_selector(|| "settings".into())
                    .absolute()
                    .left(u(nova_kit::platform::search_x()))
                    .bottom(u(FOOT_FLOOR + FOOT_INSET))
                    .size(u(28.))
                    .rounded(u(nova_kit::units::radius::BUTTON))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .map(|d| KeyRing::new(&"settings".into(), None, window, cx).on(d, nova_kit::units::radius::BUTTON, px(0.), &t))
                    .when(settings, |d| d.bg(t.hover))
                    .on_click(nav_to(Route::Settings))
                    .child(div().flex_none().size(u(NAV_GLYPH)).debug_selector(|| "sb-glyph-settings".into()).child(icon("gear", NAV_GLYPH, t.text2))),
            ),
    )
}

#[cfg(test)]
mod tests {
    // The nav's divider fade and its test went with the line; the settings nav test
    // checks no line is drawn.

    /// Contract change (one small ring per signed-in provider; a ring at 90% or more turns to the warning
    /// tone; was A4's one ring split into a segment per plan, green, amber and red): each provider's ring fills by its
    /// used share, clamped, in quiet ink below 90% and the warning tone at 90% or more; no window fills none.
    #[test]
    fn each_providers_ring_fills_by_its_used_share_and_warns_at_90() {
        use super::{ring_fill, ring_tone};
        use nova_kit::Theme;
        let (l, d) = (Theme::light(), Theme::dark());
        assert_eq!(ring_fill(None), 0.0, "no limit data: the bare track");
        assert_eq!(ring_fill(Some(1.4)), 1.0, "over 100 clamps to the arc");
        assert_eq!(ring_fill(Some(0.4)), 0.4);
        let tone = |u: Option<f32>| ring_tone(u, &l);
        assert_eq!(tone(Some(0.0)), (l.text3, "ink"));
        assert_eq!(tone(Some(0.899)), (l.text3, "ink"), "under 90 stays quiet");
        assert_eq!(tone(Some(0.9)), (l.warn, "warn"), "90 warns");
        assert_eq!(tone(Some(1.4)), (l.warn, "warn"));
        assert_eq!(ring_tone(None, &d), (d.text3, "ink"), "no data tones as empty, never an alarm");
    }

    /// A fill grows from 12 o'clock. Each provider's ring is whole now, so its fill runs clockwise
    /// from the top by its used share.
    #[test]
    fn every_ring_fill_grows_from_the_top() {
        use super::ring_arc;
        use std::f32::consts::{PI, TAU};
        assert_eq!(ring_arc(0.5), (0.0, PI), "half used: clockwise from 12 to 6");
        assert_eq!(ring_arc(0.0), (0.0, 0.0), "nothing used, nothing drawn");
        assert_eq!(ring_arc(1.0), (0.0, TAU), "all used: the whole ring from 12");
        assert_eq!(ring_arc(2.0), (0.0, TAU), "clamped");
    }

    fn mark(logo: &str, used: Option<f32>) -> super::UsageMark {
        super::UsageMark { logo: logo.into(), name: logo.into(), used }
    }

    /// Seven px a character: the pill's words measured as a fixed-width text system draws them.
    fn words(s: &str) -> f32 {
        7.0 * s.chars().count() as f32
    }

    /// Ordered nearest-to-limit first: the rings go by used share, highest first, a provider with no
    /// window last, ties in the Providers page's order.
    #[test]
    fn the_pill_orders_its_rings_nearest_the_limit_first() {
        let u = [mark("claude", Some(0.4)), mark("cursor", None), mark("codex", Some(0.95)), mark("gemini", Some(0.4))];
        assert_eq!(super::pill_order(&u), [2, 0, 3, 1]);
        assert!(super::pill_order(&[]).is_empty());
    }

    /// No numbers by default, only that provider's percent beside its ring: a number shows only at 90%
    /// used or more, as the share used.
    #[test]
    fn a_ring_shows_its_percent_only_at_90_or_more() {
        use super::pill_percent;
        assert_eq!(pill_percent(Some(0.0)), None);
        assert_eq!(pill_percent(Some(0.899)), None, "under 90: no number");
        assert_eq!(pill_percent(Some(0.9)).as_deref(), Some("90%"));
        assert_eq!(pill_percent(Some(0.954)).as_deref(), Some("95%"));
        assert_eq!(pill_percent(Some(1.3)).as_deref(), Some("100%"), "clamped");
        assert_eq!(pill_percent(None), None, "no window: no number");
    }

    /// Up to 3 rings, then +N: a fourth provider is counted, not drawn; three or fewer are all drawn.
    #[test]
    fn past_three_rings_the_pill_counts_the_rest() {
        use super::{foot_fit, profile_w};
        let pw = profile_w(nova_kit::platform::SEARCH_X);
        let four = [mark("claude", Some(0.2)), mark("codex", Some(0.5)), mark("cursor", None), mark("gemini", Some(0.3))];
        let fit = foot_fit(pw, &four, 0.0, &words);
        assert_eq!((fit.rings.as_slice(), fit.more), ([1, 3, 0].as_slice(), 1), "the three nearest their limit, then +1");
        let fit = foot_fit(pw, &four[..3], 0.0, &words);
        assert_eq!((fit.rings.len(), fit.more), (3, 0));
        let fit = foot_fit(pw, &four[..1], 0.0, &words);
        assert_eq!((fit.rings.as_slice(), fit.more), ([0].as_slice(), 0), "one provider, one ring");
        let fit = foot_fit(pw, &[], 0.0, &words);
        assert_eq!((fit.rings.len(), fit.more), (0, 0), "none signed in: the bare ring");
        assert!(fit.pill_w > 0.0);
    }

    /// The avatar never drops; the name shows whole or hides: at 200, 220 and 280 (200 clamps to the
    /// sidebar's least, 220, in the app, so the fit is checked bare here), with a short and a long name and one, two or
    /// four providers, the pill ends inside the row and starts after the avatar, giving up rings to "+N" before it would
    /// reach it; the name draws only where it fits whole before the pill.
    #[test]
    fn at_every_width_the_avatar_stays_and_the_name_is_whole_or_hidden() {
        use super::{foot_fit, profile_w, NAME_TO_PILL, PILL_END, PILL_FROM_DISC, PROFILE_DISC, PROFILE_DISC_X, PROFILE_NAME_X};
        let sets = [
            vec![mark("claude", Some(0.3))],
            vec![mark("claude", Some(0.3)), mark("codex", Some(0.96))],
            vec![mark("claude", Some(0.3)), mark("codex", Some(0.96)), mark("cursor", None), mark("antigravity", Some(1.0))],
        ];
        for w in [200.0, 220.0, 280.0] {
            let pw = profile_w(w - (nova_kit::units::SIDEBAR_W - nova_kit::platform::SEARCH_X));
            for name_w in [28.0, 180.0] {
                for usage in &sets {
                    let fit = foot_fit(pw, usage, name_w, &words);
                    assert!(fit.pill_x >= PROFILE_DISC_X + PROFILE_DISC + PILL_FROM_DISC - 0.01, "{w}: the pill clears the avatar: {fit:?}");
                    assert!((fit.pill_x + fit.pill_w - (pw - PILL_END)).abs() < 0.01, "{w}: the pill ends at the row's end: {fit:?}");
                    assert_eq!(fit.rings.len() + fit.more, usage.len(), "{w}: every provider drawn or counted");
                    assert!(!fit.rings.is_empty(), "{w}: at least one ring");
                    assert_eq!(fit.name, PROFILE_NAME_X + name_w + NAME_TO_PILL <= fit.pill_x, "{w}: the name is whole or hidden: {fit:?}");
                }
            }
        }
        let narrow = profile_w(200.0 - (nova_kit::units::SIDEBAR_W - nova_kit::platform::SEARCH_X));
        let fit = foot_fit(narrow, &sets[2], 0.0, &words);
        assert!(fit.rings.len() < 3 && fit.more > 1, "at 200 four providers give up rings for +N rather than reach the avatar: {fit:?}");
        let wide = profile_w(nova_kit::platform::SEARCH_X);
        assert!(foot_fit(wide, &sets[0], 28.0, &words).name, "control: a short name shows beside one ring at 280");
        assert!(!foot_fit(wide, &sets[0], 180.0, &words).name, "a long one hides, never cut");
    }

    /// 1236 (review MEDIUM 3): a count past 99 reads "99+".
    #[test]
    fn a_count_past_99_reads_99_plus() {
        assert_eq!([1, 99, 100, 4096].map(super::count_text), ["1", "99", "99+", "99+"]);
    }

    fn model(sessions: Vec<super::Session>, channels: Vec<super::Channel>) -> super::SidebarModel {
        super::SidebarModel {
            workspace: "W".into(),
            logo: nova_kit::marks::Logo { content: nova_kit::marks::LogoContent::Image, swatch: 0 },
            nav: vec![],
            sections: vec![super::Section { title: "P".into(), channels }],
            direct: vec![],
            user: ("A".into(), "A".into(), 0),
            small_pilots: false,
            show_marks: true,
            rows_per_section: super::FOLD_AT,
            pinned: vec![],
            direct_at: None,
            recent: vec![],
            usage: vec![],
            sessions,
            settled: vec![],
            works_in: vec![],
        }
    }

    fn pilot(key: &str, live: nova_kit::MarkState) -> super::Dm {
        super::Dm { key: key.into(), who: super::DmWho::Pilot(nova_kit::icons::Mark::Pilot(0)), name: key.into(), status: "".into(), working: false, live, unread: None, presence: None, latest: None }
    }

    fn coding(key: &str, needs: bool) -> super::Channel {
        super::Channel { key: key.into(), name: key.into(), needs, kind: super::Kind::Code, ..Default::default() }
    }

    /// One ask counts once, wherever it shows: a Pilot waiting in a thread lights the thread's row and its own, and the
    /// foot of the sidebar says "1 needs you", not 2. Two Pilots, each waiting in its own thread, are two asks. A Pilot
    /// waiting with no thread in the list (a held ask) still counts, and so does a thread no Pilot works in.
    #[test]
    fn one_waiting_ask_reads_one_needs_you_wherever_it_shows() {
        let words = |threads: &[(&str, bool)], pilots: &[(&str, Option<&str>)]| {
            let mut m = model(vec![], threads.iter().map(|(k, n)| coding(k, *n)).collect());
            m.direct = pilots.iter().map(|(p, _)| pilot(p, nova_kit::MarkState::Waiting)).collect();
            m.works_in = pilots.iter().filter_map(|(p, t)| t.map(|t| (gpui::SharedString::from(*p), gpui::SharedString::from(t)))).collect();
            super::working_words(&super::working_rows(&m), 0)
        };
        assert_eq!(words(&[("t1", true)], &[("bo", Some("t1"))]), "1 needs you", "a Pilot and the thread it waits in");
        assert_eq!(words(&[("t1", true), ("t2", true)], &[("bo", Some("t1")), ("ada", Some("t2"))]), "2 needs you", "two Pilots, two asks");
        assert_eq!(words(&[], &[("bo", None)]), "1 needs you", "a held ask with no thread");
        assert_eq!(words(&[("t1", true)], &[]), "1 needs you", "a thread with no Pilot");
        assert_eq!(words(&[("t1", false)], &[("bo", Some("t1"))]), "1 needs you", "its thread is not listed as waiting: the Pilot's row still counts");
    }

    /// People sits above Threads unless the person placed it, with or without Channels; with no
    /// Threads it is last. Drawing, the keyboard's row order and the saved layout all read these blocks.
    /// The Threads head's archive box drew an empty box (review of final-archive: the popover hung "with no visible
    /// anchor"): the kit's `icon` draws only an embedded file and "archive" is an overlay glyph with none. Every icon the
    /// sidebar names by a literal resolves to an embedded file. Controls: "inbox" resolves, a planted "no-such-icon" does
    /// not.
    #[test]
    fn every_sidebar_icon_names_an_embedded_file() {
        let src = include_str!("sidebar.rs");
        let call = concat!("icon", "(", '"');
        let names: Vec<&str> = src
            .match_indices(call)
            .map(|(i, m)| {
                let rest = &src[i + m.len()..];
                &rest[..rest.find('"').unwrap_or(0)]
            })
            .collect();
        assert!(names.len() >= 10, "the sidebar's icons are found: {names:?}");
        let missing: Vec<&&str> = names.iter().filter(|n| nova_kit::icons::path(n).is_none()).collect();
        assert!(missing.is_empty(), "named with no embedded file, so drawn as an empty box: {missing:?}");
        assert!(nova_kit::icons::path("inbox").is_some() && nova_kit::icons::path("no-such-icon").is_none(), "controls");
    }

    /// Contract change (Threads above People, People at the bottom; People had sat above Threads): unplaced, People is
    /// the last block, under Threads, whatever sections there are; placed by the person's drag, it stays where it was
    /// put.
    #[test]
    fn people_sit_last_unless_placed() {
        use super::{Section, CHANNELS, THREADS};
        let sec = |t: &str| Section { title: t.into(), channels: vec![] };
        let mut m = model(vec![], vec![]);
        m.sections = vec![sec(CHANNELS), sec(THREADS)];
        assert_eq!(m.blocks(), [Some(0), Some(1), None], "Channels, Threads, People");
        m.sections = vec![sec(THREADS)];
        assert_eq!(m.blocks(), [Some(0), None], "no channels: Threads, People");
        m.sections = vec![sec(CHANNELS)];
        assert_eq!(m.blocks(), [Some(0), None], "no threads: People last");
        m.sections = vec![sec(CHANNELS), sec(THREADS)];
        m.direct_at = Some(1);
        assert_eq!(m.blocks(), [Some(0), None, Some(1)], "placed above Threads by the person: there");
    }

    /// Slack: a muted channel's new messages light nothing (no weight, no dot); a mention still counts.
    #[test]
    fn a_muted_channel_reads_read_until_mentioned() {
        let t = nova_kit::theme::Theme::light();
        let mut c = super::Channel { unread: Some(3), ..channel("a", false, false) };
        assert!(c.is_unread() && super::channel_meta(&c, &t).is_some(), "control: unread lights the row");
        c.muted = true;
        assert!(!c.is_unread() && super::channel_meta(&c, &t).is_none(), "muted: no weight, no dot");
        c.mentions = Some(1);
        assert!(c.is_unread() && super::channel_meta(&c, &t).is_some(), "a mention still counts");
    }

    fn channel(key: &str, live: bool, needs: bool) -> super::Channel {
        super::Channel { key: key.into(), name: key.into(), live, unread: None, mentions: None, needs, failed: false, draft: false, ..Default::default() }
    }

    /// Good Company BRAND 16 (contract change from Reason R2): a chat row is 32, a two-line row (a Pilot, a coding
    /// thread) 48, inset 8, corners 10, groups 24 apart.
    #[test]
    fn reason_rows_are_30_two_line_44_inset_8_radius_6() {
        use super::*;
        // Audit r2 #49 (rewrites Nov 19's 52): the thread row is BRAND 16's Coding thread row, read from BRAND itself so
        // the two cannot drift again.
        let brand = include_str!("../../../docs/brand/concepts/good-company/BRAND.md");
        let row = brand.lines().find(|l| l.starts_with("| Coding thread row |")).expect("BRAND's Coding thread row");
        assert!(row.contains(&format!("{} high", TWO_LINE_H as u32)), "the thread row is BRAND's: {row}");
        // Contract change (Reason's close groups): the group gap is 12 (was 24).
        // The lines around the sidebar sat too tight side by side: rows stand 12 in (was 8).
        // Contract change (checked against 03-session-thread-light.png for weight and the gap above and below): a
        // head's centre 16 under the block above, Reason's, so the gap to its box is 6 (was 12).
        assert_eq!((ROW_H, ROW_X, ROW_RADIUS, GROUP_GAP), (32.0, 12.0, 10.0, 6.0));
        // A status line opens with the pull request's glyph, a coding thread's with its branch; a chat's with none.
        let t = nova_kit::theme::Theme::light();
        use super::{status_glyph, SessionStatus as S};
        assert_eq!(status_glyph(Some(S::PrReady), true, &t).map(|g| g.0), Some("git-pull-request"));
        assert_eq!(status_glyph(Some(S::Merged), false, &t).map(|g| g.0), Some("git-merge"));
        assert_eq!(status_glyph(None, true, &t).map(|g| g.0), Some("git-branch"));
        assert_eq!(status_glyph(None, false, &t), None);
        // Orchestrator review of lane WH's shots: a coding thread with no branch showed its newest answer behind the
        // branch glyph ("config_dir= got: ..."), so an answer read as a branch. Only a line that starts with its
        // branch opens with the glyph; a pull request's state still shows.
        let code = |unbranched: bool| super::Channel { kind: Kind::Code, unbranched, line: Some("config_dir= got: hello".into()), ..Default::default() };
        assert_eq!(super::line_glyph(&code(false), None, &t).map(|g| g.0), Some("git-branch"), "control: a branch");
        assert_eq!(super::line_glyph(&code(true), None, &t), None, "an answer never wears the branch glyph");
        assert_eq!(super::line_glyph(&code(true), Some(S::PrReady), &t).map(|g| g.0), Some("git-pull-request"));
        // Contract change: a line's parts are joined with SEP, never a comma.
        assert_eq!((S::from_line("PR ready"), S::from_line("Merged | 3 files"), S::from_line("Draft ready")), (Some(S::PrReady), Some(S::Merged), None));
        // Contract change (the Pilots read nice and large; Reason's bot is a
        // 27 mark in a 45 row): 48 with a 28 face (was 44 with 24, Nov 27 23:32).
        assert_eq!((BOT_ROW_H, BOT_MARK), (TWO_LINE_H, 32.0), "a Pilot row is two lines with a 32 face");
        assert_eq!((PILOT_NAME.size, PILOT_NAME.weight), (14.0, nova_kit::typeface::UI_WEIGHT), "a Pilot's name at Reason's 14 / 420");
        assert_eq!(dm_pitch(), ROW_H, "a one-line Direct row is a row");
        // Rows stand 12 in (was 8).
        assert_eq!(row_w(), nova_kit::units::sidebar_open_w() - 2.0 * ROW_X, "inset 12 each side, at any width");
        // Contract change (Reason Machines' font hierarchy):
        // Reason's sidebar section names, 13 / 420 (was 12 / 400).
        assert_eq!((SECTION_LABEL.size, SECTION_LABEL.weight), (13.0, nova_kit::typeface::UI_WEIGHT), "section names at Reason's 13 / 420");
    }

    /// The archive and thread rows read ("feat/signup-form, +30 -5" and "This computer, fix/login-redirect"): a meta line's parts are
    /// joined with SEP and drawn a gap apart, never with a comma. The count still splits off whole, and a line with no
    /// count is one part.
    #[test]
    fn a_meta_line_is_parted_by_sep_never_a_comma() {
        use super::{settled_where, split_count, Channel, Kind, Settled};
        use nova_kit::typeface::SEP;
        assert_eq!(split_count(&format!("feat/x{SEP}+5 \u{2212}2")), ("feat/x".to_string(), Some("+5 \u{2212}2".to_string())), "the branch, then the count");
        assert_eq!(split_count(&format!("Studio{SEP}feat/x{SEP}+5")), (format!("Studio{SEP}feat/x"), Some("+5".to_string())));
        assert_eq!(split_count("Tests pass, 3 files changed."), ("Tests pass, 3 files changed.".to_string(), None), "a sentence's comma is no part");
        let ch = Channel { key: "t1".into(), kind: Kind::Code, ..Default::default() };
        let s = Settled { key: "t1".into(), by: None, computer: None, branch: Some("fix/login-redirect".into()), end: None };
        assert_eq!(settled_where(&ch, Some(&s)), format!("This computer{SEP}fix/login-redirect"));
        assert_eq!(settled_where(&ch, None), "This computer", "control: a place alone is one part");
    }

    /// Reason R2: a session's second line says its state (dot and word) and files; it reads the model's session first,
    /// else its listed thread's flags; nothing known keeps it one line, with no invented text.
    #[test]
    fn a_session_line_reads_what_is_known_and_nothing_else() {
        use super::{files_text, Kind, Session, SessionStatus as S, ROW_H, TWO_LINE_H};
        let m = model(vec![Session { key: "a".into(), status: Some(S::PrReady), files: Some(3) }], vec![channel("b", true, false), channel("c", true, true), channel("d", false, false)]);
        assert_eq!(m.session_line("a"), (Some(S::PrReady), Some(3)));
        assert_eq!(m.session_line("b"), (Some(S::Working), None), "a live thread is working");
        assert_eq!(m.session_line("c"), (Some(S::NeedsYou), None), "needs you over working");
        assert_eq!(m.session_line("d"), (None, None));
        let mut broke = channel("f", false, false);
        broke.failed = true;
        let mut both = channel("g", true, false);
        both.failed = true;
        let m2 = model(vec![], vec![broke, both]);
        assert_eq!(m2.session_line("f"), (Some(S::Failed), None), "a thread whose run failed reads failed");
        assert_eq!(m2.session_line("g"), (Some(S::Failed), None), "failed over working");
        assert_eq!(m.session_line("zz"), (None, None));
        // BRAND 10: a coding thread with something to say is two lines (48); a chat or a channel is one, whatever is known.
        let code = |key: &str, line: Option<&str>| super::Channel { kind: Kind::Code, line: line.map(Into::into), ..channel(key, false, false) };
        assert_eq!(m.row_h(&code("a", None), ROW_H), TWO_LINE_H);
        // Contract change: the parts are joined with SEP, which the row draws as a gap, never a comma.
        assert_eq!(m.code_line(&code("a", None)).as_deref(), Some("PR ready | 3 files"), "what is known of its session, in words");
        assert_eq!(m.code_line(&code("a", Some("feat/x | +5 -2"))).as_deref(), Some("feat/x | +5 -2"), "its own line first");
        // Contract change: a thread is always two lines; with nothing known it says where it runs.
        assert_eq!(m.row_h(&code("zz", None), ROW_H), TWO_LINE_H);
        assert_eq!(m.thread_line(&code("zz", None)).as_deref(), Some("This computer"));
        let chat = |line: Option<&str>| super::Channel { kind: Kind::Chat, line: line.map(Into::into), ..channel("c", false, false) };
        // Contract change: "Chat" under a chat's name said nothing; with nothing said yet it says so.
        assert_eq!((m.row_h(&chat(None), ROW_H), m.thread_line(&chat(None)).as_deref()), (TWO_LINE_H, Some(super::NO_MESSAGES)));
        assert_eq!(m.thread_line(&chat(Some("Draft ready"))).as_deref(), Some("Draft ready"), "a chat's own line first");
        // Contract change (Reason's rows show recent activity under their sections): a
        // channel is two lines, its latest activity under its name, else No messages yet (was one line, no second).
        assert_eq!(m.thread_line(&channel("b", true, false)).as_deref(), Some(super::NO_MESSAGES), "a quiet channel says so");
        let said = super::Channel { line: Some("Cut two is up".into()), ..channel("b", true, false) };
        assert_eq!(m.thread_line(&said).as_deref(), Some("Cut two is up"), "a channel's latest activity under it");
        assert_eq!(m.row_h(&channel("b", true, false), ROW_H), TWO_LINE_H, "a channel is two lines");
        assert_eq!([Kind::Channel, Kind::Chat, Kind::Code, Kind::Cloud].map(Kind::icon), ["hashtag", "chat", "laptop", "cloud"]);
        // The icon is never a text block, always the environment it runs on: a thread's row wears its place, never the
        // chat bubble; a channel keeps its #.
        let on = |kind: Kind, place: Option<&'static str>| super::Channel { kind, place, ..Default::default() }.glyph();
        assert_eq!(on(Kind::Chat, Some("monitor")), "monitor", "a chat on the linked PC");
        assert_eq!(on(Kind::Code, Some("server")), "server", "a coding thread on a server");
        assert_eq!(on(Kind::Cloud, None), "cloud", "a cloud thread");
        assert_eq!(on(Kind::Channel, Some("laptop")), "laptop", "the place wins wherever it is read");
        assert_eq!(on(Kind::Channel, None), "hashtag", "a channel keeps its #");
        assert!([Kind::Chat, Kind::Code, Kind::Cloud].iter().all(|k| on(*k, None) != "chat"), "no thread row wears the chat bubble");
        // A thread a channel started lists as a row of its own and opens as that channel's thread; it is the row that lights.
        let from = super::Channel { from: Some("b".into()), ..code("k", Some("main")) };
        assert_eq!(from.route(), super::Route::Thread("b".into(), "k".into()));
        let m3 = model(vec![], vec![channel("b", false, false), from]);
        assert_eq!(m3.lit(&super::Route::Thread("b".into(), "k".into())).as_deref(), Some("k"), "the thread's own row");
        assert_eq!(m3.lit(&super::Route::Thread("b".into(), "aside".into())).as_deref(), Some("b"), "a reply lists no row: its channel lights");
        assert_eq!(
            [S::Working, S::NeedsYou, S::PrReady, S::Merged, S::Failed, S::Stopped].map(S::word),
            ["Working", "Needs you", "PR ready", "Merged", "Failed", "Stopped"]
        );
        let t = nova_kit::Theme::light();
        assert_eq!(
            [S::Working, S::NeedsYou, S::PrReady, S::Merged, S::Failed, S::Stopped].map(|s| s.ink(&t)),
            [t.text2; 6],
            "BRAND 8: a state is words in one ink, never a colour"
        );
        assert_eq!((files_text(1), files_text(3)), ("1 file".to_string(), "3 files".to_string()));
    }

    /// Audit r2 #51 (rule 20: no 28 or 36 rows outside a menu): "Bigger Pilot rows" off draws a Pilot one line at the
    /// row pitch, and changes no other row's height.
    #[test]
    fn small_pilot_rows_keep_the_brand_pitches() {
        use super::{bot_h, dm_pitch, Dm, DmWho, BOT_ROW_H, ROW_H};
        let pilot = Dm { key: "k".into(), who: DmWho::Pilot(nova_kit::icons::Mark::Scout), name: "n".into(), status: "Idle".into(), working: false, live: nova_kit::MarkState::Idle, unread: None, presence: None, latest: None };
        assert_eq!(bot_h(&pilot, true), ROW_H, "a small Pilot row is a row");
        assert_eq!(bot_h(&pilot, false), BOT_ROW_H, "a bigger one is two lines");
        assert_eq!(dm_pitch(), ROW_H, "a Direct row is a row");
    }

    /// Reason R2: a bot is two lines (status while it works, else its latest message, else its status);
    /// a person and a Pilot with "Bigger Pilot rows" off one.
    #[test]
    fn a_bot_is_two_lines_and_says_only_what_its_data_has() {
        use super::{Dm, DmWho};
        let dm = |who: DmWho, latest: Option<&str>| Dm { key: "k".into(), who, name: "n".into(), status: "Idle".into(), working: false, live: nova_kit::MarkState::Idle, unread: None, presence: None, latest: latest.map(Into::into) };
        let bot = || DmWho::Pilot(nova_kit::icons::Mark::Scout);
        assert!(dm(bot(), Some("Notes added")).two_line(false));
        assert!(!dm(bot(), Some("Notes added")).two_line(true), "Bigger Pilot rows off: one line");
        assert!(dm(bot(), None).two_line(false), "a bot with no message still shows its status");
        assert_eq!(dm(bot(), Some("Notes added")).second_line().as_ref(), "Notes added");
        assert_eq!(dm(bot(), None).second_line().as_ref(), "Idle", "no message: its status, nothing invented");
        assert_eq!(dm(bot(), Some("")).second_line().as_ref(), "Idle", "an empty message is no message");
        let mut busy = dm(bot(), Some("Notes added"));
        busy.working = true;
        busy.status = "Working on the launch page".into();
        assert_eq!(busy.second_line().as_ref(), "Working on the launch page", "while it works, its status");
        // Contract change (every face in the sidebar is a Pilot's 32): a person and a group are
        // two lines, their latest message under the name, else presence or who is in it (was: people stay one line).
        let person = || DmWho::Person { initials: "PS".into(), fill: 0 };
        assert!(dm(person(), Some("hi")).two_line(false) && dm(person(), None).two_line(true), "people are two lines");
        assert_eq!(dm(person(), Some("hi")).second_line().as_ref(), "hi");
        let mut away = dm(person(), None);
        away.presence = Some(super::Presence::Away);
        assert_eq!(away.second_line().as_ref(), "Away", "no message: their presence");
        let mut here = dm(person(), None);
        here.presence = Some(super::Presence::Online);
        assert_eq!(here.second_line().as_ref(), "Active");
        let group = dm(DmWho::Group(vec![]), None);
        assert!(group.two_line(false), "a group is two lines");
        let mut group = group;
        group.status = "2 people, 1 Pilot".into();
        assert_eq!(group.second_line().as_ref(), "2 people, 1 Pilot", "no message: who is in it");
    }

    /// J2: every stored thread status maps to one session state in one place, a failed and a stopped run included, and
    /// an approval asked of the person wins over the run's own state.
    #[test]
    fn every_thread_status_maps_to_one_session_state() {
        use super::SessionStatus as S;
        let cases = [("idle", None), ("queued", Some(S::Working)), ("running", Some(S::Working)), ("waiting", Some(S::NeedsYou)), ("done", None), ("failed", Some(S::Failed)), ("stopped", Some(S::Stopped)), ("off", Some(S::Off)), ("", None)];
        for (status, want) in cases {
            assert_eq!(S::from_thread(status, false), want, "{status:?}");
            assert_eq!(S::from_thread(status, true), Some(S::NeedsYou), "{status:?} with an approval waiting");
        }
        // Every state but the PR's own two is reachable from a run.
        for s in S::ALL.into_iter().filter(|s| !matches!(s, S::PrReady | S::Merged)) {
            assert!(cases.iter().any(|c| c.1 == Some(s)), "{s:?} comes from some thread status");
        }
        for (i, a) in S::ALL.iter().enumerate() {
            assert!(!S::ALL[i + 1..].contains(a), "{a:?} is listed once");
        }
    }

    /// A row shows its recency: a row's title line ends on T3
    /// Code's compact time: "now" inside a minute, minutes, hours and days, then the date past a week, with the year
    /// once it is another year's; a time ahead of the clock reads "now". Read in UTC here (no app gave its zone).
    #[test]
    fn a_rows_time_reads_now_then_minutes_hours_days_then_a_date() {
        use super::recency;
        let (min, now) = (60_000_i64, 1_796_040_000_000_i64);
        let ago = |m: i64| recency(now, now - m * min);
        assert_eq!([ago(0), ago(-3), ago(1), ago(59), ago(60), ago(23 * 60 + 59), ago(24 * 60), ago(6 * 24 * 60)], ["now", "now", "1m", "59m", "1h", "23h", "1d", "6d"]);
        assert_eq!(recency(now, 1_795_003_200_000), "Nov 18", "past a week, the day");
        assert_eq!(recency(now, 1_763_467_200_000), "Nov 2025", "another year's: the month and year");
        assert_eq!(recency(1_767_227_400_000 + 8 * 24 * 60 * min, 1_767_227_400_000), "Jan 1", "the calendar's own days");
    }
}
