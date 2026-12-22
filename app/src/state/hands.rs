//! Picking things up: where a tab, a session or a pane lands, and what happens then.

use nova_model::Id;

use super::{Show, State};

/// What is in hand.
#[derive(Clone, Debug, PartialEq)]
pub enum Held {
    /// A tab, by the key of its main pane.
    Tab(u64),
    Session(Id),
    Pane(u64),
}

/// Where it would land; panes by their place in the tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Land {
    Strip,
    /// Between the others, so they make room.
    In(usize),
    /// In the place of another.
    Over(usize),
    Swap(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    fn has(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// A place to land, how it is shown, and the one word for it.
pub type Place = (Land, Option<(Area, &'static str)>);

impl State {
    pub fn landing(&self, held: &Held, (x, y): (f32, f32), strip: Area, panes: &[Area]) -> Option<Place> {
        if strip.has(x, y) && !matches!(held, Held::Pane(_)) {
            return Some((Land::Strip, None));
        }
        let (i, area) = panes.iter().copied().enumerate().find(|(_, a)| a.has(x, y))?;
        match held {
            Held::Pane(key) => (self.panes().get(i)?.key != *key).then_some((Land::Swap(i), Some((area, "Swap")))),
            Held::Tab(key) if self.panes()[0].key == *key => None,
            _ if self.is_full() => {
                self.panes().get(i)?.show.shell().is_none().then_some((Land::Over(i), Some((area, "Replace"))))
            }
            _ => {
                // Beside the main pane there is a left and a right, beside the others an above and a below.
                let (half, share) = if i == 0 {
                    (Area { w: area.w / 2.0, ..area }, (x - area.x) / area.w)
                } else {
                    (Area { h: area.h / 2.0, ..area }, (y - area.y) / area.h)
                };
                let after = share > 0.4;
                let place = match (i, after) {
                    (0, true) => Area { x: area.x + half.w, ..half },
                    (_, true) => Area { y: area.y + half.h, ..half },
                    _ => half,
                };
                let word = match (i, after) {
                    (0, _) => "Beside",
                    (_, true) => "Below",
                    _ => "Above",
                };
                Some((Land::In(i + usize::from(after)), Some((place, word))))
            }
        }
    }

    /// The place a held tab takes with the pointer at `x`; `tabs` are where the tabs rest, never where they slide.
    pub fn passes(&self, held: &Held, x: f32, tabs: &[Area]) -> Option<(u64, usize)> {
        let &Held::Tab(key) = held else { return None };
        let from = self.desk().tabs.iter().position(|t| t[0].key == key)?;
        let own = tabs.get(from)?.w;
        // Far enough into a neighbour that it lies beside the pointer afterwards, whatever their widths, or the two
        // would swap back and forth.
        let far = |a: &Area| own.min(a.w * 0.6);
        let left = tabs[..from].iter().position(|a| x < a.x + far(a));
        let right = || tabs.iter().rposition(|a| x > a.x + a.w - far(a)).filter(|to| *to > from);
        left.or_else(right).map(|to| (key, to))
    }

    /// A tab goes to another place; the one shown stays shown. Saying it twice changes nothing.
    pub(super) fn swap_tabs(&mut self, tab: u64, to: usize) {
        let desk = self.desk_mut();
        let Some(from) = desk.tabs.iter().position(|t| t[0].key == tab).filter(|_| to < desk.tabs.len()) else {
            return;
        };
        let shown = desk.tabs[desk.cur][0].key;
        let tab = desk.tabs.remove(from);
        desk.tabs.insert(to, tab);
        desk.cur = desk.tabs.iter().position(|t| t[0].key == shown).unwrap_or(0);
    }

    pub(super) fn drop_on(&mut self, held: Held, land: Land) {
        let here = match &held {
            // It can go while it is in hand.
            Held::Session(id) if self.session(id).is_none() => return,
            Held::Session(id) => self.panes().iter().any(|p| p.show == Show::Session(id.clone())),
            _ => false,
        };
        let (at, over) = match land {
            Land::Over(at) if self.panes().get(at).is_some_and(|p| p.show.shell().is_some()) => return,
            Land::In(_) if self.is_full() && !here => match self.gives_way() {
                Some(at) => (at, true),
                None => {
                    if let Held::Session(id) = held {
                        self.add(Show::Session(id));
                    }
                    return;
                }
            },
            Land::In(at) => (at, false),
            Land::Over(at) => (at, true),
            Land::Swap(to) => {
                if let Held::Pane(key) = held
                    && let Some(from) = self.panes().iter().position(|p| p.key == key)
                    && to < self.panes().len()
                {
                    self.panes_mut().swap(from, to);
                }
                return;
            }
            Land::Strip => {
                if let Held::Session(id) = held {
                    let shows = |t: &Vec<super::Pane>| t.iter().any(|p| p.show.chat() == Some(&id));
                    match self.desk().tabs.iter().position(shows) {
                        Some(i) => self.to(i),
                        None => self.add(Show::Session(id)),
                    }
                }
                return;
            }
        };
        let pane = match held {
            Held::Session(id) => match self.panes().iter().position(|p| p.show == Show::Session(id.clone())) {
                // It is here already, so it only moves.
                Some(from) => {
                    let pane = self.panes_mut().remove(from);
                    let to = at.min(self.panes().len());
                    self.panes_mut().insert(to, pane);
                    return;
                }
                None => self.pane_of(Show::Session(id)),
            },
            Held::Tab(key) => {
                let hidden = self.away.remove(&key).unwrap_or_default();
                let desk = self.desk_mut();
                let Some(from) = desk.tabs.iter().position(|t| t[0].key == key).filter(|i| *i != desk.cur) else {
                    return;
                };
                let main = desk.tabs[from].remove(0);
                // What was beside it stays behind as a tab.
                desk.tabs[from].extend(hidden);
                if desk.tabs[from].is_empty() {
                    desk.cur -= usize::from(from < desk.cur);
                    desk.tabs.remove(from);
                }
                main
            }
            Held::Pane(_) => return,
        };
        let panes = self.panes_mut();
        if over && at < panes.len() {
            panes[at] = pane;
        } else {
            panes.insert(at.min(panes.len()), pane);
        }
        self.make_room();
    }
}
