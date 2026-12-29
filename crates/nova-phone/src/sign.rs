//! The desk currently receives a computer name and battery flag, no hardware kind.
//! Match words so that "Administration" does not turn into a Mini.
pub fn device(name: &str, laptop: bool) -> &'static str {
    let mut mac = false;
    for word in name.split(|c: char| !c.is_alphabetic()).filter(|s| !s.is_empty()) {
        let is = |model: &str| word.eq_ignore_ascii_case(model);
        if is("MacBook") || is("MacBookPro") || is("MacBookAir") {
            return "macbook";
        }
        if is("iMac") || is("iMacPro") {
            return "imac";
        }
        if is("Studio") || is("MacStudio") {
            return "studio";
        }
        if is("Mini") || is("MacMini") {
            return "mini";
        }
        if is("MacPro") || mac && is("Pro") {
            return "tower";
        }
        if is("Server") {
            return "server";
        }
        mac = is("Mac");
    }
    if laptop { "macbook" } else { "desktop" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_before_battery() {
        for (name, sign) in [
            ("MacBook Pro", "macbook"),
            ("office-iMac", "imac"),
            ("Studio", "studio"),
            ("MAC MINI", "mini"),
            ("Mac-Pro", "tower"),
            ("build server", "server"),
        ] {
            for laptop in [false, true] {
                assert_eq!(device(name, laptop), sign, "{name}");
            }
        }
        assert_eq!(device("Workshop", true), "macbook");
        assert_eq!(device("Administration", false), "desktop");
    }
}
