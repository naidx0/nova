//! A repository by its address, and what a link that somebody pastes leads to there.

use serde::{Deserialize, Serialize};

/// Host and path of an address, and the address without what somebody signs in with. Nothing for a folder of this computer,
/// which is another one elsewhere.
pub fn address(it: &str) -> Option<(String, String)> {
    let it = it.trim();
    let (way, rest) = match it.split_once("://") {
        Some((way, rest)) => (way.to_lowercase(), rest),
        None => {
            // `git@host:path`. With one letter before the colon it is a disk of Windows.
            let (host, path) = it.split_once(':')?;
            if host.contains('/') || host.contains('\\') || host.len() < 2 || path.is_empty() {
                return None;
            }
            (String::new(), it)
        }
    };
    if !["", "https", "http", "ssh", "git"].contains(&&*way) {
        return None;
    }
    let (place, path) = if way.is_empty() { rest.split_once(':')? } else { rest.split_once('/')? };
    let (who, host) = place.rsplit_once('@').map_or(("", place), |(who, host)| (who, host));
    // The name before `@` belongs to the way over ssh. A password or a key never goes along.
    let who = if way.is_empty() || way == "ssh" { who.split(':').next().unwrap_or_default() } else { "" };
    let name = host.split(':').next().unwrap_or_default().to_lowercase();
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path).trim_end_matches('/');
    let fine = |it: &str| it.bytes().all(|b| b.is_ascii_graphic()) && !it.contains(['?', '#', '\\']);
    if name.is_empty() || path.is_empty() || name.starts_with('-') || who.starts_with('-') || !fine(host) || !fine(path)
    {
        return None;
    }
    // These make no difference between large and small letters.
    let same = ["github.com", "gitlab.com", "bitbucket.org"].contains(&&*name);
    let is = format!("{name}/{}", if same { path.to_lowercase() } else { path.to_owned() });
    let at = if who.is_empty() { host.to_owned() } else { format!("{who}@{host}") };
    let whole = if way.is_empty() { format!("{at}:{path}.git") } else { format!("{way}://{at}/{path}.git") };
    Some((is, whole))
}

/// What a link leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepoPart {
    Whole,
    Pull(u64),
    Issue(u64),
}

/// A link to a repository, or to something in it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RepoLink {
    /// Host and path, as all ways to it have them.
    pub is: String,
    /// Where git gets it, without what somebody signs in with.
    pub address: String,
    /// The last part of its path, which is a name for a folder.
    pub name: String,
    pub part: RepoPart,
}

impl RepoLink {
    /// Nothing for all else.
    pub fn of(_: &str) -> Option<Self> {
        None
    }
}

/// Where a repository lies on this computer, or would.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoPlace {
    /// The project that is it already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<crate::WorkspaceId>,
    /// Its folder, or the one that it would get. Nothing: nobody said yet where such folders go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// It lies there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub there: bool,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_link_says_which_repository_it_is_and_what_in_it() {
        use RepoPart::*;
        let all = [
            ("https://github.com/Acme/Shop", Whole),
            (" github.com/acme/shop/ ", Whole),
            ("https://www.github.com/acme/shop.git", Whole),
            ("http://github.com/acme/shop?tab=readme-ov-file#shop", Whole),
            ("https://github.com/acme/shop/pull/482", Pull(482)),
            ("https://github.com/acme/shop/pull/482/files#diff-1", Pull(482)),
            ("https://github.com/acme/shop/issues/7#issuecomment-1", Issue(7)),
            ("git@github.com:acme/shop.git", Whole),
            ("ssh://git@github.com:22/acme/shop.git", Whole),
        ];
        for (text, part) in all {
            let it = RepoLink::of(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((&*it.is, it.part), ("github.com/acme/shop", part), "{text}");
            assert_eq!(it.name.to_lowercase(), "shop", "{text}");
            assert_eq!(address(&it.address).unwrap().0, it.is, "{text}");
        }
        assert_eq!(RepoLink::of("https://git.example.com/a/b/till.git").unwrap().name, "till");
        let signed = RepoLink::of("https://somebody:secret@git.example.com/a/till.git").unwrap();
        assert_eq!(signed.address, "https://git.example.com/a/till.git");
    }

    #[test]
    fn what_is_no_repository_is_a_page_or_words() {
        for none in [
            "",
            "shop",
            "https://github.com",
            "https://github.com/acme",
            "https://github.com/settings/profile",
            "https://github.com/acme/shop/tree/main/src",
            "https://github.com/acme/shop/blob/main/a.rs",
            "https://github.com/acme/shop/pull/new",
            "https://github.com/acme/shop/issues",
            "https://github.com/acme/shop/pull/0",
            "https://github.com/acme/--upload-pack=x y",
            "https://github.com/acme/..",
            "https://example.com/a/b",
            "https://github.com.example.com/acme/shop",
            "http://git.example.com/a/till.git",
            "git://git.example.com/a/till.git",
            "look at https://github.com/acme/shop",
            "note: this",
            "a:b",
            "/home/me/shop.git",
            "C:\\work\\shop.git",
            "file:///work/shop.git",
            "ext::sh -c x",
            "ssh://-oProxyCommand=x/a/shop.git",
        ] {
            assert_eq!(RepoLink::of(none), None, "{none}");
        }
    }
}
