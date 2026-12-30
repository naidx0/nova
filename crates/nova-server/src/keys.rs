#![cfg(target_os = "linux")]
//! Where the keys lie: how other computers know this one, and those of servers. Always said, and never changed in silence.

use crate::{Nova, Said, start::name};
use nova_keys::{Lies, SystemKeys, Went};

/// The word with which the person chooses the file.
pub const IN_FILE: &str = "--keys-in-file";

/// Those of the engine. A Nova without a window keeps no others.
fn all(nova: &Nova) -> [SystemKeys; 2] {
    let data = nova.data();
    [SystemKeys::new("nova.road.v1", &data.join("road")), SystemKeys::new("nova.servers.v1", data)]
}

fn lies(nova: &Nova) -> Said<Vec<Lies>> {
    all(nova).iter().map(SystemKeys::lies).collect()
}

/// Why Nova cannot use them now, for the person.
pub fn closed(nova: &Nova) -> Option<String> {
    match lies(nova) {
        Err(why) => Some(why),
        Ok(all) if all.iter().any(|it| matches!(it, Lies::Shut { .. })) => Some(nova_keys::SHUT.into()),
        Ok(_) => None,
    }
}

/// Before the engine starts: a line for the person when they are in a file from now on.
pub fn ready(nova: &Nova, in_file: bool) -> Said<Option<String>> {
    let lies = lies(nova)?;
    let shut = lies.iter().filter_map(|it| if let Lies::Shut { ours } = it { Some(*ours) } else { None });
    if !in_file && let Some(ours) = shut.max() {
        let me = name(nova);
        let more = if ours { "\nThen Nova has new keys, and your computers have to be connected again." } else { "" };
        return Err(format!(
            "The key store of this computer is shut, so Nova was not started. You choose:\n\n  Open it, mostly by signing in at \
             the screen, and write:  {me} start\n  Or keep the keys in a file that only this user can read:  {me} start \
             {IN_FILE}{more}"
        ));
    }
    let mut went = vec![];
    for (keys, lies) in all(nova).iter().zip(&lies) {
        match lies {
            Lies::Store if !in_file => keys.in_the_store()?,
            Lies::File { new: false, .. } if !in_file => {}
            _ => went.push(keys.in_a_file()?),
        }
    }
    let at = files(&self::lies(nova)?);
    Ok(if went.is_empty() {
        None
    } else if !in_file {
        Some(format!(
            "There is no key store for this user here, so the keys lie in a file that only this user can read: {at}"
        ))
    } else if went.contains(&Went::Behind) {
        Some(format!(
            "The keys lie in a file that only this user can read: {at}\nThose from before stay in the key store, which is \
             shut. Computers that were connected have to be connected again."
        ))
    } else if went.contains(&Went::Along) {
        Some(format!(
            "The keys went from the key store into a file that only this user can read: {at}\nYour computers stay connected."
        ))
    } else {
        Some(format!("The keys lie in a file that only this user can read: {at}"))
    })
}

fn files(all: &[Lies]) -> String {
    let at =
        all.iter().filter_map(|it| if let Lies::File { at, .. } = it { Some(at.display().to_string()) } else { None });
    at.collect::<Vec<_>>().join(" and ")
}

/// Where they lie, for `nova status`.
pub fn said(nova: &Nova) -> String {
    match lies(nova) {
        Err(why) => why,
        Ok(all) if all.iter().any(|it| matches!(it, Lies::Shut { .. })) => {
            "in the key store of this computer, which is shut".into()
        }
        Ok(all) if all.contains(&Lies::Store) => "in the key store of this computer".into(),
        Ok(all) if all.iter().any(|it| matches!(it, Lies::File { new: true, .. })) => {
            "none yet. There is no key store for this user here, so they will lie in a file".into()
        }
        Ok(all) => format!("in a file that only this user can read: {}", files(&all)),
    }
}

/// They go with the work.
pub fn gone(nova: &Nova) -> Said<()> {
    all(nova).iter().try_for_each(SystemKeys::clear)
}
