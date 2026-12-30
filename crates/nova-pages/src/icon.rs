//! Which icon of a page, and from where.

use nova_model::site::is_near as near;

/// The script that says where they are, for icons of so many dots.
pub fn wanted(side: u32) -> String {
    format!("{}({side})", include_str!("icons.js").trim_end())
}

/// A page from outside names no address in the network of this computer.
pub fn may(page: &str, icon: &str) -> bool {
    icon.get(..5).is_some_and(|it| it.eq_ignore_ascii_case("data:")) || near(page) || !near(icon)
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
