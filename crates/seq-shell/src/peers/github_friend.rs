//! Friends by GitHub name, with no server of ours. A person signed in to GitHub (Settings > Profile) has one of their
//! computers keep one PUBLIC gist holding [`FILE`]: that computer's public peer key, the person's name and a friend code
//! that only asks. Never a token, never a list of their computers. Adding "@login" reads that user's public gists,
//! finds the file, previews its code and checks that the code's maker is the key the file names, then sends the friend
//! request a typed friend code sends: it waits for their yes like any other.
//!
//! "Friends can find me by my GitHub name" is on by default and is the person's, not one computer's: their computers
//! agree on it through the account's secret list (`github_link::Board::findable`). Off, the public gist is deleted and
//! its code revoked.
use super::commands::Peers;
use super::github_link::{gist_id_ok, ok_json, Findable, GhApi, Gist};
use super::machine::{Machine, R};
use seq_peer::code::{Code, CodeKind};
use seq_peer::codes::{CodeState, MAX_TTL_MS, MAX_USES};
use seq_peer::id::KeyId;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The public gist file a person can be found by.
pub const FILE: &str = "sequence-friend.json";
/// The public gist's description, shown on the person's GitHub profile.
pub const DESCRIPTION: &str = "Friends can find me in Sequence by my GitHub name.";
/// A card whose code ends sooner than this is written again with a new code.
const RENEW_MS: i64 = 24 * 60 * 60 * 1000;
/// A round that could not reach GitHub, or could not make a code yet, waits this long before trying again.
const RETRY_MS: i64 = 5 * 60 * 1000;

/// What the public gist holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// The computer's public peer key (hex), which the code's maker must be.
    pub key: String,
    pub name: String,
    /// A friend code: anyone who reads it can ask, and every ask waits for a yes.
    pub code: String,
    pub expires_at: i64,
}

impl Card {
    /// A card as read from GitHub, kept only when it is whole and its code is a live friend code.
    fn checked(self, now: i64) -> Option<Card> {
        let code_ok = Code::parse(&self.code).is_ok_and(|c| c.kind() == CodeKind::Friend);
        (KeyId::from_hex(&self.key).is_some()
            && super::views::plain_line(&self.name, 80)
            && code_ok
            && self.expires_at > now)
            .then_some(self)
    }
}

/// The one line Add friend says when "@login" has no card.
pub fn not_on(login: &str) -> String {
    format!("@{login} has not turned this on")
}

/// The line when a card's code turns out to be someone else's.
pub fn not_theirs(login: &str) -> String {
    format!("@{login}'s card did not check out")
}

/// "@login" as typed, as a GitHub login: letters, digits and single dashes, 39 at most.
pub fn login_of(typed: &str) -> Option<String> {
    let l = typed.trim().strip_prefix('@')?;
    let ok = (1..=39).contains(&l.len())
        && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !l.starts_with('-')
        && !l.ends_with('-')
        && !l.contains("--");
    ok.then(|| l.to_string())
}

/// Reads `@login`'s card from their public gists (with `token` when signed in, else as anyone). `Ok(None)`: they have
/// not turned it on (no such login, no card, or one that ended or does not read).
pub fn find(api: &dyn GhApi, token: &str, login: &str, now: i64) -> Result<Option<Card>, String> {
    let path = format!("/users/{login}/gists?per_page=100");
    let gists: Vec<Gist> = match api.call("GET", &path, token, None)? {
        (404, _) => return Ok(None),
        (200, body) => serde_json::from_str(&body)
            .map_err(|_| "GitHub answered something Nova could not read.".to_string())?,
        (code, _) => return Err(format!("GitHub answered {code}.")),
    };
    let Some(g) =
        (gists.iter()).find(|g| g.public && gist_id_ok(&g.id) && g.files.contains_key(FILE))
    else {
        return Ok(None);
    };
    Ok(read_card(api, token, &g.id)?.and_then(|c| c.checked(now)))
}

fn read_card(api: &dyn GhApi, token: &str, id: &str) -> Result<Option<Card>, String> {
    let full: Gist = ok_json(api.call("GET", &format!("/gists/{id}"), token, None))?;
    Ok((full.files.get(FILE))
        .and_then(|f| f.content.as_deref())
        .and_then(|c| serde_json::from_str::<Card>(c).ok()))
}

/// The signed-in person's own public card gist, and what it holds.
fn own(api: &dyn GhApi, token: &str) -> Result<Option<(String, Option<Card>)>, String> {
    let gists: Vec<Gist> = ok_json(api.call("GET", "/gists?per_page=100", token, None))?;
    let Some(g) =
        (gists.iter()).find(|g| g.public && gist_id_ok(&g.id) && g.files.contains_key(FILE))
    else {
        return Ok(None);
    };
    Ok(Some((g.id.clone(), read_card(api, token, &g.id)?)))
}

fn write(api: &dyn GhApi, token: &str, gist: Option<&str>, card: &Card) -> Result<(), String> {
    let content = serde_json::to_string_pretty(card).map_err(|e| e.to_string())?;
    let files = json!({ FILE: { "content": content } });
    let _: Value = match gist {
        Some(id) => ok_json(api.call(
            "PATCH",
            &format!("/gists/{id}"),
            token,
            Some(&json!({ "files": files })),
        ))?,
        None => {
            let body = json!({ "description": DESCRIPTION, "public": true, "files": files });
            ok_json(api.call("POST", "/gists", token, Some(&body)))?
        }
    };
    Ok(())
}

fn delete(api: &dyn GhApi, token: &str, id: &str) -> Result<(), String> {
    match api.call("DELETE", &format!("/gists/{id}"), token, None)? {
        (204 | 404, _) => Ok(()),
        (401, _) => Err(super::github_link::SIGNED_OUT.into()),
        (code, _) => Err(format!("GitHub answered {code}.")),
    }
}

const FINDABLE: &str = "github_findable";

impl Machine {
    /// "Friends can find me by my GitHub name" on this computer and when it was set (on, at 0, until set).
    /// One that does not read is never "on": it is set aside and reads as off, set at 0, so any computer's choice wins.
    pub fn github_findable(&mut self) -> R<Findable> {
        if self.db.get::<Findable>(FINDABLE).is_err() {
            super::github_link::kept::<Option<Findable>>(self, FINDABLE)?;
            self.set_github_findable(Findable { on: false, at: 0 })?;
        }
        Ok((self.db.get(FINDABLE)?).unwrap_or(Findable { on: true, at: 0 }))
    }

    /// Sets it here; the account's list carries it to the person's other computers (`github_link`).
    pub fn set_github_findable(&mut self, f: Findable) -> R<()> {
        self.save(FINDABLE, &f)
    }

    fn code_open(&self, id: &str) -> bool {
        (self.book.code(id))
            .is_some_and(|c| matches!(c.state, CodeState::Open | CodeState::Pending { .. }))
    }
}

/// The card this computer wrote, with its code's id; or the one another of the person's computers holds (`code: None`).
struct Live {
    code: Option<String>,
    card: Card,
}

/// This computer's side of the public card, kept between rounds. It calls GitHub only when something changes: the
/// first round, a code that ends within a day or was used up, a new name, or the switch.
#[derive(Default)]
pub struct Publisher {
    live: Option<Live>,
    /// Off, and the card is gone.
    gone: bool,
    /// Not before this time.
    next: i64,
}

impl Publisher {
    /// One round with the person's `token`. Each hold of the machine is short; GitHub is called between them.
    pub fn step(
        &mut self,
        p: &Peers,
        api: &dyn GhApi,
        token: &str,
        now: i64,
    ) -> Result<(), String> {
        if now < self.next {
            return Ok(());
        }
        let r = self.round(p, api, token, now);
        if r.is_err() {
            self.next = now + RETRY_MS;
        }
        r
    }

    fn round(&mut self, p: &Peers, api: &dyn GhApi, token: &str, now: i64) -> Result<(), String> {
        let (on, key, name, open) = p.with_quiet(|m| {
            let open = (self.live.as_ref().and_then(|l| l.code.as_deref()))
                .is_some_and(|id| m.code_open(id));
            Ok((
                m.github_findable()?.on,
                m.key().to_hex(),
                m.me().name.clone(),
                open,
            ))
        })?;
        if !on {
            if let Some(id) = self.live.take().and_then(|l| l.code) {
                p.with_quiet(|m| Ok(m.revoke_invite(&id, now)))?;
            }
            if !self.gone {
                if let Some((id, _)) = own(api, token)? {
                    delete(api, token, &id)?;
                }
                self.gone = true;
            }
            return Ok(());
        }
        self.gone = false;
        let fresh = |c: &Card| c.expires_at > now + RENEW_MS;
        match &self.live {
            Some(l) if l.code.is_some() && open && fresh(&l.card) && l.card.name == name => {
                return Ok(())
            }
            Some(l) if l.code.is_none() && fresh(&l.card) => return Ok(()),
            _ => {}
        }
        let found = own(api, token)?;
        // Another of the person's computers holds a live card: it stays theirs until it is about to end.
        if let Some((_, Some(c))) = &found {
            if c.key != key && fresh(c) && KeyId::from_hex(&c.key).is_some() {
                self.live = Some(Live {
                    code: None,
                    card: c.clone(),
                });
                return Ok(());
            }
        }
        let made = p.with_quiet(|m| {
            m.create_invite_for("friend", None, false, Some(MAX_TTL_MS), MAX_USES, now)
        });
        let v = match made {
            Ok(v) => v,
            Err(e) => {
                self.next = now + RETRY_MS;
                return Err(e);
            }
        };
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let card = Card {
            key,
            name,
            code: s("code"),
            expires_at: v["expires_at"].as_i64().unwrap_or(0),
        };
        if let Err(e) = write(api, token, found.as_ref().map(|f| f.0.as_str()), &card) {
            let id = s("id");
            let _ = p.with_quiet(|m| Ok(m.revoke_invite(&id, now)));
            return Err(e);
        }
        if let Some(old) = self.live.take().and_then(|l| l.code) {
            let _ = p.with_quiet(|m| Ok(m.revoke_invite(&old, now)));
        }
        self.live = Some(Live {
            code: Some(s("id")),
            card,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::commands::PeersApp;
    use super::super::github_link::fake::{person, FakeGitHub, T0};
    use super::super::net::MemNetwork;
    use super::*;
    use std::sync::Arc;

    fn peers(net: &MemNetwork, name: &str) -> Peers {
        Arc::new(PeersApp::on(person(net, name)))
    }

    fn pump(all: &[&Peers], now: i64) {
        for p in all {
            p.with(|m| m.pump(now)).unwrap();
        }
    }

    /// Redeems `code` on `who` as Add friend does: the preview (whose maker must be `key`), then the join.
    fn ask(who: &Peers, maker: &Peers, code: &str, key: &str, now: i64) -> Value {
        who.with(|m| {
            let shown =
                m.redeem_blocking(code, false, now, || maker.with(|x| x.pump(now)).unwrap())?;
            let made = Code::parse(code)
                .ok()
                .and_then(|c| m.offered_by(&c))
                .map(|k| k.to_hex());
            assert_eq!(
                made.as_deref(),
                Some(key),
                "the code's maker is the card's key: {shown}"
            );
            m.redeem_blocking(code, true, now, || maker.with(|x| x.pump(now)).unwrap())
        })
        .unwrap()
    }

    fn friends(p: &Peers) -> Vec<String> {
        let v = p.with(|m| Ok(m.list_friends())).unwrap();
        (v["friends"].as_array().into_iter().flatten())
            .filter_map(|f| f["key"].as_str().map(String::from))
            .collect()
    }

    /// A person signs in, has a profile, and connects with friends through it. Ana is
    /// signed in, so her computer writes one public gist with her key, her name and a friend code (no token, no list
    /// of her computers). Bo types "@ana": the card is found, its code's maker is Ana's key, and the request waits for
    /// her yes; Bo is her friend only after it.
    #[test]
    fn at_login_finds_the_card_and_the_request_waits_for_their_yes() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_ana", "ana")]);
        let (ana, bo) = (peers(&net, "Ana Kim"), peers(&net, "Bo"));
        let mut publ = Publisher::default();
        publ.step(&ana, &gh, "tok_ana", T0).unwrap();
        let gists = gh.gists_of_file("ana", FILE);
        assert_eq!(gists.len(), 1, "one card");
        let (public, text) = &gists[0];
        assert!(*public, "a public gist");
        let card: Card = serde_json::from_str(text).unwrap();
        let ana_key = ana.with(|m| Ok(m.key().to_hex())).unwrap();
        assert_eq!(
            (card.key.as_str(), card.name.as_str()),
            (ana_key.as_str(), "Ana Kim")
        );
        let mut fields: Vec<String> = serde_json::from_str::<Value>(text)
            .unwrap()
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        fields.sort();
        assert_eq!(
            fields,
            ["code", "expires_at", "key", "name"],
            "only the key, the name and the code that asks"
        );
        assert!(!text.contains("tok_"), "no token");
        // Bo is not signed in: the read is anyone's.
        let found = find(&gh, "", "ana", T0).unwrap().expect("found");
        assert_eq!(found, card);
        let r = ask(&bo, &ana, &found.code, &ana_key, T0);
        assert_eq!(r["reply"], "pending", "{r}");
        pump(&[&ana, &bo], T0);
        let bo_key = bo.with(|m| Ok(m.key().to_hex())).unwrap();
        assert!(
            !friends(&ana).contains(&bo_key) && !friends(&bo).contains(&ana_key),
            "no friend before the yes"
        );
        let req = ana.with(|m| Ok(m.book.pending()[0].id.clone())).unwrap();
        ana.with(|m| m.approve_join_as(&req, true, None, T0))
            .unwrap();
        for _ in 0..20 {
            pump(&[&ana, &bo], T0);
        }
        assert!(friends(&ana).contains(&bo_key), "friends after her yes");
        // A second round with nothing changed calls GitHub for nothing.
        let before = gh.calls.lock().unwrap().len();
        publ.step(&ana, &gh, "tok_ana", T0 + 60_000).unwrap();
        assert_eq!(gh.calls.lock().unwrap().len(), before, "nothing to write");
    }

    /// Not found: no such login, no card, a card that ended, a card that does not read; each is one plain line. A
    /// typed login is a GitHub login or nothing reaches GitHub.
    #[test]
    fn not_found_says_one_line_and_bad_logins_never_reach_github() {
        let gh = FakeGitHub::new(&[("tok_ana", "ana")]);
        assert_eq!(find(&gh, "", "nobody", T0).unwrap(), None, "no such login");
        assert_eq!(find(&gh, "", "ana", T0).unwrap(), None, "no card");
        gh.put_public("ana", "notes.md", "hello");
        assert_eq!(
            find(&gh, "", "ana", T0).unwrap(),
            None,
            "other gists are not a card"
        );
        gh.put_public("ana", FILE, "not json");
        assert_eq!(
            find(&gh, "", "ana", T0).unwrap(),
            None,
            "a card that does not read"
        );
        assert_eq!(not_on("ana"), "@ana has not turned this on");
        for (typed, login) in [
            ("@ana", Some("ana")),
            (" @Ana-Kim ", Some("Ana-Kim")),
            ("ana", None),
            ("@", None),
            ("@-ana", None),
            ("@a--b", None),
            ("@ana/../x", None),
            ("@ana?x=1", None),
        ] {
            assert_eq!(login_of(typed).as_deref(), login, "{typed:?}");
        }
    }

    /// Opted out on any of the person's computers: the account's list carries the choice, the public gist is deleted
    /// and the code revoked, so "@ana" is not found; turned on again, a new card is written.
    #[test]
    fn opted_out_the_card_is_removed_and_its_code_ends() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_ana", "ana")]);
        let (ana, bo) = (peers(&net, "Ana Kim"), peers(&net, "Bo"));
        let mut publ = Publisher::default();
        publ.step(&ana, &gh, "tok_ana", T0).unwrap();
        let code = find(&gh, "", "ana", T0)
            .unwrap()
            .expect("on by default")
            .code;
        ana.with(|m| {
            m.set_github_findable(Findable {
                on: false,
                at: T0 + 1,
            })
        })
        .unwrap();
        publ.step(&ana, &gh, "tok_ana", T0 + 2).unwrap();
        assert!(gh.gists_of_file("ana", FILE).is_empty(), "the gist is gone");
        assert_eq!(find(&gh, "", "ana", T0 + 2).unwrap(), None);
        let r = bo.with(|m| {
            m.redeem_blocking(&code, false, T0 + 2, || {
                ana.with(|x| x.pump(T0 + 2)).unwrap()
            })
        });
        assert!(
            r.as_ref().map_or(true, |v| v["reply"] == "refused"),
            "the old code no longer asks: {r:?}"
        );
        let before = gh.calls.lock().unwrap().len();
        publ.step(&ana, &gh, "tok_ana", T0 + 3).unwrap();
        assert_eq!(
            gh.calls.lock().unwrap().len(),
            before,
            "off and gone: nothing more to do"
        );
        ana.with(|m| {
            m.set_github_findable(Findable {
                on: true,
                at: T0 + 4,
            })
        })
        .unwrap();
        publ.step(&ana, &gh, "tok_ana", T0 + 5).unwrap();
        assert!(
            find(&gh, "", "ana", T0 + 5).unwrap().is_some(),
            "on again: a new card"
        );
    }

    /// A stranger who swaps the card's key for their own, or a card naming one key whose code another key made, never
    /// becomes anyone's friend: the preview's maker is not the card's key, and the join is never sent.
    #[test]
    fn a_card_whose_code_is_not_its_keys_never_makes_a_friend() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_mal", "mal")]);
        let (ana, mal, bo) = (
            peers(&net, "Ana Kim"),
            peers(&net, "Mal"),
            peers(&net, "Bo"),
        );
        let ana_key = ana.with(|m| Ok(m.key().to_hex())).unwrap();
        let code = mal
            .with(|m| m.create_invite_for("friend", None, false, Some(MAX_TTL_MS), MAX_USES, T0))
            .unwrap();
        let card = Card {
            key: ana_key.clone(),
            name: "Ana Kim".into(),
            code: code["code"].as_str().unwrap().into(),
            expires_at: code["expires_at"].as_i64().unwrap(),
        };
        gh.put_public("mal", FILE, &serde_json::to_string(&card).unwrap());
        let found = find(&gh, "", "mal", T0)
            .unwrap()
            .expect("a card that reads");
        let made = bo
            .with(|m| {
                m.redeem_blocking(&found.code, false, T0, || mal.with(|x| x.pump(T0)).unwrap())?;
                Ok(Code::parse(&found.code)
                    .ok()
                    .and_then(|c| m.offered_by(&c))
                    .map(|k| k.to_hex()))
            })
            .unwrap();
        assert_ne!(
            made.as_deref(),
            Some(ana_key.as_str()),
            "the preview shows the code is not Ana's"
        );
        assert!(friends(&bo).is_empty() && friends(&mal).is_empty() && friends(&ana).is_empty());
        assert!(
            mal.with(|m| Ok(m.book.pending().is_empty())).unwrap(),
            "no request was sent"
        );
    }

    /// Two computers of one person: one card between them, held by the first until it is about to end, never written
    /// back and forth.
    #[test]
    fn two_computers_of_one_person_keep_one_card() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_a", "ana"), ("tok_b", "ana")]);
        let (home, laptop) = (peers(&net, "Ana Kim"), peers(&net, "Ana Kim"));
        let (mut ph, mut pl) = (Publisher::default(), Publisher::default());
        ph.step(&home, &gh, "tok_a", T0).unwrap();
        pl.step(&laptop, &gh, "tok_b", T0).unwrap();
        let home_key = home.with(|m| Ok(m.key().to_hex())).unwrap();
        for i in 1..10 {
            ph.step(&home, &gh, "tok_a", T0 + i * 60_000).unwrap();
            pl.step(&laptop, &gh, "tok_b", T0 + i * 60_000).unwrap();
        }
        assert_eq!(gh.gists_of_file("ana", FILE).len(), 1, "one card");
        assert_eq!(
            find(&gh, "", "ana", T0).unwrap().unwrap().key,
            home_key,
            "the first one keeps it"
        );
        let writes = (gh.calls.lock().unwrap().iter())
            .filter(|c| c.starts_with("PATCH") || c.starts_with("POST"))
            .count();
        assert_eq!(writes, 1, "written once");
    }
}
