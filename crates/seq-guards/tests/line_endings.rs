//! .gitattributes defaults every file to `text=auto eol=lf` (Windows-only scripts to `eol=crlf`,
//! binaries and the native fixture tree to `-text`): the blob in the index must already be LF,
//! because a checkout hands out LF while the clean filter compares against the blob. A CRLF blob
//! under a normalizing attribute reads as a phantom edit on every fresh worktree and blocks rebases
//! (issues #248, #245, #283, #287: 178 .rs files; #292: 192 more across md/json/toml/scripts).
//! `git ls-files --eol` prints i/ (the index blob's endings) and attr/ (what .gitattributes
//! resolves to); this fails when any tracked blob holds CRLF or mixed endings while its attributes
//! make git normalize on checkin. A file with `-text` or no eol/text attribute keeps whatever bytes
//! it was committed with and stays self-consistent, so it is not flagged.
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The attr/ field makes git normalize line endings on checkin (`text`, `text=auto`, any `eol=`);
/// `-text` (binary, the native fixture tree) does not, even if an `eol=` token is still listed.
fn normalizes(attr: &str) -> bool {
    let tokens: Vec<&str> = attr.split_whitespace().collect();
    if tokens.contains(&"-text") {
        return false;
    }
    tokens
        .iter()
        .any(|t| *t == "text" || t.starts_with("text=") || t.starts_with("eol="))
}

/// Index blobs in `git ls-files --eol` output that hold CRLF or mixed endings under a normalizing attribute.
fn violations(listing: &str) -> Vec<String> {
    let mut out = vec![];
    for line in listing.lines() {
        let Some((meta, path)) = line.split_once('\t') else {
            continue;
        };
        let path = path.trim().trim_matches('"');
        let i = meta.get(2..).and_then(|s| s.split(' ').next());
        let attr = meta
            .split_once("attr/")
            .map(|(_, a)| a.trim())
            .unwrap_or("");
        if matches!(i, Some("crlf") | Some("mixed")) && normalizes(attr) {
            out.push(path.to_string());
        }
    }
    out
}

fn ls_files_eol() -> String {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root()).args(["ls-files", "--eol"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: a test never flashes a console
    }
    let out = cmd.output().expect("git ls-files --eol");
    assert!(
        out.status.success(),
        "git ls-files --eol: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("git ls-files --eol is utf8")
}

#[test]
fn the_parser_flags_a_planted_crlf_blob_and_passes_clean_ones() {
    let listing = "i/crlf  w/crlf  attr/text eol=lf      \tcrates/x/src/a.md\n\
                   i/mixed w/mixed attr/eol=lf        \tscripts/b.mjs\n\
                   i/crlf  w/crlf  attr/text eol=lf   \tdata/c.json\n\
                   i/crlf  w/crlf  attr/text eol=crlf \ttools/d.ps1\n\
                   i/crlf  w/crlf  attr/text=auto eol=lf \tLICENSE\n\
                   i/crlf  w/crlf  attr/              \t.cargo/config.toml\n\
                   i/crlf  w/crlf  attr/-text         \tbin.dat\n\
                   i/-text w/-text attr/-text eol=lf  \tdesign/pic.png\n\
                   i/lf    w/lf    attr/text eol=lf   \tcrates/x/src/f.rs\n\
                   i/crlf  w/crlf  attr/text eol=lf   \tnotes.txt\n";
    assert_eq!(
        violations(listing),
        [
            "crates/x/src/a.md",
            "scripts/b.mjs",
            "data/c.json",
            "tools/d.ps1",
            "LICENSE",
            "notes.txt"
        ]
    );
}

#[test]
fn no_tracked_file_has_crlf_in_the_index() {
    let listing = ls_files_eol();
    assert!(
        listing.lines().count() > 1000,
        "only {} files listed: is the path right?",
        listing.lines().count()
    );
    let v = violations(&listing);
    assert!(
        v.is_empty(),
        "CRLF or mixed blobs under normalizing attributes; fix with git add --renormalize:\n{}",
        v.join("\n")
    );
}
