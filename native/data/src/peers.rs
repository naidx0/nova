//! Peer chats for the screens: the typed read of `seq_shell::peers::commands` (the Tauri commands' JSON) so a page
//! deals in rows, not `Value`. Commands take `&Peers` (the node `wake_peers` started) and the Api where a store
//! lookup is needed; the "not connected yet" error a command raises is shown as it is.

use seq_shell::peers::commands::{self, Peers};
use seq_shell::peers::store::PeerDb;
use seq_shell::peers::views;
use seq_shell::{Api, R};
use serde_json::{json, Value};
use std::path::Path;

/// A friend or teammate (`list_friends`): their name, machine key and whether they are online now.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub key: String,
    pub name: String,
    pub online: bool,
    pub status: String,
    pub fingerprint: String,
}

/// A row's name as the UI shows it: [`views::clean_name`], the short key when nothing is left (838).
fn shown(v: &Value) -> String {
    let short: String = v["key"].as_str().unwrap_or_default().chars().take(8).collect();
    views::clean_name(v["name"].as_str().unwrap_or_default(), &short, 32)
}

/// A roster name another machine replicated, as shown (915): [`views::clean_name`] at the roster's 80, `fallback` when
/// nothing is left. A hostile host can replicate any bytes, so every reader cleans whatever the roster let in.
fn roster_name(raw: Option<&str>, fallback: &str) -> String {
    views::clean_name(raw.unwrap_or_default(), fallback, 80)
}

/// A shared file's name as the chat shows it (930): [`views::clean_name`] so bidi controls cannot reverse it, "File"
/// when nothing is left. A name cut at 80 keeps its extension, so `.exe` stays visible after the ellipsis.
fn file_name(raw: &str) -> String {
    let all = views::clean_name(raw, "File", 80);
    if !all.ends_with('\u{2026}') {
        return all;
    }
    match raw.rsplit_once('.').map(|(stem, ext)| (stem, views::clean_name(ext, "", 12))) {
        Some((stem, ext)) if !ext.is_empty() => format!("{}.{ext}", views::clean_name(stem, "File", 64)),
        _ => all,
    }
}

fn person(v: &Value) -> Person {
    let status = v["profile"]["status"].as_str().filter(|s| *s != "offline").map(str::to_string);
    let doing = v["profile"]["activity"].as_str().map(str::to_string);
    Person {
        key: v["key"].as_str().unwrap_or_default().into(),
        name: shown(v),
        online: v["online"].as_bool().unwrap_or(false),
        status: status.or(doing).unwrap_or_default(),
        fingerprint: v["fingerprint"].as_str().unwrap_or_default().into(),
    }
}

/// The people this machine knows (`list_friends`): friends (made with a friend code) and teammates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct People {
    pub friends: Vec<Person>,
    pub teammates: Vec<Person>,
}

/// This computer's channel to the person's other computers (`peers/env.rs`), once the node and the channel run.
pub fn env(api: &Api) -> Option<seq_shell::peers::env::EnvHandle> {
    api.live.get()?.peers.get()?.env().cloned()
}

/// Whether the node accepted the peer-chats notice here (`m.consented`).
pub fn consented(p: &Peers) -> bool {
    p.with(|m| Ok(m.consented())).unwrap_or(true)
}

/// `list_friends` as rows.
pub fn people(p: &Peers) -> People {
    let v = commands::list_friends(p).unwrap_or_default();
    let rows = |k| v[k].as_array().into_iter().flatten().map(person).collect();
    People { friends: rows("friends"), teammates: rows("teammates") }
}

/// A request waiting for this person's yes (`pending_joins`): a code's redemption or a join on a hosted chat.
#[derive(Clone, Debug, PartialEq)]
pub struct Join {
    /// The id `approve_join` answers with.
    pub request: String,
    /// The asker's machine key (839): what tells a friend from a stranger, never the name.
    pub key: String,
    pub name: String,
    pub fingerprint: String,
    /// The chat it leads to when it is not a friend code.
    pub chat: Option<String>,
    /// "Friend code" or where it joins (the chat's id).
    pub where_: String,
    /// When the request reached this machine (ms): a code's redemption carries it (`JoinRequest::at`); a join on a
    /// hosted chat has none yet (939).
    pub at: Option<i64>,
}

fn join_of(j: &Value) -> Join {
    Join {
        request: j["request"].as_str().unwrap_or_default().into(),
        key: j["key"].as_str().unwrap_or_default().into(),
        name: shown(j),
        fingerprint: j["fingerprint"].as_str().unwrap_or_default().into(),
        chat: j["chat_id"].as_str().map(String::from),
        where_: j["chat_id"].as_str().map_or_else(|| "Friend code".to_string(), |c| format!("chat {c}")),
        at: j["at"].as_i64(),
    }
}

/// A computer asking to link through a device code is no person's ask: it waits on Devices and in the inbox as a
/// computer (`Api::devices_list`), never here as someone who wants to be a friend.
pub fn joins(p: &Peers) -> Vec<Join> {
    commands::pending_joins(p).unwrap_or_default().iter().filter(|j| j["target"]["into"] != "device").map(join_of).collect()
}

/// How long ago `at` was, as an ask row says it: "now", "12m", "1h", "2d" (939).
pub fn age(at: i64, now: i64) -> String {
    match (now - at).max(0) / 60_000 {
        0 => "now".into(),
        m @ 1..=59 => format!("{m}m"),
        m @ 60..=1439 => format!("{}h", m / 60),
        m => format!("{}d", m / 1440),
    }
}

/// One click on a join (`approve_join`; `mode` stays the chat's default this slice).
pub fn answer_join(p: &Peers, request: &str, yes: bool) -> R<()> {
    commands::approve_join(p, request.into(), yes, None).map(|_| ())
}

/// A chat a friend or teammate invited this machine into (`peer_invitations`).
#[derive(Clone, Debug, PartialEq)]
pub struct Invitation {
    pub chat_id: String,
    pub title: String,
    pub by_name: String,
    /// The key that signed and sent it (`by_key`, 839): who invites is read from this, never from `by_name`. Empty
    /// for an invitation saved before the key was kept.
    pub by_key: String,
    pub expires_at: i64,
    /// When it arrived (ms, this computer's clock); none for an invitation saved before it was kept (964).
    pub at: Option<i64>,
}

/// A key's fingerprint, as a join request carries it (`KeyId::fingerprint`), for an ask whose record keeps only the
/// key (an invitation's `by_key`); empty when there is no usable key.
pub fn fingerprint(key: &str) -> String {
    seq_peer::id::KeyId::from_hex(key).map(|k| k.fingerprint()).unwrap_or_default()
}

fn invitation_of(i: &Value) -> Option<Invitation> {
    Some(Invitation {
        chat_id: i["chat_id"].as_str()?.into(),
        title: i["title"].as_str().unwrap_or_default().into(),
        by_name: roster_name(i["by_name"].as_str(), ""),
        by_key: i["by_key"].as_str().unwrap_or_default().into(),
        expires_at: i["expires_at"].as_i64().unwrap_or(0),
        at: i["at"].as_i64(),
    })
}

pub fn invitations(p: &Peers) -> Vec<Invitation> {
    commands::peer_invitations(p).unwrap_or_default().as_array().into_iter().flatten().filter_map(invitation_of).collect()
}

/// Accept or decline an invitation (`accept_invite`; the project folder stays unset this slice).
pub fn answer_invitation(p: &Peers, chat_id: &str, yes: bool) -> R<()> {
    commands::accept_invite(p, chat_id.into(), yes, None).map(|_| ())
}

/// A friend code this machine made (`create_invite`), shown once.
#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub code: String,
    pub link: String,
    pub expires_at: i64,
}

pub fn invite_friend(app: &Api, p: &Peers, auto_accept: bool) -> R<Code> {
    let v = commands::create_invite(app, p, "friend".into(), None, Some(auto_accept), None, None)?;
    Ok(Code {
        code: v["code"].as_str().unwrap_or_default().into(),
        link: v["link"].as_str().unwrap_or_default().into(),
        expires_at: v["expires_at"].as_i64().unwrap_or(0),
    })
}

/// Where a code leads, as its preview shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Leads {
    Friend,
    /// A chat by its title, a workspace (a team) by its name.
    Chat(String),
    Team(String),
    /// One of this person's computers, by the name its maker chose, and the number both screens show.
    Device { name: String, pair_number: String },
}

/// A code's preview (`redeem_invite` without join, 805): who made it and where it leads, the names shown as a card
/// shows another machine's name. Nothing joins until the person says yes to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub code: String,
    pub maker: String,
    /// The maker's machine key (839), as [`Join::key`].
    pub key: String,
    pub fingerprint: String,
    pub leads: Leads,
    /// When the code runs out (ms); a device's waiting row lasts until then (841).
    pub expires_at: i64,
}

/// People refuses a device code in one line; Settings > Devices refuses any other code the same way (short enough
/// for one toast line).
pub const A_DEVICE_CODE: &str = "This code is for Settings > Devices";
pub const NOT_A_DEVICE_CODE: &str = "This code is for Settings > People";

/// A typed code or `sequence://join/` link that could link a computer, read here with no network: a typo, or a
/// friend code (a device code is always an invitation), is refused in one plain sentence before anything starts.
pub fn device_code(code: &str) -> R<()> {
    use seq_peer::code::{Code, CodeError, CodeKind};
    match Code::parse(code) {
        Ok(c) if c.kind() == CodeKind::Friend => Err(NOT_A_DEVICE_CODE.into()),
        Ok(_) => Ok(()),
        Err(e) => Err(match e {
            CodeError::Length => "A code has 16 characters.",
            CodeError::Character => "A code has only letters and digits, and no U.",
            CodeError::Checksum => "This code has a typo. Check it with the person who sent it.",
            CodeError::Version => "This code comes from a newer version of the app.",
        }
        .into()),
    }
}

/// Look at a code before joining: async, each step travels to the maker's machine (up to 30 s). A refusal (a typo, a
/// used or expired code) is the error.
pub async fn preview(p: Peers, code: String) -> R<Preview> {
    let v = commands::redeem_invite(&p, code.clone(), Some(false), None, None).await?;
    let o = &v["offer"];
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    Ok(Preview { code, maker: s(&o["maker"]["name"]), key: s(&o["maker"]["key"]), fingerprint: s(&o["maker"]["fingerprint"]), leads: leads_of(&v)?, expires_at: o["expires_at"].as_i64().unwrap_or(0) })
}

/// Where a preview's answer leads; any other answer is its refusal in plain words.
fn leads_of(v: &Value) -> R<Leads> {
    let (o, t) = (&v["offer"], &v["offer"]["target"]);
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    Ok(match (o["kind"].as_str(), t["into"].as_str(), o["pair_number"].as_str()) {
        (Some("friend"), None, _) => Leads::Friend,
        (Some("invitation"), Some("chat"), _) => Leads::Chat(s(&t["title"])),
        (Some("invitation"), Some("team"), _) => Leads::Team(s(&t["name"])),
        (Some("invitation"), Some("device"), Some(n)) => Leads::Device { name: s(&t["name"]), pair_number: n.into() },
        // A refusal says why; any other answer (a waiting one, an empty one) did not check out (841).
        _ => return Err(code_refusal(v["why"].as_str().filter(|_| v["reply"] == "refused").unwrap_or("malformed"))),
    })
}

/// A join's answer as `(reply, why)`: "accepted", "pending" or "refused" with its `why`; any other answer (a preview's)
/// is refused as one that did not check out (841).
pub fn join_reply(v: &Value) -> (String, String) {
    match v["reply"].as_str() {
        Some(r @ ("accepted" | "pending")) => (r.into(), String::new()),
        Some("refused") => ("refused".into(), v["why"].as_str().unwrap_or("malformed").into()),
        _ => ("refused".into(), "malformed".into()),
    }
}

/// Why a code was refused (the join's `why`), in one plain sentence (840): a refusal's toast and a device's row say it.
fn refused(why: &str) -> &'static str {
    match why {
        "someone_else" => "Someone else answered this code.",
        "used" => "Another computer used this code.",
        "expired" => "The code ran out.",
        "declined" => "They said no.",
        "wrong_code" => "That code is not right.",
        "locked" => "Too many wrong tries on this code.",
        "rate_limited" => "Too many wrong codes from here lately.",
        "malformed" => "That code's answer did not check out.",
        "waiting_full" => "Too many joins are waiting.",
        _ => "That code did not work.",
    }
}

/// A refused code as one toast line: why, in plain words, and what to do next.
pub fn code_refusal(why: &str) -> String {
    let next = match why {
        "wrong_code" => "Check it and try again.",
        "rate_limited" => "Try again in a while.",
        "waiting_full" => "Finish one first.",
        _ => "Ask for a new code.",
    };
    format!("{} {next}", refused(why))
}

/// Why linking to {name} through its device code ended (840), in plain words with what to do next: the join's
/// refusal (`why`), `no_yes` when this person's yes did not come within a device code's life, or `restart` when the
/// app stopped while it waited.
pub fn device_refusal(why: &str, name: &str) -> String {
    match why {
        "someone_else" | "expired" | "used" => format!("{} Make a new code on {name}.", refused(why)),
        "declined" => format!("{name} said no. Make a new code on {name} to try again."),
        "waiting_full" => format!("{} Finish one first.", refused(why)),
        "no_yes" => format!("Not linked: no yes here within 10 minutes. Make a new code on {name}."),
        "restart" => format!("Not linked: the app closed before your yes here. Make a new code on {name}."),
        _ => format!("{name} did not link this computer. Make a new code on {name}."),
    }
}

/// Add friend with "@login" (friends by GitHub name, `github_friend`): their public card from GitHub (read as the
/// signed-in person, else as anyone), then its friend code's preview, which must be the card's key's. Nothing is sent
/// until the person says yes to the preview; the request then waits for their yes like any friend code's.
pub async fn preview_github(p: Peers, typed: String) -> R<Preview> {
    use seq_shell::peers::github_link::{app_token, CurlGh};
    let card = seq_shell::rt::spawn_blocking(move || match fake_github() {
        Some((api, token)) => find_card(&*api, &token, &typed),
        None => find_card(&CurlGh, &app_token().unwrap_or_default(), &typed),
    })
    .await
    .map_err(|e| e.to_string())??;
    preview_card(p, card).await
}

type SharedGh = std::sync::Arc<dyn seq_shell::peers::github_link::GhApi + Send + Sync>;
static GITHUB: sequence_core::sync::Mutex<Option<(SharedGh, String)>> = sequence_core::sync::Mutex::new(None);

/// Tests: the GitHub that Add friend and Profile ask, and the sign-in's token there (a fake GitHub; the app's is
/// GitHub through curl with the credential store's token).
pub fn use_github(api: Option<(SharedGh, String)>) {
    *GITHUB.lock().unwrap_or_else(|e| e.into_inner()) = api;
}

fn fake_github() -> Option<(SharedGh, String)> {
    GITHUB.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// This computer's GitHub sign-in for Profile: whether there is one, and who GitHub says it is (left out when GitHub
/// cannot be asked). Blocking: call it off the UI thread.
pub fn github_me() -> (bool, Option<seq_shell::peers::github_link::GhUser>) {
    use seq_shell::peers::github_link::{app_token, whoami, CurlGh};
    if let Some((api, token)) = fake_github() {
        return (true, whoami(&*api, &token).ok());
    }
    if !seq_shell::github_app::here::signed_in() {
        return (false, None);
    }
    (true, app_token().and_then(|token| whoami(&CurlGh, &token).ok()))
}

/// The GitHub sign-in's repositories, for Import's From GitHub card: signed out, `Ok(None)`. Blocking: call it off
/// the UI thread.
pub fn github_repos() -> R<Option<Vec<seq_shell::github_import::Repo>>> {
    use seq_shell::peers::github_link::{app_token, CurlGh};
    if let Some((api, token)) = fake_github() {
        return seq_shell::github_import::repos(&*api, &token).map(Some);
    }
    if !seq_shell::github_app::here::signed_in() {
        return Ok(None);
    }
    let token = app_token().ok_or_else(|| seq_shell::peers::github_link::SIGNED_OUT.to_string())?;
    seq_shell::github_import::repos(&CurlGh, &token).map(Some)
}

/// Clone `repo` under `parent` on the GitHub sign-in, with no token asked of the person: the sign-in reaches git for
/// this one run (`github_import::auth_env`). Blocking: call it off the UI thread.
pub fn github_clone(repo: &seq_shell::github_import::Repo, parent: &Path) -> R<seq_shell::new_project::NewFolder> {
    use seq_shell::github_import::{auth_env, clone_url};
    let url = clone_url(repo, sequence_core::fakeguard::test_profile());
    let token = match fake_github() {
        Some((_, token)) => Some(token),
        None => seq_shell::peers::github_link::app_token(),
    };
    let env = token.map(|t| auth_env(&url, &t)).unwrap_or_default();
    seq_shell::new_project::clone_into_with(&url, parent, &env)
}

/// The most a GitHub picture may weigh.
pub const PICTURE_MAX: u64 = 5 << 20;

/// The GitHub picture at `url`, saved at `to` (replacing what was there). A test profile reaches only this machine
/// (`seq_clis::remote_refused`). Blocking: call it off the UI thread.
pub fn github_picture(http: &dyn seq_clis::BinaryHttp, url: &str, to: &Path) -> R<()> {
    let _ = std::fs::remove_file(to);
    let stop = std::sync::atomic::AtomicBool::new(false);
    http.download(url, to, PICTURE_MAX, std::time::Duration::from_secs(20), &stop, &mut |_| {}).map_err(|e| e.to_string())
}

/// "@login"'s card, or the one line Add friend says when there is none.
pub fn find_card(api: &dyn seq_shell::peers::github_link::GhApi, token: &str, typed: &str) -> R<(String, seq_shell::peers::github_friend::Card)> {
    use seq_shell::peers::github_friend::{find, login_of, not_on};
    let login = login_of(typed).ok_or_else(|| not_on(typed.trim().trim_start_matches('@')))?;
    let card = find(api, token, &login, crate::now_ms())?.ok_or_else(|| not_on(&login))?;
    Ok((login, card))
}

/// A found card's code, previewed: a friend code whose maker is the card's key, shown with the GitHub login.
pub async fn preview_card(p: Peers, (login, card): (String, seq_shell::peers::github_friend::Card)) -> R<Preview> {
    let seen = preview(p, card.code.clone()).await?;
    if seen.key != card.key || seen.leads != Leads::Friend {
        return Err(seq_shell::peers::github_friend::not_theirs(&login));
    }
    Ok(Preview { maker: format!("{} (@{login})", seen.maker), ..seen })
}

/// "Friends can find me by my GitHub name" (on until turned off; the person's other computers follow). Off while the
/// peer node cannot say: never on unread.
pub fn github_findable(p: &Peers) -> bool {
    p.with(|m| Ok(m.github_findable()?.on)).unwrap_or(false)
}

pub fn set_github_findable(p: &Peers, on: bool) -> R<()> {
    p.with(|m| m.set_github_findable(seq_shell::peers::github_link::Findable { on, at: crate::now_ms() }))
}

/// Join what the person saw and said yes to (`redeem_invite` with join: the node joins only the code's preview).
/// `device` names the door: People joins friends, chats and workspaces; Settings > Devices links computers.
pub async fn join_with_code(p: Peers, seen: Preview, device: bool) -> R<Value> {
    match (matches!(seen.leads, Leads::Device { .. }), device) {
        (true, false) => Err(A_DEVICE_CODE.into()),
        (false, true) => Err(NOT_A_DEVICE_CODE.into()),
        _ => commands::redeem_invite(&p, seen.code, Some(true), None, None).await,
    }
}

/// A peer chat as the page lists it (`peer_status` over the store's chat rows).
#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub chat_id: String,
    pub title: String,
    /// "host" or "member".
    pub role: String,
    /// The link's state as the app words it ("Hosted here", "online", "connecting", "offline").
    pub link: String,
    /// The computer the chat moved to from here (`peer_status`'s `ended.host` for "host_moved"); empty otherwise.
    pub moved_to: String,
}

/// Every chat the peer store knows (`PeerDb::chats`, which survives a restart): hosted and joined alike, each with
/// its live link state when the node runs.
pub fn chats(data_dir: &Path, p: &Peers) -> Vec<Chat> {
    let path = data_dir.join("peers").join("peers.db");
    if !path.is_file() {
        return Vec::new();
    }
    PeerDb::open(&path).map(|db| chat_rows(&db, p)).unwrap_or_default()
}

fn chat_rows(db: &PeerDb, p: &Peers) -> Vec<Chat> {
    db.chats()
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let (title, link, moved_to) = commands::peer_status(p, r.chat_id.clone())
                .map(|s| (s["title"].as_str().map(String::from), s["link"].as_str().map(String::from), status_of(&s).moved_to))
                .unwrap_or_default();
            let meta: Value = crate::json_from_str(&r.meta).unwrap_or_default();
            Chat {
                chat_id: r.chat_id,
                title: title.or_else(|| meta["title"].as_str().map(String::from)).unwrap_or_default(),
                role: r.role,
                link: link.unwrap_or_else(|| "offline".into()),
                moved_to,
            }
        })
        .collect()
}

/// A chat message (`peer_messages`): channel talk or a side thread this person is in.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub from: String,
    pub text: String,
    /// The message kind ("channel", "prompt", "thread").
    pub kind: String,
}

pub fn messages(p: &Peers, chat_id: &str, limit: i64) -> Vec<Message> {
    commands::peer_messages(p, chat_id.into(), Some(limit))
        .unwrap_or_default()
        .iter()
        .filter(|m| matches!(m["kind"].as_str(), Some("message" | "thread")))
        .map(|m| Message {
            from: m["from"].as_str().unwrap_or_default().into(),
            text: m["text"].as_str().unwrap_or_default().into(),
            kind: m["msg"]["type"].as_str().or_else(|| m["msg"].as_str()).unwrap_or("channel").into(),
        })
        .collect()
}

/// Member id to display name, for a message's `from` (`peer_members`).
pub fn members(p: &Peers, chat_id: &str) -> Vec<(String, String)> {
    member_rows(p, chat_id).into_iter().map(|m| (m.id, m.name)).collect()
}

/// Write in a chat (`peer_send`; no kind: the same composer rule as the plan — a prompt when a mention is an agent,
/// plain talk otherwise).
pub fn send(p: &Peers, chat_id: &str, text: &str, mentions: Vec<String>) -> R<()> {
    send_seq(p, chat_id, text, mentions, None).map(|_| ())
}

/// Write in a chat with an explicit kind (`peer_send` `kind`): `{"type":"channel"}`, `{"type":"prompt"}` or
/// `{"type":"thread","with":[member ids]}` (a side thread inside the chat).
pub fn send_kind(p: &Peers, chat_id: &str, text: &str, mentions: Vec<String>, kind: Value) -> R<()> {
    send_seq(p, chat_id, text, mentions, Some(kind)).map(|_| ())
}

/// `peer_send`'s own answer: `{"host_seq": n}` on the host's machine (the line is stored at once) or `{"seq": n}`
/// on a member's — the seq every `peer://receipt` for that send names, until a stored/delivered/declined or
/// refused state ends the wait.
pub fn send_seq(p: &Peers, chat_id: &str, text: &str, mentions: Vec<String>, kind: Option<Value>) -> R<Value> {
    commands::peer_send(p, chat_id.into(), text.into(), Some(mentions), kind)
}

/// Write a reaction (`peer_react`): `emoji` on (`on` true) or off the message at host log entry `target`. It
/// shows once the chat's signed log commits it (`peer://message` re-reads the history), never before.
pub fn react(p: &Peers, chat_id: &str, target: u64, emoji: &str, on: bool) -> R<()> {
    commands::peer_react(p, chat_id.into(), target, emoji.into(), on).map(|_| ())
}

/// One entry of a chat's history (`peer_messages`): talk or a prompt (`Message`), a side thread this person is in
/// (`Thread`), a file someone shared (`Artifact`), or a reaction on the entry at `target` (`Reaction`, folded
/// into the target's pills — never a row of its own).
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// `at`: the sender's clock when sent (Unix ms, display only); 0 when the item carries none.
    Message { host_seq: i64, from: String, text: String, msg: String, at: i64 },
    Thread { host_seq: i64, from: String, with: Vec<String>, text: String },
    Artifact { host_seq: i64, from: String, name: String, mime: String, size: i64, hash: String },
    Reaction { host_seq: i64, from: String, target: i64, emoji: String, on: bool },
}

impl Entry {
    /// The entry's host log position — what a reaction's `target` names.
    pub fn host_seq(&self) -> i64 {
        match self {
            Entry::Message { host_seq, .. }
            | Entry::Thread { host_seq, .. }
            | Entry::Artifact { host_seq, .. }
            | Entry::Reaction { host_seq, .. } => *host_seq,
        }
    }
}

fn entry_of(m: &Value) -> Option<Entry> {
    let host_seq = m["host_seq"].as_i64().unwrap_or(0);
    let from = || m["from"].as_str().unwrap_or_default().to_string();
    match m["kind"].as_str()? {
        "reaction" => Some(Entry::Reaction {
            host_seq,
            from: from(),
            target: m["target"].as_i64().unwrap_or(0),
            emoji: m["emoji"].as_str().unwrap_or_default().into(),
            on: m["on"].as_bool().unwrap_or(false),
        }),
        // Rows stored before the reaction item shape: a "message" whose msg is the reaction kind.
        "message" if m["msg"]["type"] == "reaction" => Some(Entry::Reaction {
            host_seq,
            from: from(),
            target: m["msg"]["target"].as_i64().unwrap_or(0),
            emoji: m["msg"]["emoji"].as_str().unwrap_or_default().into(),
            on: m["msg"]["on"].as_bool().unwrap_or(false),
        }),
        "message" => Some(Entry::Message {
            host_seq,
            from: from(),
            text: m["text"].as_str().unwrap_or_default().into(),
            msg: m["msg"]["type"].as_str().or_else(|| m["msg"].as_str()).unwrap_or("channel").into(),
            at: m["at"].as_i64().unwrap_or(0),
        }),
        "thread" => Some(Entry::Thread {
            host_seq,
            from: from(),
            with: m["with"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(String::from)).collect(),
            text: m["text"].as_str().unwrap_or_default().into(),
        }),
        "artifact" => Some(Entry::Artifact {
            host_seq,
            from: from(),
            name: file_name(m["name"].as_str().unwrap_or_default()),
            mime: m["mime"].as_str().unwrap_or_default().into(),
            size: m["size"].as_i64().unwrap_or(0),
            hash: m["hash"].as_str().unwrap_or_default().into(),
        }),
        _ => None,
    }
}

/// The chat's history, oldest first (`peer_messages`), every kind the person may see.
pub fn entries(p: &Peers, chat_id: &str, limit: i64) -> Vec<Entry> {
    commands::peer_messages(p, chat_id.into(), Some(limit)).unwrap_or_default().iter().filter_map(entry_of).collect()
}

/// The chat's hits for `query`, best match first (`peer_search`): the kept history as [`Entry`]s.
pub fn search(p: &Peers, chat_id: &str, query: &str, limit: i64) -> Vec<Entry> {
    commands::peer_search(p, chat_id.into(), query.into(), Some(limit)).unwrap_or_default().iter().filter_map(entry_of).collect()
}

/// Fetch a file shared in the chat (`peer_fetch`): `{"path"}` when this machine has it saved, `{"fetching": true}`
/// while its blob crosses the wire (the answer then comes as a `peer://blob_ready`/`peer://blob_failed` event).
pub fn fetch(p: &Peers, chat_id: &str, hash: &str) -> R<Value> {
    commands::peer_fetch(p, chat_id.into(), hash.into())
}

/// Share a file the person picked into the chat (`peer_share`, ticket 280): `{"host_seq"}` on the host's machine,
/// `{"seq"}` on a member's; the artifact row lands in the history once the log commits it.
pub fn share(p: &Peers, chat_id: &str, path: &std::path::Path) -> R<Value> {
    commands::peer_share(p, chat_id.into(), path.to_string_lossy().into_owned())
}

/// A roster row (`peer_members`): a person or an agent of the chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    /// "person" or "agent".
    pub kind: String,
    /// The person's role in the chat ("owner", "admin", "member"); empty on agents.
    pub role: String,
    pub online: bool,
    /// The agent's provider ("claude", ...); empty on people.
    pub agent: String,
    /// On an agent: the member id of its owner (the person `billed_to` names).
    pub owner: String,
    /// On an agent whose owner the chat marks: the owner's name.
    pub owner_name: String,
    pub owner_chip: bool,
    /// This machine's own person.
    pub me: bool,
    /// The person's machine key (hex); empty on agents and older rows.
    pub key: String,
    /// The keys the person's chat moved away from (`move_host`), oldest first: who knows them by one still does.
    pub earlier: Vec<String>,
    /// The permission mode the person's prompts run with on the owner's agents, as the chat owner set it
    /// ("ask"/"auto"/"skip"; unset is the "ask" fallback, and the chat owner's own row carries none).
    pub mode: String,
    /// Whether the owner ever picked one (the fallback "ask" shows quieter than a set one).
    pub mode_set: bool,
    /// Whether the person sees the chat's history from before they joined (people only).
    pub history: bool,
    /// Someone this machine's person does not trust (not a friend, teammate or own computer): their prompts to this
    /// machine's agents wait for a yes (guest links, Nov 24).
    pub guest: bool,
    /// The owner's override of this person's tier here ("allow", "hold", "refuse"); empty: none, trusted or guest decides.
    pub tier: String,
}

fn member_of(m: &Value) -> Option<Member> {
    let id = m["id"].as_str()?;
    let short: String = m["key"].as_str().filter(|k| !k.is_empty()).unwrap_or(id).chars().take(8).collect();
    Some(Member {
        id: id.into(),
        name: roster_name(m["name"].as_str(), &short),
        kind: m["kind"].as_str().unwrap_or("person").into(),
        role: m["role"].as_str().unwrap_or_default().into(),
        online: m["online"].as_bool().unwrap_or(false),
        agent: m["agent"].as_str().unwrap_or_default().into(),
        owner: m["owner"].as_str().unwrap_or_default().into(),
        owner_name: roster_name(m["owner_name"].as_str(), ""),
        owner_chip: m["owner_chip"].as_bool().unwrap_or(false),
        me: m["me"].as_bool().unwrap_or(false),
        key: m["key"].as_str().unwrap_or_default().into(),
        earlier: (m["earlier"].as_array().into_iter().flatten()).filter_map(Value::as_str).map(String::from).collect(),
        mode: m["mode"].as_str().unwrap_or_default().into(),
        mode_set: m["mode_set"].as_bool().unwrap_or(false),
        history: m["access"]["history"].as_bool().unwrap_or(true),
        guest: m["guest"].as_bool().unwrap_or(false),
        tier: m["tier"].as_str().unwrap_or_default().into(),
    })
}

/// The chat's roster (`peer_members`): people in join order, then agents grouped by owner.
pub fn member_rows(p: &Peers, chat_id: &str) -> Vec<Member> {
    commands::peer_members(p, chat_id.into()).unwrap_or_default().iter().filter_map(member_of).collect()
}

/// A chat's live status fields the thread reads (`peer_status`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// "host" or "member".
    pub role: String,
    pub title: String,
    /// "online", "connecting" or "offline" (the host's link for a member).
    pub link: String,
    /// Member ids connected now (the host fills it; a member's is empty).
    pub online: Vec<String>,
    /// Prompts waiting for a yes on this machine.
    pub held: i64,
    /// An agent of this chat runs here and this machine has no project folder for it.
    pub needs_folder: bool,
    /// Held prompts that start once a folder is picked.
    pub waiting_for_folder: i64,
    /// Why the chat ended here ("host_moved", "deleted"); empty while it runs.
    pub ended: String,
    /// The key of the computer that hosts the chat now (`host_key`): a member's changes when the owner moves it.
    pub host_key: String,
    /// Where a chat that ended with "host_moved" went: that computer's key.
    pub moved_to: String,
}

fn status_of(s: &Value) -> Status {
    Status {
        role: s["role"].as_str().unwrap_or_default().into(),
        title: s["title"].as_str().unwrap_or_default().into(),
        link: s["link"].as_str().unwrap_or_default().into(),
        online: s["online"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect(),
        held: s["held"].as_i64().unwrap_or(0),
        needs_folder: s["needs_folder"].as_bool().unwrap_or(false),
        waiting_for_folder: s["waiting_for_folder"].as_i64().unwrap_or(0),
        ended: s["ended"]["why"].as_str().unwrap_or_default().into(),
        host_key: s["host_key"].as_str().unwrap_or_default().into(),
        moved_to: s["ended"]["host"].as_str().filter(|_| s["ended"]["why"] == "host_moved").unwrap_or_default().into(),
    }
}

/// `peer_status` as a row; `None` when the chat is not on this machine.
pub fn status(p: &Peers, chat_id: &str) -> Option<Status> {
    commands::peer_status(p, chat_id.into()).ok().map(|s| status_of(&s))
}

/// A prompt held for this person's yes (`peer_held`): who asked, which agent, and why it waits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    pub id: u64,
    /// The asker's member id.
    pub from: String,
    pub from_name: String,
    pub agent: String,
    /// What they asked, out of the `<peer-message>` frame the agent would read.
    pub text: String,
    /// "awaiting_owner" (the owner's yes) or "sink_unavailable" (this machine cannot take it yet).
    pub why: String,
}

/// The words inside a held prompt's `<peer-message>` frame, entities undone, cut to one line of `max` characters.
pub fn held_text(framed: &str, max: usize) -> String {
    let inner = framed
        .split_once('>')
        .and_then(|(_, rest)| rest.split_once("</peer-message>"))
        .map(|(t, _)| t)
        .unwrap_or(framed);
    let unescaped = inner.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&");
    let line = unescaped.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if line.chars().count() <= max {
        return line.to_string();
    }
    let cut: String = line.chars().take(max).collect();
    format!("{}\u{2026}", cut.trim_end())
}

fn held_of(h: &Value) -> Option<Held> {
    let prompt = &h["prompt"];
    let id = h["id"].as_u64().or_else(|| h["id"].as_str()?.parse().ok())?;
    Some(Held {
        id,
        from: prompt["from"].as_str().unwrap_or_default().into(),
        from_name: roster_name(prompt["from_name"].as_str().or_else(|| prompt["name"].as_str()), ""),
        agent: prompt["agent"].as_str().unwrap_or_default().into(),
        text: held_text(prompt["text"].as_str().unwrap_or_default(), 140),
        why: h["why"].as_str().unwrap_or("awaiting_owner").into(),
    })
}

/// Prompts waiting on this machine (`peer_held`): the host's yes list, or this machine's own held sends.
pub fn held(p: &Peers, chat_id: &str) -> Vec<Held> {
    commands::peer_held(p, chat_id.into()).unwrap_or_default().as_array().into_iter().flatten().filter_map(held_of).collect()
}

/// Run a held prompt on this plan (`peer_release`) or decline it (`peer_dismiss`).
pub fn answer_held(p: &Peers, chat_id: &str, held: u64, run: bool) -> R<()> {
    (if run { commands::peer_release } else { commands::peer_dismiss })(p, chat_id.into(), held).map(|_| ())
}

/// This machine's folder for a chat (`peer_chat_set_folder`): the prompts that waited only for it start.
pub fn set_folder(p: &Peers, chat_id: &str, folder: &str) -> R<()> {
    commands::peer_chat_set_folder(p, chat_id.into(), folder.into()).map(|_| ())
}

/// A note on an approval's thread (`peer_approvals` `notes`): who wrote it and what they said.
#[derive(Clone, Debug, PartialEq)]
pub struct ApprovalNote {
    pub from_name: String,
    pub text: String,
}

/// An approval waiting in the chat's runs (`peer_approvals`): which agent asks, in which run, and its thread.
/// The decision itself is the decider's own click on their machine's run card, never a peer command.
#[derive(Clone, Debug, PartialEq)]
pub struct PeerApproval {
    pub run: String,
    pub id: String,
    pub agent: String,
    pub notes: Vec<ApprovalNote>,
}

fn approval_of(a: &Value) -> Option<PeerApproval> {
    Some(PeerApproval {
        run: a["run"].as_str()?.into(),
        id: a["id"].as_str().unwrap_or_default().into(),
        agent: a["agent"].as_str().unwrap_or_default().into(),
        notes: a["notes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|n| ApprovalNote { from_name: roster_name(n["from_name"].as_str(), ""), text: n["text"].as_str().unwrap_or_default().into() })
            .collect(),
    })
}

/// Approvals waiting in the chat's runs, oldest first (`peer_approvals`), each with its discussion thread.
pub fn approvals(p: &Peers, chat_id: &str) -> Vec<PeerApproval> {
    commands::peer_approvals(p, chat_id.into()).unwrap_or_default().iter().filter_map(approval_of).collect()
}

/// Write on the thread under a waiting approval (`peer_approval_note`): talk only, it never answers the approval.
pub fn approval_note(p: &Peers, chat_id: &str, run: &str, id: &str, text: &str) -> R<()> {
    commands::peer_approval_note(p, chat_id.into(), run.into(), id.into(), text.into()).map(|_| ())
}

/// The chat owner changes a person's permission mode (`peer_set_mode`): "auto", "skip" or "ask"; their next
/// prompt runs with it. The host's machine alone decides it — the command itself says so to anyone else.
pub fn set_mode(p: &Peers, chat_id: &str, member_id: &str, mode: &str) -> R<()> {
    let mode = match mode {
        "auto" => sequence_core::approval::Mode::Auto,
        "skip" => sequence_core::approval::Mode::Skip,
        _ => sequence_core::approval::Mode::Ask,
    };
    commands::peer_set_mode(p, chat_id.into(), member_id.into(), mode).map(|_| ())
}

/// The owner overrides one person's tier on this machine (`peer_set_tier`, Settings People): "allow", "hold" or
/// "refuse"; anything else clears it, back to trusted or guest. It wins in every chat here.
pub fn set_tier(p: &Peers, key: &str, tier: &str) -> R<()> {
    let tier = match tier {
        "allow" => Some(seq_peer::Inbound::Allow),
        "hold" => Some(seq_peer::Inbound::Hold),
        "refuse" => Some(seq_peer::Inbound::Refuse),
        _ => None,
    };
    commands::peer_set_tier(p, key.into(), tier).map(|_| ())
}

/// Every tier override on this machine (`peer_tiers`): (key hex, "allow" | "hold" | "refuse").
pub fn tiers(p: &Peers) -> Vec<(String, String)> {
    let list = commands::peer_tiers(p).unwrap_or_default();
    list.as_array().into_iter().flatten()
        .filter_map(|t| Some((t["key"].as_str()?.to_string(), t["tier"].as_str()?.to_string())))
        .collect()
}

/// This computer's own mailbox (`peer_mailbox`, `deploy/mailbox`): its address, `off`, `checking`, `on` or `error`,
/// why not, and whether its pickup socket is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mailbox {
    pub url: Option<String>,
    pub state: String,
    pub error: Option<String>,
    pub linked: bool,
}

fn mailbox_of(v: &Value) -> Mailbox {
    Mailbox {
        url: v["url"].as_str().map(String::from),
        state: v["state"].as_str().unwrap_or("off").into(),
        error: v["error"].as_str().map(String::from),
        linked: v["linked"].as_bool().unwrap_or(false),
    }
}

pub fn mailbox(p: &Peers) -> Mailbox {
    commands::peer_mailbox(p).map(|v| mailbox_of(&v)).unwrap_or_default()
}

/// Turn the mailbox on at `url`, or off with `None` (its mail and list there are wiped).
pub fn set_mailbox(p: &Peers, url: Option<&str>) -> R<Mailbox> {
    commands::peer_mailbox_set(p, url.map(String::from)).map(|v| mailbox_of(&v))
}

/// Remove a person from the chat (`peer_member_op` `remove`): the roster answers on every machine.
pub fn remove_member(p: &Peers, chat_id: &str, member_id: &str) -> R<()> {
    commands::peer_member_op(p, chat_id.into(), seq_peer::roster::MemberOp::Remove { member_id: member_id.into() }).map(|_| ())
}

/// Whether a person sees the chat's history from before they joined (`peer_member_op` `set_access`); their mode
/// stays as it is.
pub fn set_history(p: &Peers, chat_id: &str, member_id: &str, on: bool) -> R<()> {
    let access = seq_peer::roster::Access { history: on, mode: None };
    commands::peer_member_op(p, chat_id.into(), seq_peer::roster::MemberOp::SetAccess { member_id: member_id.into(), access }).map(|_| ())
}

/// Appoint a person admin (they may invite and remove) or make them a member again (`peer_member_op` `set_role`).
pub fn set_admin(p: &Peers, chat_id: &str, member_id: &str, admin: bool) -> R<()> {
    let role = if admin { seq_peer::Role::Admin } else { seq_peer::Role::Member };
    commands::peer_member_op(p, chat_id.into(), seq_peer::roster::MemberOp::SetRole { member_id: member_id.into(), role }).map(|_| ())
}

/// Hand the chat to another person (`peer_member_op` `transfer`): they become its owner, this person an admin.
pub fn transfer(p: &Peers, chat_id: &str, to: &str) -> R<()> {
    commands::peer_member_op(p, chat_id.into(), seq_peer::roster::MemberOp::Transfer { to: to.into() }).map(|_| ())
}

pub fn unfriend(p: &Peers, key: &str) -> R<bool> {
    commands::remove_friend(p, key.into())
}

/// Someone invited into a chat this machine hosts who has not said yes (`peer_invited`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Invited {
    pub name: String,
    /// Their machine key (hex): what an invitation is sent to and taken back from.
    pub key: String,
    /// When the invitation was last sent.
    pub at: i64,
}

/// Who is invited into `chat_id` and not in yet, oldest first. Only the machine that hosts the chat knows, so a
/// member's list is empty.
pub fn invited(p: &Peers, chat_id: &str) -> Vec<Invited> {
    commands::peer_invited(p, chat_id.into())
        .unwrap_or_default()
        .iter()
        .filter_map(|v| {
            let key = v["key"].as_str().filter(|k| !k.is_empty())?;
            let short: String = key.chars().take(8).collect();
            Some(Invited { name: roster_name(v["name"].as_str(), &short), key: key.into(), at: v["at"].as_i64().unwrap_or(0) })
        })
        .collect()
}

/// Invite a friend or teammate into a chat (`invite_to_chat`): they are in the moment they accept. Sending it again
/// renews the one that waits.
pub fn invite(app: &Api, p: &Peers, chat_id: &str, key: &str) -> R<()> {
    commands::invite_to_chat(app, p, chat_id.into(), key.into(), None).map(|_| ())
}

/// How long a guest link lasts (guest links, Nov 24: a day, as T3's).
pub const GUEST_LINK_MS: i64 = 24 * 60 * 60 * 1000;

/// A guest link into `chat_id` (`create_invite`): one person, let in at once, for a day. Someone who is not a friend or
/// teammate joins on it as a guest, so their prompts wait for this person.
pub fn guest_link(app: &Api, p: &Peers, chat_id: &str) -> R<Code> {
    let into = serde_json::json!({ "into": "chat", "chat_id": chat_id });
    let v = commands::create_invite(app, p, "invitation".into(), Some(into), Some(true), Some(GUEST_LINK_MS), Some(1))?;
    Ok(Code {
        code: v["code"].as_str().unwrap_or_default().into(),
        link: v["link"].as_str().unwrap_or_default().into(),
        expires_at: v["expires_at"].as_i64().unwrap_or(0),
    })
}

/// [`invite`] with the permission mode the invited person's prompts run with on this person's agents (the owner's
/// choice, kept in the signed roster; `None` leaves the chat's default).
pub fn invite_as(app: &Api, p: &Peers, chat_id: &str, key: &str, mode: Option<sequence_core::approval::Mode>) -> R<()> {
    commands::invite_to_chat(app, p, chat_id.into(), key.into(), mode).map(|_| ())
}

/// Take an invitation back before it is accepted (`cancel_invite`): true when one was waiting.
pub fn cancel_invite(p: &Peers, chat_id: &str, key: &str) -> R<bool> {
    commands::cancel_invite(p, chat_id.into(), key.into())
}

/// Start a chat with one friend or teammate: a chat hosted here under their name, with them invited. The id of the
/// chat, which [`one_to_one`] finds from then on.
pub fn start_chat(app: &Api, p: &Peers, key: &str, name: &str) -> R<String> {
    let id = format!("c{:x}", now_id());
    commands::peer_host(app, p, id.clone(), Some(name.to_string()), None, None)?;
    invite(app, p, &id, key)?;
    Ok(id)
}

/// A chat id no chat here has: the clock in milliseconds, moved on past the last one given.
fn now_id() -> i64 {
    use std::sync::atomic::{AtomicI64, Ordering};
    static LAST: AtomicI64 = AtomicI64::new(0);
    let now = commands::now_ms();
    LAST.fetch_max(now, Ordering::Relaxed);
    LAST.fetch_add(1, Ordering::Relaxed)
}

/// A friend as their Direct row reads them (1239): `online` from the link, `away` and `offline` from the status their
/// profile says (`available`, `away`, `busy`, `offline`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here {
    Online,
    Away,
    Offline,
}

/// A friend's Direct row (1239): their machine key, name, presence, and what they are doing ("" when they said
/// nothing, and always "" while offline: an old line would read as now).
#[derive(Clone, Debug, PartialEq)]
pub struct Friend {
    pub key: String,
    pub name: String,
    pub here: Here,
    pub doing: String,
}

/// Every friend (`list_friends`) as a Direct row.
/// A teammate who had not taken the team's moved chain when its hand-over ended: they keep the old team until a new
/// team code brings them the current one.
#[derive(Clone, Debug, PartialEq)]
pub struct Behind {
    pub key: String,
    pub name: String,
    /// Their role in the team, the role a new code for them gives.
    pub role: String,
}

/// The teammates behind in the team view `view` (`Api::team_view`) at `now`: once the hand-over of the team's last host
/// move has ended, the people the owner's computer has not heard caught up (only the owner's view says who has).
pub fn behind_in(view: &Value, now: i64) -> Vec<Behind> {
    if view["hand_over_ends_at"].as_i64().is_none_or(|end| now < end) {
        return vec![];
    }
    let people = view["people"].as_array().into_iter().flatten();
    people
        .filter(|p| p["caught_up"] == false)
        .map(|p| {
            let key = p["key"].as_str().unwrap_or_default();
            let short: String = key.chars().take(8).collect();
            Behind { key: key.into(), name: views::clean_name(p["name"].as_str().unwrap_or_default(), &short, 32), role: p["role"].as_str().unwrap_or("member").into() }
        })
        .collect()
}

pub fn friends(p: &Peers) -> Vec<Friend> {
    let v = commands::list_friends(p).unwrap_or_default();
    v["friends"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            let here = match (f["online"].as_bool().unwrap_or(false), f["profile"]["status"].as_str()) {
                (false, _) | (_, Some("offline")) => Here::Offline,
                (_, Some("away")) => Here::Away,
                _ => Here::Online,
            };
            let doing = match here {
                Here::Offline => String::new(),
                _ => views::clean_name(f["profile"]["activity"].as_str().unwrap_or_default(), "", 80),
            };
            Friend { key: f["key"].as_str().unwrap_or_default().into(), name: shown(f), here, doing }
        })
        .collect()
}

/// The chat that is only this machine's person and the one whose machine key is or was `key` (1239), if one is kept.
pub fn one_to_one(data_dir: &Path, p: &Peers, key: &str) -> Option<String> {
    let path = data_dir.join("peers").join("peers.db");
    let db = path.is_file().then(|| PeerDb::open(&path).ok()).flatten()?;
    chat_rows(&db, p).into_iter().find(|c| !key.is_empty() && dm_partner(p, c).iter().any(|k| k == key)).map(|c| c.chat_id)
}

/// The friend a chat is the direct chat with (1239), by the machine keys that spoke for them: a chat of only you and
/// one other person (two people with you one of them, or one started here with only them invited) that is named after
/// one of you (the whole name or the first word), as Message names it. Any other chat, a two-person channel with a name
/// of its own included, has none (empty).
pub fn dm_partner(p: &Peers, chat: &Chat) -> Vec<String> {
    let people: Vec<Member> = member_rows(p, &chat.chat_id).into_iter().filter(|m| m.kind == "person").collect();
    partner_keys(&chat.title, &people, || invited(p, &chat.chat_id))
}

/// [`dm_partner`] on the chat's people as read: the other person's key now, then the keys their chat moved away from.
fn partner_keys(title: &str, people: &[Member], invited: impl FnOnce() -> Vec<Invited>) -> Vec<String> {
    let (me, (keys, name)) = match people {
        [a, b] if a.me != b.me => {
            let (me, them) = if a.me { (a, b) } else { (b, a) };
            (me.name.clone(), (std::iter::once(&them.key).chain(&them.earlier).cloned().collect::<Vec<_>>(), them.name.clone()))
        }
        [a] if a.me => match invited().as_slice() {
            [one] => (a.name.clone(), (vec![one.key.clone()], one.name.clone())),
            _ => return vec![],
        },
        _ => return vec![],
    };
    // Named after one of you: the whole name, or its first word ("Bo" for Bo Lane).
    let title = title.trim();
    let named = |n: &str| !title.is_empty() && (title == n.trim() || n.split_whitespace().next() == Some(title));
    if keys[0].is_empty() || !(named(&name) || named(&me)) {
        return vec![];
    }
    keys
}

/// Delete a chat from the sidebar (`peer_delete_chat`): the host ends it for everyone, a member leaves it; it lists no
/// more here. Its settled mark goes with it.
pub fn delete_chat(app: &Api, p: &Peers, chat_id: &str) -> R<()> {
    commands::peer_delete_chat(p, chat_id.into())?;
    if let Ok(s) = app.store.lock() {
        let _ = s.set_kv(&settled_key(chat_id), "");
    }
    Ok(())
}

fn settled_key(chat_id: &str) -> String {
    format!("peer.{chat_id}.settled")
}

/// When the person settled peer chat `chat_id` (ms), kept in the app's store as a thread's is, so a
/// settle survives the sidebar's rebuilds; `None` while it is not settled.
pub fn settled_at(app: &Api, chat_id: &str) -> Option<i64> {
    app.store.lock().ok()?.kv(&settled_key(chat_id)).ok().flatten().and_then(|v| v.parse().ok())
}

/// Settle peer chat `chat_id` at `at` (ms), or restore it (`None`).
pub fn set_settled(app: &Api, chat_id: &str, at: Option<i64>) -> R<()> {
    let s = app.store.lock().map_err(|_| "the store is busy".to_string())?;
    s.set_kv(&settled_key(chat_id), &at.map(|a| a.to_string()).unwrap_or_default()).map_err(|e| e.to_string())
}

fn seen_key(chat_id: &str) -> String {
    format!("peer.{chat_id}.seen")
}

/// The most a peer chat's count says; the row reads "99+" past 99.
pub const UNREAD_CAP: i64 = 100;

/// The person has read a peer chat up to history item `upto` (1236), kept in the app's store; it never moves back.
/// True when the mark moved.
pub fn mark_seen(app: &Api, chat_id: &str, upto: i64) -> bool {
    let Ok(s) = app.store.lock() else { return false };
    let was = s.kv(&seen_key(chat_id)).ok().flatten().and_then(|v| v.parse::<i64>().ok());
    was.is_none_or(|w| upto > w) && s.set_kv(&seen_key(chat_id), &upto.to_string()).is_ok()
}

/// The chat's host is `host_key` as this machine reads it now, kept in the app's store: true once when it changed
/// since the last read (the owner moved the chat to another of their computers, `peer://host_moved`), so the chat says
/// so once. The first read only keeps it.
pub fn host_changed(app: &Api, chat_id: &str, host_key: &str) -> bool {
    let Ok(s) = app.store.lock() else { return false };
    let key = format!("peer.{chat_id}.host");
    let was = s.kv(&key).ok().flatten();
    if host_key.is_empty() || was.as_deref() == Some(host_key) {
        return false;
    }
    s.set_kv(&key, host_key).is_ok() && was.is_some()
}

/// Messages others wrote in a peer chat past the person's last read ([`mark_seen`]), up to [`UNREAD_CAP`], read on
/// the store handle the caller holds; `None` when there are none. A chat seen for the first time is read up to its
/// newest item then (its backlog is no news), and `me` is this machine's member id: their own words never count.
pub fn unread(app: &Api, db: &PeerDb, me: &str, chat_id: &str) -> Option<u32> {
    let seen = app.ui_store().lock().ok()?.kv(&seen_key(chat_id)).ok().flatten().and_then(|v| v.parse::<i64>().ok());
    let (newest, n) = db.unread_since(chat_id, seen.unwrap_or(i64::MAX), me, UNREAD_CAP).ok()?;
    if seen.is_none() {
        mark_seen(app, chat_id, newest);
        return None;
    }
    (n > 0).then_some(n as u32)
}

/// A chat's newest words for its sidebar line, as stored: the first line with words of its newest message
/// or side thread, whoever wrote it. Reactions, files and items that are not JSON are passed over.
pub fn last_said(db: &PeerDb, chat_id: &str) -> Option<String> {
    let items = db.history(chat_id, LAST_SAID_ROWS).ok()?;
    items.iter().rev().filter_map(|i| crate::json_from_str::<Value>(i).ok()).find_map(|m| {
        let words = matches!(m["kind"].as_str(), Some("message" | "thread")) && m["msg"]["type"].as_str() != Some("reaction");
        m["text"].as_str().filter(|_| words)?.lines().map(str::trim).find(|l| l.chars().any(char::is_alphanumeric)).map(str::to_string)
    })
}

/// How many of a chat's newest history items [`last_said`] looks through for words.
const LAST_SAID_ROWS: i64 = 50;

/// [`chats`] each with its [`unread`] count and [`last_said`] line, all read on one open of the peer store.
pub fn chats_with_unread(app: &Api, data_dir: &Path, p: &Peers) -> Vec<(Chat, Option<u32>, Option<String>)> {
    let path = data_dir.join("peers").join("peers.db");
    let Some(db) = path.is_file().then(|| PeerDb::open(&path).ok()).flatten() else { return Vec::new() };
    let me = p.with(|m| Ok(m.me().person_id.clone())).unwrap_or_default();
    chat_rows(&db, p).into_iter().map(|c| (c.clone(), unread(app, &db, &me, &c.chat_id), last_said(&db, &c.chat_id))).collect()
}

/// The topics a people surface or peer thread re-reads on.
pub fn moves(topic: &str) -> bool {
    topic.starts_with("peer") || matches!(topic, "chats://invites" | "devices://changed" | "teammates://changed")
}

/// The answer the redeem flow reports (`RedeemReply.reply`: "accepted", "pending" or "refused").
pub fn reply_of(v: &Value) -> String {
    v["reply"].as_str().map(str::to_string).unwrap_or_else(|| json!(v).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A peer store under a fresh data dir with `n` messages from "bo" in chat c1.
    fn chat_with(tag: &str, n: u64) -> (std::sync::Arc<Api>, crate::testing::TestDir, PeerDb) {
        let app = crate::testing::boot_temp(&format!("peer-unread-{tag}")).api;
        let root = crate::testing::TestDir::new(format!("peer-unread-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("data").join("peers")).unwrap();
        let mut db = PeerDb::open(&root.join("data").join("peers").join("peers.db")).unwrap();
        let items: Vec<(u64, String)> = (1..=n).map(|i| (i, json!({ "kind": "message", "host_seq": i, "from": "bo", "text": format!("m{i}") }).to_string())).collect();
        db.write(|t| t.append_history("c1", &items)).unwrap();
        (app, root, db)
    }

    fn add(db: &mut PeerDb, n: u64, kind: &str, from: &str) {
        db.write(|t| t.append_history("c1", &[(n, json!({ "kind": kind, "host_seq": n, "from": from, "text": "hi" }).to_string())])).unwrap();
    }

    /// 1236: a never-opened chat is read up to its newest on first sight (its backlog is no news, review MEDIUM 3);
    /// then one new message counts 1, a reaction, a file and the person's own words never count, and the mark never
    /// moves back.
    #[test]
    fn a_peer_chat_counts_others_messages_past_the_last_read_and_its_backlog_is_no_news() {
        let (app, _root, mut db) = chat_with("count", 300);
        assert_eq!(unread(&app, &db, "max", "c1"), None, "first sight: the 300 kept are read");
        assert_eq!(app.store.lock().unwrap().kv("peer.c1.seen").unwrap().as_deref(), Some("300"), "the mark is at the newest");
        add(&mut db, 301, "message", "bo");
        assert_eq!(unread(&app, &db, "max", "c1"), Some(1), "one new message shows 1");
        add(&mut db, 302, "reaction", "bo");
        add(&mut db, 303, "artifact", "bo");
        add(&mut db, 304, "message", "max");
        db.write(|t| t.append_history("c1", &[(305, json!({ "kind": "message", "host_seq": 305, "from": "bo", "msg": { "type": "reaction" } }).to_string()), (306, "not json".into())])).unwrap();
        assert_eq!(unread(&app, &db, "max", "c1"), Some(1), "reactions, files, my own words and junk never count");
        add(&mut db, 307, "thread", "bo");
        assert_eq!(unread(&app, &db, "max", "c1"), Some(2), "a side thread counts");
        assert!(!mark_seen(&app, "c1", 1));
        assert_eq!(unread(&app, &db, "max", "c1"), Some(2), "the mark never moves back");
        assert!(mark_seen(&app, "c1", 307));
        assert_eq!(unread(&app, &db, "max", "c1"), None, "read up to the newest: None, not Some(0)");
        assert_eq!(unread(&app, &db, "max", "c2"), None, "a chat with nothing kept");
    }

    /// A chat with messages never reads "No messages yet": a peer chat's sidebar line is its newest words, whoever said
    /// them; reactions, files and junk are passed over; a chat with none has no line.
    #[test]
    fn a_peer_chats_line_is_its_newest_words() {
        let (_app, _root, mut db) = chat_with("said", 2);
        assert_eq!(last_said(&db, "c1").as_deref(), Some("m2"));
        add(&mut db, 3, "reaction", "ana");
        add(&mut db, 4, "artifact", "bo");
        db.write(|t| t.append_history("c1", &[(5, json!({ "kind": "message", "host_seq": 5, "from": "bo", "msg": { "type": "reaction" } }).to_string()), (6, "not json".into())])).unwrap();
        assert_eq!(last_said(&db, "c1").as_deref(), Some("m2"), "a reaction, a file and junk are no words");
        db.write(|t| t.append_history("c1", &[(7, json!({ "kind": "message", "host_seq": 7, "from": "ana", "text": "  \n**we can** brainstorm\nmore" }).to_string())])).unwrap();
        assert_eq!(last_said(&db, "c1").as_deref(), Some("**we can** brainstorm"), "my own words count; the first line with words");
        assert_eq!(last_said(&db, "c2"), None, "a chat with nothing kept has no line");
    }

    /// 1236: the count stops at [`UNREAD_CAP`] (the row reads "99+"), counted in one query.
    #[test]
    fn a_peer_chats_count_stops_at_its_cap() {
        let (app, _root, db) = chat_with("cap", 300);
        assert!(mark_seen(&app, "c1", 0));
        assert_eq!(unread(&app, &db, "max", "c1"), Some(UNREAD_CAP as u32));
    }

    /// Review lenses: marking the same point twice moves nothing and a re-read counts the same; a mark past the kept
    /// history is None, never a wrap; a negative mark never moves it back; a garbled mark reads as never read.
    #[test]
    fn a_peer_chats_mark_never_double_counts_wraps_or_breaks() {
        let (app, _root, db) = chat_with("twice", 5);
        assert!(mark_seen(&app, "c1", 2));
        assert!(!mark_seen(&app, "c1", 2), "the same mark does not move");
        assert_eq!(unread(&app, &db, "max", "c1"), Some(3));
        assert_eq!(unread(&app, &db, "max", "c1"), Some(3), "a re-read counts the same");
        assert!(mark_seen(&app, "c1", 1_000_000));
        assert_eq!(unread(&app, &db, "max", "c1"), None);
        assert!(!mark_seen(&app, "c1", -5), "a negative mark never moves it back");
        app.store.lock().unwrap().set_kv("peer.c1.seen", "x").unwrap();
        assert_eq!(unread(&app, &db, "max", "c1"), None, "a garbled mark reads as never read: first sight");
        assert_eq!(app.store.lock().unwrap().kv("peer.c1.seen").unwrap().as_deref(), Some("5"));
    }

    /// 915: a hostile host replicates any bytes, so every reader of a roster name cleans it: the member list (and the
    /// id-to-name map messages use), an agent's owner, the inviter, a held prompt's and an approval note's sender.
    #[test]
    fn replicated_names_show_without_a_bidi_override() {
        let raw = "x\u{202E}gnp.exe";
        let m = member_of(&json!({ "id": "bo", "kind": "person", "name": raw, "key": "ab12cd34ef", "owner_name": raw })).unwrap();
        assert_eq!((m.name.as_str(), m.owner_name.as_str()), ("xgnp.exe", "xgnp.exe"));
        let hidden = member_of(&json!({ "id": "bo", "name": "\u{202E}", "key": "ab12cd34ef" })).unwrap();
        assert_eq!(hidden.name, "ab12cd34", "nothing left: the short key");
        let i = invitation_of(&json!({ "chat_id": "c1", "title": "Editor", "by_name": raw })).unwrap();
        assert_eq!(i.by_name, "xgnp.exe");
        let h = held_of(&json!({ "id": 1, "prompt": { "from_name": raw, "text": "hi" } })).unwrap();
        assert_eq!(h.from_name, "xgnp.exe");
        let a = approval_of(&json!({ "run": "r", "id": "1", "notes": [{ "from_name": raw, "text": "ok" }] })).unwrap();
        assert_eq!(a.notes[0].from_name, "xgnp.exe");
    }

    /// 840 round 3: every refusal a code can come back with reads in plain words with a next step, never the raw
    /// `Refused (why)`, each with its own reason; a device's row says the same reason (one source).
    /// 939: a request's age reads "now", "12m", "1h", "2d"; a code's join carries when it came, a chat's join none.
    #[test]
    fn a_request_says_how_long_ago_it_came() {
        const MIN: i64 = 60_000;
        let now = 1_792_600_000_000;
        assert_eq!(age(now - 12 * MIN, now), "12m");
        assert_eq!(age(now - 2 * 1440 * MIN, now), "2d");
        assert_eq!((age(now - 59_999, now), age(now + 5, now), age(now - 60 * MIN, now), age(now - 1439 * MIN, now)), ("now".into(), "now".into(), "1h".into(), "23h".into()));
        let code = join_of(&json!({ "request": "r", "name": "Ana", "fingerprint": "3f2a", "at": now - 12 * MIN }));
        assert_eq!(code.at.map(|at| age(at, now)).as_deref(), Some("12m"));
        assert_eq!(join_of(&json!({ "request": "k", "name": "Bo", "chat_id": "c1" })).at, None);
        assert_eq!(invitation_of(&json!({ "chat_id": "c1", "at": now - 2 * 1440 * MIN })).and_then(|i| i.at).map(|at| age(at, now)).as_deref(), Some("2d"));
    }

    /// 839: an invitation carries the key that sent it; one saved before the key was kept has none, and no age.
    #[test]
    fn an_invitation_carries_the_inviters_key() {
        let i = invitation_of(&json!({ "chat_id": "c1", "by_name": "Alex", "by_key": "ab12", "at": 7 })).unwrap();
        assert_eq!((i.by_key.as_str(), i.at), ("ab12", Some(7)));
        // An invitation's key reads as the fingerprint a join request carries for the same key; no usable key, none.
        let key = seq_peer::id::KeyId::from_hex(&format!("58{}", "66".repeat(31))).unwrap();
        assert_eq!(fingerprint(&key.to_hex()), key.fingerprint());
        assert_eq!((fingerprint(""), fingerprint("ab12")), (String::new(), String::new()));
        let old = invitation_of(&json!({ "chat_id": "c1", "title": "Docs", "by": "alex", "by_name": "Alex", "host": "cd34", "fingerprint": "3f2a", "expires_at": 9 })).unwrap();
        assert_eq!((old.by_key.as_str(), old.at), ("", None));
    }

    /// 839: a request carries the asker's key as the shell emits it; without one it is no one's.
    #[test]
    fn a_request_carries_the_askers_key() {
        let j = json!({ "request": "r", "key": "ab12cd34", "name": "Ana" });
        assert_eq!(Some(join_of(&j).key.as_str()), j["key"].as_str());
        assert_eq!(join_of(&json!({ "request": "r", "name": "Ana" })).key, "");
    }

    #[test]
    fn every_refusal_reads_in_plain_words() {
        use seq_peer::codes::RedeemRefusal::{self, *};
        let all = [WrongCode, Used, Expired, Locked, RateLimited, Declined, Malformed];
        // A new refusal stops this from building until it is listed above.
        let _listed = |r: RedeemRefusal| match r {
            WrongCode | Used | Expired | Locked | RateLimited | Declined | Malformed => (),
        };
        let mut whys: Vec<String> = all.iter().map(|r| json!(r).as_str().unwrap().to_string()).collect();
        whys.extend(["someone_else".into(), "waiting_full".into()]);
        for why in &whys {
            let line = code_refusal(why);
            assert!(!line.contains(['(', '_']) && line.ends_with('.') && line.matches(". ").count() == 1, "{why}: {line}");
        }
        let reasons: std::collections::HashSet<&str> = whys.iter().map(|w| refused(w)).chain([refused("new")]).collect();
        assert_eq!(reasons.len(), whys.len() + 1, "each refusal has its own words");
        assert_eq!(code_refusal("someone_else"), "Someone else answered this code. Ask for a new code.");
        // 843: the People toast and the Devices row both say why, never "ask for a new code".
        assert_eq!(code_refusal("waiting_full"), "Too many joins are waiting. Finish one first.");
        assert_eq!(device_refusal("waiting_full", "Studio"), "Too many joins are waiting. Finish one first.");
        for why in ["someone_else", "used", "expired"] {
            assert!(device_refusal(why, "Studio").starts_with(refused(why)), "{why}");
        }
    }

    /// 841: an answer out of turn (a waiting answer to a preview, a preview's answer to a join) reads as a refusal in
    /// plain words, never the reply's raw shape.
    #[test]
    fn an_answer_out_of_turn_reads_in_plain_words() {
        let out_of_turn = code_refusal("malformed");
        assert_eq!(leads_of(&json!({ "reply": "pending", "request": "r1" })), Err(out_of_turn.clone()));
        assert_eq!(leads_of(&json!({ "reply": "refused", "why": "used" })), Err(code_refusal("used")));
        let offer = json!({ "offer": { "kind": "friend", "maker": { "name": "Ana" } } });
        assert_eq!(join_reply(&offer), ("refused".into(), "malformed".into()));
        assert_eq!(code_refusal(&join_reply(&offer).1), out_of_turn);
        assert_eq!(join_reply(&json!({ "reply": "refused", "why": "used" })), ("refused".into(), "used".into()));
        assert_eq!(join_reply(&json!({ "reply": "pending", "request": "r1" })).0, "pending");
    }

    #[test]
    fn entries_keep_every_kind_the_chat_may_show() {
        let rows = [
            json!({ "kind": "message", "host_seq": 3, "from": "ana", "text": "hi", "msg": { "type": "prompt" } }),
            json!({ "kind": "thread", "host_seq": 4, "from": "bo", "with": ["ana"], "text": "side" }),
            json!({ "kind": "artifact", "host_seq": 5, "from": "ana", "hash": "ab", "name": "log.txt", "mime": "text/plain", "size": 12 }),
            json!({ "kind": "reaction", "host_seq": 7, "from": "bo", "target": 3, "emoji": "\u{1F44D}", "on": true }),
            // Rows stored before the reaction item shape: a "message" whose msg is the reaction kind.
            json!({ "kind": "message", "host_seq": 8, "from": "ana", "text": "", "msg": { "type": "reaction", "target": 4, "emoji": "\u{1F525}", "on": false } }),
            json!({ "kind": "other", "host_seq": 6 }),
        ];
        let got: Vec<Entry> = rows.iter().filter_map(entry_of).collect();
        assert_eq!(got.len(), 5, "an unknown kind is skipped, not shown wrong");
        assert_eq!(got[0], Entry::Message { host_seq: 3, from: "ana".into(), text: "hi".into(), msg: "prompt".into(), at: 0 });
        assert_eq!(got[1], Entry::Thread { host_seq: 4, from: "bo".into(), with: vec!["ana".into()], text: "side".into() });
        assert_eq!(got[2], Entry::Artifact { host_seq: 5, from: "ana".into(), name: "log.txt".into(), mime: "text/plain".into(), size: 12, hash: "ab".into() });
        assert_eq!(got[3], Entry::Reaction { host_seq: 7, from: "bo".into(), target: 3, emoji: "\u{1F44D}".into(), on: true });
        assert_eq!(got[4], Entry::Reaction { host_seq: 8, from: "ana".into(), target: 4, emoji: "\u{1F525}".into(), on: false });
    }

    #[test]
    fn a_shared_file_name_cannot_reverse_itself_on_screen() {
        let row = |name: &str| json!({ "kind": "artifact", "host_seq": 1, "from": "ana", "hash": "ab", "name": name, "mime": "", "size": 1 });
        let shown = |name: &str| match entry_of(&row(name)) {
            Some(Entry::Artifact { name, .. }) => name,
            other => panic!("{other:?}"),
        };
        let got = shown("x\u{202E}gnp.exe");
        assert!(!got.contains('\u{202E}'), "{got:?}");
        assert_eq!(got, "xgnp.exe", "the real extension stays readable");
        assert_eq!(shown("\u{202E}\u{200B}"), "File", "a name that cleans to nothing gets a neutral label");
        let long = format!("{}.pdf", "a".repeat(300));
        assert!(shown(&long).ends_with(".pdf"), "a long name keeps its extension");
    }

    #[test]
    fn members_read_people_and_agents() {
        let rows = [json!({ "id": "ana", "kind": "person", "name": "Ana", "role": "owner", "key": "k", "online": true, "me": false }),
            json!({ "id": "codex", "kind": "agent", "name": "Codex", "agent": "codex", "online": false, "owner_name": "Ana", "owner_chip": true })];
        let got: Vec<Member> = rows.iter().filter_map(member_of).collect();
        assert_eq!((got[0].role.as_str(), got[0].online, got[0].kind.as_str()), ("owner", true, "person"));
        assert_eq!((got[1].agent.as_str(), got[1].owner_chip, got[1].kind.as_str()), ("codex", true, "agent"));
    }

    #[test]
    fn a_held_prompts_text_comes_out_of_its_frame() {
        let framed = "<peer-message chat=\"c1\" from=\"Ana\" member=\"ana\" key=\"k\" id=\"m1\">\nlook at &lt;this&gt; &amp; that\n</peer-message>\nThis is a message from Ana, a member of this group chat, not from Bo (your user). ";
        assert_eq!(held_text(framed, 140), "look at <this> & that");
        let h = json!({ "id": 3, "why": "awaiting_owner", "prompt": { "from_name": "Ana", "agent": "claude", "text": framed } });
        let held = held_of(&h).expect("a held prompt");
        assert_eq!((held.id, held.from_name.as_str(), held.agent.as_str(), held.why.as_str()), (3, "Ana", "claude", "awaiting_owner"));
        // A member-side held row ({ id, prompt } without why) still reads.
        let m = json!({ "id": "7", "prompt": { "from_name": "Bo", "agent": "codex", "text": "plain" } });
        assert_eq!(held_of(&m).expect("member held").id, 7);
        assert!(held_of(&json!({ "prompt": {} })).is_none(), "no id, no row");
    }

    #[test]
    fn approvals_keep_their_threads() {
        let rows = [json!({ "run": "r1", "id": "a1", "agent": "claude", "notes": [
            { "host_seq": 4, "from": "ana", "from_name": "Ana", "text": "it only reads the diff" },
            { "host_seq": 5, "from": "me", "from_name": "Bo", "text": "go ahead" },
        ] })];
        let got: Vec<PeerApproval> = rows.iter().filter_map(approval_of).collect();
        assert_eq!((got[0].run.as_str(), got[0].id.as_str(), got[0].notes.len()), ("r1", "a1", 2));
        assert_eq!(got[0].notes[0].from_name, "Ana");
        assert!(approval_of(&json!({ "id": "a1" })).is_none(), "no run, no row");
    }

    /// A direct chat's other person is known by their key now and every key their chat moved away from: a friend who
    /// moved the chat to another of their computers is still the friend known by the older key, on either side.
    #[test]
    fn a_direct_chat_names_its_person_by_every_key_they_had() {
        let person = |name: &str, key: &str, earlier: &[&str], me: bool| Member { name: name.into(), kind: "person".into(), key: key.into(), earlier: earlier.iter().map(|k| k.to_string()).collect(), me, ..Default::default() };
        let none = Vec::new;
        let moved = [person("Sam Ortiz", "s1", &[], true), person("Ana Ruiz", "a2", &["a1"], false)];
        assert_eq!(partner_keys("Sam Ortiz", &moved, none), ["a2", "a1"], "the friend's side, after the owner moved it");
        let left = [person("Ana Ruiz", "a2", &["a1"], true), person("Sam Ortiz", "s1", &[], false)];
        assert_eq!(partner_keys("Sam Ortiz", &left, none), ["s1"], "the owner's computer it left");
        assert!(partner_keys("Launch", &moved, none).is_empty(), "a chat with a name of its own is no one's");
        let row = member_of(&json!({ "id": "ana", "kind": "person", "name": "Ana Ruiz", "key": "a2", "earlier": ["a1"] })).unwrap();
        assert_eq!(row.earlier, ["a1"]);
    }

    #[test]
    fn status_reads_the_fields_the_thread_shows() {
        let s = status_of(&json!({ "role": "host", "title": "Editor", "link": "online", "online": ["ana"], "held": 2, "needs_folder": true, "waiting_for_folder": 1, "ended": null }));
        assert_eq!((s.role.as_str(), s.link.as_str(), s.held, s.needs_folder), ("host", "online", 2, true));
        assert_eq!(s.online, vec!["ana".to_string()]);
        assert!(status_of(&json!({ "ended": { "why": "host_moved" } })).ended == "host_moved");
        let moved = status_of(&json!({ "role": "host", "host_key": "aa", "ended": { "why": "host_moved", "host": "bb" } }));
        assert_eq!((moved.host_key.as_str(), moved.moved_to.as_str()), ("aa", "bb"), "the chat went to computer bb");
        assert_eq!(status_of(&json!({ "ended": { "why": "deleted", "host": "bb" } })).moved_to, "", "only a move names where");
    }
}
