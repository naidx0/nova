use once_cell::sync::OnceCell;
use parking_lot::RwLock;
use serde::de::{Deserialize, Deserializer};
use serde::ser::{Serialize, Serializer};
use std::error::Error;
use std::ops::Deref;
use std::sync::atomic::{AtomicU32, Ordering};

/// An abstraction for regex patterns.
///
/// * Allows swapping out the regex implementation because it's only in this module.
/// * Makes regexes serializable and deserializable using just the pattern string.
/// * Lazily compiles regexes on first use to improve initialization time.
#[derive(Debug)]
pub struct Regex {
    regex_str: String,
    regex: OnceCell<Box<Compiled>>,
}

/// Nova: what a pattern was compiled to. Its classes of letters and digits know every alphabet, and the tables for that are
/// most of its weight: 8 MB in the grammar of TypeScript. In a line without any letter beyond ASCII it finds the same with
/// classes that know only that, so nearly all lines need nothing else.
#[derive(Debug)]
struct Compiled {
    light: RwLock<Option<regex_impl::Regex>>,
    heavy: RwLock<Option<regex_impl::Regex>>,
    /// It asks for all that can be printed, and there is more of that than letters.
    any: bool,
    /// In this round somebody searched with it last.
    used: AtomicU32,
}

/// Nova: a line, and what stands in it beyond ASCII. Hundreds of patterns search in each, and it is looked through once.
#[derive(Clone, Copy)]
pub(crate) struct Line<'a> {
    text: &'a str,
    has: Has,
}

#[derive(Clone, Copy, PartialEq)]
enum Has {
    Nothing,
    /// No letters, accents, digits or blanks: dashes, arrows, quotation marks, lines, most emoji.
    Signs,
    Letters,
}

impl<'a> Line<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        let sign = |c| {
            matches!(c, '\0'..='\x7f' | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{203e}' | '\u{2190}'..='\u{23ff}'
                | '\u{2500}'..='\u{2775}' | '\u{2794}'..='\u{2bff}' | '\u{1f300}'..='\u{1faff}')
        };
        let has = if text.is_ascii() {
            Has::Nothing
        } else if text.chars().all(sign) {
            Has::Signs
        } else {
            Has::Letters
        };
        Self { text, has }
    }
}

impl Deref for Line<'_> {
    type Target = str;

    fn deref(&self) -> &str {
        self.text
    }
}

/// Nova: counts how often `rests` was asked.
pub(crate) static ROUND: AtomicU32 = AtomicU32::new(0);

/// Nova: the same pattern with classes that know only ASCII.
fn light(pattern: &str) -> String {
    const CLASSES: [(&str, &str); 5] =
        [("{L}", "{Alpha}"), ("{N}", "{Digit}"), ("{Ll}", "{Lower}"), ("{Lu}", "{Upper}"), ("{Nd}", "{Digit}")];
    let (mut all, mut rest) = (String::from("(?P)"), pattern);
    while let Some(at) = rest.find('\\') {
        let (before, escaped) = rest.split_at(at);
        all.push_str(before);
        let class = escaped.strip_prefix(r"\p").and_then(|it| {
            CLASSES.iter().find_map(|(from, to)| Some((to, it.strip_prefix(from)?)))
        });
        rest = if let Some((to, after)) = class {
            all.push_str(r"\p");
            all.push_str(to);
            after
        } else {
            let end = 1 + escaped[1..].chars().next().map_or(0, char::len_utf8);
            all.push_str(&escaped[..end]);
            &escaped[end..]
        };
    }
    all + rest
}

/// A region contains text positions for capture groups in a match result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Region {
    region: regex_impl::Region,
}

impl Regex {
    /// Create a new regex from the pattern string.
    ///
    /// Note that the regex compilation happens on first use, which is why this method does not
    /// return a result.
    pub fn new(regex_str: String) -> Self {
        Self {
            regex_str,
            regex: OnceCell::new(),
        }
    }

    /// Check whether the pattern compiles as a valid regex or not.
    pub fn try_compile(regex_str: &str) -> Option<Box<dyn Error + Send + Sync + 'static>> {
        regex_impl::Regex::new(regex_str).err()
    }

    /// Return the regex pattern.
    pub fn regex_str(&self) -> &str {
        &self.regex_str
    }

    /// Check if the regex matches the given text. A compilation error is a non-match.
    pub fn is_match(&self, text: &str) -> bool {
        self.compiled(Line::new(text), |regex| regex.is_match(text)).is_ok_and(|it| it)
    }

    /// Search for the pattern in the given text, treating compilation errors as non-matches.
    /// See [`Self::try_search`] to distinguish an error from a non-match.
    pub fn search(
        &self,
        text: &str,
        begin: usize,
        end: usize,
        region: Option<&mut Region>,
    ) -> bool {
        self.try_search(text, begin, end, region).unwrap_or(false)
    }

    /// Search for the pattern in the given text from begin/end positions.
    ///
    /// If a region is passed, it is used for storing match group positions. The argument allows
    /// the [`Region`] to be reused between searches, which makes a significant performance
    /// difference.
    ///
    /// Returns an error if the pattern cannot be compiled on first use.
    pub fn try_search(
        &self,
        text: &str,
        begin: usize,
        end: usize,
        region: Option<&mut Region>,
    ) -> Result<bool, Box<dyn Error + Send + Sync + 'static>> {
        self.search_in(Line::new(text), begin, end, region)
    }

    /// Nova: the same for who searches in one line with many.
    pub(crate) fn search_in(
        &self,
        line: Line<'_>,
        begin: usize,
        end: usize,
        region: Option<&mut Region>,
    ) -> Result<bool, Box<dyn Error + Send + Sync + 'static>> {
        self.compiled(line, |regex| {
            regex.search(&line, begin, end, region.map(|r| &mut r.region))
        })
    }

    /// Nova: with what the pattern is compiled to for such a line.
    fn compiled<T>(
        &self,
        line: Line<'_>,
        does: impl FnOnce(&regex_impl::Regex) -> T,
    ) -> Result<T, Box<dyn Error + Send + Sync + 'static>> {
        let it = self.regex.get_or_init(|| {
            let says = self.regex_str.to_ascii_lowercase();
            let any = ["print", "graph", "punct"].iter().any(|it| says.contains(it));
            Box::new(Compiled { light: RwLock::new(None), heavy: RwLock::new(None), any, used: AtomicU32::new(0) })
        });
        it.used.store(ROUND.load(Ordering::Relaxed), Ordering::Relaxed);
        // The other library has no such classes.
        let is_light = cfg!(feature = "regex-onig")
            && match line.has {
                Has::Nothing => true,
                Has::Signs => !it.any,
                Has::Letters => false,
            };
        let place = if is_light { &it.light } else { &it.heavy };
        if let Some(regex) = &*place.read() {
            return Ok(does(regex));
        }
        let mut place = place.write();
        // stencil patch: cache successful compilations, not transient failures such as ONIGERR_MEMORY.
        let regex = match place.take() {
            Some(regex) => regex,
            None if is_light => regex_impl::Regex::new(&light(&self.regex_str))?,
            None => regex_impl::Regex::new(&self.regex_str)?,
        };
        Ok(does(place.insert(regex)))
    }

    /// Nova: lets go of what it was compiled to when nobody has searched with it in this round.
    pub(crate) fn rests(&self, round: u32) {
        if let Some(it) = self.regex.get().filter(|it| it.used.load(Ordering::Relaxed) != round) {
            *it.light.write() = None;
            *it.heavy.write() = None;
        }
    }
}

impl Clone for Regex {
    fn clone(&self) -> Self {
        Regex {
            regex_str: self.regex_str.clone(),
            regex: OnceCell::new(),
        }
    }
}

impl PartialEq for Regex {
    fn eq(&self, other: &Regex) -> bool {
        self.regex_str == other.regex_str
    }
}

impl Eq for Regex {}

impl Serialize for Regex {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.regex_str)
    }
}

impl<'de> Deserialize<'de> for Regex {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let regex_str = String::deserialize(deserializer)?;
        Ok(Regex::new(regex_str))
    }
}

impl Region {
    pub fn new() -> Self {
        Self {
            region: regex_impl::new_region(),
        }
    }

    /// Get the start/end positions of the capture group with given index.
    ///
    /// If there is no match for that group or the index does not correspond to a group, `None` is
    /// returned. The index 0 returns the whole match.
    pub fn pos(&self, index: usize) -> Option<(usize, usize)> {
        self.region.pos(index)
    }
}

impl Default for Region {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "regex-onig")]
mod regex_impl {
    pub use onig::Region;
    use onig::{MatchParam, RegexOptions, SearchOptions, Syntax};
    use std::error::Error;

    #[derive(Debug)]
    pub struct Regex {
        regex: onig::Regex,
    }

    pub fn new_region() -> Region {
        Region::with_capacity(8)
    }

    impl Regex {
        pub fn new(regex_str: &str) -> Result<Regex, Box<dyn Error + Send + Sync + 'static>> {
            let result = onig::Regex::with_options(
                regex_str,
                RegexOptions::REGEX_OPTION_CAPTURE_GROUP,
                Syntax::default(),
            );
            match result {
                Ok(regex) => Ok(Regex { regex }),
                Err(error) => Err(Box::new(error)),
            }
        }

        pub fn is_match(&self, text: &str) -> bool {
            self.regex
                .match_with_options(text, 0, SearchOptions::SEARCH_OPTION_NONE, None)
                .is_some()
        }

        pub fn search(
            &self,
            text: &str,
            begin: usize,
            end: usize,
            region: Option<&mut Region>,
        ) -> bool {
            let matched = self.regex.search_with_param(
                text,
                begin,
                end,
                SearchOptions::SEARCH_OPTION_NONE,
                region,
                MatchParam::default(),
            );

            // If there's an error during search, treat it as non-matching.
            // For example, in case of catastrophic backtracking, onig should
            // fail with a "retry-limit-in-match over" error eventually.
            matches!(matched, Ok(Some(_)))
        }
    }
}

// If both regex-fancy and regex-onig are requested, this condition makes regex-onig win.
#[cfg(all(feature = "regex-fancy", not(feature = "regex-onig")))]
mod regex_impl {
    use std::error::Error;

    #[derive(Debug)]
    pub struct Regex {
        regex: fancy_regex::Regex,
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct Region {
        positions: Vec<Option<(usize, usize)>>,
    }

    pub fn new_region() -> Region {
        Region {
            positions: Vec::with_capacity(8),
        }
    }

    impl Regex {
        pub fn new(regex_str: &str) -> Result<Regex, Box<dyn Error + Send + Sync + 'static>> {
            let result = fancy_regex::RegexBuilder::new(regex_str)
                .oniguruma_mode(true)
                .build();
            match result {
                Ok(regex) => Ok(Regex { regex }),
                Err(error) => Err(Box::new(error)),
            }
        }

        pub fn is_match(&self, text: &str) -> bool {
            // Errors are treated as non-matches
            self.regex.is_match(text).unwrap_or(false)
        }

        pub fn search(
            &self,
            text: &str,
            begin: usize,
            end: usize,
            region: Option<&mut Region>,
        ) -> bool {
            // If there's an error during search, treat it as non-matching.
            // For example, in case of catastrophic backtracking, fancy-regex should
            // fail with an error eventually.
            if let Ok(Some(captures)) = self.regex.captures_from_pos(&text[..end], begin) {
                if let Some(region) = region {
                    region.init_from_captures(&captures);
                }
                true
            } else {
                false
            }
        }
    }

    impl Region {
        fn init_from_captures(&mut self, captures: &fancy_regex::Captures) {
            self.positions.clear();
            for i in 0..captures.len() {
                let pos = captures.get(i).map(|m| (m.start(), m.end()));
                self.positions.push(pos);
            }
        }

        pub fn pos(&self, i: usize) -> Option<(usize, usize)> {
            if i < self.positions.len() {
                self.positions[i]
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_compiled_regex() {
        let regex = Regex::new(String::from(r"\w+"));

        assert!(regex.regex.get().is_none());
        assert!(regex.is_match("test"));
        assert!(regex.regex.get().is_some());
    }

    #[test]
    fn serde_as_string() {
        let pattern: Regex = serde_json::from_str("\"just a string\"").unwrap();
        assert_eq!(pattern.regex_str(), "just a string");
        let back_to_str = serde_json::to_string(&pattern).unwrap();
        assert_eq!(back_to_str, "\"just a string\"");
    }
}
