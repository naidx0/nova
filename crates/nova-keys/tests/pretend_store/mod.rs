//! A key store of a Linux desktop that only pretends, on a bus of its own. No test reaches the one of whoever runs it.
#![allow(clippy::unwrap_used, dead_code)]

use std::collections::HashMap;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aes::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
use zbus::blocking::{Connection, connection::Builder};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Type, Value};
use zbus::{ObjectServer, fdo, interface};

const SERVICE: &str = "/org/freedesktop/secrets";
const ALL: &str = "/org/freedesktop/secrets/collection/all";

#[derive(serde::Serialize, serde::Deserialize, Type)]
struct Secret(OwnedObjectPath, Vec<u8>, Vec<u8>, String);

#[derive(Default)]
struct State {
    key: [u8; 16],
    shut: bool,
    items: HashMap<u32, (HashMap<String, String>, Vec<u8>)>,
    made: u32,
}

type Shared = Arc<Mutex<State>>;

fn path(of: impl Into<String>) -> OwnedObjectPath {
    ObjectPath::try_from(of.into()).unwrap().into()
}

struct Service(Shared);

#[interface(name = "org.freedesktop.Secret.Service")]
impl Service {
    fn open_session(&self, algorithm: &str, input: Value<'_>) -> fdo::Result<(OwnedValue, OwnedObjectPath)> {
        if algorithm != "dh-ietf1024-sha256-aes128-cbc-pkcs7" {
            return Err(fdo::Error::NotSupported("only what nobody on the way can read".into()));
        }
        // This side's own secret is one, so what both share is what the other side sent.
        let theirs = Vec::<u8>::try_from(input).unwrap();
        let shared = [vec![0; 128 - theirs.len()], theirs].concat();
        hkdf::Hkdf::<sha2::Sha256>::new(None, &shared).expand(&[], &mut self.0.lock().unwrap().key).unwrap();
        Ok((Value::from(vec![2u8]).try_into().unwrap(), path("/session")))
    }

    fn read_alias(&self, _name: &str) -> OwnedObjectPath {
        path(ALL)
    }
}

struct Collection(Shared);

#[interface(name = "org.freedesktop.Secret.Collection")]
impl Collection {
    fn search_items(&self, wants: HashMap<String, String>) -> Vec<OwnedObjectPath> {
        let state = self.0.lock().unwrap();
        let fits = |has: &HashMap<String, String>| wants.iter().all(|(name, it)| has.get(name) == Some(it));
        state.items.iter().filter(|(_, it)| fits(&it.0)).map(|(n, _)| path(format!("{ALL}/{n}"))).collect()
    }

    async fn create_item(
        &self,
        properties: HashMap<String, OwnedValue>,
        secret: Secret,
        replace: bool,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> fdo::Result<(OwnedObjectPath, OwnedObjectPath)> {
        let has = properties["org.freedesktop.Secret.Item.Attributes"].try_clone().unwrap();
        let has = HashMap::<String, String>::try_from(has).unwrap();
        let (n, new) = {
            let mut state = self.0.lock().unwrap();
            if state.shut {
                return Err(fdo::Error::Failed("shut".into()));
            }
            let way = cbc::Decryptor::<aes::Aes128>::new_from_slices(&state.key, &secret.1).unwrap();
            let bytes = way.decrypt_padded_vec::<Pkcs7>(&secret.2).unwrap();
            let old = state.items.iter().find(|(_, it)| replace && it.0 == has).map(|(n, _)| *n);
            state.made += 1;
            let n = old.unwrap_or(state.made);
            state.items.insert(n, (has, bytes));
            (n, old.is_none())
        };
        let at = path(format!("{ALL}/{n}"));
        if new {
            server.at(&at, Item(self.0.clone(), n)).await?;
        }
        Ok((at, path("/")))
    }

    #[zbus(property)]
    fn locked(&self) -> bool {
        self.0.lock().unwrap().shut
    }
}

struct Item(Shared, u32);

#[interface(name = "org.freedesktop.Secret.Item")]
impl Item {
    fn get_secret(&self, session: OwnedObjectPath) -> fdo::Result<(Secret,)> {
        let state = self.0.lock().unwrap();
        if state.shut {
            return Err(fdo::Error::Failed("shut".into()));
        }
        let iv = vec![7; 16];
        let way = cbc::Encryptor::<aes::Aes128>::new_from_slices(&state.key, &iv).unwrap();
        let bytes = way.encrypt_padded_vec::<Pkcs7>(&state.items[&self.1].1);
        Ok((Secret(session, iv, bytes, "application/octet-stream".into()),))
    }

    async fn delete(&self, #[zbus(object_server)] server: &ObjectServer) -> OwnedObjectPath {
        self.0.lock().unwrap().items.remove(&self.1);
        let _ = server.remove::<Self, _>(path(format!("{ALL}/{}", self.1))).await;
        path("/")
    }

    #[zbus(property)]
    fn attributes(&self) -> HashMap<String, String> {
        self.0.lock().unwrap().items.get(&self.1).map(|it| it.0.clone()).unwrap_or_default()
    }

    #[zbus(property)]
    fn locked(&self) -> bool {
        self.0.lock().unwrap().shut
    }
}

/// The bus of somebody who is signed in.
pub struct Bus {
    pub address: String,
    daemon: Child,
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

impl Bus {
    pub fn new(folder: &Path) -> Self {
        let (address, rules) = (format!("unix:path={}", folder.join("bus").display()), folder.join("bus.conf"));
        let all = "<allow send_destination='*' eavesdrop='true'/><allow eavesdrop='true'/><allow own='*'/>";
        let text = format!(
            "<busconfig><type>session</type><listen>{address}</listen><auth>EXTERNAL</auth>\
             <policy context='default'>{all}</policy></busconfig>"
        );
        std::fs::write(&rules, text).unwrap();
        let mut run = Command::new("dbus-daemon");
        run.arg("--nofork").arg(format!("--config-file={}", rules.display())).stderr(Stdio::null());
        let daemon = run.spawn().expect("dbus-daemon, which every Linux with a desktop or systemd has");
        let until = Instant::now() + Duration::from_secs(10);
        while !folder.join("bus").exists() {
            assert!(Instant::now() < until, "the bus did not begin");
            std::thread::sleep(Duration::from_millis(5));
        }
        Self { address, daemon }
    }
}

/// The key store on it, for as long as this is there.
pub struct Store {
    state: Shared,
    _line: Connection,
}

impl Store {
    pub fn new(bus: &Bus, shut: bool) -> Self {
        let state = Shared::default();
        state.lock().unwrap().shut = shut;
        let line = Builder::address(&*bus.address).unwrap();
        let line = line.serve_at(SERVICE, Service(state.clone())).unwrap();
        let line = line.serve_at(ALL, Collection(state.clone())).unwrap();
        let line = line.name("org.freedesktop.secrets").unwrap().build().unwrap();
        Self { state, _line: line }
    }

    pub fn shuts(&self, shut: bool) {
        self.state.lock().unwrap().shut = shut;
    }

    /// What lies in it.
    pub fn kept(&self) -> Vec<Vec<u8>> {
        self.state.lock().unwrap().items.values().map(|it| it.1.clone()).collect()
    }
}
