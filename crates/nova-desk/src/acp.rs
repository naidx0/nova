//! The command stays in the window until Add. It never becomes a draft or an action for later.
use crate::{Asked, Desk, Get, Got, Out, Reach, Show, connected};
use nova_model::{AskAcp, No, Up, health::Part};

#[derive(Default)]
pub enum AcpState {
    #[default]
    Closed,
    Looking,
    Choosing,
    Adding,
    Removing(String),
    Added(String),
    Failed(String),
}

impl AcpState {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Adding | Self::Removing(_))
    }
}

impl Desk {
    pub fn ask_acp(&mut self, ask: AskAcp) {
        if self.acp.busy() {
            return;
        }
        let Some(h) = connected::here(self).filter(|h| self.hosts[*h].reach == Reach::Here) else {
            self.acp = AcpState::Failed("This computer is offline.".into());
            return self.show(Show::Control);
        };
        self.acp = match &ask {
            AskAcp::List => {
                self.acp_choices.clear();
                AcpState::Looking
            }
            AskAcp::Add(_) => AcpState::Adding,
            AskAcp::Remove(name) => AcpState::Removing(name.clone()),
        };
        // A slow list cannot overwrite the answer to Add.
        self.asked.retain(|_, (_, it)| !matches!(it, Asked::Acp));
        self.ask(h, Asked::Acp, Get::Acp(ask));
        self.show(Show::Control);
    }

    pub fn close_acp(&mut self) {
        if !self.acp.busy() {
            self.asked.retain(|_, (_, it)| !matches!(it, Asked::Acp));
            self.acp_choices.clear();
            self.acp = AcpState::Closed;
            self.show(Show::Control);
        }
    }

    pub(super) fn acp_lost(&mut self, h: usize) {
        if !self.asked.values().any(|(at, it)| *at == h && matches!(it, Asked::Acp)) {
            return;
        }
        self.asked.retain(|_, (_, it)| !matches!(it, Asked::Acp));
        self.outs.retain(|out| !matches!(out, Out::Say { up: Up::Get { get: Get::Acp(_), .. }, .. }));
        self.acp_choices.clear();
        self.acp = AcpState::Failed("The connection ended. Check the list before trying again.".into());
        self.show(Show::Control);
    }

    pub(super) fn acp_came(&mut self, h: usize, got: Result<Got, No>) {
        match got {
            Ok(Got::AcpList(all)) if matches!(self.acp, AcpState::Looking) => {
                self.acp_choices = all;
                self.acp = AcpState::Choosing;
            }
            Ok(Got::AcpChanged(name)) if self.acp.busy() => {
                if let AcpState::Removing(removed) = &self.acp {
                    if name != *removed {
                        self.acp = AcpState::Failed("Check the agent list and try again.".into());
                        return self.show(Show::Control);
                    }
                    if let Some(id) = self.hosts[h].id
                        && self.last_pick(h).is_some_and(|p| p.agent == name)
                    {
                        self.taste.picks.remove(&id);
                        self.stale = true;
                    }
                    self.acp = AcpState::Closed;
                } else {
                    self.acp = AcpState::Added(name.clone());
                }
                self.acp_choices.clear();
                self.hosts[h].health.remove(&Part::Agent(name));
                self.asked.retain(|_, (at, it)| *at != h || !matches!(it, Asked::Agents));
                self.ask(h, Asked::Agents, Get::Agents);
            }
            Err(no) => {
                if matches!(self.acp, AcpState::Removing(_)) {
                    self.say_note(&no.words);
                }
                self.acp = AcpState::Failed(no.words);
            }
            _ => self.acp = AcpState::Failed("Check the agent list and try again.".into()),
        }
        self.show(Show::Control);
    }
}

#[cfg(test)]
mod tests;
