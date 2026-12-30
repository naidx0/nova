#![cfg(target_os = "linux")]
//! Which computers may use this one. The code is made here, by whoever sits at this terminal, and goes into Nova on the
//! person's own computer. It is good once, for ten minutes and three tries.

use crate::{Nova, Said, keys, start::name, talk};
use nova_road::{Control, EndpointId, Invited, Peer};
use std::{process::ExitCode, time::Duration};
use tokio::time::{Instant, sleep};

/// As long as a code is good.
const GOOD: Duration = Duration::from_secs(600);

/// A last try can be right and just be under way.
const LAST: Duration = Duration::from_secs(5);

/// So much of a key is enough to tell computers apart.
const SHORT: usize = 8;

fn incoming(all: Vec<Peer>) -> Vec<EndpointId> {
    all.into_iter().filter(|it| it.incoming).map(|it| it.id).collect()
}

fn runs(nova: &Nova) -> Said<Control> {
    if !talk::run(talk::is_there(nova.data()))? {
        return Err(format!("Nova does not run. Start it first: {} start", name(nova)));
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
        let code = control.invite().await.map_err(wrong)?;
        println!("In Nova on your own computer, open Connections and choose \"I have a link\".\n");
        println!("The link:        {}", code.link());
        println!("The six digits:  {}\n", code.digits());
        println!(
            "They work once, for ten minutes. Give them to nobody: who has them can do on this computer what you can."
        );
        println!("This waits until it is done. Ctrl C takes them back.");
        drop(code);
        let (until, mut spent) = (Instant::now() + GOOD, None);
        let comes = async {
            while Instant::now() < until {
                sleep(Duration::from_millis(300)).await;
                match control
                    .invited()
                    .await
                    .map_err(|_| "Nova does not answer any more, and the code is gone with it.")?
                {
                    Invited::Used(_) => return Ok(()),
                    Invited::Open => {}
                    Invited::Spent if spent.get_or_insert_with(Instant::now).elapsed() < LAST => {}
                    Invited::Spent => {
                        return Err("The six digits were wrong three times, so the code is not good any more.");
                    }
                    Invited::Gone => break,
                }
            }
            Err("Nobody used the code, and it is not good any more.")
        };
        let came = tokio::select! {
            came = comes => came.map_err(|why| format!("{why} For a new one: {} pair", name(nova))),
            _ = tokio::signal::ctrl_c() => Err("The code was taken back.".into()),
        };
        let _ = control.cancel().await;
        came?;
        println!("\nConnected. Start a session there and choose this computer for it.");
        Ok(ExitCode::SUCCESS)
    })?
}

/// The short key and the name of each, and whether it is here now.
async fn all(nova: &Nova, control: &Control) -> Said<Vec<(EndpointId, String, bool)>> {
    let ids = incoming(control.devices().await.map_err(|e| e.to_string())?);
    let seen = talk::look(nova.data()).await.map(|it| it.devices).unwrap_or_default();
    let of = |id: EndpointId| {
        let it = seen.iter().find(|it| it.id == id.to_string());
        (id, it.map_or_else(|| "not seen yet".into(), |it| it.name.clone()), it.is_some_and(|it| it.here))
    };
    Ok(ids.into_iter().map(of).collect())
}

pub fn computers(nova: &Nova) -> Said<ExitCode> {
    let control = runs(nova)?;
    let all = talk::run(all(nova, &control))??;
    if all.is_empty() {
        println!("No computer may use this one yet. To connect yours: {} pair", name(nova));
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
            return Err(format!("No one computer is called {which}. To see them: {} computers", name(nova)));
        };
        control.remove(it.0).await.map_err(|e| e.to_string())?;
        println!("{} may not use this computer any more.", &it.0.to_string()[..SHORT]);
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
