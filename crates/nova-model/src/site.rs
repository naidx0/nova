//! Whose an address is.

use std::cmp::Ordering;
use std::net::{IpAddr, Ipv4Addr};

use crate::files::file_path;

/// `https://example.com:8443`, and nothing for what is no site.
pub fn origin_of(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once("://")?;
    let host = rest.split(['/', '\\', '?', '#']).next()?.rsplit('@').next()?;
    // On Windows a page of another computer has one that looks like a site.
    let web = matches!(scheme, "http" | "https") && !host.is_empty() && !crate::far_page::is(address);
    web.then(|| format!("{scheme}://{}", host.to_lowercase()))
}

/// `mail.shop.example`, to say where a run did not go: what it read can stand in the rest of the address.
pub fn house_of(address: &str) -> String {
    origin_of(address).and_then(|it| Some(it.split_once("://")?.1.to_owned())).unwrap_or_default()
}

/// What belongs to one owner: `mail.example.co.uk` is `example.co.uk`. Whose sign-in is used goes by it; who may read
/// which cookie the engine decides, by its own list. What a page made itself (`blob:`) belongs to the site that made it.
pub fn site_of(address: &str) -> Option<String> {
    let origin = origin_of(address.strip_prefix("blob:").unwrap_or(address))?;
    let whole = origin.split_once("://")?.1;
    let host = whole.rsplit_once(':').map_or(whole, |(host, _)| host);
    // With a dot at its end it is the same name.
    let parts: Vec<_> = host.trim_end_matches('.').split('.').collect();
    // One of this house has its port in its name: there each port is a program of its own.
    if parts.len() < 2
        || parts.iter().all(|p| p.parse::<u8>().is_ok())
        || host.starts_with('[')
        || host.ends_with(".localhost")
    {
        return Some(whole.into());
    }
    Some(parts[parts.len().saturating_sub(ending(&parts) + 1)..].join("."))
}

/// The sites that a sentence names. One of a mail address is none: it says to whom, and not where.
pub fn sites_in(words: &str) -> Vec<String> {
    let ends = |it: char| it.is_whitespace() || "()<>[]{}\"'`,;".contains(it);
    let site = |word: &str| {
        let word = word.trim_end_matches(['.', ':', '!', '?']);
        if word.contains("://") {
            return site_of(word);
        }
        let host = word.split(['/', '?', '#']).next()?.to_lowercase();
        let name = host.split(':').next()?;
        // `readme.md` is a name of the web as well, and that of a stranger.
        let file = host == word.to_lowercase() && crate::files::FileKind::of(word) != crate::files::FileKind::Text;
        let is = is_top(name.rsplit_once('.')?.1) && !name.starts_with('.') && !host.contains('@') && !file;
        is.then(|| site_of(&format!("https://{host}")))?
    };
    words.split(ends).filter_map(site).collect()
}

/// The ends of names below which each name has an owner of its own: `com`, `co.uk`, `github.io`. Its first line says of
/// which day it is.
const SUFFIXES: &str = include_str!("suffixes/list.txt");

/// Whether the list has this very rule. Its lines are sorted, so this takes no more than some twenty looks.
fn has(rule: &str) -> bool {
    let all = SUFFIXES.split_once("\n\n").map_or("", |it| it.1).as_bytes();
    let (mut from, mut to) = (0, all.len());
    while from < to {
        let middle = from + (to - from) / 2;
        let begins = all[from..middle].iter().rposition(|b| *b == b'\n').map_or(from, |at| from + at + 1);
        let ends = all[middle..to].iter().position(|b| *b == b'\n').map_or(to, |at| middle + at);
        match all[begins..ends].cmp(rule.as_bytes()) {
            Ordering::Equal => return true,
            Ordering::Less => from = ends + 1,
            Ordering::Greater => to = begins,
        }
    }
    false
}

/// How many parts at the end of a name belong to nobody who has a site. The longest rule counts, `*` is any part, and `!`
/// takes one out of that. What the list does not know ends with its last part.
fn ending(parts: &[&str]) -> usize {
    let found = (1..=parts.len()).rev().find_map(|many| {
        let of = |many: usize| parts[parts.len() - many..].join(".");
        let whole = of(many);
        let any = || many > 1 && has(&format!("*.{}", of(many - 1)));
        if has(&format!("!{whole}")) { Some(many - 1) } else { (has(&whole) || any()).then_some(many) }
    });
    found.unwrap_or(1)
}

/// Whether names of the web end so: `com`, and not the `js` of `next.js`. Some ends are kept free for a house and for
/// trying things out.
pub fn is_top(end: &str) -> bool {
    let end = end.to_lowercase();
    ["example", "internal", "invalid", "local", "localhost", "test"].contains(&&*end) || !end.contains('.') && has(&end)
}

/// Where a page is, for a yes that is good for there and nowhere else: its site, or the very file or paper.
pub fn place_of(address: &str) -> String {
    let whole = || address.split('#').next().unwrap_or_default().to_owned();
    site_of(address).or_else(|| file_path(address)).unwrap_or_else(whole)
}

/// On this computer or in its own network. What cannot be read counts as there.
pub fn is_near(address: &str) -> bool {
    let Some((scheme, rest)) = address.split_once("://") else { return false };
    if !scheme.to_ascii_lowercase().starts_with("http") {
        return false;
    }
    let host = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default().rsplit('@').next().unwrap_or_default();
    let host = match host.strip_prefix('[') {
        Some(six) => six.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => near_ip(ip),
        Ok(IpAddr::V6(ip)) => {
            ip.to_ipv4().is_some_and(near_ip)
                || ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
        }
        Err(_) => {
            let last = host.rsplit('.').next().unwrap_or_default();
            // A number that is written in another way is an address too.
            !host.contains('.')
                || last.starts_with(|it: char| it.is_ascii_digit())
                || ["local", "localhost", "internal", "lan", "home", "arpa"].contains(&last)
        }
    }
}

fn near_ip(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private() || ip.is_loopback() || ip.is_link_local() || a == 0 || a >= 224 || a == 100 && b & 0xc0 == 64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_what_one_owner_has() {
        for (address, site) in [
            ("https://www.example.com/feed?a", "example.com"),
            ("https://mail.example.co.uk", "example.co.uk"),
            ("https://ada.github.io/x", "ada.github.io"),
            ("http://localhost:3000/", "localhost:3000"),
            ("http://127.0.0.1:80/", "127.0.0.1:80"),
            ("https://me:secret@Example.com/", "example.com"),
            ("https://example.com.evil.test/", "evil.test"),
            ("blob:https://www.example.com/0b1c", "example.com"),
        ] {
            assert_eq!(site_of(address).as_deref(), Some(site), "{address}");
        }
        for none in
            ["about:blank", "blob:null/0b1c", "data:text/html,https://example.com/", "file:///c:/x", "https://", ""]
        {
            assert_eq!(site_of(none), None, "{none}");
        }
    }

    #[test]
    fn a_sentence_names_the_sites_that_stand_in_it() {
        for (words, sites) in [
            ("Every day at 8: look at shop.example.com and mail.google.com.", &["example.com", "google.com"][..]),
            ("Read https://news.example.org/a?b=c, then (example.net/x)!", &["example.org", "example.net"]),
            ("On LinkedIn.com: how many?", &["linkedin.com"]),
            ("Write to ada@example.com what is in notes.md and a.b", &[]),
            ("At 8.30 or 10.15, 3 letters. Then rest.", &[]),
        ] {
            assert_eq!(sites_in(words), sites, "{words}");
        }
    }

    /// Whoever rents a name below such an end is nobody to the one beside them.
    #[test]
    fn a_site_of_mine_is_not_that_of_a_stranger_at_the_same_host() {
        for host in
            ["onrender.com", "fly.dev", "myshopify.com", "blogspot.com", "firebaseapp.com", "github.io", "co.uk"]
        {
            assert_eq!(site_of(&format!("https://www.mine.{host}/a")), Some(format!("mine.{host}")));
            assert_eq!(site_of(&format!("https://{host}/")).as_deref(), Some(host), "the host itself");
        }
        for (address, site) in [
            // `*.ck` with `!www.ck`, and an end that no list has.
            ("https://a.shop.co.ck/", "shop.co.ck"),
            ("https://a.www.ck/", "www.ck"),
            ("https://a.b.nowhere/", "b.nowhere"),
            ("https://mail.example.com./", "example.com"),
            ("https://a.xn--55qx5d.cn/", "a.xn--55qx5d.cn"),
        ] {
            assert_eq!(site_of(address).as_deref(), Some(site), "{address}");
        }
    }

    #[test]
    fn the_list_is_sorted_and_whole() {
        let (head, all) = SUFFIXES.split_once("\n\n").unwrap();
        assert!(head.starts_with("// The public suffix list of 20") && head.contains("Mozilla Public License"));
        let lines: Vec<_> = all.lines().collect();
        assert!(lines.len() > 9_000 && lines.is_sorted_by(|a, b| a.as_bytes() < b.as_bytes()));
        assert!(lines.iter().all(|it| has(it)) && !has("") && !has("zzzz"));
    }

    #[test]
    fn an_end_is_one_of_the_web_or_it_is_none() {
        for end in ["com", "COM", "dev", "de", "рф", "xn--p1ai", "local"] {
            assert!(is_top(end), "{end}");
        }
        for end in ["js", "txt", "co.uk", "", "*", "!www", "//"] {
            assert!(!is_top(end), "{end}");
        }
    }

    #[test]
    fn a_place_is_a_whole_site_and_only_one_file() {
        let same = |one, other| place_of(one) == place_of(other);
        assert!(same("https://news.example/a", "https://www.news.example/b?c#d"));
        assert!(!same("https://news.example/", "https://bank.example/"));
        assert!(same("file:///shop/a%20b.html#top", "file:///shop/a b.html"));
        assert!(!same("file:///shop/a.html", "file:///shop/b.html"));
        assert!(!same("about:blank", "data:text/html,x"));
    }
}
