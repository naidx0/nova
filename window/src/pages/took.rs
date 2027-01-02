//! How long pages took to come, in the window's own folder on this computer: one file for a day, kept for two weeks. Of a
//! page only the name of its site is in it.

use nova_model::Ms;
use nova_pages::Load;
use serde::{Deserialize, Serialize};

const PIECE: &str = "loads-";
const DAY: Ms = 24 * 3_600_000;
const DAYS: Ms = 14;
/// Somebody waits from here on, and may want to know what for.
const SLOW: u32 = 5_000;
/// Who does more of what it can than this is late with everything.
const BUSY: f32 = 0.85;

/// One load. All times are thousandths of a second.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Took {
    at: Ms,
    site: String,
    /// Its program had to be started first.
    cold: bool,
    engine: u32,
    answer: Option<u32>,
    seen: Option<u32>,
    whole: u32,
    net: u32,
    page: u32,
    person: u32,
    requests: u32,
    bytes: u64,
    busy: Option<f32>,
    /// It never came.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    cancelled: bool,
}

#[derive(Default)]
pub struct Loads {
    all: Vec<Took>,
}

/// The files to be written, and those that go.
type Files = Vec<(String, Option<Vec<u8>>)>;

impl Loads {
    pub fn read(kept: &[(String, Vec<u8>)]) -> Self {
        let days = kept.iter().filter(|(name, _)| name.starts_with(PIECE));
        let mut all: Vec<Took> =
            days.filter_map(|(_, bytes)| serde_json::from_slice::<Vec<Took>>(bytes).ok()).flatten().collect();
        all.sort_by_key(|it| it.at);
        Self { all }
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn came(&mut self, load: &Load, now: Ms) -> (Took, Files) {
        let took = Took::new(load, now);
        let (day, first) = (now / DAY, now / DAY - DAYS);
        let mut gone: Vec<_> = self.all.iter().map(|it| it.at / DAY).filter(|it| *it <= first).collect();
        gone.dedup();
        self.all.retain(|it| it.at / DAY > first);
        self.all.push(took.clone());
        let today: Vec<_> = self.all.iter().filter(|it| it.at / DAY == day).collect();
        let name = |day: Ms| format!("{PIECE}{day}");
        let files = gone.into_iter().map(|it| (name(it), None));
        (took, files.chain([(name(day), serde_json::to_vec(&today).ok())]).collect())
    }
}

/// `14.8 s`, or `0.9` within a sentence that said so before.
fn seconds(ms: u32) -> String {
    format!("{:.1}", f64::from(ms) / 1000.0)
}

impl Took {
    fn new(load: &Load, at: Ms) -> Self {
        let ms = |it: std::time::Duration| u32::try_from(it.as_millis()).unwrap_or(u32::MAX);
        let spent = load.spent;
        Self {
            at,
            site: load.site.clone(),
            cold: load.cold,
            engine: ms(load.engine),
            answer: load.answer.map(ms),
            seen: load.seen.map(ms),
            whole: ms(load.whole),
            net: ms(spent.net),
            page: ms(spent.page),
            person: ms(spent.person),
            requests: load.requests,
            bytes: load.bytes,
            busy: load.busy,
            cancelled: load.cancelled,
        }
    }

    /// For its menu, where one had to wait.
    pub fn slow(&self) -> Option<String> {
        (self.whole >= SLOW).then(|| format!("Took {} s to load", seconds(self.whole)))
    }

    /// `Took 14.8 s. The net took 0.9, the page's own work 11.2. This Mac was busy.`
    pub fn says(&self) -> String {
        let parts = [
            ("the page itself", self.page),
            ("the network", self.net),
            ("waiting for you", self.person),
            ("Nova", self.engine),
        ];
        let mut parts: Vec<_> = parts.into_iter().filter(|it| it.1 >= 100).collect();
        parts.sort_by_key(|it| std::cmp::Reverse(it.1));
        let mut said = format!("Took {} s to load.", seconds(self.whole));
        for (n, (who, ms)) in parts.iter().enumerate() {
            let who =
                if n == 0 { format!(" {}{} took", who[..1].to_uppercase(), &who[1..]) } else { format!(", {who}") };
            said += &format!("{who} {}", seconds(*ms));
        }
        if !parts.is_empty() {
            said.push('.');
        }
        if self.busy.is_some_and(|it| it >= BUSY) {
            said += if cfg!(target_os = "macos") { " This Mac was busy." } else { " This computer was busy." };
        }
        said
    }
}

#[cfg(test)]
pub mod tests {
    use std::time::Duration;

    use nova_pages::Spent;

    use super::*;

    pub fn load(whole: u64, net: u64, page: u64, busy: f32) -> Load {
        let ms = Duration::from_millis;
        Load {
            site: "mail.example".into(),
            cold: true,
            engine: ms(whole - net - page),
            answer: Some(ms(700)),
            seen: None,
            whole: ms(whole),
            spent: Spent { nova: ms(whole - net - page), net: ms(net), page: ms(page), person: ms(0) },
            requests: 120,
            bytes: 9_000_000,
            busy: Some(busy),
            cancelled: false,
        }
    }

    /// Why somebody waited in vain is to be found afterwards, and where they wanted to go is not.
    #[test]
    fn one_that_was_cancelled_is_kept_as_that() {
        let (_, files) = Loads::default().came(&Load { cancelled: true, ..load(1_400, 900, 0, 0.0) }, 0);
        let words = String::from_utf8(files.into_iter().find_map(|it| it.1).unwrap()).unwrap();
        assert!(words.contains(r#""site":"mail.example""#) && words.contains(r#""cancelled":true"#), "{words}");
        let (_, files) = Loads::default().came(&load(1_400, 900, 0, 0.0), 0);
        let words = String::from_utf8(files.into_iter().find_map(|it| it.1).unwrap()).unwrap();
        assert!(!words.contains("cancelled"), "{words}");
    }

    #[test]
    fn it_says_in_words_what_was_waited_for() {
        let said = |it: Load| Took::new(&it, 0).says();
        let busy = if cfg!(target_os = "macos") { "This Mac was busy." } else { "This computer was busy." };
        assert_eq!(
            said(load(14_800, 900, 11_200, 0.95)),
            format!("Took 14.8 s to load. The page itself took 11.2, Nova 2.7, the network 0.9. {busy}")
        );
        assert_eq!(said(load(600, 550, 0, 0.2)), "Took 0.6 s to load. The network took 0.6.");
        assert_eq!(Took::new(&load(4_900, 0, 0, 0.0), 0).slow(), None);
        assert_eq!(Took::new(&load(5_000, 0, 0, 0.0), 0).slow().as_deref(), Some("Took 5.0 s to load"));
    }

    #[test]
    fn loads_are_kept_for_two_weeks_and_say_only_the_site() {
        let mut disk = std::collections::BTreeMap::new();
        for day in 100..120 {
            let kept: Vec<_> = disk.clone().into_iter().collect();
            let mut loads = Loads::read(&kept);
            for n in 0..2 {
                for (name, bytes) in loads.came(&load(1_000 + n, 500, 400, 0.1), day * DAY + n as Ms).1 {
                    match bytes {
                        Some(bytes) => _ = disk.insert(name, bytes),
                        None => _ = disk.remove(&name),
                    }
                }
            }
        }
        let days: Vec<_> = disk.keys().cloned().collect();
        assert_eq!(days, (106..120).map(|it| format!("loads-{it}")).collect::<Vec<_>>());
        let kept: Vec<_> = disk.into_iter().collect();
        assert_eq!(Loads::read(&kept).all.len(), 28);
        let words = String::from_utf8(kept[0].1.clone()).unwrap();
        assert!(words.contains("mail.example") && !words.contains("http"), "{words}");
        assert!(Loads::read(&[("loads-3".into(), b"broken".to_vec())]).all.is_empty());
    }
}
