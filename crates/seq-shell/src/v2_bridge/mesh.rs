//! The v2 sidebar's threads on every one of the person's computers, from what the mesh already syncs: the copies of
//! other computers' threads the device sync keeps here (`Store::thread_routes`) and each linked computer's heartbeat.
//! A project is its repository ([`sequence_core::memlayers::project_repo`] of the folder's portable key: one git remote
//! in any spelling, else the folder), so one repository's threads from this Mac, the PC and a server are one project,
//! each thread still naming its computer. Call it off the UI thread: it waits for its reads, and the folders' git
//! remotes are read on the blocking pool.
use super::{off_ui, row_status, V2ThreadStatus};
use crate::{Api, R};
use sequence_core::memlayers::{project_key, project_repo};
use serde::Serialize;
use std::collections::HashMap;

/// One thread on one computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2MeshThread {
    pub thread_id: String,
    pub preview_uid: Option<String>,
    pub title: String,
    pub status: V2ThreadStatus,
    /// The computer it runs on: its key (empty while unknown or peer chats are off here) and name.
    pub machine_key: String,
    pub machine_name: String,
    /// It runs on this computer.
    pub this_machine: bool,
    /// Its last change (ms).
    pub updated_at: i64,
}

/// One project: every thread in one repository (or one folder, or none).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2MeshProject {
    /// `git:host/owner/repo`, `name:<leaf>` for linked folders, `path:<hash>` for a folder with no remote, or empty for threads with no project.
    pub id: String,
    /// The repository's name (`nova`), the folder's, `Folder on <computer>` for another computer's folder with no
    /// remote, or `No project`.
    pub name: String,
    /// `host/owner/repo` of a git project.
    pub remote: Option<String>,
    /// Newest first.
    pub threads: Vec<V2MeshThread>,
}

/// One of the person's computers and its projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2MeshMachine {
    pub key: String,
    pub name: String,
    pub this: bool,
    pub online: bool,
    /// Pilot runs its heartbeat says work or need the person now (a linked computer's; `0` for this one).
    pub live_runs: usize,
    /// Its projects with only its threads, newest first.
    pub projects: Vec<V2MeshProject>,
}

/// The sidebar's threads on every computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2MeshThreads {
    /// One row per project across every computer, newest first.
    pub projects: Vec<V2MeshProject>,
    /// Machine / Project: this computer first, then the linked ones as Devices lists them, then any computer a copy
    /// names that is no longer listed.
    pub machines: Vec<V2MeshMachine>,
}

/// A computer as [`Api::mesh_threads_with`] takes it.
#[derive(Debug, Clone)]
pub(crate) struct MeshMachine {
    pub key: String,
    pub name: String,
    pub this: bool,
    pub online: bool,
    pub live_runs: usize,
}

/// A computer a copy names that Devices does not list (yet, or any more).
const UNKNOWN_MACHINE: &str = "Another computer";
const NO_PROJECT: &str = "No project";

impl Api {
    /// Every thread on every one of the person's computers, by project across them and by Machine / Project.
    /// A preview selects one thread, including an open side conversation with a different owner.
    pub fn v2_mesh_threads(&self, preview: Option<i64>) -> R<V2MeshThreads> {
        let devices = self.devices_list()?.devices;
        let linked: Vec<String> = devices
            .iter()
            .filter(|d| !d.this)
            .map(|d| d.key.clone())
            .collect();
        let live: HashMap<String, usize> = self
            .peers()
            .ok()
            .filter(|p| p.running())
            .and_then(|p| {
                p.with_quiet(|m| {
                    use seq_peer::RunPresenceStatus as S;
                    Ok(linked
                        .iter()
                        .map(|k| {
                            let n = m
                                .live_runs_of(k)
                                .iter()
                                .filter(|r| matches!(r.status, S::Working | S::NeedsYou))
                                .count();
                            (k.clone(), n)
                        })
                        .collect())
                })
                .ok()
            })
            .unwrap_or_default();
        let machines = devices
            .into_iter()
            .map(|d| MeshMachine {
                live_runs: live.get(&d.key).copied().unwrap_or(0),
                key: d.key,
                name: d.name,
                this: d.this,
                online: d.online || d.this,
            })
            .collect();
        match preview {
            Some(id) => {
                self.mesh_from_snapshot(machines, &self.sidebar_summary_snapshot(), Some(id))
            }
            None => self.mesh_threads_with(machines),
        }
    }

    /// [`Api::v2_mesh_threads`] over the computers `machines`.
    pub(crate) fn mesh_threads_with(&self, machines: Vec<MeshMachine>) -> R<V2MeshThreads> {
        self.mesh_from_snapshot(machines, &self.sidebar_summary_snapshot(), None)
    }

    fn mesh_from_snapshot(
        &self,
        mut machines: Vec<MeshMachine>,
        snap: &crate::sidebar::SidebarSnapshot,
        preview: Option<i64>,
    ) -> R<V2MeshThreads> {
        // A thread number can be reused. Never join old titles or folders to a new routing table.
        let (updated, routes, elsewhere, styles) = self.reads(|s| -> R<_> {
            let before = s.change_mark().map_err(crate::e)?;
            let updated = (snap.change_mark != Some(before))
                .then(|| crate::sidebar::build_sidebar_snapshot(s));
            let routes = if let Some(id) = preview {
                let mut routes = HashMap::new();
                if let Some(route) = s.preview_route(id).map_err(crate::e)? {
                    // A delegation receipt or a remote pin is not authority to open this computer's port.
                    let local = || -> R<bool> {
                        let pinned = s
                            .kv(&crate::peers::devices::run_on_key(id))
                            .map_err(crate::e)?
                            .is_some_and(|key| !key.trim().is_empty());
                        let row = updated
                            .as_ref()
                            .unwrap_or(snap)
                            .threads
                            .iter()
                            .find(|t| t.id == id);
                        Ok(!pinned
                            && row.is_some_and(|t| {
                                sequence_core::sessions::check_local_resume(s, t).is_ok()
                            }))
                    };
                    if route.owner.is_some() || local()? {
                        routes.insert(id, route);
                    }
                }
                routes
            } else {
                s.thread_routes().map_err(crate::e)?
            };
            // Threads started on another computer's folder: that computer's repository, never this disk's.
            let elsewhere: HashMap<i64, (String, String)> = (routes.keys())
                .filter_map(|&id| {
                    let there = s.run_on_project(id).ok()??;
                    Some((id, (there.folder, there.project)))
                })
                .collect();
            if before != s.change_mark().map_err(crate::e)? {
                return Err("Threads changed while checking their computers. Try again.".into());
            }
            Ok((
                updated,
                routes,
                elsewhere,
                s.project_styles().map_err(crate::e)?,
            ))
        })?;
        let snap = updated.as_ref().unwrap_or(snap);
        if !machines.iter().any(|m| m.this) {
            machines.insert(
                0,
                MeshMachine {
                    key: String::new(),
                    name: crate::peers::devices::default_device_name(),
                    this: true,
                    online: true,
                    live_runs: 0,
                },
            );
        }
        let here = machines.iter().position(|m| m.this).unwrap_or(0);
        machines.swap(0, here);
        let rows: Vec<_> = snap
            .threads
            .iter()
            .filter(|t| {
                let eligible = match preview {
                    Some(id) => {
                        t.id == id
                            && (super::coding_row(t)
                                || (t.parent_id.is_some() && !t.archived && t.kind == "chat"))
                    }
                    None => super::coding_row(t),
                };
                eligible && routes.contains_key(&t.id)
            })
            .collect();
        let started_elsewhere = |t: &sequence_core::store::Thread| {
            (elsewhere.get(&t.id))
                .filter(|(folder, _)| t.project.as_deref() == Some(folder.as_str()))
        };
        // This computer's folders by their repository, read on the blocking pool (each looks for its `.git`).
        let mut folders: Vec<String> = rows
            .iter()
            .filter(|t| routes[&t.id].owner.is_none() && started_elsewhere(t).is_none())
            .filter_map(|t| t.project.clone())
            .filter(|f| !f.trim().is_empty())
            .collect();
        folders.sort();
        folders.dedup();
        let repos: HashMap<String, String> = off_ui(move || {
            folders
                .into_iter()
                .map(|f| {
                    let k = project_key(&f);
                    (f, project_repo(&k).to_string())
                })
                .collect()
        })?;

        let mut projects: Vec<V2MeshProject> = vec![];
        let mut by_machine: Vec<Vec<V2MeshProject>> = vec![vec![]; machines.len()];
        let mut entries = Vec::new();
        let mut groups = HashMap::<String, ProjectGroup>::new();
        for t in rows {
            let summary = snap.summary_by_thread.get(&t.id);
            let owner = routes[&t.id].owner.as_ref();
            // A copy is its owner's; a thread placed on a linked computer is that one's; else this computer's.
            let named = owner
                .filter(|o| o.confirmed)
                .and_then(|o| o.key.clone())
                .or_else(|| owner.map(|o| o.device.clone()))
                .or_else(|| summary.and_then(|r| r.host_device_id.clone()));
            let at = match named {
                None => 0,
                Some(k) => match machines
                    .iter()
                    .position(|m| !m.key.is_empty() && m.key == k)
                {
                    Some(i) => i,
                    None => {
                        machines.push(MeshMachine {
                            key: k,
                            name: UNKNOWN_MACHINE.into(),
                            this: false,
                            online: false,
                            live_runs: 0,
                        });
                        by_machine.push(vec![]);
                        machines.len() - 1
                    }
                },
            };
            let machine = &machines[at];
            let (id, folder) = match (owner, started_elsewhere(t)) {
                (Some(o), _) => (
                    o.project
                        .as_deref()
                        .map(project_repo)
                        .unwrap_or_default()
                        .to_string(),
                    None,
                ),
                (None, Some((folder, key))) => {
                    (project_repo(key).to_string(), Some(folder.as_str()))
                }
                (None, None) => match t
                    .project
                    .as_deref()
                    .and_then(|f| repos.get(f).map(|r| (r, f)))
                {
                    Some((repo, f)) => (repo.clone(), Some(f)),
                    None => (String::new(), None),
                },
            };
            let settled = snap
                .thread_marks
                .get(&t.id)
                .is_some_and(|m| m.settled_at.is_some())
                || summary.is_some_and(|r| r.settled_at.is_some());
            let row = V2MeshThread {
                thread_id: t.id.to_string(),
                preview_uid: routes[&t.id].preview_uid.clone(),
                title: if t.title.trim().is_empty() {
                    format!("Thread {}", t.id)
                } else {
                    t.title.clone()
                },
                status: row_status(&t.status, summary, settled),
                // A log device id groups copies in the sidebar but cannot route a preview.
                machine_key: match owner {
                    Some(o) if !o.confirmed || o.key.is_none() => String::new(),
                    _ => machine.key.clone(),
                },
                machine_name: machine.name.clone(),
                this_machine: owner.is_none() && machine.this,
                updated_at: t.updated_at,
            };
            let leaf = owner.and_then(|o| o.project_leaf.as_deref()).or(folder);
            let name = project_name(&id, leaf, &machine.name);
            let group = if id.starts_with("git:") || leaf.is_some() {
                let key = name.to_lowercase();
                let g = groups.entry(key.clone()).or_default();
                if id.starts_with("git:") {
                    g.ambiguous |= g.repo.replace(id.clone()).is_some_and(|old| old != id);
                }
                g.ambiguous |= g
                    .by_host
                    .insert(at, id.clone())
                    .is_some_and(|old| old != id);
                if g.label.is_empty() || name < g.label {
                    g.label.clone_from(&name);
                }
                Some(key)
            } else {
                None
            };
            entries.push((at, id, name, group, row));
        }
        for (at, mut id, mut name, group, row) in entries {
            let mut style = id.clone();
            if let Some(key) = group {
                let g = &groups[&key];
                if !g.ambiguous {
                    if let Some(repo) = &g.repo {
                        id.clone_from(repo);
                        style.clone_from(repo);
                        name = styles["names"][format!("name:{key}")]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| project_name(repo, None, ""));
                    } else {
                        style = format!("name:{key}");
                        if g.by_host.len() > 1 {
                            id.clone_from(&style);
                        }
                        name.clone_from(&g.label);
                    }
                }
            }
            let label = || styles["names"][&style].as_str().unwrap_or(&name).to_owned();
            add(&mut projects, &id, label, row.clone());
            add(&mut by_machine[at], &id, label, row);
        }
        sort(&mut projects);
        let machines = machines
            .into_iter()
            .zip(by_machine)
            .map(|(m, mut projects)| {
                sort(&mut projects);
                V2MeshMachine {
                    key: m.key,
                    name: m.name,
                    this: m.this,
                    online: m.online,
                    live_runs: m.live_runs,
                    projects,
                }
            })
            .collect();
        Ok(V2MeshThreads { projects, machines })
    }
}

#[derive(Default)]
struct ProjectGroup {
    repo: Option<String>,
    by_host: HashMap<usize, String>,
    label: String,
    ambiguous: bool,
}

/// What a project is called: a git repository by its last path part, a folder here by its name, another computer's
/// folder by that computer.
fn project_name(id: &str, folder: Option<&str>, machine: &str) -> String {
    if let Some(repo) = id.strip_prefix("git:") {
        return repo.rsplit('/').next().unwrap_or(repo).to_string();
    }
    if id.is_empty() {
        return NO_PROJECT.into();
    }
    folder
        .map(super::path_basename)
        .unwrap_or_else(|| format!("Folder on {machine}"))
}

fn add(
    projects: &mut Vec<V2MeshProject>,
    id: &str,
    name: impl FnOnce() -> String,
    row: V2MeshThread,
) {
    match projects.iter_mut().find(|p| p.id == id) {
        Some(p) => p.threads.push(row),
        None => projects.push(V2MeshProject {
            id: id.to_string(),
            name: name(),
            remote: id.strip_prefix("git:").map(str::to_string),
            threads: vec![row],
        }),
    }
}

/// Threads newest first, projects by their newest thread, `No project` last.
fn sort(projects: &mut [V2MeshProject]) {
    for p in projects.iter_mut() {
        p.threads.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
    }
    let newest = |p: &V2MeshProject| p.threads.first().map_or(0, |t| t.updated_at);
    projects.sort_by(|a, b| {
        (a.id.is_empty(), std::cmp::Reverse(newest(a)), &a.name).cmp(&(
            b.id.is_empty(),
            std::cmp::Reverse(newest(b)),
            &b.name,
        ))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::store::Store;
    use sequence_core::sync::Mutex;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn api(store: Store) -> Api {
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        Api {
            store: Arc::new(Mutex::new(store)),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    fn repo(dir: &Path, name: &str, url: &str) -> String {
        let r = dir.join(name);
        std::fs::create_dir_all(r.join(".git")).unwrap();
        std::fs::write(
            r.join(".git").join("config"),
            format!("[remote \"origin\"]\n\turl = {url}\n"),
        )
        .unwrap();
        r.to_string_lossy().into_owned()
    }

    fn machine(key: &str, name: &str, this: bool, online: bool, live_runs: usize) -> MeshMachine {
        MeshMachine {
            key: key.into(),
            name: name.into(),
            this,
            online,
            live_runs,
        }
    }

    /// Two computers, each a store of its own, linked by the device sync (its ops applied store to store, no network).
    /// The PC's thread in its clone of `nova` (https remote) and the Mac's in its own clone (ssh remote, `.git`) are
    /// one `nova` project, each thread naming its computer; Machine / Project keeps them apart by computer. A repository
    /// with another remote, a folder with none and a thread with no folder are projects of their own.
    #[test]
    fn one_repository_on_two_computers_is_one_project_and_each_thread_names_its_computer() {
        let dir = tempfile::tempdir().unwrap();
        let mac_nova = repo(dir.path(), "mac-nova", "git@github.com:Owner/Nova.git");
        let pc_nova = repo(dir.path(), "pc-nova", "https://github.com/owner/nova");
        let other = repo(dir.path(), "other", "git@github.com:owner/other.git");
        let notes = dir.path().join("notes");
        std::fs::create_dir_all(&notes).unwrap();
        let notes = notes.to_string_lossy().into_owned();

        let mut pc = Store::memory_db().unwrap();
        pc.set_auto_thread_backfill(true);
        let pc_fix = pc
            .create_thread_as("PC fix", "codex", None, "chat", Some(&pc_nova))
            .unwrap();
        pc.add_message(pc_fix, "user", "text", "go").unwrap();
        let mac = Store::memory_db().unwrap();
        let mac_fix = mac
            .create_thread_as("Mac fix", "claude", None, "chat", Some(&mac_nova))
            .unwrap();
        let mac_other = mac
            .create_thread_as("Other repo", "claude", None, "chat", Some(&other))
            .unwrap();
        let mac_notes = mac
            .create_thread_as("Notes", "claude", None, "chat", Some(&notes))
            .unwrap();
        let loose = mac.create_thread("Loose", "claude", None).unwrap();
        let device = pc.mem_device().unwrap();
        let after = mac.mem_vector().unwrap().get(&device).copied().unwrap_or(0);
        assert!(
            mac.mem_apply(&pc.mem_ops_since(&device, after).unwrap())
                .unwrap()
                > 0
        );
        mac.key_thread_owners(|d| (d == device).then(|| "pc-key".to_string()))
            .unwrap();
        let api = api(mac);
        let copy = api
            .store
            .lock()
            .unwrap()
            .threads()
            .unwrap()
            .into_iter()
            .find(|t| t.title == "PC fix")
            .expect("the PC's thread is copied here")
            .id;

        let got = api
            .mesh_threads_with(vec![
                machine("mac-key", "Mac", true, true, 0),
                machine("pc-key", "PC", false, true, 2),
            ])
            .unwrap();

        let nova = got
            .projects
            .iter()
            .find(|p| p.name == "nova")
            .expect("one nova project");
        assert_eq!(nova.id, "git:github.com/owner/nova");
        assert_eq!(nova.remote.as_deref(), Some("github.com/owner/nova"));
        let mut on: Vec<(String, String, bool)> = nova
            .threads
            .iter()
            .map(|t| (t.thread_id.clone(), t.machine_name.clone(), t.this_machine))
            .collect();
        on.sort();
        let mut want = vec![
            (mac_fix.to_string(), "Mac".to_string(), true),
            (copy.to_string(), "PC".to_string(), false),
        ];
        want.sort();
        assert_eq!(on, want);
        assert_eq!(
            got.projects.iter().filter(|p| p.name == "nova").count(),
            1,
            "one nova across both computers"
        );
        let names: Vec<&str> = got.projects.iter().map(|p| p.name.as_str()).collect();
        assert!(
            names.contains(&"other") && names.contains(&"notes"),
            "{names:?}"
        );
        assert_eq!(names.last(), Some(&NO_PROJECT), "{names:?}");
        let lone = |name: &str| -> Vec<String> {
            got.projects
                .iter()
                .find(|p| p.name == name)
                .unwrap()
                .threads
                .iter()
                .map(|t| t.thread_id.clone())
                .collect()
        };
        assert_eq!(lone("other"), vec![mac_other.to_string()]);
        assert_eq!(lone("notes"), vec![mac_notes.to_string()]);
        assert_eq!(lone(NO_PROJECT), vec![loose.to_string()]);

        // Machine / Project.
        assert_eq!(got.machines.len(), 2);
        let (m, p) = (&got.machines[0], &got.machines[1]);
        assert!(m.this && m.name == "Mac");
        assert_eq!((p.name.as_str(), p.online, p.live_runs), ("PC", true, 2));
        assert_eq!(p.projects.len(), 1);
        assert_eq!(p.projects[0].name, "nova");
        assert_eq!(p.projects[0].threads[0].thread_id, copy.to_string());
        let mac_nova_rows = &m
            .projects
            .iter()
            .find(|x| x.name == "nova")
            .unwrap()
            .threads;
        assert_eq!(
            mac_nova_rows.len(),
            1,
            "only the Mac's own thread under the Mac"
        );
        assert_eq!(mac_nova_rows[0].thread_id, mac_fix.to_string());
    }

    #[test]
    fn shared_project_folders_keep_their_hosts_and_only_send_the_leaf() {
        let mut pc = Store::memory_db().unwrap();
        pc.set_auto_thread_backfill(true);
        pc.create_thread_as("Windows", "codex", None, "chat", Some(r"C:\dev\Nova"))
            .unwrap();
        let mac = Store::memory_db().unwrap();
        mac.create_thread_as("Mac", "claude", None, "chat", Some("/Users/example/nova"))
            .unwrap();
        let device = pc.mem_device().unwrap();
        let ops = pc.mem_ops_since(&device, 0).unwrap();
        assert!(!ops.iter().any(|o| o.body.contains("dev\\")));
        mac.mem_apply(&ops).unwrap();
        mac.key_thread_owners(|d| (d == device).then(|| "pc-key".to_string()))
            .unwrap();
        let api = api(mac);
        let snap = api.v2_workbench_snapshot().unwrap();
        let copy = snap.threads.iter().find(|t| t.title == "Windows").unwrap();
        assert_eq!(copy.workspace, "Nova");
        assert!(copy.copy && copy.folder.is_empty());
        let mesh = api.mesh_threads_with(vec![]).unwrap();
        assert_eq!(mesh.projects.len(), 1);
        assert_eq!(mesh.projects[0].threads.len(), 2);
        assert_eq!(
            mesh.projects[0]
                .threads
                .iter()
                .filter(|t| t.this_machine)
                .count(),
            1
        );
    }

    /// The sidebar filed a thread under its folder's last name, so a Mac worktree folder called `main` showed as "main"
    /// and the PC's thread in the same repository showed as "Main" (a copy has no folder here). Both now file under
    /// the repository's name, the same on every computer; each row keeps this computer's own folder, and a copy has
    /// none. A folder with no remote keeps its own name.
    #[test]
    fn the_sidebar_files_one_repository_under_its_name_on_every_computer() {
        let dir = tempfile::tempdir().unwrap();
        let mac_nova = repo(dir.path(), "mac-nova", "git@github.com:Owner/Nova.git");
        let pc_nova = repo(dir.path(), "pc-nova", "https://github.com/owner/nova");
        // A worktree of the Mac's clone in a folder named after its branch.
        let wt_git = Path::new(&mac_nova)
            .join(".git")
            .join("worktrees")
            .join("main");
        std::fs::create_dir_all(&wt_git).unwrap();
        std::fs::write(wt_git.join("commondir"), "../..\n").unwrap();
        let worktree = dir.path().join("wt").join("main");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", wt_git.display()),
        )
        .unwrap();
        let worktree = worktree.to_string_lossy().into_owned();
        let notes = dir.path().join("notes");
        std::fs::create_dir_all(&notes).unwrap();
        let notes = notes.to_string_lossy().into_owned();
        // Another repository that is also called nova.
        let fork = repo(dir.path(), "fork-nova", "git@gitlab.com:else/nova.git");

        let mut pc = Store::memory_db().unwrap();
        pc.set_auto_thread_backfill(true);
        let pc_fix = pc
            .create_thread_as("PC fix", "codex", None, "chat", Some(&pc_nova))
            .unwrap();
        pc.add_message(pc_fix, "user", "text", "go").unwrap();
        pc.set_thread_settled(pc_fix, true, 1234).unwrap();
        let mac = Store::memory_db().unwrap();
        mac.create_thread_as("Fork work", "claude", None, "chat", Some(&fork))
            .unwrap();
        let on_main = mac
            .create_thread_as("Mac on main", "claude", None, "chat", Some(&worktree))
            .unwrap();
        let in_notes = mac
            .create_thread_as("Notes", "claude", None, "chat", Some(&notes))
            .unwrap();
        let device = pc.mem_device().unwrap();
        mac.mem_apply(&pc.mem_ops_since(&device, 0).unwrap())
            .unwrap();
        mac.key_thread_owners(|d| (d == device).then(|| "pc-key".to_string()))
            .unwrap();
        let api = api(mac);

        let snap = api.v2_workbench_snapshot().unwrap();
        let row = |title: &str| {
            snap.threads
                .iter()
                .find(|t| t.title == title)
                .unwrap_or_else(|| panic!("no row {title}"))
                .clone()
        };
        let (mine, copy, loose) = (row("Mac on main"), row("PC fix"), row("Notes"));
        assert_eq!(mine.id, on_main.to_string());
        assert_eq!(
            (mine.workspace.as_str(), copy.workspace.as_str()),
            ("nova", "nova"),
            "one repository, one project on both computers"
        );
        assert!(copy.copy && !mine.copy);
        assert_eq!(mine.folder, worktree, "this computer's own folder");
        assert_eq!(copy.folder, "", "a copy's folder stays on its computer");
        assert_eq!(mine.machine_transport, "local");
        assert!(copy.settled, "settled on the owner stays settled here");
        assert_eq!(copy.machine_name, UNKNOWN_MACHINE);
        assert_ne!(copy.machine_transport, "local");
        assert_eq!(snap.machine_by_thread[&copy.id], UNKNOWN_MACHINE);
        assert_eq!(
            (mine.repo.as_str(), copy.repo.as_str()),
            ("git:github.com/owner/nova", "git:github.com/owner/nova"),
            "both group and match by the repository"
        );
        let fork = row("Fork work");
        assert_eq!(fork.workspace, "nova", "shown by its name");
        assert_eq!(
            fork.repo, "git:gitlab.com/else/nova",
            "another repository of the same name stays apart"
        );
        assert_eq!(loose.id, in_notes.to_string());
        assert_eq!(
            (loose.workspace.as_str(), loose.folder.as_str()),
            ("notes", notes.as_str())
        );
    }

    /// A thread started here on another computer's checkout is filed under the repository that computer reported, never
    /// by what the same path holds here; with none reported, by the path's hash.
    #[test]
    fn a_thread_started_on_another_computers_checkout_is_filed_by_its_reported_repository() {
        let dir = tempfile::tempdir().unwrap();
        let other = repo(dir.path(), "comet", "git@github.com:else/other.git");
        let store = Store::memory_db().unwrap();
        let reported = store
            .create_thread_on(
                "Reported",
                "claude",
                "chat",
                Some(&other),
                "pc-key",
                Some("git:github.com/acme/comet"),
            )
            .unwrap();
        let unreported = store
            .create_thread_on("Unreported", "claude", "chat", Some(&other), "pc-key", None)
            .unwrap();
        let api = api(store);
        let got = api
            .mesh_threads_with(vec![
                machine("mac-key", "Mac", true, true, 0),
                machine("pc-key", "PC", false, true, 0),
            ])
            .unwrap();
        let project_of = |id: i64| {
            got.projects
                .iter()
                .find(|p| p.threads.iter().any(|t| t.thread_id == id.to_string()))
                .map(|p| p.id.clone())
                .unwrap_or_default()
        };
        assert_eq!(project_of(reported), "git:github.com/acme/comet");
        assert_eq!(
            project_of(unreported),
            sequence_core::memlayers::path_key(&other)
        );
        assert!(
            got.projects
                .iter()
                .all(|p| p.id != "git:github.com/else/other"),
            "this computer's reading of the path"
        );
    }

    #[test]
    fn unlink_after_sidebar_read_never_turns_a_copy_into_a_local_preview() {
        let mut pc = Store::memory_db().unwrap();
        pc.set_auto_thread_backfill(true);
        let t = pc.create_thread("Far", "codex", None).unwrap();
        pc.add_message(t, "user", "text", "go").unwrap();
        let mac = Store::memory_db().unwrap();
        mac.create_thread("Here", "codex", None).unwrap();
        mac.mem_apply(&pc.mem_ops_since(&pc.mem_device().unwrap(), 0).unwrap())
            .unwrap();
        mac.key_thread_owners(|_| Some("pc-key".into())).unwrap();
        let api = api(mac);
        let snap = api.sidebar_summary_snapshot();
        let rows = || {
            api.mesh_from_snapshot(vec![], &snap, None)
                .unwrap()
                .projects
                .into_iter()
                .flat_map(|p| p.threads)
                .collect::<Vec<_>>()
        };
        assert!(rows()
            .iter()
            .any(|t| t.title == "Far" && !t.this_machine && t.machine_key == "pc-key"));
        assert_eq!(
            api.store
                .lock()
                .unwrap()
                .drop_thread_owners(|_| false)
                .unwrap(),
            1
        );
        let after = rows();
        assert!(after.iter().any(|t| t.title == "Here" && t.this_machine));
        assert!(after.iter().all(|t| t.title != "Far"));

        // SQLite can give the deleted copy's number to a new local thread.
        let far = snap.threads.iter().find(|t| t.title == "Far").unwrap().id;
        {
            let db = api.store.lock().unwrap();
            assert!(db.discard_thread(far).unwrap());
            assert_eq!(db.create_thread("Replacement", "codex", None).unwrap(), far);
        }
        assert!(rows().iter().all(|t| t.title != "Far"));
        assert!(api
            .mesh_threads_with(vec![])
            .unwrap()
            .projects
            .iter()
            .flat_map(|p| &p.threads)
            .any(|t| t.title == "Replacement" && t.this_machine));
    }

    /// A copy whose computer Devices does not list is still shown, under a computer of its own that is offline; this
    /// computer is listed first even when Devices names it later, and with no device list at all.
    #[test]
    fn a_copy_of_an_unlisted_computer_is_shown_under_it_offline() {
        let mut pc = Store::memory_db().unwrap();
        pc.set_auto_thread_backfill(true);
        let t = pc.create_thread("Far", "codex", None).unwrap();
        pc.add_message(t, "user", "text", "go").unwrap();
        let mac = Store::memory_db().unwrap();
        let device = pc.mem_device().unwrap();
        mac.mem_apply(&pc.mem_ops_since(&device, 0).unwrap())
            .unwrap();
        let api = api(mac);
        let sidebar = api.v2_workbench_snapshot().unwrap();
        assert_eq!(sidebar.threads[0].machine_name, UNKNOWN_MACHINE);
        assert_ne!(sidebar.threads[0].machine_transport, "local");
        let got = api
            .mesh_threads_with(vec![
                machine("pc-key", "PC", false, true, 0),
                machine("", "Mac", true, true, 0),
            ])
            .unwrap();
        assert!(got.machines[0].this, "this computer first");
        let far = got
            .machines
            .iter()
            .find(|m| m.key == device)
            .expect("the copy's computer");
        assert_eq!((far.name.as_str(), far.online), (UNKNOWN_MACHINE, false));
        assert_eq!(far.projects[0].threads[0].title, "Far");
        assert!(far.projects[0].threads[0].machine_key.is_empty());
        assert!(!far.projects[0].threads[0].this_machine);
        let none = api.mesh_threads_with(vec![]).unwrap();
        assert!(none.machines[0].this);
    }
}
