//! 602 Profile (your name and avatar), 603 Access (members, devices, pairing)
//! and 626 Import (history and a file drop).

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, AppContext, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window};
use nova_kit::controls::{avatar, search_input, search_matches, search_query, Button, Segmented, StatusMark};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_1, sp_3, sp_5, sp_7, sp_16, SETTING_CONTROL_W};

use super::data;
use super::state::{ui, update};
use super::ui::{brand, column, gap, meta, row, open_section};
use super::go;

/// A rounded-square workspace tile with initials (602, 604). A near-black fill carries the avatar
/// ring hairline, so it reads on the dark ground (604's Harbor tile).
pub fn ws_tile(initials: impl Into<SharedString>, fill: u32, size: f32, cx: &App) -> Div {
    let t = cx.theme();
    let near_black = [16, 8, 0].iter().all(|s| (fill >> s) & 0xff < 0x40);
    let ring = (near_black && t.avatar_ring.a > 0.0).then_some(t.avatar_ring);
    div()
        .flex_none()
        .size(u(size))
        .rounded(u(7.))
        .bg(gpui::rgb(fill))
        .when_some(ring, |d, c| d.border(nova_kit::units::hair(0.5)).border_color(c))
        .flex()
        .items_center()
        .justify_center()
        .child(label(initials, Role { size: 11.0, weight: gpui::FontWeight::SEMIBOLD, mono: false }, gpui::white()))
}

/// A settings row's text inset: icon leads put their title here (40), as the history rows do.
const ROW_TEXT_X: f32 = 40.;

/// History import rows (602, 626): Import turns into "Imported".
pub fn history_card(cx: &mut App) -> Option<Div> {
    let t = cx.theme().clone();
    let imported = ui(cx).imported.clone();
    let mut card = open_section("History and import", None, cx);
    if ui(cx).real.is_some() || ui(cx).sessions.is_some() {
        // While it looks, it says so; with nothing found, no card at all (minimal friction).
        let Some(found) = session_counts(cx).filter(|f| !f.is_empty()) else {
            return ui(cx).counting.then(|| card.child(row("history-counting", "Looking for past sessions").flush().title_color(t.text3).last(true)));
        };
        // Counted; Import everything brings them in (836), and the row says "Imported" while that result shows.
        let done = ui(cx).import_run == super::state::ImportRun::Done;
        for (i, &(id, name, n)) in found.iter().enumerate() {
            let count = meta(super::real::sessions_words(n), cx);
            let line = row(ElementId::Name(format!("history-{id}").into()), name).flush().lead(brand(nova_kit::logos::key(name).unwrap_or(id), 14., cx), 15., 40.);
            let line = line.col(190., div().debug_selector(move || format!("history-{id}-count")).child(count));
            let line = if done { line.right(div().debug_selector(move || format!("history-{id}-imported")).child(meta("Imported", cx))) } else { line };
            card = card.child(line.last(i + 1 == found.len()));
        }
        return Some(card);
    }
    let n = data::HISTORY.len();
    for (i, (b, name, count, _)) in data::HISTORY.iter().enumerate() {
        let right: AnyElement = if imported.get(i).copied().unwrap_or(false) {
            div().flex().items_center().gap(u(sp_3)).child(icon("check", 12., t.text3)).child(meta("Imported", cx)).into_any_element()
        } else {
            Button::secondary(ElementId::Name(format!("import-{i}").into()), "Import")
                .on_click(move |_, w, cx| update(w, cx, |s| s.imported[i] = true))
                .into_any_element()
        };
        card = card.child(
            row(ElementId::Name(format!("history-{i}").into()), *name).flush()
                .lead(brand(nova_kit::logos::key(name).unwrap_or(b), 14., cx), 15., 40.)
                .col(190., meta(*count, cx))
                .right(right)
                .last(i + 1 == n),
        );
    }
    Some(card)
}

/// 602 Profile (#772, 1037; nobody logs in to anything here, so it is a profile, not an account): the
/// person's name and picture, nothing else. Providers and keys live on Providers, Export on Privacy, the data folder on
/// Advanced, Start at login and the default sandbox on General.
pub fn account(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    // The scenes' `account/github`: signed in to GitHub, its name and picture offered.
    if arg == "github" && nova_data::api(cx).is_none() && !cx.default_global::<Gh>().staged {
        cx.global_mut::<Gh>().staged = true;
        super::github::set_sample_signed_in(true, cx);
    }
    // Profile was hard to make sense of. As T3 Code's Account page: who you are
    // with a large face, then what is linked to you, then the computers on the account, then the team sign-in.
    let me = data::members().into_iter().next().expect("the person is always the first member");
    let email = acct(cx).0.filter(|s| s.signed_in).and_then(|s| s.person).map(|p| p.email).unwrap_or_default();
    // The name's row (no grey line under the name): the large face, then the name as a field where the row's title
    // stands (`me_row`'s field; a rename typed there once did not save). The email is a row of its own, as
    // T3's Email addresses.
    let field = div().ml(u(-8.)).w(u(NAME_W)).debug_selector(|| "account-me-field".into()).child(name_field("account-me", window, cx));
    let who = row("account-me", "").flush().lead(avatar(me.initials, PROFILE_FACE, me.fill), 0., PROFILE_FACE + 16.).role(Role::BODY).height(PROFILE_FACE + 32.).after(field);
    // The page's title names it; a section label under it would say Profile twice.
    let mut card = super::ui::group_card("account-card", cx).child(who);
    if !email.is_empty() {
        card = card.child(row("account-email", email).flush().lead(icon("at", 14., cx.theme().text2), 16., PROFILE_FACE + 16.).role(Role::BODY).right(meta("Primary", cx)));
    }
    // Your picture (`picture`): a photo from disk, or a colour from the twelve with your initials.
    let controls = div().flex().items_center().gap(u(sp_5)).children(super::picture::said(cx)).child(super::picture::buttons(false, cx));
    let photo = row("picture-photo", "Photo").flush().lead(icon("image", 14., cx.theme().text2), 16., PROFILE_FACE + 16.).role(Role::BODY).right(controls);
    let colours = super::picture::colours(cx);
    let colour = row("picture-colour", "Colour").flush().lead(icon("paint-board", 14., cx.theme().text2), 16., PROFILE_FACE + 16.).role(Role::BODY).height(super::picture::COLOUR_ROW_H).right(colours).last(true);
    let card = card.child(photo).child(colour);
    column("Profile", None, cx)
        .child(super::ui::lead(card))
        .child(gap(super::ui::CARD_GAP, connected_accounts(cx)))
        .child(gap(super::ui::CARD_GAP, linked_devices(cx)))
        .child(gap(super::ui::CARD_GAP, sequence_card(cx)))
}

/// Profile's face: large, as T3 Code's Account page.
const PROFILE_FACE: f32 = 52.;

/// Profile's connected accounts: GitHub (this computer's one GitHub sign-in) and each signed-in provider account, then
/// Connect account.
fn connected_accounts(cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let mut s = open_section("Connected accounts", None, cx).child(github_rows(cx));
    for (i, (brand_key, name, who)) in provider_accounts(cx).into_iter().enumerate() {
        let sel = format!("profile-acct-{i}");
        s = s.child(div().debug_selector(move || sel).child(row(ElementId::Name(format!("profile-acct-{i}-row").into()), name).flush().lead(brand(brand_key, 18., cx), 15., 44.).role(Role::BODY).right(meta(who, cx))));
    }
    let add = row("profile-connect-row", "Connect account").flush().lead(icon("plus", 16., t.text2), 16., 44.).role(Role::BODY).title_color(t.text2).on_click(go("providers")).last(true);
    s.child(div().debug_selector(|| "profile-connect".into()).child(add))
}

// --- GitHub on Profile: the one place the GitHub sign-in shows (sign in once, have a profile, and connect
// everything through there, friends and environments included). Its device flow is Source
// control's (`github::app_start`); signed in, this computer links to the person's others (`github_link`) and their
// friends can find them by their GitHub name (`github_friend`).

/// This computer's GitHub sign-in as Profile last read it, off the UI thread.
#[derive(Default)]
struct Gh {
    read: Option<(bool, Option<nova_data::seq_shell::peers::github_link::GhUser>)>,
    reading: bool,
    /// Bumped by a sign-in or sign-out, so a read that started before it is dropped.
    turn: u64,
    /// The login whose name and picture were used or turned down (the local settings keep it too).
    settled: Option<String>,
    /// The scenes' "Friends can find me by my GitHub name" is off (the app's travels with the account's list).
    sample_hidden: bool,
    staged: bool,
}
impl gpui::Global for Gh {}

/// Where the local settings keep the login whose name and picture were settled.
const GH_SETTLED: &str = "github_profile_settled";

/// The switch's words.
pub const FINDABLE: &str = "Friends can find me by my GitHub name";
/// What signing in here does besides: the person's other computers on that GitHub account link to this one.
pub const GITHUB_LINKS: &str = "Signing in links this computer to your others on this account.";

/// The scenes' person on GitHub.
fn sample_user() -> nova_data::seq_shell::peers::github_link::GhUser {
    nova_data::seq_shell::peers::github_link::GhUser { login: "jordan-lee".into(), id: 7, name: Some("Jordan Lee".into()), avatar_url: None }
}

/// Signed in (`None` until the first read is in), and who GitHub says it is.
pub(crate) fn github_now(cx: &mut App) -> (Option<bool>, Option<nova_data::seq_shell::peers::github_link::GhUser>) {
    if super::github::sampled(cx) {
        let on = super::github::sample_signed_in(cx);
        return (Some(on), on.then(sample_user));
    }
    if cx.default_global::<Gh>().read.is_none() && !cx.default_global::<Gh>().reading {
        let g = cx.global_mut::<Gh>();
        g.reading = true;
        let turn = g.turn;
        let task = cx.background_executor().spawn(async move { nova_data::peers::github_me() });
        cx.spawn(async move |cx| {
            let got = task.await;
            cx.update(|cx| {
                let g = cx.global_mut::<Gh>();
                if g.turn == turn {
                    g.read = Some(got);
                    g.reading = false;
                    cx.refresh_windows();
                }
            });
        })
        .detach();
    }
    match &cx.default_global::<Gh>().read {
        Some((on, user)) => (Some(*on), user.clone()),
        None => (None, None),
    }
}

/// A sign-in or sign-out finished: Profile reads it again.
pub(super) fn github_changed(cx: &mut App) {
    let g = cx.default_global::<Gh>();
    g.turn += 1;
    g.read = None;
    g.reading = false;
    super::github_import::changed(cx);
    cx.refresh_windows();
}

/// GitHub's rows: signed out, Sign in; while GitHub waits, the code with Copy code and open GitHub, and Cancel; signed
/// in, "@login" with Sign out, the GitHub name and picture to use, and the switch for being found by it.
fn github_rows(cx: &mut App) -> Div {
    let (signed_in, user) = github_now(cx);
    let (starting, waiting, failed) = super::github::app_flow(cx);
    let t = cx.theme().clone();
    let github = row("profile-acct-github-row", "GitHub").flush().lead(brand("github", 18., cx), 15., 44.).role(Role::BODY);
    // Before the sign-in, and while GitHub waits, the row says what signing in does besides.
    let github = if signed_in == Some(false) { github.sub(GITHUB_LINKS) } else { github };
    let rows = div().debug_selector(|| "profile-acct-github".into()).flex().flex_col();
    if signed_in == Some(true) {
        let login = user.as_ref().map(|u| format!("@{}", u.login));
        let right = div()
            .flex()
            .items_center()
            .gap(u(sp_7))
            .children(login.map(|l| div().debug_selector(|| "profile-github-login".into()).child(meta(l, cx))))
            .child(quiet("profile-github-sign-out", "Sign out", super::github::app_sign_out));
        let mut rows = rows.child(github.right(right));
        if let Some(user) = user.filter(|u| !settled(&u.login, cx)) {
            let use_it = {
                let user = user.clone();
                div().debug_selector(|| "profile-github-use".into()).child(Button::setting("profile-github-use-btn", "Use", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| github_use(user.clone(), cx)))
            };
            let login = user.login.clone();
            let not_now = quiet("profile-github-not-now", "Not now", move |cx| settle(&login, cx));
            let right = div().flex().items_center().gap(u(sp_7)).child(not_now).child(use_it);
            rows = rows.child(div().debug_selector(|| "profile-github-offer".into()).child(row("profile-github-offer-row", "Your GitHub name and picture").flush().lead(icon("user", 16., t.text2), 16., 44.).role(Role::BODY).right(right)));
        }
        return rows.children(findable_row(cx));
    }
    if let Some(p) = waiting {
        let mins = p.expires_at_ms.saturating_sub(nova_data::seq_shell::github_app::now_ms()) / 60_000;
        let at = p.verification_uri.trim_start_matches("https://").to_string();
        let open = {
            let p = p.clone();
            div().debug_selector(|| "profile-github-open".into()).child(Button::setting("profile-github-open-btn", "Copy code and open GitHub", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| super::github::app_open(&p, cx)))
        };
        let code = row("profile-github-code-row", p.user_code.clone()).flush().lead(div(), 0., 44.).role(Role::MONO).sub(format!("Enter it at {at}. It expires in {} minutes.", mins.max(1))).right(open);
        return rows.child(github.right(quiet("profile-github-cancel", "Cancel", super::github::app_cancel))).child(div().debug_selector(|| "profile-github-code".into()).child(code));
    }
    // While the first read is out the row says so, never a blank end.
    let Some(false) = signed_in else {
        let checking = signed_in.is_none().then(|| div().debug_selector(|| "profile-github-checking".into()).child(meta("Checking", cx)));
        return rows.child(match checking {
            Some(c) => github.right(c),
            None => github,
        });
    };
    let word = if starting { "Starting" } else if failed.is_some() { "Try again" } else { "Sign in" };
    let sign_in = div().debug_selector(|| "profile-github-sign-in".into()).child(Button::setting("profile-github-sign-in-btn", word, nova_kit::controls::ButtonKind::Secondary).on_click(|_, _, cx| super::github::app_start(cx)));
    let rows = rows.child(github.right(sign_in));
    match failed {
        Some(why) => rows.child(div().debug_selector(|| "profile-github-failed".into()).child(row("profile-github-failed-row", why).flush().lead(div(), 0., 44.).role(Role::META).title_color(t.warn))),
        None => rows,
    }
}

/// A quiet word button with its selector.
fn quiet(id: &'static str, text: &'static str, f: impl Fn(&mut App) + 'static) -> Div {
    div().debug_selector(move || id.into()).child(Button::quiet_text(ElementId::Name(format!("{id}-btn").into()), text).on_click(move |_, _, cx| f(cx)))
}

/// Whether `login`'s name and picture were used or turned down here.
fn settled(login: &str, cx: &mut App) -> bool {
    let g = cx.default_global::<Gh>();
    g.settled.clone().or_else(|| super::state::stored(GH_SETTLED)).as_deref() == Some(login)
}

fn settle(login: &str, cx: &mut App) {
    cx.default_global::<Gh>().settled = Some(login.to_string());
    super::state::persist(GH_SETTLED, login);
    cx.refresh_windows();
}

/// "Use": the GitHub name becomes the person's name (the login when GitHub has none), and the GitHub picture their
/// picture, kept under the data folder. Both stay theirs to change on this page.
fn github_use(user: nova_data::seq_shell::peers::github_link::GhUser, cx: &mut App) {
    settle(&user.login, cx);
    let name = user.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&user.login).to_string();
    nova_shell::rename_me(&name);
    let (Some(url), Some(keep)) = (user.avatar_url.clone(), crate::people::picture_path()) else { return cx.refresh_windows() };
    let task = cx.background_executor().spawn(async move { github_picture(&nova_data::seq_clis::CurlHttp, &url, &keep) });
    cx.spawn(async move |cx| {
        let got = task.await;
        cx.update(|cx| {
            match got {
                Ok(img) => crate::people::show_picture(&img),
                Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not use the GitHub picture").detail(e), cx),
            }
            cx.refresh_windows();
        });
    })
    .detach();
    cx.refresh_windows();
}

/// The GitHub picture at `url` as the person's picture, kept at `keep`: downloaded beside it, then cropped and kept the
/// way a picked photo is (`people::make_picture`).
fn github_picture(http: &dyn nova_data::seq_clis::BinaryHttp, url: &str, keep: &std::path::Path) -> Result<image::RgbaImage, String> {
    std::fs::create_dir_all(keep.parent().unwrap_or(keep)).map_err(|e| e.to_string())?;
    let got = keep.with_extension("github");
    nova_data::peers::github_picture(http, url, &got)?;
    let img = crate::people::make_picture(&got, Some(keep));
    let _ = std::fs::remove_file(&got);
    img
}

/// "Friends can find me by my GitHub name": on until turned off; it needs the peer node, which keeps the public card.
fn findable_row(cx: &mut App) -> Option<Div> {
    let on = match (nova_data::api(cx).is_some(), nova_data::peers(cx)) {
        (false, _) => !cx.default_global::<Gh>().sample_hidden,
        (true, Some(p)) => nova_data::peers::github_findable(&p),
        (true, None) => return None,
    };
    let toggle = div().debug_selector(|| "profile-github-findable-switch".into()).child(nova_kit::controls::Toggle::new("profile-github-findable-toggle", on).on_change(|on, _, cx| set_findable(on, cx)));
    let r = row("profile-github-findable-row", FINDABLE).flush().lead(icon("users", 16., cx.theme().text2), 16., 44.).role(Role::BODY).right(toggle);
    Some(div().debug_selector(|| "profile-github-findable".into()).child(r))
}

fn set_findable(on: bool, cx: &mut App) {
    match nova_data::peers(cx) {
        Some(p) => {
            if let Err(e) = nova_data::peers::set_github_findable(&p, on) {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save").detail(e), cx);
            }
        }
        None => cx.default_global::<Gh>().sample_hidden = !on,
    }
    cx.refresh_windows();
}

/// The provider accounts signed in: (brand, provider, who). The person's (`accounts_list`), else the sample's.
/// An account's name on Profile: the provider's product name ("Claude") for an account named after its provider id
/// ("claude", the default), else the name the person gave it.
pub(crate) fn account_label(provider: &str, name: &str) -> String {
    if name.is_empty() || name.eq_ignore_ascii_case(provider) {
        // The account is the product signed in to ("Claude", "Codex", "Gemini"), so the coding app's registry name
        // without its tool suffix ("Claude Code", "Gemini CLI"); the provider's own name when the registry lacks it.
        match nova_data::sequence_core::providers::registry().provider(provider) {
            Some(p) => p.name.trim_end_matches(" Code").trim_end_matches(" CLI").to_string(),
            None => super::providers::provider_name(provider).to_string(),
        }
    } else {
        name.to_string()
    }
}

fn provider_accounts(cx: &mut App) -> Vec<(&'static str, String, String)> {
    let real = ui(cx).real.is_some();
    match nova_data::api(cx).filter(|_| real) {
        Some(api) => api
            .accounts_list()
            .unwrap_or_default()
            .into_iter()
            .flat_map(|p| {
                let brand_key = nova_kit::logos::key(&p.provider).unwrap_or("more");
                let provider = p.provider.clone();
                p.accounts.into_iter().map(move |a| (brand_key, account_label(&provider, &a.name), a.identity.clone().unwrap_or_else(|| "Signed in".into())))
            })
            .collect(),
        None => data::providers().iter().filter(|p| p.signed_in).map(|p| (p.brand, p.name.to_string(), p.plan.to_string())).collect(),
    }
}

/// Profile's computers: how many are linked, one row to Devices.
fn linked_devices(cx: &mut App) -> Div {
    let n = ui(cx).devices().len().max(1);
    let words = if n == 1 { "1 computer".to_string() } else { format!("{n} computers") };
    let r = row("profile-devices-row", "Computers").flush().lead(icon("laptop", 16., cx.theme().text2), 16., 44.).role(Role::BODY).right(meta(words, cx)).chevron().on_click(go("devices")).last(true);
    open_section("Devices", None, cx).child(div().debug_selector(|| "profile-devices".into()).child(r))
}

/// The name field's width: a long name has room, and it never reaches a narrow card's edge.
const NAME_W: f32 = 320.;

/// The person's row on Profile and Overview: their avatar, then their name as a field where the row's title stands
/// (a rename typed there once did not save; the row was plain text). Enter or focus leaving
/// saves it through the sidebar's own rename; Escape puts the name back.
pub fn me_row(id: &'static str, window: &mut Window, cx: &mut App) -> super::ui::Row {
    let me = data::members().into_iter().next().expect("the person is always the first member");
    let field = name_field(id, window, cx);
    let sel = format!("{id}-field");
    // The title's gap before what follows it is 8; the field takes the title's own place.
    let field = div().ml(u(-8.)).w(u(NAME_W)).debug_selector(move || sel).child(field);
    row(id, "").flush().lead(avatar(me.initials, 28., me.fill), 14., 54.).role(Role::BODY).after(field).last(true)
}

struct NameField {
    area: gpui::Entity<nova_kit::controls::TextArea>,
    _subs: [gpui::Subscription; 2],
}

fn name_field(id: &'static str, window: &mut Window, cx: &mut App) -> gpui::Entity<nova_kit::controls::TextArea> {
    use nova_kit::controls::{AreaStyle, TextArea, TextAreaEvent};
    fn save(area: &gpui::Entity<TextArea>, cx: &mut App) {
        let typed = area.read(cx).text().trim().to_string();
        if !typed.is_empty() && typed != nova_kit::platform::me().name {
            nova_shell::rename_me(&typed);
            cx.refresh_windows();
        }
    }
    let state = window.use_keyed_state(ElementId::Name(format!("{id}-name").into()), cx, |window, cx| {
        let area = cx.new(|cx| {
            let mut a = TextArea::new("Your name", AreaStyle::line(14., 20.), cx);
            a.set_text(nova_kit::platform::me().name, cx);
            a
        });
        let keys = window.subscribe(&area, cx, |area, ev: &TextAreaEvent, w, cx| match ev {
            TextAreaEvent::Submit => {
                save(&area, cx);
                w.blur(cx);
            }
            TextAreaEvent::Escape => {
                area.update(cx, |a, cx| a.set_text(nova_kit::platform::me().name, cx));
                w.blur(cx);
            }
            _ => {}
        });
        let (handle, away) = (area.read(cx).focus_handle_ref().clone(), area.clone());
        let blur = window.on_focus_out(&handle, cx, move |_, _, cx| save(&away, cx));
        NameField { area, _subs: [keys, blur] }
    });
    let area = state.read(cx).area.clone();
    // A rename elsewhere (the sidebar) shows here once the field is not being typed in.
    let now = nova_kit::platform::me().name;
    if !area.read(cx).focus_handle_ref().is_focused(window) && area.read(cx).text() != now {
        area.update(cx, |a, cx| a.set_text(now, cx));
    }
    area
}

// --- The Sequence account (#1495's `account_*`): an optional sign-in on top of device-to-device, for painless
// device adds (email code, approve on a trusted computer). Every call runs off the UI thread; `account://changed`
// re-reads the card.

/// The card's last read of the account and its own little form state.
#[derive(Default)]
struct Acct {
    status: Option<nova_data::seq_shell::account::AccountStatus>,
    /// `account_url`'s `from`: "env" reads the server row as untouchable.
    from: String,
    /// A read is out; the card draws what it last had.
    reading: bool,
    /// The write under way (a button's word, so a second click waits).
    busy: Option<&'static str>,
    /// The last refusal, one plain line under the rows.
    error: Option<String>,
    /// A code was sent to this email: the code row is out.
    sent: Option<String>,
    /// Sign in was pressed: the steps are out (one button until then, like a GitHub sign-in).
    started: bool,
    /// The server row is open for editing (it is a quiet line once one is set).
    edit_server: bool,
    watching: Option<gpui::Subscription>,
}
impl gpui::Global for Acct {}

/// The card's fields (server, email, code), kept so typing survives a re-read.
#[derive(Default)]
struct AcctFields([Option<gpui::Entity<nova_kit::controls::TextField>>; 3]);
impl gpui::Global for AcctFields {}

fn acct_field(slot: usize, placeholder: &'static str, preset: Option<&str>, cx: &mut App) -> gpui::Entity<nova_kit::controls::TextField> {
    if let Some(f) = cx.default_global::<AcctFields>().0[slot].clone() {
        return f;
    }
    let field = cx.new(|cx| {
        let f = nova_kit::controls::TextField::new(placeholder, Role::BODY, cx);
        match preset {
            Some(t) => f.with_text(t),
            None => f,
        }
    });
    cx.default_global::<AcctFields>().0[slot] = Some(field.clone());
    field
}

/// The account as the card last read it, and `account_url`'s `from`. The first read and every re-read after
/// `account://changed` run off the UI thread (the calls are curl); the sample reads only what a scene staged.
fn acct(cx: &mut App) -> (Option<nova_data::seq_shell::account::AccountStatus>, String) {
    let a = cx.default_global::<Acct>();
    if a.watching.is_none() {
        if let Some(bus) = nova_data::bus(cx) {
            let sub = cx.subscribe(&bus, |_, ev: &nova_data::AppEvent, cx| {
                if ev.topic == "account://changed" {
                    let a = cx.default_global::<Acct>();
                    a.status = None;
                    cx.refresh_windows();
                }
            });
            cx.default_global::<Acct>().watching = Some(sub);
        }
    }
    if nova_data::api(cx).is_some() {
        if cx.global::<Acct>().status.is_none() && !cx.global::<Acct>().reading {
            acct_read(cx);
        }
    } else {
        acct_staged(cx);
    }
    let a = cx.global::<Acct>();
    (a.status.clone(), a.from.clone())
}

fn acct_read(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    cx.default_global::<Acct>().reading = true;
    let (tx, rx) = nova_data::async_channel::unbounded();
    drop(nova_data::seq_shell::rt::spawn(async move {
        let st = api.account_status();
        let from = api.account_url().ok().and_then(|v| v["from"].as_str().map(str::to_string));
        let _ = tx.send((st, from)).await;
    }));
    cx.spawn(async move |cx| {
        if let Ok((st, from)) = rx.recv().await {
            cx.update(|cx| {
                let a = cx.default_global::<Acct>();
                match st {
                    Ok(s) => {
                        (a.status, a.error) = (Some(s), None);
                    }
                    // The server did not answer: the signed-out form and the refusal, not another read.
                    Err(why) => {
                        (a.status, a.error) = (Some(Default::default()), Some(why));
                    }
                }
                (a.from, a.reading) = (from.unwrap_or_default(), false);
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

/// What a write's completion marks in the card's state (the sent-code row opens).
type AcctDone = Box<dyn FnOnce(&mut Acct) + Send>;

/// One write off the UI thread; success re-reads (a `changed` does too), a refusal lands under the rows, and `done`
/// marks the form (the code row opens once the code is sent).
fn acct_write(busy: &'static str, work: impl FnOnce(std::sync::Arc<nova_data::Api>) -> Result<(), String> + Send + 'static, done: Option<AcctDone>, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    {
        let a = cx.default_global::<Acct>();
        if a.busy.is_some() {
            return;
        }
        (a.busy, a.error) = (Some(busy), None);
    }
    let (tx, rx) = nova_data::async_channel::unbounded();
    drop(nova_data::seq_shell::rt::spawn(async move {
        let _ = tx.send(work(api)).await;
    }));
    cx.spawn(async move |cx| {
        if let Ok(r) = rx.recv().await {
            cx.update(|cx| {
                let a = cx.default_global::<Acct>();
                a.busy = None;
                match r {
                    Ok(()) => {
                        if let Some(done) = done {
                            done(a);
                        }
                        a.status = None;
                        acct_read(cx);
                    }
                    Err(why) => a.error = Some(why),
                }
                cx.refresh_windows();
            });
        }
    })
    .detach();
    cx.refresh_windows();
}

/// A field boxed as tools' token field is (the hairline 8-radius box at 32).
fn acct_boxed(field: gpui::Entity<nova_kit::controls::TextField>, cx: &App) -> Div {
    let t = cx.theme();
    div().flex_1().min_w_0().overflow_hidden().h(u(sp_16)).px(u(sp_5)).flex().items_center().rounded(u(nova_kit::units::radius::INPUT)).bg(t.input_bg).border(nova_kit::units::hair(0.5)).border_color(t.border_input).child(field)
}

/// A field row in the card's right column: the field takes the room a small action leaves.
fn acct_field_right(field: gpui::Entity<nova_kit::controls::TextField>, action: AnyElement, cx: &App) -> Div {
    div().w(u(SETTING_CONTROL_W)).flex().items_center().gap(u(sp_3)).child(acct_boxed(field, cx)).child(action)
}

/// The refusal line under the card's rows, at the rows' text inset.
fn acct_error(why: &str, t: &nova_kit::Theme) -> Div {
    div().flex().items_center().gap(u(sp_5)).pl(u(ROW_TEXT_X)).pr(u(sp_7)).pb(u(sp_5)).pt(u(sp_1))
        .child(icon("x", 12., t.bad_text))
        .child(label(why.to_string(), Role::SECONDARY, t.bad_text))
        .debug_selector(|| "acct-error".into())
}

fn sequence_card(cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let (st, from) = acct(cx);
    let a = cx.global::<Acct>();
    let (busy, sent, error) = (a.busy.is_some(), a.sent.clone(), a.error.clone());
    let mut card = open_section("Team account", None, cx);
    match st {
        // First read still out: one quiet row, not a void.
        None if nova_data::api(cx).is_some() => {
            card = card.child(row("acct-loading", "Looking up the account").flush().title_color(t.text3).last(error.is_none()));
        }
        Some(s) if s.signed_in => {
            use nova_data::seq_shell::account::MachineState::*;
            let bound = s.bound;
            let me = s.machine.as_ref().map(|m| m.key.to_hex());
            let name = s.person.as_ref().map(|p| p.email.clone()).unwrap_or_else(|| "Signed in".into());
            let mut rows: Vec<AnyElement> = Vec::new();
            rows.push(
                row("acct-person", name).flush()
                    .lead(icon("at", 14., t.text2), 17., ROW_TEXT_X)
                    .role(Role::BODY)
                    .right(meta(s.url.as_deref().unwrap_or_default().trim_start_matches("https://").trim_end_matches('/').to_string(), cx))
                    .last(false)
                    .into_any_element(),
            );
            let pending_self = matches!(s.machine.as_ref().map(|m| m.state), Some(Pending));
            for (i, m) in s.machines.iter().enumerate() {
                let mine = me.as_deref() == Some(m.key.to_hex().as_str());
                let (state_words, action): (&str, Option<AnyElement>) = match (m.state, mine) {
                    (Pending, true) => ("Waiting for approval", None),
                    (Pending, false) if bound => ("Waiting", Some(Button::decision(ElementId::Name(format!("acct-admit-{i}").into()), "Approve", false).in_list().on_click({
                        let k = m.key.to_hex();
                        move |_, _, cx| acct_write("Approving", {
                            let k = k.clone();
                            move |api| api.account_admit(&k).map(drop)
                        }, None, cx)
                    }).into_any_element())),
                    (Pending, false) => ("Waiting for approval", None),
                    (Active, true) => ("This computer", None),
                    (Active, false) if bound => ("Approved", Some(Button::setting(ElementId::Name(format!("acct-revoke-{i}").into()), "Remove", nova_kit::controls::ButtonKind::Secondary).on_click({
                        let k = m.key.to_hex();
                        move |_, _, cx| acct_write("Removing", {
                            let k = k.clone();
                            move |api| api.account_revoke(&k).map(drop)
                        }, None, cx)
                    }).into_any_element())),
                    _ => ("Approved", None),
                };
                rows.push(
                    row(ElementId::Name(format!("acct-machine-{i}").into()), m.name.clone()).flush()
                        .lead(icon("laptop", 14., t.text2), 17., ROW_TEXT_X)
                        .role(Role::BODY)
                        .col(SETTING_CONTROL_W, meta(state_words, cx))
                        .when_some(action, |r, a| r.right(a))
                        .last(false)
                        .into_any_element(),
                );
            }
            if pending_self {
                // This computer cannot approve yet: the line says where the approval happens.
                rows.push(row("acct-pending-hint", "Approve this computer on a device the account already trusts").flush().title_color(t.text3).last(false).into_any_element());
            }
            rows.push(
                row("acct-signout", "Sign out").flush()
                    .sub("Ends every session and removes every computer on the account")
                    .right(Button::setting("acct-signout-btn", "Sign out everywhere", nova_kit::controls::ButtonKind::Secondary).on_click(|_, _, cx| acct_write("Signing out", |api| api.account_signout(), None, cx)))
                    .last(error.is_none())
                    .into_any_element(),
            );
            for r in rows {
                card = card.child(r);
            }
        }
        _ => {
            // Signed out (as easy as a GitHub sign-in): one Sign in button; then one step at a
            // time: the server only when none is set (or Change), the email, the code once it is sent.
            let url = st.as_ref().and_then(|s| s.url.clone()).unwrap_or_default();
            let (started, edit_server) = {
                let a = cx.global::<Acct>();
                (a.started || sent.is_some(), a.edit_server)
            };
            if !started {
                let go = Button::setting("acct-start", "Sign in", nova_kit::controls::ButtonKind::Primary).on_click(|_, _, cx| {
                    cx.default_global::<Acct>().started = true;
                    cx.refresh_windows();
                });
                card = card.child(
                    row("acct-out", "Not signed in")
                        .flush()
                        .sub(SIGN_IN_NOTE)
                        .right(go)
                        .last(error.is_none()),
                );
            } else {
                let server_open = from != "env" && (url.is_empty() || edit_server);
                let cancel = Button::quiet_text("acct-cancel", "Cancel").on_click(|_, _, cx| {
                    let a = cx.default_global::<Acct>();
                    (a.started, a.edit_server, a.sent, a.error) = (false, false, None, None);
                    cx.refresh_windows();
                });
                let cancel = div().debug_selector(|| "acct-cancel".into()).flex_none().child(cancel);
                if server_open {
                    // So the person knows what they sign in to, the step says what the server is and
                    // what signing in does, then the address gets the row's width with Continue and Cancel beside it.
                    let f = acct_field(0, "https://id.example.com", (!url.is_empty()).then_some(url.as_str()), cx);
                    let set = Button::setting("acct-server-set", "Continue", nova_kit::controls::ButtonKind::Secondary).on_click({
                        let f = f.clone();
                        move |_, _, cx| {
                            let url = f.read(cx).text().to_string();
                            if url.trim().is_empty() {
                                return;
                            }
                            cx.default_global::<Acct>().edit_server = false;
                            acct_write("Saving", move |api| api.account_set_url(&url), None, cx);
                        }
                    });
                    let set = if busy { set.disabled() } else { set };
                    card = card.child(row("acct-server", "Your team's account server").flush().sub(SERVER_NOTE));
                    let line = div()
                        .debug_selector(|| "acct-server-line".into())
                        .px(u(super::ui::ROW_PAD))
                        .pb(u(sp_5))
                        .flex()
                        .items_center()
                        .gap(u(sp_3))
                        .child(acct_boxed(f, cx).debug_selector(|| "acct-server-field".into()))
                        .child(div().debug_selector(|| "acct-server-set".into()).flex_none().child(set))
                        .child(cancel);
                    card = card.child(line);
                    if let Some(why) = error {
                        card = card.child(acct_error(&why, &t));
                    }
                    return card;
                }
                let host = url.trim_start_matches("https://").trim_end_matches('/').to_string();
                let mut server = div().debug_selector(|| "acct-server-change".into()).flex().items_center().gap(u(sp_5)).child(meta(host, cx));
                if from != "env" {
                    server = server.child(Button::quiet_text("acct-server-change", "Change").on_click(|_, _, cx| {
                        cx.default_global::<Acct>().edit_server = true;
                        cx.refresh_windows();
                    }));
                }
                card = card.child(row("acct-server", "Your team's account server").flush().right(server));
                {
                    let email = acct_field(1, "you@example.com", sent.as_deref(), cx);
                    let send = Button::setting("acct-send", if sent.is_some() { "Send again" } else { "Send code" }, nova_kit::controls::ButtonKind::Secondary).on_click({
                        let f = email.clone();
                        move |_, _, cx| {
                            let email = f.read(cx).text().to_string();
                            if email.trim().is_empty() {
                                return;
                            }
                            let done = email.clone();
                            acct_write("Sending code", move |api| api.account_signin_start(&email), Some(Box::new(move |a| a.sent = Some(done))), cx);
                        }
                    });
                    let send = if busy { send.disabled() } else { send };
                    card = card.child(row("acct-email", "Email").flush().right(acct_field_right(email.clone(), send.into_any_element(), cx)).last(sent.is_none() && error.is_none()));
                    if sent.is_some() {
                        let code = acct_field(2, "123456", None, cx);
                        let go = Button::setting("acct-finish", "Sign in", nova_kit::controls::ButtonKind::Primary).on_click({
                            let (f, e) = (code.clone(), email.clone());
                            move |_, _, cx| {
                                let (code, email) = (f.read(cx).text().to_string(), e.read(cx).text().to_string());
                                if code.trim().is_empty() {
                                    return;
                                }
                                acct_write("Signing in", move |api| api.account_signin_finish(&email, &code).map(drop), None, cx);
                            }
                        });
                        let go = if busy { go.disabled() } else { go };
                        card = card.child(row("acct-code", "Code").flush().sub("The six digits the server emailed you").right(acct_field_right(code, go.into_any_element(), cx)).last(error.is_none()));
                    }
                }
                card = card.child(div().debug_selector(|| "acct-cancel-row".into()).px(u(super::ui::ROW_PAD)).py(u(sp_5)).flex().justify_end().child(cancel));
            }
        }
    }
    if let Some(why) = error {
        card = card.child(acct_error(&why, &t));
    }
    card
}

/// Scenes: the card's read lands as `status` ("signed in" or out), `sent` says a code is out.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_acct(status: nova_data::serde_json::Value, sent: bool) {
    let s: nova_data::seq_shell::account::AccountStatus = nova_data::serde_json::from_value(status).expect("a staged status parses");
    ACCT_STAGE.with(|m| *m.borrow_mut() = Some((s, sent)));
}

thread_local! {
    /// Scenes: what `acct` answers with no back end (a staged status, or the signed-out form).
    static ACCT_STAGE: std::cell::RefCell<Option<(nova_data::seq_shell::account::AccountStatus, bool)>> = const { std::cell::RefCell::new(None) };
}

/// The staged status into the card's state, on the sample only (no back end to read).
fn acct_staged(cx: &mut App) {
    let staged = ACCT_STAGE.with(|m| m.borrow().clone());
    if let Some((s, sent)) = staged {
        let a = cx.default_global::<Acct>();
        if a.status.is_none() {
            (a.status, a.sent) = (Some(s), sent.then(|| "sam@naid.dev".to_string()));
        }
    }
}

/// What Import everything says it did, from the counts it added.
pub fn import_words(tools: usize, skills: usize) -> String {
    let n = |k: usize, one: &str, many: &str| if k == 1 { format!("1 {one}") } else { format!("{k} {many}") };
    match (tools, skills) {
        (0, 0) => "Nothing new to import".into(),
        (t, 0) => format!("Imported {}", n(t, "tool", "tools")),
        (0, s) => format!("Imported {}", n(s, "skill", "skills")),
        (t, s) => format!("Imported {} and {}", n(t, "tool", "tools"), n(s, "skill", "skills")),
    }
}

/// Import everything in one click: on the person's data the tools found in Claude Code's, Codex's
/// and Cursor's own config files and the skills other agents keep in the home folder, through the core's import; in
/// the sample every history not imported yet. One line says what came in.
pub fn import_all(_: &gpui::ClickEvent, w: &mut Window, cx: &mut App) {
    // One import at a time (PR 994 review), whichever button began it (this page's or the first New thread's row): a
    // second one would find nothing new and say so over the first one's line.
    if ui(cx).import_run == super::state::ImportRun::Running {
        return;
    }
    // 1039: the sample has no agent's files to read, and says so instead of pretending to import.
    let Some((api, home)) = ui(cx).real.as_ref().map(|r| (r.api.clone(), r.home.clone())) else {
        return update(w, cx, |s| (s.import_line, s.import_report) = (Some(SAMPLE_IMPORT.into()), Vec::new()));
    };
    update(w, cx, |s| (s.import_line, s.import_run, s.import_report, s.import_came) = (Some("Importing".into()), super::state::ImportRun::Running, Vec::new(), Vec::new()));
    let (folder, data_dir) = (super::setup::folder(cx), nova_data::data_dir(cx).unwrap_or_else(std::env::temp_dir));
    // Each step's "Reading Codex: 2 of 4" and then the result come through one channel, so they show in order; the
    // result carries whether it worked and what came in.
    type Came = Vec<(&'static str, usize, &'static str)>;
    let (tx, rx) = nova_data::async_channel::unbounded::<(String, Option<bool>, Vec<(&'static str, String)>, Came)>();
    let step = tx.clone();
    drop(nova_data::seq_shell::rt::spawn(async move {
        let say = move |l| drop(step.try_send((l, None, Vec::new(), Vec::new())));
        let looked = home.clone();
        let found = match super::real::import_found(api.clone(), &say).await {
            // 836: then each agent's past sessions, as read-only threads.
            Ok(setup) => super::real::import_sessions(api.clone(), home.clone(), say.clone()).await.map(|s| (setup, s)),
            Err(e) => Err(e),
        };
        // Memory comes in too: then each agent's memory notes and rules, into Memory.
        let mut memory = 0;
        if found.is_ok() {
            for name in ["Claude Code", "Codex"].into_iter().filter(|n| super::setup::has_memory(&home, n)) {
                say(format!("Reading {name}'s memory"));
                let (api, home, folder, data_dir) = (api.clone(), home.clone(), folder.clone(), data_dir.clone());
                let got = nova_data::seq_shell::rt::spawn_blocking(move || {
                    let s = api.store.lock().unwrap_or_else(|p| p.into_inner());
                    super::setup::bring_memory(&s, &data_dir, &home, folder.as_deref(), name)
                })
                .await;
                memory += got.ok().and_then(Result::ok).unwrap_or(0) as usize;
            }
        }
        let (end, came) = match found {
            // 852: an import that left a skill (or a session) out is not one that worked: it is not stored as done, and
            // stays offered.
            Ok(((tools, skills, failed), s)) => {
                let line = super::real::import_said(tools, skills, &failed, s.added, s.failed);
                let came: Came = [("Tools", tools, "tools"), ("Skills", skills, "skills"), ("Threads", s.added, ""), ("Memory", memory, "memory")].into_iter().filter(|c| c.1 > 0).collect();
                ((with_memory(line, memory), Some(failed.is_empty() && s.failed == 0)), came)
            }
            Err(e) => ((format!("Could not import: {e}"), Some(false)), Vec::new()),
        };
        // 1039: what it looked at and found, per agent, so "Nothing new to import" is never a mystery.
        let env = |a| std::env::var_os(nova_data::sequence_core::setup_import::apply::home_var(a)).map(std::path::PathBuf::from);
        let report = import_report(&looked, &super::real::import_sources(&looked), env);
        let _ = tx.send((end.0, end.1, report, came)).await;
    }));
    cx.spawn(async move |cx| {
        while let Ok((line, end, report, came)) = rx.recv().await {
            cx.update(|cx| match end {
                None => super::state::show_import_line(line, cx),
                Some(worked) => {
                    let u = cx.global_mut::<super::state::Ui>();
                    (u.import_report, u.import_came) = (report, came);
                    super::state::end_import(line, worked, cx)
                }
            });
        }
    })
    .detach();
}

/// A kind that came in, as its row says it.
pub fn came_said(what: &str, n: usize) -> String {
    let (one, many) = match what {
        "Threads" => ("session", "sessions"),
        "Memory" => ("memory note", "memory notes"),
        "Skills" => ("skill", "skills"),
        _ => ("tool", "tools"),
    };
    // Each kind names where it lives, so memory is easy to find. Skills is a tab of the Customise sheet; Memory
    // is a view of Home, named as Tools is.
    let at = if what == "Skills" { format!("{} > {what}", crate::pages::customize::TITLE) } else { what.to_string() };
    format!("{n} {} in {at}", if n == 1 { one } else { many })
}

/// The import's line with the memory that came in: "Imported 3 sessions; 4 memory notes into Memory".
pub fn with_memory(line: String, memory: usize) -> String {
    let notes = if memory == 1 { "1 memory note".to_string() } else { format!("{memory} memory notes") };
    match memory {
        0 => line,
        _ if line == "Nothing new to import" => format!("Imported {notes} into Memory"),
        _ => format!("{line}; {notes} into Memory"),
    }
}

/// What Import everything says on the sample (1039): no agent's files are read there.
pub const SAMPLE_IMPORT: &str = "Sample data: import needs your real profile";

/// What Import everything looked at and found (1039): one line per agent, its sessions folder (under `set`, what the
/// agent's own environment variable names, else `home`) with the count, even 0, and its tools file, found or not.
pub fn import_report(
    home: &std::path::Path,
    sources: &[super::real::ImportSource],
    set: impl Fn(nova_data::sequence_core::setup_import::Source) -> Option<std::path::PathBuf>,
) -> Vec<(&'static str, String)> {
    use nova_data::sequence_core::history_import::session_count;
    use nova_data::sequence_core::setup_import::{apply::{parse_source, source_root}, Source};
    let short = |p: &std::path::Path| match p.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/")),
        // Outside home only the last two parts show (1068): the full path can name the person or their machine.
        Err(_) => {
            let tail: Vec<_> = p.components().rev().take(2).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            format!("\u{2026}/{}", tail.into_iter().rev().collect::<Vec<_>>().join("/"))
        }
    };
    // Found means a file this person can open (1068): a folder in its place or a locked file is "not readable". Only
    // the metadata and an open are checked; the contents are never read here.
    let state = |p: &std::path::Path| match std::fs::metadata(p) {
        Err(_) => "not found",
        Ok(m) if m.is_file() && std::fs::File::open(p).is_ok() => "found",
        Ok(_) => "not readable",
    };
    let report = |s: &super::real::ImportSource| {
        let tools = format!("{} {}", short(&s.path), state(&s.path));
        let Some(a) = parse_source(s.id) else { return format!("{}: {tools}", s.label) };
        let root = source_root(a, home, set(a).as_deref());
        let dir = root.join(if a == Source::Claude { "projects" } else { "sessions" });
        format!("{}: found {} in {}; {tools}", s.label, super::real::sessions_words(session_count(a, &root)), short(&dir))
    };
    sources.iter().map(|s| (s.id, report(s))).collect()
}

/// What Import everything would bring in (770): the agents whose own files Import reads that are on this computer (on
/// the sample, the histories not imported yet).
pub fn importable(cx: &mut App) -> Vec<&'static str> {
    let u = ui(cx);
    let read = |name: &str| nova_data::seq_shell::mcp_import::SOURCES.iter().any(|s| s.label() == name);
    match &u.real {
        Some(r) => super::real::import_sources(&r.home).into_iter().filter(|s| s.found).map(|s| s.label).collect(),
        None => data::HISTORY.iter().zip(&u.imported).filter(|(h, done)| !**done && read(h.1)).map(|(h, _)| h.1).collect(),
    }
}

/// Each agent's past sessions (836), counted once a page opens on the background executor: listing thousands of
/// transcripts must not hold a frame. `None` while the count runs.
fn session_counts(cx: &mut App) -> Option<Vec<(&'static str, &'static str, usize)>> {
    let u = ui(cx);
    if u.sessions.is_some() || u.counting {
        return u.sessions.clone();
    }
    let home = u.real.as_ref()?.home.clone();
    cx.global_mut::<super::state::Ui>().counting = true;
    let task = cx.background_executor().spawn(async move { super::real::session_counts(&home) });
    cx.spawn(async move |cx| {
        let found = task.await;
        cx.update(|cx| {
            let u = cx.global_mut::<super::state::Ui>();
            (u.sessions, u.counting) = (Some(found), false);
            cx.refresh_windows();
        });
    })
    .detach();
    None
}

/// The scenes' Import page (836), on sample rows only, so no folder of this computer is read: `import/idle` is the page
/// before anything came in, `import/done` right after Import everything. Any other sample page drops the staging.
fn stage_import(arg: &str, cx: &mut App) {
    use super::real::{import_said, ImportSource};
    use super::state::ImportRun;
    let staged = matches!(arg, "idle" | "done" | "running");
    let source = |id, label, file: &str, found| ImportSource { id, label, path: format!("/Users/sam/{file}").into(), found };
    let sessions = vec![("claude", "Claude Code", 214), ("codex", "Codex", 96)];
    let u = cx.global_mut::<super::state::Ui>();
    if staged {
        let came: usize = sessions.iter().map(|s| s.2).sum();
        (u.import_run, u.import_line, u.import_came) = match arg {
            "done" => (ImportRun::Done, Some(import_said(2, 3, &[], came, 0).into()), vec![("Threads", came, ""), ("Memory", 12, "memory"), ("Skills", 3, "skills"), ("Tools", 2, "tools")]),
            "running" => (ImportRun::Running, Some(super::real::session_step("Claude Code", 120, 214).into()), Vec::new()),
            _ => (ImportRun::Idle, None, Vec::new()),
        };
    }
    u.sources = staged.then(|| vec![source("claude", "Claude Code", ".claude.json", true), source("codex", "Codex", ".codex/config.toml", true), source("cursor", "Cursor", ".cursor/mcp.json", false)]);
    u.sessions = staged.then_some(sessions);
}

/// The Import page's result line's height (836): shorter than a row, so it reads as the card's foot.
pub const IMPORT_LINE_H: f32 = 36.;

/// Whether Import everything has something new to bring in (836): an agent's file is found and no import has worked
/// yet. Otherwise the button is the quiet one (still there to look again).
pub fn import_new(sources: &[super::real::ImportSource], cx: &mut App) -> bool {
    let u = ui(cx);
    sources.iter().any(|s| s.found) && !u.import_done && u.import_run != super::state::ImportRun::Done
}

/// The drop zone leads with the painted files tile.
pub const DROP_TILE: f32 = 32.0;

/// The Import page (off the rail since the System group folded into General; General carries its first card and a
/// row to this page): its cards under their own title.
pub fn import(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    let mut cards = import_cards_in(arg, None, false, window, cx).into_iter();
    let first = cards.next().unwrap_or_else(div);
    // Import everything stands in the page's head, with no label of its own.
    let all = import_all_button(arg, cx).into_any_element();
    // A repository from the GitHub sign-in comes in here too, beside the agents' setups: one way in for every import.
    let github = gap(super::ui::CARD_GAP, super::github_import::card(window, cx));
    // And the person's mail, into their own memory.
    let gmail = gap(super::ui::CARD_GAP, super::gmail_import::card(window, cx));
    column("Import", Some(all), cx).child(super::ui::lead(first)).child(github).child(gmail).children(cards.map(|c| gap(super::ui::CARD_GAP, c)))
}

/// [`import`]'s cards with `more` as the setup card's last row, under its own head and button (General's card).
pub fn import_cards_with(arg: &str, more: Option<AnyElement>, window: &mut Window, cx: &mut App) -> Vec<Div> {
    import_cards_in(arg, more, true, window, cx)
}

/// Where Import reads: each agent's own file, found or not (on the person's data; the staged sample's otherwise).
fn import_sources_now(arg: &str, cx: &mut App) -> Vec<super::real::ImportSource> {
    if ui(cx).real.is_none() {
        stage_import(arg, cx);
    }
    ui(cx).sources.clone().or_else(|| ui(cx).real.as_ref().map(|r| super::real::import_sources(&r.home))).unwrap_or_default()
}

/// Import everything: the strong button while something new waits, the quiet one after; while it runs, quiet and
/// still (`import-all-busy`): the card under it says the step.
fn import_all_button(arg: &str, cx: &mut App) -> Div {
    let sources = import_sources_now(arg, cx);
    let running = ui(cx).import_run == super::state::ImportRun::Running;
    let all = if import_new(&sources, cx) && !running { Button::primary("import-all", "Import everything") } else { Button::secondary("import-all", "Import everything") };
    let all = if running { div().debug_selector(|| "import-all-busy".into()).child(all.disabled()) } else { div().child(all.on_click(import_all)) };
    div().debug_selector(|| "import-all".into()).child(all)
}

/// Import's cards: what it found and brought in (headed with its button on General, plain under the Import page's
/// head), the agents' histories, and a file's drop zone.
fn import_cards_in(arg: &str, more: Option<AnyElement>, headed: bool, window: &mut Window, cx: &mut App) -> Vec<Div> {
    let _t = cx.theme().clone();
    let sources = import_sources_now(arg, cx);
    let line = ui(cx).import_line.clone();
    // Once it worked, the rows below say what came in; no line says it too (minimal friction).
    let line = line.filter(|_| ui(cx).import_run != super::state::ImportRun::Done || ui(cx).import_came.is_empty());
    let empty = more.is_none() && sources.is_empty() && line.is_none() && ui(cx).import_came.is_empty() && ui(cx).import_report.is_empty();
    let head = |cx: &mut App| super::ui::section_head("Bring in your setup", Some(import_all_button(arg, cx).into_any_element()), cx).mb(u(super::ui::SECTION_HEAD_GAP));
    // Nothing found, nothing run: no empty card (General keeps the head and its button).
    if empty {
        let head = headed.then(|| head(cx));
        return [head, history_card(cx), Some(import_drop(cx))].into_iter().flatten().collect();
    }
    let mut one = if headed { open_section("Bring in your setup", Some(import_all_button(arg, cx).into_any_element()), cx) } else { super::ui::group_card("import-card", cx) };
    for (i, s) in sources.iter().enumerate() {
        let (id, found) = (s.id, s.found);
        one = one.child(
            row(ElementId::Name(format!("import-source-{id}").into()), s.label).flush()
                // Each source leads with its agent's own mark, as the history rows below do.
                .lead(brand(nova_kit::logos::key(s.label).unwrap_or(id), 18., cx), 15., 44.)
                .role(Role::BODY)
                .sub(s.path.display().to_string())
                .height(56.)
                .right(div().debug_selector(move || format!("import-source-{id}-{}", if found { "found" } else { "missing" })).child(meta(if s.found { "Found" } else { "Not found" }, cx)))
                .last(i + 1 == sources.len() && line.is_none()),
        );
    }
    if let Some(l) = line {
        // The result, not a source: a quiet line under the rows at their text inset; while it runs, with the working mark.
        let said = if ui(cx).import_run == super::state::ImportRun::Running { super::ui::busy("import-line", l, window, cx) } else { meta(l, cx) };
        one = one.child(div().debug_selector(|| "import-line".into()).h(u(IMPORT_LINE_H)).px(u(super::ui::ROW_PAD)).flex().items_center().child(said));
    }
    // Where each section and the memory went: each kind that came in, and where it lives.
    for (what, n, slug) in ui(cx).import_came.clone() {
        let key = what.to_ascii_lowercase();
        let (sel, osel) = (format!("import-came-{key}"), format!("import-came-{key}-open"));
        let r = row(ElementId::Name(sel.clone().into()), came_said(what, n)).flush().role(Role::BODY);
        let r = if slug.is_empty() {
            r.right(meta("In the sidebar", cx))
        } else {
            let open = Button::setting(ElementId::Name(osel.clone().into()), format!("Open {what}"), nova_kit::controls::ButtonKind::Secondary).on_click(go(slug));
            r.right(div().debug_selector(move || osel).child(open))
        };
        one = one.child(div().debug_selector(move || sel).child(r));
    }
    // 1039: under the result, what each agent's files held.
    for (id, l) in ui(cx).import_report.clone() {
        // 1068: a long line ends in an ellipsis inside the row, as the account rows' lines do.
        let clip = nova_kit::typeface::clip_line(meta(l, cx), 0.).w_auto().flex_shrink(1.).min_w_0().debug_selector(move || format!("import-report-{id}-clip"));
        one = one.child(div().debug_selector(move || format!("import-report-{id}")).h(u(IMPORT_LINE_H)).px(u(super::ui::ROW_PAD)).flex().items_center().child(clip));
    }
    [Some(one.children(more)), history_card(cx), Some(import_drop(cx))].into_iter().flatten().collect()
}

/// Import's file card: drop an export.
fn import_drop(cx: &mut App) -> Div {
    let t = cx.theme().clone();
    open_section("From a file", None, cx).child(
        div().p(u(14.)).child(
            div()
                .id("dropzone")
                .h(u(120.))
                .rounded(u(nova_kit::units::radius::CARD))
                .border(u(1.))
                .border_dashed()
                .border_color(t.border_control)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(nova_kit::icons::tool_tile("folder", DROP_TILE).debug_selector(|| "dropzone-tile".into()))
                .child(label("Drop an export here", Role::BODY, t.text2).mt(u(12.)))
                .child(meta(".zip, .json, .md", cx).mt(u(8.))),
        ),
    )
}

/// The workspace's members: the sample's, or the person and the people in their first workspace.
pub(super) fn members(cx: &mut App) -> Vec<data::Member> {
    let Some(r) = ui(cx).real.as_ref() else { return data::members() };
    let others = r.lists.members.clone();
    let mut out: Vec<data::Member> = data::members().into_iter().take(1).collect();
    for (name, role) in others {
        let initials: String = name.split_whitespace().filter_map(|p| p.chars().next()).take(2).collect::<String>().to_uppercase();
        let role = if role.as_ref() == "Admin" { "Admin" } else { "Member" };
        let fill = nova_kit::marks::palette::swatch((nova_kit::marks::palette::hash(&name) % 10) as usize).fill;
        out.push(data::Member { email: "".into(), initials: initials.into(), fill, name, role });
    }
    out
}


/// The devices card on Access (603): the icon centres on Members' 24 avatar column (14..38) and the
/// name starts at its 48, so the two cards read as one list; every presence dot names its state.
pub fn devices_rows(card: Div, cx: &mut App) -> Div {
    let list = ui(cx).devices();
    let n = list.len();
    let mut card = card;
    for (i, d) in list.into_iter().enumerate() {
        let status = if d.online { StatusMark::ok(format!("device-{i}-status"), "Online") } else { StatusMark::neutral(format!("device-{i}-status"), "Offline") };
        card = card.child(
            row(ElementId::Name(format!("device-{i}").into()), d.name).flush()
                .lead(brand(d.kind, 16., cx), 18., 48.)
                .role(Role::BODY)
                .detail_at(super::ui::DETAIL_X, d.line)
                .right(status)
                // A device is managed on Settings > Devices: the row goes there (no menu of its own here).
                .on_click(go("devices"))
                .last(i + 1 == n),
        );
    }
    card
}

/// The invite links still waiting for someone, as (link, code): the first workspace's open links in the store, or the
/// sample's (whose code is the link itself).
pub fn invited(cx: &mut App) -> Vec<(SharedString, SharedString)> {
    let Some(r) = ui(cx).real.as_ref() else { return ui(cx).invites.iter().map(|l| (l.clone(), l.clone())).collect() };
    let Some(ws) = r.lists.workspaces.first().map(|w| w.id.to_string()) else { return Vec::new() };
    let links = r.api.workspace_links(ws).unwrap_or_default();
    let word = |l: &nova_data::serde_json::Value, k: &str| l[k].as_str().map(|u| SharedString::from(u.to_string()));
    links.iter().filter(|l| l["state"] == "open").filter_map(|l| Some((word(l, "url")?, word(l, "code")?))).collect()
}

/// Cancel on a waiting link: the core closes it for good (`workspace_link_revoke`), so the code admits nobody, and the
/// row leaves Members.
pub fn cancel_invite(code: &SharedString, w: &mut Window, cx: &mut App) {
    let Some(r) = ui(cx).real.as_ref() else {
        let gone = code.clone();
        nova_kit::overlays::toast(nova_kit::overlays::Toast::done("Invite link cancelled".to_string()), cx);
        return update(w, cx, |s| s.invites.retain(|l| *l != gone));
    };
    let (api, ws) = (r.api.clone(), r.lists.workspaces.first().map(|w| w.id.to_string()));
    let Some(ws) = ws else { return };
    match api.workspace_link_revoke(ws, "me".into(), code.to_string()) {
        Ok(true) => nova_kit::overlays::toast(nova_kit::overlays::Toast::done("Invite link cancelled".to_string()), cx),
        Ok(false) => nova_kit::overlays::toast(nova_kit::overlays::Toast::done("That link was already closed".to_string()), cx),
        Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(if e.contains("not_allowed") { "Only the people who manage this workspace can cancel its links.".to_string() } else { nova_data::plain_error(&e).0 }), cx),
    }
    w.refresh();
}

fn copy(text: &str, done: &str, cx: &mut App) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_string()));
    nova_kit::overlays::toast(nova_kit::overlays::Toast::done(done.to_string()), cx);
}

/// T43 (Invite did nothing): Invite makes a one-person join link through the core
/// (`workspace_link_create`), copies it, and the link waits in Members as Invited until someone joins with it.
fn invite(_: &gpui::ClickEvent, w: &mut Window, cx: &mut App) {
    let Some(r) = ui(cx).real.as_ref() else {
        let link = format!("{}sample-{}", nova_data::sequence_core::members::JOIN_URL, ui(cx).invites.len() + 1);
        copy(&link, "Invite link copied", cx);
        return update(w, cx, |s| s.invites.push(link.into()));
    };
    let (api, ws) = (r.api.clone(), r.lists.workspaces.first().map(|w| w.id.to_string()));
    let Some(ws) = ws else { return nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Make a workspace first".to_string()), cx) };
    // Personal is never shared (the core refuses it): say so, and offer what brings a person in, Add friend.
    if api.store.lock().ok().and_then(|s| s.workspace(&ws).ok().flatten()).is_some_and(|w| w.personal) {
        let toast = nova_kit::overlays::Toast::info(PERSONAL_INVITE).action(super::people::ADD_FRIEND, Some("plus"), super::people::add_friend);
        return nova_kit::overlays::toast(toast, cx);
    }
    match api.workspace_link_create(ws, "me".into(), Some(1), None) {
        Ok(l) => copy(l["url"].as_str().unwrap_or_default(), "Invite link copied", cx),
        Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e), cx),
    }
    w.refresh();
}

/// Invite on Personal: why there is no link, and what to do instead (its toast's action is Add friend).
pub const PERSONAL_INVITE: &str = "Personal is just yours, so it has no invite link. Add a friend to message them or bring them into a chat.";

/// The Members search field's key.
pub const MEMBER_SEARCH: &str = "members";

pub fn access(window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let filter = ui(cx).members;
    let invite = div().debug_selector(|| "invite".into()).child(Button::setting("invite", "Invite", nova_kit::controls::ButtonKind::Secondary).icon("plus").on_click(invite));
    let all = members(cx);
    let count = all.len();
    let filters = Segmented::filter("members-filter", ["All", "Admins", "Invited"], filter)
        .on_change(|i, w, cx| update(w, cx, |s| s.members = i));
    // The page's title says Members and carries Invite (603). The people are the
    // same group card as Devices under it, and its first line says the count once, where the faces start.
    let mut members = open_section("People", None, cx)
        .child(
            row("members-summary", if count == 1 { "Just you".to_string() } else { format!("{count} members") }).flush()
                .title_color(t.text2)
                .right(filters),
        )
        .child(div().px(u(super::ui::ROW_PAD)).pb(u(8.)).child(search_input(MEMBER_SEARCH, "Search members", cx).h(u(33.))));
    // The search words narrow the list by a member's name, email or role; a waiting link answers to "invite".
    let q = search_query(MEMBER_SEARCH, cx);
    let shown: Vec<data::Member> = all
        .into_iter()
        .filter(|m| match filter {
            1 => m.role == "Owner" || m.role == "Admin",
            2 => false,
            _ => true,
        })
        .filter(|m| search_matches(&q, &[m.name.as_ref(), m.email.as_ref(), m.role]))
        .collect();
    let links: Vec<_> = if filter == 1 { Vec::new() } else { invited(cx).into_iter().filter(|(link, _)| search_matches(&q, &["Invite link invited", link.as_ref()])).collect() };
    let n = shown.len() + links.len();
    // One role column, as wide as its longest word.
    let role_w = super::ui::text_w("Member", Role::SECONDARY, window) + 34.0;
    for (i, m) in shown.into_iter().enumerate() {
        // A role is words, not a select: the core has no call that changes one (a person is removed and invited again
        // with the other role), and a select that writes nothing would say otherwise.
        let right: AnyElement = div().debug_selector(move || format!("member-role-{i}")).w(u(role_w)).pl(u(10.)).flex().items_center().child(meta(m.role, cx)).into_any_element();
        members = members.child(
            row(ElementId::Name(format!("member-{i}").into()), m.name).flush()
                .lead(avatar(m.initials, 24., m.fill), 0., 34.)
                .role(Role::BODY)
                .col(super::ui::DETAIL_X, meta(m.email, cx))
                .right(right)
                .height(40.)
                .last(i + 1 == n),
        );
    }
    let first = n - links.len();
    for (i, (link, code)) in links.into_iter().enumerate() {
        let copy_id = ElementId::Name(format!("copy-invite-{i}").into());
        let text = link.clone();
        let cancel = Button::quiet_text(ElementId::Name(format!("cancel-invite-{i}").into()), "Cancel").on_click(move |_, w, cx| cancel_invite(&code, w, cx));
        let right = div()
            .flex()
            .items_center()
            .gap(u(12.))
            .child(meta("Invited", cx))
            .child(div().debug_selector(move || format!("cancel-invite-{i}")).flex_none().child(cancel))
            .child(Button::setting(copy_id, "Copy", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| copy(&text, "Invite link copied", cx)));
        members = members.child(
            row(ElementId::Name(format!("invited-{i}").into()), "Invite link").flush()
                .lead(icon("link", 14., t.text2), 5., 34.)
                .role(Role::BODY)
                .col(super::ui::DETAIL_X, label(link, Role::META, t.text3).whitespace_nowrap().text_ellipsis())
                .right(div().debug_selector(move || format!("invited-{i}")).child(right))
                .height(40.)
                .last(first + i + 1 == n),
        );
    }
    // An empty filter is empty; only a search that found nobody says so (minimal friction).
    if n == 0 && !q.is_empty() {
        members = members.child(div().debug_selector(|| "members-none".into()).child(row("members-none", "No members match").flush().title_color(t.text3).last(true)));
    }
    let add_device = div()
        .debug_selector(|| "add-device".into())
        .child(Button::setting("add-device", "Add a device", nova_kit::controls::ButtonKind::Secondary).icon("plus").on_click(go("devices")));
    let devices = devices_rows(open_section("Devices", Some(add_device.into_any_element()), cx), cx);
    column("Members", Some(invite.into_any_element()), cx).child(super::ui::lead(members)).child(gap(super::ui::CARD_GAP, devices))
}

/// The signed-out row's second line: what signing in adds, with no hedge in front (orchestrator, Nov 23: cut "Optional.").
pub const SIGN_IN_NOTE: &str = "Sign in to add your other computers without pairing codes";
/// The server step's line: what the server is and what signing in to it does, so the person
/// knows what they sign in to.
pub const SERVER_NOTE: &str = "The address your team's admin gave you. Signing in there links your computers by email, with no pairing codes.";

#[cfg(test)]
mod tests {
    use super::*;

    /// Nov 23: the signed-out line says what signing in adds and nothing before it.
    #[test]
    fn the_sign_in_line_is_what_it_adds() {
        assert!(!SIGN_IN_NOTE.starts_with("Optional"), "{SIGN_IN_NOTE}");
        assert!(SIGN_IN_NOTE.starts_with("Sign in to"), "{SIGN_IN_NOTE}");
    }

    /// Members > Invite on a person's data with Personal alone toasted the core's refusal as
    /// JSON (`{"code":"not_allowed","detail":"Personal cannot be shared"}`): Invite took the first workspace, which is
    /// Personal, and Personal is never shared. Now Invite says why in a sentence and offers the way that works, Add
    /// friend; the core is not asked, so no link is made.
    #[gpui::test]
    fn invite_on_personal_says_why_and_offers_add_friend(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("access-invite-personal");
        let api = booted.api.clone();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("access".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(900.)));
        vcx.run_until_parked();
        let ws = api.workspaces_list(None).unwrap();
        assert!(ws.len() == 1 && ws[0].personal, "the specimen is Personal alone: {:?}", ws.iter().map(|w| &w.name).collect::<Vec<_>>());
        let at = vcx.debug_bounds("invite").expect("Members carries Invite");
        vcx.simulate_click(at.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        let toasts = vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts());
        assert_eq!(toasts.iter().map(|t| t.to_string()).collect::<Vec<_>>(), [PERSONAL_INVITE.to_string()]);
        assert!(api.workspace_links(ws[0].id.clone()).unwrap_or_default().is_empty(), "no link was made");
        assert!(vcx.debug_bounds("toast-1-action").is_some(), "the toast offers Add friend");
    }

    fn open(cx: &mut gpui::TestAppContext) -> &mut gpui::VisualTestContext {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("account".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        cx
    }

    fn start(cx: &mut gpui::VisualTestContext) {
        cx.update(|w, cx| {
            cx.default_global::<Acct>().started = true;
            w.refresh();
        });
        cx.run_until_parked();
    }

    /// Signed out: one Sign in button and nothing else (as easy as a GitHub sign-in); pressed with no server
    /// set, the server step comes first and the email waits for it; Cancel goes back to the one button.
    #[gpui::test]
    fn signed_out_is_one_button_then_one_step_at_a_time(cx: &mut gpui::TestAppContext) {
        stage_acct(nova_data::serde_json::json!({"signed_in": false, "bound": false, "machines": []}), false);
        let cx = open(cx);
        assert!(cx.debug_bounds("acct-out").is_some(), "one Sign in button");
        assert!(cx.debug_bounds("acct-server").is_none() && cx.debug_bounds("acct-email").is_none(), "no form until it is pressed");
        start(cx);
        assert!(cx.debug_bounds("acct-server").is_some() && cx.debug_bounds("acct-out").is_none(), "no server yet: that step first");
        assert!(cx.debug_bounds("acct-email").is_none(), "the email waits for the server");
        cx.update(|w, cx| {
            cx.default_global::<Acct>().started = false;
            w.refresh();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("acct-out").is_some());
    }

    /// The server step did not say what the person was signing into, so the screen read as broken. The server
    /// step says what the account is and why, its field takes the row's width (the address showed cut), and Cancel
    /// sits beside Continue inside the card instead of alone past its edge.
    #[gpui::test]
    fn the_server_step_says_what_it_is_and_fits_its_card(cx: &mut gpui::TestAppContext) {
        stage_acct(nova_data::serde_json::json!({"signed_in": false, "bound": false, "machines": []}), false);
        let cx = open(cx);
        start(cx);
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
        let (field, set, cancel, row) = (b(cx, "acct-server-field"), b(cx, "acct-server-set"), b(cx, "acct-cancel"), b(cx, "acct-server"));
        assert!(SERVER_NOTE.contains("computers"), "the step says what signing in does: {SERVER_NOTE}");
        assert!(f32::from(field.size.width) >= 320., "the address has room: {}", f32::from(field.size.width));
        assert!((cancel.center().y - set.center().y).abs() < gpui::px(1.), "Cancel stands beside Continue");
        assert!(cancel.right() <= row.right() - gpui::px(crate::pages::settings::ui::ROW_PAD - 1.), "Cancel keeps the rows' inset: {cancel:?} in {row:?}");
        assert_eq!(field.left(), b(cx, "acct-server-title").left(), "the field starts at the words' edge");
    }

    /// Import said only "importing": no working mark, and nothing said what came in or where it lives (memory
    /// included). While Import runs its line has the working mark; once it
    /// ends, each kind that came in is a row with its count and a link to where it lives.
    #[gpui::test]
    fn import_shows_it_works_then_where_each_thing_went(cx: &mut gpui::TestAppContext) {
        use super::super::state::{ImportRun, Ui};
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("import".into()), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(1400.)));
        cx.run_until_parked();
        cx.update(|w, cx| {
            let u = cx.global_mut::<Ui>();
            (u.import_run, u.import_line) = (ImportRun::Running, Some("Reading Codex: 2 of 4".into()));
            w.refresh();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("import-line-busy").is_some(), "running: the working mark beside the step");
        cx.update(|w, cx| {
            let u = cx.global_mut::<Ui>();
            (u.import_run, u.import_line) = (ImportRun::Done, Some("Imported 2 sessions".into()));
            u.import_came = vec![("Threads", 2, ""), ("Memory", 3, "memory")];
            w.refresh();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("import-line-busy").is_none(), "done: no working mark");
        assert!(cx.debug_bounds("import-came-threads").is_some() && cx.debug_bounds("import-came-memory").is_some(), "each kind that came in");
        let open = cx.debug_bounds("import-came-memory-open").expect("a link to Memory");
        assert!(f32::from(open.bottom()) <= 1400., "the link is on screen: {open:?}");
        cx.simulate_click(open.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        // Contract change (people manage memory from Home, beside Docs and Usage): Memory is a view of Home's switch,
        // so the link opens it there (it was a Settings page beside Pilots).
        assert!(cx.debug_bounds("customize-sheet").is_none(), "not the Customize sheet");
        assert!(cx.debug_bounds("memory-part").is_some(), "it opens Memory: {open:?}");
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), nova_shell::sidebar::memory(), "Memory");
    }

    /// Import lights its own rail row, not General's; with nothing found and nothing running, "Bring in your setup"
    /// draws no empty card under its head; while it runs, the card holds the step.
    #[gpui::test]
    fn import_lights_its_rail_row_and_draws_no_empty_card(cx: &mut gpui::TestAppContext) {
        use super::super::state::{ImportRun, Ui};
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("import".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let lit = cx.debug_bounds("settings-nav-selected").expect("a lit rail row");
        let import = cx.debug_bounds("settings-nav-import-label").expect("Import on the rail");
        assert!(lit.contains(&import.center()), "Import is lit: {lit:?} {import:?}");
        assert!(cx.debug_bounds("import-card").is_none(), "no empty card while nothing is found or running");
        // Contract change: "Bring in your setup" alone with a button and empty space under it read odd, so Import
        // everything sits in the page header and that label is gone.
        let head = cx.debug_bounds("settings-title-row").expect("the page's title row");
        let all = cx.debug_bounds("import-all").expect("Import everything");
        assert!(head.contains(&all.center()), "Import everything stands in the page's head: {all:?} in {head:?}");
        assert!(cx.debug_bounds("section-head-Bring in your setup").is_none(), "no label of its own");
        cx.update(|w, cx| {
            let u = cx.global_mut::<Ui>();
            (u.import_run, u.import_line) = (ImportRun::Running, Some(super::super::real::session_step("Claude Code", 120, 214).into()));
            w.refresh();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("import-card").is_some() && cx.debug_bounds("import-line-busy").is_some(), "while it runs, the card holds the step");
    }

    /// The scenes' three Import moments: mid-import with the working mark
    /// and the count, done with each kind that came in and a way to it, and the button quiet while it runs. With the
    /// rows saying what came in, the summary line above them would say it twice (minimal friction).
    #[gpui::test]
    fn the_import_page_stages_running_and_done(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("import/running".into()), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(1400.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("import-line-busy").is_some(), "running: the working mark and the count");
        assert!(cx.debug_bounds("import-all-busy").is_some(), "running: Import everything is quiet while it works");
        assert!(cx.debug_bounds("import-came-threads").is_none(), "nothing came in yet");
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("import/done".into()), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(1400.)));
        cx.run_until_parked();
        for s in ["import-came-threads", "import-came-memory", "import-came-memory-open", "import-came-skills-open"] {
            assert!(cx.debug_bounds(s).is_some(), "done: {s}");
        }
        assert!(cx.debug_bounds("import-line").is_none(), "done: the rows say what came in, no line repeats it");
        assert!(cx.debug_bounds("import-all-busy").is_none(), "done: the button is back");
    }

    /// The step says the count and the agent; what came in says how many and where it lives.
    #[test]
    fn what_came_in_says_how_many_and_where() {
        assert_eq!(super::super::real::session_step("Claude Code", 120, 214), "Importing Claude Code, 120 of 214 sessions");
        assert_eq!(came_said("Threads", 214), "214 sessions in Threads");
        // Each kind says where it lives. Contract change: Memory left the
        // Customise sheet (its Open link lands on Memory, see the test above), so the row no longer sends the person to
        // the sheet for it; and the sheet is spelt the British way, as the app's copy is.
        assert_eq!(came_said("Memory", 12), "12 memory notes in Memory");
        assert_eq!(came_said("Memory", 1), "1 memory note in Memory");
        assert_eq!(came_said("Skills", 3), "3 skills in Customise > Skills");
        assert_eq!(came_said("Tools", 2), "2 tools in Tools");
    }

    /// Profile was hard to make sense of. As T3 Code's Account page: who you are
    /// with a large face, your connected accounts (GitHub and the providers) with Connect account, the computers on
    /// this account as one row to Devices, then the team account's sign-in.
    #[gpui::test]
    fn profile_says_who_you_are_and_what_is_linked(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("account".into()), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(1400.)));
        cx.run_until_parked();
        let face = cx.debug_bounds("account-me-lead").expect("your face");
        assert!(f32::from(face.size.width) >= 48., "a large face: {face:?}");
        assert!(cx.debug_bounds("section-head-Connected accounts").is_some(), "Connected accounts");
        assert!(cx.debug_bounds("profile-acct-github").is_some(), "GitHub");
        // Contract change: GitHub here is this computer's one GitHub sign-in, no longer Tools' connector as a dot (sign
        // in once, have a profile, and connect everything through there). The sample is signed out.
        assert!(cx.debug_bounds("profile-github-sign-in").is_some(), "signed out: Sign in");
        assert!(cx.debug_bounds("profile-acct-0").is_some(), "a provider account");
        assert!(cx.debug_bounds("profile-connect").is_some(), "Connect account");
        assert!(cx.debug_bounds("section-head-Team account").is_some(), "the team account's sign-in stays");
        let devices = cx.debug_bounds("profile-devices").expect("the computers on this account");
        cx.simulate_click(devices.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), nova_shell::Route::SettingsPage("devices".into()), "it opens Devices");
    }

    /// With a server set, Sign in opens the email step, and the server is a quiet line with Change.
    #[gpui::test]
    fn a_set_server_is_a_line_and_the_email_comes_first(cx: &mut gpui::TestAppContext) {
        stage_acct(nova_data::serde_json::json!({"url": "https://id.example.com", "signed_in": false, "bound": false, "machines": []}), false);
        let cx = open(cx);
        start(cx);
        assert!(cx.debug_bounds("acct-email").is_some());
        assert!(cx.debug_bounds("acct-server-change").is_some(), "the server is a line that can be changed");
        assert!(cx.debug_bounds("acct-code").is_none(), "the code waits for the email");
    }

    fn profile_at<'a>(arg: &str, cx: &'a mut gpui::TestAppContext) -> (gpui::Entity<crate::Nova>, &'a mut gpui::VisualTestContext) {
        cx.update(nova_kit::theme::init);
        let route = nova_shell::Route::SettingsPage(arg.to_string().into());
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(1400.)));
        cx.run_until_parked();
        (nova, cx)
    }

    fn redraw(cx: &mut gpui::VisualTestContext) {
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
    }

    fn press(cx: &mut gpui::VisualTestContext, sel: &'static str) {
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"));
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    /// GitHub's sign-in shows on Profile and nowhere else: Sign in shows the code with Copy code and open GitHub right
    /// under GitHub's row, which holds Cancel; Cancel goes back. Signed in, "@login" with Sign out, the GitHub name and
    /// picture to use, and the switch for being found by it, on by default. The scenes never reach GitHub.
    #[gpui::test]
    fn github_signs_in_on_profile_with_sign_out(cx: &mut gpui::TestAppContext) {
        let (_nova, cx) = profile_at("account", cx);
        press(cx, "profile-github-sign-in");
        let github = cx.debug_bounds("profile-acct-github-row").expect("GitHub's row");
        let code = cx.debug_bounds("profile-github-code").expect("the code");
        let open = cx.debug_bounds("profile-github-open").expect("Copy code and open GitHub");
        let cancel = cx.debug_bounds("profile-github-cancel").expect("Cancel");
        assert!(code.top() >= github.bottom() && open.top() >= github.bottom(), "the code comes right under GitHub");
        assert!(cancel.top() < github.bottom(), "Cancel sits on GitHub's row");
        assert!(cx.debug_bounds("profile-github-sign-in").is_none());
        press(cx, "profile-github-cancel");
        assert!(cx.debug_bounds("profile-github-code").is_none() && cx.debug_bounds("profile-github-sign-in").is_some(), "cancelled: Sign in");
        assert!(cx.debug_bounds("profile-github-findable").is_none(), "signed out: nothing to be found by");

        cx.update(|_, cx| super::super::github::set_sample_signed_in(true, cx));
        redraw(cx);
        assert!(cx.debug_bounds("profile-github-login").is_some() && cx.debug_bounds("profile-github-sign-out").is_some(), "signed in: @login and Sign out");
        assert!(cx.debug_bounds("profile-github-sign-in").is_none());
        assert!(cx.debug_bounds("profile-github-offer").is_some(), "the GitHub name and picture are offered");
        assert!(cx.debug_bounds("profile-github-findable-switch").is_some(), "{FINDABLE}");
        assert!(!cx.update(|_, cx| cx.default_global::<Gh>().sample_hidden), "on by default");
        press(cx, "profile-github-findable-switch");
        assert!(cx.update(|_, cx| cx.default_global::<Gh>().sample_hidden), "the switch turns it off");
        press(cx, "profile-github-sign-out");
        assert!(cx.debug_bounds("profile-github-sign-in").is_some() && cx.debug_bounds("profile-github-findable").is_none(), "signed out again");
    }

    /// GitHub's row says in one line, before the sign-in and while it waits, that signing in links this computer to
    /// the person's other computers on that account; signed in, the row has no such line.
    #[gpui::test]
    fn the_github_row_says_signing_in_links_this_computer(cx: &mut gpui::TestAppContext) {
        let (_nova, cx) = profile_at("account", cx);
        let line = |cx: &mut gpui::VisualTestContext| cx.debug_bounds("profile-acct-github-row-detail").is_some();
        assert!(line(cx), "signed out: {GITHUB_LINKS}");
        press(cx, "profile-github-sign-in");
        assert!(line(cx), "while GitHub waits");
        press(cx, "profile-github-cancel");
        cx.update(|_, cx| super::super::github::set_sample_signed_in(true, cx));
        redraw(cx);
        assert!(!line(cx), "signed in: no line");
    }

    /// Signing in to GitHub on Profile links this computer as the first run's sign-in does: once GitHub says yes, the
    /// peer node runs with the notice accepted, so the person's other computers on that account find it. Before, only
    /// the first run's sign-in started it; a computer signed in from Profile stayed off until Devices was opened.
    #[gpui::test]
    fn signing_in_on_profile_links_this_computer(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("profile-github-links");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
            super::super::github::sample_flow(true, cx);
        });
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("account".into()), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(1400.)));
        cx.run_until_parked();
        assert!(cx.update(|_, cx| nova_data::peers(cx)).is_none(), "control: no node before the sign-in");
        press(cx, "profile-github-sign-in");
        assert!(cx.debug_bounds("profile-github-code").is_some(), "the code shows");
        cx.update(|_, cx| super::super::github::app_finish(Ok(()), cx));
        cx.run_until_parked();
        let node = cx.update(|_, cx| nova_data::peers(cx)).expect("the node runs, so the account links this computer");
        assert!(nova_data::peers::consented(&node), "peer chats are on");
        node.shutdown();
    }

    /// An account named after its provider reads as the product ("Claude", never "claude"); a name the
    /// person gave stays theirs.
    #[test]
    fn an_account_reads_as_its_product() {
        assert_eq!(super::account_label("claude", "claude"), "Claude");
        assert_eq!(super::account_label("codex", ""), "Codex");
        assert_eq!(super::account_label("claude", "Work"), "Work");
    }

    /// Use takes the GitHub name as the person's name, once; it stays theirs to change. Not now changes nothing and
    /// stops asking.
    #[gpui::test]
    fn the_github_name_is_offered_and_stays_yours_to_change(cx: &mut gpui::TestAppContext) {
        let (_nova, cx) = profile_at("account/github", cx);
        assert!(cx.debug_bounds("profile-github-login").is_some(), "the scene is signed in");
        assert_ne!(nova_kit::platform::me().name, "Jordan Lee");
        press(cx, "profile-github-use");
        assert_eq!(nova_kit::platform::me().name, "Jordan Lee", "Use takes the GitHub name");
        assert!(cx.debug_bounds("profile-github-offer").is_none(), "and stops asking");
        assert!(cx.debug_bounds("account-me-field").is_some(), "the name field stays");
        nova_shell::rename_me("Jo Lee");
        redraw(cx);
        assert_eq!(nova_kit::platform::me().name, "Jo Lee");
        assert!(cx.debug_bounds("profile-github-offer").is_none(), "a changed name is not asked again");

        cx.update(|_, cx| cx.default_global::<Gh>().settled = None);
        redraw(cx);
        press(cx, "profile-github-not-now");
        assert_eq!(nova_kit::platform::me().name, "Jo Lee", "Not now changes nothing");
        assert!(cx.debug_bounds("profile-github-offer").is_none());
    }

    struct PictureHttp(Vec<u8>);
    impl nova_data::seq_clis::Http for PictureHttp {
        fn get(&self, _: &str) -> nova_data::seq_clis::Result<String> {
            unreachable!()
        }
    }
    impl nova_data::seq_clis::BinaryHttp for PictureHttp {
        fn download(&self, _: &str, to: &std::path::Path, _: u64, _: std::time::Duration, _: &std::sync::atomic::AtomicBool, _: &mut dyn FnMut(u64)) -> nova_data::seq_clis::Result<()> {
            Ok(std::fs::write(to, &self.0)?)
        }
    }

    /// The GitHub picture becomes the person's picture the way a picked photo does: its centre square, kept under the
    /// data folder, the download not left beside it. Bytes that are not a picture change nothing.
    #[test]
    fn the_github_picture_is_kept_as_your_picture() {
        let dir = nova_data::testing::TestDir::new(format!("nova-github-picture-{}", std::process::id()));
        let keep = dir.path().join("me").join("picture.png");
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(300, 200, image::Rgba([40, 90, 200, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let img = github_picture(&PictureHttp(png), "http://127.0.0.1/u/7", &keep).expect("a picture");
        assert_eq!(img.width(), img.height(), "a square");
        assert!(keep.exists(), "kept");
        assert!(!keep.with_extension("github").exists(), "the download is not left behind");
        let other = dir.path().join("other").join("picture.png");
        assert_eq!(github_picture(&PictureHttp(b"<html>".to_vec()), "http://127.0.0.1/u/7", &other).unwrap_err(), crate::people::NOT_A_PICTURE);
        assert!(!other.exists(), "nothing kept");
    }
}
