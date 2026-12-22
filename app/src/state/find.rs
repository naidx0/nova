//! What menus and the search offer.

use nova_model::{How, Id, Pick, Tool};

use super::{Float, Input, Menu, Show, State, tool_name, wrap};

/// One row of a menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub label: String,
    pub on: bool,
    pub input: Input,
}

/// One row of the search.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub label: String,
    pub note: String,
    pub input: Input,
}

const TOOLS: [Tool; 5] = [Tool::Browser, Tool::Terminal, Tool::Files, Tool::Changes, Tool::Plan];
const MOST: usize = 7;

impl State {
    /// The rows of the open menu.
    pub fn choices(&self) -> Vec<Choice> {
        let Some(Float::Menu { menu, pane, .. }) = self.float else { return Vec::new() };
        let row = |label: &str, on: bool, input: Input| Choice { label: label.into(), on, input };
        match menu {
            Menu::Space => {
                self.spaces.iter().map(|s| row(&s.name, s.id == self.space, Input::Space(s.id.clone()))).collect()
            }
            Menu::Add => vec![
                row("A file", false, Input::Attach { pane, pictures: false }),
                row("A picture", false, Input::Attach { pane, pictures: true }),
                row("Another session", false, Input::Find(Some(pane))),
            ],
            Menu::Engine => std::iter::once(row("Automatic", self.run.engine.is_none(), Input::Engine(None)))
                .chain(self.engines().into_iter().map(|id| {
                    row(&engine_name(&id), self.run.engine.as_ref() == Some(&id), Input::Engine(Some(id.clone())))
                }))
                .collect(),
            Menu::Computer => self
                .computers
                .iter()
                .filter(|c| c.here || c.online)
                .map(|c| {
                    let on = self.run.computer.as_ref().map_or(c.here, |id| *id == c.id);
                    row(&c.name, on, Input::Computer(c.id.clone()))
                })
                .collect(),
            Menu::How => [How::Chat, How::Terminal, How::Background]
                .map(|how| row(how_name(how), self.run.how == how, Input::How(how)))
                .into(),
            Menu::Memory => Vec::new(),
            Menu::Model => {
                let session = self.menu_session();
                let picked = self.pick_for(session.as_deref());
                self.models_for(session.as_deref())
                    .map(|m| {
                        let on = picked.is_some_and(|p| p.provider == m.provider && p.model == m.id);
                        // The effort stays when the next model knows it too.
                        let effort = picked.and_then(|p| p.effort.clone()).filter(|e| m.efforts.contains(e));
                        let pick = Pick { provider: m.provider.clone(), model: m.id.clone(), effort };
                        row(&m.name, on, Input::Choose { session: session.clone(), pick })
                    })
                    .collect()
            }
        }
    }

    /// The session whose chat box the open menu belongs to.
    pub fn menu_session(&self) -> Option<Id> {
        let Some(Float::Menu { pane, .. }) = self.float else { return None };
        match &self.pane(pane)?.show {
            Show::Session(id) => Some(id.clone()),
            _ => None,
        }
    }

    fn engines(&self) -> Vec<Id> {
        let mut list: Vec<Id> = Vec::new();
        for model in &self.models {
            if !list.contains(&model.provider) {
                list.push(model.provider.clone());
            }
        }
        list
    }

    /// What the search finds: this space's sessions first, then every other one, then things to open.
    pub fn hits(&self) -> Vec<Hit> {
        let Some(Float::Find { text, into, .. }) = &self.float else { return Vec::new() };
        let words = text.trim().to_lowercase();
        let sessions = self.sessions.iter().filter(|s| !words.is_empty() || !s.settled && self.in_space(s)).map(|s| {
            let note = if s.settled { "Settled" } else { self.project(&s.project).map_or("", |p| &p.name) };
            let input = match into {
                Some(pane) => Input::Add { pane: *pane, text: format!("@{} ", s.title) },
                None => Input::Go(s.id.clone()),
            };
            Hit { label: s.title.clone(), note: note.into(), input }
        });
        let tools = TOOLS.map(|t| Hit { label: tool_name(t).into(), note: "Beside".into(), input: Input::Side(t) });
        let tab = Hit { label: "New tab".into(), note: String::new(), input: Input::NewTab(None) };
        sessions
            .chain(tools.into_iter().chain([tab]).filter(|_| into.is_none()))
            .filter(|h| format!("{} {}", h.label, h.note).to_lowercase().contains(&words))
            .take(MOST)
            .collect()
    }

    pub(super) fn move_by(&mut self, by: isize) {
        let len = match self.float {
            Some(Float::Find { .. }) => self.hits().len(),
            Some(Float::Menu { .. }) => self.choices().len(),
            _ => 0,
        };
        if let Some(Float::Find { at, .. } | Float::Menu { at, .. }) = &mut self.float
            && len > 0
        {
            *at = wrap(*at, by, len);
        }
    }

    /// What the lit row does.
    pub(super) fn taken(&self) -> Option<Input> {
        match self.float {
            Some(Float::Find { at, .. }) => self.hits().into_iter().nth(at).map(|h| h.input),
            Some(Float::Menu { at, .. }) => self.choices().into_iter().nth(at).map(|c| c.input),
            _ => None,
        }
    }
}

pub fn how_name(how: How) -> &'static str {
    match how {
        How::Chat => "As a chat",
        How::Terminal => "As a terminal",
        How::Background => "In the background",
    }
}

/// The product behind a provider's id.
pub fn engine_name(id: &str) -> String {
    match id {
        "claude" => "Claude Code".into(),
        "omp" => "OMP".into(),
        _ => id.chars().next().map_or_else(String::new, |c| c.to_uppercase().chain(id.chars().skip(1)).collect()),
    }
}
