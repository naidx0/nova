//! A GitHub repository brought into a workspace on the GitHub sign-in, with no token to paste: the account's
//! repositories ([`repos`]), a clone that carries the sign-in to git for that one run ([`auth_env`]), and a note about
//! the repository for the workspace's memory ([`note`]), so every Pilot working there finds it without being told.
use crate::peers::github_link::{GhApi, SIGNED_OUT};
use base64::Engine as _;
use serde::{Deserialize, Serialize};

/// One repository the signed-in account can reach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repo {
    /// `owner/name`.
    pub full_name: String,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    /// Where GitHub says it clones from; read only in a test profile ([`clone_url`]).
    #[serde(default)]
    pub clone_url: Option<String>,
}

/// What git clones for `repo`: GitHub's https address. A test profile never reaches GitHub, so there it clones the
/// address its stand-in GitHub gave (a folder on this computer).
pub fn clone_url(repo: &Repo, test_profile: bool) -> String {
    match repo.clone_url.as_deref().filter(|_| test_profile) {
        Some(u) => u.to_string(),
        None => format!("https://github.com/{}.git", repo.full_name),
    }
}

/// The account's repositories, most recently pushed first (GitHub's first page of 100).
pub const LIST: &str = "/user/repos?per_page=100&sort=pushed";

/// `GET /user/repos`: what the sign-in can clone.
pub fn repos(api: &dyn GhApi, token: &str) -> Result<Vec<Repo>, String> {
    match api.call("GET", LIST, token, None)? {
        (200, body) => serde_json::from_str(&body)
            .map_err(|_| "GitHub answered something Nova could not read.".to_string()),
        (401, _) => Err(SIGNED_OUT.into()),
        (code, _) => Err(format!("GitHub answered {code}.")),
    }
}

/// git's environment for one clone of `url` on the sign-in `token`: an Authorization header for github.com only, set
/// through `GIT_CONFIG_*` so it lives for that run and is never written to the clone's config or its remote URL.
/// Any other host gets nothing.
pub fn auth_env(url: &str, token: &str) -> Vec<(String, String)> {
    if !url.starts_with("https://github.com/") || token.is_empty() {
        return Vec::new();
    }
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"));
    vec![
        ("GIT_CONFIG_COUNT".into(), "1".into()),
        (
            "GIT_CONFIG_KEY_0".into(),
            "http.https://github.com/.extraheader".into(),
        ),
        (
            "GIT_CONFIG_VALUE_0".into(),
            format!("AUTHORIZATION: basic {basic}"),
        ),
    ]
}

/// Who wrote an imported repository's note, as the Memory page shows it.
pub const SOURCE: &str = "GitHub import";

/// The memory note for `repo` cloned at `folder`: its title (the repository) and what a Pilot needs to find and use it.
pub fn note(repo: &Repo, folder: &str) -> (String, String) {
    let mut body = format!(
        "GitHub repository {} ({}), cloned to {folder}",
        repo.full_name,
        if repo.private { "private" } else { "public" }
    );
    if let Some(b) = repo.default_branch.as_deref().filter(|b| !b.is_empty()) {
        body += &format!(", default branch {b}");
    }
    if let Some(l) = repo.language.as_deref().filter(|l| !l.is_empty()) {
        body += &format!(", mostly {l}");
    }
    body += ".";
    if let Some(d) = repo
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        body += &format!(" {d}");
    }
    (repo.full_name.clone(), body)
}

impl crate::Api {
    /// After a repository is cloned at `folder` and linked into a workspace: its note in that workspace's memory, the
    /// layer every Pilot working there reads (a folder in no workspace keeps it in the person's own memory).
    pub fn github_import_note(&self, repo: Repo, folder: String) -> crate::R<()> {
        let (key, body) = note(&repo, &folder);
        let in_workspace = self
            .store
            .lock()
            .map_err(|e| e.to_string())?
            .workspaces_of_project(&folder)
            .is_ok_and(|w| !w.is_empty());
        let source = Some(SOURCE.to_string());
        if in_workspace {
            self.memory_remember(
                "workspace".into(),
                key,
                body,
                source,
                Some(folder),
                None,
                None,
                None,
            )
        } else {
            self.memory_remember(
                "person".into(),
                key,
                body,
                source,
                None,
                None,
                None,
                Some(true),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::memlayers::{Asker, Place, Who};
    use serde_json::Value;
    use std::cell::RefCell;

    /// An Api on its own store in memory.
    fn test_api() -> crate::Api {
        use sequence_core::approval::{ApprovalHub, Mode};
        struct Sink;
        impl crate::Events for Sink {
            fn emit(&self, _: &str, _: Value) {}
        }
        let (hub, _) = ApprovalHub::new(Mode::Ask);
        crate::Api {
            store: std::sync::Arc::new(sequence_core::sync::Mutex::new(
                sequence_core::Store::memory_db().unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: std::path::PathBuf::new(),
            runs: std::sync::Arc::default(),
            events: std::sync::Arc::new(Sink),
            live: Default::default(),
        }
    }

    struct Fake {
        answer: (u16, String),
        asked: RefCell<Vec<(String, String, String)>>,
    }

    impl GhApi for Fake {
        fn call(
            &self,
            method: &str,
            path: &str,
            token: &str,
            _: Option<&Value>,
        ) -> Result<(u16, String), String> {
            self.asked
                .borrow_mut()
                .push((method.into(), path.into(), token.into()));
            Ok(self.answer.clone())
        }
    }

    fn fake(code: u16, body: &str) -> Fake {
        Fake {
            answer: (code, body.into()),
            asked: RefCell::new(Vec::new()),
        }
    }

    /// The sign-in lists its repositories with its own token: no token is asked of the person.
    #[test]
    fn the_sign_in_lists_its_repositories() {
        let gh = fake(
            200,
            r#"[{"full_name":"acme/site","private":true,"description":"The site","default_branch":"main","language":"Rust"},
                {"full_name":"acme/docs"}]"#,
        );
        let got = repos(&gh, "ghu_test").unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].full_name, "acme/site");
        assert!(got[0].private);
        assert_eq!(got[1].description, None);
        assert_eq!(
            gh.asked.borrow()[0],
            ("GET".into(), LIST.into(), "ghu_test".into())
        );
    }

    /// Outside a test profile a repository always clones from GitHub, whatever address the answer carried.
    #[test]
    fn a_repository_clones_from_github() {
        let mut r: Repo =
            serde_json::from_str(r#"{"full_name":"acme/site","clone_url":"file:///elsewhere"}"#)
                .unwrap();
        assert_eq!(clone_url(&r, false), "https://github.com/acme/site.git");
        assert_eq!(clone_url(&r, true), "file:///elsewhere");
        r.clone_url = None;
        assert_eq!(clone_url(&r, true), "https://github.com/acme/site.git");
    }

    #[test]
    fn a_refused_sign_in_says_sign_in_again() {
        assert_eq!(repos(&fake(401, ""), "ghu_old").unwrap_err(), SIGNED_OUT);
        assert_eq!(
            repos(&fake(500, ""), "ghu_x").unwrap_err(),
            "GitHub answered 500."
        );
    }

    /// The sign-in reaches git as a header for github.com only, never for another host.
    #[test]
    fn the_clone_header_is_for_github_only() {
        let env = auth_env("https://github.com/acme/site.git", "ghu_abc");
        assert_eq!(env.len(), 3);
        assert_eq!(env[1].1, "http.https://github.com/.extraheader");
        let basic = base64::engine::general_purpose::STANDARD.encode("x-access-token:ghu_abc");
        assert_eq!(env[2].1, format!("AUTHORIZATION: basic {basic}"));
        assert!(auth_env("https://gitlab.com/acme/site.git", "ghu_abc").is_empty());
        assert!(auth_env("git@github.com:acme/site.git", "ghu_abc").is_empty());
        assert!(auth_env("https://github.com/acme/site.git", "").is_empty());
    }

    /// A clone run with a header in its environment keeps nothing of it: the clone's config and remote carry no secret.
    #[test]
    fn a_clone_with_the_header_keeps_no_secret() {
        let tmp = tempfile::tempdir().unwrap();
        let origin =
            crate::new_project::create_in("shop", tmp.path(), Some(("Test", "test@example.com")))
                .unwrap();
        let into = tmp.path().join("into");
        std::fs::create_dir_all(&into).unwrap();
        let env = vec![
            ("GIT_CONFIG_COUNT".to_string(), "1".to_string()),
            (
                "GIT_CONFIG_KEY_0".to_string(),
                "http.extraheader".to_string(),
            ),
            (
                "GIT_CONFIG_VALUE_0".to_string(),
                "AUTHORIZATION: basic c2VjcmV0LXRlc3Q=".to_string(),
            ),
        ];
        let made = crate::new_project::clone_into_with(&origin.path, &into, &env).unwrap();
        let config =
            std::fs::read_to_string(std::path::Path::new(&made.path).join(".git/config")).unwrap();
        assert!(
            !config.contains("c2VjcmV0LXRlc3Q="),
            "no header kept: {config}"
        );
        assert!(!config.contains("extraheader"), "no header kept: {config}");
    }

    #[test]
    fn the_note_names_the_repository_and_where_it_is() {
        let repo = Repo {
            full_name: "acme/site".into(),
            private: true,
            description: Some("The marketing site ".into()),
            default_branch: Some("main".into()),
            language: Some("TypeScript".into()),
            clone_url: None,
        };
        let (key, body) = note(&repo, "/work/site");
        assert_eq!(key, "acme/site");
        assert_eq!(
            body,
            "GitHub repository acme/site (private), cloned to /work/site, default branch main, mostly TypeScript. The marketing site"
        );
    }

    /// A repository cloned outside every workspace still lands in memory: the person's own, which every Pilot reads.
    #[test]
    fn a_repository_in_no_workspace_is_in_the_persons_memory() {
        let api = test_api();
        let folder = "/work/loose".to_string();
        api.store
            .lock()
            .unwrap()
            .add_project(&folder, "loose", &folder)
            .unwrap();
        let repo: Repo =
            serde_json::from_str(r#"{"full_name":"acme/loose","description":"A side project"}"#)
                .unwrap();
        api.github_import_note(repo, folder).unwrap();
        let s = api.store.lock().unwrap();
        let who = Who::Person("me".into());
        let place = Place {
            project: Some("/work/elsewhere".into()),
            ..Default::default()
        };
        let found = s
            .mem_search_as(
                &Asker::of(&who, Some("scout")),
                None,
                &who,
                &place,
                "acme/loose side project",
                |_| true,
                5,
            )
            .unwrap();
        let hit = found
            .iter()
            .find(|(e, _)| e.text.contains("acme/loose"))
            .expect("a Pilot anywhere finds it");
        assert_eq!(hit.0.layer, sequence_core::memlayers::Layer::Person);
    }

    /// An imported repository's note lands in the workspace's memory, where a Pilot's search in that workspace finds it.
    #[test]
    fn an_imported_repository_is_in_the_workspaces_memory() {
        let api = test_api();
        let folder = "/work/site".to_string();
        let ws = api.workspaces_create("Harbor".into(), "me".into()).unwrap();
        api.store
            .lock()
            .unwrap()
            .add_project(&folder, "site", &folder)
            .unwrap();
        api.workspace_link_project(ws.id.clone(), "me".into(), folder.clone())
            .unwrap();
        let repo = Repo {
            full_name: "acme/site".into(),
            private: false,
            description: Some("The marketing site".into()),
            default_branch: Some("main".into()),
            language: None,
            clone_url: None,
        };
        api.github_import_note(repo, folder.clone()).unwrap();
        let s = api.store.lock().unwrap();
        let place = Place {
            workspace: Some(ws.id.clone()),
            project: Some(folder),
            ..Default::default()
        };
        // A Pilot's run reads as the person's seat in its project (`mem_brain_seat`), logged as the Pilot.
        let who = Who::Person("me".into());
        let found = s
            .mem_search_as(
                &Asker::of(&who, Some("scout")),
                None,
                &who,
                &place,
                "acme/site marketing",
                |_| true,
                5,
            )
            .unwrap();
        let hit = found
            .iter()
            .find(|(e, _)| e.text.contains("acme/site"))
            .expect("the Pilot finds the repository");
        assert_eq!(hit.0.layer, sequence_core::memlayers::Layer::Workspace);
        assert!(hit.0.text.contains("cloned to /work/site"));
    }
}
