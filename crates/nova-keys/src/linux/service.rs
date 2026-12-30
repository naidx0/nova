//! The key store of a desktop, by the one way that all of them know: the Secret Service on the bus of this user.
//! See https://specifications.freedesktop.org/secret-service/

use std::collections::HashMap;
use std::io::ErrorKind;
use std::sync::mpsc;
use std::time::Duration;

use secret_service::blocking::{Collection, SecretService};
use secret_service::{EncryptionType, Error};
use zbus::blocking::{Connection, connection::Builder};

/// A store that asks the person something meanwhile does not hold up Nova.
const WAIT: Duration = Duration::from_secs(10);

/// Why nothing came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Not {
    /// Nobody on the bus has one, or there is no bus.
    There,
    /// It is there, and shut or silent.
    Open,
}

/// Calls of a bus whose name nobody has, and nobody knows how to start.
const NOBODY: [&str; 2] = ["org.freedesktop.DBus.Error.ServiceUnknown", "org.freedesktop.DBus.Error.NameHasNoOwner"];

fn of_line(why: &zbus::Error) -> Not {
    match why {
        zbus::Error::Address(_) => Not::There,
        zbus::Error::InputOutput(e) | zbus::Error::Connection(e, _)
            if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) =>
        {
            Not::There
        }
        zbus::Error::MethodError(name, ..) if NOBODY.contains(&name.as_str()) => Not::There,
        zbus::Error::FDO(it) => of_bus(it),
        _ => Not::Open,
    }
}

fn of_bus(why: &zbus::fdo::Error) -> Not {
    match why {
        zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_) => Not::There,
        zbus::fdo::Error::ZBus(it) => of_line(it),
        _ => Not::Open,
    }
}

/// Only what is known to mean that there is none counts as none.
fn not(why: Error) -> Not {
    match why {
        Error::Unavailable => Not::There,
        Error::Zbus(it) => of_line(&it),
        Error::ZbusFdo(it) => of_bus(&it),
        _ => Not::Open,
    }
}

/// Does this in the person's own collection when it is open. It never makes the store ask the person anything. `bus`: another
/// one than that of this user.
pub fn within<T: Send + 'static>(
    bus: Option<&str>,
    does: impl FnOnce(&Collection<'_>) -> Result<T, Error> + Send + 'static,
) -> Result<T, Not> {
    let bus = bus.map(str::to_owned);
    let (says, hears) = mpsc::channel();
    // On a thread of its own, because it waits, and whoever asks may be in the middle of something that must not.
    let work = move || {
        let line = match &bus {
            Some(it) => Builder::address(&**it).and_then(Builder::build),
            None => Connection::session(),
        };
        let line = line.map_err(|why| of_line(&why))?;
        let service = SecretService::connect_with_existing(EncryptionType::Dh, line).map_err(not)?;
        let all = service.get_default_collection().map_err(not)?;
        all.ensure_unlocked().map_err(not)?;
        does(&all).map_err(not)
    };
    let run = std::thread::Builder::new().name("key store".into()).spawn(move || says.send(work()));
    run.map_err(|_| Not::Open)?;
    hears.recv_timeout(WAIT).unwrap_or(Err(Not::Open))
}

/// By what the store finds the entries of one name of one Nova.
pub fn marks<'a>(id: &'a str, of: Option<&'a str>) -> HashMap<&'a str, &'a str> {
    HashMap::from_iter([("nova", id)].into_iter().chain(of.map(|of| ("of", of))))
}
