#![cfg(target_os = "linux")]
//! Which computers may use this one. The code is made here, by whoever sits at this terminal, and goes into Nova on the
//! person's own computer. It is good once, for ten minutes and three tries.

use crate::{Nova, Said, keys, start::name, talk};
use nova_road::{Control, EndpointId, Invited, Peer};
use std::{process::ExitCode, time::Duration};

/// So much of a key is enough to tell computers apart.
const SHORT: usize = 8;

fn incoming(all: Vec<Peer>) -> Vec<EndpointId> {
    all.into_iter().filter(|it| it.incoming).map(|it| it.id).collect()
}

fn runs(nova: &Nova) -> Said<Control> {
    if !talk::run(talk::is_there(nova.data()))? {
        return Err(format!("Nova isn't running. Start it first: {} start", name(nova)));
    }
    Control::of(nova.data()).map_err(|e| e.to_string())
}

pub fn pair(nova: &Nova) -> Said<ExitCode> {
    let control = runs(nova)?;
    if let Some(why) = keys::closed(nova) {
        return Err(why);
    }
    talk::run(async {
        let wrong = |e: std::io::Error| e.to_string();
        let (code, became) = control.invite_and_hear().await.map_err(wrong)?;
        println!("In Nova on your own computer, open Connections, Add a computer, \"I have a code\".\n");
        println!("Link:            {}", code.link());
        println!("Six-digit code:  {}\n", code.digits());
        println!(
            "They work once, for ten minutes. Don't share them: anyone who has them can do everything you can on this computer."
        );
        println!("Waiting for the other computer. Press Ctrl C to cancel.");
        drop(code);
        let came = tokio::select! {
            became = became => match became {
                Invited::Used(_) => Ok(()),
                Invited::Spent => Err("The code was entered wrong three times, so it's no longer valid."),
                Invited::Open | Invited::Gone => Err("The code wasn't used and is no longer valid."),
            },
            _ = tokio::signal::ctrl_c() => return control.cancel().await.map_err(wrong).and(Err("The code was canceled.".into())),
        };
        came.map_err(|why| format!("{why} For a new code: {} pair", name(nova)))?;
        println!("\nConnected. Start a session there and choose this computer.");
        Ok(ExitCode::SUCCESS)
    })?
}

/// The short key and the name of each, and whether it is here now.
async fn all(nova: &Nova, control: &Control) -> Said<Vec<(EndpointId, String, bool)>> {
    let ids = incoming(control.devices().await.map_err(|e| e.to_string())?);
    let seen = talk::look(nova.data()).await.map(|it| it.devices).unwrap_or_default();
    let of = |id: EndpointId| {
        let it = seen.iter().find(|it| it.id == id.to_string());
        (id, it.map_or_else(|| "not connected yet".into(), |it| it.name.clone()), it.is_some_and(|it| it.here))
    };
    Ok(ids.into_iter().map(of).collect())
}

pub fn computers(nova: &Nova) -> Said<ExitCode> {
    let control = runs(nova)?;
    let all = talk::run(all(nova, &control))??;
    if all.is_empty() {
        println!("No computer has access yet. To connect yours: {} pair", name(nova));
    }
    for (id, called, here) in all {
        println!("{}  {called}{}", &id.to_string()[..SHORT], if here { ", connected now" } else { "" });
    }
    Ok(ExitCode::SUCCESS)
}

pub fn forget(nova: &Nova, which: &str) -> Said<ExitCode> {
    let control = runs(nova)?;
    talk::run(async {
        let all = all(nova, &control).await?;
        let mut fits = all.iter().filter(|(id, called, _)| {
            !which.is_empty() && (id.to_string().starts_with(which) || called.eq_ignore_ascii_case(which))
        });
        let (Some(it), None) = (fits.next(), fits.next()) else {
            return Err(format!("Found no single computer named {which}. To list them: {} computers", name(nova)));
        };
        control.remove(it.0).await.map_err(|e| e.to_string())?;
        println!("{} no longer has access to this computer.", &it.0.to_string()[..SHORT]);
        Ok(ExitCode::SUCCESS)
    })?
}

/// Before it goes for good: whoever used it hears that it is gone, and not only that it does not answer.
pub async fn forget_all(nova: &Nova) {
    let Ok(control) = Control::of(nova.data()) else { return };
    for it in control.devices().await.unwrap_or_default() {
        let _ = tokio::time::timeout(Duration::from_secs(5), control.remove(it.id)).await;
    }
}
