//! An engine with its own local control pipe, and what its agent must have heard.
use super::Trial;
use nova_host::{Limits, Options, Pretend};
use nova_road::{Control, Device};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::{
    task::JoinHandle,
    time::{sleep, timeout},
};

pub fn engine(device: &Device, folder: &Path, name: &str) -> JoinHandle<Result<(), String>> {
    let options = Options {
        folder: folder.to_owned(),
        name: name.into(),
        limits: Limits::default(),
        agents: vec![Arc::new(Pretend { log: folder.join("pretend.log") })],
        tools: None,
        outside: vec![],
        keys: None,
    };
    tokio::spawn(nova_host::run_with_door(options, Some(device.managed(folder))))
}

pub async fn ready(folder: &Path) -> Trial<Control> {
    let control = Control::of(folder).map_err(|_| "control folder")?;
    timeout(Duration::from_secs(4), async {
        while control.devices().await.is_err() {
            sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .map_err(|_| "no local engine")?;
    Ok(control)
}

pub fn correct(log: &str) -> bool {
    check(log, "say choose North, South / say The gate is open / wait")
}

pub fn walked(log: &str) -> bool {
    check(log, "say type 24 / sleep 750 / choose North, South / say The gate is open / wait")
}

// Pretend writes the instructions on the line after the start that announced them.
pub(super) fn calls(log: &str) -> impl Iterator<Item = &str> {
    let mut announced = false;
    log.lines().filter(move |line| {
        let start = line.starts_with("start ");
        let description = announced && line.starts_with("about ");
        announced = start && line.contains(" about=");
        !start && !description
    })
}

fn check(log: &str, first: &str) -> bool {
    let mut entries = calls(log);
    entries.next() == Some(first)
        && entries.next().is_some_and(|line| line.starts_with("answer ") && line.ends_with(" Picked([1])"))
        && entries.next() == Some("steer Follow the river")
        && entries.next() == Some("stop")
        && entries.next().is_none()
}

// Something to select on the other computer. No turn runs until the person presses Send.
#[cfg(test)]
pub async fn make_thread(folder: &Path) -> Trial<()> {
    let local = nova_link::Local::of(folder).map_err(|_| "test engine")?;
    let mut owner = super::Window::new(local, super::Saved::new(), 31);
    owner.until(|w| w.listed && w.here() && w.agents).await.map_err(|_| "owner list")?;
    let id = owner.desk.new_tab(nova_desk::Strip::Agent);
    let pick = owner.desk.pick_of(id);
    owner.desk.start(id, nova_model::Kind::Thread { pick }, "Harbour lights");
    owner
        .until(|w| w.desk.thing(id).is_some_and(|t| t.rev > 0 && t.name == "Harbour lights"))
        .await
        .map_err(|_| "create remote thread")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_description_belongs_to_the_start_of_a_session() {
        let header = "start fine resume=None about=5\nabout hello\n";
        let turns = "say choose North, South / say The gate is open / wait\nanswer first Picked([1])\nsteer Follow the river\nstop\n";
        assert!(correct(&format!("{header}{turns}")));
        assert!(!correct(&format!("about hello\n{turns}")));
        assert!(!correct(&format!("{header}about hello\n{turns}")));
        assert!(!correct(&format!("{header}{turns}say hello\n")));
        assert!(!correct(&format!("{header}{turns}about hello\n")));
    }

    #[test]
    fn the_agent_must_have_seen_each_action_once_and_in_order() {
        let log = "start fine\nsay choose North, South / say The gate is open / wait\nanswer first Picked([1])\nsteer Follow the river\nstop\n";
        assert!(correct(log) && !walked(log));
        assert!(walked(&log.replace("choose", "type 24 / sleep 750 / choose")));
        assert!(!correct(&log.replace("[1]", "[0]")));
        assert!(!correct(&log.replace("stop\n", "")));
        assert!(!correct(&format!("{log}stop\n")));
        assert!(!correct(&log.replace("steer Follow the river\nstop", "stop\nsteer Follow the river")));
    }
}
