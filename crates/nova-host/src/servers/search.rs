//! Bring back only the choices that match. A new connection needs no restart of the agent.
use super::*;
use nova_mcp::client::{Renew, allowed};
use nova_model::{ItemId, What, servers::DirectTool};
use serde_json::json;

tokio::task_local! {
    // The client keeps its renewal callback across turns, even for concurrent calls on the same pass.
    static CALL: (Uuid, nova_model::RunId);
}

pub(super) const CHANGED: &str = "This tool is no longer available as shown. Use find_tool again.";
pub(super) const OFF: &str = "It was switched off. Check what happened before trying again.";
pub(super) const AGAIN_CALL: &str = "This call was already sent. Check what happened before trying again.";
pub(super) const CANCELLED: &str = "This call was cancelled. Check what happened before trying again.";
const LACKS: &str = "Nothing that is connected fits. If you named a service, the person is now offered to connect it: \
                     then find_tool has its tools, also in this turn. Go on with what you can do without it.";

fn terms(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty())
}

fn description_words(text: &str) -> usize {
    // Short descriptions and repeated terms usually fit without a hash table.
    let mut small = [""; 16];
    let mut len = 0;
    let mut words = terms(text);
    while let Some(word) = words.next() {
        if small[..len].contains(&word) {
            continue;
        }
        if len == small.len() {
            let mut unique = HashSet::from(small);
            unique.insert(word);
            unique.extend(words);
            return unique.len();
        }
        small[len] = word;
        len += 1;
    }
    len
}

fn matches(query: &[&str], service: &str, tool: &Value) -> Vec<f64> {
    let name = tool["name"].as_str().unwrap_or_default().to_lowercase();
    let mut description = None;
    let mut detail = None;
    let arguments = tool["inputSchema"]["properties"].as_object();
    // A word carries more information in a short title than in a whole manual.
    let title = (terms(&name).count().max(1) as f64).sqrt();
    query
        .iter()
        .map(|&word| {
            let score = if terms(service).any(|part| part == word) {
                10.0
            } else if terms(&name).any(|part| part == word) {
                10.0 / title
            } else if word.len() >= 3 && terms(&name).any(|part| part.starts_with(word)) {
                7.0 / title
            } else if word.len() >= 3 {
                let text =
                    description.get_or_insert_with(|| tool["description"].as_str().unwrap_or_default().to_lowercase());
                // Query terms are alphanumeric, so overlapping occurrences cannot start a new term.
                if text.match_indices(word).any(|(i, _)| !text[..i].ends_with(char::is_alphanumeric)) {
                    let divisor = detail.get_or_insert_with(|| 1.0 + (description_words(text) as f64).ln_1p());
                    10.0 / *divisor
                } else {
                    0.0
                }
            } else {
                0.0
            };
            // An input named for the subject is useful evidence even when the description names it too.
            score + f64::from(arguments.is_some_and(|args| args.contains_key(word)))
        })
        .collect()
}

/// Names can stay the same when the tool or the service behind it changes.
pub(super) fn choice(id: ServerId, tool: &Value) -> String {
    Uuid::new_v5(&id.0, tool.to_string().as_bytes()).simple().to_string()[..16].to_owned()
}

fn answer(key: &str, server: &str, tool: &Value) -> Value {
    json!({"tool":key,"server":server,"name":tool["name"],
           "description":tool["description"],"inputSchema":tool["inputSchema"]})
}

fn offer(set: &across::Set, tool: &Value, room: usize) -> Value {
    let server = &set.service.name;
    let key = set.key(tool);
    let located = |mut hit: Value| {
        if let Some((_, name)) = &set.from {
            hit["computer"] = clean(name, 32).into();
        }
        hit
    };
    let full = located(answer(&key, server, tool));
    if full.to_string().len() <= room {
        return full;
    }
    // A cut schema could silently lose a required argument.
    located(json!({"tool":key,"server":server,"name":clean(tool["name"].as_str().unwrap_or_default(),80),
           "description":clean(tool["description"].as_str().unwrap_or_default(),ABOUT),
           "next":format!("more/{key}/0"),
           "how":"Too long for here. Give next to find_tool as words, and join the parts to one JSON."}))
}

fn page(key: &str, server: &str, tool: &Value, start: usize) -> Result<String> {
    let whole = answer(key, server, tool).to_string();
    let Some(rest) = whole.get(start..).filter(|s| !s.is_empty()) else {
        return tools::refuse(NoCode::Invalid, CHANGED);
    };
    // Quotes and backslashes can take two bytes each when sent as text inside JSON.
    let n = rest.floor_char_boundary((tools::RESULT - 512) / 2);
    let mut hit = json!({"tool":key, "part":&rest[..n]});
    if n < rest.len() {
        hit["next"] = format!("more/{key}/{}", start + n).into();
    }
    Ok(tools::data("connected services", &json!([hit]).to_string()))
}

fn direct(sets: &[across::Set]) -> Vec<DirectTool> {
    const LIMIT: usize = 64 - "mcp__nova__".len();
    if sets.iter().map(|s| s.service.tools.len()).sum::<usize>() > 25 {
        return vec![];
    }
    let mut names = HashSet::new();
    let mut all = vec![];
    let mut bytes = 0;
    for set in sets {
        for tool in &set.service.tools {
            let Some(raw) = tool["name"].as_str() else { return vec![] };
            let mut base = format!("{}__", set.service.name);
            if base.len() >= LIMIT || !base.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
                return vec![];
            }
            base.extend(
                raw.chars().take(LIMIT - base.len()).map(
                    |c| {
                        if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' }
                    },
                ),
            );
            let mut name = base.clone();
            let mut number = 2;
            while !names.insert(name.clone()) {
                let tail = format!("-{number}");
                name = format!("{}{tail}", &base[..base.len().min(LIMIT - tail.len())]);
                number += 1;
            }
            let definition = json!({"name":name, "description":tool["description"], "inputSchema":tool["inputSchema"],
                "annotations":{"readOnlyHint":allowed(tool,true)}});
            // Each addition follows a comma in the agent's existing list.
            bytes += 1 + definition.to_string().len();
            if bytes > 8192 {
                return vec![];
            }
            all.push(DirectTool { choice: set.key(tool), definition });
        }
    }
    all
}

impl Host {
    async fn connected(self: &Arc<Self>, thing: ThingId) -> Result<(Vec<across::Set>, bool)> {
        let scope = self.write(Keep::Soon, |w| across::scope(w, thing))?;
        // A peer knows the project, but cannot open this worker's copy.
        let (others, away) =
            if scope.copied { (vec![], false) } else { self.other_tools(scope.workspace, scope.reads).await };
        let mut services = self.write(Keep::Soon, |w| {
            if across::scope(w, thing)? != scope {
                return tools::refuse(NoCode::Forbidden, CHANGED);
            }
            Ok(across::offers(w, scope.workspace, scope.reads, false)?
                .into_iter()
                .map(|service| across::Set { service, from: None })
                .collect::<Vec<_>>())
        })?;
        services.extend(others);
        Ok((services, away))
    }

    pub(super) async fn direct_tools(self: &Arc<Self>, proof: &str) -> Result<Vec<DirectTool>> {
        let Some(thing) = self.passes.thing(proof) else { return tools::refuse(NoCode::Forbidden, GONE) };
        let (services, _) = self.connected(thing).await?;
        if self.passes.thing(proof) != Some(thing) {
            return tools::refuse(NoCode::Forbidden, GONE);
        }
        Ok(direct(&services))
    }

    pub(crate) async fn find_tool(self: &Arc<Self>, thing: ThingId, words: &str) -> Result<String> {
        let query = words[..words.floor_char_boundary(200)].to_lowercase();
        let mut query: Vec<_> = terms(&query).collect();
        query.sort_unstable();
        query.dedup();
        // Even a preposition can be rare in a small list of tools. Preserve a literal name on its own.
        let common = |w: &&str| matches!(*w, "a" | "an" | "the" | "and" | "for" | "in" | "of" | "on" | "to" | "with");
        if words.contains(char::is_whitespace) && query.iter().any(|w| !common(w)) {
            query.retain(|w| !common(w));
        }
        if query.is_empty() {
            return tools::refuse(NoCode::Invalid, "Give the service or task in a few words.");
        }
        let (services, away) = self.connected(thing).await?;
        let note = |what, name: &str| {
            self.write(Keep::Soon, |w| {
                let me = self.me(w, thing)?;
                // What a tool says of itself its service wrote.
                if what == What::Found {
                    foreign::comes(w, thing, name)?;
                }
                tools::did_as(w, &me, ItemId::new(), what, None, name)
            })
        };
        let found = (What::Found, "a connected tool");
        if let Some((key, start)) = words.strip_prefix("more/").and_then(|s| s.rsplit_once('/'))
            && let Some((server, _)) = key.split_once('/')
            && let Ok(start) = start.parse()
        {
            for set in &services {
                if set.service.name == server
                    && let Some(tool) = set.service.tools.iter().find(|t| set.key(t) == key)
                {
                    note(found.0, found.1)?;
                    return page(key, server, tool, start);
                }
            }
            return tools::refuse(NoCode::Missing, CHANGED);
        }
        let (mut candidates, mut most) = (Vec::new(), 0);
        let mut frequency = vec![0usize; query.len()];
        let mut count = 0usize;
        for set in &services {
            let lower = set.service.name.to_lowercase();
            for tool in &set.service.tools {
                count += 1;
                let scores = matches(&query, &lower, tool);
                let fits = scores.iter().filter(|&&s| s > 0.0).count();
                if fits > 0 {
                    most = most.max(fits);
                    for (hits, &s) in frequency.iter_mut().zip(&scores) {
                        *hits += usize::from(s > 0.0);
                    }
                    candidates.push((scores, set, tool));
                }
            }
        }
        // Inverse document frequency. One extra document keeps a query for the only service useful.
        let weight: Vec<_> = frequency.into_iter().map(|n| ((count + 1) as f64 / n.max(1) as f64).ln()).collect();
        let mut best = Vec::new();
        for (scores, set, tool) in candidates {
            let rank: f64 = scores.into_iter().zip(&weight).map(|(s, w)| s * w).sum();
            let at = best.partition_point(|(higher, _, _)| *higher >= rank);
            if at < 5 {
                best.insert(at, (rank, set, tool));
                best.truncate(5);
            }
        }
        let kept = self.write(Keep::Soon, |w| keeps_back(w, thing, &query, most))?;
        if best.is_empty() && kept.is_none() && away {
            return tools::refuse(NoCode::Failed, "No match here. Another computer is away.");
        }
        let room = (tools::RESULT - 128) / best.len().max(1);
        let hits: Vec<_> = best.into_iter().map(|(_, set, tool)| offer(set, tool, room)).collect();
        // The window offers the service that these words name.
        let (what, name) = if hits.is_empty() && kept.is_none() { (What::Lacked, words) } else { found };
        note(what, name)?;
        let list = tools::data("connected services", &Value::from(hits).to_string());
        Ok(match kept {
            Some(service) => format!("{list}\n{}", held(&service)),
            None if what == What::Lacked => format!("{list}\n{LACKS}"),
            None => list,
        })
    }

    pub(crate) async fn use_tool(self: &Arc<Self>, who: WindowCall<'_>, tool: &str, given: Value) -> Result<Value> {
        if tool.contains('@') {
            return self.call_there(who, tool, given).await;
        }
        let WindowCall { thing, proof, call: id, .. } = who;
        let Some((service, key)) = tool.split_once('/') else { return tools::refuse(NoCode::Invalid, CHANGED) };
        let (it, reads, slot, old) = self.write(Keep::Soon, |w| {
            self.service_turn(w, who)?;
            let owner = service_owner(w, thing)?;
            let Some(it) = w.servers()?.into_iter().find(|it| it.name == service) else {
                return tools::refuse(NoCode::Missing, CHANGED);
            };
            if !may(w, &owner, &it)? {
                return tools::refuse(
                    NoCode::Forbidden,
                    "This server does not work now. It is switched off for this session.",
                );
            }
            let choices = w.kept::<Vec<Value>>(TOOLS, it.id.0)?.unwrap_or_default();
            let Some(old) = choices.into_iter().find(|t| choice(it.id, t) == key) else {
                return tools::refuse(NoCode::Missing, CHANGED);
            };
            // Read from now on, so that a turned switch also ends a call that changes something.
            let reads = allowed(&old, true);
            if !reads && it.only_reads() && !health::reads(w, thing)? {
                return tools::refuse(NoCode::Forbidden, held(service));
            }
            if !reads && health::reads(w, thing)? {
                return tools::refuse(NoCode::Missing, CHANGED);
            }
            let session = || {
                self.passes
                    .service(proof, it.id, owner.workspace)
                    .ok_or_else(|| Error::No(no(NoCode::Forbidden, CANCELLED)))
            };
            let mut slot = session()?;
            // A pass can outlive a change of folder within the same workspace.
            if let Some((_, at)) = slot.local.get()
                && *at != tools::works_in(self, w, &owner)?
            {
                self.passes.lost(proof, it.id, &slot);
                slot = session()?;
            }
            Ok((it, reads, slot, old))
        })?;
        let server = it.id;
        let name = old["name"].as_str().unwrap_or_default();
        let open = || async {
            let ready = self.ready_for(who, server, None).await.map_err(Error::No)?;
            let host = Arc::downgrade(self);
            let pass = proof.to_owned();
            let renew: Renew = Arc::new(move |grant| {
                let (host, pass) = (host.upgrade(), pass.clone());
                Box::pin(async move {
                    let (call, started) = CALL.try_with(|&current| current).map_err(|_| CANCELLED)?;
                    let who = WindowCall { thing, proof: &pass, call, started };
                    host.ok_or(GONE)?
                        .ready_for(who, server, Some(grant))
                        .await
                        .map_err(|no| no.words)?
                        .access
                        .ok_or_else(|| Fault::SignIn.words())
                })
            });
            let client = Client::opening(&ready, Some(renew)).await.map_err(|why| {
                self.look_at_server(server);
                Error::No(failed(why.words()))
            })?;
            if client.tools != ready.tools {
                self.checked(&it, Ok(&client))?;
            }
            Ok::<_, Error>((client, PathBuf::from(ready.folder)))
        };
        let check = |w: &Write| {
            self.service_turn(w, who)?;
            let owner = service_owner(w, thing)?;
            if !self.passes.current(proof, server, &slot) || !permitted(w, &owner, server, reads)? {
                return tools::refuse(NoCode::Forbidden, OFF);
            }
            if let Some((_, folder)) = slot.local.get()
                && *folder != tools::works_in(self, w, &owner)?
            {
                return tools::refuse(NoCode::Forbidden, CHANGED);
            }
            Ok(())
        };
        let call = async {
            let (client, _) = slot.local.get_or_try_init(open).await?;
            let mut now = client.tools.iter().filter(|t| t["name"] == name);
            if now.next() != Some(&old) || now.next().is_some() {
                self.passes.lost(proof, server, &slot);
                self.look_at_server(server);
                return tools::refuse(NoCode::Invalid, CHANGED);
            }
            // Put the receipt on disk before the request can leave. A lost answer must not cause a second write.
            self.write(Keep::Disk, |w| {
                if w.item(ItemId(id))?.is_some() {
                    return tools::refuse(NoCode::Failed, AGAIN_CALL);
                }
                check(w)?;
                let me = self.me(w, thing)?;
                foreign::comes(w, thing, service)?;
                tools::did_as(w, &me, ItemId(id), What::Asked, None, &format!("{service} for {}", tools::plain(name)))
            })?;
            match client.call(name, &given).await {
                Ok(answer) => Ok(answer),
                Err(Fault::Lost(why)) => {
                    self.passes.lost(proof, server, &slot);
                    self.look_at_server(server);
                    tools::refuse(
                        NoCode::Failed,
                        format!(
                            "The server is lost. {why} It is not known whether this was done. Please look before you try again."
                        ),
                    )
                }
                Err(why) => {
                    if matches!(why, Fault::SignIn) {
                        self.passes.lost(proof, server, &slot);
                        self.look_at_server(server);
                    }
                    tools::refuse(NoCode::Failed, why.words())
                }
            }
        };
        self.unless(CALL.scope((id, who.started), call), || self.write(Keep::Soon, |w| check(w))).await
    }

    /// What comes of a call. With each change it is looked whether it may still go on.
    pub(super) async fn unless<T>(
        &self,
        call: impl Future<Output = Result<T>>,
        may: impl Fn() -> Result<()>,
    ) -> Result<T> {
        tokio::select! {
            biased;
            why = self.once(|| may().err()) => Err(why),
            came = call => came,
        }
    }
}

/// The service here that has something that fits these words better than all that is offered, and whose switch keeps it
/// back. Not where nobody could turn that switch now.
fn keeps_back(w: &Write, thing: ThingId, query: &[&str], most: usize) -> Result<Option<String>> {
    let across::Scope { workspace, reads, .. } = across::scope(w, thing)?;
    let mut best = (most, None);
    for it in w.servers()?.into_iter().filter(|it| !reads && !it.writes && enabled(it, workspace)) {
        if it.fixed_reads() {
            continue;
        }
        let name = it.name.to_lowercase();
        for tool in w.kept::<Vec<Value>>(TOOLS, it.id.0)?.unwrap_or_default().iter().filter(|t| !allowed(t, true)) {
            let fits = matches(query, &name, tool).iter().filter(|&&s| s > 0.0).count();
            if fits > best.0 {
                best = (fits, Some(it.name.clone()));
            }
        }
    }
    Ok(best.1)
}

/// `reads`: the tool changes nothing.
fn permitted(w: &Write, owner: &Thing, server: ServerId, reads: bool) -> Result<bool> {
    let Some(it) = w.server(server)? else { return Ok(false) };
    Ok(may(w, owner, &it)? && (reads || !(it.only_reads() || health::reads(w, owner.id)?)))
}

/// What an agent tells the person when it needs more than to read.
fn held(service: &str) -> String {
    format!("Agents only read in {service}. The person can let them change things there, in Connections.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_short_name_can_belong_to_two_different_connected_choices() {
        let tool = |name: &str, read: bool| json!({"name":name,"annotations":{"readOnlyHint":read}});
        let mut sets = [across::Set {
            service: nova_model::servers::Offered {
                id: ServerId::new(),
                name: "shop".into(),
                tools: vec![tool("note.save", true)],
            },
            from: None,
        }];
        let reads = direct(&sets);
        sets[0].service.tools.insert(0, tool("note-save", false));
        let all = direct(&sets);
        assert_eq!(reads[0].definition["name"], all[0].definition["name"]);
        assert_ne!(reads[0].choice, all[0].choice);
        assert_eq!(reads[0].choice, all[1].choice);
        let name = all[0].definition["name"].as_str().unwrap();
        assert!(!nova_model::Tool::Other(format!("nova {name}")).can_hold(""));
        assert!(nova_model::Tool::Other(format!("nova use_tool {}", reads[0].choice)).can_hold("note.save"));
    }

    #[test]
    fn short_list_counts_wire_bytes_and_keeps_a_choice_for_each_cut_name() {
        let tool = |tail: char| json!({"name":format!("{}{}", "x".repeat(70), tail),"description":"","inputSchema":{"type":"object"}});
        let mut sets = [across::Set {
            service: nova_model::servers::Offered {
                id: ServerId::new(),
                name: "orchard".into(),
                tools: vec![tool('a'), tool('b'), tool('c')],
            },
            from: None,
        }];
        let shown = direct(&sets);
        assert_eq!(shown.len(), 3);
        for (i, it) in shown.iter().enumerate() {
            let suffix = ["", "-2", "-3"][i];
            let prefix = "mcp__nova__orchard__";
            assert_eq!(
                it.definition["name"],
                format!("orchard__{}{suffix}", "x".repeat(64 - prefix.len() - suffix.len()))
            );
            assert_eq!(it.choice, sets[0].key(&sets[0].service.tools[i]));
        }
        assert_ne!(shown[0].choice, shown[1].choice);
        let wire = |list: &[DirectTool]| {
            let mut tools = vec![json!({"name":"find_tool"})];
            let start = json!(tools).to_string().len();
            tools.extend(list.iter().map(|item| item.definition.clone()));
            json!(tools).to_string().len() - start
        };
        let room = 8192 - wire(&shown);
        let mut words = "é".repeat(room / 2);
        if room % 2 == 1 {
            words.push('a');
        }
        sets[0].service.tools[0]["description"] = words.clone().into();
        assert_eq!(wire(&direct(&sets)), 8192);
        words.push('a');
        sets[0].service.tools[0]["description"] = words.into();
        assert!(direct(&sets).is_empty());
    }
}
