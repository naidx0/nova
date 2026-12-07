//! Workspaces: a team space (one company's, say) that links many projects and many git repos. Links are many-to-many:
//! a project or a repo can sit in several workspaces, and a workspace can reference other workspaces. Nothing is
//! exclusive and unlinking deletes nothing but the link.
//!
//! Access: people are invited to a workspace and/or a project (crate::members; a workspace's members are kept as the
//! members of the key `workspace:<id>`). A workspace invite covers the projects and repos linked into that workspace
//! (not workspaces it merely references); a project invite covers only that project. See `Store::access`.
use crate::members::{Invite, Member, MemberError, MemberTransport, Role};
use crate::store::{now, Store};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

type R<T> = std::result::Result<T, MemberError>;

/// The membership key for a workspace in `project_members` / `project_invites`.
pub fn member_key(ws: &str) -> String {
    format!("workspace:{ws}")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub icon_id: String,
    pub created_at: i64,
    pub projects: Vec<String>,
    pub repos: Vec<String>,
    /// Other workspaces this one references.
    pub links: Vec<String>,
    /// The person's Personal workspace: the same on all their computers, private, never deleted or shared.
    #[serde(default)]
    pub personal: bool,
    /// Shared with friends: the id of the workspace team that carries it between computers (`seq_peer::ws_invite`).
    #[serde(default)]
    pub team: Option<String>,
    /// Shared by another computer and joined here (this computer does not host it).
    #[serde(default)]
    pub joined: bool,
}

/// Personal's id on every computer of a device circle: a domain-separated hash of the circle's id (the hash of its
/// founding entry, `seq_peer::circle::Circle::id`), so no computer has to tell another.
pub fn personal_id(circle: &str) -> String {
    let h =
        crate::proof::sha256_hex(format!("sequence/v1/personal-workspace\n{circle}").as_bytes());
    format!("personal-{}", &h[..32])
}

/// The prefix of a Personal made before this computer is in a circle (local until re-keyed, `personal_local`).
const LOCAL: &str = "personal-local-";

/// The workspace a thread belongs to: the first that linked its project; else, for a thread made under another (a side
/// thread, a reply thread), its parent's, so it stays in the workspace its chat was made in; else Personal. A folder a
/// workspace links wins over the parent's workspace.
fn placed(project: &str, parent: &str) -> String {
    format!(
        "COALESCE((SELECT p.workspace FROM workspace_projects p WHERE p.project={project} AND IFNULL({project},'')<>''
           ORDER BY p.linked_at, p.workspace LIMIT 1), (SELECT up.workspace FROM threads up WHERE up.id={parent}),
           (SELECT id FROM workspaces WHERE personal=1))"
    )
}

/// The trigger that places a new thread as [`placed`] says.
fn placing_trigger() -> String {
    format!(
        "CREATE TRIGGER IF NOT EXISTS threads_workspace AFTER INSERT ON threads WHEN NEW.workspace IS NULL
         BEGIN UPDATE threads SET workspace={} WHERE id=NEW.id; END;",
        placed("NEW.project", "NEW.parent_id")
    )
}

/// Moves each thread made under another that sits in Personal, whose folder no workspace links, to its parent's
/// workspace when that is another; a level per pass, so a reply under a side thread follows it.
fn follow_parents(conn: &Connection) -> rusqlite::Result<()> {
    const PARENT: &str = "(SELECT up.workspace FROM threads up WHERE up.id=threads.parent_id)";
    for _ in 0..64 {
        let moved = conn.execute(
            &format!(
                "UPDATE threads SET workspace={PARENT}
                 WHERE parent_id IS NOT NULL AND workspace=(SELECT id FROM workspaces WHERE personal=1)
                   AND NOT EXISTS(SELECT 1 FROM workspace_projects p
                                  WHERE p.project=threads.project AND IFNULL(threads.project,'')<>'')
                   AND {PARENT} IS NOT NULL AND {PARENT}<>threads.workspace"
            ),
            [],
        )?;
        if moved == 0 {
            break;
        }
    }
    Ok(())
}

/// Thread `id` placed again as [`placed`] says, now that its parent or a link changed, if it still has the workspace
/// its old placement gave it (`was`): a thread put elsewhere (by hand, or by a link since removed) keeps its place, and
/// so does everything under it. Each thread under a moved one that shared its old workspace follows it the same way,
/// a parent before its children.
pub(crate) fn place_again(conn: &Connection, id: i64, was: &str) -> rusqlite::Result<()> {
    let put = format!(
        "UPDATE threads SET workspace={} WHERE id=?1 AND workspace=?2",
        placed("threads.project", "threads.parent_id")
    );
    let (mut next, mut seen) = (
        vec![(id, was.to_string())],
        std::collections::HashSet::new(),
    );
    while let Some((t, was)) = next.pop() {
        if !seen.insert(t) || conn.prepare_cached(&put)?.execute(params![t, was])? == 0 {
            continue;
        }
        let now: Option<String> =
            conn.query_row("SELECT workspace FROM threads WHERE id=?1", [t], |r| {
                r.get(0)
            })?;
        if now.as_deref() == Some(was.as_str()) {
            continue;
        }
        let mut kids = conn.prepare_cached("SELECT id FROM threads WHERE parent_id=?1")?;
        for k in kids.query_map([t], |r| r.get::<_, i64>(0))? {
            next.push((k?, was.clone()));
        }
    }
    Ok(())
}

/// The workspace [`placed`] gives thread `id` as a thread of its own, with no parent: where a copy that came before
/// its parent was put.
pub(crate) fn placed_alone(conn: &Connection, id: i64) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        &format!(
            "SELECT {} FROM threads WHERE id=?1",
            placed("threads.project", "NULL")
        ),
        [id],
        |r| r.get(0),
    )
    .optional()
    .map(Option::flatten)
}

/// On open, once: a store whose placing trigger predates a thread following its parent gets the new trigger, and the
/// side and reply threads the old one put in Personal under a chat in another workspace move to that workspace
/// ([`follow_parents`]). A store whose trigger reads the parent, or has none yet (the upgrade makes it), is left alone.
pub(crate) fn place_under_parents(conn: &Connection) -> rusqlite::Result<()> {
    let old = || -> rusqlite::Result<bool> {
        let sql: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='trigger' AND name='threads_workspace'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(sql.is_some_and(|s| !s.contains("parent_id")))
    };
    if !old()? {
        return Ok(());
    }
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
    // Another open of the same store may have done it while this one waited for the write lock.
    if old()? {
        tx.execute_batch(&format!(
            "DROP TRIGGER IF EXISTS threads_workspace; {}",
            placing_trigger()
        ))?;
        follow_parents(&tx)?;
    }
    tx.commit()
}

/// Schema 41: Personal and each thread placed; a new thread is placed as it is made. A store whose one workspace is
/// nobody else's (no other member, no open invite or link) adopts it as Personal, keeping its id, links and threads;
/// else Personal is made beside the others, owned by the store's owner. Either is local until re-keyed to a circle.
pub(crate) fn upgrade(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS workspaces_one_personal ON workspaces(personal) WHERE personal=1",
    )?;
    if !conn
        .prepare("SELECT 1 FROM workspaces WHERE personal=1")?
        .exists([])?
    {
        let ids: Vec<String> = conn
            .prepare("SELECT id FROM workspaces")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let shared = |id: &str| -> rusqlite::Result<bool> {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_members WHERE project=?1 AND role<>'owner')
                     OR EXISTS(SELECT 1 FROM project_invites WHERE project=?1 AND state='pending')
                     OR EXISTS(SELECT 1 FROM invite_links WHERE project=?1 AND state='open')",
                [member_key(id)],
                |r| r.get(0),
            )
        };
        match ids.as_slice() {
            [id] if !shared(id)? => {
                conn.execute(
                    "UPDATE workspaces SET personal=1, personal_local=1 WHERE id=?1",
                    [id],
                )?;
            }
            _ => {
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let id = format!(
                    "{LOCAL}{}",
                    &crate::proof::sha256_hex(format!("{seed}:{}", std::process::id()).as_bytes())
                        [..16]
                );
                // The store's owner: who owns the most of its projects and workspaces, else the app's `me`.
                let owner: String = conn
                    .query_row(
                        "SELECT member_id FROM project_members WHERE role='owner'
                         GROUP BY member_id ORDER BY COUNT(*) DESC, MIN(joined_at) LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .optional()?
                    .unwrap_or_else(|| "me".into());
                conn.execute(
                    "INSERT INTO workspaces(id,name,created_at,personal,personal_local) VALUES(?1,'Personal',?2,1,1)",
                    params![id, now()],
                )?;
                conn.execute(
                    "INSERT OR IGNORE INTO project_members(project,member_id,name,role,invited_by,joined_at) VALUES(?1,?2,?2,'owner',NULL,?3)",
                    params![member_key(&id), owner, now()],
                )?;
            }
        }
    }
    conn.execute_batch(&format!(
        "UPDATE threads SET workspace={} WHERE workspace IS NULL; {}",
        placed("threads.project", "NULL"),
        placing_trigger()
    ))?;
    follow_parents(conn)
}

/// What a link points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    Project,
    Repo,
    Workspace,
}

impl LinkKind {
    pub fn parse(s: &str) -> R<LinkKind> {
        match s.trim().to_ascii_lowercase().as_str() {
            "project" => Ok(LinkKind::Project),
            "repo" => Ok(LinkKind::Repo),
            "workspace" => Ok(LinkKind::Workspace),
            _ => Err(MemberError::BadId(format!(
                "{s}: use project, repo or workspace"
            ))),
        }
    }
    fn table(self) -> (&'static str, &'static str) {
        match self {
            LinkKind::Project => ("workspace_projects", "project"),
            LinkKind::Repo => ("workspace_repos", "repo"),
            LinkKind::Workspace => ("workspace_links", "other"),
        }
    }
}

fn slug(name: &str) -> String {
    let s: String = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let s = s
        .split('-')
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if s.is_empty() {
        "workspace".into()
    } else {
        s.chars().take(40).collect()
    }
}

fn name_ok(name: &str) -> R<&str> {
    let t = name.trim();
    if t.is_empty() || t.len() > 120 || t.chars().any(char::is_control) {
        return Err(MemberError::BadId(name.into()));
    }
    Ok(t)
}

impl Store {
    fn ws_list(&self, sql: &str, ws: &str) -> R<Vec<String>> {
        let mut s = self.conn.prepare_cached(sql)?;
        let v = s
            .query_map([ws], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    pub fn workspace(&self, id: &str) -> R<Option<Workspace>> {
        let row: Option<(String, String, i64, String, bool)> = self
            .conn
            .prepare_cached(
                "SELECT id,name,created_at,icon_id,personal FROM workspaces WHERE id=?1",
            )?
            .query_row([id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()?;
        let Some((id, name, created_at, icon_id, personal)) = row else {
            return Ok(None);
        };
        let team: Option<(String, bool)> = (self.conn)
            .prepare_cached("SELECT team, joined FROM workspace_teams WHERE workspace=?1")?
            .query_row([&id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let (team, joined) = team.map_or((None, false), |(t, j)| (Some(t), j));
        Ok(Some(Workspace {
            team,
            joined,
            projects: self.ws_list(
                "SELECT project FROM workspace_projects WHERE workspace=?1 ORDER BY project",
                &id,
            )?,
            repos: self.ws_list(
                "SELECT repo FROM workspace_repos WHERE workspace=?1 ORDER BY repo",
                &id,
            )?,
            links: self.ws_list(
                "SELECT other FROM workspace_links WHERE workspace=?1 ORDER BY other",
                &id,
            )?,
            id,
            name,
            icon_id,
            created_at,
            personal,
        }))
    }

    /// Personal's id (made by the schema 41 step, so every store has one).
    pub fn personal_workspace(&self) -> R<String> {
        Ok(self
            .conn
            .query_row("SELECT id FROM workspaces WHERE personal=1", [], |r| {
                r.get(0)
            })?)
    }

    /// When this computer founds or joins a device circle: a local Personal takes the circle's Personal id, with its
    /// links, members, threads and factories. Once only: a Personal already keyed to a circle keeps its id.
    pub fn rekey_personal(&self, circle: &str) -> R<String> {
        let old = self.personal_workspace()?;
        let local: bool = self.conn.query_row(
            "SELECT personal_local FROM workspaces WHERE id=?1",
            [&old],
            |r| r.get(0),
        )?;
        if !local {
            return Ok(old);
        }
        let new = personal_id(circle);
        let tx = self.conn.unchecked_transaction()?;
        for sql in [
            "UPDATE workspaces SET id=?2, personal_local=0 WHERE id=?1",
            "UPDATE workspace_projects SET workspace=?2 WHERE workspace=?1",
            "UPDATE workspace_repos SET workspace=?2 WHERE workspace=?1",
            "UPDATE workspace_links SET workspace=?2 WHERE workspace=?1",
            "UPDATE workspace_links SET other=?2 WHERE other=?1",
            "UPDATE threads SET workspace=?2 WHERE workspace=?1",
            "UPDATE factories SET workspace_id=?2 WHERE workspace_id=?1",
            "UPDATE project_members SET project='workspace:'||?2 WHERE project='workspace:'||?1",
            "UPDATE app_kv SET value=?2 WHERE key='workspace.current' AND value=?1",
        ] {
            tx.execute(sql, params![old, new])?;
        }
        tx.commit()?;
        Ok(new)
    }

    /// Personal is never deleted or shared.
    fn not_personal(&self, ws: &str, what: &str) -> R<()> {
        match self.workspace(ws)? {
            Some(w) if w.personal => Err(MemberError::NotAllowed(format!(
                "Personal cannot be {what}"
            ))),
            _ => Ok(()),
        }
    }

    /// Delete a workspace (its manager only): its links, members, invitations and any old join-link rows go, and its
    /// threads are placed again without it ([`placed`]): a side or reply thread goes to its chat's workspace, a thread
    /// whose folder another workspace links to that one, and the rest to Personal.
    pub fn delete_workspace(&self, ws: &str, by: &str) -> R<()> {
        self.not_personal(ws, "deleted")?;
        self.ws_manager(ws, by)?;
        let tx = self.conn.unchecked_transaction()?;
        // Its folder links go first; then each tree of its threads from the top, a parent before what is under it. A
        // thread in another workspace keeps it, and so does what is under it.
        tx.execute("DELETE FROM workspace_projects WHERE workspace=?1", [ws])?;
        let tops: Vec<i64> = tx
            .prepare(
                "SELECT t.id FROM threads t WHERE t.workspace=?1
                 AND NOT EXISTS(SELECT 1 FROM threads up WHERE up.id=t.parent_id AND up.workspace=?1)",
            )?
            .query_map([ws], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for t in tops {
            place_again(&tx, t, ws)?;
        }
        for sql in [
            // A ring of threads each under another, with no top (no product makes one).
            "UPDATE threads SET workspace=(SELECT id FROM workspaces WHERE personal=1) WHERE workspace=?1",
            "DELETE FROM workspace_repos WHERE workspace=?1",
            "DELETE FROM workspace_links WHERE workspace=?1 OR other=?1",
            "DELETE FROM project_members WHERE project='workspace:'||?1",
            "DELETE FROM project_invites WHERE project='workspace:'||?1",
            "DELETE FROM invite_links WHERE project='workspace:'||?1",
            "DELETE FROM workspaces WHERE id=?1",
            "DELETE FROM workspace_teams WHERE workspace=?1",
            // Its settings (`crate::workspace_rules`): a workspace made again under the name starts from Main.
            "DELETE FROM app_kv WHERE key='settings.workspace.'||?1",
        ] {
            tx.execute(sql, [ws])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Share a workspace this computer has with friends: link it to the workspace team that carries it. Personal, a
    /// joined workspace and one already shared are refused.
    pub fn share_workspace(&self, ws: &str, team: &str) -> R<Workspace> {
        self.not_personal(ws, "shared")?;
        let w = self
            .workspace(ws)?
            .ok_or_else(|| MemberError::NoSuchMember(format!("workspace {ws}")))?;
        if w.team.is_some() {
            return Err(MemberError::NotAllowed(format!(
                "workspace {ws} is shared already"
            )));
        }
        self.conn.execute(
            "INSERT INTO workspace_teams(workspace,team,joined) VALUES(?1,?2,0)",
            params![ws, team],
        )?;
        Ok(self.workspace(ws)?.expect("it is there"))
    }

    /// The local row of a workspace a friend's computer shared and this computer joined: made once per team, under a
    /// fresh local id (never the friend's id, never one of this person's own). It takes the chain's name when the host
    /// renames it; a name the store would refuse keeps the one there.
    pub fn joined_workspace(&self, team: &str, name: &str) -> R<Workspace> {
        let have: Option<String> = (self.conn)
            .query_row(
                "SELECT workspace FROM workspace_teams WHERE team=?1",
                [team],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(w) = have.map(|id| self.workspace(&id)).transpose()?.flatten() {
            return match name_ok(name) {
                Ok(n) if n != w.name => {
                    let sql = "UPDATE workspaces SET name=?2 WHERE id=?1";
                    self.conn.execute(sql, params![w.id, n])?;
                    Ok(self.workspace(&w.id)?.unwrap_or(w))
                }
                _ => Ok(w),
            };
        }
        let tx = self.conn.unchecked_transaction()?;
        let w = self.create_workspace(name, "me")?;
        tx.execute(
            "INSERT INTO workspace_teams(workspace,team,joined) VALUES(?1,?2,1)",
            params![w.id, team],
        )?;
        tx.commit()?;
        Ok(self.workspace(&w.id)?.expect("just made"))
    }

    /// The local row of a shared workspace this computer hosts (shared here or moved here from another of this
    /// person's computers): leaves an existing row for `team` intact (flipping `joined` off if it was joined before),
    /// or makes a fresh local row with `joined = 0` so workspace management commands work on the new host.
    pub fn hosted_workspace(&self, team: &str, name: &str) -> R<Workspace> {
        let have: Option<(String, bool)> = (self.conn)
            .query_row(
                "SELECT workspace, joined FROM workspace_teams WHERE team=?1",
                [team],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((id, joined)) = have {
            if joined {
                self.conn.execute(
                    "UPDATE workspace_teams SET joined=0 WHERE workspace=?1",
                    [&id],
                )?;
            }
            if let Some(w) = self.workspace(&id)? {
                return Ok(w);
            }
        }
        let label = name_ok(name).unwrap_or("Workspace");
        let tx = self.conn.unchecked_transaction()?;
        let w = self.create_workspace(label, "me")?;
        tx.execute(
            "INSERT INTO workspace_teams(workspace,team,joined) VALUES(?1,?2,0)",
            params![w.id, team],
        )?;
        tx.commit()?;
        Ok(self.workspace(&w.id)?.expect("just made"))
    }

    /// This computer is no longer in a shared workspace it joined: its local row goes. One it shares is never dropped.
    pub fn drop_joined_workspace(&self, team: &str) -> R<bool> {
        let ws: Option<String> = (self.conn)
            .query_row(
                "SELECT workspace FROM workspace_teams WHERE team=?1 AND joined=1",
                [team],
                |r| r.get(0),
            )
            .optional()?;
        let Some(ws) = ws else {
            return Ok(false);
        };
        self.delete_workspace(&ws, "me")?;
        Ok(true)
    }

    /// Every workspace, by name. With `person`, only those they are a member of (for the switcher).
    pub fn workspaces(&self, person: Option<&str>) -> R<Vec<Workspace>> {
        // Only the person's workspaces when one is named (a join, not a membership query per workspace).
        let ids: Vec<String> = {
            let mut s = self.conn.prepare_cached(
                "SELECT w.id FROM workspaces w WHERE ?1 IS NULL OR EXISTS(SELECT 1 FROM project_members m
                   WHERE m.project = 'workspace:' || w.id AND m.member_id = ?1)
                 ORDER BY w.name COLLATE NOCASE, w.id",
            )?;
            let v = s
                .query_map([person], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            v
        };
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            out.extend(self.workspace(&id)?);
        }
        Ok(out)
    }

    /// Create and name a workspace; `by` owns it. The id is a slug of the name, made unique.
    pub fn create_workspace(&self, name: &str, by: &str) -> R<Workspace> {
        let name = name_ok(name)?;
        let base = slug(name);
        let mut id = base.clone();
        let mut n = 1;
        while self.workspace(&id)?.is_some() {
            n += 1;
            id = format!("{base}-{n}");
        }
        self.conn.execute(
            "INSERT INTO workspaces(id,name,created_at) VALUES(?1,?2,?3)",
            params![id, name, now()],
        )?;
        self.ensure_owner(&member_key(&id), by, by)?;
        Ok(self.workspace(&id)?.expect("just created"))
    }

    fn ws_manager(&self, ws: &str, by: &str) -> R<()> {
        if self.workspace(ws)?.is_none() {
            return Err(MemberError::NoSuchMember(format!("workspace {ws}")));
        }
        match self.member(&member_key(ws), by)? {
            Some(m) if m.role >= Role::Admin => Ok(()),
            _ => Err(MemberError::NotAllowed(format!(
                "{by} cannot manage workspace {ws}"
            ))),
        }
    }

    pub fn rename_workspace(&self, ws: &str, by: &str, name: &str) -> R<Workspace> {
        let name = name_ok(name)?;
        self.ws_manager(ws, by)?;
        self.conn.execute(
            "UPDATE workspaces SET name=?2 WHERE id=?1",
            params![ws, name],
        )?;
        Ok(self.workspace(ws)?.expect("exists"))
    }

    /// Link (import) a project, a repo path, or another workspace into `ws`. Idempotent. Linking a project needs the
    /// actor to manage the workspace and, when the project has members, to be at least a member of the project (so no
    /// one pulls a project they cannot see into a space they control).
    pub fn workspace_link(&self, ws: &str, by: &str, kind: LinkKind, target: &str) -> R<Workspace> {
        let target = name_ok(target)?;
        self.ws_manager(ws, by)?;
        match kind {
            LinkKind::Project => {
                if !self.members(target)?.is_empty()
                    && self
                        .member(target, by)?
                        .is_none_or(|m| m.role < Role::Member)
                {
                    return Err(MemberError::NotAllowed(format!(
                        "{by} is not a member of {target}"
                    )));
                }
            }
            LinkKind::Workspace => {
                if target == ws || self.workspace(target)?.is_none() {
                    return Err(MemberError::BadId(target.into()));
                }
            }
            LinkKind::Repo => {}
        }
        let (table, col) = kind.table();
        self.conn.execute(
            &format!("INSERT OR IGNORE INTO {table}(workspace,{col},linked_at) VALUES(?1,?2,?3)"),
            params![ws, target, now()],
        )?;
        Ok(self.workspace(ws)?.expect("exists"))
    }

    pub fn workspace_unlink(&self, ws: &str, by: &str, kind: LinkKind, target: &str) -> R<bool> {
        self.ws_manager(ws, by)?;
        let (table, col) = kind.table();
        Ok(self.conn.execute(
            &format!("DELETE FROM {table} WHERE workspace=?1 AND {col}=?2"),
            params![ws, target.trim()],
        )? > 0)
    }

    /// Invite someone to a workspace (covers its linked projects and repos). Same invite and accept flow as a project.
    pub fn workspace_invite(
        &self,
        t: &dyn MemberTransport,
        ws: &str,
        by: &str,
        invitee: &str,
        role: Role,
    ) -> R<Invite> {
        if self.workspace(ws)?.is_none() {
            return Err(MemberError::NoSuchMember(format!("workspace {ws}")));
        }
        self.not_personal(ws, "shared")?;
        self.invite(t, &member_key(ws), by, invitee, role)
    }

    pub fn workspace_members(&self, ws: &str) -> R<Vec<Member>> {
        self.members(&member_key(ws))
    }

    /// Other human members of a workspace. Membership in the workspace itself gates the read;
    /// linked projects and referenced workspaces do not widen this roster.
    pub fn workspace_teammates(&self, ws: &str, person: &str) -> R<Vec<Member>> {
        self.require_access(&member_key(ws), person, Role::Viewer)?;
        Ok(self
            .members(&member_key(ws))?
            .into_iter()
            .filter(|member| member.member_id != person)
            .collect())
    }

    /// The workspaces a project is linked into: matched as one comparable folder key, so a `\\?\C:\...` or
    /// trailing-slash spelling of the folder the link was made with finds it too.
    pub fn workspaces_of_project(&self, project: &str) -> R<Vec<String>> {
        self.ws_list(
            &format!(
                "SELECT workspace FROM workspace_projects WHERE {}=?1 ORDER BY workspace",
                crate::store::project_key_sql("project")
            ),
            &crate::store::project_key(project),
        )
    }

    /// The workspace the thread lives in (`threads.workspace`; the insert trigger keeps it): the key the run path
    /// reads its admin policy under. `None` for a thread in no workspace (NULL) and for no such thread; only a failed
    /// read is an error.
    pub fn thread_workspace(&self, thread: i64) -> R<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT workspace FROM threads WHERE id=?1", [thread], |r| {
                r.get::<_, Option<String>>(0)
            })
            .optional()?
            .flatten())
    }

    /// Every thread's workspace (`threads.workspace`), by thread id: the sidebar lists a thread with no project only in
    /// its own workspace.
    pub fn thread_workspaces(&self) -> R<std::collections::HashMap<i64, String>> {
        let mut st = self
            .conn
            .prepare("SELECT id, workspace FROM threads WHERE workspace IS NOT NULL")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Places thread `thread` in workspace `workspace`: a thread made with no project belongs to the workspace it was
    /// made in, not to Personal. A workspace this store does not
    /// know changes nothing.
    pub fn set_thread_workspace(&self, thread: i64, workspace: &str) -> R<()> {
        self.conn.execute(
            "UPDATE threads SET workspace=?2 WHERE id=?1 AND EXISTS(SELECT 1 FROM workspaces WHERE id=?2)",
            params![thread, workspace],
        )?;
        Ok(())
    }

    /// The best role `person` holds over the workspaces linking `repo`; `None`: no access.
    pub fn repo_access(&self, repo: &str, person: &str) -> R<Option<Role>> {
        let mut best = None;
        for ws in self.ws_list("SELECT workspace FROM workspace_repos WHERE repo=?1", repo)? {
            best = best.max(self.member(&member_key(&ws), person)?.map(|m| m.role));
        }
        Ok(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::members::Loopback;

    /// Personal is the person's undeletable default, private until shared: delete and share refuse it, while another
    /// workspace deletes and its threads go back to Personal.
    #[test]
    fn personal_cannot_be_deleted_or_shared() {
        let s = Store::memory_db().unwrap();
        let personal = s.personal_workspace().unwrap();
        assert!(s.workspace(&personal).unwrap().unwrap().personal);
        let refused = |r: R<()>| matches!(r, Err(MemberError::NotAllowed(_)));
        assert!(refused(s.delete_workspace(&personal, "me")), "delete");
        assert!(
            refused(
                s.workspace_invite(&Loopback::default(), &personal, "me", "pat", Role::Member)
                    .map(drop)
            ),
            "an invite"
        );
        assert!(s.workspace(&personal).unwrap().is_some(), "still there");
        let team = s.create_workspace("Team", "me").unwrap().id;
        s.workspace_link(&team, "me", LinkKind::Project, "/p")
            .unwrap();
        let t = s
            .create_thread_as("t", "claude", None, "chat", Some("/p"))
            .unwrap();
        s.delete_workspace(&team, "me").unwrap();
        assert!(s.workspace(&team).unwrap().is_none());
        let ws: String = s
            .conn
            .query_row("SELECT workspace FROM threads WHERE id=?1", [t], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(
            ws, personal,
            "the deleted workspace's thread goes back to Personal"
        );
    }

    /// Deleting a workspace places each of its threads by the rule again, without it: a side thread in Lab because Lab
    /// linked its folder goes to its chat's workspace (Studio), and the reply under it follows; a thread whose folder Team
    /// links too goes to Team. Control: Lab's own chat goes to Personal, and its side thread with it.
    #[test]
    fn a_deleted_workspaces_threads_fall_back_as_the_placement_rule_says() {
        let s = Store::memory_db().unwrap();
        let studio = s.create_workspace("Studio", "me").unwrap().id;
        let lab = s.create_workspace("Lab", "me").unwrap().id;
        let team = s.create_workspace("Team", "me").unwrap().id;
        s.workspace_link(&lab, "me", LinkKind::Project, "/lab")
            .unwrap();
        s.workspace_link(&lab, "me", LinkKind::Project, "/shared")
            .unwrap();
        s.workspace_link(&team, "me", LinkKind::Project, "/shared")
            .unwrap();
        let chat = s.create_thread("planning", "claude", None).unwrap();
        s.set_thread_workspace(chat, &studio).unwrap();
        let under = |parent, folder: Option<&str>| {
            s.create_thread_as("t", "claude", parent, "chat", folder)
                .unwrap()
        };
        let side = under(Some(chat), Some("/lab"));
        let reply = under(Some(side), None);
        let shared = under(None, Some("/shared"));
        let own = under(None, Some("/lab"));
        let own_side = under(Some(own), None);
        let ws = |t| s.thread_workspace(t).unwrap().unwrap();
        for t in [side, reply, shared, own, own_side] {
            assert_eq!(ws(t), lab, "thread {t} starts in Lab");
        }
        s.delete_workspace(&lab, "me").unwrap();
        let personal = s.personal_workspace().unwrap();
        assert_eq!(ws(side), studio, "the side thread: its chat's");
        assert_eq!(ws(reply), studio, "the reply under it follows");
        assert_eq!(ws(shared), team, "a folder Team links too");
        assert_eq!(ws(own), personal, "control: Lab's own chat");
        assert_eq!(ws(own_side), personal, "and its side thread with it");
        assert_eq!(ws(chat), studio, "the chat stays");
    }

    /// Deleting a workspace changes the workspace of its own threads only. Under Lab's chat, a side thread put in Keep by
    /// hand, and one in Keep because Keep linked its folder before it unlinked it, stay in Keep; a thread of Lab under
    /// one of them follows its parent there. Lab's chat goes to Personal, and a tree in Studio is left as it was.
    #[test]
    fn deleting_a_workspace_moves_only_its_own_threads() {
        let s = Store::memory_db().unwrap();
        let studio = s.create_workspace("Studio", "me").unwrap().id;
        let lab = s.create_workspace("Lab", "me").unwrap().id;
        let keep = s.create_workspace("Keep", "me").unwrap().id;
        s.workspace_link(&lab, "me", LinkKind::Project, "/lab")
            .unwrap();
        s.workspace_link(&keep, "me", LinkKind::Project, "/old")
            .unwrap();
        let under = |parent, folder: Option<&str>| {
            s.create_thread_as("t", "claude", parent, "chat", folder)
                .unwrap()
        };
        let chat = under(None, Some("/lab"));
        let by_hand = under(Some(chat), None);
        s.set_thread_workspace(by_hand, &keep).unwrap();
        let grandchild = under(Some(by_hand), Some("/lab"));
        let was_linked = under(Some(chat), Some("/old"));
        s.workspace_unlink(&keep, "me", LinkKind::Project, "/old")
            .unwrap();
        let other = s.create_thread("elsewhere", "claude", None).unwrap();
        s.set_thread_workspace(other, &studio).unwrap();
        let other_side = under(Some(other), None);
        let ws = |t| s.thread_workspace(t).unwrap().unwrap();
        assert_eq!(
            [ws(chat), ws(by_hand), ws(grandchild), ws(was_linked)],
            [lab.clone(), keep.clone(), lab.clone(), keep.clone()],
            "before"
        );
        s.delete_workspace(&lab, "me").unwrap();
        assert_eq!(ws(by_hand), keep, "put in Keep by hand");
        assert_eq!(ws(was_linked), keep, "its folder's link removed since");
        assert_eq!(ws(grandchild), keep, "Lab's thread under it follows it");
        assert_eq!(ws(chat), s.personal_workspace().unwrap(), "Lab's chat");
        assert_eq!(
            [ws(other), ws(other_side)],
            [studio.clone(), studio],
            "another tree"
        );
    }

    /// A store as schema 40 left it: no Personal, no `threads.workspace`, no `workspaces.personal`.
    fn v40(s: &Store) {
        if s.conn
            .prepare("SELECT 1 FROM pragma_table_info('workspaces') WHERE name='personal_local'")
            .unwrap()
            .exists([])
            .unwrap()
        {
            s.conn
                .execute_batch("ALTER TABLE workspaces DROP COLUMN personal_local")
                .unwrap();
        }
        s.conn
            .execute_batch(
                "DROP TRIGGER IF EXISTS threads_workspace; DROP INDEX IF EXISTS workspaces_one_personal;
                 DELETE FROM project_members WHERE project IN (SELECT 'workspace:'||id FROM workspaces WHERE personal=1);
                 DELETE FROM workspaces WHERE personal=1;
                 ALTER TABLE threads DROP COLUMN workspace; ALTER TABLE workspaces DROP COLUMN personal;
                 PRAGMA user_version=40;",
            )
            .unwrap();
    }

    /// Round 2 (a real store's shape): a v40 store whose one workspace is nobody else's adopts it as Personal (same
    /// id, links and threads; no second "Personal"); at most one row is Personal; the adopted one re-keys once.
    #[test]
    fn a_sole_unshared_workspace_is_adopted_as_personal_and_rekeys_once() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let s = Store::open(&db).unwrap();
        let solo = s.create_workspace("Personal", "devuser").unwrap().id;
        s.workspace_link(&solo, "devuser", LinkKind::Project, "/site")
            .unwrap();
        let t = s
            .create_thread_as("t", "claude", None, "chat", Some("/site"))
            .unwrap();
        v40(&s);
        drop(s);
        let s = Store::open(&db).unwrap();
        let all = s.workspaces(None).unwrap();
        assert_eq!(all.len(), 1, "no second Personal: {all:?}");
        assert!(all[0].personal && all[0].id == solo, "{all:?}");
        let ws: String = s
            .conn
            .query_row("SELECT workspace FROM threads WHERE id=?1", [t], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(ws, solo);
        assert!(
            s.conn
                .execute(
                    "INSERT INTO workspaces(id,name,created_at,personal) VALUES('x','X',1,1)",
                    []
                )
                .is_err(),
            "one Personal at most"
        );
        let key = personal_id("circle-a");
        assert_eq!(
            s.rekey_personal("circle-a").unwrap(),
            key,
            "an adopted Personal is local until re-keyed"
        );
        assert_eq!(s.rekey_personal("circle-b").unwrap(), key, "once only");
        let w = s
            .workspace(&key)
            .unwrap()
            .expect("Personal under the circle's id");
        assert!(w.personal && w.projects == ["/site"], "{w:?}");
        assert!(
            s.rename_workspace(&key, "devuser", "Personal").is_ok(),
            "its owner still manages it"
        );
        drop(s);
    }

    /// A sole workspace someone else is in is not adopted: Personal is made beside it, owned by the store's owner.
    #[test]
    fn a_shared_sole_workspace_keeps_its_place_and_personal_is_made_for_the_stores_owner() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let s = Store::open(&db).unwrap();
        let team = s.create_workspace("Team", "devuser").unwrap().id;
        s.conn
            .execute(
                "INSERT INTO project_members(project,member_id,name,role,invited_by,joined_at) VALUES(?1,'kim','Kim','member','devuser',1)",
                [member_key(&team)],
            )
            .unwrap();
        v40(&s);
        drop(s);
        let s = Store::open(&db).unwrap();
        let personal = s.personal_workspace().unwrap();
        assert_ne!(personal, team);
        assert!(!s.workspace(&team).unwrap().unwrap().personal);
        let owner = s
            .member(&member_key(&personal), "devuser")
            .unwrap()
            .map(|m| m.role);
        assert_eq!(
            owner,
            Some(Role::Owner),
            "the store's owner, not the literal me"
        );
        drop(s);
    }

    /// A thread placed in a workspace reads it back, among every thread's; a workspace the store does not know moves
    /// nothing.
    #[test]
    fn a_thread_is_placed_in_the_workspace_it_was_made_in() {
        let s = Store::memory_db().unwrap();
        let studio = s.create_workspace("Studio", "me").unwrap().id;
        let personal = s.personal_workspace().unwrap();
        let t = s.create_thread("planning", "claude", None).unwrap();
        assert_eq!(
            s.thread_workspaces().unwrap().get(&t),
            Some(&personal),
            "made with no project: Personal"
        );
        s.set_thread_workspace(t, &studio).unwrap();
        assert_eq!(s.thread_workspaces().unwrap().get(&t), Some(&studio));
        s.set_thread_workspace(t, "gone").unwrap();
        assert_eq!(
            s.thread_workspace(t).unwrap().as_deref(),
            Some(studio.as_str()),
            "an unknown workspace moves nothing"
        );
    }

    /// The run path reads a thread's workspace off the row the insert trigger keeps: a thread in a linked project
    /// reports that workspace, an unlinked one reports Personal, a missing thread reports nothing.
    #[test]
    fn a_thread_reports_the_workspace_its_project_is_linked_into() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Team", "ana").unwrap().id;
        s.workspace_link(&ws, "ana", LinkKind::Project, "/repo")
            .unwrap();
        let t = s
            .create_thread_as("t", "claude", None, "chat", Some("/repo"))
            .unwrap();
        assert_eq!(s.thread_workspace(t).unwrap().as_deref(), Some(ws.as_str()));
        let bare = s
            .create_thread_as("b", "claude", None, "chat", Some("/elsewhere"))
            .unwrap();
        assert_eq!(
            s.thread_workspace(bare).unwrap().as_deref(),
            Some(s.personal_workspace().unwrap().as_str()),
            "unlinked lands on Personal"
        );
        assert!(s.thread_workspace(999).unwrap().is_none(), "no such thread");
    }

    /// A thread made under another (a side thread, a reply thread, and one under that) is in the workspace its chat was
    /// made in, with no folder or with a folder no workspace links; a folder a workspace links wins. Control: under a chat
    /// in Personal it is in Personal.
    #[test]
    fn a_thread_made_under_another_is_in_its_parents_workspace_unless_its_folder_is_linked() {
        let s = Store::memory_db().unwrap();
        let studio = s.create_workspace("Studio", "me").unwrap().id;
        let team = s.create_workspace("Team", "me").unwrap().id;
        s.workspace_link(&team, "me", LinkKind::Project, "/team")
            .unwrap();
        let chat = s.create_thread("planning", "claude", None).unwrap();
        s.set_thread_workspace(chat, &studio).unwrap();
        let home = s.create_thread("errands", "claude", None).unwrap();
        let under = |parent, folder: Option<&str>| {
            s.create_thread_as("side", "claude", Some(parent), "chat", folder)
                .unwrap()
        };
        let ws = |t| s.thread_workspace(t).unwrap().unwrap();
        let side = under(chat, None);
        assert_eq!(ws(side), studio, "no folder");
        assert_eq!(
            ws(under(chat, Some("/elsewhere"))),
            studio,
            "a folder no workspace links"
        );
        assert_eq!(
            ws(under(side, None)),
            studio,
            "a reply under the side thread"
        );
        assert_eq!(ws(under(chat, Some("/team"))), team, "a linked folder wins");
        assert_eq!(
            ws(under(home, None)),
            s.personal_workspace().unwrap(),
            "control: under a chat in Personal"
        );
    }

    /// A store placed before a thread followed its parent: on open, once, the side and reply threads the old trigger put
    /// in Personal under a chat in Studio move to Studio, and a new one is placed there. One whose folder Team links stays
    /// in Team, one whose folder Personal links stays in Personal (the folder wins there too), and one under a chat in
    /// Personal stays. Opening again moves nothing: a thread put back by hand stays.
    #[test]
    fn an_older_stores_side_threads_move_to_their_chats_workspace_once() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let s = Store::open(&db).unwrap();
        let studio = s.create_workspace("Studio", "me").unwrap().id;
        let team = s.create_workspace("Team", "me").unwrap().id;
        s.workspace_link(&team, "me", LinkKind::Project, "/team")
            .unwrap();
        let personal = s.personal_workspace().unwrap();
        s.workspace_link(&personal, "me", LinkKind::Project, "/mine")
            .unwrap();
        let chat = s.create_thread("planning", "claude", None).unwrap();
        s.set_thread_workspace(chat, &studio).unwrap();
        let home = s.create_thread("errands", "claude", None).unwrap();
        // The trigger as it was: the folder's workspace, else Personal.
        s.conn
            .execute_batch(
                "DROP TRIGGER threads_workspace;
                 CREATE TRIGGER threads_workspace AFTER INSERT ON threads WHEN NEW.workspace IS NULL
                 BEGIN UPDATE threads SET workspace=COALESCE((SELECT p.workspace FROM workspace_projects p
                   WHERE p.project=NEW.project AND IFNULL(NEW.project,'')<>'' ORDER BY p.linked_at, p.workspace LIMIT 1),
                   (SELECT id FROM workspaces WHERE personal=1)) WHERE id=NEW.id; END;",
            )
            .unwrap();
        let under = |s: &Store, parent, folder: Option<&str>| {
            s.create_thread_as("side", "claude", Some(parent), "chat", folder)
                .unwrap()
        };
        let side = under(&s, chat, None);
        let reply = under(&s, side, None);
        let linked = under(&s, chat, Some("/team"));
        let mine = under(&s, chat, Some("/mine"));
        let free = under(&s, home, None);
        let ws = |s: &Store, t| s.thread_workspace(t).unwrap().unwrap();
        assert_eq!(ws(&s, side), personal, "the old trigger's place");
        drop(s);
        let s = Store::open(&db).unwrap();
        assert_eq!(ws(&s, side), studio);
        assert_eq!(ws(&s, reply), studio, "a reply under the side thread");
        assert_eq!(ws(&s, linked), team, "its linked folder");
        assert_eq!(ws(&s, mine), personal, "its folder Personal links");
        assert_eq!(ws(&s, free), personal, "control: under a chat in Personal");
        assert_eq!(ws(&s, under(&s, chat, None)), studio, "a new one");
        s.set_thread_workspace(side, &personal).unwrap();
        drop(s);
        let s = Store::open(&db).unwrap();
        assert_eq!(ws(&s, side), personal, "once");
    }

    /// Schema 41 on a schema 40 store: a chat in a folder Studio links goes to Studio, and its side thread with no
    /// folder, and a reply under that, follow it there. Control: a side thread under a chat in no linked folder goes to
    /// Personal.
    #[test]
    fn the_upgrade_puts_a_side_thread_in_its_chats_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let s = Store::open(&db).unwrap();
        let studio = s.create_workspace("Studio", "me").unwrap().id;
        // Two workspaces, so the upgrade makes Personal beside them rather than adopting one.
        s.create_workspace("Team", "me").unwrap();
        s.workspace_link(&studio, "me", LinkKind::Project, "/site")
            .unwrap();
        let under = |parent, folder: Option<&str>| {
            s.create_thread_as("t", "claude", parent, "chat", folder)
                .unwrap()
        };
        let chat = under(None, Some("/site"));
        let side = under(Some(chat), None);
        let reply = under(Some(side), None);
        let free = under(Some(under(None, None)), None);
        v40(&s);
        drop(s);
        let s = Store::open(&db).unwrap();
        let ws = |t| s.thread_workspace(t).unwrap().unwrap();
        assert_eq!(ws(chat), studio, "its folder's");
        assert_eq!(ws(side), studio, "the side thread follows its chat");
        assert_eq!(ws(reply), studio, "and a reply under it");
        assert_eq!(
            ws(free),
            s.personal_workspace().unwrap(),
            "control: under a chat in Personal"
        );
    }
}
