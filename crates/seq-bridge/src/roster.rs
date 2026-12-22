//! Exchange introductions and removals only with paired computers.
use super::*;
use futures_util::StreamExt;

impl Saved {
    pub(super) fn retire(&mut self, d: &Device) {
        if self.retired.len() >= MAX_RETIRED && !self.retired.contains_key(&d.key) {
            // Prefer a receipt nobody is waiting for. A displaced key must never come back through a stale list.
            if let Some(old) = self
                .retired
                .keys()
                .min_by_key(|k| self.untold.contains_key(*k))
                .cloned()
            {
                self.retired.remove(&old);
                self.direct_only = true;
            }
        }
        self.retired.insert(d.key.clone(), d.binding.clone());
    }

    /// A pairing both people approved replaces everything kept for that key.
    pub(super) fn pair(&mut self, d: Device) {
        self.retired.remove(&d.key);
        self.untold.remove(&d.key);
        self.devices.retain(|old| old.key != d.key);
        self.devices.push(d);
    }

    fn shared(&self) -> Value {
        let mut devices = self.devices.clone();
        for d in &mut devices {
            d.local_name = None;
        }
        json!({"devices":devices,"retired":self.retired})
    }
}

impl Phones {
    pub async fn remove(self: &Arc<Self>, key: &str) -> R<()> {
        let result = self.forget(key);
        self.refresh().await;
        result
    }

    pub(super) fn roster(&self, role: Role) -> Value {
        self.with(|s| {
            if role==Role::Phone {
                return json!({"computers":s.saved.devices.iter().filter(|d|d.role==Role::Computer).map(|d|json!({"host":d.key,"relay":d.relay,"name":d.name})).collect::<Vec<_>>()});
            }
            s.saved.shared()
        })
    }

    // Only an authenticated, still-paired computer can supply a list. Keep the path through
    // the sender even if it claims that someone else introduced the device.
    pub(crate) fn merge(self: &Arc<Self>, from: &str, roster: Value) -> R<bool> {
        let mut accepted = true;
        let incoming: Saved = serde_json::from_value(roster).map_err(e)?;
        let own = self.address().ok_or(ELSEWHERE)?;
        let changed = self.with(|s| -> R<bool> {
            if !s.saved.on {
                return Err(ELSEWHERE.into());
            }
            let source = s
                .saved
                .devices
                .iter()
                .find(|d| d.key == from && d.role == Role::Computer)
                .cloned()
                .ok_or(ELSEWHERE)?;
            if incoming.devices.len() > MAX_DEVICES || incoming.retired.len() > 512 {
                return Err(ELSEWHERE.into());
            }
            let mut changed = false;
            for (key, binding) in incoming.retired {
                if key == own
                    || key == from
                    || seq_remote::ticket::unhex::<32>(&key).is_none()
                    || seq_remote::ticket::unhex::<32>(&binding).is_none()
                {
                    continue;
                }
                if s.saved.retired.contains_key(&key) {
                    continue;
                }
                match s.saved.devices.iter().find(|d| d.key == key) {
                    Some(d) if d.binding != binding && d.via.is_empty() => continue,
                    // One that is here goes whatever else the list holds.
                    Some(_) => {}
                    None if s.saved.retired.len() >= MAX_RETIRED => {
                        accepted = false;
                        continue;
                    }
                    None => {
                        s.saved.retired.insert(key.clone(), binding);
                    }
                }
                s.revoke(&key);
                changed = true;
            }
            if changed {
                self.persist_revocation(s)?;
            }
            if s.saved.direct_only || !s.saved.devices.iter().any(|d| d.key == from) {
                return Ok(changed);
            }
            let mut added = Vec::new();
            for mut d in incoming.devices {
                if d.key == own
                    || d.key == from
                    || s.saved.retired.contains_key(&d.key)
                    || s.saved
                        .devices
                        .iter()
                        .chain(&added)
                        .any(|existing: &Device| existing.key == d.key)
                    || s.saved.devices.len() + added.len() >= MAX_DEVICES
                {
                    continue;
                }
                if d.via.len() >= MAX_DEVICES
                    || d.via
                        .iter()
                        .any(|k| k == &own || s.saved.retired.contains_key(k))
                    || seq_remote::ticket::unhex::<32>(&d.key)
                        .and_then(|b| seq_remote::iroh::EndpointId::from_bytes(&b).ok())
                        .is_none()
                    || seq_remote::ticket::unhex::<32>(&d.binding).is_none()
                {
                    continue;
                }
                let mut path = source.via.clone();
                path.push(from.into());
                path.append(&mut d.via);
                if path.len() > MAX_DEVICES
                    || path
                        .iter()
                        .any(|k| seq_remote::ticket::unhex::<32>(k).is_none())
                {
                    continue;
                }
                d.via = path;
                d.name = crate::computers::named(&d.name);
                d.local_name = None;
                d.relay = None;
                d.seen_ms = 0;
                d.added_ms = now_ms();
                added.push(d);
            }
            if !added.is_empty() {
                self.save(s, |saved| saved.devices.extend(added))?;
                changed = true;
            }
            Ok(changed)
        })?;
        if changed {
            (self.emit)();
        }
        Ok(accepted)
    }

    pub(super) fn check_start(self: &Arc<Self>, done: tokio::sync::watch::Sender<()>) {
        let this = self.clone();
        tokio::spawn(async move {
            this.refresh().await;
            drop(done);
        });
    }

    pub(super) async fn ready(&self) {
        if let Some(mut check) = self.with(|s| s.checking.clone()) {
            let _ = check.changed().await;
        }
    }

    pub(super) fn wake(self: &Arc<Self>) {
        let (done, check) = tokio::sync::watch::channel(());
        self.with(|s| s.checking = Some(check));
        self.check_start(done);
        if let Some(c) = self.outbound.get().and_then(std::sync::Weak::upgrade) {
            c.recheck();
        }
    }

    pub(super) fn background(self: &Arc<Self>) {
        let this = self.clone();
        tokio::spawn(async move {
            let Ok(_guard) = this.syncing.try_lock() else {
                return;
            };
            this.refresh().await;
        });
    }

    pub(crate) async fn refresh(self: &Arc<Self>) {
        let (peers, generation) = self.with(|s| {
            let mut peers = Vec::new();
            for d in s.saved.devices.iter().filter(|d| d.role == Role::Computer) {
                peers.push((d.key.clone(), d.binding.clone(), d.relay.clone(), false));
            }
            for (key, told) in &s.saved.untold {
                if let Some(binding) = &told.leave {
                    peers.push((key.clone(), binding.clone(), None, true));
                }
            }
            (peers, s.generation)
        });
        let all = futures_util::stream::iter(peers)
            .for_each_concurrent(None, |(key, binding, relay, leave)| {
                self.exchange(key, binding, relay, leave, generation)
            });
        let _ = timeout(Duration::from_secs(4), all).await;
    }

    async fn exchange(
        self: &Arc<Self>,
        key: String,
        binding: String,
        relay: Option<String>,
        leave: bool,
        generation: u64,
    ) {
        let Some(ep) = self.endpoint() else { return };
        let Some(id) = seq_remote::ticket::unhex::<32>(&key)
            .and_then(|b| seq_remote::iroh::EndpointId::from_bytes(&b).ok())
        else {
            return;
        };
        let addr = crate::computers::address(id, relay.as_deref().and_then(|r| r.parse().ok()));
        let hello = Hello {
            v: VERSION,
            role: Role::Computer,
            sync: true,
            leave: leave.then(|| binding.clone()),
            ..Default::default()
        };
        let Ok(mut link) = seq_remote::dial(&ep, addr, &hello).await else {
            return;
        };
        let known = self
            .with(|s| (s.saved.devices.iter().find(|d| d.key == key)).map(|d| d.binding.clone()));
        let mut confirmed = false;
        if link.welcome.removed.as_ref() == Some(&binding) {
            // After a cancelled second link that computer may have nothing left of the first one either.
            if let Some(saved) = known {
                self.withdraw(&key, &saved);
            }
            confirmed = true;
        } else if leave {
            // A second link was cancelled before it was allowed. The first one still stands on both.
            confirmed = known.is_some();
        } else {
            if let Some(roster) = link.welcome.roster.take() {
                if self.merge(&key, roster).is_ok() {
                    let bytes = self.roster(Role::Computer).to_string();
                    confirmed = write(&mut link.send, bytes.as_bytes()).await.is_ok()
                        && matches!(read(&mut link.recv,16).await,Ok(Some(b)) if b==b"ok");
                }
            }
        }
        if confirmed
            && self.with(|s| {
                (s.saved.untold.get(&key)).is_some_and(|told| match &told.leave {
                    Some(said) => leave && *said == binding,
                    // A removal since then is news it has not had.
                    None => !leave && s.generation == generation,
                }) && self
                    .save(s, |saved| {
                        saved.untold.remove(&key);
                    })
                    .is_ok()
            })
        {
            (self.emit)();
        }
        link.conn.close(0u32.into(), b"synced");
    }

    pub(crate) fn withdraw(self: &Arc<Self>, key: &str, binding: &str) {
        let _ = self.forget_if(key, Some(binding));
    }

    /// A pairing this computer gave up may be saved on the other one. Take it back there, now or once it answers.
    pub(crate) async fn leave(self: &Arc<Self>, to: Offer) {
        let Offer {
            key,
            name,
            relay,
            binding,
        } = to;
        let generation = self.with(|s| {
            let told = Untold {
                name,
                leave: Some(binding.clone()),
            };
            let _ = self.save(s, |saved| {
                saved.untold.insert(key.clone(), told);
            });
            s.generation
        });
        let told = self.exchange(key, binding, relay, true, generation);
        let _ = timeout(Duration::from_secs(4), told).await;
        (self.emit)();
    }

    pub(super) fn exchange_reply(self: &Arc<Self>, key: &str, hello: &Hello) -> Welcome {
        if hello.v != VERSION || hello.role != Role::Computer || hello.pair.is_some() {
            return Welcome::refuse(ELSEWHERE);
        }
        if let Some(binding) = &hello.leave {
            if let Some(c) = self.outbound.get().and_then(std::sync::Weak::upgrade) {
                c.ended(key, binding);
            }
            self.with(|s| s.pending.take_if(|p| p.key == key && p.binding == *binding));
            self.withdraw(key, binding);
        }
        self.with(|s| {
            let role = (s.saved.devices.iter().find(|d| d.key == key)).map(|d| d.role);
            let removed = match &hello.leave {
                // Nothing is saved here for it, so nothing is left to take back, whether or not access is on.
                Some(binding) if role.is_none() => Some(binding.clone()),
                _ if s.saved.on => s.saved.retired.get(key).cloned(),
                _ => None,
            };
            let linked = s.saved.on && role == Some(Role::Computer);
            if s.dirty || (removed.is_none() && !linked) {
                return Welcome::refuse(ELSEWHERE);
            }
            Welcome {
                v: VERSION,
                role: Role::Computer,
                roster: removed.is_none().then(|| s.saved.shared()),
                removed,
                ..Default::default()
            }
        })
    }
}
