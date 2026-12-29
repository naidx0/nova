//! With what the web is searched, wherever words are looked for.

use crate::{Desk, Show, words};
use nova_model::files;

/// The ways Nova knows, by their names. `%s` is where the words go. The first is the one as long as nobody chose.
pub const WAYS: [(&str, &str); 7] = [
    ("Google", "https://www.google.com/search?q=%s"),
    ("DuckDuckGo", "https://duckduckgo.com/?q=%s"),
    ("Bing", "https://www.bing.com/search?q=%s"),
    ("Brave", "https://search.brave.com/search?q=%s"),
    ("Kagi", "https://kagi.com/search?q=%s"),
    ("Ecosia", "https://www.ecosia.org/search?q=%s"),
    ("Startpage", "https://www.startpage.com/sp/search?query=%s"),
];

impl Desk {
    /// The name and the address of the way that is chosen. One of the person's own has the name of its site.
    pub fn searches(&self) -> (String, &str) {
        let way = self.taste.search.as_deref().unwrap_or(WAYS[0].1);
        let known = WAYS.iter().find(|it| it.1 == way).map(|it| it.0.to_owned());
        (known.or_else(|| Some(words::address(way.split("%s").next()?)?.1)).unwrap_or_default(), way)
    }

    /// False: this is no address, or has no `%s` behind the name of its site.
    pub fn search_with(&mut self, way: &str) -> bool {
        let Some((before, after)) = way.trim().split_once("%s") else { return false };
        let Some((before, _)) = words::address(before).filter(|(url, _)| url.starts_with("http")) else { return false };
        self.taste.search = Some(format!("{before}%s{after}"));
        self.stale = true;
        self.show(Show::Control);
        true
    }

    /// The page that finds these words, and its name. None for a file.
    pub fn search(&self, text: &str) -> Option<(String, String)> {
        let text = Some(text.trim()).filter(|it| !files::means_file(it))?;
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.~".contains(&b);
        let words: String =
            text.bytes().map(|b| if plain(b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
        let name = text.lines().next().filter(|it| !it.is_empty())?;
        Some((self.searches().1.replace("%s", &words), name.into()))
    }

    /// Whether this address says what somebody looked for: that is nobody's business and no place to come back to.
    pub fn looked_for(&self, address: &str) -> bool {
        let site = |it: &str| words::address(it).map(|(_, name)| name);
        WAYS.iter()
            .map(|it| it.1)
            .chain([self.searches().1])
            .filter_map(|way| way.split("%s").next())
            .any(|way| address.starts_with(way) || address.contains('?') && site(address) == site(way))
    }
}
