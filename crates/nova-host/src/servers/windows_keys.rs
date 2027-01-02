//! Windows allows 2560 bytes per entry. Ordinary passwords keep their original format.
use nova_keys::{Keys, NO_ROOM as NO_STORE};
type Result<T> = std::result::Result<T, String>;

const LIMIT: usize = 2560;

/// The active copy stays readable until the other one is whole. Record both lengths to find
/// unfinished writes and unfinished removals after a restart. All three operations hold the grant lock.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Copies {
    current: bool,
    bytes: [usize; 2],
}

impl Copies {
    fn read(store: &impl Keys, name: &str) -> Result<Self> {
        let Some(raw) = store.read(name)? else { return Ok(Self::default()) };
        let copies: Self = serde_json::from_slice(&raw).map_err(|_| NO_STORE)?;
        if copies.bytes.into_iter().any(|len| len > 8 << 20) {
            return Err(NO_STORE.into());
        }
        Ok(copies)
    }

    fn save(&self, store: &impl Keys, name: &str) -> Result<()> {
        store.write(name, &serde_json::to_vec(self).map_err(|_| NO_STORE)?)
    }

    fn clear(&mut self, store: &impl Keys, name: &str, slot: usize) -> Result<()> {
        for n in 0..self.bytes[slot].div_ceil(LIMIT) {
            store.remove(&format!("{name}/{slot}/{n}"))?;
        }
        self.bytes[slot] = 0;
        Ok(())
    }

    fn clean(&mut self, store: &impl Keys, name: &str) -> Result<()> {
        let other = usize::from(!self.current);
        if self.bytes[other] != 0 {
            self.clear(store, name, other)?;
            self.save(store, name)?;
        }
        Ok(())
    }
}

pub(super) fn put(store: &impl Keys, name: &str, value: &str) -> Result<()> {
    if value.is_empty() || value.len() > 8 << 20 {
        return Err(NO_STORE.into());
    }
    let mut copies = Copies::read(store, name)?;
    let next = usize::from(!copies.current);
    copies.clear(store, name, next)?;
    copies.bytes[next] = value.len();
    copies.save(store, name)?;
    for (n, part) in value.as_bytes().chunks(LIMIT).enumerate() {
        store.write(&format!("{name}/{next}/{n}"), part)?;
    }
    copies.current = !copies.current;
    copies.save(store, name)?;
    // The replacement is committed. Failed cleanup is finished on the next read or removal.
    _ = copies.clean(store, name);
    Ok(())
}

pub(super) fn get(store: &impl Keys, name: &str) -> Result<Option<String>> {
    let mut copies = Copies::read(store, name)?;
    _ = copies.clean(store, name);
    let slot = usize::from(copies.current);
    let size = copies.bytes[slot];
    if size == 0 {
        return Ok(None);
    }
    let mut all = Vec::with_capacity(size);
    for n in 0..size.div_ceil(LIMIT) {
        let Some(bytes) = store.read(&format!("{name}/{slot}/{n}"))? else { return Ok(None) };
        if bytes.len() != (size - all.len()).min(LIMIT) {
            return Ok(None);
        }
        all.extend_from_slice(&bytes);
    }
    Ok(String::from_utf8(all).ok())
}

pub(super) fn remove(store: &impl Keys, name: &str) -> Result<()> {
    let mut copies = Copies::read(store, name)?;
    copies.clear(store, name, 0)?;
    copies.clear(store, name, 1)?;
    store.remove(name)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::{collections::BTreeMap, sync::Mutex};
    use zeroize::Zeroizing;

    type Rows = BTreeMap<String, Vec<u8>>;
    #[derive(Default)]
    struct Tiny {
        rows: Mutex<Rows>,
        // Each image is the complete store just after that one write, as on a sudden exit.
        cuts: Mutex<Vec<Rows>>,
    }

    impl Tiny {
        fn after(rows: Rows) -> Self {
            Self { rows: Mutex::new(rows), ..Self::default() }
        }
        fn changed(&self) {
            let rows = self.rows.lock().unwrap().clone();
            self.cuts.lock().unwrap().push(rows);
        }
    }

    impl Keys for Tiny {
        fn read(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
            Ok(self.rows.lock().unwrap().get(name).cloned().map(Zeroizing::new))
        }
        fn write(&self, name: &str, bytes: &[u8]) -> Result<()> {
            if bytes.len() > 2560 {
                return Err(NO_STORE.into());
            }
            self.rows.lock().unwrap().insert(name.into(), bytes.to_vec());
            self.changed();
            Ok(())
        }
        fn remove(&self, name: &str) -> Result<()> {
            self.rows.lock().unwrap().remove(name);
            self.changed();
            Ok(())
        }
    }

    const ACCOUNT: &str = "mock/=login";

    #[test]
    fn a_long_sign_in_survives_every_interruption_of_a_rotation() {
        let tiny = Tiny::default();
        assert!(tiny.write("plain", &[0; 2560]).is_ok());
        assert!(tiny.write("plain", &[0; 2561]).is_err());
        tiny.remove("plain").unwrap();
        tiny.cuts.lock().unwrap().clear();
        let before = "o".repeat(6000);
        let after = "é🍐".repeat(3000);
        put(&tiny, ACCOUNT, &before).unwrap();
        assert!(get(&tiny, ACCOUNT).unwrap().as_ref() == Some(&before));
        for rows in std::mem::take(&mut *tiny.cuts.lock().unwrap()) {
            let back = Tiny::after(rows);
            let value = get(&back, ACCOUNT).unwrap();
            assert!(value.is_none() || value.as_ref() == Some(&before));
            remove(&back, ACCOUNT).unwrap();
            assert!(back.rows.lock().unwrap().is_empty());
        }
        put(&tiny, ACCOUNT, &after).unwrap();
        let mut changed = false;
        for rows in std::mem::take(&mut *tiny.cuts.lock().unwrap()) {
            let back = Tiny::after(rows);
            let value = get(&back, ACCOUNT).unwrap().unwrap();
            changed |= value == after;
            let expected = if changed { &after } else { &before };
            assert!(&value == expected, "only the last complete grant can be read");
            assert_eq!(back.rows.lock().unwrap().len(), 1 + expected.len().div_ceil(2560));
            remove(&back, ACCOUNT).unwrap();
            assert!(back.rows.lock().unwrap().is_empty());
        }
        assert!(changed);
        assert!(get(&tiny, ACCOUNT).unwrap().as_ref() == Some(&after));
        put(&tiny, ACCOUNT, "small").unwrap();
        assert_eq!(get(&tiny, ACCOUNT).unwrap().as_deref(), Some("small"));
        remove(&tiny, ACCOUNT).unwrap();
        assert!(tiny.rows.lock().unwrap().is_empty());
    }

    #[test]
    fn a_missing_part_is_no_sign_in() {
        let tiny = Tiny::default();
        put(&tiny, ACCOUNT, &"x".repeat(6000)).unwrap();
        let parts: Vec<_> = tiny.rows.lock().unwrap().keys().filter(|name| name.as_str() != ACCOUNT).cloned().collect();
        assert_eq!(parts.len(), 3);
        for lost in parts {
            let copy = Tiny::after(tiny.rows.lock().unwrap().clone());
            copy.remove(&lost).unwrap();
            assert!(get(&copy, ACCOUNT).unwrap().is_none());
            remove(&copy, ACCOUNT).unwrap();
            assert!(copy.rows.lock().unwrap().is_empty());
        }
    }

    /// Two tokens as long as real services give them, in the real Credential Manager, under a name of its own.
    #[cfg(windows)]
    #[test]
    #[ignore = "writes made-up words into the key store of this computer and takes them away again"]
    fn the_real_store_of_windows_takes_a_long_sign_in() {
        struct Gone(nova_keys::SystemKeys, String);
        impl Drop for Gone {
            fn drop(&mut self) {
                _ = remove(&self.0, &self.1);
            }
        }
        let keys = nova_keys::SystemKeys::new("nova.servers.v1", "".as_ref());
        let it = Gone(keys, format!("test-{}/=login", uuid::Uuid::now_v7()));
        let (keys, name) = (&it.0, &*it.1);
        assert!(keys.put_words(name, &"x".repeat(1281)).is_err(), "one entry is too small");
        for value in ["a".repeat(8300), "é🍐".repeat(700), "small".into()] {
            put(keys, name, &value).unwrap();
            assert!(get(keys, name).unwrap().as_ref() == Some(&value));
        }
        remove(keys, name).unwrap();
        assert_eq!(get(keys, name).unwrap(), None);
        for part in ["", "/0/0", "/0/1", "/0/2", "/0/3", "/1/0", "/1/1"] {
            assert_eq!(keys.read(&format!("{name}{part}")).unwrap(), None, "nothing stays: {part}");
        }
    }

    /// What another work and another program keep there stays.
    #[cfg(windows)]
    #[test]
    #[ignore = "writes made-up words into the key store of this computer and takes them away again"]
    fn with_the_work_only_its_own_keys_leave_the_real_store() {
        use nova_model::servers::Server;
        let folder = tempfile::tempdir().unwrap();
        let (mine, left, other, slot) =
            (uuid::Uuid::now_v7(), uuid::Uuid::now_v7(), uuid::Uuid::now_v7(), uuid::Uuid::now_v7());
        let sites = format!("nova.sites.test-{other}");
        let store = |name: &str| nova_keys::SystemKeys::new(name, "".as_ref());
        let server = serde_json::json!({ "id": mine, "rev": 0, "name": "shop", "reach": { "address": "https://a.example" },
            "on": true, "works": "yes", "made": 0 });
        let server: Server = serde_json::from_value(server).unwrap();
        let servers = store("nova.servers.v1");
        std::fs::create_dir(folder.path().join("road")).unwrap();
        std::fs::write(folder.path().join("road/profile"), slot.to_string()).unwrap();
        {
            let mut db = nova_store::Store::open(&folder.path().join("nova.db")).unwrap();
            db.write(nova_store::Keep::Disk, |w| {
                w.put_server(server)?;
                w.keep(super::super::LEFT, left, Some(&vec!["TOKEN".to_owned()]))
            })
            .unwrap();
        }
        put(&servers, &format!("{mine}/=login"), &"x".repeat(6000)).unwrap();
        for id in [mine, left, other] {
            servers.put_words(&format!("{id}/TOKEN"), "made up").unwrap();
        }
        store("nova.road.v1").put_words(&slot.to_string(), "made up").unwrap();
        for name in ["https://a.example", "https://a.example 2", "http://b.example", "lock", "vault", "vault 2"] {
            store(&sites).put_words(name, "made up").unwrap();
        }
        assert_eq!(servers.names(&format!("{mine}/")).unwrap().len(), 5);
        let done = super::super::forget(folder.path(), &sites);
        let stays = servers.words(&format!("{other}/TOKEN"));
        nova_keys::Keys::remove(&servers, &format!("{other}/TOKEN")).unwrap();
        done.unwrap();
        assert_eq!(stays.unwrap().as_deref(), Some("made up"));
        for id in [mine, left] {
            assert_eq!(servers.words(&format!("{id}/TOKEN")).unwrap(), None);
            // Windows lists what is gone for a moment longer.
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !servers.names(&format!("{id}/")).unwrap().is_empty() {
                assert!(std::time::Instant::now() < until, "something of it is still there");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        assert_eq!(store("nova.road.v1").words(&slot.to_string()).unwrap(), None);
        assert!(["https://", "http://", "lock", "vault"].iter().all(|it| store(&sites).names(it).unwrap().is_empty()));
    }
}
