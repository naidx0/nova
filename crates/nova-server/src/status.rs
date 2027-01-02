#![cfg(target_os = "linux")]
//! How it is, for a person and for a script: the exit code is 0 when it runs and 3 when it does not, as services say it.

use crate::{Nova, Said, keys, log, service, start::name, talk};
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
    line += &if look.works == 0 { ", none running".into() } else { format!(", {} running", look.works) };
    if look.asks > 0 {
        line += &format!(", and {} for you in Nova on your own computer", waits(look.asks));
    }
    line + "."
}

fn waits(n: usize) -> String {
    if n == 1 { "1 question is waiting".into() } else { format!("{n} questions are waiting") }
}

pub fn status(nova: &Nova) -> Said<ExitCode> {
    let runs = talk::run(talk::is_there(nova.data()))?;
    let now = nova.home.now().ok().and_then(|it| it.now).map_or(nova.version, |it| it.version);
    if runs {
        println!("Nova {now} is running.");
        match talk::run(talk::look(nova.data()))? {
            Ok(look) => {
                println!("{}", works(&look));
                let here = look.devices.iter().filter(|it| it.here).count();
                println!("{} connected.", many(here, "other computer"));
            }
            Err(why) => println!("Couldn't get its sessions: {why}"),
        }
    } else {
        println!("Nova {now} isn't running. To start it: {} start", name(nova));
    }
    if let Some(bad) = nova.home.is_bad() {
        println!(
            "Nova {bad} kept crashing here, so Nova went back to the previous version. It will update when a later version is available."
        );
    }
    let service = if service::is_there(nova) && !nova.stopped().exists() { "yes" } else { "no" };
    println!("\nStarts with this computer:  {service}");
    println!("Automatic updates:          {}", if nova.home.looks() { "on" } else { "off" });
    println!("Your data:                  {}", nova.data().display());
    println!("Keys:                       {}", keys::said(nova));
    println!("Log:                        {}", log::file(nova).display());
    Ok(ExitCode::from(if runs { 0 } else { 3 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_in_one_line_what_goes_on() {
        let of = |sessions, works, asks| super::works(&talk::Look { sessions, works, asks, devices: vec![] });
        assert_eq!(of(0, 0, 0), "No session yet.");
        assert_eq!(of(1, 0, 0), "1 session, none running.");
        assert_eq!(
            of(3, 2, 1),
            "3 sessions, 2 running, and 1 question is waiting for you in Nova on your own computer."
        );
        assert_eq!(
            of(3, 0, 2),
            "3 sessions, none running, and 2 questions are waiting for you in Nova on your own computer."
        );
    }
}
