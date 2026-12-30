//! How it is, for a person and for a script: the exit code is 0 when it runs and 3 when it does not, as services say it.

use crate::{Nova, Said, log, service, start::name, talk};
use std::process::ExitCode;

fn many(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// One line for what goes on in it.
fn works(look: &talk::Look) -> String {
    if look.sessions == 0 {
        return "No session yet.".into();
    }
    let mut line = many(look.sessions, "session");
    line += &if look.works == 0 { ", none works".into() } else { format!(", {} at work", look.works) };
    if look.asks > 0 {
        line += &format!(", and {} for you in Nova on your own computer", waits(look.asks));
    }
    line + "."
}

fn waits(n: usize) -> String {
    if n == 1 { "1 question waits".into() } else { format!("{n} questions wait") }
}

pub fn status(nova: &Nova) -> Said<ExitCode> {
    let runs = talk::run(talk::is_there(nova.data()))?;
    let now = nova.home.now().ok().and_then(|it| it.now).map_or(nova.version, |it| it.version);
    if runs {
        println!("Nova {now} runs.");
        match talk::run(talk::look(nova.data()))? {
            Ok(look) => {
                println!("{}", works(&look));
                let here = look.devices.iter().filter(|it| it.here).count();
                println!("{} connected now.", many(here, "other computer"));
            }
            Err(why) => println!("It does not say what works in it: {why}"),
        }
    } else {
        println!("Nova {now} does not run. To start it: {} start", name(nova));
    }
    let service = if service::is_there(nova) && !nova.stopped().exists() { "yes" } else { "no" };
    println!("\nStarts with this computer:  {service}");
    println!("Newer versions come:        {}", if nova.home.looks() { "by themselves" } else { "not" });
    println!("Your work:                  {}", nova.data().display());
    // Each is there once something is in it: how other computers know this one, and the keys of servers.
    let keys = [nova.data().join("road/road.keys"), nova.data().join("servers.keys")];
    let keys: Vec<_> = keys.iter().filter(|it| it.exists()).map(|it| it.display().to_string()).collect();
    let keys = if keys.is_empty() { "none yet".into() } else { keys.join(" and ") + ", which only this user can read" };
    println!("Its keys:                   {keys}");
    println!("Its log:                    {}", log::file(nova).display());
    Ok(ExitCode::from(if runs { 0 } else { 3 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_in_one_line_what_goes_on() {
        let of = |sessions, works, asks| super::works(&talk::Look { sessions, works, asks, devices: vec![] });
        assert_eq!(of(0, 0, 0), "No session yet.");
        assert_eq!(of(1, 0, 0), "1 session, none works.");
        assert_eq!(of(3, 2, 1), "3 sessions, 2 at work, and 1 question waits for you in Nova on your own computer.");
        assert_eq!(of(3, 0, 2), "3 sessions, none works, and 2 questions wait for you in Nova on your own computer.");
    }
}
