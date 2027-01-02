//! What an agent leads the person to that is there already: another session, a letter, a page of Nova. When they asked it comes
//! in front. Else it is a row in the talk, and nothing moves.

use crate::{
    Host, can,
    opened::ROW,
    tools::{plain, put_did, refuse, step},
};
use nova_model::{
    Down, ItemId, Kind, NoCode, Thing, ThingId, What, plugs,
    tools::{Deed, Did, DoHere, Lead, end_of, short},
};
use nova_store::{Error, Keep, Result};
use std::sync::Arc;
use uuid::Uuid;

type Call<'a> = (ThingId, &'a str, Uuid);

impl Host {
    /// `open`: what is there already by its id, an address, a file or a command, and last a name.
    pub(crate) async fn leads(
        self: &Arc<Self>,
        call: Call<'_>,
        what: String,
        [read, asked, reads]: [bool; 3],
    ) -> Result<String> {
        let (thing, proof, id) = call;
        if let Some(lead) = Lead::read(&what) {
            return self.leads_to(call, lead, asked).await;
        }
        if what.trim().to_lowercase().starts_with("mail:") {
            return refuse(NoCode::Missing, "There is no such letter. `inbox` gives each its number.");
        }
        if end_of(&what).is_some()
            && let Some(it) = self.reached(thing, &what)?
        {
            return self.goes_to(call, it, [read, asked]).await;
        }
        let done = if !reads && (plugs::of(&what).is_some() || can::is_canvas(&what)) {
            self.opens_canvas(call, &what, asked).await
        } else {
            match self.open(thing, proof, id, what.clone(), (read, asked, false)).await {
                Ok(opened) if read => return Ok(self.opened(thing, proof, id, opened).await),
                done => done.map(|it| it.1),
            }
        };
        match done {
            Err(Error::No(no)) if matches!(no.code, NoCode::Missing | NoCode::Invalid) => {
                match self.reached(thing, &what)? {
                    Some(it) => self.goes_to(call, it, [read, asked]).await,
                    None => Err(Error::No(no)),
                }
            }
            done => done,
        }
    }

    fn reached(self: &Arc<Self>, thing: ThingId, what: &str) -> Result<Option<Thing>> {
        self.write(Keep::Soon, |w| self.one(w, &self.me(w, thing)?, what))
    }

    async fn goes_to(self: &Arc<Self>, call: Call<'_>, it: Thing, [read, asked]: [bool; 2]) -> Result<String> {
        let (thing, proof, id) = call;
        // One of its own is opened as it was the first time.
        if let Kind::Page { url, .. } = &it.kind
            && it.from == Some(thing)
        {
            let what = it.kind.file().unwrap_or_else(|| url.clone());
            let opened = self.open(thing, proof, id, what, (read, asked, false)).await?;
            return Ok(if read { self.opened(thing, proof, id, opened).await } else { opened.1 });
        }
        if asked {
            self.comes(call, DoHere { id, deed: Deed::Show, place: None, what: Some(it.id), on: None, to: None })
                .await?;
        }
        self.row(call, Did { shown: true, ..step(What::Opened, Some(it.id), it.name.clone()) })?;
        if !read {
            self.write(Keep::Soon, |w| crate::made::opened(w, thing, &it.kind))?;
        }
        Ok(told(&format!("{} \"{}\"", short(it.id.0), plain(&it.name)), asked))
    }

    async fn leads_to(self: &Arc<Self>, call: Call<'_>, lead: Lead, asked: bool) -> Result<String> {
        let (thing, _, id) = call;
        let (lead, says) = match lead {
            // What it is about anybody can have written: the person reads it, and the agent does not hear it.
            Lead::Letter(n, _) => (Lead::Letter(n, self.letter(thing, n)?), format!("mail:{n}")),
            it => (it.clone(), it.name()),
        };
        let (place, to) = (Some(lead.place()), Some(lead.to_string()));
        if asked {
            self.comes(call, DoHere { id, deed: Deed::Show, place, what: None, on: None, to: to.clone() }).await?;
        }
        self.row(call, Did { leads: to, shown: true, ..step(What::Opened, None, lead.name()) })?;
        Ok(told(&says, asked))
    }

    fn row(self: &Arc<Self>, (thing, _, id): Call<'_>, did: Did) -> Result<()> {
        self.write(Keep::Soon, |w| put_did(w, &self.me(w, thing)?, ItemId(id), did))
    }

    /// The window says which tabs are open there. That is not for every agent.
    async fn comes(self: &Arc<Self>, call: Call<'_>, it: DoHere) -> Result<()> {
        self.in_front(call, Down::Here(it)).await.map(drop)
    }
}

fn told(what: &str, asked: bool) -> String {
    format!("Opened {what}{}.", if asked { " in front of the person" } else { ROW })
}
