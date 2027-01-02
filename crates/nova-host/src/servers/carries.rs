//! A service on its way to another computer of the person: how it is reached, and of its keys only the names.
use super::*;
use nova_model::carry::{Beside, Carried, Carries};

/// Whether something in it is no longer what goes to the key store. What was added passed that once, by the rules of then.
fn holds_key(it: &Server) -> bool {
    let words = match &it.reach {
        Reach::Program { command, args } => std::iter::once(command).chain(args).collect(),
        Reach::Address(url) => vec![url],
    };
    words.into_iter().any(|word| paste::private("", word))
}

fn stamp(it: &Carried) -> Uuid {
    stamp_of((&it.key, &it.starts, &it.wants, it.signs_in, it.off))
}

fn stamp_of(whole: (&str, &[Reach], &[String], bool, bool)) -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, &serde_json::to_vec(&whole).unwrap_or_default())
}

/// Whether the person made nothing else of it. That one signs in to it a server can say later, and that is no change of theirs.
pub(crate) fn is_still(it: &Server, is: Uuid) -> bool {
    let of = |signs_in| stamp_of((&it.name, std::slice::from_ref(&it.reach), &it.keys, signs_in, !it.on));
    of(true) == is || of(false) == is
}

/// A folder or a file by its whole name, as either system says it.
fn place(word: &str) -> Option<&Path> {
    let word = word.rsplit_once('=').map_or(word, |it| it.1);
    let drive = word.as_bytes();
    let whole = word.starts_with('/') && !word.starts_with("//") && word.matches('/').count() > 1
        || drive.len() > 2 && drive[0].is_ascii_alphabetic() && drive[1] == b':' && matches!(drive[2], b'\\' | b'/');
    whole.then(|| Path::new(word))
}

/// Why it could not start here.
pub(crate) fn lacks(all: &[Reach]) -> Option<String> {
    let own = |word: &str| word.contains("${");
    all.iter().find_map(|it| {
        let Reach::Program { command, args } = it else { return None };
        if !own(command) && nova_agents::process::find(Path::new(command)).is_none() {
            let name = command.rsplit(['/', '\\']).next().unwrap_or(command);
            return Some(format!("{name} isn't installed on this computer"));
        }
        let away = args.iter().filter(|it| !own(it)).filter_map(|it| place(it)).any(|it| !it.exists());
        away.then(|| "It uses a folder that isn't on this computer".into())
    })
}

/// It makes room for another one, and its keys stay where they are.
pub(crate) fn goes(w: &mut Write, id: ServerId) -> Result<Option<Server>> {
    let it = w.server(id)?;
    if it.is_some() {
        w.keep::<Vec<Value>>(TOOLS, id.0, None)?;
        w.delete_server(id)?;
    }
    Ok(it)
}

/// Back as it was, and tried once more.
pub(crate) fn comes(w: &mut Write, mut it: Server) -> Result<()> {
    if w.servers()?.iter().any(|had| had.name == it.name || had.reach == it.reach) {
        return tools::refuse(NoCode::Clash, "Something new has its name here, so nothing was changed.");
    }
    if it.login == Some(Login::Waiting) {
        it.login = Some(Login::Needed);
    }
    if it.on {
        it.is_tried_anew();
    }
    w.server_again(it)
}

/// For good, and its keys with it.
pub(crate) fn ends(w: &mut Write, it: Server) -> Result<()> {
    let id = it.id;
    w.server_again(it)?;
    perform(w, &DoServer::Drop { id }).map(|_| ())
}

impl Host {
    pub(crate) fn carried_services(self: &Arc<Self>) -> Came<Vec<Carried>> {
        let owned = self.plugin_servers()?;
        let all = self.write(Keep::Soon, |w| w.servers()).map_err(crate::failed)?;
        let one = |it: Server| {
            let own = it.reach.is_own();
            let stays = if it.reach.mailbox().is_some() {
                Some(format!("Email passwords stay on {}. Add the account here", self.me.name))
            } else if own {
                Some("Sign in on this computer".into())
            } else {
                holds_key(&it).then(|| "It contains a key".into())
            };
            let mut it = Carried {
                kind: Carries::Service,
                key: it.name.clone(),
                name: it.name,
                about: String::new(),
                from: String::new(),
                does: vec![],
                wants: if own { vec![] } else { it.keys },
                signs_in: it.login.is_some(),
                starts: if stays.is_none() { vec![it.reach] } else { vec![] },
                files: 0,
                off: !it.on,
                value: None,
                at: Some(it.made),
                stamp: Uuid::nil(),
                stays,
            };
            it.stamp = stamp(&it);
            it
        };
        Ok(all.into_iter().filter(|it| !owned.contains(&it.id)).map(one).collect())
    }

    pub(crate) fn service_beside(self: &Arc<Self>, it: &Carried) -> Came<Beside> {
        let all = self.write(Keep::Soon, |w| w.servers()).map_err(crate::failed)?;
        if let Some(had) = all.iter().find(|had| had.name == it.key) {
            return Ok(if it.starts == [had.reach.clone()] { Beside::Same } else { Beside::Other(Some(had.made)) });
        }
        // Under another name it is the same one.
        Ok(if all.iter().any(|had| it.starts == [had.reach.clone()]) { Beside::Same } else { Beside::Missing })
    }

    /// As if the person had added it here, without the keys. Agents only read there until they say more.
    pub(crate) async fn lands_service(self: &Arc<Self>, it: &Carried) -> Came<Uuid> {
        let _one = self.servers.adds.lock().await;
        let [reach] = &it.starts[..] else { return Err(failed(crate::carry::ANOTHER)) };
        let named = !it.key.is_empty() && it.key == paste::slug(&it.key) && it.key != nova_mcp::NOVA;
        let keys = it.wants.iter().all(|key| !key.is_empty() && key.len() <= 200 && !key.contains(['=', '\0', '\n']));
        if stamp(it) != it.stamp || !named || !keys || reach.is_own() {
            return Err(failed(crate::carry::ANOTHER));
        }
        let (id, on) = (ServerId::new(), !it.off);
        let saved = self.write(Keep::Disk, |w| {
            if w.servers()?.iter().any(|had| had.name == it.key || had.reach == *reach) {
                return Ok(false);
            }
            let now = nova_store::now();
            let made = Server {
                id,
                rev: 0,
                name: it.key.clone(),
                reach: reach.clone(),
                keys: it.wants.clone(),
                login: it.signs_in.then_some(Login::Needed),
                on,
                not_in: vec![],
                works: Works::Trying,
                tools: vec![],
                mail: None,
                agents: false,
                inbox: false,
                thinks: false,
                writes: false,
                presses: false,
                apart: false,
                brings: vec![],
                trying: on.then(|| (now, now + self.servers.patience.start as Ms)),
                loading: false,
                made: now,
            };
            if holds_key(&made) {
                return tools::refuse(NoCode::Invalid, "It contains a key");
            }
            w.put_server(made)?;
            Ok(true)
        });
        if !saved.map_err(crate::failed)? {
            return Err(failed(crate::carry::HERE));
        }
        self.servers.wake();
        Ok(id.0)
    }
}
