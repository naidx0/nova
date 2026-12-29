//! Which icon of a page, and from where.

use std::net::{IpAddr, Ipv4Addr};

/// The script that says where they are, for icons of so many dots.
pub fn wanted(side: u32) -> String {
    format!("{}({side})", include_str!("icons.js").trim_end())
}

/// A page from outside names no address in the network of this computer.
pub fn may(page: &str, icon: &str) -> bool {
    icon.get(..5).is_some_and(|it| it.eq_ignore_ascii_case("data:")) || near(page) || !near(icon)
}

/// On this computer or in its own network. What cannot be read counts as there.
fn near(address: &str) -> bool {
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
    fn a_page_from_outside_gets_no_icon_from_the_network_here() {
        let (out, own) = ("https://shop.example/a", "http://127.0.0.1:3000/");
        for it in [
            "http://127.0.0.1:631/i.png",
            "http://localhost/i.png",
            "http://192.168.1.1/i.png",
            "https://10.0.0.7:8443/i.png",
            "http://172.20.3.4/",
            "http://169.254.169.254/latest",
            "http://100.100.4.5/i.png",
            "http://0.0.0.0/i.png",
            "http://2130706433/i.png",
            "http://0x7f.1/i.png",
            "http://[::1]:80/i.png",
            "http://[fd00::1]/i.png",
            "http://[fe80::1]/i.png",
            "http://[::ffff:192.168.0.1]/i.png",
            "http://router/i.png",
            "http://printer.local./i.png",
            "HTTP://who:word@NAS.local/i.png",
            "http://shop.example@127.0.0.1/i.png",
        ] {
            assert!(!may(out, it), "{it}");
            assert!(!may("data:text/html,x", it), "{it}");
            assert!(may(own, it), "{it}");
        }
        for it in [
            "https://cdn.example/i.png",
            "https://8.8.8.8/i.png",
            "https://[2606:4700::1]/i.png",
            "data:image/png;base64,AA",
        ] {
            assert!(may(out, it) && may(own, it), "{it}");
        }
    }
}
