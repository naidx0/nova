//! Team: who is in the workspace, what each is there (their role), and, only for an admin, Invite and Remove. Reads the
//! store's `workspace_overview` (the roster the machine holds, no network); the sample draws three members.

use gpui::{div, App, AppContext, Div, Entity, InteractiveElement, ParentElement, SharedString, Styled, Window};
use nova_data::sequence_core::members::Role;
use nova_data::sequence_core::workspaces::member_key;
use nova_kit::controls::{pill_host_h, pill_tag, Button, ButtonKind, TextField};
use nova_kit::overlays::{self, Toast};
use nova_kit::typeface::Role as Type;
use nova_kit::{u, ActiveTheme};

use super::real::ME;
use super::state::ui;
use super::ui::{column, line, meta, row, open_section};

/// One member as the page draws them.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub role: String,
    pub agents: usize,
}

/// What the page shows of one workspace.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub id: String,
    pub my_role: String,
    pub can_admin: bool,
    pub members: Vec<Member>,
    pub projects: usize,
    pub repos: usize,
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The sample: Ana owns it, the person is an admin, Cy is a viewer.
pub fn sample() -> View {
    let m = |id: &str, name: &str, role: &str, agents| Member { id: id.into(), name: name.into(), role: role.into(), agents };
    View {
        id: "sample".into(),
        my_role: "Admin".into(),
        can_admin: true,
        members: vec![m("ana", "Ana Ruiz", "Owner", 2), m(ME, "You", "Admin", 1), m("cy", "Cy Okafor", "Viewer", 0)],
        projects: 3,
        repos: 5,
    }
}

/// The roster of workspace `ws` as `person` sees it; the store's reason when they are not in it.
pub fn read(store: &nova_data::sequence_core::Store, ws: &str, person: &str) -> Result<View, String> {
    let o = store.workspace_overview(ws, person).map_err(|e| e.to_string())?;
    Ok(View {
        id: ws.to_string(),
        my_role: capital(o.my_role.as_str()),
        can_admin: o.can_admin,
        members: o.members.iter().map(|m| Member { id: m.member_id.clone(), name: m.name.clone(), role: capital(m.role.as_str()), agents: m.agents.len() }).collect(),
        projects: o.project_count,
        repos: o.repo_count,
    })
}

/// Remove is offered for anyone but the person and an owner (the core refuses those too).
pub fn can_remove(v: &View, m: &Member) -> bool {
    v.can_admin && m.id != ME && m.role != capital(Role::Owner.as_str())
}

/// What the last Invite came to: it left this computer for the person named, or it did not, and why.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Sent(String),
    NotSent(String),
}

pub const NOT_SENT: &str = "Not sent.";

/// The line under Invite for `said`: its first words in their own colour when it was not sent, then the rest.
pub fn said_line(said: &Said) -> (Option<&'static str>, String) {
    match said {
        Said::Sent(who) => (None, format!("Sent to {who}. Their code is copied: they join with it.")),
        Said::NotSent(why) if why == nova_data::seq_shell::team::NO_RELAY => {
            (Some(NOT_SENT), "Nothing left this computer. Set a relay and add them as a contact in People, then invite again.".into())
        }
        Said::NotSent(why) => (Some(NOT_SENT), format!("The relay did not take it: {why}.")),
    }
}

/// Why the invite did not leave this computer, when that is the core's refusal (`not_sent`).
fn not_sent(e: &str) -> Option<String> {
    let v: nova_data::serde_json::Value = crate::json_from_str(e).unwrap_or_default();
    (v["code"] == "not_sent").then(|| v["detail"].as_str().unwrap_or_default().to_string())
}

struct State {
    invitee: Entity<TextField>,
    said: Option<Said>,
}
impl gpui::Global for State {}

thread_local! {
    /// Scenes: the page draws as the last Invite left it.
    static STAGE: std::cell::RefCell<Option<Said>> = const { std::cell::RefCell::new(None) };
}

/// Scenes: the Invite row reads `said`, as a press of Invite leaves it.
#[cfg(any(test, feature = "catalog"))]
pub fn stage(said: Said) {
    STAGE.with(|s| *s.borrow_mut() = Some(said));
}

fn state(cx: &mut App) -> &mut State {
    if cx.try_global::<State>().is_none() {
        let invitee = cx.new(|cx| TextField::new("Name or email", Type::BODY, cx));
        cx.set_global(State { invitee, said: None });
    }
    cx.global_mut::<State>()
}

fn invitee(cx: &mut App) -> Entity<TextField> {
    state(cx).invitee.clone()
}

fn bad(e: impl Into<SharedString>, detail: impl Into<SharedString>, cx: &mut App) {
    overlays::toast(Toast::error(e).detail(detail), cx);
}

fn do_invite(ws: &str, cx: &mut App) {
    let field = invitee(cx);
    let who = field.read(cx).text().trim().to_string();
    if who.is_empty() {
        return bad("Could not invite", "Write who to invite.", cx);
    }
    let Some(api) = nova_data::api(cx) else { return overlays::toast(Toast::done("Sample team"), cx) };
    // Only the relay carries an invite to the other person; with none, or one that does not take it, it is not sent.
    let said = match api.members_invite(member_key(ws), ME.into(), who.clone(), None) {
        Ok(inv) => {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(inv.code));
            field.update(cx, |f, cx| f.set_text("", cx));
            Some(Said::Sent(who))
        }
        Err(e) => match not_sent(&e) {
            Some(why) => Some(Said::NotSent(why)),
            None => {
                bad("Could not invite", e, cx);
                None
            }
        },
    };
    state(cx).said = said;
    cx.refresh_windows();
}

fn do_remove(ws: &str, id: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return overlays::toast(Toast::done("Sample team"), cx) };
    match api.members_remove(member_key(ws), ME.into(), id.into()) {
        Ok(_) => overlays::toast(Toast::done("Removed"), cx),
        Err(e) => bad("Could not remove", e, cx),
    }
    cx.refresh_windows();
}

/// The workspace to show: the slug's, else the current one, else the first the person has.
pub(super) fn workspace_id(arg: &str, cx: &mut App) -> Option<String> {
    if !arg.is_empty() {
        return Some(arg.to_string());
    }
    crate::pages::foundations::workspace::current(cx).map(|s| s.to_string()).or_else(|| ui(cx).workspaces().first().map(|w| w.id.to_string()))
}

pub fn page(arg: &str, _window: &mut Window, cx: &mut App) -> Div {
    let view = match nova_data::api(cx) {
        None => Ok(sample()),
        Some(api) => match workspace_id(arg, cx) {
            Some(ws) => read(&api.store.lock().unwrap(), &ws, ME),
            // No workspace: the title alone (no empty-state filler).
            None => return column("Team", None, cx),
        },
    };
    let page = column("Team", None, cx);
    let v = match view {
        Ok(v) => v,
        Err(e) => return page.child(super::ui::lead(meta(e, cx))),
    };
    let ws: SharedString = v.id.clone().into();

    let mut members = open_section("Members", None, cx).debug_selector(|| "team-members".into());
    let n = v.members.len();
    for (i, m) in v.members.iter().enumerate() {
        let sub = match m.agents {
            0 => None,
            1 => Some("1 teammate shared".to_string()),
            k => Some(format!("{k} teammates shared")),
        };
        let mut r = row(gpui::ElementId::Name(format!("team-member-{}", m.id).into()), m.name.clone()).flush().right(pill_tag(m.role.clone(), None, cx)).last(i + 1 == n);
        if let Some(s) = sub {
            r = r.sub(s);
        }
        if can_remove(&v, m) {
            let (ws, id) = (ws.clone(), m.id.clone());
            r = r.right(div().debug_selector({ let id = id.clone(); move || format!("team-remove-{id}") }).flex_none().child(
                Button::setting(gpui::ElementId::Name(format!("team-remove-btn-{id}").into()), "Remove", ButtonKind::Secondary).on_click(move |_, _, cx| do_remove(&ws, &id, cx)),
            ));
        }
        members = members.child(r);
    }
    let mut page = page.child(super::ui::lead(members));

    if v.can_admin {
        let field = invitee(cx);
        if let Some(staged) = STAGE.with(|s| s.borrow_mut().take()) {
            state(cx).said = Some(staged);
        }
        let mut r = row("team-invite-row", "Invite someone").flush();
        let mut said_sel = None;
        if let Some(said) = state(cx).said.clone() {
            let (lead, rest) = said_line(&said);
            r = match lead {
                Some(l) => r.sub_lead(l, cx.theme().warn).sub(rest),
                None => r.sub(rest),
            };
            said_sel = Some(if matches!(said, Said::Sent(_)) { "team-invite-sent" } else { "team-invite-not-sent" });
        }
        let ws2 = ws.clone();
        let invite = open_section("Invite", None, cx).debug_selector(|| "team-invite-section".into()).child(
            r
                .fill()
                .right(div().debug_selector(|| "team-invite-field".into()).flex_1().min_w_0().max_w(u(280.)).child(pill_host_h(&field, None, nova_kit::units::sp_14, false, cx)))
                .right(div().debug_selector(|| "team-invite-go".into()).flex_none().child(Button::setting("team-invite-go", "Invite", ButtonKind::Secondary).on_click(move |_, _, cx| do_invite(&ws2, cx))))
                .last(true),
        );
        let invite = match said_sel {
            Some(sel) => div().debug_selector(move || sel.into()).child(invite),
            None => invite,
        };
        page = page.child(super::ui::gap(super::ui::SECTION_GAP, invite));
    }

    let about = open_section("Workspace", None, cx)
        .child(line("team-role", "Your role", meta(v.my_role.clone(), cx), false).flush())
        .child(line("team-projects", "Projects", meta(v.projects.to_string(), cx), false).flush())
        .child(line("team-repos", "Repos", meta(v.repos.to_string(), cx), true).flush());
    page.child(super::ui::gap(super::ui::SECTION_GAP, about))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use nova_shell::{Chrome, Route};

    /// Two workspaces on the person's data: one they own, one where they are a plain member. Returns (mine, theirs).
    fn two(cx: &mut TestAppContext) -> (String, String) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("team-page");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mine = api.workspaces_create("Mine".into(), ME.into()).unwrap().id;
        let s = api.store.lock().unwrap();
        let cy = s.workspace_invite_link(&mine, ME, Role::Viewer, 1).unwrap();
        s.workspace_join(&cy.code, "cy", "Cy").unwrap();
        let theirs = s.create_workspace("Theirs", "ana").unwrap().id;
        let link = s.workspace_invite_link(&theirs, "ana", Role::Member, 1).unwrap();
        s.workspace_join(&link.code, ME, "Me").unwrap();
        (mine, theirs)
    }

    fn open(slug: String, cx: &mut TestAppContext) -> &mut gpui::VisualTestContext {
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage(slug.into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(900.)));
        vcx.run_until_parked();
        vcx
    }

    /// A member who is no admin sees the roster and no Invite or Remove; an admin sees both.
    #[gpui::test]
    fn only_an_admin_sees_invite_and_remove(cx: &mut TestAppContext) {
        let (mine, theirs) = two(cx);
        let vcx = open(format!("team/{theirs}"), cx);
        assert!(vcx.debug_bounds("team-members").is_some(), "the roster draws");
        assert!(vcx.debug_bounds("team-member-ana").is_some(), "Ana is listed");
        assert!(vcx.debug_bounds("team-invite-go").is_none(), "a member has no Invite");
        assert!(vcx.debug_bounds("team-remove-ana").is_none() && vcx.debug_bounds("team-remove-me").is_none(), "a member has no Remove");

        let vcx = open(format!("team/{mine}"), cx);
        assert!(vcx.debug_bounds("team-invite-go").is_some(), "an owner has Invite");
        assert!(vcx.debug_bounds("team-remove-cy").is_some(), "an owner can remove Cy");
        assert!(vcx.debug_bounds("team-remove-me").is_none(), "never offered on oneself");
    }

    /// Types `who` into Invite and presses it on the admin's workspace; the page after it.
    fn invite<'a>(who: &str, mine: &str, cx: &'a mut TestAppContext) -> &'a mut gpui::VisualTestContext {
        let vcx = open(format!("team/{mine}"), cx);
        let field = vcx.update(|_, cx| invitee(cx));
        vcx.update(|w, cx| field.update(cx, |f, cx| { let _ = w; f.set_text(who, cx) }));
        let go = vcx.debug_bounds("team-invite-go").expect("Invite draws");
        vcx.simulate_click(go.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx
    }

    fn toasts(vcx: &mut gpui::VisualTestContext) -> Vec<SharedString> {
        vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts())
    }

    /// No pending invite and no member for Bo: nothing on this computer reads as invited.
    fn nobody_invited(mine: &str, cx: &mut gpui::VisualTestContext) {
        let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
        let s = api.store.lock().unwrap();
        assert!(s.invites(&member_key(mine)).unwrap().iter().all(|i| i.state != "pending"), "no open invite");
        assert!(s.workspace_members(mine).unwrap().iter().all(|m| m.name != "Bo"), "Bo is no member");
        drop(s);
        assert!(cx.debug_bounds("team-member-Bo").is_none());
    }

    /// Bo's contact card, on the relay at `url`: this computer's own card under Bo's name (a real key to seal to).
    fn bo_on(url: &str, cx: &mut gpui::VisualTestContext) {
        let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
        api.relay_set_url(Some(url.into())).unwrap();
        let mut card = api.relay_card().unwrap();
        card["name"] = "Bo".into();
        api.relay_add_contact(card).unwrap();
    }

    /// With no relay nothing leaves this computer: Invite says it was not sent, copies no code and invites nobody.
    #[gpui::test]
    fn an_invite_with_no_relay_reads_not_sent(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let vcx = invite("Bo", &mine, cx);
        assert!(vcx.debug_bounds("team-invite-not-sent").is_some(), "the page says it was not sent");
        assert!(vcx.debug_bounds("team-invite-sent").is_none());
        assert!(vcx.read_from_clipboard().is_none(), "no code that works nowhere is copied");
        assert!(toasts(vcx).iter().all(|t| !t.contains("copied")), "{:?}", toasts(vcx));
        nobody_invited(&mine, vcx);
    }

    /// A relay that cannot be reached: not sent, with nothing copied and nobody invited.
    #[gpui::test]
    fn an_invite_the_relay_does_not_take_reads_not_sent(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let vcx = open(format!("team/{mine}"), cx);
        bo_on(&url, vcx);
        let vcx = invite("Bo", &mine, cx);
        assert!(vcx.debug_bounds("team-invite-not-sent").is_some(), "the page says it was not sent");
        assert!(vcx.read_from_clipboard().is_none());
        nobody_invited(&mine, vcx);
    }

    /// The relay (a mailbox on this computer) takes it: the page says it was sent and copies the code Bo joins with.
    #[gpui::test]
    fn an_invite_the_relay_takes_reads_sent(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || nova_data::sequence_core::memberrelay::serve(l));
        let vcx = open(format!("team/{mine}"), cx);
        bo_on(&url, vcx);
        let vcx = invite("Bo", &mine, cx);
        assert!(vcx.debug_bounds("team-invite-sent").is_some(), "the page says it was sent");
        assert!(vcx.debug_bounds("team-invite-not-sent").is_none());
        let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
        let open: Vec<_> = api.store.lock().unwrap().invites(&member_key(&mine)).unwrap().into_iter().filter(|i| i.state == "pending").collect();
        assert_eq!(open.len(), 1, "one invite is out");
        assert_eq!(vcx.read_from_clipboard().and_then(|c| c.text()), Some(open[0].code.clone()), "its code is copied");
        assert!(vcx.debug_bounds("team-member-Bo").is_none(), "Bo is invited, not a member, until Bo joins");
    }

    /// Each outcome in one plain sentence; not sent leads with it, and with no relay says what to do now.
    #[test]
    fn the_invite_line_says_sent_or_not_and_why() {
        assert_eq!(said_line(&Said::Sent("Bo".into())), (None, "Sent to Bo. Their code is copied: they join with it.".into()));
        let (lead, rest) = said_line(&Said::NotSent(nova_data::seq_shell::team::NO_RELAY.into()));
        assert_eq!(lead, Some(NOT_SENT));
        assert!(rest.starts_with("Nothing left this computer.") && rest.contains("People"), "{rest}");
        let (lead, rest) = said_line(&Said::NotSent("relay said 503: full".into()));
        assert_eq!((lead, rest.as_str()), (Some(NOT_SENT), "The relay did not take it: relay said 503: full."));
        assert_eq!(not_sent(r#"{"code":"not_sent","detail":"x"}"#).as_deref(), Some("x"));
        assert_eq!(not_sent(r#"{"code":"not_allowed","detail":"x"}"#), None);
    }

    /// Roles and the admin flag come from the store; Remove is never offered for oneself or an owner.
    #[test]
    fn the_view_reads_roles_and_remove_skips_me_and_owners() {
        let s = nova_data::sequence_core::Store::memory_db().unwrap();
        let ws = s.create_workspace("T", "ana").unwrap().id;
        let link = s.workspace_invite_link(&ws, "ana", Role::Admin, 1).unwrap();
        s.workspace_join(&link.code, ME, "Me").unwrap();
        let v = read(&s, &ws, ME).unwrap();
        assert!(v.can_admin);
        assert_eq!(v.my_role, "Admin");
        let ana = v.members.iter().find(|m| m.id == "ana").unwrap();
        assert_eq!(ana.role, "Owner");
        assert!(!can_remove(&v, ana));
        assert!(!can_remove(&v, v.members.iter().find(|m| m.id == ME).unwrap()));
        let viewer = Member { id: "cy".into(), name: "Cy".into(), role: "Viewer".into(), agents: 0 };
        assert!(can_remove(&v, &viewer));
        assert!(read(&s, "nope", ME).is_err());
    }
}
