//! "No telemetry. Asks only for updates and prices." stands in the settings. Each address in the program is found here, and a
//! new one is red until somebody says whether Nova asks it by itself.
use nova_desk::settings::ASKS_WHOM;
use std::path::{Path, PathBuf};

/// Whom Nova asks by itself, in which file, and the word for it in the settings.
<<<<<<< the-base
const ITSELF: [(&str, &str, &str); 13] = [
    ("crates/nova-setup/src/update.rs", "github.com", "GitHub for Nova"),
    ("crates/nova-agents/src/makers.rs", "downloads.claude.ai", "the makers"),
    ("crates/nova-agents/src/makers.rs", "releases.openai.com", "the makers"),
    ("crates/nova-agents/src/makers.rs", "antigravity-cli-auto-updater-974169037036.us-central1.run.app", "the makers"),
    ("crates/nova-agents/src/makers.rs", "x.ai", "the makers"),
    ("crates/nova-agents/src/makers.rs", "static.devin.ai", "the makers"),
    ("crates/nova-agents/src/makers.rs", "build.stencil.so", "the makers"),
||||||| d0ad81d337
const ITSELF: [(&str, &str, &str); 6] = [
    ("window/src/setup/place.rs", "github.com", "GitHub for Nova"),
=======
const ITSELF: [(&str, &str, &str); 12] = [
    ("window/src/setup/place.rs", "github.com", "GitHub for Nova"),
    ("crates/nova-agents/src/makers.rs", "downloads.claude.ai", "the makers"),
    ("crates/nova-agents/src/makers.rs", "releases.openai.com", "the makers"),
    ("crates/nova-agents/src/makers.rs", "antigravity-cli-auto-updater-974169037036.us-central1.run.app", "the makers"),
    ("crates/nova-agents/src/makers.rs", "x.ai", "the makers"),
    ("crates/nova-agents/src/makers.rs", "static.devin.ai", "the makers"),
    ("crates/nova-agents/src/makers.rs", "build.stencil.so", "the makers"),
>>>>>>> as-it-was
    ("crates/nova-host/src/logs/prices.rs", "raw.githubusercontent.com", "list of prices"),
    ("crates/nova-host/src/updates.rs", "registry.npmjs.org", "npm"),
    ("crates/nova-host/src/updates.rs", "pypi.org", "PyPI"),
    ("crates/nova-host/src/updates.rs", "api.github.com", "GitHub"),
    ("crates/nova-road/src/control.rs", "RelayMode::Default", "a relay that cannot read it"),
    ("crates/nova-server/src/serve.rs", "RelayMode::Default", "a relay that cannot read it"),
];

/// Files whose addresses are asked, opened or typed only after a press of the person, or are never asked.
const PRESSED: [(&str, &str); 38] = [
    ("crates/nova-agents/src/claude.rs", "\"Get it\" opens this page"),
    ("crates/nova-agents/src/codex.rs", "\"Get it\" opens this page"),
    ("crates/nova-agents/src/runs.rs", "a door of this computer"),
    ("crates/nova-changes/src/pull.rs", "the link of a pull request"),
    ("crates/nova-desk/src/adds.rs", "where one makes an app password"),
    ("crates/nova-desk/src/connected.rs", "where one gets a program"),
    ("crates/nova-desk/src/known.rs", "the installers of the makers, in a terminal"),
    ("crates/nova-desk/src/locals.rs", "\"Get Ollama\" opens this page"),
    ("crates/nova-desk/src/search.rs", "what one searches with"),
    ("crates/nova-desk/src/services.rs", "services that one connects"),
    ("crates/nova-host/src/decisions/pages.rs", "a page that one watches"),
    ("crates/nova-host/src/jobs.rs", "a door of this computer"),
    ("crates/nova-host/src/lib.rs", "where skills come from, for a link that one gave"),
    ("crates/nova-host/src/local.rs", "\"Get Ollama\" opens this page"),
    ("crates/nova-host/src/pretend_local.rs", "only in tests"),
    ("crates/nova-host/src/site.rs", "a door of this computer"),
    ("crates/nova-host/src/skills/link.rs", "a skill whose link one gave"),
    ("crates/nova-mcp/src/client.rs", "services that one connected"),
    ("crates/nova-mcp/src/mailbox.rs", "a mailbox that one connected"),
    ("crates/nova-model/src/servers.rs", "Slack, once one connected it"),
    ("crates/nova-pages/src/extension.rs", "an extension that one adds"),
    ("crates/nova-pages/src/signs.rs", "whose page makes an app password"),
    ("crates/nova-road/src/dial.rs", "a computer that one connected"),
    ("crates/nova-road/src/worker.rs", "the page on the phone"),
    ("window/src/at_once.rs", "the name of a format"),
    ("window/src/broke.rs", "a report that one writes"),
    ("window/src/brought.rs", "whose work came along"),
    ("window/src/changes/view.rs", "where one gets Git"),
    ("window/src/control/cookbook.rs", "a link as an example"),
    ("window/src/control/orchard.rs", "only in tests"),
    ("window/src/control/skills.rs", "a link as an example"),
    ("window/src/files/mod.rs", "where one gets Blender"),
    ("window/src/pages/extensions.rs", "an extension that one adds"),
    ("window/src/pages/makes.rs", "a page that one opened"),
    ("window/src/scene.rs", "only in pictures"),
    ("window/src/setup/mod.rs", "\"What is new\" opens this page"),
    ("window/src/shown/drawing.rs", "the name of a format"),
    ("window/src/talk/chart.rs", "whose index it is"),
];

/// What goes out without an address beside it.
const WAYS: [&str; 6] = [
    "RelayMode::Default",
    "TcpStream::connect",
    "Client::builder",
    "reqwest::Client::new",
    "find(\"curl\")",
    "nova_setup::get",
];

/// The code without its comments and its tests.
fn code(all: &str) -> String {
    let (mut kept, mut lines) = (String::new(), all.lines().peekable());
    while let Some(line) = lines.next() {
        let tests =
            line.starts_with("#[cfg(test)]") && lines.peek().is_some_and(|it| it.contains("mod ") && it.ends_with('{'));
        if tests {
            lines.by_ref().find(|it| *it == "}");
        } else if !line.trim_start().starts_with("//") {
            kept += line;
            kept.push('\n');
        }
    }
    kept
}

/// The sites it names, and the ways out that it takes. What nobody can reach is a sample.
fn asks(all: &str) -> Vec<String> {
    let code = code(all);
    let host = |it: &str| {
        let end = it.find(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-').unwrap_or(it.len());
        it[..end].trim_end_matches('.').to_owned()
    };
    let sample = |it: &String| {
        let last = it.rsplit('.').next().unwrap_or_default();
        !it.contains('.')
            || last.bytes().all(|it| it.is_ascii_digit())
            || ["example", "invalid", "test"].contains(&last)
            || ["example.com", "example.org"].iter().any(|own| it.ends_with(own))
    };
    let sites = ["http://", "https://", "ws://", "wss://"].into_iter().flat_map(|it| code.split(it).skip(1));
    let mut found: Vec<_> = sites.map(host).filter(|it| !sample(it)).collect();
    found.extend(WAYS.iter().filter(|it| code.contains(**it)).map(|it| (*it).to_owned()));
    found.sort();
    found.dedup();
    found
}

fn all(top: &Path) -> Vec<(String, String)> {
    let (mut left, mut all): (Vec<PathBuf>, _) = (vec![top.join("crates"), top.join("window/src")], vec![]);
    while let Some(folder) = left.pop() {
        for at in std::fs::read_dir(folder).expect("a folder").map(|it| it.expect("an entry").path()) {
            let name = at.file_name().unwrap_or_default().to_string_lossy();
            if at.is_dir() && !["target", "vendor", "tests", "examples"].contains(&&*name) {
                left.push(at);
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
                let found = asks(&std::fs::read_to_string(&at).expect("a file"));
                let name = at.strip_prefix(top).expect("below").to_string_lossy().replace('\\', "/");
                all.extend(found.into_iter().map(|it| (name.clone(), it)));
            }
        }
    }
    all
}

/// What nobody has put on a list, and what stands there and is gone.
fn wrong(all: &[(String, String)]) -> Vec<String> {
    let itself = |(file, site): &(String, String)| ITSELF.iter().any(|it| (it.0, it.1) == (file, site));
    let pressed = |file: &str| PRESSED.iter().any(|it| it.0 == file);
    let new = all.iter().filter(|it| !itself(it) && !pressed(&it.0)).map(|it| format!("{} asks {}", it.0, it.1));
    let asked = ITSELF.iter().filter(|it| !all.iter().any(|(file, site)| (it.0, it.1) == (file, site)));
    let gone = PRESSED.iter().filter(|it| !all.iter().any(|(file, _)| file == it.0));
    let gone = asked.map(|it| it.0).chain(gone.map(|it| it.0)).map(|it| format!("{it} asks nobody any more"));
    new.chain(gone).collect()
}

#[test]
fn whom_nova_asks_by_itself_stands_in_the_settings() {
    let mut all = all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    assert_eq!(wrong(&all), [""; 0], "say on one of the two lists above whether Nova asks it by itself");
    for (_, site, says) in ITSELF {
        assert!(ASKS_WHOM.contains(says), "the settings do not say that Nova asks {site}");
    }

    // It sees one more: in a file that asks nobody, and beside those that Nova asks already.
    let planted = "// https://comment.dev\nlet to = \"https://counts.dev/v1?who=ada\";\n#[cfg(test)]\nmod tests {\n    \"https://only.dev\"\n}\n";
    assert_eq!(asks(planted), ["counts.dev"]);
    let site = asks(planted).remove(0);
    all.extend(["window/src/tabs.rs", "crates/nova-host/src/updates.rs"].map(|it| (it.into(), site.clone())));
    assert_eq!(wrong(&all), ["window/src/tabs.rs asks counts.dev", "crates/nova-host/src/updates.rs asks counts.dev"]);
}
