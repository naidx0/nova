//! Offer names from other apps. The caller supplies the home. No command, address or sign-in comes with a name.

use serde::de::{DeserializeSeed, Deserializer, Error, IgnoredAny, MapAccess, Visitor};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs::{Metadata, OpenOptions};
use std::io::{self, Read};
use std::path::Path;
use zeroize::Zeroizing;

const MAX_BYTES: u64 = 256 * 1024;
const MAX_NAMES: usize = 512;
const CHUNK: usize = 4096;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ServerName {
    pub name: String,
    pub source: &'static str,
}

#[derive(Clone, Copy)]
enum Format {
    Mcp,
    Code,
    WithServerUrl,
}

const CODE: &str = if cfg!(windows) {
    "AppData/Roaming/Code/User/mcp.json"
} else if cfg!(target_os = "macos") {
    "Library/Application Support/Code/User/mcp.json"
} else {
    ".config/Code/User/mcp.json"
};
const DEVIN: &str =
    if cfg!(windows) { "AppData/Roaming/devin/mcp_config.json" } else { ".config/devin/mcp_config.json" };

// Only dedicated, user-level MCP files. In particular, no general settings, plugin directories or project files.
const APPS: &[(&str, &str, Format)] = &[
    ("Cursor", ".cursor/mcp.json", Format::Mcp),
    ("VS Code", CODE, Format::Code),
    ("GitHub Copilot", ".copilot/mcp-config.json", Format::Mcp),
    ("Kiro", ".kiro/settings/mcp.json", Format::Mcp),
    ("Cline", ".cline/data/settings/cline_mcp_settings.json", Format::Mcp),
    ("Antigravity", ".gemini/config/mcp_config.json", Format::WithServerUrl),
    ("Windsurf", ".codeium/windsurf/mcp_config.json", Format::WithServerUrl),
    ("Devin", DEVIN, Format::WithServerUrl),
];

/// A suggestion for display only. For the same name in two apps, the first app above wins.
pub(crate) fn discover(home: &Path) -> Vec<ServerName> {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Some(Component::Prefix(drive)) = home.components().next() else { return Vec::new() };
        if !matches!(drive.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
            return Vec::new();
        }
    }
    if !home.is_absolute() || !plain(home).is_some_and(|it| it.is_dir()) {
        return Vec::new();
    }
    let Ok(home) = nova_model::files::real(home) else { return Vec::new() };
    let mut all = BTreeMap::new();
    for &(source, path, format) in APPS {
        let Some(names) = read(&home, path, format) else { continue };
        for (name, has_transport) in names {
            if has_transport {
                all.entry(name.to_ascii_lowercase()).or_insert(ServerName { name, source });
            }
        }
    }
    all.into_values().collect()
}

fn plain(path: &Path) -> Option<Metadata> {
    let info = path.symlink_metadata().ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return None;
        }
    }
    (!info.is_symlink()).then_some(info)
}

fn read(home: &Path, relative: &str, format: Format) -> Option<BTreeMap<String, bool>> {
    let relative = Path::new(relative);
    let mut path = home.to_owned();
    for part in relative.parent()? {
        path.push(part);
        if !plain(&path)?.is_dir() {
            return None;
        }
    }
    path.push(relative.file_name()?);
    let mut open = OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        open.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).share_mode(FILE_SHARE_READ.0);
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK);
    }
    let before = plain(&path).filter(|m| m.is_file() && m.len() <= MAX_BYTES)?;
    let file = open.open(&path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.len() != before.len() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if info.nlink() != 1 || info.dev() != before.dev() || info.ino() != before.ino() {
            return None;
        }
    }
    #[cfg(windows)]
    if !same_file(&file, &path) {
        return None;
    }

    let mut input = file.take(info.len() + 1);
    let prefix = Cell::new(Prefix::Off);
    let stream = Stream {
        code: matches!(format, Format::Code),
        syntax: Syntax::default(),
        input: &mut input,
        prefix: &prefix,
        bytes: Zeroizing::new([0; CHUNK + 3]),
        ready: 0..0,
    };
    let mut json = serde_json::Deserializer::from_reader(stream);
    let mut names = BTreeMap::new();
    Fields { at: At::Root, format, prefix: &prefix, names: &mut names }.deserialize(&mut json).ok()?;
    json.end().ok()?;
    drop(json);
    (input.limit() == 1).then_some(names)
}

#[cfg(windows)]
fn same_file(file: &std::fs::File, path: &Path) -> bool {
    use nova_model::files::bare;
    use std::ffi::OsString;
    use std::os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::AsRawHandle,
    };
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle, GetFinalPathNameByHandleW,
    };
    let handle = HANDLE(file.as_raw_handle());
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The handle always includes the four characters of the extended drive prefix and a terminator.
    let mut name = vec![0; path.as_os_str().encode_wide().count() + 5];
    // SAFETY: the file and both output buffers stay alive through the calls.
    unsafe {
        if GetFileInformationByHandle(handle, &mut info).is_err()
            || info.nNumberOfLinks != 1
            || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        {
            return false;
        }
        let n = GetFinalPathNameByHandleW(handle, &mut name, Default::default()) as usize;
        if n == 0 || n >= name.len() {
            return false;
        }
        let actual = OsString::from_wide(&name[..n]);
        bare(Path::new(&actual)).as_os_str().eq_ignore_ascii_case(bare(path).as_os_str())
    }
}

fn safe(name: &str) -> bool {
    if !(1..=64).contains(&name.len())
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || !name.bytes().any(|b| b.is_ascii_alphabetic())
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return false;
    }
    // A pasted credential can itself look like an identifier.
    let low = Zeroizing::new(name.to_ascii_lowercase());
    const STARTS: &str =
        "sk- sk_ pk_ rk_ whsec_ ghp_ gho_ ghs_ ghu_ ghr_ pat_ glpat- xox xapp- akia asia aiza eyj hf_ npm_";
    let mut words = std::iter::once(0).chain(low.match_indices(['-', '_']).map(|(i, _)| i + 1));
    !words.any(|i| STARTS.split(' ').any(|start| low[i..].starts_with(start)))
        && !low.split(['-', '_']).any(|part| {
            part.len() >= 24
                || matches!(part, "password" | "secret" | "token" | "bearer" | "key" | "apikey" | "authorization")
        })
        && name.bytes().filter(u8::is_ascii_digit).count() < 8
}

#[derive(Clone, Copy)]
enum At {
    Root,
    Servers,
    Server,
}

struct Fields<'a> {
    at: At,
    format: Format,
    prefix: &'a Cell<Prefix>,
    // Remember even an incomplete declaration so a duplicate cannot hide it.
    names: &'a mut BTreeMap<String, bool>,
}

impl<'de> DeserializeSeed<'de> for Fields<'_> {
    type Value = bool;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<bool, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Fields<'_> {
    type Value = bool;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an MCP configuration object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<bool, A::Error> {
        let table = if matches!(self.format, Format::Code) { "servers" } else { "mcpServers" };
        let mut seen = false;
        while let Some(key) = map.next_key::<String>()? {
            let key = Zeroizing::new(key);
            match self.at {
                At::Root if *key == table => {
                    if seen {
                        return Err(A::Error::custom("duplicate server table"));
                    }
                    seen = true;
                    map.next_value_seed(Fields { at: At::Servers, names: self.names, ..self })?;
                }
                At::Servers if safe(&key) => {
                    let valid = map.next_value_seed(Fields { at: At::Server, names: self.names, ..self })?;
                    if self.names.len() >= MAX_NAMES || self.names.insert(key.to_string(), valid).is_some() {
                        return Err(A::Error::custom("too many or duplicate servers"));
                    }
                }
                At::Server if matches!(key.as_str(), "command" | "url" | "serverUrl") => {
                    if seen || (*key == "serverUrl" && !matches!(self.format, Format::WithServerUrl)) {
                        return Err(A::Error::custom("ambiguous or unsupported transport"));
                    }
                    self.prefix.set(Prefix::Start);
                    map.next_value::<IgnoredAny>()?;
                    if !matches!(self.prefix.get(), Prefix::Text) {
                        return Err(A::Error::custom("invalid transport"));
                    }
                    seen = true;
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(seen)
    }
}

// Only check that a transport is a nonempty string. IgnoredAny skips its contents without decoding them.
#[derive(Clone, Copy)]
enum Prefix {
    Off,
    Start,
    Quote,
    Text,
}

struct Stream<'a> {
    input: &'a mut dyn Read,
    prefix: &'a Cell<Prefix>,
    bytes: Zeroizing<[u8; CHUNK + 3]>,
    ready: std::ops::Range<usize>,
    code: bool,
    syntax: Syntax,
}

// VS Code permits comments and a final comma. Keep only punctuation state, even for a long ignored field.
#[derive(Default)]
struct Syntax {
    quoted: bool,
    escaped: bool,
    can_end: bool,
    comma: bool,
    pending: Option<u8>,
}

impl Stream<'_> {
    fn byte(&mut self) -> io::Result<Option<u8>> {
        if self.ready.is_empty() {
            let mut n = self.input.read(&mut self.bytes[..CHUNK])?;
            if n == 0 {
                return Ok(None);
            }
            // Even ignored strings must be UTF-8. Finish a character split across two reads.
            if let Err(err) = std::str::from_utf8(&self.bytes[..n]) {
                if err.error_len().is_some() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let at = err.valid_up_to();
                let end = at + self.bytes[at].leading_ones() as usize;
                self.input.read_exact(&mut self.bytes[n..end])?;
                std::str::from_utf8(&self.bytes[at..end]).map_err(|_| io::ErrorKind::InvalidData)?;
                n = end;
            }
            self.ready = 0..n;
        }
        let b = std::mem::take(&mut self.bytes[self.ready.start]);
        self.ready.start += 1;
        Ok(Some(b))
    }

    fn comment(&mut self) -> io::Result<()> {
        match self.byte()? {
            Some(b'/') => {
                while !matches!(self.byte()?, None | Some(b'\n' | b'\r')) {}
                Ok(())
            }
            Some(b'*') => {
                let mut star = false;
                while let Some(b) = self.byte()? {
                    if star && b == b'/' {
                        return Ok(());
                    }
                    star = b == b'*';
                }
                Err(io::ErrorKind::InvalidData.into())
            }
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    fn jsonc(&mut self) -> io::Result<Option<u8>> {
        if let Some(b) = self.syntax.pending.take() {
            return Ok(Some(b));
        }
        while let Some(b) = self.byte()? {
            let state = &mut self.syntax;
            if state.quoted {
                if !std::mem::take(&mut state.escaped) {
                    state.escaped = b == b'\\';
                    state.quoted = b != b'"';
                }
            } else if b == b'/' {
                self.comment()?;
                // A comment between two pieces of a number cannot join them.
                return Ok(Some(b' '));
            } else if !matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                if b == b',' && state.can_end {
                    state.comma = true;
                    state.can_end = false;
                    continue;
                }
                state.quoted = b == b'"';
                state.can_end = !matches!(b, b'[' | b'{' | b':' | b',');
                if std::mem::take(&mut state.comma) && !matches!(b, b'}' | b']') {
                    state.pending = Some(b);
                    return Ok(Some(b','));
                }
            }
            return Ok(Some(b));
        }
        Ok(std::mem::take(&mut self.syntax.comma).then_some(b','))
    }
}

impl Read for Stream<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let Some(b) = (if self.code { self.jsonc()? } else { self.byte()? }) else { return Ok(0) };
        match (self.prefix.get(), b) {
            (Prefix::Start, b':' | b' ' | b'\n' | b'\r' | b'\t') => {}
            (Prefix::Start, b'"') => self.prefix.set(Prefix::Quote),
            (Prefix::Quote, b'"') | (Prefix::Start, _) => self.prefix.set(Prefix::Off),
            (Prefix::Quote, _) if !b.is_ascii_whitespace() => self.prefix.set(Prefix::Text),
            _ => {}
        }
        out[0] = b;
        Ok(1)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::fs;

    fn put(home: &Path, path: &str, content: impl AsRef<[u8]>) {
        let file = home.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }

    fn found(name: &str, source: &'static str) -> ServerName {
        ServerName { name: name.into(), source }
    }

    const CURSOR: &str = ".cursor/mcp.json";
    const CODE: &str = if cfg!(windows) {
        "AppData/Roaming/Code/User/mcp.json"
    } else if cfg!(target_os = "macos") {
        "Library/Application Support/Code/User/mcp.json"
    } else {
        ".config/Code/User/mcp.json"
    };
    const ONE: &str = r#"{"mcpServers":{"orchard":{"command":"pretend-server"}}}"#;

    #[test]
    fn only_the_documented_user_files_and_their_server_tables() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let devin =
            if cfg!(windows) { "AppData/Roaming/devin/mcp_config.json" } else { ".config/devin/mcp_config.json" };
        for (source, path) in [
            ("Cursor", CURSOR),
            ("Kiro", ".kiro/settings/mcp.json"),
            ("GitHub Copilot", ".copilot/mcp-config.json"),
            ("Cline", ".cline/data/settings/cline_mcp_settings.json"),
            ("Antigravity", ".gemini/config/mcp_config.json"),
            ("Windsurf", ".codeium/windsurf/mcp_config.json"),
            ("Devin", devin),
        ] {
            put(home, path, ONE);
            assert_eq!(discover(home), [found("orchard", source)]);
            fs::remove_file(home.join(path)).unwrap();
        }
        for path in ["settings.json", ".cursor/settings.json", ".vscode/mcp.json", "project/.mcp.json", CODE] {
            put(home, path, ONE);
        }
        put(home, CURSOR, r#"{"servers":{"wrong":{"command":"pretend"}}}"#);
        assert!(discover(home).is_empty());
        put(home, CODE, r#"{"inputs":[{"id":"hidden"}],"servers":{"figma":{"url":"https://example.invalid"}}}"#);
        assert_eq!(discover(home), [found("figma", "VS Code")]);
    }

    #[test]
    fn code_offers_only_active_servers_in_json_with_comments_and_trailing_commas() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let config = r#"{
            // "servers": {"ghost":{"command":"ignored"}}
            "servers": {
                "figma": {"url": /* current */ "https://example.invalid//x/*y*/",},
                /* "gone": {"command":"ignored"}, */
                "linear": {"command":"ignored", "args":["\"//", "\\", "/*", ],},
            }, // no more
        }"#;
        let names = [found("figma", "VS Code"), found("linear", "VS Code")];
        for offset in 0..5 {
            let input = format!("{}{config}// end", " ".repeat(CHUNK - 14 + offset));
            put(home, CODE, &input);
            assert_eq!(discover(home), names);
            assert_eq!(fs::read_to_string(home.join(CODE)).unwrap(), input);
        }
        put(home, CURSOR, config.replace("servers", "mcpServers"));
        put(home, CODE, r#"{"servers":{"active":{"url":"ignored"}}}"#);
        assert_eq!(discover(home), [found("active", "VS Code")]);
    }

    #[test]
    fn code_rejects_broken_comments_repeated_commas_and_split_words_as_a_whole() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        put(home, CURSOR, ONE);
        for tail in [
            r#", /*"#,
            r#",,}"#,
            r#","other":[,]}"#,
            r#","other":[1,,]}"#,
            r#","other":tr/**/ue}"#,
            r#","other":1/*comment*/0}"#,
            r#","other":"// unterminated}"#,
            r#","other":/}"#,
            r#", "servers":/*duplicate*/{}}"#,
            r#"} /* still open"#,
            r#", "other": {"also": /*empty*/,}}"#,
        ] {
            let mut config = r#"{"servers":{"hidden":{"command":"ignored"}}"#.to_owned();
            config.push_str(tail);
            put(home, CODE, config);
            assert_eq!(discover(home), [found("orchard", "Cursor")], "{tail}");
        }
        put(home, CODE, r#"{"servers":{"hidden":{"command": /*empty*/ "  "}}}"#);
        assert_eq!(discover(home), [found("orchard", "Cursor")]);
    }

    #[test]
    fn gives_only_names_once_in_order_and_leaves_everything_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let config = r#"{
            "other":{"mcpServers":{"outside":{"command":"ignored"}}},
            "mcpServers":{
                "Tea-shop":{"command":"never-run","args":["night"],"env":{"orchard":"pear"}},
                "apple_2":{"url":"https://example.invalid/ignored","headers":{"ignored":"other"}}
            }
        }"#;
        put(home, CURSOR, config);
        put(home, CODE, r#"{"servers":{"tea-Shop":{"command":"another"},"Cards":{"url":"ignored"}}}"#);
        put(home, ".gemini/config/mcp_config.json", r#"{"mcpServers":{"grapes":{"serverUrl":"ignored"}}}"#);
        let expected = [
            found("apple_2", "Cursor"),
            found("Cards", "VS Code"),
            found("grapes", "Antigravity"),
            found("Tea-shop", "Cursor"),
        ];
        assert_eq!(discover(home), expected);
        assert_eq!(fs::read_to_string(home.join(CURSOR)).unwrap(), config);
        assert_eq!(discover(home), expected);
    }

    #[test]
    fn an_unsafe_name_is_never_displayed_or_repaired_into_a_familiar_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut servers = serde_json::json!({});
        for name in [
            "",
            " leading",
            "tail ",
            "a\nb",
            "-flag",
            "https://example.invalid",
            "c:\\folder",
            "../file",
            "name@example.invalid",
            "npx something",
            "a;b",
            "$(test)",
            "a\u{202e}b",
            "0123456789012345",
            "sk-example",
            "GHP_example",
            "github_pat_example",
            "xoxb-example",
            "token_example",
            "books-sk-example",
            "example_GhP_demo",
            "work-github_pat_example",
            "access_key_id",
            "project-private-key",
            "cloud-client_secret",
            "pk_live_example",
            "whsec_example",
            "service-xoxb-example",
            "aVeryLongMixedStringWithNumbers1234567890",
            &"x".repeat(65),
            "Mail-box_7",
        ] {
            servers[name] = serde_json::json!({"command":"ignored"});
        }
        put(dir.path(), CURSOR, serde_json::json!({"mcpServers":servers}).to_string());
        assert_eq!(discover(dir.path()), [found("Mail-box_7", "Cursor")]);
    }

    #[test]
    fn a_broken_file_cannot_contribute_partial_results_or_hide_another_source() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        put(home, ".kiro/settings/mcp.json", ONE);
        for bad in [
            r#"{"mcpServers":{"bad":{"command":"ignored"}}} trailing"#,
            r#"{"mcpServers":{"bad":{"url":"ignored"}},"mcpServers":{}}"#,
            r#"{"mcpServers":{"bad":{"url":"ignored"},"bad":{"command":"ignored"}}}"#,
            r#"{"mcpServers":{"bad":{"url":"ignored"},"bad":{}}}"#,
            r#"{"mcpServers":{"bad":{},"bad":{"url":"ignored"}}}"#,
            r#"{"mcpServers":{"bad":{"command":"ignored","serverUrl":"ignored"}}}"#,
            r#"{"mcpServers":{"bad":{"command":false}}}"#,
            r#"{"mcpServers":{"bad":{"command":"    "}}}"#,
            r#"{"mcpServers":{"bad":{"command":"ignored"},"other":"#,
            r#"{"mcpServers":{"bad":{"nested":{"command":"ignored"}}}}"#,
            r#"[{"bad":{"command":"ignored"}}]"#,
            r#"{"mcpServers":{"bad":["ignored"]}}"#,
            r#"{"mcpServers":{"bad":{"command":[]}}}"#,
            r#"{"mcpServers":{"bad":{"url":null}}}"#,
            r#"{"mcpServers":{"bad":{"command":""}}}"#,
            r#"{"mcpServers":{"bad":{"command":"ignored","url":"ignored"}}}"#,
            r#"{"mcpServers":{"bad":{"serverUrl":"ignored"}}}"#,
            r#"{"mcpServers":{"bad":{"command":"ignored","args":[unclosed}}}"#,
        ] {
            put(home, CURSOR, bad);
            assert_eq!(discover(home), [found("orchard", "Kiro")]);
        }
        put(home, CURSOR, format!("{ONE}{}", " ".repeat(256 * 1024)));
        assert_eq!(discover(home), [found("orchard", "Kiro")]);
    }

    #[test]
    fn reads_past_ignored_values_across_buffer_boundaries_and_rejects_damaged_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let start = r#"{"mcpServers":{"before":{"command":"pretend","args":[""#;
        let end = r#""]},"after":{"url":"ignored"}}}"#;
        let padding = "x".repeat(4095 - start.len());
        let whole = format!("{start}{padding}\u{1f34e}{}{end}", "y".repeat(8192));
        put(dir.path(), CURSOR, &whole);
        assert_eq!(discover(dir.path()), [found("after", "Cursor"), found("before", "Cursor")]);
        let mut damaged = whole.into_bytes();
        damaged[4096] = 0xff;
        put(dir.path(), CURSOR, damaged);
        assert!(discover(dir.path()).is_empty());
    }

    #[test]
    fn a_full_config_is_offered_in_whole_or_skipped_in_whole() {
        let dir = tempfile::tempdir().unwrap();
        let mut servers = serde_json::json!({});
        for i in 0..512 {
            servers[format!("task-board-{i}")] = serde_json::json!({"command":"ignored"});
        }
        let whole = serde_json::json!({"mcpServers":servers}).to_string();
        let mut bytes = whole.into_bytes();
        bytes.resize(256 * 1024, b' ');
        put(dir.path(), CURSOR, &bytes);
        assert_eq!(discover(dir.path()).len(), 512);
        bytes.push(b' ');
        put(dir.path(), CURSOR, &bytes);
        assert!(discover(dir.path()).is_empty());
        servers["one-too-many"] = serde_json::json!({"command":"ignored"});
        put(dir.path(), CURSOR, serde_json::json!({"mcpServers":servers}).to_string());
        assert!(discover(dir.path()).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn the_open_file_matches_its_local_path_and_no_other() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), CURSOR, ONE);
        put(dir.path(), "other.json", ONE);
        let path = nova_model::files::real(dir.path().join(CURSOR)).unwrap();
        let file = fs::File::open(&path).unwrap();
        assert!(same_file(&file, &path));
        assert!(!same_file(&file, &dir.path().join("other.json")));
    }

    #[test]
    fn a_link_or_folder_is_not_another_apps_config() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let file = home.join(CURSOR);
        fs::create_dir_all(&file).unwrap();
        assert!(discover(home).is_empty());
        fs::remove_dir(&file).unwrap();
        put(home, "elsewhere", ONE);
        fs::hard_link(home.join("elsewhere"), &file).unwrap();
        assert!(discover(home).is_empty());
        fs::remove_file(&file).unwrap();
        put(home, CURSOR, ONE);
        assert_eq!(discover(home), [found("orchard", "Cursor")]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            fs::remove_file(&file).unwrap();
            symlink(home.join("elsewhere"), &file).unwrap();
            assert!(discover(home).is_empty());
            put(home, "other/settings/mcp.json", ONE);
            symlink(home.join("other"), home.join(".kiro")).unwrap();
            assert!(discover(home).is_empty());
        }
    }
}
