//! A workspace that others see, while its sessions come, go, are deleted and written in, guests come and are let go, and the
//! engine starts again. Beside it a small list of who may know which word: a guest has never heard another one, and
//! whatever a guest opens has exactly those that are for them, none too many and none too few.
//!
//! Another one: `NOVA_SEED=7 cargo nextest run -p nova-host -E 'test(/^rooms_spaces::/)'`, longer with `NOVA_STEPS`.
#![allow(clippy::unwrap_used)]

use crate::{house, rooms_storm::Luck};

use house::*;
use nova_model::{
    rooms::{DoRoom, May, See},
    *,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

struct Session {
    id: ThingId,
    shared: bool,
    words: Vec<String>,
}

struct Visitor {
    id: PersonId,
    see: See,
    seat: Seat,
    /// Every word that was ever for them.
    may: BTreeSet<String>,
    /// How many words of a session were there before it was for them. What is not in it is hidden.
    from: HashMap<ThingId, usize>,
    /// The sessions that they ever had.
    had: BTreeSet<ThingId>,
}

impl Visitor {
    fn gets(&mut self, it: &Session) {
        let from = if self.see == See::All { 0 } else { it.words.len() };
        self.may.extend(it.words[from..].iter().cloned());
        self.from.insert(it.id, from);
        self.had.insert(it.id);
    }

    /// Until everything that was on its way is here.
    async fn settles(&mut self) {
        let id = uuid::Uuid::now_v7().as_u128() as u64;
        self.seat.up(&Up::Get {
            id,
            get: Get::Older { thing: ThingId(uuid::Uuid::nil()), before: 0, count: 0, light: false },
        });
        while !matches!(self.seat.hear().await.unwrap(), Down::Got { id: got, .. } if got == id) {}
    }

    /// Nothing that came says a word, a name or a session that is not theirs.
    fn heard_nothing_else(&mut self, all: &[ThingId]) {
        for down in self.seat.heard.drain(..) {
            // The id in it is the one that they asked for.
            if matches!(down, Down::NotOpen { .. }) {
                continue;
            }
            let line = serde_json::to_string(&down).unwrap();
            for word in words_in(&line) {
                assert!(self.may.contains(&word), "{word} was not for them: {line}");
            }
            for id in all.iter().filter(|id| !self.had.contains(id)) {
                assert!(!line.contains(&id.to_string()), "a hidden session is named: {line}");
            }
            assert!(!line.contains("Elsewhere") && !line.contains("Secret project"), "{line}");
        }
    }

    /// What the talk of this session has for them, read as a window does: the last part, then what is before.
    async fn reads(&mut self, thing: ThingId) -> Option<Vec<String>> {
        self.seat.heard.clear();
        self.seat.up(&Up::Open { thing, since: None, last: 7 });
        self.settles().await;
        if self
            .seat
            .heard
            .iter()
            .any(|d| matches!(d, Down::NotOpen { thing: of, no } if *of == thing && no.code == NoCode::Forbidden))
        {
            return None;
        }
        let mut found = BTreeMap::new();
        for down in &self.seat.heard {
            if let Down::Items { thing: of, items, .. } = down
                && *of == thing
            {
                found.extend(items.iter().map(|i| (i.n, words_in(&serde_json::to_string(i).unwrap()))));
            }
        }
        // What still waits stands apart from the last part, so there can be a hole before it.
        let hole = |found: &BTreeMap<u64, _>| {
            let mut n = *found.keys().next_back()?;
            while found.contains_key(&(n - 1)) {
                n -= 1;
            }
            Some(n).filter(|n| *n > 1)
        };
        while let Some(before) = hole(&found) {
            let id = uuid::Uuid::now_v7().as_u128() as u64;
            self.seat.up(&Up::Get { id, get: Get::Older { thing, before, count: 40, light: false } });
            let items = loop {
                match self.seat.hear().await.unwrap() {
                    Down::Got { id: got, got: Ok(Got::Older { items, .. }) } if got == id => break items,
                    Down::Got { id: got, got: other } if got == id => panic!("{other:?}"),
                    _ => {}
                }
            };
            assert!(!items.is_empty(), "nothing before {before}, and it does not begin at 1");
            found.extend(items.iter().map(|i| (i.n, words_in(&serde_json::to_string(i).unwrap()))));
        }
        self.seat.up(&Up::Close { thing });
        Some(found.into_values().flatten().collect())
    }
}

/// Each word is a "w" and nine digits, and is said once.
fn words_in(line: &str) -> Vec<String> {
    let is = |s: &str| s.len() == 10 && s.starts_with('w') && s[1..].bytes().all(|b| b.is_ascii_digit());
    line.split(|c: char| !c.is_ascii_alphanumeric()).filter(|s| is(s)).map(String::from).collect()
}

async fn storm(salt: u64) {
    let set = |name: &str, or: u64| std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(or);
    let seed = set("NOVA_SEED", 1) * 1_000 + salt;
    println!("NOVA_SEED {seed}");
    let mut luck = Luck(seed);
    let (mut house, mut owner) = House::new().await;
    let (shared, other) = (house.space, WorkspaceId::new());
    let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
    owner.does(Act::MakeWorkspace { id: other, name: "Elsewhere".into(), folder: None }).await;
    let mut all = vec![Session { id: house.thread, shared: true, words: vec![] }];
    let (mut ids, mut visitors, mut count) = (vec![house.thread], Vec::<Visitor>::new(), 0u32);
    let (mut said, mut read, mut refused, mut again) = (0, 0, 0, 0);
    for step in 0..set("NOVA_STEPS", 2_500) {
        let at = luck.to(all.len().max(1));
        match luck.to(100) {
            0..=9 if all.len() < 6 => {
                let it = Session { id: ThingId::new(), shared: luck.to(2) == 0, words: vec![] };
                let workspace = if it.shared { shared } else { other };
                owner
                    .does(Act::Make { id: it.id, workspace, kind: Kind::Thread { pick: pick.clone() }, name: None })
                    .await;
                visitors.iter_mut().filter(|_| it.shared).for_each(|v| v.gets(&it));
                ids.push(it.id);
                all.push(it);
            }
            10..=24 if !all.is_empty() => {
                let it = &mut all[at];
                it.shared ^= true;
                owner.does(Act::Move { id: it.id, workspace: if it.shared { shared } else { other } }).await;
                for v in &mut visitors {
                    if it.shared {
                        v.gets(it);
                    } else {
                        v.from.remove(&it.id);
                    }
                }
            }
            25..=29 if !all.is_empty() => {
                let settled = luck.to(2) == 0;
                owner.does(Act::Settle { id: all[at].id, settled, at: None }).await;
            }
            30..=33 if all.len() > 1 => {
                let it = all.remove(at);
                owner.does(Act::Delete { id: it.id }).await;
                for v in &mut visitors {
                    v.from.remove(&it.id);
                }
            }
            34..=39 if visitors.len() < 3 && all.iter().any(|it| it.shared) => {
                let (id, see) = (PersonId::new(), if luck.to(2) == 0 { See::All } else { See::FromNow });
                let thing = all.iter().find(|it| it.shared).unwrap().id;
                owner.does(Act::Room(DoRoom::Invite { workspace: true, thing, guest: id, may: May::Write, see })).await;
                let seat = house.enters_by(id, 1 << 20).await;
                let mut v = Visitor { id, see, seat, may: BTreeSet::new(), from: HashMap::new(), had: BTreeSet::new() };
                all.iter().filter(|it| it.shared).for_each(|it| v.gets(it));
                v.settles().await;
                visitors.push(v);
            }
            40..=41 if !visitors.is_empty() => {
                let mut v = visitors.remove(luck.to(visitors.len()));
                owner.does(Act::Room(DoRoom::End { guest: v.id })).await;
                while v.seat.hear().await.is_ok() {}
                v.heard_nothing_else(&ids);
            }
            42 if luck.to(4) == 0 => {
                house.host.end();
                (house.door, house.host) = start(house.folder.path());
                owner = here(house.folder.path()).await;
                for v in &mut visitors {
                    v.seat = house.enters_by(v.id, 1 << 20).await;
                    v.settles().await;
                    let mut rows = BTreeSet::new();
                    for down in &v.seat.heard {
                        if let Down::Rows { rows: some, .. } = down {
                            rows.extend(
                                some.iter().filter_map(|r| if let Row::Thing(t) = r { Some(t.id) } else { None }),
                            );
                        }
                    }
                    assert_eq!(rows, v.from.keys().copied().collect(), "the list after a start, step {step}");
                }
                again += 1;
            }
            // Somebody says something: the owner anywhere, a guest where they may, and where they may not. "called": the
            // pretend agent has no answer to it, which would say the word once more.
            43..=79 if !all.is_empty() => {
                count += 1;
                let (it, word) = (&mut all[at], format!("w{count:09}"));
                let by = luck.to(visitors.len() + 2);
                let outcome = match visitors.get_mut(by) {
                    Some(v) => {
                        let outcome = v.seat.says(it.id, &format!("called {word}")).await;
                        if !it.shared {
                            assert!(matches!(&outcome, Outcome::No(no) if no.code == NoCode::Forbidden), "{outcome:?}");
                            refused += 1;
                            continue;
                        }
                        outcome
                    }
                    None => owner.says(it.id, &format!("called {word}")).await,
                };
                assert_eq!(outcome, Outcome::Ok, "step {step}");
                // Alone with the owner an agent answers. Who comes in the middle of that is another test.
                if !visitors.iter().any(|v| v.from.contains_key(&it.id)) {
                    let rests = |d: &Down| match d {
                        Down::Rows { rows, .. } => rows.iter().rev().find_map(|r| match r {
                            Row::Thing(t) if t.id == it.id => Some(!t.busy()),
                            _ => None,
                        }),
                        _ => None,
                    };
                    owner.until("its answer", |s| s.heard.iter().rev().find_map(rests) == Some(true)).await;
                }
                it.words.push(word.clone());
                for v in visitors.iter_mut().filter(|v| v.from.contains_key(&it.id)) {
                    v.may.insert(word.clone());
                }
                said += 1;
            }
            _ if !visitors.is_empty() => {
                let v = luck.to(visitors.len());
                let v = &mut visitors[v];
                // Also one that was deleted.
                let id = if luck.to(4) == 0 { ids[luck.to(ids.len())] } else { all[at].id };
                let right =
                    v.from.get(&id).map(|from| all.iter().find(|it| it.id == id).unwrap().words[*from..].to_vec());
                let got = v.reads(id).await;
                assert_eq!(got, right, "step {step}, {:?}", v.see);
                read += 1;
            }
            _ => {}
        }
        for v in &mut visitors {
            v.settles().await;
            v.heard_nothing_else(&ids);
        }
        owner.heard.clear();
    }
    println!("{said} words, {read} talks read, {refused} refused, {again} starts");
    assert!(said > 100 && read > 100 && refused > 20 && again > 0, "too little happened");
}

#[tokio::test]
async fn who_is_taken_out_of_an_empty_workspace_is_gone_at_once() {
    let (house, mut owner) = House::new().await;
    let guest = PersonId::new();
    let invite = DoRoom::Invite { workspace: true, thing: house.thread, guest, may: May::Read, see: See::All };
    owner.does(Act::Room(invite)).await;
    let mut seat = house.enters_by(guest, 1 << 20).await;
    seat.until("they are in", |s| s.room().is_some()).await;
    owner.does(Act::Delete { id: house.thread }).await;
    owner.does(Act::Room(DoRoom::End { guest })).await;
    while seat.hear().await.is_ok() {}
}

#[tokio::test]
async fn who_sees_a_workspace_gets_exactly_what_is_in_it_1() {
    storm(1).await;
}

#[tokio::test]
async fn who_sees_a_workspace_gets_exactly_what_is_in_it_2() {
    storm(2).await;
}

#[tokio::test]
async fn who_sees_a_workspace_gets_exactly_what_is_in_it_3() {
    storm(3).await;
}

#[tokio::test]
async fn who_sees_a_workspace_gets_exactly_what_is_in_it_4() {
    storm(4).await;
}
