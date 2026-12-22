//! Exchange introductions and removals only with paired computers.
use super::*;
use futures_util::StreamExt;

impl Saved {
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
        let peers = self.computers();
        let result = self.forget(key);
        futures_util::stream::iter(peers)
            .for_each_concurrent(4, |peer| {
                let leave = peer.key == key || peer.via.iter().any(|k| k == key);
                self.exchange(peer, leave)
            })
            .await;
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
    pub(crate) fn merge(self: &Arc<Self>, from: &str, roster: Value) -> R<()> {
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
                if s.saved
                    .devices
                    .iter()
                    .any(|d| d.key == key && d.binding != binding && d.via.is_empty())
                {
                    continue;
                }
                s.saved.retired.insert(key.clone(), binding);
                s.revoke(&key);
                changed = true;
            }
            if changed {
                self.persist_revocation(s)?;
            }
            if !s.saved.devices.iter().any(|d| d.key == from) {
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
        Ok(())
    }

    pub(super) async fn refresh(self: &Arc<Self>) {
        futures_util::stream::iter(self.computers())
            .for_each_concurrent(4, |peer| self.exchange(peer, false))
            .await;
    }

    async fn exchange(self: &Arc<Self>, peer: Device, leave: bool) {
        let Some(ep) = self.endpoint() else { return };
        let Some(id) = seq_remote::ticket::unhex::<32>(&peer.key)
            .and_then(|b| seq_remote::iroh::EndpointId::from_bytes(&b).ok())
        else {
            return;
        };
        let addr =
            crate::computers::address(id, peer.relay.as_deref().and_then(|r| r.parse().ok()));
        let hello = Hello {
            v: VERSION,
            role: Role::Computer,
            sync: true,
            leave: leave.then(|| peer.binding.clone()),
            ..Default::default()
        };
        let Ok(Ok(mut link)) =
            timeout(Duration::from_secs(4), seq_remote::dial(&ep, addr, &hello)).await
        else {
            return;
        };
        if !leave && link.welcome.removed.as_ref() == Some(&peer.binding) {
            self.withdraw(&peer.key, &peer.binding);
        } else if !leave {
            if let Some(roster) = link.welcome.roster.take() {
                if self.merge(&peer.key, roster).is_ok() {
                    let bytes = self.roster(Role::Computer).to_string();
                    let _ = timeout(HANDSHAKE, async {
                        write(&mut link.send, bytes.as_bytes()).await?;
                        read(&mut link.recv, 16).await
                    })
                    .await;
                }
            }
        }
        link.conn.close(0u32.into(), b"synced");
    }

    fn withdraw(self: &Arc<Self>, key: &str, binding: &str) {
        let _ = self.forget_if(key, Some(binding));
    }

    pub(super) fn exchange_reply(self: &Arc<Self>, key: &str, hello: &Hello) -> Welcome {
        if hello.v != VERSION || hello.role != Role::Computer || hello.pair.is_some() {
            return Welcome::refuse(ELSEWHERE);
        }
        if let Some(binding) = &hello.leave {
            self.withdraw(key, binding);
        }
        self.with(|s| {
            let removed = s.saved.retired.get(key).cloned();
            if !s.saved.on
                || (removed.is_none()
                    && !s
                        .saved
                        .devices
                        .iter()
                        .any(|d| d.key == key && d.role == Role::Computer))
            {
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
