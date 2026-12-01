//! Raw failures in plain words: a server, OAuth, CLI or HTTP failure plus the service it came from becomes one
//! sentence a person can act on, at most one action, and the raw text kept for a tooltip or Copy.

/// The one thing the person can do about a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Retry,
    SignInAgain,
    OpenSettings,
    CheckConnection,
    None,
}

/// A failure said plainly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plain {
    /// What happened and what to do, in one sentence, with no codes or ids.
    pub sentence: String,
    pub action: Action,
    /// The original code or message for a tooltip or Copy, with tokens, keys and URL passwords replaced by
    /// `[redacted]`.
    pub raw: String,
}

/// Turns `raw` (a status code, an OAuth error, a CLI or network message) from `service` into a [`Plain`].
/// `service` is shown as is: pass a display name ("GitHub"), never an id.
pub fn plain(service: &str, raw: &str) -> Plain {
    let s = match service.trim() {
        "" => "The service",
        name => name,
    };
    let low = raw.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let status = status(&low);
    // Phrases first, most specific to least: a CLI's "not found on PATH" is not a 404, ENOTFOUND is the network.
    let (sentence, action) = if has(&["not found on path", "command not found", "not installed"])
        || (low.contains("spawn") && low.contains("enoent"))
    {
        (
            format!("{s} isn't installed on this computer. Install it from settings."),
            Action::OpenSettings,
        )
    } else if has(&[
        "enotfound",
        "econnrefused",
        "connection refused",
        "unreachable",
        "could not resolve",
        "dns",
        "offline",
        "no route to host",
        "connection reset",
        "certificate",
        "ssl",
        "tls handshake",
    ]) {
        (
            format!("Sequence couldn't reach {s}. Check your internet connection."),
            Action::CheckConnection,
        )
    } else if has(&["not logged in", "not signed in", "login required"]) {
        (
            format!("{s} isn't signed in on this computer. Sign in to use it."),
            Action::SignInAgain,
        )
    } else if status.is_none()
        && has(&["access_denied", "user_cancelled", "authorization_cancelled"])
    {
        (
            format!("Sign-in to {s} was cancelled. Sign in again when you're ready."),
            Action::SignInAgain,
        )
    } else if has(&["invalid_grant", "expired", "unauthorized", "invalid_token"])
        || status == Some(401)
    {
        (
            format!("{s} signed you out. Sign in again to keep going."),
            Action::SignInAgain,
        )
    } else if has(&["rate limit", "rate_limit", "too many requests"]) || status == Some(429) {
        (
            format!("{s} is busy with too many requests. Wait a minute and try again."),
            Action::Retry,
        )
    } else if has(&["timed out", "timeout"]) || status == Some(408) {
        (
            format!("{s} took too long to answer. Try again."),
            Action::Retry,
        )
    } else if has(&["forbidden"]) || status == Some(403) {
        (
            format!("{s} didn't allow that. Check your access in settings."),
            Action::OpenSettings,
        )
    } else if status == Some(404) {
        (
            format!("{s} couldn't find that. Check it in settings and try again."),
            Action::OpenSettings,
        )
    } else if has(&[
        "overloaded",
        "unavailable",
        "bad gateway",
        "internal server",
    ]) || status.is_some_and(|n| n >= 500)
    {
        (
            format!("{s} is having trouble right now. Try again in a few minutes."),
            Action::Retry,
        )
    } else {
        (format!("{s} couldn't finish. Try again."), Action::Retry)
    };
    Plain {
        sentence,
        action,
        raw: redact(raw),
    }
}

/// The HTTP status in `low`: first a 4xx/5xx right after http, status, code, error or returned (`E401` counts),
/// else the first bare one that does not follow a `:` (a port or a line number).
fn status(low: &str) -> Option<u16> {
    let mut toks: Vec<(usize, &str)> = Vec::new();
    let mut start = None;
    for (i, c) in low.char_indices() {
        if c.is_ascii_alphanumeric() {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            toks.push((s, &low[s..i]));
        }
    }
    if let Some(s) = start {
        toks.push((s, &low[s..]));
    }
    let code = |t: &str| {
        let d = t.strip_prefix('e').unwrap_or(t);
        (d.len() == 3)
            .then(|| d.parse::<u16>().ok())
            .flatten()
            .filter(|n| (400..600).contains(n))
    };
    const KEYS: [&str; 5] = ["http", "status", "code", "error", "returned"];
    let named = toks.iter().enumerate().find_map(|(k, (_, t))| {
        let n = code(t)?;
        toks[k.saturating_sub(3)..k]
            .iter()
            .any(|(_, w)| KEYS.contains(w))
            .then_some(n)
    });
    named.or_else(|| {
        toks.iter().find_map(|&(p, t)| {
            let after_colon = p > 0 && low.as_bytes()[p - 1] == b':';
            (!t.starts_with('e') && !after_colon)
                .then(|| code(t))
                .flatten()
        })
    })
}

/// `raw` with bearer tokens, URL passwords, `token=`/`code=`/`key=` values and known key prefixes replaced by
/// `[redacted]`.
fn redact(raw: &str) -> String {
    let b = raw.as_bytes();
    let low = raw.to_ascii_lowercase();
    let word_start =
        |i: usize| i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b"_-".contains(&b[i - 1]));
    // Where a secret starting at `i` begins, if one does.
    let secret_at = |i: usize| -> Option<usize> {
        let rest = &raw[i..];
        let lrest = &low[i..];
        if let Some(auth) = rest.strip_prefix("://") {
            let end = auth
                .find(|c: char| "/?#\"' \t\n".contains(c))
                .unwrap_or(auth.len());
            return auth[..end].contains('@').then_some(i + 3);
        }
        if lrest.starts_with("bearer ") && word_start(i) {
            return Some(i + 7);
        }
        for name in ["token=", "code=", "key=", "secret=", "password="] {
            if lrest.starts_with(name) {
                return Some(i + name.len());
            }
        }
        let xox = rest.len() > 4
            && rest.starts_with("xox")
            && b[i + 3].is_ascii_lowercase()
            && b[i + 4] == b'-';
        let prefix = [
            "ghp_",
            "gho_",
            "ghs_",
            "ghu_",
            "ghr_",
            "github_pat_",
            "sk-",
            "AIza",
        ]
        .iter()
        .any(|p| rest.starts_with(p));
        ((xox || prefix) && word_start(i)).then_some(i)
    };
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw.is_char_boundary(i) && b[i].is_ascii() {
            if let Some(v) = secret_at(i) {
                let end = raw[v..]
                    .find(|c: char| c.is_whitespace() || "&\"'`,;)]<>@".contains(c))
                    .map_or(raw.len(), |e| v + e);
                out.push_str(&raw[i..v]);
                if end > v {
                    out.push_str("[redacted]");
                }
                i = end.max(v);
                continue;
            }
        }
        let c = raw[i..].chars().next().unwrap_or_default();
        out.push(c);
        i += c.len_utf8().max(1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_raw_failure_maps_to_one_plain_sentence() {
        use Action::*;
        let table: &[(&str, &str, Action)] = &[
            (
                "401",
                "GitHub signed you out. Sign in again to keep going.",
                SignInAgain,
            ),
            (
                "HTTP/1.1 401 Unauthorized",
                "GitHub signed you out. Sign in again to keep going.",
                SignInAgain,
            ),
            (
                "invalid_grant (request req_7f3a9c)",
                "GitHub signed you out. Sign in again to keep going.",
                SignInAgain,
            ),
            (
                "the code expired before the sign-in finished",
                "GitHub signed you out. Sign in again to keep going.",
                SignInAgain,
            ),
            (
                "token expired",
                "GitHub signed you out. Sign in again to keep going.",
                SignInAgain,
            ),
            (
                "access_denied",
                "Sign-in to GitHub was cancelled. Sign in again when you're ready.",
                SignInAgain,
            ),
            (
                "not logged in",
                "GitHub isn't signed in on this computer. Sign in to use it.",
                SignInAgain,
            ),
            (
                "GitHub is not signed in to Google",
                "GitHub isn't signed in on this computer. Sign in to use it.",
                SignInAgain,
            ),
            (
                "403 Forbidden",
                "GitHub didn't allow that. Check your access in settings.",
                OpenSettings,
            ),
            (
                "gh not found on PATH",
                "GitHub isn't installed on this computer. Install it from settings.",
                OpenSettings,
            ),
            (
                "codex is not installed",
                "GitHub isn't installed on this computer. Install it from settings.",
                OpenSettings,
            ),
            (
                "sh: gh: command not found",
                "GitHub isn't installed on this computer. Install it from settings.",
                OpenSettings,
            ),
            (
                "404 Not Found",
                "GitHub couldn't find that. Check it in settings and try again.",
                OpenSettings,
            ),
            ("408", "GitHub took too long to answer. Try again.", Retry),
            (
                "timed out",
                "GitHub took too long to answer. Try again.",
                Retry,
            ),
            (
                "operation timeout after 30s",
                "GitHub took too long to answer. Try again.",
                Retry,
            ),
            (
                "429 Too Many Requests",
                "GitHub is busy with too many requests. Wait a minute and try again.",
                Retry,
            ),
            (
                "rate_limited",
                "GitHub is busy with too many requests. Wait a minute and try again.",
                Retry,
            ),
            (
                "rate limit exceeded",
                "GitHub is busy with too many requests. Wait a minute and try again.",
                Retry,
            ),
            (
                "500",
                "GitHub is having trouble right now. Try again in a few minutes.",
                Retry,
            ),
            (
                "HTTP 503 Service Unavailable",
                "GitHub is having trouble right now. Try again in a few minutes.",
                Retry,
            ),
            (
                "529 overloaded",
                "GitHub is having trouble right now. Try again in a few minutes.",
                Retry,
            ),
            (
                "connection refused",
                "Sequence couldn't reach GitHub. Check your internet connection.",
                CheckConnection,
            ),
            (
                "getaddrinfo ENOTFOUND api.github.com",
                "Sequence couldn't reach GitHub. Check your internet connection.",
                CheckConnection,
            ),
            (
                "network is unreachable",
                "Sequence couldn't reach GitHub. Check your internet connection.",
                CheckConnection,
            ),
            (
                "could not resolve host",
                "Sequence couldn't reach GitHub. Check your internet connection.",
                CheckConnection,
            ),
            (
                "something odd 0x1f",
                "GitHub couldn't finish. Try again.",
                Retry,
            ),
            ("", "GitHub couldn't finish. Try again.", Retry),
            // Review of PR 1279: only the OAuth codes mean a cancelled sign-in, and a status wins over words.
            (
                "access_denied",
                "Sign-in to GitHub was cancelled. Sign in again when you're ready.",
                SignInAgain,
            ),
            (
                "user_cancelled",
                "Sign-in to GitHub was cancelled. Sign in again when you're ready.",
                SignInAgain,
            ),
            (
                "authorization_cancelled",
                "Sign-in to GitHub was cancelled. Sign in again when you're ready.",
                SignInAgain,
            ),
            (
                "EACCES: permission denied, open '/x/hosts.yml'",
                "GitHub couldn't finish. Try again.",
                Retry,
            ),
            (
                "HTTP 403: access denied to repository",
                "GitHub didn't allow that. Check your access in settings.",
                OpenSettings,
            ),
            (
                "context canceled",
                "GitHub couldn't finish. Try again.",
                Retry,
            ),
            // A port or a line number never shadows the real status.
            (
                "request to https://api.github.com:443/repos failed, status 502",
                "GitHub is having trouble right now. Try again in a few minutes.",
                Retry,
            ),
            (
                "panicked at src/x.rs:503:9, returned 401",
                "GitHub signed you out. Sign in again to keep going.",
                SignInAgain,
            ),
            (
                "certificate has expired",
                "Sequence couldn't reach GitHub. Check your internet connection.",
                CheckConnection,
            ),
            (
                "npm ERR! code E401",
                "GitHub signed you out. Sign in again to keep going.",
                SignInAgain,
            ),
            // A missing config file is not a missing program; a missing program spawned by name is.
            (
                "ENOENT: no such file or directory, open '/Users/x/.config/gh/hosts.yml'",
                "GitHub couldn't finish. Try again.",
                Retry,
            ),
            (
                "spawn gh ENOENT",
                "GitHub isn't installed on this computer. Install it from settings.",
                OpenSettings,
            ),
        ];
        for (raw, sentence, action) in table {
            let p = plain("GitHub", raw);
            assert_eq!(
                (p.sentence.as_str(), p.action),
                (*sentence, *action),
                "raw {raw:?}"
            );
            assert_eq!(p.raw, *raw);
            assert!(
                !p.sentence.to_lowercase().contains("error"),
                "{raw:?}: {}",
                p.sentence
            );
            assert!(!p.sentence.contains('\u{00B7}'), "{raw:?}: {}", p.sentence);
            assert!(
                !p.sentence.chars().any(|c| c.is_ascii_digit()),
                "an id or code leaked: {}",
                p.sentence
            );
            assert!(!p.sentence.contains("req_"), "an id leaked: {}", p.sentence);
            assert!(p.sentence.ends_with('.'), "{}", p.sentence);
        }
        // An unnamed service still reads as a sentence.
        assert_eq!(
            plain(" ", "boom").sentence,
            "The service couldn't finish. Try again."
        );
    }

    #[test]
    fn raw_never_keeps_a_secret() {
        // (raw, planted secrets, text that must survive)
        let table: &[(&str, &[&str], &str)] = &[
            (
                "401 Unauthorized: Authorization: Bearer abc.DEF-123_xyz",
                &["abc.DEF-123_xyz"],
                "Bearer ",
            ),
            (
                "fatal: could not read from https://x-access-token:ghp_AAAA1111@github.com/o/r.git",
                &["x-access-token", "ghp_AAAA1111"],
                "@github.com/o/r.git",
            ),
            (
                "POST /token?access_token=tok123&refresh_token=ref456 returned 400",
                &["tok123", "ref456"],
                "returned 400",
            ),
            (
                "callback ?code=oauthcode789&state=s",
                &["oauthcode789"],
                "state=s",
            ),
            (
                "GET /v1?key=AIzaSyFAKEKEY returned 403",
                &["SyFAKEKEY"],
                "returned 403",
            ),
            ("token=plain999 rejected", &["plain999"], "rejected"),
            (
                "bad credentials gho_BBBB2222",
                &["gho_BBBB2222"],
                "bad credentials",
            ),
            (
                "installation ghs_CCCC3333 revoked",
                &["ghs_CCCC3333"],
                "revoked",
            ),
            (
                "pat github_pat_11ABCDEF_xyz expired",
                &["github_pat_11ABCDEF_xyz", "11ABCDEF"],
                "expired",
            ),
            (
                "key sk-proj-FAKE999 invalid",
                &["sk-proj-FAKE999", "FAKE999"],
                "invalid",
            ),
            (
                "key sk-ant-api03-FAKE888 invalid",
                &["sk-ant-api03-FAKE888", "FAKE888"],
                "invalid",
            ),
            (
                "slack xoxb-1234-5678-abcd invalid_auth",
                &["xoxb-1234-5678-abcd", "5678"],
                "invalid_auth",
            ),
            (
                "google AIzaFAKE777 denied",
                &["AIzaFAKE777", "FAKE777"],
                "denied",
            ),
        ];
        for (raw, secrets, kept) in table {
            let p = plain("GitHub", raw);
            assert!(p.raw.contains("[redacted]"), "{raw:?} gave {:?}", p.raw);
            assert!(p.raw.contains(kept), "{raw:?} lost {kept:?}: {:?}", p.raw);
            for s in *secrets {
                assert!(!p.raw.contains(s), "{raw:?} kept {s:?}: {:?}", p.raw);
                assert!(!p.sentence.contains(s), "{raw:?}: {}", p.sentence);
            }
        }
    }
}
