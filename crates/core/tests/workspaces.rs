//! Workspaces: many projects and repos each, many-to-many, links between workspaces, and access scoped to what a
//! person was invited to (a workspace invite covers its linked projects and repos; a project invite only that project).
use sequence_core::members::{Loopback, MemberError, Role};
use sequence_core::workspaces::LinkKind;
use sequence_core::Store;
use serde_json::json;

fn store(tag: &str) -> Store {
    let d = std::env::temp_dir().join(format!("seq-ws-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Store::open(d.join("sequence.db")).unwrap()
}

#[test]
fn create_rename_link_many_to_many_and_unlink() {
    let s = store("crud");
    let acme = s.create_workspace("Acme Team", "ana").unwrap();
    assert_eq!(
        (acme.id.as_str(), acme.name.as_str()),
        ("acme-team", "Acme Team")
    );
    let again = s.create_workspace("Acme Team", "ana").unwrap();
    assert_eq!(again.id, "acme-team-2", "ids stay unique; names may repeat");
    let side = s.create_workspace("Side", "ana").unwrap();
    assert_eq!(
        s.rename_workspace(&side.id, "ana", "Side projects")
            .unwrap()
            .name,
        "Side projects"
    );

    // One project and one repo in two workspaces: nothing is exclusive.
    for ws in [&acme.id, &side.id] {
        s.workspace_link(ws, "ana", LinkKind::Project, "site")
            .unwrap();
        s.workspace_link(ws, "ana", LinkKind::Repo, "/src/site")
            .unwrap();
    }
    s.workspace_link(&acme.id, "ana", LinkKind::Project, "api")
        .unwrap();
    s.workspace_link(&acme.id, "ana", LinkKind::Workspace, &side.id)
        .unwrap();
    s.workspace_link(&acme.id, "ana", LinkKind::Project, "api")
        .unwrap(); // idempotent
    let a = s.workspace(&acme.id).unwrap().unwrap();
    assert_eq!(a.projects, ["api", "site"]);
    assert_eq!(a.repos, ["/src/site"]);
    assert_eq!(a.links, std::slice::from_ref(&side.id));
    assert_eq!(
        s.workspaces_of_project("site").unwrap(),
        [acme.id.clone(), side.id.clone()]
    );
    assert!(s
        .workspace_link(&acme.id, "ana", LinkKind::Workspace, &acme.id)
        .is_err());
    assert!(s
        .workspace_link(&acme.id, "ana", LinkKind::Workspace, "ghost")
        .is_err());

    assert!(s
        .workspace_unlink(&side.id, "ana", LinkKind::Project, "site")
        .unwrap());
    assert_eq!(
        s.workspaces_of_project("site").unwrap(),
        std::slice::from_ref(&acme.id)
    );
    assert_eq!(s.workspaces(None).unwrap().len(), 4); // Changed contract: every store has Personal (spaces slice 2).
    assert_eq!(s.workspaces(Some("kim")).unwrap().len(), 0);

    // Only a workspace admin manages it.
    assert!(matches!(
        s.rename_workspace(&acme.id, "kim", "x"),
        Err(MemberError::NotAllowed(_))
    ));
    assert!(matches!(
        s.workspace_link(&acme.id, "kim", LinkKind::Repo, "/x"),
        Err(MemberError::NotAllowed(_))
    ));
    // No one imports a project they are not a member of.
    s.ensure_owner("secret", "lee", "Lee").unwrap();
    assert!(matches!(
        s.workspace_link(&acme.id, "ana", LinkKind::Project, "secret"),
        Err(MemberError::NotAllowed(_))
    ));
}

#[test]
fn access_follows_what_a_person_was_invited_to() {
    let s = store("scope");
    let net = Loopback::default();
    let acme = s.create_workspace("Acme", "ana").unwrap().id;
    let other = s.create_workspace("Other", "ana").unwrap().id;
    s.workspace_link(&acme, "ana", LinkKind::Project, "site")
        .unwrap();
    s.workspace_link(&acme, "ana", LinkKind::Repo, "/src/site")
        .unwrap();
    s.workspace_link(&acme, "ana", LinkKind::Workspace, &other)
        .unwrap();
    s.workspace_link(&other, "ana", LinkKind::Project, "ops")
        .unwrap();
    s.ensure_owner("solo", "ana", "Ana").unwrap();

    // Kim: invited to the workspace. Covers its projects and repos, not the referenced workspace, not other projects.
    let inv = s
        .workspace_invite(&net, &acme, "ana", "kim", Role::Member)
        .unwrap();
    s.accept_invite(&net, &inv.code, "kim", "Kim", &[]).unwrap();
    assert_eq!(s.access("site", "kim").unwrap(), Some(Role::Member));
    assert_eq!(
        s.repo_access("/src/site", "kim").unwrap(),
        Some(Role::Member)
    );
    assert_eq!(
        s.access("ops", "kim").unwrap(),
        None,
        "a reference is not an invite"
    );
    assert_eq!(s.access("solo", "kim").unwrap(), None);
    assert_eq!(
        s.workspaces(Some("kim"))
            .unwrap()
            .iter()
            .map(|w| w.id.clone())
            .collect::<Vec<_>>(),
        std::slice::from_ref(&acme)
    );
    assert_eq!(
        s.projects_of("kim").unwrap(),
        vec![("site".to_string(), Role::Member)]
    );

    // Lee: invited to one project only.
    let inv = s.invite(&net, "solo", "ana", "lee", Role::Viewer).unwrap();
    s.accept_invite(&net, &inv.code, "lee", "Lee", &[]).unwrap();
    assert_eq!(s.access("solo", "lee").unwrap(), Some(Role::Viewer));
    assert_eq!(s.access("site", "lee").unwrap(), None);
    assert_eq!(s.repo_access("/src/site", "lee").unwrap(), None);

    // Unlinking the project ends Kim's access through the workspace.
    s.workspace_unlink(&acme, "ana", LinkKind::Project, "site")
        .unwrap();
    assert_eq!(s.access("site", "kim").unwrap(), None);

    // A teammate Kim shares into the workspace reaches its linked projects.
    s.workspace_link(&acme, "ana", LinkKind::Project, "site")
        .unwrap();
    let bo = serde_json::from_value(json!({"id": "bo", "name": "Bo", "agent": "claude"})).unwrap();
    s.share_agent(&sequence_core::workspaces::member_key(&acme), "kim", &bo)
        .unwrap();
    assert_eq!(s.resolve_mate("site", "kim", "mate:bo").unwrap().name, "Bo");
    assert!(s.resolve_mate("solo", "ana", "mate:bo").is_err());
}

#[test]
fn a_version_10_database_migrates_to_11_with_workspaces() {
    let d = std::env::temp_dir().join(format!("seq-ws-mig-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("sequence.db");
    drop(Store::open(&path).unwrap());
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(
        "DROP TABLE workspaces; DROP TABLE workspace_projects; DROP TABLE workspace_repos; DROP TABLE workspace_links;
         DROP TABLE contacts; PRAGMA user_version=10;",
    )
    .unwrap();
    drop(c);
    let s = Store::open(&path).unwrap();
    s.create_workspace("Back", "ana").unwrap();
    s.add_contact("kim", "Kim", None).unwrap();
    drop(s);
    let v: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, crate::common::current_schema_version());
}

/// Access checks and listings with 50 workspaces linking one project. Runs a short pass in the suite; for numbers use
/// `SEQ_BENCH=1 cargo test -p sequence-core --test core_suite workspaces:: --release bench -- --nocapture`.
#[test]
fn bench_access_with_many_workspaces() {
    let s = store("bench");
    let net = Loopback::default();
    for i in 0..50 {
        let w = s.create_workspace(&format!("W{i}"), "ana").unwrap().id;
        s.workspace_link(&w, "ana", LinkKind::Project, "site")
            .unwrap();
        s.workspace_link(&w, "ana", LinkKind::Project, &format!("p{i}"))
            .unwrap();
        if i == 49 {
            let inv = s
                .workspace_invite(&net, &w, "ana", "kim", Role::Member)
                .unwrap();
            s.accept_invite(&net, &inv.code, "kim", "Kim", &[]).unwrap();
        }
    }
    let n = if std::env::var_os("SEQ_BENCH").is_some() {
        2000
    } else {
        20
    };
    let t = std::time::Instant::now();
    for _ in 0..n {
        assert!(s.access("site", "kim").unwrap().is_some());
    }
    let a = t.elapsed().as_micros() as f64 / n as f64;
    let t = std::time::Instant::now();
    for _ in 0..n / 10 {
        assert_eq!(s.workspaces(Some("kim")).unwrap().len(), 1);
    }
    let l = t.elapsed().as_micros() as f64 / (n / 10) as f64;
    let t = std::time::Instant::now();
    for _ in 0..n / 10 {
        assert_eq!(s.workspaces(None).unwrap().len(), 51); // Changed contract: and Personal (spaces slice 2).
    }
    let all = t.elapsed().as_micros() as f64 / (n / 10) as f64;
    println!("BENCH access {a:.1} us; workspaces(kim) {l:.1} us; workspaces(all) {all:.1} us");
}

#[test]
fn workspace_human_roster_is_scoped_and_requires_membership() {
    let s = store("human-roster");
    let net = Loopback::default();
    let acme = s.create_workspace("Acme", "ana").unwrap().id;
    let other = s.create_workspace("Other", "ana").unwrap().id;
    let invite = s
        .workspace_invite(&net, &acme, "ana", "kim", Role::Member)
        .unwrap();
    s.accept_invite(&net, &invite.code, "kim", "Kim", &[])
        .unwrap();

    assert_eq!(
        s.workspace_teammates(&acme, "ana")
            .unwrap()
            .iter()
            .map(|m| m.member_id.as_str())
            .collect::<Vec<_>>(),
        ["kim"]
    );
    assert!(
        s.workspace_teammates(&other, "ana").unwrap().is_empty(),
        "an empty workspace has no teammates"
    );
    assert!(
        s.workspace_teammates(&acme, "kim")
            .unwrap()
            .iter()
            .all(|m| m.member_id != "kim"),
        "the viewer is not their own teammate"
    );
    assert!(
        s.workspace_teammates(&acme, "stranger").is_err(),
        "membership gates access to shared records"
    );
    assert_eq!(
        s.workspace_teammates(&acme, "ana").unwrap().len(),
        1,
        "switching away and back keeps the original roster"
    );
}

#[test]
fn workspace_icon_defaults_on_create_and_legacy_migration() {
    let d = std::env::temp_dir().join(format!("seq-ws-icon-migration-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("sequence.db");
    let s = Store::open(&path).unwrap();
    assert_eq!(
        serde_json::to_value(s.create_workspace("New", "ana").unwrap()).unwrap()["icon_id"],
        "initial"
    );
    drop(s);
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("DROP TABLE workspaces; CREATE TABLE workspaces(id TEXT PRIMARY KEY, name TEXT NOT NULL, created_at INTEGER NOT NULL); INSERT INTO workspaces VALUES('legacy', 'Legacy', 1); PRAGMA user_version=28;").unwrap();
    drop(c);
    let s = Store::open(&path).unwrap();
    assert_eq!(
        serde_json::to_value(s.workspace("legacy").unwrap().unwrap()).unwrap()["icon_id"],
        "initial"
    );
}

#[test]
fn workspace_icon_survives_reopen() {
    let d = std::env::temp_dir().join(format!("seq-ws-icon-reopen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("sequence.db");
    let s = Store::open(&path).unwrap();
    let id = s.create_workspace("Saved", "ana").unwrap().id;
    drop(s);
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute("UPDATE workspaces SET icon_id='sketch' WHERE id=?1", [&id])
        .unwrap();
    drop(c);
    let s = Store::open(&path).unwrap();
    assert_eq!(
        serde_json::to_value(s.workspace(&id).unwrap().unwrap()).unwrap()["icon_id"],
        "sketch"
    );
    // Changed contract: Personal (the person's, "me") lists too, so read ana's list.
    assert_eq!(
        serde_json::to_value(&s.workspaces(Some("ana")).unwrap()[0]).unwrap()["icon_id"],
        "sketch"
    );
}

/// Deleting a workspace leaves none of its join-link rows behind (a code made before would otherwise outlive it).
#[test]
fn deleting_a_workspace_takes_its_join_link_rows() {
    let d = std::env::temp_dir().join(format!("seq-ws-dellinks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("sequence.db");
    let s = Store::open(&path).unwrap();
    let gone = s.create_workspace("Gone", "ana").unwrap().id;
    let kept = s.create_workspace("Kept", "ana").unwrap().id;
    let c = rusqlite::Connection::open(&path).unwrap();
    for (code, ws) in [("inv_gone", &gone), ("inv_kept", &kept)] {
        c.execute(
            "INSERT INTO invite_links(code,project,role,invited_by,max_uses,uses,state,created_at,expires_at)
             VALUES(?1,'workspace:'||?2,'member','ana',5,0,'open',1,9999999999999)",
            [code, ws.as_str()],
        )
        .unwrap();
    }
    s.delete_workspace(&gone, "ana").unwrap();
    let left: Vec<String> = c
        .prepare("SELECT code FROM invite_links ORDER BY code")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        left,
        ["inv_kept"],
        "the deleted workspace's row goes; another's is not touched"
    );
}

/// A workspace a friend shared arrives as a row of its own, under a fresh local id, linked to the shared team: this
/// person's own "Main" (same name) and Personal keep their ids, links and members, and leaving drops only it.
#[test]
fn a_joined_shared_workspace_is_its_own_row_and_never_touches_this_persons_main_or_personal() {
    let s = store("joined");
    let main = s.create_workspace("Main", "me").unwrap();
    s.workspace_link(&main.id, "me", LinkKind::Project, "/work/app")
        .unwrap();
    let personal = s.personal_workspace().unwrap();
    let team = "ws-0123456789abcdef0123456789abcdef";

    let joined = s.joined_workspace(team, "Main").unwrap();
    assert_ne!(
        joined.id, main.id,
        "a fresh local id, never the friend's or this person's"
    );
    assert_eq!(
        (joined.name.as_str(), joined.team.as_deref(), joined.joined),
        ("Main", Some(team), true)
    );
    assert!(joined.projects.is_empty(), "folders stay on each computer");
    assert_eq!(
        s.joined_workspace(team, "Main").unwrap().id,
        joined.id,
        "once per team"
    );
    let renamed = s.joined_workspace(team, "Design").unwrap();
    assert_eq!(
        (renamed.id.as_str(), renamed.name.as_str()),
        (joined.id.as_str(), "Design"),
        "the host renamed it: the same row takes the chain's name"
    );
    assert_eq!(
        s.joined_workspace(team, " ").unwrap().name,
        "Design",
        "a name the store would refuse keeps the one there"
    );
    let mine = s.workspace(&main.id).unwrap().unwrap();
    assert_eq!(
        (mine.projects, mine.team, mine.joined),
        (vec!["/work/app".to_string()], None, false)
    );
    assert!(s.workspace(&personal).unwrap().unwrap().team.is_none());

    assert!(
        s.share_workspace(&personal, "ws-ffffffffffffffffffffffffffffffff")
            .is_err(),
        "Personal is never shared"
    );
    assert!(
        s.share_workspace(&joined.id, "ws-ffffffffffffffffffffffffffffffff")
            .is_err(),
        "nor a joined one"
    );
    let shared = s
        .share_workspace(&main.id, "ws-eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee")
        .unwrap();
    assert_eq!(
        (shared.team.as_deref(), shared.joined),
        (Some("ws-eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"), false)
    );
    assert!(
        s.share_workspace(&main.id, "ws-dddddddddddddddddddddddddddddddd")
            .is_err(),
        "shared once"
    );

    assert!(s.drop_joined_workspace(team).unwrap());
    assert!(
        s.workspace(&joined.id).unwrap().is_none(),
        "leaving drops the joined row"
    );
    assert!(
        !s.drop_joined_workspace("ws-eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee")
            .unwrap(),
        "never one this computer shared"
    );
    assert!(s.workspace(&main.id).unwrap().is_some() && s.workspace(&personal).unwrap().is_some());

    // A shared workspace moved onto this computer gets a fresh hosted row without touching existing ones.
    let moved_team = "ws-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let hosted = s.hosted_workspace(moved_team, "Main").unwrap();
    assert_ne!(hosted.id, main.id);
    assert_eq!(
        (hosted.name.as_str(), hosted.team.as_deref(), hosted.joined),
        ("Main", Some(moved_team), false)
    );
    assert_eq!(
        s.hosted_workspace(moved_team, "Renamed").unwrap().id,
        hosted.id,
        "idempotent and keeps existing owned name"
    );
    assert_eq!(
        s.hosted_workspace("ws-eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", "Other")
            .unwrap()
            .id,
        main.id,
        "an already-shared local workspace keeps its row"
    );
}
