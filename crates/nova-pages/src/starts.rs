//! A site wants to start another program of this computer.

/// What a page would start, and waits for nobody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    /// `https://example.com`, and empty for a page that is no site's.
    pub origin: String,
    pub address: String,
    /// As the system names it. None: nothing here opens such an address.
    pub program: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// A letter or a call that one still has to send.
    AtOnce,
    Asks,
    /// These reach for files and other computers, or for what the system does without a word.
    Never,
}

pub fn scheme(address: &str) -> String {
    address.split_once(':').map_or("", |it| it.0).to_ascii_lowercase()
}

pub fn how(address: &str) -> How {
    match &*scheme(address) {
        "mailto" | "tel" => How::AtOnce,
        "" | "smb" | "cifs" | "afp" | "nfs" | "ftp" | "file" | "javascript" | "vbscript" | "shell" | "search-ms"
        | "ms-msdt" => How::Never,
        _ => How::Asks,
    }
}

/// Nothing in it can end the word that a program gets it as.
#[cfg(any(windows, test))]
pub fn one_word(address: &str) -> String {
    let plain = |c: char| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '`' | '|' | '^');
    let mut word = String::new();
    for c in address.chars() {
        if plain(c) {
            word.push(c);
        } else {
            c.encode_utf8(&mut [0; 4]).bytes().for_each(|byte| word += &format!("%{byte:02X}"));
        }
    }
    word
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_goes_at_once_a_program_is_asked_about_and_other_computers_are_never_reached() {
        for (address, is) in [
            ("mailto:ada@example.org", How::AtOnce),
            ("TEL:+15550100", How::AtOnce),
            ("zoommtg://example.com/join?x=1", How::Asks),
            ("vscode:file/x", How::Asks),
            ("smb://files.example/all", How::Never),
            ("SMB://files.example/all", How::Never),
            ("afp://files.example", How::Never),
            ("nfs://files.example", How::Never),
            ("ftp://files.example", How::Never),
            ("file:///etc/hosts", How::Never),
            ("javascript:alert(1)", How::Never),
            ("no address", How::Never),
        ] {
            assert_eq!(how(address), is, "{address}");
        }
    }

    /// Whoever adds a second way out has to ask the person there too.
    #[test]
    fn there_is_one_way_out_to_another_program_on_each_system() {
        let mut all = vec![];
        let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(folder) = folders.pop() {
            for at in std::fs::read_dir(folder).expect("the source").flatten().map(|it| it.path()) {
                if at.is_dir() {
                    folders.push(at);
                } else if at.extension().is_some_and(|it| it == "rs") && !at.ends_with("starts.rs") {
                    let words = std::fs::read_to_string(&at).expect("a file");
                    let ways = ["openURL", "ShellExecute"];
                    let calls = |line: &&str| !line.starts_with("use ") && ways.iter().any(|way| line.contains(way));
                    let place = at.components().rev().nth(1).map(|it| it.as_os_str().to_owned());
                    all.extend(words.lines().filter(calls).map(|line| (place.clone(), line.trim().to_owned())));
                }
            }
        }
        all.sort();
        let places: Vec<_> =
            all.iter().map(|it| it.0.as_deref().and_then(|it| it.to_str()).unwrap_or_default()).collect();
        assert_eq!(places, ["mac", "win"], "{all:#?}");
    }

    #[test]
    fn an_address_stays_one_word_for_the_program_that_gets_it() {
        assert_eq!(one_word("zoommtg:join\" --run \"x"), "zoommtg:join%22%20--run%20%22x");
        assert_eq!(one_word("slack://a?b=%20c&d=\u{e4}"), "slack://a?b=%20c&d=%C3%A4");
    }
}
