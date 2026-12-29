//! What a connection starts by npx or uvx. One of the two fetches whatever is newest at every start, the other stays with what
//! it had once. So Nova names the version: one that is public for a day, that starts, and that still has every tool of the one
//! before. Each version has a folder of its own there, and nothing that runs is touched.

use super::{DAY, HOUR, Says, whole};
use crate::Host;
use nova_model::{
    Ms, Server,
    servers::{Reach, Works},
};
use nova_store::{Keep, now};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const KIND: &str = "server-version";

/// The version of one server.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Named {
    /// Of this package. When the person changes the command, what is known of the other one does not count.
    package: String,
    version: String,
    bad: Option<String>,
    next: Ms,
}

/// A package that a command fetches, where the person named no version. Whoever did, or said more than Nova understands,
/// wants it as it is.
#[derive(Debug, PartialEq)]
struct Open {
    /// Its place among the words.
    at: usize,
    package: String,
    python: bool,
}

fn open(reach: &Reach) -> Option<Open> {
    let Reach::Program { command, args } = reach else { return None };
    let file = command.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    let python = match file.trim_end_matches(".exe").trim_end_matches(".cmd") {
        "npx" | "bunx" => false,
        "uvx" => true,
        _ => return None,
    };
    let quiet = |it: &String| ["-y", "--yes", "-q", "--quiet"].contains(&&**it);
    let at = args.iter().position(|it| !quiet(it))?;
    let package = args[at].strip_suffix("@latest").unwrap_or(&args[at]);
    let one = |it: &str| {
        it.starts_with(|c: char| c.is_ascii_alphanumeric())
            && it.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    let whole = match package.strip_prefix('@').and_then(|it| it.split_once('/')) {
        Some((of, name)) => one(of) && one(name) && !python,
        None => one(package),
    };
    whole.then(|| Open { at, package: package.into(), python })
}

/// The same command, with this version.
fn with(reach: &Reach, version: &str) -> Reach {
    let mut named = reach.clone();
    if let (Some(it), Reach::Program { args, .. }) = (open(reach), &mut named) {
        args[it.at] = format!("{}@{version}", it.package);
    }
    named
}

impl Host {
    fn version_of(self: &Arc<Self>, it: &Server, package: &str) -> Named {
        let known = self.write(Keep::Soon, |w| w.kept::<Named>(KIND, it.id.0)).ok().flatten();
        known
            .filter(|it| it.package == package)
            .unwrap_or_else(|| Named { package: package.into(), ..Named::default() })
    }

    /// How this server is started: as the person said, and with the version that is known to work.
    pub(crate) fn starts_as(self: &Arc<Self>, it: &Server) -> Reach {
        let version =
            open(&it.reach).map(|open| self.version_of(it, &open.package).version).filter(|it| !it.is_empty());
        version.map_or_else(|| it.reach.clone(), |version| with(&it.reach, &version))
    }

    pub(super) async fn renews_servers(self: &Arc<Self>) {
        let all = self.write(Keep::Soon, |w| w.servers()).unwrap_or_default();
        for it in all.iter().filter(|it| it.on && it.works == Works::Yes) {
            let Some(open) = open(&it.reach) else { continue };
            let mut known = self.version_of(it, &open.package);
            if known.next > now() || !self.may_renew() {
                continue;
            }
            let came = whole(self.newer(it, &open, &mut known)).await;
            let wait = if matches!(came, Some(Ok(()))) { DAY } else { HOUR };
            known.next = now() + wait;
            let _ = self.write(Keep::Soon, |w| {
                // Taken away meanwhile.
                if w.server(it.id)?.is_none() { Ok(()) } else { w.keep(KIND, it.id.0, Some(&known)) }
            });
        }
    }

    async fn newer(self: &Arc<Self>, it: &Server, open: &Open, known: &mut Named) -> Result<(), String> {
        let source = if open.python { Says::Python(&open.package) } else { Says::Npm(&open.package) };
        let has = if known.version.is_empty() { "0.0.0" } else { &known.version };
        let Some(want) = self.newest(source, None, has, known.bad.as_deref(), false).await? else { return Ok(()) };
        let trial = Server { reach: with(&it.reach, &want), ..it.clone() };
        let fine = match self.open_server(&trial).await {
            Ok(client) => {
                let fine = it.tools.iter().all(|had| client.tools.iter().any(|now| now["name"] == *had.name));
                if fine {
                    let _ = self.checked(it, Ok(&client));
                }
                client.end();
                fine
            }
            // Perhaps nothing starts now. Then nobody knows anything about this one.
            Err(why) => match self.open_server(it).await {
                Ok(client) => {
                    client.end();
                    false
                }
                Err(_) => return Err(why.words()),
            },
        };
        if fine {
            known.version = want
        } else {
            known.bad = Some(want)
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_named_only_where_the_person_named_none() {
        let named = |line: &str| {
            let mut words = line.split(' ').map(String::from);
            let reach = Reach::Program { command: words.next().unwrap_or_default(), args: words.collect() };
            let Reach::Program { command, args } = with(&reach, "1.2.3") else { return String::new() };
            [vec![command], args].concat().join(" ")
        };
        for (line, is) in [
            ("npx -y shop --all", "npx -y shop@1.2.3 --all"),
            ("npx -y @of/shop@latest", "npx -y @of/shop@1.2.3"),
            (r"C:\bin\npx.cmd shop", r"C:\bin\npx.cmd shop@1.2.3"),
            ("uvx mcp-server-git --repo x", "uvx mcp-server-git@1.2.3 --repo x"),
        ] {
            assert_eq!(named(line), is);
        }
        for line in [
            "npx -y shop@1.0.0",
            "npx -y @of/shop@1",
            "npx -p shop run",
            "uvx --from git+https://x y",
            "uvx shop[cli]",
            "npx ./here",
            "node shop",
            "pnpm dlx shop",
            "npx -y github:of/shop",
            "npx -y https://shop.example/a.tgz",
        ] {
            assert_eq!(named(line), line, "as the person said");
        }
    }
}
