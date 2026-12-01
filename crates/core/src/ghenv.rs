//! GitHub's token environment variables, ported from T3 Code's `environmentToken`
//! (`packages/source-control-github/src/server/GitHubCredentials.ts`, MIT, T3 Tools Inc.): which
//! variable supplies a host's token. It returns the variable's NAME, never its value: the token
//! itself stays in the process environment for gh to read, and Nova never sees it (the tos_lint
//! `gh_is_never_asked_for_its_token` bans reading gh's own stored token; the environment is gh's
//! own input).

/// A bare host name, optionally with a port (`ghe.example.com`, `git.local:8443`): anything else is
/// not a place a token may be sent to. T3's `HOSTNAME`.
fn host_ok(host: &str) -> bool {
    let label = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !s.starts_with('-')
            && !s.ends_with('-')
    };
    let (name, port) = match host.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (host, None),
    };
    let port_ok =
        port.is_none_or(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    port_ok && name.split('.').all(label)
}

/// github.com and GitHub's own enterprise cloud hosts take the `GH_TOKEN` pair (T3's `isGitHubDotCom`).
fn dot_com(host: &str) -> bool {
    host == "github.com" || host.ends_with(".ghe.com")
}

/// The name of the environment variable a host's token comes from, when one is set: `GH_TOKEN`, then
/// `GITHUB_TOKEN` for github.com (and `*.ghe.com`); `GH_ENTERPRISE_TOKEN`, then
/// `GITHUB_ENTERPRISE_TOKEN` for any other host, and only when `GH_HOST` names exactly that host —
/// so a remote URL can never pull the enterprise token to a different host. `None` otherwise.
pub fn env_token_var(host: &str, env: &dyn Fn(&str) -> Option<String>) -> Option<&'static str> {
    if !host_ok(host) {
        return None;
    }
    let names: &[&'static str] = if dot_com(host) {
        &["GH_TOKEN", "GITHUB_TOKEN"]
    } else if env("GH_HOST").is_some_and(|h| h.trim().eq_ignore_ascii_case(host)) {
        &["GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"]
    } else {
        &[]
    };
    names
        .iter()
        .copied()
        .find(|n| env(n).is_some_and(|v| !v.trim().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            vars.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    }

    /// github.com's pair, in T3's order: GH_TOKEN, then GITHUB_TOKEN.
    #[test]
    fn github_dot_com_uses_gh_token_then_github_token() {
        assert_eq!(
            env_token_var(
                "github.com",
                &env(&[("GH_TOKEN", "t"), ("GITHUB_TOKEN", "t")])
            ),
            Some("GH_TOKEN")
        );
        assert_eq!(
            env_token_var("github.com", &env(&[("GITHUB_TOKEN", "t")])),
            Some("GITHUB_TOKEN")
        );
    }

    /// An enterprise host's pair reaches it only when GH_HOST names that host exactly (T3's
    /// restriction, so no other host can pull the enterprise token).
    #[test]
    fn an_enterprise_host_uses_its_pair_only_when_gh_host_names_it() {
        let e = env(&[("GH_ENTERPRISE_TOKEN", "t"), ("GH_HOST", "ghe.example.com")]);
        assert_eq!(
            env_token_var("ghe.example.com", &e),
            Some("GH_ENTERPRISE_TOKEN")
        );
        let e = env(&[
            ("GH_ENTERPRISE_TOKEN", "t"),
            ("GH_HOST", "other.example.com"),
        ]);
        assert_eq!(
            env_token_var("ghe.example.com", &e),
            None,
            "GH_HOST names another host"
        );
        let e = env(&[("GH_ENTERPRISE_TOKEN", "t")]);
        assert_eq!(env_token_var("ghe.example.com", &e), None, "GH_HOST unset");
    }

    /// Nothing set, a blank value, or a name that is not a host all give no variable.
    #[test]
    fn nothing_set_or_a_bad_host_returns_none() {
        assert_eq!(env_token_var("github.com", &env(&[])), None);
        assert_eq!(
            env_token_var("github.com", &env(&[("GH_TOKEN", "  ")])),
            None,
            "a blank token is not set"
        );
        assert_eq!(
            env_token_var("https://ghe.example.com", &env(&[("GH_TOKEN", "t")])),
            None
        );
    }
}
