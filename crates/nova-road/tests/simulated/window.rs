//! Drive the same desk and outbox as a native window. Saved pieces survive a killed window.
use nova_desk::{Desk, Is, Out, Reach, View};
use nova_link::{Road, connect};
use nova_model::{Act, Down, Get, Got, How, ItemId, Outcome, ThingId, Up};
use std::{collections::BTreeMap, time::Duration};
use tokio::{
    sync::mpsc,
    time::{Instant, timeout},
};

pub type Saved = BTreeMap<String, Vec<u8>>;
pub type Result<T> = std::result::Result<T, Gate>;

/// The harm that a day did.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Gate {
    Lost,
    Doubled,
    Order,
    Act,
    Stale,
    Device,
    Plain,
    Memory,
}

pub struct Window {
    pub desk: Desk,
    pub saved: Saved,
    up: mpsc::UnboundedSender<Up>,
    down: mpsc::Receiver<Down>,
    fence: Option<u64>,
    pub listed: bool,
    pub agents: bool,
    pub pieces: BTreeMap<(ItemId, u64), Instant>,
    pub offsets: Vec<(ItemId, u64)>,
    pub broken: Option<Gate>,
    hold: Option<Down>,
    pub required: Option<(ThingId, &'static str)>,
    pub said: Vec<String>,
    pub byes: usize,
    pub welcomes: usize,
    pub trace: bool,
}

impl Window {
    pub fn new(road: impl Road, kept: Saved, salt: u128) -> Self {
        let mut desk = Desk::open(kept.clone(), 1_750_000_000_000, salt.to_le_bytes());
        desk.link("road");
        desk.focus(false);
        let (up, down) = connect(road, "score");
        Self {
            desk,
            saved: kept,
            up,
            down,
            fence: None,
            listed: false,
            agents: false,
            pieces: BTreeMap::new(),
            offsets: vec![],
            broken: None,
            hold: None,
            required: None,
            said: vec![],
            byes: 0,
            welcomes: 0,
            trace: false,
        }
    }

    pub fn flush(&mut self) -> Result<()> {
        for out in self.desk.take() {
            match out {
                Out::Keep { name, bytes, .. } => match bytes {
                    Some(bytes) => {
                        self.saved.insert(name, bytes);
                    }
                    None => {
                        self.saved.remove(&name);
                    }
                },
                Out::Say { up, .. } => {
                    if let Up::Get { id, get: Get::Older { before: 0, count: 0, .. } } = &up {
                        self.fence = Some(*id);
                    }
                    if let Up::Do(it) = &up
                        && let Act::Say { text, .. } = &it.act
                    {
                        self.said.push(text.clone());
                    }
                    if self.trace {
                        let value = serde_json::to_value(&up).unwrap();
                        eprintln!(
                            "up {} bytes {}",
                            value.to_string().len(),
                            value.as_object().unwrap().keys().next().unwrap()
                        );
                    }
                    self.up.send(up).map_err(|_| Gate::Lost)?;
                }
                Out::Show(_) => {}
            }
        }
        Ok(())
    }

    pub fn view(&self, thing: ThingId) -> Vec<(bool, String)> {
        (0..self.desk.rows(thing))
            .filter_map(|i| match self.desk.row(thing, i)?.is {
                Is::Said(m) => Some((true, m.text.into())),
                Is::Words { text, .. } => Some((false, text.into())),
                _ => None,
            })
            .collect()
    }

    pub fn has(&self, thing: ThingId, words: &str) -> bool {
        (0..self.desk.rows(thing))
            .filter_map(|i| self.desk.row(thing, i))
            .any(|r| matches!(r.is,Is::Words{text,live:false} if text==words))
    }

    pub fn here(&self) -> bool {
        self.desk.computers().first().is_some_and(|c| c.reach == Reach::Here)
    }

    pub fn say(&mut self, thing: ThingId, text: &str) -> Result<()> {
        self.desk.typed(thing, text);
        self.desk.send(thing, Some(How::Next));
        self.flush()
    }

    pub async fn open(&mut self, thing: ThingId) -> Result<()> {
        self.desk.go(View::Thing(thing));
        self.until(|w| w.desk.around(thing).loaded).await
    }

    pub async fn step(&mut self) -> Result<()> {
        let down = self.down.recv().await.ok_or(Gate::Lost)?;
        if matches!(down, Down::Grow { .. }) {
            if let Some(first) = self.hold.take() {
                self.hear(down)?;
                return self.hear(first);
            }
            match self.broken.take() {
                Some(Gate::Lost) => return Ok(()),
                Some(Gate::Doubled) => self.hear(down.clone())?,
                Some(Gate::Order) => {
                    self.hold = Some(down);
                    return Ok(());
                }
                other => self.broken = other,
            }
        }
        self.hear(down)
    }

    fn hear(&mut self, down: Down) -> Result<()> {
        if self.trace {
            let value = serde_json::to_value(&down).unwrap();
            let key = value.as_object().unwrap().keys().next().unwrap();
            let count = match &down {
                Down::Rows { rows, .. } => rows.len(),
                Down::Items { items, .. } => items.len(),
                _ => 1,
            };
            eprintln!("down {} bytes {key} {count}", value.to_string().len());
        }
        let was_here = self.here();
        let welcome = matches!(down, Down::Welcome { .. });
        match &down {
            Down::Bye { .. } => {
                self.byes += 1;
                self.listed = false;
            }
            Down::Welcome { .. } => {
                self.welcomes += 1;
                self.listed = false;
            }
            Down::Got { id, .. } if Some(*id) == self.fence => self.listed = true,
            Down::Got { got: Ok(Got::Agents(list)), .. } => self.agents = !list.is_empty(),
            Down::Done { outcome: Outcome::No(_), .. } => return Err(Gate::Act),
            Down::Grow { item, at, .. } => {
                if self.offsets.last().is_some_and(|(last, offset)| last == item && offset > at) {
                    return Err(Gate::Order);
                }
                self.offsets.push((*item, *at));
                if self.pieces.insert((*item, *at), Instant::now()).is_some() {
                    return Err(Gate::Doubled);
                }
            }
            _ => {}
        }
        self.desk.hear("road", down);
        let shows_here = self.here() || (welcome && self.broken == Some(Gate::Stale));
        if !was_here
            && shows_here
            && let Some((thing, name)) = self.required
            && !self.desk.thing(thing).is_some_and(|t| t.name == name)
        {
            return Err(Gate::Stale);
        }
        self.flush()
    }

    pub async fn until(&mut self, ready: impl Fn(&Self) -> bool) -> Result<()> {
        self.flush()?;
        timeout(Duration::from_secs(180), async {
            while !ready(self) {
                self.step().await?;
            }
            Ok(())
        })
        .await
        .map_err(|_| Gate::Lost)?
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use nova_host::{Limits, Options, Pretend};
    use nova_link::Local;
    use std::sync::Arc;

    #[tokio::test(start_paused = true)]
    async fn type_close_and_reopen_at_the_pretend_agents_last_word() {
        let dir = tempfile::tempdir().unwrap();
        let home = Local::of(dir.path()).unwrap();
        let options = Options {
            folder: dir.path().to_owned(),
            name: "score".into(),
            limits: Limits::default(),
            agents: vec![Arc::new(Pretend { log: dir.path().join("pretend.log") })],
            tools: None,
            outside: vec![],
            keys: None,
        };
        let host = tokio::spawn(nova_host::run(options));
        let mut first = Window::new(home.clone(), Saved::new(), 1);
        first.until(|w| w.listed && w.here() && w.agents).await.unwrap();
        let thing = first.desk.new_tab(nova_desk::Strip::Agent);
        first.say(thing, "say hello\ntype 3").unwrap();
        let kept = std::mem::take(&mut first.saved);
        drop(first);
        let mut reopened = Window::new(home, kept, 2);
        reopened.until(|w| w.desk.thing(thing).is_some() && w.listed).await.unwrap();
        reopened.open(thing).await.unwrap();
        reopened.until(|w| w.has(thing, "Typing: 1 2 3")).await.unwrap();
        assert_eq!(
            reopened.view(thing),
            [(true, "say hello\ntype 3".into()), (false, "hello".into()), (false, "Typing: 1 2 3".into())]
        );
        let log = std::fs::read_to_string(dir.path().join("pretend.log")).unwrap();
        assert_eq!(log.lines().filter(|l| l.starts_with("say ")).count(), 1);
        host.abort();
    }
}
