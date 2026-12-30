//! The sign of a computer, the same wherever one stands: what it is, whether it is away, and whether its name has to stand
//! beside it.

use nova_model::{ThingId, computer};

use crate::{Absent, Desk, HERE};

/// A computer as its sign shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    /// Its whole name, for who rests the pointer there or has it read aloud.
    pub name: String,
    pub made: computer::Kind,
    /// What stands beside the sign: nothing, unless another one looks the same.
    pub beside: String,
    pub absent: Option<Absent>,
}

impl Desk {
    /// The computer that this works on. Nothing while all work is on the one where the person sits.
    pub fn machine_of(&self, thing: ThingId) -> Option<Machine> {
        let on = self.thing(thing).filter(|it| it.on.is_some());
        let far = on.and_then(|it| self.works_on(it)).map(|it| it.nick);
        let it = match on {
            Some(_) => self.computer_for(thing),
            None => self.computer_at(self.road_of(thing).unwrap_or(HERE)),
        }?;
        let nick = far.unwrap_or_else(|| self.nick(self.host_of(thing.0).unwrap_or_default()));
        let absent = self.absent_from(thing);
        (!it.name.is_empty()).then(|| Machine { name: it.name.into(), made: it.made, beside: nick, absent })
    }
}
