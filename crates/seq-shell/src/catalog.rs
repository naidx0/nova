//! The shipped plugin catalog: the plugins Sequence knows by id, so Settings can list them and the
//! person never has to paste a git URL. An entry's `url` is any git source `plugin_folder` reads —
//! `https://`, `ssh://`, `git@` or a local `*.git` path; a local path is how a test resolves a catalog
//! id with no network.
use crate::Api;

/// One catalog entry: the id `plugin_preview`/`plugin_install` resolve, the name and one-line note the
/// picker shows, and the git source cloned and verified like any other plugin source.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Entry<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub url: &'a str,
    pub note: &'a str,
}

/// The catalog. The example lives in the public `sequence-plugins` repo's `plugins/example` folder —
/// a `:<subdir>` after the `.git` names it (see `plugin_folder`).
pub const CATALOG: &[Entry<'static>] = &[Entry {
    id: "example",
    name: "Example",
    url: "https://github.com/naidx0/sequence-plugins.git:plugins/example",
    note: "Catalog example: a canned events feed from the sequence-plugins repo.",
}];

impl Api {
    /// The shipped plugin catalog, in list order.
    pub fn plugin_catalog(&self) -> Vec<Entry<'static>> {
        CATALOG.to_vec()
    }
}
